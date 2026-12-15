//! Internal run records for the macro runner.
//!
//! These functions do not launch a macro. The caller must persist the initial
//! record before processing any instruction and stop if a write fails.
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection, Row,
};
use std::io::Write;
use std::{path::Path, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Running,
    Succeeded,
    Failed,
    Skipped,
    ApprovalPending,
    RecordingFailed,
}

impl RunStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
            Self::ApprovalPending => "approval_pending",
            Self::RecordingFailed => "recording_failed",
        }
    }
}

#[derive(Debug)]
pub struct RunRecord {
    pub run_id: String,
    pub macro_id: String,
    pub macro_hash: Vec<u8>,
    pub started_at: String,
    pub timezone: String,
}

#[derive(Debug, serde::Serialize)]
pub struct RunSummary {
    pub run_id: String,
    pub macro_id: String,
    pub started_at: String,
    pub timezone: String,
    pub finished_at: Option<String>,
    pub status: String,
    pub stage: String,
    pub rows: Option<i64>,
    pub error_code: Option<String>,
    pub events: Vec<String>,
}

/// Report count and filesystem timestamp only, never paths or file contents.
/// Records are retained; viewing this summary does not acknowledge or delete them.
#[derive(Debug, serde::Serialize, PartialEq, Eq)]
pub struct EmergencySummary {
    pub count: usize,
    pub truncated: bool,
    pub latest_modified_utc: Option<String>,
}

pub fn emergency_summary(directory: &Path) -> Result<EmergencySummary, String> {
    const SCAN_LIMIT: usize = 10_000;
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(EmergencySummary {
                count: 0,
                truncated: false,
                latest_modified_utc: None,
            })
        }
        Err(_) => return Err("Cannot read emergency macro records".into()),
    };
    let mut count = 0;
    let mut latest: Option<std::time::SystemTime> = None;
    for (index, entry) in entries.enumerate() {
        if index >= SCAN_LIMIT {
            return Ok(EmergencySummary {
                count,
                truncated: true,
                latest_modified_utc: latest
                    .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339()),
            });
        }
        let entry = entry.map_err(|_| "Cannot read emergency macro records")?;
        if !entry
            .file_type()
            .map_err(|_| "Cannot read emergency macro records")?
            .is_file()
        {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(id) = name
            .strip_prefix("macro-recording-failed-")
            .and_then(|s| s.strip_suffix(".log"))
        else {
            continue;
        };
        if !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        {
            count += 1;
            if let Ok(modified) = entry.metadata().and_then(|metadata| metadata.modified()) {
                if latest.is_none_or(|current| modified > current) {
                    latest = Some(modified);
                }
            }
        }
    }
    Ok(EmergencySummary {
        count,
        truncated: false,
        latest_modified_utc: latest.map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339()),
    })
}

/// Return a bounded list of metadata only; never expose query text or secrets.
pub async fn recent(path: &Path) -> Result<Vec<RunSummary>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut db = open(path).await?;
    // Insertion order is stable when the system clock is adjusted backwards.
    let rows = sqlx::query("SELECT run_id, macro_id, started_at, timezone, finished_at, status, stage, rows, error_code FROM macro_run ORDER BY rowid DESC LIMIT 200")
        .fetch_all(&mut db).await.map_err(|_| "Cannot read macro history")?;
    let mut summaries = rows
        .into_iter()
        .map(|row| {
            Ok(RunSummary {
                run_id: row.try_get("run_id").map_err(|_| "Invalid macro history")?,
                macro_id: row
                    .try_get("macro_id")
                    .map_err(|_| "Invalid macro history")?,
                started_at: row
                    .try_get("started_at")
                    .map_err(|_| "Invalid macro history")?,
                timezone: row
                    .try_get("timezone")
                    .map_err(|_| "Invalid macro history")?,
                finished_at: row
                    .try_get("finished_at")
                    .map_err(|_| "Invalid macro history")?,
                status: row.try_get("status").map_err(|_| "Invalid macro history")?,
                stage: row.try_get("stage").map_err(|_| "Invalid macro history")?,
                rows: row.try_get("rows").map_err(|_| "Invalid macro history")?,
                error_code: row
                    .try_get("error_code")
                    .map_err(|_| "Invalid macro history")?,
                events: Vec::new(),
            })
        })
        .collect::<Result<Vec<_>, &str>>()
        .map_err(str::to_owned)?;
    for summary in &mut summaries {
        summary.events = sqlx::query_scalar(
            "SELECT message FROM macro_event WHERE run_id=? ORDER BY rowid LIMIT 256",
        )
        .bind(&summary.run_id)
        .fetch_all(&mut db)
        .await
        .map_err(|_| "Cannot read macro history")?;
    }
    Ok(summaries)
}

