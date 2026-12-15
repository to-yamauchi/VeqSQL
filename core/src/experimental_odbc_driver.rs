//! 試作ワーカーをDriver接口に接続する実験コード。製品には未統合。
use crate::{
    drivers::Driver,
    error::{Error, Result},
    experimental_odbc_session::{ControlOutcome, ExperimentalWorkerSession, TransactionOperation},
    experimental_odbc_worker::{ExecutionOutcome, WorkerTerminator},
    sqlutil::{self, Placeholder},
    types::{BindValue, Node, NodeKind, QueryResult, Schema},
};
use async_trait::async_trait;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

/// 隔離ワーカーの試験用ドライバー。製品配布には未対応。
pub struct ExperimentalOdbcDriver {
    session: Arc<Mutex<ExperimentalWorkerSession>>,
    terminator: WorkerTerminator,
    cancellation: Arc<AtomicBool>,
    next_id: AtomicU64,
    access: bool,
    oracle: bool,
    read_only: bool,
    name: String,
    plan_executable: PathBuf,
    plan_connection: String,
    plan_schema: Option<String>,
    oracle_default_schema: Option<String>,
    access_metadata: Option<crate::drivers::AccessMetadata>,
}

impl ExperimentalOdbcDriver {
    /// 接続文字列はワーカーの標準入力に渡し、コマンドラインや診断に出さない。
    pub async fn connect(
        executable: &Path,
        connection: &str,
        access: bool,
        read_only: bool,
    ) -> Result<Self> {
        let plan_executable = executable.to_owned();
        let plan_connection = connection.to_owned();
        let executable = executable.to_owned();
        let connection = connection.to_owned();
        let session = tokio::task::spawn_blocking(move || {
            ExperimentalWorkerSession::connect(
                &executable,
                &connection,
                access,
                Duration::from_secs(30),
            )
        })
        .await
        .map_err(|_| Error::Connect("試作ワーカーを開始できません".into()))?
        .map_err(|_| Error::Connect("試作ワーカーで接続できません".into()))?;
        let terminator = session.terminator();
        Ok(Self {
            session: Arc::new(Mutex::new(session)),
            terminator,
            cancellation: Arc::new(AtomicBool::new(false)),
            next_id: AtomicU64::new(1),
            access,
            oracle: false,
            read_only,
            name: "ODBC".into(),
            plan_executable,
            plan_connection,
            plan_schema: None,
            oracle_default_schema: None,
            access_metadata: None,
        })
    }
    pub(crate) fn set_name(&mut self, name: &str) {
        self.name = name.to_owned();
    }
    pub(crate) fn set_oracle(&mut self, oracle: bool) {
        self.oracle = oracle;
    }
    pub(crate) async fn initialize_oracle_schema(&mut self, quoted: &str, raw: &str) -> Result<()> {
        let read_only = self.read_only;
        self.read_only = false;
        let result = self.execute(&format!("ALTER SESSION SET CURRENT_SCHEMA = {quoted}"), &[], 1).await;
        self.read_only = read_only;
        result.map_err(|_| Error::Connect("Default schema could not be set".into()))?;
        self.plan_schema = Some(quoted.to_owned());
        self.oracle_default_schema = Some(raw.to_owned());
        Ok(())
    }
    async fn oracle_tree(&mut self, path: &[String]) -> Result<Vec<Node>> {
        if path.is_empty() {
            return Ok(vec![Node::new(NodeKind::Db, &self.name, true)]);
        }
        if path[0] != format!("db:{}", self.name) {
            return Ok(Vec::new());
        }
        if path.len() <= 2 && path.get(1).is_none_or(|p| p != "folder:indexes") {
            let mut records = self.metadata("OracleTables").await?;
            records.extend(self.metadata("OracleViews").await?);
            if let Some(schema) = &self.oracle_default_schema { records.retain(|r| r.first() == Some(schema)); }
            let mut owners = std::collections::HashMap::new();
            for row in &records {
                if row.len() != 3 || row[0].is_empty() || row[1].is_empty() {
                    return Err(Error::Sql("Oracleの表情報が不完全です".into()));
                }
                if owners
                    .insert(row[1].clone(), row[0].clone())
                    .is_some_and(|owner| owner != row[0])
                {
                    return Err(Error::Sql(
                        "異なるスキーマに同名の表があるため、表一覧を区別できません".into(),
                    ));
                }
            }
            records.sort_by_cached_key(|r| (r[1].to_lowercase(), r[1].clone(), r[2].clone()));
            records.dedup();
            if path.len() == 1 {
                let mut tables = Node::new(NodeKind::Folder, "tables", true);
                tables.label = "テーブル".into();
                tables.count = Some(
                    records
                        .iter()
                        .filter(|r| r[2].eq_ignore_ascii_case("TABLE"))
                        .count() as u64,
                );
                let mut result = vec![tables];
                let count = records
                    .iter()
                    .filter(|r| r[2].eq_ignore_ascii_case("VIEW"))
                    .count();
                if count > 0 {
                    let mut views = Node::new(NodeKind::Folder, "views", true);
                    views.label = "ビュー".into();
                    views.count = Some(count as u64);
                    result.push(views);
                }
                let indexes = self.oracle_index_rows().await?;
                let mut folder = Node::new(NodeKind::Folder, "indexes", true);
                folder.label = "インデックス".into();
                folder.count = Some(indexes.len() as u64);
                result.push(folder);
                return Ok(result);
            }
            let (kind, expected) = match path[1].as_str() {
                "folder:tables" => (NodeKind::Table, "TABLE"),
                "folder:views" => (NodeKind::View, "VIEW"),
                _ => return Ok(Vec::new()),
            };
            return Ok(records
                .into_iter()
                .filter(|r| r[2].eq_ignore_ascii_case(expected))
                .map(|r| Node::new(kind, &r[1], true))
                .collect());
        }
        if path.len() == 2 && path[1] == "folder:indexes" {
            return Ok(self
                .oracle_index_rows()
                .await?
                .into_iter()
                .map(|row| {
                    let mut node = Node::new(NodeKind::Index, &row[0], false);
                    node.key = format!(
                        "index:{}",
                        serde_json::to_string(&[&row[1], &row[0]]).unwrap_or_default()
                    );
                    node.sub = Some(row[1].clone());
                    node
                })
                .collect());
        }
        if path.len() == 3 {
            let Some(table) = path[2]
                .strip_prefix("table:")
                .or_else(|| path[2].strip_prefix("view:"))
            else {
                return Ok(Vec::new());
            };
            let mut rows = self.metadata("OracleColumns").await?;
            rows.retain(|r| r.len() == 5 && r[1] == table && self.oracle_default_schema.as_ref().is_none_or(|schema| &r[0] == schema));
            let mut owner: Option<&str> = None;
            for row in &rows {
                if row[0].is_empty() || row[2].is_empty() {
                    return Err(Error::Sql("Oracleの列情報が不完全です".into()));
                }
                if owner.is_some_and(|previous| previous != row[0]) {
                    return Err(Error::Sql(
                        "異なるスキーマに同名の表があるため、列情報を区別できません".into(),
                    ));
                }
                owner = Some(&row[0]);
            }
            rows.sort_by_key(|r| r[4].parse::<u32>().unwrap_or(u32::MAX));
            let is_table = path[2].starts_with("table:");
            let mut keys = Vec::new();
            let mut unavailable = false;
            if is_table {
                let result = self.execute("SELECT c.COLUMN_NAME, c.POSITION FROM ALL_TABLES t LEFT JOIN ALL_CONSTRAINTS k ON k.OWNER=t.OWNER AND k.TABLE_NAME=t.TABLE_NAME AND k.CONSTRAINT_TYPE='P' LEFT JOIN ALL_CONS_COLUMNS c ON c.OWNER=k.OWNER AND c.CONSTRAINT_NAME=k.CONSTRAINT_NAME AND c.TABLE_NAME=t.TABLE_NAME WHERE t.OWNER=SYS_CONTEXT('USERENV','CURRENT_SCHEMA') AND t.TABLE_NAME=? ORDER BY c.POSITION", &[BindValue::Text(table.into())], 1000).await?;
                if result.truncated {
                    return Err(Error::Sql("Oracleの主キー情報が上限を超えました".into()));
                }
                unavailable = result.rows.is_empty();
                keys = result
                    .rows
                    .into_iter()
                    .map(|r| r.into_iter().map(|v| v.display()).collect::<Vec<_>>())
                    .collect();
            }
            return Ok(rows
                .into_iter()
                .map(|row| {
                    let mut node = Node::new(NodeKind::Column, &row[2], false);
                    if !row[3].is_empty() {
                        node.sub = Some(row[3].clone());
                    }
                    if unavailable {
                        node.pk_info_unavailable = true;
                        node.comment = Some("主キー情報は取得できません".into());
                    }
                    if let Some(key) = keys.iter().find(|k| k.first() == Some(&row[2])) {
                        node.pk = true;
                        node.pk_position = key
                            .get(1)
                            .and_then(|s| s.parse::<u32>().ok())
                            .filter(|p| *p > 0);
                    }
                    node
                })
                .collect());
        }
        Ok(Vec::new())
    }
    async fn oracle_index_rows(&mut self) -> Result<Vec<Vec<String>>> {
        let result = self
            .execute(
                "SELECT INDEX_NAME, TABLE_NAME FROM ALL_INDEXES WHERE TABLE_OWNER=SYS_CONTEXT('USERENV','CURRENT_SCHEMA') ORDER BY INDEX_NAME, TABLE_NAME",
                &[],
                1000,
            )
            .await?;
        if result.truncated {
            return Err(Error::Sql(
                "Oracleのインデックス情報が上限を超えました".into(),
            ));
        }
        let rows: Vec<Vec<String>> = result
            .rows
            .into_iter()
            .map(|r| r.into_iter().map(|v| v.display()).collect())
            .collect();
        if rows
            .iter()
            .any(|r| r.len() != 2 || r[0].is_empty() || r[1].is_empty())
        {
            return Err(Error::Sql("Oracleのインデックス情報が不完全です".into()));
        }
        Ok(rows)
    }
    pub(crate) fn set_access_config(&mut self, config: &crate::ConnConfig) {
        if self.access {
            self.access_metadata = crate::drivers::AccessMetadata::from_config(config);
        }
    }
    async fn indexes(&self) -> Option<Vec<crate::drivers::AccessIndex>> {
        let config = self.access_metadata.clone()?;
        let mut indexes = tokio::task::spawn_blocking(move || config.indexes())
            .await
            .ok()??;
        indexes.retain(|i| !i.table.is_empty() && !i.name.is_empty());
        indexes.sort_by_cached_key(|i| (i.name.to_lowercase(), i.table.to_lowercase()));
        indexes.dedup_by(|a, b| {
            a.name.eq_ignore_ascii_case(&b.name) && a.table.eq_ignore_ascii_case(&b.table)
        });
        Some(indexes)
    }
    async fn primary_keys(&self, table: &str) -> Option<Vec<crate::drivers::AccessPrimaryKey>> {
        let config = self.access_metadata.clone()?;
        let table = table.to_owned();
        tokio::task::spawn_blocking(move || config.primary_keys(&table))
            .await
            .ok()?
    }

