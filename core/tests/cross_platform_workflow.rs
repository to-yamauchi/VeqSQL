#![cfg(all(feature = "sqlite", feature = "pro-macros"))]

use safesql_core::{
    macro_execution, macro_history, macro_queries, macro_registry, macro_runner,
    macro_schedule::{self, Task, TaskLimit},
    ConnConfig, Session, Value,
};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection,
};

#[tokio::test]
async fn scheduled_macro_catches_sql_error_then_runs_only_recovery_steps() {
    let root=tempfile::tempdir().unwrap(); let dir=root.path();
    let db=dir.join("source.sqlite");
    let mut connection=SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&db).create_if_missing(true)).await.unwrap();
    sqlx::query("CREATE TABLE items(value INTEGER)").execute(&mut connection).await.unwrap();
    sqlx::query("INSERT INTO items VALUES(42)").execute(&mut connection).await.unwrap();
    connection.close().await.unwrap();
    let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"test-db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
    let registry=dir.join("registry.sqlite");let queries=dir.join("queries.sqlite");let history=dir.join("history.sqlite");
    let saved=dir.join("saved.sqlite");let schedule=dir.join("schedule.sqlite");let file=dir.join("macro.vqm");let key=[9;32];
    std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"test-db\"\ntry\n rows = query \"bad\"\n log \"unreachable\"\ncatch problem\n log problem\nend\nrows = query \"good\"\nfor row in rows\n log row.value\nend\n").unwrap();
    macro_queries::create(&queries,"bad","SELECT value FROM nonexistent_fixture").await.unwrap();
    macro_queries::create(&queries,"good","SELECT value FROM items").await.unwrap();
    let prepared=macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&[config.clone()],"UTC").await.unwrap();
    macro_execution::confirm_approval_for_zone(prepared,&registry,&queries,&key,&[config.clone()],"UTC").await.unwrap();
    let tag=macro_registry::load(&registry,"m").await.unwrap().unwrap().tag;
    macro_schedule::add(&schedule,&Task{id:"task".into(),macro_id:"m".into(),interval_seconds:60},TaskLimit::Free,&tag).await.unwrap();
    assert!(macro_schedule::claim_due(&schedule,"task",100,TaskLimit::Free).await.unwrap().is_none());
    let claim=macro_schedule::claim_due(&schedule,"task",160,TaskLimit::Free).await.unwrap().unwrap();
    let stop=std::sync::atomic::AtomicBool::new(false);
    let result=macro_runner::run_scheduled_for_zone_with_cancel(&registry,&queries,&history,dir,&saved,"m",&file,&key,&[config],"UTC",&claim.approval_tag,&stop).await.unwrap();
    let records=macro_history::recent(&history).await.unwrap();
    let entry=records.iter().find(|entry|entry.run_id==result.run_id).unwrap();
    assert_eq!(entry.status,"succeeded");
    assert!(entry.events.iter().any(|event|event=="QUERY_FAILED"));
    assert!(entry.events.iter().any(|event|event=="42"));
    assert!(!entry.events.iter().any(|event|event=="unreachable"));
    assert!(macro_schedule::claim_due(&schedule,"task",160,TaskLimit::Free).await.unwrap().is_none());
}

