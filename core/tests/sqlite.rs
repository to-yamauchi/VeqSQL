//! SQLiteドライバーの受け入れテスト。
//!
//! ドライバー実装後に各テストの `#[ignore]` を外し、すべて通すこと。
//! （docs/specs/01-driver-sqlite.md）
use safesql_core::{ConnConfig, DbKind, Error, Param, ParamType, Session, Value};

fn cfg(read_only: bool) -> ConnConfig {
    ConnConfig {
        id: "t".into(),
        name: "test".into(),
        kind: DbKind::Sqlite,
        host: String::new(),
        port: None,
        database: ":memory:".into(),
        user: String::new(),
        odbc_conn_str: String::new(),
        read_only,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
    }
}

async fn setup() -> Session {
    let mut s = Session::open(cfg(false)).await.expect("接続できること");
    for r in s
        .run_script(
            "create table t(id integer primary key, name text, price real, memo text, bin blob);\
             insert into t values (1,'a',1.5,null,x'0102'),(2,'b',2.5,'m',null);",
            &[],
        )
        .await
    {
        r.expect("準備SQLが通ること");
    }
    s
}

#[tokio::test]
async fn binds_explicit_integer32_without_changing_integer64() {
    let mut session = Session::open(cfg(false)).await.unwrap();
    for (ty, text, expected) in [(ParamType::Int32, "2147483647", 2147483647_i64), (ParamType::Int, "2147483648", 2147483648_i64)] {
        let p = [Param { name: "value".into(), ty, value: Some(text.into()) }];
        let result = session.run_script("SELECT :value", &p).await.remove(0).unwrap();
        assert_eq!(result.rows, vec![vec![Value::Int(expected)]]);
    }
}

