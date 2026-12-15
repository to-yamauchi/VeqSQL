//! Manual macro execution. Only authenticated snapshots enter this runner.
//! Supported database connections use read-only settings and require a least-privilege account.
use crate::{
    config::ConnConfig,
    macro_history::{self, RunRecord, RunStatus},
    QueryResult, Session,
};
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Debug)]
pub struct RunOutput {
    pub run_id: String,
    pub results: Vec<QueryResult>,
    pub comparisons: Vec<crate::macro_comparison::MacroComparison>,
    pub baseline_stopped: bool,
    pub exports: Vec<String>,
}

/// Shared by the editor's dependency check and the execution gate. This is
/// only a driver capability check, not proof that a connection or SQL is safe.
pub fn supports_connection(config: &ConnConfig) -> bool {
    match config.kind {
        crate::DbKind::Sqlite => config.database != ":memory:",
        // This is a configuration gate, not verification of database grants.
        // Review requires a separate read-only account and trusted functions.
        crate::DbKind::Postgres | crate::DbKind::Mysql =>
            config.read_only && (config.host.is_empty() || !config.host.trim().is_empty()) && !config.user.trim().is_empty(),
        crate::DbKind::Mssql => config.read_only && (config.host.is_empty() || !config.host.trim().is_empty())
            && (!config.user.trim().is_empty() || (cfg!(windows) && config.user.is_empty())),
        crate::DbKind::Odbc => {
            // Saved profiles forbid embedded credentials. Recheck at the
            // macro boundary too, including profiles loaded from old files.
            if crate::config::odbc_attributes(&config.odbc_conn_str).iter().any(|(key,_)|
                key.eq_ignore_ascii_case("pwd") || key.eq_ignore_ascii_case("password")) {
                return false;
            }
            #[cfg(feature = "direct-worker")]
            if let Some(access) = crate::direct_db_kind(config) {
                return config.read_only && (access || !config.user.trim().is_empty());
            }
            #[cfg(all(windows, feature = "odbc-worker-experimental"))]
            {
                config.read_only && (crate::drivers::release_is_supported_access(config) ||
                    (crate::drivers::release_is_supported_oracle(config) && !config.user.trim().is_empty()))
            }
            #[cfg(not(all(windows, feature = "odbc-worker-experimental")))]
            { false }
        },
    }
}

/// Use the packaged worker for supported ODBC profiles so a blocked driver
/// can be isolated and terminated without freezing the application process.
async fn open_macro_session(config: ConnConfig) -> crate::Result<Session> {
    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    if config.kind == crate::DbKind::Odbc && crate::direct_db_kind(&config).is_none() {
        if !crate::drivers::release_is_supported_access(&config)
            && !crate::drivers::release_is_supported_oracle(&config) {
            return Err(crate::Error::Config("Unsupported macro ODBC connection".into()));
        }
        let exe = std::env::current_exe().map_err(|_| crate::Error::Connect("Worker location unavailable".into()))?;
        let worker = exe.parent().ok_or_else(|| crate::Error::Connect("Worker location unavailable".into()))?
            .join("VeqSqlOdbcWorker.exe");
        if !worker.is_file() { return Err(crate::Error::Connect("ODBC worker unavailable".into())); }
        return Session::open_experimental_odbc(config, &worker).await;
    }
    Session::open(config).await
}

/// One shared deadline covers every connection in a macro. A connection
/// attempt may own a worker thread, so a timed-out attempt gets a short grace
/// period to finish; if it does not, its outcome is explicitly unconfirmed.
async fn wait_for_connection<F, T, E>(
    opening: F, deadline: std::time::Instant,
    stop: Option<&std::sync::atomic::AtomicBool>, grace: std::time::Duration,
) -> Result<T, &'static str>
where F: std::future::Future<Output = Result<T, E>> {
    if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
        return Err("CANCELLED");
    }
    if std::time::Instant::now() >= deadline { return Err("CONNECT_TIMEOUT"); }
    let timer = async {
        loop {
            if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
                break "CANCELLED";
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() { break "CONNECT_TIMEOUT"; }
            tokio::time::sleep(remaining.min(std::time::Duration::from_millis(50))).await;
        }
    };
    futures_util::pin_mut!(opening, timer);
    match futures_util::future::select(opening, timer).await {
        futures_util::future::Either::Left((result, _)) => {
            if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
                return Err("CANCELLED");
            }
            if std::time::Instant::now() >= deadline { return Err("CONNECT_TIMEOUT"); }
            result.map_err(|_| "CONNECT_FAILED")
        },
        futures_util::future::Either::Right((reason, pending)) => {
            match tokio::time::timeout(grace, pending).await {
                Ok(_) => Err(reason),
                Err(_) => Err("CONNECT_CANCEL_FAILED"),
            }
        }
    }
}

/// Wait for SQLite to acknowledge cancellation before reporting a timeout.
/// Dropping an SQLx future alone does not guarantee its worker has stopped.
#[cfg(test)]
async fn run_query_with_deadline(
    session: &mut Session,
    sql: &str,
    params: &[crate::Param],
    deadline: std::time::Duration,
) -> Result<Vec<crate::error::Result<QueryResult>>, &'static str> {
    run_query_with_cancel(session, sql, params, deadline, None).await
}

// SQL Server ATTENTION is only a request: even a returned result does not
// prove cancellation completed on the server. Bound the wait and report this.
async fn finish_mssql_cancel<F: std::future::Future>(pending: F, grace: std::time::Duration) -> &'static str {
    let _ = tokio::time::timeout(grace, pending).await;
    "QUERY_CANCEL_FAILED"
}

// A finished future is not by itself proof that the database stopped the
// statement: a broken connection may also finish it with an unknown outcome.
fn confirmed_query_completion(outcomes: &[crate::Result<QueryResult>]) -> bool {
    !outcomes.is_empty() && outcomes.iter().all(|outcome| matches!(outcome, Ok(_) | Err(crate::Error::Cancelled)))
}

async fn run_query_with_cancel(
    session: &mut Session,
    sql: &str,
    params: &[crate::Param],
    deadline: std::time::Duration,
    stop: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Vec<crate::error::Result<QueryResult>>, &'static str> {
    // A ready query future can win select() before the timer is polled. Do not
    // submit another statement after cancellation or the deadline has elapsed.
    if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
        return Err("CANCELLED");
    }
    if deadline.is_zero() { return Err("QUERY_TIMEOUT"); }
    let query_deadline = std::time::Instant::now() + deadline;
    #[cfg(feature = "postgres")]
    let pg_cancel = session.postgres_cancellation();
    #[cfg(feature = "mysql")]
    let mysql_cancel = session.mysql_cancellation();
    #[cfg(feature = "odbc-worker-experimental")]
    let worker_terminator = session.experimental_terminator();
    let cancel = match session.cancellation_flag() {
        Some(flag) => flag,
        None => {
            #[cfg(feature = "mysql")]
            if mysql_cancel.is_some() {
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false))
            } else { return Err("QUERY_FAILED"); }
            #[cfg(not(feature = "mysql"))]
            return Err("QUERY_FAILED");
        }
    };
    let is_mssql = session.config.kind == crate::DbKind::Mssql;
    let query = session.run_script(sql, params);
    let timer = async {
        loop {
            if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
                break "CANCELLED";
            }
            let remaining = query_deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                break "QUERY_TIMEOUT";
            }
            tokio::time::sleep(remaining.min(std::time::Duration::from_millis(50))).await;
        }
    };
    futures_util::pin_mut!(query, timer);
    match futures_util::future::select(query, timer).await {
        futures_util::future::Either::Left((result, _)) => {
            // A ready query may win the race even after the stop flag or
            // deadline became effective. Do not hand its result to the macro.
            if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
                return Err("CANCELLED");
            }
            if std::time::Instant::now() >= query_deadline { return Err("QUERY_TIMEOUT"); }
            Ok(result)
        },
        futures_util::future::Either::Right((reason, pending)) => {
            cancel.store(true, std::sync::atomic::Ordering::Release);
            // Network drivers need a protocol-level request in addition to
            // the local flag. Their handles mark the connection uncertain.
            // Never continue this macro if cancellation cannot be confirmed.
            #[cfg(feature = "postgres")]
            if let Some(handle) = pg_cancel {
                if !handle.request().await { return Err("QUERY_CANCEL_FAILED"); }
                return match tokio::time::timeout(std::time::Duration::from_secs(5), pending).await {
                    Ok(outcomes) if confirmed_query_completion(&outcomes) => Err(reason),
                    _ => Err("QUERY_CANCEL_FAILED"),
                };
            }
            #[cfg(feature = "mysql")]
            if let Some(handle) = mysql_cancel {
                if !handle.request().await { return Err("QUERY_CANCEL_FAILED"); }
                return match tokio::time::timeout(std::time::Duration::from_secs(5), pending).await {
                    Ok(outcomes) if confirmed_query_completion(&outcomes) => Err(reason),
                    _ => Err("QUERY_CANCEL_FAILED"),
                };
            }
            #[cfg(feature = "odbc-worker-experimental")]
            if let Some(terminator) = worker_terminator {
                // Give a cooperative worker a short opportunity to stop. If it
                // remains busy, kill only this query's dedicated process and
                // treat the connection as unusable regardless of the outcome.
                let mut pending = pending;
                if let Ok(outcomes) = tokio::time::timeout(std::time::Duration::from_millis(300), &mut pending).await {
                    return if confirmed_query_completion(&outcomes) { Err(reason) } else { Err("QUERY_CANCEL_FAILED") };
                }
                let sent = tokio::task::spawn_blocking(move || terminator.terminate()).await;
                if !matches!(sent, Ok(Ok(true))) { return Err("QUERY_CANCEL_FAILED"); }
                // A kill request and a closed transport do not prove the DB
                // completed cancellation or that the worker has exited.
                let _ = tokio::time::timeout(std::time::Duration::from_secs(5), pending).await;
                return Err("QUERY_CANCEL_FAILED");
            }
            if is_mssql {
                return Err(finish_mssql_cancel(pending, std::time::Duration::from_secs(7)).await);
            }
            // SQLite must acknowledge cancellation before its worker is dropped.
            let _ = pending.await;
            Err(reason)
        }
    }
}

fn safe_sqlite_parameter_syntax(sql: &str) -> bool {
    let masked = crate::sqlutil::mask_sqlite_strings(sql);
    masked == crate::sqlutil::mask_keep_len(sql)
        && !masked.chars().any(|c| matches!(c, '?' | '$' | '@'))
}

/// Parameter discovery and rewrite must interpret strings and identifiers the
/// same way as the target driver. Reject native placeholders and any SQL the
/// common scanner and the dialect-specific scanner mask differently.
fn safe_parameter_syntax(config: &ConnConfig, sql: &str) -> bool {
    use crate::DbKind;
    if config.kind == DbKind::Sqlite { return safe_sqlite_parameter_syntax(sql); }
    let masked = if crate::drivers::uses_access_sql(config) {
        crate::sqlutil::mask_access(sql)
    } else {
        match config.kind {
            DbKind::Postgres => crate::sqlutil::mask_postgres(sql),
            DbKind::Mssql => crate::sqlutil::mask_mssql(sql),
            _ => crate::sqlutil::mask_keep_len(sql),
        }
    };
    if crate::drivers::uses_oracle_sql(config) {
        // The common parameter scanner does not understand Oracle q-quoted
        // literals. Reject them rather than binding text from inside a literal.
        let raw: Vec<char> = sql.chars().collect();
        let visible: Vec<char> = masked.chars().collect();
        if raw.windows(2).zip(visible.windows(2)).any(|(r,m)|
            (r[0] == 'q' || r[0] == 'Q') && m[0] == r[0] && r[1] == '\'') {
            return false;
        }
    }
    masked == crate::sqlutil::mask_keep_len(sql)
        && !masked.chars().any(|c| matches!(c, '?' | '$' | '@'))
}

pub(crate) fn add_timestamp_columns(
    result: &mut QueryResult,
    columns: &[String],
    stamp: &str,
    remaining: usize,
) -> Result<(), &'static str> {
    if columns.is_empty() {
        return Ok(());
    }
    if result
        .columns
        .len()
        .checked_add(columns.len())
        .is_none_or(|n| n > 2_000)
        || columns.iter().any(|name| {
            result
                .columns
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(name))
        })
        || result
            .rows
            .iter()
            .any(|row| row.len() != result.columns.len())
    {
        return Err("RESULT_INCOMPLETE");
    }
    // Account for the new values before allocating them. Keep both the single
    // result and the entire macro under their existing limits.
    let per_row = columns
        .len()
        .checked_mul(std::mem::size_of::<crate::Value>() + stamp.len())
        .ok_or("RESULT_LIMIT")?;
    let extra = per_row
        .checked_mul(result.rows.len())
        .and_then(|n| {
            n.checked_add(
                columns
                    .iter()
                    .map(|c| c.len() + std::mem::size_of::<String>())
                    .sum(),
            )
        })
        .ok_or("RESULT_LIMIT")?;
    let projected = result
        .estimated_bytes()
        .checked_add(extra)
        .ok_or("RESULT_LIMIT")?;
    if projected > crate::types::MAX_RESULT_BYTES || projected > remaining {
        return Err("RESULT_LIMIT");
    }
    result
        .columns
        .try_reserve_exact(columns.len())
        .map_err(|_| "RESULT_LIMIT")?;
    for row in &mut result.rows {
        row.try_reserve_exact(columns.len())
            .map_err(|_| "RESULT_LIMIT")?;
    }
    // Allocators may reserve more than requested; check the actual capacities.
    if result
        .estimated_bytes()
        .checked_add(
            result
                .rows
                .len()
                .saturating_mul(columns.len())
                .saturating_mul(stamp.len()),
        )
        .is_none_or(|n| n > crate::types::MAX_RESULT_BYTES || n > remaining)
    {
        return Err("RESULT_LIMIT");
    }
    result.columns.extend(columns.iter().cloned());
    for row in &mut result.rows {
        for _ in columns {
            row.push(crate::Value::Text(stamp.to_owned()));
        }
    }
    if result.estimated_bytes() > crate::types::MAX_RESULT_BYTES
        || result.estimated_bytes() > remaining
    {
        return Err("RESULT_LIMIT");
    }
    Ok(())
}

/// Record a rejected or overlapping attempt without trusting macro contents.
/// A zero hash is a sentinel meaning the source was not authenticated.
pub async fn record_preflight(
    history: &Path,
    emergency: &Path,
    macro_id: &str,
    code: &'static str,
    skipped: bool,
) -> Result<(), String> {
    record_preflight_for_zone(history, emergency, macro_id, code, skipped, "UTC").await
}

pub async fn record_preflight_for_zone(
    history: &Path,
    emergency: &Path,
    macro_id: &str,
    code: &'static str,
    skipped: bool,
    zone: &str,
) -> Result<(), String> {
    crate::macro_clock::at(zone, chrono::DateTime::UNIX_EPOCH).map_err(str::to_owned)?;
    record_preflight_with_label(history, emergency, macro_id, code, skipped, zone).await
}

/// Used only when the configured zone cannot be read or validated. UTC still
/// describes the timestamp, but no execution zone has been selected.
pub async fn record_preflight_unknown_zone(
    history: &Path,
    emergency: &Path,
    macro_id: &str,
) -> Result<(), String> {
    record_preflight_with_label(
        history,
        emergency,
        macro_id,
        "APPROVAL_UNAVAILABLE",
        false,
        "UNKNOWN",
    )
    .await
}

async fn record_preflight_with_label(
    history: &Path,
    emergency: &Path,
    macro_id: &str,
    code: &'static str,
    skipped: bool,
    zone: &str,
) -> Result<(), String> {
    if macro_id.is_empty()
        || macro_id.len() > 256
        || macro_id.chars().any(char::is_control)
        || !matches!(
            code,
            "NOT_APPROVED"
                | "CHANGED_SINCE_APPROVAL"
                | "KEY_UNAVAILABLE"
                | "APPROVAL_UNAVAILABLE"
                | "PATH_MISMATCH"
                | "ALREADY_RUNNING"
                | "LOCK_UNAVAILABLE"
                | "UNSUPPORTED_CONNECTION"
                | "MISSED_SCHEDULE"
        )
    {
        return Err("Invalid macro attempt".into());
    }
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| "Cannot create macro run ID")?;
    let run_id: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let timestamp = chrono::Utc::now().to_rfc3339();
    let record = RunRecord {
        run_id: run_id.clone(),
        macro_id: macro_id.into(),
        macro_hash: vec![0; 32],
        started_at: timestamp.clone(),
        timezone: zone.into(),
    };
    macro_history::start_guarded(history, emergency, &record).await?;
    macro_history::update_guarded(
        history,
        emergency,
        &run_id,
        if skipped {
            RunStatus::Skipped
        } else {
            RunStatus::Failed
        },
        "REJECTED",
        None,
        Some(code),
        Some(&timestamp),
    )
    .await
}

/// Never accept an already-resolved structure from the caller: resolve and
/// authenticate the exact macro, query and connection snapshot here.
pub async fn run(
    registry: &Path,
    query_store: &Path,
    history: &Path,
    emergency: &Path,
    saved: &Path,
    macro_id: &str,
    expected_path: &Path,
    key: &[u8],
    connections: &[ConnConfig],
) -> Result<RunOutput, String> {
    run_for_zone(
        registry,
        query_store,
        history,
        emergency,
        saved,
        macro_id,
        expected_path,
        key,
        connections,
        "UTC",
    )
    .await
}

pub async fn run_for_zone(
    registry: &Path,
    query_store: &Path,
    history: &Path,
    emergency: &Path,
    saved: &Path,
    macro_id: &str,
    expected_path: &Path,
    key: &[u8],
    connections: &[ConnConfig],
    zone: &str,
) -> Result<RunOutput, String> {
    run_inner(
        registry,
        query_store,
        history,
        emergency,
        saved,
        macro_id,
        expected_path,
        key,
        connections,
        zone,
        None,
        None,
        None,
    )
    .await
}

