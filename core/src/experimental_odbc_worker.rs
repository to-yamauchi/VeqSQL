//! Windows database worker transport. The module name is retained for compatibility.
//!
//! The caller must resolve pending transactions before shutdown. Unexpected process or
//! pipe failure leaves the database outcome unknown; this module never reconnects.
use crate::types::{BindValue, QueryResult, Value};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Deserialize;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
// Catalog responses can contain up to 100,000 rows. The worker enforces its own
// smaller raw text bound; this also bounds JSON, base64 and protocol framing.
const MAX_LINE_BYTES: u64 = 96 * 1024 * 1024;

fn valid_execution_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn invalid_request() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid worker request")
}

/// Connection information travels only inside the worker's stdin message.
pub fn open_request(connection_string: &str) -> String {
    format!("OPEN\t{}", STANDARD.encode(connection_string))
}

/// Build a parameterized statement request without interpolating values into SQL.
pub fn statement_request(
    id: &str,
    sql: &str,
    args: &[BindValue],
    query: bool,
    access: bool,
) -> io::Result<String> {
    if !valid_execution_id(id) {
        return Err(invalid_request());
    }
    let mut line = format!(
        "{}\t{id}\t{}",
        if query { "QUERY" } else { "MUTATE" },
        STANDARD.encode(sql)
    );
    for arg in args {
        let (kind, value) = match arg {
            BindValue::Null => ("N", String::new()),
            BindValue::Bool(v) => ("T", if *v { "1".into() } else { "0".into() }),
            BindValue::Int32(v) => ("I", v.to_string()),
            BindValue::Int(v) if access => (
                "I",
                i32::try_from(*v)
                    .map_err(|_| invalid_request())?
                    .to_string(),
            ),
            BindValue::Int(v) => ("L", v.to_string()),
            BindValue::Float(v) if v.is_finite() => ("F", v.to_string()),
            BindValue::Float(_) => return Err(invalid_request()),
            BindValue::Text(v) => ("S", v.clone()),
            BindValue::Date(v) => ("S", v.format("%Y-%m-%d").to_string()),
            BindValue::Datetime(v) => ("S", v.format("%Y-%m-%d %H:%M:%S%.f").to_string()),
        };
        line.push_str(&format!("\t{kind}:{}", STANDARD.encode(value)));
    }
    if line.len() as u64 > MAX_LINE_BYTES {
        return Err(invalid_request());
    }
    Ok(line)
}

pub fn stop_request(id: &str) -> io::Result<String> {
    if !valid_execution_id(id) {
        return Err(invalid_request());
    }
    Ok(format!("STOP\t{id}"))
}

/// Transport-level state. Completed still requires result decoding and transaction checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionState {
    AwaitingStart,
    Running,
    StopRequested,
    StopFailed,
    Completed,
    OutcomeUnknown,
    Rejected,
}

