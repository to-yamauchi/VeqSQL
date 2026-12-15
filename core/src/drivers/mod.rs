#[cfg(feature = "mssql")]
mod mssql;
#[cfg(feature = "mysql")]
mod mysql;
#[cfg(feature = "mysql")]
pub use mysql::MysqlCancellation;
#[cfg(all(feature = "odbc", windows))]
mod odbc;
#[cfg(feature = "postgres")]
mod postgres;
#[cfg(feature = "postgres")]
pub use postgres::PgCancellation;
#[cfg(feature = "sqlite")]
mod sqlite;
#[cfg(all(windows, feature = "odbc-worker-experimental"))]
pub(crate) use odbc::access_metadata::{AccessIndex, AccessMetadata, AccessPrimaryKey};
#[cfg(feature = "sqlite")]
pub(crate) use sqlite::SqliteDriver;
// DBドライバーの共通インターフェース。
//
// 各DBごとに `Driver` を実装する。`connect` で `Box<dyn Driver>` を返す。
// 実装は GPT 担当（HANDOFF.md §3）。ここはスタブのみ。

use crate::config::{ConnConfig, DbKind};
use crate::error::Result;
use crate::sqlutil::Placeholder;
use crate::types::{BindValue, Node, QueryResult, Schema};
use async_trait::async_trait;

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
pub(crate) fn experimental_odbc_connection_string(cfg: &ConnConfig) -> Result<String> {
    odbc::connection_string(cfg)
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
pub fn experimental_is_oracle(cfg: &ConnConfig) -> bool {
    cfg.kind == DbKind::Odbc && odbc::is_oracle_config(cfg)
}

/// 1本の物理接続を表す。トランザクションはこの接続上で `begin/commit/rollback` する。
/// 同じ接続で複数文を実行するため、`&mut self` を取る。
#[async_trait]
pub trait Driver: Send {
    fn tls_state(&self) -> crate::config::TlsState {
        crate::config::TlsState::Unknown
    }
    async fn write_column_types(&mut self, _parts: &[String]) -> Result<Vec<(String, String)>> {
        Err(crate::Error::Unsupported(
            "列型情報の取得に対応していません".into(),
        ))
    }
    async fn write_primary_keys(&mut self, _parts: &[String]) -> Result<Vec<String>> {
        Err(crate::Error::Unsupported(
            "主キー情報の取得に対応していません".into(),
        ))
    }
    #[cfg(feature = "postgres")]
    fn postgres_cancellation(&self) -> Option<PgCancellation> {
        None
    }
    #[cfg(feature = "postgres")]
    fn mark_postgres_cancellation_uncertain(&mut self) {}
    #[cfg(feature = "mysql")]
    fn mysql_cancellation(&self) -> Option<MysqlCancellation> { None }
    #[cfg(feature = "mysql")]
    fn mark_mysql_cancellation_uncertain(&mut self) {}
    /// 明示的な緊急終了用。終了後のDB結果・未コミット状態は不明。
    #[cfg(feature = "odbc-worker-experimental")]
    fn experimental_terminator(&self) -> Option<crate::experimental_odbc_worker::WorkerTerminator> {
        None
    }
    #[cfg(feature = "odbc-worker-experimental")]
    async fn experimental_shutdown(&mut self) -> Result<()> {
        Err(crate::Error::Unsupported(
            "試作ワーカーではありません".into(),
        ))
    }
    /// Caller must confirm that uncommitted changes may be lost.
    #[cfg(feature = "odbc-worker-experimental")]
    async fn experimental_discard(&mut self) -> Result<()> {
        Err(crate::Error::Unsupported(
            "試作ワーカーではありません".into(),
        ))
    }
    /// 結合用に元の接続から完全な表を取り込む。未対応DBは明示的に拒否する。
    #[cfg(feature = "sqlite")]
    async fn stage_table(
        &mut self,
        _source: &str,
        _table: &str,
        _staging: &mut crate::federated::Staging,
        _cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<()> {
        Err(crate::Error::Unsupported(
            "このDBの複数DB結合用取込には対応していません".into(),
        ))
    }
    /// 接続の実行とは別経路で停止要求を伝えられる場合のフラグ。
    fn cancellation_flag(&self) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
        None
    }
    fn cancellation_outcome_uncertain(&self) -> bool { false }
    /// Whether an in-flight execute future can be interrupted after it is dropped.
    fn supports_inflight_interrupt(&self) -> bool { false }
    /// Any attempted interruption makes the physical connection unusable.
    async fn interrupt_inflight(&mut self) -> Result<()> {
        Err(crate::Error::OutcomeUnknown)
    }
    /// 1文を実行する。SELECT系は行を `max_rows` まで保持（超過は truncated=true）。
    /// 更新系は affected に影響行数を入れる。
    ///
    /// `sql` 内の `:name` は Session が `placeholder_style()` の書式へ書き換え済み。
    /// `args` はプレースホルダに順番どおりバインドする値（**文字列連結で埋め込まないこと**）。
    async fn execute(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult>;

    /// Runs an internally generated review query, which may request row locks.
    async fn execute_review_read(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        self.execute(sql, args, max_rows).await
    }

    async fn execute_reviewed_mutation(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        self.execute(sql, args, max_rows).await
    }

    /// SQL Server用の推定計画。通常SQLを実行せず、設定復元まで責任を持つ。
    async fn estimated_plan(
        &mut self,
        _sql: &str,
        _args: &[BindValue],
        _max_rows: usize,
    ) -> Result<QueryResult> {
        Err(crate::Error::Unsupported(
            "この接続の推定計画取得には対応していません".into(),
        ))
    }

    /// このDBが使うプレースホルダの書式。
    fn placeholder_style(&self) -> Placeholder;

    async fn begin(&mut self) -> Result<()>;
    async fn commit(&mut self) -> Result<()>;
    async fn rollback(&mut self) -> Result<()>;

    /// DBが実際のトランザクション状態を取得できない場合はNoneを返す。
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        Ok(None)
    }

    /// オブジェクトツリーの子ノード。`path` は祖先ノードの key の並び（空なら最上位 = DB一覧）。
    /// 階層はDBごとに異なる（docs/specs/06-catalog-tree.md）。
    async fn list_children(&mut self, path: &[String]) -> Result<Vec<Node>>;

    async fn access_index_keys(
        &mut self,
        _table: &str,
    ) -> Result<Option<Vec<(String, String, u32)>>> {
        Ok(None)
    }

    /// 補完用のテーブル/列一覧。
    async fn schema(&mut self) -> Result<Schema>;

    /// 接続の生存確認。
    async fn ping(&mut self) -> Result<()>;
}

pub(crate) fn uses_access_sql(cfg: &ConnConfig) -> bool {
    if crate::direct_db_kind(cfg) == Some(true) {
        return true;
    }
    #[cfg(all(feature = "odbc", windows))]
    {
        cfg.kind == DbKind::Odbc && odbc::is_access_config(cfg)
    }
    #[cfg(not(all(feature = "odbc", windows)))]
    {
        let _ = cfg;
        false
    }
}

pub(crate) fn uses_oracle_sql(cfg: &ConnConfig) -> bool {
    if crate::direct_db_kind(cfg) == Some(false) {
        return true;
    }
    #[cfg(all(feature = "odbc", windows))]
    {
        cfg.kind == DbKind::Odbc && odbc::is_oracle_config(cfg)
    }
    #[cfg(not(all(feature = "odbc", windows)))]
    {
        let _ = cfg;
        false
    }
}

/// SQL quoting flavor; the physical driver remains ODBC for Oracle.
pub(crate) fn identifier_kind(cfg: &ConnConfig) -> DbKind {
    if uses_oracle_sql(cfg) {
        DbKind::Postgres
    } else {
        cfg.kind
    }
}

/// 実験用アプリがAccess接続だけを試作ワーカーへ振り分けるための判定。
#[cfg(all(windows, feature = "odbc-worker-experimental"))]
pub fn experimental_is_access(cfg: &ConnConfig) -> bool {
    uses_access_sql(cfg)
}

/// リリース版では、曖昧なDSNや複数ドライバー指定をAccessと誤認しない。
#[cfg(all(windows, feature = "odbc-worker-experimental"))]
pub fn release_is_supported_access(cfg: &ConnConfig) -> bool {
    if cfg.kind != DbKind::Odbc {
        return false;
    }
    let attrs = crate::config::odbc_attributes(&cfg.odbc_conn_str);
    if attrs
        .iter()
        .any(|(key, _)| key.eq_ignore_ascii_case("dsn") || key.eq_ignore_ascii_case("filedsn"))
    {
        return false;
    }
    let drivers: Vec<_> = attrs
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case("driver"))
        .collect();
    drivers.len() == 1
        && drivers[0]
            .1
            .trim()
            .trim_start_matches('{')
            .trim_end_matches('}')
            .trim()
            .eq_ignore_ascii_case("Microsoft Access Driver (*.mdb, *.accdb)")
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
pub fn release_is_supported_oracle(cfg: &ConnConfig) -> bool {
    if !uses_oracle_sql(cfg) {
        return false;
    }
    let attrs = crate::config::odbc_attributes(&cfg.odbc_conn_str);
    let drivers = attrs
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("driver"))
        .count();
    let targets = attrs
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("dbq"))
        .collect::<Vec<_>>();
    drivers == 1
        && targets.len() == 1
        && !targets[0].1.trim().is_empty()
        && attrs.iter().all(|(k, _)| {
            [
                "driver",
                "dbq",
                "uid",
                "user id",
                "pwd",
                "password",
                "safesql_mode",
                "safesql_tns_file",
            ]
            .iter()
            .any(|allowed| k.eq_ignore_ascii_case(allowed))
        })
}

