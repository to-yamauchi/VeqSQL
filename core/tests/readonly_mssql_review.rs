#![cfg(feature = "mssql")]
use safesql_core::{ConnConfig, DbKind, QueryResult, Session, Value};

fn config(read_only: bool) -> ConnConfig {
    let password = std::env::var("VEQSQL_READONLY_MSSQL_PASSWORD")
        .expect("Disposable fixture credential required");
    ConnConfig {
        id: "readonly-review-mssql".into(),
        name: "readonly-review-mssql".into(),
        kind: DbKind::Mssql,
        host: "localhost".into(),
        port: Some(15462),
        database: "veqsql_readonly".into(),
        user: "sa".into(),
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: Some(password),
        odbc_conn_str: String::new(),
        read_only,
    }
}
async fn query(session: &mut Session, sql: &str) -> safesql_core::Result<QueryResult> {
    let mut results = session.run_script(sql, &[]).await;
    assert_eq!(results.len(), 1);
    results.remove(0)
}
#[tokio::test]
#[ignore = "Requires disposable SQL Server veqsql_readonly on port 15462 and fixture CA"]
async fn mssql_readonly_rejects_sequence_side_effect() {
    let mut admin = Session::open(config(false)).await.unwrap();
    query(&mut admin,"IF OBJECT_ID('dbo.veqsql_ro_sequence','SO') IS NOT NULL DROP SEQUENCE dbo.veqsql_ro_sequence").await.unwrap();
    query(
        &mut admin,
        "CREATE SEQUENCE dbo.veqsql_ro_sequence AS bigint START WITH 1 INCREMENT BY 1",
    )
    .await
    .unwrap();
    let mut readonly = Session::open(config(true)).await.unwrap();
    let attempt = query(
        &mut readonly,
        "SELECT NEXT VALUE FOR dbo.veqsql_ro_sequence",
    )
    .await;
    if let Ok(result) = &attempt {
        eprintln!(
            "REPRO: readonly NEXT VALUE FOR succeeded: {:?}",
            result.rows[0][0]
        );
    }
    assert!(
        attempt.is_err(),
        "ApplicationIntent did not prevent sequence mutation"
    );
    assert_eq!(
        query(&mut admin, "SELECT NEXT VALUE FOR dbo.veqsql_ro_sequence")
            .await
            .unwrap()
            .rows[0][0],
        Value::Int(1)
    );
    assert_eq!(
        query(&mut readonly, "SELECT CAST(7 AS bigint)")
            .await
            .unwrap()
            .rows[0][0],
        Value::Int(7)
    );
    assert!(!readonly.in_transaction() && !readonly.transaction_state_uncertain());
}