async fn open(path: &Path) -> Result<SqliteConnection, String> {
    let mut db = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .busy_timeout(Duration::from_secs(5)),
    )
    .await
    .map_err(|_| "Cannot open macro history")?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_run (run_id TEXT PRIMARY KEY, macro_id TEXT NOT NULL, macro_hash BLOB NOT NULL, started_at TEXT NOT NULL, timezone TEXT NOT NULL, finished_at TEXT, status TEXT NOT NULL, stage TEXT NOT NULL, rows INTEGER, error_code TEXT)")
        .execute(&mut db).await.map_err(|_| "Cannot initialize macro history")?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS macro_event (run_id TEXT NOT NULL, message TEXT NOT NULL)",
    )
    .execute(&mut db)
    .await
    .map_err(|_| "Cannot initialize macro history")?;
    sqlx::query("CREATE INDEX IF NOT EXISTS macro_event_run_id ON macro_event(run_id)")
        .execute(&mut db)
        .await
        .map_err(|_| "Cannot initialize macro history")?;
    Ok(db)
}

/// Ensure the history schema exists before a read-only client opens it.
pub async fn initialize(path: &Path) -> Result<(), String> {
    open(path).await?.close().await.map_err(|_| "Cannot close macro history".into())
}

/// Messages are explicitly authored in the macro; no SQL or credentials are added.
pub async fn append_event_guarded(
    path: &Path,
    fallback_directory: &Path,
    run_id: &str,
    message: &str,
) -> Result<(), String> {
    let attempt=async {
        if message.is_empty() || message.chars().count()>500 || message.chars().any(char::is_control) { return Err("Invalid macro log".to_owned()); }
        let mut db=open(path).await?;
        let inserted=sqlx::query("INSERT INTO macro_event (run_id,message) SELECT ?,? WHERE EXISTS (SELECT 1 FROM macro_run WHERE run_id=? AND status='running') AND (SELECT COUNT(*) FROM macro_event WHERE run_id=?) < 256")
            .bind(run_id).bind(message).bind(run_id).bind(run_id).execute(&mut db).await.map_err(|_|"Cannot write macro log")?;
        if inserted.rows_affected()!=1 { return Err("Cannot write macro log".into()); }
        Ok::<(),String>(())
    }.await;
    if attempt.is_err() {
        let _ = write_recording_failure(fallback_directory, run_id);
        return Err("Macro history could not be recorded; execution stopped".into());
    }
    Ok(())
}

pub async fn start(path: &Path, record: &RunRecord) -> Result<(), String> {
    if record.run_id.is_empty()
        || record.macro_id.is_empty()
        || record.macro_hash.len() != 32
        || record.started_at.is_empty()
        || record.timezone.is_empty()
    {
        return Err("Invalid macro run record".into());
    }
    let mut db = open(path).await?;
    sqlx::query("INSERT INTO macro_run (run_id, macro_id, macro_hash, started_at, timezone, status, stage) VALUES (?, ?, ?, ?, ?, 'running', 'starting')")
        .bind(&record.run_id).bind(&record.macro_id).bind(&record.macro_hash)
        .bind(&record.started_at).bind(&record.timezone).execute(&mut db).await
        .map_err(|_| "Cannot start macro history")?;
    Ok(())
}

/// Store only stable, application-defined error codes, never DB error text or SQL.
pub async fn update(
    path: &Path,
    run_id: &str,
    status: RunStatus,
    stage: &str,
    rows: Option<i64>,
    error_code: Option<&str>,
    finished_at: Option<&str>,
) -> Result<(), String> {
    let valid_code = |s: &str| {
        !s.is_empty()
            && s.len() <= 80
            && s.bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
    };
    if !valid_code(stage)
        || error_code.is_some_and(|code| !valid_code(code))
        || rows.is_some_and(|count| count < 0)
        || (status == RunStatus::Running) != finished_at.is_none()
        || finished_at.is_some_and(str::is_empty)
    {
        return Err("Invalid macro history update".into());
    }
    let mut db = open(path).await?;
    let updated = sqlx::query("UPDATE macro_run SET status=?, stage=?, rows=?, error_code=?, finished_at=? WHERE run_id=? AND status='running'")
        .bind(status.as_str()).bind(stage).bind(rows).bind(error_code).bind(finished_at).bind(run_id)
        .execute(&mut db).await.map_err(|_| "Cannot update macro history")?;
    if updated.rows_affected() != 1 {
        return Err("Macro run is missing or already finished".into());
    }
    Ok(())
}

