//! ODBC-free Access/Oracle adapters. Only bundled, fixed Java code runs in the child.
use crate::{
    drivers::Driver,
    error::{Error, Result},
    experimental_odbc_session::{AccessWriterUnavailable, ControlOutcome, ExperimentalWorkerSession, TransactionOperation},
    experimental_odbc_worker::{ExecutionOutcome, WorkerTerminator, WorkerTransport},
    sqlutil::{self, Placeholder},
    types::{BindValue, Node, NodeKind, QueryResult, Schema},
    ConnConfig,
};
use async_trait::async_trait;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

pub fn bundled_root() -> Result<PathBuf> {
    let exe = std::env::current_exe()
        .map_err(|_| Error::Connect("アプリの場所を確認できません".into()))?;
    let dir = exe
        .parent()
        .ok_or_else(|| Error::Connect("アプリの場所を確認できません".into()))?;
    #[cfg(target_os = "macos")]
    let dir = dir.join("../Resources");
    Ok(dir.join("direct-db"))
}
fn attribute(value: &str) -> String {
    let v = value.trim();
    if v.starts_with('{') && v.ends_with('}') {
        v[1..v.len() - 1].replace("}}", "}")
    } else {
        v.into()
    }
}
fn settings(cfg: &ConnConfig) -> Result<(bool, String)> {
    let access = crate::direct_db_kind(cfg)
        .ok_or_else(|| Error::Config("直接接続の設定が不正です".into()))?;
    let schema = cfg.default_schema_name()?;
    if access && schema.is_some() { return Err(Error::Config("Default schema is not supported for this connection".into())); }
    let attrs = crate::config::odbc_attributes(&cfg.odbc_conn_str);
    let mut values = std::collections::HashMap::new();
    for (k, v) in attrs {
        let key = k.to_ascii_lowercase();
        if !["driver", "dbq", "safesql_mode"].contains(&key.as_str())
            || values.insert(key, attribute(v)).is_some()
        {
            return Err(Error::Config(
                "直接接続に未対応または重複する属性があります".into(),
            ));
        }
    }
    let target = values
        .get("dbq")
        .filter(|s| !s.is_empty() && !s.contains('\0'))
        .ok_or_else(|| Error::Config("接続先を指定してください".into()))?;
    if access {
        if !Path::new(target).is_absolute()
            || !["mdb", "accdb"].iter().any(|e| {
                Path::new(target)
                    .extension()
                    .is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case(e))
            })
            || !Path::new(target).is_file()
        {
            return Err(Error::Config(
                "既存のAccessファイルを絶対パスで指定してください".into(),
            ));
        }
    } else if !target.starts_with("//")
        || target.contains([';', '\n', '\r'])
        || cfg.user.trim().is_empty()
    {
        return Err(Error::Config(
            "Oracleのホスト・ポート・サービス名とユーザー名を指定してください".into(),
        ));
    }
    let json = serde_json::json!({"kind":if access{"access"}else{"oracle"},"target":target,"user":cfg.user,"password":cfg.password.as_deref().unwrap_or(""),"readOnly":cfg.read_only,"defaultSchema":schema});
    Ok((access, json.to_string()))
}
pub struct DirectDriver {
    session: Arc<Mutex<ExperimentalWorkerSession>>,
    terminator: WorkerTerminator,
    cancellation: Arc<AtomicBool>,
    next_id: AtomicU64,
    access: bool,
    oracle: bool,
    read_only: bool,
    name: String,
    plan_config: ConnConfig,
    plan_root: PathBuf,
}
impl DirectDriver {
    pub async fn connect(cfg: &ConnConfig, root: &Path) -> Result<Self> {
        let (access, connection) = settings(cfg)?;
        #[cfg(not(target_os = "macos"))]
        let java = root.join(if cfg!(windows) {
            "runtime/bin/java.exe"
        } else {
            "runtime/bin/java"
        });
        #[cfg(target_os = "macos")]
        let java = root
            .join("runtime")
            .join(if cfg!(target_arch = "aarch64") {
                "aarch64"
            } else {
                "x64"
            })
            .join("bin/java");
        let worker = root.join("lib/veqsql-direct.jar");
        if !java.is_file() || !worker.is_file() {
            return Err(Error::Connect(
                "直接接続部品が見つかりません。同梱版をビルドまたは再インストールしてください"
                    .into(),
            ));
        }
        let cp = root.join("lib/*");
        let session = tokio::task::spawn_blocking(move || {
            let mut command = Command::new(java);
            command
                .arg("-Xms16m")
                .arg("-Xmx384m")
                .arg("-Dfile.encoding=UTF-8")
                .arg("-cp")
                .arg(cp)
                .arg("com.veqsql.DirectWorker");
            let transport = WorkerTransport::start_command(&mut command)?;
            ExperimentalWorkerSession::connect_transport(
                transport,
                &connection,
                access,
                Duration::from_secs(30),
            )
        })
        .await
        .map_err(|_| Error::Connect("直接接続部品を開始できません".into()))?
        .map_err(|error| {
            if access && error.get_ref().is_some_and(|cause| cause.is::<AccessWriterUnavailable>()) {
                Error::Connect("Accessファイルは別の書き込み接続で使用中、または書き込みできません。接続を閉じるか、ファイルの権限を確認してください".into())
            } else {
                Error::Connect("直接接続できません。接続先・権限・ファイル形式を確認してください".into())
            }
        })?;
        let terminator = session.terminator();
        Ok(Self {
            session: Arc::new(Mutex::new(session)),
            terminator,
            cancellation: Arc::new(AtomicBool::new(false)),
            next_id: AtomicU64::new(1),
            access,
            oracle: !access,
            read_only: cfg.read_only,
            name: cfg.name.clone(),
            plan_config: cfg.clone(),
            plan_root: root.to_owned(),
        })
    }
    async fn metadata(&self, kind: &'static str) -> Result<Vec<Vec<String>>> {
        let id = format!("meta-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let flag = self.cancellation.clone();
        self.run(move |session| {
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
                    Some(ExecutionOutcome::Query(r)) if !r.truncated && !requested => {
                        return Ok(r
                            .rows
                            .into_iter()
                            .map(|r| r.into_iter().map(|v| v.display()).collect())
                            .collect())
                    }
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

impl DirectDriver {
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
                            Error::OdbcOutcomeUnknown(code)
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
impl Driver for DirectDriver {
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
        let mut isolated = Self::connect(&self.plan_config, &self.plan_root).await?;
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
        if path.is_empty() {
            return Ok(vec![Node::new(NodeKind::Db, &self.name, true)]);
        }
        if path[0] != format!("db:{}", self.name) {
            return Ok(vec![]);
        }
        if self.oracle && path.len() == 1 {
            let rows = self.metadata("DirectTables").await?;
            let names: std::collections::BTreeSet<_> = rows
                .iter()
                .filter_map(|r| r.first()?.split_once('.').map(|x| x.0.to_owned()))
                .collect();
            return Ok(names
                .iter()
                .map(|n| Node::new(NodeKind::Schema, n, true))
                .collect());
        }
        if path.len() == 1 || self.oracle && path.len() == 2 {
            return Ok(vec![
                Node::new(NodeKind::Folder, "tables", true),
                Node::new(NodeKind::Folder, "views", true),
            ]);
        }
        let columns = self.metadata("DirectColumns").await?;
        if let Some(key) = path
            .last()
            .filter(|k| k.starts_with("table:") || k.starts_with("view:"))
        {
            let label = key.split_once(':').unwrap().1;
            let full = if self.oracle {
                format!(
                    "{}.{}",
                    path.get(1)
                        .and_then(|s| s.strip_prefix("schema:"))
                        .unwrap_or(""),
                    label
                )
            } else {
                label.to_owned()
            };
            let table = full.as_str();
            let mut nodes = Vec::new();
            for row in columns {
                if row.len() != 7 {
                    return Err(Error::Sql("列情報が不完全です".into()));
                }
                if row[0] == table {
                    let mut n = Node::new(NodeKind::Column, &row[1], false);
                    n.sub = Some(row[2].clone());
                    n.pk_position = row[4].parse::<u32>().ok().filter(|n| *n > 0);
                    n.pk = n.pk_position.is_some();
                    nodes.push(n);
                }
            }
            return Ok(nodes);
        }
        let views = path.last().is_some_and(|s| s == "folder:views");
        let rows = self.metadata("DirectTables").await?;
        Ok(rows
            .into_iter()
            .filter(|r| r.len() == 2 && (r[1] == "VIEW") == views)
            .filter(|r| {
                !self.oracle
                    || path.get(1).is_some_and(|s| {
                        r[0].starts_with(&format!("{}.", s.trim_start_matches("schema:")))
                    })
            })
            .map(|r| {
                Node::new(
                    if views {
                        NodeKind::View
                    } else {
                        NodeKind::Table
                    },
                    if self.oracle {
                        r[0].split_once('.').map(|x| x.1).unwrap_or(&r[0])
                    } else {
                        &r[0]
                    },
                    true,
                )
            })
            .collect())
    }
    async fn schema(&mut self) -> Result<Schema> {
        let mut tables = std::collections::BTreeMap::<String, Vec<String>>::new();
        for row in self.metadata("DirectColumns").await? {
            if row.len() != 7 {
                return Err(Error::Sql("列情報が不完全です".into()));
            }
            tables
                .entry(row[0].clone())
                .or_default()
                .push(row[1].clone());
        }
        Ok(Schema {
            tables: tables.into_iter().collect(),
        })
    }
    async fn write_column_types(&mut self, parts: &[String]) -> Result<Vec<(String, String)>> {
        let target = parts.join(".");
        let mut out = Vec::new();
        for r in self.metadata("DirectColumns").await? {
            if r.len() != 7 {
                return Err(Error::Sql("列情報が不完全です".into()));
            }
            if r[0] == target
                || self.oracle
                    && parts.len() == 1
                    && r[0].split_once('.').is_some_and(|x| x.1 == target)
            {
                if r[5] == "true" || r[6] == "true" {
                    return Err(Error::Unsupported(
                        "自動生成列を持つ表への結果反映は未対応です".into(),
                    ));
                }
                out.push((r[1].clone(), r[2].clone()));
            }
        }
        if out.is_empty() {
            return Err(Error::Sql("更新対象表の列を確認できません".into()));
        }
        Ok(out)
    }
    async fn write_primary_keys(&mut self, parts: &[String]) -> Result<Vec<String>> {
        let target = parts.join(".");
        let mut keys = Vec::new();
        for r in self.metadata("DirectColumns").await? {
            if r.len() == 7
                && (r[0] == target
                    || self.oracle
                        && parts.len() == 1
                        && r[0].split_once('.').is_some_and(|x| x.1 == target))
            {
                if let Ok(n) = r[4].parse::<u32>() {
                    if n > 0 {
                        keys.push((n, r[1].clone()));
                    }
                }
            }
        }
        keys.sort_by_key(|x| x.0);
        Ok(keys.into_iter().map(|x| x.1).collect())
    }
    async fn ping(&mut self) -> Result<()> {
        self.execute(
            if self.access {
                "SELECT 1"
            } else {
                "SELECT 1 FROM DUAL"
            },
            &[],
            1,
        )
        .await
        .map(|_| ())
    }
    async fn access_index_keys(
        &mut self,
        table: &str,
    ) -> Result<Option<Vec<(String, String, u32)>>> {
        if !self.access {
            return Ok(None);
        }
        Ok(Some(
            self.metadata("DirectIndexes")
                .await?
                .into_iter()
                .filter_map(|row| {
                    let [source, index, column, ordinal] = row.try_into().ok()?;
                    (source == table).then_some((index, column, ordinal.parse().ok()?))
                })
                .collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cfg(driver: &str, target: &str) -> ConnConfig {
        serde_json::from_value(serde_json::json!({"id":"profile","name":"profile","kind":"odbc","user":"user","odbc_conn_str":format!("Driver={{{driver}}};DBQ={{{target}}};")})).unwrap()
    }
    #[test]
    fn direct_profiles_preserve_the_existing_config_shape() {
        let a = cfg("VeqSQL Access Direct", "unused.accdb");
        let o = cfg("VeqSQL Oracle Direct", "//localhost:1521/FREEPDB1");
        assert_eq!(crate::direct_db_kind(&a), Some(true));
        assert_eq!(crate::direct_db_kind(&o), Some(false));
        assert!(crate::drivers::uses_access_sql(&a));
        assert!(crate::drivers::uses_oracle_sql(&o));
        assert!(settings(&o).is_ok());
        assert_eq!(
            crate::direct_db_kind(&cfg("Microsoft Access Driver (*.mdb, *.accdb)", "file")),
            None
        );
    }
    #[test]
    fn ambiguous_or_credential_attributes_never_reach_the_worker() {
        for extra in [
            "Driver={VeqSQL Oracle Direct};",
            "DBQ={//other:1521/db};",
            "PWD=secret;",
            "DSN=external;",
            "jdbcUrl=arbitrary;",
        ] {
            let mut c = cfg("VeqSQL Oracle Direct", "//localhost:1521/db");
            c.odbc_conn_str.push_str(extra);
            assert!(settings(&c).is_err());
        }
    }
    #[test]
    fn access_requires_an_existing_absolute_file() {
        let mut c = cfg("VeqSQL Access Direct", "not-created.accdb");
        assert!(settings(&c).is_err());
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("日本語.accdb");
        std::fs::write(&file, []).unwrap();
        c.odbc_conn_str = format!(
            "Driver={{VeqSQL Access Direct}};DBQ={{{}}};",
            file.display()
        );
        assert!(settings(&c).is_ok());
        assert!(!dir.path().join("not-created.accdb").exists());
    }
}