/// Tracks one execution without treating a stop request as proof of cancellation.
pub struct ExecutionTracker {
    id: String,
    state: ExecutionState,
    stop_requested: bool,
    stop_failed: bool,
    stop_acknowledged: bool,
    sql_state: Option<String>,
    stage_error: Option<String>,
}
impl ExecutionTracker {
    pub fn new(id: &str) -> io::Result<Self> {
        if !valid_execution_id(id) {
            return Err(invalid_request());
        }
        Ok(Self {
            id: id.into(),
            state: ExecutionState::AwaitingStart,
            stop_requested: false,
            stop_failed: false,
            stop_acknowledged: false,
            sql_state: None,
            stage_error: None,
        })
    }
    pub fn state(&self) -> ExecutionState {
        self.state
    }
    pub fn stop_failed(&self) -> bool {
        self.stop_failed
    }
    /// Record intent before sending, so a racing successful response is not accepted as certain.
    pub fn request_stop(&mut self) -> bool {
        if matches!(
            self.state,
            ExecutionState::Completed | ExecutionState::OutcomeUnknown | ExecutionState::Rejected
        ) {
            return false;
        }
        self.stop_requested = true;
        if self.state != ExecutionState::AwaitingStart && !self.stop_failed {
            self.state = ExecutionState::StopRequested;
        }
        true
    }
    pub fn observe(&mut self, line: &str) -> io::Result<()> {
        let mut parts = line.splitn(4, '\t');
        let kind = parts.next().ok_or_else(invalid_result)?;
        if parts.next() != Some(self.id.as_str()) {
            return Err(invalid_result());
        }
        let status = parts.next().ok_or_else(invalid_result)?;
        match (kind, status, self.state) {
            ("EXEC", "STARTED", ExecutionState::AwaitingStart) => {
                self.state = if self.stop_requested {
                    ExecutionState::StopRequested
                } else {
                    ExecutionState::Running
                };
            }
            (
                "EXEC",
                "BUSY" | "STATE_UNKNOWN" | "DISCONNECTED" | "PARAMETER_REJECTED",
                ExecutionState::AwaitingStart,
            ) => self.state = ExecutionState::Rejected,
            (
                "STOP",
                "REQUESTED" | "ALREADY_REQUESTED" | "PENDING" | "NOT_RUNNING",
                ExecutionState::StopRequested | ExecutionState::StopFailed,
            ) if self.stop_requested => {}
            (
                "STOP",
                "REQUESTED" | "ALREADY_REQUESTED" | "PENDING" | "NOT_RUNNING",
                ExecutionState::OutcomeUnknown | ExecutionState::Rejected,
            ) if self.stop_requested => {}
            ("CANCEL", "FAILED", ExecutionState::StopRequested | ExecutionState::StopFailed)
                if self.stop_requested =>
            {
                self.stop_failed = true;
                self.state = ExecutionState::StopFailed;
            }
            (
                "RESULT",
                "ERROR_STAGE",
                ExecutionState::Running
                | ExecutionState::StopRequested
                | ExecutionState::StopFailed,
            ) => {
                let code = parts.next().ok_or_else(invalid_result)?;
                if !matches!(code, "TYPE" | "PRECISION" | "LIMIT" | "SCHEMA" | "DATA") {
                    return Err(invalid_result());
                }
                self.stage_error = Some(code.into());
                self.state = ExecutionState::OutcomeUnknown;
            }
            (
                "RESULT",
                "UNKNOWN" | "ERROR_UNKNOWN",
                ExecutionState::Running
                | ExecutionState::StopRequested
                | ExecutionState::StopFailed,
            ) => {
                if status == "ERROR_UNKNOWN" {
                    if let Some(code) = parts.next() {
                        let (state, vendor) = code.split_once('/').map_or((code, None), |(s, v)| (s, Some(v)));
                        let oracle_only = code.strip_prefix("ORA-").is_some_and(|digits| digits.len() == 5 && digits.bytes().all(|b| b.is_ascii_digit()));
                        if !oracle_only && (state.len() != 5
                            || !state
                                .bytes()
                                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                            || vendor.is_some_and(|v| !v.strip_prefix("ORA-").is_some_and(|digits| digits.len() == 5 && digits.bytes().all(|b| b.is_ascii_digit()))))
                        {
                            return Err(invalid_result());
                        }
                        self.sql_state = Some(code.to_owned());
                    }
                } else if parts.next().is_some() {
                    return Err(invalid_result());
                }
                self.state = ExecutionState::OutcomeUnknown;
            }
            (
                "RESULT",
                "OK",
                ExecutionState::Running
                | ExecutionState::StopRequested
                | ExecutionState::StopFailed,
            ) if parts.next().is_some() => {
                self.state = if self.stop_requested {
                    ExecutionState::OutcomeUnknown
                } else {
                    ExecutionState::Completed
                };
            }
            _ => return Err(invalid_result()),
        }
        if kind == "STOP" {
            self.stop_acknowledged = true;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct WorkerResult {
    columns: Vec<String>,
    rows: Vec<Vec<WorkerCell>>,
    truncated: bool,
}
#[derive(Deserialize)]
struct WorkerCell {
    t: String,
    v: Option<String>,
}

fn invalid_result() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid worker result")
}

fn numeric_text(value: &str) -> bool {
    let value = value
        .strip_prefix('-')
        .or_else(|| value.strip_prefix('+'))
        .unwrap_or(value);
    let mut parts = value.split('.');
    let whole = parts.next().unwrap_or("");
    let fraction = parts.next();
    !whole.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.is_none_or(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        && parts.next().is_none()
}

/// Validate a QUERY response for the expected execution and retain exact numeric text.
pub fn decode_query_result(line: &str, execution_id: &str) -> io::Result<QueryResult> {
    let mut parts = line.splitn(4, '\t');
    if parts.next() != Some("RESULT")
        || parts.next() != Some(execution_id)
        || parts.next() != Some("OK")
    {
        return Err(invalid_result());
    }
    let bytes = STANDARD
        .decode(parts.next().ok_or_else(invalid_result)?)
        .map_err(|_| invalid_result())?;
    let input: WorkerResult = serde_json::from_slice(&bytes).map_err(|_| invalid_result())?;
    let mut rows = Vec::with_capacity(input.rows.len());
    for row in input.rows {
        if row.len() != input.columns.len() {
            return Err(invalid_result());
        }
        let mut values = Vec::with_capacity(row.len());
        for cell in row {
            let value = match (cell.t.as_str(), cell.v) {
                ("null", None) => Value::Null,
                ("bool", Some(v)) if v == "true" => Value::Bool(true),
                ("bool", Some(v)) if v == "false" => Value::Bool(false),
                ("integer", Some(v)) if numeric_text(&v) && !v.contains('.') => {
                    match v.parse::<i64>() {
                        Ok(value) => Value::Int(value),
                        Err(_) => Value::Text(v),
                    }
                }
                ("decimal", Some(v)) if numeric_text(&v) => Value::Text(v),
                ("text" | "datetime", Some(v)) => Value::Text(v),
                ("binary", Some(v)) => {
                    Value::Bytes(v.parse::<usize>().map_err(|_| invalid_result())?)
                }
                ("float", Some(v)) => {
                    let value = v.parse::<f64>().map_err(|_| invalid_result())?;
                    if !value.is_finite() {
                        return Err(invalid_result());
                    }
                    Value::Float(value)
                }
                _ => return Err(invalid_result()),
            };
            values.push(value);
        }
        rows.push(values);
    }
    let affected = rows.len() as u64;
    Ok(QueryResult {
        columns: input.columns,
        rows,
        affected,
        truncated: input.truncated,
        warnings: if input.truncated {
            vec!["ワーカーの取得上限で結果が切り詰められました".into()]
        } else {
            vec![]
        },
        ..Default::default()
    })
}

/// 分割応答の受信中は結果を公開しない。
pub struct QueryChunks {
    id: String,
    next: usize,
    failed: bool,
    result: QueryResult,
    budget: crate::types::ResultBudget,
}

impl QueryChunks {
    pub fn new(id: &str) -> io::Result<Self> {
        if !valid_execution_id(id) {
            return Err(invalid_request());
        }
        Ok(Self {
            id: id.into(),
            next: 0,
            failed: false,
            result: QueryResult::default(),
            budget: crate::types::ResultBudget::new(crate::types::MAX_RESULT_BYTES),
        })
    }

    /// CHUNK、実行ID、0から連続する番号、base64 JSONの順に受け取る。
    pub fn push(&mut self, line: &str) -> io::Result<()> {
        if self.failed {
            return Err(invalid_result());
        }
        let result = self.push_inner(line);
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    fn push_inner(&mut self, line: &str) -> io::Result<()> {
        if line.len() > 8 * 1024 * 1024 {
            return Err(invalid_result());
        }
        let mut parts = line.splitn(4, '\t');
        if parts.next() != Some("CHUNK") || parts.next() != Some(self.id.as_str()) {
            return Err(invalid_result());
        }
        let sequence: usize = parts
            .next()
            .ok_or_else(invalid_result)?
            .parse()
            .map_err(|_| invalid_result())?;
        if sequence != self.next {
            return Err(invalid_result());
        }
        let payload = parts.next().ok_or_else(invalid_result)?;
        let chunk =
            decode_query_result(&format!("RESULT\t{}\tOK\t{}", self.id, payload), &self.id)?;
        if chunk.truncated || chunk.columns.is_empty() || chunk.columns.len() > 16_384 {
            return Err(invalid_result());
        }
        if self.next == 0 {
            self.result.columns = chunk.columns;
        } else if self.result.columns != chunk.columns {
            return Err(invalid_result());
        }
        if chunk.rows.len() > 256
            || self.result.rows.len().saturating_add(chunk.rows.len())
                > crate::types::DEFAULT_MAX_ROWS
        {
            return Err(invalid_result());
        }
        for row in chunk.rows {
            if !self.budget.push(&mut self.result, row) {
                return Err(invalid_result());
            }
        }
        self.next = self.next.checked_add(1).ok_or_else(invalid_result)?;
        Ok(())
    }

    pub fn finish(mut self, chunks: usize, truncated: bool) -> io::Result<QueryResult> {
        if self.failed || self.next == 0 || self.next != chunks {
            return Err(invalid_result());
        }
        if truncated {
            self.result.truncated = true;
            self.result
                .warnings
                .push("ワーカーの取得上限で結果が切り詰められました".into());
        }
        self.result.affected = self.result.rows.len() as u64;
        Ok(self.result)
    }
}

/// Access表の結合取込用。画面結果と違い、バイナリ本体と長文を保持する。
#[cfg(feature = "sqlite")]
pub struct StageChunks {
    id: String,
    next: usize,
    failed: bool,
    bytes: usize,
    columns: Vec<String>,
    kinds: Vec<String>,
    affinities: Vec<crate::federated::SqliteAffinity>,
    rows: Vec<Vec<crate::federated::StagedValue>>,
}

#[cfg(feature = "sqlite")]
pub struct StagedRows {
    pub has_decimal: bool,
    pub columns: Vec<String>,
    pub affinities: Vec<crate::federated::SqliteAffinity>,
    pub rows: Vec<Vec<crate::federated::StagedValue>>,
}

#[cfg(feature = "sqlite")]
impl StageChunks {
    pub fn new(id: &str) -> io::Result<Self> {
        if !valid_execution_id(id) {
            return Err(invalid_request());
        }
        Ok(Self {
            id: id.into(),
            next: 0,
            failed: false,
            bytes: 0,
            columns: Vec::new(),
            kinds: Vec::new(),
            affinities: Vec::new(),
            rows: Vec::new(),
        })
    }
    pub fn push(&mut self, line: &str) -> io::Result<()> {
        if self.failed {
            return Err(invalid_result());
        }
        let result = self.push_inner(line);
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn push_inner(&mut self, line: &str) -> io::Result<()> {
        use crate::federated::{SqliteAffinity as A, StagedValue as V};
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Chunk {
            columns: Vec<String>,
            affinities: Vec<String>,
            rows: Vec<Vec<WorkerCell>>,
        }
        if line.len() > 8 * 1024 * 1024 {
            return Err(invalid_result());
        }
        let mut parts = line.splitn(4, '\t');
        if parts.next() != Some("STAGE_CHUNK") || parts.next() != Some(self.id.as_str()) {
            return Err(invalid_result());
        }
        let sequence: usize = parts
            .next()
            .ok_or_else(invalid_result)?
            .parse()
            .map_err(|_| invalid_result())?;
        if sequence != self.next {
            return Err(invalid_result());
        }
        let bytes = STANDARD
            .decode(parts.next().ok_or_else(invalid_result)?)
            .map_err(|_| invalid_result())?;
        let chunk: Chunk = serde_json::from_slice(&bytes).map_err(|_| invalid_result())?;
        let affinities = chunk
            .affinities
            .iter()
            .map(|name| match name.as_str() {
                "integer" => Ok(A::Integer),
                "real" => Ok(A::Real),
                "text" | "datetime" | "decimal" => Ok(A::Text),
                "binary" => Ok(A::Blob),
                _ => Err(invalid_result()),
            })
            .collect::<io::Result<Vec<_>>>()?;
        if chunk.columns.is_empty()
            || chunk.columns.len() > 1024
            || chunk.columns.len() != affinities.len()
            || chunk
                .columns
                .iter()
                .any(|name| name.is_empty() || name.contains('\0'))
        {
            return Err(invalid_result());
        }
        if self.next == 0 {
            self.columns = chunk.columns;
            self.kinds = chunk.affinities;
            self.affinities = affinities;
        } else if self.columns != chunk.columns || self.kinds != chunk.affinities {
            return Err(invalid_result());
        }
        if chunk.rows.len() > 256 || self.rows.len().saturating_add(chunk.rows.len()) > 100_000 {
            return Err(invalid_result());
        }
        for row in chunk.rows {
            if row.len() != self.columns.len() {
                return Err(invalid_result());
            }
            let mut values = Vec::with_capacity(row.len());
            let mut size = row.len().saturating_mul(std::mem::size_of::<V>());
            for ((cell, affinity), kind) in row.into_iter().zip(&self.affinities).zip(&self.kinds) {
                let value = match (cell.t.as_str(), cell.v, affinity) {
                    ("null", None, _) => V::Null,
                    ("integer", Some(v), A::Integer) => {
                        V::Int(v.parse().map_err(|_| invalid_result())?)
                    }
                    ("real", Some(v), A::Real) => {
                        let n: f64 = v.parse().map_err(|_| invalid_result())?;
                        if !n.is_finite() {
                            return Err(invalid_result());
                        }
                        V::Float(n)
                    }
                    ("decimal", Some(v), A::Text)
                        if kind == "decimal" && v.len() <= 256 && numeric_text(&v) =>
                    {
                        size = size.saturating_add(v.len());
                        V::Decimal(v)
                    }
                    ("text", Some(v), A::Text) if kind != "decimal" => {
                        if v.encode_utf16().count() > 1_000_000 {
                            return Err(invalid_result());
                        }
                        size = size.saturating_add(v.len());
                        V::Text(v)
                    }
                    ("binary", Some(v), A::Blob) => {
                        let b = STANDARD.decode(v).map_err(|_| invalid_result())?;
                        if b.len() > 1_000_000 {
                            return Err(invalid_result());
                        }
                        size = size.saturating_add(b.len());
                        V::Binary(b)
                    }
                    _ => return Err(invalid_result()),
                };
                values.push(value);
            }
            if size > (64 * 1024 * 1024usize).saturating_sub(self.bytes) {
                return Err(invalid_result());
            }
            self.bytes += size;
            self.rows.push(values);
        }
        self.next = self.next.checked_add(1).ok_or_else(invalid_result)?;
        Ok(())
    }
    pub fn finish(self, chunks: usize, truncated: bool) -> io::Result<StagedRows> {
        if self.failed || self.next == 0 || self.next != chunks || truncated {
            return Err(invalid_result());
        }
        Ok(StagedRows {
            has_decimal: self.kinds.iter().any(|kind| kind == "decimal"),
            columns: self.columns,
            affinities: self.affinities,
            rows: self.rows,
        })
    }
}

/// A separate send handle allows stop requests while another thread waits for a result.
#[derive(Clone)]
pub struct WorkerSender(Arc<Mutex<ChildStdin>>);
impl WorkerSender {
    /// Send one protocol line. Callers must not include literal CR/LF in values.
    pub fn send(&self, line: &str) -> io::Result<()> {
        if line.len() as u64 > MAX_LINE_BYTES || line.contains(['\r', '\n']) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid worker message",
            ));
        }
        let mut input = self
            .0
            .lock()
            .map_err(|_| io::Error::other("worker input unavailable"))?;
        writeln!(input, "{line}")?;
        input.flush()
    }
}

/// Line-oriented transport for the isolated diagnostic worker.
pub struct WorkerTransport {
    child: Arc<Mutex<Child>>,
    termination_sent: Arc<AtomicBool>,
    sender: WorkerSender,
    output: mpsc::Receiver<io::Result<String>>,
}
/// Independent emergency termination handle for one specific worker process.
/// The caller must explicitly decide to discard the connection; the database
/// outcome and any uncommitted transaction remain unknown after this action.
#[derive(Clone)]
pub struct WorkerTerminator {
    child: Arc<Mutex<Child>>,
    termination_sent: Arc<AtomicBool>,
}
impl WorkerTerminator {
    #[cfg(test)]
    pub(crate) fn has_exited(&self) -> io::Result<bool> {
        self.child.lock().map_err(|_| io::Error::other("worker process unavailable"))?
            .try_wait().map(|status| status.is_some())
    }
    /// Returns false if termination was already requested or the worker was gone.
    /// A true result is a request, not proof that the process has exited.
    pub fn terminate(&self) -> io::Result<bool> {
        let mut child = self
            .child
            .lock()
            .map_err(|_| io::Error::other("worker process unavailable"))?;
        if self.termination_sent.load(Ordering::Acquire) {
            return Ok(false);
        }
        if child.try_wait()?.is_some() {
            self.termination_sent.store(true, Ordering::Release);
            return Ok(false);
        }
        child.kill()?;
        self.termination_sent.store(true, Ordering::Release);
        Ok(true)
    }
}
impl WorkerTransport {
    /// Starts the explicit executable without a console or command-line credentials.
    pub fn start(path: &Path) -> io::Result<Self> {
        Self::start_command(&mut Command::new(path))
    }
    pub(crate) fn start_command(command: &mut Command) -> io::Result<Self> {
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(
                if cfg!(debug_assertions)
                    && std::env::var_os("SAFESQL_WORKER_TEST_ERRORS").is_some()
                {
                    Stdio::inherit()
                } else {
                    Stdio::null()
                },
            )
            .spawn()?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("worker input unavailable"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("worker output unavailable"))?;
        let (send, output) = mpsc::sync_channel(32);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut bytes = Vec::new();
                let read = reader
                    .by_ref()
                    .take(MAX_LINE_BYTES + 1)
                    .read_until(b'\n', &mut bytes);
                let message = match read {
                    Ok(0) => break,
                    Ok(_)
                        if bytes.len() as u64 > MAX_LINE_BYTES || bytes.last() != Some(&b'\n') =>
                    {
                        Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "invalid worker response",
                        ))
                    }
                    Ok(_) => {
                        bytes.pop();
                        if bytes.last() == Some(&b'\r') {
                            bytes.pop();
                        }
                        String::from_utf8(bytes).map_err(|_| {
                            io::Error::new(io::ErrorKind::InvalidData, "invalid worker response")
                        })
                    }
                    Err(error) => Err(error),
                };
                let invalid = message.is_err();
                if send.send(message).is_err() || invalid {
                    break;
                }
            }
        });
        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            termination_sent: Arc::new(AtomicBool::new(false)),
            sender: WorkerSender(Arc::new(Mutex::new(input))),
            output,
        })
    }
    pub fn sender(&self) -> WorkerSender {
        self.sender.clone()
    }
    pub fn terminator(&self) -> WorkerTerminator {
        WorkerTerminator {
            child: self.child.clone(),
            termination_sent: self.termination_sent.clone(),
        }
    }
    pub fn termination_requested(&self) -> bool {
        self.termination_sent.load(Ordering::Acquire)
    }
    pub fn receive(&self, timeout: Duration) -> io::Result<String> {
        match self.output.recv_timeout(timeout) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "worker response timeout",
            )),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "worker disconnected; database outcome may be unknown",
            )),
        }
    }
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child
            .lock()
            .map_err(|_| io::Error::other("worker process unavailable"))?
            .try_wait()
    }
    /// Explicit emergency action: the caller must handle possible uncommitted changes.
    pub fn force_terminate(&mut self) -> io::Result<()> {
        self.terminator().terminate().map(|_| ())
    }
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            if let Some(status) = self.try_wait()? {
                return Ok(status);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

struct StopState {
    requested: AtomicBool,
    send_failed: AtomicBool,
    finished: AtomicBool,
    completion_gate: Mutex<()>,
}

/// Can request cancellation without borrowing the result receiver or connection lock.
#[derive(Clone)]
pub struct ExecutionStop {
    id: String,
    sender: WorkerSender,
    state: Arc<StopState>,
}
impl ExecutionStop {
    /// Returns false if already finished. A successful send is not proof of cancellation.
    pub fn request(&self) -> io::Result<bool> {
        let _guard = self
            .state
            .completion_gate
            .lock()
            .map_err(|_| io::Error::other("worker stop state unavailable"))?;
        if self.state.finished.load(Ordering::Acquire) {
            return Ok(false);
        }
        if self.state.requested.swap(true, Ordering::AcqRel) {
            return Ok(true);
        }
        if let Err(error) = self.sender.send(&stop_request(&self.id)?) {
            self.state.send_failed.store(true, Ordering::Release);
            return Err(error);
        }
        Ok(true)
    }
}

pub enum ExecutionOutcome {
    Query(QueryResult),
    #[cfg(feature = "sqlite")]
    Staged(StagedRows),
    Mutation(Option<u64>),
    Unknown {
        stop_failed: bool,
        sql_state: Option<String>,
        stage_error: Option<String>,
    },
    Rejected,
}

/// Experimental single-operation coordinator. The caller must serialize use of the
/// transport and keep this object until completion; a pipe failure leaves outcome unknown.
pub struct ActiveExecution {
    tracker: ExecutionTracker,
    stop: Arc<StopState>,
    query: bool,
    chunks: Option<QueryChunks>,
    streaming: bool,
    routine: bool,
    #[cfg(feature = "sqlite")]
    stage: Option<StageChunks>,
    #[cfg(feature = "sqlite")]
    staging: bool,
}
impl ActiveExecution {
    /// 完了前の受信済みチャンク数。内容は公開しない。
    pub fn buffered_chunks(&self) -> usize {
        #[cfg(feature = "sqlite")]
        if let Some(stage) = &self.stage {
            return stage.next;
        }
        self.chunks.as_ref().map_or(0, |chunks| chunks.next)
    }
    /// Invalidate outstanding stop handles when the owning process is abandoned.
    pub(crate) fn abandon(&self) {
        self.stop.finished.store(true, Ordering::Release);
    }

    pub fn start(
        transport: &WorkerTransport,
        id: &str,
        sql: &str,
        args: &[BindValue],
        query: bool,
        access: bool,
    ) -> io::Result<(Self, ExecutionStop)> {
        Self::start_limited(
            transport,
            id,
            sql,
            args,
            query,
            access,
            crate::types::DEFAULT_MAX_ROWS,
        )
    }
    pub fn start_limited(
        transport: &WorkerTransport,
        id: &str,
        sql: &str,
        args: &[BindValue],
        query: bool,
        access: bool,
        max_rows: usize,
    ) -> io::Result<(Self, ExecutionStop)> {
        let request = statement_request(id, sql, args, query, access)?;
        let request = if query {
            let mut parts = request.splitn(4, '\t');
            let _ = parts.next();
            let request_id = parts.next().ok_or_else(invalid_request)?;
            let encoded_sql = parts.next().ok_or_else(invalid_request)?;
            let mut request = format!(
                "QUERY2\t{request_id}\t{encoded_sql}\t{}",
                max_rows.min(crate::types::DEFAULT_MAX_ROWS)
            );
            if let Some(args) = parts.next() {
                request.push('\t');
                request.push_str(args);
            }
            request
        } else {
            request
        };
        Self::start_request(transport, id, &request, query, query)
    }
    pub(crate) fn start_routine(
        transport: &WorkerTransport, id: &str, sql: &str, args: &[BindValue], max_rows: usize,
    ) -> io::Result<(Self, ExecutionStop)> {
        let request = statement_request(id, sql, args, true, false)?;
        let mut parts = request.splitn(4, '\t');
        let _ = parts.next();
        let request_id = parts.next().ok_or_else(invalid_request)?;
        let encoded_sql = parts.next().ok_or_else(invalid_request)?;
        let mut request = format!("CALL2\t{request_id}\t{encoded_sql}\t{}", max_rows.min(crate::types::DEFAULT_MAX_ROWS));
        if let Some(args) = parts.next() { request.push('\t'); request.push_str(args); }
        let (mut active, stop) = Self::start_request(transport, id, &request, true, true)?;
        active.routine = true;
        Ok((active, stop))
    }
    pub(crate) fn start_metadata(
        transport: &WorkerTransport,
        id: &str,
        kind: &str,
    ) -> io::Result<(Self, ExecutionStop)> {
        if !valid_execution_id(id)
            || !matches!(
                kind,
                "Tables"
                    | "Views"
                    | "Columns"
                    | "OracleColumns"
                    | "OracleTables"
                    | "OracleViews"
                    | "DirectTables"
                    | "DirectColumns"
                    | "DirectIndexes"
            )
        {
            return Err(invalid_request());
        }
        Self::start_request(
            transport,
            id,
            &format!("METADATA\t{id}\t{kind}"),
            true,
            false,
        )
    }
    #[cfg(feature = "sqlite")]
    pub(crate) fn start_access_stage(
        transport: &WorkerTransport,
        id: &str,
        table: &str,
    ) -> io::Result<(Self, ExecutionStop)> {
        if !valid_execution_id(id) || table.is_empty() || table.contains(['[', ']', '\0']) {
            return Err(invalid_request());
        }
        Self::start_stage_request(transport, id, table, "STAGE_ACCESS")
    }
    #[cfg(feature = "sqlite")]
    pub(crate) fn start_oracle_stage(
        transport: &WorkerTransport,
        id: &str,
        table: &str,
    ) -> io::Result<(Self, ExecutionStop)> {
        let parts: Vec<String> = serde_json::from_str(table).map_err(|_| invalid_request())?;
        if parts.is_empty()
            || parts.len() > 2
            || parts.iter().any(|p| p.is_empty() || p.contains('\0'))
        {
            return Err(invalid_request());
        }
        Self::start_stage_request(transport, id, table, "STAGE_ORACLE")
    }
    #[cfg(feature = "sqlite")]
    fn start_stage_request(
        transport: &WorkerTransport,
        id: &str,
        table: &str,
        command: &str,
    ) -> io::Result<(Self, ExecutionStop)> {
        let stage = StageChunks::new(id)?;
        let request = format!("{command}\t{id}\t{}", STANDARD.encode(table));
        let (mut active, stop) = Self::start_request(transport, id, &request, false, false)?;
        active.stage = Some(stage);
        active.staging = true;
        Ok((active, stop))
    }
    fn start_request(
        transport: &WorkerTransport,
        id: &str,
        request: &str,
        query: bool,
        streaming: bool,
    ) -> io::Result<(Self, ExecutionStop)> {
        let tracker = ExecutionTracker::new(id)?;
        let sender = transport.sender();
        // A failed write may have been partial: callers must treat the DB outcome as unknown.
        sender.send(request)?;
        let state = Arc::new(StopState {
            requested: AtomicBool::new(false),
            send_failed: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            completion_gate: Mutex::new(()),
        });
        Ok((
            Self {
                tracker,
                stop: state.clone(),
                query,
                chunks: if streaming {
                    Some(QueryChunks::new(id)?)
                } else {
                    None
                },
                streaming,
                routine: false,
                #[cfg(feature = "sqlite")]
                stage: None,
                #[cfg(feature = "sqlite")]
                staging: false,
            },
            ExecutionStop {
                id: id.into(),
                sender,
                state,
            },
        ))
    }
    pub fn state(&self) -> ExecutionState {
        let state = self.tracker.state();
        if self.stop.send_failed.load(Ordering::Acquire)
            && !matches!(
                state,
                ExecutionState::Completed
                    | ExecutionState::OutcomeUnknown
                    | ExecutionState::Rejected
            )
        {
            ExecutionState::StopFailed
        } else {
            state
        }
    }
    /// A timeout is only a wait, not a failed or canceled SQL operation.
    pub fn poll(
        &mut self,
        transport: &WorkerTransport,
        timeout: Duration,
    ) -> io::Result<Option<ExecutionOutcome>> {
        if self.stop.finished.load(Ordering::Acquire) {
            return Err(invalid_request());
        }
        if self.stop.requested.load(Ordering::Acquire) {
            self.tracker.request_stop();
        }
        let line = match transport.receive(timeout) {
            Ok(line) => line,
            Err(error) if error.kind() == io::ErrorKind::TimedOut => return Ok(None),
            Err(error) => {
                self.stop.finished.store(true, Ordering::Release);
                return Err(error);
            }
        };
        // A stop request can race with receipt of this line.
        if self.stop.requested.load(Ordering::Acquire) {
            self.tracker.request_stop();
        }
        #[cfg(feature = "sqlite")]
        if line.starts_with("STAGE_CHUNK\t") {
            let allowed = matches!(
                self.tracker.state(),
                ExecutionState::Running
                    | ExecutionState::StopRequested
                    | ExecutionState::StopFailed
            );
            if !self.staging
                || !allowed
                || line.split('\t').nth(1) != Some(self.tracker.id.as_str())
            {
                self.stop.finished.store(true, Ordering::Release);
                return Err(invalid_result());
            }
            if self.stop.requested.load(Ordering::Acquire) {
                self.stage = None;
                return Ok(None);
            }
            if let Err(error) = self
                .stage
                .as_mut()
                .ok_or_else(invalid_result)
                .and_then(|stage| stage.push(&line))
            {
                self.stop.finished.store(true, Ordering::Release);
                return Err(error);
            }
            return Ok(None);
        }
        if line.starts_with("CHUNK\t") {
            let allowed = matches!(
                self.tracker.state(),
                ExecutionState::Running
                    | ExecutionState::StopRequested
                    | ExecutionState::StopFailed
            );
            if !self.streaming
                || !allowed
                || line.split('\t').nth(1) != Some(self.tracker.id.as_str())
            {
                self.stop.finished.store(true, Ordering::Release);
                return Err(invalid_result());
            }
            if self.stop.requested.load(Ordering::Acquire) {
                self.chunks = None;
                return Ok(None);
            }
            if let Err(error) = self
                .chunks
                .as_mut()
                .ok_or_else(invalid_result)
                .and_then(|chunks| chunks.push(&line))
            {
                self.stop.finished.store(true, Ordering::Release);
                return Err(error);
            }
            return Ok(None);
        }
        if let Err(error) = self.tracker.observe(&line) {
            self.stop.finished.store(true, Ordering::Release);
            return Err(error);
        }
        match self.tracker.state() {
            ExecutionState::Completed
            | ExecutionState::OutcomeUnknown
            | ExecutionState::Rejected => {
                // A stop writer and completion must agree on who won the race.
                // If STOP was sent, consume its response before another operation
                // may use this worker, even when RESULT arrived first.
                let _guard = self
                    .stop
                    .completion_gate
                    .lock()
                    .map_err(|_| io::Error::other("worker stop state unavailable"))?;
                if self.stop.requested.load(Ordering::Acquire) {
                    self.tracker.stop_requested = true;
                    if self.tracker.state == ExecutionState::Completed {
                        self.tracker.state = ExecutionState::OutcomeUnknown;
                    }
                    if !self.tracker.stop_acknowledged
                        && !self.stop.send_failed.load(Ordering::Acquire)
                    {
                        return Ok(None);
                    }
                }
                self.stop.finished.store(true, Ordering::Release);
                if self.tracker.state() == ExecutionState::OutcomeUnknown
                    || self.stop.requested.load(Ordering::Acquire)
                {
                    return Ok(Some(ExecutionOutcome::Unknown {
                        stop_failed: self.tracker.stop_failed()
                            || self.stop.send_failed.load(Ordering::Acquire),
                        sql_state: self.tracker.sql_state.clone(),
                        stage_error: self.tracker.stage_error.clone(),
                    }));
                }
                if self.tracker.state() == ExecutionState::Rejected {
                    return Ok(Some(ExecutionOutcome::Rejected));
                }
                #[cfg(feature = "sqlite")]
                if self.staging {
                    #[derive(Deserialize)]
                    #[serde(deny_unknown_fields)]
                    struct StageEnd {
                        chunks: usize,
                        truncated: bool,
                    }
                    let encoded = line.splitn(4, '\t').nth(3).ok_or_else(invalid_result)?;
                    if encoded.len() > 1024 {
                        return Err(invalid_result());
                    }
                    let bytes = STANDARD.decode(encoded).map_err(|_| invalid_result())?;
                    let end: StageEnd =
                        serde_json::from_slice(&bytes).map_err(|_| invalid_result())?;
                    return self
                        .stage
                        .take()
                        .ok_or_else(invalid_result)?
                        .finish(end.chunks, end.truncated)
                        .map(|result| Some(ExecutionOutcome::Staged(result)));
                }
                if self.query {
                    if self.streaming {
                        #[derive(Deserialize)]
                        #[serde(deny_unknown_fields)]
                        struct StreamEnd {
                            chunks: usize,
                            truncated: bool,
                        }
                        let encoded = line.splitn(4, '\t').nth(3).ok_or_else(invalid_result)?;
                        if encoded.len() > 1024 {
                            return Err(invalid_result());
                        }
                        let bytes = STANDARD.decode(encoded).map_err(|_| invalid_result())?;
                        let end: StreamEnd =
                            serde_json::from_slice(&bytes).map_err(|_| invalid_result())?;
                        if self.routine && end.chunks == 0 && !end.truncated {
                            let chunks = self.chunks.take().ok_or_else(invalid_result)?;
                            if chunks.next != 0 || chunks.failed { return Err(invalid_result()); }
                            return Ok(Some(ExecutionOutcome::Mutation(None)));
                        }
                        return self
                            .chunks
                            .take()
                            .ok_or_else(invalid_result)?
                            .finish(end.chunks, end.truncated)
                            .map(|result| Some(ExecutionOutcome::Query(result)));
                    }
                    return decode_query_result(&line, &self.tracker.id)
                        .map(|result| Some(ExecutionOutcome::Query(result)));
                }
                let encoded = line.splitn(4, '\t').nth(3).ok_or_else(invalid_result)?;
                let bytes = STANDARD.decode(encoded).map_err(|_| invalid_result())?;
                let count = std::str::from_utf8(&bytes).map_err(|_| invalid_result())?;
                let affected = if count == "UNKNOWN" {
                    None
                } else {
                    Some(count.parse().map_err(|_| invalid_result())?)
                };
                Ok(Some(ExecutionOutcome::Mutation(affected)))
            }
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(value: serde_json::Value) -> String {
        format!("RESULT\ttest\tOK\t{}", STANDARD.encode(value.to_string()))
    }
    fn chunk(id: &str, number: usize, columns: &[&str], rows: serde_json::Value) -> String {
        let value = serde_json::json!({"columns":columns, "rows":rows, "truncated":false});
        format!(
            "CHUNK\t{id}\t{number}\t{}",
            STANDARD.encode(value.to_string())
        )
    }
    #[test]
    fn chunk_receiver_checks_order_columns_and_completion() {
        let mut chunks = QueryChunks::new("run-1").unwrap();
        chunks
            .push(&chunk(
                "run-1",
                0,
                &["id"],
                serde_json::json!([[{"t":"integer", "v":"1"}]]),
            ))
            .unwrap();
        chunks
            .push(&chunk(
                "run-1",
                1,
                &["id"],
                serde_json::json!([[{"t":"integer", "v":"2"}]]),
            ))
            .unwrap();
        let result = chunks.finish(2, false).unwrap();
        assert_eq!(result.rows, vec![vec![Value::Int(1)], vec![Value::Int(2)]]);
        assert!(!result.truncated);
        for bad in [
            chunk("wrong", 1, &["id"], serde_json::json!([])),
            chunk("run-1", 2, &["id"], serde_json::json!([])),
            chunk("run-1", 1, &["other"], serde_json::json!([])),
        ] {
            let mut chunks = QueryChunks::new("run-1").unwrap();
            chunks
                .push(&chunk("run-1", 0, &["id"], serde_json::json!([])))
                .unwrap();
            assert!(chunks.push(&bad).is_err());
            assert!(chunks.finish(1, false).is_err());
        }
        let mut incomplete = QueryChunks::new("run-1").unwrap();
        incomplete
            .push(&chunk("run-1", 0, &["id"], serde_json::json!([])))
            .unwrap();
        assert!(incomplete.finish(2, false).is_err());
    }
    #[test]
    fn chunk_receiver_rejects_excess_rows_and_preserves_limits() {
        let rows = (0..257)
            .map(|_| serde_json::json!([{"t":"integer", "v":"1"}]))
            .collect::<Vec<_>>();
        let mut chunks = QueryChunks::new("run").unwrap();
        assert!(chunks
            .push(&chunk("run", 0, &["id"], serde_json::json!(rows)))
            .is_err());
        assert!(chunks.finish(0, false).is_err());
        let mut chunks = QueryChunks::new("run").unwrap();
        chunks
            .push(&chunk("run", 0, &["id"], serde_json::json!([])))
            .unwrap();
        let result = chunks.finish(1, true).unwrap();
        assert!(result.truncated && !result.warnings.is_empty());
    }
    #[test]
    fn chunk_receiver_rejects_total_capacity_overflow_without_publishing() {
        let rows = (0..32)
            .map(|_| serde_json::json!([{"t":"text", "v":"x".repeat(100_000)}]))
            .collect::<Vec<_>>();
        let mut chunks = QueryChunks::new("run").unwrap();
        let mut rejected = false;
        for sequence in 0..12 {
            if chunks
                .push(&chunk("run", sequence, &["data"], serde_json::json!(rows)))
                .is_err()
            {
                rejected = true;
                break;
            }
        }
        assert!(rejected);
        assert!(chunks.finish(12, false).is_err());
    }
    #[cfg(feature = "sqlite")]
    #[test]
    fn stage_decimal_values_remain_exact_and_invalid_numbers_are_rejected() {
        for (value, valid) in [
            ("123456789012345678901234567890.12345678", true),
            ("1.2.3", false),
        ] {
            let payload = serde_json::json!({"columns":["amount"],"affinities":["decimal"],"rows":[[{"t":"decimal","v":value}]]});
            let line = format!(
                "STAGE_CHUNK\trun\t0\t{}",
                STANDARD.encode(serde_json::to_vec(&payload).unwrap())
            );
            let mut chunks = StageChunks::new("run").unwrap();
            if valid {
                chunks.push(&line).unwrap();
                let result = chunks.finish(1, false).unwrap();
                assert!(result.has_decimal);
                assert_eq!(
                    result.rows[0][0],
                    crate::federated::StagedValue::Decimal(value.into())
                );
            } else {
                assert!(chunks.push(&line).is_err());
            }
        }
    }
    #[cfg(feature = "sqlite")]
    #[test]
    fn stage_chunks_preserve_values_and_refuse_partial_or_changed_schema() {
        use crate::federated::{SqliteAffinity, StagedValue};
        let long = "あ".repeat(100_001);
        let payload = serde_json::json!({"columns":["flag","body","data","when"],"affinities":["integer","text","binary","datetime"],"rows":[[
            {"t":"integer","v":"-1"}, {"t":"text","v":long}, {"t":"binary","v":STANDARD.encode([0,1,255])}, {"t":"text","v":"2026-01-02 03:04:05"}
        ]]});
        let make = |seq, value: &serde_json::Value| {
            format!(
                "STAGE_CHUNK\trun\t{seq}\t{}",
                STANDARD.encode(value.to_string())
            )
        };
        let mut chunks = StageChunks::new("run").unwrap();
        chunks.push(&make(0, &payload)).unwrap();
        let result = chunks.finish(1, false).unwrap();
        assert_eq!(
            result.affinities,
            [
                SqliteAffinity::Integer,
                SqliteAffinity::Text,
                SqliteAffinity::Blob,
                SqliteAffinity::Text
            ]
        );
        assert_eq!(result.rows[0][0], StagedValue::Int(-1));
        assert!(
            matches!(&result.rows[0][1], StagedValue::Text(value) if value.chars().count() == 100_001)
        );
        assert_eq!(result.rows[0][2], StagedValue::Binary(vec![0, 1, 255]));
        let mut partial = StageChunks::new("run").unwrap();
        partial.push(&make(0, &payload)).unwrap();
        assert!(partial.finish(1, true).is_err());
        let mut mismatch = StageChunks::new("run").unwrap();
        mismatch.push(&make(0, &payload)).unwrap();
        let mut changed = payload.clone();
        changed["affinities"][3] = serde_json::json!("text");
        assert!(mismatch.push(&make(1, &changed)).is_err());
        assert!(mismatch.finish(1, false).is_err());
    }
    #[cfg(feature = "sqlite")]
    #[test]
    fn stage_chunks_reject_unsupported_or_malformed_values() {
        let make = |affinity: &str, cell: serde_json::Value| {
            format!(
                "STAGE_CHUNK\trun\t0\t{}",
                STANDARD.encode(
                    serde_json::json!({"columns":["x"],"affinities":[affinity],"rows":[[cell]]})
                        .to_string()
                )
            )
        };
        for input in [
            make("decimal", serde_json::json!({"t":"text","v":"1.2"})),
            make("integer", serde_json::json!({"t":"text","v":"1"})),
            make("real", serde_json::json!({"t":"real","v":"NaN"})),
            make("binary", serde_json::json!({"t":"binary","v":"invalid!"})),
            make(
                "text",
                serde_json::json!({"t":"text","v":"x".repeat(1_000_001)}),
            ),
            make(
                "binary",
                serde_json::json!({"t":"binary","v":STANDARD.encode(vec![0u8; 1_000_001])}),
            ),
        ] {
            let mut chunks = StageChunks::new("run").unwrap();
            assert!(chunks.push(&input).is_err());
            assert!(chunks.finish(1, false).is_err());
        }
    }
    #[test]
    fn stop_failure_and_success_race_remain_unknown() {
        let mut tracker = ExecutionTracker::new("run-1").unwrap();
        assert!(tracker.request_stop());
        tracker.observe("EXEC\trun-1\tSTARTED").unwrap();
        assert_eq!(tracker.state(), ExecutionState::StopRequested);
        tracker.observe("STOP\trun-1\tREQUESTED").unwrap();
        tracker.observe("CANCEL\trun-1\tFAILED").unwrap();
        assert_eq!(tracker.state(), ExecutionState::StopFailed);
        tracker.observe("RESULT\trun-1\tOK\tMA==").unwrap();
        assert_eq!(tracker.state(), ExecutionState::OutcomeUnknown);
        assert!(tracker.stop_failed());
        assert!(!tracker.request_stop());
        tracker.observe("STOP\trun-1\tNOT_RUNNING").unwrap();
        assert!(tracker.observe("RESULT\tother\tUNKNOWN").is_err());
    }
    #[test]
    fn sqlstate_is_bounded_and_driver_text_is_rejected() {
        let mut tracker = ExecutionTracker::new("run").unwrap();
        tracker.observe("EXEC\trun\tSTARTED").unwrap();
        tracker
            .observe("RESULT\trun\tERROR_UNKNOWN\t42S02")
            .unwrap();
        assert_eq!(tracker.state(), ExecutionState::OutcomeUnknown);
        assert_eq!(tracker.sql_state.as_deref(), Some("42S02"));
        let mut oracle = ExecutionTracker::new("run").unwrap();
        oracle.observe("EXEC\trun\tSTARTED").unwrap();
        oracle.observe("RESULT\trun\tERROR_UNKNOWN\t72000/ORA-20001").unwrap();
        assert_eq!(oracle.sql_state.as_deref(), Some("72000/ORA-20001"));
        let mut managed = ExecutionTracker::new("run").unwrap();
        managed.observe("EXEC\trun\tSTARTED").unwrap();
        managed.observe("RESULT\trun\tERROR_UNKNOWN\tORA-20001").unwrap();
        assert_eq!(managed.sql_state.as_deref(), Some("ORA-20001"));
        for bad in ["", "42s02", "42S02\tsecret", "password", "１２３４５", "72000/ORA-20001secret", "ORA-20001secret", "ORA-2000", "72000/ORA-2000", "72000/ORA-20001/ORA-20002"] {
            let mut tracker = ExecutionTracker::new("run").unwrap();
            tracker.observe("EXEC\trun\tSTARTED").unwrap();
            assert!(tracker
                .observe(&format!("RESULT\trun\tERROR_UNKNOWN\t{bad}"))
                .is_err());
        }
        let mut tracker = ExecutionTracker::new("run").unwrap();
        tracker.observe("EXEC\trun\tSTARTED").unwrap();
        tracker.observe("RESULT\trun\tERROR_UNKNOWN").unwrap();
        assert_eq!(tracker.sql_state, None);
    }
    #[test]
    fn request_encodes_sql_and_values_separately_and_rejects_invalid_inputs() {
        let sql = "SELECT * FROM users WHERE name=?";
        let value = "日本語' OR 1=1 --";
        let request =
            statement_request("run-1", sql, &[BindValue::Text(value.into())], true, true).unwrap();
        let pieces: Vec<_> = request.split('\t').collect();
        assert_eq!(STANDARD.decode(pieces[2]).unwrap(), sql.as_bytes());
        assert_eq!(
            STANDARD
                .decode(pieces[3].strip_prefix("S:").unwrap())
                .unwrap(),
            value.as_bytes()
        );
        assert!(statement_request("bad\tid", sql, &[], true, true).is_err());
        assert!(statement_request("ok", sql, &[BindValue::Int(i64::MAX)], true, true).is_err());
        assert!(statement_request("ok", sql, &[BindValue::Float(f64::NAN)], true, false).is_err());
        let datetime = chrono::NaiveDateTime::parse_from_str(
            "2026-11-20 12:34:56.123",
            "%Y-%m-%d %H:%M:%S%.f",
        )
        .unwrap();
        let time_request = statement_request(
            "time",
            "SELECT ?",
            &[BindValue::Datetime(datetime)],
            true,
            true,
        )
        .unwrap();
        let parameter = time_request
            .split('\t')
            .nth(3)
            .unwrap()
            .strip_prefix("S:")
            .unwrap();
        assert_eq!(
            STANDARD.decode(parameter).unwrap(),
            b"2026-11-20 12:34:56.123"
        );
        assert!(stop_request("a\nb").is_err());
        assert_eq!(stop_request("run-1").unwrap(), "STOP\trun-1");
    }
    #[test]
    fn preserves_exact_numeric_text_and_flags_truncation() {
        let decimal = "1234567890123456789012345678901234.5678";
        let input = serde_json::json!({"columns":["n", "large", "empty"], "rows":[[
            {"t":"decimal", "v":decimal}, {"t":"integer", "v":"9223372036854775808"}, {"t":"null", "v":null}
        ]], "truncated":true});
        let result = decode_query_result(&line(input), "test").unwrap();
        assert_eq!(
            result.rows[0],
            vec![
                Value::Text(decimal.into()),
                Value::Text("9223372036854775808".into()),
                Value::Null
            ]
        );
        assert!(result.truncated && !result.warnings.is_empty());
    }
    #[test]
    fn rejects_wrong_id_malformed_rows_and_nonfinite_numbers() {
        let valid = line(serde_json::json!({"columns":[], "rows":[], "truncated":false}));
        assert!(decode_query_result(&valid, "other").is_err());
        let bad_width = line(serde_json::json!({"columns":["x"], "rows":[[]], "truncated":false}));
        assert!(decode_query_result(&bad_width, "test").is_err());
        for (kind, value) in [
            ("float", "NaN"),
            ("decimal", "1,23"),
            ("bool", "maybe"),
            ("future", "x"),
        ] {
            let bad = line(
                serde_json::json!({"columns":["x"], "rows":[[{"t":kind,"v":value}]], "truncated":false}),
            );
            assert!(decode_query_result(&bad, "test").is_err());
        }
    }
}
