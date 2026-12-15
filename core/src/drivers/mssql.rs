//! SQL Server向けドライバー。
mod catalog;
use crate::{
    config::{ConnConfig, SslMode, TlsState, TLS_CA_ERROR, TLS_VERIFY_ERROR},
    drivers::Driver,
    error::{Error, Result},
    sqlutil::{self, Placeholder},
    types::{clip, BindValue, Node, QueryResult, ResultBudget, Schema, Value, MAX_RESULT_BYTES},
};
use async_trait::async_trait;
use futures_util::TryStreamExt;
use tiberius::{AuthMethod, Client, ColumnData, Config, EncryptionLevel, Query, QueryItem, Row};
use tokio::net::TcpStream;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};
use std::sync::{Arc, atomic::AtomicBool};

/// SQL Serverの物理接続を1本保持する。
pub struct MssqlDriver {
    client: Client<Compat<TcpStream>>,
    tls_state: TlsState,
    plan_mode_uncertain: bool,
    cancellation: Arc<AtomicBool>,
}

fn sql_error(e: tiberius::error::Error) -> Error {
    Error::Sql(format!("SQL Serverの操作に失敗しました: {e}"))
}

// 後続の結果セットは保持せず最後まで読み、途中のサーバーエラーも返す。
async fn drain_remaining<S>(stream: &mut S) -> Result<()>
where
    S: futures_util::TryStream<Error = tiberius::error::Error> + Unpin,
{
    while stream.try_next().await.map_err(sql_error)?.is_some() {}
    Ok(())
}

async fn collect_showplan<S>(stream: &mut S, max_rows: usize) -> Result<QueryResult>
where
    S: futures_util::TryStream<Ok = QueryItem, Error = tiberius::error::Error> + Unpin,
{
    let mut out = QueryResult {
        columns: vec!["SQL Server XML Showplan".into()],
        ..Default::default()
    };
    let mut budget = ResultBudget::for_clipped_cells(MAX_RESULT_BYTES);
    while let Some(item) = stream.try_next().await.map_err(sql_error)? {
        if let QueryItem::Row(row) = item {
            for (index, (_, data)) in row.cells().enumerate() {
                if let Value::Text(xml) = value(&row, index, data)? {
                    if xml.contains("<ShowPlanXML") {
                        if out.rows.len() < max_rows {
                            if !budget.push(&mut out, vec![Value::Text(xml)]) {
                                out.truncated = true;
                            }
                        } else {
                            out.truncated = true;
                        }
                    }
                }
            }
        }
    }
    if out.rows.is_empty() {
        return Err(Error::Sql(
            "SQL Serverの推定計画XMLを取得できませんでした".into(),
        ));
    }
    out.affected = out.rows.len() as u64;
    Ok(out)
}

