//! Store complete result sets in the application's separate SQLite database.
use crate::{
    error::{Error, Result},
    types::{QueryResult, Value, DEFAULT_MAX_ROWS, MAX_RESULT_BYTES},
};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection, Row,
};
use std::{collections::HashSet, path::Path, time::Duration};

pub const METADATA_TABLE: &str = "__veqsql_saved_metadata";
pub const MACRO_TABLES: &str = "__veqsql_macro_tables";
pub const MACRO_RUNS: &str = "__veqsql_macro_runs";

pub fn is_internal_table(name: &str) -> bool {
    [METADATA_TABLE, MACRO_TABLES, MACRO_RUNS]
        .iter()
        .any(|n| name.eq_ignore_ascii_case(n))
}

#[derive(serde::Serialize)]
pub struct SavedResultInfo {
    pub sql: Option<String>,
    pub saved_at: String,
    pub elapsed_ms: Option<i64>,
}

async fn has_metadata(conn: &mut SqliteConnection) -> Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='table' AND name=?)",
    )
    .bind(METADATA_TABLE)
    .fetch_one(conn)
    .await
    .map_err(db_error)
}

async fn open(path: &Path, create: bool) -> Result<SqliteConnection> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(create)
        .busy_timeout(Duration::from_secs(2));
    SqliteConnection::connect_with(&options)
        .await
        .map_err(db_error)
}

fn db_error(error: sqlx::Error) -> Error {
    Error::Sql(format!("保存した結果のSQLite操作に失敗しました: {error}"))
}

pub async fn initialize(path: &Path) -> Result<()> {
    open(path, true).await?.close().await.map_err(db_error)
}

fn identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn table_identifier(name: &str) -> Result<String> {
    if name.is_empty()
        || name != name.trim()
        || name.chars().count() > 128
        || name.chars().any(char::is_control)
        || name.to_ascii_lowercase().starts_with("sqlite_")
        || is_internal_table(name)
    {
        return Err(Error::Sql("保存先のテーブル名が不正です".into()));
    }
    Ok(format!("main.{}", identifier(name)))
}

fn columns(result: &QueryResult) -> Result<Vec<String>> {
    if result.truncated
        || result.columns.is_empty()
        || result.columns.len() > 2_000
        || result.rows.len() > DEFAULT_MAX_ROWS
        || result.estimated_bytes() > MAX_RESULT_BYTES
    {
        return Err(Error::Sql("完全な結果セットのみ保存できます".into()));
    }
    let mut names = HashSet::new();
    let mut columns = Vec::with_capacity(result.columns.len());
    for name in &result.columns {
        if name.trim().is_empty() || name.contains('\0') || !names.insert(name.to_ascii_lowercase())
        {
            return Err(Error::Sql(
                "空または重複する列名には、SELECTのASで名前を付けてください".into(),
            ));
        }
        columns.push(identifier(name));
    }
    for row in &result.rows {
        if row.len() != columns.len()
            || row
                .iter()
                .any(|value| matches!(value, Value::Float(number) if !number.is_finite()))
        {
            return Err(Error::Sql(
                "取得できなかった値を含む結果は保存できません".into(),
            ));
        }
        if row.iter().any(|value| matches!(value, Value::Bytes(_))) {
            return Err(Error::Sql(
                "バイナリの内容を取得していないため、この結果は保存できません".into(),
            ));
        }
    }
    Ok(columns)
}

/// Create a new table and save every row in the same transaction.
pub async fn save(path: &Path, name: &str, result: &QueryResult) -> Result<()> {
    save_with_sql(path, name, result, None).await
}

pub async fn save_with_sql(
    path: &Path,
    name: &str,
    result: &QueryResult,
    statement: Option<&str>,
) -> Result<()> {
    save_with_indexes(path, name, result, statement, &[]).await
}

