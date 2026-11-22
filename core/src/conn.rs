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

static NEXT_SESSION_INSTANCE: AtomicU64 = AtomicU64::new(1);
fn next_session_instance() -> Result<u64> {
    NEXT_SESSION_INSTANCE
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| Error::Config("接続の識別子を作成できません".into()))
}

pub struct Session {
    instance_id: u64,
    pub config: ConnConfig,
    driver: Box<dyn Driver>,
    in_tx: bool,
    tx_state_uncertain: bool,
    script_stop: Arc<AtomicBool>,
    /// true の間、COMMIT/ROLLBACKされるまで自動コミットしない。
    pub max_rows: usize,
    /// 一回のスクリプトで保持する結果の概算容量上限。
    pub max_script_result_bytes: usize,
}

impl Session {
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
    /// 緊急終了がSQL完了と競合した場合も結果・Tx状態を確定しない。
    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    pub fn mark_experimental_termination_uncertain(&mut self) {
        self.in_tx = true;
        self.tx_state_uncertain = true;
    }
    /// 試作用ワーカーの緊急終了ハンドル。操作前に未コミットの破棄を確認すること。
    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    pub fn experimental_terminator(
        &self,
    ) -> Option<crate::experimental_odbc_worker::WorkerTerminator> {
        self.driver.experimental_terminator()
    }
    /// 未コミットや状態不明のない試作ODBCワーカーを明示的に終了する。
    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    pub async fn experimental_shutdown(&mut self) -> Result<()> {
        if self.in_tx || self.tx_state_uncertain {
            return Err(Error::Transaction(
                "未コミットまたは状態不明の接続はクリーンに終了できません".into(),
            ));
        }
        self.driver.experimental_shutdown().await
    }
    /// 呼び出し元は未コミット変更の破棄と結果不明を事前に確認する。
    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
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
        Ok(Self {
            instance_id: next_session_instance()?,
            config,
            driver: Box::new(driver),
            in_tx: false,
            tx_state_uncertain: false,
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
        let prefix = match self.config.kind {
            crate::DbKind::Sqlite => "EXPLAIN QUERY PLAN",
            crate::DbKind::Postgres | crate::DbKind::Mysql => "EXPLAIN",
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
            || !sqlutil::is_read_only_safe_masked(&masked)
        {
            return Err(Error::Sql(
                "分析できるのは読み取り専用のSELECT 1文です".into(),
            ));
        }
        Ok(format!("{prefix}\n{statement}"))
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
        let mut out = Vec::new();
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
            let r = self.run_one(&stmt, params).await;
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

    async fn run_one(&mut self, stmt: &str, params: &[Param]) -> Result<QueryResult> {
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
        let t = Instant::now();
        let result = self.driver.execute(&sql, &args, self.max_rows).await;
        // ドライバーが停止要求を受けた際に成功応答を返しても、その内容が完全とは限らない。
        // 文の切れ目だけで停止するドライバーのフラグはここでは対象にしない。
        let cancel_raced_with_success = result.is_ok()
            && self
                .cancellation_flag()
                .is_some_and(|flag| flag.load(Ordering::Acquire));
        let state = self.synchronize_transaction_state().await;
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
        if let Err(error) = self.driver.begin().await {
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
        if !self.in_tx {
            return Err(Error::Transaction(
                "トランザクションが開始されていません".into(),
            ));
        }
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

    pub async fn rollback(&mut self) -> Result<()> {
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
        Ok(())
    }

    pub async fn list_children(&mut self, path: &[String]) -> Result<Vec<Node>> {
        self.driver.list_children(path).await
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
            if self.execute_fails {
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
            Ok(())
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
                ssl_root_cert: None,
                password: None,
            },
            driver: Box::new(StateFailureDriver {
                execute_fails,
                state_unavailable: false,
                stop_after_execute: None,
                driver_cancel: None,
            }),
            in_tx: false,
            tx_state_uncertain: false,
            script_stop: Arc::new(AtomicBool::new(false)),
            max_rows: 10,
            max_script_result_bytes: MAX_SCRIPT_RESULT_BYTES,
        }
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

    #[tokio::test]
    async fn postgres_ambiguous_strings_are_rejected_before_execution() {
        for read_only in [false, true] {
            let called = Arc::new(AtomicBool::new(false));
            let mut s = session(false);
            s.config.kind = DbKind::Postgres;
            s.config.read_only = read_only;
            s.driver = Box::new(StateFailureDriver {
                execute_fails: false,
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