impl MssqlDriver {
    /// 設定からSQL Serverに接続する。
    pub async fn connect(cfg: &ConnConfig) -> Result<Self> {
        let host = if cfg.host.is_empty() {
            "localhost"
        } else {
            &cfg.host
        };
        let hostname = if let Some((host, _)) = host.split_once('\\') {
            if cfg.port.is_none() {
                return Err(Error::Connect(
                    "名前付きインスタンスにはポートを指定してください".into(),
                ));
            }
            host
        } else {
            host
        };
        let mut config = Config::new();
        config.host(hostname);
        config.port(cfg.port.unwrap_or(1433));
        if !cfg.database.is_empty() {
            config.database(&cfg.database);
        }
        let mode = cfg.effective_ssl_mode();
        let ca = cfg.tls_ca()?;
        config.encryption(match mode {
            SslMode::Disable | SslMode::Prefer => EncryptionLevel::Off,
            _ => EncryptionLevel::Required,
        });
        if mode.verifies_certificate() {
            if let Some(path) = ca {
                config.trust_cert_ca(path.to_string_lossy());
            }
            if mode == SslMode::VerifyCa {
                config.verify_certificate_chain_only();
            }
        } else {
            config.trust_cert();
        }
        config.application_name("VeqSQL");
        config.readonly(cfg.read_only);
        if cfg.user.is_empty() {
            #[cfg(windows)]
            {
                config.authentication(AuthMethod::Integrated);
            }
            #[cfg(not(windows))]
            {
                return Err(Error::Connect(
                    "この環境ではWindows統合認証を利用できません".into(),
                ));
            }
        } else {
            config.authentication(AuthMethod::sql_server(
                &cfg.user,
                cfg.password.as_deref().unwrap_or(""),
            ));
        }
        let tcp = TcpStream::connect(config.get_addr())
            .await
            .map_err(|e| Error::Connect(format!("SQL Serverに接続できません: {e}")))?;
        tcp.set_nodelay(true)
            .map_err(|e| Error::Connect(format!("通信設定に失敗しました: {e}")))?;
        let mut client = Client::connect(config, tcp.compat_write())
            .await
            .map_err(|e| {
                Error::Connect(match e {
                    tiberius::error::Error::Server(_) => {
                        "SQL Serverに接続できません。接続先と認証情報を確認してください。".into()
                    }
                    tiberius::error::Error::Io { .. }
                        if ca.is_some_and(|path| std::fs::File::open(path).is_err()) =>
                    {
                        TLS_CA_ERROR.into()
                    }
                    _ => TLS_VERIFY_ERROR.into(),
                })
            })?;
        client
            .execute("SET XACT_ABORT ON", &[])
            .await
            .map_err(sql_error)?;
        let encrypted = match client.simple_query(
            "SELECT encrypt_option FROM sys.dm_exec_connections WHERE session_id = @@SPID AND parent_connection_id IS NULL"
        ).await {
            Ok(stream) => stream.into_row().await.ok().flatten().and_then(|row| match row.try_get::<&str, _>(0).ok().flatten()?.trim() {
                s if s.eq_ignore_ascii_case("true") => Some(true),
                s if s.eq_ignore_ascii_case("false") => Some(false),
                _ => None,
            }),
            Err(_) => None,
        };
        Ok(Self {
            client,
            tls_state: TlsState::observed(encrypted, mode),
            plan_mode_uncertain: false,
            cancellation: Arc::new(AtomicBool::new(false)),
        })
    }

    // トランザクション命令は固定文字列だけをSQLバッチで送る。
    // sp_executesql経由ではBEGINがRPC終了時のトランザクション数検査に失敗する。
    async fn transaction_command(&mut self, sql: &'static str) -> Result<()> {
        if self.plan_mode_uncertain {
            return Err(Error::OutcomeUnknown);
        }
        let mut stream = self.client.simple_query(sql).await.map_err(sql_error)?;
        drain_remaining(&mut stream).await
    }
}

fn bind<'a>(sql: &'a str, args: &[BindValue]) -> Query<'a> {
    let mut query = Query::new(sql);
    for value in args {
        match value {
            BindValue::Null => query.bind(Option::<String>::None),
            BindValue::Bool(v) => query.bind(*v),
            BindValue::Int(v) => query.bind(*v),
            BindValue::Int32(v) => query.bind(*v),
            BindValue::Float(v) => query.bind(*v),
            BindValue::Text(v) => query.bind(v.clone()),
            BindValue::Date(v) => query.bind(*v),
            BindValue::Datetime(v) => query.bind(*v),
        }
    }
    query
}

fn numeric_text(value: tiberius::numeric::Numeric) -> String {
    let scale = usize::from(value.scale());
    let raw = value.value();
    let mut digits = raw.unsigned_abs().to_string();
    if scale > 0 {
        if digits.len() <= scale {
            digits = format!("{}{}", "0".repeat(scale + 1 - digits.len()), digits);
        }
        digits.insert(digits.len() - scale, '.');
    }
    if raw < 0 {
        digits.insert(0, '-');
    }
    digits
}

