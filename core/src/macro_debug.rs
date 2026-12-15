//! Bounded debugger protocol. Inspection accepts variable names only and never
//! executes commands or evaluates arbitrary expressions.
use crate::types::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DebugValue {
    Scalar {
        value: String,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<Value>>,
        total_rows: usize,
        total_columns: usize,
        truncated: bool,
    },
}

pub(crate) fn table_view(result: &crate::QueryResult) -> DebugValue {
    let total_rows = result.rows.len();
    let total_columns = result.columns.len();
    let mut clipped = false;
    let columns: Vec<_> = result
        .columns
        .iter()
        .take(100)
        .map(|name| {
            if name.chars().count() > 1000 {
                clipped = true;
                format!("{}…", name.chars().take(1000).collect::<String>())
            } else {
                name.clone()
            }
        })
        .collect();
    let mut bytes = columns.iter().map(|name| name.len() + 32).sum::<usize>();
    let mut rows = Vec::new();
    for row in result.rows.iter().take(200) {
        let mut values = Vec::new();
        for value in row.iter().take(columns.len()) {
            let value = match value {
                Value::Text(text) if text.chars().count() > 1000 => {
                    clipped = true;
                    Value::Text(format!("{}…", text.chars().take(1000).collect::<String>()))
                }
                other => other.clone(),
            };
            bytes = bytes.saturating_add(value.display().len() + 32);
            if bytes > 1024 * 1024 {
                return DebugValue::Table {
                    columns,
                    rows,
                    total_rows,
                    total_columns,
                    truncated: true,
                };
            }
            values.push(value);
        }
        rows.push(values);
    }
    DebugValue::Table {
        truncated: clipped || rows.len() != total_rows || columns.len() != total_columns,
        columns,
        rows,
        total_rows,
        total_columns,
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DebugStatus {
    Starting,
    Running,
    Paused { line: usize, pause_id: u64 },
    Finished,
}

enum Request {
    Inspect(String, oneshot::Sender<Result<DebugValue, &'static str>>),
    Resume(bool),
}

#[derive(Clone)]
pub struct DebugHandle {
    status: Arc<Mutex<DebugStatus>>,
    sender: mpsc::Sender<Request>,
}
pub struct DebugEndpoint {
    status: Arc<Mutex<DebugStatus>>,
    receiver: mpsc::Receiver<Request>,
    breakpoints: Vec<usize>,
    pause_id: u64,
}

pub fn channel(breakpoints: Vec<usize>) -> Result<(DebugHandle, DebugEndpoint), &'static str> {
    if breakpoints.len() > 1000 || breakpoints.contains(&0) {
        return Err("invalid breakpoints");
    }
    let status = Arc::new(Mutex::new(DebugStatus::Starting));
    let (sender, receiver) = mpsc::channel(16);
    Ok((
        DebugHandle {
            status: status.clone(),
            sender,
        },
        DebugEndpoint {
            status,
            receiver,
            breakpoints,
            pause_id: 0,
        },
    ))
}
impl DebugHandle {
    pub fn status(&self) -> Result<DebugStatus, &'static str> {
        self.status
            .lock()
            .map(|v| v.clone())
            .map_err(|_| "debug unavailable")
    }
    pub async fn inspect(&self, name: String) -> Result<DebugValue, &'static str> {
        if name.is_empty() || name.len() > 512 || name.chars().any(char::is_control) {
            return Err("invalid variable name");
        }
        if !matches!(self.status()?, DebugStatus::Paused { .. }) {
            return Err("debug is not paused");
        }
        let (send, receive) = oneshot::channel();
        self.sender
            .try_send(Request::Inspect(name, send))
            .map_err(|_| "debug unavailable")?;
        tokio::time::timeout(std::time::Duration::from_secs(5), receive)
            .await
            .map_err(|_| "debug timed out")?
            .map_err(|_| "debug unavailable")?
    }
    pub fn resume(&self, step: bool) -> Result<(), &'static str> {
        let mut status = self.status.lock().map_err(|_| "debug unavailable")?;
        if !matches!(*status, DebugStatus::Paused { .. }) {
            return Err("debug is not paused");
        }
        self.sender
            .try_send(Request::Resume(step))
            .map_err(|_| "debug unavailable")?;
        *status = DebugStatus::Running;
        Ok(())
    }
}
impl DebugEndpoint {
    pub(crate) fn start_legacy(&mut self) {
        if let Ok(mut status) = self.status.lock() {
            *status = DebugStatus::Running;
        }
    }
    pub(crate) fn has_breakpoint(&self, line: usize) -> bool {
        self.breakpoints.contains(&line)
    }
    pub(crate) fn start(&mut self, runtime: &mut crate::macro_v2_runtime::Runtime) {
        runtime.enable_debug(self.breakpoints.iter().copied());
        if let Ok(mut status) = self.status.lock() {
            *status = DebugStatus::Running;
        }
    }
    pub(crate) fn finish(&mut self) {
        if let Ok(mut status) = self.status.lock() {
            *status = DebugStatus::Finished;
        }
    }
    pub(crate) async fn pause(
        &mut self,
        line: usize,
        runtime: &mut crate::macro_v2_runtime::Runtime,
        stop: Option<&AtomicBool>,
    ) -> Result<std::time::Duration, &'static str> {
        let (duration, step) = self
            .pause_with(line, |name| runtime.debug_inspect(name), stop)
            .await?;
        runtime.debug_resume(step).map_err(|_| "INVALID_MACRO")?;
        Ok(duration)
    }
    pub(crate) async fn pause_with<F>(
        &mut self,
        line: usize,
        inspect: F,
        stop: Option<&AtomicBool>,
    ) -> Result<(std::time::Duration, bool), &'static str>
    where
        F: Fn(&str) -> Result<DebugValue, &'static str> + Send,
    {
        self.pause_id = self.pause_id.checked_add(1).ok_or("debug unavailable")?;
        if let Ok(mut status) = self.status.lock() {
            *status = DebugStatus::Paused {
                line,
                pause_id: self.pause_id,
            };
        } else {
            return Err("debug unavailable");
        }
        let started = std::time::Instant::now();
        loop {
            if stop.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                return Err("CANCELLED");
            }
            if started.elapsed() > std::time::Duration::from_secs(600) {
                return Err("DEBUG_TIMEOUT");
            }
            match tokio::time::timeout(std::time::Duration::from_millis(100), self.receiver.recv())
                .await
            {
                Ok(Some(Request::Inspect(name, reply))) => {
                    let _ = reply.send(inspect(&name));
                }
                Ok(Some(Request::Resume(step))) => {
                    if let Ok(mut status) = self.status.lock() {
                        *status = DebugStatus::Running;
                    } else {
                        return Err("debug unavailable");
                    }
                    return Ok((started.elapsed(), step));
                }
                Ok(None) => return Err("CANCELLED"),
                Err(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_preview_reports_clipped_cells_and_bounds_rows() {
        let result = crate::QueryResult {
            columns: vec!["value".into()],
            rows: (0..201)
                .map(|i| {
                    vec![Value::Text(if i == 0 {
                        "a".repeat(1001)
                    } else {
                        "ok".into()
                    })]
                })
                .collect(),
            ..Default::default()
        };
        match table_view(&result) {
            DebugValue::Table {
                rows,
                total_rows,
                truncated,
                ..
            } => {
                assert_eq!(rows.len(), 200);
                assert_eq!(total_rows, 201);
                assert!(truncated);
                assert!(matches!(&rows[0][0],Value::Text(s) if s.ends_with('…')));
            }
            _ => panic!("expected table"),
        }
    }
}
