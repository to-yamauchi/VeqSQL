//! Access の主キー取得だけに使う短命な ACE OLE DB 接続。
use crate::config::{odbc_attributes, ConnConfig};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Serialize)]
pub(crate) struct AccessMetadata {
    database: String,
    password: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct AccessIndex {
    pub table: String,
    pub name: String,
}

#[derive(Deserialize)]
pub(crate) struct AccessPrimaryKey {
    pub name: String,
    pub position: Option<u32>,
}

impl AccessMetadata {
    pub(crate) fn from_config(cfg: &ConnConfig) -> Option<Self> {
        let attrs = odbc_attributes(&cfg.odbc_conn_str);
        let value = |name: &str| {
            attrs
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| {
                    value
                        .strip_prefix('{')
                        .and_then(|v| v.strip_suffix('}'))
                        .map_or_else(|| (*value).to_string(), |v| v.replace("}}", "}"))
                })
        };
        Some(Self {
            database: value("DBQ")?,
            password: value("PWD")
                .or_else(|| value("PASSWORD"))
                .or_else(|| cfg.password.clone()),
        })
    }

    pub(crate) fn primary_keys(&self, table: &str) -> Option<Vec<AccessPrimaryKey>> {
        self.query("primary_keys", table)
    }

    pub(crate) fn indexes(&self) -> Option<Vec<AccessIndex>> {
        self.query("indexes", "")
    }

    pub(crate) fn index_keys(&self, table: &str) -> Option<Vec<(String, String, u32)>> {
        #[derive(Deserialize)]
        struct IndexKey {
            name: String,
            column: String,
            position: u32,
        }
        let keys: Vec<IndexKey> = self.query("index_keys", table)?;
        Some(
            keys.into_iter()
                .filter(|key| !key.name.is_empty() && !key.column.is_empty() && key.position > 0)
                .map(|key| (key.name, key.column, key.position))
                .collect(),
        )
    }

    fn query<T: serde::de::DeserializeOwned>(&self, mode: &str, table: &str) -> Option<T> {
        #[derive(Serialize)]
        struct Request<'a> {
            database: &'a str,
            password: &'a Option<String>,
            table: &'a str,
            mode: &'a str,
        }
        let request = serde_json::to_vec(&Request {
            database: &self.database,
            password: &self.password,
            table,
            mode,
        })
        .ok()?;
        // 資格情報はコマンドラインやファイルに置かず、子プロセスの標準入力だけで渡す。
        let executable = std::env::var_os("SystemRoot")
            .map(std::path::PathBuf::from)?
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        let mut child = Command::new(executable)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("access_metadata.ps1"),
            ])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let written = child
            .stdin
            .take()
            .and_then(|mut input| input.write_all(&request).ok())
            .is_some();
        let stdout = child.stdout.take()?;
        let reader = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout.take(262_145).read_to_end(&mut bytes).ok()?;
            (bytes.len() <= 262_144).then_some(bytes)
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        let success = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if Instant::now() < deadline && written => {
                    std::thread::sleep(Duration::from_millis(25))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        let output = reader.join().ok().flatten()?;
        if !success {
            return None;
        }
        serde_json::from_slice(&output).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::AccessMetadata;

    #[test]
    fn unavailable_database_is_reported_without_details() {
        let config = AccessMetadata {
            database: r"C:\SafeSQL-nonexistent-test-db\missing.accdb".into(),
            password: None,
        };
        assert!(config.primary_keys("missing").is_none());
        assert!(config.indexes().is_none());
    }

    #[test]
    #[ignore = "排他ロックした専用Accessテストファイルが必要"]
    fn exclusively_locked_database_is_unavailable() {
        let config = AccessMetadata {
            database: std::env::var("SAFESQL_TEST_ACCESS_PATH").expect("専用Accessファイルが必要"),
            password: None,
        };
        assert!(config.primary_keys("missing").is_none());
        assert!(config.indexes().is_none());
    }
}
