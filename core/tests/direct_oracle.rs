#![cfg(all(feature = "direct-worker", feature = "sqlite"))]
use safesql_core::{ConnConfig, Param, ParamType, Session, Value};
use std::path::PathBuf;
fn root() -> PathBuf {
    PathBuf::from(
        std::env::var_os("VEQSQL_DIRECT_TEST_ROOT").expect("Bundled Java test root required"),
    )
}
fn config(read_only: bool) -> ConnConfig {
    let mut c:ConnConfig=serde_json::from_value(serde_json::json!({"id":"direct-oracle-fixture","name":"Oracle","kind":"odbc","user":"VEQSQL_DIRECT_TEST","read_only":read_only,"odbc_conn_str":"Driver={VeqSQL Oracle Direct};DBQ={//127.0.0.1:15471/FREEPDB1};SAFESQL_MODE={oracle-direct};"})).unwrap();
    c.password = Some(
        std::env::var("VEQSQL_DIRECT_ORACLE_PASSWORD")
            .expect("Disposable fixture credential required"),
    );
    c
}
async fn query(s: &mut Session, sql: &str) -> safesql_core::Result<safesql_core::QueryResult> {
    let mut r = s.run_script(sql, &[]).await;
    assert_eq!(r.len(), 1);
    r.remove(0)
}
#[tokio::test]
#[ignore = "Requires dedicated loopback Oracle and bundled direct worker"]
async fn oracle_direct_reads_parameters_unicode_decimal_and_timestamp() {
    let mut s = Session::open_direct(config(true), &root()).await.unwrap();
    let r = s
        .run_script(
            "SELECT label,amount,stamp FROM direct_rows WHERE id=:id",
            &[Param {
                name: "id".into(),
                ty: ParamType::Int,
                value: Some("1".into()),
            }],
        )
        .await
        .remove(0)
        .unwrap();
    assert_eq!(r.rows[0][0], Value::Text("東京都".into()));
    assert_eq!(
        r.rows[0][1],
        Value::Text("12345678901234567890.1234".into())
    );
    assert_eq!(
        r.rows[0][2],
        Value::Text("2026-11-22 12:34:56.123456".into())
    );
    assert!(query(&mut s, "DELETE FROM direct_rows").await.is_err());
    s.experimental_shutdown().await.unwrap();
}
#[tokio::test]
#[ignore = "Requires dedicated loopback Oracle and bundled direct worker"]
async fn oracle_direct_update_commit_and_rollback() {
    let mut s = Session::open_direct(config(false), &root()).await.unwrap();
    s.begin().await.unwrap();
    assert_eq!(
        query(&mut s, "UPDATE direct_rows SET label=N'取消' WHERE id=1")
            .await
            .unwrap()
            .affected,
        1
    );
    s.rollback().await.unwrap();
    assert_eq!(
        query(&mut s, "SELECT label FROM direct_rows WHERE id=1")
            .await
            .unwrap()
            .rows[0][0],
        Value::Text("東京都".into())
    );
    s.begin().await.unwrap();
    query(
        &mut s,
        "INSERT INTO direct_rows(id,label) VALUES(70,N'確定')",
    )
    .await
    .unwrap();
    s.commit().await.unwrap();
    s.experimental_shutdown().await.unwrap();
    let mut fresh = Session::open_direct(config(false), &root()).await.unwrap();
    assert_eq!(
        query(&mut fresh, "SELECT label FROM direct_rows WHERE id=70")
            .await
            .unwrap()
            .rows[0][0],
        Value::Text("確定".into())
    );
    assert_eq!(
        query(&mut fresh, "DELETE FROM direct_rows WHERE id=70")
            .await
            .unwrap()
            .affected,
        1
    );
    fresh.experimental_shutdown().await.unwrap();
}
#[tokio::test]
#[ignore = "Requires dedicated loopback Oracle and bundled direct worker"]
async fn oracle_direct_catalog_schema_and_primary_keys() {
    let mut s = Session::open_direct(config(true), &root()).await.unwrap();
    assert!(s
        .schema()
        .await
        .unwrap()
        .tables
        .iter()
        .any(|(t, _)| t.ends_with("DIRECT_ROWS")));
    let schemas = s.list_children(&["db:Oracle".into()]).await.unwrap();
    assert!(schemas.iter().any(|n| n.label == "VEQSQL_DIRECT_TEST"));
    let nodes = s
        .list_children(&[
            "db:Oracle".into(),
            "schema:VEQSQL_DIRECT_TEST".into(),
            "folder:tables".into(),
            "table:DIRECT_ROWS".into(),
        ])
        .await
        .unwrap();
    assert!(nodes
        .iter()
        .any(|n| n.label == "ID" && n.pk_position == Some(1)));
    s.experimental_shutdown().await.unwrap();
}
#[tokio::test]
#[ignore = "Requires dedicated loopback Oracle and bundled direct worker"]
async fn oracle_access_sqlite_three_way_staging_join() {
    use safesql_core::federated::{StagedValue, Staging};
    use sqlx::Row;
    let dir = tempfile::tempdir_in(root().parent().unwrap()).unwrap();
    let file = dir.path().join("test.accdb");
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../samples/Access/VeqSQL_Sample.accdb"),
        &file,
    )
    .unwrap();
    let a:ConnConfig=serde_json::from_value(serde_json::json!({"id":"direct-access-fixture","name":"Access","kind":"odbc","read_only":true,"odbc_conn_str":format!("Driver={{VeqSQL Access Direct}};DBQ={{{}}};SAFESQL_MODE={{access}};",file.display())})).unwrap();
    let mut access = Session::open_direct(a, &root()).await.unwrap();
    let mut oracle = Session::open_direct(config(true), &root()).await.unwrap();
    let mut stage = Staging::new(1000, 4 * 1024 * 1024).await.unwrap();
    for n in ["Oracle", "Access", "SQLite"] {
        stage.add_source(n).await.unwrap();
    }
    oracle
        .stage_table("Oracle", "DIRECT_ROWS", &mut stage)
        .await
        .unwrap();
    access
        .stage_table("Access", "Customers", &mut stage)
        .await
        .unwrap();
    stage
        .add_table("SQLite", "selected", &["id".into()])
        .await
        .unwrap();
    stage
        .push_row("SQLite", "selected", &[StagedValue::Int(1)])
        .await
        .unwrap();
    stage.seal_table("SQLite", "selected").unwrap();
    let mut conn = stage.finish().unwrap();
    let r=sqlx::query("SELECT a.CustomerName,o.AMOUNT FROM \"Oracle\".DIRECT_ROWS o JOIN \"Access\".Customers a ON o.ID=a.CustomerID JOIN \"SQLite\".selected s ON s.id=o.ID").fetch_all(&mut conn).await.unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].get::<String, _>(1), "12345678901234567890.1234");
    oracle.experimental_shutdown().await.unwrap();
    access.experimental_shutdown().await.unwrap();
}
#[tokio::test]
#[ignore = "Requires dedicated loopback Oracle and bundled direct worker"]
async fn oracle_direct_cancel_requires_reconnect() {
    let mut s = Session::open_direct(config(true), &root()).await.unwrap();
    let flag = s.cancellation_flag().unwrap();
    let kill = s.experimental_terminator().unwrap();
    let task = tokio::spawn(async move {
        let r = query(
            &mut s,
            "SELECT SUM(SIN(LEVEL)) FROM DUAL CONNECT BY LEVEL<=1000000000",
        )
        .await;
        (s, r)
    });
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    flag.store(true, std::sync::atomic::Ordering::Release);
    match tokio::time::timeout(std::time::Duration::from_secs(10), task).await {
        Ok(v) => {
            let (mut s, r) = v.unwrap();
            assert!(r.is_err());
            assert!(s.transaction_state_uncertain());
            assert!(query(&mut s, "SELECT 1 FROM DUAL").await.is_err());
            s.experimental_discard().await.unwrap();
        }
        Err(_) => {
            kill.terminate().unwrap();
            panic!("Direct query did not honor stop within 10s");
        }
    }
}

