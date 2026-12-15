//! Windows ODBC向けドライバー。
pub(super) mod access_metadata;
mod catalog;
mod oracle_tns;
mod query;
use crate::{
    config::{odbc_attributes as attributes, ConnConfig},
    drivers::Driver,
    error::{Error, Result},
    sqlutil::{self, Placeholder},
    types::{BindValue, Node, QueryResult, Schema},
};
use async_trait::async_trait;
use odbc_api::{Connection, ConnectionOptions};
use std::sync::{Arc, Mutex};

/// ODBCの物理接続を1本保持する。
pub struct OdbcDriver {
    conn: Arc<Mutex<Connection<'static>>>,
    access_driver: bool,
    oracle_driver: bool,
    default_schema: Option<String>,
    access_metadata: Option<access_metadata::AccessMetadata>,
    read_only: bool,
    name: String,
}

fn warn_unverified_oracle_result(result: &mut QueryResult, oracle: bool) {
    if oracle && !result.columns.is_empty() {
        result
            .warnings
            .push(crate::types::ORACLE_WORKER_TEXT_WARNING.into());
    }
}

pub(super) fn is_oracle_config(cfg: &ConnConfig) -> bool {
    attributes(&cfg.odbc_conn_str).iter().any(|(key, value)| {
        key.eq_ignore_ascii_case("driver")
            && value
                .trim_start_matches('{')
                .to_ascii_lowercase()
                .starts_with("oracle")
    })
}

pub(super) fn is_access_config(cfg: &ConnConfig) -> bool {
    attributes(&cfg.odbc_conn_str).iter().any(|(key, value)| {
        key.eq_ignore_ascii_case("driver")
            && value
                .to_ascii_lowercase()
                .contains("microsoft access driver")
    })
}

