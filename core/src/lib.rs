//! VeqSQLの共通Rustコア。
//!
//! DB接続・トランザクション・停止、SQL補完・整形、比較・複数DB結合、
//! ファイル操作・Excel出力・設定保存を提供する。詳細はHANDOFF.mdを参照。
#![forbid(unsafe_code)]

pub mod comparison;
pub mod complete;
pub mod config;
pub mod conn;
pub mod drivers;
pub mod error;
pub mod excel;
#[cfg(all(windows, feature = "odbc-worker-experimental"))]
pub mod experimental_odbc_driver;
#[cfg(all(windows, feature = "odbc-worker-experimental"))]
pub mod experimental_odbc_session;
#[cfg(all(windows, feature = "odbc-worker-experimental"))]
pub mod experimental_odbc_worker;
#[cfg(feature = "sqlite")]
pub mod federated;
#[cfg(feature = "sqlite")]
pub mod federated_dml;
#[cfg(feature = "sqlite")]
pub mod federated_names;
pub mod fileio;
pub mod format;
pub mod result_apply;
pub mod sqlutil;
pub mod types;
#[cfg(feature = "sqlite")]
pub mod workspace;

pub use config::{ConnConfig, DbKind};
pub use conn::Session;
pub use error::{Error, Result};
pub use types::{BindValue, Node, NodeKind, Param, ParamType, QueryResult, Schema, Value};