fn money_would_lose_precision(kind: tiberius::ColumnType, data: &ColumnData<'_>) -> bool {
    matches!(
        kind,
        tiberius::ColumnType::Money | tiberius::ColumnType::Money4
    ) && matches!(data, ColumnData::F32(Some(_)) | ColumnData::F64(Some(_)))
}

fn value(row: &Row, i: usize, data: &ColumnData<'_>) -> Result<Value> {
    if row
        .columns()
        .get(i)
        .is_some_and(|column| money_would_lose_precision(column.column_type(), data))
    {
        return Err(Error::Sql(
            "MONEY型は精度を保って取得できません。SQLでDECIMALに変換してください".into(),
        ));
    }
    let date = |v: Option<String>| v.map(Value::Text).unwrap_or(Value::Null);
    Ok(match data {
        ColumnData::U8(v) => v.map(|x| Value::Int(i64::from(x))).unwrap_or(Value::Null),
        ColumnData::I16(v) => v.map(|x| Value::Int(i64::from(x))).unwrap_or(Value::Null),
        ColumnData::I32(v) => v.map(|x| Value::Int(i64::from(x))).unwrap_or(Value::Null),
        ColumnData::I64(v) => v.map(Value::Int).unwrap_or(Value::Null),
        ColumnData::F32(v) => v.map(|x| Value::Float(f64::from(x))).unwrap_or(Value::Null),
        ColumnData::F64(v) => v.map(Value::Float).unwrap_or(Value::Null),
        ColumnData::Bit(v) => v.map(Value::Bool).unwrap_or(Value::Null),
        ColumnData::String(v) => v
            .as_ref()
            .map(|x| Value::Text(clip(x.to_string())))
            .unwrap_or(Value::Null),
        ColumnData::Guid(v) => v.map(|x| Value::Text(x.to_string())).unwrap_or(Value::Null),
        ColumnData::Binary(v) => v
            .as_ref()
            .map(|x| Value::Bytes(x.len()))
            .unwrap_or(Value::Null),
        ColumnData::Numeric(v) => v
            .map(|x| Value::Text(numeric_text(x)))
            .unwrap_or(Value::Null),
        ColumnData::Xml(v) => v
            .as_ref()
            .map(|x| Value::Text(clip(x.to_string())))
            .unwrap_or(Value::Null),
        ColumnData::Date(_) => date(
            row.try_get::<chrono::NaiveDate, _>(i)
                .map_err(sql_error)?
                .map(|x| x.to_string()),
        ),
        ColumnData::Time(_) => date(
            row.try_get::<chrono::NaiveTime, _>(i)
                .map_err(sql_error)?
                .map(|x| x.to_string()),
        ),
        ColumnData::DateTime(_) | ColumnData::SmallDateTime(_) | ColumnData::DateTime2(_) => date(
            row.try_get::<chrono::NaiveDateTime, _>(i)
                .map_err(sql_error)?
                .map(|x| x.format("%Y-%m-%d %H:%M:%S%.f").to_string()),
        ),
        ColumnData::DateTimeOffset(_) => date(
            row.try_get::<chrono::DateTime<chrono::FixedOffset>, _>(i)
                .map_err(sql_error)?
                .map(|x| x.to_rfc3339()),
        ),
    })
}

