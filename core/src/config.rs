use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DbKind {
    Sqlite,
    Postgres,
    Mysql,
    Mssql,
    /// Access / Oracle など（ODBC接続文字列を使用）
    Odbc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SslMode {
    Disable,
    Prefer,
    Require,
    VerifyCa,
    VerifyFull,
}

impl SslMode {
    pub fn verifies_certificate(self) -> bool {
        matches!(self, Self::VerifyCa | Self::VerifyFull)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TlsState {
    Verified,
    Unverified,
    Unencrypted,
    Unknown,
    NotApplicable,
    DriverDependent,
}

impl TlsState {
    #[cfg(any(feature = "postgres", feature = "mysql", feature = "mssql"))]
    pub(crate) fn observed(encrypted: Option<bool>, mode: SslMode) -> Self {
        match encrypted {
            Some(true) if mode.verifies_certificate() => Self::Verified,
            Some(true) => Self::Unverified,
            Some(false) => Self::Unencrypted,
            None => Self::Unknown,
        }
    }
}

/// 接続設定。パスワードは設定ファイルに保存せず、OSの資格情報ストアに保存する。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnConfig {
    pub id: String,
    pub name: String,
    pub kind: DbKind,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    /// SQLiteではファイルパス
    #[serde(default)]
    pub database: String,
    #[serde(default)]
    pub user: String,
    /// ODBC用接続文字列（パスワードは含めず、`PWD={password}` が補われる）
    #[serde(default)]
    pub odbc_conn_str: String,
    /// 読み取り専用接続（更新系SQLを拒否する）
    #[serde(default)]
    pub read_only: bool,
    /// None keeps the historical default for the selected driver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssl_mode: Option<SslMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssl_root_cert: Option<std::path::PathBuf>,
    /// 接続時に適用する既定スキーマ。未設定の接続は従来のDB既定値を使う。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_schema: Option<String>,
    /// 実行時のみ使用。保存時は常に除外される。
    #[serde(skip)]
    pub password: Option<String>,
}

const SERVICE: &str = "safesql";

impl ConnConfig {
    /// Preserve case and quote identifiers at the database boundary. An empty
    /// value means the connection retains the server's existing default.
    pub fn default_schema_name(&self) -> Result<Option<&str>> {
        let Some(value) = self.default_schema.as_deref().filter(|s| !s.is_empty()) else { return Ok(None); };
        if value.trim() != value || value.chars().count() > 128 || value.chars().any(char::is_control) {
            return Err(Error::Config("Invalid default schema".into()));
        }
        Ok(Some(value))
    }

    pub(crate) fn quoted_default_schema(&self) -> Result<Option<String>> {
        Ok(self.default_schema_name()?.map(|name| format!("\"{}\"", name.replace('"', "\"\""))))
    }

    pub fn effective_ssl_mode(&self) -> SslMode {
        self.ssl_mode.unwrap_or(match self.kind {
            DbKind::Mssql => SslMode::VerifyFull,
            _ => SslMode::Prefer,
        })
    }

    #[cfg(any(feature = "postgres", feature = "mysql", feature = "mssql"))]
    pub(crate) fn tls_ca(&self) -> Result<Option<&Path>> {
        let path = self
            .ssl_root_cert
            .as_deref()
            .filter(|_| self.effective_ssl_mode().verifies_certificate());
        if let Some(path) = path {
            let file =
                std::fs::File::open(path).map_err(|_| Error::Connect(TLS_CA_ERROR.into()))?;
            let metadata = file
                .metadata()
                .map_err(|_| Error::Connect(TLS_CA_ERROR.into()))?;
            const MAX_PEM: u64 = 4 * 1024 * 1024;
            if !metadata.is_file() || metadata.len() > MAX_PEM {
                return Err(Error::Connect(TLS_CA_ERROR.into()));
            }
            use std::io::Read;
            let mut pem = Vec::new();
            file.take(MAX_PEM + 1)
                .read_to_end(&mut pem)
                .map_err(|_| Error::Connect(TLS_CA_ERROR.into()))?;
            let pem_has_line = |marker: &[u8]| {
                pem.split(|&b| b == b'\n')
                    .any(|line| line.strip_suffix(b"\r").unwrap_or(line) == marker)
            };
            if pem.len() as u64 > MAX_PEM
                || !pem_has_line(b"-----BEGIN CERTIFICATE-----")
                || !pem_has_line(b"-----END CERTIFICATE-----")
            {
                return Err(Error::Connect(TLS_CA_ERROR.into()));
            }
        }
        Ok(path)
    }
    /// 保存済み資格情報を、未登録と取得エラーを区別して取得する。
    pub fn saved_password(&self) -> Result<Option<String>> {
        match keyring::Entry::new(SERVICE, &self.id).and_then(|e| e.get_password()) {
            Ok(password) => Ok(Some(password)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(Error::Credential(e.to_string())),
        }
    }

    /// 設定書き込み失敗時に、それ以前の資格情報を復元する。
    pub fn restore_saved_password(&self, previous: Option<&str>) -> Result<()> {
        let entry =
            keyring::Entry::new(SERVICE, &self.id).map_err(|e| Error::Credential(e.to_string()))?;
        match previous {
            Some(password) => entry
                .set_password(password)
                .map_err(|e| Error::Credential(e.to_string())),
            None => match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(Error::Credential(e.to_string())),
            },
        }
    }

    pub fn save_password(&self) -> Result<()> {
        if let Some(pw) = &self.password {
            keyring::Entry::new(SERVICE, &self.id)
                .and_then(|e| e.set_password(pw))
                .map_err(|e| Error::Credential(e.to_string()))?;
        }
        Ok(())
    }

    pub fn load_password(&mut self) -> Result<()> {
        // ユーザー名もODBC接続文字列も無い接続（SQLiteファイル等）にはパスワードが無い。
        if self.password.is_some() || (self.user.is_empty() && self.odbc_conn_str.is_empty()) {
            return Ok(());
        }
        match keyring::Entry::new(SERVICE, &self.id).and_then(|e| e.get_password()) {
            Ok(p) => self.password = Some(p),
            Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(Error::Credential(e.to_string())),
        }
        Ok(())
    }

    pub fn delete_password(&self) {
        if let Ok(e) = keyring::Entry::new(SERVICE, &self.id) {
            let _ = e.delete_credential();
        }
    }
}

#[cfg(any(feature = "postgres", feature = "mysql", feature = "mssql"))]
pub const TLS_CA_ERROR: &str =
    "CA証明書を読み込めません。PEMファイルのパス、形式、読み取り権限を確認してください。";
#[cfg(any(feature = "postgres", feature = "mysql", feature = "mssql"))]
pub const TLS_VERIFY_ERROR: &str = "TLS接続または証明書検証に失敗しました。サーバーのTLS設定、CA証明書、ホスト名、有効期限を確認してください。";

/// 接続設定の一覧（JSONファイル）。パスワードは含まれない。
pub fn load_configs(path: &Path) -> Result<Vec<ConnConfig>> {
    let s = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(Error::Config(e.to_string())),
    };
    serde_json::from_str(&s).map_err(|e| Error::Config(e.to_string()))
}

pub fn save_configs(path: &Path, list: &[ConnConfig]) -> Result<()> {
    if list.iter().any(|c| {
        c.kind == DbKind::Odbc
            && odbc_attributes(&c.odbc_conn_str).iter().any(|(key, _)| {
                key.eq_ignore_ascii_case("pwd") || key.eq_ignore_ascii_case("password")
            })
    }) {
        return Err(Error::Config(
            "ODBCのパスワードは接続文字列に保存せず、パスワード欄に入力してください".into(),
        ));
    }
    let s = serde_json::to_string_pretty(list).map_err(|e| Error::Config(e.to_string()))?;
    // 書き込み途中の破損を避けるため、一時ファイル経由で置き換える。
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, s).map_err(|e| Error::Config(e.to_string()))?;
    std::fs::rename(&tmp, path).map_err(|e| Error::Config(e.to_string()))
}