#[tokio::test]
async fn signed_zero_sql_results_compare_as_the_same_key() {
    let mut session = Session::open(cfg(false)).await.unwrap();
    let before = session
        .run_script("SELECT -0.0 AS id, 'before' AS value", &[])
        .await
        .remove(0)
        .unwrap();
    let after = session
        .run_script("SELECT 0.0 AS id, 'after' AS value", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(
        matches!(&before.rows[0][0], Value::Float(value) if *value == 0.0 && value.is_sign_negative())
    );
    assert!(
        matches!(&after.rows[0][0], Value::Float(value) if *value == 0.0 && value.is_sign_positive())
    );
    let compared = safesql_core::comparison::compare(&before, &after, &[0]).unwrap();
    assert_eq!(compared.before[0].counterpart, Some(0));
    assert_eq!(compared.before[0].changed, [false, true]);
    let pair = safesql_core::excel::EvidencePair {
        title: "signed zero".into(),
        before,
        after,
        keys: vec![0],
    };
    assert!(!safesql_core::excel::evidence_to_xlsx_bytes(&[pair], true)
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn federation_stages_existing_sessions_without_clipping_or_losing_transaction() {
    use safesql_core::federated::Staging;
    use sqlx::Row;
    let mut a = Session::open(cfg(false)).await.unwrap();
    let mut b = Session::open(cfg(false)).await.unwrap();
    for (session, sql) in [
        (&mut a, "CREATE TABLE \"u\"\"sers\" (id INTEGER, text_value TEXT, data BLOB); INSERT INTO \"u\"\"sers\" VALUES (9007199254740993, printf('%.*c', 100001, 'x'), x'00ff');"),
        (&mut b, "CREATE TABLE staff (id INTEGER, name TEXT); INSERT INTO staff VALUES (9007199254740993, '山田');"),
    ] {
        for result in session.run_script(sql, &[]).await { result.unwrap(); }
    }
    a.begin().await.unwrap();
    a.run_script(
        "UPDATE \"u\"\"sers\" SET text_value = text_value || '未確定'",
        &[],
    )
    .await
    .remove(0)
    .unwrap();
    let mut stage = Staging::new(100, 2_000_000).await.unwrap();
    stage.add_source("営業DB").await.unwrap();
    stage.add_source("人事DB").await.unwrap();
    a.stage_table("営業DB", "u\"sers", &mut stage)
        .await
        .unwrap();
    b.stage_table("人事DB", "staff", &mut stage).await.unwrap();
    assert!(a.in_transaction());
    let mut db = stage.finish().unwrap();
    let row = sqlx::query("SELECT a.id, a.text_value, a.data, b.name FROM \"営業DB\".\"u\"\"sers\" a JOIN \"人事DB\".staff b ON a.id=b.id").fetch_one(&mut db).await.unwrap();
    assert_eq!(row.get::<i64, _>(0), 9_007_199_254_740_993);
    let text: String = row.get(1);
    assert_eq!(text.chars().count(), 100004);
    assert!(text.ends_with("未確定"));
    assert_eq!(row.get::<Vec<u8>, _>(2), [0, 255]);
    assert_eq!(row.get::<String, _>(3), "山田");
    a.rollback().await.unwrap();
}

#[tokio::test]
async fn federation_failed_source_cannot_publish_partial_staging() {
    use safesql_core::federated::Staging;
    let mut session = setup().await;
    let mut stage = Staging::new(100, 100_000).await.unwrap();
    stage.add_source("A").await.unwrap();
    session.stage_table("A", "t", &mut stage).await.unwrap();
    assert!(session
        .stage_table("A", "missing", &mut stage)
        .await
        .is_err());
    assert!(stage.finish().is_err());
    let mut limited = Staging::new(1, 100_000).await.unwrap();
    limited.add_source("A").await.unwrap();
    assert!(session.stage_table("A", "t", &mut limited).await.is_err());
    assert!(limited.finish().is_err());
    let mut cancelled = Staging::new(100, 100_000).await.unwrap();
    cancelled.add_source("A").await.unwrap();
    session
        .cancellation_flag()
        .unwrap()
        .store(true, std::sync::atomic::Ordering::Release);
    assert!(session.stage_table("A", "t", &mut cancelled).await.is_err());
    assert!(cancelled.finish().is_err());
    session
        .cancellation_flag()
        .unwrap()
        .store(false, std::sync::atomic::Ordering::Release);
    assert!(session.run_script("SELECT 1", &[]).await.remove(0).is_ok());
}

#[tokio::test]
async fn federation_two_file_databases_build_join_indexes_and_query() {
    use safesql_core::federated::Staging;
    use sqlx::Row;
    let dir = tempfile::tempdir().unwrap();
    let paths = [dir.path().join("営業.db"), dir.path().join("人事.db")];
    for path in &paths {
        std::fs::File::create(path).unwrap();
    }
    let mut ca = cfg(false);
    ca.name = "営業DB".into();
    ca.database = paths[0].to_string_lossy().into_owned();
    let mut cb = cfg(false);
    cb.name = "人事DB".into();
    cb.database = paths[1].to_string_lossy().into_owned();
    let mut a = Session::open(ca).await.unwrap();
    let mut b = Session::open(cb).await.unwrap();
    for (session, script) in [(&mut a, "CREATE TABLE users(id INTEGER, name TEXT); INSERT INTO users VALUES(1,'山田'),(2,'佐藤')"), (&mut b, "CREATE TABLE staff(id INTEGER, dept TEXT); INSERT INTO staff VALUES(1,'営業'),(3,'総務')")] {
        for result in session.run_script(script, &[]).await { result.unwrap(); }
    }
    let sql = "SELECT a.name,b.dept FROM \"営業DB\".users a JOIN \"人事DB\".staff b ON a.id=b.id";
    let mut stage = Staging::new(100, 100_000).await.unwrap();
    stage.add_source("営業DB").await.unwrap();
    stage.add_source("人事DB").await.unwrap();
    a.stage_table("営業DB", "users", &mut stage).await.unwrap();
    b.stage_table("人事DB", "staff", &mut stage).await.unwrap();
    assert_eq!(stage.add_join_indexes(sql).await.unwrap().len(), 2);
    let mut db = stage.finish().unwrap();
    let rows = sqlx::query(sql).fetch_all(&mut db).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get::<String, _>(0), "山田");
    assert_eq!(rows[0].get::<String, _>(1), "営業");
    let index_rows = sqlx::query("PRAGMA \"営業DB\".index_list('users')")
        .fetch_all(&mut db)
        .await
        .unwrap();
    assert_eq!(index_rows.len(), 1);

    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let result = safesql_core::federated::execute(
        "SELECT a.name,b.dept FROM \"営業DB\".users a JOIN \"人事DB\".staff b ON a.id=b.id WHERE a.id=:id",
        &[Param { name: "id".into(), ty: ParamType::Int, value: Some("1".into()) }],
        &mut [&mut a, &mut b], cancel.clone(), 100, 100_000, 100,
    ).await.unwrap();
    assert_eq!(
        result.rows,
        vec![vec![Value::Text("山田".into()), Value::Text("営業".into())]]
    );
    assert!(result.warnings.is_empty());
    let error = safesql_core::federated::execute(
        sql,
        &[],
        &mut [&mut a],
        cancel.clone(),
        100,
        100_000,
        100,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, Error::Config(_)));
    cancel.store(true, std::sync::atomic::Ordering::Release);
    assert!(matches!(
        safesql_core::federated::execute(
            sql,
            &[],
            &mut [&mut a, &mut b],
            cancel,
            100,
            100_000,
            100
        )
        .await,
        Err(Error::Cancelled)
    ));
}

#[tokio::test]
async fn federation_cancel_during_import_preserves_source_session_and_transaction() {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        time::Duration,
    };
    let mut config = cfg(false);
    config.name = "A".into();
    let mut session = Session::open(config).await.unwrap();
    for result in session.run_script("CREATE TABLE base(n INTEGER); WITH RECURSIVE x(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM x WHERE n<100000) INSERT INTO base SELECT n FROM x", &[]).await { result.unwrap(); }
    session.begin().await.unwrap();
    session
        .run_script("INSERT INTO base VALUES (100001)", &[])
        .await
        .remove(0)
        .unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let stop = flag.clone();
    let activity = Arc::new(safesql_core::federated::FederatedActivity::default());
    let watcher = activity.clone();
    let worker = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let current = loop {
            if let Some(current) = watcher.current() {
                break current;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "取込元を確認できません"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        stop.store(true, Ordering::Release);
        current
    });
    let result = safesql_core::federated::execute_with_activity(
        "SELECT * FROM A.base",
        &[],
        &mut [&mut session],
        flag.clone(),
        2_000_000,
        500_000_000,
        100,
        None,
        Some(activity.clone()),
    )
    .await;
    let source = worker.join().unwrap();
    assert_eq!(source.0, 0);
    assert!(activity.current().is_none());
    assert!(activity
        .with_source(source.0, source.1, || panic!(
            "終了済みの取込元を操作してはいけません"
        ))
        .is_none());
    assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    assert!(session.in_transaction());
    let next = session
        .run_script("SELECT COUNT(*) FROM base", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(next.rows[0][0], Value::Int(100001));
    assert!(flag.load(Ordering::Acquire));
    session.rollback().await.unwrap();
}

#[tokio::test]
async fn federation_sqlite_column_affinities_match_source_comparisons() {
    use std::sync::{atomic::AtomicBool, Arc};
    let mut config = cfg(false);
    config.name = "A".into();
    let mut session = Session::open(config).await.unwrap();
    for result in session.run_script("CREATE TABLE affinity (t VARCHAR(10), n NUMERIC, r REAL, b BLOB); INSERT INTO affinity VALUES ('1', 1, 1, '1')", &[]).await { result.unwrap(); }
    let source = session
        .run_script("SELECT t=1, n='1', r='1', b=1 FROM affinity", &[])
        .await
        .remove(0)
        .unwrap();
    let result = safesql_core::federated::execute(
        "SELECT a.t=1, a.n='1', a.r='1', a.b=1 FROM A.affinity a",
        &[],
        &mut [&mut session],
        Arc::new(AtomicBool::new(false)),
        100,
        100_000,
        100,
    )
    .await
    .unwrap();
    assert_eq!(
        source.rows,
        vec![vec![
            Value::Int(1),
            Value::Int(1),
            Value::Int(1),
            Value::Int(0)
        ]]
    );
    assert_eq!(result.rows, source.rows);

    for r in session
        .run_script(
            "CREATE TABLE strict_types(v ANY) STRICT; INSERT INTO strict_types VALUES ('1')",
            &[],
        )
        .await
    {
        r.unwrap();
    }
    let strict = safesql_core::federated::execute(
        "SELECT typeof(v), v=1, v='1' FROM A.STRICT_TYPES",
        &[],
        &mut [&mut session],
        Arc::new(AtomicBool::new(false)),
        100,
        100_000,
        100,
    )
    .await
    .unwrap();
    assert_eq!(
        strict.rows,
        vec![vec![
            Value::Text("text".into()),
            Value::Int(0),
            Value::Int(1)
        ]]
    );
}

#[tokio::test]
async fn federation_preserves_rowid_and_without_rowid_tables() {
    use std::sync::{atomic::AtomicBool, Arc};
    let mut config = cfg(false);
    config.name = "A".into();
    let mut session = Session::open(config).await.unwrap();
    for result in session.run_script("CREATE TABLE gaps(v TEXT); INSERT INTO gaps(rowid,v) VALUES (-5,'a'),(42,'b'); CREATE TABLE shadow(rowid TEXT, v TEXT); INSERT INTO shadow(_rowid_,rowid,v) VALUES (77,'visible','z'); CREATE TABLE noid(k TEXT COLLATE NOCASE, n INTEGER, PRIMARY KEY (k COLLATE BINARY DESC,n)) WITHOUT ROWID; INSERT INTO noid VALUES('x',1),('X',2)", &[]).await { result.unwrap(); }
    let flag = Arc::new(AtomicBool::new(false));
    let original = session
        .run_script("SELECT rowid,v FROM gaps ORDER BY rowid", &[])
        .await
        .remove(0)
        .unwrap();
    let copied = safesql_core::federated::execute(
        "SELECT rowid,v FROM A.gaps ORDER BY rowid",
        &[],
        &mut [&mut session],
        flag.clone(),
        100,
        100_000,
        100,
    )
    .await
    .unwrap();
    assert_eq!(copied.rows, original.rows);
    let shadowed = safesql_core::federated::execute(
        "SELECT rowid,_rowid_,oid FROM A.shadow",
        &[],
        &mut [&mut session],
        flag.clone(),
        100,
        100_000,
        100,
    )
    .await
    .unwrap();
    assert_eq!(
        shadowed.rows,
        vec![vec![
            Value::Text("visible".into()),
            Value::Int(77),
            Value::Int(77)
        ]]
    );
    let original = session
        .run_script("SELECT k,n FROM noid ORDER BY k COLLATE BINARY,n", &[])
        .await
        .remove(0)
        .unwrap();
    let copied = safesql_core::federated::execute(
        "SELECT k,n FROM A.noid ORDER BY k COLLATE BINARY,n",
        &[],
        &mut [&mut session],
        flag.clone(),
        100,
        100_000,
        100,
    )
    .await
    .unwrap();
    assert_eq!(copied.rows, original.rows);
    assert!(safesql_core::federated::execute(
        "SELECT rowid FROM A.noid",
        &[],
        &mut [&mut session],
        flag,
        100,
        100_000,
        100
    )
    .await
    .is_err());
}

#[tokio::test]
async fn federation_preserves_builtin_collations_and_rejects_views() {
    use std::sync::{atomic::AtomicBool, Arc};
    let mut config = cfg(false);
    config.name = "A".into();
    let mut session = Session::open(config).await.unwrap();
    for result in session.run_script("CREATE TABLE coll (a TEXT COLLATE NOCASE, b TEXT COLLATE RTRIM, c TEXT CHECK(c COLLATE NOCASE <> 'x'), \"collate\" TEXT DEFAULT 'COLLATE NOCASE'); INSERT INTO coll(a,b,c) VALUES ('abc','x  ','y'); CREATE VIEW sample_view AS SELECT a FROM coll", &[]).await { result.unwrap(); }
    let original = session
        .run_script("SELECT a='ABC', b='x', c='Y' FROM coll", &[])
        .await
        .remove(0)
        .unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let copied = safesql_core::federated::execute(
        "SELECT a='ABC', b='x', c='Y' FROM A.coll",
        &[],
        &mut [&mut session],
        flag.clone(),
        100,
        100_000,
        100,
    )
    .await
    .unwrap();
    assert_eq!(
        original.rows,
        vec![vec![Value::Int(1), Value::Int(1), Value::Int(0)]]
    );
    assert_eq!(copied.rows, original.rows);
    assert!(matches!(
        safesql_core::federated::execute(
            "SELECT * FROM A.sample_view",
            &[],
            &mut [&mut session],
            flag,
            100,
            100_000,
            100
        )
        .await,
        Err(Error::Unsupported(_))
    ));
}

#[tokio::test]
async fn composite_primary_key_order_is_distinct_from_column_order() {
    let mut session = Session::open(cfg(false)).await.unwrap();
    session
        .run_script(
            "CREATE TABLE pk_order (a INTEGER, b INTEGER, PRIMARY KEY (b,a))",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    let cols = session
        .list_children(&[q("db:main"), q("folder:tables"), q("table:pk_order")])
        .await
        .unwrap();
    assert_eq!(
        cols.iter()
            .map(|c| (c.label.as_str(), c.pk_position))
            .collect::<Vec<_>>(),
        [("a", Some(2)), ("b", Some(1))]
    );
}

#[tokio::test]
#[ignore = "画面のDDL生成処理の実行にNode.jsが必要"]
async fn generated_ddl_round_trips_composite_primary_key_order() {
    use std::io::Write;
    use std::process::Stdio;

    let mut session = Session::open(cfg(false)).await.unwrap();
    session
        .run_script(
            "CREATE TABLE original (a INTEGER, b INTEGER, PRIMARY KEY (b,a))",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    let columns = session
        .list_children(&[q("db:main"), q("folder:tables"), q("table:original")])
        .await
        .unwrap();
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/tests/ddl_emit.cjs");
    let mut child = std::process::Command::new("node")
        .arg(script)
        .args(["sqlite", "main", "unused", "copy", "unused", "", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&columns).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ddl = String::from_utf8(output.stdout).unwrap();
    session.run_script(&ddl, &[]).await.remove(0).unwrap();
    let copy = session
        .list_children(&[q("db:main"), q("folder:tables"), q("table:copy")])
        .await
        .unwrap();
    assert_eq!(
        copy.iter()
            .map(|c| (&c.label, c.pk_position))
            .collect::<Vec<_>>(),
        columns
            .iter()
            .map(|c| (&c.label, c.pk_position))
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn sqlite_select_rerun_exports_current_value_without_repeating_update() {
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;

    let mut session = Session::open(cfg(false)).await.unwrap();
    for result in session
        .run_script("CREATE TABLE t (n INTEGER); INSERT INTO t VALUES (1)", &[])
        .await
    {
        result.unwrap();
    }
    let script = "UPDATE t SET n=n+1; SELECT n FROM t;";
    for result in session.run_script(script, &[]).await {
        result.unwrap();
    }
    let statements = safesql_core::sqlutil::split_statements(script);
    let select = statements
        .iter()
        .find(|s| safesql_core::sqlutil::is_query(s))
        .unwrap();
    for _ in 0..2 {
        let result = session.run_script(select, &[]).await.remove(0).unwrap();
        assert_eq!(result.rows, vec![vec![Value::Int(2)]]);
        let bytes = safesql_core::excel::to_xlsx_bytes(&[("結果".into(), result)]).unwrap();
        let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
        assert_eq!(
            workbook.worksheet_range("結果").unwrap().get_value((1, 0)),
            Some(&Data::Float(2.0))
        );
    }
}

#[tokio::test]
async fn select_update_select_creates_comparison_evidence() {
    use calamine::{Data, Reader, Xlsx};
    use safesql_core::excel::{evidence_to_xlsx_bytes, EvidencePair};
    use std::io::Cursor;

    let mut session = Session::open(cfg(false)).await.unwrap();
    for r in session.run_script("CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT); INSERT INTO users VALUES (1, 'old')", &[]).await { r.unwrap(); }
    let before = session
        .run_script("SELECT id, name FROM users", &[])
        .await
        .remove(0)
        .unwrap();
    session
        .run_script("UPDATE users SET name='test' WHERE id=1", &[])
        .await
        .remove(0)
        .unwrap();
    let after = session
        .run_script("SELECT id, name FROM users", &[])
        .await
        .remove(0)
        .unwrap();
    let bytes = evidence_to_xlsx_bytes(
        &[EvidencePair {
            title: "users".into(),
            before,
            after,
            keys: vec![0],
        }],
        true,
    )
    .unwrap();
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    let range = workbook.worksheet_range("users").unwrap();
    assert_eq!(range.get_value((2, 2)), Some(&Data::String("old".into())));
    assert_eq!(range.get_value((3, 2)), Some(&Data::String("test".into())));
}

#[tokio::test]
async fn with_select_comparison_reruns_only_the_read_query() {
    let mut session = Session::open(cfg(false)).await.unwrap();
    for result in session
        .run_script(
            "CREATE TABLE items(id INTEGER PRIMARY KEY, n INTEGER); INSERT INTO items VALUES(1,10)",
            &[],
        )
        .await
    {
        result.unwrap();
    }
    let select = "WITH chosen AS (SELECT id,n FROM items) SELECT id,n FROM chosen";
    let before = session.run_script(select, &[]).await.remove(0).unwrap();
    session
        .run_script("UPDATE items SET n=n+1 WHERE id=1", &[])
        .await
        .remove(0)
        .unwrap();
    let checked = session.comparison_select(select).unwrap();
    let after = session.run_script(&checked, &[]).await.remove(0).unwrap();
    assert_eq!(before.rows[0][1], Value::Int(10));
    assert_eq!(after.rows[0][1], Value::Int(11));
    assert_eq!(
        safesql_core::comparison::compare(&before, &after, &[0])
            .unwrap()
            .before[0]
            .changed,
        [false, true]
    );
    assert!(session
        .comparison_select(
            "WITH chosen AS (SELECT id FROM items) UPDATE items SET n=n+1 RETURNING n"
        )
        .is_err());
    let final_result = session
        .run_script("SELECT n FROM items", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(final_result.rows[0][0], Value::Int(11));
}

#[tokio::test]
async fn explain_select_returns_plan_and_rejects_updates_and_multiple_statements() {
    let mut session = Session::open(cfg(false)).await.unwrap();
    session.run_script("CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT); INSERT INTO users VALUES (1, 'old')", &[]).await.into_iter().for_each(|r| { r.unwrap(); });
    let plan = session
        .explain_statement("-- 利用者\nSELECT * FROM users WHERE id=1")
        .unwrap();
    let result = session.run_script(&plan, &[]).await.remove(0).unwrap();
    assert!(!result.columns.is_empty());
    assert!(!result.rows.is_empty());
    assert!(session
        .explain_statement("UPDATE users SET name='changed'")
        .is_err());
    assert!(session
        .explain_statement("SELECT 1; UPDATE users SET name='changed'")
        .is_err());
    let result = session
        .run_script("SELECT name FROM users WHERE id=1", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Text("old".into()));
}

#[tokio::test]
async fn long_query_can_be_interrupted_and_connection_reused() {
    use std::sync::atomic::Ordering;
    let mut session = Session::open(cfg(false)).await.unwrap();
    let flag = session.cancellation_flag().expect("SQLite停止フラグ");
    let signal = flag.clone();
    let sender = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        signal.store(true, Ordering::Release);
    });
    let outcome = session.run_script("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT SUM(x) FROM n", &[]).await;
    sender.join().unwrap();
    assert!(matches!(outcome[0], Err(Error::Cancelled)));
    assert!(!session.transaction_state_uncertain());
    flag.store(false, Ordering::Release);
    let next = session
        .run_script("SELECT 42", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(next.rows[0][0], Value::Int(42));
}

#[tokio::test]
async fn interrupting_update_stops_following_statement_and_preserves_database() {
    use std::sync::atomic::Ordering;
    let mut session = Session::open(cfg(false)).await.unwrap();
    session
        .run_script(
            "CREATE TABLE changes (v INTEGER); INSERT INTO changes VALUES (1)",
            &[],
        )
        .await
        .into_iter()
        .for_each(|r| {
            r.unwrap();
        });
    let flag = session.cancellation_flag().unwrap();
    let signal = flag.clone();
    let sender = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        signal.store(true, Ordering::Release);
    });
    let results = session.run_script("UPDATE changes SET v=(WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT SUM(x) FROM n); INSERT INTO changes VALUES (2)", &[]).await;
    sender.join().unwrap();
    assert_eq!(results.len(), 1);
    assert!(matches!(results[0], Err(Error::Cancelled)));
    assert!(!session.transaction_state_uncertain());
    flag.store(false, Ordering::Release);
    let result = session
        .run_script("SELECT v FROM changes", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows, vec![vec![Value::Int(1)]]);
}

#[tokio::test]
async fn cancellation_before_execution_prevents_first_and_following_statements() {
    use std::sync::atomic::Ordering;
    let mut session = Session::open(cfg(false)).await.unwrap();
    let flag = session.cancellation_flag().unwrap();
    flag.store(true, Ordering::Release);
    let results = session
        .run_script(
            "CREATE TABLE should_not_exist (id INTEGER); INSERT INTO should_not_exist VALUES (1)",
            &[],
        )
        .await;
    assert_eq!(results.len(), 1);
    assert!(matches!(results[0], Err(Error::Cancelled)));
    flag.store(false, Ordering::Release);
    let result = session
        .run_script(
            "SELECT count(*) FROM sqlite_master WHERE name='should_not_exist'",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(0));
}

#[tokio::test]
async fn result_budget_stops_later_update_and_reports_reason() {
    let mut session = Session::open(cfg(false)).await.unwrap();
    session
        .run_script("CREATE TABLE t (n INTEGER); INSERT INTO t VALUES (1)", &[])
        .await
        .into_iter()
        .for_each(|r| {
            r.unwrap();
        });
    session.max_script_result_bytes = 1;
    let results = session
        .run_script("SELECT n FROM t; UPDATE t SET n=2", &[])
        .await;
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].as_ref().unwrap().rows[0][0], Value::Int(1));
    assert!(results[1]
        .as_ref()
        .unwrap_err()
        .to_string()
        .contains("後続SQLは実行されませんでした"));
    session.max_script_result_bytes = safesql_core::types::MAX_SCRIPT_RESULT_BYTES;
    let after = session
        .run_script("SELECT n FROM t", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(after.rows[0][0], Value::Int(1));
}

#[tokio::test]
async fn sqlite_100000_rows_export_to_excel_without_missing_rows() {
    use calamine::{Data, Reader, Xlsx};
    let mut session = Session::open(cfg(false)).await.unwrap();
    let result = session.run_script(
        "WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<100000) SELECT n, '行' AS label FROM seq",
        &[],
    ).await.remove(0).unwrap();
    assert_eq!(result.rows.len(), 100_000);
    assert!(!result.truncated);
    let json = serde_json::to_vec(&result).unwrap();
    let restored = serde_json::from_slice(&json).unwrap();
    let bytes = safesql_core::excel::to_xlsx_bytes(&[("結果".into(), restored)]).unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), bytes).unwrap();
    let mut book: Xlsx<_> = Xlsx::new(std::fs::File::open(file.path()).unwrap()).unwrap();
    let sheet = book.worksheet_range("結果").unwrap();
    assert_eq!(sheet.height(), 100_001);
    assert_eq!(sheet.get_value((0, 0)), Some(&Data::String("n".into())));
    assert_eq!(sheet.get_value((1, 0)), Some(&Data::Float(1.0)));
    assert_eq!(sheet.get_value((100_000, 0)), Some(&Data::Float(100_000.0)));
    assert_eq!(
        sheet.get_value((100_000, 1)),
        Some(&Data::String("行".into()))
    );
    for row in 1..=100_000 {
        assert_eq!(sheet.get_value((row, 0)), Some(&Data::Float(row as f64)));
    }
}

fn q(s: &str) -> String {
    s.to_string()
}

#[tokio::test]
async fn cte_update_reports_affected_rows_with_and_without_parameters() {
    let mut session = setup().await;
    let result = session.run_script("WITH chosen AS (SELECT id FROM t WHERE id=1) UPDATE t SET name='changed' WHERE id IN (SELECT id FROM chosen)", &[]).await.remove(0).unwrap();
    assert_eq!(result.affected, 1);
    let param = Param {
        name: "id".into(),
        ty: ParamType::Int,
        value: Some("2".into()),
    };
    let result = session.run_script("WITH chosen AS (SELECT id FROM t WHERE id=:id) UPDATE t SET name='bound' WHERE id IN (SELECT id FROM chosen)", &[param]).await.remove(0).unwrap();
    assert_eq!(result.affected, 1);
    let result = session.run_script("WITH chosen AS (SELECT id FROM t WHERE id=1) UPDATE t SET name='returning' WHERE id IN (SELECT id FROM chosen) RETURNING name", &[]).await.remove(0).unwrap();
    assert_eq!(result.rows, vec![vec![Value::Text("returning".into())]]);
}

#[tokio::test]
async fn formatting_preserves_sqlite_query_results() {
    let mut session = setup().await;
    let param = Param {
        name: "minimum".into(),
        ty: ParamType::Int,
        value: Some("1".into()),
    };
    for sql in [
        "select 'where ; and' as value from t where id=:minimum",
        "select id,name from t where id>=:minimum order by id",
        "select coalesce(memo, 'a,b') as value from t order by id",
        "select case when id in (1,2) then name else 'x,y' end as value from t order by id",
        "select (select max(id) from t) as max_id, name from t order by id",
        "select name -- コメント\nfrom t where id=:minimum",
    ] {
        let formatted = safesql_core::format::format_sql(sql);
        let original_result = session
            .run_script(sql, std::slice::from_ref(&param))
            .await
            .remove(0)
            .unwrap();
        let formatted_result = session
            .run_script(&formatted, std::slice::from_ref(&param))
            .await
            .remove(0)
            .unwrap();
        assert_eq!(
            formatted_result.columns, original_result.columns,
            "{sql} -> {formatted}"
        );
        assert_eq!(
            formatted_result.rows, original_result.rows,
            "{sql} -> {formatted}"
        );
        assert_eq!(
            safesql_core::format::format_sql(&formatted),
            formatted,
            "{sql}"
        );
    }
}

#[tokio::test]
async fn sqlite_query_transaction_completion_format_and_excel_workflow() {
    use calamine::{Data, Reader, Xlsx};
    use std::{
        fs::OpenOptions,
        io::Write,
        time::{SystemTime, UNIX_EPOCH},
    };

    let mut session = Session::open(cfg(false)).await.unwrap();
    let setup = session.run_script("CREATE TABLE 顧客 (番号 INTEGER PRIMARY KEY, 名前 TEXT, 金額 INTEGER); INSERT INTO 顧客 VALUES (1, '=1+1', 10), (2, '日本語', 20)", &[]).await;
    for result in setup {
        result.unwrap();
    }

    let columns = session
        .list_children(&[q("db:main"), q("folder:tables"), q("table:顧客")])
        .await
        .unwrap();
    assert_eq!(
        columns
            .iter()
            .map(|column| column.label.as_str())
            .collect::<Vec<_>>(),
        ["番号", "名前", "金額"]
    );
    assert!(columns[0].pk);

    session.begin().await.unwrap();
    session
        .run_script("UPDATE 顧客 SET 金額=99 WHERE 番号=1", &[])
        .await
        .remove(0)
        .unwrap();
    session.rollback().await.unwrap();
    session.begin().await.unwrap();
    session
        .run_script("UPDATE 顧客 SET 金額=11 WHERE 番号=1", &[])
        .await
        .remove(0)
        .unwrap();
    session.commit().await.unwrap();

    let schema = session.schema().await.unwrap();
    let partial = "SELECT 名";
    let candidates = safesql_core::complete::complete(partial, partial.chars().count(), &schema);
    assert!(candidates.iter().any(|candidate| candidate.label == "名前"));
    let sql = safesql_core::format::format_sql(
        "select 番号, 名前, 金額 from 顧客 where 番号 >= :id order by 番号",
    );
    let result = session
        .run_script(
            &sql,
            &[Param {
                name: "id".into(),
                ty: ParamType::Int,
                value: Some("1".into()),
            }],
        )
        .await
        .remove(0)
        .unwrap();
    assert_eq!(
        result.rows,
        vec![
            vec![Value::Int(1), Value::Text("=1+1".into()), Value::Int(11)],
            vec![Value::Int(2), Value::Text("日本語".into()), Value::Int(20)]
        ]
    );

    let bytes = safesql_core::excel::to_xlsx_bytes(&[("顧客結果".into(), result)]).unwrap();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "safesql-workflow-{}-{nonce}.xlsx",
        std::process::id()
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    file.write_all(&bytes).unwrap();
    drop(file);
    let mut book: Xlsx<_> = Xlsx::new(std::fs::File::open(&path).unwrap()).unwrap();
    let sheet = book.worksheet_range("顧客結果").unwrap();
    assert_eq!(sheet.get_value((0, 1)), Some(&Data::String("名前".into())));
    assert_eq!(sheet.get_value((1, 1)), Some(&Data::String("=1+1".into())));
    assert_eq!(sheet.get_value((1, 2)), Some(&Data::Float(11.0)));
    assert_eq!(
        sheet.get_value((2, 1)),
        Some(&Data::String("日本語".into()))
    );
    assert!(book
        .worksheet_formula("顧客結果")
        .unwrap()
        .get_value((1, 1))
        .is_none_or(String::is_empty));
    drop(book);
    std::fs::remove_file(&path).unwrap();
}

#[tokio::test]
async fn select_returns_typed_values() {
    let mut s = setup().await;
    let r = s
        .run_script("select id, name, price, memo, bin from t order by id", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(r.columns, vec!["id", "name", "price", "memo", "bin"]);
    assert_eq!(
        r.rows[0],
        vec![
            Value::Int(1),
            Value::Text(q("a")),
            Value::Float(1.5),
            Value::Null,
            Value::Bytes(2)
        ]
    );
    assert_eq!(r.rows.len(), 2);
    assert!(!r.truncated);
}

#[tokio::test]
async fn transaction_rollback_and_commit() {
    let mut s = setup().await;
    s.begin().await.unwrap();
    s.run_script("insert into t(id,name) values (3,'c')", &[])
        .await
        .remove(0)
        .unwrap();
    s.rollback().await.unwrap();
    let n = s
        .run_script("select count(*) from t", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(n.rows[0][0], Value::Int(2));
    s.begin().await.unwrap();
    s.run_script("insert into t(id,name) values (3,'c')", &[])
        .await
        .remove(0)
        .unwrap();
    s.commit().await.unwrap();
    let n = s
        .run_script("select count(*) from t", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(n.rows[0][0], Value::Int(3));
    assert!(s.commit().await.is_err(), "Tx外のcommitはエラー");
}

#[tokio::test]
async fn manual_transaction_state_tracks_savepoints_and_automatic_rollback() {
    let mut s = setup().await;
    for result in s
        .run_script(
            "BEGIN; INSERT INTO t(id,name) VALUES(3,'c'); SAVEPOINT inner_tx",
            &[],
        )
        .await
    {
        result.unwrap();
    }
    assert!(s.in_transaction());
    s.max_rows = 1;
    let limited = s
        .run_script("SELECT id FROM t ORDER BY id", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(limited.truncated);
    assert!(s.in_transaction());
    assert!(!s.transaction_state_uncertain());
    s.run_script("ROLLBACK TO inner_tx; RELEASE inner_tx", &[])
        .await
        .into_iter()
        .for_each(|result| {
            result.unwrap();
        });
    assert!(s.in_transaction());
    let duplicate = s
        .run_script(
            "INSERT OR ROLLBACK INTO t(id,name) VALUES(1,'duplicate')",
            &[],
        )
        .await
        .remove(0);
    assert!(duplicate.is_err());
    assert!(!s.in_transaction());
    assert!(!s.transaction_state_uncertain());
    let count = s
        .run_script("SELECT count(*) FROM t", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(count.rows[0][0], Value::Int(2));
    s.run_script("BEGIN; INSERT INTO t(id,name) VALUES(3,'c'); COMMIT", &[])
        .await
        .into_iter()
        .for_each(|result| {
            result.unwrap();
        });
    assert!(!s.in_transaction());
    let count = s
        .run_script("SELECT count(*) FROM t", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(count.rows[0][0], Value::Int(3));
}

#[tokio::test]
async fn row_limit_truncates() {
    let mut s = setup().await;
    s.max_rows = 10;
    let r = s
        .run_script("with recursive c(x) as (select 1 union all select x+1 from c where x<100) select x from c", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(r.rows.len(), 10);
    assert!(r.truncated);
}

#[tokio::test]
async fn large_single_result_is_limited_and_connection_remains_usable() {
    let mut session = setup().await;
    let param = Param {
        name: "text".into(),
        ty: ParamType::Text,
        value: Some("x".repeat(90_000)),
    };
    let result = session.run_script("WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<512) SELECT :text FROM seq", &[param]).await.remove(0).unwrap();
    assert!(result.truncated);
    assert!(result.rows.len() < 512);
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning.contains("容量上限")));
    assert_eq!(result.rows[0][0], Value::Text("x".repeat(90_000)));
    let follow = session
        .run_script("SELECT count(*) FROM t", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(follow.rows[0][0], Value::Int(2));
}

#[tokio::test]
async fn large_update_returning_limit_preserves_transaction_and_rollback() {
    let mut session = Session::open(cfg(false)).await.unwrap();
    for result in session.run_script("CREATE TABLE t(id INTEGER PRIMARY KEY, v INTEGER); WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<512) INSERT INTO t SELECT n,0 FROM seq", &[]).await { result.unwrap(); }
    session.begin().await.unwrap();
    let result = session
        .run_script(
            "WITH c AS (SELECT 1) UPDATE t SET v=1 RETURNING printf('%090000d',id)",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    assert!(result.truncated);
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning.contains("容量上限")));
    assert!(session.in_transaction());
    let changed = session
        .run_script("SELECT count(*) FROM t WHERE v=1", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(changed.rows[0][0], Value::Int(512));
    session.rollback().await.unwrap();
    let restored = session
        .run_script("SELECT count(*) FROM t WHERE v=1", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(restored.rows[0][0], Value::Int(0));
}

#[tokio::test]
async fn script_stops_at_first_error() {
    let mut s = setup().await;
    let rs = s.run_script("select 1; selec 2; select 3", &[]).await;
    assert_eq!(rs.len(), 2, "エラーの文で止まり、3つ目は実行されない");
    assert!(rs[0].is_ok());
    assert!(matches!(rs[1], Err(Error::Sql(_))));
}

#[tokio::test]
async fn read_only_rejects_writes() {
    let mut s = Session::open(cfg(true)).await.unwrap();
    let r = s.run_script("create table x(a)", &[]).await.remove(0);
    assert!(matches!(r, Err(Error::Sql(_))));
    assert!(s.run_script("select 1", &[]).await.remove(0).is_ok());
}

#[tokio::test]
async fn read_only_memory_database_rejects_mutating_pragma_and_direct_writes() {
    let config = cfg(true);
    let mut session = Session::open(config.clone()).await.unwrap();
    assert!(session
        .run_script("PRAGMA user_version(123)", &[])
        .await
        .remove(0)
        .is_err());
    assert!(session
        .run_script("PRAGMA \"query_only\"(OFF)", &[])
        .await
        .remove(0)
        .is_err());
    assert!(session
        .run_script("PRAGMA /*(*/ [query_only](OFF)", &[])
        .await
        .remove(0)
        .is_err());
    assert!(session
        .run_script("PRAGMA table_info('query_only')", &[])
        .await
        .remove(0)
        .is_ok());
    let version = session
        .run_script("PRAGMA user_version", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(version.rows[0][0], Value::Int(0));
    let mut driver = safesql_core::drivers::connect(&config).await.unwrap();
    assert!(driver
        .execute("PRAGMA [query_only](OFF)", &[], 10)
        .await
        .is_err());
    assert!(driver
        .execute("CREATE TABLE prohibited (id INTEGER)", &[], 10)
        .await
        .is_err());
}

#[tokio::test]
async fn params_are_bound_not_interpolated() {
    let mut s = setup().await;
    let evil = "x'; drop table t; --";
    let p = |n: &str, ty, v: &str| Param {
        name: n.into(),
        ty,
        value: Some(v.into()),
    };
    s.run_script(
        "insert into t(id,name) values (:id, :name)",
        &[
            p("id", ParamType::Int, "9"),
            p("name", ParamType::Text, evil),
        ],
    )
    .await
    .remove(0)
    .unwrap();
    let r = s
        .run_script(
            "select name from t where id = :id",
            &[p("id", ParamType::Int, "9")],
        )
        .await
        .remove(0)
        .unwrap();
    assert_eq!(
        r.rows[0][0],
        Value::Text(evil.to_string()),
        "値がそのまま保存され、tも消えていない"
    );
    // 値が未指定ならエラー
    assert!(s
        .run_script("select :nothing", &[])
        .await
        .remove(0)
        .is_err());
}

#[tokio::test]
async fn catalog_tree_sqlite() {
    let mut s = setup().await;
    let dbs = s.list_children(&[]).await.unwrap();
    assert_eq!(dbs[0].key, "db:main");
    let folders = s.list_children(&[q("db:main")]).await.unwrap();
    assert!(folders.iter().any(|f| f.key == "folder:tables"));
    let tables = s
        .list_children(&[q("db:main"), q("folder:tables")])
        .await
        .unwrap();
    assert!(tables.iter().any(|t| t.key == "table:t"));
    let cols = s
        .list_children(&[q("db:main"), q("folder:tables"), q("table:t")])
        .await
        .unwrap();
    assert_eq!(cols[0].label, "id");
    assert!(cols[0].pk);
    assert_eq!(
        cols[1].sub.as_deref(),
        Some("text"),
        "宣言した型名をそのまま返す"
    );
}

#[tokio::test]
async fn catalog_preserves_declared_type_case_with_constraints_and_quotes() {
    let mut s = setup().await;
    let sql = r#"CREATE TABLE "type:表" (
        "列,名" text NOT NULL,
        [amount] DeCiMaL(10,2) DEFAULT (round(1,2)),
        /* comment,括弧 */ `Upper` INTEGER,
        "自動" text GENERATED ALWAYS AS ("列,名" || ',x') VIRTUAL,
        CONSTRAINT ck CHECK (length("列,名") > 0)
    )"#;
    s.run_script(sql, &[]).await.remove(0).unwrap();
    let cols = s
        .list_children(&[q("db:main"), q("folder:tables"), q("table:type:表")])
        .await
        .unwrap();
    assert_eq!(
        cols.iter()
            .map(|c| (c.label.as_str(), c.sub.as_deref().unwrap_or("")))
            .collect::<Vec<_>>(),
        [
            ("列,名", "text"),
            ("amount", "DeCiMaL(10,2)"),
            ("Upper", "INTEGER")
        ]
    );
}

#[tokio::test]
async fn empty_result_keeps_column_names_and_unicode_is_preserved() {
    let mut s = setup().await;
    let r = s
        .run_script("select name as 名前 from t where id = 99", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(r.columns, vec!["名前"]);
    assert!(r.rows.is_empty());
    let r = s
        .run_script("select '日本語' as 名前", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(r.rows[0][0], Value::Text("日本語".into()));
}

#[tokio::test]
async fn attached_database_tree_quotes_names_and_lists_columns() {
    let mut s = setup().await;
    for outcome in s
        .run_script(
            r#"attach database ':memory:' as "extra""db";
             create table "extra""db"."item:quotes"""("key" integer primary key, value text);"#,
            &[],
        )
        .await
    {
        outcome.unwrap();
    }
    let databases = s.list_children(&[]).await.unwrap();
    assert!(databases.iter().any(|node| node.key == "db:extra\"db"));
    let path = vec![q("db:extra\"db"), q("folder:tables")];
    let tables = s.list_children(&path).await.unwrap();
    assert!(tables.iter().any(|node| node.key == "table:item:quotes\""));
    let mut column_path = path;
    column_path.push(q("table:item:quotes\""));
    let columns = s.list_children(&column_path).await.unwrap();
    assert_eq!(
        columns
            .iter()
            .map(|node| node.label.as_str())
            .collect::<Vec<_>>(),
        ["key", "value"]
    );
    assert!(columns[0].pk);
}

#[tokio::test]
async fn missing_file_is_not_created() {
    let path = std::env::temp_dir().join(format!(
        "safesql-missing-{}-{}.db",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut config = cfg(false);
    config.database = path.to_string_lossy().into_owned();
    assert!(matches!(
        Session::open(config).await,
        Err(Error::Connect(_))
    ));
    assert!(!path.exists());
}

#[tokio::test]
async fn existing_file_is_opened_and_read_only_is_enforced() {
    use sqlx::{Connection, Executor};
    let path = std::env::temp_dir().join(format!(
        "safesql-file-{}-{}.db",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let opts = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true);
    let mut db = sqlx::SqliteConnection::connect_with(&opts).await.unwrap();
    db.execute("create table persisted(value text); insert into persisted values ('saved');")
        .await
        .unwrap();
    db.close().await.unwrap();
    let mut config = cfg(true);
    config.database = path.to_string_lossy().into_owned();
    let mut s = Session::open(config).await.unwrap();
    let r = s
        .run_script("select value from persisted", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(r.rows[0][0], Value::Text("saved".into()));
    assert!(s
        .run_script("delete from persisted", &[])
        .await
        .remove(0)
        .is_err());
    drop(s);
    // SQLxの接続ワーカーはdrop後に非同期でファイルを閉じる。
    let mut removed = false;
    for _ in 0..100 {
        if std::fs::remove_file(&path).is_ok() {
            removed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(removed, "一時DBを削除できませんでした");
}

#[tokio::test]
async fn long_text_is_clipped() {
    let mut s = setup().await;
    let p = Param {
        name: "v".into(),
        ty: ParamType::Text,
        value: Some("あ".repeat(100_001)),
    };
    let r = s.run_script("select :v", &[p]).await.remove(0).unwrap();
    let Value::Text(value) = &r.rows[0][0] else {
        panic!("文字列が必要")
    };
    assert_eq!(value, &"あ".repeat(100_000));
    assert!(r.truncated);
    assert!(r
        .warnings
        .iter()
        .any(|warning| warning.contains("セルの文字数上限")));
    assert!(safesql_core::comparison::compare(&r, &r, &[0]).is_err());
}

#[tokio::test]
async fn tree_quotes_special_identifiers() {
    let mut s = setup().await;
    s.run_script(
        "create table \"we\"\"ird':;]\" (\"列\" text primary key)",
        &[],
    )
    .await
    .remove(0)
    .unwrap();
    let path = vec![q("db:main"), q("folder:tables"), q("table:we\"ird':;]")];
    let cols = s.list_children(&path).await.unwrap();
    assert_eq!(cols[0].label, "列");
    assert!(cols[0].pk);
    assert!(s
        .run_script("select count(*) from t", &[])
        .await
        .remove(0)
        .is_ok());
}


#[tokio::test]
async fn review_rejects_changed_added_or_removed_rows_in_both_update_and_delete() {
    use safesql_core::write_review::Preview;
    use std::{future::Future, pin::Pin, sync::Arc};
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("review-race.sqlite");
    std::fs::File::create(&database).unwrap();
    let mut cfg = cfg(false);
    cfg.database = database.to_string_lossy().into_owned();
    let mut session = Session::open(cfg.clone()).await.unwrap();
    let other = Arc::new(tokio::sync::Mutex::new(Session::open(cfg).await.unwrap()));
    for operation in ["update", "delete"] {
    for scenario in ["changed", "added", "removed"] {
        let table = format!("vqs_review_race_{}_{}", std::process::id(), scenario);
        for result in session.run_script(&format!("CREATE TABLE {table}(id integer primary key, n integer); INSERT INTO {table} VALUES(1,10)"), &[]).await { result.unwrap(); }
        let change = match scenario { "changed" => format!("UPDATE {table} SET n=20 WHERE id=1"), "added" => format!("INSERT INTO {table} VALUES(2,10)"), _ => format!("DELETE FROM {table} WHERE id=1") };
        let peer = other.clone();
        let mut approve = move |_preview: Preview| {
            let peer = peer.clone(); let change = change.clone();
            Box::pin(async move { peer.lock().await.run_script(&change, &[]).await.remove(0).unwrap(); true }) as Pin<Box<dyn Future<Output=bool>+Send>>
        };
        let sql = if operation == "update" { format!("UPDATE {table} SET n=30 WHERE n>=10") } else { format!("DELETE FROM {table} WHERE n>=10") };
        let result = session.run_script_with_write_review(&sql, &[], None, &mut approve).await;
        assert!(result[0].is_err(), "stale review accepted: {scenario}");
        if session.in_transaction() && !session.transaction_state_uncertain() { session.rollback().await.unwrap(); }
        let rows = other.lock().await.run_script(&format!("SELECT id,n FROM {table} ORDER BY id"), &[]).await.remove(0).unwrap().rows;
        let expected = match scenario { "changed" => vec![vec![Value::Int(1),Value::Int(20)]], "added" => vec![vec![Value::Int(1),Value::Int(10)],vec![Value::Int(2),Value::Int(10)]], _ => vec![] };
        assert_eq!(rows, expected, "unexpected update: {scenario}");
        other.lock().await.run_script(&format!("DROP TABLE {table}"), &[]).await.remove(0).unwrap();
    }
    }
}