async fn assert_scheduled_cancellation_not_caught(source: &str, marker: Option<std::path::PathBuf>, bound_query: bool) {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let db = dir.join("source.sqlite");
    std::fs::File::create(&db).unwrap();
    let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db","name":"test-db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
    let registry = dir.join("registry.sqlite");
    let queries = dir.join("queries.sqlite");
    let history = dir.join("history.sqlite");
    let saved = dir.join("saved.sqlite");
    let schedule = dir.join("schedule.sqlite");
    let file = dir.join("macro.vqm");
    let key = [9; 32];
    std::fs::write(&file,source).unwrap();
    macro_queries::create(&queries,"slow","WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT sum(x) FROM n").await.unwrap();
    let mut connections = vec![config];
    if bound_query {
        let other = dir.join("other.sqlite");
        std::fs::File::create(&other).unwrap();
        let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"other","name":"other-db","kind":"sqlite","database":other.to_str().unwrap()})).unwrap();
        connections.push(config);
        macro_queries::set_connection_if_unchanged(&queries,"slow","WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT sum(x) FROM n",None,Some("other")).await.unwrap();
    }
    let prepared = macro_execution::prepare_guarded_approval_for_zone(
        &file,
        "m",
        &registry,
        &queries,
        &connections,
        "UTC",
    )
    .await
    .unwrap();
    macro_execution::confirm_approval_for_zone(
        prepared,
        &registry,
        &queries,
        &key,
        &connections,
        "UTC",
    )
    .await
    .unwrap();
    let tag = macro_registry::load(&registry, "m")
        .await
        .unwrap()
        .unwrap()
        .tag;
    let task = Task {
        id: "task".into(),
        macro_id: "m".into(),
        interval_seconds: 60,
    };
    macro_schedule::add(&schedule, &task, TaskLimit::Free, &tag)
        .await
        .unwrap();
    assert!(
        macro_schedule::claim_due(&schedule, "task", 100, TaskLimit::Free)
            .await
            .unwrap()
            .is_none()
    );
    let claim = macro_schedule::claim_due(&schedule, "task", 160, TaskLimit::Free)
        .await
        .unwrap()
        .unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let trigger = stop.clone();
    let history_copy = history.clone();
    let monitor = tokio::spawn(async move {
        for _ in 0..200 {
            let running = if let Some(path) = &marker {
                path.is_file()
            } else {
                macro_history::recent(&history_copy).await.is_ok_and(|entries| entries.iter().any(|e| e.status == "running" && e.stage == "QUERY"))
            };
            if running {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                trigger.store(true, Ordering::Release);
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        false
    });
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        macro_runner::run_scheduled_for_zone_with_cancel(
            &registry,
            &queries,
            &history,
            dir,
            &saved,
            "m",
            &file,
            &key,
            &connections,
            "UTC",
            &claim.approval_tag,
            &stop,
        ),
    )
    .await
    .expect("scheduled cancellation timed out");
    assert!(monitor.await.unwrap(), "did not observe the expected running stage: {result:?}");
    assert!(result.unwrap_err().contains("CANCELLED"));
    let entries = macro_history::recent(&history).await.unwrap();
    assert_eq!(entries[0].error_code.as_deref(), Some("CANCELLED"));
    assert!(!entries[0].events.iter().any(|e| e == "after"));
    assert!(!entries[0].events.iter().any(|e| e == "caught"));
    assert!(macro_schedule::claim_due(&schedule, "task", 160, TaskLimit::Free).await.unwrap().is_none());
    assert!(macro_schedule::claim_due(&schedule, "task", 220, TaskLimit::Free).await.unwrap().is_some());
}

#[tokio::test]
async fn v2_scheduled_running_sql_can_be_cancelled_and_records_status() {
    assert_scheduled_cancellation_not_caught("veqsql-macro 2\nmacro \"m\"\nuse connection \"test-db\"\nrows = query \"slow\"\nlog \"after\"\n", None, false).await;
}

#[tokio::test]
async fn v2_scheduled_cancellation_bypasses_catch_and_stops_following_steps() {
    assert_scheduled_cancellation_not_caught("veqsql-macro 2\nmacro \"m\"\nuse connection \"test-db\"\ntry\n rows = query \"slow\"\ncatch error\n log \"caught\"\nend\nlog \"after\"\n", None, false).await;
}

#[tokio::test]
async fn scheduled_bound_query_cancellation_bypasses_catch_and_stops_following_steps() {
    assert_scheduled_cancellation_not_caught("veqsql-macro 2\nmacro \"m\"\nuse connection \"test-db\"\ntry\n rows = query \"slow\"\ncatch error\n log \"caught\"\nend\nlog \"after\"\n", None, true).await;
}

