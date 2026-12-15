//! Test-only prototype. This does not implement cancellation or the product worker protocol.
#![forbid(unsafe_code)]

#[cfg(all(windows, feature = "odbc"))]
fn main() {
    use safesql_core::{ConnConfig, DbKind, Param, Session};
    use serde_json::{json, Value};
    use std::io::{self, BufRead, Write};

    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut output = io::stdout().lock();
    let mut session: Option<Session> = None;
    loop {
        let mut line = String::new();
        match input.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) if line.len() > 1_048_576 => break,
            Ok(_) => {}
        }
        let request: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => break,
        };
        let action = request.get("action").and_then(Value::as_str).unwrap_or("");
        let response = match action {
            "open" if session.is_none() => {
                let text = |key: &str| request.get(key).and_then(Value::as_str).map(str::to_owned);
                match (text("connection"), text("user"), text("password")) {
                    (Some(connection), Some(user), Some(password)) => {
                        let config = ConnConfig {
                            id: "oracle-wide-probe".into(),
                            name: "oracle-wide-probe".into(),
                            kind: DbKind::Odbc,
                            host: String::new(),
                            port: None,
                            database: String::new(),
                            user,
                            odbc_conn_str: connection,
                            read_only: false,
                            ssl_mode: None,
                            ssl_root_cert: None, default_schema: None,
                            password: Some(password),
                        };
                        match runtime.block_on(Session::open(config)) {
                            Ok(opened) => {
                                session = Some(opened);
                                json!({"ok":true})
                            }
                            Err(_) => json!({"ok":false}),
                        }
                    }
                    _ => json!({"ok":false}),
                }
            }
            "begin" | "rollback" if session.is_some() => {
                let current = session.as_mut().unwrap();
                let result = if action == "begin" {
                    runtime.block_on(current.begin())
                } else {
                    runtime.block_on(current.rollback())
                };
                json!({"ok":result.is_ok()})
            }
            "sql" if session.is_some() => {
                let sql = request.get("sql").and_then(Value::as_str).unwrap_or("");
                let params: Vec<Param> = match serde_json::from_value(
                    request.get("params").cloned().unwrap_or(json!([])),
                ) {
                    Ok(p) => p,
                    Err(_) => break,
                };
                let current = session.as_mut().unwrap();
                if current.split_script(sql).len() != 1 {
                    json!({"ok":false})
                } else {
                    let mut results = runtime.block_on(current.run_script(sql, &params));
                    if results.len() != 1 {
                        json!({"ok":false})
                    } else {
                        match results.remove(0) {
                            Ok(result) => json!({"ok":true,"result":result}),
                            Err(_) => json!({"ok":false}),
                        }
                    }
                }
            }
            "close" => {
                session.take();
                let _ = writeln!(output, "{{\"ok\":true}}");
                let _ = output.flush();
                break;
            }
            _ => json!({"ok":false}),
        };
        if writeln!(output, "{response}").is_err() || output.flush().is_err() {
            break;
        }
        if response.get("ok").and_then(Value::as_bool) != Some(true) {
            break;
        }
    }
}

#[cfg(not(all(windows, feature = "odbc")))]
fn main() {
    eprintln!("This test prototype requires Windows and the ODBC feature.");
}