pub async fn save_with_indexes(
    path: &Path,
    name: &str,
    result: &QueryResult,
    statement: Option<&str>,
    indexes: &[usize],
) -> Result<()> {
    let table = table_identifier(name)?;
    let columns = columns(result)?;
    let mut selected = HashSet::new();
    if indexes
        .iter()
        .any(|index| *index >= columns.len() || !selected.insert(*index))
    {
        return Err(Error::Sql("インデックスの列指定が不正です".into()));
    }
    let mut conn = open(path, true).await?;
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE name = ? COLLATE NOCASE)",
    )
    .bind(name)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    if exists {
        return Err(Error::Sql(
            "同名のオブジェクトがあります。別の名前で保存してください".into(),
        ));
    }
    // STRICT ANY preserves the storage class, including exact decimal strings and leading zeroes.
    let definitions = columns
        .iter()
        .map(|c| format!("{c} ANY"))
        .collect::<Vec<_>>()
        .join(", ");
    sqlx::query(&format!("CREATE TABLE {table} ({definitions}) STRICT"))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;

    let placeholders = vec!["?"; columns.len()].join(", ");
    let insert = format!("INSERT INTO {table} VALUES ({placeholders})");
    for row in &result.rows {
        let mut query = sqlx::query(&insert);
        for value in row {
            query = match value {
                Value::Null => query.bind(None::<i64>),
                Value::Bool(value) => query.bind(i64::from(*value)),
                Value::Int(value) => query.bind(*value),
                Value::Float(value) => query.bind(*value),
                Value::Text(value) => query.bind(value.as_str()),
                Value::Bytes(_) => unreachable!("binary cells were rejected before opening SQLite"),
            };
        }
        query.execute(&mut *tx).await.map_err(db_error)?;
    }
    for &index in indexes {
        let encoded_name = name
            .as_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let index_name = identifier(&format!("__veqsql_idx_{encoded_name}_{index}"));
        sqlx::query(&format!(
            "CREATE INDEX {index_name} ON {} ({})",
            identifier(name),
            columns[index]
        ))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    sqlx::query("CREATE TABLE IF NOT EXISTS main.__veqsql_saved_metadata (name TEXT PRIMARY KEY COLLATE NOCASE, sql TEXT, saved_at TEXT NOT NULL, elapsed_ms INTEGER)")
        .execute(&mut *tx).await.map_err(db_error)?;
    sqlx::query("INSERT INTO main.__veqsql_saved_metadata VALUES (?, ?, ?, ?)")
        .bind(name)
        .bind(statement.filter(|text| !text.trim().is_empty()))
        .bind(chrono::Utc::now().to_rfc3339())
        .bind(statement.and(i64::try_from(result.elapsed_ms).ok()))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)
}

