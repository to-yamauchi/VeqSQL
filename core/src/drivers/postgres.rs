//! PostgreSQL向けドライバー。
mod catalog;

use crate::{
    config::{ConnConfig, SslMode, TlsState, TLS_CA_ERROR, TLS_VERIFY_ERROR},
    drivers::Driver,
    error::{Error, Result, PG_TX_ABORTED},
    sqlutil::{self, Placeholder},
    types::{clip, BindValue, Node, QueryResult, ResultBudget, Schema, Value, MAX_RESULT_BYTES},
};
use async_trait::async_trait;
use futures_util::TryStreamExt;
use sqlx::{
    postgres::{PgConnectOptions, PgConnection, PgRow, PgSslMode, PgValueFormat},
    Column, Connection, Executor, Row, Statement, TypeInfo, ValueRef,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// 停止後の接続は結果不明として再接続まで使わない。
pub struct PgCancellation {
    handle: sqlx::postgres::PgCancelHandle,
    uncertain: Arc<AtomicBool>,
}
impl PgCancellation {
    pub async fn request(&self) -> bool {
        self.uncertain.store(true, Ordering::Release);
        matches!(
            tokio::time::timeout(std::time::Duration::from_secs(5), self.handle.request()).await,
            Ok(Ok(()))
        )
    }
}

/// PostgreSQLの物理接続を1本保持する。
pub struct PostgresDriver {
    conn: PgConnection,
    tls_state: TlsState,
    read_only: bool,
    truncated_stream: bool,
    cancellation: Arc<AtomicBool>,
    uncertain: Arc<AtomicBool>,
}
impl PostgresDriver {
    /// 設定からPostgreSQLに接続する。
    pub async fn connect(cfg: &ConnConfig) -> Result<Self> {
        let mode = cfg.effective_ssl_mode();
        let ca = cfg.tls_ca()?;
        let mut options = PgConnectOptions::new()
            .host(if cfg.host.is_empty() {
                "localhost"
            } else {
                &cfg.host
            })
            .port(cfg.port.unwrap_or(5432))
            .username(&cfg.user)
            .ssl_mode(match mode {
                SslMode::Disable => PgSslMode::Disable,
                SslMode::Prefer => PgSslMode::Prefer,
                SslMode::Require => PgSslMode::Require,
                SslMode::VerifyCa => PgSslMode::VerifyCa,
                SslMode::VerifyFull => PgSslMode::VerifyFull,
            });
        if let Some(ca) = ca {
            options = options.ssl_root_cert(ca);
        }
        if !cfg.database.is_empty() {
            options = options.database(&cfg.database);
        }
        if let Some(password) = &cfg.password {
            options = options.password(password);
        }
        let mut conn = PgConnection::connect_with(&options).await.map_err(|e| {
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
                _ => "PostgreSQLに接続できません。接続先と認証情報を確認してください。".into(),
            })
        })?;
        conn.execute("SET application_name = 'VeqSQL'; SET client_encoding = 'UTF8'; SET bytea_output = 'hex'")
            .await
            .map_err(|e| {
                Error::Connect(format!("PostgreSQLのセッション設定に失敗しました: {e}"))
            })?;
        if let Some(schema) = cfg.default_schema_name()? {
            let usable: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname = $1 AND pg_catalog.has_schema_privilege(oid, 'USAGE'))")
                .bind(schema).fetch_one(&mut conn).await
                .map_err(|_| Error::Connect("Default schema could not be verified".into()))?;
            if !usable { return Err(Error::Connect("Default schema is missing or inaccessible".into())); }
            let path = cfg.quoted_default_schema()?.expect("schema was present");
            sqlx::query("SELECT pg_catalog.set_config('search_path', $1, false)")
                .bind(path).execute(&mut conn).await
                .map_err(|_| Error::Connect("Default schema could not be set".into()))?;
        }
        if cfg.read_only {
            conn.execute("SET default_transaction_read_only = on")
                .await
                .map_err(|e| Error::Connect(format!("読み取り専用の設定に失敗しました: {e}")))?;
        }
        let encrypted = sqlx::query_scalar::<_, bool>(
            "SELECT ssl FROM pg_catalog.pg_stat_ssl WHERE pid = pg_catalog.pg_backend_pid()",
        )
        .fetch_optional(&mut conn)
        .await
        .ok()
        .flatten();
        Ok(Self {
            conn,
            tls_state: TlsState::observed(encrypted, mode),
            read_only: cfg.read_only,
            truncated_stream: false,
            cancellation: Arc::new(AtomicBool::new(false)),
            uncertain: Arc::new(AtomicBool::new(false)),
        })
    }
    fn ensure_usable(&self) -> Result<()> {
        if self.uncertain.load(Ordering::Acquire) {
            Err(Error::Transaction(
                "停止要求後の接続状態が不明です。接続を切断して再接続してください".into(),
            ))
        } else {
            Ok(())
        }
    }
    async fn start_read_only_scope(&mut self) -> Result<bool> {
        self.ensure_usable()?;
        if !self.read_only || self.conn.safesql_transaction_active().await? {
            return Ok(false);
        }
        self.conn.execute("BEGIN READ ONLY").await?;
        Ok(true)
    }
    async fn finish_read_only_scope<T>(&mut self, owned: bool, result: Result<T>) -> Result<T> {
        if owned {
            // Even a successful SELECT can change session defaults through a user function.
            // Roll back the short, app-owned scope; never close a user's manual transaction.
            if self.conn.execute("ROLLBACK").await.is_err() {
                self.uncertain.store(true, Ordering::Release);
                return Err(Error::Transaction(
                    "読み取り専用SQLの後処理を確認できません。接続し直してください".into(),
                ));
            }
            self.truncated_stream = false;
        }
        result
    }
    async fn restore_read_only_default(&mut self) -> Result<()> {
        if self.read_only
            && self
                .conn
                .execute("SET default_transaction_read_only = on")
                .await
                .is_err()
        {
            self.uncertain.store(true, Ordering::Release);
            return Err(Error::Transaction(
                "読み取り専用設定の復元を確認できません。接続し直してください".into(),
            ));
        }
        Ok(())
    }
}

