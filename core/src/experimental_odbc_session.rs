//! Windows worker connection coordinator used by the application Session.
use crate::{
    experimental_odbc_worker::{
        open_request, ActiveExecution, ExecutionOutcome, ExecutionState, ExecutionStop,
        WorkerTransport,
    },
    types::BindValue,
};
use std::{
    io,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionOperation {
    Begin,
    Commit,
    Rollback,
}
impl TransactionOperation {
    fn command(self) -> &'static str {
        match self {
            Self::Begin => "BEGIN",
            Self::Commit => "COMMIT",
            Self::Rollback => "ROLLBACK",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ControlOutcome {
    Applied,
    Rejected,
    Unknown,
}

struct PendingControl {
    operation: TransactionOperation,
    started: bool,
}

/// One worker connection. Calls to poll may time out without abandoning the operation.
/// Dropping an unresolved session can close its pipe and end the worker; callers must
/// retain it until a clean shutdown or an explicit decision to discard the connection.
#[must_use]
pub struct ExperimentalWorkerSession {
    transport: WorkerTransport,
    access: bool,
    in_transaction: bool,
    uncertain: bool,
    closed: bool,
    active: Option<ActiveExecution>,
    control: Option<PendingControl>,
}
fn state_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "worker session is busy or state is unknown",
    )
}
#[derive(Debug)]
pub(crate) struct AccessWriterUnavailable;
impl std::fmt::Display for AccessWriterUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Access writable connection unavailable")
    }
}
impl std::error::Error for AccessWriterUnavailable {}
fn check_open_response(response: &str, access: bool) -> io::Result<()> {
    match response {
        "OPEN\tOK" => Ok(()),
        "OPEN\tERROR\tACCESS_WRITER_UNAVAILABLE" if access => Err(io::Error::other(AccessWriterUnavailable)),
        _ => Err(io::Error::other("worker connection failed")),
    }
}
impl ExperimentalWorkerSession {
    pub fn connect(
        executable: &Path,
        connection: &str,
        access: bool,
        timeout: Duration,
    ) -> io::Result<Self> {
        Self::connect_transport(
            WorkerTransport::start(executable)?,
            connection,
            access,
            timeout,
        )
    }
    pub(crate) fn connect_transport(
        mut transport: WorkerTransport,
        connection: &str,
        access: bool,
        timeout: Duration,
    ) -> io::Result<Self> {
        let started = Instant::now();
        let result = (|| {
            let request = open_request(connection);
            let sender = transport.sender();
            let (done, complete) = mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("safesql-odbc-open".into())
                .spawn(move || {
                    let _ = done.send(sender.send(&request));
                })?;
            match complete.recv_timeout(timeout) {
                Ok(result) => result?,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "worker connection timed out",
                    ))
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("worker connection failed"))
                }
            }
            let elapsed = started.elapsed();
            if elapsed >= timeout {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "worker connection timed out",
                ));
            }
            let remaining = timeout - elapsed;
            check_open_response(&transport.receive(remaining)?, access)?;
            Ok(())
        })();
        if let Err(error) = result {
            // No SQL or transaction has been submitted on this unreturned connection.
            // Do not wait indefinitely if termination itself fails.
            if transport.force_terminate().is_ok() {
                let _ = transport.wait();
            }
            return Err(error);
        }
        Ok(Self {
            transport,
            access,
            in_transaction: false,
            uncertain: false,
            closed: false,
            active: None,
            control: None,
        })
    }
    pub fn in_transaction(&self) -> bool {
        self.in_transaction
    }
    pub fn state_uncertain(&self) -> bool {
        self.uncertain || self.transport.termination_requested()
    }
    /// Explicit emergency handle; it does not require the session lock.
    /// Termination never establishes the database or transaction outcome.
    pub fn terminator(&self) -> crate::experimental_odbc_worker::WorkerTerminator {
        self.transport.terminator()
    }
    pub(crate) fn mark_uncertain(&mut self) {
        self.uncertain = true;
    }
    pub fn is_busy(&self) -> bool {
        self.active.is_some() || self.control.is_some()
    }
    pub fn execution_state(&self) -> Option<ExecutionState> {
        self.active.as_ref().map(ActiveExecution::state)
    }
    pub fn buffered_chunks(&self) -> usize {
        self.active
            .as_ref()
            .map_or(0, ActiveExecution::buffered_chunks)
    }

    pub fn start_sql(
        &mut self,
        id: &str,
        sql: &str,
        args: &[BindValue],
        query: bool,
    ) -> io::Result<ExecutionStop> {
        self.start_sql_with_limit(id, sql, args, query, crate::types::DEFAULT_MAX_ROWS)
    }
    pub fn start_sql_with_limit(
        &mut self,
        id: &str,
        sql: &str,
        args: &[BindValue],
        query: bool,
        max_rows: usize,
    ) -> io::Result<ExecutionStop> {
        if self.closed || self.state_uncertain() || self.is_busy() {
            return Err(state_error());
        }
        // Validate before any write; once writing starts, an error may mean partial delivery.
        crate::experimental_odbc_worker::statement_request(id, sql, args, query, self.access)?;
        match ActiveExecution::start_limited(
            &self.transport,
            id,
            sql,
            args,
            query,
            self.access,
            max_rows,
        ) {
            Ok((active, stop)) => {
                self.active = Some(active);
                Ok(stop)
            }
            Err(error) => {
                self.uncertain = true;
                Err(error)
            }
        }
    }
    pub(crate) fn start_routine(&mut self, id: &str, sql: &str, args: &[BindValue], max_rows: usize) -> io::Result<ExecutionStop> {
        if self.closed || self.state_uncertain() || self.is_busy() || self.access {
            return Err(state_error());
        }
        crate::experimental_odbc_worker::statement_request(id, sql, args, true, false)?;
        match ActiveExecution::start_routine(&self.transport, id, sql, args, max_rows) {
            Ok((active, stop)) => { self.active = Some(active); Ok(stop) }
            Err(error) => { self.uncertain = true; Err(error) }
        }
    }
    pub fn start_metadata(&mut self, id: &str, kind: &str) -> io::Result<ExecutionStop> {
        if self.closed || self.state_uncertain() || self.is_busy() {
            return Err(state_error());
        }
        match ActiveExecution::start_metadata(&self.transport, id, kind) {
            Ok((active, stop)) => {
                self.active = Some(active);
                Ok(stop)
            }
            Err(error) => {
                self.uncertain = true;
                Err(error)
            }
        }
    }
    #[cfg(feature = "sqlite")]
    pub fn start_access_stage(&mut self, id: &str, table: &str) -> io::Result<ExecutionStop> {
        if self.closed
            || self.state_uncertain()
            || self.is_busy()
            || !self.access
            || table.is_empty()
            || table.contains(['[', ']', '\0'])
        {
            return Err(state_error());
        }
        match ActiveExecution::start_access_stage(&self.transport, id, table) {
            Ok((active, stop)) => {
                self.active = Some(active);
                Ok(stop)
            }
            Err(error) => {
                self.uncertain = true;
                Err(error)
            }
        }
    }
    #[cfg(feature = "sqlite")]
    pub fn start_oracle_stage(&mut self, id: &str, table: &str) -> io::Result<ExecutionStop> {
        if self.closed || self.state_uncertain() || self.is_busy() || self.access {
            return Err(state_error());
        }
        match ActiveExecution::start_oracle_stage(&self.transport, id, table) {
            Ok((active, stop)) => {
                self.active = Some(active);
                Ok(stop)
            }
            Err(error) => {
                self.uncertain = true;
                Err(error)
            }
        }
    }
    pub fn poll_sql(&mut self, timeout: Duration) -> io::Result<Option<ExecutionOutcome>> {
        if self.closed {
            return Err(state_error());
        }
        if self.transport.termination_requested() {
            self.uncertain = true;
            return Err(state_error());
        }
        let active = self.active.as_mut().ok_or_else(state_error)?;
        match active.poll(&self.transport, timeout) {
            Ok(None) => Ok(None),
            Ok(Some(outcome)) => {
                if matches!(
                    outcome,
                    ExecutionOutcome::Unknown { .. } | ExecutionOutcome::Rejected
                ) {
                    self.uncertain = true;
                }
                self.active = None;
                Ok(Some(outcome))
            }
            Err(error) => {
                self.active = None;
                self.uncertain = true;
                Err(error)
            }
        }
    }
    pub fn start_transaction(&mut self, operation: TransactionOperation) -> io::Result<()> {
        if self.closed || self.is_busy() || self.transport.termination_requested() {
            return Err(state_error());
        }
        match operation {
            TransactionOperation::Begin if self.in_transaction || self.uncertain => {
                return Err(state_error())
            }
            TransactionOperation::Commit if !self.in_transaction || self.uncertain => {
                return Err(state_error())
            }
            TransactionOperation::Rollback if !self.in_transaction => return Err(state_error()),
            _ => {}
        }
        if let Err(error) = self.transport.sender().send(operation.command()) {
            self.uncertain = true;
            return Err(error);
        }
        self.control = Some(PendingControl {
            operation,
            started: false,
        });
        Ok(())
    }
    pub fn poll_transaction(&mut self, timeout: Duration) -> io::Result<Option<ControlOutcome>> {
        if self.closed {
            return Err(state_error());
        }
        if self.transport.termination_requested() {
            self.uncertain = true;
            return Err(state_error());
        }
        let pending = self.control.as_mut().ok_or_else(state_error)?;
        let line = match self.transport.receive(timeout) {
            Ok(line) => line,
            Err(error) if error.kind() == io::ErrorKind::TimedOut => return Ok(None),
            Err(error) => {
                self.control = None;
                self.uncertain = true;
                return Err(error);
            }
        };
        let command = pending.operation.command();
        let Some(status) = line.strip_prefix(&format!("{command}\t")) else {
            self.control = None;
            self.uncertain = true;
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected worker response",
            ));
        };
        if status == "STARTED" && !pending.started {
            pending.started = true;
            return Ok(None);
        }
        let operation = pending.operation;
        let outcome = match status {
            "OK" if pending.started => {
                self.in_transaction = operation == TransactionOperation::Begin;
                self.uncertain = false;
                ControlOutcome::Applied
            }
            "BUSY" | "INVALID_STATE" | "RECONNECT_REQUIRED" if !pending.started => {
                self.uncertain = true;
                ControlOutcome::Rejected
            }
            "ERROR_UNKNOWN" if pending.started => {
                self.uncertain = true;
                ControlOutcome::Unknown
            }
            _ => {
                self.control = None;
                self.uncertain = true;
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid worker response",
                ));
            }
        };
        self.control = None;
        Ok(Some(outcome))
    }
    /// Only clean, idle sessions can be closed here. No implicit rollback or force-kill.
    pub fn shutdown(&mut self, timeout: Duration) -> io::Result<()> {
        if self.closed || self.is_busy() || self.in_transaction || self.state_uncertain() {
            return Err(state_error());
        }
        let started = Instant::now();
        if let Err(error) = self.transport.sender().send("QUIT") {
            self.uncertain = true;
            return Err(error);
        }
        match self.transport.receive(timeout) {
            Ok(line) if line == "CLOSE\tOK" => {
                self.closed = true;
                loop {
                    if let Some(status) = self.transport.try_wait()? {
                        return if status.success() {
                            Ok(())
                        } else {
                            Err(io::Error::other("worker exited abnormally"))
                        };
                    }
                    if started.elapsed() >= timeout {
                        self.uncertain = true;
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "worker shutdown timed out",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            Ok(_) => {
                self.uncertain = true;
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unexpected worker response",
                ))
            }
            Err(error) => {
                self.uncertain = true;
                Err(error)
            }
        }
    }

    /// Explicitly closes a dirty or uncertain session. DB outcome remains unknown.
    /// The caller must obtain the user's decision before invoking this for real work.
    pub fn discard_and_close(&mut self, timeout: Duration) -> io::Result<ControlOutcome> {
        if self.transport.termination_requested() {
            let started = Instant::now();
            self.uncertain = true;
            loop {
                if self.transport.try_wait()?.is_some() {
                    self.closed = true;
                    return Ok(ControlOutcome::Unknown);
                }
                if started.elapsed() >= timeout {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "worker termination timed out",
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if self.closed || self.is_busy() {
            return Err(state_error());
        }
        let started = Instant::now();
        self.uncertain = true;
        self.transport.sender().send("DISCARD")?;
        match self.transport.receive(timeout) {
            Ok(line) if line == "DISCARD\tCLOSED_OUTCOME_UNKNOWN" => {
                self.closed = true;
                self.transport.sender().send("QUIT")?;
                let remaining = timeout.checked_sub(started.elapsed()).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::TimedOut, "worker shutdown timed out")
                })?;
                if self.transport.receive(remaining)? != "CLOSE\tOK" {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "unexpected worker response",
                    ));
                }
                loop {
                    if let Some(status) = self.transport.try_wait()? {
                        return if status.success() {
                            Ok(ControlOutcome::Unknown)
                        } else {
                            Err(io::Error::other("worker exited abnormally"))
                        };
                    }
                    if started.elapsed() >= timeout {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "worker shutdown timed out",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            Ok(_) => {
                self.uncertain = true;
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unexpected worker response",
                ))
            }
            Err(error) => {
                self.uncertain = true;
                Err(error)
            }
        }
    }

    /// Explicit emergency action for a worker that cannot finish. The caller must
    /// obtain the user's decision and treat every pending SQL/transaction as unknown.
    /// A terminated connection is never reused or automatically reconnected.
    pub fn force_terminate(&mut self) -> io::Result<ControlOutcome> {
        if self.closed {
            return Err(state_error());
        }
        // Even a failed termination cannot establish what the database committed.
        self.uncertain = true;
        self.transport.force_terminate()?;
        self.closed = true;
        if let Some(active) = self.active.take() {
            active.abandon();
        }
        self.control = None;
        Ok(ControlOutcome::Unknown)
    }
}

#[cfg(test)]
mod open_response_tests {
    use super::{check_open_response, AccessWriterUnavailable};

    #[test]
    fn access_writer_error_is_exact_and_never_reflects_worker_text() {
        assert!(check_open_response("OPEN\tOK", true).is_ok());
        let exact = check_open_response("OPEN\tERROR\tACCESS_WRITER_UNAVAILABLE", true).unwrap_err();
        assert!(exact.get_ref().is_some_and(|cause| cause.is::<AccessWriterUnavailable>()));
        for (response, access) in [
            ("OPEN\tERROR\tACCESS_WRITER_UNAVAILABLE", false),
            ("OPEN\tERROR\tACCESS_WRITER_UNAVAILABLE\tsecret-path", true),
            ("OPEN\tERROR\tsecret-path", true),
        ] {
            let error = check_open_response(response, access).unwrap_err();
            assert!(!error.get_ref().is_some_and(|cause| cause.is::<AccessWriterUnavailable>()));
            assert!(!error.to_string().contains("secret-path"));
        }
    }
}