/// Atomically append a complete macro result once per execution ID. A table
/// must have been created by this function and retain the exact schema.
pub async fn append_macro_run(
    path: &Path,
    name: &str,
    run_id: &str,
    result: &QueryResult,
    statement: &str,
) -> Result<()> {
    let table = table_identifier(name)?;
    let names = columns(result)?;
    if result
        .columns
        .iter()
        .any(|c| c.eq_ignore_ascii_case("__veqsql_run_id"))
        || run_id.is_empty()
        || run_id.len() > 128
        || !run_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(Error::Sql("マクロの実行IDまたは列名が不正です".into()));
    }
    let definitions = names
        .iter()
        .map(|c| format!("{c} ANY"))
        .collect::<Vec<_>>()
        .join(", ");
    let create = format!(
        "CREATE TABLE {} (\"__veqsql_run_id\" TEXT NOT NULL, {definitions}) STRICT",
        identifier(name)
    );
    let mut conn = open(path, true).await?;
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
    sqlx::query("CREATE TABLE IF NOT EXISTS main.__veqsql_macro_tables (name TEXT PRIMARY KEY COLLATE NOCASE, schema_sql TEXT NOT NULL)")
        .execute(&mut *tx).await.map_err(db_error)?;
    sqlx::query("CREATE TABLE IF NOT EXISTS main.__veqsql_macro_runs (name TEXT NOT NULL COLLATE NOCASE, run_id TEXT NOT NULL, PRIMARY KEY(name, run_id))")
        .execute(&mut *tx).await.map_err(db_error)?;
    let existing: Option<String> =
        sqlx::query_scalar("SELECT sql FROM main.sqlite_schema WHERE name=? COLLATE NOCASE")
            .bind(name)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
    match existing {
        None => {
            sqlx::query(&create)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            sqlx::query("INSERT INTO main.__veqsql_macro_tables VALUES (?, ?)")
                .bind(name)
                .bind(&create)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
        }
        Some(actual) => {
            let expected: Option<String> = sqlx::query_scalar(
                "SELECT schema_sql FROM main.__veqsql_macro_tables WHERE name=? COLLATE NOCASE",
            )
            .bind(name)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
            if actual != create || expected.as_deref() != Some(create.as_str()) {
                return Err(Error::Sql("保存先の列定義が一致しません".into()));
            }
        }
    }
    let triggers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM main.sqlite_schema WHERE type='trigger' AND tbl_name=? COLLATE NOCASE")
        .bind(name).fetch_one(&mut *tx).await.map_err(db_error)?;
    if triggers != 0 {
        return Err(Error::Sql(
            "保存先にトリガーがあるため追記できません".into(),
        ));
    }
    sqlx::query("INSERT INTO main.__veqsql_macro_runs (name, run_id) VALUES (?, ?)")
        .bind(name)
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| Error::Sql("この実行IDは登録済みか、実行履歴を保存できません".into()))?;
    let placeholders = vec!["?"; names.len() + 1].join(", ");
    let insert = format!("INSERT INTO {table} VALUES ({placeholders})");
    for row in &result.rows {
        let mut query = sqlx::query(&insert).bind(run_id);
        for value in row {
            query = match value {
                Value::Null => query.bind(None::<i64>),
                Value::Bool(value) => query.bind(i64::from(*value)),
                Value::Int(value) => query.bind(*value),
                Value::Float(value) => query.bind(*value),
                Value::Text(value) => query.bind(value.as_str()),
                Value::Bytes(_) => unreachable!(),
            };
        }
        query.execute(&mut *tx).await.map_err(db_error)?;
    }
    sqlx::query("CREATE TABLE IF NOT EXISTS main.__veqsql_saved_metadata (name TEXT PRIMARY KEY COLLATE NOCASE, sql TEXT, saved_at TEXT NOT NULL, elapsed_ms INTEGER)")
        .execute(&mut *tx).await.map_err(db_error)?;
    sqlx::query("INSERT INTO main.__veqsql_saved_metadata VALUES (?, ?, ?, ?) ON CONFLICT(name) DO UPDATE SET sql=excluded.sql, saved_at=excluded.saved_at, elapsed_ms=excluded.elapsed_ms")
        .bind(name).bind(statement).bind(chrono::Utc::now().to_rfc3339())
        .bind(i64::try_from(result.elapsed_ms).ok()).execute(&mut *tx).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)
}

