//! Disposable local lab only. Set VEQSQL_PROC_ENGINE, VEQSQL_PROC_PORT and VEQSQL_PROC_PASSWORD.
#![cfg(all(feature = "sqlite", feature = "postgres", feature = "mysql", feature = "mssql"))]
use safesql_core::{ConnConfig, Param, ParamType, Session, Value};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn engine() -> String { std::env::var("VEQSQL_PROC_ENGINE").expect("dedicated engine required") }
async fn session() -> Session {
    let e = engine();
    let port: u16 = std::env::var("VEQSQL_PROC_PORT").unwrap().parse().unwrap();
    assert!((27430..=27434).contains(&port), "only dedicated loopback lab ports are permitted");
    let (kind, user, ssl) = match e.as_str() {
        "postgres" => ("postgres", "veqsql_lab", "disable"),
        "mysql" | "mariadb" => ("mysql", "veqsql_lab", "require"),
        "sqlserver" => ("mssql", "sa", "require"),
        "oracle" | "oracle_odbc" => ("odbc", "VEQSQL_LAB", "prefer"),
        _ => panic!("unsupported lab engine"),
    };
    let mut c: ConnConfig = serde_json::from_value(serde_json::json!({"id":"proc-lab","name":"proc-lab","kind":kind,"host":"127.0.0.1","port":port,"database":"veqsql_lab","user":user,"ssl_mode":ssl})).unwrap();
    c.password=Some(std::env::var("VEQSQL_PROC_PASSWORD").expect("lab password required"));
    if e=="oracle" {
        c.odbc_conn_str=format!("Driver={{VeqSQL Oracle Direct}};DBQ={{//127.0.0.1:{port}/FREEPDB1}};SAFESQL_MODE={{oracle-direct}};");
        return Session::open_direct(c, std::path::Path::new(&std::env::var("VEQSQL_PROC_DIRECT_ROOT").unwrap())).await.expect("dedicated Oracle connection");
    }
    #[cfg(windows)]
    if e=="oracle_odbc" {
        c.odbc_conn_str=format!("Driver={{Oracle in instantclient_23_26}};DBQ={{//127.0.0.1:{port}/FREEPDB1}};");
        return Session::open_experimental_odbc(c, std::path::Path::new(&std::env::var("VEQSQL_PROC_ODBC_WORKER").unwrap())).await.expect("dedicated Oracle ODBC connection");
    }
    Session::open(c).await.expect("lab connection")
}
fn call(name: &str, with_argument: bool) -> String {
    let suffix = if with_argument { ":value" } else { "" };
    match (engine().as_str(), name) {
        ("postgres", "result") => "CALL vqs_proc_result(CAST(:value AS integer), NULL)".into(),
        ("postgres", "update") => "CALL vqs_proc_update(CAST(:value AS integer))".into(),
        ("oracle"|"oracle_odbc", "result") => "CALL vqs_proc_result(:value, NULL)".into(),
        ("sqlserver", _) => format!("EXEC vqs_proc_{name} {suffix}"),
        _ => format!("CALL vqs_proc_{name}({suffix})"),
    }
}
fn params() -> Vec<Param> { vec![Param{name:"value".into(),ty:ParamType::Int,value:Some("7".into())}] }
async fn run(s: &mut Session, sql: &str, p: &[Param]) -> safesql_core::Result<safesql_core::QueryResult> {
    let mut results=s.run_script(sql,p).await;
    assert_eq!(results.len(),1,"unexpected statement count"); results.remove(0)
}
#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn procedure_argument_and_result() {
    let mut s=session().await;
    let r=run(&mut s,&call("result",true),&params()).await.expect("procedure call");
    assert_eq!(r.rows.len(),1,"procedure result row missing: {:?}",r);
    let expected=if matches!(engine().as_str(),"postgres"|"oracle"|"oracle_odbc") {"8"} else {"7"};
    assert_eq!(r.rows[0][0].display(),expected);
    if matches!(engine().as_str(),"mysql"|"mariadb"|"sqlserver") {
        assert_eq!(r.additional_results.len(),1,"missing second result set: {:?}",r);
        assert_eq!(r.additional_results[0].rows,vec![vec![Value::Int(8)]]);
    }
}
#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn procedure_empty_first_result_is_preserved() {
    if !matches!(engine().as_str(), "mysql"|"mariadb"|"sqlserver") { return; }
    let mut s=session().await;
    let r=run(&mut s,&call("empty",true),&params()).await.expect("procedure with empty result");
    assert_eq!(r.columns,vec!["empty_value"]);
    assert!(r.rows.is_empty());
    assert_eq!(r.additional_results.len(),1);
    assert_eq!(r.additional_results[0].columns,vec!["value_two"]);
    assert_eq!(r.additional_results[0].rows,vec![vec![Value::Int(8)]]);
}
#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn procedure_result_row_limit_is_shared_across_sets() {
    if !matches!(engine().as_str(), "mysql"|"mariadb"|"sqlserver") { return; }
    let mut s=session().await;
    s.max_rows=1;
    let r=run(&mut s,&call("result",true),&params()).await.expect("limited procedure");
    assert!(r.truncated,"the incomplete result must be marked");
    assert_eq!(r.rows.len()+r.additional_results.iter().map(|r|r.rows.len()).sum::<usize>(),1);
}
#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn procedure_update_rolls_back() {
    let mut s=session().await;
    let before=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    s.begin().await.unwrap();
    run(&mut s,&call("update",true),&params()).await.expect("procedure update");
    let during=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    assert_ne!(before,during,"procedure did not update the dedicated row");
    s.rollback().await.unwrap();
    let after=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    assert_eq!(before,after,"rollback did not restore the row");
}
#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn approved_procedure_update_remains_pending() {
    let mut s=session().await;
    let before=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    let mut review=|_:safesql_core::write_review::Preview| -> std::pin::Pin<Box<dyn std::future::Future<Output=bool>+Send>> {Box::pin(async {true})};
    let mut results=s.run_script_with_write_policy(&call("update",true),&params(),None,Default::default(),false,&mut review).await;
    assert_eq!(results.len(),1); results.remove(0).expect("approved procedure update");
    assert!(s.in_transaction(),"update must remain pending");
    let changed=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    assert_ne!(before,changed);
    s.rollback().await.unwrap();
    let after=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    assert_eq!(before,after);
}
#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn rejected_procedure_does_not_start_transaction_or_update() {
    let mut s=session().await;
    let before=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    let mut review=|_:safesql_core::write_review::Preview| -> std::pin::Pin<Box<dyn std::future::Future<Output=bool>+Send>> {Box::pin(async {false})};
    let mut results=s.run_script_with_write_policy(&call("update",true),&params(),None,Default::default(),false,&mut review).await;
    assert_eq!(results.len(),1); assert!(results.remove(0).is_err()); assert!(!s.in_transaction());
    let after=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    assert_eq!(before,after);
}
#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn procedure_error_is_reported() {
    let mut s=session().await;
    let e=run(&mut s,&call("error",false),&[]).await.expect_err("intentional procedure error was hidden");
    if matches!(engine().as_str(),"oracle"|"oracle_odbc") { assert!(e.to_string().contains("ORA-20001"),"missing Oracle diagnostic: {e}"); }
    else { assert!(e.to_string().to_lowercase().contains("intentional"),"different error: {e}"); }
}
#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn procedure_stop_during_execution() {
    let mut s=session().await;
    let flag=s.cancellation_flag();
    let postgres_cancel = s.postgres_cancellation();
    let mysql_cancel = s.mysql_cancellation();
    assert!(flag.is_some() || postgres_cancel.is_some() || mysql_cancel.is_some(), "driver has no cancellation mechanism");
    let cancel_task = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if let Some(flag) = flag { flag.store(true,Ordering::Release); }
        // PostgreSQL needs a separate wire-level CancelRequest, as used by the app.
        if let Some(cancel) = postgres_cancel { assert!(cancel.request().await, "PostgreSQL cancel request failed"); }
        if let Some(cancel) = mysql_cancel { assert!(cancel.request().await, "MySQL cancel request failed"); }
    });
    let start=Instant::now();
    let result=tokio::time::timeout(Duration::from_secs(12),run(&mut s,&call("slow",false),&[])).await;
    assert!(result.is_ok(),"procedure did not stop within 12 seconds");
    let error=result.unwrap().expect_err("stopped procedure was reported as successful");
    cancel_task.await.expect("cancellation task failed");
    assert!(start.elapsed()<Duration::from_secs(12));
    if engine()=="postgres" {
        assert!(s.transaction_state_uncertain(), "cancelled PostgreSQL connection must remain uncertain");
        assert!(run(&mut s,"SELECT 1",&[]).await.is_err(), "cancelled PostgreSQL connection was reused");
    }
    if engine()=="sqlserver" {
        assert!(matches!(error,safesql_core::Error::CancellationOutcomeUnknown),"attention was not sent: {error}");
        assert!(s.transaction_state_uncertain(),"cancelled connection must remain uncertain");
        assert!(run(&mut s,"SELECT 1",&[]).await.is_err(),"cancelled connection was reused");
        assert!(s.commit().await.is_err(),"commit after cancellation must be rejected");
        assert!(s.rollback().await.is_err(),"rollback on the uncertain connection must be rejected");
        let mut verifier=session().await;
        let check="SELECT COUNT(*) FROM sys.dm_exec_requests r CROSS APPLY sys.dm_exec_sql_text(r.sql_handle) t WHERE r.session_id <> @@SPID AND t.text LIKE '%vqs_proc_slow%'";
        let deadline=Instant::now()+Duration::from_secs(5);
        loop {
            let n=run(&mut verifier,check,&[]).await.expect("verify server request").rows[0][0].clone();
            if n==Value::Int(0) { break; }
            assert!(Instant::now()<deadline,"procedure is still executing on SQL Server: {n:?}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn mysql_procedure_cancellation_uses_separate_connection() {
    if !matches!(engine().as_str(), "mysql"|"mariadb") { return; }
    let mut s=session().await;
    let cancel=s.mysql_cancellation().expect("MySQL cancellation handle");
    let request=tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        cancel.request().await
    });
    let started=Instant::now();
    let outcome=tokio::time::timeout(Duration::from_secs(12),run(&mut s,&call("slow",false),&[])).await;
    assert!(request.await.unwrap(),"server rejected the KILL QUERY request");
    assert!(outcome.expect("procedure did not stop").is_err(),"cancelled query reported success");
    assert!(started.elapsed()<Duration::from_secs(12));
    assert!(s.transaction_state_uncertain());
    assert!(run(&mut s,"SELECT 1",&[]).await.is_err(),"cancelled connection was reused");
    assert!(s.commit().await.is_err());
    assert!(s.rollback().await.is_err());
    let mut verifier=session().await;
    let sql="SELECT COUNT(*) FROM information_schema.processlist WHERE id <> CONNECTION_ID() AND info LIKE '%vqs_proc_slow%'";
    let deadline=Instant::now()+Duration::from_secs(5);
    loop {
        let n=run(&mut verifier,sql,&[]).await.expect("verify server request").rows[0][0].clone();
        if n==Value::Int(0) { break; }
        assert!(Instant::now()<deadline,"procedure is still executing on the server: {n:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn mysql_cancel_handle_cannot_target_a_closed_session() {
    if !matches!(engine().as_str(), "mysql"|"mariadb") { return; }
    let s=session().await;
    let handle=s.mysql_cancellation().expect("MySQL cancellation handle");
    drop(s);
    assert!(!handle.request().await,"stale handle must not issue KILL");
    let mut verifier=session().await;
    assert_eq!(run(&mut verifier,"SELECT 42",&[]).await.unwrap().rows[0][0],Value::Int(42));
}

#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn oracle_multiple_out_and_inout_parameters() {
    if !matches!(engine().as_str(),"oracle"|"oracle_odbc") { return; }
    let mut s=session().await;
    let mut bound=params();
    bound.push(Param{name:"outnum".into(),ty:ParamType::Null,value:None});
    let r=run(&mut s,"CALL vqs_proc_out_types(:value, :outnum, NULL, NULL)",&bound).await.unwrap();
    assert_eq!(r.columns,vec!["AMOUNT","LABEL","MISSING"]);
    assert_eq!(r.rows,vec![vec![Value::Text("7.5".into()),Value::Text("sample".into()),Value::Null]]);
    let r=run(&mut s,"CALL vqs_proc_inout(:value)",&params()).await.unwrap();
    assert_eq!(r.columns,vec!["P"]);
    assert_eq!(r.rows[0][0].display(),"8");
    let r=run(&mut s,"CALL \"Veq.Mixed\"(:value, NULL)",&params()).await.unwrap();
    assert_eq!(r.rows[0][0].display(),"9");
    let r=run(&mut s,"CALL vqs_proc_cursor(:value, NULL)",&params()).await.unwrap();
    assert_eq!(r.columns,vec!["VALUE_ONE","LABEL"]);
    assert_eq!(r.rows.len(),2);
    assert_eq!(r.rows[0][0].display(),"7");
    assert_eq!(r.rows[1][0].display(),"8");
    let r=run(&mut s,"CALL vqs_proc_nullcursor(NULL)",&[]).await.unwrap();
    assert_eq!(r.rows,vec![vec![Value::Null]]);
    let result=run(&mut s,"CALL vqs_overload_in.p(7)",&[]).await.unwrap();
    assert!(result.affected_unknown);
}

#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn oracle_cursor_is_readable_inside_transaction() {
    if !matches!(engine().as_str(),"oracle"|"oracle_odbc") { return; }
    let mut s=session().await;s.begin().await.unwrap();
    let r=run(&mut s,"CALL vqs_proc_cursor(:value, NULL)",&params()).await.unwrap();
    assert_eq!(r.rows.len(),2);
    assert_eq!(r.rows[0][0].display(),"7");
    assert_eq!(r.rows[1][0].display(),"8");
    assert!(s.in_transaction());s.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn oracle_unsupported_or_ambiguous_out_never_runs_procedure() {
    if !matches!(engine().as_str(),"oracle"|"oracle_odbc") { return; }
    for sql in ["CALL vqs_proc_clob(NULL)", "CALL vqs_overload.p(7, NULL)", "CALL vqs_default_overload.p(7, NULL)", "CALL vqs_proc_mixcursor(NULL, NULL)"] {
        let mut s=session().await;
        let mut verifier=session().await;
        let before=run(&mut verifier,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
        assert!(run(&mut s,sql,&[]).await.is_err(),"unsupported or ambiguous OUT must be rejected");
        let after=run(&mut verifier,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
        assert_eq!(before,after,"procedure ran before OUT was verified");
    }
}

#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn postgres_explicit_32bit_parameter_selects_integer_procedure() {
    if engine()!="postgres" { return; }
    let mut s=session().await;
    let p=[Param{name:"value".into(),ty:ParamType::Int32,value:Some("7".into())}];
    let result=run(&mut s,"CALL vqs_proc_result(:value, NULL)",&p).await.unwrap();
    assert_eq!(result.rows,vec![vec![Value::Int(8)]]);
    let ty=run(&mut s,"SELECT pg_typeof(:value)::text",&p).await.unwrap();
    assert_eq!(ty.rows,vec![vec![Value::Text("integer".into())]]);
    let ty=run(&mut s,"SELECT pg_typeof(:value)::text",&params()).await.unwrap();
    assert_eq!(ty.rows,vec![vec![Value::Text("bigint".into())]]);
}

#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn integer32_binding_on_each_lab_database() {
    let mut s=session().await;
    let p=[Param{name:"value".into(),ty:ParamType::Int32,value:Some("7".into())}];
    let sql=if matches!(engine().as_str(),"oracle"|"oracle_odbc") {"SELECT :value AS value FROM DUAL"} else {"SELECT :value AS value"};
    let r=run(&mut s,sql,&p).await.unwrap();
    assert_eq!(r.rows[0][0].display(),"7");
}

#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn oracle_internal_commit_is_not_reported_as_rollbackable() {
    if !matches!(engine().as_str(),"oracle"|"oracle_odbc") { return; }
    let mut s=session().await;
    let mut verifier=session().await;
    let before=run(&mut verifier,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    s.begin().await.unwrap();
    let outcome=run(&mut s,"CALL vqs_proc_commit()",&[]).await;
    let uncertain=s.transaction_state_uncertain();
    let rollback=s.rollback().await;
    let observed=run(&mut verifier,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    // Restore the dedicated fixture before assertions even if the test fails.
    if observed!=before {
        let original=before.display();
        verifier.begin().await.unwrap();
        let p=[Param{name:"amount".into(),ty:ParamType::Int,value:Some(original)}];
        run(&mut verifier,"UPDATE vqs_change SET amount_cents=:amount WHERE order_id=101",&p).await.unwrap();
        verifier.commit().await.unwrap();
    }
    assert!(outcome.is_err(),"internal COMMIT must not be reported as a pending update");
    assert!(uncertain,"internal COMMIT must make the session uncertain");
    assert!(rollback.is_err(),"a later no-op rollback must not be reported as undo");
    assert_ne!(observed,before,"fixture did not actually commit");
}

#[tokio::test]
#[ignore = "dedicated disposable procedure lab required"]
async fn approved_internal_commit_is_not_reported_as_pending() {
    if !matches!(engine().as_str(),"mysql"|"mariadb"|"sqlserver") { return; }
    let mut s=session().await;
    let mut verifier=session().await;
    let before=run(&mut verifier,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    let mut review=|_:safesql_core::write_review::Preview| -> std::pin::Pin<Box<dyn std::future::Future<Output=bool>+Send>> {Box::pin(async {true})};
    let mut result=s.run_script_with_write_policy(&call("commit",false),&[],None,Default::default(),false,&mut review).await;
    let failed=result.remove(0).is_err();
    let uncertain=s.transaction_state_uncertain();
    let observed=run(&mut verifier,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    if observed!=before {
        let Value::Int(original)=&before else { panic!("invalid fixture") };
        verifier.begin().await.unwrap();
        let p=[Param{name:"amount".into(),ty:ParamType::Int,value:Some(original.to_string())}];
        run(&mut verifier,"UPDATE vqs_change SET amount_cents=:amount WHERE order_id=101",&p).await.unwrap();
        verifier.commit().await.unwrap();
    }
    assert_ne!(observed,before,"fixture did not actually commit");
    assert!(failed && uncertain,"internal commit must not be treated as an undoable transaction");
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "dedicated disposable Oracle ODBC lab and driver required"]
async fn oracle_odbc_bound_procedure_update_and_rollback() {
    if engine()!="oracle_odbc" { return; }
    let mut s=session().await;
    let before=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].display();
    s.begin().await.unwrap();
    let p=[Param{name:"value".into(),ty:ParamType::Int32,value:Some("7".into())}];
    run(&mut s,"CALL vqs_proc_update(:value)",&p).await.expect("ODBC procedure update");
    let during=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].display();
    assert_eq!(during.parse::<i64>().unwrap(),before.parse::<i64>().unwrap()+7);
    s.rollback().await.unwrap();
    let after=run(&mut s,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].display();
    assert_eq!(before,after);
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "dedicated disposable Oracle managed-worker lab required"]
async fn oracle_managed_worker_out_parameter_is_returned() {
    if engine()!="oracle_odbc" { return; }
    let mut s=session().await;
    let p=[Param{name:"value".into(),ty:ParamType::Int32,value:Some("7".into())}];
    let r=run(&mut s,"CALL vqs_proc_result(:value, NULL)",&p).await.expect("managed Oracle OUT result");
    assert_eq!(r.rows[0][0].display(),"8");
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "dedicated Oracle lab with test-only pre-execution delay required"]
async fn oracle_managed_stop_before_execute_does_not_commit_later() {
    if engine()!="oracle_odbc" { return; }
    assert_eq!(std::env::var("SAFESQL_WORKER_TEST_ROUTINE_PRE_EXEC_DELAY").as_deref(),Ok("1"));
    let mut s=session().await;let mut verifier=session().await;
    let before=run(&mut verifier,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    let flag=s.cancellation_flag().expect("worker stop handle");
    std::thread::spawn(move || {std::thread::sleep(Duration::from_secs(1));flag.store(true,Ordering::Release);});
    let result=tokio::time::timeout(Duration::from_secs(12),run(&mut s,"CALL vqs_proc_slow_write()",&[])).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    let after=run(&mut verifier,"SELECT amount_cents FROM vqs_change WHERE order_id=101",&[]).await.unwrap().rows[0][0].clone();
    if after!=before {
        verifier.begin().await.unwrap();let p=[Param{name:"amount".into(),ty:ParamType::Int,value:Some(before.display())}];
        run(&mut verifier,"UPDATE vqs_change SET amount_cents=:amount WHERE order_id=101",&p).await.unwrap();verifier.commit().await.unwrap();
    }
    assert!(matches!(result,Ok(Err(_))),"stop did not complete safely");
    assert_eq!(before,after,"an update committed after the stop request");
}
