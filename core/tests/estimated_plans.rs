//! Only disposable loopback databases created for this test run.
use safesql_core::{ConnConfig, DbKind, Param, ParamType, QueryResult, Session, Value};
fn config(kind: DbKind, port: u16, password: Option<String>) -> ConnConfig {
    let mut cfg:ConnConfig=serde_json::from_value(serde_json::json!({"id":"plan-dedicated-test","name":"plan-test","kind":match kind{DbKind::Postgres=>"postgres",DbKind::Mysql=>"mysql",DbKind::Mssql=>"mssql",_=>"odbc"},"host":"127.0.0.1","port":port,"database":if kind==DbKind::Mssql{"master"}else{"veqsql_plans"},"user":match kind{DbKind::Postgres=>"veqsql_plan",DbKind::Mysql=>"root",_=>"sa"},"read_only":false,"ssl_mode":"disable"})).unwrap();
    cfg.password = password;
    cfg
}
async fn one(session: &mut Session, sql: &str) -> QueryResult {
    let mut r = session.run_script(sql, &[]).await;
    assert_eq!(r.len(), 1);
    r.remove(0).unwrap()
}
fn save(name: &str, plan: &QueryResult) {
    if let Some(root) = std::env::var_os("VEQSQL_PLAN_OUTPUT_ROOT") {
        std::fs::write(
            std::path::PathBuf::from(root).join(format!("{name}.json")),
            serde_json::to_vec_pretty(plan).unwrap(),
        )
        .unwrap();
    }
}
async fn network_plan(kind: DbKind, port: u16, password: Option<String>, label: &str) {
    let mut cfg = config(kind, port, password);
    let mut s = Session::open(cfg.clone()).await.unwrap();
    let _ = s.run_script("DROP TABLE plan_probe", &[]).await;
    one(&mut s, "CREATE TABLE plan_probe(id INT PRIMARY KEY,n INT)").await;
    one(&mut s, "INSERT INTO plan_probe VALUES(1,10),(2,20),(3,30)").await;
    s.begin().await.unwrap();
    one(&mut s, "UPDATE plan_probe SET n=99 WHERE id=1").await;
    let mut r = s
        .run_explain_with_progress(
            "SELECT id,n FROM plan_probe WHERE n=:n",
            &[Param {
                name: "n".into(),
                ty: ParamType::Int,
                value: Some("10".into()),
            }],
            None,
        )
        .await;
    let plan = r.remove(0).unwrap();
    assert!(!plan.columns.is_empty());
    assert!(!plan.rows.is_empty());
    save(label, &plan);
    assert!(s.in_transaction());
    assert!(!s.transaction_state_uncertain());
    let n = one(&mut s, "SELECT n FROM plan_probe WHERE id=1").await;
    assert_eq!(n.rows[0][0], Value::Int(99));
    assert!(s
        .run_explain_with_progress("SELECT * FROM missing_plan_table", &[], None)
        .await[0]
        .is_err());
    let n = one(&mut s, "SELECT n FROM plan_probe WHERE id=1").await;
    assert_eq!(n.rows[0][0], Value::Int(99));
    s.rollback().await.unwrap();
    assert_eq!(
        one(&mut s, "SELECT n FROM plan_probe WHERE id=1")
            .await
            .rows[0][0],
        Value::Int(10)
    );
    cfg.read_only = true;
    let mut ro = Session::open(cfg).await.unwrap();
    assert!(ro
        .run_explain_with_progress("SELECT id,n FROM plan_probe", &[], None)
        .await[0]
        .is_ok());
}
#[cfg(feature = "postgres")]
#[tokio::test]
#[ignore = "Dedicated plan PostgreSQL on loopback 15485"]
async fn postgres_json_plan_keeps_transaction_and_readonly() {
    network_plan(DbKind::Postgres, 15485, None, "postgres-plan").await;
}
#[cfg(feature = "mysql")]
#[tokio::test]
#[ignore = "Dedicated plan MySQL on loopback 15484"]
async fn mysql_plan_keeps_transaction_and_readonly() {
    network_plan(
        DbKind::Mysql,
        15484,
        Some(std::env::var("VEQSQL_PLAN_MYSQL_PASSWORD").unwrap()),
        "mysql-plan",
    )
    .await;
}
#[cfg(feature = "mssql")]
#[tokio::test]
#[ignore = "Dedicated plan SQL Server on loopback 15483"]
async fn mssql_showplan_resets_on_success_and_error_without_executing_select() {
    network_plan(
        DbKind::Mssql,
        15483,
        Some(std::env::var("VEQSQL_PLAN_MSSQL_PASSWORD").unwrap()),
        "mssql-plan",
    )
    .await;
}
#[cfg(feature = "direct-worker")]
#[tokio::test]
#[ignore = "Dedicated plan Oracle and bundled direct worker"]
async fn oracle_xplan_discards_plan_rows_and_preserves_user_transaction() {
    let mut cfg = config(
        DbKind::Odbc,
        15571,
        Some(std::env::var("VEQSQL_PLAN_ORACLE_PASSWORD").unwrap()),
    );
    cfg.user = "VEQSQL_PLAN".into();
    cfg.odbc_conn_str="Driver={VeqSQL Oracle Direct};DBQ={//127.0.0.1:15571/FREEPDB1};SAFESQL_MODE={oracle-direct};".into();
    let root = std::path::PathBuf::from(std::env::var_os("VEQSQL_DIRECT_TEST_ROOT").unwrap());
    let mut s = Session::open_direct(cfg.clone(), &root).await.unwrap();
    let before = one(&mut s, "SELECT COUNT(*) FROM PLAN_TABLE").await;
    s.begin().await.unwrap();
    one(&mut s, "UPDATE plan_probe SET n=99 WHERE id=1").await;
    let mut r = s
        .run_explain_with_progress(
            "SELECT id,n FROM plan_probe WHERE n=:n",
            &[Param {
                name: "n".into(),
                ty: ParamType::Int,
                value: Some("10".into()),
            }],
            None,
        )
        .await;
    let plan = r.remove(0).unwrap();
    assert!(plan.rows.len() > 3);
    save("oracle-plan", &plan);
    assert!(s.in_transaction());
    assert!(!s.transaction_state_uncertain());
    assert_eq!(
        one(&mut s, "SELECT COUNT(*) FROM PLAN_TABLE").await.rows,
        before.rows
    );
    assert_eq!(
        one(&mut s, "SELECT n FROM plan_probe WHERE id=1")
            .await
            .rows[0][0],
        Value::Text("99".into())
    );
    s.rollback().await.unwrap();
    assert!(s
        .run_explain_with_progress("SELECT * FROM missing_plan_table", &[], None)
        .await[0]
        .is_err());
    assert!(!s.in_transaction());
    assert_eq!(
        one(&mut s, "SELECT n FROM plan_probe WHERE id=1")
            .await
            .rows[0][0],
        Value::Text("10".into())
    );
    s.experimental_shutdown().await.unwrap();
    cfg.read_only = true;
    let mut ro = Session::open_direct(cfg, &root).await.unwrap();
    assert!(ro
        .run_explain_with_progress("SELECT * FROM plan_probe", &[], None)
        .await[0]
        .is_err());
    ro.experimental_shutdown().await.unwrap();
}
#[cfg(feature = "sqlite")]
#[tokio::test]
async fn sqlite_plan_route_retains_readonly_and_does_not_run_select() {
    let cfg:ConnConfig=serde_json::from_value(serde_json::json!({"id":"plan-sqlite","name":"test","kind":"sqlite","database":":memory:","read_only":false})).unwrap();
    let mut s = Session::open(cfg).await.unwrap();
    one(&mut s, "CREATE TABLE plan_probe(id INT,n INT)").await;
    s.begin().await.unwrap();
    one(&mut s, "INSERT INTO plan_probe VALUES(1,10)").await;
    let r = s
        .run_explain_with_progress(
            "SELECT id FROM plan_probe WHERE n=:n",
            &[Param {
                name: "n".into(),
                ty: ParamType::Int,
                value: Some("10".into()),
            }],
            None,
        )
        .await;
    assert!(r[0].is_ok());
    assert!(s.in_transaction());
    s.rollback().await.unwrap();
    assert!(one(&mut s, "SELECT * FROM plan_probe")
        .await
        .rows
        .is_empty());
}