pub(super) fn connection_string(cfg: &ConnConfig) -> Result<String> {
    let attrs = attributes(&cfg.odbc_conn_str);
    let access_driver = attrs.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("driver")
            && v.to_ascii_lowercase().contains("microsoft access driver")
    });
    let oracle_driver = is_oracle_config(cfg);
    let safe_unbraced =
        |value: &str| !value.contains([';', '{', '}', '\r', '\n', '\0']) && value.trim() == value;
    if !attrs
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("driver") && !v.is_empty())
    {
        let env = odbc_api::environment()
            .map_err(|_| Error::Connect("ODBC環境を初期化できません".into()))?;
        let drivers = env
            .drivers()
            .map_err(|_| Error::Connect("ODBCドライバー一覧を取得できません".into()))?;
        let names = drivers
            .iter()
            .map(|d| d.description.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(Error::Connect(format!(
            "接続文字列にDriverがありません。利用可能なドライバー: {names}"
        )));
    }
    let has = |key: &str| attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case(key));
    let unbrace = |v: &str| {
        v.strip_prefix('{')
            .and_then(|x| x.strip_suffix('}'))
            .map_or_else(|| v.to_string(), |x| x.replace("}}", "}"))
    };
    let modes: Vec<_> = attrs
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("SAFESQL_MODE"))
        .collect();
    let files: Vec<_> = attrs
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("SAFESQL_TNS_FILE"))
        .collect();
    if modes.len() > 1 || files.len() > 1 {
        return Err(Error::Connect("ODBCの接続設定が重複しています".into()));
    }
    let mode = modes.first().map(|(_, value)| unbrace(value));
    if mode
        .as_deref()
        .is_some_and(|v| !matches!(v, "access" | "oracle-direct" | "oracle-tns"))
    {
        return Err(Error::Connect("ODBCの接続方式が不正です".into()));
    }
    let mut descriptor = None;
    if mode.as_deref() == Some("access") {
        let dbq: Vec<_> = attrs
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("dbq"))
            .collect();
        if !access_driver || dbq.len() != 1 {
            return Err(Error::Connect("Accessファイルの設定が不正です".into()));
        }
        let path = unbrace(dbq[0].1);
        if path.is_empty() || path.contains([';', '{', '}']) || path.trim() != path {
            return Err(Error::Connect("このAccessドライバーではファイルパスにセミコロン、波括弧、前後の空白を使用できません".into()));
        }
    }
    if mode.as_deref() == Some("oracle-tns") {
        let is_oracle = attrs.iter().any(|(key, value)| {
            key.eq_ignore_ascii_case("driver")
                && unbrace(value).to_ascii_lowercase().starts_with("oracle")
        });
        let dbq: Vec<_> = attrs
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("dbq"))
            .collect();
        if !is_oracle || files.len() != 1 || dbq.len() != 1 {
            return Err(Error::Connect(
                "Oracleの接続名またはtnsnames.oraの設定が不正です".into(),
            ));
        }
        descriptor = Some(oracle_tns::resolve_file(
            &unbrace(files[0].1),
            &unbrace(dbq[0].1),
        )?);
    } else if !files.is_empty() {
        return Err(Error::Connect("tnsnames.oraの接続方式が不正です".into()));
    }
    let mut out = if mode.is_some() || oracle_driver {
        let mut result = String::new();
        for (key, value) in &attrs {
            if key.eq_ignore_ascii_case("SAFESQL_MODE")
                || key.eq_ignore_ascii_case("SAFESQL_TNS_FILE")
                || (descriptor.is_some() && key.eq_ignore_ascii_case("dbq"))
            {
                continue;
            }
            result.push_str(key);
            result.push('=');
            if (mode.as_deref() == Some("access") || oracle_driver)
                && key.eq_ignore_ascii_case("dbq")
            {
                let dbq = unbrace(value);
                if oracle_driver && !safe_unbraced(&dbq) {
                    return Err(Error::Connect(
                        "Oracle接続先に使用できない文字があります".into(),
                    ));
                }
                result.push_str(&dbq);
            } else {
                result.push_str(value);
            }
            result.push(';');
        }
        if let Some(value) = descriptor {
            if !safe_unbraced(&value) {
                return Err(Error::Connect(
                    "Oracle接続先に使用できない文字があります".into(),
                ));
            }
            result.push_str("DBQ=");
            result.push_str(&value);
            result.push(';');
        }
        result
    } else {
        cfg.odbc_conn_str.clone()
    };
    if !out.ends_with(';') {
        out.push(';');
    }
    if !has("uid") && !has("user id") && !cfg.user.is_empty() {
        if oracle_driver {
            if !safe_unbraced(&cfg.user) {
                return Err(Error::Connect(
                    "Oracleユーザー名に使用できない文字があります".into(),
                ));
            }
            out.push_str(&format!("UID={};", cfg.user));
        } else {
            out.push_str(&format!("UID={{{}}};", cfg.user.replace('}', "}}")));
        }
    }
    if !has("pwd") && !has("password") {
        if let Some(password) = &cfg.password {
            if access_driver || oracle_driver {
                if password.contains([';', '{', '}']) || password.trim() != password {
                    return Err(Error::Connect(if oracle_driver { "このOracleドライバーではパスワードにセミコロン、波括弧、前後の空白を使用できません" } else { "このAccessドライバーではパスワードにセミコロン、波括弧、前後の空白を使用できません" }.into()));
                }
                if !safe_unbraced(password) {
                    return Err(Error::Connect(
                        "パスワードに使用できない文字があります".into(),
                    ));
                }
                out.push_str("PWD=");
                out.push_str(password);
                out.push(';');
            } else {
                out.push_str(&format!("PWD={{{}}};", password.replace('}', "}}")));
            }
        }
    }
    Ok(out)
}

impl OdbcDriver {
    /// 接続情報を用いてODBC接続を開く。
    pub async fn connect(cfg: &ConnConfig) -> Result<Self> {
        let cfg = cfg.clone();
        tokio::task::spawn_blocking(move || Self::connect_blocking(&cfg))
            .await
            .map_err(|_| Error::Connect("ODBC接続処理を完了できません".into()))?
    }