pub async fn status(path: &Path, run_id: &str) -> Result<Option<String>, String> {
    let mut db = open(path).await?;
    let row = sqlx::query("SELECT status FROM macro_run WHERE run_id=?")
        .bind(run_id)
        .fetch_optional(&mut db)
        .await
        .map_err(|_| "Cannot read macro history")?;
    row.map(|row| {
        row.try_get("status")
            .map_err(|_| "Invalid macro history".to_owned())
    })
    .transpose()
}

/// Emergency record when the history database cannot be written. Only a
/// validated opaque run ID and a fixed message are stored; SQL, paths, driver
/// errors and credentials must never be written here.
pub fn write_recording_failure(directory: &Path, run_id: &str) -> Result<(), String> {
    if run_id.is_empty()
        || run_id.len() > 128
        || !run_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err("Invalid macro run ID".into());
    }
    std::fs::create_dir_all(directory).map_err(|_| "Cannot prepare emergency macro log")?;
    let path = directory.join(format!("macro-recording-failed-{run_id}.log"));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "Cannot write emergency macro log")?;
    file.write_all(b"Macro execution stopped: history recording failed.\n")
        .and_then(|_| file.sync_all())
        .map_err(|_| "Cannot write emergency macro log")?;
    Ok(())
}

/// Persist the initial record before the runner performs any work. Failure to
/// record remains an error even if the emergency record is successfully saved.
pub async fn start_guarded(
    path: &Path,
    fallback_directory: &Path,
    record: &RunRecord,
) -> Result<(), String> {
    if start(path, record).await.is_err() {
        let _ = write_recording_failure(fallback_directory, &record.run_id);
        return Err("Macro history could not be recorded; execution stopped".into());
    }
    Ok(())
}

