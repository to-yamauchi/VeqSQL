#![cfg(all(feature = "direct-worker", feature = "sqlite"))]
use safesql_core::{ConnConfig, Param, ParamType, Session, Value};
use std::path::PathBuf;
fn root() -> PathBuf {
    PathBuf::from(
        std::env::var_os("VEQSQL_DIRECT_TEST_ROOT").expect("Bundled Java test root required"),
    )
}
fn fixture(read_only: bool) -> (tempfile::TempDir, ConnConfig) {
    let dir = tempfile::Builder::new()
        .prefix("direct-access-")
        .tempdir_in(root().parent().unwrap())
        .unwrap();
    let path = dir.path().join("sample.accdb");
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../samples/Access/VeqSQL_Sample.accdb"),
        &path,
    )
    .unwrap();
    let cfg:ConnConfig=serde_json::from_value(serde_json::json!({"id":format!("direct-test-{}",std::process::id()),"name":"Access","kind":"odbc","read_only":read_only,"odbc_conn_str":format!("Driver={{VeqSQL Access Direct}};DBQ={{{}}};SAFESQL_MODE={{access}};",path.display())})).unwrap();
    (dir, cfg)
}
async fn query(s: &mut Session, sql: &str) -> safesql_core::Result<safesql_core::QueryResult> {
    let mut r = s.run_script(sql, &[]).await;
    assert_eq!(r.len(), 1);
    r.remove(0)
}
#[tokio::test]
#[ignore = "Requires bundled direct worker Java root"]
async fn access_direct_readonly_reads_and_does_not_change_file() {
    let (_dir, cfg) = fixture(true);
    let file = _dir.path().join("sample.accdb");
    let before = std::fs::read(&file).unwrap();
    let mut s = Session::open_direct(cfg, &root()).await.unwrap();
    assert_eq!(
        query(&mut s, "SELECT COUNT(*) FROM Customers")
            .await
            .unwrap()
            .rows[0][0],
        Value::Int(3)
    );
    assert!(query(&mut s, "DELETE FROM Customers").await.is_err());
    s.experimental_shutdown().await.unwrap();
    assert_eq!(before, std::fs::read(file).unwrap());
}
#[tokio::test]
#[ignore = "Requires bundled direct worker Java root"]
async fn access_direct_parameters_and_exact_values() {
    let (_dir, cfg) = fixture(true);
    let mut s = Session::open_direct(cfg, &root()).await.unwrap();
    let r = s
        .run_script(
            "SELECT City FROM Customers WHERE CustomerID=:id",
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
    let r = query(&mut s, "SELECT * FROM TestValues ORDER BY ID")
        .await
        .unwrap();
    assert_eq!(r.rows.len(), 3);
    assert!(!r.truncated);
    s.experimental_shutdown().await.unwrap();
}
#[tokio::test]
#[ignore = "Requires bundled direct worker Java root"]
async fn access_direct_dml_rollback_and_commit_persist() {
    let (_dir, cfg) = fixture(false);
    let mut s = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    s.begin().await.unwrap();
    assert_eq!(
        query(
            &mut s,
            "UPDATE Customers SET City='試験' WHERE CustomerID=1"
        )
        .await
        .unwrap()
        .affected,
        1
    );
    s.rollback().await.unwrap();
    assert_eq!(
        query(&mut s, "SELECT City FROM Customers WHERE CustomerID=1")
            .await
            .unwrap()
            .rows[0][0],
        Value::Text("東京都".into())
    );
    s.begin().await.unwrap();
    query(
        &mut s,
        "UPDATE Customers SET City='確定' WHERE CustomerID=1",
    )
    .await
    .unwrap();
    s.commit().await.unwrap();
    s.experimental_shutdown().await.unwrap();
    let mut fresh = Session::open_direct(cfg, &root()).await.unwrap();
    assert_eq!(
        query(&mut fresh, "SELECT City FROM Customers WHERE CustomerID=1")
            .await
            .unwrap()
            .rows[0][0],
        Value::Text("確定".into())
    );
    fresh.experimental_shutdown().await.unwrap();
}
#[tokio::test]
#[ignore = "Requires bundled direct worker Java root"]
async fn access_direct_insert_delete_and_error_rollback() {
    let (_dir, cfg) = fixture(false);
    let mut s = Session::open_direct(cfg, &root()).await.unwrap();
    s.begin().await.unwrap();
    assert_eq!(
        query(
            &mut s,
            "INSERT INTO Customers(CustomerID,CustomerName,City) VALUES(90,'架空','試験')"
        )
        .await
        .unwrap()
        .affected,
        1
    );
    assert_eq!(
        query(&mut s, "DELETE FROM Customers WHERE CustomerID=90")
            .await
            .unwrap()
            .affected,
        1
    );
    assert!(query(
        &mut s,
        "INSERT INTO Customers(CustomerID,CustomerName) VALUES(1,'重複')"
    )
    .await
    .is_err());
    assert!(s.transaction_state_uncertain());
    s.rollback().await.unwrap();
    assert!(!s.transaction_state_uncertain());
    assert_eq!(
        query(&mut s, "SELECT COUNT(*) FROM Customers")
            .await
            .unwrap()
            .rows[0][0],
        Value::Int(3)
    );
    s.experimental_shutdown().await.unwrap();
}
#[tokio::test]
#[ignore = "Requires bundled direct worker Java root"]
async fn access_direct_catalog_and_composite_keys() {
    let (_dir, cfg) = fixture(true);
    let mut s = Session::open_direct(cfg, &root()).await.unwrap();
    let schema = s.schema().await.unwrap();
    assert!(schema
        .tables
        .iter()
        .any(|(t, c)| t == "Customers" && c.iter().any(|c| c == "City")));
    let nodes = s
        .list_children(&[
            "db:Access".into(),
            "folder:tables".into(),
            "table:OrderLines".into(),
        ])
        .await
        .unwrap();
    let mut keys: Vec<_> = nodes
        .iter()
        .filter_map(|n| {
            n.pk.then_some(n.pk_position)
                .flatten()
                .map(|p| (p, n.label.as_str()))
        })
        .collect();
    keys.sort();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0].0, 1);
    assert_eq!(keys[1].0, 2);
    s.experimental_shutdown().await.unwrap();
}
#[tokio::test]
#[ignore = "Requires bundled direct worker Java root"]
async fn access_direct_staging_joins_sqlite_without_losing_rows() {
    use safesql_core::federated::Staging;
    let (_dir, cfg) = fixture(true);
    let mut s = Session::open_direct(cfg, &root()).await.unwrap();
    let mut stage = Staging::new(1000, 4 * 1024 * 1024).await.unwrap();
    stage.add_source("Access").await.unwrap();
    s.stage_table("Access", "Customers", &mut stage)
        .await
        .unwrap();
    stage.add_source("SQLite").await.unwrap();
    stage
        .add_table("SQLite", "chosen", &["ID".into()])
        .await
        .unwrap();
    stage
        .push_row(
            "SQLite",
            "chosen",
            &[safesql_core::federated::StagedValue::Int(1)],
        )
        .await
        .unwrap();
    stage.seal_table("SQLite", "chosen").unwrap();
    let mut conn = stage.finish().unwrap();
    let r = sqlx::query(
        "SELECT c.City FROM \"Access\".Customers c JOIN \"SQLite\".chosen x ON c.CustomerID=x.ID",
    )
    .fetch_all(&mut conn)
    .await
    .unwrap();
    use sqlx::Row;
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].get::<String, _>(0), "東京都");
    s.experimental_shutdown().await.unwrap();
}
#[tokio::test]
#[ignore = "Requires bundled direct worker Java root"]
async fn access_direct_force_termination_requires_reconnect() {
    let (_dir, cfg) = fixture(true);
    let mut s = Session::open_direct(cfg, &root()).await.unwrap();
    s.experimental_terminator().unwrap().terminate().unwrap();
    assert!(query(&mut s, "SELECT COUNT(*) FROM Customers")
        .await
        .is_err());
    assert!(s.transaction_state_uncertain());
}

