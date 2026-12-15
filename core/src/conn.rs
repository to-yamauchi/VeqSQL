//! セッション（接続1本＋トランザクション状態）。UIから見える窓口。

use crate::config::ConnConfig;
use crate::drivers::{self, Driver};
use crate::error::{Error, Result};
use crate::sqlutil;
use crate::types::{
    BindValue, Node, Param, QueryResult, Schema, DEFAULT_MAX_ROWS, MAX_SCRIPT_RESULT_BYTES,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    Arc,
};
use std::time::Instant;

mod explain;

static NEXT_SESSION_INSTANCE: AtomicU64 = AtomicU64::new(1);
pub(crate) fn next_session_instance() -> Result<u64> {
    NEXT_SESSION_INSTANCE
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| Error::Config("接続の識別子を作成できません".into()))
}

#[derive(Clone, Copy)]
enum ExecutionMode {
    Standard,
    #[cfg(feature = "sqlite")]
    ReviewRead,
    #[cfg(feature = "sqlite")]
    ReviewedMutation,
}

/// An outer savepoint enclosing one comparison-producing execution.
/// It is bound to the session that created it and must be released or rolled back.
#[cfg(feature = "sqlite")]
pub struct ComparisonCheckpoint {
    session_instance: u64,
    name: String,
    started_transaction: bool,
}

pub struct Session {
    instance_id: u64,
    pub config: ConnConfig,
    driver: Box<dyn Driver>,
    in_tx: bool,
    tx_state_uncertain: bool,
    review_rollback_required: bool,
    pending_comparison: Option<u64>,
    recent_comparison_ack: Option<u64>,
    #[cfg(feature = "sqlite")]
    delivery_checkpoint: Option<ComparisonCheckpoint>,
    script_stop: Arc<AtomicBool>,
    /// true の間、COMMIT/ROLLBACKされるまで自動コミットしない。
    pub max_rows: usize,
    /// 一回のスクリプトで保持する結果の概算容量上限。
    pub max_script_result_bytes: usize,
}

impl Session {
    #[cfg(test)]
    pub(crate) fn with_test_driver(config: ConnConfig, driver: Box<dyn Driver>) -> Self {
        Self { instance_id: next_session_instance().unwrap(), config, driver, in_tx: false,
            tx_state_uncertain: false, review_rollback_required: false, pending_comparison: None, recent_comparison_ack: None,
            #[cfg(feature = "sqlite")] delivery_checkpoint: None,
            script_stop: Arc::new(AtomicBool::new(false)), max_rows: DEFAULT_MAX_ROWS,
            max_script_result_bytes: MAX_SCRIPT_RESULT_BYTES }
    }

    pub fn tls_state(&self) -> crate::config::TlsState {
        use crate::config::{DbKind, TlsState};
        match self.config.kind {
            DbKind::Sqlite => TlsState::NotApplicable,
            DbKind::Odbc => TlsState::DriverDependent,
            _ => self.driver.tls_state(),
        }
    }
    pub fn instance_id(&self) -> u64 {
        self.instance_id
    }
    pub(crate) async fn write_column_types(
        &mut self,
        parts: &[String],
    ) -> Result<Vec<(String, String)>> {
        self.driver.write_column_types(parts).await
    }
    pub(crate) async fn write_primary_keys(&mut self, parts: &[String]) -> Result<Vec<String>> {
        self.driver.write_primary_keys(parts).await
    }
    #[cfg(feature = "postgres")]
    pub fn postgres_cancellation(&self) -> Option<crate::drivers::PgCancellation> {
        self.driver.postgres_cancellation()
    }
    #[cfg(feature = "postgres")]
    pub fn mark_postgres_cancellation_uncertain(&mut self) {
        self.driver.mark_postgres_cancellation_uncertain();
        self.in_tx = true;
        self.tx_state_uncertain = true;
    }
    #[cfg(feature = "mysql")]
    pub fn mysql_cancellation(&self) -> Option<crate::drivers::MysqlCancellation> {
        self.driver.mysql_cancellation()
    }
    #[cfg(feature = "mysql")]
    pub fn mark_mysql_cancellation_uncertain(&mut self) {
        self.driver.mark_mysql_cancellation_uncertain();
        self.in_tx = true;
        self.tx_state_uncertain = true;
    }
    /// Reject subsequent operations when cancellation races with completion.
    pub async fn mark_inflight_cancellation_uncertain(&mut self) {
        let _ = self.driver.interrupt_inflight().await;
        self.in_tx = true;
        self.tx_state_uncertain = true;
    }
    /// 緊急終了がSQL完了と競合した場合も結果・Tx状態を確定しない。
    #[cfg(feature = "odbc-worker-experimental")]
    pub fn mark_experimental_termination_uncertain(&mut self) {
        self.in_tx = true;
        self.tx_state_uncertain = true;
    }
    /// 試作用ワーカーの緊急終了ハンドル。操作前に未コミットの破棄を確認すること。
    #[cfg(feature = "odbc-worker-experimental")]
    pub fn experimental_terminator(
        &self,
    ) -> Option<crate::experimental_odbc_worker::WorkerTerminator> {
        self.driver.experimental_terminator()
    }
    /// 未コミットや状態不明のない試作ODBCワーカーを明示的に終了する。
    #[cfg(feature = "odbc-worker-experimental")]
    pub async fn experimental_shutdown(&mut self) -> Result<()> {
        if self.in_tx || self.tx_state_uncertain {
            return Err(Error::Transaction(
                "未コミットまたは状態不明の接続はクリーンに終了できません".into(),
            ));
        }
        self.driver.experimental_shutdown().await
    }
    /// 呼び出し元は未コミット変更の破棄と結果不明を事前に確認する。
    #[cfg(feature = "odbc-worker-experimental")]
    pub async fn experimental_discard(&mut self) -> Result<()> {
        self.driver.experimental_discard().await
    }
    /// 明示されたWindowsワーカーで接続する。製品版と分離検証で共通利用する。
    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    pub async fn open_experimental_odbc(
        mut config: ConnConfig,
        executable: &std::path::Path,
    ) -> Result<Self> {
        if config.kind != crate::DbKind::Odbc {
            return Err(Error::Config("試作ワーカーにはODBC接続が必要です".into()));
        }
        config.load_password()?;
        let connection = drivers::experimental_odbc_connection_string(&config)?;
        let mut driver = crate::experimental_odbc_driver::ExperimentalOdbcDriver::connect(
            executable,
            &connection,
            drivers::uses_access_sql(&config),
            config.read_only,
        )
        .await?;
        driver.set_name(&config.name);
        driver.set_access_config(&config);
        driver.set_oracle(drivers::experimental_is_oracle(&config));
        if let Some(schema) = config.quoted_default_schema()? {
            if !drivers::experimental_is_oracle(&config) { return Err(Error::Config("Default schema is not supported for this connection".into())); }
            driver.initialize_oracle_schema(&schema, config.default_schema_name()?.expect("validated schema")).await?;
        }
        Ok(Self {
            instance_id: next_session_instance()?,
            config,
            driver: Box::new(driver),
            in_tx: false,
            tx_state_uncertain: false,
            review_rollback_required: false, pending_comparison: None, recent_comparison_ack: None,
            #[cfg(feature = "sqlite")] delivery_checkpoint: None,
            script_stop: Arc::new(AtomicBool::new(false)),
            max_rows: DEFAULT_MAX_ROWS,
            max_script_result_bytes: MAX_SCRIPT_RESULT_BYTES,
        })
    }
    /// 現在の物理接続を使用するため、未コミットの変更もこの接続から読める。
    #[cfg(feature = "sqlite")]
    pub async fn stage_table(
        &mut self,
        source: &str,
        table: &str,
        staging: &mut crate::federated::Staging,
    ) -> Result<()> {
        self.stage_table_with_cancel(source, table, staging, Arc::new(AtomicBool::new(false)))
            .await
    }

    #[cfg(feature = "sqlite")]
    pub async fn stage_table_with_cancel(
        &mut self,
        source: &str,
        table: &str,
        staging: &mut crate::federated::Staging,
        cancellation: Arc<AtomicBool>,
    ) -> Result<()> {
        let result = self
            .driver
            .stage_table(source, table, staging, cancellation)
            .await;
        let result = match result {
            Ok(()) => self.synchronize_transaction_state().await.map(|_| ()),
            Err(error) => Err(error),
        };
        if result.is_err() {
            staging.abort();
            if matches!(
                self.config.kind,
                crate::DbKind::Odbc | crate::DbKind::Mysql | crate::DbKind::Mssql
            ) {
                self.in_tx = true;
                self.tx_state_uncertain = true;
            } else if self.config.kind == crate::DbKind::Postgres {
                let _ = self.synchronize_transaction_state().await;
            }
        }
        result
    }
    pub async fn open(mut config: ConnConfig) -> Result<Self> {
        config.load_password()?;
        let driver = drivers::connect(&config).await?;
        Ok(Self {
            instance_id: next_session_instance()?,
            config,
            driver,
            in_tx: false,
            tx_state_uncertain: false,
            review_rollback_required: false, pending_comparison: None, recent_comparison_ack: None,
            #[cfg(feature = "sqlite")] delivery_checkpoint: None,
            script_stop: Arc::new(AtomicBool::new(false)),
            max_rows: DEFAULT_MAX_ROWS,
            max_script_result_bytes: MAX_SCRIPT_RESULT_BYTES,
        })
    }

    /// Explicit bundled worker root for embedding and isolated integration tests.
    #[cfg(feature = "direct-worker")]
    pub async fn open_direct(mut config: ConnConfig, root: &std::path::Path) -> Result<Self> {
        config.load_password()?;
        let driver: Box<dyn Driver> =
            Box::new(crate::direct_db::DirectDriver::connect(&config, root).await?);
        Ok(Self {
            instance_id: next_session_instance()?,
            config,
            driver,
            in_tx: false,
            tx_state_uncertain: false,
            review_rollback_required: false, pending_comparison: None, recent_comparison_ack: None,
            #[cfg(feature = "sqlite")] delivery_checkpoint: None,
            script_stop: Arc::new(AtomicBool::new(false)),
            max_rows: DEFAULT_MAX_ROWS,
            max_script_result_bytes: MAX_SCRIPT_RESULT_BYTES,
        })
    }

    pub fn in_transaction(&self) -> bool {
        self.in_tx
    }

    pub fn transaction_state_uncertain(&self) -> bool {
        self.tx_state_uncertain
    }

