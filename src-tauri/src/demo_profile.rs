use safesql_core::{config::SslMode, ConnConfig, DbKind};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    io::{self, Read},
    path::{Path, PathBuf},
};

pub const FLAG: &str = "--veqsql-connect-demo-v1";
pub const READY: &str = "VEQSQL_DEMO_READY";

/// An explicit demo-only root keeps temporary profiles and WebView data isolated.
pub fn profile_path(default_root: &Path, override_root: Option<&Path>, project: &str) -> Option<PathBuf> {
    let root = override_root.unwrap_or(default_root);
    if !root.is_absolute() || !project.strip_prefix("veqsql-lab-").is_some_and(|suffix| is_hex(suffix, 12)) {
        return None;
    }
    Some(root.join("demo").join(project))
}

pub struct DemoProfile {
    pub project: String,
    pub connections: Vec<ConnConfig>,
    pub tray: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    project: String,
    directory: PathBuf,
    engines: Vec<String>,
    servers: HashMap<String, Server>,
    #[serde(default)]
    tray: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Server {
    port: u16,
    password: String,
}

fn is_hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_password(password: &str) -> bool {
    password
        .strip_prefix("VeqLab8_")
        .and_then(|part| part.strip_suffix('x'))
        .is_some_and(|part| is_hex(part, 32))
}

fn database_path(directory: &Path, canonical: &Path, name: &str) -> Option<String> {
    let path = directory.join(name);
    let actual = path.canonicalize().ok()?;
    if !actual.is_file() || actual.parent() != Some(canonical) {
        return None;
    }
    path.to_str().map(str::to_owned)
}

impl DemoProfile {
    pub fn read(input: impl Read) -> Option<Self> {
        let mut payload = Vec::new();
        input.take(8193).read_to_end(&mut payload).ok()?;
        if payload.len() > 8192 {
            return None;
        }
        let Request { project, directory, engines, mut servers, tray } = serde_json::from_slice(&payload).ok()?;
        if !project.strip_prefix("veqsql-lab-").is_some_and(|suffix| is_hex(suffix, 12))
            || !directory.is_absolute() || engines.is_empty() || engines.len() > 7
        {
            return None;
        }
        let canonical = directory.canonicalize().ok()?;
        let mut seen = HashSet::new();
        let mut connections = Vec::with_capacity(engines.len());
        for engine in engines {
            if !seen.insert(engine.clone()) {
                return None;
            }
            let (name, kind, user, ssl_mode) = match engine.as_str() {
                "sqlite" => ("LabSQLite", DbKind::Sqlite, "", None),
                "access" => ("LabAccess", DbKind::Odbc, "", None),
                "postgres" => ("LabPostgreSQL", DbKind::Postgres, "veqsql_lab", Some(SslMode::Disable)),
                "mysql" => ("LabMySQL", DbKind::Mysql, "veqsql_lab", Some(SslMode::Require)),
                "mariadb" => ("LabMariaDB", DbKind::Mysql, "veqsql_lab", Some(SslMode::Require)),
                "sqlserver" => ("LabSQLServer", DbKind::Mssql, "sa", Some(SslMode::Require)),
                "oracle" => ("LabOracle", DbKind::Odbc, "VEQSQL_LAB", None),
                _ => return None,
            };
            let mut config = ConnConfig {
                id: format!("{project}-{engine}"),
                name: name.into(),
                kind,
                host: String::new(),
                port: None,
                database: String::new(),
                user: user.into(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            match engine.as_str() {
                "sqlite" => config.database = database_path(&directory, &canonical, "LabSQLite.sqlite")?,
                "access" => {
                    let path = database_path(&directory, &canonical, "LabAccess.accdb")?;
                    if path.contains([';', '{', '}', '\r', '\n']) {
                        return None;
                    }
                    config.odbc_conn_str = format!("Driver={{VeqSQL Access Direct}};DBQ={{{path}}};SAFESQL_MODE={{access}};");
                }
                _ => {
                    let server = servers.remove(&engine)?;
                    if server.port < 1024 || !valid_password(&server.password) {
                        return None;
                    }
                    config.host = "127.0.0.1".into();
                    config.port = Some(server.port);
                    config.database = "veqsql_lab".into();
                    config.password = Some(server.password);
                    if engine == "oracle" {
                        config.database = "FREEPDB1".into();
                        config.odbc_conn_str = format!(
                            "Driver={{VeqSQL Oracle Direct}};DBQ={{//127.0.0.1:{}/FREEPDB1}};SAFESQL_MODE={{oracle-direct}};",
                            server.port
                        );
                    }
                }
            }
            connections.push(config);
        }
        if !servers.is_empty() {
            return None;
        }
        Some(Self { project, connections, tray })
    }
}

pub fn signal(message: &str) {
    use std::io::Write;
    let mut output = io::stdout().lock();
    let _ = writeln!(output, "{message}");
    let _ = output.flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn demo_profile_override_is_absolute_and_project_scoped() {
        let default = tempfile::tempdir().unwrap();
        let isolated = tempfile::tempdir().unwrap();
        let project = "veqsql-lab-a0b1c2d3e4f5";
        assert_eq!(profile_path(default.path(), Some(isolated.path()), project), Some(isolated.path().join("demo").join(project)));
        assert_eq!(profile_path(default.path(), None, project), Some(default.path().join("demo").join(project)));
        assert!(profile_path(default.path(), Some(Path::new("relative")), project).is_none());
        assert!(profile_path(default.path(), Some(isolated.path()), "../escape").is_none());
    }

    #[test]
    fn demo_request_constrains_local_database_targets_and_keeps_password_out_of_json() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("LabSQLite.sqlite"), []).unwrap();
        let password = format!("VeqLab8_{}x", "1".repeat(32));
        let mut json = json!({
            "directory": root.path(),
            "project": "veqsql-lab-a0b1c2d3e4f5",
            "engines": ["sqlite", "oracle"],
            "servers": {"oracle": {"port": 25434, "password": password}},
        });
        let decode = |value: &serde_json::Value| DemoProfile::read(value.to_string().as_bytes());
        let profile = decode(&json).unwrap();
        assert_eq!(profile.connections[1].host, "127.0.0.1");
        assert!(profile.connections[1].odbc_conn_str.contains("127.0.0.1:25434/FREEPDB1"));
        assert!(!serde_json::to_string(&profile.connections).unwrap().contains(&password));
        json["servers"]["oracle"]["host"] = json!("example.com");
        assert!(decode(&json).is_none());
        json["servers"]["oracle"].as_object_mut().unwrap().remove("host");
        json["project"] = json!("../other");
        assert!(decode(&json).is_none());
    }
}