fn bind<'q>(
    q: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    arg: &BindValue,
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    match arg {
        BindValue::Null => q.bind(Option::<String>::None),
        BindValue::Bool(v) => q.bind(*v),
        BindValue::Int(v) => q.bind(*v),
        BindValue::Int32(v) => q.bind(*v),
        BindValue::Float(v) => q.bind(*v),
        BindValue::Text(v) => q.bind(v.clone()),
        BindValue::Date(v) => q.bind(*v),
        BindValue::Datetime(v) => q.bind(*v),
    }
}

fn cell(row: &PgRow, i: usize) -> Result<Value> {
    let raw = row.try_get_raw(i)?;
    if raw.is_null() {
        return Ok(Value::Null);
    }
    let ty = raw.type_info();
    let name = ty.name();
    Ok(match name {
        "BOOL" => Value::Bool(row.try_get(i)?),
        "INT2" => Value::Int(i64::from(row.try_get::<i16, _>(i)?)),
        "INT4" => Value::Int(i64::from(row.try_get::<i32, _>(i)?)),
        "INT8" => Value::Int(row.try_get(i)?),
        "FLOAT4" => Value::Float(f64::from(row.try_get::<f32, _>(i)?)),
        "FLOAT8" => Value::Float(row.try_get(i)?),
        "NUMERIC" if raw.format() == PgValueFormat::Text => Value::Text(clip(
            raw.as_str()
                .map_err(|e| Error::Sql(format!("数値の読み取りに失敗しました: {e}")))?
                .to_owned(),
        )),
        "NUMERIC" => {
            let bytes = raw
                .as_bytes()
                .map_err(|e| Error::Sql(format!("数値の読み取りに失敗しました: {e}")))?;
            let (Some(sign_high), Some(sign_low)) = (bytes.get(4), bytes.get(5)) else {
                return Err(Error::Sql("NUMERICの表現が不正です".into()));
            };
            // PostgreSQLのNUMERICは有限数以外を符号フィールドで区別する。
            match u16::from_be_bytes([*sign_high, *sign_low]) {
                0xC000 => return Ok(Value::Text("NaN".into())),
                0xD000 => return Ok(Value::Text("Infinity".into())),
                0xF000 => return Ok(Value::Text("-Infinity".into())),
                _ => {}
            }
            let (Some(high), Some(low)) = (bytes.get(6), bytes.get(7)) else {
                return Err(Error::Sql("NUMERICの表現が不正です".into()));
            };
            let scale = u16::from_be_bytes([*high, *low]);
            let value = row
                .try_get::<sqlx::types::BigDecimal, _>(i)?
                .with_scale(i64::from(scale));
            Value::Text(clip(value.to_string()))
        }
        "BYTEA" => {
            let bytes = raw
                .as_bytes()
                .map_err(|e| Error::Sql(format!("バイナリの読み取りに失敗しました: {e}")))?;
            if raw.format() == PgValueFormat::Text {
                let hex = bytes
                    .strip_prefix(b"\\x")
                    .ok_or_else(|| Error::Sql("BYTEAの表現が不正です".into()))?;
                if hex.len() % 2 != 0 || !hex.iter().all(u8::is_ascii_hexdigit) {
                    return Err(Error::Sql("BYTEAの表現が不正です".into()));
                }
                Value::Bytes(hex.len() / 2)
            } else {
                Value::Bytes(bytes.len())
            }
        }
        "DATE" => Value::Text(row.try_get::<chrono::NaiveDate, _>(i)?.to_string()),
        "TIMESTAMP" => Value::Text(
            row.try_get::<chrono::NaiveDateTime, _>(i)?
                .format("%Y-%m-%d %H:%M:%S%.f")
                .to_string(),
        ),
        "TIMESTAMPTZ" => Value::Text(
            row.try_get::<chrono::DateTime<chrono::Utc>, _>(i)?
                .to_rfc3339(),
        ),
        "TIME" => Value::Text(row.try_get::<chrono::NaiveTime, _>(i)?.to_string()),
        "TIMETZ" => {
            let t = row.try_get::<sqlx::postgres::types::PgTimeTz<chrono::NaiveTime, chrono::FixedOffset>,_>(i)?;
            Value::Text(format!("{}{}", t.time, t.offset))
        }
        "UUID" => Value::Text(row.try_get::<uuid::Uuid, _>(i)?.to_string()),
        "JSON" | "JSONB" => Value::Text(clip(
            row.try_get::<sqlx::types::Json<serde_json::Value>, _>(i)?
                .0
                .to_string(),
        )),
        "TEXT" | "VARCHAR" | "BPCHAR" | "NAME" | "CHAR" => {
            Value::Text(clip(row.try_get_unchecked::<String, _>(i)?))
        }
        _ if raw.format() == PgValueFormat::Text => Value::Text(clip(
            raw.as_str()
                .map_err(|e| Error::Sql(format!("値の読み取りに失敗しました: {e}")))?
                .to_owned(),
        )),
        _ => Value::Text(format!("<{name}>")),
    })
}