#[tokio::test]
#[ignore = "Requires bundled direct worker Java root"]
async fn access_direct_federated_insert_update_delete_stay_uncommitted() {
    let (_dir, cfg) = fixture(false);
    let mut target = Session::open_direct(cfg, &root()).await.unwrap();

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

    query(
        &mut target,
        "INSERT INTO Customers(CustomerID,CustomerName,City) VALUES(90,'削除用','試験')",
    )
    .await
    .unwrap();
    for sql in [
  "INSERT INTO \"Access\".Customers(CustomerID,CustomerName,City) SELECT id+90,label,city FROM \"SQLite\".input",
  "UPDATE \"Access\".Customers SET City=s.city FROM \"SQLite\".input s WHERE Customers.CustomerID=s.id",
  "DELETE FROM \"Access\".Customers WHERE CustomerID IN(SELECT id+89 FROM \"SQLite\".input)",
 ]{
  let r=safesql_core::federated_dml::execute(sql,&[],&mut[&mut target,&mut input],std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),100000,64*1024*1024,100000,None,None).await.unwrap_or_else(|e|panic!("{sql}: {e}"));assert_eq!(r.affected,1);assert!(target.in_transaction());target.rollback().await.unwrap();
 }
    query(&mut target, "DELETE FROM Customers WHERE CustomerID=90")
        .await
        .unwrap();
    assert_eq!(
        query(&mut target, "SELECT COUNT(*) FROM Customers")
            .await
            .unwrap()
            .rows[0][0],
        Value::Int(3)
    );
    target.experimental_shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "Requires bundled direct worker Java root and disposable Access copy"]