/// List installed 64-bit Oracle ODBC drivers without reading connection credentials.
#[cfg(all(feature = "odbc", windows))]
pub fn oracle_odbc_drivers() -> Result<Vec<String>> {
    let env = odbc_api::environment()
        .map_err(|_| crate::Error::Connect("ODBC環境を初期化できません".into()))?;
    let drivers = env
        .drivers()
        .map_err(|_| crate::Error::Connect("ODBCドライバー一覧を取得できません".into()))?;
    Ok(drivers
        .into_iter()
        .map(|d| d.description)
        .filter(|name| name.to_ascii_lowercase().starts_with("oracle"))
        .collect())
}

/// 設定に応じたドライバーを作る。
///
/// TODO(GPT): 各 `DbKind` を実装し、下の Unsupported を置き換える。
///   Sqlite   -> sqlx::SqliteConnection
///   Postgres -> sqlx::PgConnection
///   Mysql    -> sqlx::MySqlConnection（MariaDB含む）
///   Mssql    -> tiberius
///   Odbc     -> odbc-api（Access/Oracle。Windows向け）
pub async fn connect(cfg: &ConnConfig) -> Result<Box<dyn Driver>> {
    if cfg.default_schema_name()?.is_some() && cfg.kind != DbKind::Postgres && !uses_oracle_sql(cfg) {
        return Err(crate::Error::Config("Default schema is not supported for this connection".into()));
    }
    #[cfg(feature = "direct-worker")]
    if crate::direct_db_kind(cfg).is_some() {
        return Ok(Box::new(
            crate::direct_db::DirectDriver::connect(cfg, &crate::direct_db::bundled_root()?)
                .await?,
        ));
    }
    match cfg.kind {
        #[cfg(feature = "sqlite")]
        DbKind::Sqlite => Ok(Box::new(sqlite::SqliteDriver::connect(cfg).await?)),
        #[cfg(not(feature = "sqlite"))]
        DbKind::Sqlite => Err(crate::error::Error::Unsupported("SQLiteは無効です".into())),
        #[cfg(feature = "mysql")]
        DbKind::Mysql => Ok(Box::new(mysql::MysqlDriver::connect(cfg).await?)),
        #[cfg(not(feature = "mysql"))]
        DbKind::Mysql => Err(crate::error::Error::Unsupported("MySQLは無効です".into())),
        #[cfg(feature = "postgres")]
        DbKind::Postgres => Ok(Box::new(postgres::PostgresDriver::connect(cfg).await?)),
        #[cfg(not(feature = "postgres"))]
        DbKind::Postgres => Err(crate::error::Error::Unsupported(
            "PostgreSQLは無効です".into(),
        )),
        #[cfg(feature = "mssql")]
        DbKind::Mssql => Ok(Box::new(mssql::MssqlDriver::connect(cfg).await?)),
        #[cfg(not(feature = "mssql"))]
        DbKind::Mssql => Err(crate::error::Error::Unsupported(
            "SQL Serverは無効です".into(),
        )),
        #[cfg(all(feature = "odbc", windows))]
        DbKind::Odbc => Ok(Box::new(odbc::OdbcDriver::connect(cfg).await?)),
        #[cfg(not(all(feature = "odbc", windows)))]
        DbKind::Odbc => Err(crate::error::Error::Unsupported(
            "ODBCはWindows版でのみ利用できます".into(),
        )),
    }
}

