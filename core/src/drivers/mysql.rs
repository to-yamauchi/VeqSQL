//! MySQLおよびMariaDB向けの接続。
use crate::{
    config::{ConnConfig, SslMode, TlsState, TLS_CA_ERROR, TLS_VERIFY_ERROR},
    drivers::Driver,
    error::{Error, Result},
    sqlutil::{self, Placeholder},
    types::{
        clip, BindValue, Node, NodeKind, QueryResult, ResultBudget, Schema, Value, MAX_RESULT_BYTES,
    },
};
use async_trait::async_trait;
use futures_util::TryStreamExt;
use sqlx::{
    mysql::{MySqlConnectOptions, MySqlConnection, MySqlRow, MySqlSslMode},
    Column, Connection, Executor, Row, Statement, TypeInfo, ValueRef,
};

/// MySQLの物理接続を1本保持する。
pub struct MysqlDriver {
    conn: MySqlConnection,
    tls_state: TlsState,
    mariadb: bool,
    read_only: bool,
    truncated_stream: bool,
}
impl MysqlDriver {
    /// 接続設定からMySQLまたはMariaDBへ接続する。
    pub async fn connect(cfg: &ConnConfig) -> Result<Self> {
        let mode = cfg.effective_ssl_mode();
        let ca = cfg.tls_ca()?;
        let mut options = MySqlConnectOptions::new()
            .host(if cfg.host.is_empty() {
                "localhost"
            } else {
                &cfg.host
            })
            .port(cfg.port.unwrap_or(3306))
            .username(&cfg.user)
            .charset("utf8mb4")
            .ssl_mode(match mode {
                SslMode::Disable => MySqlSslMode::Disabled,
                SslMode::Prefer => MySqlSslMode::Preferred,
                SslMode::Require => MySqlSslMode::Required,
                SslMode::VerifyCa => MySqlSslMode::VerifyCa,
                SslMode::VerifyFull => MySqlSslMode::VerifyIdentity,
            });
        if let Some(ca) = ca {
            options = options.ssl_ca(ca);
        }
        if !cfg.database.is_empty() {
            options = options.database(&cfg.database);
        }
        if let Some(password) = cfg
            .password
            .as_deref()
            .filter(|password| !password.is_empty())
        {
            options = options.password(password);
        }
        let mut conn = MySqlConnection::connect_with(&options).await.map_err(|e| {
            Error::Connect(match e {
                sqlx::Error::Io(_) if ca.is_some_and(|path| std::fs::File::open(path).is_err()) => {
                    TLS_CA_ERROR.into()
                }
                sqlx::Error::Tls(_) => TLS_VERIFY_ERROR.into(),
                sqlx::Error::Io(ref io)
                    if mode != SslMode::Disable && io.kind() == std::io::ErrorKind::InvalidData =>
                {
                    TLS_VERIFY_ERROR.into()
                }
                _ => "MySQL／MariaDBに接続できません。接続先と認証情報を確認してください。".into(),
            })
        })?;
        conn.execute("SET SESSION sql_mode = CONCAT(@@sql_mode, ',STRICT_TRANS_TABLES')")
            .await
            .map_err(|e| Error::Connect(format!("MySQLのセッション設定に失敗しました: {e}")))?;
        if cfg.read_only {
            conn.execute("SET SESSION TRANSACTION READ ONLY")
                .await
                .map_err(|e| Error::Connect(format!("読み取り専用の設定に失敗しました: {e}")))?;
        }
        let version: String = sqlx::query_scalar("SELECT VERSION()")
            .fetch_one(&mut conn)
            .await
            .map_err(|e| Error::Connect(format!("MySQLのバージョンを取得できません: {e}")))?;
        let mariadb = version.to_ascii_lowercase().contains("mariadb");
        let encrypted = sqlx::query("SHOW SESSION STATUS LIKE 'Ssl_cipher'")
            .fetch_optional(&mut conn)
            .await
            .ok()
            .flatten()
            .and_then(|row| row.try_get::<String, _>(1).ok())
            .map(|cipher| !cipher.is_empty());
        Ok(Self {
            conn,
            tls_state: TlsState::observed(encrypted, mode),
            mariadb,
            read_only: cfg.read_only,
            truncated_stream: false,
        })
    }
}