    fn connect_blocking(cfg: &ConnConfig) -> Result<Self> {
        let value = connection_string(cfg)?;
        let env = odbc_api::environment()
            .map_err(|_| Error::Connect("ODBC環境を初期化できません".into()))?;
        // ドライバー診断が接続文字列を含む場合があるため接続時の原文は公開しない。
        let conn = env
            .connect_with_connection_string(&value, ConnectionOptions { login_timeout_sec: Some(15), ..ConnectionOptions::default() })
            .map_err(|error| {
                let mut message = "ODBCに接続できません。接続先と認証情報を確認してください。VeqSQLは64bit版のため、対応する64bit ODBCドライバーが必要です".to_string();
                if matches!(&error, odbc_api::Error::Diagnostics { record, .. } if matches!(record.state.as_str(), "IM002" | "IM003")) {
                    if let Ok(drivers) = env.drivers() {
                        let names = drivers.iter().map(|driver| driver.description.as_str()).collect::<Vec<_>>().join(", ");
                        message.push_str(&format!("。利用可能なドライバー: {names}"));
                    }
                }
                Error::Connect(message)
            })?;
        let access_driver = is_access_config(cfg);
        if let Some(schema) = cfg.quoted_default_schema()? {
            if !is_oracle_config(cfg) { return Err(Error::Config("Default schema is not supported for this connection".into())); }
            conn.execute(&format!("ALTER SESSION SET CURRENT_SCHEMA = {schema}"), (), None)
                .map_err(|_| Error::Connect("Default schema could not be set".into()))?;
        }
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            access_driver,
            oracle_driver: is_oracle_config(cfg),
            default_schema: cfg.default_schema_name()?.map(str::to_owned),
            access_metadata: access_driver
                .then(|| access_metadata::AccessMetadata::from_config(cfg))
                .flatten(),
            read_only: cfg.read_only,
            name: cfg.name.clone(),
        })
    }

    async fn blocking<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Connection<'static>) -> Result<T> + Send + 'static,
    {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let guard = conn
                .lock()
                .map_err(|_| Error::Sql("ODBC接続の状態を取得できません".into()))?;
            f(&guard)
        })
        .await
        .map_err(|_| Error::Sql("ODBC処理を完了できません".into()))?
    }
}

#[async_trait]
impl Driver for OdbcDriver {
    async fn access_index_keys(
        &mut self,
        table: &str,
    ) -> Result<Option<Vec<(String, String, u32)>>> {
        let Some(metadata) = self.access_metadata.clone() else {
            return Ok(None);
        };
        let table = table.to_owned();
        Ok(
            tokio::task::spawn_blocking(move || metadata.index_keys(&table))
                .await
                .ok()
                .flatten(),
        )
    }