#[tokio::test]
async fn v2_scheduled_command_cancellation_bypasses_catch_and_preserves_next_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let started = dir.path().join("started.txt");
    let after = dir.path().join("after.txt");
    let started_path = started.to_string_lossy().replace('\\', "/");
    let after_path = after.to_string_lossy().replace('\\', "/");
    #[cfg(windows)]
    let command = format!("echo started > \"{started_path}\" & ping -n 4 127.0.0.1 >nul & echo after > \"{after_path}\"");
    #[cfg(unix)]
    let command = format!("echo started > \"{started_path}\"; sleep 3; echo after > \"{after_path}\"");
    let quoted = serde_json::to_string(&command).unwrap();
    let source = format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"test-db\"\ntry\n result = command {quoted}\ncatch error\n log \"caught\"\nend\nlog \"after\"\n");
    assert_scheduled_cancellation_not_caught(&source, Some(started.clone()), false).await;
    assert!(started.exists(), "command did not start");
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    assert!(!after.exists(), "command continued after cancellation");
}

#[tokio::test]
async fn v2_scheduled_macro_runs_condition_and_loop_headlessly() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let db = dir.join("source.sqlite");
    let mut setup = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&db)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    sqlx::query("CREATE TABLE sales(name TEXT, amount INTEGER)")
        .execute(&mut setup)
        .await
        .unwrap();
    sqlx::query("INSERT INTO sales VALUES('small',10),('large',1500000)")
        .execute(&mut setup)
        .await
        .unwrap();
    setup.close().await.unwrap();
    let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"db","name":"test-db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
    let registry = dir.join("registry.sqlite");
    let queries = dir.join("queries.sqlite");
    let history = dir.join("history.sqlite");
    let saved = dir.join("saved.sqlite");
    let schedule = dir.join("schedule.sqlite");
    let file = dir.join("macro.vqm");
    let key = [9; 32];
    std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"test-db\"\nrows = query \"q\"\nfor row in rows\nif row.amount >= 1000000 and today >= date(\"2000-01-01\")\nlog row.name\nend\nend\n").unwrap();
    macro_queries::create(&queries, "q", "SELECT name,amount FROM sales")
        .await
        .unwrap();
    let prepared = macro_execution::prepare_guarded_approval_for_zone(
        &file,
        "m",
        &registry,
        &queries,
        &[config.clone()],
        "UTC",
    )
    .await
    .unwrap();
    macro_execution::confirm_approval_for_zone(
        prepared,
        &registry,
        &queries,
        &key,
        &[config.clone()],
        "UTC",
    )
    .await
    .unwrap();
    let tag = macro_registry::load(&registry, "m")
        .await
        .unwrap()
        .unwrap()
        .tag;
    let task = Task {
        id: "task".into(),
        macro_id: "m".into(),
        interval_seconds: 60,
    };
    macro_schedule::add(&schedule, &task, TaskLimit::Free, &tag)
        .await
        .unwrap();
    assert!(
        macro_schedule::claim_due(&schedule, "task", 100, TaskLimit::Free)
            .await
            .unwrap()
            .is_none()
    );
    let claim = macro_schedule::claim_due(&schedule, "task", 160, TaskLimit::Free)
        .await
        .unwrap()
        .unwrap();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let output = macro_runner::run_scheduled_for_zone_with_cancel(
        &registry,
        &queries,
        &history,
        dir,
        &saved,
        "m",
        &file,
        &key,
        &[config],
        "UTC",
        &claim.approval_tag,
        &stop,
    )
    .await
    .unwrap();
    let entries = macro_history::recent(&history).await.unwrap();
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry.run_id == output.run_id)
            .unwrap()
            .events,
        ["large"]
    );
}