    /// 接続を占有せずに停止要求を送るためのフラグ（対応ドライバーのみ）。
    pub fn cancellation_flag(&self) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
        self.driver.cancellation_flag()
    }

    /// 現在の文が戻った後、スクリプトの次の文を開始しないためのフラグ。
    pub fn script_stop_flag(&self) -> Arc<AtomicBool> {
        self.script_stop.clone()
    }

    /// 実行時と同じ方言で文を分割する。
    pub fn split_script(&self, sql: &str) -> Vec<String> {
        if drivers::uses_access_sql(&self.config) {
            return sqlutil::split_access_statements(sql);
        }
        match self.config.kind {
            crate::config::DbKind::Postgres => sqlutil::split_postgres_statements(sql),
            crate::config::DbKind::Mssql => sqlutil::split_mssql_statements(sql),
            _ => sqlutil::split_statements(sql),
        }
    }

    /// 進捗に公開してよい固定のSQL種類。本文や識別子は返さない。
    pub fn progress_statement_kind(&self, statement: &str) -> &'static str {
        let masked = if drivers::uses_access_sql(&self.config) {
            sqlutil::mask_access(statement)
        } else {
            match self.config.kind {
                crate::config::DbKind::Postgres => sqlutil::mask_postgres(statement),
                crate::config::DbKind::Mssql => sqlutil::mask_mssql(statement),
                _ => sqlutil::mask(statement),
            }
        };
        let first = masked
            .trim_start()
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        match first.as_str() {
            "SELECT" => "SELECT",
            "INSERT" => "INSERT",
            "UPDATE" => "UPDATE",
            "DELETE" => "DELETE",
            "CREATE" => "CREATE",
            "ALTER" => "ALTER",
            "DROP" => "DROP",
            "MERGE" => "MERGE",
            "TRUNCATE" => "TRUNCATE",
            "EXPLAIN" => "EXPLAIN",
            _ => "SQL",
        }
    }

    /// 比較の再実行には、結果を返した単一のSELECTだけを許可する。
    pub fn comparison_select(&self, sql: &str) -> Result<String> {
        if self.config.kind == crate::DbKind::Postgres
            && sqlutil::mask_postgres(sql) != sqlutil::mask_postgres_standard_strings(sql)
        {
            return Err(Error::Sql(
                "比較ではPostgreSQLの文字列解釈が曖昧なSQLを再実行できません".into(),
            ));
        }
        #[cfg(feature = "mysql")]
        if self.config.kind == crate::DbKind::Mysql && sqlutil::mysql_has_executable_comment(sql) {
            return Err(Error::Sql(
                "比較ではMySQL・MariaDBの実行可能コメントを含むSQLを再実行できません".into(),
            ));
        }
        if self.config.kind == crate::DbKind::Mysql
            && sqlutil::mysql_statement_boundaries_ambiguous(sql)
        {
            return Err(Error::Sql(
                "SQLモードによって文の区切りが変わるため再実行できません".into(),
            ));
        }
        let statements = self.split_script(sql);
        if statements.len() != 1 {
            return Err(Error::Sql(
                "比較の再実行にはSELECTを1文ずつ指定してください".into(),
            ));
        }
        let statement = &statements[0];
        let masked = if drivers::uses_access_sql(&self.config) {
            sqlutil::mask_access(statement)
        } else {
            match self.config.kind {
                crate::DbKind::Postgres => sqlutil::mask_postgres(statement),
                crate::DbKind::Mssql => sqlutil::mask_mssql(statement),
                _ => sqlutil::mask(statement),
            }
        };
        let first = masked
            .trim_start()
            .trim_start_matches('(')
            .trim_start()
            .split(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or("");
        let safe = if self.config.kind == crate::DbKind::Mssql {
            sqlutil::is_mssql_read_only_safe(&masked)
        } else {
            sqlutil::is_read_only_safe_masked(&masked)
        };
        if matches!(
            self.config.kind,
            crate::DbKind::Postgres | crate::DbKind::Mysql
        ) {
            let normalized = masked.to_ascii_lowercase();
            let words: Vec<_> = normalized
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
                .filter(|word| !word.is_empty())
                .collect();
            let locking = words.windows(2).any(|w| w == ["for", "share"])
                || words.windows(3).any(|w| w == ["for", "key", "share"])
                || words.windows(4).any(|w| {
                    w == ["for", "no", "key", "update"] || w == ["lock", "in", "share", "mode"]
                });
            if locking {
                return Err(Error::Sql(
                    "比較ではロックを取得するSELECTを再実行できません".into(),
                ));
            }
        }
        if self.config.kind == crate::DbKind::Mssql
            && sqlutil::mssql_may_have_strong_lock_hint(&masked)
        {
            return Err(Error::Sql("比較ではロックヒントを含む可能性があるSQLを再実行できません。識別子の場合は角括弧で囲んでください".into()));
        }
        let words: Vec<_> = masked
            .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .filter(|word| !word.is_empty())
            .collect();
        let sequence_change = match self.config.kind {
            crate::DbKind::Postgres => {
                let quoted = statement.to_ascii_lowercase();
                // U&"..." can encode any function name (including nextval/setval),
                // with an optional custom UESCAPE. Treat it conservatively.
                let chars: Vec<_> = statement.chars().zip(masked.chars()).collect();
                let unicode_identifier = chars.windows(3).any(|w| {
                    w[0].1.eq_ignore_ascii_case(&'u') && w[1].1 == '&' && w[2] == ('"', ' ')
                });
                words.iter().any(|word| {
                    word.eq_ignore_ascii_case("nextval") || word.eq_ignore_ascii_case("setval")
                }) || quoted.contains("\"nextval\"")
                    || quoted.contains("\"setval\"")
                    || unicode_identifier
            }
            crate::DbKind::Mssql => words.windows(3).any(|w| {
                w[0].eq_ignore_ascii_case("next")
                    && w[1].eq_ignore_ascii_case("value")
                    && w[2].eq_ignore_ascii_case("for")
            }),
            crate::DbKind::Odbc if drivers::uses_oracle_sql(&self.config) => {
                // Oracle sequence NEXTVAL advances even though the statement is SELECT.
                // Treat quoted identifiers conservatively as well.
                words.iter().any(|word| word.eq_ignore_ascii_case("nextval"))
                    || statement.to_ascii_lowercase().contains("\"nextval\"")
            }
            _ => false,
        };
        if sequence_change {
            return Err(Error::Sql(
                "比較ではシーケンスを変更する可能性のあるSELECTを再実行できません".into(),
            ));
        }
        let select = first.eq_ignore_ascii_case("select")
            || (first.eq_ignore_ascii_case("with") && sqlutil::with_has_top_level_select(&masked));
        if !select || !safe {
            return Err(Error::Sql(
                "比較では読み取り用のSELECTだけを再実行できます".into(),
            ));
        }
        Ok(statement.clone())
    }

    /// 1文のSELECTに対し、実行せずに計画を表示するSQLを作る。
    pub fn explain_statement(&self, sql: &str) -> Result<String> {
        if self.config.kind == crate::DbKind::Postgres
            && sqlutil::mask_postgres(sql) != sqlutil::mask_postgres_standard_strings(sql)
        {
            return Err(Error::Sql(
                "PostgreSQLの文字列解釈が曖昧なため分析できません".into(),
            ));
        }
        let prefix = match self.config.kind {
            crate::DbKind::Sqlite => "EXPLAIN QUERY PLAN",
            crate::DbKind::Postgres => "EXPLAIN (FORMAT JSON)",
            crate::DbKind::Mysql => "EXPLAIN",
            crate::DbKind::Mssql => "",
            crate::DbKind::Odbc if drivers::uses_oracle_sql(&self.config) => "",
            _ => {
                return Err(Error::Unsupported(
                    "この接続先の実行計画にはまだ対応していません".into(),
                ))
            }
        };
        if self.config.kind == crate::DbKind::Mysql
            && sqlutil::mysql_statement_boundaries_ambiguous(sql)
        {
            return Err(Error::Sql(
                "SQLモードによって文の区切りが変わるため分析できません".into(),
            ));
        }
        let statements = self.split_script(sql);
        if statements.len() != 1 {
            return Err(Error::Sql("分析するSELECTを1文だけ選択してください".into()));
        }
        let statement = &statements[0];
        let masked = match self.config.kind {
            crate::DbKind::Postgres => sqlutil::mask_postgres(statement),
            crate::DbKind::Mssql => sqlutil::mask_mssql(statement),
            _ => sqlutil::mask(statement),
        };
        let first = masked
            .trim_start()
            .trim_start_matches('(')
            .trim_start()
            .split(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or("");
        if !["select", "with"]
            .iter()
            .any(|s| first.eq_ignore_ascii_case(s))
            || !(if self.config.kind == crate::DbKind::Mssql {
                sqlutil::is_mssql_read_only_safe(&masked)
            } else {
                sqlutil::is_read_only_safe_masked(&masked)
            })
        {
            return Err(Error::Sql(
                "分析できるのは読み取り専用のSELECT 1文です".into(),
            ));
        }
        Ok(if prefix.is_empty() {
            statement.clone()
        } else {
            format!("{prefix}\n{statement}")
        })
    }

    /// 複数文のスクリプトを順に実行し、文ごとの結果を返す。
    /// 途中でエラーになった場合は、そこまでの結果とエラーを返す（`Err` は最後の要素）。
    /// `params` は SQL中の `:name` に対応する値（その文で使われるものだけがバインドされる）。
    pub async fn run_script(&mut self, sql: &str, params: &[Param]) -> Vec<Result<QueryResult>> {
        self.run_script_with_progress(sql, params, None).await
    }

    /// 実際に開始する文の1始まりの番号だけを通知する。SQL本文は共有しない。
    pub async fn run_script_with_progress(
        &mut self,
        sql: &str,
        params: &[Param],
        progress: Option<Arc<AtomicUsize>>,
    ) -> Vec<Result<QueryResult>> {
        self.run_script_inner(sql, params, progress, false).await
    }

    /// エディタで更新文を実行する直前にトランザクションを開始し、確定は呼び出し元に任せる。
    pub async fn run_script_with_auto_transaction(
        &mut self,
        sql: &str,
        params: &[Param],
        progress: Option<Arc<AtomicUsize>>,
    ) -> Vec<Result<QueryResult>> {
        self.run_script_inner(sql, params, progress, true).await
    }

    #[cfg(feature = "sqlite")]
    pub async fn run_script_with_write_review(
        &mut self,
        sql: &str,
        params: &[Param],
        progress: Option<Arc<AtomicUsize>>,
        review: &mut crate::write_review::Reviewer<'_>,
    ) -> Vec<Result<QueryResult>> {
        self.run_script_with_write_review_limit(sql, params, progress, Default::default(), review)
            .await
    }

    #[cfg(feature = "sqlite")]
    pub async fn run_script_with_write_review_limit(
        &mut self,
        sql: &str,
        params: &[Param],
        progress: Option<Arc<AtomicUsize>>,
        limit: crate::write_review::ReviewLimit,
        review: &mut crate::write_review::Reviewer<'_>,
    ) -> Vec<Result<QueryResult>> {
        self.run_script_with_write_policy(sql, params, progress, limit, false, review)
            .await
    }

    #[cfg(feature = "sqlite")]
    pub async fn run_script_with_write_policy(
        &mut self,
        sql: &str,
        params: &[Param],
        progress: Option<Arc<AtomicUsize>>,
        limit: crate::write_review::ReviewLimit,
        reject_unverified: bool,
        review: &mut crate::write_review::Reviewer<'_>,
    ) -> Vec<Result<QueryResult>> {
        self.run_script_with_production_review(sql, params, progress, limit, reject_unverified, false, review).await
    }

    #[cfg(feature = "sqlite")]
    pub async fn run_script_with_production_review(
        &mut self, sql: &str, params: &[Param], progress: Option<Arc<AtomicUsize>>,
        limit: crate::write_review::ReviewLimit, reject_unverified: bool,
        production_review: bool, review: &mut crate::write_review::Reviewer<'_>,
    ) -> Vec<Result<QueryResult>> {
        self.run_script_loop(sql, params, progress, true, Some((limit, reject_unverified, production_review, review))).await
    }

    /// Run a script in order, returning actual comparisons separately from
    /// explicitly approved writes for which comparison was unavailable.
    #[cfg(feature = "sqlite")]
    pub async fn run_script_with_automatic_write_comparison(
        &mut self, sql: &str, params: &[Param], progress: Option<Arc<AtomicUsize>>,
        limit: crate::write_review::ReviewLimit, reject_unverified: bool,
        review: &mut crate::write_review::Reviewer<'_>,
    ) -> Vec<crate::write_review::AutomaticWriteOutcome> {
        if let Err(error)=self.settle_acknowledged_comparison().await {
            return vec![crate::write_review::AutomaticWriteOutcome {statement:String::new(),result:Err(error)}];
        }
        self.recent_comparison_ack = None;
        use crate::write_review::{AutomaticWriteOutcome, AutomaticWriteResult as Output, Preview};
        let mut outcomes = Vec::new();
        if self.review_rollback_required || self.tx_state_uncertain {
            outcomes.push(AutomaticWriteOutcome {statement:String::new(),result:Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into()))});
            return outcomes;
        }
        if self.config.kind == crate::DbKind::Postgres
            && sqlutil::mask_postgres(sql) != sqlutil::mask_postgres_standard_strings(sql) {
            outcomes.push(AutomaticWriteOutcome {statement:String::new(),result:Err(Error::Sql("PostgreSQLの文字列解釈が曖昧なため実行できません。ドル引用などを使用してください。".into()))});
            return outcomes;
        }
        if self.config.kind == crate::DbKind::Mysql && sqlutil::mysql_statement_boundaries_ambiguous(sql) {
            outcomes.push(AutomaticWriteOutcome {statement:String::new(),result:Err(Error::Sql("SQLモードによって文の区切りが変わるため実行できません。引用符やコメントの書き方を確認してください。".into()))});
            return outcomes;
        }
        let statements=self.split_script(sql);let count=statements.len();let mut retained=0usize;
        let masks:Vec<_>=statements.iter().map(|stmt| if drivers::uses_access_sql(&self.config) {sqlutil::mask_access(stmt)} else {
            match self.config.kind {crate::DbKind::Postgres=>sqlutil::mask_postgres(stmt),crate::DbKind::Mssql=>sqlutil::mask_mssql(stmt),_=>sqlutil::mask(stmt)}
        }).collect();
        let writes=masks.iter().any(|mask| {
            let first=sqlutil::first_word_masked(mask);
            matches!(first.as_str(),"insert"|"update"|"delete"|"merge"|"replace"|"upsert") || (first=="with" && !sqlutil::is_read_only_safe_masked(mask))
        });
        let transaction_control=masks.iter().any(|mask| matches!(sqlutil::first_word_masked(mask).as_str(),"commit"|"rollback"|"end"));
        if writes && transaction_control {
            outcomes.push(AutomaticWriteOutcome {statement:String::new(),result:Err(Error::Sql("自動比較を確認するため、更新とコミット／ロールバックは別々に実行してください。".into()))});
            return outcomes;
        }
        for (index, stmt) in statements.into_iter().enumerate() {
            if self.script_stop.load(Ordering::Acquire) || self.cancellation_flag().is_some_and(|flag| flag.load(Ordering::Acquire)) {
                outcomes.push(AutomaticWriteOutcome {statement:stmt,result:Err(Error::Cancelled)});break;
            }
            if let Some(progress)=&progress {progress.store(index+1,Ordering::Release);}
            let masked=if drivers::uses_access_sql(&self.config) {sqlutil::mask_access(&stmt)} else {
                match self.config.kind {crate::DbKind::Postgres=>sqlutil::mask_postgres(&stmt),crate::DbKind::Mssql=>sqlutil::mask_mssql(&stmt),_=>sqlutil::mask(&stmt)}
            };
            let first=sqlutil::first_word_masked(&masked);
            // A WITH clause can contain or precede a mutation. Treat it as
            // unverified rather than silently bypassing the comparison review.
            let with_write=first=="with" && !sqlutil::is_read_only_safe_masked(&masked);
            let write=matches!(first.as_str(),"insert"|"update"|"delete"|"merge") || with_write;
            let result=if write {
                let compared=if with_write {
                    Err(Error::ComparisonUnavailable("このSQLは自動比較の対象にできません。".into()))
                } else { self.run_compared_write(&stmt,params,limit,review).await };
                match compared {
                    Ok(compared)=>Ok(Output::Compared(compared)),
                    Err(Error::ComparisonUnavailable(reason)) if !reject_unverified && !self.config.read_only => {
                        let approved=review(Preview {target_name:self.config.name.clone(),table:stmt.clone(),operation:"unverified",rows:None,
                            object_names:None,unverified:true,comparison_reason:Some(reason),before:QueryResult::default(),after:QueryResult::default()}).await;
                        if !approved || self.script_stop.load(Ordering::Acquire)
                            || self.cancellation_flag().is_some_and(|flag|flag.load(Ordering::Acquire)) {
                            Err(Error::Cancelled)
                        } else {
                            self.run_reviewed_statement(&stmt,params,limit,reject_unverified,review,false,false).await.map(Output::Uncompared)
                        }
                    },
                    Err(error)=>Err(error),
                }
            } else {
                self.run_reviewed_statement(&stmt,params,limit,reject_unverified,review,false,false).await.map(Output::Normal)
            };
            let failed=result.is_err();
            if let Ok(output)=&result {
                retained=retained.saturating_add(match output {
                    Output::Normal(result)|Output::Uncompared(result)=>result.estimated_bytes(),
                    Output::Compared(compared)=>compared.result.estimated_bytes().saturating_add(compared.before.estimated_bytes()).saturating_add(compared.after.estimated_bytes()).saturating_add(compared.comparison.estimated_bytes()),
                });
            }
            outcomes.push(AutomaticWriteOutcome {statement:stmt,result});
            if failed || self.tx_state_uncertain {break;}
            if retained>=self.max_script_result_bytes && index+1<count {
                outcomes.push(AutomaticWriteOutcome {statement:String::new(),result:Err(Error::Sql("結果の合計容量が上限に達したため、後続SQLは実行されませんでした".into()))});break;
            }
        }
        outcomes
    }

    async fn run_script_inner(
        &mut self,
        sql: &str,
        params: &[Param],
        progress: Option<Arc<AtomicUsize>>,
        auto_transaction: bool,
    ) -> Vec<Result<QueryResult>> {
        self.run_script_loop(sql, params, progress, auto_transaction, None)
            .await
    }

    async fn run_script_loop(
        &mut self,
        sql: &str,
        params: &[Param],
        progress: Option<Arc<AtomicUsize>>,
        auto_transaction: bool,
        #[cfg(feature = "sqlite")] mut review: Option<(
            crate::write_review::ReviewLimit,
            bool,
            bool,
            &mut crate::write_review::Reviewer<'_>,
        )>,
        #[cfg(not(feature = "sqlite"))] _review: Option<()>,
    ) -> Vec<Result<QueryResult>> {
        let mut out = Vec::new();
        if self.review_rollback_required {
            return vec![Err(Error::Transaction("更新前確認の処理状態が不明です。SQLを再実行する前にロールバックまたは再接続してください。".into()))];
        }
        #[cfg(feature = "sqlite")]
        if let Err(error)=self.settle_acknowledged_comparison().await { return vec![Err(error)]; }
        if self.config.kind == crate::config::DbKind::Postgres
            && sqlutil::mask_postgres(sql) != sqlutil::mask_postgres_standard_strings(sql)
        {
            return vec![Err(Error::Sql("PostgreSQLの文字列解釈が曖昧なため実行できません。ドル引用などを使用してください。".into()))];
        }
        if self.config.kind == crate::config::DbKind::Mysql
            && sqlutil::mysql_statement_boundaries_ambiguous(sql)
        {
            return vec![Err(Error::Sql("SQLモードによって文の区切りが変わるため実行できません。引用符やコメントの書き方を確認してください。".into()))];
        }
        let statements = self.split_script(sql);
        let cancellation = self.cancellation_flag();
        let count = statements.len();
        let mut retained = 0usize;
        for (index, stmt) in statements.into_iter().enumerate() {
            if self.script_stop.load(Ordering::Acquire)
                || cancellation
                    .as_ref()
                    .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
            {
                out.push(Err(Error::Cancelled));
                break;
            }
            if let Some(progress) = &progress {
                progress.store(index + 1, Ordering::Release);
            }
            #[cfg(feature = "sqlite")]
            let r = if let Some((limit, reject_unverified, production_review, review)) = review.as_mut() {
                self.run_reviewed_statement(&stmt, params, *limit, *reject_unverified, *review, false, *production_review)
                    .await
            } else {
                self.run_one(&stmt, params, auto_transaction).await
            };
            #[cfg(not(feature = "sqlite"))]
            let r = self.run_one(&stmt, params, auto_transaction).await;
            let failed = r.is_err();
            if let Ok(result) = &r {
                retained = retained.saturating_add(result.estimated_bytes());
            }
            out.push(r);
            if failed || self.tx_state_uncertain {
                break;
            }
            if retained >= self.max_script_result_bytes && index + 1 < count {
                out.push(Err(Error::Sql(
                    "結果の合計容量が上限に達したため、後続SQLは実行されませんでした".into(),
                )));
                break;
            }
        }
        out
    }

    /// Execute a single comparable SQLite, PostgreSQL or MySQL UPDATE/DELETE and return actual
    /// before/after rows while leaving the transaction uncommitted. The caller
    /// must explicitly commit or roll back after reviewing the comparison.
    /// Unsupported statements must take the separate, explicitly reviewed path.
    #[cfg(feature = "sqlite")]
    pub async fn run_compared_write(
        &mut self, stmt: &str, params: &[Param], limit: crate::write_review::ReviewLimit,
        review: &mut crate::write_review::Reviewer<'_>,
    ) -> Result<crate::write_review::ComparedWrite> {
        self.settle_acknowledged_comparison().await?;
        if self.config.read_only { return Err(Error::Sql("読み取り専用接続のため、更新系SQLは実行できません。".into())); }
        if self.tx_state_uncertain || self.review_rollback_required {
            return Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into()));
        }
        if !matches!(self.config.kind, crate::DbKind::Sqlite | crate::DbKind::Postgres | crate::DbKind::Mysql) || self.split_script(stmt).len() != 1 {
            return Err(Error::ComparisonUnavailable("この接続またはSQLは自動比較の対象にできません。".into()));
        }
        if self.config.kind == crate::DbKind::Sqlite && sqlutil::first_word_masked(&sqlutil::mask(stmt)) == "insert" {
            return self.run_compared_sqlite_insert(stmt,params,limit,review).await;
        }
        let Some(crate::write_review::Plan::Rows(plan)) = crate::write_review::plan(&self.config, stmt)? else {
            return Err(Error::ComparisonUnavailable("このSQLは自動比較の対象にできません。".into()));
        };
        let savepoint = if self.in_tx {
            let name = format!("veq_cmp_{:016x}", next_session_instance()?);
            self.comparison_savepoint_command(&format!("SAVEPOINT {name}")).await?;
            Some(name)
        } else {
            self.begin().await?;
            None
        };
        let mut write_started = false;
        let mut known_unavailable = false;
        let work = async {
            let locked = self.review_rows(&plan, params, limit, true).await?;
            let before = plan.comparison_before(&locked)?;
            if before.estimated_bytes() > MAX_SCRIPT_RESULT_BYTES / 2 {
                return Err(Error::Sql("対象行を完全に確認できません。取得容量・ドライバー上限、または切り詰めや精度不明の値を確認し、WHERE条件で対象を絞ってください。".into()));
            }
            let select = format!("SELECT * FROM {}", plan.table);
            let primary_key = crate::result_keys::strict_primary_key(self, &select, &before.columns).await?;
            let names = primary_key.iter().map(|index| before.columns[*index].clone()).collect::<Vec<_>>();
            let reads = match crate::write_review::comparison_after_key_reads(&self.config, &plan, &before, &names) {
                Ok(reads) => reads,
                Err(error) => { known_unavailable = true; return Err(error); }
            };
            // Verify the generated bindings and key types before any mutation.
            // Database values such as UUID/date may not bind as ordinary text.
            let mut probe = QueryResult { columns: before.columns.clone(), ..Default::default() };
            for (sql, values) in &reads {
                let mut part = self.review_read(sql, values, before.rows.len().saturating_add(1)).await?;
                if part.columns != before.columns || part.truncated || !part.warnings.is_empty() {
                    return Err(Error::Sql("キー情報を取得できません".into()));
                }
                probe.rows.append(&mut part.rows);
                if before.estimated_bytes().saturating_add(probe.estimated_bytes()) > MAX_SCRIPT_RESULT_BYTES {
                    return Err(Error::Sql("対象行を完全に確認できません。取得容量・ドライバー上限、または切り詰めや精度不明の値を確認し、WHERE条件で対象を絞ってください。".into()));
                }
            }
            let checked = crate::comparison::compare(&before, &probe, &primary_key)?;
            if probe.rows.len() != before.rows.len() || checked.before.iter().any(|row|
                row.counterpart.is_none() || row.changed.iter().any(|changed| *changed)) {
                return Err(Error::Sql("確認後に対象行が変わったため、更新せず中止しました。再実行して確認してください".into()));
            }
            drop(probe);
            write_started = true;
            let result = self.run_reviewed_statement(stmt, params, limit, false, review, true, false).await?;
            if !self.in_tx || self.tx_state_uncertain || self.script_stop.load(Ordering::Acquire) {
                return Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into()));
            }
            let mut after = QueryResult { columns: before.columns.clone(), ..Default::default() };
            for (sql, values) in reads {
                let mut part = self.review_read(&sql, &values, before.rows.len().saturating_add(1)).await?;
                if part.columns != before.columns || part.truncated || !part.warnings.is_empty() {
                    return Err(Error::Sql("対象行を完全に確認できません。取得容量・ドライバー上限、または切り詰めや精度不明の値を確認し、WHERE条件で対象を絞ってください。".into()));
                }
                after.rows.append(&mut part.rows);
                if before.estimated_bytes().saturating_add(after.estimated_bytes()) > MAX_SCRIPT_RESULT_BYTES {
                    return Err(Error::Sql("対象行を完全に確認できません。取得容量・ドライバー上限、または切り詰めや精度不明の値を確認し、WHERE条件で対象を絞ってください。".into()));
                }
            }
            let comparison = crate::comparison::compare(&before, &after, &primary_key)?;
            if before.estimated_bytes().saturating_add(after.estimated_bytes()).saturating_add(comparison.estimated_bytes()) > MAX_SCRIPT_RESULT_BYTES {
                return Err(Error::Sql("対象行を完全に確認できません。取得容量・ドライバー上限、または切り詰めや精度不明の値を確認し、WHERE条件で対象を絞ってください。".into()));
            }
            if (plan.is_delete() && !after.rows.is_empty())
                || (!plan.is_delete() && (before.rows.len() != after.rows.len()
                    || comparison.before.iter().any(|row| row.counterpart.is_none()))) {
                return Err(Error::Sql("更新後の主キーを追跡できません。".into()));
            }
            if !self.in_tx || self.tx_state_uncertain || self.script_stop.load(Ordering::Acquire)
                || self.cancellation_flag().is_some_and(|flag| flag.load(Ordering::Acquire)) {
                return Err(Error::Cancelled);
            }
            Ok(crate::write_review::ComparedWrite { result, before, after, keys: primary_key, comparison })
        }.await;
        match work {
            Ok(compared) => {
                if let Some(name) = &savepoint {
                    self.comparison_savepoint_command(&format!("RELEASE SAVEPOINT {name}")).await?;
                }
                Ok(compared)
            },
            Err(error) => {
                if self.tx_state_uncertain {
                    self.review_rollback_required = true;
                    return Err(Error::Transaction(format!("{error} 接続状態が不明です。DB側を確認してください。")));
                }
                if let Some(name) = &savepoint {
                    if !self.in_tx || self.comparison_savepoint_command(&format!("ROLLBACK TO SAVEPOINT {name}")).await.is_err()
                        || self.comparison_savepoint_command(&format!("RELEASE SAVEPOINT {name}")).await.is_err() {
                        self.in_tx = true; self.tx_state_uncertain = true; self.review_rollback_required = true;
                        return Err(Error::Transaction(format!("{error} ロールバックを確認できません。DB側を確認してください。")));
                    }
                } else if self.in_tx && (self.rollback().await.is_err() || self.in_tx || self.tx_state_uncertain) {
                    self.in_tx = true; self.tx_state_uncertain = true; self.review_rollback_required = true;
                    return Err(Error::Transaction(format!("{error} ロールバックを確認できません。DB側を確認してください。")));
                }
                if !write_started && known_unavailable && !matches!(error, Error::Cancelled)
                    && !self.script_stop.load(Ordering::Acquire)
                    && !self.cancellation_flag().is_some_and(|flag| flag.load(Ordering::Acquire)) {
                    let reason = match error { Error::Sql(detail) => detail, other => other.to_string() };
                    return Err(Error::ComparisonUnavailable(reason));
                }
                Err(error)
            }
        }
    }

    #[cfg(feature = "sqlite")]
    async fn run_compared_sqlite_insert(
        &mut self, stmt: &str, params: &[Param], limit: crate::write_review::ReviewLimit,
        review: &mut crate::write_review::Reviewer<'_>,
    ) -> Result<crate::write_review::ComparedWrite> {
        use crate::write_review::{ComparedWrite, Preview};
        let unavailable=|| Error::ComparisonUnavailable("このSQLは自動比較の対象にできません。".into());
        let plan=match crate::write_review::insert_values_plan(&self.config,stmt) {
            Ok(Some(plan))=>plan,
            Ok(None)|Err(Error::Unsupported(_))=>return Err(unavailable()),
            Err(error)=>return Err(error),
        };
        let table_name=plan.table_ident.as_ref().ok_or_else(unavailable)?;
        let savepoint=if self.in_tx {
            let name=format!("veq_cmp_{:016x}",next_session_instance()?);
            self.comparison_savepoint_command(&format!("SAVEPOINT {name}")).await?;
            Some(name)
        } else { self.begin().await?; None };
        let mut write_started=false;
        let work=async {
            let table_param=[Param{name:"table_name".into(),ty:crate::ParamType::Text,value:Some(table_name.clone())}];
            let metadata=self.review_read("SELECT type, sql FROM sqlite_schema WHERE name = :table_name COLLATE NOCASE UNION ALL SELECT type, sql FROM sqlite_temp_schema WHERE name = :table_name COLLATE NOCASE",&table_param,3).await?;
            if metadata.truncated || !metadata.warnings.is_empty() || metadata.rows.len()!=1 ||
                !matches!(metadata.rows[0].as_slice(),[crate::Value::Text(kind),crate::Value::Text(sql)] if kind=="table" && sql.split_whitespace().take(2).map(str::to_ascii_uppercase).collect::<Vec<_>>() == ["CREATE", "TABLE"]) {
                return Err(unavailable());
            }
            let triggers=self.review_read("SELECT name FROM sqlite_schema WHERE type='trigger' AND tbl_name = :table_name COLLATE NOCASE UNION ALL SELECT name FROM sqlite_temp_schema WHERE type='trigger' AND tbl_name = :table_name COLLATE NOCASE",&table_param,1).await?;
            if triggers.truncated || !triggers.warnings.is_empty() || !triggers.rows.is_empty() { return Err(unavailable()); }
            let proposed=self.prepare_insert_preview(&plan,params,limit).await?;
            let structure=self.review_read(&format!("SELECT * FROM {} LIMIT 0",plan.table),&[],1).await?;
            if structure.columns.is_empty() || structure.truncated || !structure.warnings.is_empty() { return Err(unavailable()); }
            let keys=crate::result_keys::strict_primary_key(self,&format!("SELECT * FROM {}",plan.table),&structure.columns).await?;
            if keys.is_empty() { return Err(unavailable()); }
            let key_names=keys.iter().map(|i|structure.columns[*i].clone()).collect::<Vec<_>>();
            let reads=crate::write_review::comparison_key_reads(&self.config,&plan.table,&proposed,&key_names).map_err(|_|unavailable())?;
            for (sql,bindings) in &reads {
                let existing=self.review_read(sql,bindings,1).await?;
                if existing.truncated || !existing.warnings.is_empty() || !existing.rows.is_empty() { return Err(unavailable()); }
            }
            let before=QueryResult {columns:structure.columns.clone(),..Default::default()};
            let approved=review(Preview {target_name:self.config.name.clone(),table:plan.table.clone(),operation:"insert",rows:Some(proposed.rows.len()),object_names:None,unverified:false,comparison_reason:None,before:before.clone(),after:proposed}).await;
            if !approved || self.script_stop.load(Ordering::Acquire) || self.cancellation_flag().is_some_and(|flag|flag.load(Ordering::Acquire)) { return Err(Error::Cancelled); }
            write_started=true;
            let result=self.run_one_mode(stmt,params,true,ExecutionMode::ReviewedMutation).await?;
            if result.affected_unknown || result.affected!=plan.rows.len() as u64 || !self.in_tx || self.tx_state_uncertain { return Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into())); }
            let mut after=QueryResult {columns:structure.columns,..Default::default()};
            for (sql,bindings) in reads {
                let mut part=self.review_read(&sql,&bindings,plan.rows.len().saturating_add(1)).await?;
                if part.columns!=after.columns || part.truncated || !part.warnings.is_empty() { return Err(Error::Sql("キー情報を取得できません".into())); }
                after.rows.append(&mut part.rows);
                if after.estimated_bytes()>MAX_SCRIPT_RESULT_BYTES / 2 { return Err(Error::Sql("キー情報を取得できません".into())); }
            }
            if after.rows.len()!=plan.rows.len() { return Err(Error::Sql("キー情報を取得できません".into())); }
            let comparison=crate::comparison::compare(&before,&after,&keys)?;
            if self.script_stop.load(Ordering::Acquire) || self.cancellation_flag().is_some_and(|flag|flag.load(Ordering::Acquire)) {return Err(Error::Cancelled);}
            Ok(ComparedWrite{result,before,after,keys,comparison})
        }.await;
        match work {
            Ok(compared)=>{if let Some(name)=&savepoint {self.comparison_savepoint_command(&format!("RELEASE SAVEPOINT {name}")).await?;} Ok(compared)}
            Err(error)=>{
                if self.tx_state_uncertain { self.review_rollback_required=true; return Err(Error::Transaction(format!("{error} 接続状態が不明です。DB側を確認してください。"))); }
                if let Some(name)=&savepoint {
                    if !self.in_tx || self.comparison_savepoint_command(&format!("ROLLBACK TO SAVEPOINT {name}")).await.is_err() || self.comparison_savepoint_command(&format!("RELEASE SAVEPOINT {name}")).await.is_err() {
                        self.in_tx=true;self.tx_state_uncertain=true;self.review_rollback_required=true;
                        return Err(Error::Transaction(format!("{error} ロールバックを確認できません。DB側を確認してください。")));
                    }
                } else if self.in_tx && (self.rollback().await.is_err() || self.in_tx || self.tx_state_uncertain) {
                    self.in_tx=true;self.tx_state_uncertain=true;self.review_rollback_required=true;
                    return Err(Error::Transaction(format!("{error} ロールバックを確認できません。DB側を確認してください。")));
                }
                if write_started && matches!(error,Error::ComparisonUnavailable(_)) {return Err(Error::Transaction(error.to_string()));}
                Err(error)
            }
        }
    }

    #[cfg(feature = "sqlite")]
    async fn prepare_insert_preview(
        &mut self, plan: &crate::write_review::InsertValuesPlan, params: &[Param],
        limit: crate::write_review::ReviewLimit,
    ) -> Result<QueryResult> {
        let selects=plan.preview_selects(&self.config,limit)?;
        let mut preview=QueryResult::default();
        for sql in selects {
            if self.script_stop.load(Ordering::Acquire) || self.cancellation_flag().is_some_and(|flag|flag.load(Ordering::Acquire)) {
                return Err(Error::Cancelled);
            }
            let mut row=self.review_read(&sql,params,2).await?;
            if row.truncated || !row.warnings.is_empty() || row.rows.len()!=1 || row.rows[0].len()!=row.columns.len() {
                return Err(Error::Sql("対象行を完全に確認できません。取得容量・ドライバー上限、または切り詰めや精度不明の値を確認し、WHERE条件で対象を絞ってください。".into()));
            }
            if preview.columns.is_empty() { preview.columns=std::mem::take(&mut row.columns); }
            else if preview.columns != row.columns { return Err(Error::Sql("キー情報を取得できません".into())); }
            preview.rows.append(&mut row.rows);
            if preview.estimated_bytes() > MAX_SCRIPT_RESULT_BYTES / 2 {
                return Err(Error::Sql("対象行を完全に確認できません。取得容量・ドライバー上限、または切り詰めや精度不明の値を確認し、WHERE条件で対象を絞ってください。".into()));
            }
        }
        Ok(preview)
    }

    #[cfg(feature = "sqlite")]
    pub async fn begin_comparison_checkpoint(&mut self) -> Result<ComparisonCheckpoint> {
        if self.tx_state_uncertain || self.review_rollback_required || !matches!(self.config.kind, crate::DbKind::Sqlite | crate::DbKind::Postgres | crate::DbKind::Mysql) {
            return Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into()));
        }
        let name=format!("veq_delivery_{:016x}",next_session_instance()?);
        let started_transaction=!self.in_tx;
        if started_transaction { self.begin().await?; }
        if let Err(error)=self.comparison_savepoint_command(&format!("SAVEPOINT {name}")).await {
            self.review_rollback_required=true;
            return Err(error);
        }
        Ok(ComparisonCheckpoint{session_instance:self.instance_id,name,started_transaction})
    }

    #[cfg(feature = "sqlite")]
    pub async fn prepare_delivery_checkpoint(&mut self) -> Result<()> {
        if self.delivery_checkpoint.is_some() { return Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into())); }
        self.delivery_checkpoint=Some(self.begin_comparison_checkpoint().await?);
        Ok(())
    }

    #[cfg(feature = "sqlite")]
    pub async fn finish_delivery_checkpoint(&mut self, rollback: bool) -> Result<()> {
        if let Some(checkpoint)=self.delivery_checkpoint.take() {
            if rollback { self.rollback_comparison_checkpoint(checkpoint).await?; }
            else { self.release_comparison_checkpoint(checkpoint).await?; }
        }
        Ok(())
    }

    #[cfg(feature = "sqlite")]
    pub async fn settle_acknowledged_comparison(&mut self) -> Result<()> {
        if self.recent_comparison_ack.is_some() {
            self.finish_delivery_checkpoint(false).await?;
            self.recent_comparison_ack=None;
        }
        Ok(())
    }

    #[cfg(feature = "sqlite")]
    pub async fn rollback_comparison_checkpoint(&mut self, checkpoint: ComparisonCheckpoint) -> Result<()> {
        if checkpoint.session_instance!=self.instance_id || !self.in_tx || self.tx_state_uncertain {
            return Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into()));
        }
        self.review_rollback_required=true;
        self.comparison_savepoint_command(&format!("ROLLBACK TO SAVEPOINT {}",checkpoint.name)).await?;
        self.comparison_savepoint_command(&format!("RELEASE SAVEPOINT {}",checkpoint.name)).await?;
        if checkpoint.started_transaction { self.rollback().await?; }
        else { self.review_rollback_required=false; }
        Ok(())
    }

    #[cfg(feature = "sqlite")]
    pub async fn release_comparison_checkpoint(&mut self, checkpoint: ComparisonCheckpoint) -> Result<()> {
        if checkpoint.session_instance!=self.instance_id || !self.in_tx || self.tx_state_uncertain {
            return Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into()));
        }
        self.comparison_savepoint_command(&format!("RELEASE SAVEPOINT {}",checkpoint.name)).await
    }

    #[cfg(feature = "sqlite")]
    async fn comparison_savepoint_command(&mut self, sql: &str) -> Result<()> {
        let outcome = tokio::time::timeout(std::time::Duration::from_secs(5), self.driver.execute(sql, &[], 1)).await;
        if !matches!(outcome, Ok(Ok(ref result)) if result.warnings.is_empty() && !result.truncated) {
            self.in_tx = true; self.tx_state_uncertain = true; self.review_rollback_required = true;
            return Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into()));
        }
        let state = tokio::time::timeout(std::time::Duration::from_secs(5), self.driver.transaction_state()).await;
        if !matches!(state, Ok(Ok(Some(true)))) {
            self.in_tx = true; self.tx_state_uncertain = true; self.review_rollback_required = true;
            return Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into()));
        }
        Ok(())
    }

    #[cfg(feature = "sqlite")]
    async fn run_reviewed_statement(
        &mut self,
        stmt: &str,
        params: &[Param],
        limit: crate::write_review::ReviewLimit,
        reject_unverified: bool,
        review: &mut crate::write_review::Reviewer<'_>,
        outer_rollback: bool,
        production_review: bool,
    ) -> Result<QueryResult> {
        let plan = crate::write_review::plan(&self.config, stmt)?;
        if plan.is_none() && crate::write_review::needs_unverified_review(&self.config, stmt) {
            if self.config.read_only || reject_unverified {
                return Err(Error::Sql(
                    "影響を確認できない書き込みのため、現在の接続または設定では実行できません。"
                        .into(),
                ));
            }
            if self.in_tx || self.tx_state_uncertain {
                return Err(Error::Transaction("影響を確認できないSQLです。先にトランザクションを終了し、接続状態を確認してください。".into()));
            }
            let approved = review(crate::write_review::Preview {
                target_name: self.config.name.clone(),
                table: stmt.to_owned(),
                operation: "unverified",
                rows: None,
                object_names: None,
                unverified: true,
                comparison_reason: None,
                before: QueryResult::default(),
                after: QueryResult::default(),
            })
            .await;
            if !approved
                || self.script_stop.load(Ordering::Acquire)
                || self
                    .cancellation_flag()
                    .is_some_and(|flag| flag.load(Ordering::Acquire))
            {
                return Err(Error::Cancelled);
            }
            // CALL/EXEC can modify rows even when their effects cannot be
            // previewed. Start a transaction before executing so ordinary
            // writes remain pending, rather than silently autocommitting.
            // The routine can still commit internally or perform external
            // side effects; the approval warning remains necessary.
            let mask = if drivers::uses_access_sql(&self.config) {
                sqlutil::mask_access(stmt)
            } else {
                match self.config.kind {
                    crate::DbKind::Postgres => sqlutil::mask_postgres(stmt),
                    crate::DbKind::Mssql => sqlutil::mask_mssql(stmt),
                    _ => sqlutil::mask(stmt),
                }
            };
            let first = sqlutil::first_word_masked(&mask);
            let routine = first == "call" || (self.config.kind == crate::DbKind::Mssql && matches!(first.as_str(), "exec" | "execute"));
            if self.config.kind == crate::DbKind::Mysql {
                if let Some(table) = crate::write_review::mysql_unverified_insert_target(stmt)? {
                    self.verify_mysql_insert_safety(&table).await?;
                }
            }
            if routine {
                self.begin().await?;
                if !self.in_tx || self.tx_state_uncertain {
                    return Err(Error::Transaction("トランザクションを開始できなかったため、更新は実行されませんでした。".into()));
                }
                let mut result = self.run_one(stmt, params, true).await;
                if !self.in_tx {
                    self.tx_state_uncertain = true;
                    return Err(Error::Transaction("ロールバックできるトランザクションを確認できません。SQLの結果をDB側で確認し、必要に応じて接続を切断して再接続してください".into()));
                }
                if let Ok(output) = &mut result {
                    output.warnings.push("変更前後の差分は表示できません。SQLによっては自動コミットされ、ロールバックできません。".into());
                }
                return result;
            }
            return self.run_one(stmt, params, true).await;
        }
        let Some(plan) = plan else {
            // Plain INSERT has no ordinary review when automatic comparison is off.
            // Production connections still require an explicit approval, without
            // changing the user's automatic-comparison setting.
            let mask = if drivers::uses_access_sql(&self.config) { sqlutil::mask_access(stmt) } else {
                match self.config.kind {
                    crate::DbKind::Postgres => sqlutil::mask_postgres(stmt),
                    crate::DbKind::Mssql => sqlutil::mask_mssql(stmt),
                    _ => sqlutil::mask(stmt),
                }
            };
            if production_review && sqlutil::first_word_masked(&mask) == "insert" {
                let approved = review(crate::write_review::Preview {
                    target_name: self.config.name.clone(), table: stmt.to_owned(), operation: "unverified",
                    rows: None, object_names: None, unverified: true, comparison_reason: None,
                    before: QueryResult::default(), after: QueryResult::default(),
                }).await;
                if !approved || self.script_stop.load(Ordering::Acquire)
                    || self.cancellation_flag().is_some_and(|flag| flag.load(Ordering::Acquire)) {
                    return Err(Error::Cancelled);
                }
            }
            if self.config.kind == crate::DbKind::Mysql && !self.config.read_only {
                if let Some(table) = crate::write_review::mysql_unverified_insert_target(stmt)? {
                    self.verify_mysql_insert_safety(&table).await?;
                }
            }
            return self.run_one(stmt, params, true).await;
        };
        if self.config.read_only {
            return Err(Error::Sql(
                "読み取り専用接続のため、更新系SQLは実行できません。".into(),
            ));
        }
        if self.tx_state_uncertain {
            return Err(Error::Transaction(
                "トランザクションの状態を確認できないため、更新を中止しました".into(),
            ));
        }
        let plan = match plan {
            crate::write_review::Plan::Rows(plan) => plan,
            crate::write_review::Plan::Destructive {
                operation,
                statement,
                object_names,
            } => {
                if self.in_tx && sqlutil::can_implicitly_commit(operation, self.config.kind) {
                    return Err(Error::Transaction("このSQLは未コミットの変更を確定する可能性があります。先にコミットまたはロールバックしてください。".into()));
                }
                let approved = review(crate::write_review::Preview {
                    target_name: self.config.name.clone(),
                    table: statement,
                    operation,
                    rows: None,
                    object_names: Some(object_names),
                    unverified: false,
                    comparison_reason: None,
                    before: QueryResult::default(),
                    after: QueryResult::default(),
                })
                .await;
                if !approved || self.script_stop.load(Ordering::Acquire) {
                    return Err(Error::Cancelled);
                }
                return self.run_one(stmt, params, true).await;
            }
        };
        let initial = self.review_rows(&plan, params, limit, false).await?;
        if self.script_stop.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if initial.rows.is_empty() {
            return Ok(QueryResult {
                affected: 0,
                ..Default::default()
            });
        }
        let expected = initial.rows.len() as u64;
        let snapshot = crate::write_review::Snapshot::capture(&initial)?;
        let preview = plan.preview(self.config.name.clone(), &initial)?;
        drop(initial);
        let confirmed = review(preview).await;
        if !confirmed || self.script_stop.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let new_transaction = !self.in_tx;
        if new_transaction {
            self.begin().await?;
        }
        let verification = async {
            let current = self.review_rows(&plan, params, limit, true).await?;
            snapshot.verify(&current)?;
            if let Some(sql) = &plan.mysql_table_ddl {
                let (trigger_sql, privilege_sql, role_privilege_sql) = crate::write_review::mysql_target_trigger_queries(&plan.table)?;
                self.check_mysql_trigger_privilege(&privilege_sql, &role_privilege_sql, &plan.table).await?;
                let triggers = self.review_read(&trigger_sql, &[], 1).await?;
                if triggers.truncated || !triggers.warnings.is_empty() || !triggers.rows.is_empty() {
                    return Err(Error::Transaction("\u{30c8}\u{30ea}\u{30ac}\u{30fc}\u{306e}\u{526f}\u{4f5c}\u{7528}\u{3092}\u{78ba}\u{5b9f}\u{306b}\u{623b}\u{305b}\u{306a}\u{3044}\u{305f}\u{3081}\u{66f4}\u{65b0}\u{3092}\u{4e2d}\u{6b62}\u{3057}\u{307e}\u{3057}\u{305f}\u{3002}".into()));
                }
                let metadata = self.review_read(sql, &[], 1).await?;
                if metadata.truncated || !metadata.warnings.is_empty() || !matches!(metadata.rows.first().and_then(|r| r.get(1)),
                    Some(crate::Value::Text(ddl)) if crate::write_review::mysql_table_can_roll_back(ddl)) {
                    return Err(Error::Transaction("更新をロールバックできるInnoDBテーブルだと確認できなかったため、中止しました。".into()));
                }
            }
            if self.script_stop.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            Ok(())
        }.await;
        if let Err(error) = verification {
            if new_transaction && self.in_tx && !self.tx_state_uncertain {
                self.rollback().await?;
            }
            return Err(error);
        }
        let result = self
            .run_one_mode(stmt, params, true, ExecutionMode::ReviewedMutation)
            .await;
        let reason = match &result {
            Ok(result) if result.affected_unknown => {
                "実際の影響件数を確認できませんでした。".into()
            }
            Ok(result) if result.affected != expected => format!(
                "承認件数（{expected}件）と実際の影響件数（{}件）が一致しません。",
                result.affected
            ),
            Ok(_)
                if self.in_tx
                    && !self.tx_state_uncertain
                    && !self.script_stop.load(Ordering::Acquire) =>
            {
                return result
            }
            Ok(_) => "停止要求があったか、更新後のトランザクションを確認できませんでした。".into(),
            Err(error) => format!("更新の実行に失敗しました。{error}"),
        };
        if outer_rollback {
            return Err(Error::Transaction(reason));
        }
        if self.in_tx && self.rollback().await.is_ok() && !self.in_tx && !self.tx_state_uncertain {
            return Err(Error::Transaction(format!(
                "{reason}トランザクション全体をロールバックし、後続SQLを中止しました。"
            )));
        }
        self.in_tx = true;
        self.tx_state_uncertain = true;
        self.review_rollback_required = true;
        Err(Error::Transaction(format!("{reason}ロールバックを確認できません。接続先の状態を確認してください。後続SQLは中止しました。")))
    }

    #[cfg(feature = "sqlite")]
    async fn verify_mysql_insert_safety(&mut self, table: &str) -> Result<()> {
        if self.tx_state_uncertain { return Err(Error::Transaction("The transaction state is unknown; reconnect before writing.".into())); }
        let started = !self.in_tx;
        if started { self.begin().await?; }
        if !self.in_tx || self.tx_state_uncertain {
            return Err(Error::Transaction("The transaction could not be verified; the statement was not executed.".into()));
        }
        let verified = async {
            // Hold the metadata lock through execution and transaction completion.
            self.review_read(&format!("SELECT * FROM {table} LIMIT 0"), &[], 1).await?;
            let (trigger_sql, privilege_sql, role_privilege_sql) = crate::write_review::mysql_target_trigger_queries(table)?;
            self.check_mysql_trigger_privilege(&privilege_sql, &role_privilege_sql, table).await?;
            let triggers = self.review_read(&trigger_sql, &[], 1).await?;
            if triggers.truncated || !triggers.warnings.is_empty() || !triggers.rows.is_empty() {
                return Err(Error::Transaction("\u{30c8}\u{30ea}\u{30ac}\u{30fc}\u{306e}\u{526f}\u{4f5c}\u{7528}\u{3092}\u{78ba}\u{5b9f}\u{306b}\u{623b}\u{305b}\u{306a}\u{3044}\u{305f}\u{3081}\u{66f4}\u{65b0}\u{3092}\u{4e2d}\u{6b62}\u{3057}\u{307e}\u{3057}\u{305f}\u{3002}".into()));
            }
            let metadata = self.review_read(&format!("SHOW CREATE TABLE {table}"), &[], 1).await?;
            if metadata.truncated || !metadata.warnings.is_empty() || !matches!(metadata.rows.first().and_then(|r| r.get(1)), Some(crate::Value::Text(ddl)) if crate::write_review::mysql_table_can_roll_back(ddl)) {
                return Err(Error::Transaction("\u{66f4}\u{65b0}\u{5148}\u{304c}\u{30ed}\u{30fc}\u{30eb}\u{30d0}\u{30c3}\u{30af}\u{53ef}\u{80fd}\u{306a}InnoDB\u{30c6}\u{30fc}\u{30d6}\u{30eb}\u{3068}\u{78ba}\u{8a8d}\u{3067}\u{304d}\u{306a}\u{3044}\u{305f}\u{3081}\u{4e2d}\u{6b62}\u{3057}\u{307e}\u{3057}\u{305f}\u{3002}".into()));
            }
            if self.script_stop.load(Ordering::Acquire) || self.cancellation_flag().is_some_and(|flag| flag.load(Ordering::Acquire)) {
                return Err(Error::Cancelled);
            }
            Ok(())
        }.await;
        if let Err(error) = verified {
            if started && self.in_tx && !self.tx_state_uncertain { self.rollback().await?; }
            return Err(error);
        }
        Ok(())
    }

    #[cfg(feature = "sqlite")]
    async fn check_mysql_trigger_privilege(&mut self, sql: &str, role_sql: &str, table: &str) -> Result<()> {
        fn proven(result: &QueryResult) -> bool {
            let count = result.rows.first().and_then(|row| row.first());
            !result.truncated && result.warnings.is_empty() && (matches!(count, Some(crate::Value::Int(n)) if *n > 0)
                || matches!(count, Some(crate::Value::Text(n)) if n.parse::<u64>().is_ok_and(|n| n > 0)))
        }
        let result = self.review_read(sql, &[], 1).await?;
        if proven(&result) {
            // USER_PRIVILEGES can still report a global grant after a MySQL
            // partial revoke removes it for this schema. Never infer trigger
            // visibility from the global grant without checking restrictions.
            let grants = self.review_read("SHOW GRANTS FOR CURRENT_USER", &[], 1025).await?;
            if !grants.truncated && grants.warnings.is_empty() && grants.rows.len() <= 1024
                && !grants.rows.is_empty()
                && grants.rows.iter().all(|row| matches!(row.first(), Some(crate::Value::Text(value)) if !value.trim_start().to_ascii_uppercase().starts_with("REVOKE ")))
            {
                return Ok(());
            }
            return Err(Error::Transaction("\u{30c8}\u{30ea}\u{30ac}\u{30fc}\u{306e}\u{78ba}\u{8a8d}\u{306b}\u{5fc5}\u{8981}\u{306a}TRIGGER\u{6a29}\u{9650}\u{3092}\u{78ba}\u{8a8d}\u{3067}\u{304d}\u{306a}\u{3044}\u{305f}\u{3081}\u{3001}SQL\u{3092}\u{5b9f}\u{884c}\u{3057}\u{307e}\u{305b}\u{3093}\u{3067}\u{3057}\u{305f}\u{3002}".into()));
        }
        // Older servers may not expose ENABLED_ROLES. Treat that as unable to
        // prove the privilege, while retaining any uncertain transaction state.
        let roles = self.review_read(role_sql, &[], 1).await;
        if !self.tx_state_uncertain && roles.as_ref().is_ok_and(proven) { return Ok(()); }
        if !self.tx_state_uncertain && self.mysql_schema_role_privilege(table).await.unwrap_or(false) { return Ok(()); }
        if !self.tx_state_uncertain && self.mariadb_schema_role_privilege(table).await.unwrap_or(false) { return Ok(()); }
        Err(Error::Transaction("\u{30c8}\u{30ea}\u{30ac}\u{30fc}\u{306e}\u{78ba}\u{8a8d}\u{306b}\u{5fc5}\u{8981}\u{306a}TRIGGER\u{6a29}\u{9650}\u{3092}\u{78ba}\u{8a8d}\u{3067}\u{304d}\u{306a}\u{3044}\u{305f}\u{3081}\u{3001}SQL\u{3092}\u{5b9f}\u{884c}\u{3057}\u{307e}\u{305b}\u{3093}\u{3067}\u{3057}\u{305f}\u{3002}".into()))
    }

    #[cfg(feature = "sqlite")]
    async fn mysql_schema_role_privilege(&mut self, table: &str) -> Result<bool> {
        let role_rows = self.review_read("SELECT ROLE_NAME, ROLE_HOST FROM information_schema.ENABLED_ROLES", &[], 129).await?;
        if role_rows.truncated || !role_rows.warnings.is_empty() || role_rows.rows.is_empty() || role_rows.rows.len() > 128 { return Ok(false); }
        let mut roles = Vec::new();
        for row in &role_rows.rows {
            let (Some(crate::Value::Text(name)), Some(crate::Value::Text(host))) = (row.first(), row.get(1)) else { return Ok(false); };
            let safe = |s: &str| !s.is_empty() && s.len() <= 255 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_$%.-".contains(&b));
            if !safe(name) || !safe(host) { return Ok(false); }
            roles.push(format!("`{name}`@`{host}`"));
        }
        let schema = match crate::write_review::mysql_target_schema(table)? {
            Some(schema) => schema,
            None => {
                let result = self.review_read("SELECT DATABASE()", &[], 1).await?;
                if result.truncated || !result.warnings.is_empty() { return Ok(false); }
                let Some(crate::Value::Text(schema)) = result.rows.first().and_then(|r| r.first()) else { return Ok(false); };
                schema.clone()
            }
        };
        let grants = self.review_read(&format!("SHOW GRANTS FOR CURRENT_USER USING {}", roles.join(", ")), &[], 1025).await?;
        if grants.truncated || !grants.warnings.is_empty() || grants.rows.len() > 1024 { return Ok(false); }
        let mut text = Vec::new();
        for row in &grants.rows {
            let Some(crate::Value::Text(value)) = row.first() else { return Ok(false); };
            text.push(value.clone());
        }
        Ok(crate::write_review::mysql_grants_prove_schema_trigger(&text, &schema, None))
    }

    #[cfg(feature = "sqlite")]
    async fn mariadb_schema_role_privilege(&mut self, table: &str) -> Result<bool> {
        let version = self.review_read("SELECT VERSION()", &[], 1).await?;
        if version.truncated || !version.warnings.is_empty() || !matches!(version.rows.first().and_then(|r| r.first()), Some(crate::Value::Text(v)) if v.contains("MariaDB")) { return Ok(false); }
        let schema = match crate::write_review::mysql_target_schema(table)? {
            Some(schema) => schema,
            None => {
                let result = self.review_read("SELECT DATABASE()", &[], 1).await?;
                if result.truncated || !result.warnings.is_empty() { return Ok(false); }
                let Some(crate::Value::Text(schema)) = result.rows.first().and_then(|r| r.first()) else { return Ok(false); };
                schema.clone()
            }
        };
        // CURRENT_ROLE is evaluated by MariaDB on this connection; inactive
        // roles are never named by application-controlled SQL.
        let grants = self.review_read("SHOW GRANTS FOR CURRENT_ROLE", &[], 1025).await?;
        if grants.truncated || !grants.warnings.is_empty() || grants.rows.len() > 1024 { return Ok(false); }
        let mut text = Vec::new();
        for row in &grants.rows {
            let Some(crate::Value::Text(value)) = row.first() else { return Ok(false); };
            text.push(value.clone());
        }
        Ok(crate::write_review::mysql_grants_prove_schema_trigger(&text, &schema, Some(&crate::write_review::mysql_target_table(table)?)))
    }

    #[cfg(feature = "sqlite")]
    async fn review_rows(
        &mut self,
        plan: &crate::write_review::RowPlan,
        params: &[Param],
        limit: crate::write_review::ReviewLimit,
        verify: bool,
    ) -> Result<QueryResult> {
        use crate::write_review::formatted_count;
        let sql = if verify { &plan.verify_sql } else { &plan.sql };
        let result = self
            .review_read(sql, params, limit.max_rows().map_or(usize::MAX, |n| n + 1))
            .await?;
        if let Some(max) = limit.max_rows() {
            if result.rows.len() > max || result.truncated {
                let actual = if result.truncated {
                    let count = self.review_read(&plan.count_sql, params, 1).await;
                    if self.tx_state_uncertain {
                        return Err(count.err().unwrap_or_else(|| {
                            Error::Transaction(
                                "接続状態を確認できないため、対象件数の確認を中止しました。".into(),
                            )
                        }));
                    }
                    let count = count.ok();
                    count
                        .filter(|r| !r.truncated && r.warnings.is_empty())
                        .and_then(|r| match r.rows.first()?.first()? {
                            crate::Value::Int(n) => u64::try_from(*n).ok(),
                            crate::Value::Text(n) => n.parse().ok(),
                            _ => None,
                        })
                        .filter(|n| *n > max as u64)
                } else {
                    Some(result.rows.len() as u64)
                };
                if result.rows.len() > max || actual.is_some() {
                    let count = actual
                        .map(|n| format!("対象件数は{}件です。", formatted_count(n)))
                        .unwrap_or_else(|| {
                            format!(
                                "対象件数は少なくとも{}件です。",
                                formatted_count(result.rows.len())
                            )
                        });
                    let max = formatted_count(max);
                    return Err(Error::Sql(format!("{count}確認対象の上限（{max}件）を超えました。WHERE条件で絞るか、設定で上限を上げられます。")));
                }
            }
        }
        plan.check(&result)?;
        Ok(result)
    }

    #[cfg(feature = "sqlite")]
    async fn review_read(
        &mut self,
        sql: &str,
        params: &[Param],
        max_rows: usize,
    ) -> Result<QueryResult> {
        let original = std::mem::replace(&mut self.max_rows, max_rows);
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(120),
            self.run_one_mode(sql, params, false, ExecutionMode::ReviewRead),
        )
        .await;
        self.max_rows = original;
        match result {
            Ok(result) => result,
            Err(_) => {
                if let Some(flag) = self.cancellation_flag() {
                    flag.store(true, Ordering::Release);
                }
                self.in_tx = true;
                self.tx_state_uncertain = true;
                self.review_rollback_required = true;
                Err(Error::Transaction("対象行の確認が120秒でタイムアウトしました。更新を中止しました。接続状態を確認してください。".into()))
            }
        }
    }

    async fn run_one(
        &mut self,
        stmt: &str,
        params: &[Param],
        auto_transaction: bool,
    ) -> Result<QueryResult> {
        self.run_one_mode(stmt, params, auto_transaction, ExecutionMode::Standard)
            .await
    }

    async fn run_one_mode(
        &mut self,
        stmt: &str,
        params: &[Param],
        auto_transaction: bool,
        mode: ExecutionMode,
    ) -> Result<QueryResult> {
        self.recent_comparison_ack = None;
        let dialect_mask = if drivers::uses_access_sql(&self.config) {
            Some(sqlutil::mask_access(stmt))
        } else {
            match self.config.kind {
                crate::config::DbKind::Postgres => Some(sqlutil::mask_postgres(stmt)),
                crate::config::DbKind::Mssql => Some(sqlutil::mask_mssql(stmt)),
                _ => None,
            }
        };
        let analyzed = dialect_mask.as_deref().unwrap_or(stmt);
        let read_only_safe = if self.config.kind == crate::config::DbKind::Mssql {
            sqlutil::is_mssql_read_only_safe(analyzed)
        } else if dialect_mask.is_some() {
            sqlutil::is_read_only_safe_masked(analyzed)
        } else {
            sqlutil::is_read_only_safe(analyzed)
        };
        if self.config.read_only && !read_only_safe {
            return Err(Error::Sql(
                "読み取り専用接続のため、更新系SQLは実行できません。".into(),
            ));
        }
        #[cfg(feature = "postgres")]
        if self.config.read_only
            && self.config.kind == crate::DbKind::Postgres
            && !sqlutil::is_postgres_read_only_safe(stmt)
        {
            return Err(Error::Sql(
                "読み取り専用接続のため、更新系SQLは実行できません。".into(),
            ));
        }
        // SQLiteのquery_onlyを括弧形式で解除させない。通常の読み取りは許可する。
        if self.config.read_only
            && self.config.kind == crate::config::DbKind::Sqlite
            && sqlutil::changes_sqlite_query_only(stmt)
        {
            return Err(Error::Sql("読み取り専用設定を変更できません。".into()));
        }
        let warnings = if dialect_mask.is_some() {
            sqlutil::analyze_masked(analyzed)
        } else {
            sqlutil::analyze(analyzed)
        };
        // :name → DB用プレースホルダ。値は必ずバインドで渡す。
        let (sql, order) = if drivers::uses_access_sql(&self.config) {
            sqlutil::rewrite_access_params(stmt)
        } else {
            match self.config.kind {
                crate::config::DbKind::Postgres => sqlutil::rewrite_postgres_params(stmt),
                crate::config::DbKind::Mssql => sqlutil::rewrite_mssql_params(stmt),
                _ => sqlutil::rewrite_params(stmt, self.driver.placeholder_style()),
            }
        };
        let mut args: Vec<BindValue> = Vec::with_capacity(order.len());
        for name in &order {
            let p = params.iter().find(|p| &p.name == name).ok_or_else(|| {
                Error::Sql(format!("パラメータ :{name} の値が指定されていません"))
            })?;
            args.push(p.to_bind().map_err(Error::Sql)?);
        }
        if auto_transaction {
            let fallback_mask;
            let masked = if let Some(masked) = dialect_mask.as_deref() {
                masked
            } else {
                fallback_mask = sqlutil::mask(stmt);
                &fallback_mask
            };
            if self.in_tx && sqlutil::can_implicitly_commit(masked, self.config.kind) {
                return Err(Error::Transaction(
                    "このSQLは未コミットの変更を確定する可能性があります。先にコミットまたはロールバックしてください。".into(),
                ));
            }
            if !self.in_tx && sqlutil::starts_write_transaction(masked, self.config.kind) {
                self.begin().await?;
                if !self.in_tx {
                    return Err(Error::Transaction(
                        "トランザクションを開始できなかったため、更新は実行されませんでした。"
                            .into(),
                    ));
                }
                if self.script_stop.load(Ordering::Acquire) {
                    return Err(Error::Cancelled);
                }
            }
        }
        let t = Instant::now();
        let interruptible = self.driver.supports_inflight_interrupt();
        #[cfg(feature = "mssql")]
        let cancellation = self.driver.cancellation_flag();
        let execute = async {
            match mode {
                ExecutionMode::Standard => self.driver.execute(&sql, &args, self.max_rows).await,
                #[cfg(feature = "sqlite")]
                ExecutionMode::ReviewRead => self.driver.execute_review_read(&sql, &args, self.max_rows).await,
                #[cfg(feature = "sqlite")]
                ExecutionMode::ReviewedMutation => self.driver.execute_reviewed_mutation(&sql, &args, self.max_rows).await,
            }
        };
        #[cfg(feature = "mssql")]
        let result = if interruptible {
            let flag = cancellation.expect("interruptible drivers must provide a cancellation flag");
            let wait_for_stop = async {
                while !flag.load(Ordering::Acquire) {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            };
            futures_util::pin_mut!(execute, wait_for_stop);
            match futures_util::future::select(wait_for_stop, execute).await {
                futures_util::future::Either::Left(_) => None,
                futures_util::future::Either::Right((result, _)) => Some(result),
            }
        } else {
            Some(execute.await)
        };
        #[cfg(not(feature = "mssql"))]
        let result = Some(execute.await);
        let result = match result {
            Some(result) => result,
            None => {
                let interrupted = self.driver.interrupt_inflight().await;
                self.in_tx = true;
                self.tx_state_uncertain = true;
                return Err(if interrupted.is_ok() { Error::CancellationOutcomeUnknown } else { Error::CancellationFailedOutcomeUnknown });
            }
        };
        // ドライバーが停止要求を受けた際に成功応答を返しても、その内容が完全とは限らない。
        // 文の切れ目だけで停止するドライバーのフラグはここでは対象にしない。
        let cancel_raced_with_success = result.is_ok()
            && self
                .cancellation_flag()
                .is_some_and(|flag| flag.load(Ordering::Acquire));
        if self.driver.cancellation_outcome_uncertain() {
            self.in_tx = true;
            self.tx_state_uncertain = true;
            return Err(Error::CancellationOutcomeUnknown);
        }
        if cancel_raced_with_success && interruptible {
            let _ = self.driver.interrupt_inflight().await;
            self.in_tx = true;
            self.tx_state_uncertain = true;
            return Err(Error::CancellationOutcomeUnknown);
        }
        // The read-only gateway refused this statement before forwarding it.
        // An idle session cannot acquire a transaction from the rejected statement.
        if !self.in_tx && !self.tx_state_uncertain
            && matches!(&result, Err(Error::MysqlReadOnlyRejected(_)))
        {
            return result;
        }
        let state = self.synchronize_transaction_state().await;
        if interruptible && self.cancellation_flag().is_some_and(|flag| flag.load(Ordering::Acquire)) {
            self.mark_inflight_cancellation_uncertain().await;
            return Err(Error::CancellationOutcomeUnknown);
        }
        if (result.is_err() || cancel_raced_with_success) && self.config.kind == crate::DbKind::Odbc
        {
            // ODBCではドライバー側のTx状態を取得できない。失敗時は成功・取消を断定しない。
            self.in_tx = true;
            self.tx_state_uncertain = true;
        }
        if cancel_raced_with_success {
            return Err(Error::CancellationOutcomeUnknown);
        }
        let mut r = result?;
        r.elapsed_ms = t.elapsed().as_millis();
        r.warnings.extend(warnings);
        if state.is_err() || self.tx_state_uncertain {
            r.warnings.push("SQLは実行されましたが、トランザクション状態を確認できませんでした。後続のSQLは実行を中止しました。再実行する前に結果と接続状態を確認してください。".into());
        }
        Ok(r)
    }

    async fn synchronize_transaction_state(&mut self) -> Result<()> {
        match self.driver.transaction_state().await {
            Ok(Some(in_tx)) => {
                self.in_tx = in_tx;
                self.tx_state_uncertain = false;
            }
            Ok(None) => {
                // 情報が得られない場合、既存の不明状態を解除しない。
            }
            Err(error) => {
                // 状態を確認できないときは終了時の確認を省略しない。
                self.in_tx = true;
                self.tx_state_uncertain = true;
                return Err(error);
            }
        }
        Ok(())
    }

    pub async fn begin(&mut self) -> Result<()> {
        if self.in_tx {
            return Err(Error::Transaction("すでにトランザクション中です".into()));
        }
        self.recent_comparison_ack = None;
        if let Err(error) = self.driver.begin().await {
            if !self.tx_state_uncertain && matches!(&error, Error::MysqlReadOnlyRejected(_)) {
                return Err(error);
            }
            let _ = self.synchronize_transaction_state().await;
            if self.config.kind == crate::DbKind::Odbc {
                self.in_tx = true;
                self.tx_state_uncertain = true;
            }
            return Err(error);
        }
        self.in_tx = true;
        self.tx_state_uncertain = false;
        self.synchronize_transaction_state().await?;
        Ok(())
    }

    pub async fn commit(&mut self) -> Result<()> {
        if self.review_rollback_required {
            return Err(Error::Transaction("更新前確認の処理状態が不明なためコミットできません。ロールバックまたは再接続してください。".into()));
        }
        if !self.in_tx {
            return Err(Error::Transaction(
                "トランザクションが開始されていません".into(),
            ));
        }
        #[cfg(feature = "sqlite")]
        self.settle_acknowledged_comparison().await?;
        self.recent_comparison_ack = None;
        let result = self.driver.commit().await;
        #[cfg(feature = "postgres")]
        if matches!(&result, Err(Error::Transaction(message)) if message == crate::error::PG_TX_ABORTED)
        {
            self.in_tx = false;
            return result;
        }
        if let Err(error) = result {
            let _ = self.synchronize_transaction_state().await;
            if self.config.kind == crate::DbKind::Odbc {
                self.in_tx = true;
                self.tx_state_uncertain = true;
            }
            return Err(error);
        }
        self.in_tx = false;
        self.tx_state_uncertain = false;
        self.synchronize_transaction_state().await?;
        Ok(())
    }

    /// A comparison failed after a write. Keep the transaction intact, but
    /// prevent further SQL and commit until the caller explicitly rolls back.
    pub fn require_rollback_after_failed_comparison(&mut self) -> Result<()> {
        if !self.in_tx { return Err(Error::Transaction("トランザクションが開始されていません".into())); }
        self.review_rollback_required = true;
        self.pending_comparison = None;
        self.recent_comparison_ack = None;
        Ok(())
    }

    /// Prevent commits until the exact comparison result has reached the UI.
    pub fn hold_for_comparison_delivery(&mut self) -> Result<u64> {
        if !self.in_tx || self.tx_state_uncertain || self.review_rollback_required {
            return Err(Error::Transaction("トランザクションの状態を確認できないため、更新を中止しました".into()));
        }
        self.review_rollback_required = true;
        self.recent_comparison_ack = None;
        let token=next_session_instance()?;
        self.pending_comparison=Some(token);
        Ok(token)
    }

    pub fn acknowledge_comparison_delivery(&mut self, token: u64) -> Result<()> {
        if !self.in_tx || self.tx_state_uncertain || self.pending_comparison != Some(token) {
            return Err(Error::Transaction("更新前確認の処理状態が不明なためコミットできません。ロールバックまたは再接続してください。".into()));
        }
        self.pending_comparison=None;
        self.review_rollback_required=false;
        self.recent_comparison_ack=Some(token);
        Ok(())
    }

    /// Invalidate only the outstanding delivery, leaving rollback required.
    pub async fn reject_comparison_delivery(&mut self, token: u64) -> Result<Option<bool>> {
        if !self.in_tx || (self.pending_comparison != Some(token) && self.recent_comparison_ack != Some(token)) {
            return Err(Error::Transaction("更新前確認の処理状態が不明なためコミットできません。ロールバックまたは再接続してください。".into()));
        }
        #[cfg(feature = "sqlite")]
        if self.delivery_checkpoint.is_some() {
            self.review_rollback_required=true;
            self.finish_delivery_checkpoint(true).await?;
            self.pending_comparison=None;
            self.recent_comparison_ack=None;
            self.review_rollback_required=false;
            return Ok(Some(self.in_tx));
        }
        self.require_rollback_after_failed_comparison()?;
        Ok(None)
    }

    pub async fn rollback(&mut self) -> Result<()> {
        self.recent_comparison_ack = None;
        if !self.in_tx {
            return Err(Error::Transaction(
                "トランザクションが開始されていません".into(),
            ));
        }
        if let Err(error) = self.driver.rollback().await {
            let _ = self.synchronize_transaction_state().await;
            if self.config.kind == crate::DbKind::Odbc {
                self.in_tx = true;
                self.tx_state_uncertain = true;
            }
            return Err(error);
        }
        self.in_tx = false;
        self.tx_state_uncertain = false;
        self.synchronize_transaction_state().await?;
        if !self.in_tx && !self.tx_state_uncertain {
            self.review_rollback_required = false;
            self.pending_comparison = None;
            #[cfg(feature = "sqlite")]
            { self.delivery_checkpoint=None; }
        }
        Ok(())
    }

    pub async fn list_children(&mut self, path: &[String]) -> Result<Vec<Node>> {
        self.driver.list_children(path).await
    }

    #[cfg(feature = "sqlite")]
    pub(crate) async fn access_index_keys(
        &mut self,
        table: &str,
    ) -> Result<Option<Vec<(String, String, u32)>>> {
        self.driver.access_index_keys(table).await
    }

    pub async fn schema(&mut self) -> Result<Schema> {
        self.driver.schema().await
    }

    pub async fn ping(&mut self) -> Result<()> {
        self.driver.ping().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DbKind;
    use crate::sqlutil::Placeholder;
    use async_trait::async_trait;

    struct StateFailureDriver {
        execute_fails: bool,
        read_only_rejected: bool,
        state_unavailable: bool,
        stop_after_execute: Option<Arc<AtomicBool>>,
        driver_cancel: Option<Arc<AtomicBool>>,
    }
    #[async_trait]
    impl Driver for StateFailureDriver {
        fn cancellation_flag(&self) -> Option<Arc<AtomicBool>> {
            self.driver_cancel.clone()
        }
        async fn execute(&mut self, _: &str, _: &[BindValue], _: usize) -> Result<QueryResult> {
            if let Some(flag) = &self.stop_after_execute {
                flag.store(true, Ordering::Release);
            }
            if let Some(flag) = &self.driver_cancel {
                flag.store(true, Ordering::Release);
            }
            if self.read_only_rejected {
                Err(Error::MysqlReadOnlyRejected("読み取り専用".into()))
            } else if self.execute_fails {
                Err(Error::Sql("実行失敗".into()))
            } else {
                Ok(QueryResult {
                    affected: 2,
                    ..Default::default()
                })
            }
        }
        fn placeholder_style(&self) -> Placeholder {
            Placeholder::Question
        }
        async fn begin(&mut self) -> Result<()> {
            if self.read_only_rejected {
                Err(Error::MysqlReadOnlyRejected("読み取り専用".into()))
            } else {
                Ok(())
            }
        }
        async fn commit(&mut self) -> Result<()> {
            Ok(())
        }
        async fn rollback(&mut self) -> Result<()> {
            Ok(())
        }
        async fn transaction_state(&mut self) -> Result<Option<bool>> {
            if self.state_unavailable {
                Ok(None)
            } else {
                Err(Error::Transaction("照会失敗".into()))
            }
        }
        async fn list_children(&mut self, _: &[String]) -> Result<Vec<Node>> {
            Ok(vec![])
        }
        async fn schema(&mut self) -> Result<Schema> {
            Ok(Schema::default())
        }
        async fn ping(&mut self) -> Result<()> {
            Ok(())
        }
    }

    fn session(execute_fails: bool) -> Session {
        Session {
            instance_id: next_session_instance().unwrap(),
            config: ConnConfig {
                id: "test".into(),
                name: "test".into(),
                kind: DbKind::Mssql,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            },
            driver: Box::new(StateFailureDriver {
                execute_fails,
                read_only_rejected: false,
                state_unavailable: false,
                stop_after_execute: None,
                driver_cancel: None,
            }),
            in_tx: false,
            tx_state_uncertain: false,
            review_rollback_required: false, pending_comparison: None, recent_comparison_ack: None,
            #[cfg(feature = "sqlite")] delivery_checkpoint: None,
            script_stop: Arc::new(AtomicBool::new(false)),
            max_rows: 10,
            max_script_result_bytes: MAX_SCRIPT_RESULT_BYTES,
        }
    }

    #[tokio::test]
    async fn mysql_read_only_rejection_leaves_idle_session_reusable() {
        let mut session = session(false);
        session.config.kind = DbKind::Mysql;
        session.driver = Box::new(StateFailureDriver {
            execute_fails: false,
            read_only_rejected: true,
            state_unavailable: false,
            stop_after_execute: None,
            driver_cancel: None,
        });

        for sql in ["CREATE TABLE sample (id INTEGER)", "INSERT INTO sample VALUES (1)"] {
            let result = session.run_one(sql, &[], true).await;
            assert!(matches!(result, Err(Error::MysqlReadOnlyRejected(_))));
            assert!(!session.in_transaction());
            assert!(!session.transaction_state_uncertain());
        }

        session.in_tx = true;
        let error = session.run_one("INSERT INTO sample VALUES (1)", &[], true).await;
        assert!(matches!(error, Err(Error::MysqlReadOnlyRejected(_))));
        assert!(session.in_transaction());
        assert!(session.transaction_state_uncertain());
    }

    #[test]
    fn comparison_only_accepts_a_single_read_only_select() {
        let mut s = session(false);
        s.config.kind = DbKind::Sqlite;
        assert!(s.comparison_select("-- before\nSELECT id FROM t").is_ok());
        assert!(s.comparison_select("UPDATE t SET id=1").is_err());
        assert!(s
            .comparison_select("SELECT * FROM t; DELETE FROM t")
            .is_err());
        assert!(s.comparison_select("SELECT * INTO copied FROM t").is_err());
        assert!(s.comparison_select("SELECT * FROM t FOR UPDATE").is_err());
        s.config.kind = DbKind::Postgres;
        assert!(s.comparison_select("SELECT * FROM t FOR SHARE").is_err());
        assert!(s
            .comparison_select("SELECT * FROM t FOR KEY SHARE")
            .is_err());
        assert!(s
            .comparison_select("SELECT * FROM t FOR NO KEY UPDATE")
            .is_err());
        assert!(s
            .comparison_select("SELECT 'FOR KEY SHARE' /* FOR SHARE */")
            .is_ok());
        for sql in [
            "SELECT nextval('s')",
            "SELECT pg_catalog.\"nextval\"('s')",
            "SELECT setval('s', 42)",
            "WITH c AS (SELECT nextval('s')) SELECT * FROM c",
        ] {
            assert!(s.comparison_select(sql).is_err(), "{sql}");
        }
        assert!(s.comparison_select("SELECT 'nextval' /* setval */").is_ok());
        assert!(s
            .comparison_select("SELECT pg_catalog.U&\"next\\0076al\"('s')")
            .is_err());
        assert!(s
            .comparison_select("SELECT U&\"arbitrary\" FROM t")
            .is_err());
        assert!(s
            .comparison_select("SELECT 'U&\"next\\0076al\"' /* U&\"safe\" */")
            .is_ok());
        assert!(s.comparison_select("SELECT currval('s')").is_ok());
        assert!(s
            .comparison_select("SELECT '\\' || nextval('s')::text")
            .is_err());
        assert!(s
            .comparison_select("SELECT '\\'; DELETE FROM t; SELECT 'x'")
            .is_err());
        assert!(s.comparison_select("SELECT 'path\\file'").is_ok());
        s.config.kind = DbKind::Sqlite;
        assert!(s
            .comparison_select("WITH c AS (SELECT 1 AS id) SELECT id FROM c")
            .is_ok());
        assert!(s
            .comparison_select("WITH c AS (SELECT 1) UPDATE t SET id=1 RETURNING id")
            .is_err());
        assert!(s
            .comparison_select("WITH c AS (DELETE FROM t RETURNING id) SELECT id FROM c")
            .is_err());
        assert!(s
            .comparison_select("WITH c AS (SELECT 1) SELECT * FROM c; DELETE FROM t")
            .is_err());
        #[cfg(feature = "mysql")]
        {
            s.config.kind = DbKind::Mysql;
            assert!(s.comparison_select("SELECT * FROM t FOR SHARE").is_err());
            assert!(s
                .comparison_select("SELECT * FROM t LOCK IN SHARE MODE")
                .is_err());
            assert!(s
                .comparison_select("SELECT 1 /*! INTO OUTFILE 'safesql-forbidden' */")
                .is_err());
            assert!(s
                .comparison_select("SELECT 1 /*M! INTO OUTFILE 'safesql-forbidden' */")
                .is_err());
            assert!(s
                .comparison_select("SELECT '/*! harmless text */' /* regular comment */")
                .is_ok());
            assert!(s
                .comparison_select(
                    "WITH c AS (SELECT 1) SELECT * FROM c /*! INTO OUTFILE 'safesql-forbidden' */"
                )
                .is_err());
        }
        s.config.kind = DbKind::Mssql;
        assert!(s
            .comparison_select("SELECT NEXT VALUE FOR dbo.seq")
            .is_err());
        assert!(s
            .comparison_select("SELECT NEXT /* comment */ VALUE FOR dbo.seq")
            .is_err());
        assert!(s
            .comparison_select("SELECT 'NEXT VALUE FOR' AS [next]")
            .is_ok());
        assert!(s.comparison_select("SELECT 1 DELETE FROM t").is_err());
        assert!(s
            .comparison_select("WITH c AS (SELECT 1 AS id) SELECT id FROM c")
            .is_ok());
        assert!(s
            .comparison_select("WITH c AS (SELECT 1 AS id) SELECT id FROM c DELETE FROM t")
            .is_err());
        for sql in [
            "SELECT id FROM t WITH (UPDLOCK)",
            "SELECT id FROM t (XLOCK)",
            "SELECT id FROM t WITH (ROWLOCK, HOLDLOCK)",
            "SELECT id FROM t WITH (TABLOCKX)",
            "SELECT id FROM t WITH (REPEATABLEREAD)",
        ] {
            assert!(s.comparison_select(sql).is_err(), "{sql}");
        }
        assert!(s
            .comparison_select("SELECT [UPDLOCK], 'HOLDLOCK' FROM t WITH (NOLOCK) /* XLOCK */")
            .is_ok());
        let ambiguous = s
            .comparison_select("SELECT COALESCE(UPDLOCK, 0) FROM t")
            .unwrap_err()
            .to_string();
        assert!(ambiguous.contains("角括弧"));
        assert!(s
            .comparison_select("SELECT COALESCE([UPDLOCK], 0) FROM t")
            .is_ok());
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn production_insert_requires_review_even_when_automatic_comparison_is_disabled() {
        use std::{future::Future, pin::Pin, sync::{Arc, atomic::{AtomicUsize, Ordering}}};
        let mut cfg = session(false).config; cfg.kind = DbKind::Sqlite; cfg.database = ":memory:".into();
        let mut db = Session::open(cfg).await.unwrap();
        db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY)", &[]).await[0].as_ref().unwrap();
        let calls = Arc::new(AtomicUsize::new(0)); let capture = calls.clone();
        let mut reject = move |_: crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool> + Send>> {
            capture.fetch_add(1, Ordering::SeqCst); Box::pin(async { false })
        };
        let result = db.run_script_with_production_review("INSERT INTO sample VALUES(1)", &[], None, Default::default(), false, true, &mut reject).await;
        assert!(result[0].is_err()); assert_eq!(calls.load(Ordering::SeqCst), 1);
        let result = db.run_script("SELECT count(*) FROM sample", &[]).await;
        assert!(matches!(result[0].as_ref().unwrap().rows[0][0], crate::Value::Int(0)));
        let read = db.run_script_with_production_review("SELECT 1", &[], None, Default::default(), false, true, &mut reject).await;
        assert!(read[0].is_ok()); assert_eq!(calls.load(Ordering::SeqCst), 1);
        let other = db.run_script_with_production_review("INSERT INTO sample VALUES(2)", &[], None, Default::default(), false, false, &mut reject).await;
        assert!(other[0].is_ok()); assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut approve = |_: crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool> + Send>> { Box::pin(async { true }) };
        let allowed = db.run_script_with_production_review("INSERT INTO sample VALUES(3)", &[], None, Default::default(), false, true, &mut approve).await;
        assert!(allowed[0].is_ok()); assert!(db.in_tx); db.rollback().await.unwrap();
        let result = db.run_script("SELECT count(*) FROM sample", &[]).await;
        assert!(matches!(result[0].as_ref().unwrap().rows[0][0], crate::Value::Int(0)));
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn automatic_write_batch_compares_then_explicitly_approves_unavailable_write() {
        use std::{future::Future,pin::Pin,sync::{Arc,Mutex}};
        use crate::write_review::AutomaticWriteResult;
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        for result in db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO sample VALUES(1,'open'),(2,'open'); CREATE TABLE no_key(id INTEGER,status TEXT); INSERT INTO no_key VALUES(2,'open')",&[]).await {result.unwrap();}
        let events=Arc::new(Mutex::new(Vec::new()));let events2=events.clone();
        let mut approve=move |p:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {
            events2.lock().unwrap().push((p.unverified,p.comparison_reason));Box::pin(async {true})
        };
        let results=db.run_script_with_automatic_write_comparison(
            "UPDATE sample SET status='closed' WHERE id=1; UPDATE no_key SET status='closed' WHERE id=2; SELECT * FROM sample",&[],None,Default::default(),false,&mut approve).await;
        assert_eq!(results.len(),3);
        assert!(matches!(&results[0].result,Ok(AutomaticWriteResult::Compared(c)) if c.before.rows.len()==1 && c.after.rows.len()==1));
        assert!(matches!(&results[1].result,Ok(AutomaticWriteResult::Uncompared(_))));
        assert!(matches!(&results[2].result,Ok(AutomaticWriteResult::Normal(_))));
        let events=events.lock().unwrap();assert_eq!(events.len(),3);assert!(!events[0].0);assert!(events[1].0 && events[1].1.is_some());assert!(!events[2].0);
        drop(events);assert!(db.in_transaction());db.rollback().await.unwrap();
        let rows=db.run_script("SELECT count(*) FROM sample WHERE status='open'",&[]).await.remove(0).unwrap();
        assert_eq!(rows.rows,vec![vec![crate::Value::Int(2)]]);
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn automatic_write_fallback_requires_approval_and_stops_remaining_statements() {
        use std::{future::Future,pin::Pin};
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        for result in db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO sample VALUES(1,'open'),(2,'open'); CREATE TABLE no_key(id INTEGER,status TEXT); INSERT INTO no_key VALUES(2,'open')",&[]).await {result.unwrap();}
        let mut approve_first=|p:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(std::future::ready(!p.unverified))};
        let results=db.run_script_with_automatic_write_comparison(
            "UPDATE sample SET status='closed' WHERE id=1; UPDATE no_key SET status='closed' WHERE id=2; SELECT * FROM sample",&[],None,Default::default(),false,&mut approve_first).await;
        assert_eq!(results.len(),2);assert!(matches!(results[1].result,Err(Error::Cancelled)));
        let rows=db.run_script("SELECT id FROM sample WHERE status='closed' ORDER BY id",&[]).await.remove(0).unwrap();
        assert_eq!(rows.rows,vec![vec![crate::Value::Int(1)]]);db.rollback().await.unwrap();
        let mut reject=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {false})};
        let results=db.run_script_with_automatic_write_comparison("INSERT INTO sample VALUES(3,'new')",&[],None,Default::default(),false,&mut reject).await;
        assert!(matches!(results[0].result,Err(Error::Cancelled)));assert!(!db.in_transaction());
        let rows=db.run_script("SELECT count(*) FROM sample",&[]).await.remove(0).unwrap();assert_eq!(rows.rows,vec![vec![crate::Value::Int(2)]]);
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn automatic_comparison_unavailable_insert_requires_review_and_remains_rollbackable() {
        use std::{future::Future,pin::Pin,sync::{Arc,Mutex}};
        use crate::write_review::AutomaticWriteResult;
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY, value TEXT)",&[]).await.remove(0).unwrap();
        let previews=Arc::new(Mutex::new(Vec::new()));let captured=previews.clone();
        let mut approve=move |preview:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {
            captured.lock().unwrap().push((preview.unverified,preview.comparison_reason));Box::pin(async {true})
        };
        let results=db.run_script_with_automatic_write_comparison("INSERT INTO sample VALUES (1,'added')",&[],None,Default::default(),false,&mut approve).await;
        assert!(matches!(&results[0].result,Ok(AutomaticWriteResult::Uncompared(_))));
        let previews=previews.lock().unwrap();
        assert!(previews.iter().any(|(unverified,reason)| *unverified && reason.is_some()));drop(previews);
        assert!(db.in_transaction());
        let before=db.run_script("SELECT COUNT(*) FROM sample",&[]).await.remove(0).unwrap();
        assert_eq!(before.rows,vec![vec![crate::Value::Int(1)]]);
        db.rollback().await.unwrap();
        let after=db.run_script("SELECT COUNT(*) FROM sample",&[]).await.remove(0).unwrap();
        assert_eq!(after.rows,vec![vec![crate::Value::Int(0)]]);
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn automatic_write_batch_compares_each_update_in_the_existing_transaction() {
        use std::{future::Future,pin::Pin};use crate::write_review::AutomaticWriteResult;
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        for result in db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO sample VALUES(1,'open')",&[]).await {result.unwrap();}
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let outcomes=db.run_script_with_automatic_write_comparison("UPDATE sample SET status='step1' WHERE id=1; UPDATE sample SET status='done' WHERE id=1",&[],None,Default::default(),false,&mut approve).await;
        assert_eq!(outcomes.len(),2);
        assert!(matches!(&outcomes[0].result,Ok(AutomaticWriteResult::Compared(_))));
        assert!(matches!(&outcomes[1].result,Ok(AutomaticWriteResult::Compared(c)) if c.before.rows[0][1]==crate::Value::Text("step1".into()) && c.after.rows[0][1]==crate::Value::Text("done".into())));
        assert!(db.in_transaction());db.rollback().await.unwrap();
        let rows=db.run_script("SELECT status FROM sample",&[]).await.remove(0).unwrap();assert_eq!(rows.rows,vec![vec![crate::Value::Text("open".into())]]);
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn automatic_write_comparison_failure_rolls_back_only_the_current_statement() {
        use std::{future::Future,pin::Pin};use crate::write_review::AutomaticWriteResult;
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        for result in db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO sample VALUES(1,'open')",&[]).await {result.unwrap();}
        db.driver.execute("CREATE TRIGGER move_id AFTER UPDATE OF status ON sample WHEN NEW.status='bad' BEGIN UPDATE sample SET id=id+100 WHERE id=NEW.id; END",&[],10).await.unwrap();
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let outcomes=db.run_script_with_automatic_write_comparison("UPDATE sample SET status='step1' WHERE id=1; UPDATE sample SET status='bad' WHERE id=1; SELECT * FROM sample",&[],None,Default::default(),false,&mut approve).await;
        assert_eq!(outcomes.len(),2);assert!(matches!(&outcomes[0].result,Ok(AutomaticWriteResult::Compared(_))));assert!(outcomes[1].result.is_err());
        assert!(db.in_transaction());assert!(!db.transaction_state_uncertain());
        let rows=db.run_script("SELECT id,status FROM sample",&[]).await.remove(0).unwrap();
        assert_eq!(rows.rows,vec![vec![crate::Value::Int(1),crate::Value::Text("step1".into())]]);
        db.rollback().await.unwrap();
        let rows=db.run_script("SELECT status FROM sample",&[]).await.remove(0).unwrap();assert_eq!(rows.rows,vec![vec![crate::Value::Text("open".into())]]);
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn strict_comparison_metadata_reports_query_failure_instead_of_no_key() {
        let mut db=session(true);db.config.kind=DbKind::Sqlite;
        let result=crate::result_keys::strict_primary_key(&mut db,"SELECT * FROM sample",&["id".into()]).await;
        assert!(result.is_err(),"metadata failure must not be classified as a missing primary key");
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn sqlite_delivery_checkpoint_rolls_back_only_new_work() {
        use std::{future::Future,pin::Pin};
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,label TEXT)",&[]).await.remove(0).unwrap();
        db.begin().await.unwrap();db.run_script("INSERT INTO sample VALUES(10,'prior')",&[]).await.remove(0).unwrap();
        let checkpoint=db.begin_comparison_checkpoint().await.unwrap();
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let compared=db.run_compared_write("INSERT INTO sample(id,label) VALUES(1,'new')",&[],Default::default(),&mut approve).await.unwrap();
        assert_eq!(compared.after.rows.len(),1);
        db.rollback_comparison_checkpoint(checkpoint).await.unwrap();
        assert!(db.in_transaction());
        assert_eq!(db.run_script("SELECT id,label FROM sample",&[]).await.remove(0).unwrap().rows,vec![vec![crate::Value::Int(10),crate::Value::Text("prior".into())]]);
        db.rollback().await.unwrap();
        let checkpoint=db.begin_comparison_checkpoint().await.unwrap();
        db.run_compared_write("INSERT INTO sample(id,label) VALUES(2,'new')",&[],Default::default(),&mut approve).await.unwrap();
        db.rollback_comparison_checkpoint(checkpoint).await.unwrap();
        assert!(!db.in_transaction());assert!(db.run_script("SELECT * FROM sample",&[]).await.remove(0).unwrap().rows.is_empty());
        let checkpoint=db.begin_comparison_checkpoint().await.unwrap();
        db.run_compared_write("INSERT INTO sample(id,label) VALUES(3,'kept')",&[],Default::default(),&mut approve).await.unwrap();
        db.release_comparison_checkpoint(checkpoint).await.unwrap();assert!(db.in_transaction());db.commit().await.unwrap();
        assert_eq!(db.run_script("SELECT id FROM sample",&[]).await.remove(0).unwrap().rows[0][0],crate::Value::Int(3));
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn sqlite_insert_comparison_previews_and_keeps_transaction_pending() {
        use std::{future::Future,pin::Pin,sync::{Arc,Mutex}};
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,label TEXT)",&[]).await.remove(0).unwrap();
        let observed=Arc::new(Mutex::new(Vec::new())); let captured=observed.clone();
        let mut approve=move |preview:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {
            captured.lock().unwrap().push((preview.operation,preview.rows,preview.after.rows));Box::pin(async {true})
        };
        let params=[Param{name:"name".into(),ty:crate::ParamType::Text,value:Some("A'B".into())}];
        let result=db.run_compared_write("INSERT INTO sample(id,label) VALUES(1,:name),(2,'next')",&params,Default::default(),&mut approve).await.unwrap();
        assert!(db.in_transaction()); assert!(result.before.rows.is_empty()); assert_eq!(result.after.rows.len(),2);
        assert_eq!(result.comparison.after.len(),2); assert!(result.comparison.after.iter().all(|row|row.counterpart.is_none()));
        assert_eq!(observed.lock().unwrap()[0].0,"insert");assert_eq!(observed.lock().unwrap()[0].1,Some(2));
        db.rollback().await.unwrap();assert!(db.run_script("SELECT * FROM sample",&[]).await.remove(0).unwrap().rows.is_empty());
        db.driver.execute("CREATE TRIGGER deny AFTER INSERT ON sample BEGIN DELETE FROM sample; END",&[],10).await.unwrap();
        assert!(matches!(db.run_compared_write("INSERT INTO sample(id,label) VALUES(3,'x')",&[],Default::default(),&mut approve).await,Err(Error::ComparisonUnavailable(_))));
        assert!(!db.in_transaction());
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn sqlite_insert_comparison_rejects_concurrent_insert_after_preview() {
        use sqlx::Connection;
        use std::{future::Future,pin::Pin};
        let dir=tempfile::tempdir().unwrap();let file=dir.path().join("concurrent.sqlite");
        let options=sqlx::sqlite::SqliteConnectOptions::new().filename(&file).create_if_missing(true);
        let mut setup=sqlx::SqliteConnection::connect_with(&options).await.unwrap();
        sqlx::query("PRAGMA journal_mode=WAL").execute(&mut setup).await.unwrap();
        sqlx::query("CREATE TABLE sample(id INTEGER PRIMARY KEY,label TEXT)").execute(&mut setup).await.unwrap();
        drop(setup);
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=file.to_string_lossy().into_owned();
        let mut db=Session::open(cfg).await.unwrap();
        let mut approve=move |_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {
            let options=options.clone();
            Box::pin(async move {
                let mut writer=sqlx::SqliteConnection::connect_with(&options).await.unwrap();
                sqlx::query("INSERT INTO sample VALUES(1,'other')").execute(&mut writer).await.unwrap();
                true
            })
        };
        let result=db.run_compared_write("INSERT INTO sample(id,label) VALUES(1,'ours')",&[],Default::default(),&mut approve).await;
        assert!(result.is_err());assert!(!matches!(result,Err(Error::ComparisonUnavailable(_))));
        assert!(!db.in_transaction());
        let rows=db.run_script("SELECT id,label FROM sample",&[]).await.remove(0).unwrap();
        assert_eq!(rows.rows,vec![vec![crate::Value::Int(1),crate::Value::Text("other".into())]]);
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn sqlite_insert_comparison_rejects_untraceable_or_cancelled_changes() {
        use std::{future::Future,pin::Pin};
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        for result in db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,label TEXT); INSERT INTO sample VALUES(1,'existing'); CREATE TABLE no_key(id INTEGER,label TEXT)",&[]).await {result.unwrap();}
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        for sql in ["INSERT INTO sample(label) VALUES('generated')", "INSERT INTO sample(id,label) VALUES(1,'collision')", "INSERT INTO sample(id,label) VALUES(2,'first'),(2,'duplicate')", "INSERT INTO no_key(id,label) VALUES(4,'no key')", "INSERT INTO sample(id,label) SELECT 5,'query'"] {
            assert!(matches!(db.run_compared_write(sql,&[],Default::default(),&mut approve).await,Err(Error::ComparisonUnavailable(_))),"{sql}");
            assert!(!db.in_transaction(),"{sql}");
        }
        let mut reject=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {false})};
        assert!(matches!(db.run_compared_write("INSERT INTO sample(id,label) VALUES(6,'cancelled')",&[],Default::default(),&mut reject).await,Err(Error::Cancelled)));
        let rows=db.run_script("SELECT id,label FROM sample",&[]).await.remove(0).unwrap();
        assert_eq!(rows.rows,vec![vec![crate::Value::Int(1),crate::Value::Text("existing".into())]]);
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn comparison_batch_cannot_commit_before_review() {
        use std::{future::Future,pin::Pin};
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        for result in db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,label TEXT); INSERT INTO sample VALUES(1,'before')",&[]).await {result.unwrap();}
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let results=db.run_script_with_automatic_write_comparison("UPDATE sample SET label='after' WHERE id=1; COMMIT",&[],None,Default::default(),false,&mut approve).await;
        assert!(matches!(&results[0].result,Err(Error::Sql(_))));
        assert!(!db.in_transaction());
        assert_eq!(db.run_script("SELECT label FROM sample",&[]).await.remove(0).unwrap().rows[0][0],crate::Value::Text("before".into()));
        for control in ["ROLLBACK", "END TRANSACTION"] {
            let sql=format!("UPDATE sample SET label='after' WHERE id=1; {control}");
            let result=db.run_script_with_automatic_write_comparison(&sql,&[],None,Default::default(),false,&mut approve).await;
            assert!(matches!(&result[0].result,Err(Error::Sql(_))),"{control}");
        }
        let result=db.run_script_with_automatic_write_comparison("SELECT 'COMMIT'; UPDATE sample SET label='after' WHERE id=1",&[],None,Default::default(),false,&mut approve).await;
        assert!(matches!(&result[1].result,Ok(crate::write_review::AutomaticWriteResult::Compared(_))));
        let end=db.run_script_with_automatic_write_comparison("ROLLBACK",&[],None,Default::default(),false,&mut approve).await;
        assert!(matches!(&end[0].result,Ok(crate::write_review::AutomaticWriteResult::Normal(_))));
        assert!(!db.in_transaction());
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn with_insert_without_comparison_requires_explicit_approval() {
        use std::{future::Future,pin::Pin,sync::{Arc,Mutex}};
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY)",&[]).await.remove(0).unwrap();
        let seen=Arc::new(Mutex::new(Vec::new()));let captured=seen.clone();
        let mut reject=move |preview:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {
            captured.lock().unwrap().push((preview.unverified,preview.comparison_reason));Box::pin(async {false})
        };
        let outcomes=db.run_script_with_automatic_write_comparison("WITH source(id) AS (SELECT 1) INSERT INTO sample(id) SELECT id FROM source",&[],None,Default::default(),false,&mut reject).await;
        assert!(matches!(&outcomes[0].result,Err(Error::Cancelled)));
        assert_eq!(seen.lock().unwrap().len(),1);assert!(seen.lock().unwrap()[0].0);assert!(seen.lock().unwrap()[0].1.is_some());
        assert!(db.run_script("SELECT * FROM sample",&[]).await.remove(0).unwrap().rows.is_empty());
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let outcomes=db.run_script_with_automatic_write_comparison("WITH source(id) AS (SELECT 1) INSERT INTO sample(id) SELECT id FROM source",&[],None,Default::default(),false,&mut approve).await;
        assert!(matches!(&outcomes[0].result,Ok(crate::write_review::AutomaticWriteResult::Uncompared(_))));
        assert!(db.in_transaction());db.rollback().await.unwrap();
        assert!(db.run_script("SELECT * FROM sample",&[]).await.remove(0).unwrap().rows.is_empty());
        let read=db.run_script_with_automatic_write_comparison("WITH source(id) AS (SELECT 1) SELECT id FROM source",&[],None,Default::default(),false,&mut reject).await;
        assert!(matches!(&read[0].result,Ok(crate::write_review::AutomaticWriteResult::Normal(_))));
        assert_eq!(seen.lock().unwrap().len(),1);
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    #[cfg(feature = "postgres")]
    #[ignore = "requires dedicated localhost PostgreSQL on port 25496"]
    async fn postgres_comparison_batch_cannot_commit_before_review() {
        use std::{future::Future,pin::Pin};
        let cfg:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"test","name":"test","kind":"postgres","host":"127.0.0.1","port":25496,"database":"postgres","user":"postgres","ssl_mode":"disable"})).unwrap();
        let mut db=Session::open(cfg).await.unwrap();
        for result in db.run_script("CREATE TEMP TABLE veq_cte_test(id INTEGER PRIMARY KEY,label TEXT); INSERT INTO veq_cte_test VALUES(1,'before')",&[]).await {result.unwrap();}
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let batch=db.run_script_with_automatic_write_comparison("UPDATE veq_cte_test SET label='after' WHERE id=1; COMMIT",&[],None,Default::default(),false,&mut approve).await;
        assert!(matches!(&batch[0].result,Err(Error::Sql(_))));assert!(!db.in_transaction());
        assert_eq!(db.run_script("SELECT label FROM veq_cte_test",&[]).await.remove(0).unwrap().rows[0][0],crate::Value::Text("before".into()));
        let batch=db.run_script_with_automatic_write_comparison("UPDATE veq_cte_test SET label='after' WHERE id=1",&[],None,Default::default(),false,&mut approve).await;
        assert!(matches!(&batch[0].result,Ok(crate::write_review::AutomaticWriteResult::Compared(_))));
        assert!(db.in_transaction());db.rollback().await.unwrap();
        assert_eq!(db.run_script("SELECT label FROM veq_cte_test",&[]).await.remove(0).unwrap().rows[0][0],crate::Value::Text("before".into()));
    }

    #[cfg(feature = "sqlite")]
    #[cfg(feature = "postgres")]
    #[tokio::test]
    #[ignore = "requires dedicated localhost PostgreSQL on port 25496"]
    async fn postgres_with_insert_requires_approval_and_rolls_back() {
        use std::{future::Future,pin::Pin,sync::{Arc,Mutex}};
        let cfg:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"test","name":"test","kind":"postgres","host":"127.0.0.1","port":25496,"database":"postgres","user":"postgres","ssl_mode":"disable"})).unwrap();
        let mut db=Session::open(cfg).await.unwrap();
        db.run_script("CREATE TEMP TABLE veq_cte_test(id INTEGER PRIMARY KEY)",&[]).await.remove(0).unwrap();
        let seen=Arc::new(Mutex::new(0));let captured=seen.clone();
        let mut reject=move |preview:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {
            assert!(preview.unverified && preview.comparison_reason.is_some());*captured.lock().unwrap()+=1;Box::pin(async {false})
        };
        let sql="WITH source(id) AS (SELECT 1) INSERT INTO veq_cte_test(id) SELECT id FROM source";
        let outcomes=db.run_script_with_automatic_write_comparison(sql,&[],None,Default::default(),false,&mut reject).await;
        assert!(matches!(&outcomes[0].result,Err(Error::Cancelled)));assert_eq!(*seen.lock().unwrap(),1);
        assert!(db.run_script("SELECT * FROM veq_cte_test",&[]).await.remove(0).unwrap().rows.is_empty());
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let outcomes=db.run_script_with_automatic_write_comparison(sql,&[],None,Default::default(),false,&mut approve).await;
        assert!(matches!(&outcomes[0].result,Ok(crate::write_review::AutomaticWriteResult::Uncompared(_))));
        assert!(db.in_transaction());db.rollback().await.unwrap();
        assert!(db.run_script("SELECT * FROM veq_cte_test",&[]).await.remove(0).unwrap().rows.is_empty());
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn sqlite_insert_comparison_runs_with_other_statements() {
        use std::{future::Future,pin::Pin}; use crate::write_review::AutomaticWriteResult;
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,label TEXT)",&[]).await.remove(0).unwrap();
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let results=db.run_script_with_automatic_write_comparison("SELECT count(*) FROM sample; INSERT INTO sample(id,label) VALUES(1,'added'); SELECT count(*) FROM sample",&[],None,Default::default(),false,&mut approve).await;
        assert_eq!(results.len(),3);
        assert!(matches!(&results[0].result,Ok(AutomaticWriteResult::Normal(_))));
        assert!(matches!(&results[1].result,Ok(AutomaticWriteResult::Compared(c)) if c.before.rows.is_empty() && c.after.rows.len()==1));
        assert!(matches!(&results[2].result,Ok(AutomaticWriteResult::Normal(result)) if result.rows[0][0]==crate::Value::Int(1)));
        assert!(db.in_transaction()); db.rollback().await.unwrap();
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn sqlite_insert_comparison_exports_added_rows_as_literal_values() {
        use std::{future::Future,io::Cursor,pin::Pin};
        use calamine::{Data,Reader,Xlsx};
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,label TEXT)",&[]).await.remove(0).unwrap();
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let compared=db.run_compared_write("INSERT INTO sample(id,label) VALUES(1,'=1+1'),(2,'<tag>')",&[],Default::default(),&mut approve).await.unwrap();
        let pair=crate::excel::EvidencePair {title:"insert".into(),before:compared.before,after:compared.after,keys:compared.keys};
        let bytes=crate::excel::evidence_to_xlsx_document(std::slice::from_ref(&pair),false,None,crate::excel::ExportLanguage::En,&[]).unwrap();
        let mut book=Xlsx::new(Cursor::new(bytes)).unwrap();
        let sheet=book.worksheet_range("Comparison").unwrap();
        let cells:Vec<_>=sheet.rows().flatten().collect();
        assert_eq!(cells.iter().filter(|v|***v==Data::String("+ Added".into())).count(),2);
        assert!(cells.iter().any(|v|**v==Data::String("=1+1".into())));
        assert!(cells.iter().any(|v|**v==Data::String("<tag>".into())));
        let html=String::from_utf8(crate::excel::evidence_to_html_document(std::slice::from_ref(&pair),None,crate::excel::ExportLanguage::En,&[]).unwrap()).unwrap();
        assert!(html.contains("+ Added"));assert!(html.contains("&lt;tag&gt;"));assert!(!html.contains("<tag>"));
        assert!(db.in_transaction());db.rollback().await.unwrap();
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn sqlite_insert_comparison_failure_preserves_earlier_pending_work() {
        use std::{future::Future,pin::Pin};
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,label TEXT UNIQUE)",&[]).await.remove(0).unwrap();
        db.begin().await.unwrap(); db.run_script("INSERT INTO sample VALUES(10,'prior')",&[]).await.remove(0).unwrap();
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let result=db.run_compared_write("INSERT INTO sample(id,label) VALUES(1,'prior')",&[],Default::default(),&mut approve).await;
        assert!(result.is_err());assert!(db.in_transaction());assert!(!db.transaction_state_uncertain());
        let rows=db.run_script("SELECT id,label FROM sample",&[]).await.remove(0).unwrap();
        assert_eq!(rows.rows,vec![vec![crate::Value::Int(10),crate::Value::Text("prior".into())]]);
        db.rollback().await.unwrap();
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn insert_preview_is_bounded_and_does_not_write() {
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg.clone()).await.unwrap();
        db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,label TEXT)",&[]).await.remove(0).unwrap();
        let plan=crate::write_review::insert_values_plan(&cfg,"INSERT INTO sample(id,label) VALUES (1,:name),(2,'ok')").unwrap().unwrap();
        let params=[Param{name:"name".into(),ty:crate::ParamType::Text,value:Some("A'B".into())}];
        let preview=db.prepare_insert_preview(&plan,&params,Default::default()).await.unwrap();
        assert_eq!(preview.columns,vec!["id","label"]);
        assert_eq!(preview.rows,vec![vec![crate::Value::Int(1),crate::Value::Text("A'B".into())],vec![crate::Value::Int(2),crate::Value::Text("ok".into())]]);
        assert!(db.run_script("SELECT * FROM sample",&[]).await.remove(0).unwrap().rows.is_empty());
        let limit=crate::write_review::ReviewLimit::from_saved(Some(&serde_json::json!(1)));
        assert!(matches!(db.prepare_insert_preview(&plan,&params,limit).await,Err(Error::ComparisonUnavailable(_))));
        db.script_stop.store(true,Ordering::Release);
        assert!(matches!(db.prepare_insert_preview(&plan,&params,Default::default()).await,Err(Error::Cancelled)));
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn sqlite_compared_write_returns_actual_changes_and_keeps_transaction_pending() {
        use std::{future::Future,pin::Pin};
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        for result in db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO sample VALUES(1,'open'),(2,'open')",&[]).await {result.unwrap();}
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> { Box::pin(async {true}) };
        let compared=db.run_compared_write("UPDATE sample SET status='closed' WHERE status='open'",&[],Default::default(),&mut approve).await.unwrap();
        assert!(db.in_transaction());assert_eq!(compared.before.rows.len(),2);assert_eq!(compared.after.rows.len(),2);
        assert!(compared.comparison.before.iter().all(|r|r.counterpart.is_some() && r.changed==vec![false,true]));
        db.rollback().await.unwrap();
        let result=db.run_script("SELECT count(*) FROM sample WHERE status='open'",&[]).await.remove(0).unwrap();
        assert_eq!(result.rows,vec![vec![crate::Value::Int(2)]]);
        let deleted=db.run_compared_write("DELETE FROM sample WHERE id=1",&[],Default::default(),&mut approve).await.unwrap();
        assert_eq!(deleted.before.rows.len(),1);assert!(deleted.after.rows.is_empty());assert!(db.in_transaction());
        db.rollback().await.unwrap();
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn sqlite_compared_write_rolls_back_if_trigger_changes_primary_key_or_user_declines() {
        use std::{future::Future,pin::Pin};
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg).await.unwrap();
        for result in db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO sample VALUES(1,'open')",&[]).await {result.unwrap();}
        db.driver.execute("CREATE TRIGGER move_id AFTER UPDATE OF status ON sample BEGIN UPDATE sample SET id=id+100 WHERE id=NEW.id; END",&[],10).await.unwrap();
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> { Box::pin(async {true}) };
        let error=db.run_compared_write("UPDATE sample SET status='closed' WHERE id=1",&[],Default::default(),&mut approve).await.unwrap_err();
        assert!(error.to_string().contains("主キー"));assert!(!matches!(error,Error::ComparisonUnavailable(_)));assert!(!db.in_transaction());
        let result=db.run_script("SELECT id,status FROM sample",&[]).await.remove(0).unwrap();
        assert_eq!(result.rows,vec![vec![crate::Value::Int(1),crate::Value::Text("open".into())]]);
        let mut reject=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> { Box::pin(async {false}) };
        assert!(matches!(db.run_compared_write("UPDATE sample SET status='closed' WHERE id=1",&[],Default::default(),&mut reject).await,Err(Error::Cancelled)));
        assert!(!db.in_transaction());
        for result in db.run_script("CREATE TABLE no_key(id INTEGER,status TEXT); INSERT INTO no_key VALUES(1,'open')",&[]).await {result.unwrap();}
        let unavailable=db.run_compared_write("UPDATE no_key SET status='closed' WHERE id=1",&[],Default::default(),&mut approve).await;
        assert!(matches!(unavailable,Err(Error::ComparisonUnavailable(_))));assert!(!db.in_transaction());
        let result=db.run_script("SELECT status FROM no_key",&[]).await.remove(0).unwrap();
        assert_eq!(result.rows,vec![vec![crate::Value::Text("open".into())]]);
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn sqlite_write_comparison_prototype_reads_by_primary_key_inside_transaction() {
        let mut cfg=session(false).config;cfg.kind=DbKind::Sqlite;cfg.database=":memory:".into();
        let mut db=Session::open(cfg.clone()).await.unwrap();
        for result in db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY, status TEXT); INSERT INTO sample VALUES(1,'open'),(2,'open')",&[]).await {result.unwrap();}
        let sql="UPDATE sample SET status='closed' WHERE status='open'";
        let crate::write_review::Plan::Rows(plan)=crate::write_review::plan(&cfg,sql).unwrap().unwrap() else {panic!("row plan")};
        db.begin().await.unwrap();
        let rows=db.review_rows(&plan,&[],Default::default(),true).await.unwrap();
        let before=plan.comparison_before(&rows).unwrap();
        let source=format!("SELECT * FROM {}",plan.table);
        let order=crate::result_keys::comparison_order(&mut db,&source,&before.columns).await;
        assert_eq!(order.primary_key,vec![0]);
        let keys=order.primary_key.iter().map(|i|before.columns[*i].clone()).collect::<Vec<_>>();
        let reads=crate::write_review::comparison_after_key_reads(&cfg,&plan,&before,&keys).unwrap();
        for result in db.run_script(sql,&[]).await {result.unwrap();}
        let mut after=QueryResult {columns:before.columns.clone(),..Default::default()};
        for (sql,params) in reads {
            let mut result=db.review_read(&sql,&params,3).await.unwrap();
            assert_eq!(result.columns,after.columns); assert!(!result.truncated);
            after.rows.append(&mut result.rows);
        }
        let comparison=crate::comparison::compare(&before,&after,&order.primary_key).unwrap();
        assert_eq!(comparison.before.len(),2);
        assert!(comparison.before.iter().all(|row| row.counterpart.is_some() && row.changed == vec![false,true]));
        db.rollback().await.unwrap();
        let result=db.run_script("SELECT count(*) FROM sample WHERE status='open'",&[]).await.remove(0).unwrap();
        assert_eq!(result.rows,vec![vec![crate::Value::Int(2)]]);
    }

    #[cfg(all(feature = "sqlite", feature = "postgres"))]
    #[tokio::test]
    #[ignore = "requires the disposable localhost PostgreSQL fixture on port 25496"]
    async fn postgres_write_comparison_key_reads_follow_original_rows() {
        let port: u16=std::env::var("VEQSQL_MACRO_TEST_PG_PORT").unwrap().parse().unwrap();
        assert_eq!(port,25496);
        let cfg:ConnConfig=serde_json::from_value(serde_json::json!({"id":"compare-test","name":"compare-test",
            "kind":"postgres","host":"127.0.0.1","port":port,"database":"postgres","user":"postgres","ssl_mode":"disable"})).unwrap();
        let mut db=Session::open(cfg.clone()).await.unwrap();
        for result in db.run_script("CREATE TEMP TABLE veq_compare_test(id INTEGER PRIMARY KEY,status TEXT CHECK(status <> 'fail')); INSERT INTO veq_compare_test VALUES(1,'open'),(2,'open')",&[]).await {result.unwrap();}
        let sql="UPDATE veq_compare_test SET status='closed' WHERE status='open'";
        let crate::write_review::Plan::Rows(plan)=crate::write_review::plan(&cfg,sql).unwrap().unwrap() else {panic!("row plan")};
        db.begin().await.unwrap();
        let before=plan.comparison_before(&db.review_rows(&plan,&[],Default::default(),true).await.unwrap()).unwrap();
        let source=format!("SELECT * FROM {}",plan.table);
        let order=crate::result_keys::comparison_order(&mut db,&source,&before.columns).await;
        assert_eq!(order.primary_key,vec![0]);
        let keys=order.primary_key.iter().map(|i|before.columns[*i].clone()).collect::<Vec<_>>();
        let reads=crate::write_review::comparison_after_key_reads(&cfg,&plan,&before,&keys).unwrap();
        for result in db.run_script(sql,&[]).await {result.unwrap();}
        let mut after=QueryResult {columns:before.columns.clone(),..Default::default()};
        for (sql,params) in reads {
            let mut result=db.review_read(&sql,&params,3).await.unwrap();
            assert_eq!(result.columns,after.columns); assert!(!result.truncated);after.rows.append(&mut result.rows);
        }
        let diff=crate::comparison::compare(&before,&after,&order.primary_key).unwrap();
        assert!(diff.before.iter().all(|row|row.counterpart.is_some() && row.changed==vec![false,true]));
        db.rollback().await.unwrap();
        let result=db.run_script("SELECT count(*) FROM veq_compare_test WHERE status='open'",&[]).await.remove(0).unwrap();
        assert_eq!(result.rows,vec![vec![crate::Value::Int(2)]]);
        use std::{future::Future,pin::Pin};
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        for result in db.run_script("CREATE FUNCTION pg_temp.veq_move_id() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.status = 'bad' THEN NEW.id := NEW.id + 100; END IF; RETURN NEW; END $$; CREATE TRIGGER veq_move_id BEFORE UPDATE ON veq_compare_test FOR EACH ROW EXECUTE FUNCTION pg_temp.veq_move_id()",&[]).await {result.unwrap();}
        let compared=db.run_compared_write(sql,&[],Default::default(),&mut approve).await.unwrap();
        assert!(db.in_transaction());assert_eq!(compared.before.rows.len(),2);
        assert!(compared.comparison.before.iter().all(|row|row.counterpart.is_some() && row.changed==vec![false,true]));
        let failure=db.run_compared_write("UPDATE veq_compare_test SET status='bad' WHERE id=1",&[],Default::default(),&mut approve).await;
        assert!(failure.is_err());assert!(db.in_transaction());assert!(!db.transaction_state_uncertain());
        let retained=db.run_script("SELECT status FROM veq_compare_test WHERE id=1",&[]).await.remove(0).unwrap();
        assert_eq!(retained.rows,vec![vec![crate::Value::Text("closed".into())]]);
        let rejected=db.run_compared_write("UPDATE veq_compare_test SET status='fail' WHERE id=1",&[],Default::default(),&mut approve).await;
        assert!(rejected.is_err());assert!(db.in_transaction());assert!(!db.transaction_state_uncertain());
        let still_closed=db.run_script("SELECT status FROM veq_compare_test WHERE id=1",&[]).await.remove(0).unwrap();
        assert_eq!(still_closed.rows,vec![vec![crate::Value::Text("closed".into())]]);
        let unsupported=db.run_compared_write("UPDATE veq_compare_test SET id=id+10 WHERE id=1",&[],Default::default(),&mut approve).await;
        assert!(matches!(unsupported,Err(Error::ComparisonUnavailable(_))));assert!(db.in_transaction());
        let second=db.run_compared_write("UPDATE veq_compare_test SET status='done' WHERE status='closed'",&[],Default::default(),&mut approve).await.unwrap();
        assert!(second.before.rows.iter().all(|row|row[1]==crate::Value::Text("closed".into())));
        assert!(second.after.rows.iter().all(|row|row[1]==crate::Value::Text("done".into())));
        db.rollback().await.unwrap();
        let result=db.run_script("SELECT count(*) FROM veq_compare_test WHERE status='open'",&[]).await.remove(0).unwrap();
        assert_eq!(result.rows,vec![vec![crate::Value::Int(2)]]);
        for result in db.run_script("CREATE TEMP TABLE veq_uuid_test(id UUID PRIMARY KEY,status TEXT); INSERT INTO veq_uuid_test VALUES('f47ac10b-58cc-4372-a567-0e02b2c3d479','open')",&[]).await {result.unwrap();}
        let failure=db.run_compared_write("UPDATE veq_uuid_test SET status='closed' WHERE status='open'",&[],Default::default(),&mut approve).await;
        assert!(failure.is_err(),"unsupported UUID key unexpectedly accepted");
        assert!(!matches!(failure,Err(Error::ComparisonUnavailable(_))),"an unclassified database error must not permit fallback");
        assert!(!db.in_transaction());
        let result=db.run_script("SELECT status FROM veq_uuid_test",&[]).await.remove(0).unwrap();
        assert_eq!(result.rows,vec![vec![crate::Value::Text("open".into())]]);
    }

    #[cfg(all(feature = "sqlite", feature = "mysql"))]
    #[tokio::test]
    #[ignore = "requires a disposable localhost MySQL or MariaDB fixture"]
    async fn mysql_compared_update_and_delete_preserve_transaction() {
        use sqlx::{Connection,Executor};
        use std::{future::Future,pin::Pin};
        let port:u16=std::env::var("VEQSQL_MACRO_TEST_MYSQL_PORT").unwrap().parse().unwrap();
        assert!(port==25495 || port==25497);
        let mut admin=sqlx::MySqlConnection::connect_with(&sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1").port(port).username("root").ssl_mode(sqlx::mysql::MySqlSslMode::Disabled)).await.unwrap();
        let mut random=[0u8;6];getrandom::fill(&mut random).unwrap();
        let suffix:String=random.iter().map(|x|format!("{x:02x}")).collect();
        let database=format!("compare_{suffix}");
        sqlx::query(&format!("CREATE DATABASE `{database}`")).execute(&mut admin).await.unwrap();
        let mut cfg:ConnConfig=serde_json::from_value(serde_json::json!({"id":format!("compare-{suffix}"),"name":"compare",
            "kind":"mysql","host":"127.0.0.1","port":port,"database":database,"user":"root","ssl_mode":"disable"})).unwrap();
        cfg.password=Some(String::new());
        let mut db=Session::open(cfg).await.unwrap();
        for result in db.run_script("CREATE TABLE sample(id INT PRIMARY KEY,status VARCHAR(30)) ENGINE=InnoDB; INSERT INTO sample VALUES(1,'open'),(2,'open')",&[]).await {result.unwrap();}
        let mut approve=|_:crate::write_review::Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> {Box::pin(async {true})};
        let result=db.run_compared_write("UPDATE sample SET status='closed' WHERE status='open'",&[],Default::default(),&mut approve).await.unwrap();
        assert_eq!(result.before.rows.len(),2);assert_eq!(result.after.rows.len(),2);
        assert!(result.comparison.before.iter().all(|row|row.counterpart.is_some() && row.changed==vec![false,true]));
        assert!(db.in_transaction());db.rollback().await.unwrap();
        let deleted=db.run_compared_write("DELETE FROM sample WHERE id=1",&[],Default::default(),&mut approve).await.unwrap();
        assert_eq!(deleted.before.rows.len(),1);assert!(deleted.after.rows.is_empty());
        assert!(db.in_transaction());db.rollback().await.unwrap();
        let rows=db.run_script("SELECT count(*) FROM sample WHERE status='open'",&[]).await.remove(0).unwrap();
        assert_eq!(rows.rows,vec![vec![crate::Value::Int(2)]]);
        let trigger=format!("CREATE TRIGGER `{database}`.`reject_compare_trigger` BEFORE UPDATE ON `{database}`.`sample` FOR EACH ROW SET NEW.status='unsafe'");
        admin.execute(trigger.as_str()).await.unwrap();
        assert!(db.run_compared_write("UPDATE sample SET status='closed' WHERE id=1",&[],Default::default(),&mut approve).await.is_err());
        assert!(!db.in_transaction());
        let rows=db.run_script("SELECT status FROM sample WHERE id=1",&[]).await.remove(0).unwrap();
        assert_eq!(rows.rows,vec![vec![crate::Value::Text("open".into())]]);
        let drop_trigger=format!("DROP TRIGGER `{database}`.`reject_compare_trigger`");admin.execute(drop_trigger.as_str()).await.unwrap();
        for result in db.run_script("CREATE TABLE nontransactional(id INT PRIMARY KEY,status VARCHAR(30)) ENGINE=MyISAM; INSERT INTO nontransactional VALUES(1,'open')",&[]).await {result.unwrap();}
        assert!(db.run_compared_write("UPDATE nontransactional SET status='closed' WHERE id=1",&[],Default::default(),&mut approve).await.is_err());
        let rows=db.run_script("SELECT status FROM nontransactional WHERE id=1",&[]).await.remove(0).unwrap();
        assert_eq!(rows.rows,vec![vec![crate::Value::Text("open".into())]]);
        drop(db);
        sqlx::query(&format!("DROP DATABASE `{database}`")).execute(&mut admin).await.unwrap();
    }

    #[test]
    fn oracle_comparison_rejects_sequence_advancement() {
        let mut s = session(false);
        s.config.kind = DbKind::Odbc;
        s.config.odbc_conn_str = "Driver={VeqSQL Oracle Direct};DBQ={//localhost:1521/TEST};SAFESQL_MODE={oracle-direct};".into();
        assert!(crate::drivers::uses_oracle_sql(&s.config));
        for sql in ["SELECT sales_seq.NEXTVAL FROM dual", "SELECT sales_seq . /* comment */ NEXTVAL FROM dual", "SELECT sales_seq.\"NEXTVAL\" FROM dual"] {
            assert!(s.comparison_select(sql).is_err(), "{sql}");
        }
        assert!(s.comparison_select("SELECT sales_seq.CURRVAL FROM dual").is_ok());
        assert!(s.comparison_select("SELECT 'NEXTVAL' FROM dual").is_ok());
    }

    #[tokio::test]
    async fn postgres_ambiguous_strings_are_rejected_before_execution() {
        for read_only in [false, true] {
            let called = Arc::new(AtomicBool::new(false));
            let mut s = session(false);
            s.config.kind = DbKind::Postgres;
            s.config.read_only = read_only;
            s.driver = Box::new(StateFailureDriver {
                execute_fails: false,
                read_only_rejected: false,
                state_unavailable: false,
                stop_after_execute: Some(called.clone()),
                driver_cancel: None,
            });
            let result = s.run_script("SELECT '\\'; SELECT 2", &[]).await;
            assert!(
                matches!(&result[..], [Err(Error::Sql(message))] if message.contains("文字列"))
            );
            assert!(!called.load(Ordering::Acquire));
        }
    }

    #[test]
    fn postgres_explicit_escape_strings_are_unambiguous() {
        let s = "SELECT E'can\\'t;:ignored' AS value; SELECT 9";
        assert_eq!(
            sqlutil::mask_postgres(s),
            sqlutil::mask_postgres_standard_strings(s)
        );
        assert_eq!(sqlutil::split_postgres_statements(s).len(), 2);
        let mut session = session(false);
        session.config.kind = DbKind::Postgres;
        assert!(session.comparison_select("SELECT E'can\\'t'").is_ok());
        assert!(session.comparison_select("SELECT e'can\\'t'").is_ok());
        assert!(session
            .comparison_select("SELECT E'can\\'t', nextval('s')")
            .is_err());
    }

    #[tokio::test]
    async fn mssql_read_only_session_rejects_semicolonless_update() {
        let mut session = session(false);
        session.config.read_only = true;
        let result = session
            .run_script("SELECT 1 DELETE FROM t", &[])
            .await
            .remove(0);
        assert!(matches!(result, Err(Error::Sql(message)) if message.contains("読み取り専用")));
        assert!(!session.in_transaction());
    }

    #[tokio::test]
    async fn successful_sql_survives_transaction_state_failure() {
        let mut session = session(false);
        let result = session
            .run_script("UPDATE t SET x=1", &[])
            .await
            .remove(0)
            .unwrap();
        assert_eq!(result.affected, 2);
        assert!(result
            .warnings
            .iter()
            .any(|w| w.contains("SQLは実行されました")));
        assert!(session.in_transaction());
    }

    #[tokio::test]
    async fn failed_sql_keeps_original_error_if_state_also_fails() {
        let mut session = session(true);
        let error = session
            .run_script("UPDATE t SET x=1", &[])
            .await
            .remove(0)
            .unwrap_err();
        assert!(error.to_string().contains("実行失敗"));
        assert!(session.in_transaction());
    }

    #[tokio::test]
    async fn transaction_state_failure_stops_remaining_statements() {
        let mut session = session(false);
        let results = session
            .run_script("UPDATE t SET x=1; DELETE FROM t", &[])
            .await;
        assert_eq!(results.len(), 1);
        let result = results.into_iter().next().unwrap().unwrap();
        assert_eq!(result.affected, 2);
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.contains("後続のSQLは実行を中止")));
        assert!(session.in_transaction());
    }

    #[tokio::test]
    async fn odbc_failure_keeps_transaction_state_unknown_until_rollback() {
        let mut session = session(true);
        session.config.kind = DbKind::Odbc;
        session.driver = Box::new(StateFailureDriver {
            execute_fails: true,
            read_only_rejected: false,
            state_unavailable: true,
            stop_after_execute: None,
            driver_cancel: None,
        });
        let results = session
            .run_script("UPDATE t SET x=1; DELETE FROM t", &[])
            .await;
        assert_eq!(results.len(), 1);
        assert!(results[0].is_err());
        assert!(session.transaction_state_uncertain());
        assert!(session.in_transaction());
        session.driver = Box::new(StateFailureDriver {
            execute_fails: false,
            read_only_rejected: false,
            state_unavailable: true,
            stop_after_execute: None,
            driver_cancel: None,
        });
        let result = session.run_script("SELECT 1; SELECT 2", &[]).await;
        assert_eq!(result.len(), 1);
        assert!(!result[0].as_ref().unwrap().warnings.is_empty());
        assert!(session.transaction_state_uncertain());
        session.rollback().await.unwrap();
        assert!(!session.transaction_state_uncertain());
        assert!(!session.in_transaction());
    }

    #[tokio::test]
    async fn cancellation_racing_success_discards_result_and_stops_script() {
        let mut session = session(false);
        session.config.kind = DbKind::Odbc;
        let flag = Arc::new(AtomicBool::new(false));
        session.driver = Box::new(StateFailureDriver {
            execute_fails: false,
            read_only_rejected: false,
            state_unavailable: true,
            stop_after_execute: None,
            driver_cancel: Some(flag),
        });
        let results = session.run_script("SELECT 1; UPDATE t SET x=1", &[]).await;
        assert_eq!(results.len(), 1);
        assert!(matches!(results[0], Err(Error::CancellationOutcomeUnknown)));
        assert!(session.transaction_state_uncertain());
        assert!(session.in_transaction());
    }

    #[tokio::test]
    async fn script_stop_during_first_statement_prevents_later_statement() {
        let mut session = session(false);
        session.config.kind = DbKind::Odbc;
        let flag = session.script_stop_flag();
        session.driver = Box::new(StateFailureDriver {
            execute_fails: false,
            read_only_rejected: false,
            state_unavailable: true,
            stop_after_execute: Some(flag.clone()),
            driver_cancel: None,
        });
        let results = session.run_script("SELECT 1; UPDATE t SET x=1", &[]).await;
        assert_eq!(results.len(), 2);
        assert!(results[0].is_ok());
        assert!(matches!(results[1], Err(Error::Cancelled)));
        flag.store(false, Ordering::Release);
        let results = session.run_script("SELECT 1", &[]).await;
        assert!(results[0].is_ok());
    }

    #[tokio::test]
    async fn progress_counts_only_statements_actually_started() {
        let mut session = session(false);
        session.config.kind = DbKind::Odbc;
        session.driver = Box::new(StateFailureDriver {
            execute_fails: false,
            read_only_rejected: false,
            state_unavailable: true,
            stop_after_execute: None,
            driver_cancel: None,
        });
        let progress = Arc::new(AtomicUsize::new(0));
        let results = session
            .run_script_with_progress("SELECT 1; SELECT 2", &[], Some(progress.clone()))
            .await;
        assert_eq!(results.len(), 2);
        assert_eq!(progress.load(Ordering::Acquire), 2);
        let stop = session.script_stop_flag();
        stop.store(true, Ordering::Release);
        progress.store(0, Ordering::Release);
        let results = session
            .run_script_with_progress("SELECT 1; SELECT 2", &[], Some(progress.clone()))
            .await;
        assert!(matches!(results[0], Err(Error::Cancelled)));
        assert_eq!(progress.load(Ordering::Acquire), 0);
    }

    #[test]
    fn progress_kind_only_exposes_known_sql_keywords() {
        let mut session = session(false);
        session.config.kind = DbKind::Odbc;
        for (sql, expected) in [
            ("-- UPDATE secret\nSELECT 'secret'", "SELECT"),
            ("/* SELECT */ UPDATE users SET password='secret'", "UPDATE"),
            ("WITH x AS (SELECT 1) SELECT * FROM x", "SQL"),
            ("SELECT_secret", "SQL"),
            ("'SELECT'", "SQL"),
        ] {
            assert_eq!(session.progress_statement_kind(sql), expected);
        }
    }

    #[tokio::test]
    async fn script_stop_before_execution_skips_every_statement() {
        let mut session = session(false);
        session.config.kind = DbKind::Odbc;
        session.script_stop_flag().store(true, Ordering::Release);
        let results = session
            .run_script("UPDATE t SET x=1; DELETE FROM t", &[])
            .await;
        assert_eq!(results.len(), 1);
        assert!(matches!(results[0], Err(Error::Cancelled)));
        assert!(!session.transaction_state_uncertain());
    }
}