async fn access_direct_review_rejects_committed_peer_change() {
    use safesql_core::write_review::Preview;
    use std::{future::Future, pin::Pin, sync::Arc};
    let (_dir, cfg) = fixture(false);
    let mut session = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    let peer = Arc::new(tokio::sync::Mutex::new(
        Session::open_direct(cfg.clone(), &root()).await.expect("peer connection required for conflict test"),
    ));
    let peer_clone = peer.clone();
    let peer_error = Arc::new(std::sync::Mutex::new(None::<String>));
    let error_out = peer_error.clone();
    let mut approve = move |preview: Preview| {
        assert!(!preview.unverified, "expected a row review");
        let peer = peer_clone.clone(); let error_out = error_out.clone();
        Box::pin(async move {
            let mut other = peer.lock().await;
            other.begin().await.unwrap();
            query(&mut other, "UPDATE Customers SET City='peer-change' WHERE CustomerID=1").await.unwrap();
            match other.commit().await {
                Ok(()) => true,
                Err(error) => { *error_out.lock().unwrap() = Some(error.to_string()); false }
            }
        }) as Pin<Box<dyn Future<Output=bool>+Send>>
    };
    let result = session.run_script_with_write_review("UPDATE Customers SET City='overwritten' WHERE CustomerID=1", &[], None, &mut approve).await;
    let rejected = result.first().is_some_and(|value| value.is_err());
    if session.in_transaction() && !session.transaction_state_uncertain() { let _=session.rollback().await; }
    session.experimental_shutdown().await.unwrap();
    let _ = peer.lock().await.experimental_shutdown().await;
    let mut fresh=Session::open_direct(cfg, &root()).await.unwrap();
    let observed=query(&mut fresh,"SELECT City FROM Customers WHERE CustomerID=1").await.unwrap().rows;
    fresh.experimental_shutdown().await.unwrap();
    assert!(rejected, "stale Access review was accepted: {result:?}");
    let failure = peer_error.lock().unwrap().clone();
    assert!(failure.is_none(), "peer commit must succeed to test stale review: {failure:?}");
    assert_eq!(observed,vec![vec![Value::Text("peer-change".into())]], "peer change was lost");
}

#[tokio::test]
#[ignore = "Requires bundled direct worker Java root and disposable Access copy"]
async fn access_direct_two_sessions_can_commit_when_other_only_reads() {
    let (_dir, cfg) = fixture(false);
    let mut read_cfg = cfg.clone();
    read_cfg.read_only = true;
    let mut reader = Session::open_direct(read_cfg, &root()).await.unwrap();
    let mut writer = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap();
    writer.begin().await.unwrap();
    query(&mut writer, "UPDATE Customers SET City='peer-change' WHERE CustomerID=1").await.unwrap();
    let committed = writer.commit().await;
    let _ = writer.experimental_shutdown().await;
    let _ = reader.experimental_shutdown().await;
    let mut fresh=Session::open_direct(cfg, &root()).await.unwrap();
    let observed=query(&mut fresh,"SELECT City FROM Customers WHERE CustomerID=1").await.unwrap().rows;
    fresh.experimental_shutdown().await.unwrap();
    assert!(committed.is_ok(), "peer commit failed after another session only read: {committed:?}; observed {observed:?}");
    assert_eq!(observed,vec![vec![Value::Text("peer-change".into())]]);
}