/// Every stage must be durably recorded before the caller starts the next one.
pub async fn update_guarded(
    path: &Path,
    fallback_directory: &Path,
    run_id: &str,
    status: RunStatus,
    stage: &str,
    rows: Option<i64>,
    error_code: Option<&str>,
    finished_at: Option<&str>,
) -> Result<(), String> {
    if update(path, run_id, status, stage, rows, error_code, finished_at)
        .await
        .is_err()
    {
        let _ = write_recording_failure(fallback_directory, run_id);
        return Err("Macro history could not be recorded; execution stopped".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn emergency_summary_counts_only_record_files_and_never_modifies_them() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        assert_eq!(
            emergency_summary(&missing).unwrap(),
            EmergencySummary {
                count: 0,
                truncated: false,
                latest_modified_utc: None
            }
        );
        write_recording_failure(dir.path(), "run-1").unwrap();
        write_recording_failure(dir.path(), "run-2").unwrap();
        std::fs::write(dir.path().join("unrelated.log"), "secret").unwrap();
        std::fs::create_dir(dir.path().join("macro-recording-failed-dir.log")).unwrap();
        let summary = emergency_summary(dir.path()).unwrap();
        assert_eq!(summary.count, 2);
        assert!(!summary.truncated);
        assert!(chrono::DateTime::parse_from_rfc3339(
            summary.latest_modified_utc.as_deref().unwrap()
        )
        .is_ok());
        assert!(dir.path().join("macro-recording-failed-run-1.log").exists());
        assert!(emergency_summary(&dir.path().join("unrelated.log")).is_err());
    }
    #[tokio::test]
    async fn recent_history_is_bounded_and_contains_only_safe_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite");
        assert!(recent(&path).await.unwrap().is_empty());
        assert!(!path.exists());
        let record = RunRecord {
            run_id: "run1".into(),
            macro_id: "sample".into(),
            macro_hash: vec![3; 32],
            started_at: "2026-11-25T10:00:00Z".into(),
            timezone: "UTC".into(),
        };
        start(&path, &record).await.unwrap();
        update(
            &path,
            "run1",
            RunStatus::Failed,
            "STOPPED",
            None,
            Some("QUERY_FAILED"),
            Some("2026-11-25T10:00:01Z"),
        )
        .await
        .unwrap();
        let entries = recent(&path).await.unwrap();
        assert_eq!(entries.len(), 1);
        let serialized = serde_json::to_string(&entries).unwrap();
        assert!(serialized.contains("QUERY_FAILED"));
        assert!(!serialized.contains("macro_hash"));
        assert!(!serialized.contains("password"));
    }
    #[tokio::test]
    async fn recent_history_uses_insertion_order_when_clock_moves_backwards() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite");
        let mut db = open(&path).await.unwrap();
        for i in 0..202 {
            let timestamp = if i == 0 {
                "2099-01-01T00:00:00Z"
            } else {
                "2026-01-01T00:00:00Z"
            };
            sqlx::query("INSERT INTO macro_run(run_id,macro_id,macro_hash,started_at,timezone,status,stage) VALUES(?,?,?,?,?,?,?)")
                .bind(format!("run-{i}")).bind("m").bind(vec![1u8;32]).bind(timestamp).bind("UTC").bind("running").bind("QUERY")
                .execute(&mut db).await.unwrap();
        }
        drop(db);
        let entries = recent(&path).await.unwrap();
        assert_eq!(entries.len(), 200);
        assert_eq!(entries.first().unwrap().run_id, "run-201");
        assert_eq!(entries.last().unwrap().run_id, "run-2");
        assert!(!entries.iter().any(|entry| entry.run_id == "run-0"));
    }
    #[tokio::test]
    async fn run_ids_are_unique_and_terminal_results_cannot_be_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite");
        let record = RunRecord {
            run_id: "id".into(),
            macro_id: "在庫".into(),
            macro_hash: vec![3; 32],
            started_at: "2026-11-25T10:00:00+09:00".into(),
            timezone: "Asia/Tokyo".into(),
        };
        start(&path, &record).await.unwrap();
        assert!(start(&path, &record).await.is_err());
        assert!(update(
            &path,
            "id",
            RunStatus::Failed,
            "QUERY",
            None,
            Some("password=secret"),
            Some("done")
        )
        .await
        .is_err());
        assert_eq!(
            status(&path, "id").await.unwrap().as_deref(),
            Some("running")
        );
        update(
            &path,
            "id",
            RunStatus::Failed,
            "QUERY",
            None,
            Some("QUERY_FAILED"),
            Some("done"),
        )
        .await
        .unwrap();
        assert!(update(
            &path,
            "id",
            RunStatus::Succeeded,
            "DONE",
            Some(1),
            None,
            Some("done")
        )
        .await
        .is_err());
        assert_eq!(
            status(&path, "id").await.unwrap().as_deref(),
            Some("failed")
        );
    }

    #[test]
    fn emergency_log_rejects_paths_and_does_not_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write_recording_failure(dir.path(), "../outside").is_err());
        write_recording_failure(dir.path(), "run-123").unwrap();
        assert!(write_recording_failure(dir.path(), "run-123").is_err());
        let contents =
            std::fs::read_to_string(dir.path().join("macro-recording-failed-run-123.log")).unwrap();
        assert_eq!(
            contents,
            "Macro execution stopped: history recording failed.\n"
        );
    }

    #[tokio::test]
    async fn recording_failure_remains_an_error_and_writes_the_emergency_record() {
        let dir = tempfile::tempdir().unwrap();
        let fallback = dir.path().join("fallback");
        let record = RunRecord {
            run_id: "run-1".into(),
            macro_id: "m".into(),
            macro_hash: vec![3; 32],
            started_at: "2026-11-25T10:00:00+09:00".into(),
            timezone: "Asia/Tokyo".into(),
        };
        // A directory cannot be opened as the SQLite database.
        assert!(start_guarded(dir.path(), &fallback, &record).await.is_err());
        assert!(fallback.join("macro-recording-failed-run-1.log").is_file());
        let db = dir.path().join("history.sqlite");
        start_guarded(&db, &fallback, &record).await.unwrap();
        assert!(update_guarded(
            dir.path(),
            &fallback,
            "run-1",
            RunStatus::Running,
            "QUERY",
            None,
            None,
            None
        )
        .await
        .is_err());
        assert_eq!(
            status(&db, "run-1").await.unwrap().as_deref(),
            Some("running")
        );
    }
}
