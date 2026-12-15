use safesql_core::fileio::{write_text_file, LineEnding, TextEncoding};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

const MAX_ENTRIES: usize = 1_000;
const MAX_HISTORY_BYTES: usize = 8 * 1024 * 1024;
const MAX_SQL_BYTES: usize = 256 * 1024;
const LOAD_ERROR: &str = "SQL実行履歴を読み込めませんでした";
const SAVE_ERROR: &str = "SQL実行履歴を保存できませんでした";
const ENTRY_TOO_LARGE: &str = "SQLが256 KiBを超えるため履歴に保存できません";

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionKind {
    All,
    Selection,
    Statement,
    Explain,
    Federated,
    Refresh,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    timestamp: u64,
    connection_id: String,
    connection: String,
    kind: ExecutionKind,
    sql: String,
}

fn load(path: &Path) -> Result<Vec<HistoryEntry>, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(LOAD_ERROR.into()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_HISTORY_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| LOAD_ERROR)?;
    if bytes.len() > MAX_HISTORY_BYTES {
        return Err(LOAD_ERROR.into());
    }
    let mut entries: Vec<HistoryEntry> = serde_json::from_slice(&bytes).map_err(|_| LOAD_ERROR)?;
    entries.truncate(MAX_ENTRIES);
    Ok(entries)
}

fn append(path: &Path, entry: HistoryEntry) -> Result<(), String> {
    if entry.sql.len() > MAX_SQL_BYTES {
        return Err(ENTRY_TOO_LARGE.into());
    }
    let directory = path.parent().ok_or(SAVE_ERROR)?;
    std::fs::create_dir_all(directory).map_err(|_| SAVE_ERROR)?;
    // Lock a separate file because saving replaces the JSON file itself.
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))
        .map_err(|_| SAVE_ERROR)?;
    lock.lock().map_err(|_| SAVE_ERROR)?;
    let mut entries = load(path)?;
    entries.insert(0, entry);
    entries.truncate(MAX_ENTRIES);
    // Retain a newest-first prefix within the size limit, including JSON delimiters.
    let mut remaining = MAX_HISTORY_BYTES - 2;
    let mut keep = 0;
    for entry in &entries {
        let bytes = serde_json::to_vec(entry).map_err(|_| SAVE_ERROR)?.len();
        let cost = bytes + usize::from(keep > 0);
        let Some(next) = remaining.checked_sub(cost) else {
            break;
        };
        remaining = next;
        keep += 1;
    }
    if keep == 0 {
        return Err(SAVE_ERROR.into());
    }
    entries.truncate(keep);
    let data = serde_json::to_string(&entries).map_err(|_| SAVE_ERROR)?;
    write_text_file(path, &data, TextEncoding::Utf8, false, LineEnding::Lf, None)
        .map_err(|_| SAVE_ERROR)?;
    Ok(())
}

fn path(app: &AppHandle, message: &str) -> Result<PathBuf, String> {
    if app.state::<crate::AppState>().demo.is_some() {
        let state = app.state::<crate::AppState>();
        let config_path = state.config_path.blocking_lock();
        return config_path.parent().map(|dir| dir.join("sql-history.json"))
            .ok_or_else(|| message.into());
    }
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("sql-history.json"))
        .map_err(|_| message.into())
}

#[tauri::command]
pub async fn list_sql_history(app: AppHandle) -> Result<Vec<HistoryEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || load(&path(&app, LOAD_ERROR)?))
        .await
        .map_err(|_| LOAD_ERROR)?
}

#[tauri::command]
pub async fn record_sql_history(app: AppHandle, entry: HistoryEntry) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || append(&path(&app, SAVE_ERROR)?, entry))
        .await
        .map_err(|_| SAVE_ERROR)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(timestamp: u64) -> HistoryEntry {
        HistoryEntry {
            timestamp,
            connection_id: "db-id".into(),
            connection: "試験DB".into(),
            kind: ExecutionKind::Selection,
            sql: "SELECT :name, '日本語';".into(),
        }
    }

    #[test]
    fn reloads_latest_sql_and_evicts_oldest_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        assert!(load(&path).unwrap().is_empty());
        let old: Vec<_> = (1..=MAX_ENTRIES as u64).rev().map(entry).collect();
        std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        append(&path, entry(1001)).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.len(), MAX_ENTRIES);
        assert_eq!(loaded[0].timestamp, 1001);
        assert_eq!(loaded[0].connection, "試験DB");
        assert_eq!(loaded[0].sql, "SELECT :name, '日本語';");
        assert_eq!(loaded.last().unwrap().timestamp, 2);
    }

    #[test]
    fn oversized_or_corrupt_history_does_not_silently_replace_existing_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let mut large = entry(1);
        large.sql = "x".repeat(MAX_SQL_BYTES + 1);
        assert_eq!(append(&path, large), Err(ENTRY_TOO_LARGE.into()));
        std::fs::write(&path, "bad json").unwrap();
        assert_eq!(append(&path, entry(2)), Err(LOAD_ERROR.into()));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "bad json");
    }

    #[test]
    fn concurrent_writes_retain_every_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        std::thread::scope(|threads| {
            for timestamp in 1..=8 {
                let path = &path;
                threads.spawn(move || append(path, entry(timestamp)).unwrap());
            }
        });
        let mut timestamps: Vec<_> = load(&path)
            .unwrap()
            .into_iter()
            .map(|e| e.timestamp)
            .collect();
        timestamps.sort_unstable();
        assert_eq!(timestamps, (1..=8).collect::<Vec<_>>());
    }

    #[test]
    fn prunes_serialized_history_to_its_byte_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let large = |time| HistoryEntry {
            sql: "\"".repeat(MAX_SQL_BYTES),
            ..entry(time)
        };
        let old: Vec<_> = (1..=15).rev().map(large).collect();
        std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        append(&path, large(16)).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.len(), 15);
        assert_eq!(loaded[0].timestamp, 16);
        assert_eq!(loaded.last().unwrap().timestamp, 2);
        assert!(std::fs::metadata(path).unwrap().len() <= MAX_HISTORY_BYTES as u64);
    }
}