/// Manual execution with a per-run cancellation flag. The caller owns the flag
/// and must keep it distinct from any other concurrently running macro.
pub async fn run_for_zone_with_cancel(
    registry: &Path,
    query_store: &Path,
    history: &Path,
    emergency: &Path,
    saved: &Path,
    macro_id: &str,
    expected_path: &Path,
    key: &[u8],
    connections: &[ConnConfig],
    zone: &str,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<RunOutput, String> {
    run_inner(
        registry,
        query_store,
        history,
        emergency,
        saved,
        macro_id,
        expected_path,
        key,
        connections,
        zone,
        None,
        Some(stop),
        None,
    )
    .await
}

/// Scheduled execution must match the approval reviewed when the task was registered.
pub async fn run_scheduled_for_zone(
    registry: &Path,
    query_store: &Path,
    history: &Path,
    emergency: &Path,
    saved: &Path,
    macro_id: &str,
    expected_path: &Path,
    key: &[u8],
    connections: &[ConnConfig],
    zone: &str,
    expected_tag: &[u8],
) -> Result<RunOutput, String> {
    run_inner(
        registry,
        query_store,
        history,
        emergency,
        saved,
        macro_id,
        expected_path,
        key,
        connections,
        zone,
        Some(expected_tag),
        None,
        None,
    )
    .await
}

/// Scheduled cancellation retains the task's approval-tag verification.
pub async fn run_scheduled_for_zone_with_cancel(
    registry: &Path,
    query_store: &Path,
    history: &Path,
    emergency: &Path,
    saved: &Path,
    macro_id: &str,
    expected_path: &Path,
    key: &[u8],
    connections: &[ConnConfig],
    zone: &str,
    expected_tag: &[u8],
    stop: &std::sync::atomic::AtomicBool,
) -> Result<RunOutput, String> {
    run_inner(
        registry,
        query_store,
        history,
        emergency,
        saved,
        macro_id,
        expected_path,
        key,
        connections,
        zone,
        Some(expected_tag),
        Some(stop),
        None,
    )
    .await
}

/// Debugging uses the same authenticated, read-only execution path as a normal run.
pub async fn run_for_zone_debug(
    registry: &Path,
    query_store: &Path,
    history: &Path,
    emergency: &Path,
    saved: &Path,
    macro_id: &str,
    expected_path: &Path,
    key: &[u8],
    connections: &[ConnConfig],
    zone: &str,
    stop: &std::sync::atomic::AtomicBool,
    endpoint: &mut crate::macro_debug::DebugEndpoint,
) -> Result<RunOutput, String> {
    let result = run_inner(
        registry,
        query_store,
        history,
        emergency,
        saved,
        macro_id,
        expected_path,
        key,
        connections,
        zone,
        None,
        Some(stop),
        Some(endpoint),
    )
    .await;
    endpoint.finish();
    result
}

async fn run_inner(
    registry: &Path,
    query_store: &Path,
    history: &Path,
    emergency: &Path,
    saved: &Path,
    macro_id: &str,
    expected_path: &Path,
    key: &[u8],
    connections: &[ConnConfig],
    zone: &str,
    expected_tag: Option<&[u8]>,
    stop: Option<&std::sync::atomic::AtomicBool>,
    mut debug: Option<&mut crate::macro_debug::DebugEndpoint>,
) -> Result<RunOutput, String> {
    if crate::macro_clock::at(zone, chrono::DateTime::UNIX_EPOCH).is_err() {
        record_preflight_unknown_zone(history, emergency, macro_id).await?;
        return Err("Invalid macro time zone".into());
    }
    let lock_registry = registry.to_owned();
    let lock_id = macro_id.to_owned();
    let lock = tokio::task::spawn_blocking(move || {
        crate::macro_run_lock::acquire(&lock_registry, &lock_id)
    })
    .await
    .unwrap_or(Err(crate::macro_run_lock::LockError::Unavailable));
    let _lock = match lock {
        Ok(lock) => lock,
        Err(crate::macro_run_lock::LockError::Busy) => {
            record_preflight_for_zone(history, emergency, macro_id, "ALREADY_RUNNING", true, zone)
                .await?;
            return Err("Macro is already running".into());
        }
        Err(crate::macro_run_lock::LockError::Unavailable) => {
            record_preflight_for_zone(
                history,
                emergency,
                macro_id,
                "LOCK_UNAVAILABLE",
                false,
                zone,
            )
            .await?;
            return Err("Cannot check macro execution lock".into());
        }
    };
    if key.len() != 32 {
        record_preflight_for_zone(history, emergency, macro_id, "KEY_UNAVAILABLE", false, zone)
            .await?;
        return Err("Macro approval key is unavailable".into());
    }
    let verified = match crate::macro_execution::resolve_verified_for_zone(
        registry,
        query_store,
        macro_id,
        key,
        connections,
        zone,
    )
    .await
    {
        Ok(verified) => verified,
        Err(error) => {
            let code = match error.as_str() {
                "Macro is not approved" => "NOT_APPROVED",
                "Macro or its dependencies changed; approve it again" => "CHANGED_SINCE_APPROVAL",
                _ => "APPROVAL_UNAVAILABLE",
            };
            record_preflight_for_zone(history, emergency, macro_id, code, false, zone).await?;
            return Err(error);
        }
    };
    if expected_tag.is_some_and(|tag| tag != verified.approval_tag) {
        record_preflight_for_zone(
            history,
            emergency,
            macro_id,
            "CHANGED_SINCE_APPROVAL",
            false,
            zone,
        )
        .await?;
        return Err("Task approval changed; review the schedule again".into());
    }
    if Path::new(&verified.registration_path) != expected_path {
        record_preflight_for_zone(history, emergency, macro_id, "PATH_MISMATCH", false, zone)
            .await?;
        return Err("The selected file is not the registered macro".into());
    }
    if !supports_connection(&verified.connection)
        || verified.query_connections.iter().any(|c| !supports_connection(c)) {
        record_preflight_for_zone(
            history,
            emergency,
            macro_id,
            "UNSUPPORTED_CONNECTION",
            false,
            zone,
        )
        .await?;
        return Err("This macro connection is not supported yet".into());
    }
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| "Cannot create macro run ID")?;
    let run_id: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let record = RunRecord {
        run_id: run_id.clone(),
        macro_id: macro_id.to_owned(),
        macro_hash: Sha256::digest(&verified.macro_bytes).to_vec(),
        started_at: chrono::Utc::now().to_rfc3339(),
        timezone: verified.time_zone.clone(),
    };
    macro_history::start_guarded(history, emergency, &record).await?;
    let execution_deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    let work = async {
        // Resolve unbound queries to the approved default before this point.
        // Do not open an otherwise unused default connection: every query may
        // have explicitly selected a different approved connection.
        let mut sessions = Vec::new();
        let mut session_ids = Vec::new();
        let mut query_sessions = Vec::with_capacity(verified.query_connections.len());
        for config in &verified.query_connections {
            let index = if let Some(index) = session_ids.iter().position(|id| id == &config.id) {
                index
            } else {
                let mut config = config.clone();
                config.read_only = true;
                let id = config.id.clone();
                let session = wait_for_connection(open_macro_session(config), execution_deadline, stop,
                    std::time::Duration::from_secs(5)).await?;
                sessions.push(session);
                session_ids.push(id);
                sessions.len() - 1
            };
            query_sessions.push(index);
        }
        // Validate the entire script before issuing its first query.
        if verified.queries.len() != verified.definition.destinations.len()
            || verified.queries.len() != verified.definition.parameters.len()
            || verified.queries.len() != verified.definition.added_now_columns.len()
        {
            return Err("INVALID_MACRO");
        }
        let instant = chrono::Utc::now();
        let clock =
            crate::macro_clock::at(&verified.time_zone, instant).map_err(|_| "INVALID_MACRO")?;
        let mut bindings = Vec::new();
        for (index, (query, declared)) in verified
            .queries
            .iter()
            .zip(&verified.definition.parameters)
            .enumerate()
        {
            sessions[*query_sessions.get(index).ok_or("INVALID_MACRO")?]
                .comparison_select(&query.sql)
                .map_err(|_| "UNSAFE_QUERY")?;
            // The common parameter rewriter assumes backslash escapes. Refuse
            // ambiguous strings and every native SQLite placeholder syntax.
            if !safe_parameter_syntax(&sessions[*query_sessions.get(index).ok_or("INVALID_MACRO")?].config, &query.sql) {
                return Err("PARAMETER_MISMATCH");
            }
            let required = crate::sqlutil::find_params(&query.sql);
            let matches = if let Some(program) = &verified.definition.v2 {
                let params = program.parameters.get(index).ok_or("INVALID_MACRO")?;
                required.len() == params.len()
                    && required
                        .iter()
                        .all(|name| params.iter().any(|p| &p.name == name))
            } else {
                required.len() == declared.len()
                    && required
                        .iter()
                        .all(|name| declared.iter().any(|p| &p.name == name))
            };
            if !matches {
                return Err("PARAMETER_MISMATCH");
            }
            let values = declared
                .iter()
                .map(|param| {
                    use crate::macro_language::MacroValue;
                    use crate::types::ParamType;
                    let (ty, value) = match &param.value {
                        MacroValue::Text(value) => (ParamType::Text, value.clone()),
                        MacroValue::Integer(value) => (ParamType::Int, value.to_string()),
                        MacroValue::Date(value) => (ParamType::Date, value.clone()),
                        MacroValue::Today => (ParamType::Date, clock.today.clone()),
                        MacroValue::Now => (ParamType::Datetime, clock.now.clone()),
                    };
                    crate::Param {
                        name: param.name.clone(),
                        ty,
                        value: Some(value),
                    }
                })
                .collect::<Vec<_>>();
            bindings.push(values);
        }
        if let Some(program) = &verified.definition.v2 {
            let mut interpreter = crate::macro_v2_runtime::Runtime::new(program);
            interpreter.set_clock(&clock).map_err(|_| "INVALID_MACRO")?;
            if let Some(debug) = debug.as_deref_mut() {
                debug.start(&mut interpreter);
            }
            let mut output = Vec::new();
            let mut output_by_variable = std::collections::HashMap::<String, usize>::new();
            let mut exports = Vec::new();
            let mut comparisons = Vec::new();
            let mut baseline_stopped = false;
            let mut output_bytes = 0usize;
            let mut deadline = execution_deadline;
            loop {
                if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
                    return Err("CANCELLED");
                }
                if std::time::Instant::now() >= deadline {
                    return Err("MACRO_TIMEOUT");
                }
                let action = match interpreter.next() {
                    Ok(action) => action,
                    Err(error) => {
                        let message = format!(
                            "Macro evaluation failed on line {}: {}",
                            error.line, error.message
                        );
                        macro_history::append_event_guarded(history, emergency, &run_id, &message)
                            .await
                            .map_err(|_| "HISTORY_FAILED")?;
                        return Err("V2_EVALUATION_FAILED");
                    }
                };
                match action {
                    crate::macro_v2_runtime::Action::Paused(line) => {
                        let paused = debug
                            .as_deref_mut()
                            .ok_or("INVALID_MACRO")?
                            .pause(line, &mut interpreter, stop)
                            .await?;
                        deadline = deadline.checked_add(paused).ok_or("DEBUG_TIMEOUT")?;
                    }
                    crate::macro_v2_runtime::Action::Yield => tokio::task::yield_now().await,
                    crate::macro_v2_runtime::Action::Done => break,
                    action => {
                    let action_result: Result<bool, &'static str> = async {
                    match action {
                    crate::macro_v2_runtime::Action::Command(variable, command) => {
                        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                        let worker_cancel = cancel.clone();
                        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                        let worker = tokio::task::spawn_blocking(move || crate::macro_command::run(&command, &worker_cancel, remaining));
                        while !worker.is_finished() {
                            if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
                                cancel.store(true, std::sync::atomic::Ordering::Release);
                            }
                            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                        }
                        let result = worker.await.map_err(|_| "COMMAND_FAILED")?;
                        match result {
                            Ok(result) => {
                                let success = result.code == 0;
                                interpreter.command_result(variable, result);
                                if !success { return Err("COMMAND_EXIT_NONZERO"); }
                            }
                            Err("CANCELLED") => return Err("CANCELLED"),
                            Err(error) => return Err(error),
                        }
                    }
                    crate::macro_v2_runtime::Action::Log(message) => {
                        macro_history::append_event_guarded(history, emergency, &run_id, &message)
                            .await
                            .map_err(|_| "HISTORY_FAILED")?;
                    }
                    crate::macro_v2_runtime::Action::ExportExcel(path, array) => {
                        let target = crate::macro_export::resolved_path(&path, instant, &run_id)
                            .map_err(|_| "EXPORT_FAILED")?;
                        let result = interpreter.array(&array).ok_or("EXPORT_FAILED")?.clone();
                        macro_history::update_guarded(
                            history,
                            emergency,
                            &run_id,
                            RunStatus::Running,
                            "EXPORT",
                            None,
                            None,
                            None,
                        )
                        .await
                        .map_err(|_| "HISTORY_FAILED")?;
                        let encoding = tokio::task::spawn_blocking(move || {
                            crate::macro_export::encode(result)
                        });
                        let remaining =
                            deadline.saturating_duration_since(std::time::Instant::now());
                        let bytes = tokio::time::timeout(remaining, encoding)
                            .await
                            .map_err(|_| "EXPORT_TIMEOUT")?
                            .map_err(|_| "EXPORT_FAILED")?
                            .map_err(|_| "EXPORT_FAILED")?;
                        if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
                        {
                            return Err("CANCELLED");
                        }
                        let target_copy = target.clone();
                        tokio::task::spawn_blocking(move || {
                            crate::macro_export::create_new(&target_copy, &bytes)
                        })
                        .await
                        .map_err(|_| "EXPORT_FAILED")?
                        .map_err(|_| "EXPORT_FAILED")?;
                        exports.push(target.to_str().ok_or("EXPORT_FAILED")?.to_owned());
                    }
                    crate::macro_v2_runtime::Action::Import(step, variable) => {
                        let destination = match &step {
                            crate::macro_language::MacroStep::ImportCsv { destination, .. }
                            | crate::macro_language::MacroStep::ImportExcel { destination, .. } => destination.clone(),
                            _ => return Err("INVALID_MACRO"),
                        };
                        macro_history::update_guarded(history, emergency, &run_id, RunStatus::Running, "IMPORT", None, None, None)
                            .await.map_err(|_| "HISTORY_FAILED")?;
                        let task = tokio::task::spawn_blocking(move || match step {
                            crate::macro_language::MacroStep::ImportCsv { path, encoding, delimiter, headers, types, .. } =>
                                crate::macro_import::read_csv_spec(Path::new(&path), &encoding, delimiter, headers, &types),
                            crate::macro_language::MacroStep::ImportExcel { path, sheet, range, headers, types, .. } =>
                                crate::macro_import::read_xlsx_spec(Path::new(&path), &sheet, &range, headers, &types),
                            _ => unreachable!(),
                        });
                        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                        let result = tokio::time::timeout(remaining, task).await.map_err(|_| "IMPORT_TIMEOUT")?
                            .map_err(|_| "IMPORT_FAILED")?.map_err(|_| "IMPORT_FAILED")?;
                        let new_output_bytes = output_bytes.checked_add(result.estimated_bytes()).ok_or("RESULT_LIMIT")?;
                        if new_output_bytes > crate::types::MAX_SCRIPT_RESULT_BYTES { return Err("RESULT_LIMIT"); }
                        if let Some(name) = &variable { interpreter.validate_import(name, &result).map_err(|_| "IMPORT_FAILED")?; }
                        if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) { return Err("CANCELLED"); }
                        macro_history::update_guarded(history, emergency, &run_id, RunStatus::Running, "SAVE", None, None, None)
                            .await.map_err(|_| "HISTORY_FAILED")?;
                        crate::saved_results::replace_macro_result(saved, &destination, &result).await.map_err(|_| "SAVE_FAILED")?;
                        if let Some(name) = variable { interpreter.supply_import(name, result.clone()).map_err(|_| "IMPORT_FAILED")?; }
                        output_bytes = new_output_bytes;
                        output.push(result);
                    }
                    crate::macro_v2_runtime::Action::Save(array, table) => {
                        let result = interpreter.array(&array).ok_or("SAVE_FAILED")?;
                        let index = interpreter.query_index(&array).ok_or("SAVE_FAILED")?;
                        let query = verified.queries.get(index).ok_or("INVALID_MACRO")?;
                        let output_index = *output_by_variable.get(&array).ok_or("SAVE_FAILED")?;
                        let old_bytes = output.get(output_index).ok_or("SAVE_FAILED")?.estimated_bytes();
                        let updated_bytes = output_bytes.saturating_sub(old_bytes).checked_add(result.estimated_bytes()).ok_or("RESULT_LIMIT")?;
                        if updated_bytes > crate::types::MAX_SCRIPT_RESULT_BYTES { return Err("RESULT_LIMIT"); }
                        macro_history::update_guarded(
                            history,
                            emergency,
                            &run_id,
                            RunStatus::Running,
                            "SAVE",
                            None,
                            None,
                            None,
                        )
                        .await
                        .map_err(|_| "HISTORY_FAILED")?;
                        crate::saved_results::append_macro_run(
                            saved, &table, &run_id, result, &query.sql,
                        )
                        .await
                        .map_err(|_| "SAVE_FAILED")?;
                        output[output_index] = result.clone();
                        output_bytes = updated_bytes;
                    }
                    crate::macro_v2_runtime::Action::Compare(table, keys) => {
                        macro_history::update_guarded(
                            history,
                            emergency,
                            &run_id,
                            RunStatus::Running,
                            "COMPARE",
                            None,
                            None,
                            None,
                        )
                        .await
                        .map_err(|_| "HISTORY_FAILED")?;
                        let remaining =
                            deadline.saturating_duration_since(std::time::Instant::now());
                        let comparison = tokio::time::timeout(
                            remaining,
                            crate::macro_comparison::compare_previous(
                                saved, history, macro_id, &table, &run_id, &keys,
                            ),
                        )
                        .await
                        .map_err(|_| "COMPARE_TIMEOUT")?
                        .map_err(|_| "COMPARE_FAILED")?;
                        let count = comparison.differences();
                        comparisons.push(comparison);
                        if let Some(count) = count {
                            interpreter
                                .set_differences(count)
                                .map_err(|_| "RESULT_LIMIT")?;
                        } else {
                            baseline_stopped = true;
                            return Ok(true);
                        }
                    }
                    crate::macro_v2_runtime::Action::Query(index) => {
                        let variable = interpreter.pending_query_variable().ok_or("INVALID_MACRO")?.to_owned();
                        let query = verified.queries.get(index).ok_or("INVALID_MACRO")?;
                        let declarations = program.parameters.get(index).ok_or("INVALID_MACRO")?;
                        let params = interpreter
                            .bind(declarations)
                            .map_err(|_| "PARAMETER_MISMATCH")?;
                        macro_history::update_guarded(
                            history,
                            emergency,
                            &run_id,
                            RunStatus::Running,
                            "QUERY",
                            None,
                            None,
                            None,
                        )
                        .await
                        .map_err(|_| "HISTORY_FAILED")?;
                        let remaining =
                            deadline.saturating_duration_since(std::time::Instant::now());
                        let mut outcomes = run_query_with_cancel(
                            &mut sessions[*query_sessions.get(index).ok_or("INVALID_MACRO")?],
                            &query.sql,
                            &params,
                            remaining,
                            stop,
                        )
                        .await?;
                        if outcomes.len() != 1 {
                            return Err("QUERY_FAILED");
                        }
                        let result = outcomes.remove(0).map_err(|_| "QUERY_FAILED")?;
                        if result.truncated { return Err("RESULT_INCOMPLETE"); }
                        output_bytes = output_bytes
                            .checked_add(result.estimated_bytes())
                            .ok_or("RESULT_LIMIT")?;
                        // Both the interpreter and output hold results. Account for both copies.
                        if output_bytes > crate::types::MAX_SCRIPT_RESULT_BYTES / 2 {
                            return Err("RESULT_LIMIT");
                        }
                        interpreter
                            .supply_query(result.clone())
                            .map_err(|_| "V2_EVALUATION_FAILED")?;
                        output_by_variable.insert(variable, output.len());
                        output.push(result);
                    }
                    _ => return Err("INVALID_MACRO"),
                    }
                    Ok(false)
                    }.await;
                    match action_result {
                        Ok(true) => break,
                        Ok(false) => {},
                        Err(error) if matches!(error, "QUERY_FAILED" | "PARAMETER_MISMATCH" | "SAVE_FAILED" | "COMPARE_FAILED" | "EXPORT_FAILED" | "IMPORT_FAILED" | "COMMAND_FAILED" | "COMMAND_INVALID" | "COMMAND_EXIT_NONZERO" | "COMMAND_OUTPUT_LIMIT") && interpreter.catch_error(error) => {
                            macro_history::append_event_guarded(history, emergency, &run_id, &format!("Handled error: {error}"))
                                .await.map_err(|_| "HISTORY_FAILED")?;
                        },
                        Err(error) => return Err(error),
                    }
                    }
                }
            }
            return Ok((output, comparisons, baseline_stopped, exports));
        }
        let mut results: Vec<QueryResult> = Vec::new();
        let mut comparisons: Vec<crate::macro_comparison::MacroComparison> = Vec::new();
        let mut exports = Vec::new();
        let mut branch: Option<bool> = None;
        let mut baseline_stopped = false;
        let mut bytes = 0usize;
        let mut legacy_step = true;
        if let Some(debug) = debug.as_deref_mut() {
            debug.start_legacy();
        }
        if verified.definition.step_lines.len() != verified.definition.steps.len() {
            return Err("INVALID_MACRO");
        }
        for (step, line) in verified
            .definition
            .steps
            .iter()
            .zip(&verified.definition.step_lines)
        {
            if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
                return Err("CANCELLED");
            }
            if let Some(debug) = debug.as_deref_mut() {
                let visible = branch != Some(false)
                    || matches!(
                        step,
                        crate::macro_language::MacroStep::Else
                            | crate::macro_language::MacroStep::EndIf
                    );
                if visible && (legacy_step || debug.has_breakpoint(*line)) {
                    let (_, step_mode) = debug
                        .pause_with(
                            *line,
                            |name| match name {
                                "result" => results
                                    .last()
                                    .map(crate::macro_debug::table_view)
                                    .ok_or("unknown variable"),
                                "differences" => comparisons
                                    .last()
                                    .and_then(|value| value.differences())
                                    .map(|value| crate::macro_debug::DebugValue::Scalar {
                                        value: value.to_string(),
                                    })
                                    .ok_or("unknown variable"),
                                _ => Err("unknown variable"),
                            },
                            stop,
                        )
                        .await?;
                    legacy_step = step_mode;
                }
            }
            match step {
                crate::macro_language::MacroStep::IfDifferences { operator, value } => {
                    if branch.is_some() {
                        return Err("INVALID_MACRO");
                    }
                    let count = comparisons.last().ok_or("INVALID_MACRO")?.differences();
                    let Some(count) = count else {
                        baseline_stopped = true;
                        break;
                    };
                    let count = u64::try_from(count).map_err(|_| "RESULT_LIMIT")?;
                    branch = Some(match operator {
                        crate::macro_language::ComparisonOperator::Equal => count == *value,
                        crate::macro_language::ComparisonOperator::NotEqual => count != *value,
                        crate::macro_language::ComparisonOperator::Greater => count > *value,
                        crate::macro_language::ComparisonOperator::Less => count < *value,
                    });
                    continue;
                }
                crate::macro_language::MacroStep::Else => {
                    branch = Some(!branch.ok_or("INVALID_MACRO")?);
                    continue;
                }
                crate::macro_language::MacroStep::EndIf => {
                    if branch.take().is_none() {
                        return Err("INVALID_MACRO");
                    }
                    continue;
                }
                _ => {}
            }
            if branch == Some(false) {
                continue;
            }
            if let crate::macro_language::MacroStep::ExportExcel { path } = step {
                let target = crate::macro_export::resolved_path(path, instant, &run_id)
                    .map_err(|_| "EXPORT_FAILED")?;
                let result: QueryResult = results.last().ok_or("EXPORT_FAILED")?.clone();
                macro_history::update_guarded(
                    history,
                    emergency,
                    &run_id,
                    RunStatus::Running,
                    "EXPORT",
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|_| "HISTORY_FAILED")?;
                // Timed-out encoding may continue on its worker, but it cannot create a file.
                let encoding =
                    tokio::task::spawn_blocking(move || crate::macro_export::encode(result));
                let bytes = tokio::time::timeout(std::time::Duration::from_secs(120), encoding)
                    .await
                    .map_err(|_| "EXPORT_TIMEOUT")?
                    .map_err(|_| "EXPORT_FAILED")?
                    .map_err(|_| "EXPORT_FAILED")?;
                let target_copy = target.clone();
                // Await file creation to completion; a timed-out background write could
                // otherwise create output after the runner reported failure.
                tokio::task::spawn_blocking(move || {
                    crate::macro_export::create_new(&target_copy, &bytes)
                })
                .await
                .map_err(|_| "EXPORT_FAILED")?
                .map_err(|_| "EXPORT_FAILED")?;
                exports.push(target.to_str().ok_or("EXPORT_FAILED")?.to_owned());
                continue;
            }
            if let crate::macro_language::MacroStep::Log { message } = step {
                macro_history::update_guarded(
                    history,
                    emergency,
                    &run_id,
                    RunStatus::Running,
                    "LOG",
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|_| "HISTORY_FAILED")?;
                macro_history::append_event_guarded(history, emergency, &run_id, message)
                    .await
                    .map_err(|_| "HISTORY_FAILED")?;
                continue;
            }
            if let crate::macro_language::MacroStep::Compare { table, keys } = step {
                macro_history::update_guarded(
                    history,
                    emergency,
                    &run_id,
                    RunStatus::Running,
                    "COMPARE",
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|_| "HISTORY_FAILED")?;
                let comparison = tokio::time::timeout(
                    std::time::Duration::from_secs(120),
                    crate::macro_comparison::compare_previous(
                        saved, history, macro_id, table, &run_id, keys,
                    ),
                )
                .await
                .map_err(|_| "COMPARE_TIMEOUT")?
                .map_err(|_| "COMPARE_FAILED")?;
                comparisons.push(comparison);
                continue;
            }
            if let crate::macro_language::MacroStep::ImportCsv { destination, .. }
            | crate::macro_language::MacroStep::ImportExcel { destination, .. } = step
            {
                macro_history::update_guarded(
                    history,
                    emergency,
                    &run_id,
                    RunStatus::Running,
                    "IMPORT",
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|_| "HISTORY_FAILED")?;
                let step = step.clone();
                let task = tokio::task::spawn_blocking(move || match step {
                    crate::macro_language::MacroStep::ImportCsv {
                        path,
                        encoding,
                        delimiter,
                        headers,
                        types,
                        ..
                    } => crate::macro_import::read_csv_spec(
                        Path::new(&path),
                        &encoding,
                        delimiter,
                        headers,
                        &types,
                    ),
                    crate::macro_language::MacroStep::ImportExcel {
                        path,
                        sheet,
                        range,
                        headers,
                        types,
                        ..
                    } => crate::macro_import::read_xlsx_spec(
                        Path::new(&path),
                        &sheet,
                        &range,
                        headers,
                        &types,
                    ),
                    _ => unreachable!(),
                });
                let result = tokio::time::timeout(std::time::Duration::from_secs(120), task)
                    .await
                    .map_err(|_| "IMPORT_TIMEOUT")?
                    .map_err(|_| "IMPORT_FAILED")?
                    .map_err(|_| "IMPORT_FAILED")?;
                bytes = bytes
                    .checked_add(result.estimated_bytes())
                    .ok_or("RESULT_LIMIT")?;
                if bytes > crate::types::MAX_SCRIPT_RESULT_BYTES {
                    return Err("RESULT_LIMIT");
                }
                macro_history::update_guarded(
                    history,
                    emergency,
                    &run_id,
                    RunStatus::Running,
                    "SAVE",
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|_| "HISTORY_FAILED")?;
                crate::saved_results::replace_macro_result(saved, destination, &result)
                    .await
                    .map_err(|_| "SAVE_FAILED")?;
                results.push(result);
                continue;
            }
            let crate::macro_language::MacroStep::Query { index } = step else {
                return Err("INVALID_MACRO");
            };
            let query = verified.queries.get(*index).ok_or("INVALID_MACRO")?;
            let destination = verified
                .definition
                .destinations
                .get(*index)
                .ok_or("INVALID_MACRO")?;
            let params = bindings.get(*index).ok_or("INVALID_MACRO")?;
            macro_history::update_guarded(
                history,
                emergency,
                &run_id,
                RunStatus::Running,
                "QUERY",
                None,
                None,
                None,
            )
            .await
            .map_err(|_| "HISTORY_FAILED")?;
            let mut outcomes = run_query_with_cancel(
                &mut sessions[*query_sessions.get(*index).ok_or("INVALID_MACRO")?],
                &query.sql,
                params,
                std::time::Duration::from_secs(120),
                stop,
            )
            .await?;
            if outcomes.len() != 1 {
                return Err("QUERY_FAILED");
            }
            let mut result = outcomes.remove(0).map_err(|_| "QUERY_FAILED")?;
            if result.truncated {
                return Err("RESULT_INCOMPLETE");
            }
            let added = verified
                .definition
                .added_now_columns
                .get(*index)
                .ok_or("INVALID_MACRO")?;
            add_timestamp_columns(
                &mut result,
                added,
                &clock.now,
                crate::types::MAX_SCRIPT_RESULT_BYTES.saturating_sub(bytes),
            )?;
            bytes = bytes
                .checked_add(result.estimated_bytes())
                .ok_or("RESULT_LIMIT")?;
            if bytes > crate::types::MAX_SCRIPT_RESULT_BYTES {
                return Err("RESULT_LIMIT");
            }
            if let Some(destination) = destination {
                macro_history::update_guarded(
                    history,
                    emergency,
                    &run_id,
                    RunStatus::Running,
                    "SAVE",
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|_| "HISTORY_FAILED")?;
                crate::saved_results::append_macro_run(
                    saved,
                    destination,
                    &run_id,
                    &result,
                    &query.sql,
                )
                .await
                .map_err(|_| "SAVE_FAILED")?;
            }
            results.push(result);
        }
        Ok((results, comparisons, baseline_stopped, exports))
    }
    .await;
    let finished_instant = chrono::Utc::now();
    let finished = finished_instant.to_rfc3339();
    match work {
        Ok((results, comparisons, baseline_stopped, exports)) => {
            let count = results
                .iter()
                .try_fold(0i64, |n, result| {
                    n.checked_add(i64::try_from(result.rows.len()).ok()?)
                })
                .ok_or("Macro result count exceeded the supported limit")?;
            let (status, stage) = if baseline_stopped {
                (RunStatus::Skipped, "BASELINE")
            } else {
                (RunStatus::Succeeded, "DONE")
            };
            macro_history::update_guarded(
                history,
                emergency,
                &run_id,
                status,
                stage,
                Some(count),
                None,
                Some(&finished),
            )
            .await?;
            Ok(RunOutput {
                run_id,
                results,
                comparisons,
                baseline_stopped,
                exports,
            })
        }
        Err(code) => {
            if let Some(path) = verified.definition.error_log_path.as_ref() {
                let path = path.clone();
                let run = run_id.clone();
                // Wait for the append to finish: do not report a timeout while a
                // detached writer can still modify the approved file later.
                let written = tokio::task::spawn_blocking(move || {
                    crate::macro_external_log::append(&path, &run, code, finished_instant)
                })
                .await
                .is_ok_and(|result| result.is_ok());
                if !written {
                    if code == "HISTORY_FAILED" {
                        return Err("Macro history and external error log could not be recorded; execution stopped".into());
                    }
                    macro_history::append_event_guarded(
                        history,
                        emergency,
                        &run_id,
                        &format!("Original failure: {code}"),
                    )
                    .await?;
                    macro_history::update_guarded(
                        history,
                        emergency,
                        &run_id,
                        RunStatus::Failed,
                        "STOPPED",
                        None,
                        Some("EXTERNAL_LOG_FAILED"),
                        Some(&finished),
                    )
                    .await?;
                    return Err("Macro execution stopped (EXTERNAL_LOG_FAILED)".into());
                }
            }
            if code == "HISTORY_FAILED" {
                return Err("Macro history could not be recorded; execution stopped".into());
            }
            macro_history::update_guarded(
                history,
                emergency,
                &run_id,
                RunStatus::Failed,
                "STOPPED",
                None,
                Some(code),
                Some(&finished),
            )
            .await?;
            Err(format!("Macro execution stopped ({code})"))
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(all(windows, any(feature = "odbc-worker-experimental", feature = "direct-worker")))]
    async fn assert_bound_access_works_without_unused_default(root: &std::path::Path, access: &crate::ConnConfig) {
        let missing=root.join("unused-default.sqlite");
        let unused:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"unused","name":"unused","kind":"sqlite","database":missing.to_str().unwrap()})).unwrap();
        let connections=[unused,access.clone()]; let key=[19;32];
        let registry=root.join("bound-registry.sqlite");let queries=root.join("bound-queries.sqlite");
        let history=root.join("bound-history.sqlite");let saved=root.join("bound-saved.sqlite");let file=root.join("bound.vqm");
        let sql="SELECT COUNT(*) AS n FROM Customers";
        std::fs::write(&file,"veqsql-macro 2\nmacro \"bound\"\nuse connection \"unused\"\nrows = query \"remote\"\n").unwrap();
        crate::macro_queries::create(&queries,"remote",sql).await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&queries,"remote",sql,None,Some(&access.id)).await.unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"bound",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        let output=super::run_for_zone(&registry,&queries,&history,root,&saved,"bound",&file,&key,&connections,"UTC").await.unwrap();
        assert!(matches!(output.results[0].rows[0][0],crate::Value::Int(n) if n>0));
        assert!(!missing.exists());
    }
    /// The supplied profile refers to a pre-provisioned, loopback-only test DB
    /// and a read-only credential already in the OS store. This helper never
    /// writes or removes credentials and issues no accepted write statement.
    #[cfg(any(feature = "mssql", feature = "direct-worker", all(windows, feature = "odbc-worker-experimental")))]
    async fn dedicated_bound_network_macro_fixture(config: crate::ConnConfig, select: &str) {
        let dir=tempfile::tempdir().unwrap();let root=dir.path();let sqlite=root.join("local.sqlite");
        std::fs::File::create(&sqlite).unwrap();
        let local:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"local-test","name":"local",
            "kind":"sqlite","database":sqlite.to_str().unwrap()})).unwrap();
        assert!(config.read_only && super::supports_connection(&config));
        assert_ne!(config.id,local.id);
        let registry=root.join("registry.sqlite");let queries=root.join("queries.sqlite");let history=root.join("history.sqlite");
        let saved=root.join("saved.sqlite");let file=root.join("macro.vqm");let key=[11;32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"local\"\na = query \"local_q\"\nb = query \"remote_q\"\n").unwrap();
        crate::macro_queries::create(&queries,"local_q","SELECT 7 AS value").await.unwrap();
        crate::macro_queries::create_with_connection(&queries,"remote_q",select,Some(&config.id)).await.unwrap();
        let connections=[local,config];
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        let result=super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC").await.unwrap();
        assert_eq!(result.results.len(),2);assert_eq!(result.results[0].rows[0][0].display(),"7");
        assert_eq!(result.results[1].rows[0][0].display(),"42");
        let missing=root.join("unused-default.sqlite");
        let unused:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"unused","name":"unused","kind":"sqlite","database":missing.to_str().unwrap()})).unwrap();
        let bound=[unused,connections[1].clone()];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"bound\"\nuse connection \"unused\"\nrows = query \"remote_q\"\n").unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"bound",&registry,&queries,&bound,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&bound,"UTC").await.unwrap();
        let output=super::run_for_zone(&registry,&queries,&history,root,&saved,"bound",&file,&key,&bound,"UTC").await.unwrap();
        assert_eq!(output.results[0].rows[0][0].display(),"42");
        let tag=crate::macro_registry::load(&registry,"bound").await.unwrap().unwrap().tag;
        let output=super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"bound",&file,&key,&bound,"UTC",&tag).await.unwrap();
        assert_eq!(output.results[0].rows[0][0].display(),"42");
        assert!(!missing.exists());
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"local\"\na = query \"local_q\"\nb = query \"remote_q\"\n").unwrap();
        crate::macro_queries::update_if_unchanged(&queries,"remote_q",select,"DELETE FROM veqsql_macro_forbidden").await.unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        assert!(super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC").await.is_err());
    }

    #[cfg(feature = "mssql")]
    #[tokio::test]
    #[ignore = "requires loopback-only dedicated SQL Server, read-only credential and disposable test DB"]
    async fn mssql_bound_macro_readonly_dedicated_fixture() {
        let config:crate::ConnConfig=serde_json::from_str(&std::env::var("VEQSQL_MACRO_TEST_MSSQL_JSON").unwrap()).unwrap();
        assert_eq!(config.kind,crate::DbKind::Mssql);
        assert_eq!(config.host,"127.0.0.1");
        assert!(config.database.to_ascii_lowercase().starts_with("veqsql_macro_test"));
        dedicated_bound_network_macro_fixture(config,"SELECT 42 AS value").await;
    }

    #[cfg(feature = "direct-worker")]
    #[tokio::test]
    #[ignore = "requires loopback-only dedicated Oracle and read-only credential"]
    async fn oracle_direct_bound_macro_readonly_dedicated_fixture() {
        let config:crate::ConnConfig=serde_json::from_str(&std::env::var("VEQSQL_MACRO_TEST_ORACLE_JSON").unwrap()).unwrap();
        assert_eq!(crate::direct_db_kind(&config),Some(false));
        let targets:Vec<_>=crate::config::odbc_attributes(&config.odbc_conn_str).into_iter()
            .filter(|(key,_)|key.eq_ignore_ascii_case("dbq")).collect();
        assert_eq!(targets.len(),1);
        assert!(targets[0].1.trim().trim_start_matches('{').starts_with("//127.0.0.1:"));
        assert!(config.user.to_ascii_lowercase().starts_with("veqsql_macro_test"));
        dedicated_bound_network_macro_fixture(config,"SELECT 42 AS n FROM DUAL").await;
    }

    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    #[tokio::test]
    #[ignore = "requires loopback-only dedicated Oracle, ODBC worker and read-only credential"]
    async fn oracle_odbc_bound_macro_readonly_dedicated_fixture() {
        let config:crate::ConnConfig=serde_json::from_str(&std::env::var("VEQSQL_MACRO_TEST_ORACLE_ODBC_JSON").unwrap()).unwrap();
        assert!(crate::drivers::release_is_supported_oracle(&config));
        assert_eq!(crate::direct_db_kind(&config),None);
        let targets:Vec<_>=crate::config::odbc_attributes(&config.odbc_conn_str).into_iter()
            .filter(|(key,_)|key.eq_ignore_ascii_case("dbq")).collect();
        assert_eq!(targets.len(),1);
        assert!(targets[0].1.trim().trim_start_matches('{').starts_with("//127.0.0.1:"));
        assert!(config.user.to_ascii_lowercase().starts_with("veqsql_macro_test"));
        dedicated_bound_network_macro_fixture(config,"SELECT 42 AS n FROM DUAL").await;
    }

    #[cfg(all(feature = "postgres", feature = "mysql"))]
    #[tokio::test]
    async fn stalled_network_handshakes_report_unconfirmed_stop_and_close_socket() {
        use std::{io::Read, net::TcpListener, sync::{Arc, atomic::{AtomicBool,Ordering}}, time::{Duration,Instant}};
        for kind in ["postgres", "mysql"] {
            let listener=TcpListener::bind(("127.0.0.1",0)).unwrap();
            let port=listener.local_addr().unwrap().port();
            let server=std::thread::spawn(move || {
                let (mut client,_)=listener.accept().unwrap();
                client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut bytes=[0u8;1024];
                loop { match client.read(&mut bytes) { Ok(0)=>return true, Ok(_)=>{}, Err(_)=>return false } }
            });
            let mut cfg: crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"test","name":"test", "kind":kind,
                "host":"127.0.0.1","port":port,"database":"test","user":"test","read_only":true,"ssl_mode":"disable"})).unwrap();
            cfg.password=Some("fixture".into());
            let stopped=Arc::new(AtomicBool::new(false));let signal=stopped.clone();
            tokio::spawn(async move {tokio::time::sleep(Duration::from_millis(150)).await;signal.store(true,Ordering::Release);});
            let result=super::wait_for_connection(super::open_macro_session(cfg),Instant::now()+Duration::from_secs(2),
                Some(&stopped),Duration::from_millis(150)).await;
            assert!(matches!(result,Err("CONNECT_CANCEL_FAILED")),"{kind}");
            assert!(server.join().unwrap(),"{kind}: fixture socket remained open");
        }
    }

    #[cfg(feature = "postgres")]
    #[tokio::test]
    async fn bound_connection_failure_stops_macro_and_is_recorded() {
        use std::net::TcpListener;
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let server = std::thread::spawn(move || {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < until {
                match listener.accept() {
                    Ok(_) => return true,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(10)),
                    Err(_) => return false,
                }
            }
            false
        });
        let dir = tempfile::tempdir().unwrap(); let root = dir.path();
        let local = root.join("local.sqlite"); std::fs::File::create(&local).unwrap();
        let first: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"local", "name":"local", "kind":"sqlite", "database":local.to_str().unwrap()
        })).unwrap();
        let remote: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"fixture-postgres", "name":"remote", "kind":"postgres", "host":"127.0.0.1",
            "port":port, "database":"test", "user":"fixture", "read_only":true, "ssl_mode":"disable"
        })).unwrap();
        let connections = [first, remote];
        let registry=root.join("registry.sqlite"); let queries=root.join("queries.sqlite");
        let history=root.join("history.sqlite"); let saved=root.join("saved.sqlite");
        let export=root.join("must-not-exist.xlsx");
        let file=root.join("macro.vqm"); let key=[11;32];
        std::fs::write(&file, format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"local\"\nfirst = query \"local_query\"\nsave first into \"must_not_exist\"\nexport excel \"{}\" from first\nlog \"should not run\"\nrows = query \"remote_query\"\n",export.to_string_lossy().replace('\\', "/"))).unwrap();
        crate::macro_queries::create(&queries,"local_query","SELECT 1").await.unwrap();
        crate::macro_queries::create(&queries,"remote_query","SELECT 1").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&queries,"remote_query","SELECT 1",None,Some("fixture-postgres")).await.unwrap();
        let preview=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(preview,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        let result=super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC").await;
        assert!(result.is_err());
        assert!(server.join().unwrap(), "fixture did not receive the connection");
        assert!(!saved.exists(), "result was saved before all connections opened");
        assert!(!export.exists(), "Excel was exported before all connections opened");
        let records=crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(records.len(),1);
        assert_eq!(records[0].status,"failed");
        assert_eq!(records[0].error_code.as_deref(),Some("CONNECT_FAILED"));
        assert!(!records[0].events.iter().any(|event| event.contains("should not run")));
    }

    #[tokio::test]
    async fn connection_open_obeys_shared_deadline_and_stop() {
        use std::{sync::{Arc, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
        let stopped=AtomicBool::new(true);
        let never_polled=async { panic!("cancelled connection was polled"); #[allow(unreachable_code)] Ok::<(),()>(()) };
        assert_eq!(super::wait_for_connection(never_polled,Instant::now()+Duration::from_secs(1),Some(&stopped),Duration::from_millis(20)).await,Err("CANCELLED"));
        let expired=async { panic!("expired connection was polled"); #[allow(unreachable_code)] Ok::<(),()>(()) };
        assert_eq!(super::wait_for_connection(expired,Instant::now(),None,Duration::from_millis(20)).await,Err("CONNECT_TIMEOUT"));
        let flag=Arc::new(AtomicBool::new(false));let other=flag.clone();
        tokio::spawn(async move {tokio::time::sleep(Duration::from_millis(10)).await;other.store(true,Ordering::Release);});
        let completes=async {tokio::time::sleep(Duration::from_millis(35)).await;Ok::<_,()>(())};
        assert_eq!(super::wait_for_connection(completes,Instant::now()+Duration::from_secs(1),Some(&flag),Duration::from_millis(100)).await,Err("CANCELLED"));
        let never=std::future::pending::<Result<(),()>>();
        assert_eq!(super::wait_for_connection(never,Instant::now()+Duration::from_millis(10),None,Duration::from_millis(20)).await,Err("CONNECT_CANCEL_FAILED"));
        let finishes=async {tokio::time::sleep(Duration::from_millis(30)).await;Ok::<_,()>(())};
        assert_eq!(super::wait_for_connection(finishes,Instant::now()+Duration::from_millis(10),None,Duration::from_millis(100)).await,Err("CONNECT_TIMEOUT"));
        assert_eq!(super::wait_for_connection(async {Ok::<_,()>(42)},Instant::now()+Duration::from_secs(1),None,Duration::from_millis(20)).await,Ok(42));
    }

    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    #[test]
    fn macro_odbc_gate_rejects_unrecognised_and_ambiguous_profiles() {
        let mut c: crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"x","name":"x","kind":"odbc",
            "read_only":true,"odbc_conn_str":"Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=C:/test.accdb;"})).unwrap();
        assert!(super::supports_connection(&c));
        c.read_only=false;assert!(!super::supports_connection(&c));c.read_only=true;
        c.odbc_conn_str.push_str("pWd={fixture-secret};");assert!(!super::supports_connection(&c));
        c.odbc_conn_str="Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=C:/test.accdb;".into();
        c.odbc_conn_str.push_str("PASSWORD=fixture-secret;");assert!(!super::supports_connection(&c));
        c.odbc_conn_str="Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=C:/test.accdb;".into();
        c.odbc_conn_str.push_str("DSN=unknown;");assert!(!super::supports_connection(&c));
        c.odbc_conn_str="Driver={Unrecognised};DBQ=test;".into();assert!(!super::supports_connection(&c));
    }

    #[test]
    fn network_macro_connection_requires_explicit_readonly_configuration() {
        for kind in ["postgres", "mysql", "mssql"] {
            let mut config: crate::ConnConfig = serde_json::from_value(serde_json::json!({
                "id":"db","name":"db","kind":kind,"host":"127.0.0.1","user":"reader","database":"db"})).unwrap();
            assert!(!super::supports_connection(&config),"{kind}");
            config.read_only=true;
            assert!(super::supports_connection(&config),"{kind}");
            // An empty host has the same localhost meaning as normal SQL connections.
            config.host.clear();assert!(super::supports_connection(&config),"{kind}: default host");
            config.host=" ".into();assert!(!super::supports_connection(&config),"{kind}: whitespace host");
            config.host="127.0.0.1".into();
            config.user.clear();
            assert_eq!(super::supports_connection(&config),kind=="mssql" && cfg!(windows),"{kind}");
            config.user=" ".into();assert!(!super::supports_connection(&config),"{kind}: whitespace user");
        }
    }

    #[test]
    fn parameter_safety_rejects_native_placeholders_across_drivers() {
        for kind in ["sqlite", "postgres", "mysql", "mssql", "odbc"] {
            let config: crate::ConnConfig = serde_json::from_value(serde_json::json!({
                "id":"db","name":"db","kind":kind,"database":"test.sqlite"
            })).unwrap();
            assert!(super::safe_parameter_syntax(&config,"SELECT :name"),"{kind}");
            for sql in ["SELECT ?", "SELECT $1", "SELECT @p1"] {
                assert!(!super::safe_parameter_syntax(&config,sql),"{kind}: {sql}");
            }
        }
        let pg: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"db","name":"db","kind":"postgres","database":"db"
        })).unwrap();
        assert!(super::safe_parameter_syntax(&pg,"SELECT :value::integer"));
        assert!(!super::safe_parameter_syntax(&pg,"SELECT $$:hidden$$"));
        let oracle: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"db","name":"db","kind":"odbc","read_only":true,"user":"reader",
            "odbc_conn_str":"Driver={VeqSQL Oracle Direct};DBQ={//localhost:1521/TEST};SAFESQL_MODE={oracle-direct};"
        })).unwrap();
        #[cfg(feature = "direct-worker")]
        assert!(super::supports_connection(&oracle));
        assert!(super::safe_parameter_syntax(&oracle,"SELECT :value FROM dual"));
        assert!(!super::safe_parameter_syntax(&oracle,"SELECT q'[it''s :hidden]' FROM dual"));
        assert!(!super::safe_parameter_syntax(&oracle,"SELECT nq'[abc]' FROM dual"));
    }

    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    #[tokio::test]
    #[ignore = "requires packaged ODBC worker and a disposable Access fixture"]
    async fn access_odbc_macro_executes_readonly_query() {
        let sample=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../samples/Access/VeqSQL_Sample.accdb");
        let root=tempfile::tempdir().unwrap();let root=root.path();let db=root.join("sample.accdb");
        std::fs::copy(sample,&db).unwrap();let before=std::fs::read(&db).unwrap();
        let mut random=[0u8;8];getrandom::fill(&mut random).unwrap();
        let suffix:String=random.iter().map(|x|format!("{x:02x}")).collect();
        let cfg: crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":format!("access-{suffix}"),
            "name":"access","kind":"odbc","read_only":true,
            "odbc_conn_str":format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={};",db.display())})).unwrap();
        let probe=super::open_macro_session(cfg.clone()).await.expect("isolated worker open");
        drop(probe);
        let registry=root.join("registry.sqlite");let queries=root.join("queries.sqlite");
        let history=root.join("history.sqlite");let saved=root.join("saved.sqlite");let file=root.join("macro.vqm");let key=[7;32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"access\"\nrows = query \"q\"\n").unwrap();
        crate::macro_queries::create(&queries,"q","SELECT COUNT(*) AS n FROM Customers").await.unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&[cfg.clone()],"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&[cfg.clone()],"UTC").await.unwrap();
        let result=super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&[cfg.clone()],"UTC").await.unwrap();
        assert!(matches!(result.results[0].rows[0][0],crate::Value::Int(n) if n>0));
        let local_path=root.join("local.sqlite"); std::fs::File::create(&local_path).unwrap();
        let local: crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"local","name":"local",
            "kind":"sqlite","database":local_path.to_str().unwrap()})).unwrap();
        crate::macro_queries::create(&queries,"local_q","SELECT 7 AS n").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&queries,"q","SELECT COUNT(*) AS n FROM Customers",None,Some(&cfg.id)).await.unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"mixed\"\nuse connection \"local\"\na = query \"local_q\"\nb = query \"q\"\n").unwrap();
        let connections=[local,cfg];
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"mixed",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        let tag=crate::macro_registry::load(&registry,"mixed").await.unwrap().unwrap().tag;
        let schedule=root.join("tasks.sqlite");
        crate::macro_schedule::add(&schedule,&crate::macro_schedule::Task{id:"task".into(),macro_id:"mixed".into(),interval_seconds:60},crate::macro_schedule::TaskLimit::Free,&tag).await.unwrap();
        assert!(crate::macro_schedule::claim_due(&schedule,"task",100,crate::macro_schedule::TaskLimit::Free).await.unwrap().is_none());
        let claim=crate::macro_schedule::claim_due(&schedule,"task",160,crate::macro_schedule::TaskLimit::Free).await.unwrap().unwrap();
        let mixed=super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"mixed",&file,&key,&connections,"UTC",&claim.approval_tag).await.unwrap();
        assert_eq!(mixed.results.len(),2);
        assert_eq!(mixed.results[0].rows[0][0],crate::Value::Int(7));
        assert!(matches!(mixed.results[1].rows[0][0],crate::Value::Int(n) if n>0));
        crate::macro_queries::update_if_unchanged(&queries,"q","SELECT COUNT(*) AS n FROM Customers","DELETE FROM Customers").await.unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"mixed",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        assert!(super::run_for_zone(&registry,&queries,&history,root,&saved,"mixed",&file,&key,&connections,"UTC").await.is_err());
        assert_bound_access_works_without_unused_default(root,&connections[1]).await;
        assert_eq!(std::fs::read(&db).unwrap(),before);
    }

    #[cfg(all(windows, feature = "direct-worker"))]
    #[tokio::test]
    #[ignore = "requires bundled direct worker and a disposable Access fixture"]
    async fn access_direct_macro_executes_readonly_query() {
        let sample=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../samples/Access/VeqSQL_Sample.accdb");
        let root=tempfile::tempdir().unwrap();let root=root.path();let db=root.join("sample.accdb");
        std::fs::copy(sample,&db).unwrap();let before=std::fs::read(&db).unwrap();
        let mut random=[0u8;8];getrandom::fill(&mut random).unwrap();
        let suffix:String=random.iter().map(|x|format!("{x:02x}")).collect();
        let cfg: crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":format!("access-{suffix}"),
            "name":"access","kind":"odbc","read_only":true,
            "odbc_conn_str":format!("Driver={{VeqSQL Access Direct}};DBQ={{{}}};SAFESQL_MODE={{access}};",db.display())})).unwrap();
        let registry=root.join("registry.sqlite");let queries=root.join("queries.sqlite");
        let history=root.join("history.sqlite");let saved=root.join("saved.sqlite");let file=root.join("macro.vqm");let key=[7;32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"access\"\nrows = query \"q\"\n").unwrap();
        crate::macro_queries::create(&queries,"q","SELECT COUNT(*) AS n FROM Customers").await.unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&[cfg.clone()],"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&[cfg.clone()],"UTC").await.unwrap();
        let result=super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&[cfg.clone()],"UTC").await.unwrap();
        assert!(matches!(result.results[0].rows[0][0],crate::Value::Int(n) if n>0));
        let local_path=root.join("local.sqlite"); std::fs::File::create(&local_path).unwrap();
        let local: crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"local","name":"local",
            "kind":"sqlite","database":local_path.to_str().unwrap()})).unwrap();
        crate::macro_queries::create(&queries,"local_q","SELECT 7 AS n").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&queries,"q","SELECT COUNT(*) AS n FROM Customers",None,Some(&cfg.id)).await.unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"mixed\"\nuse connection \"local\"\na = query \"local_q\"\nb = query \"q\"\n").unwrap();
        let connections=[local,cfg];
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"mixed",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        let tag=crate::macro_registry::load(&registry,"mixed").await.unwrap().unwrap().tag;
        let schedule=root.join("tasks.sqlite");
        crate::macro_schedule::add(&schedule,&crate::macro_schedule::Task{id:"task".into(),macro_id:"mixed".into(),interval_seconds:60},crate::macro_schedule::TaskLimit::Free,&tag).await.unwrap();
        assert!(crate::macro_schedule::claim_due(&schedule,"task",100,crate::macro_schedule::TaskLimit::Free).await.unwrap().is_none());
        let claim=crate::macro_schedule::claim_due(&schedule,"task",160,crate::macro_schedule::TaskLimit::Free).await.unwrap().unwrap();
        let mixed=super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"mixed",&file,&key,&connections,"UTC",&claim.approval_tag).await.unwrap();
        assert_eq!(mixed.results.len(),2);
        assert_eq!(mixed.results[0].rows[0][0],crate::Value::Int(7));
        assert!(matches!(mixed.results[1].rows[0][0],crate::Value::Int(n) if n>0));
        crate::macro_queries::update_if_unchanged(&queries,"q","SELECT COUNT(*) AS n FROM Customers","DELETE FROM Customers").await.unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"mixed",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        assert!(super::run_for_zone(&registry,&queries,&history,root,&saved,"mixed",&file,&key,&connections,"UTC").await.is_err());
        assert_bound_access_works_without_unused_default(root,&connections[1]).await;
        assert_eq!(std::fs::read(&db).unwrap(),before);
    }

    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    #[tokio::test]
    #[ignore = "requires a disposable Access fixture and packaged ODBC worker"]
    async fn access_macro_timeout_terminates_blocked_worker() {
        let worker=std::env::var_os("SAFESQL_TEST_ODBC_WORKER").unwrap();
        let sample=std::env::var_os("VEQSQL_ACCESS_BENCH_SAMPLE").unwrap();
        let dir=tempfile::tempdir().unwrap();let db=dir.path().join("sample.accdb");
        std::fs::copy(sample,&db).unwrap();
        let cfg: crate::ConnConfig=serde_json::from_value(serde_json::json!({
            "id":"macro-access-cancel-test","name":"access", "kind":"odbc", "read_only":true,
            "odbc_conn_str":format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={};",db.display())
        })).unwrap();
        let mut session=crate::Session::open_experimental_odbc(cfg,std::path::Path::new(&worker)).await.unwrap();
        let process = session.experimental_terminator().expect("isolated ODBC worker");
        let rows=super::run_query_with_deadline(&mut session,"SELECT COUNT(*) AS n FROM vqs_order",&[],std::time::Duration::from_secs(10)).await.unwrap();
        let result=rows.into_iter().next().unwrap().unwrap();
        assert!(matches!(result.rows[0][0],crate::Value::Int(n) if n>0));
        let started=std::time::Instant::now();
        let result=super::run_query_with_deadline(&mut session,"SELECT COUNT(*) FROM vqs_order AS a, vqs_order AS b",&[],
            std::time::Duration::from_millis(150)).await;
        assert!(matches!(result,Err("QUERY_TIMEOUT" | "QUERY_CANCEL_FAILED")),"{result:?}");
        assert!(started.elapsed()<std::time::Duration::from_secs(8));
        assert!(session.run_script("SELECT COUNT(*) FROM vqs_order",&[]).await.into_iter().any(|x|x.is_err()));
        drop(session);
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                if process.has_exited().unwrap() { break; }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }).await.expect("ODBC worker did not exit after the session was discarded");
    }

    #[cfg(all(windows, feature = "direct-worker"))]
    #[tokio::test]
    #[ignore = "requires bundled direct worker and a disposable Access fixture"]
    async fn access_direct_macro_timeout_discards_the_session() {
        let worker_root = std::env::var_os("VEQSQL_TEST_DIRECT_ROOT").unwrap();
        let sample = std::env::var_os("VEQSQL_ACCESS_BENCH_SAMPLE").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sample.accdb");
        std::fs::copy(sample, &db).unwrap();
        let cfg: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"macro-access-direct-cancel", "name":"access", "kind":"odbc", "read_only":true,
            "odbc_conn_str":format!("Driver={{VeqSQL Access Direct}};DBQ={{{}}};SAFESQL_MODE={{access}};",db.display())
        })).unwrap();
        let mut session = crate::Session::open_direct(cfg, std::path::Path::new(&worker_root)).await.unwrap();
        let worker = session.experimental_terminator().expect("isolated direct worker");
        let started = std::time::Instant::now();
        let result = super::run_query_with_deadline(&mut session,
            "SELECT COUNT(*) FROM vqs_order AS a, vqs_order AS b", &[], std::time::Duration::from_millis(150)).await;
        assert!(matches!(result, Err("QUERY_TIMEOUT" | "QUERY_CANCEL_FAILED")), "{result:?}");
        assert!(started.elapsed() < std::time::Duration::from_secs(8));
        assert!(session.run_script("SELECT COUNT(*) FROM vqs_order", &[]).await.into_iter().any(|result| result.is_err()));
        drop(session);
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                if worker.has_exited().unwrap() { break; }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }).await.expect("direct worker did not exit after the session was discarded");
    }

    #[cfg(feature = "mysql")]
    #[tokio::test]
    #[ignore = "requires a disposable localhost MySQL instance"]
    async fn mysql_macro_executes_with_readonly_account() {
        use sqlx::Connection;
        let port: u16 = std::env::var("VEQSQL_MACRO_TEST_MYSQL_PORT").unwrap().parse().unwrap();
        assert!(port == 25495 || port == 25497, "dedicated fixture port required");
        let mut admin = sqlx::MySqlConnection::connect_with(&sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1").port(port).username("root")
            .ssl_mode(sqlx::mysql::MySqlSslMode::Disabled)).await.unwrap();
        let mut random=[0u8;6]; getrandom::fill(&mut random).unwrap();
        let suffix: String=random.iter().map(|x|format!("{x:02x}")).collect();
        let user=format!("macro_{suffix}"); let database=format!("lab_{suffix}");
        sqlx::query(&format!("CREATE DATABASE `{database}`")).execute(&mut admin).await.unwrap();
        sqlx::query(&format!("CREATE USER '{user}'@'%' IDENTIFIED BY ''")).execute(&mut admin).await.unwrap();
        sqlx::query(&format!("GRANT SELECT ON `{database}`.* TO '{user}'@'%'")).execute(&mut admin).await.unwrap();
        let root=tempfile::tempdir().unwrap();let root=root.path();
        let registry=root.join("registry.sqlite");let queries=root.join("queries.sqlite");
        let history=root.join("history.sqlite");let saved=root.join("saved.sqlite");let file=root.join("macro.vqm");
        let cfg: crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":format!("macro-test-{suffix}"),
            "name":"mysql","kind":"mysql","host":"127.0.0.1","port":port,"database":database,
            "user":user,"read_only":true,"ssl_mode":"disable"})).unwrap();
        let key=[11;32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"mysql\"\nrows = query \"q\"\nwith value = 42\n").unwrap();
        crate::macro_queries::create(&queries,"q","SELECT :value AS value").await.unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&[cfg.clone()],"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&[cfg.clone()],"UTC").await.unwrap();
        let result=super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&[cfg.clone()],"UTC").await.unwrap();
        assert_eq!(result.results[0].rows[0][0],crate::Value::Int(42));
        let mut default_host_cfg=cfg.clone(); default_host_cfg.host.clear();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"default-host\"\nuse connection \"mysql\"\nrows = query \"q\"\nwith value = 42\n").unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"default-host",&registry,&queries,&[default_host_cfg.clone()],"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&[default_host_cfg.clone()],"UTC").await.unwrap();
        let default_host=super::run_for_zone(&registry,&queries,&history,root,&saved,"default-host",&file,&key,&[default_host_cfg],"UTC").await.unwrap();
        assert_eq!(default_host.results[0].rows[0][0],crate::Value::Int(42));
        let sqlite_file=root.join("source.sqlite");
        let mut local=sqlx::SqliteConnection::connect_with(&sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&sqlite_file).create_if_missing(true)).await.unwrap();
        sqlx::query("CREATE TABLE sample(value TEXT)").execute(&mut local).await.unwrap();
        sqlx::query("INSERT INTO sample VALUES ('local')").execute(&mut local).await.unwrap();
        drop(local);
        let sqlite: crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"sqlite-source","name":"sqlite-source",
            "kind":"sqlite","database":sqlite_file.to_str().unwrap()})).unwrap();
        crate::macro_queries::create(&queries,"local","SELECT value FROM sample").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&queries,"local","SELECT value FROM sample",None,Some("sqlite-source")).await.unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"mixed\"\nuse connection \"mysql\"\na = query \"q\"\nwith value = 42\nb = query \"local\"\n").unwrap();
        let both=[cfg.clone(),sqlite];
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"mixed",&registry,&queries,&both,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&both,"UTC").await.unwrap();
        let tag=crate::macro_registry::load(&registry,"mixed").await.unwrap().unwrap().tag;
        let schedule=root.join("tasks.sqlite");
        crate::macro_schedule::add(&schedule,&crate::macro_schedule::Task{id:"task".into(),macro_id:"mixed".into(),interval_seconds:60},crate::macro_schedule::TaskLimit::Free,&tag).await.unwrap();
        assert!(crate::macro_schedule::claim_due(&schedule,"task",100,crate::macro_schedule::TaskLimit::Free).await.unwrap().is_none());
        let claim=crate::macro_schedule::claim_due(&schedule,"task",160,crate::macro_schedule::TaskLimit::Free).await.unwrap().unwrap();
        let mixed=super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"mixed",&file,&key,&both,"UTC",&claim.approval_tag).await.unwrap();
        assert_eq!(mixed.results.len(),2);
        assert_eq!(mixed.results[0].rows[0][0],crate::Value::Int(42));
        assert_eq!(mixed.results[1].rows[0][0],crate::Value::Text("local".into()));
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"mysql\"\nrows = query \"q\"\nwith value = 42\n").unwrap();
        let mut session=crate::Session::open(cfg.clone()).await.unwrap();
        let stopped=super::run_query_with_deadline(&mut session,"SELECT SLEEP(10)",&[],std::time::Duration::from_millis(150)).await;
        assert!(matches!(stopped,Err("QUERY_CANCEL_FAILED")),"{stopped:?}");
        drop(session);
        crate::macro_queries::update_if_unchanged(&queries,"q","SELECT :value AS value","DELETE FROM nonexistent").await.unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&[cfg.clone()],"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&[cfg.clone()],"UTC").await.unwrap();
        assert!(super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&[cfg.clone()],"UTC").await.is_err());
        let missing=root.join("unused-default.sqlite");
        let unused:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"unused","name":"unused","kind":"sqlite","database":missing.to_str().unwrap()})).unwrap();
        crate::macro_queries::create(&queries,"remote","SELECT 42 AS value").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&queries,"remote","SELECT 42 AS value",None,Some(&cfg.id)).await.unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"bound\"\nuse connection \"unused\"\nrows = query \"remote\"\n").unwrap();
        let bound=[unused,cfg];
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"bound",&registry,&queries,&bound,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&bound,"UTC").await.unwrap();
        let output=super::run_for_zone(&registry,&queries,&history,root,&saved,"bound",&file,&key,&bound,"UTC").await.unwrap();
        assert_eq!(output.results[0].rows[0][0],crate::Value::Int(42));
        assert!(!missing.exists());
        sqlx::query(&format!("DROP USER '{user}'@'%'" )).execute(&mut admin).await.unwrap();
        sqlx::query(&format!("DROP DATABASE `{database}`")).execute(&mut admin).await.unwrap();
    }

    #[cfg(feature = "postgres")]
    #[tokio::test]
    #[ignore = "requires a disposable localhost PostgreSQL instance"]
    async fn postgres_macro_executes_with_readonly_role() {
        use sqlx::Connection;
        let port: u16 = std::env::var("VEQSQL_MACRO_TEST_PG_PORT").unwrap().parse().unwrap();
        assert_eq!(port, 25496, "dedicated fixture port required");
        let mut admin = sqlx::PgConnection::connect_with(&sqlx::postgres::PgConnectOptions::new()
            .host("127.0.0.1").port(port).username("postgres").database("postgres")
            .ssl_mode(sqlx::postgres::PgSslMode::Disable)).await.unwrap();
        let mut random = [0u8;8]; getrandom::fill(&mut random).unwrap();
        let suffix: String = random.iter().map(|x| format!("{x:02x}")).collect();
        let role = format!("macro_read_{suffix}");
        sqlx::query(&format!("CREATE ROLE {role} LOGIN")).execute(&mut admin).await.unwrap();
        let root = tempfile::tempdir().unwrap(); let root = root.path();
        let registry=root.join("registry.sqlite"); let queries=root.join("queries.sqlite");
        let history=root.join("history.sqlite"); let saved=root.join("saved.sqlite"); let file=root.join("macro.vqm");
        let cfg: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":format!("macro-test-{suffix}"),"name":"pg","kind":"postgres","host":"127.0.0.1",
            "port":port,"database":"postgres","user":role,"read_only":true,"ssl_mode":"disable"
        })).unwrap();
        let key=[11;32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"pg\"\nrows = query \"q\"\nwith value = 42\n").unwrap();
        crate::macro_queries::create(&queries,"q","SELECT :value::bigint AS value").await.unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&[cfg.clone()],"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&[cfg.clone()],"UTC").await.unwrap();
        let result=super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&[cfg.clone()],"UTC").await.unwrap();
        assert_eq!(result.results[0].rows[0][0],crate::Value::Int(42));
        // An empty host resolves to localhost as in the normal SQL client.
        let mut default_host_cfg=cfg.clone(); default_host_cfg.host.clear();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"default-host\"\nuse connection \"pg\"\nrows = query \"q\"\nwith value = 42\n").unwrap();
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"default-host",&registry,&queries,&[default_host_cfg.clone()],"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&[default_host_cfg.clone()],"UTC").await.unwrap();
        let default_host=super::run_for_zone(&registry,&queries,&history,root,&saved,"default-host",&file,&key,&[default_host_cfg],"UTC").await.unwrap();
        assert_eq!(default_host.results[0].rows[0][0],crate::Value::Int(42));
        let sqlite_file=root.join("source.sqlite");
        let mut local=sqlx::SqliteConnection::connect_with(&sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&sqlite_file).create_if_missing(true)).await.unwrap();
        sqlx::query("CREATE TABLE sample(value TEXT)").execute(&mut local).await.unwrap();
        sqlx::query("INSERT INTO sample VALUES ('local')").execute(&mut local).await.unwrap();
        drop(local);
        let sqlite: crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"sqlite-source", "name":"sqlite-source",
            "kind":"sqlite", "database":sqlite_file.to_str().unwrap()})).unwrap();
        crate::macro_queries::create(&queries,"local","SELECT value FROM sample").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&queries,"local","SELECT value FROM sample",None,Some("sqlite-source")).await.unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"mixed\"\nuse connection \"pg\"\na = query \"q\"\nwith value = 42\nb = query \"local\"\n").unwrap();
        let both=[cfg.clone(),sqlite];
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"mixed",&registry,&queries,&both,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&both,"UTC").await.unwrap();
        let mixed=super::run_for_zone(&registry,&queries,&history,root,&saved,"mixed",&file,&key,&both,"UTC").await.unwrap();
        assert_eq!(mixed.results.len(),2);
        assert_eq!(mixed.results[0].rows[0][0],crate::Value::Int(42));
        assert_eq!(mixed.results[1].rows[0][0],crate::Value::Text("local".into()));
        let tag=crate::macro_registry::load(&registry,"mixed").await.unwrap().unwrap().tag;
        let schedule=root.join("tasks.sqlite");
        crate::macro_schedule::add(&schedule,&crate::macro_schedule::Task{id:"task".into(),macro_id:"mixed".into(),interval_seconds:60},crate::macro_schedule::TaskLimit::Free,&tag).await.unwrap();
        assert!(crate::macro_schedule::claim_due(&schedule,"task",100,crate::macro_schedule::TaskLimit::Free).await.unwrap().is_none());
        let claim=crate::macro_schedule::claim_due(&schedule,"task",160,crate::macro_schedule::TaskLimit::Free).await.unwrap().unwrap();
        let scheduled=super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"mixed",&file,&key,&both,"UTC",&claim.approval_tag).await.unwrap();
        assert_eq!(scheduled.results.len(),2);
        assert_eq!(scheduled.results[0].rows[0][0],crate::Value::Int(42));
        assert_eq!(scheduled.results[1].rows[0][0],crate::Value::Text("local".into()));
        // Rebinding a query from SQLite to the real PostgreSQL profile after
        // approval must invalidate both manual and already-claimed runs.
        crate::macro_queries::set_connection_if_unchanged(&queries,"local","SELECT value FROM sample",Some("sqlite-source"),Some(&cfg.id)).await.unwrap();
        let manual_error=super::run_for_zone(&registry,&queries,&history,root,&saved,"mixed",&file,&key,&both,"UTC").await.unwrap_err();
        let scheduled_error=super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"mixed",&file,&key,&both,"UTC",&claim.approval_tag).await.unwrap_err();
        assert_eq!(manual_error,"Macro or its dependencies changed; approve it again");
        assert_eq!(scheduled_error,manual_error);
        crate::macro_queries::set_connection_if_unchanged(&queries,"local","SELECT value FROM sample",Some(&cfg.id),Some("sqlite-source")).await.unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"pg\"\nrows = query \"q\"\nwith value = 42\n").unwrap();
        crate::macro_queries::update_if_unchanged(&queries,"q","SELECT :value::bigint AS value","DELETE FROM nonexistent").await.unwrap();
        assert!(super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&[cfg.clone()],"UTC").await.is_err());
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&[cfg.clone()],"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&[cfg.clone()],"UTC").await.unwrap();
        assert!(super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&[cfg.clone()],"UTC").await.is_err());
        let missing=root.join("unused-default.sqlite");
        let unused:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"unused","name":"unused","kind":"sqlite","database":missing.to_str().unwrap()})).unwrap();
        crate::macro_queries::create(&queries,"remote","SELECT 42::bigint AS value").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&queries,"remote","SELECT 42::bigint AS value",None,Some(&cfg.id)).await.unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"bound\"\nuse connection \"unused\"\nrows = query \"remote\"\n").unwrap();
        let bound=[unused,cfg];
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"bound",&registry,&queries,&bound,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&bound,"UTC").await.unwrap();
        let output=super::run_for_zone(&registry,&queries,&history,root,&saved,"bound",&file,&key,&bound,"UTC").await.unwrap();
        assert_eq!(output.results[0].rows[0][0],crate::Value::Int(42));
        assert!(!missing.exists());
        sqlx::query(&format!("DROP ROLE {role}")).execute(&mut admin).await.unwrap();
    }

    #[cfg(all(feature = "postgres", feature = "mysql"))]
    #[tokio::test]
    #[ignore = "requires disposable localhost PostgreSQL and MySQL fixtures"]
    async fn scheduled_macro_routes_three_database_queries() {
        use sqlx::Connection;
        let pg_port:u16=std::env::var("VEQSQL_MACRO_TEST_PG_PORT").unwrap().parse().unwrap();
        let mysql_port:u16=std::env::var("VEQSQL_MACRO_TEST_MYSQL_PORT").unwrap().parse().unwrap();
        assert_eq!(pg_port,25496); assert_eq!(mysql_port,25497);
        let mut pg=sqlx::PgConnection::connect_with(&sqlx::postgres::PgConnectOptions::new().host("127.0.0.1")
            .port(pg_port).username("postgres").database("postgres").ssl_mode(sqlx::postgres::PgSslMode::Disable)).await.unwrap();
        let mut mysql=sqlx::MySqlConnection::connect_with(&sqlx::mysql::MySqlConnectOptions::new().host("127.0.0.1")
            .port(mysql_port).username("root").ssl_mode(sqlx::mysql::MySqlSslMode::Disabled)).await.unwrap();
        let mut random=[0u8;6];getrandom::fill(&mut random).unwrap();
        let suffix:String=random.iter().map(|x|format!("{x:02x}")).collect();
        let pg_role=format!("macro_{suffix}"); let mysql_user=format!("macro_{suffix}");let mysql_db=format!("lab_{suffix}");
        sqlx::query(&format!("CREATE ROLE {pg_role} LOGIN")).execute(&mut pg).await.unwrap();
        sqlx::query(&format!("CREATE DATABASE `{mysql_db}`")).execute(&mut mysql).await.unwrap();
        sqlx::query(&format!("CREATE USER '{mysql_user}'@'%' IDENTIFIED BY ''")).execute(&mut mysql).await.unwrap();
        sqlx::query(&format!("GRANT SELECT ON `{mysql_db}`.* TO '{mysql_user}'@'%'")).execute(&mut mysql).await.unwrap();
        let dir=tempfile::tempdir().unwrap();let root=dir.path();let sqlite_path=root.join("local.sqlite");
        std::fs::File::create(&sqlite_path).unwrap();
        let local:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"local","name":"local","kind":"sqlite","database":sqlite_path.to_str().unwrap()})).unwrap();
        let pg_cfg:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":format!("pg-{suffix}"),"name":"pg","kind":"postgres","host":"127.0.0.1","port":pg_port,"database":"postgres","user":pg_role,"read_only":true,"ssl_mode":"disable"})).unwrap();
        let my_cfg:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":format!("my-{suffix}"),"name":"mysql","kind":"mysql","host":"127.0.0.1","port":mysql_port,"database":mysql_db,"user":mysql_user,"read_only":true,"ssl_mode":"disable"})).unwrap();
        let registry=root.join("registry.sqlite");let queries=root.join("queries.sqlite");let history=root.join("history.sqlite");
        let saved=root.join("saved.sqlite");let file=root.join("macro.vqm");let key=[11;32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"mixed\"\nuse connection \"local\"\na = query \"local_q\"\nb = query \"pg_q\"\nc = query \"mysql_q\"\n").unwrap();
        crate::macro_queries::create(&queries,"local_q","SELECT 1 AS value").await.unwrap();
        crate::macro_queries::create_with_connection(&queries,"pg_q","SELECT 2 AS value",Some(&pg_cfg.id)).await.unwrap();
        crate::macro_queries::create_with_connection(&queries,"mysql_q","SELECT 3 AS value",Some(&my_cfg.id)).await.unwrap();
        let connections=[local,pg_cfg,my_cfg];
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"mixed",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        let tag=crate::macro_registry::load(&registry,"mixed").await.unwrap().unwrap().tag;
        let schedule=root.join("tasks.sqlite");
        crate::macro_schedule::add(&schedule,&crate::macro_schedule::Task{id:"task".into(),macro_id:"mixed".into(),interval_seconds:60},crate::macro_schedule::TaskLimit::Free,&tag).await.unwrap();
        assert!(crate::macro_schedule::claim_due(&schedule,"task",100,crate::macro_schedule::TaskLimit::Free).await.unwrap().is_none());
        let claim=crate::macro_schedule::claim_due(&schedule,"task",160,crate::macro_schedule::TaskLimit::Free).await.unwrap().unwrap();
        let result=super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"mixed",&file,&key,&connections,"UTC",&claim.approval_tag).await.unwrap();
        assert_eq!(result.results.len(),3);
        for (result,value) in result.results.iter().zip([1,2,3]) { assert_eq!(result.rows[0][0],crate::Value::Int(value)); }
        sqlx::query(&format!("DROP ROLE {pg_role}")).execute(&mut pg).await.unwrap();
        sqlx::query(&format!("DROP USER '{mysql_user}'@'%'" )).execute(&mut mysql).await.unwrap();
        sqlx::query(&format!("DROP DATABASE `{mysql_db}`")).execute(&mut mysql).await.unwrap();
    }

    #[cfg(feature = "mysql")]
    #[tokio::test]
    #[ignore = "requires a disposable localhost MySQL or MariaDB instance"]
    async fn mysql_macro_timeout_sends_protocol_cancel() {
        let port: u16 = std::env::var("VEQSQL_MACRO_TEST_MYSQL_PORT").unwrap().parse().unwrap();
        assert!(port == 25495 || port == 25497, "dedicated fixture port required");
        let mut cfg: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"macro-cancel","name":"macro-cancel","kind":"mysql",
            "host":"127.0.0.1","port":port,"database":"mysql","user":"root",
            "read_only":true,"ssl_mode":"disable"
        })).unwrap();
        cfg.password = Some(String::new());
        let mut session = crate::Session::open(cfg).await.unwrap();
        let started = std::time::Instant::now();
        let result = super::run_query_with_deadline(&mut session,"SELECT SLEEP(10)",&[],
            std::time::Duration::from_millis(150)).await;
        // The session deliberately marks a protocol cancellation uncertain.
        // Do not translate that state into a confirmed timeout.
        assert!(matches!(result,Err("QUERY_CANCEL_FAILED")),"{result:?}");
        use sqlx::Connection;
        let options = sqlx::mysql::MySqlConnectOptions::new().host("127.0.0.1").port(port)
            .username("root").database("mysql");
        let mut observer = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
        let remaining: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM information_schema.PROCESSLIST WHERE INFO = 'SELECT SLEEP(10)'")
            .fetch_one(&mut observer).await.unwrap();
        assert_eq!(remaining.0, 0, "test query remains active on the server");
        observer.close().await.unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(8));
    }

    #[cfg(feature = "postgres")]
    #[tokio::test]
    #[ignore = "requires disposable localhost PostgreSQL; runs for two minutes"]
    async fn postgres_macro_shared_deadline_stops_second_query_and_later_log() {
        use sqlx::Connection;
        let port: u16 = std::env::var("VEQSQL_MACRO_TEST_PG_PORT").unwrap().parse().unwrap();
        assert_eq!(port, 25496, "dedicated fixture port required");
        let mut admin = sqlx::PgConnection::connect_with(&sqlx::postgres::PgConnectOptions::new()
            .host("127.0.0.1").port(port).username("postgres").database("postgres")
            .ssl_mode(sqlx::postgres::PgSslMode::Disable)).await.unwrap();
        let mut random=[0u8;8]; getrandom::fill(&mut random).unwrap();
        let suffix: String=random.iter().map(|x|format!("{x:02x}")).collect();
        let role=format!("macro_limit_{suffix}");
        sqlx::query(&format!("CREATE ROLE {role} LOGIN")).execute(&mut admin).await.unwrap();
        let dir=tempfile::tempdir().unwrap(); let root=dir.path();
        let registry=root.join("registry.sqlite"); let queries=root.join("queries.sqlite");
        let history=root.join("history.sqlite"); let saved=root.join("saved.sqlite"); let file=root.join("macro.vqm");
        let cfg: crate::ConnConfig=serde_json::from_value(serde_json::json!({
            "id":format!("macro-limit-{suffix}"),"name":"pg","kind":"postgres","host":"127.0.0.1",
            "port":port,"database":"postgres","user":role,"read_only":true,"ssl_mode":"disable"
        })).unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"limit\"\nuse connection \"pg\"\na = query \"slow\"\nlog \"first complete\"\nb = query \"slow\"\nlog \"must not run\"\n").unwrap();
        crate::macro_queries::create(&queries,"slow","SELECT 1 AS value FROM pg_sleep(61)").await.unwrap();
        let key=[11;32];
        let review=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"limit",&registry,&queries,&[cfg.clone()],"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(review,&registry,&queries,&key,&[cfg.clone()],"UTC").await.unwrap();
        let started=std::time::Instant::now();
        let result=super::run_for_zone(&registry,&queries,&history,root,&saved,"limit",&file,&key,&[cfg],"UTC").await;
        let elapsed=started.elapsed();
        assert!(result.is_err(),"macro unexpectedly succeeded");
        assert!(elapsed >= std::time::Duration::from_secs(115) && elapsed < std::time::Duration::from_secs(135),"unexpected elapsed: {elapsed:?}");
        let records=crate::macro_history::recent(&history).await.unwrap();
        let record=records.first().unwrap();
        assert!(record.events.iter().any(|e|e=="first complete"),"{:?}",record.events);
        assert!(!record.events.iter().any(|e|e=="must not run"),"{:?}",record.events);
        assert!(matches!(record.error_code.as_deref(),Some("QUERY_TIMEOUT" | "QUERY_CANCEL_FAILED" | "MACRO_TIMEOUT")),"{:?}",record.error_code);
        sqlx::query(&format!("DROP ROLE {role}")).execute(&mut admin).await.unwrap();
    }

    #[cfg(feature = "postgres")]
    #[tokio::test]
    #[ignore = "requires a disposable localhost PostgreSQL instance"]
    async fn postgres_macro_timeout_sends_protocol_cancel() {
        let port: u16 = std::env::var("VEQSQL_MACRO_TEST_PG_PORT").unwrap().parse().unwrap();
        let cfg: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"macro-cancel","name":"macro-cancel","kind":"postgres",
            "host":"127.0.0.1","port":port,"database":"postgres","user":"postgres",
            "read_only":true,"ssl_mode":"disable"
        })).unwrap();
        let mut session = crate::Session::open(cfg).await.unwrap();
        let started = std::time::Instant::now();
        let result = super::run_query_with_deadline(&mut session,"SELECT pg_sleep(10)",&[],
            std::time::Duration::from_millis(150)).await;
        assert!(matches!(result,Err("QUERY_TIMEOUT")),"{result:?}");
        assert!(started.elapsed() < std::time::Duration::from_secs(8));
    }

    #[cfg(feature = "mssql")]
    #[tokio::test]
    async fn macro_does_not_submit_query_when_already_cancelled_or_expired() {
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        struct CountingDriver { submitted: Arc<AtomicBool>, cancel: Arc<AtomicBool> }
        #[async_trait::async_trait]
        impl crate::drivers::Driver for CountingDriver {
            fn cancellation_flag(&self) -> Option<Arc<AtomicBool>> { Some(self.cancel.clone()) }
            async fn execute(&mut self, _: &str, _: &[crate::BindValue], _: usize) -> crate::Result<crate::QueryResult> {
                self.submitted.store(true, Ordering::Release); Ok(crate::QueryResult::default())
            }
            fn placeholder_style(&self) -> crate::sqlutil::Placeholder { crate::sqlutil::Placeholder::AtP }
            async fn begin(&mut self) -> crate::Result<()> { Ok(()) }
            async fn commit(&mut self) -> crate::Result<()> { Ok(()) }
            async fn rollback(&mut self) -> crate::Result<()> { Ok(()) }
            async fn list_children(&mut self, _: &[String]) -> crate::Result<Vec<crate::Node>> { Ok(vec![]) }
            async fn schema(&mut self) -> crate::Result<crate::Schema> { Ok(crate::Schema::default()) }
            async fn ping(&mut self) -> crate::Result<()> { Ok(()) }
        }
        let submitted=Arc::new(AtomicBool::new(false));
        let config:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"fake","name":"fake","kind":"mssql","host":"test","user":"reader","read_only":true})).unwrap();
        let driver=CountingDriver{submitted:submitted.clone(),cancel:Arc::new(AtomicBool::new(false))};
        let mut session=crate::Session::with_test_driver(config,Box::new(driver));
        let stop=AtomicBool::new(true);
        assert!(matches!(super::run_query_with_cancel(&mut session,"SELECT 1",&[],std::time::Duration::from_secs(1),Some(&stop)).await,Err("CANCELLED")));
        assert!(!submitted.load(Ordering::Acquire));
        stop.store(false,Ordering::Release);
        assert!(matches!(super::run_query_with_cancel(&mut session,"SELECT 1",&[],std::time::Duration::ZERO,Some(&stop)).await,Err("QUERY_TIMEOUT")));
        assert!(!submitted.load(Ordering::Acquire));
    }

    #[cfg(feature = "mssql")]
    #[tokio::test]
    async fn macro_discards_result_if_stop_arrives_as_query_finishes() {
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        struct FinishingDriver { stop: Arc<AtomicBool>, cancel: Arc<AtomicBool> }
        #[async_trait::async_trait]
        impl crate::drivers::Driver for FinishingDriver {
            fn cancellation_flag(&self) -> Option<Arc<AtomicBool>> { Some(self.cancel.clone()) }
            async fn execute(&mut self, _: &str, _: &[crate::BindValue], _: usize) -> crate::Result<crate::QueryResult> {
                self.stop.store(true, Ordering::Release);
                Ok(crate::QueryResult::default())
            }
            fn placeholder_style(&self) -> crate::sqlutil::Placeholder { crate::sqlutil::Placeholder::AtP }
            async fn begin(&mut self) -> crate::Result<()> { Ok(()) }
            async fn commit(&mut self) -> crate::Result<()> { Ok(()) }
            async fn rollback(&mut self) -> crate::Result<()> { Ok(()) }
            async fn list_children(&mut self, _: &[String]) -> crate::Result<Vec<crate::Node>> { Ok(vec![]) }
            async fn schema(&mut self) -> crate::Result<crate::Schema> { Ok(crate::Schema::default()) }
            async fn ping(&mut self) -> crate::Result<()> { Ok(()) }
        }
        let stop=Arc::new(AtomicBool::new(false));
        let config:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"fake","name":"fake","kind":"mssql","host":"test","user":"reader","read_only":true})).unwrap();
        let driver=FinishingDriver{stop:stop.clone(),cancel:Arc::new(AtomicBool::new(false))};
        let mut session=crate::Session::with_test_driver(config,Box::new(driver));
        let result=super::run_query_with_cancel(&mut session,"SELECT 1",&[],std::time::Duration::from_secs(1),Some(&stop)).await;
        assert!(matches!(result,Err("CANCELLED")),"{result:?}");
    }

    #[cfg(feature = "mssql")]
    #[tokio::test]
    async fn macro_mssql_stalled_query_sends_interrupt_and_reports_unconfirmed() {
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        struct StalledDriver { cancel: Arc<AtomicBool>, interrupted: Arc<AtomicBool> }
        #[async_trait::async_trait]
        impl crate::drivers::Driver for StalledDriver {
            fn cancellation_flag(&self) -> Option<Arc<AtomicBool>> { Some(self.cancel.clone()) }
            fn supports_inflight_interrupt(&self) -> bool { true }
            async fn interrupt_inflight(&mut self) -> crate::Result<()> {
                self.interrupted.store(true, Ordering::Release); Ok(())
            }
            async fn execute(&mut self, _: &str, _: &[crate::BindValue], _: usize) -> crate::Result<crate::QueryResult> {
                std::future::pending().await
            }
            fn placeholder_style(&self) -> crate::sqlutil::Placeholder { crate::sqlutil::Placeholder::AtP }
            async fn begin(&mut self) -> crate::Result<()> { Ok(()) }
            async fn commit(&mut self) -> crate::Result<()> { Ok(()) }
            async fn rollback(&mut self) -> crate::Result<()> { Ok(()) }
            async fn list_children(&mut self, _: &[String]) -> crate::Result<Vec<crate::Node>> { Ok(vec![]) }
            async fn schema(&mut self) -> crate::Result<crate::Schema> { Ok(crate::Schema::default()) }
            async fn ping(&mut self) -> crate::Result<()> { Ok(()) }
        }
        let cancel=Arc::new(AtomicBool::new(false)); let interrupted=Arc::new(AtomicBool::new(false));
        let config:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"fake","name":"fake","kind":"mssql","host":"test","user":"reader","read_only":true})).unwrap();
        let driver=StalledDriver{cancel:cancel.clone(),interrupted:interrupted.clone()};
        let mut session=crate::Session::with_test_driver(config,Box::new(driver));
        let result=tokio::time::timeout(std::time::Duration::from_secs(2),
            super::run_query_with_cancel(&mut session,"SELECT 1",&[],std::time::Duration::from_millis(30),None)).await.unwrap();
        assert!(matches!(result,Err("QUERY_CANCEL_FAILED")),"{result:?}");
        assert!(cancel.load(Ordering::Acquire));
        assert!(interrupted.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn mssql_cancel_is_unconfirmed_even_if_driver_returns_or_stalls() {
        let grace = std::time::Duration::from_millis(10);
        assert_eq!(super::finish_mssql_cancel(async { Err::<(), _>(crate::Error::CancellationOutcomeUnknown) }, grace).await, "QUERY_CANCEL_FAILED");
        assert_eq!(super::finish_mssql_cancel(async { Ok::<(), crate::Error>(()) }, grace).await, "QUERY_CANCEL_FAILED");
        let started = std::time::Instant::now();
        assert_eq!(super::finish_mssql_cancel(std::future::pending::<()>(), grace).await, "QUERY_CANCEL_FAILED");
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn network_cancel_requires_a_confirmed_query_outcome() {
        assert!(super::confirmed_query_completion(&[Ok(crate::QueryResult::default())]));
        assert!(super::confirmed_query_completion(&[Err(crate::Error::Cancelled)]));
        assert!(!super::confirmed_query_completion(&[]));
        assert!(!super::confirmed_query_completion(&[Err(crate::Error::CancellationOutcomeUnknown)]));
        assert!(!super::confirmed_query_completion(&[Err(crate::Error::Connect("disconnected".into()))]));
        assert!(!super::confirmed_query_completion(&[Err(crate::Error::Sql("connection lost".into()))]));
    }

    #[tokio::test]
    async fn bound_queries_do_not_open_unused_default_connection() {
        let dir=tempfile::tempdir().unwrap(); let root=dir.path();
        let actual=root.join("actual.sqlite"); std::fs::File::create(&actual).unwrap();
        let missing=root.join("missing.sqlite");
        let default:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"default","name":"default","kind":"sqlite","database":missing.to_str().unwrap()})).unwrap();
        let bound:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"bound","name":"bound","kind":"sqlite","database":actual.to_str().unwrap()})).unwrap();
        let connections=[default,bound]; let key=[11;32];
        let registry=root.join("registry.sqlite"); let queries=root.join("queries.sqlite");
        let history=root.join("history.sqlite"); let saved=root.join("saved.sqlite"); let file=root.join("macro.vqm");
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"default\"\nrows = query \"q\"\n").unwrap();
        crate::macro_queries::create(&queries,"q","SELECT 42 AS value").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&queries,"q","SELECT 42 AS value",None,Some("bound")).await.unwrap();
        let preview=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(preview,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        let result=super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC").await.unwrap();
        assert_eq!(result.results[0].rows[0][0],crate::Value::Int(42));
        let tag=crate::macro_registry::load(&registry,"m").await.unwrap().unwrap().tag;
        let scheduled=super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC",&tag).await.unwrap();
        assert_eq!(scheduled.results[0].rows[0][0],crate::Value::Int(42));
        assert!(!missing.exists());
        // Removing the binding invalidates the existing approval; after a new
        // approval the query must use the default and fail if it is missing.
        crate::macro_queries::set_connection_if_unchanged(&queries,"q","SELECT 42 AS value",Some("bound"),None).await.unwrap();
        assert!(super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC").await.is_err());
        let preview=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(preview,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        let error=super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC").await.unwrap_err();
        assert!(error.contains("CONNECT_FAILED"),"{error}");
        assert!(!missing.exists());
    }

    #[tokio::test]
    async fn bound_queries_use_their_approved_sqlite_connections() {
        use sqlx::{Connection, Executor};
        let dir = tempfile::tempdir().unwrap(); let root = dir.path();
        let a = root.join("a.sqlite"); let b = root.join("b.sqlite");
        for (path,value) in [(&a,"first"),(&b,"second")] {
            let mut db = sqlx::SqliteConnection::connect_with(&sqlx::sqlite::SqliteConnectOptions::new()
                .filename(path).create_if_missing(true)).await.unwrap();
            db.execute("CREATE TABLE sample(value TEXT)").await.unwrap();
            sqlx::query("INSERT INTO sample VALUES(?)").bind(value).execute(&mut db).await.unwrap();
        }
        let config = |id: &str, path: &std::path::Path| -> crate::ConnConfig {
            serde_json::from_value(serde_json::json!({"id":id,"name":id,"kind":"sqlite","database":path.to_str().unwrap()})).unwrap()
        };
        let first = config("first",&a); let second = config("second",&b);
        let connections = [first.clone(),second.clone()];
        let registry=root.join("registry.sqlite"); let queries=root.join("queries.sqlite");
        let history=root.join("history.sqlite"); let saved=root.join("saved.sqlite");
        let file=root.join("macro.vqm"); let key=[11;32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"first\"\na = query \"one\"\nb = query \"two\"\n").unwrap();
        crate::macro_queries::create(&queries,"one","SELECT value FROM sample").await.unwrap();
        crate::macro_queries::create(&queries,"two","SELECT value FROM sample").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&queries,"two","SELECT value FROM sample",None,Some("second")).await.unwrap();
        let prepared=crate::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&connections,"UTC").await.unwrap();
        crate::macro_execution::confirm_approval_for_zone(prepared,&registry,&queries,&key,&connections,"UTC").await.unwrap();
        let result=super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC").await.unwrap();
        assert_eq!(result.results.len(),2);
        assert_eq!(result.results[0].rows[0][0],crate::Value::Text("first".into()));
        assert_eq!(result.results[1].rows[0][0],crate::Value::Text("second".into()));
        let tag=crate::macro_registry::load(&registry,"m").await.unwrap().unwrap().tag;
        let schedule=root.join("tasks.sqlite");
        crate::macro_schedule::add(&schedule,&crate::macro_schedule::Task{id:"task".into(),macro_id:"m".into(),interval_seconds:60},crate::macro_schedule::TaskLimit::Free,&tag).await.unwrap();
        assert!(crate::macro_schedule::claim_due(&schedule,"task",100,crate::macro_schedule::TaskLimit::Free).await.unwrap().is_none());
        let claim=crate::macro_schedule::claim_due(&schedule,"task",160,crate::macro_schedule::TaskLimit::Free).await.unwrap().unwrap();
        // Neither an interactive nor scheduled run may reuse approval after
        // the query is rebound or its SQL is edited.
        crate::macro_queries::set_connection_if_unchanged(&queries,"two","SELECT value FROM sample",Some("second"),Some("first")).await.unwrap();
        let manual_error=super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC").await.unwrap_err();
        let scheduled_error=super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC",&claim.approval_tag).await.unwrap_err();
        assert_eq!(manual_error,"Macro or its dependencies changed; approve it again");
        assert_eq!(scheduled_error,manual_error);
        let records=crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(records.iter().filter(|entry| entry.error_code.as_deref()==Some("CHANGED_SINCE_APPROVAL")).count(),2);
        crate::macro_queries::set_connection_if_unchanged(&queries,"two","SELECT value FROM sample",Some("first"),Some("second")).await.unwrap();
        crate::macro_queries::update_if_unchanged(&queries,"two","SELECT value FROM sample","SELECT 'changed' AS value").await.unwrap();
        assert!(super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC",&claim.approval_tag).await.is_err());
        crate::macro_queries::update_if_unchanged(&queries,"two","SELECT 'changed' AS value","SELECT value FROM sample").await.unwrap();
        let mut changed = second; changed.database = a.to_string_lossy().into_owned();
        let changed_connections = [first, changed];
        assert!(super::run_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&changed_connections,"UTC").await.is_err());
        assert!(super::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&changed_connections,"UTC",&claim.approval_tag).await.is_err());
    }

    #[tokio::test]
    async fn failed_v2_import_preserves_previous_array_for_catch() {
        let dir=tempfile::tempdir().unwrap(); let root=dir.path();
        let db=root.join("source.sqlite"); std::fs::File::create(&db).unwrap();
        let config:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry=root.join("registry.sqlite"); let queries=root.join("queries.sqlite");
        let history=root.join("history.sqlite"); let saved=root.join("saved.sqlite");
        let csv=root.join("input.csv"); let file=root.join("macro.vqm"); let key=[11;32];
        std::fs::write(&csv,"code,qty\n001,7\n").unwrap();
        let quoted=serde_json::to_string(csv.to_str().unwrap()).unwrap();
        let source=format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\ntry\nload csv {quoted} as rows\nencoding \"utf8\"\ndelimiter \",\"\nheaders true\ntypes text, integer\nreplace \"inventory\"\ncatch problem\nfor item in rows\nlog item.code\nend\nend\n");
        std::fs::write(&file,source).unwrap();
        crate::macro_queries::create(&queries,"q","SELECT 'ORIGINAL' AS code").await.unwrap();
        let prepared=crate::macro_execution::prepare_approval(&file,"m",&queries,&[config.clone()]).await.unwrap();
        crate::macro_execution::confirm_approval(prepared,&registry,&queries,&key,&[config.clone()]).await.unwrap();
        super::run(&registry,&queries,&history,root,&saved,"m",&file,&key,&[config.clone()]).await.unwrap();
        let mut conn=sqlx::SqliteConnection::connect_with(&sqlx::sqlite::SqliteConnectOptions::new().filename(&saved)).await.unwrap();
        sqlx::query("CREATE UNIQUE INDEX inventory_code_unique ON inventory(code)").execute(&mut conn).await.unwrap();
        drop(conn);
        std::fs::write(&csv,"code,qty\n002,8\n002,9\n").unwrap();
        let run=super::run(&registry,&queries,&history,root,&saved,"m",&file,&key,&[config]).await.unwrap();
        let records=crate::macro_history::recent(&history).await.unwrap();
        let record=records.iter().find(|r|r.run_id==run.run_id).unwrap();
        assert!(record.events.iter().any(|e| e=="Handled error: SAVE_FAILED"));
        assert!(record.events.iter().any(|e| e=="ORIGINAL"),"{:?}",record.events);
        assert!(!record.events.iter().any(|e| e=="002"));
    }
    #[tokio::test]
    async fn legacy_scheduled_macro_is_rejected_without_changing_files_or_registration() {
        use crate::macro_schedule::{self, Task, TaskLimit};
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let db = dir.join("source.sqlite");
        std::fs::File::create(&db).unwrap();
        let config: crate::ConnConfig = serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry=dir.join("registry.sqlite"); let queries=dir.join("queries.sqlite");
        let history=dir.join("history.sqlite"); let saved=dir.join("saved.sqlite");
        let schedule=dir.join("schedule.sqlite"); let file=dir.join("legacy.vqm"); let key=[7;32];
        let source="veqsql-macro 1\nmacro \"m\"\nuse connection \"db\"\nrun query \"q\"\ninsert into \"results\"\n";
        std::fs::write(&file,source).unwrap();
        let sql="SELECT 1 AS value";
        crate::macro_queries::create(&queries,"q",sql).await.unwrap();
        let config_bytes=serde_json::to_vec(&config).unwrap();
        let refs=[("q",sql.as_bytes())];
        let input=crate::macro_approval::ApprovalInput { registration_id:"m", macro_path:file.to_str().unwrap(), macro_bytes:source.as_bytes(), connection_id:"db", connection_config:&config_bytes, queries:&refs };
        let tag=crate::macro_approval::create_tag(&key,&input).unwrap();
        crate::macro_registry::save(&registry,&crate::macro_registry::Registration { id:"m".into(),path:file.to_str().unwrap().into(),tag:tag.to_vec() }).await.unwrap();
        macro_schedule::add(&schedule,&Task { id:"task".into(),macro_id:"m".into(),interval_seconds:60 },TaskLimit::Free,&tag).await.unwrap();
        assert!(macro_schedule::claim_due(&schedule,"task",100,TaskLimit::Free).await.unwrap().is_none());
        let claim=macro_schedule::claim_due(&schedule,"task",160,TaskLimit::Free).await.unwrap().unwrap();
        let error=super::run_scheduled_for_zone(&registry,&queries,&history,dir,&saved,"m",&file,&key,&[config],"UTC",&claim.approval_tag).await.unwrap_err();
        assert!(error.contains("migrate legacy macros"),"{error}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(),source);
        assert!(!saved.exists());
        assert_eq!(crate::macro_registry::load(&registry,"m").await.unwrap().unwrap().tag,tag);
        assert!(macro_schedule::claim_due(&schedule,"task",220,TaskLimit::Free).await.unwrap().is_some());
        let records=crate::macro_history::recent(&history).await.unwrap();
        assert!(records.iter().any(|r|r.error_code.as_deref()==Some("APPROVAL_UNAVAILABLE")));
    }
    #[tokio::test]
    async fn v2_debugger_steps_and_inspects_last_query_result() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        std::fs::File::create(&db).unwrap();
        let config:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [7; 32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\n-- comment\nresult = query \"q\"\nlog \"after\"\n").unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT 123 AS value")
            .await
            .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let (handle, mut endpoint) = crate::macro_debug::channel(vec![6]).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let connections = [config];
        let run = super::run_for_zone_debug(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &connections,
            "UTC",
            &stop,
            &mut endpoint,
        );
        let client = async {
            async fn wait(handle: &crate::macro_debug::DebugHandle, line: usize) {
                tokio::time::timeout(std::time::Duration::from_secs(5),async {loop {if matches!(handle.status().unwrap(),crate::macro_debug::DebugStatus::Paused{line:n,..} if n==line){break;}tokio::time::sleep(std::time::Duration::from_millis(10)).await;}}).await.unwrap();
            }
            wait(&handle, 5).await;
            handle.resume(false).unwrap();
            wait(&handle, 6).await;
            assert!(matches!(
                handle.inspect("result".into()).await.unwrap(),
                crate::macro_debug::DebugValue::Table { total_rows: 1, .. }
            ));
            handle.resume(false).unwrap();
        };
        let (result, ()) = tokio::join!(run, client);
        assert!(result.is_ok());
    }
    #[tokio::test]
    async fn v2_debugger_uses_approved_query_and_inspects_paused_values() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        std::fs::File::create(&db).unwrap();
        let config:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [7; 32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\namount = 42\nrows = query \"q\"\nfor row in rows\nlog row.name\nend\n").unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT 'Alice' AS name")
            .await
            .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let (handle, mut endpoint) = crate::macro_debug::channel(vec![7]).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let connections = [config];
        let run = super::run_for_zone_debug(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &connections,
            "UTC",
            &stop,
            &mut endpoint,
        );
        let client = async {
            async fn wait(handle: &crate::macro_debug::DebugHandle, line: usize) {
                tokio::time::timeout(std::time::Duration::from_secs(5),async {
                    loop { if matches!(handle.status().unwrap(),crate::macro_debug::DebugStatus::Paused {line:n,..} if n==line) {break;} tokio::time::sleep(std::time::Duration::from_millis(10)).await; }
                }).await.unwrap();
            }
            wait(&handle, 4).await;
            handle.resume(true).unwrap();
            assert!(handle.resume(true).is_err());
            wait(&handle, 5).await;
            assert!(
                matches!(handle.inspect("amount".into()).await.unwrap(),crate::macro_debug::DebugValue::Scalar {value} if value=="42")
            );
            handle.resume(false).unwrap();
            wait(&handle, 7).await;
            assert!(matches!(
                handle.inspect("rows".into()).await.unwrap(),
                crate::macro_debug::DebugValue::Table { total_rows: 1, .. }
            ));
            assert!(
                matches!(handle.inspect("row.name".into()).await.unwrap(),crate::macro_debug::DebugValue::Scalar {value} if value=="Alice")
            );
            handle.resume(false).unwrap();
        };
        let (out, ()) = tokio::join!(run, client);
        assert!(out.is_ok());
        assert!(matches!(
            handle.status().unwrap(),
            crate::macro_debug::DebugStatus::Finished
        ));
        let (cancel_handle, mut cancel_endpoint) = crate::macro_debug::channel(vec![]).unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let run = super::run_for_zone_debug(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &connections,
            "UTC",
            &cancel,
            &mut cancel_endpoint,
        );
        let client = async {
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                loop {
                    if matches!(
                        cancel_handle.status().unwrap(),
                        crate::macro_debug::DebugStatus::Paused { .. }
                    ) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            cancel.store(true, std::sync::atomic::Ordering::Release);
        };
        let (out, ()) = tokio::join!(run, client);
        assert!(out.unwrap_err().contains("CANCELLED"));
        assert!(matches!(
            cancel_handle.status().unwrap(),
            crate::macro_debug::DebugStatus::Finished
        ));
    }

    #[tokio::test]
    async fn approved_v2_command_and_try_catch_run_and_record_handled_errors() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite"); std::fs::File::create(&db).unwrap();
        let config: crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry=dir.path().join("registry.sqlite"); let queries=dir.path().join("queries.sqlite");
        let history=dir.path().join("history.sqlite"); let file=dir.path().join("macro.vqm"); let key=[7;32];
        #[cfg(windows)] let fail="exit /b 7";
        #[cfg(unix)] let fail="exit 7";
        let source=format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nstatus = command \"echo hello\"\nlog status\ntry\n  status = command \"{fail}\"\ncatch problem\n  log problem\n  log status\nend\n");
        std::fs::write(&file, &source).unwrap();
        let prepared=crate::macro_execution::prepare_approval(&file,"m",&queries,&[config.clone()]).await.unwrap();
        crate::macro_execution::confirm_approval(prepared,&registry,&queries,&key,&[config.clone()]).await.unwrap();
        super::run(&registry,&queries,&history,dir.path(),&dir.path().join("saved.sqlite"),"m",&file,&key,&[config.clone()]).await.unwrap();
        let records=crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(records[0].status,"succeeded");
        assert!(records[0].events.iter().any(|e|e=="COMMAND_EXIT_NONZERO"));
        assert!(records[0].events.iter().any(|e|e=="7"));
        assert!(records[0].events.iter().any(|e|e=="0"));
        crate::macro_queries::create(&queries,"bad","SELECT * FROM missing_table").await.unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\ntry\n  rows = query \"bad\"\ncatch problem\n  log problem\nend\n").unwrap();
        assert!(super::run(&registry,&queries,&history,dir.path(),&dir.path().join("saved.sqlite"),"m",&file,&key,&[config.clone()]).await.is_err());
        let prepared=crate::macro_execution::prepare_approval(&file,"m",&queries,&[config.clone()]).await.unwrap();
        crate::macro_execution::confirm_approval(prepared,&registry,&queries,&key,&[config.clone()]).await.unwrap();
        super::run(&registry,&queries,&history,dir.path(),&dir.path().join("saved.sqlite"),"m",&file,&key,&[config]).await.unwrap();
        assert!(crate::macro_history::recent(&history).await.unwrap()[0].events.iter().any(|e|e=="QUERY_FAILED"));
    }
    #[tokio::test]
    async fn v2_truncated_query_stops_before_using_partial_rows() {
        let dir=tempfile::tempdir().unwrap(); let root=dir.path();
        let db=root.join("source.sqlite"); std::fs::File::create(&db).unwrap();
        let config:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry=root.join("registry.sqlite"); let queries=root.join("queries.sqlite");
        let history=root.join("history.sqlite"); let file=root.join("macro.vqm"); let key=[7;32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"many\"\nlog \"must not run\"\n").unwrap();
        crate::macro_queries::create(&queries,"many","WITH RECURSIVE x(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM x WHERE n<100001) SELECT n FROM x").await.unwrap();
        let prepared=crate::macro_execution::prepare_approval(&file,"m",&queries,&[config.clone()]).await.unwrap();
        crate::macro_execution::confirm_approval(prepared,&registry,&queries,&key,&[config.clone()]).await.unwrap();
        let error=super::run(&registry,&queries,&history,root,&root.join("saved.sqlite"),"m",&file,&key,&[config]).await.unwrap_err();
        assert!(error.contains("RESULT_INCOMPLETE"),"{error}");
        let records=crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(records[0].error_code.as_deref(),Some("RESULT_INCOMPLETE"));
        assert!(!records[0].events.iter().any(|event|event.contains("must not run")));
    }

    #[tokio::test]
    async fn v2_rejects_later_unsafe_query_before_any_steps() {
        use sqlx::Connection;
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut source = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TABLE items(id INTEGER)")
            .execute(&mut source)
            .await
            .unwrap();
        sqlx::query("INSERT INTO items VALUES(1)")
            .execute(&mut source)
            .await
            .unwrap();
        let config:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [7; 32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nfirst = query \"safe\"\nlog \"prior\"\nsecond = query \"unsafe\"\n").unwrap();
        crate::macro_queries::create(&queries, "safe", "SELECT id FROM items")
            .await
            .unwrap();
        crate::macro_queries::create(&queries, "unsafe", "DELETE FROM items")
            .await
            .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let error = super::run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config],
        )
        .await
        .unwrap_err();
        assert!(error.contains("UNSAFE_QUERY"));
        let entries = crate::macro_history::recent(&history).await.unwrap();
        assert!(entries[0].events.is_empty());
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM items")
            .fetch_one(&mut source)
            .await
            .unwrap();
        assert_eq!(count, 1);
    }
    #[tokio::test]
    async fn v2_sqlite_parameter_types_are_bound_without_losing_text_or_decimal() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        std::fs::File::create(&db).unwrap();
        let config:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [7; 32];
        std::fs::write(&file, "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nwith amount = 9007199254740993.01\nwith day = date(\"2026-11-28\")\nwith stamp = datetime(\"2026-11-28 12:30:00\")\nwith flag = true\nwith nothing = null\nwith text = \"  a'b  \"\n").unwrap();
        crate::macro_queries::create(&queries,"q","SELECT :amount AS amount, :day AS day, :stamp AS stamp, :flag AS flag, :nothing IS NULL AS is_null, :text AS text").await.unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let output = super::run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config],
        )
        .await
        .unwrap();
        let row = &output.results[0].rows[0];
        assert_eq!(row[0].display(), "9007199254740993.01");
        assert_eq!(row[1].display(), "2026-11-28");
        assert_eq!(row[2].display(), "2026-11-28 12:30:00");
        assert_eq!(row[3].display(), "1");
        assert_eq!(row[4].display(), "1");
        assert_eq!(row[5].display(), "  a'b  ");
    }
    #[tokio::test]
    async fn v2_loop_binds_row_values_as_parameters_without_sql_injection() {
        use sqlx::Connection;
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut source = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TABLE items(name TEXT)")
            .execute(&mut source)
            .await
            .unwrap();
        let literal = "x' OR 1=1 --";
        sqlx::query("INSERT INTO items VALUES (?),('other')")
            .bind(literal)
            .execute(&mut source)
            .await
            .unwrap();
        drop(source);
        let config:crate::ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [7; 32];
        std::fs::write(&file, "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nnames = query \"input\"\nfor item in names\nfound = query \"lookup\"\nwith name = item.name\nfor row in found\nlog row.name\nend\nend\n").unwrap();
        crate::macro_queries::create(
            &queries,
            "input",
            "SELECT name FROM items WHERE name <> 'other'",
        )
        .await
        .unwrap();
        crate::macro_queries::create(
            &queries,
            "lookup",
            "SELECT name FROM items WHERE name = :name",
        )
        .await
        .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let output = super::run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config],
        )
        .await
        .unwrap();
        let entries = crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(
            entries
                .iter()
                .find(|e| e.run_id == output.run_id)
                .unwrap()
                .events,
            [literal]
        );
    }
    #[tokio::test]
    async fn v2_comparison_saves_baseline_and_branches_on_changes() {
        use sqlx::Connection;
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut source = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TABLE items(id INTEGER, value TEXT)")
            .execute(&mut source)
            .await
            .unwrap();
        sqlx::query("INSERT INTO items VALUES(1,'old')")
            .execute(&mut source)
            .await
            .unwrap();
        let config: crate::ConnConfig = serde_json::from_value(serde_json::json!({"id":"db", "name":"db", "kind":"sqlite", "database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [7; 32];
        std::fs::write(&file, "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nsave rows into \"inventory\"\ncompare \"inventory\"\nkey \"id\"\nwith previous\nif differences > 0\nlog \"changed\"\nelse\nlog \"same\"\nend\n").unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT id,value FROM items")
            .await
            .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        assert_eq!(prepared.preview.saved_arrays, ["inventory"]);
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let first = super::run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(first.baseline_stopped);
        let second = super::run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(second.comparisons[0].differences(), Some(0));
        sqlx::query("UPDATE items SET value='new' WHERE id=1")
            .execute(&mut source)
            .await
            .unwrap();
        let third = super::run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(third.comparisons[0].differences(), Some(1));
        let entries = crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(
            entries
                .iter()
                .find(|e| e.run_id == second.run_id)
                .unwrap()
                .events,
            ["same"]
        );
        assert_eq!(
            entries
                .iter()
                .find(|e| e.run_id == third.run_id)
                .unwrap()
                .events,
            ["changed"]
        );
        sqlx::query("INSERT INTO items VALUES(1,'duplicate')")
            .execute(&mut source)
            .await
            .unwrap();
        let failure = super::run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config],
        )
        .await
        .unwrap_err();
        assert!(failure.contains("COMPARE_FAILED"));
        let entries = crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(entries[0].error_code.as_deref(), Some("COMPARE_FAILED"));
        assert!(entries[0].events.is_empty());
    }
    #[tokio::test]
    async fn manual_stop_interrupts_running_sqlite_query() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        std::fs::File::create(&db).unwrap();
        let config: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"db", "name":"db", "kind":"sqlite", "database":db.to_str().unwrap(), "read_only":true
        })).unwrap();
        let mut session = crate::Session::open(config).await.unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let trigger = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            trigger.store(true, Ordering::Release);
        });
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), super::run_query_with_cancel(
            &mut session, "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT sum(x) FROM n",
            &[], std::time::Duration::from_secs(120), Some(&stop),
        )).await.expect("SQLite did not acknowledge stop");
        assert_eq!(result.unwrap_err(), "CANCELLED");
    }
    #[tokio::test]
    async fn v2_manual_stop_is_recorded_without_executing_query() {
        use std::sync::atomic::AtomicBool;
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        std::fs::File::create(&db).unwrap();
        let config: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"db", "name":"db", "kind":"sqlite", "database":db.to_str().unwrap()
        }))
        .unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [7; 32];
        std::fs::write(
            &file,
            "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nlog \"must-not-run\"\nrows = query \"q\"\n",
        )
        .unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT 1")
            .await
            .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let stop = AtomicBool::new(true);
        let error = super::run_for_zone_with_cancel(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
            "UTC",
            &stop,
        )
        .await
        .unwrap_err();
        assert!(error.contains("CANCELLED"));
        let entries = crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(entries[0].error_code.as_deref(), Some("CANCELLED"));
        assert!(!entries[0].events.iter().any(|event|event.contains("must-not-run")));
        assert!(!saved.exists());
        let tag = crate::macro_registry::load(&registry, "m")
            .await
            .unwrap()
            .unwrap()
            .tag;
        let stale = super::run_scheduled_for_zone_with_cancel(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
            "UTC",
            &[0; 32],
            &stop,
        )
        .await
        .unwrap_err();
        assert!(stale.contains("Task approval changed"));
        let stopped = super::run_scheduled_for_zone_with_cancel(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config],
            "UTC",
            &tag,
            &stop,
        )
        .await
        .unwrap_err();
        assert!(stopped.contains("CANCELLED"));
        let entries=crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(entries[0].error_code.as_deref(),Some("CANCELLED"));
        assert!(!entries[0].events.iter().any(|event|event.contains("must-not-run")));
        assert!(!saved.exists());
    }
    #[tokio::test]
    async fn v2_approved_sqlite_query_runs_loop_and_records_selected_rows() {
        use calamine::Reader;
        use sqlx::Connection;
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut source = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TABLE sales (customer TEXT, amount REAL)")
            .execute(&mut source)
            .await
            .unwrap();
        sqlx::query("INSERT INTO sales VALUES ('small', 10), ('large', 1500000)")
            .execute(&mut source)
            .await
            .unwrap();
        drop(source);
        let config: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"db", "name":"db", "kind":"sqlite", "database":db.to_str().unwrap()
        }))
        .unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [7; 32];
        let export = dir.path().join("sales.xlsx");
        let path = serde_json::to_string(export.to_str().unwrap()).unwrap();
        std::fs::write(&file, format!("-- header\nveqsql-macro 2\nmacro \"sales\" // name\nuse connection \"db\"\n/* run query */\nrows = query \"sales\"\nfor row in rows\nif row.amount >= 1000000.00 and today >= date(\"2000-01-01\")\nlog row.customer\nexport excel {path} from rows\nelse\nlog \"below\"\nend\nend\n")).unwrap();
        crate::macro_queries::create(
            &queries,
            "sales",
            "SELECT customer, amount FROM sales ORDER BY amount",
        )
        .await
        .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        assert_eq!(prepared.preview.queries.len(), 1);
        assert_eq!(prepared.preview.exports, [export.to_str().unwrap()]);
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let output = super::run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(output.results.len(), 1);
        assert_eq!(output.exports, [export.to_str().unwrap()]);
        let original_export = std::fs::read(&export).unwrap();
        assert!(!original_export.is_empty());
        let mut workbook = calamine::open_workbook_auto(&export).unwrap();
        let first_sheet = workbook.sheet_names()[0].clone();
        let sheet = workbook.worksheet_range(&first_sheet).unwrap();
        assert!(sheet
            .rows()
            .any(|row| row.iter().any(|cell| cell.to_string() == "large")));
        let entries = crate::macro_history::recent(&history).await.unwrap();
        let entry = entries.iter().find(|e| e.run_id == output.run_id).unwrap();
        assert_eq!(entry.status, "succeeded");
        assert_eq!(entry.events, ["below", "large"]);
        assert!(super::run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()]
        )
        .await
        .unwrap_err()
        .contains("EXPORT_FAILED"));
        assert_eq!(std::fs::read(&export).unwrap(), original_export);
        std::fs::write(
            &file,
            "veqsql-macro 2\nmacro \"sales\"\nuse connection \"db\"\nlog \"tampered\"\n",
        )
        .unwrap();
        assert!(super::run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .is_err());
    }
    #[tokio::test]
    async fn missed_schedule_is_recorded_as_skipped_without_running() {
        let dir = tempfile::tempdir().unwrap();
        let history = dir.path().join("history.sqlite");
        super::record_preflight(&history, dir.path(), "daily", "MISSED_SCHEDULE", true)
            .await
            .unwrap();
        let rows = crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].status, "skipped");
        assert_eq!(rows[0].error_code.as_deref(), Some("MISSED_SCHEDULE"));
    }
    #[tokio::test]
    async fn unsupported_connections_are_rejected_before_open_and_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [4; 32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nsave rows into \"never\"\n").unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT 1 AS value")
            .await
            .unwrap();
        for (kind, database) in [
            ("postgres", "db"),
            ("mysql", "db"),
            ("mssql", "db"),
            ("odbc", "db"),
            ("sqlite", ":memory:"),
        ] {
            let config: super::ConnConfig = serde_json::from_value(
                serde_json::json!({"id":"db","name":"db","kind":kind,"database":database}),
            )
            .unwrap();
            assert!(!super::supports_connection(&config));
            let prepared =
                crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                    .await
                    .unwrap();
            crate::macro_execution::confirm_approval(
                prepared,
                &registry,
                &queries,
                &key,
                &[config.clone()],
            )
            .await
            .unwrap();
            assert_eq!(
                super::run(
                    &registry,
                    &queries,
                    &history,
                    dir.path(),
                    &saved,
                    "m",
                    &file,
                    &key,
                    &[config]
                )
                .await
                .unwrap_err(),
                "This macro connection is not supported yet"
            );
            assert!(!saved.exists());
        }
        let entries = crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(
            entries
                .iter()
                .filter(
                    |entry| entry.error_code.as_deref() == Some("UNSUPPORTED_CONNECTION")
                        && entry.status == "failed"
                )
                .count(),
            5
        );
        let sqlite: super::ConnConfig = serde_json::from_value(
            serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":"data.sqlite"}),
        )
        .unwrap();
        assert!(super::supports_connection(&sqlite));
    }
    use super::*;
    use sqlx::Connection;

    #[tokio::test]
    async fn oversized_legacy_approval_stops_before_query_or_save() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let key = [13; 32];
        let sql = format!("SELECT {}", " ".repeat(256 * 1024 - 7));
        crate::macro_queries::create(&queries, "q", &sql)
            .await
            .unwrap();
        let source = format!(
            "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\n{}",
            "rows = query \"q\"\n".repeat(64)
        );
        std::fs::write(&file, &source).unwrap();
        let config_bytes = serde_json::to_vec(&config).unwrap();
        let references = vec![("q", sql.as_bytes()); 64];
        let input = crate::macro_approval::ApprovalInput {
            registration_id: "m",
            macro_path: file.to_str().unwrap(),
            macro_bytes: source.as_bytes(),
            connection_id: "db",
            connection_config: &config_bytes,
            queries: &references,
        };
        let tag = crate::macro_approval::create_tag(&key, &input).unwrap();
        crate::macro_registry::save(
            &registry,
            &crate::macro_registry::Registration {
                id: "m".into(),
                path: file.to_str().unwrap().into(),
                tag: tag.to_vec(),
            },
        )
        .await
        .unwrap();
        let error = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config],
        )
        .await
        .unwrap_err();
        assert_eq!(error, "Registered queries exceed the macro size limit");
        assert!(!saved.exists());
        let entries = macro_history::recent(&history).await.unwrap();
        assert_eq!(
            entries[0].error_code.as_deref(),
            Some("APPROVAL_UNAVAILABLE")
        );
    }

    #[tokio::test]
    async fn timed_out_sqlite_query_is_interrupted_before_returning() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut writer = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true)
                .busy_timeout(std::time::Duration::from_millis(500)),
        )
        .await
        .unwrap();
        sqlx::query("PRAGMA journal_mode=DELETE")
            .execute(&mut writer)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE items(id INTEGER)")
            .execute(&mut writer)
            .await
            .unwrap();
        sqlx::query("INSERT INTO items VALUES(1)")
            .execute(&mut writer)
            .await
            .unwrap();
        let mut control = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .read_only(true),
        )
        .await
        .unwrap();
        sqlx::query("BEGIN").execute(&mut control).await.unwrap();
        let _: i64 = sqlx::query_scalar("SELECT id FROM items")
            .fetch_one(&mut control)
            .await
            .unwrap();
        assert!(
            sqlx::query("BEGIN EXCLUSIVE")
                .execute(&mut writer)
                .await
                .is_err(),
            "control reader must block exclusive writes"
        );
        sqlx::query("ROLLBACK").execute(&mut control).await.unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap(),"read_only":true})).unwrap();
        let mut session = Session::open(config).await.unwrap();
        let flag = session.cancellation_flag().unwrap();
        let started = std::time::Instant::now();
        let result=tokio::time::timeout(std::time::Duration::from_secs(5),run_query_with_deadline(&mut session,
            "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT sum(items.id*n.x) FROM items CROSS JOIN n",
            &[],std::time::Duration::from_millis(20))).await.expect("SQLite did not acknowledge cancellation");
        assert_eq!(result.unwrap_err(), "QUERY_TIMEOUT");
        assert!(flag.load(std::sync::atomic::Ordering::Acquire));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        // DELETE journal mode makes a lingering reader block this exclusive transaction.
        sqlx::query("BEGIN EXCLUSIVE")
            .execute(&mut writer)
            .await
            .unwrap();
        sqlx::query("UPDATE items SET id=2")
            .execute(&mut writer)
            .await
            .unwrap();
        sqlx::query("COMMIT").execute(&mut writer).await.unwrap();
    }

    #[tokio::test]
    async fn invalid_time_zone_is_recorded_as_unknown_and_never_executes() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let error = run_for_zone(
            &registry,
            &dir.path().join("queries.sqlite"),
            &history,
            dir.path(),
            &saved,
            "m",
            &dir.path().join("macro.vqm"),
            &[1; 32],
            &[],
            "Not/AZone",
        )
        .await
        .unwrap_err();
        assert_eq!(error, "Invalid macro time zone");
        assert!(!saved.exists());
        let entries = macro_history::recent(&history).await.unwrap();
        assert_eq!(entries[0].timezone, "UNKNOWN");
        assert_eq!(
            entries[0].error_code.as_deref(),
            Some("APPROVAL_UNAVAILABLE")
        );
    }

    #[tokio::test]
    async fn time_zone_is_approved_rechecked_and_used_for_execution() {
        use chrono::{TimeZone, Utc};
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let key = [13; 32];
        crate::macro_queries::create(
            &queries,
            "q",
            "SELECT :day AS business_day, :stamp AS query_time",
        )
        .await
        .unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nwith day = today\nwith stamp = now\nadd column \"executed_at\" = now to rows\nsave rows into \"times\"\n").unwrap();
        // Legacy approvals authorize only the original UTC behavior.
        let old = crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
            .await
            .unwrap();
        crate::macro_execution::confirm_approval(old, &registry, &queries, &key, &[config.clone()])
            .await
            .unwrap();
        assert!(run_for_zone(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
            "Asia/Tokyo"
        )
        .await
        .is_err());
        assert!(macro_history::recent(&history)
            .await
            .unwrap()
            .iter()
            .any(
                |entry| entry.error_code.as_deref() == Some("CHANGED_SINCE_APPROVAL")
                    && entry.timezone == "Asia/Tokyo"
            ));
        assert!(!saved.exists());
        let preview = crate::macro_execution::prepare_approval_for_zone(
            &file,
            "m",
            &queries,
            &[config.clone()],
            "Asia/Tokyo",
        )
        .await
        .unwrap();
        assert_eq!(preview.preview.time_zone, "Asia/Tokyo");
        assert!(preview.preview.time_zone_rules.is_some());
        assert!(crate::macro_execution::confirm_approval_for_zone(
            preview,
            &registry,
            &queries,
            &key,
            &[config.clone()],
            "UTC"
        )
        .await
        .is_err());
        let preview = crate::macro_execution::prepare_approval_for_zone(
            &file,
            "m",
            &queries,
            &[config.clone()],
            "Asia/Tokyo",
        )
        .await
        .unwrap();
        crate::macro_execution::confirm_approval_for_zone(
            preview,
            &registry,
            &queries,
            &key,
            &[config.clone()],
            "Asia/Tokyo",
        )
        .await
        .unwrap();
        assert!(run_for_zone(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
            "UTC"
        )
        .await
        .is_err());
        assert!(!saved.exists());
        let before = Utc::now() - chrono::Duration::seconds(1);
        let output = run_for_zone(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config],
            "Asia/Tokyo",
        )
        .await
        .unwrap();
        let after = Utc::now() + chrono::Duration::seconds(1);
        let row = &output.results[0].rows[0];
        let (crate::Value::Text(day), crate::Value::Text(stamp), crate::Value::Text(added)) =
            (&row[0], &row[1], &row[2])
        else {
            panic!("expected text dates");
        };
        assert_eq!(stamp, added);
        assert_eq!(day, &stamp[..10]);
        let local = chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S").unwrap();
        let utc = chrono::FixedOffset::east_opt(9 * 3600)
            .unwrap()
            .from_local_datetime(&local)
            .single()
            .unwrap()
            .with_timezone(&Utc);
        assert!(utc >= before && utc <= after);
        assert!(macro_history::recent(&history)
            .await
            .unwrap()
            .iter()
            .any(|entry| entry.run_id == output.run_id && entry.timezone == "Asia/Tokyo"));
    }

    #[tokio::test]
    async fn today_now_and_added_column_use_one_utc_execution_instant() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let key = [12; 32];
        crate::macro_queries::create(
            &queries,
            "q",
            "SELECT :day AS business_day, :stamp AS query_time",
        )
        .await
        .unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nwith day = today\nwith stamp = now\nadd column \"executed_at\" = now to rows\nsave rows into \"times\"\n").unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let output = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config],
        )
        .await
        .unwrap();
        let row = &output.results[0].rows[0];
        let (crate::Value::Text(day), crate::Value::Text(stamp), crate::Value::Text(added)) =
            (&row[0], &row[1], &row[2])
        else {
            panic!("expected text dates");
        };
        assert_eq!(stamp, added);
        assert_eq!(day, &stamp[..10]);
        assert_eq!(
            macro_history::recent(&history).await.unwrap()[0].timezone,
            "UTC"
        );
    }

    #[test]
    fn timestamp_columns_obey_result_budget_before_writing() {
        let mut result = QueryResult {
            columns: vec!["id".into()],
            rows: vec![vec![crate::Value::Int(1)]],
            ..Default::default()
        };
        let original = result.estimated_bytes();
        let now = "2026-11-26 00:00:00";
        assert_eq!(
            add_timestamp_columns(&mut result, &["stamp".into()], now, original),
            Err("RESULT_LIMIT")
        );
        assert_eq!(result.columns, vec!["id"]);
        assert_eq!(result.rows[0].len(), 1);
        assert_eq!(
            add_timestamp_columns(&mut result, &["ID".into()], now, usize::MAX),
            Err("RESULT_INCOMPLETE")
        );
        assert_eq!(result.rows[0].len(), 1);
    }

    #[tokio::test]
    async fn approved_macro_appends_timestamp_column_and_rejects_name_collisions() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let key = [9; 32];
        crate::macro_queries::create(&queries, "q", "SELECT 7 AS value UNION ALL SELECT 8")
            .await
            .unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nadd column \"executed_at\" = now to rows\nsave rows into \"results\"\n").unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        assert!(prepared.preview.macro_source.contains("add column"));
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let output = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(output.results[0].columns, vec!["value", "executed_at"]);
        assert_eq!(output.results[0].rows[0][1], output.results[0].rows[1][1]);
        let mut stored = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(&saved),
        )
        .await
        .unwrap();
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM results WHERE executed_at IS NOT NULL")
                .fetch_one(&mut stored)
                .await
                .unwrap();
        assert_eq!(count, 2);
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nadd column \"VALUE\" = now to rows\nsave rows into \"results\"\n").unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .unwrap_err()
        .contains("V2_EVALUATION_FAILED"));
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM results")
            .fetch_one(&mut stored)
            .await
            .unwrap();
        assert_eq!(count, 2);
    }

    #[cfg(all(windows, feature = "postgres"))]
    #[tokio::test]
    #[ignore = "requires an isolated local PostgreSQL and an ephemeral credential"]
    async fn postgres_read_only_scope_does_not_block_remote_function_side_effects() {
        let port: u16 = std::env::var("VEQSQL_MACRO_TEST_PG_PORT")
            .unwrap()
            .parse()
            .unwrap();
        let password = std::env::var("VEQSQL_MACRO_TEST_PG_PASSWORD").unwrap();
        let options = sqlx::postgres::PgConnectOptions::new()
            .host("127.0.0.1")
            .port(port)
            .username("postgres")
            .password(&password)
            .database("postgres");
        let mut db = sqlx::postgres::PgConnection::connect_with(&options)
            .await
            .unwrap();
        sqlx::query("CREATE EXTENSION dblink")
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE macro_remote_guard(id int)")
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::query("BEGIN READ ONLY")
            .execute(&mut db)
            .await
            .unwrap();
        // Force the second connection to the same isolated loopback server;
        // a default port could point to an unrelated PostgreSQL installation.
        sqlx::query("SELECT dblink_exec($1, 'INSERT INTO macro_remote_guard VALUES (1)')")
        .bind(format!("host=127.0.0.1 port={port} dbname=postgres user=postgres"))
        .execute(&mut db)
        .await
        .unwrap();
        sqlx::query("ROLLBACK").execute(&mut db).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM macro_remote_guard")
            .fetch_one(&mut db)
            .await
            .unwrap();
        assert_eq!(count,1,"This probe documents that a read-only transaction is not sufficient to isolate remote side effects");
    }

    #[cfg(all(windows, feature = "postgres"))]
    #[tokio::test]
    #[ignore = "requires an isolated local PostgreSQL and an ephemeral credential"]
    async fn postgres_macro_uses_authenticated_read_only_session_and_rejects_writes() {
        let port: u16 = std::env::var("VEQSQL_MACRO_TEST_PG_PORT")
            .unwrap()
            .parse()
            .unwrap();
        let password = std::env::var("VEQSQL_MACRO_TEST_PG_PASSWORD").unwrap();
        assert_ne!(password.len(), 0);
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).unwrap();
        let id = format!(
            "veqsql-macro-test-{}",
            random
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        let config = ConnConfig {
            id,
            name: "isolated".into(),
            kind: crate::DbKind::Postgres,
            host: "127.0.0.1".into(),
            port: Some(port),
            database: "postgres".into(),
            user: "postgres".into(),
            odbc_conn_str: String::new(),
            read_only: false,
            ssl_mode: Some(crate::config::SslMode::Disable),
            ssl_root_cert: None, default_schema: None,
            password: Some(password.clone()),
        };
        struct Cleanup(ConnConfig);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = self.0.restore_saved_password(None);
            }
        }
        assert!(config.saved_password().unwrap().is_none());
        config.save_password().unwrap();
        let _cleanup = Cleanup(config.clone());
        let options = sqlx::postgres::PgConnectOptions::new()
            .host("127.0.0.1")
            .port(port)
            .username("postgres")
            .password(&password)
            .database("postgres");
        let mut source = sqlx::postgres::PgConnection::connect_with(&options)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE macro_guard(id int)")
            .execute(&mut source)
            .await
            .unwrap();
        sqlx::query("CREATE FUNCTION macro_attempt_write() RETURNS integer LANGUAGE plpgsql AS $$ BEGIN INSERT INTO macro_guard VALUES (1); RETURN 1; END $$").execute(&mut source).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let key = [6; 32];
        let cases = [
            ("good", "SELECT :value::bigint AS value", true),
            ("function", "SELECT macro_attempt_write()", false),
            (
                "cte",
                "WITH changed AS (DELETE FROM macro_guard RETURNING id) SELECT id FROM changed",
                false,
            ),
            ("sequence", "SELECT nextval('missing_sequence')", false),
        ];
        for (name, sql, ok) in cases {
            let binding = if name == "good" {
                "with value = 42\n"
            } else {
                ""
            };
            std::fs::write(&file,format!("veqsql-macro 2\nmacro \"{name}\"\nuse connection \"isolated\"\nrows = query \"{name}\"\n{binding}")).unwrap();
            crate::macro_queries::create(&queries, name, sql)
                .await
                .unwrap();
            let prepared =
                crate::macro_execution::prepare_approval(&file, name, &queries, &[config.clone()])
                    .await
                    .unwrap();
            crate::macro_execution::confirm_approval(
                prepared,
                &registry,
                &queries,
                &key,
                &[config.clone()],
            )
            .await
            .unwrap();
            let result = run(
                &registry,
                &queries,
                &history,
                dir.path(),
                &saved,
                name,
                &file,
                &key,
                &[config.clone()],
            )
            .await;
            if ok {
                let output = result.unwrap();
                assert_eq!(output.results[0].rows[0][0], crate::Value::Int(42));
            } else {
                assert!(result.is_err(), "{name} unexpectedly ran");
            }
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM macro_guard")
            .fetch_one(&mut source)
            .await
            .unwrap();
        assert_eq!(count, 0, "read-only macro function wrote data");
    }

    #[test]
    fn sqlite_native_and_ambiguous_placeholders_are_rejected() {
        for sql in [
            "SELECT ?",
            "SELECT ?1",
            "SELECT @name",
            "SELECT $name",
            "SELECT '\\' || :x",
        ] {
            assert!(!safe_sqlite_parameter_syntax(sql), "{sql}");
        }
        assert!(safe_sqlite_parameter_syntax(
            "SELECT ':x ? @name $name', :actual -- ?\n"
        ));
    }

    #[tokio::test]
    async fn rejected_and_overlapping_attempts_are_recorded_with_fixed_codes() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let key = [7; 32];
        std::fs::write(
            &file,
            "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n",
        )
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()]
        )
        .await
        .is_err());
        crate::macro_queries::create(&queries, "q", "SELECT 1 AS value")
            .await
            .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &[],
            &[config.clone()]
        )
        .await
        .is_err());
        crate::macro_queries::update_if_unchanged(
            &queries,
            "q",
            "SELECT 1 AS value",
            "SELECT 2 AS value",
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()]
        )
        .await
        .is_err());
        let guard = crate::macro_run_lock::acquire(&registry, "m").unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .is_err());
        drop(guard);
        let entries = macro_history::recent(&history).await.unwrap();
        for code in [
            "NOT_APPROVED",
            "KEY_UNAVAILABLE",
            "CHANGED_SINCE_APPROVAL",
            "ALREADY_RUNNING",
        ] {
            let entry = entries
                .iter()
                .find(|r| r.error_code.as_deref() == Some(code))
                .expect(code);
            assert_eq!(entry.macro_id, "m");
            assert_eq!(entry.stage, "REJECTED");
            assert_eq!(
                entry.status,
                if code == "ALREADY_RUNNING" {
                    "skipped"
                } else {
                    "failed"
                }
            );
            assert!(entry.events.is_empty());
        }
        let serialized = serde_json::to_string(&entries).unwrap();
        assert!(!serialized.contains("SELECT"));
        assert!(!serialized.contains(file.to_str().unwrap()));
        assert!(!saved.exists());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn unavailable_os_approval_key_records_a_fixed_rejection() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let history = dir.path().join("history.sqlite");
        assert!(crate::macro_key::load(&registry).is_err());
        record_preflight(&history, dir.path(), "m", "KEY_UNAVAILABLE", false)
            .await
            .unwrap();
        let entries = macro_history::recent(&history).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].error_code.as_deref(), Some("KEY_UNAVAILABLE"));
        assert!(entries[0].events.is_empty());
    }

    #[tokio::test]
    async fn unsafe_cte_pragma_and_attach_are_rejected_before_saving() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut source = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TABLE original(id INTEGER)")
            .execute(&mut source)
            .await
            .unwrap();
        sqlx::query("INSERT INTO original VALUES(1)")
            .execute(&mut source)
            .await
            .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let key = [6; 32];
        for (i, sql) in [
            "WITH changed AS (DELETE FROM original RETURNING id) SELECT id FROM changed",
            "PRAGMA query_only=OFF",
            "ATTACH DATABASE ':memory:' AS other",
        ]
        .iter()
        .enumerate()
        {
            let name = format!("m{i}");
            let query = format!("q{i}");
            std::fs::write(&file,format!("veqsql-macro 2\nmacro \"{name}\"\nuse connection \"db\"\nrows = query \"{query}\"\nsave rows into \"never\"\n")).unwrap();
            crate::macro_queries::create(&queries, &query, sql)
                .await
                .unwrap();
            let prepared =
                crate::macro_execution::prepare_approval(&file, &name, &queries, &[config.clone()])
                    .await
                    .unwrap();
            crate::macro_execution::confirm_approval(
                prepared,
                &registry,
                &queries,
                &key,
                &[config.clone()],
            )
            .await
            .unwrap();
            assert!(run(
                &registry,
                &queries,
                &history,
                dir.path(),
                &saved,
                &name,
                &file,
                &key,
                &[config.clone()]
            )
            .await
            .unwrap_err()
            .contains("UNSAFE_QUERY"));
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM original")
            .fetch_one(&mut source)
            .await
            .unwrap();
        assert_eq!(count, 1);
        assert!(!saved.exists());
    }

    #[tokio::test]
    async fn later_unsafe_queries_prevent_all_prior_macro_steps() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut source = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TABLE original(id INTEGER)")
            .execute(&mut source)
            .await
            .unwrap();
        sqlx::query("INSERT INTO original VALUES(1)")
            .execute(&mut source)
            .await
            .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let export = dir.path().join("must-not-exist.xlsx");
        let key = [7; 32];
        crate::macro_queries::create(&queries, "safe", "SELECT id FROM original")
            .await
            .unwrap();
        for (i, sql) in [
            "DELETE FROM original",
            "WITH changed AS (DELETE FROM original RETURNING id) SELECT id FROM changed",
            "SELECT 1; DELETE FROM original",
            "PRAGMA query_only=OFF",
            "ATTACH DATABASE ':memory:' AS other",
        ]
        .iter()
        .enumerate()
        {
            let name = format!("preflight{i}");
            let query = format!("unsafe{i}");
            crate::macro_queries::create(&queries, &query, sql)
                .await
                .unwrap();
            std::fs::write(&file,format!("veqsql-macro 2\nmacro \"{name}\"\nuse connection \"db\"\nrows = query \"safe\"\nsave rows into \"must_not_exist\"\nexport excel \"{}\" from rows\nlog \"must not run\"\nrows = query \"{query}\"\n",export.to_string_lossy().replace('\\', "/"))).unwrap();
            let prepared =
                crate::macro_execution::prepare_approval(&file, &name, &queries, &[config.clone()])
                    .await
                    .unwrap();
            crate::macro_execution::confirm_approval(
                prepared,
                &registry,
                &queries,
                &key,
                &[config.clone()],
            )
            .await
            .unwrap();
            let error = run(
                &registry,
                &queries,
                &history,
                dir.path(),
                &saved,
                &name,
                &file,
                &key,
                &[config.clone()],
            )
            .await
            .unwrap_err();
            assert!(error.contains("UNSAFE_QUERY"), "{sql}: {error}");
            assert!(!saved.exists(), "{sql}: prior result was saved");
            assert!(!export.exists(), "{sql}: prior export was created");
            let records = macro_history::recent(&history).await.unwrap();
            let record = records.iter().find(|entry| entry.macro_id == name).unwrap();
            assert_eq!(record.error_code.as_deref(), Some("UNSAFE_QUERY"));
            assert!(record.events.is_empty(), "{sql}: prior log step ran");
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM original")
            .fetch_one(&mut source)
            .await
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn v2_approved_csv_and_excel_imports_use_current_files_and_preserve_approval_checks() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(&sqlx::sqlite::SqliteConnectOptions::new().filename(&db).create_if_missing(true)).await.unwrap();
        let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry=dir.path().join("registry.sqlite"); let queries=dir.path().join("queries.sqlite");
        let history=dir.path().join("history.sqlite"); let saved=dir.path().join("saved.sqlite");
        let file=dir.path().join("macro.vqm"); let csv=dir.path().join("入力.csv"); let xlsx=dir.path().join("入力.xlsx");
        std::fs::write(&csv,"code,qty\n001,7\n").unwrap();
        let mut workbook=rust_xlsxwriter::Workbook::new(); let sheet=workbook.add_worksheet();
        sheet.set_name("Items").unwrap(); sheet.write_string(0,0,"code").unwrap(); sheet.write_string(1,0,"002").unwrap(); workbook.save(&xlsx).unwrap();
        let csv_path=serde_json::to_string(csv.to_str().unwrap()).unwrap(); let xlsx_path=serde_json::to_string(xlsx.to_str().unwrap()).unwrap();
        let source=format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nif true\nload csv {csv_path}\nencoding \"utf8\"\ndelimiter \",\"\nheaders true\ntypes text, integer\nreplace \"csv_rows\"\nend\nload excel {xlsx_path}\nsheet \"Items\"\nrange \"A1:A2\"\nheaders true\ntypes text\nreplace \"excel_rows\"\n");
        std::fs::write(&file,source).unwrap(); let key=[8;32];
        let prepared=crate::macro_execution::prepare_approval(&file,"m",&queries,&[config.clone()]).await.unwrap();
        assert_eq!(prepared.preview.imports.len(),2);
        std::fs::write(&csv,"code,qty\nchanged,7\n").unwrap();
        assert!(crate::macro_execution::confirm_approval(prepared,&registry,&queries,&key,&[config.clone()]).await.is_err());
        std::fs::write(&csv,"code,qty\n001,7\n").unwrap();
        let prepared=crate::macro_execution::prepare_approval(&file,"m",&queries,&[config.clone()]).await.unwrap();
        crate::macro_execution::confirm_approval(prepared,&registry,&queries,&key,&[config.clone()]).await.unwrap();
        std::fs::write(&csv,"code,qty\n003,8\n").unwrap();
        let out=run(&registry,&queries,&history,dir.path(),&saved,"m",&file,&key,&[config.clone()]).await.unwrap();
        assert_eq!(out.results.len(),2);assert_eq!(out.results[0].rows[0][0],crate::Value::Text("003".into()));
        assert_eq!(out.results[1].rows[0][0],crate::Value::Text("002".into()));
        std::fs::write(&csv,"code,qty\ninvalid,not-an-integer\n").unwrap();
        assert!(run(&registry,&queries,&history,dir.path(),&saved,"m",&file,&key,&[config]).await.unwrap_err().contains("IMPORT_FAILED"));
    }

    #[tokio::test]
    async fn japanese_paths_work_for_approved_import_export_and_error_log() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("日本語の試験");
        std::fs::create_dir(&dir).unwrap();
        let db = dir.join("接続.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"接続","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.join("登録.sqlite");
        let queries = dir.join("クエリ.sqlite");
        let history = dir.join("履歴.sqlite");
        let file = dir.join("マクロ.vqm");
        let saved = dir.join("保存.sqlite");
        let csv = dir.join("入力.csv");
        let xlsx = dir.join("入力.xlsx");
        let output = dir.join("出力.xlsx");
        let log = dir.join("エラー.log");
        let key = [5; 32];
        std::fs::write(&csv, "code,qty\n001,7\n").unwrap();
        let mut workbook = rust_xlsxwriter::Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.set_name("商品").unwrap();
        sheet.write_string(0, 0, "code").unwrap();
        sheet.write_string(1, 0, "002").unwrap();
        workbook.save(&xlsx).unwrap();
        let source=format!("veqsql-macro 2\nmacro \"取込\"\nuse connection \"接続\"\nerror log file {}\nload csv {}\nencoding \"utf8\"\ndelimiter \",\"\nheaders true\ntypes text, integer\nreplace \"CSV結果\"\nload excel {} as rows\nsheet \"商品\"\nrange \"A1:A2\"\nheaders true\ntypes text\nreplace \"Excel結果\"\nexport excel {} from rows\n", serde_json::to_string(log.to_str().unwrap()).unwrap(),serde_json::to_string(csv.to_str().unwrap()).unwrap(),serde_json::to_string(xlsx.to_str().unwrap()).unwrap(),serde_json::to_string(output.to_str().unwrap()).unwrap());
        std::fs::write(&file, source).unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "取込", &queries, &[config.clone()])
                .await
                .unwrap();
        assert_eq!(prepared.preview.imports.len(), 2);
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let first = run(
            &registry,
            &queries,
            &history,
            &dir,
            &saved,
            "取込",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(
            first.results[0].rows[0][0],
            crate::Value::Text("001".into())
        );
        assert_eq!(
            first.results[1].rows[0][0],
            crate::Value::Text("002".into())
        );
        assert!(output.is_file());
        assert!(run(
            &registry,
            &queries,
            &history,
            &dir,
            &saved,
            "取込",
            &file,
            &key,
            &[config]
        )
        .await
        .is_err());
        assert!(std::fs::read_to_string(&log)
            .unwrap()
            .contains("EXPORT_FAILED"));
    }

    #[tokio::test]
    async fn password_changes_do_not_invalidate_approval_or_leak_to_logs() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let mut config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let secret_before = "secret-before-test-42";
        let secret_after = "secret-after-test-97";
        config.password = Some(secret_before.into());
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let output = dir.path().join("result.xlsx");
        let log = dir.path().join("errors.log");
        let key = [4; 32];
        std::fs::write(&file,format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nerror log file {}\nrows = query \"q\"\nexport excel {} from rows\n", serde_json::to_string(log.to_str().unwrap()).unwrap(),serde_json::to_string(output.to_str().unwrap()).unwrap())).unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT 7 AS value")
            .await
            .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        let preview = serde_json::to_string(&prepared.preview).unwrap();
        assert!(!preview.contains(secret_before));
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        config.password = Some(secret_after.into());
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()]
        )
        .await
        .is_ok());
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .is_err());
        let records =
            serde_json::to_string(&macro_history::recent(&history).await.unwrap()).unwrap();
        let external = std::fs::read_to_string(&log).unwrap();
        for secret in [secret_before, secret_after] {
            assert!(!records.contains(secret));
            assert!(!external.contains(secret));
            assert!(!std::fs::read(&history)
                .unwrap()
                .windows(secret.len())
                .any(|window| window == secret.as_bytes()));
        }
    }

    #[tokio::test]
    async fn approved_sqlite_reads_are_recorded_and_writes_stop_before_execution() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut setup = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TABLE items(id INTEGER)")
            .execute(&mut setup)
            .await
            .unwrap();
        sqlx::query("INSERT INTO items VALUES(1)")
            .execute(&mut setup)
            .await
            .unwrap();
        let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"db", "name":"db", "kind":"sqlite", "database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [9; 32];
        std::fs::write(&file, "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nsave rows into \"history\"\n").unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT id FROM items")
            .await
            .unwrap();
        let approval =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            approval,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let saved = dir.path().join("saved.sqlite");
        assert!(run_scheduled_for_zone(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
            "UTC",
            &[0; 32]
        )
        .await
        .unwrap_err()
        .contains("Task approval changed"));
        assert!(!saved.exists());
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &dir.path().join("other.vqm"),
            &key,
            &[config.clone()]
        )
        .await
        .is_err());
        let tag = crate::macro_registry::load(&registry, "m")
            .await
            .unwrap()
            .unwrap()
            .tag;
        let output = run_scheduled_for_zone(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
            "UTC",
            &tag,
        )
        .await
        .unwrap();
        assert_eq!(output.results[0].rows.len(), 1);
        assert_eq!(
            macro_history::status(&history, &output.run_id)
                .await
                .unwrap()
                .as_deref(),
            Some("succeeded")
        );
        let mut saved_db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(&saved),
        )
        .await
        .unwrap();
        let saved_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM history")
            .fetch_one(&mut saved_db)
            .await
            .unwrap();
        assert_eq!(saved_count, 1);
        crate::macro_queries::update_if_unchanged(
            &queries,
            "q",
            "SELECT id FROM items",
            "DELETE FROM items",
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()]
        )
        .await
        .is_err());
        let approval =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            approval,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .unwrap_err()
        .contains("UNSAFE_QUERY"));
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM items")
            .fetch_one(&mut setup)
            .await
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn parameters_bind_as_data_and_all_queries_are_checked_before_saving() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut setup = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TABLE items(label TEXT)")
            .execute(&mut setup)
            .await
            .unwrap();
        sqlx::query("INSERT INTO items VALUES ('normal')")
            .execute(&mut setup)
            .await
            .unwrap();
        let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"db", "name":"db", "kind":"sqlite", "database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [3; 32];
        crate::macro_queries::create(
            &queries,
            "q",
            "SELECT label FROM items WHERE label = :label",
        )
        .await
        .unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nwith label = \"x' OR 1=1 --\"\n").unwrap();
        let approval =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            approval,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let output = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(output.results[0].rows.len(), 0);
        crate::macro_queries::create(&queries, "missing", "SELECT :missing")
            .await
            .unwrap();
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nwith label = \"normal\"\nsave rows into \"must_not_exist\"\nrows = query \"missing\"\n").unwrap();
        let approval =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            approval,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .unwrap_err()
        .contains("PARAMETER_MISMATCH"));
        assert!(!saved.exists());
    }

    #[tokio::test]
    async fn native_placeholder_does_not_silently_become_null() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"db", "name":"db", "kind":"sqlite", "database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let key = [4; 32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nsave rows into \"wrong\"\n").unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT ? AS result")
            .await
            .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &dir.path().join("history.sqlite"),
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .unwrap_err()
        .contains("PARAMETER_MISMATCH"));
        assert!(!saved.exists());
    }

    #[tokio::test]
    async fn csv_import_preserves_text_and_invalid_data_keeps_previous_table() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config: ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let csv = dir.path().join("input.csv");
        let key = [8; 32];
        std::fs::write(&csv, "code,qty\n001,7\n").unwrap();
        let source=format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nload csv \"{}\"\nencoding \"utf8\"\ndelimiter \",\"\nheaders true\ntypes text, integer\nreplace \"inventory\"\n",csv.to_string_lossy().replace('\\', "/"));
        std::fs::write(&file, source).unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        std::fs::write(&csv, "code,qty\npreview-changed,7\n").unwrap();
        assert!(
            crate::macro_execution::confirm_approval(
                prepared,
                &registry,
                &queries,
                &key,
                &[config.clone()]
            )
            .await
            .is_err(),
            "changed preview must be reviewed again"
        );
        std::fs::write(&csv, "code,qty\n001,7\n").unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        std::fs::write(&csv, "code,qty\n002,8\n").unwrap();
        let out = run(
            &registry,
            &queries,
            &dir.path().join("history.sqlite"),
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(out.results[0].rows[0][0], crate::Value::Text("002".into()));
        std::fs::write(&csv, "code,qty\n999,invalid\n").unwrap();
        assert!(run(
            &registry,
            &queries,
            &dir.path().join("history.sqlite"),
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()]
        )
        .await
        .unwrap_err()
        .contains("IMPORT_FAILED"));
        std::fs::write(&csv, format!("{},qty\n999,5\n", "a".repeat(1025))).unwrap();
        assert!(run(
            &registry,
            &queries,
            &dir.path().join("history.sqlite"),
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .unwrap_err()
        .contains("IMPORT_FAILED"));
        let mut result = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(&saved),
        )
        .await
        .unwrap();
        let code: String = sqlx::query_scalar("SELECT code FROM inventory")
            .fetch_one(&mut result)
            .await
            .unwrap();
        assert_eq!(code, "002");
    }

    #[tokio::test]
    async fn approved_excel_import_replaces_only_after_successful_validation() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config: ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let excel = dir.path().join("input.xlsx");
        let key = [9; 32];
        let mut book = rust_xlsxwriter::Workbook::new();
        let sheet = book.add_worksheet();
        sheet.set_name("Inventory").unwrap();
        sheet.write_string(0, 0, "code").unwrap();
        sheet.write_string(1, 0, "001").unwrap();
        book.save(&excel).unwrap();
        std::fs::write(&file,format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nload excel \"{}\"\nsheet \"Inventory\"\nrange \"A1:A2\"\nheaders true\ntypes text\nreplace \"inventory\"\n",excel.to_string_lossy().replace('\\', "/"))).unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        assert_eq!(
            prepared.preview.imports[0].rows[0][0],
            crate::Value::Text("001".into())
        );
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let mut changed = rust_xlsxwriter::Workbook::new();
        let sheet = changed.add_worksheet();
        sheet.set_name("Inventory").unwrap();
        sheet.write_string(0, 0, "code").unwrap();
        sheet.write_string(1, 0, "002").unwrap();
        changed.save(&excel).unwrap();
        run(
            &registry,
            &queries,
            &dir.path().join("history.sqlite"),
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        std::fs::write(&excel, b"invalid workbook").unwrap();
        assert!(run(
            &registry,
            &queries,
            &dir.path().join("history.sqlite"),
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .is_err());
        let mut result = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(&saved),
        )
        .await
        .unwrap();
        let code: String = sqlx::query_scalar("SELECT code FROM inventory")
            .fetch_one(&mut result)
            .await
            .unwrap();
        assert_eq!(code, "002");
    }

    #[tokio::test]
    async fn csv_replacement_that_violates_existing_unique_index_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let csv = dir.path().join("input.csv");
        let export = dir.path().join("must-not-exist.xlsx");
        let key = [11; 32];
        std::fs::write(&csv, "code,qty\n001,7\n").unwrap();
        std::fs::write(&file,format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nload csv \"{}\" as rows\nencoding \"utf8\"\ndelimiter \",\"\nheaders true\ntypes text, integer\nreplace \"inventory\"\nexport excel \"{}\" from rows\nlog \"after import\"\n",csv.to_string_lossy().replace('\\', "/"),export.to_string_lossy().replace('\\', "/"))).unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let first_export = std::fs::read(&export).unwrap();
        let mut result = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(&saved),
        )
        .await
        .unwrap();
        sqlx::query("CREATE UNIQUE INDEX inventory_code_unique ON inventory(code)")
            .execute(&mut result)
            .await
            .unwrap();
        let old_metadata: (String, Option<String>) = sqlx::query_as(
            "SELECT saved_at,sql FROM __veqsql_saved_metadata WHERE name='inventory'",
        )
        .fetch_one(&mut result)
        .await
        .unwrap();
        drop(result);
        std::fs::write(&csv, "code,qty\n002,8\n002,9\n").unwrap();
        let error = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config],
        )
        .await
        .unwrap_err();
        assert!(error.contains("SAVE_FAILED"), "{error}");
        let mut result = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(&saved),
        )
        .await
        .unwrap();
        let rows: Vec<(String, i64)> = sqlx::query_as("SELECT code,qty FROM inventory")
            .fetch_all(&mut result)
            .await
            .unwrap();
        assert_eq!(rows, vec![("001".into(), 7)]);
        let index:i64=sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_schema WHERE type='index' AND name='inventory_code_unique'").fetch_one(&mut result).await.unwrap();
        assert_eq!(index, 1);
        let metadata: (String, Option<String>) = sqlx::query_as(
            "SELECT saved_at,sql FROM __veqsql_saved_metadata WHERE name='inventory'",
        )
        .fetch_one(&mut result)
        .await
        .unwrap();
        assert_eq!(metadata, old_metadata);
        assert_eq!(std::fs::read(&export).unwrap(), first_export);
        let records = macro_history::recent(&history).await.unwrap();
        let failed = records
            .iter()
            .find(|entry| entry.status == "failed")
            .unwrap();
        assert_eq!(failed.error_code.as_deref(), Some("SAVE_FAILED"));
        assert!(failed.events.is_empty());
    }

    #[tokio::test]
    async fn approved_excel_export_does_not_overwrite_or_run_following_steps() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let export = dir.path().join("result.xlsx");
        let key = [10; 32];
        std::fs::write(&file,format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nexport excel {} from rows\nlog \"after export\"\n",serde_json::to_string(export.to_str().unwrap()).unwrap())).unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT 42 AS id")
            .await
            .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        assert_eq!(
            prepared.preview.exports,
            vec![export.to_str().unwrap().to_owned()]
        );
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let first = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(first.exports, vec![export.to_str().unwrap().to_owned()]);
        let bytes = std::fs::read(&export).unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .unwrap_err()
        .contains("EXPORT_FAILED"));
        assert_eq!(std::fs::read(&export).unwrap(), bytes);
        let entries = crate::macro_history::recent(&history).await.unwrap();
        let failed = entries
            .iter()
            .find(|entry| entry.status == "failed")
            .unwrap();
        assert!(failed.events.is_empty());
        assert_eq!(failed.error_code.as_deref(), Some("EXPORT_FAILED"));
    }

    #[tokio::test]
    async fn error_handler_appends_safe_metadata_and_records_external_failure() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let external = dir.path().join("errors.log");
        let key = [11; 32];
        crate::macro_queries::create(&queries, "q", "SELECT sensitive_column FROM missing_table")
            .await
            .unwrap();
        std::fs::write(&external, "existing\n").unwrap();
        std::fs::write(&file,format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nerror log file {}\nrows = query \"q\"\n",serde_json::to_string(external.to_str().unwrap()).unwrap())).unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        assert_eq!(
            prepared.preview.error_log_path.as_deref(),
            external.to_str()
        );
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()]
        )
        .await
        .is_err());
        let text = std::fs::read_to_string(&external).unwrap();
        assert!(text.starts_with("existing\n"));
        assert!(text.contains("error=QUERY_FAILED"));
        assert!(!text.contains("sensitive_column"));
        assert!(!text.contains("missing_table"));
        let missing = dir.path().join("missing-parent").join("errors.log");
        std::fs::write(&file,format!("veqsql-macro 2\nmacro \"m2\"\nuse connection \"db\"\nerror log file {}\nrows = query \"q\"\n",serde_json::to_string(missing.to_str().unwrap()).unwrap())).unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m2", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m2",
            &file,
            &key,
            &[config]
        )
        .await
        .unwrap_err()
        .contains("EXTERNAL_LOG_FAILED"));
        let entries = crate::macro_history::recent(&history).await.unwrap();
        let failed = entries.iter().find(|entry| entry.macro_id == "m2").unwrap();
        assert_eq!(failed.error_code.as_deref(), Some("EXTERNAL_LOG_FAILED"));
        assert_eq!(failed.events, vec!["Original failure: QUERY_FAILED"]);
    }

    #[tokio::test]
    async fn v2_error_handler_appends_safe_metadata_and_records_external_failure() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let external = dir.path().join("errors.log");
        let key = [11; 32];
        crate::macro_queries::create(&queries, "q", "SELECT sensitive_column FROM missing_table")
            .await
            .unwrap();
        std::fs::write(&external, "existing\n").unwrap();
        std::fs::write(&file,format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nerror log file {}\nrows = query \"q\"\n",serde_json::to_string(external.to_str().unwrap()).unwrap())).unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        assert_eq!(
            prepared.preview.error_log_path.as_deref(),
            external.to_str()
        );
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()]
        )
        .await
        .is_err());
        let text = std::fs::read_to_string(&external).unwrap();
        assert!(text.starts_with("existing\n"));
        assert!(text.contains("error=QUERY_FAILED"));
        assert!(!text.contains("sensitive_column"));
        assert!(!text.contains("missing_table"));
        let missing = dir.path().join("missing-parent").join("errors.log");
        std::fs::write(&file,format!("veqsql-macro 2\nmacro \"m2\"\nuse connection \"db\"\nerror log file {}\nrows = query \"q\"\n",serde_json::to_string(missing.to_str().unwrap()).unwrap())).unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m2", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m2",
            &file,
            &key,
            &[config]
        )
        .await
        .unwrap_err()
        .contains("EXTERNAL_LOG_FAILED"));
        let entries = crate::macro_history::recent(&history).await.unwrap();
        let failed = entries.iter().find(|entry| entry.macro_id == "m2").unwrap();
        assert_eq!(failed.error_code.as_deref(), Some("EXTERNAL_LOG_FAILED"));
        assert_eq!(failed.events, vec!["Original failure: QUERY_FAILED"]);
    }


    #[tokio::test]
    async fn distributed_sqlite_examples_can_be_approved_and_run() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"LabSQLite","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let key = [11; 32];
        crate::macro_queries::create(&queries, "MacroSample", "SELECT 1 AS sample_value")
            .await
            .unwrap();
        for (name, source) in [
            (
                "basic",
                include_str!("../../docs/acceptance/macro/sample-sqlite.vqm"),
            ),
            (
                "append",
                include_str!("../../docs/acceptance/macro/sample-sqlite-append.vqm"),
            ),
            (
                "timestamp",
                include_str!("../../docs/acceptance/macro/sample-timestamp.vqm"),
            ),
            (
                "compare",
                include_str!("../../docs/acceptance/macro/sample-compare.vqm"),
            ),
        ] {
            let file = dir.path().join(format!("{name}.vqm"));
            std::fs::write(&file, source).unwrap();
            let prepared =
                crate::macro_execution::prepare_approval(&file, name, &queries, &[config.clone()])
                    .await
                    .unwrap();
            crate::macro_execution::confirm_approval(
                prepared,
                &registry,
                &queries,
                &key,
                &[config.clone()],
            )
            .await
            .unwrap();
            let first = run(
                &registry,
                &queries,
                &history,
                dir.path(),
                &saved,
                name,
                &file,
                &key,
                &[config.clone()],
            )
            .await
            .unwrap();
            assert_eq!(first.results[0].rows[0][0], crate::Value::Int(1), "{name}");
            if name == "timestamp" {
                assert!(first.results[0]
                    .columns
                    .iter()
                    .any(|column| column == "executed_at"));
            }
            if name == "append" || name == "compare" {
                let second = run(
                    &registry,
                    &queries,
                    &history,
                    dir.path(),
                    &saved,
                    name,
                    &file,
                    &key,
                    &[config.clone()],
                )
                .await
                .unwrap();
                if name == "compare" {
                    assert!(first.baseline_stopped);
                    assert_eq!(second.comparisons[0].differences(), Some(0));
                }
            }
        }
        let mut stored = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&saved)
                .read_only(true),
        )
        .await
        .unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM MacroSampleHistory")
            .fetch_one(&mut stored)
            .await
            .unwrap();
        assert_eq!(count, 2);
    }

    #[tokio::test]
    async fn lab_snapshot_sample_saves_and_compares_two_results() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut source = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        for sql in ["CREATE TABLE vqs_customer(customer_id INTEGER,region_code TEXT)","CREATE TABLE vqs_order(order_id INTEGER,customer_id INTEGER,state_code TEXT,qty INTEGER,amount_cents INTEGER)","CREATE TABLE vqs_change(order_id INTEGER,amount_cents INTEGER,note_text TEXT)","INSERT INTO vqs_customer VALUES(1,'north')","INSERT INTO vqs_order VALUES(1,1,'OPEN',2,100)","INSERT INTO vqs_change VALUES(1,100,'note')"] {sqlx::query(sql).execute(&mut source).await.unwrap();}
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"LabSQLite","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let file = dir.path().join("sample.vqm");
        let key = [8; 32];
        crate::macro_queries::create(
            &queries,
            "Lab Region State Summary",
            include_str!("../../docs/acceptance/macro/current-lab/01-region-state.sql"),
        )
        .await
        .unwrap();
        crate::macro_queries::create(
            &queries,
            "Lab Change Snapshot",
            include_str!("../../docs/acceptance/macro/current-lab/02-change-snapshot.sql"),
        )
        .await
        .unwrap();
        std::fs::write(
            &file,
            include_str!("../../docs/acceptance/macro/current-lab/03-lab-snapshot.vqm"),
        )
        .unwrap();
        let prepared = crate::macro_execution::prepare_guarded_approval_for_zone(
            &file,
            "Lab SQLite Snapshot",
            &registry,
            &queries,
            &[config.clone()],
            "UTC",
        )
        .await
        .unwrap();
        crate::macro_execution::confirm_approval_for_zone(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
            "UTC",
        )
        .await
        .unwrap();
        let first = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "Lab SQLite Snapshot",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert!(first.baseline_stopped);
        assert_eq!(first.results.len(), 2);
        sqlx::query("UPDATE vqs_order SET amount_cents=150 WHERE order_id=1")
            .execute(&mut source)
            .await
            .unwrap();
        let second = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "Lab SQLite Snapshot",
            &file,
            &key,
            &[config],
        )
        .await
        .unwrap();
        assert_eq!(second.comparisons[0].modified, Some(1));
        let mut results = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&saved)
                .read_only(true),
        )
        .await
        .unwrap();
        let summary: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM LabMacroRegionHistory")
            .fetch_one(&mut results)
            .await
            .unwrap();
        let changes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM LabMacroChangeHistory")
            .fetch_one(&mut results)
            .await
            .unwrap();
        assert_eq!((summary, changes), (2, 2));
    }

    #[tokio::test]
    async fn distributed_file_examples_import_export_and_log_errors() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let _db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"LabSQLite","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let saved = dir.path().join("saved.sqlite");
        let key = [12; 32];
        crate::macro_queries::create(&queries, "MacroSample", "SELECT 1 AS sample_value")
            .await
            .unwrap();
        std::fs::write(
            dir.path().join("sample-inventory.csv"),
            include_bytes!("../../docs/acceptance/macro/sample-inventory.csv"),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("sample-inventory.xlsx"),
            include_bytes!("../../docs/acceptance/macro/sample-inventory.xlsx"),
        )
        .unwrap();
        std::fs::write(dir.path().join("existing.xlsx"), b"existing").unwrap();
        let prefix = format!("{}/", dir.path().to_string_lossy().replace('\\', "/"));
        for (name, source) in [
            (
                "csv",
                include_str!("../../docs/acceptance/macro/sample-csv-import.vqm"),
            ),
            (
                "excel",
                include_str!("../../docs/acceptance/macro/sample-excel-import.vqm"),
            ),
            (
                "export",
                include_str!("../../docs/acceptance/macro/sample-excel-export.vqm"),
            ),
            (
                "error",
                include_str!("../../docs/acceptance/macro/sample-error-log.vqm"),
            ),
        ] {
            let file = dir.path().join(format!("{name}.vqm"));
            std::fs::write(
                &file,
                source
                    .replace("C:/CHANGE_ME/", &prefix)
                    .replace("C:/VeqSQL-Macro-Sample/", &prefix),
            )
            .unwrap();
            let prepared =
                crate::macro_execution::prepare_approval(&file, name, &queries, &[config.clone()])
                    .await
                    .unwrap();
            crate::macro_execution::confirm_approval(
                prepared,
                &registry,
                &queries,
                &key,
                &[config.clone()],
            )
            .await
            .unwrap();
            let result = run(
                &registry,
                &queries,
                &history,
                dir.path(),
                &saved,
                name,
                &file,
                &key,
                &[config.clone()],
            )
            .await;
            if name == "error" {
                assert!(result.unwrap_err().contains("EXPORT_FAILED"));
            } else {
                let output = result.unwrap();
                if name == "csv" || name == "excel" {
                    assert_eq!(output.results[0].rows.len(), 2);
                }
                if name == "export" {
                    assert_eq!(output.exports.len(), 1);
                }
            }
        }
        assert_eq!(
            std::fs::read(dir.path().join("existing.xlsx")).unwrap(),
            b"existing"
        );
        assert!(std::fs::read_to_string(dir.path().join("errors.log"))
            .unwrap()
            .contains("EXPORT_FAILED"));
    }

    #[tokio::test]
    async fn comparison_uses_previous_successful_run_and_rejects_duplicate_keys() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("source.sqlite");
        let mut source_db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TABLE source(id INTEGER, value TEXT)")
            .execute(&mut source_db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO source VALUES(1,'old')")
            .execute(&mut source_db)
            .await
            .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
        let registry = dir.path().join("registry.sqlite");
        let queries = dir.path().join("queries.sqlite");
        let history = dir.path().join("history.sqlite");
        let file = dir.path().join("macro.vqm");
        let saved = dir.path().join("saved.sqlite");
        let key = [7; 32];
        std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nsave rows into \"inventory\"\ncompare \"inventory\"\nkey \"id\"\nwith previous\nif differences > 0\nlog \"changed\"\nelse\nlog \"same\"\nend\nrows = query \"q\"\nsave rows into \"after_condition\"\n").unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT id,value FROM source")
            .await
            .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&file, "m", &queries, &[config.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        let first = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(first.comparisons[0].differences(), None);
        assert!(first.baseline_stopped);
        let mut saved_db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(&saved),
        )
        .await
        .unwrap();
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_schema WHERE name='after_condition'")
                .fetch_one(&mut saved_db)
                .await
                .unwrap();
        assert_eq!(count, 0);
        drop(saved_db);
        let second = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(
            second.comparisons[0].previous_run_id.as_deref(),
            Some(first.run_id.as_str())
        );
        assert_eq!(second.comparisons[0].differences(), Some(0));
        sqlx::query("UPDATE source SET value='new' WHERE id=1")
            .execute(&mut source_db)
            .await
            .unwrap();
        let third = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(
            third.comparisons[0].previous_run_id.as_deref(),
            Some(second.run_id.as_str())
        );
        assert_eq!(third.comparisons[0].differences(), Some(1));
        let entries = crate::macro_history::recent(&history).await.unwrap();
        assert_eq!(
            entries
                .iter()
                .find(|r| r.run_id == first.run_id)
                .unwrap()
                .status,
            "skipped"
        );
        assert_eq!(
            entries
                .iter()
                .find(|r| r.run_id == second.run_id)
                .unwrap()
                .events,
            vec!["same"]
        );
        assert_eq!(
            entries
                .iter()
                .find(|r| r.run_id == third.run_id)
                .unwrap()
                .events,
            vec!["changed"]
        );
        let mut history_db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(&history),
        )
        .await
        .unwrap();
        sqlx::query("CREATE TRIGGER reject_log BEFORE INSERT ON macro_event BEGIN SELECT RAISE(ABORT,'test failure'); END")
            .execute(&mut history_db).await.unwrap();
        drop(history_db);
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()]
        )
        .await
        .unwrap_err()
        .contains("history could not be recorded"));
        let mut saved_db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(&saved),
        )
        .await
        .unwrap();
        let after_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM after_condition")
            .fetch_one(&mut saved_db)
            .await
            .unwrap();
        assert_eq!(after_count, 2);
        drop(saved_db);
        let mut history_db = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(&history),
        )
        .await
        .unwrap();
        sqlx::query("DROP TRIGGER reject_log")
            .execute(&mut history_db)
            .await
            .unwrap();
        drop(history_db);
        sqlx::query("UPDATE source SET value='after failure' WHERE id=1")
            .execute(&mut source_db)
            .await
            .unwrap();
        let resumed = run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config.clone()],
        )
        .await
        .unwrap();
        assert_eq!(
            resumed.comparisons[0].previous_run_id.as_deref(),
            Some(third.run_id.as_str()),
            "a run that could not be recorded must not become a comparison baseline"
        );
        assert_eq!(resumed.comparisons[0].differences(), Some(1));
        sqlx::query("INSERT INTO source VALUES(1,'duplicate')")
            .execute(&mut source_db)
            .await
            .unwrap();
        assert!(run(
            &registry,
            &queries,
            &history,
            dir.path(),
            &saved,
            "m",
            &file,
            &key,
            &[config]
        )
        .await
        .unwrap_err()
        .contains("COMPARE_FAILED"));
    }
}