#[tokio::test]
#[ignore = "Requires bundled direct worker Java root and disposable Access copy"]
async fn access_direct_second_writer_is_rejected_before_sql_and_can_connect_after_release() {
    let (_dir, cfg) = fixture(false);
    let mut first = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    query(&mut first, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap();
    let error = match Session::open_direct(cfg.clone(), &root()).await {
        Ok(_) => panic!("second writable worker must not silently downgrade"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("書き込み接続で使用中"), "expected a useful connection reason: {error}");
    assert!(!error.contains(_dir.path().to_string_lossy().as_ref()), "error must not disclose file path");
    first.experimental_shutdown().await.unwrap();
    let mut second = Session::open_direct(cfg, &root()).await.unwrap();
    second.begin().await.unwrap();
    query(&mut second, "UPDATE Customers SET City='after-release' WHERE CustomerID=1").await.unwrap();
    second.commit().await.unwrap();
    assert_eq!(query(&mut second, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap().rows, vec![vec![Value::Text("after-release".into())]]);
    second.experimental_shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "Requires bundled direct worker Java root and disposable Access path"]
async fn access_direct_missing_file_does_not_report_writer_conflict() {
    let (dir, mut cfg) = fixture(false);
    let missing = dir.path().join("does-not-exist.accdb");
    cfg.odbc_conn_str = format!("Driver={{VeqSQL Access Direct}};DBQ={{{}}};SAFESQL_MODE={{access}};", missing.display());
    let error = match Session::open_direct(cfg, &root()).await {
        Ok(_) => panic!("missing Access file must not be created"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("既存のAccessファイル"), "unexpected error: {error}");
    assert!(!error.contains("書き込み接続で使用中"), "missing file must not be reported as a conflict");
    assert!(!missing.exists());
}

#[tokio::test]
#[ignore = "Requires bundled direct worker Java root and disposable Access copy"]
async fn access_direct_readonly_session_sees_other_session_commit() {
    let (_dir, cfg) = fixture(false);
    let mut writer = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    let mut read_cfg = cfg.clone(); read_cfg.read_only = true;
    let mut reader = Session::open_direct(read_cfg, &root()).await.unwrap();
    assert_eq!(query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap().rows, vec![vec![Value::Text("\u{6771}\u{4eac}\u{90fd}".into())]]);
    writer.begin().await.unwrap();
    query(&mut writer, "UPDATE Customers SET City='new-city' WHERE CustomerID=1").await.unwrap();
    let commit = writer.commit().await;
    let observed = query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await;
    let _=reader.experimental_shutdown().await; let _=writer.experimental_shutdown().await;
    assert!(commit.is_ok(), "writer commit failed: {commit:?}");
    assert_eq!(observed.unwrap().rows, vec![vec![Value::Text("new-city".into())]], "reader must not silently return stale data");
}

#[tokio::test]
#[ignore = "Requires bundled direct worker Java root and disposable Access copy"]
async fn access_direct_readonly_session_sees_other_session_commit_after_delay() {
    let (_dir, cfg) = fixture(false);
    let mut writer = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    let mut read_cfg = cfg.clone(); read_cfg.read_only = true;
    let mut reader = Session::open_direct(read_cfg, &root()).await.unwrap();
    assert_eq!(query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap().rows, vec![vec![Value::Text("\u{6771}\u{4eac}\u{90fd}".into())]]);
    tokio::time::sleep(std::time::Duration::from_millis(2200)).await;
    writer.begin().await.unwrap();
    query(&mut writer, "UPDATE Customers SET City='new-city' WHERE CustomerID=1").await.unwrap();
    let commit = writer.commit().await;
    let observed = query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await;
    let _=reader.experimental_shutdown().await; let _=writer.experimental_shutdown().await;
    assert!(commit.is_ok(), "writer commit failed: {commit:?}");
    assert_eq!(observed.unwrap().rows, vec![vec![Value::Text("new-city".into())]], "reader must not silently return stale data");
}

#[tokio::test]
#[ignore = "Requires bundled direct worker and disposable large Access fixture"]
async fn access_direct_readonly_benchmark_repeated_count() {
    let (_dir, cfg) = fixture(true);
    let supplied = PathBuf::from(std::env::var_os("VEQSQL_ACCESS_BENCH_SAMPLE").expect("benchmark sample required"));
    std::fs::copy(supplied, _dir.path().join("sample.accdb")).unwrap();
    let start=std::time::Instant::now();
    let mut session=Session::open_direct(cfg,&root()).await.unwrap();
    eprintln!("ACCESS_BENCH open_ms={}",start.elapsed().as_millis());
    for index in 0..3 {
        let started=std::time::Instant::now();
        let result=query(&mut session,"SELECT COUNT(*) FROM vqs_order").await.unwrap();
        assert_eq!(result.rows,vec![vec![Value::Int(100000)]]);
        eprintln!("ACCESS_BENCH query_{index}_ms={}",started.elapsed().as_millis());
    }
    session.experimental_shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "Requires instrumented fingerprint worker, marker and disposable large Access fixture"]
async fn access_direct_prototype_fingerprint_can_be_cancelled() {
    use std::sync::atomic::Ordering;
    let (dir, cfg) = fixture(true);
    let supplied = PathBuf::from(std::env::var_os("VEQSQL_ACCESS_BENCH_SAMPLE").expect("benchmark sample required"));
    let marker = PathBuf::from(std::env::var_os("VEQSQL_ACCESS_FINGERPRINT_MARKER").expect("fresh marker required"));
    assert!(!marker.exists(), "use a fresh marker path");
    std::fs::copy(supplied, dir.path().join("sample.accdb")).unwrap();
    let mut session = Session::open_direct(cfg, &root()).await.unwrap();
    let cancel = session.cancellation_flag().expect("direct worker cancellation flag");
    let task = tokio::spawn(async move {
        let result = query(&mut session, "SELECT COUNT(*) FROM vqs_order").await;
        (result, session.transaction_state_uncertain())
    });
    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        while !marker.exists() { tokio::time::sleep(std::time::Duration::from_millis(10)).await; }
    }).await.expect("worker did not reach fingerprint hook");
    cancel.store(true, Ordering::Release);
    let (result, uncertain) = tokio::time::timeout(std::time::Duration::from_secs(8), task).await.expect("cancellation did not return").unwrap();
    assert!(result.is_err(), "cancelled fingerprint query returned success: {result:?}");
    assert!(uncertain, "worker state must be treated as uncertain after cancellation");
}

#[tokio::test]
#[ignore = "Requires bundled direct worker Java root and disposable Access copy"]
async fn access_direct_readonly_detects_change_when_timestamp_is_restored() {
    let (_dir, cfg) = fixture(false);
    let mut writer = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    let mut read_cfg = cfg.clone(); read_cfg.read_only = true;
    let mut reader = Session::open_direct(read_cfg, &root()).await.unwrap();
    assert_eq!(query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap().rows, vec![vec![Value::Text("\u{6771}\u{4eac}\u{90fd}".into())]]);
    let modified = std::fs::metadata(_dir.path().join("sample.accdb")).unwrap().modified().unwrap();
    writer.begin().await.unwrap();
    query(&mut writer, "UPDATE Customers SET City='new-city' WHERE CustomerID=1").await.unwrap();
    let commit = writer.commit().await;
    std::fs::OpenOptions::new().write(true).open(_dir.path().join("sample.accdb")).unwrap().set_modified(modified).unwrap();
    let observed = query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await;
    let _=reader.experimental_shutdown().await; let _=writer.experimental_shutdown().await;
    assert!(commit.is_ok(), "writer commit failed: {commit:?}");
    assert_eq!(observed.unwrap().rows, vec![vec![Value::Text("new-city".into())]], "reader must not silently return stale data");
}

#[tokio::test]
#[ignore = "Requires bundled direct worker Java root and disposable Access copy"]
async fn access_direct_readonly_transaction_prototype_detects_peer_commit() {
    let (_dir, cfg) = fixture(false);
    let mut writer = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    let mut read_cfg = cfg.clone();
    read_cfg.read_only = true;
    let mut reader = Session::open_direct(read_cfg, &root()).await.unwrap();
    reader.begin().await.unwrap();
    query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap();
    writer.begin().await.unwrap();
    query(&mut writer, "UPDATE Customers SET City='peer-change' WHERE CustomerID=1").await.unwrap();
    writer.commit().await.unwrap();
    let observed = query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await;
    let rollback = reader.rollback().await;
    let _ = reader.experimental_shutdown().await;
    let _ = writer.experimental_shutdown().await;
    // This tests the prototype's conservative rejection policy, not a general
    // transaction isolation requirement: a stable snapshot may also be valid.
    assert!(observed.is_err(), "prototype did not reject an external change: {observed:?}");
    assert!(rollback.is_ok(), "read transaction was lost after peer commit: {rollback:?}; read: {observed:?}");
}

#[tokio::test]
#[ignore = "Requires instrumented prototype worker and VEQSQL_ACCESS_OPEN_MARKER"]
async fn access_direct_prototype_open_race_does_not_return_stale() {
    let (_dir, cfg) = fixture(false);
    let marker = PathBuf::from(std::env::var_os("VEQSQL_ACCESS_OPEN_MARKER").unwrap());
    assert!(!marker.exists(), "use a fresh marker path");
    let mut writer = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    let mut read_cfg = cfg; read_cfg.read_only = true;
    let root = root();
    let opening = tokio::spawn(async move { Session::open_direct(read_cfg, &root).await });
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while !marker.exists() { tokio::time::sleep(std::time::Duration::from_millis(20)).await; }
    }).await.expect("instrumented reader did not reach open hook");
    writer.begin().await.unwrap();
    query(&mut writer, "UPDATE Customers SET City='during-open' WHERE CustomerID=1").await.unwrap();
    writer.commit().await.unwrap();
    let opened = opening.await.unwrap();
    let observed = match opened {
        Ok(mut reader) => {
            let result = query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await;
            let _ = reader.experimental_shutdown().await;
            Some(result)
        }
        Err(_) => None, // Rejecting a connection changed during open is safe.
    };
    let _ = writer.experimental_shutdown().await;
    if let Some(result) = observed {
        assert_eq!(result.unwrap().rows, vec![vec![Value::Text("during-open".into())]], "opening across a peer commit must not return stale data");
    }
}