/// Replace a saved result atomically. Existing indexes are recreated verbatim;
/// if they cannot be recreated for the new columns, the old table remains.
pub async fn replace_macro_result(path: &Path, name: &str, result: &QueryResult) -> Result<()> {
    let table = table_identifier(name)?;
    let names = columns(result)?;
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| Error::Sql("一時テーブルを作成できません".into()))?;
    let stage_name = format!(
        "__veqsql_stage_{}",
        random
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    let stage = format!("main.{}", identifier(&stage_name));
    let definitions = names
        .iter()
        .map(|c| format!("{c} ANY"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut conn = open(path, true).await?;
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
    let existing: Option<String> =
        sqlx::query_scalar("SELECT type FROM main.sqlite_schema WHERE name=? COLLATE NOCASE")
            .bind(name)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
    let mut indexes: Vec<String> = Vec::new();
    if let Some(kind) = existing {
        if kind != "table" || !has_metadata(&mut tx).await? {
            return Err(Error::Sql("保存先を入れ替えできません".into()));
        }
        let owned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM main.__veqsql_saved_metadata WHERE name=? COLLATE NOCASE)",
        )
        .bind(name)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        let actual_sql: String = sqlx::query_scalar(
            "SELECT sql FROM main.sqlite_schema WHERE type='table' AND name=? COLLATE NOCASE",
        )
        .bind(name)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        let prior_columns = sqlx::query("SELECT name, type, \"notnull\", dflt_value, pk, hidden FROM pragma_table_xinfo(?) ORDER BY cid")
            .bind(name).fetch_all(&mut *tx).await.map_err(db_error)?;
        let mut prior_defs = Vec::new();
        for row in prior_columns {
            let col: String = row.try_get("name").map_err(db_error)?;
            let kind: String = row.try_get("type").map_err(db_error)?;
            let notnull: i64 = row.try_get("notnull").map_err(db_error)?;
            let default: Option<String> = row.try_get("dflt_value").map_err(db_error)?;
            let pk: i64 = row.try_get("pk").map_err(db_error)?;
            let hidden: i64 = row.try_get("hidden").map_err(db_error)?;
            if kind != "ANY" || notnull != 0 || default.is_some() || pk != 0 || hidden != 0 {
                return Err(Error::Sql("保存先の定義を安全に確認できません".into()));
            }
            prior_defs.push(format!("{} ANY", identifier(&col)));
        }
        let expected_sql = format!(
            "CREATE TABLE {} ({}) STRICT",
            identifier(name),
            prior_defs.join(", ")
        );
        if actual_sql != expected_sql {
            return Err(Error::Sql("保存先の定義を安全に確認できません".into()));
        }
        let triggers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM main.sqlite_schema WHERE type='trigger' AND tbl_name=? COLLATE NOCASE")
            .bind(name).fetch_one(&mut *tx).await.map_err(db_error)?;
        let views: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM main.sqlite_schema WHERE type='view'")
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
        let automatic: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM main.sqlite_schema WHERE type='index' AND tbl_name=? COLLATE NOCASE AND sql IS NULL")
            .bind(name).fetch_one(&mut *tx).await.map_err(db_error)?;
        let foreign: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM main.sqlite_schema s, pragma_foreign_key_list(s.name) f WHERE s.type='table' AND (s.name=? COLLATE NOCASE OR f.\"table\"=? COLLATE NOCASE)")
            .bind(name).bind(name).fetch_one(&mut *tx).await.map_err(db_error)?;
        if !owned || triggers != 0 || views != 0 || automatic != 0 || foreign != 0 {
            return Err(Error::Sql("保存先の依存関係を安全に確認できません".into()));
        }
        indexes = sqlx::query_scalar("SELECT sql FROM main.sqlite_schema WHERE type='index' AND tbl_name=? COLLATE NOCASE AND sql IS NOT NULL")
            .bind(name).fetch_all(&mut *tx).await.map_err(db_error)?;
        // SQLite can interpret an unknown double-quoted column as a string
        // literal. Validate columns explicitly before recreating indexes.
        let partial: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM pragma_index_list(?) WHERE partial != 0")
                .bind(name)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
        let parts = sqlx::query("SELECT x.cid, x.name FROM main.sqlite_schema s, pragma_index_xinfo(s.name) x WHERE s.type='index' AND s.tbl_name=? COLLATE NOCASE AND x.key=1")
            .bind(name).fetch_all(&mut *tx).await.map_err(db_error)?;
        if partial != 0
            || parts.iter().any(|row| {
                let cid: i64 = row.try_get("cid").unwrap_or(-2);
                let column: Option<String> = row.try_get("name").ok().flatten();
                cid < 0
                    || !column
                        .is_some_and(|c| result.columns.iter().any(|n| n.eq_ignore_ascii_case(&c)))
            })
        {
            return Err(Error::Sql(
                "既存のインデックスを安全に再作成できません".into(),
            ));
        }
    }
    sqlx::query(&format!("CREATE TABLE {stage} ({definitions}) STRICT"))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    let insert = format!(
        "INSERT INTO {stage} VALUES ({})",
        vec!["?"; names.len()].join(", ")
    );
    for row in &result.rows {
        let mut q = sqlx::query(&insert);
        for value in row {
            q = match value {
                Value::Null => q.bind(None::<i64>),
                Value::Bool(v) => q.bind(i64::from(*v)),
                Value::Int(v) => q.bind(*v),
                Value::Float(v) => q.bind(*v),
                Value::Text(v) => q.bind(v.as_str()),
                Value::Bytes(_) => unreachable!(),
            };
        }
        q.execute(&mut *tx).await.map_err(db_error)?;
    }
    if !indexes.is_empty()
        || sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE name=? COLLATE NOCASE)",
        )
        .bind(name)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?
    {
        sqlx::query(&format!("DROP TABLE {table}"))
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
    }
    sqlx::query(&format!(
        "ALTER TABLE {stage} RENAME TO {}",
        identifier(name)
    ))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    for index in indexes {
        sqlx::query(&index)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
    }
    sqlx::query("CREATE TABLE IF NOT EXISTS main.__veqsql_saved_metadata (name TEXT PRIMARY KEY COLLATE NOCASE, sql TEXT, saved_at TEXT NOT NULL, elapsed_ms INTEGER)")
        .execute(&mut *tx).await.map_err(db_error)?;
    sqlx::query("INSERT INTO main.__veqsql_saved_metadata VALUES (?, NULL, ?, NULL) ON CONFLICT(name) DO UPDATE SET sql=NULL, saved_at=excluded.saved_at, elapsed_ms=NULL")
        .bind(name).bind(chrono::Utc::now().to_rfc3339()).execute(&mut *tx).await.map_err(db_error)?;
    for internal in [MACRO_TABLES, MACRO_RUNS] {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='table' AND name=?)",
        )
        .bind(internal)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        if exists {
            sqlx::query(&format!(
                "DELETE FROM main.{} WHERE name=?",
                identifier(internal)
            ))
            .bind(name)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        }
    }
    tx.commit().await.map_err(db_error)
}