#[cfg(feature = "sqlite")]
fn stage_numeric(row: &PgRow, index: usize) -> Result<String> {
    let raw = row.try_get_raw(index)?;
    if raw.format() == PgValueFormat::Text {
        let value = raw
            .as_str()
            .map_err(|e| Error::Sql(format!("数値の読み取りに失敗しました: {e}")))?;
        if matches!(value, "NaN" | "Infinity" | "-Infinity") {
            return Err(Error::Unsupported(
                "有限でないNUMERICは結合用に取り込めません".into(),
            ));
        }
        return Ok(value.to_owned());
    }
    let bytes = raw
        .as_bytes()
        .map_err(|e| Error::Sql(format!("数値の読み取りに失敗しました: {e}")))?;
    let (Some(sign_high), Some(sign_low), Some(scale_high), Some(scale_low)) =
        (bytes.get(4), bytes.get(5), bytes.get(6), bytes.get(7))
    else {
        return Err(Error::Sql("NUMERICの表現が不正です".into()));
    };
    if !matches!(u16::from_be_bytes([*sign_high, *sign_low]), 0x0000 | 0x4000) {
        return Err(Error::Unsupported(
            "有限でないNUMERICは結合用に取り込めません".into(),
        ));
    }
    let scale = u16::from_be_bytes([*scale_high, *scale_low]);
    Ok(row
        .try_get::<sqlx::types::BigDecimal, _>(index)?
        .with_scale(i64::from(scale))
        .to_string())
}