#[tokio::test]
#[ignore = "Requires instrumented prototype worker and VEQSQL_ACCESS_QUERY_MARKER"]
async fn access_direct_prototype_query_race_rejects_old_result() {
    let (_dir, cfg) = fixture(false);
    let marker = PathBuf::from(std::env::var_os("VEQSQL_ACCESS_QUERY_MARKER").unwrap());
    assert!(!marker.exists(), "use a fresh marker path");
    let mut writer = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    let mut read_cfg = cfg; read_cfg.read_only = true;
    let mut reader = Session::open_direct(read_cfg.clone(), &root()).await.unwrap();
    let reading = tokio::spawn(async move {
        let result = query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await;
        let next = query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await;
        let _ = reader.experimental_shutdown().await;
        (result, next)
    });
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while !marker.exists() { tokio::time::sleep(std::time::Duration::from_millis(20)).await; }
    }).await.expect("instrumented reader did not reach query hook");
    writer.begin().await.unwrap();
    query(&mut writer, "UPDATE Customers SET City='during-query' WHERE CustomerID=1").await.unwrap();
    writer.commit().await.unwrap();
    let (result, next) = reading.await.unwrap();
    assert!(result.is_err(), "prototype returned a result after the underlying file changed: {result:?}");
    assert!(next.is_err(), "prototype reused a connection with uncertain state: {next:?}");
    let _ = writer.experimental_shutdown().await;
    let mut fresh = Session::open_direct(read_cfg, &root()).await.unwrap();
    let after = query(&mut fresh, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap();
    assert_eq!(after.rows, vec![vec![Value::Text("during-query".into())]]);
    fresh.experimental_shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "Requires instrumented direct worker and VEQSQL_ACCESS_QUERY_MARKER"]