/// 波括弧内のセミコロンとエスケープを考慮しODBCの属性を分割する。
pub(crate) fn odbc_attributes(input: &str) -> Vec<(&str, &str)> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut braces = false;
    let mut it = input.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        match c {
            '{' if !braces => braces = true,
            '}' if braces => {
                if it.peek().is_some_and(|(_, next)| *next == '}') {
                    it.next();
                } else {
                    braces = false;
                }
            }
            ';' if !braces => {
                if let Some((key, value)) = input[start..i].split_once('=') {
                    result.push((key.trim(), value.trim()));
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    if let Some((key, value)) = input[start..].split_once('=') {
        result.push((key.trim(), value.trim()));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_settings_are_empty_but_unreadable_settings_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.json");
        assert!(load_configs(&missing).unwrap().is_empty());
        let invalid = dir.path().join("invalid.json");
        std::fs::write(&invalid, b"invalid json").unwrap();
        assert!(load_configs(&invalid).is_err());
        assert!(load_configs(dir.path()).is_err());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "検証用のWindows資格情報ストアが必要"]
    fn credential_snapshot_and_restore_round_trip() {
        struct Cleanup(ConnConfig);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                self.0.delete_password();
            }
        }
        let id = format!(
            "safesql-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let mut config = ConnConfig {
            id,
            name: "資格情報試験".into(),
            kind: DbKind::Sqlite,
            host: String::new(),
            port: None,
            database: String::new(),
            user: String::new(),
            odbc_conn_str: String::new(),
            read_only: false,
            ssl_mode: None,
            ssl_root_cert: None, default_schema: None,
            password: None,
        };
        let _cleanup = Cleanup(config.clone());
        assert!(config.saved_password().unwrap().is_none());
        config.password = Some("test-value-one".into());
        config.save_password().unwrap();
        let previous = config.saved_password().unwrap();
        config.password = Some("test-value-two".into());
        config.save_password().unwrap();
        config.restore_saved_password(previous.as_deref()).unwrap();
        assert!(config.saved_password().unwrap() == previous);
        config.restore_saved_password(None).unwrap();
        assert!(config.saved_password().unwrap().is_none());
    }
    #[test]
    fn odbc_password_is_not_saved() {
        let config = ConnConfig {
            id: "t".into(),
            name: "t".into(),
            kind: DbKind::Odbc,
            host: String::new(),
            port: None,
            database: String::new(),
            user: String::new(),
            odbc_conn_str: "Driver={example;PWD=not_an_attribute};pWd={secret;value};".into(),
            read_only: false,
            ssl_mode: None,
            ssl_root_cert: None, default_schema: None,
            password: None,
        };
        let path =
            std::env::temp_dir().join(format!("safesql-odbc-config-{}.json", std::process::id()));
        assert!(matches!(
            save_configs(&path, &[config]),
            Err(Error::Config(_))
        ));
        assert!(!path.exists());
        assert_eq!(
            odbc_attributes("Driver={example;PWD=not_an_attribute};UID=x;").len(),
            2
        );
    }
}
#[test]
fn older_configs_keep_driver_tls_defaults() {
    let path = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(path.path(), r#"[{"id":"p","name":"P","kind":"postgres"},{"id":"m","name":"M","kind":"mysql"},{"id":"s","name":"S","kind":"mssql"}]"#).unwrap();
    let configs = load_configs(path.path()).unwrap();
    assert!(configs
        .iter()
        .all(|c| c.ssl_mode.is_none() && c.ssl_root_cert.is_none()));
    assert_eq!(configs[0].effective_ssl_mode(), SslMode::Prefer);
    assert_eq!(configs[1].effective_ssl_mode(), SslMode::Prefer);
    assert_eq!(configs[2].effective_ssl_mode(), SslMode::VerifyFull);
    let serialized = serde_json::to_string(&configs).unwrap();
    assert!(!serialized.contains("ssl_"));
}

#[cfg(test)]
mod default_schema_tests {
    use super::*;
    fn config() -> ConnConfig { serde_json::from_str(r#"{"id":"x","name":"x","kind":"postgres"}"#).unwrap() }
    #[test] fn legacy_config_and_safe_identifier_quoting() {
        let mut c = config();
        assert_eq!(c.default_schema_name().unwrap(), None);
        assert!(!serde_json::to_string(&c).unwrap().contains("default_schema"));
        c.default_schema = Some("owner\"; DROP TABLE t;--".into());
        assert_eq!(c.quoted_default_schema().unwrap().unwrap(), "\"owner\"\"; DROP TABLE t;--\"");
        c.default_schema = Some(" bad ".into());
        assert!(c.default_schema_name().is_err());
        c.default_schema = Some("bad\nname".into());
        assert!(c.default_schema_name().is_err());
    }
}