#[tokio::test]
#[ignore = "Requires dedicated loopback Oracle and bundled direct worker"]
async fn oracle_direct_federated_insert_update_delete_stay_uncommitted() {
    let mut target = Session::open_direct(config(false), &root()).await.unwrap();

    let sqlite: ConnConfig = serde_json::from_value(
        serde_json::json!({"id":"sql-input","name":"SQLite","kind":"sqlite","database":":memory:"}),
    )
    .unwrap();
    let mut input = Session::open(sqlite).await.unwrap();
    query(
        &mut input,
        "CREATE TABLE input(id integer PRIMARY KEY,label text,city text)",
    )
    .await
    .unwrap();
    query(
        &mut input,
        "INSERT INTO input VALUES(1,'反映する値','反映する市')",
    )
    .await
    .unwrap();

    for sql in [
  "INSERT INTO \"Oracle\".DIRECT_ROWS(ID,LABEL) SELECT id+90,label FROM \"SQLite\".input",
  "UPDATE \"Oracle\".DIRECT_ROWS SET LABEL=s.label FROM \"SQLite\".input s WHERE DIRECT_ROWS.ID=s.id",
  "DELETE FROM \"Oracle\".DIRECT_ROWS WHERE ID IN(SELECT id FROM \"SQLite\".input)",
 ]{
  let r=safesql_core::federated_dml::execute(sql,&[],&mut[&mut target,&mut input],std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),100000,64*1024*1024,100000,None,None).await.unwrap_or_else(|e|panic!("{sql}: {e}"));assert_eq!(r.affected,1);assert!(target.in_transaction());target.rollback().await.unwrap();
 }
    assert_eq!(
        query(&mut target, "SELECT COUNT(*) FROM DIRECT_ROWS")
            .await
            .unwrap()
            .rows[0][0],
        Value::Text("1".into())
    );
    target.experimental_shutdown().await.unwrap();
}