async fn access_direct_staging_discards_rows_if_file_changes_during_read() {
    use safesql_core::federated::Staging;
    let (_dir, cfg) = fixture(false);
    let marker = PathBuf::from(std::env::var_os("VEQSQL_ACCESS_QUERY_MARKER").unwrap());
    assert!(!marker.exists(), "use a fresh marker path");
    let mut writer = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    let mut read_cfg = cfg; read_cfg.read_only = true;
    let mut reader = Session::open_direct(read_cfg, &root()).await.unwrap();
    let staging = tokio::spawn(async move {
        let mut stage = Staging::new(1000, 4 * 1024 * 1024).await.unwrap();
        stage.add_source("Access").await.unwrap();
        let result = reader.stage_table("Access", "Customers", &mut stage).await;
        let uncertain = reader.transaction_state_uncertain();
        let _ = reader.experimental_shutdown().await;
        (result, uncertain, stage)
    });
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while !marker.exists() { tokio::time::sleep(std::time::Duration::from_millis(20)).await; }
    }).await.expect("instrumented worker did not reach staging hook");
    writer.begin().await.unwrap();
    query(&mut writer, "UPDATE Customers SET City='during-stage' WHERE CustomerID=1").await.unwrap();
    writer.commit().await.unwrap();
    let (result, uncertain, stage) = staging.await.unwrap();
    let _ = writer.experimental_shutdown().await;
    assert!(result.is_err(), "stale staging must not succeed");
    assert!(uncertain, "connection state should be unknown after the change");
    assert!(stage.finish().is_err(), "partial rows must not become a usable staging database");
}