    #[cfg(feature = "sqlite")]
    async fn stage_table(
        &mut self,
        source: &str,
        table: &str,
        staging: &mut crate::federated::Staging,
        cancellation: Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<()> {
        if !self.access_driver {
            return Err(Error::Unsupported(
                "このODBC接続の結合用取込は未対応です".into(),
            ));
        }
        let conn = self.conn.clone();
        let native = staging.native_parts(source, table);
        if native.len() != 1 {
            return Err(Error::Unsupported("Access has no schema namespace".into()));
        }
        let table_name = native[0].clone();
        let (send, mut receive) = tokio::sync::mpsc::channel(2);
        let worker = tokio::task::spawn_blocking(move || {
            let connection = conn
                .lock()
                .map_err(|_| Error::Sql("ODBC接続の状態を取得できません".into()))?;
            query::stage_access(&connection, &table_name, send, cancellation)
        });
        let mut setup = false;
        let mut failure = None;
        while let Some(message) = receive.recv().await {
            let result = match message {
                query::StageMessage::Columns(columns, affinities) if !setup => {
                    setup = true;
                    staging
                        .add_table_with_affinities(source, table, &columns, &affinities)
                        .await
                }
                query::StageMessage::Row(values) if setup => {
                    staging.push_row(source, table, &values).await
                }
                _ => Err(Error::Sql("ODBC取込の順序が不正です".into())),
            };
            if let Err(error) = result {
                failure = Some(error);
                break;
            }
        }
        drop(receive);
        let worker_result = worker
            .await
            .map_err(|_| Error::Sql("ODBC取込処理を完了できません".into()))?;
        if let Some(error) = failure {
            return Err(error);
        }
        worker_result?;
        if !setup {
            return Err(Error::Sql("ODBCの列情報を取得できません".into()));
        }
        staging.seal_table(source, table)
    }
    async fn execute(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        let read_only_safe = if self.access_driver {
            sqlutil::is_read_only_safe_masked(&sqlutil::mask_access(sql))
        } else {
            sqlutil::is_read_only_safe(sql)
        };
        if self.read_only && !read_only_safe {
            return Err(Error::Sql(
                "読み取り専用接続のため、更新系SQLは実行できません。".into(),
            ));
        }
        let sql = if self.access_driver {
            sqlutil::strip_access_comments(sql)
        } else {
            sql.to_owned()
        };
        let args = args.to_vec();
        let access_driver = self.access_driver;
        let mut result = self
            .blocking(move |conn| query::execute(conn, &sql, &args, max_rows, access_driver))
            .await?;
        warn_unverified_oracle_result(&mut result, self.oracle_driver);
        Ok(result)
    }
    fn placeholder_style(&self) -> Placeholder {
        Placeholder::Question
    }
    async fn begin(&mut self) -> Result<()> {
        self.blocking(|conn| {
            conn.set_autocommit(false)
                .map_err(|_| Error::Transaction("ODBCトランザクションを開始できません".into()))
        })
        .await
    }
    async fn commit(&mut self) -> Result<()> {
        self.blocking(|conn| {
            conn.commit()
                .map_err(|_| Error::Transaction("ODBCのコミット結果を確認できません。DB側の状態を確認してください".into()))?;
            conn.set_autocommit(true)
                .map_err(|_| Error::Transaction("コミットは応答されましたが、ODBCの自動コミット設定を復元できません。接続状態を確認してください".into()))
        })
        .await
    }
    async fn rollback(&mut self) -> Result<()> {
        self.blocking(|conn| {
            conn.rollback()
                .map_err(|_| Error::Transaction("ODBCのロールバック結果を確認できません。DB側の状態を確認してください".into()))?;
            conn.set_autocommit(true)
                .map_err(|_| Error::Transaction("ロールバックは応答されましたが、ODBCの自動コミット設定を復元できません。接続状態を確認してください".into()))
        })
        .await
    }
    async fn list_children(&mut self, path: &[String]) -> Result<Vec<Node>> {
        let name = self.name.clone();
        let path = path.to_vec();
        let access_metadata = self.access_metadata.clone();
        let oracle_driver = self.oracle_driver;
        let default_schema = self.default_schema.clone();
        self.blocking(move |conn| {
            catalog::list_children(conn, &name, &path, access_metadata.as_ref(), oracle_driver, default_schema.as_deref())
        })
        .await
    }
    async fn schema(&mut self) -> Result<Schema> {
        let oracle = self.oracle_driver;
        let default_schema = self.default_schema.clone();
        self.blocking(move |conn| catalog::schema(conn, oracle, default_schema.as_deref()))
            .await
    }
    async fn ping(&mut self) -> Result<()> {
        let sql = if self.oracle_driver {
            "SELECT 1 FROM DUAL"
        } else {
            "SELECT 1"
        };
        self.blocking(move |conn| {
            conn.execute(sql, (), None)
                .map_err(|_| Error::Sql("ODBC接続の確認に失敗しました".into()))?;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_query_warning_prevents_unverified_comparison() {
        let mut result = QueryResult {
            columns: vec!["payload".into()],
            rows: vec![vec![crate::Value::Text("x".into())]],
            ..Default::default()
        };
        warn_unverified_oracle_result(&mut result, true);
        assert!(result
            .warnings
            .iter()
            .any(|w| w == crate::types::ORACLE_WORKER_TEXT_WARNING));
        assert!(crate::comparison::compare(&result, &result, &[0]).is_err());
        let mut access = QueryResult {
            columns: vec!["payload".into()],
            ..Default::default()
        };
        warn_unverified_oracle_result(&mut access, false);
        assert!(access.warnings.is_empty());
        let mut mutation = QueryResult::default();
        warn_unverified_oracle_result(&mut mutation, true);
        assert!(mutation.warnings.is_empty());
    }

    #[test]
    fn structured_oracle_tns_is_resolved_at_connect_without_custom_attributes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tnsnames.ora");
        std::fs::write(&path, "TEST=(DESCRIPTION=(ADDRESS=(PROTOCOL=TCP)(HOST=example)(PORT=1521))(CONNECT_DATA=(SERVICE_NAME=demo)))").unwrap();
        let mut config = cfg(&format!("Driver={{Oracle in instantclient_23_26}};DBQ={{TEST}};SAFESQL_MODE={{oracle-tns}};SAFESQL_TNS_FILE={{{}}};", path.display()));
        config.user = "test_user".into();
        config.password = Some("example123".into());
        let value = connection_string(&config).unwrap();
        assert!(value.contains("DBQ=(DESCRIPTION="));
        assert!(!value.contains("SAFESQL_"));
        std::fs::write(&path, "TEST=(DESCRIPTION=(ADDRESS=(HOST=updated)))").unwrap();
        assert!(connection_string(&config).unwrap().contains("HOST=updated"));
        let error = connection_string(&cfg(&format!("Driver={{Oracle driver}};DBQ={{MISSING}};SAFESQL_MODE={{oracle-tns}};SAFESQL_TNS_FILE={{{}}};", path.display()))).unwrap_err().to_string();
        assert!(!error.contains(&path.display().to_string()));
        assert!(error.contains("接続名が見つかりません"));
    }

    #[test]
    fn oracle_driver_uses_safe_unbraced_connection_values() {
        let mut config = cfg("Driver={Oracle in instantclient_23_26};DBQ={//127.0.0.1:1521/FREEPDB1};SAFESQL_MODE={oracle-direct};");
        config.user = "test_user".into();
        config.password = Some("example123".into());
        let value = connection_string(&config).unwrap();
        assert!(value.contains("DBQ=//127.0.0.1:1521/FREEPDB1;"));
        assert!(value.contains("UID=test_user;PWD=example123;"));
        for password in ["a;b", "a{b", "a}b", " leading", "x\ny"] {
            config.password = Some(password.into());
            let error = connection_string(&config).unwrap_err().to_string();
            assert!(!error.contains(password));
        }
        config.password = Some("example123".into());
        config.user = "unsafe;name".into();
        assert!(connection_string(&config).is_err());
    }

    #[test]
    fn structured_access_rejects_paths_the_driver_cannot_safely_parse() {
        let c = cfg("Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ={C:\\data;unexpected.accdb};SAFESQL_MODE={access};");
        assert!(connection_string(&c).is_err());
    }

    #[tokio::test]
    #[ignore = "専用AccessテストファイルとACE OLE DBが必要"]
    async fn access_metadata_failure_and_recovery_are_visible() {
        let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").expect("専用Accessファイルが必要");
        let mut config = cfg(&format!(
            "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
        ));
        config.user.clear();
        config.password = None;
        let mut driver = OdbcDriver::connect(&config).await.unwrap();
        let table = format!("safesql_retry_{}", std::process::id());
        driver
            .execute(
                &format!("CREATE TABLE [{table}] (id LONG PRIMARY KEY)"),
                &[],
                10,
            )
            .await
            .unwrap();
        let working = driver.access_metadata.clone();
        let missing = cfg("Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=C:\\VeqSQL-missing-test-db\\none.accdb;");
        driver.access_metadata = access_metadata::AccessMetadata::from_config(&missing);
        let failed = driver.list_children(&["db:t".into()]).await.unwrap();
        assert!(failed.iter().any(|node| node.key == "folder:indexes"
            && !node.expandable
            && node.label.contains("取得できません")));
        let column_path = vec![
            "db:t".into(),
            "folder:tables".into(),
            format!("table:{table}"),
        ];
        let failed_columns = driver.list_children(&column_path).await.unwrap();
        assert!(failed_columns.iter().any(|node| node.label == "id"
            && !node.pk
            && node.pk_info_unavailable
            && node
                .comment
                .as_deref()
                .unwrap_or_default()
                .contains("主キー情報は取得できません")));
        driver.access_metadata = working;
        let recovered = driver.list_children(&["db:t".into()]).await.unwrap();
        let recovered_columns = driver.list_children(&column_path).await.unwrap();
        driver
            .execute(&format!("DROP TABLE [{table}]"), &[], 10)
            .await
            .unwrap();
        assert!(recovered
            .iter()
            .any(|node| node.key == "folder:indexes" && node.expandable));
        assert!(recovered_columns
            .iter()
            .any(|node| node.label == "id" && node.pk && !node.pk_info_unavailable));
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "専用のAccessテストファイルが必要"]
    async fn blocking_odbc_work_does_not_block_async_executor() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").expect("専用Accessファイルが必要");
        let mut config = cfg(&format!(
            "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
        ));
        config.user.clear();
        config.password = None;
        let driver = OdbcDriver::connect(&config).await.unwrap();
        let entered = Arc::new(AtomicBool::new(false));
        let signal = entered.clone();
        let (release, wait) = std::sync::mpsc::channel();
        let job = tokio::spawn(async move {
            driver
                .blocking(move |_| {
                    signal.store(true, Ordering::Release);
                    wait.recv_timeout(Duration::from_secs(5))
                        .map_err(|_| Error::Sql("テスト待機がタイムアウトしました".into()))?;
                    Ok(())
                })
                .await
        });
        let deadline = Instant::now() + Duration::from_secs(3);
        while !entered.load(Ordering::Acquire) && Instant::now() < deadline {
            tokio::task::yield_now().await;
        }
        assert!(
            entered.load(Ordering::Acquire),
            "ODBC処理中も実行可能であること"
        );
        release.send(()).unwrap();
        job.await.unwrap().unwrap();
    }
    fn cfg(conn: &str) -> ConnConfig {
        ConnConfig {
            id: "t".into(),
            name: "t".into(),
            kind: crate::config::DbKind::Odbc,
            host: String::new(),
            port: None,
            database: String::new(),
            user: "user}x".into(),
            odbc_conn_str: conn.into(),
            read_only: false,
            ssl_mode: None,
            ssl_root_cert: None, default_schema: None,
            password: Some("test};value".into()),
        }
    }
    #[test]
    fn connection_attributes_handle_braces_and_semicolons() {
        let a = attributes("Driver={example;driver};UID={x}}y};Pwd={a;b};Other=x");
        assert_eq!(a.len(), 4);
        assert_eq!(a[1], ("UID", "{x}}y}"));
        assert_eq!(a[2], ("Pwd", "{a;b}"));
    }
    #[test]
    fn credentials_are_escaped_and_existing_attributes_are_respected() {
        let value = connection_string(&cfg("Driver={example};")).unwrap();
        assert!(value.contains("UID={user}}x};"));
        assert!(value.contains("PWD={test}};value};"));
        let value = connection_string(&cfg("Driver={example};UID=old;PWD=old;")).unwrap();
        assert_eq!(
            attributes(&value)
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case("pwd"))
                .count(),
            1
        );
        assert!(!value.contains("test}};value"));
    }
    #[test]
    fn access_password_is_unbraced_and_unsafe_attributes_are_rejected() {
        let mut config = cfg("Driver={Microsoft Access Driver (*.mdb, *.accdb)};");
        config.password = Some("example123".into());
        assert!(connection_string(&config)
            .unwrap()
            .contains("PWD=example123;"));
        for password in ["a;b", "a{b", "a}b", " leading", "trailing "] {
            config.password = Some(password.into());
            let error = connection_string(&config).unwrap_err().to_string();
            assert!(!error.contains(password));
        }
    }
    #[test]
    fn missing_driver_error_does_not_expose_password() {
        let error = connection_string(&cfg("DBQ=example;"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("ドライバー"));
        assert!(!error.contains("test};value"));
    }
    #[test]
    fn unknown_driver_lists_installed_drivers_without_connection_secrets() {
        let config = cfg("Driver={VeqSQL nonexistent driver 8FDC42};DBQ=private-location;");
        let error = match OdbcDriver::connect_blocking(&config) {
            Ok(_) => panic!("存在しないドライバーへの接続が成功しました"),
            Err(error) => error.to_string(),
        };
        let drivers = odbc_api::environment().unwrap().drivers().unwrap();
        assert!(error.contains("利用可能なドライバー"));
        for driver in drivers {
            assert!(error.contains(&driver.description));
        }
        assert!(!error.contains("private-location"));
        assert!(!error.contains(config.password.as_deref().unwrap()));
    }
}