/// Owns a separate Oracle connection used only for PLAN_TABLE and never the business transaction.
#[cfg(feature = "odbc-worker-experimental")]
pub(crate) async fn oracle_isolated_plan(
    driver: &mut dyn Driver,
    sql: &str,
    args: &[BindValue],
    max_rows: usize,
) -> Result<QueryResult> {
    driver.begin().await?;
    let id = format!("VQPLAN_{:016X}", crate::conn::next_session_instance()?);
    let created = driver
        .execute(
            &format!("EXPLAIN PLAN SET STATEMENT_ID = '{id}' FOR {sql}"),
            args,
            1,
        )
        .await;
    let result=match created {Ok(_)=>driver.execute(&format!("SELECT PLAN_TABLE_OUTPUT FROM TABLE(DBMS_XPLAN.DISPLAY('PLAN_TABLE','{id}','TYPICAL +PREDICATE'))"),&[],max_rows).await,Err(error)=>Err(error)};
    let rollback = driver.rollback().await;
    let closed = if rollback.is_ok() {
        driver.experimental_shutdown().await
    } else {
        driver.experimental_discard().await
    };
    if closed.is_err() {
        return Err(crate::Error::Sql("Oracleの計画用接続の終了を確認できません。業務用接続のトランザクションは変更していません。".into()));
    }
    result.map_err(|error|if matches!(error,crate::Error::Cancelled|crate::Error::CancellationOutcomeUnknown){crate::Error::Cancelled}else{crate::Error::Sql("Oracleの推定計画を取得できません。SQL・PLAN_TABLEの権限とDBMS_XPLANの利用権限を確認してください。計画用接続は終了しました。".into())})
}

/// Only the fixed, generated PLAN_TABLE statement uses a non-row result protocol.
#[cfg(feature = "odbc-worker-experimental")]
pub(crate) fn is_internal_oracle_plan(sql: &str) -> bool {
    sql.strip_prefix("EXPLAIN PLAN SET STATEMENT_ID = 'VQPLAN_")
        .and_then(|s| s.split_once("' FOR "))
        .is_some_and(|(id, query)| {
            id.len() == 16
                && id.bytes().all(|c| c.is_ascii_hexdigit())
                && (query.starts_with("SELECT ")
                    || query.starts_with("WITH ")
                    || query.starts_with("select ")
                    || query.starts_with("with "))
        })
}