    async fn metadata(&self, kind: &'static str) -> Result<Vec<Vec<String>>> {
        if !(self.access
            || self.oracle && matches!(kind, "OracleColumns" | "OracleTables" | "OracleViews"))
        {
            return Err(Error::Unsupported(
                "試作ワーカーのOracleカタログは未検証です".into(),
            ));
        }
        let id = format!("metadata-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let flag = self.cancellation.clone();
        self.run(move |session| {
            if flag.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let stop = session
                .start_metadata(&id, kind)
                .map_err(|_| Error::OutcomeUnknown)?;
            let mut requested = false;
            loop {
                if flag.load(Ordering::Acquire) && !requested {
                    requested = true;
                    let _ = stop.request();
                }
                match session
                    .poll_sql(Duration::from_millis(50))
                    .map_err(|_| Error::OutcomeUnknown)?
                {
                    None => {}
                    Some(ExecutionOutcome::Query(result)) => {
                        if flag.load(Ordering::Acquire) {
                            session.mark_uncertain();
                            return Err(Error::CancellationOutcomeUnknown);
                        }
                        if result.truncated {
                            return Err(Error::Sql("カタログが上限を超えました".into()));
                        }
                        return Ok(result
                            .rows
                            .into_iter()
                            .map(|row| row.into_iter().map(|v| v.display()).collect())
                            .collect());
                    }
                    Some(ExecutionOutcome::Unknown {
                        stop_failed: true, ..
                    }) => return Err(Error::CancellationFailedOutcomeUnknown),
                    _ => return Err(Error::OutcomeUnknown),
                }
            }
        })
        .await
    }
    async fn run<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut ExperimentalWorkerSession) -> Result<T> + Send + 'static,
    {
        let session = self.session.clone();
        tokio::task::spawn_blocking(move || {
            let mut guard = session
                .lock()
                .map_err(|_| Error::Transaction("試作接続の状態を確認できません".into()))?;
            f(&mut guard)
        })
        .await
        .map_err(|_| Error::OutcomeUnknown)?
    }
    async fn transaction(&self, op: TransactionOperation) -> Result<()> {
        self.run(move |session| {
            if op == TransactionOperation::Rollback
                && session.state_uncertain()
                && !session.in_transaction()
            {
                return Err(Error::Transaction(
                    "ロールバックできるトランザクションを確認できません。SQLの結果をDB側で確認し、必要に応じて接続を切断して再接続してください".into(),
                ));
            }
            session.start_transaction(op).map_err(|_| {
                Error::Transaction(
                    "トランザクションを操作できません。接続状態を確認してください".into(),
                )
            })?;
            loop {
                match session
                    .poll_transaction(Duration::from_millis(50))
                    .map_err(|_| Error::OutcomeUnknown)?
                {
                    None => {}
                    Some(ControlOutcome::Applied) => return Ok(()),
                    Some(ControlOutcome::Rejected) => {
                        return Err(Error::Transaction(
                            "接続状態が不明のため操作できません".into(),
                        ))
                    }
                    Some(ControlOutcome::Unknown) => return Err(Error::OutcomeUnknown),
                }
            }
        })
        .await
    }
    /// クリーンな接続のみを明示的に終了する。
    pub async fn shutdown(&self) -> Result<()> {
        self.run(|session| {
            session
                .shutdown(Duration::from_secs(5))
                .map_err(|_| Error::OutcomeUnknown)
        })
        .await
    }
}