fn bind<'q>(
    q: sqlx::query::Query<'q, sqlx::MySql, sqlx::mysql::MySqlArguments>,
    arg: &BindValue,
) -> sqlx::query::Query<'q, sqlx::MySql, sqlx::mysql::MySqlArguments> {
    match arg {
        BindValue::Null => q.bind(Option::<String>::None),
        BindValue::Bool(v) => q.bind(*v),
        BindValue::Int(v) => q.bind(*v),
        BindValue::Float(v) => q.bind(*v),
        BindValue::Text(v) => q.bind(v.clone()),
        BindValue::Date(v) => q.bind(*v),
        BindValue::Datetime(v) => q.bind(*v),
    }
}

fn cell(row: &MySqlRow, i: usize, binary: bool) -> Result<Value> {
    let raw = row.try_get_raw(i)?;
    let ty = raw.type_info();
    let name = ty.name();
    // SQLxはゼロ日時をis_nullで真と判定するため、実際のNULLは生データで区別する。
    if matches!(name, "DATE" | "DATETIME" | "TIMESTAMP") {
        let bytes = match row.try_get_unchecked::<&[u8], _>(i) {
            Ok(bytes) => bytes,
            Err(_) if raw.is_null() => return Ok(Value::Null),
            Err(e) => return Err(e.into()),
        };
        if !binary {
            return Ok(Value::Text(clip(
                String::from_utf8_lossy(bytes).into_owned(),
            )));
        }
        let len = bytes.first().copied().unwrap_or(0);
        if len == 0 {
            return Ok(Value::Text(if name == "DATE" {
                "0000-00-00".into()
            } else {
                "0000-00-00 00:00:00".into()
            }));
        }
        let (Some(y0), Some(y1), Some(month), Some(day)) =
            (bytes.get(1), bytes.get(2), bytes.get(3), bytes.get(4))
        else {
            return Err(Error::Sql("MySQLの日時データが不正です".into()));
        };
        let year = u16::from_le_bytes([*y0, *y1]);
        let mut s = format!("{year:04}-{month:02}-{day:02}");
        if name != "DATE" {
            let h = bytes.get(5).copied().unwrap_or(0);
            let m = bytes.get(6).copied().unwrap_or(0);
            let sec = bytes.get(7).copied().unwrap_or(0);
            s.push_str(&format!(" {h:02}:{m:02}:{sec:02}"));
            if len > 7 {
                let (Some(a), Some(b), Some(c), Some(d)) =
                    (bytes.get(8), bytes.get(9), bytes.get(10), bytes.get(11))
                else {
                    return Err(Error::Sql("MySQLの日時データが不正です".into()));
                };
                let micros = u32::from_le_bytes([*a, *b, *c, *d]);
                s.push_str(&format!(".{micros:06}"));
            }
        }
        return Ok(Value::Text(s));
    }
    if raw.is_null() {
        return Ok(Value::Null);
    }
    Ok(match name {
        "BOOLEAN" => Value::Bool(row.try_get_unchecked::<i8, _>(i)? != 0),
        "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" => {
            Value::Int(row.try_get::<i64, _>(i)?)
        }
        "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "MEDIUMINT UNSIGNED" | "INT UNSIGNED"
        | "BIGINT UNSIGNED" => {
            let n = row.try_get::<u64, _>(i)?;
            match i64::try_from(n) {
                Ok(v) => Value::Int(v),
                Err(_) => Value::Text(n.to_string()),
            }
        }
        "FLOAT" => Value::Float(row.try_get::<f32, _>(i)? as f64),
        "DOUBLE" => Value::Float(row.try_get::<f64, _>(i)?),
        "DECIMAL" => Value::Text(clip(row.try_get_unchecked::<String, _>(i)?)),
        "YEAR" => Value::Text(row.try_get_unchecked::<u16, _>(i)?.to_string()),
        "TIME" => Value::Text(
            row.try_get::<sqlx::mysql::types::MySqlTime, _>(i)?
                .to_string(),
        ),
        "BINARY" | "VARBINARY" | "TINYBLOB" | "BLOB" | "MEDIUMBLOB" | "LONGBLOB" | "BIT"
        | "GEOMETRY" => Value::Bytes(row.try_get_unchecked::<&[u8], _>(i)?.len()),
        "JSON" => {
            let value = row.try_get::<sqlx::types::Json<serde_json::Value>, _>(i)?;
            Value::Text(clip(value.0.to_string()))
        }
        _ => Value::Text(clip(row.try_get_unchecked::<String, _>(i)?)),
    })
}