#[tokio::test]
async fn sqlite_preserves_database_diagnostic_matching_application_message() {
    let root = tempfile::tempdir().unwrap();
    let db = root.path().join("diagnostic.sqlite");
    let mut setup = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&db)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    sqlx::query("CREATE TABLE sample(id INTEGER PRIMARY KEY, value INTEGER NOT NULL)")
        .execute(&mut setup)
        .await
        .unwrap();
    sqlx::query("INSERT INTO sample VALUES (1, 0)")
        .execute(&mut setup)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER reject_update BEFORE UPDATE ON sample BEGIN SELECT RAISE(ABORT, '識別子が不正です'); END")
        .execute(&mut setup).await.unwrap();
    setup.close().await.unwrap();

    let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"db", "name":"test-db", "kind":"sqlite", "database":db.to_str().unwrap()})).unwrap();
    let mut session = Session::open(config).await.unwrap();
    let outcomes = session
        .run_script("UPDATE sample SET value=1 WHERE id=1", &[])
        .await;
    let error = outcomes[0].as_ref().unwrap_err().to_string();
    assert!(error.contains("識別子が不正です"), "{error}");
    let read = session
        .run_script("SELECT value FROM sample WHERE id=1", &[])
        .await;
    assert_eq!(read[0].as_ref().unwrap().rows[0][0], Value::Int(0));
}

#[tokio::test]
async fn isolated_sql_macro_and_scheduled_task_workflow() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("共通 test");
    std::fs::create_dir(&dir).unwrap();
    let db = dir.join("source.sqlite");
    let mut setup = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&db)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    sqlx::query("CREATE TABLE items(id INTEGER PRIMARY KEY, name TEXT NOT NULL)")
        .execute(&mut setup)
        .await
        .unwrap();
    sqlx::query("INSERT INTO items VALUES(1, 'original')")
        .execute(&mut setup)
        .await
        .unwrap();
    setup.close().await.unwrap();

    let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"db", "name":"test-db", "kind":"sqlite", "database":db.to_str().unwrap()})).unwrap();
    let mut session = Session::open(config.clone()).await.unwrap();
    let update = session
        .run_script_with_auto_transaction("UPDATE items SET name='temporary' WHERE id=1", &[], None)
        .await;
    assert!(update[0].is_ok());
    assert!(session.in_transaction());
    session.rollback().await.unwrap();
    let read = session
        .run_script("SELECT name FROM items WHERE id=1", &[])
        .await;
    assert_eq!(
        read[0].as_ref().unwrap().rows[0][0],
        Value::Text("original".into())
    );

    let registry = dir.join("registry.sqlite");
    let queries = dir.join("queries.sqlite");
    let history = dir.join("history.sqlite");
    let saved = dir.join("saved.sqlite");
    let schedule = dir.join("schedule.sqlite");
    let file = dir.join("macro.vqm");
    let key = [9; 32];
    std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"test-db\"\nrows = query \"q\"\nsave rows into \"history\"\n").unwrap();
    macro_queries::create(&queries, "q", "SELECT id, name FROM items")
        .await
        .unwrap();
    let prepared = macro_execution::prepare_guarded_approval_for_zone(
        &file,
        "m",
        &registry,
        &queries,
        &[config.clone()],
        "UTC",
    )
    .await
    .unwrap();
    macro_execution::confirm_approval_for_zone(
        prepared,
        &registry,
        &queries,
        &key,
        &[config.clone()],
        "UTC",
    )
    .await
    .unwrap();
    let tag = macro_registry::load(&registry, "m")
        .await
        .unwrap()
        .unwrap()
        .tag;
    let task = Task {
        id: "task-one".into(),
        macro_id: "m".into(),
        interval_seconds: 60,
    };
    macro_schedule::add(&schedule, &task, TaskLimit::Free, &tag)
        .await
        .unwrap();
    let second = Task {
        id: "task-two".into(),
        ..task.clone()
    };
    assert!(
        macro_schedule::add(&schedule, &second, TaskLimit::Free, &tag)
            .await
            .is_err()
    );
    assert!(
        macro_schedule::claim_due(&schedule, &task.id, 100, TaskLimit::Free)
            .await
            .unwrap()
            .is_none()
    );
    let claim = macro_schedule::claim_due(&schedule, &task.id, 160, TaskLimit::Free)
        .await
        .unwrap()
        .unwrap();
    assert!(!claim.missed);
    assert!(
        macro_schedule::claim_due(&schedule, &task.id, 160, TaskLimit::Free)
            .await
            .unwrap()
            .is_none()
    );
    let output = macro_runner::run_scheduled_for_zone(
        &registry,
        &queries,
        &history,
        &dir,
        &saved,
        "m",
        &file,
        &key,
        &[config.clone()],
        "UTC",
        &claim.approval_tag,
    )
    .await
    .unwrap();
    assert_eq!(output.results[0].rows[0][1], Value::Text("original".into()));
    assert_eq!(
        macro_history::status(&history, &output.run_id)
            .await
            .unwrap()
            .as_deref(),
        Some("succeeded")
    );
    let mut saved_db =
        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&saved))
            .await
            .unwrap();
    let saved_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM history")
        .fetch_one(&mut saved_db)
        .await
        .unwrap();
    assert_eq!(saved_count, 1);
    saved_db.close().await.unwrap();
    macro_queries::update_if_unchanged(
        &queries,
        "q",
        "SELECT id, name FROM items",
        "DELETE FROM items",
    )
    .await
    .unwrap();
    assert!(macro_runner::run_scheduled_for_zone(
        &registry,
        &queries,
        &history,
        &dir,
        &saved,
        "m",
        &file,
        &key,
        &[config],
        "UTC",
        &claim.approval_tag
    )
    .await
    .is_err());
    let original_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM items")
        .fetch_one(
            &mut SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&db))
                .await
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(original_count, 1);
}