#[async_trait]
impl Driver for MssqlDriver {
    fn cancellation_flag(&self) -> Option<Arc<AtomicBool>> {
        Some(self.cancellation.clone())
    }
    fn supports_inflight_interrupt(&self) -> bool { true }
    async fn interrupt_inflight(&mut self) -> Result<()> {
        // A sent ATTENTION is only a request, not confirmation of rollback.
        self.plan_mode_uncertain = true;
        match tokio::time::timeout(std::time::Duration::from_secs(5), self.client.safesql_request_attention()).await {
            Ok(Ok(true)) => Ok(()),
            _ => Err(Error::CancellationFailedOutcomeUnknown),
        }
    }
    fn tls_state(&self) -> TlsState {
        self.tls_state
    }
    #[cfg(feature = "sqlite")]
    async fn stage_table(
        &mut self,
        source: &str,
        table: &str,
        staging: &mut crate::federated::Staging,
        cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<()> {
        use crate::federated::StagedValue;
        use std::sync::atomic::Ordering;
        if table.is_empty() || table.contains('\0') {
            return Err(Error::Sql("テーブル名が不正です".into()));
        }
        let query = staging.source_sql(source, table, crate::DbKind::Mssql)?;
        let mut stream = self.client.simple_query(&query).await.map_err(sql_error)?;
        let mut initialized = false;
        while let Some(item) = stream.try_next().await.map_err(sql_error)? {
            if cancellation.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            match item {
                QueryItem::Metadata(meta) if meta.result_index() == 0 => {
                    let names = meta
                        .columns()
                        .iter()
                        .map(|c| c.name().to_owned())
                        .collect::<Vec<_>>();
                    staging.add_table(source, table, &names).await?;
                    initialized = true;
                }
                QueryItem::Row(row) if row.result_index() == 0 => {
                    let mut values = Vec::new();
                    for (i, (_, data)) in row.cells().enumerate() {
                        let v = match data {
                            ColumnData::String(Some(text)) => StagedValue::Text(text.to_string()),
                            ColumnData::Binary(Some(bytes)) => StagedValue::Binary(bytes.to_vec()),
                            ColumnData::Numeric(Some(number)) => {
                                staging.mark_decimal();
                                StagedValue::Decimal(numeric_text(*number))
                            }
                            ColumnData::Xml(_) => {
                                return Err(Error::Unsupported(
                                    "XML型の結合には対応していません".into(),
                                ))
                            }
                            _ => match value(&row, i, data)? {
                                Value::Null => StagedValue::Null,
                                Value::Bool(v) => StagedValue::Bool(v),
                                Value::Int(v) => StagedValue::Int(v),
                                Value::Float(v) => StagedValue::Float(v),
                                Value::Text(v) => StagedValue::Text(v),
                                Value::Bytes(_) => {
                                    return Err(Error::Sql(
                                        "SQL Serverの取り込み結果を確認できません".into(),
                                    ))
                                }
                            },
                        };
                        values.push(v);
                    }
                    staging.push_row(source, table, &values).await?;
                }
                _ => {
                    return Err(Error::Sql(
                        "SQL Serverの取り込み結果を確認できません".into(),
                    ))
                }
            }
        }
        if !initialized {
            return Err(Error::Sql("列情報を取得できません".into()));
        }
        staging.seal_table(source, table)
    }
    async fn execute(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        if self.plan_mode_uncertain {
            return Err(Error::OutcomeUnknown);
        }
        let mut out = QueryResult::default();
        let masked = sqlutil::mask_mssql(sql);
        let word = masked
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        // CREATE/ALTER VIEWなどはSQL Serverがバッチの先頭を要求する。
        // バインド値のないSQLは補間せず、そのままSQLバッチとして送る。
        if args.is_empty()
            && matches!(
                word.as_str(),
                "CREATE" | "ALTER" | "BEGIN" | "COMMIT" | "ROLLBACK"
            )
        {
            let mut stream = self.client.simple_query(sql).await.map_err(sql_error)?;
            drain_remaining(&mut stream).await?;
            return Ok(out);
        }
        let query = bind(sql, args);
        if !sqlutil::is_query_masked(&masked) && !matches!(word.as_str(), "EXEC" | "EXECUTE") {
            out.affected = query
                .execute(&mut self.client)
                .await
                .map_err(sql_error)?
                .total();
            return Ok(out);
        }
        let mut stream = query.query(&mut self.client).await.map_err(sql_error)?;
        let mut budget = ResultBudget::for_clipped_cells(MAX_RESULT_BYTES);
        let mut sets: Vec<QueryResult> = Vec::new();
        let mut total_rows = 0usize;
        let mut stopped_early = false;
        while let Some(item) = stream.try_next().await.map_err(sql_error)? {
            match item {
                QueryItem::Metadata(meta) => {
                    if sets.len() >= 128 {
                        stopped_early = true;
                        break;
                    }
                    if meta.result_index() != sets.len() {
                        return Err(Error::OutcomeUnknown);
                    }
                    if !budget.reserve_columns(meta.columns().iter().map(|column| column.name())) {
                        stopped_early = true;
                        break;
                    }
                    let columns = meta
                        .columns()
                        .iter()
                        .map(|c| c.name().to_string())
                        .collect();
                    sets.push(QueryResult { columns, ..Default::default() });
                }
                QueryItem::Row(row) => {
                    let result = sets.get_mut(row.result_index()).ok_or(Error::OutcomeUnknown)?;
                    if total_rows >= max_rows {
                        result.truncated = true;
                        stopped_early = true;
                        break;
                    }
                    let values = row
                        .cells()
                        .enumerate()
                        .map(|(i, (_, data))| value(&row, i, data))
                        .collect::<Result<Vec<_>>>()?;
                    if !budget.push(result, values) {
                        stopped_early = true;
                        break;
                    }
                    total_rows += 1;
                }
            }
        }
        for result in &mut sets { result.affected = result.rows.len() as u64; }
        if !sets.is_empty() {
            out = sets.remove(0);
            out.additional_results = sets;
        } else if matches!(word.as_str(), "EXEC" | "EXECUTE") {
            out.affected_unknown = true;
        }
        if stopped_early {
            out.truncated = true;
            out.warnings.push("結果の取得上限に達したため、残りの結果は表示されません。".into());
        }
        Ok(out)
    }
    async fn execute_reviewed_mutation(
        &mut self,
        sql: &str,
        args: &[BindValue],
        _max_rows: usize,
    ) -> Result<QueryResult> {
        if self.plan_mode_uncertain {
            return Err(Error::OutcomeUnknown);
        }
        let response = bind(sql, args)
            .execute(&mut self.client)
            .await
            .map_err(sql_error)?;
        match response.rows_affected() {
            [affected] => Ok(QueryResult {
                affected: *affected,
                ..Default::default()
            }),
            _ => Ok(QueryResult {
                affected_unknown: true,
                ..Default::default()
            }),
        }
    }
    async fn estimated_plan(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        if self.plan_mode_uncertain {
            return Err(Error::OutcomeUnknown);
        }
        // SHOWPLAN must be its own SQL batch, including when enabling it fails.
        let on = self.transaction_command("SET SHOWPLAN_XML ON").await;
        let declarations = args
            .iter()
            .enumerate()
            .map(|(i, arg)| {
                let kind = match arg {
                    BindValue::Int(_) => "bigint",
                    BindValue::Int32(_) => "int",
                    BindValue::Float(_) => "float",
                    BindValue::Bool(_) => "bit",
                    BindValue::Date(_) => "date",
                    BindValue::Datetime(_) => "datetime2",
                    _ => "nvarchar(max)",
                };
                format!("DECLARE @p{} {kind};", i + 1)
            })
            .collect::<Vec<_>>()
            .join("\n");
        let batch = format!("{declarations}\n{sql}");
        let result = match on {
            Ok(()) => match self.client.simple_query(&batch).await {
                Ok(mut stream) => collect_showplan(&mut stream, max_rows).await,
                Err(error) => Err(sql_error(error)),
            },
            Err(error) => Err(error),
        };
        if self
            .transaction_command("SET SHOWPLAN_XML OFF")
            .await
            .is_err()
        {
            self.plan_mode_uncertain = true;
            return Err(Error::OutcomeUnknown);
        }
        result.map(|mut r| {if !args.is_empty(){r.warnings.push("SQL Server: パラメータ値は実行せず、型だけを宣言した汎用の推定計画です。実行時の値による計画と異なる場合があります。".into());}r})
    }
    fn placeholder_style(&self) -> Placeholder {
        Placeholder::AtP
    }
    async fn begin(&mut self) -> Result<()> {
        self.transaction_command("BEGIN TRANSACTION").await
    }
    async fn commit(&mut self) -> Result<()> {
        self.transaction_command("COMMIT TRANSACTION").await
    }
    async fn rollback(&mut self) -> Result<()> {
        self.transaction_command("ROLLBACK TRANSACTION").await
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        if self.plan_mode_uncertain { return Err(Error::OutcomeUnknown); }
        let mut stream = self
            .client
            .simple_query("SELECT @@TRANCOUNT")
            .await
            .map_err(sql_error)?;
        let mut count = None;
        while let Some(item) = stream.try_next().await.map_err(sql_error)? {
            if let QueryItem::Row(row) = item {
                count = row.try_get::<i32, _>(0).map_err(sql_error)?;
            }
        }
        count.map(|n| Some(n > 0)).ok_or_else(|| {
            Error::Transaction("SQL Serverのトランザクション状態を取得できません".into())
        })
    }
    async fn ping(&mut self) -> Result<()> {
        if self.plan_mode_uncertain { return Err(Error::OutcomeUnknown); }
        self.client
            .execute("SELECT 1", &[])
            .await
            .map_err(sql_error)?;
        Ok(())
    }
    async fn list_children(&mut self, path: &[String]) -> Result<Vec<Node>> {
        if self.plan_mode_uncertain { return Err(Error::OutcomeUnknown); }
        catalog::list_children(&mut self.client, path).await
    }
    async fn schema(&mut self) -> Result<Schema> {
        if self.plan_mode_uncertain { return Err(Error::OutcomeUnknown); }
        catalog::schema(&mut self.client).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_scale_and_sign_are_preserved() {
        assert_eq!(
            numeric_text(tiberius::numeric::Numeric::new_with_scale(123450, 2)),
            "1234.50"
        );
        assert_eq!(
            numeric_text(tiberius::numeric::Numeric::new_with_scale(-1, 2)),
            "-0.01"
        );
        assert_eq!(
            numeric_text(tiberius::numeric::Numeric::new_with_scale(42, 0)),
            "42"
        );
        assert_eq!(
            numeric_text(tiberius::numeric::Numeric::new_with_scale(
                i128::from(i64::MIN),
                4
            )),
            "-922337203685477.5808"
        );
        assert_eq!(
            numeric_text(tiberius::numeric::Numeric::new_with_scale(
                i128::from(i64::MAX),
                4
            )),
            "922337203685477.5807"
        );
    }
    #[test]
    fn money_precision_loss_is_not_silently_accepted() {
        assert!(money_would_lose_precision(
            tiberius::ColumnType::Money,
            &ColumnData::F64(Some(1.0))
        ));
        assert!(!money_would_lose_precision(
            tiberius::ColumnType::Money,
            &ColumnData::F64(None)
        ));
        assert!(!money_would_lose_precision(
            tiberius::ColumnType::Float8,
            &ColumnData::F64(Some(1.0))
        ));
    }

    #[tokio::test]
    async fn remaining_results_are_drained_and_errors_propagated() {
        let mut stream = futures_util::stream::iter(vec![Ok(1), Ok(2), Ok(3)]);
        drain_remaining(&mut stream).await.unwrap();
        assert!(stream.try_next().await.unwrap().is_none());

        let mut failed = futures_util::stream::iter(vec![
            Ok(1),
            Err(tiberius::error::Error::Protocol("test failure".into())),
            Ok(3),
        ]);
        assert!(matches!(
            drain_remaining(&mut failed).await,
            Err(Error::Sql(_))
        ));
        assert_eq!(failed.try_next().await.unwrap(), Some(3));
    }
}