pub async fn info(path: &Path, name: &str) -> Result<Option<SavedResultInfo>> {
    table_identifier(name)?;
    let mut conn = open(path, false).await?;
    if !has_metadata(&mut conn).await? {
        return Ok(None);
    }
    let row = sqlx::query(
        "SELECT sql, saved_at, elapsed_ms FROM main.__veqsql_saved_metadata WHERE name=?",
    )
    .bind(name)
    .fetch_optional(&mut conn)
    .await
    .map_err(db_error)?;
    row.map(|row| -> std::result::Result<_, sqlx::Error> {
        Ok(SavedResultInfo {
            sql: row.try_get(0)?,
            saved_at: row.try_get(1)?,
            elapsed_ms: row.try_get(2)?,
        })
    })
    .transpose()
    .map_err(db_error)
}

pub async fn delete(path: &Path, name: &str) -> Result<()> {
    let table = table_identifier(name)?;
    let mut conn = open(path, false).await?;
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
    sqlx::query(&format!("DROP TABLE {table}"))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    if has_metadata(&mut tx).await? {
        sqlx::query("DELETE FROM main.__veqsql_saved_metadata WHERE name=?")
            .bind(name)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
    }
    for internal in [MACRO_TABLES, MACRO_RUNS] {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='table' AND name=?)",
        )
        .bind(internal)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        if exists {
            sqlx::query(&format!(
                "DELETE FROM main.{} WHERE name=?",
                identifier(internal)
            ))
            .bind(name)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        }
    }
    tx.commit().await.map_err(db_error)
}

