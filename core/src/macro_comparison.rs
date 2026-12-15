//! Compare a macro's current saved run against its latest successful run.
//! Both databases are read in one SQLite transaction; identifiers are quoted
//! and all user-supplied values are bound parameters.
use crate::{
    comparison,
    types::{QueryResult, ResultBudget, Value, DEFAULT_MAX_ROWS, MAX_RESULT_BYTES},
};
use futures_util::TryStreamExt;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection, Row, TypeInfo, ValueRef,
};
use std::{path::Path, time::Duration};

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct MacroComparison {
    pub table: String,
    pub previous_run_id: Option<String>,
    pub current_run_id: String,
    pub added: Option<usize>,
    pub deleted: Option<usize>,
    pub modified: Option<usize>,
}

impl MacroComparison {
    pub fn differences(&self) -> Option<usize> {
        self.added?
            .checked_add(self.deleted?)?
            .checked_add(self.modified?)
    }
}

fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}
fn invalid() -> String {
    "Cannot safely compare saved macro results".into()
}

async fn read_run(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    table: &str,
    columns: &[String],
    run: &str,
) -> Result<QueryResult, String> {
    let mut result = QueryResult {
        columns: columns.to_vec(),
        ..Default::default()
    };
    let mut budget = ResultBudget::new(MAX_RESULT_BYTES);
    let sql = format!(
        "SELECT {} FROM main.{} WHERE \"__veqsql_run_id\"=? LIMIT {}",
        columns
            .iter()
            .map(|c| ident(c))
            .collect::<Vec<_>>()
            .join(","),
        ident(table),
        DEFAULT_MAX_ROWS + 1
    );
    let mut rows = sqlx::query(&sql).bind(run).fetch(&mut **tx);
    while let Some(row) = rows.try_next().await.map_err(|_| invalid())? {
        if result.rows.len() >= DEFAULT_MAX_ROWS {
            return Err(invalid());
        }
        let mut values = Vec::with_capacity(columns.len());
        for index in 0..row.columns().len() {
            let raw = row.try_get_raw(index).map_err(|_| invalid())?;
            let value = if raw.is_null() {
                Value::Null
            } else {
                match raw.type_info().name() {
                    "INTEGER" | "INT" | "INT4" | "INT8" | "BOOLEAN" => {
                        Value::Int(row.try_get(index).map_err(|_| invalid())?)
                    }
                    "REAL" | "FLOAT" | "DOUBLE" => {
                        Value::Float(row.try_get(index).map_err(|_| invalid())?)
                    }
                    "TEXT" => Value::Text(row.try_get(index).map_err(|_| invalid())?),
                    _ => return Err(invalid()),
                }
            };
            values.push(value);
        }
        if !budget.push(&mut result, values) || result.truncated {
            return Err(invalid());
        }
    }
    Ok(result)
}