#[tokio::test]
async fn scheduled_command_with_quoted_path_runs_after_approval() {
    use std::sync::atomic::AtomicBool;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let db = dir.join("source.sqlite");
    std::fs::File::create(&db).unwrap();
    let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"db","name":"test-db","kind":"sqlite","database":db.to_str().unwrap()})).unwrap();
    let registry=dir.join("registry.sqlite"); let queries=dir.join("queries.sqlite"); let history=dir.join("history.sqlite");
    let saved=dir.join("saved.sqlite"); let schedule=dir.join("schedule.sqlite"); let file=dir.join("macro.vqm"); let key=[9;32];
    let output=dir.join("output with spaces.txt");
    let command=format!("echo written > \"{}\"",output.to_string_lossy().replace('\\',"/"));
    let source=format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"test-db\"\nresult = command {}\nlog \"done\"\n", serde_json::to_string(&command).unwrap());
    std::fs::write(&file,source).unwrap();
    let prepared=macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&[config.clone()],"UTC").await.unwrap();
    macro_execution::confirm_approval_for_zone(prepared,&registry,&queries,&key,&[config.clone()],"UTC").await.unwrap();
    let tag=macro_registry::load(&registry,"m").await.unwrap().unwrap().tag;
    macro_schedule::add(&schedule,&Task{id:"task".into(),macro_id:"m".into(),interval_seconds:60},TaskLimit::Free,&tag).await.unwrap();
    assert!(macro_schedule::claim_due(&schedule,"task",100,TaskLimit::Free).await.unwrap().is_none());
    let claim=macro_schedule::claim_due(&schedule,"task",160,TaskLimit::Free).await.unwrap().unwrap();
    let result=macro_runner::run_scheduled_for_zone_with_cancel(&registry,&queries,&history,dir,&saved,"m",&file,&key,&[config],"UTC",&claim.approval_tag,&AtomicBool::new(false)).await.unwrap();
    assert_eq!(std::fs::read_to_string(output).unwrap().trim(),"written");
    let entries=macro_history::recent(&history).await.unwrap();
    let entry=entries.iter().find(|e|e.run_id==result.run_id).unwrap();
    assert_eq!(entry.status,"succeeded");
    assert!(entry.events.iter().any(|event|event=="done"));
}