#[cfg(target_os = "windows")]
#[tokio::test]
#[ignore = "Requires Access ODBC x64, bundled direct worker and disposable Access copy"]
async fn access_direct_readonly_sees_access_odbc_commit() {
    let (dir, cfg) = fixture(true);
    let mut reader = Session::open_direct(cfg, &root()).await.unwrap();
    query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap();
    let script = r#"
$ErrorActionPreference = 'Stop'
$db = [System.Data.Odbc.OdbcConnection]::new('Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=' + $env:VEQSQL_ODBC_FIXTURE + ';')
try {
  $db.Open()
  $cmd = $db.CreateCommand()
  $cmd.CommandText = "UPDATE Customers SET City='odbc-change' WHERE CustomerID=1"
  if ($cmd.ExecuteNonQuery() -ne 1) { throw 'Unexpected affected rows' }
} finally { $db.Dispose() }
"#;
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("VEQSQL_ODBC_FIXTURE", dir.path().join("sample.accdb"))
        .output().unwrap();
    assert!(output.status.success(), "ODBC fixture update failed: {}", String::from_utf8_lossy(&output.stderr));
    let result = query(&mut reader, "SELECT City FROM Customers WHERE CustomerID=1").await;
    let _ = reader.experimental_shutdown().await;
    assert_eq!(result.unwrap().rows, vec![vec![Value::Text("odbc-change".into())]], "Direct reader returned stale data after ODBC commit");
}

#[cfg(target_os = "windows")]
#[tokio::test]
#[ignore = "Requires Access ODBC x64, bundled direct worker and disposable Access copy"]
async fn access_direct_writer_and_access_odbc_do_not_lose_updates() {
    let (dir, cfg) = fixture(false);
    let mut direct = Session::open_direct(cfg.clone(), &root()).await.unwrap();
    query(&mut direct, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap();
    let script = r#"
$ErrorActionPreference = 'Stop'
$db = [System.Data.Odbc.OdbcConnection]::new('Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=' + $env:VEQSQL_ODBC_FIXTURE + ';')
try {
  $db.Open()
  $cmd = $db.CreateCommand()
  $cmd.CommandText = "UPDATE Customers SET City='odbc-peer' WHERE CustomerID=1"
  if ($cmd.ExecuteNonQuery() -ne 1) { throw 'Unexpected affected rows' }
} finally { $db.Dispose() }
"#;
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("VEQSQL_ODBC_FIXTURE", dir.path().join("sample.accdb"))
        .output().unwrap();
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("ERROR [08004]"), "unexpected ODBC failure: {stderr}");
        direct.experimental_shutdown().await.unwrap();
        let retry = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("VEQSQL_ODBC_FIXTURE", dir.path().join("sample.accdb"))
            .output().unwrap();
        assert!(retry.status.success(), "ODBC update failed after Direct disconnect: {}", String::from_utf8_lossy(&retry.stderr));
        let mut verify = Session::open_direct(cfg, &root()).await.unwrap();
        let actual = query(&mut verify, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap();
        assert_eq!(actual.rows, vec![vec![Value::Text("odbc-peer".into())]]);
        verify.experimental_shutdown().await.unwrap();
        return;
    }
    let visible = query(&mut direct, "SELECT City FROM Customers WHERE CustomerID=1").await.unwrap();
    let _ = direct.experimental_shutdown().await;
    assert_eq!(visible.rows, vec![vec![Value::Text("odbc-peer".into())]], "Direct writable connection returned stale data after ODBC update");
}