#[async_trait]
impl Driver for PostgresDriver {
    fn tls_state(&self) -> TlsState {
        self.tls_state
    }
    fn postgres_cancellation(&self) -> Option<PgCancellation> {
        self.conn
            .safesql_cancel_handle()
            .map(|handle| PgCancellation {
                handle,
                uncertain: self.uncertain.clone(),
            })
    }
    fn mark_postgres_cancellation_uncertain(&mut self) {
        self.uncertain.store(true, Ordering::Release);
    }
    fn cancellation_flag(&self) -> Option<Arc<AtomicBool>> {
        self.conn
            .safesql_cancel_handle()
            .map(|_| self.cancellation.clone())
    }
    #[cfg(feature = "sqlite")]
    async fn stage_table(
        &mut self,
        source: &str,
        table: &str,
        staging: &mut crate::federated::Staging,
        cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<()> {
        let owned = self.start_read_only_scope().await?;
        let result = async {
            self.ensure_usable()?;
            use crate::federated::{SqliteAffinity, StagedValue};
            use std::sync::atomic::Ordering;

            if table.is_empty() || table.contains('\0') {
                return Err(Error::Sql("表名が不正です".into()));
            }
            if cancellation.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let query = staging.source_sql(source, table, crate::DbKind::Postgres)?;
            let prepared = self.conn.prepare(&query).await?;
            let mut names = Vec::with_capacity(prepared.columns().len());
            let mut types = Vec::with_capacity(prepared.columns().len());
            let mut affinities = Vec::with_capacity(prepared.columns().len());
            for column in prepared.columns() {
                let name = column.type_info().name();
                let affinity = match name {
                    "BOOL" | "INT2" | "INT4" | "INT8" => SqliteAffinity::Integer,
                    "FLOAT4" | "FLOAT8" => SqliteAffinity::Real,
                    "TEXT" | "VARCHAR" | "BPCHAR" | "NAME" | "DATE" | "TIMESTAMP" | "NUMERIC" => {
                        SqliteAffinity::Text
                    }
                    "BYTEA" => SqliteAffinity::Blob,
                    _ => {
                        return Err(Error::Unsupported(format!(
                        "PostgreSQL型 {name} は精度や意味を保持できないため結合用に取り込めません"
                    )))
                    }
                };
                names.push(column.name().to_owned());
                types.push(name.to_owned());
                affinities.push(affinity);
            }
            drop(prepared);
            staging
                .add_table_with_affinities(source, table, &names, &affinities)
                .await?;
            if types.iter().any(|kind| kind == "NUMERIC") {
                staging.mark_decimal();
            }
            if cancellation.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            // A dropped PostgreSQL stream has not necessarily consumed ReadyForQuery.
            // Keep transaction state uncertain until a later operation resynchronizes it.
            self.truncated_stream = true;
            let mut rows = sqlx::query(&query).fetch(&mut self.conn);
            while let Some(row) = rows.try_next().await? {
                if cancellation.load(Ordering::Acquire) {
                    return Err(Error::Cancelled);
                }
                let mut values = Vec::with_capacity(types.len());
                for (index, kind) in types.iter().enumerate() {
                    let raw = row.try_get_raw(index)?;
                    if raw.is_null() {
                        values.push(StagedValue::Null);
                        continue;
                    }
                    let value = match kind.as_str() {
                        "BOOL" => StagedValue::Bool(row.try_get(index)?),
                        "INT2" => StagedValue::Int(i64::from(row.try_get::<i16, _>(index)?)),
                        "INT4" => StagedValue::Int(i64::from(row.try_get::<i32, _>(index)?)),
                        "INT8" => StagedValue::Int(row.try_get(index)?),
                        "FLOAT4" => StagedValue::Float(f64::from(row.try_get::<f32, _>(index)?)),
                        "FLOAT8" => StagedValue::Float(row.try_get(index)?),
                        "TEXT" | "VARCHAR" | "BPCHAR" | "NAME" => {
                            StagedValue::Text(row.try_get(index)?)
                        }
                        "BYTEA" => StagedValue::Binary(row.try_get(index)?),
                        "NUMERIC" => StagedValue::Decimal(stage_numeric(&row, index)?),
                        "DATE" => StagedValue::Text(
                            row.try_get::<chrono::NaiveDate, _>(index)?.to_string(),
                        ),
                        "TIMESTAMP" => StagedValue::Text(
                            row.try_get::<chrono::NaiveDateTime, _>(index)?
                                .format("%Y-%m-%d %H:%M:%S%.f")
                                .to_string(),
                        ),
                        _ => {
                            return Err(Error::Unsupported("PostgreSQLの列型が変化しました".into()))
                        }
                    };
                    values.push(value);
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
        .await;
        self.finish_read_only_scope(owned, result).await
    }

    async fn execute(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        if self.read_only && !sqlutil::is_postgres_read_only_safe(sql) {
            return Err(Error::Sql(
                "読み取り専用接続のため、更新系SQLは実行できません。".into(),
            ));
        }
        let owned = self.start_read_only_scope().await?;
        let result = async {
            self.ensure_usable()?;
            self.truncated_stream = false;
            let mut out = QueryResult::default();
            let mut budget = ResultBudget::for_clipped_cells(MAX_RESULT_BYTES);
            let routine = sqlutil::mask_postgres(sql).split_whitespace().next()
                .is_some_and(|word| word.eq_ignore_ascii_case("CALL"));
            if routine {
                let mut q = sqlx::query(sql);
                for arg in args { q = bind(q, arg); }
                let mut rows = q.fetch(&mut self.conn);
                while let Some(row) = rows.try_next().await? {
                    if out.columns.is_empty() { out.columns = row.columns().iter().map(|c| c.name().to_owned()).collect(); }
                    if out.rows.len() >= max_rows { out.truncated = true; self.truncated_stream = true; break; }
                    let values = (0..row.len()).map(|i| cell(&row, i)).collect::<Result<Vec<_>>>()?;
                    if !budget.push(&mut out, values) { self.truncated_stream = true; break; }
                }
                out.affected = out.rows.len() as u64;
                out.affected_unknown = out.columns.is_empty();
                return Ok(out);
            }
            if !sqlutil::is_query_masked(&sqlutil::mask_postgres(sql)) {
                out.affected = if args.is_empty() {
                    self.conn.execute(sql).await?.rows_affected()
                } else {
                    let mut q = sqlx::query(sql);
                    for arg in args {
                        q = bind(q, arg);
                    }
                    q.execute(&mut self.conn).await?.rows_affected()
                };
                return Ok(out);
            }
            let statement = if args.is_empty() {
                self.conn.prepare(sql).await?
            } else {
                use sqlx::Type;
                let types: Vec<sqlx::postgres::PgTypeInfo> = args
                    .iter()
                    .map(|arg| match arg {
                        BindValue::Null | BindValue::Text(_) => {
                            <String as Type<sqlx::Postgres>>::type_info()
                        }
                        BindValue::Bool(_) => <bool as Type<sqlx::Postgres>>::type_info(),
                        BindValue::Int(_) => <i64 as Type<sqlx::Postgres>>::type_info(),
                        BindValue::Int32(_) => <i32 as Type<sqlx::Postgres>>::type_info(),
                        BindValue::Float(_) => <f64 as Type<sqlx::Postgres>>::type_info(),
                        BindValue::Date(_) => {
                            <chrono::NaiveDate as Type<sqlx::Postgres>>::type_info()
                        }
                        BindValue::Datetime(_) => {
                            <chrono::NaiveDateTime as Type<sqlx::Postgres>>::type_info()
                        }
                    })
                    .collect();
                self.conn.prepare_with(sql, &types).await?
            };
            out.columns = statement
                .columns()
                .iter()
                .map(|c| c.name().to_owned())
                .collect();
            if args.is_empty() {
                let mut rows = (&mut self.conn).fetch(sql);
                while let Some(row) = rows.try_next().await? {
                    if out.rows.len() >= max_rows {
                        out.truncated = true;
                        self.truncated_stream = true;
                        break;
                    }
                    let values = (0..row.len())
                        .map(|i| cell(&row, i))
                        .collect::<Result<Vec<_>>>()?;
                    if !budget.push(&mut out, values) {
                        self.truncated_stream = true;
                        break;
                    }
                }
            } else {
                let mut q = sqlx::query(sql);
                for arg in args {
                    q = bind(q, arg);
                }
                let mut rows = q.fetch(&mut self.conn);
                while let Some(row) = rows.try_next().await? {
                    if out.rows.len() >= max_rows {
                        out.truncated = true;
                        self.truncated_stream = true;
                        break;
                    }
                    let values = (0..row.len())
                        .map(|i| cell(&row, i))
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
        .await;
        self.finish_read_only_scope(owned, result).await
    }
    fn placeholder_style(&self) -> Placeholder {
        Placeholder::Dollar
    }
    async fn estimated_plan(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        self.ensure_usable()?;
        if !self.conn.safesql_transaction_active().await? {
            return self.execute(sql, args, max_rows).await;
        }
        let savepoint = format!("vqplan_{:016x}", crate::conn::next_session_instance()?);
        self.conn
            .execute(format!("SAVEPOINT {savepoint}").as_str())
            .await?;
        let result = self.execute(sql, args, max_rows).await;
        // A parse/permission error must not abort the user's existing transaction.
        let restored = self
            .conn
            .execute(format!("ROLLBACK TO SAVEPOINT {savepoint}").as_str())
            .await;
        let released = if restored.is_ok() {
            self.conn
                .execute(format!("RELEASE SAVEPOINT {savepoint}").as_str())
                .await
                .map(|_| ())
        } else {
            Err(sqlx::Error::Protocol("savepoint cleanup failed".into()))
        };
        if released.is_err() {
            self.uncertain.store(true, Ordering::Release);
            return Err(Error::OutcomeUnknown);
        }
        self.truncated_stream = false;
        result
    }
    async fn begin(&mut self) -> Result<()> {
        self.ensure_usable()?;
        self.truncated_stream = false;
        self.conn
            .execute(if self.read_only {
                "BEGIN READ ONLY"
            } else {
                "BEGIN"
            })
            .await?;
        Ok(())
    }
    async fn commit(&mut self) -> Result<()> {
        self.ensure_usable()?;
        self.truncated_stream = false;
        if let Err(e) = self.conn.execute("SELECT 1").await {
            if e.as_database_error().and_then(|db| db.code()).as_deref() == Some("25P02") {
                self.conn.execute("ROLLBACK").await?;
                return Err(Error::Transaction(PG_TX_ABORTED.into()));
            }
            return Err(e.into());
        }
        // PostgreSQL permits some large-object catalog changes even in READ ONLY.
        // End read-only manual scopes by rollback so transactional side effects never persist.
        self.conn
            .execute(if self.read_only { "ROLLBACK" } else { "COMMIT" })
            .await?;
        self.restore_read_only_default().await
    }
    async fn rollback(&mut self) -> Result<()> {
        self.ensure_usable()?;
        self.truncated_stream = false;
        self.conn.execute("ROLLBACK").await?;
        self.restore_read_only_default().await
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        self.ensure_usable()?;
        if self.truncated_stream {
            return Err(Error::Transaction(
                "取得上限で結果を中断したため、トランザクション状態を確認できません".into(),
            ));
        }
        self.conn
            .safesql_transaction_active()
            .await
            .map(Some)
            .map_err(|_| {
                Error::Transaction("PostgreSQLのトランザクション状態を取得できません".into())
            })
    }
    async fn ping(&mut self) -> Result<()> {
        self.ensure_usable()?;
        self.conn.ping().await?;
        Ok(())
    }
    async fn list_children(&mut self, path: &[String]) -> Result<Vec<Node>> {
        self.ensure_usable()?;
        let owned = self.start_read_only_scope().await?;
        let result = catalog::list_children(&mut self.conn, path).await;
        self.finish_read_only_scope(owned, result).await
    }
    async fn schema(&mut self) -> Result<Schema> {
        self.ensure_usable()?;
        let owned = self.start_read_only_scope().await?;
        let result = catalog::schema(&mut self.conn).await;
        self.finish_read_only_scope(owned, result).await
    }
}