/// Export a single SQLite statement. A name conflict fails before any row is written.
pub fn export_sql(name: &str, result: &QueryResult) -> Result<String> {
    use std::fmt::Write as _;

    table_identifier(name)?;
    let columns = columns(result)?;
    let mut sql = format!("CREATE TABLE {} ", identifier(name));
    if result.rows.is_empty() {
        let definitions = columns
            .iter()
            .map(|col| format!("{col} ANY"))
            .collect::<Vec<_>>();
        let _ = writeln!(sql, "({}) STRICT;", definitions.join(", "));
        return Ok(sql);
    }
    let _ = writeln!(
        sql,
        "AS\nWITH result_rows({}) AS (VALUES",
        columns.join(", ")
    );
    for (index, row) in result.rows.iter().enumerate() {
        if index > 0 {
            sql.push_str(",\n");
        }
        sql.push('(');
        for (column, value) in row.iter().enumerate() {
            if column > 0 {
                sql.push_str(", ");
            }
            match value {
                Value::Null => sql.push_str("NULL"),
                Value::Bool(value) => sql.push(if *value { '1' } else { '0' }),
                Value::Int(value) => {
                    let _ = write!(sql, "{value}");
                }
                Value::Float(value) => {
                    let _ = write!(sql, "{value:e}");
                }
                Value::Text(text) if text.contains(['\0', '\r']) => {
                    sql.push_str("CAST(X'");
                    for byte in text.bytes() {
                        let _ = write!(sql, "{byte:02x}");
                    }
                    sql.push_str("' AS TEXT)");
                }
                Value::Text(text) => {
                    sql.push('\'');
                    sql.push_str(&text.replace('\'', "''"));
                    sql.push('\'');
                }
                Value::Bytes(_) => unreachable!("binary cells were rejected above"),
            }
            if sql.len() as u64 > crate::fileio::MAX_FILE_BYTES - 64 {
                return Err(Error::Sql(
                    "生成したSQLが50MBのファイル上限を超えています".into(),
                ));
            }
        }
        sql.push(')');
    }
    sql.push_str("\n)\nSELECT * FROM result_rows;\n");
    Ok(sql)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ConnConfig, DbKind, Session};
    use std::sync::{atomic::AtomicBool, Arc};

    #[tokio::test]
    async fn replacement_preserves_indexes_and_rolls_back_on_incompatible_columns() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.sqlite");
        let old = QueryResult {
            columns: vec!["id".into()],
            rows: vec![vec![Value::Int(1)]],
            ..QueryResult::default()
        };
        save_with_indexes(&path, "history", &old, None, &[0])
            .await
            .unwrap();
        let bad = QueryResult {
            columns: vec!["other".into()],
            rows: vec![vec![Value::Int(2)]],
            ..QueryResult::default()
        };
        assert!(replace_macro_result(&path, "history", &bad).await.is_err());
        let mut db = open(&path, false).await.unwrap();
        let id: i64 = sqlx::query_scalar("SELECT id FROM history")
            .fetch_one(&mut db)
            .await
            .unwrap();
        assert_eq!(id, 1);
        drop(db);
        let updated = QueryResult {
            columns: vec!["id".into()],
            rows: vec![vec![Value::Int(3)]],
            ..QueryResult::default()
        };
        replace_macro_result(&path, "history", &updated)
            .await
            .unwrap();
        let mut db = open(&path, false).await.unwrap();
        let id: i64 = sqlx::query_scalar("SELECT id FROM history")
            .fetch_one(&mut db)
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM sqlite_schema WHERE type='index' AND tbl_name='history'",
        )
        .fetch_one(&mut db)
        .await
        .unwrap();
        assert_eq!((id, count), (3, 1));
    }

    #[tokio::test]
    async fn replacement_rejects_unowned_tables_and_dependent_views() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.sqlite");
        let result = QueryResult {
            columns: vec!["id".into()],
            rows: vec![vec![Value::Int(1)]],
            ..QueryResult::default()
        };
        let mut db = open(&path, true).await.unwrap();
        sqlx::query("CREATE TABLE other(id INTEGER)")
            .execute(&mut db)
            .await
            .unwrap();
        drop(db);
        assert!(replace_macro_result(&path, "other", &result).await.is_err());
        save(&path, "managed", &result).await.unwrap();
        let mut db = open(&path, false).await.unwrap();
        sqlx::query("CREATE VIEW dependent AS SELECT * FROM managed")
            .execute(&mut db)
            .await
            .unwrap();
        drop(db);
        assert!(replace_macro_result(&path, "managed", &result)
            .await
            .is_err());
        let mut db = open(&path, false).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM managed")
            .fetch_one(&mut db)
            .await
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn macro_append_is_atomic_schema_checked_and_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.sqlite");
        let result = QueryResult {
            columns: vec!["code".into(), "value".into()],
            rows: vec![vec![Value::Text("001".into()), Value::Int(5)]],
            ..QueryResult::default()
        };
        append_macro_run(&path, "売上", "run-1", &result, "SELECT code, value FROM t")
            .await
            .unwrap();
        assert!(
            append_macro_run(&path, "売上", "run-1", &result, "SELECT 1")
                .await
                .is_err()
        );
        append_macro_run(&path, "売上", "run-2", &result, "SELECT 1")
            .await
            .unwrap();
        let wrong = QueryResult {
            columns: vec!["other".into()],
            rows: vec![vec![Value::Int(1)]],
            ..QueryResult::default()
        };
        assert!(append_macro_run(&path, "売上", "run-3", &wrong, "SELECT 1")
            .await
            .is_err());
        let mut db = open(&path, false).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM \"売上\"")
            .fetch_one(&mut db)
            .await
            .unwrap();
        assert_eq!(count, 2);
        let runs: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM __veqsql_macro_runs WHERE name='売上'")
                .fetch_one(&mut db)
                .await
                .unwrap();
        assert_eq!(runs, 2);
        let value: String = sqlx::query_scalar("SELECT code FROM \"売上\" LIMIT 1")
            .fetch_one(&mut db)
            .await
            .unwrap();
        assert_eq!(value, "001");
    }

    #[tokio::test]
    async fn macro_append_rejects_triggers_and_deletion_allows_a_fresh_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.sqlite");
        let result = QueryResult {
            columns: vec!["id".into()],
            rows: vec![vec![Value::Int(1)]],
            ..QueryResult::default()
        };
        append_macro_run(&path, "history", "run-1", &result, "SELECT 1")
            .await
            .unwrap();
        let mut db = open(&path, false).await.unwrap();
        sqlx::query("CREATE TRIGGER unexpected AFTER INSERT ON history BEGIN SELECT 1; END")
            .execute(&mut db)
            .await
            .unwrap();
        assert!(
            append_macro_run(&path, "history", "run-2", &result, "SELECT 1")
                .await
                .is_err()
        );
        let runs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM __veqsql_macro_runs")
            .fetch_one(&mut db)
            .await
            .unwrap();
        assert_eq!(runs, 1);
        drop(db);
        delete(&path, "history").await.unwrap();
        append_macro_run(&path, "history", "run-3", &result, "SELECT 1")
            .await
            .unwrap();
        let mut db = open(&path, false).await.unwrap();
        let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM history")
            .fetch_one(&mut db)
            .await
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[tokio::test]
    async fn selected_indexes_are_created_atomically_with_saved_results() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.sqlite");
        let result = QueryResult {
            columns: vec!["id".into(), "名\"前".into()],
            rows: vec![vec![Value::Int(1), Value::Text("日本".into())]],
            ..QueryResult::default()
        };
        save_with_indexes(&path, "結果", &result, None, &[1])
            .await
            .unwrap();
        let mut conn = open(&path, false).await.unwrap();
        let indexes: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM sqlite_schema WHERE type='index' AND tbl_name='結果'",
        )
        .fetch_one(&mut conn)
        .await
        .unwrap();
        assert_eq!(indexes, 1);
        assert!(save_with_indexes(&path, "invalid", &result, None, &[2])
            .await
            .is_err());
        let tables: i64 =
            sqlx::query_scalar("SELECT count(*) FROM sqlite_schema WHERE name='invalid'")
                .fetch_one(&mut conn)
                .await
                .unwrap();
        assert_eq!(tables, 0);
    }

    fn config(name: &str, database: &str, read_only: bool) -> ConnConfig {
        ConnConfig {
            id: name.into(),
            name: name.into(),
            kind: DbKind::Sqlite,
            host: String::new(),
            port: None,
            database: database.into(),
            user: String::new(),
            odbc_conn_str: String::new(),
            read_only,
            ssl_mode: None,
            ssl_root_cert: None, default_schema: None,
            password: None,
        }
    }

    #[tokio::test]
    async fn exported_sql_recreates_values_and_fails_atomically_on_name_conflict() {
        let result = QueryResult {
            columns: vec!["id".into(), "名\"前".into(), "amount".into(), "note".into()],
            rows: vec![vec![
                Value::Int(i64::MAX),
                Value::Text("O'Brien\r\n日本\0語".into()),
                Value::Float(1.0),
                Value::Null,
            ]],
            ..QueryResult::default()
        };
        let sql = export_sql("結果", &result).unwrap();
        let mut sqlite = Session::open(config("QA", ":memory:", false))
            .await
            .unwrap();
        let first = sqlite.run_script(&sql, &[]).await;
        assert_eq!(first.len(), 1);
        first.into_iter().next().unwrap().unwrap();
        assert!(sqlite.run_script(&sql, &[]).await[0].is_err());
        let replay = sqlite
            .run_script(r#"SELECT * FROM "結果""#, &[])
            .await
            .remove(0)
            .unwrap();
        assert_eq!(replay.columns, result.columns);
        assert_eq!(replay.rows, result.rows);
    }

    #[tokio::test]
    async fn saved_table_survives_reopen_and_can_join_another_connection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.sqlite3");
        let result = QueryResult {
            columns: vec!["id".into(), "amount".into(), "note".into()],
            rows: vec![vec![
                Value::Int(i64::MAX),
                Value::Text("00123.12345678901234567890".into()),
                Value::Null,
            ]],
            ..QueryResult::default()
        };
        let name = "sqlite確認\"用";
        let source = "SELECT :id AS id, '00123.12345678901234567890' AS amount, NULL AS note";
        save_with_sql(&path, name, &result, Some(source))
            .await
            .unwrap();
        let saved_info = info(&path, name).await.unwrap().unwrap();
        assert_eq!(saved_info.sql.as_deref(), Some(source));
        assert!(chrono::DateTime::parse_from_rfc3339(&saved_info.saved_at).is_ok());
        assert_eq!(saved_info.elapsed_ms, Some(0));
        assert!(save(&path, name, &result).await.is_err());

        let mut saved = Session::open(config("VEQSQL", path.to_str().unwrap(), true))
            .await
            .unwrap();
        let table_path = ["db:main".into(), "folder:tables".into()];
        let listing = saved.list_children(&table_path).await.unwrap();
        assert!(listing.iter().any(|node| node.label == name));
        assert!(saved
            .schema()
            .await
            .unwrap()
            .tables
            .iter()
            .any(|(table, _)| table == name));
        let mut other = Session::open(config("Other", ":memory:", false))
            .await
            .unwrap();
        let seed = "CREATE TABLE labels(id INTEGER, label TEXT); INSERT INTO labels VALUES (9223372036854775807, '一致')";
        assert!(other.run_script(seed, &[]).await.iter().all(Result::is_ok));
        let joined = crate::federated::execute(
            r#"SELECT s.id, s.amount, s.note, o.label FROM VEQSQL."sqlite確認""用" s JOIN Other.labels o ON s.id = o.id"#,
            &[],
            &mut [&mut saved, &mut other],
            Arc::new(AtomicBool::new(false)),
            100,
            1_000_000,
            100,
        )
        .await
        .unwrap();
        assert_eq!(
            joined.rows,
            vec![vec![
                Value::Int(i64::MAX),
                Value::Text("00123.12345678901234567890".into()),
                Value::Null,
                Value::Text("一致".into())
            ]]
        );
        delete(&path, name).await.unwrap();
        assert!(saved
            .list_children(&table_path)
            .await
            .unwrap()
            .iter()
            .all(|node| node.label != name));
        assert!(info(&path, name).await.unwrap().is_none());
        assert!(delete(&path, name).await.is_err());
    }

    #[tokio::test]
    async fn invalid_results_create_neither_a_table_nor_a_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.sqlite3");
        let mut result = QueryResult {
            columns: vec!["id".into(), "ID".into()],
            ..QueryResult::default()
        };
        assert!(save(&path, "duplicate", &result).await.is_err());
        result.columns.pop();
        result.rows.push(vec![Value::Bytes(4)]);
        assert!(save(&path, "binary", &result).await.is_err());
        result.rows.clear();
        result.truncated = true;
        assert!(save(&path, "truncated", &result).await.is_err());
        assert!(!path.exists());
        result.truncated = false;
        save(&path, "empty", &result).await.unwrap();
        delete(&path, "empty").await.unwrap();
    }
}