fn oracle_schema(mut rows: Vec<Vec<String>>) -> Result<Schema> {
    let mut owners = std::collections::HashMap::new();
    for row in &rows {
        if row.len() != 5 || row[0].is_empty() || row[1].is_empty() || row[2].is_empty() {
            return Err(Error::Sql("Oracleの列情報が不完全です".into()));
        }
        if owners
            .insert(row[1].clone(), row[0].clone())
            .is_some_and(|owner| owner != row[0])
        {
            return Err(Error::Sql(
                "異なるスキーマに同名の表があるため、列情報を区別できません".into(),
            ));
        }
    }
    rows.sort_by_cached_key(|r| {
        (
            r[1].to_lowercase(),
            r[1].clone(),
            r[4].parse::<u32>().unwrap_or(u32::MAX),
        )
    });
    let mut schema = Schema::default();
    for row in rows {
        if schema.tables.last().is_none_or(|table| table.0 != row[1]) {
            if schema.tables.len() >= 5000 {
                break;
            }
            schema.tables.push((row[1].clone(), Vec::new()));
        }
        schema
            .tables
            .last_mut()
            .expect("table added")
            .1
            .push(row[2].clone());
    }
    Ok(schema)
}

impl ExperimentalOdbcDriver {
    async fn execute_mode(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
        review_read: bool,
    ) -> Result<QueryResult> {
        let statements = if self.access {
            sqlutil::split_access_statements(sql)
        } else {
            sqlutil::split_statements(sql)
        };
        if statements.len() != 1 {
            return Err(Error::Sql("単一のSQL文を指定してください".into()));
        }
        let analyzed = if self.access {
            sqlutil::mask_access(sql)
        } else {
            sql.to_owned()
        };
        let safe = if self.access {
            sqlutil::is_read_only_safe_masked(&analyzed)
        } else {
            sqlutil::is_read_only_safe(&analyzed)
        };
        if self.read_only && !safe {
            return Err(Error::Sql("読み取り専用接続のため更新できません".into()));
        }
        let query = if self.access {
            sqlutil::is_query_masked(&analyzed) && safe
        } else {
            sqlutil::is_query(&analyzed)
                && (safe || (review_read && self.oracle))
                && !(self.oracle && crate::drivers::is_internal_oracle_plan(&analyzed))
        };
        let routine = self.oracle && sqlutil::mask(sql).split_whitespace().next()
            .is_some_and(|word| word.eq_ignore_ascii_case("CALL"));
        let sql = if self.access {
            sqlutil::strip_access_comments(sql)
        } else {
            sql.to_owned()
        };
        let args = args.to_vec();
        let flag = self.cancellation.clone();
        let id = format!("worker-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        self.run(move |session| {
            if flag.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let stop = (if routine {
                session.start_routine(&id, &sql, &args, max_rows)
            } else {
                session.start_sql_with_limit(&id, &sql, &args, query, max_rows)
            })
                .map_err(|_| Error::OutcomeUnknown)?;
            let mut requested = false;
            loop {
                if flag.load(Ordering::Acquire) && !requested {
                    requested = true;
                    let _ = stop.request();
                }
                match session
                    .poll_sql(Duration::from_millis(50))
                    .map_err(|_| Error::OutcomeUnknown)?
                {
                    None => {}
                    Some(ExecutionOutcome::Query(mut result)) => {
                        if flag.load(Ordering::Acquire) {
                            session.mark_uncertain();
                            return Err(Error::CancellationOutcomeUnknown);
                        }
                        if result.rows.len() > max_rows {
                            result.rows.truncate(max_rows);
                            result.truncated = true;
                        }
                        result.affected = result.rows.len() as u64;
                        return Ok(result);
                    }
                    Some(ExecutionOutcome::Mutation(count)) => {
                        if flag.load(Ordering::Acquire) {
                            session.mark_uncertain();
                            return Err(Error::CancellationOutcomeUnknown);
                        }
                        return Ok(QueryResult {
                            affected: count.unwrap_or(0),
                            affected_unknown: count.is_none(),
                            ..Default::default()
                        });
                    }
                    Some(ExecutionOutcome::Unknown {
                        stop_failed: true, ..
                    }) => return Err(Error::CancellationFailedOutcomeUnknown),
                    Some(ExecutionOutcome::Unknown {
                        stop_failed: false,
                        sql_state,
                        ..
                    }) => {
                        return Err(if requested {
                            Error::CancellationOutcomeUnknown
                        } else if let Some(code) = sql_state {
                            if code.starts_with("ORA-") { Error::OracleOutcomeUnknown(code) } else { Error::OdbcOutcomeUnknown(code) }
                        } else {
                            Error::OutcomeUnknown
                        })
                    }
                    Some(ExecutionOutcome::Rejected) => {
                        return Err(Error::Transaction(
                            "接続状態が不明のためSQLを実行できません".into(),
                        ))
                    }
                    #[cfg(feature = "sqlite")]
                    Some(ExecutionOutcome::Staged(_)) => return Err(Error::OutcomeUnknown),
                }
            }
        })
        .await
    }
}

