use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("接続エラー: {0}")]
    Connect(String),
    #[error("SQLエラー: {0}")]
    Sql(String),
    #[error("SQLエラー: {0}")]
    MysqlReadOnlyRejected(String),
    #[error("SQLの実行が停止されました")]
    Cancelled,
    #[error("処理の結果を確認できません。DB側の状態と接続状態を確認してください")]
    OutcomeUnknown,
    #[error("処理の結果を確認できません（SQLSTATE: {0}）。DB側の状態と接続状態を確認してください")]
    OdbcOutcomeUnknown(String),
    #[error("処理の結果を確認できません（Oracleエラー: {0}）。DB側の状態と接続状態を確認してください")]
    OracleOutcomeUnknown(String),
    #[error("停止要求後のSQLの結果を確認できません。更新結果と接続状態を確認してください")]
    CancellationOutcomeUnknown,
    #[error("DBへの停止要求が失敗しました。SQLの結果と接続状態は不明です。DB側を確認してください")]
    CancellationFailedOutcomeUnknown,
    #[error("この種類のDBは未対応、またはビルドで無効です: {0}")]
    Unsupported(String),
    #[error("自動比較できません: {0}")]
    ComparisonUnavailable(String),
    #[error("トランザクションエラー: {0}")]
    Transaction(String),
    #[error("出力エラー: {0}")]
    Export(String),
    #[error("資格情報エラー: {0}")]
    Credential(String),
    #[error("設定エラー: {0}")]
    Config(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(feature = "postgres")]
pub(crate) const PG_TX_ABORTED: &str = "エラーによりトランザクションは取り消されました";

// Tauri のコマンドからそのまま返せるように、文字列としてシリアライズする。
impl Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

// TODO(GPT): sqlx導入後に `impl From<sqlx::Error> for Error`（Error::Sql）を追加する。

#[cfg(any(feature = "sqlite", feature = "mysql", feature = "postgres"))]
impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        #[cfg(feature = "mysql")]
        if let sqlx::Error::Database(db) = &e {
            if let Some(mysql) = db.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>() {
                // 1290 is shared by several unrelated server restrictions.
                if mysql.number() == 1290
                    && mysql.message().starts_with("ABC: いまは読み取り専用の接続です。")
                {
                    return Self::MysqlReadOnlyRejected(format!("SQLの実行に失敗しました: {e}"));
                }
            }
        }
        #[cfg(feature = "sqlite")]
        if let sqlx::Error::Database(db) = &e {
            if db.try_downcast_ref::<sqlx::sqlite::SqliteError>().is_some()
                && db.code().as_deref() == Some("9")
            {
                return Self::Cancelled;
            }
        }
        #[cfg(feature = "postgres")]
        if let sqlx::Error::Database(db) = &e {
            // PostgreSQL SQLSTATE 57014 confirms query cancellation. Other
            // errors, including connection loss, remain errors or unknown.
            if db.try_downcast_ref::<sqlx::postgres::PgDatabaseError>().is_some()
                && db.code().as_deref() == Some("57014")
            {
                return Self::Cancelled;
            }
        }
        Self::Sql(format!("SQLの実行に失敗しました: {e}"))
    }
}