#[tokio::test]
async fn scheduled_query_bindings_reject_removed_changed_and_reapproved_connections() {
    use safesql_core::{macro_execution,macro_queries,macro_registry,macro_runner,macro_schedule::{self,Task,TaskLimit},ConnConfig,Value};
    use sqlx::{Connection,Executor};
    let dir=tempfile::tempdir().unwrap();let root=dir.path();
    let a=root.join("a.sqlite");let b=root.join("b.sqlite");
    for (path,value) in [(&a,"first"),(&b,"second")] {
        let mut db=sqlx::SqliteConnection::connect_with(&sqlx::sqlite::SqliteConnectOptions::new().filename(path).create_if_missing(true)).await.unwrap();
        db.execute("CREATE TABLE sample(value TEXT)").await.unwrap();
        sqlx::query("INSERT INTO sample VALUES(?)").bind(value).execute(&mut db).await.unwrap();
    }
    let config=|id:&str,path:&std::path::Path| -> ConnConfig {serde_json::from_value(serde_json::json!({"id":id,"name":id,"kind":"sqlite","database":path.to_str().unwrap()})).unwrap()};
    let first=config("first",&a);let second=config("second",&b);let connections=[first.clone(),second.clone()];
    let registry=root.join("registry.sqlite");let queries=root.join("queries.sqlite");let history=root.join("history.sqlite");
    let saved=root.join("saved.sqlite");let schedule=root.join("schedule.sqlite");let file=root.join("macro.vqm");let key=[11;32];
    std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"first\"\na = query \"one\"\nb = query \"two\"\n").unwrap();
    macro_queries::create(&queries,"one","SELECT value FROM sample").await.unwrap();
    macro_queries::create(&queries,"two","SELECT value FROM sample").await.unwrap();
    macro_queries::set_connection_if_unchanged(&queries,"two","SELECT value FROM sample",None,Some("second")).await.unwrap();
    let approval=macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&connections,"UTC").await.unwrap();
    macro_execution::confirm_approval_for_zone(approval,&registry,&queries,&key,&connections,"UTC").await.unwrap();
    let tag=macro_registry::load(&registry,"m").await.unwrap().unwrap().tag;
    macro_schedule::add(&schedule,&Task{id:"task".into(),macro_id:"m".into(),interval_seconds:60},TaskLimit::Free,&tag).await.unwrap();
    assert!(macro_schedule::claim_due(&schedule,"task",100,TaskLimit::Free).await.unwrap().is_none());
    let claim=macro_schedule::claim_due(&schedule,"task",160,TaskLimit::Free).await.unwrap().unwrap();
    let run=macro_runner::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC",&claim.approval_tag).await.unwrap();
    assert_eq!(run.results[0].rows[0][0],Value::Text("first".into()));
    assert_eq!(run.results[1].rows[0][0],Value::Text("second".into()));
    assert!(macro_runner::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&[first.clone()],"UTC",&claim.approval_tag).await.is_err());
    macro_queries::set_connection_if_unchanged(&queries,"two","SELECT value FROM sample",Some("second"),Some("first")).await.unwrap();
    assert!(macro_runner::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC",&claim.approval_tag).await.is_err());
    let approval=macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&connections,"UTC").await.unwrap();
    macro_execution::confirm_approval_for_zone(approval,&registry,&queries,&key,&connections,"UTC").await.unwrap();
    assert!(macro_runner::run_scheduled_for_zone(&registry,&queries,&history,root,&saved,"m",&file,&key,&connections,"UTC",&claim.approval_tag).await.is_err());
}
