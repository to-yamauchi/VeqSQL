#[cfg(feature = "mssql")]
mod mssql;
#[cfg(feature = "mysql")]
mod mysql;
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
    /// 明示的な緊急終了用。終了後のDB結果・未コミット状態は不明。
    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    fn experimental_terminator(&self) -> Option<crate::experimental_odbc_worker::WorkerTerminator> {
        None
    }
    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    async fn experimental_shutdown(&mut self) -> Result<()> {
        Err(crate::Error::Unsupported(
            "試作ワーカーではありません".into(),
        ))
    }
    /// Caller must confirm that uncommitted changes may be lost.
    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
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

    /// 補完用のテーブル/列一覧。
    async fn schema(&mut self) -> Result<Schema>;

    /// 接続の生存確認。
    async fn ping(&mut self) -> Result<()>;
}

pub(crate) fn uses_access_sql(cfg: &ConnConfig) -> bool {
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