pub async fn compare_previous(
    saved: &Path,
    history: &Path,
    macro_id: &str,
    table: &str,
    current_run_id: &str,
    keys: &[String],
) -> Result<MacroComparison, String> {
    if !saved.is_file()
        || !history.is_file()
        || macro_id.is_empty()
        || current_run_id.is_empty()
        || table.is_empty()
        || table.chars().any(char::is_control)
        || keys.is_empty()
    {
        return Err(invalid());
    }
    let mut db = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(saved)
            .read_only(true)
            .busy_timeout(Duration::from_secs(5)),
    )
    .await
    .map_err(|_| invalid())?;
    sqlx::query("PRAGMA query_only=ON")
        .execute(&mut db)
        .await
        .map_err(|_| invalid())?;
    sqlx::query("ATTACH DATABASE ? AS macro_history")
        .bind(history.to_str().ok_or_else(invalid)?)
        .execute(&mut db)
        .await
        .map_err(|_| invalid())?;
    let mut tx = db.begin().await.map_err(|_| invalid())?;
    let actual: Option<String> = sqlx::query_scalar(
        "SELECT sql FROM main.sqlite_schema WHERE type='table' AND name=? COLLATE NOCASE",
    )
    .bind(table)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| invalid())?;
    let expected: Option<String> = sqlx::query_scalar(
        "SELECT schema_sql FROM main.__veqsql_macro_tables WHERE name=? COLLATE NOCASE",
    )
    .bind(table)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| invalid())?;
    if actual.is_none() || actual != expected {
        return Err(invalid());
    }
    let info = sqlx::query("SELECT name FROM pragma_table_info(?) ORDER BY cid")
        .bind(table)
        .fetch_all(&mut *tx)
        .await
        .map_err(|_| invalid())?;
    let names = info
        .into_iter()
        .map(|r| r.try_get::<String, _>(0).map_err(|_| invalid()))
        .collect::<Result<Vec<_>, _>>()?;
    if names.len() < 2 || names.len() > 2001 || names[0] != "__veqsql_run_id" {
        return Err(invalid());
    }
    let columns = names[1..].to_vec();
    let mut positions = Vec::with_capacity(keys.len());
    for key in keys {
        let Some(pos) = columns.iter().position(|c| c == key) else {
            return Err(invalid());
        };
        if positions.contains(&pos) {
            return Err(invalid());
        }
        positions.push(pos);
    }
    let current_exists: i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM main.__veqsql_macro_runs WHERE name=? COLLATE NOCASE AND run_id=?)")
        .bind(table).bind(current_run_id).fetch_one(&mut *tx).await.map_err(|_|invalid())?;
    if current_exists != 1 {
        return Err(invalid());
    }
    // The same macro is serialized by its run lock. History insertion order
    // therefore identifies its preceding run even if the system clock moves
    // backwards or timestamps have different fractional-second precision.
    let previous: Option<String>=sqlx::query_scalar("SELECT r.run_id FROM macro_history.macro_run r JOIN main.__veqsql_macro_runs s ON s.run_id=r.run_id WHERE r.macro_id=? AND (r.status='succeeded' OR (r.status='skipped' AND r.stage='BASELINE')) AND s.name=? COLLATE NOCASE AND r.run_id<>? ORDER BY r.rowid DESC LIMIT 1")
        .bind(macro_id).bind(table).bind(current_run_id).fetch_optional(&mut *tx).await.map_err(|_|invalid())?;
    let Some(previous) = previous else {
        let current = read_run(&mut tx, table, &columns, current_run_id).await?;
        comparison::compare(&current, &current, &positions).map_err(|_| invalid())?;
        tx.commit().await.map_err(|_| invalid())?;
        return Ok(MacroComparison {
            table: table.into(),
            previous_run_id: None,
            current_run_id: current_run_id.into(),
            added: None,
            deleted: None,
            modified: None,
        });
    };
    let before = read_run(&mut tx, table, &columns, &previous).await?;
    let after = read_run(&mut tx, table, &columns, current_run_id).await?;
    let pairs = comparison::compare(&before, &after, &positions).map_err(|_| invalid())?;
    let deleted = pairs
        .before
        .iter()
        .filter(|row| row.counterpart.is_none())
        .count();
    let added = pairs
        .after
        .iter()
        .filter(|row| row.counterpart.is_none())
        .count();
    let modified = pairs
        .after
        .iter()
        .filter(|row| row.counterpart.is_some() && row.changed.iter().any(|v| *v))
        .count();
    tx.commit().await.map_err(|_| invalid())?;
    Ok(MacroComparison {
        table: table.into(),
        previous_run_id: Some(previous),
        current_run_id: current_run_id.into(),
        added: Some(added),
        deleted: Some(deleted),
        modified: Some(modified),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macro_history::{self, RunRecord, RunStatus};
    fn result(rows: Vec<Vec<Value>>) -> QueryResult {
        QueryResult {
            columns: vec!["id".into(), "value".into()],
            rows,
            ..Default::default()
        }
    }
    async fn record(path: &Path, id: &str, owner: &str, status: RunStatus, finished: &str) {
        macro_history::start(
            path,
            &RunRecord {
                run_id: id.into(),
                macro_id: owner.into(),
                macro_hash: vec![1; 32],
                started_at: finished.into(),
                timezone: "UTC".into(),
            },
        )
        .await
        .unwrap();
        macro_history::update(path, id, status, "DONE", Some(1), None, Some(finished))
            .await
            .unwrap();
    }
    #[tokio::test]
    async fn selects_latest_successful_run_of_same_macro_and_counts_changes() {
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("saved.sqlite");
        let history = dir.path().join("history.sqlite");
        let r1 = result(vec![
            vec![Value::Int(1), Value::Text("old".into())],
            vec![Value::Int(2), Value::Text("gone".into())],
        ]);
        let r2 = result(vec![
            vec![Value::Int(1), Value::Text("new".into())],
            vec![Value::Int(3), Value::Text("added".into())],
        ]);
        crate::saved_results::append_macro_run(&saved, "inventory", "one", &r1, "select")
            .await
            .unwrap();
        record(
            &history,
            "one",
            "m",
            RunStatus::Succeeded,
            "2026-01-01T00:00:00Z",
        )
        .await;
        crate::saved_results::append_macro_run(&saved, "inventory", "failed", &r2, "select")
            .await
            .unwrap();
        record(
            &history,
            "failed",
            "m",
            RunStatus::Failed,
            "2026-01-02T00:00:00Z",
        )
        .await;
        crate::saved_results::append_macro_run(&saved, "inventory", "other", &r2, "select")
            .await
            .unwrap();
        record(
            &history,
            "other",
            "other-macro",
            RunStatus::Succeeded,
            "2026-01-03T00:00:00Z",
        )
        .await;
        crate::saved_results::append_macro_run(&saved, "inventory", "current", &r2, "select")
            .await
            .unwrap();
        let comparison = compare_previous(
            &saved,
            &history,
            "m",
            "inventory",
            "current",
            &["id".into()],
        )
        .await
        .unwrap();
        assert_eq!(comparison.previous_run_id.as_deref(), Some("one"));
        assert_eq!(
            (
                comparison.added,
                comparison.deleted,
                comparison.modified,
                comparison.differences()
            ),
            (Some(1), Some(1), Some(1), Some(3))
        );
        let baseline = compare_previous(
            &saved,
            &history,
            "new-macro",
            "inventory",
            "current",
            &["id".into()],
        )
        .await
        .unwrap();
        assert_eq!(baseline.previous_run_id, None);
        assert_eq!(baseline.differences(), None);
        assert!(compare_previous(
            &saved,
            &history,
            "m",
            "inventory",
            "current",
            &["missing".into()]
        )
        .await
        .is_err());
        assert!(compare_previous(
            &saved,
            &history,
            "m",
            "inventory",
            "missing",
            &["id".into()]
        )
        .await
        .is_err());
    }
    #[tokio::test]
    async fn rejects_duplicate_keys_and_absent_previous_run() {
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("saved.sqlite");
        let history = dir.path().join("history.sqlite");
        let duplicate = result(vec![
            vec![Value::Int(1), Value::Text("a".into())],
            vec![Value::Int(1), Value::Text("b".into())],
        ]);
        crate::saved_results::append_macro_run(&saved, "inventory", "old", &duplicate, "select")
            .await
            .unwrap();
        record(
            &history,
            "old",
            "m",
            RunStatus::Succeeded,
            "2026-01-01T00:00:00Z",
        )
        .await;
        crate::saved_results::append_macro_run(
            &saved,
            "inventory",
            "current",
            &duplicate,
            "select",
        )
        .await
        .unwrap();
        assert!(compare_previous(
            &saved,
            &history,
            "m",
            "inventory",
            "current",
            &["id".into()]
        )
        .await
        .is_err());
        assert!(compare_previous(
            &saved,
            &history,
            "different",
            "inventory",
            "current",
            &["id".into()]
        )
        .await
        .is_err());
    }

    #[tokio::test]
    async fn previous_run_follows_history_order_when_clock_moves_backwards() {
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("saved.sqlite");
        let history = dir.path().join("history.sqlite");
        let old = result(vec![vec![Value::Int(1), Value::Text("old".into())]]);
        let latest = result(vec![vec![Value::Int(1), Value::Text("latest".into())]]);
        crate::saved_results::append_macro_run(&saved, "inventory", "old", &old, "select")
            .await
            .unwrap();
        record(
            &history,
            "old",
            "m",
            RunStatus::Succeeded,
            "2026-01-01T12:00:00Z",
        )
        .await;
        crate::saved_results::append_macro_run(&saved, "inventory", "latest", &latest, "select")
            .await
            .unwrap();
        record(
            &history,
            "latest",
            "m",
            RunStatus::Succeeded,
            "2026-01-01T11:00:00Z",
        )
        .await;
        crate::saved_results::append_macro_run(&saved, "inventory", "current", &latest, "select")
            .await
            .unwrap();
        let compared = compare_previous(
            &saved,
            &history,
            "m",
            "inventory",
            "current",
            &["id".into()],
        )
        .await
        .unwrap();
        assert_eq!(compared.previous_run_id.as_deref(), Some("latest"));
        assert_eq!(
            (compared.added, compared.deleted, compared.modified),
            (Some(0), Some(0), Some(0))
        );
    }
}
