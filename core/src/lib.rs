//! VeqSQLの共通Rustコア。
//!
//! DB接続・トランザクション・停止、SQL補完・整形、比較・複数DB結合、
//! ファイル操作・Excel出力・設定保存を提供する。詳細はHANDOFF.mdを参照。
#![forbid(unsafe_code)]

#[cfg(feature = "pro-macros")]
pub mod business_calendar;
pub mod comparison;
pub mod complete;
pub mod config;
pub mod conn;
#[cfg(feature = "direct-worker")]
pub mod direct_db;
pub mod drivers;
pub mod error;
pub mod excel;
#[cfg(all(windows, feature = "odbc-worker-experimental"))]
pub mod experimental_odbc_driver;
#[cfg(feature = "odbc-worker-experimental")]
pub mod experimental_odbc_session;
#[cfg(feature = "odbc-worker-experimental")]
pub mod experimental_odbc_worker;
#[cfg(feature = "sqlite")]
pub mod federated;
#[cfg(feature = "sqlite")]
pub mod federated_dml;
#[cfg(feature = "sqlite")]
pub mod federated_names;
pub mod fileio;
pub mod format;
pub mod support_identity;
#[cfg(feature = "pro-macros")]
pub mod macro_approval;
#[cfg(feature = "pro-macros")]
pub mod macro_calendar;
#[cfg(feature = "pro-macros")]
pub mod macro_clock;
#[cfg(feature = "pro-macros")]
pub mod macro_comparison;
#[cfg(feature = "pro-macros")]
pub(crate) mod macro_command;
#[cfg(feature = "pro-macros")]
pub mod macro_debug;
#[cfg(feature = "pro-macros")]
pub mod macro_execution;
#[cfg(feature = "pro-macros")]
pub mod macro_export;
#[cfg(feature = "pro-macros")]
pub mod macro_external_log;
#[cfg(feature = "pro-macros")]
pub mod macro_history;
#[cfg(feature = "pro-macros")]
pub mod macro_import;
#[cfg(feature = "pro-macros")]
pub mod macro_key;
#[cfg(feature = "pro-macros")]
pub mod macro_language;
#[cfg(feature = "pro-macros")]
pub(crate) mod macro_v2_expr;
#[cfg(feature = "pro-macros")]
pub(crate) mod macro_v2_language;
#[cfg(feature = "pro-macros")]
pub(crate) mod macro_v2_runtime;
#[cfg(feature = "pro-macros")]
pub mod macro_links;
#[cfg(feature = "pro-macros")]
pub mod macro_queries;
#[cfg(feature = "pro-macros")]
pub mod macro_registry;
#[cfg(feature = "pro-macros")]
pub mod macro_run_lock;
#[cfg(feature = "pro-macros")]
pub mod macro_runner;
#[cfg(feature = "pro-macros")]
pub mod macro_schedule;
#[cfg(feature = "sqlite")]
pub mod profile_backup;
pub mod result_apply;
#[cfg(feature = "sqlite")]
pub mod result_keys;
#[cfg(feature = "sqlite")]
pub mod saved_results;
pub mod sqlutil;
pub mod types;
#[cfg(feature = "sqlite")]
pub mod workspace;
#[cfg(feature = "sqlite")]
pub mod write_review;

pub use config::{ConnConfig, DbKind};
pub use conn::Session;
pub use error::{Error, Result};
pub use types::{BindValue, Node, NodeKind, Param, ParamType, QueryResult, Schema, Value};

/// Direct connection profiles retain the historical ODBC-shaped settings for compatibility.
/// They do not load an ODBC driver. Ambiguous profiles are rejected by the direct factory.
pub fn direct_db_kind(cfg: &config::ConnConfig) -> Option<bool> {
    if cfg.kind != config::DbKind::Odbc {
        return None;
    }
    config::odbc_attributes(&cfg.odbc_conn_str)
        .into_iter()
        .find_map(|(k, v)| {
            if !k.eq_ignore_ascii_case("driver") {
                return None;
            }
            match v
                .trim()
                .trim_start_matches('{')
                .trim_end_matches('}')
                .to_ascii_lowercase()
                .as_str()
            {
                "veqsql access direct" => Some(true),
                "veqsql oracle direct" => Some(false),
                _ => None,
            }
        })
}