#[async_trait]
impl Driver for MysqlDriver {
    fn tls_state(&self) -> TlsState {
        self.tls_state
    }
    async fn write_column_types(&mut self, parts: &[String]) -> Result<Vec<(String, String)>> {
        if parts.is_empty() || parts.len() > 2 {
            return Err(Error::Sql("MySQLの修飾名が不正です".into()));
        }
        let table = parts
            .iter()
            .map(|p| crate::result_apply::quote(crate::DbKind::Mysql, p))
            .collect::<Result<Vec<_>>>()?
            .join(".");
        let rows = sqlx::query(&format!("SHOW COLUMNS FROM {table}"))
            .fetch_all(&mut self.conn)
            .await?;
        rows.iter()
            .map(|r| {
                Ok((
                    r.try_get_unchecked::<String, _>("Field")?,
                    r.try_get_unchecked::<String, _>("Type")?,
                ))
            })
            .collect()
    }
    async fn write_primary_keys(&mut self, parts: &[String]) -> Result<Vec<String>> {
        if parts.is_empty() || parts.len() > 2 {
            return Err(Error::Sql("MySQLの修飾名が不正です".into()));
        }
        let table = parts
            .iter()
            .map(|p| crate::result_apply::quote(crate::DbKind::Mysql, p))
            .collect::<Result<Vec<_>>>()?
            .join(".");
        let rows = sqlx::query(&format!("SHOW KEYS FROM {table} WHERE Key_name='PRIMARY'"))
            .fetch_all(&mut self.conn)
            .await?;
        let mut keys = rows
            .iter()
            .map(|r| {
                Ok((
                    r.try_get_unchecked::<u64, _>("Seq_in_index")?,
                    r.try_get_unchecked::<String, _>("Column_name")?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        keys.sort_by_key(|k| k.0);
        Ok(keys.into_iter().map(|k| k.1).collect())
    }
    #[cfg(feature = "sqlite")]
    async fn stage_table(
        &mut self,
        source: &str,
        table: &str,
        staging: &mut crate::federated::Staging,
        cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<()> {
        use crate::federated::{SqliteAffinity, StagedValue};
        use std::sync::atomic::Ordering;
        if table.is_empty() || table.contains('\0') {
            return Err(Error::Sql("テーブル名が不正です".into()));
        }
        if self.truncated_stream {
            return Err(Error::Sql("接続のストリーム状態を確認してください".into()));
        }
        let query = staging.source_sql(source, table, crate::DbKind::Mysql)?;
        let prepared = self.conn.prepare(&query).await?;
        let names = prepared
            .columns()
            .iter()
            .map(|c| c.name().to_owned())
            .collect::<Vec<_>>();
        let types = prepared
            .columns()
            .iter()
            .map(|c| c.type_info().name().to_owned())
            .collect::<Vec<_>>();
        let affinities = types
            .iter()
            .map(|name| match name.as_str() {
                "BOOLEAN" | "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT"
                | "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "MEDIUMINT UNSIGNED"
                | "INT UNSIGNED" => Ok(SqliteAffinity::Integer),
                "FLOAT" | "DOUBLE" => Ok(SqliteAffinity::Real),
                "BLOB" | "TINYBLOB" | "MEDIUMBLOB" | "LONGBLOB" | "BINARY" | "VARBINARY" => {
                    Ok(SqliteAffinity::Blob)
                }
                "CHAR" | "VARCHAR" | "TEXT" | "TINYTEXT" | "MEDIUMTEXT" | "LONGTEXT" | "ENUM"
                | "SET" | "JSON" | "DECIMAL" | "BIGINT UNSIGNED" | "DATE" | "DATETIME"
                | "TIMESTAMP" | "TIME" | "YEAR" => Ok(SqliteAffinity::Text),
                _ => Err(Error::Unsupported(format!(
                    "MySQL型 {name} の結合には対応していません"
                ))),
            })
            .collect::<Result<Vec<_>>>()?;
        drop(prepared);
        staging
            .add_table_with_affinities(source, table, &names, &affinities)
            .await?;
        if types
            .iter()
            .any(|t| t == "DECIMAL" || t == "BIGINT UNSIGNED")
        {
            staging.mark_decimal();
        }
        self.truncated_stream = true;
        let mut rows = sqlx::query(&query).fetch(&mut self.conn);
        while let Some(row) = rows.try_next().await? {
            if cancellation.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let mut values = Vec::with_capacity(types.len());
            for (i, name) in types.iter().enumerate() {
                let raw = row.try_get_raw(i)?;
                // SQLx also considers zero dates null; preserve them through the date decoder.
                if raw.is_null() && !matches!(name.as_str(), "DATE" | "DATETIME" | "TIMESTAMP") {
                    values.push(StagedValue::Null);
                    continue;
                }
                let v = match name.as_str() {
                    "BOOLEAN" => StagedValue::Bool(row.try_get_unchecked::<i8, _>(i)? != 0),
                    "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" => {
                        StagedValue::Int(row.try_get(i)?)
                    }
                    "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "MEDIUMINT UNSIGNED"
                    | "INT UNSIGNED" => {
                        StagedValue::Int(i64::try_from(row.try_get::<u64, _>(i)?).map_err(
                            |_| Error::Sql("接続のストリーム状態を確認してください".into()),
                        )?)
                    }
                    "BIGINT UNSIGNED" => {
                        StagedValue::Decimal(row.try_get::<u64, _>(i)?.to_string())
                    }
                    "FLOAT" => StagedValue::Float(f64::from(row.try_get::<f32, _>(i)?)),
                    "DOUBLE" => StagedValue::Float(row.try_get(i)?),
                    "BLOB" | "TINYBLOB" | "MEDIUMBLOB" | "LONGBLOB" | "BINARY" | "VARBINARY" => {
                        StagedValue::Binary(row.try_get(i)?)
                    }
                    "DECIMAL" => StagedValue::Decimal(row.try_get_unchecked::<String, _>(i)?),
                    "DATE" | "DATETIME" | "TIMESTAMP" | "TIME" | "YEAR" => {
                        match cell(&row, i, true)? {
                            Value::Text(text) => StagedValue::Text(text),
                            Value::Null => StagedValue::Null,
                            _ => {
                                return Err(Error::Sql("日時の取り込み結果を確認できません".into()))
                            }
                        }
                    }
                    _ => StagedValue::Text(row.try_get::<String, _>(i)?),
                };
                values.push(v);
            }
            staging.push_row(source, table, &values).await?;
        }
        drop(rows);
        self.truncated_stream = false;
        if cancellation.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        staging.seal_table(source, table)
    }
    async fn execute(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        if self.read_only && sqlutil::mysql_has_executable_comment(sql) {
            return Err(Error::Sql(
                "読み取り専用接続では実行可能コメントを使用できません。".into(),
            ));
        }
        self.truncated_stream = false;
        let mut out = QueryResult::default();
        let mut budget = ResultBudget::new(MAX_RESULT_BYTES);
        if !sqlutil::is_query(sql) {
            out.affected = if args.is_empty() {
                self.conn.execute(sql).await?.rows_affected()
            } else {
                let mut query = sqlx::query(sql);
                for arg in args {
                    query = bind(query, arg);
                }
                query.execute(&mut self.conn).await?.rows_affected()
            };
            return Ok(out);
        }
        let statement = self.conn.prepare(sql).await?;
        out.columns = statement
            .columns()
            .iter()
            .map(|c| c.name().to_owned())
            .collect();
        if args.is_empty() {
            let mut rows = (&mut self.conn).fetch(sql);
            while let Some(row) = rows.try_next().await? {
                if out.columns.is_empty() {
                    out.columns = row.columns().iter().map(|c| c.name().to_owned()).collect();
                }
                if out.rows.len() >= max_rows {
                    out.truncated = true;
                    self.truncated_stream = true;
                    break;
                }
                let values = (0..row.len())
                    .map(|i| cell(&row, i, false))
                    .collect::<Result<Vec<_>>>()?;
                if !budget.push(&mut out, values) {
                    self.truncated_stream = true;
                    break;
                }
            }
        } else {
            let mut query = sqlx::query(sql);
            for arg in args {
                query = bind(query, arg);
            }
            let mut rows = query.fetch(&mut self.conn);
            while let Some(row) = rows.try_next().await? {
                if out.columns.is_empty() {
                    out.columns = row.columns().iter().map(|c| c.name().to_owned()).collect();
                }
                if out.rows.len() >= max_rows {
                    out.truncated = true;
                    self.truncated_stream = true;
                    break;
                }
                let values = (0..row.len())
                    .map(|i| cell(&row, i, true))
                    .collect::<Result<Vec<_>>>()?;
                if !budget.push(&mut out, values) {
                    self.truncated_stream = true;
                    break;
                }
            }
        }
        out.affected = out.rows.len() as u64;
        Ok(out)
    }
    fn placeholder_style(&self) -> Placeholder {
        Placeholder::Question
    }
    async fn begin(&mut self) -> Result<()> {
        self.truncated_stream = false;
        self.conn.execute("START TRANSACTION").await?;
        Ok(())
    }
    async fn commit(&mut self) -> Result<()> {
        self.truncated_stream = false;
        self.conn.execute("COMMIT").await?;
        Ok(())
    }
    async fn rollback(&mut self) -> Result<()> {
        self.truncated_stream = false;
        self.conn.execute("ROLLBACK").await?;
        Ok(())
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        if self.truncated_stream {
            return Err(Error::Transaction(
                "取得上限で結果を中断したため、トランザクション状態を確認できません".into(),
            ));
        }
        if !self.mariadb {
            self.conn.execute("SELECT 1").await?;
            return Ok(Some(self.conn.in_transaction()));
        }
        let active: i64 = sqlx::query_scalar("SELECT CAST(@@session.in_transaction AS SIGNED)")
            .fetch_one(&mut self.conn)
            .await?;
        Ok(Some(active != 0))
    }
    async fn ping(&mut self) -> Result<()> {
        self.conn.ping().await?;
        Ok(())
    }
    async fn list_children(&mut self, path: &[String]) -> Result<Vec<Node>> {
        if path.is_empty() {
            let rows = sqlx::query("SELECT schema_name FROM information_schema.schemata WHERE schema_name NOT IN ('information_schema','mysql','performance_schema','sys') ORDER BY (schema_name = DATABASE()) DESC, schema_name")
                .fetch_all(&mut self.conn).await?;
            return rows
                .iter()
                // MySQL 8.4.13 は schema_name を VARBINARY と報告する。
                // 値はUTF-8識別子としてデコードし、不正なUTF-8はエラーにする。
                .map(|r| {
                    Ok(Node::new(
                        NodeKind::Db,
                        &r.try_get_unchecked::<String, _>(0)?,
                        true,
                    ))
                })
                .collect();
        }
        let Some(db) = path.first().and_then(|p| p.strip_prefix("db:")) else {
            return Ok(vec![]);
        };
        if ["information_schema", "mysql", "performance_schema", "sys"]
            .iter()
            .any(|s| s.eq_ignore_ascii_case(db))
        {
            return Ok(vec![]);
        }
        if path.len() == 1 {
            let counts = sqlx::query("SELECT 'tables' AS kind, COUNT(*) AS n FROM information_schema.tables WHERE table_schema = ? AND table_type = 'BASE TABLE' UNION ALL SELECT 'views', COUNT(*) FROM information_schema.tables WHERE table_schema = ? AND table_type = 'VIEW' UNION ALL SELECT 'procs', COUNT(*) FROM information_schema.routines WHERE routine_schema = ? AND routine_type = 'PROCEDURE' UNION ALL SELECT 'funcs', COUNT(*) FROM information_schema.routines WHERE routine_schema = ? AND routine_type = 'FUNCTION' UNION ALL SELECT 'indexes', COUNT(DISTINCT index_name) FROM information_schema.statistics WHERE table_schema = ?")
                .bind(db).bind(db).bind(db).bind(db).bind(db).fetch_all(&mut self.conn).await?;
            let counts: std::collections::HashMap<String, i64> = counts
                .iter()
                .map(|row| Ok((row.try_get_unchecked(0)?, row.try_get_unchecked(1)?)))
                .collect::<std::result::Result<_, sqlx::Error>>()?;
            let mut result = Vec::new();
            for (key, label) in [
                ("tables", "テーブル"),
                ("views", "ビュー"),
                ("procs", "プロシージャ"),
                ("funcs", "関数"),
                ("indexes", "インデックス"),
            ] {
                let count = counts.get(key).copied().unwrap_or(0);
                if key == "tables" || count > 0 {
                    let mut n = Node::new(NodeKind::Folder, key, true);
                    n.label = label.into();
                    n.count = Some(count as u64);
                    result.push(n);
                }
            }
            return Ok(result);
        }
        if path.len() == 2 {
            let (sql, kind, expandable) = match path.get(1).map(String::as_str) {
                Some("folder:tables") => ("SELECT table_name, table_comment FROM information_schema.tables WHERE table_schema = ? AND table_type = 'BASE TABLE' ORDER BY table_name", NodeKind::Table, true),
                Some("folder:views") => ("SELECT table_name, table_comment FROM information_schema.tables WHERE table_schema = ? AND table_type = 'VIEW' ORDER BY table_name", NodeKind::View, true),
                Some("folder:procs") => ("SELECT routine_name, '' FROM information_schema.routines WHERE routine_schema = ? AND routine_type = 'PROCEDURE' ORDER BY routine_name", NodeKind::Proc, false),
                Some("folder:funcs") => ("SELECT routine_name, '' FROM information_schema.routines WHERE routine_schema = ? AND routine_type = 'FUNCTION' ORDER BY routine_name", NodeKind::Func, false),
                Some("folder:indexes") => ("SELECT DISTINCT index_name, '' FROM information_schema.statistics WHERE table_schema = ? ORDER BY index_name", NodeKind::Index, false),
                _ => return Ok(vec![]),
            };
            let rows = sqlx::query(sql).bind(db).fetch_all(&mut self.conn).await?;
            return rows
                .iter()
                .map(|r| {
                    let mut n = Node::new(kind, &r.try_get_unchecked::<String, _>(0)?, expandable);
                    let comment: String = r.try_get_unchecked(1)?;
                    if !comment.is_empty() {
                        n.sub = Some(comment.clone());
                        n.comment = Some(comment);
                    }
                    Ok(n)
                })
                .collect();
        }
        if path.len() == 3 {
            let Some(table) = path
                .get(2)
                .and_then(|p| p.strip_prefix("table:").or_else(|| p.strip_prefix("view:")))
            else {
                return Ok(vec![]);
            };
            let rows = sqlx::query("SELECT c.column_name, c.column_type, c.column_comment, c.column_key, (SELECT CAST(s.seq_in_index AS UNSIGNED) FROM information_schema.statistics s WHERE s.table_schema=c.table_schema AND s.table_name=c.table_name AND s.column_name=c.column_name AND s.index_name='PRIMARY' LIMIT 1) FROM information_schema.columns c WHERE c.table_schema = ? AND c.table_name = ? ORDER BY c.ordinal_position").bind(db).bind(table).fetch_all(&mut self.conn).await?;
            return rows
                .iter()
                .map(|r| {
                    let mut n = Node::new(
                        NodeKind::Column,
                        &r.try_get_unchecked::<String, _>(0)?,
                        false,
                    );
                    // MySQL 8.4 は information_schema.column_type を BLOB と
                    // 報告することがあるが、値そのものは型名の UTF-8 テキスト。
                    let ty: String = r.try_get_unchecked(1)?;
                    let comment: String = r.try_get_unchecked(2)?;
                    n.sub = Some(ty.clone());
                    n.comment = Some(if comment.is_empty() {
                        ty
                    } else {
                        format!("{comment}（{ty}）")
                    });
                    n.pk = r.try_get_unchecked::<String, _>(3)? == "PRI";
                    n.pk_position = r
                        .try_get_unchecked::<Option<u64>, _>(4)?
                        .and_then(|p| u32::try_from(p).ok())
                        .filter(|p| *p > 0);
                    Ok(n)
                })
                .collect();
        }
        Ok(vec![])
    }
    async fn schema(&mut self) -> Result<Schema> {
        let mut rows = sqlx::query("SELECT t.table_name, c.column_name FROM information_schema.tables t LEFT JOIN information_schema.columns c ON c.table_schema = t.table_schema AND c.table_name = t.table_name WHERE t.table_schema = DATABASE() AND t.table_type IN ('BASE TABLE','VIEW') ORDER BY t.table_name, c.ordinal_position").fetch(&mut self.conn);
        let mut schema = Schema::default();
        let mut columns = 0usize;
        while let Some(row) = rows.try_next().await? {
            let table: String = row.try_get_unchecked(0)?;
            if schema.tables.last().map(|t| t.0.as_str()) != Some(table.as_str()) {
                if schema.tables.len() >= 5000 {
                    break;
                }
                schema.tables.push((table, Vec::new()));
            }
            if let Some(column) = row.try_get_unchecked::<Option<String>, _>(1)? {
                if columns >= 100_000 {
                    break;
                }
                if let Some(table) = schema.tables.last_mut() {
                    table.1.push(column);
                    columns += 1;
                }
            }
        }
        Ok(schema)
    }
}
