#![cfg(feature = "sqlite")]
use safesql_core::{
    federated_dml,
    write_review::{Preview, ReviewLimit},
    ConnConfig, DbKind, QueryResult, Session, Value,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

fn config(name: &str) -> ConnConfig {
    ConnConfig {
        id: name.into(),
        name: name.into(),
        kind: DbKind::Sqlite,
        host: String::new(),
        port: None,
        database: ":memory:".into(),
        user: String::new(),
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
        odbc_conn_str: String::new(),
        read_only: false,
    }
}
async fn native(session: &mut Session, text: &str) -> QueryResult {
    let mut outcomes = session.run_script(text, &[]).await;
    assert_eq!(outcomes.len(), 1, "{text}");
    outcomes.remove(0).unwrap()
}
async fn federated(
    a: &mut Session,
    b: &mut Session,
    text: &str,
) -> safesql_core::Result<QueryResult> {
    federated_dml::execute(
        text,
        &[],
        &mut [a, b],
        Arc::new(AtomicBool::new(false)),
        100_000,
        64 * 1024 * 1024,
        100_000,
        None,
        None,
    )
    .await
}

#[tokio::test]
#[ignore = "Explicit timed stability soak; run with run-stability-soak.ps1"]
async fn repeated_queries_joins_updates_cancellation_and_reconnects() {
    let seconds: u64 = std::env::var("VEQSQL_SOAK_SECONDS")
        .unwrap_or_else(|_| "600".into())
        .parse()
        .unwrap();
    assert!((60..=7200).contains(&seconds));
    if let Ok(path) = std::env::var("VEQSQL_SOAK_PID") {
        std::fs::write(path, std::process::id().to_string()).unwrap();
    }
    let mut a = Session::open(config("Target")).await.unwrap();
    let mut b = Session::open(config("Source")).await.unwrap();
    for (session, label) in [(&mut a, "before"), (&mut b, "after")] {
        native(
            session,
            "CREATE TABLE sample(id INTEGER PRIMARY KEY,label TEXT)",
        )
        .await;
        native(session,&format!("WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x<10000) INSERT INTO sample SELECT x,'{label}' FROM c")).await;
    }
    assert!(a
        .run_script(
            "CREATE TABLE bulk(id INTEGER PRIMARY KEY,n INTEGER); \
        WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<100000) \
        INSERT INTO bulk SELECT i,2 FROM seq",
            &[]
        )
        .await
        .iter()
        .all(Result::is_ok));
    let unlimited = ReviewLimit::from_saved(Some(&serde_json::json!("unlimited")));
    let start = Instant::now();
    let mut cycles = 0u64;
    let mut cancels = 0u64;
    let mut cap_checks = 0u64;
    let mut failure_rollbacks = 0u64;
    let mut large_write_reviews = 0u64;
    let mut max_cancel_ms = 0u128;
    let mut next_report = Duration::ZERO;
    while start.elapsed() < Duration::from_secs(seconds) {
        let result=native(&mut a,"WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x<20000) SELECT x,printf('%0128d',x) FROM c").await;
        assert_eq!(result.rows.len(), 20000);
        assert_eq!(result.rows[19999][0], Value::Int(20000));
        assert!(!result.truncated);
        drop(result);
        let joined=federated(&mut a,&mut b,"SELECT t.id,s.label FROM Target.sample t JOIN Source.sample s ON t.id=s.id ORDER BY t.id").await.unwrap();
        assert_eq!(joined.rows.len(), 10000);
        assert_eq!(
            joined.rows[9999],
            vec![Value::Int(10000), Value::Text("after".into())]
        );
        drop(joined);
        let update=federated(&mut a,&mut b,"UPDATE Target.sample AS t SET label=s.label FROM Source.sample AS s WHERE t.id=s.id AND t.id<=100").await.unwrap();
        assert_eq!(update.affected, 100);
        assert!(a.in_transaction());
        assert_eq!(
            native(&mut a, "SELECT count(*) FROM sample WHERE label='after'")
                .await
                .rows[0][0],
            Value::Int(100)
        );
        a.rollback().await.unwrap();
        assert_eq!(
            native(&mut a, "SELECT count(*) FROM sample WHERE label='before'")
                .await
                .rows[0][0],
            Value::Int(10000)
        );
        if cycles % 3 == 0 {
            let signal = a.cancellation_flag().unwrap();
            let stop = signal.clone();
            let sender = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                stop.store(true, Ordering::Release);
            });
            let cancel_start = Instant::now();
            let result=a.run_script("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT sum(x) FROM n",&[]).await;
            sender.join().unwrap();
            let elapsed = cancel_start.elapsed().as_millis();
            max_cancel_ms = max_cancel_ms.max(elapsed);
            assert!(matches!(
                result.as_slice(),
                [Err(safesql_core::error::Error::Cancelled)]
            ));
            assert!(
                elapsed < 5000,
                "Cancellation exceeded 5 seconds: {elapsed} ms"
            );
            signal.store(false, Ordering::Release);
            assert!(!a.in_transaction() && !a.transaction_state_uncertain());
            assert_eq!(native(&mut a, "SELECT 42").await.rows[0][0], Value::Int(42));
            cancels += 1;
        }
        if cycles % 10 == 0 {
            let mut review = |preview: Preview| {
                assert_eq!(preview.rows, Some(100000));
                assert_eq!(preview.before.rows.len(), 50);
                let answer: std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send>> =
                    Box::pin(std::future::ready(true));
                answer
            };
            let outcomes = a
                .run_script_with_write_review_limit(
                    "UPDATE bulk SET n=3 WHERE id>0",
                    &[],
                    None,
                    unlimited,
                    &mut review,
                )
                .await;
            assert_eq!(outcomes[0].as_ref().unwrap().affected, 100000);
            a.rollback().await.unwrap();
            large_write_reviews += 1;
            let capped=native(&mut a,"WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x<150000) SELECT x FROM c").await;
            assert_eq!(capped.rows.len(), 100000);
            assert!(capped.truncated);
            drop(capped);
            cap_checks += 1;
            assert!(federated(
                &mut a,
                &mut b,
                "INSERT INTO Target.sample(id,label) VALUES(20001,'temporary'),(1,'duplicate')"
            )
            .await
            .is_err());
            assert!(!a.in_transaction() && !a.transaction_state_uncertain());
            assert_eq!(
                native(&mut a, "SELECT count(*) FROM sample").await.rows[0][0],
                Value::Int(10000)
            );
            failure_rollbacks += 1;
        }
        let mut reopened = Session::open(config("Reconnect")).await.unwrap();
        assert_eq!(
            native(&mut reopened, "SELECT 257").await.rows[0][0],
            Value::Int(257)
        );
        drop(reopened);
        cycles += 1;
        if start.elapsed() >= next_report {
            let progress = serde_json::json!({"pid":std::process::id(),"elapsed_seconds":start.elapsed().as_secs_f64(),
                "cycles":cycles,"large_selects":cycles,"joins":cycles,"updates_rolled_back":cycles,
                "reconnects":cycles,"cancellations":cancels,"row_cap_checks":cap_checks,
                "mid_batch_failure_rollbacks":failure_rollbacks,"large_write_reviews":large_write_reviews,"max_cancel_ms":max_cancel_ms});
            if let Ok(path) = std::env::var("VEQSQL_SOAK_PROGRESS") {
                std::fs::write(path, serde_json::to_vec_pretty(&progress).unwrap()).unwrap();
            }
            eprintln!("SOAK {progress}");
            next_report = start.elapsed() + Duration::from_secs(15);
        }
    }
    let summary = serde_json::json!({"pid":std::process::id(),"elapsed_seconds":start.elapsed().as_secs_f64(),
        "cycles":cycles,"large_selects":cycles,"joins":cycles,"updates_rolled_back":cycles,
        "reconnects":cycles,"cancellations":cancels,"row_cap_checks":cap_checks,
        "mid_batch_failure_rollbacks":failure_rollbacks,"large_write_reviews":large_write_reviews,"max_cancel_ms":max_cancel_ms,"passed":true});
    if let Ok(path) = std::env::var("VEQSQL_SOAK_SUMMARY") {
        std::fs::write(path, serde_json::to_vec_pretty(&summary).unwrap()).unwrap();
    }
    assert!(cycles >= 10 && cancels >= 3 && large_write_reviews > 0);
    eprintln!("SOAK_COMPLETE {summary}");
}