#[async_trait]
impl Driver for ExperimentalOdbcDriver {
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
        cancellation: Arc<AtomicBool>,
    ) -> Result<()> {
        if !self.access && !self.oracle {
            return Err(Error::Unsupported(
                "このDBの複数DB結合用取込には対応していません".into(),
            ));
        }
        if table.is_empty() || (self.access && table.contains(['[', ']', '\0'])) {
            return Err(Error::Unsupported(
                "Accessの表名を安全に引用できません".into(),
            ));
        }
        let native = staging.native_parts(source, table);
        if native.len() != 1 && !(self.oracle && native.len() == 2) {
            return Err(Error::Unsupported("Access has no schema namespace".into()));
        }
        let table_name = if self.oracle {
            serde_json::to_string(&native)
                .map_err(|_| Error::Sql("Oracleの表名が不正です".into()))?
        } else {
            native[0].clone()
        };
        let oracle = self.oracle;
        let flag = self.cancellation.clone();
        let cancel = cancellation.clone();
        let id = format!("stage-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let received = self
            .run(move |session| {
                if flag.load(Ordering::Acquire) || cancel.load(Ordering::Acquire) {
                    return Err(Error::Cancelled);
                }
                let stop = (if oracle {
                    session.start_oracle_stage(&id, &table_name)
                } else {
                    session.start_access_stage(&id, &table_name)
                })
                .map_err(|_| Error::OutcomeUnknown)?;
                let mut requested = false;
                loop {
                    if (flag.load(Ordering::Acquire) || cancel.load(Ordering::Acquire))
                        && !requested
                    {
                        requested = true;
                        let _ = stop.request();
                    }
                    match session
                        .poll_sql(Duration::from_millis(50))
                        .map_err(|_| Error::OutcomeUnknown)?
                    {
                        None => {}
                        Some(ExecutionOutcome::Staged(result)) => {
                            if flag.load(Ordering::Acquire) || cancel.load(Ordering::Acquire) {
                                session.mark_uncertain();
                                return Err(Error::CancellationOutcomeUnknown);
                            }
                            return Ok(result);
                        }
                        Some(ExecutionOutcome::Unknown {
                            stop_failed: true, ..
                        }) => return Err(Error::CancellationFailedOutcomeUnknown),
                        Some(ExecutionOutcome::Unknown { .. }) if requested => {
                            return Err(Error::CancellationOutcomeUnknown)
                        }
                        Some(ExecutionOutcome::Unknown {
                            stage_error: Some(code),
                            ..
                        }) => {
                            let reason = match code.as_str() {
                                "TYPE" => "Accessの列型は精度を保って取り込めません",
                                "PRECISION" => "Accessの日時に秒未満があるか精度を確認できません",
                                "LIMIT" => "Access取込の行数または容量が上限を超えました",
                                "SCHEMA" => "Access取込中に列情報が変わりました",
                                "DATA" => "Accessの値を正確に取り込めません",
                                _ => return Err(Error::OutcomeUnknown),
                            };
                            return Err(Error::Sql(format!(
                                "{reason}。接続状態を確認してください"
                            )));
                        }
                        _ => return Err(Error::OutcomeUnknown),
                    }
                }
            })
            .await?;
        if cancellation.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if received.has_decimal {
            staging.mark_decimal();
        }
        staging
            .add_table_with_affinities(source, table, &received.columns, &received.affinities)
            .await?;
        for row in &received.rows {
            if cancellation.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            staging.push_row(source, table, row).await?;
        }
        if cancellation.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        staging.seal_table(source, table)
    }
    fn experimental_terminator(&self) -> Option<WorkerTerminator> {
        Some(self.terminator.clone())
    }
    async fn experimental_shutdown(&mut self) -> Result<()> {
        self.shutdown().await
    }
    async fn experimental_discard(&mut self) -> Result<()> {
        self.run(|session| {
            session
                .discard_and_close(Duration::from_secs(5))
                .map(|_| ())
                .map_err(|_| {
                    Error::Transaction("接続の終了を確認できません。SQLと接続状態は不明です".into())
                })
        })
        .await
    }
    fn cancellation_flag(&self) -> Option<Arc<AtomicBool>> {
        Some(self.cancellation.clone())
    }
    async fn estimated_plan(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        if !self.oracle || self.read_only {
            return Err(Error::Unsupported("Oracleの計画生成にはPLAN_TABLEへの一時書き込みが必要です。読み取り専用設定は解除しません。".into()));
        }
        let mut isolated = Self::connect(
            &self.plan_executable,
            &self.plan_connection,
            false,
            self.read_only,
        )
        .await?;
        isolated.set_oracle(true);
        if let (Some(schema), Some(raw)) = (&self.plan_schema, &self.oracle_default_schema) { isolated.initialize_oracle_schema(schema, raw).await?; }
        isolated.cancellation = self.cancellation.clone();
        crate::drivers::oracle_isolated_plan(&mut isolated, sql, args, max_rows).await
    }
    async fn execute(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        self.execute_mode(sql, args, max_rows, false).await
    }
    async fn execute_review_read(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        self.execute_mode(sql, args, max_rows, true).await
    }
    fn placeholder_style(&self) -> Placeholder {
        Placeholder::Question
    }
    async fn begin(&mut self) -> Result<()> {
        self.transaction(TransactionOperation::Begin).await
    }
    async fn commit(&mut self) -> Result<()> {
        self.transaction(TransactionOperation::Commit).await
    }
    async fn rollback(&mut self) -> Result<()> {
        self.transaction(TransactionOperation::Rollback).await
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        self.run(|s| Ok((!s.state_uncertain()).then_some(s.in_transaction())))
            .await
    }
    async fn list_children(&mut self, path: &[String]) -> Result<Vec<Node>> {
        if self.oracle {
            return self.oracle_tree(path).await;
        }
        if !self.access {
            return Err(Error::Unsupported(
                "試作ワーカーのOracleツリーは未検証です".into(),
            ));
        }
        if path.is_empty() {
            return Ok(vec![Node::new(NodeKind::Db, &self.name, true)]);
        }
        if path[0] != format!("db:{}", self.name) {
            return Ok(Vec::new());
        }
        if path.len() <= 2 {
            if path.len() == 2 && path[1] == "folder:indexes" {
                let indexes = self.indexes().await.ok_or_else(|| Error::Sql("Accessのインデックス情報を取得できません。ACE OLE DBとファイルのロック状態を確認してください".into()))?;
                return Ok(indexes
                    .into_iter()
                    .map(|index| {
                        let mut node = Node::new(NodeKind::Index, &index.name, false);
                        node.key = format!(
                            "index:{}",
                            serde_json::to_string(&[&index.table, &index.name]).unwrap_or_default()
                        );
                        node.sub = Some(index.table);
                        node
                    })
                    .collect());
            }
            let mut tables = self.metadata("Tables").await?;
            tables.extend(self.metadata("Views").await?);
            tables.retain(|row| {
                row.len() == 2
                    && !row[0].is_empty()
                    && !row[0].to_ascii_lowercase().starts_with("msys")
                    && (row[1].eq_ignore_ascii_case("TABLE") || row[1].eq_ignore_ascii_case("VIEW"))
            });
            tables.sort_by_cached_key(|r| r[0].to_lowercase());
            tables.dedup();
            if path.len() == 1 {
                let mut table = Node::new(NodeKind::Folder, "tables", true);
                table.label = "テーブル".into();
                table.count = Some(
                    tables
                        .iter()
                        .filter(|r| r[1].eq_ignore_ascii_case("TABLE"))
                        .count() as u64,
                );
                let mut result = vec![table];
                let views = tables
                    .iter()
                    .filter(|r| r[1].eq_ignore_ascii_case("VIEW"))
                    .count();
                if views > 0 {
                    let mut view = Node::new(NodeKind::Folder, "views", true);
                    view.label = "ビュー".into();
                    view.count = Some(views as u64);
                    result.push(view);
                }
                match self.indexes().await {
                    Some(indexes) if !indexes.is_empty() => {
                        let mut index = Node::new(NodeKind::Folder, "indexes", true);
                        index.label = "インデックス".into();
                        index.count = Some(indexes.len() as u64);
                        result.push(index);
                    }
                    None => {
                        let mut index = Node::new(NodeKind::Folder, "indexes", false);
                        index.label = "インデックス（取得できません）".into();
                        index.comment = Some("ACE OLE DBを利用できないか、ファイルがロックされている可能性があります".into());
                        result.push(index);
                    }
                    _ => {}
                }
                return Ok(result);
            }
            let (kind, expected) = match path[1].as_str() {
                "folder:tables" => (NodeKind::Table, "TABLE"),
                "folder:views" => (NodeKind::View, "VIEW"),
                _ => return Ok(Vec::new()),
            };
            return Ok(tables
                .into_iter()
                .filter(|r| r[1].eq_ignore_ascii_case(expected))
                .map(|r| Node::new(kind, &r[0], true))
                .collect());
        }
        if path.len() == 3 {
            let table = path[2]
                .strip_prefix("table:")
                .or_else(|| path[2].strip_prefix("view:"));
            let Some(table) = table else {
                return Ok(Vec::new());
            };
            let mut rows = self.metadata("Columns").await?;
            rows.retain(|r| r.len() == 4 && r[0] == table && !r[1].is_empty());
            rows.sort_by_key(|r| r[3].parse::<u32>().unwrap_or(u32::MAX));
            let is_table = path[2].starts_with("table:");
            let keys = if is_table {
                self.primary_keys(table).await
            } else {
                Some(Vec::new())
            };
            return Ok(rows
                .into_iter()
                .map(|row| {
                    let mut column = Node::new(NodeKind::Column, &row[1], false);
                    if !row[2].is_empty() {
                        column.sub = Some(row[2].clone());
                    }
                    if let Some(keys) = &keys {
                        if let Some(key) = keys
                            .iter()
                            .find(|key| key.name.eq_ignore_ascii_case(&row[1]))
                        {
                            column.pk = true;
                            column.pk_position = key.position.filter(|position| *position > 0);
                        }
                    } else if is_table {
                        column.pk_info_unavailable = true;
                        column.comment = Some("主キー情報は取得できません".into());
                    }
                    column
                })
                .collect());
        }
        Ok(Vec::new())
    }
    async fn schema(&mut self) -> Result<Schema> {
        if self.oracle {
            let mut rows = self.metadata("OracleColumns").await?;
            if let Some(schema) = &self.oracle_default_schema { rows.retain(|r| r.first() == Some(schema)); }
            return oracle_schema(rows);
        }
        let mut rows = self.metadata("Columns").await?;
        rows.retain(|r| {
            r.len() == 4
                && !r[0].is_empty()
                && !r[1].is_empty()
                && !r[0].to_ascii_lowercase().starts_with("msys")
        });
        rows.sort_by_cached_key(|r| {
            (
                r[0].to_lowercase(),
                r[0].clone(),
                r[3].parse::<u32>().unwrap_or(u32::MAX),
            )
        });
        let mut schema = Schema::default();
        for row in rows {
            if schema.tables.last().is_none_or(|t| t.0 != row[0]) {
                schema.tables.push((row[0].clone(), Vec::new()));
            }
            schema
                .tables
                .last_mut()
                .expect("table added")
                .1
                .push(row[1].clone());
        }
        Ok(schema)
    }
    async fn ping(&mut self) -> Result<()> {
        let sql = if self.access {
            "SELECT 1"
        } else {
            "SELECT 1 FROM DUAL"
        };
        self.execute(sql, &[], 1).await.map(|_| ())
    }
}

#[cfg(test)]
mod oracle_schema_tests {
    use super::oracle_schema;

    fn row(owner: &str, table: &str, column: &str, position: &str) -> Vec<String> {
        [owner, table, column, "NUMBER", position]
            .into_iter()
            .map(str::to_owned)
            .collect()
    }
    #[test]
    fn preserves_case_and_column_order_and_rejects_ambiguous_owners() {
        let schema = oracle_schema(vec![
            row("A", "T", "b", "2"),
            row("A", "T", "a", "1"),
            row("B", "t", "other", "1"),
        ])
        .unwrap();
        assert_eq!(schema.tables[0], ("T".into(), vec!["a".into(), "b".into()]));
        assert_eq!(schema.tables[1], ("t".into(), vec!["other".into()]));
        assert!(oracle_schema(vec![row("A", "T", "a", "1"), row("B", "T", "b", "1")]).is_err());
        assert!(oracle_schema(vec![row("", "T", "a", "1")]).is_err());
    }
}
