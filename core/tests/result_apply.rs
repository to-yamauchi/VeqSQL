#![cfg(feature = "sqlite")]
use safesql_core::{
    result_apply::{self, Operation, Request},
    ConnConfig, DbKind, QueryResult, Session, Value,
};
use std::sync::{atomic::AtomicBool, Arc};

fn config(id: &str) -> ConnConfig {
    ConnConfig {
        id: id.into(),
        name: id.into(),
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
fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}
async fn sql(session: &mut Session, sql: &str) -> QueryResult {
    let mut outcomes = session.run_script(sql, &[]).await;
    assert_eq!(outcomes.len(), 1, "{sql}");
    outcomes.remove(0).unwrap()
}
fn request(target: &Session, table: &str, operation: Operation, rows: Vec<Vec<Value>>) -> Request {
    Request {
        namespace: Vec::new(),
        target_id: target.config.id.clone(),
        table: table.into(),
        operation,
        keys: vec![0],
        result: QueryResult {
            columns: vec!["id".into(), "label".into()],
            rows,
            ..Default::default()
        },
    }
}

async fn rollback_fixture(trigger: &str) -> (tempfile::TempDir, Session) {
    use sqlx::Connection;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("rollback.sqlite");
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true);
    let mut connection = sqlx::SqliteConnection::connect_with(&options)
        .await
        .unwrap();
    sqlx::raw_sql("CREATE TABLE t(id INTEGER PRIMARY KEY, label TEXT); INSERT INTO t VALUES(1,'before'),(2,'before');")
        .execute(&mut connection).await.unwrap();
    // Install a single trigger directly: the app's script splitter is unrelated to this fixture.
    sqlx::query(trigger).execute(&mut connection).await.unwrap();
    connection.close().await.unwrap();
    let mut cfg = config("target");
    cfg.database = path.to_string_lossy().into_owned();
    (directory, Session::open(cfg).await.unwrap())
}

#[tokio::test]
async fn sqlite_trigger_rollback_restores_prior_rows_and_reports_known_outcome() {
    let (_directory, mut target) = rollback_fixture("CREATE TRIGGER reject_second BEFORE UPDATE ON t WHEN NEW.id=2 BEGIN SELECT RAISE(ROLLBACK,'test rollback'); END").await;
    let update = request(
        &target,
        "t",
        Operation::Update,
        vec![
            vec![Value::Int(1), Value::Text("after".into())],
            vec![Value::Int(2), Value::Text("after".into())],
        ],
    );
    let error = result_apply::apply(&mut target, &update, flag())
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("全件ロールバックしました"), "{error}");
    assert!(!target.in_transaction());
    assert!(!target.transaction_state_uncertain());
    assert_eq!(
        sql(&mut target, "SELECT COUNT(*) FROM t WHERE label='before'")
            .await
            .rows[0][0],
        Value::Int(2)
    );
    target.begin().await.unwrap();
    target.rollback().await.unwrap();
}

#[tokio::test]
async fn sqlite_interrupted_update_reports_automatic_rollback_and_allows_reuse() {
    let (_directory, mut target) = rollback_fixture("CREATE TRIGGER slow_second BEFORE UPDATE ON t WHEN NEW.id=2 BEGIN SELECT (WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x<1000000000) SELECT sum(x) FROM c); END").await;
    let update = request(
        &target,
        "t",
        Operation::Update,
        vec![
            vec![Value::Int(1), Value::Text("after".into())],
            vec![Value::Int(2), Value::Text("after".into())],
        ],
    );
    let stop = target.cancellation_flag().unwrap();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        stop.store(true, std::sync::atomic::Ordering::Release);
    });
    let error = result_apply::apply(&mut target, &update, flag())
        .await
        .unwrap_err()
        .to_string();
    stopper.join().unwrap();
    assert!(error.contains("全件ロールバックしました"), "{error}");
    assert!(!target.in_transaction());
    assert!(!target.transaction_state_uncertain());
    assert_eq!(
        sql(&mut target, "SELECT COUNT(*) FROM t WHERE label='before'")
            .await
            .rows[0][0],
        Value::Int(2)
    );
    target.begin().await.unwrap();
    target.rollback().await.unwrap();
}

// The same end-to-end contract runs against every supported writable driver.
async fn verify(mut target: Session) {
    let table = if target.config.kind == DbKind::Mssql {
        "#veq_cross"
    } else {
        "veq_cross"
    };
    let create = match target.config.kind {
        DbKind::Postgres => format!("CREATE TEMP TABLE {table} (id integer PRIMARY KEY, label varchar(200))"),
        DbKind::Mysql => format!("CREATE TEMPORARY TABLE {table} (id integer PRIMARY KEY, label varchar(200)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"),
        DbKind::Mssql => format!("CREATE TABLE {table} (id int PRIMARY KEY, label nvarchar(200))"),
        DbKind::Odbc => format!("CREATE TABLE {table} (id LONG PRIMARY KEY, label TEXT(200))"),
        _ => format!("CREATE TABLE {table} (id integer PRIMARY KEY, label text)"),
    };
    sql(&mut target, &create).await;
    sql(
        &mut target,
        &format!("INSERT INTO {table} VALUES (1,'before')"),
    )
    .await;
    let mut source = Session::open(config("SQLite")).await.unwrap();
    sql(
        &mut source,
        "CREATE TABLE input (id integer PRIMARY KEY, label text)",
    )
    .await;
    sql(
        &mut source,
        "INSERT INTO input VALUES (1,'日本語'),(2,NULL)",
    )
    .await;
    target.config.name = "Target".into();
    let join = format!("SELECT a.id,b.label FROM \"Target\".\"{table}\" a JOIN \"SQLite\".input b ON a.id=b.id ORDER BY a.id");
    let joined = safesql_core::federated::execute(
        &join,
        &[],
        &mut [&mut target, &mut source],
        flag(),
        100,
        1_000_000,
        100,
    )
    .await
    .unwrap();
    assert_eq!(
        joined.rows,
        vec![vec![Value::Int(1), Value::Text("日本語".into())]]
    );
    let before = sql(
        &mut target,
        &format!("SELECT id,label FROM {table} ORDER BY id"),
    )
    .await;
    let update = Request {
        namespace: Vec::new(),
        target_id: target.config.id.clone(),
        table: table.into(),
        operation: Operation::Update,
        keys: vec![0],
        result: joined,
    };
    assert_eq!(
        result_apply::apply(&mut target, &update, flag())
            .await
            .unwrap()
            .affected,
        1
    );
    assert!(target.in_transaction());
    let after = sql(
        &mut target,
        &format!("SELECT id,label FROM {table} ORDER BY id"),
    )
    .await;
    assert_eq!(after.rows[0][1], Value::Text("日本語".into()));
    let compared = safesql_core::comparison::compare(&before, &after, &[0]).unwrap();
    assert!(compared.before[0].changed[1]);
    assert!(!safesql_core::excel::evidence_to_xlsx_bytes(
        &[safesql_core::excel::EvidencePair {
            title: "cross DB".into(),
            before,
            after,
            keys: vec![0]
        }],
        true
    )
    .unwrap()
    .is_empty());
    target.rollback().await.unwrap();
    assert_eq!(
        sql(
            &mut target,
            &format!("SELECT label FROM {table} WHERE id=1")
        )
        .await
        .rows[0][0],
        Value::Text("before".into())
    );
    let insert = request(
        &target,
        table,
        Operation::Insert,
        vec![vec![Value::Int(2), Value::Null]],
    );
    assert_eq!(
        result_apply::apply(&mut target, &insert, flag())
            .await
            .unwrap()
            .affected,
        1
    );
    target.commit().await.unwrap();
    let delete = request(
        &target,
        table,
        Operation::Delete,
        vec![vec![Value::Int(2), Value::Null]],
    );
    assert_eq!(
        result_apply::apply(&mut target, &delete, flag())
            .await
            .unwrap()
            .affected,
        1
    );
    target.rollback().await.unwrap();
    assert_eq!(
        sql(&mut target, &format!("SELECT id FROM {table} WHERE id=2"))
            .await
            .rows
            .len(),
        1
    );
    // First insert succeeds, second violates the primary key: neither is left behind.
    let failed = request(
        &target,
        table,
        Operation::Insert,
        vec![
            vec![Value::Int(3), Value::Text("temporary".into())],
            vec![Value::Int(1), Value::Null],
        ],
    );
    assert!(result_apply::apply(&mut target, &failed, flag())
        .await
        .is_err());
    assert!(!target.in_transaction());
    assert!(
        sql(&mut target, &format!("SELECT id FROM {table} WHERE id=3"))
            .await
            .rows
            .is_empty()
    );
    // Reverse direction: rows captured from this DB can update SQLite as well.
    let reverse_result = sql(
        &mut target,
        &format!("SELECT id,label FROM {table} WHERE id=1"),
    )
    .await;
    let reverse = Request {
        namespace: Vec::new(),
        target_id: source.config.id.clone(),
        table: "input".into(),
        operation: Operation::Update,
        keys: vec![0],
        result: reverse_result,
    };
    assert_eq!(
        result_apply::apply(&mut source, &reverse, flag())
            .await
            .unwrap()
            .affected,
        1
    );
    source.rollback().await.unwrap();
    if target.config.kind == DbKind::Postgres {
        sql(&mut target,"CREATE TEMP TABLE veq_pg_types (id integer PRIMARY KEY, d date, ts timestamp(6), amount numeric(30,6), optional_n integer, active boolean)").await;
        let typed = Request {
            namespace: Vec::new(),
            target_id: target.config.id.clone(),
            table: "veq_pg_types".into(),
            operation: Operation::Insert,
            keys: vec![],
            result: QueryResult {
                columns: vec![
                    "id".into(),
                    "d".into(),
                    "ts".into(),
                    "amount".into(),
                    "optional_n".into(),
                    "active".into(),
                ],
                rows: vec![vec![
                    Value::Int(1),
                    Value::Text("2026-11-21".into()),
                    Value::Text("2026-11-21 12:34:56.123456".into()),
                    Value::Text("123456789012345678901234.123456".into()),
                    Value::Null,
                    Value::Int(1),
                ]],
                ..Default::default()
            },
        };
        let preview = result_apply::prepared_statement(&mut target, &typed)
            .await
            .unwrap();
        assert_eq!(
            result_apply::apply_checked(&mut target, &typed, Some(&preview), flag())
                .await
                .unwrap()
                .affected,
            1
        );
        let rows = sql(
            &mut target,
            "SELECT d,ts,amount,optional_n,active FROM veq_pg_types",
        )
        .await;
        assert_eq!(rows.rows[0][0], Value::Text("2026-11-21".into()));
        assert_eq!(
            rows.rows[0][1],
            Value::Text("2026-11-21 12:34:56.123456".into())
        );
        assert_eq!(
            rows.rows[0][2],
            Value::Text("123456789012345678901234.123456".into())
        );
        assert_eq!(rows.rows[0][3], Value::Null);
        assert_eq!(rows.rows[0][4], Value::Bool(true));
        target.rollback().await.unwrap();
        sql(
            &mut target,
            "ALTER TABLE veq_pg_types ALTER COLUMN optional_n TYPE bigint",
        )
        .await;
        assert!(
            result_apply::apply_checked(&mut target, &typed, Some(&preview), flag())
                .await
                .is_err()
        );
        assert!(!target.in_transaction());
    }
    if matches!(target.config.kind, DbKind::Mysql | DbKind::Mssql) {
        let types = if target.config.kind == DbKind::Mssql {
            "#veq_types"
        } else {
            "veq_types"
        };
        let create = if target.config.kind == DbKind::Mysql {
            format!("CREATE TEMPORARY TABLE {types} (id int, amount decimal(30,6), memo longtext, payload varbinary(4), d date, ts datetime(6)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4")
        } else {
            format!("CREATE TABLE {types} (id int, amount decimal(30,6), memo nvarchar(max), payload varbinary(4), d date, ts datetime2(6))")
        };
        sql(&mut target, &create).await;
        let insert = if target.config.kind == DbKind::Mysql {
            format!("INSERT INTO {types} VALUES (1,123456789012345678901234.123456,REPEAT('x',100001),x'00ff','2026-11-21','2026-11-21 12:34:56.123456'),(2,NULL,NULL,NULL,NULL,NULL)")
        } else {
            format!("INSERT INTO {types} VALUES (1,123456789012345678901234.123456,REPLICATE(CAST('x' AS nvarchar(max)),100001),0x00ff,'2026-11-21','2026-11-21 12:34:56.123456'),(2,NULL,NULL,NULL,NULL,NULL)")
        };
        sql(&mut target, &insert).await;
        let query = format!("SELECT t.id,t.amount,length(t.memo) AS size,hex(t.payload) AS bytes,t.d,t.ts FROM \"Target\".\"{types}\" t JOIN \"SQLite\".input s ON t.id=s.id ORDER BY t.id");
        let rows = safesql_core::federated::execute(
            &query,
            &[],
            &mut [&mut target, &mut source],
            flag(),
            100,
            2_000_000,
            100,
        )
        .await
        .unwrap();
        assert_eq!(
            rows.rows[0][1],
            Value::Text("123456789012345678901234.123456".into())
        );
        assert_eq!(rows.rows[0][2], Value::Int(100001));
        assert_eq!(rows.rows[0][3], Value::Text("00FF".into()));
        assert_eq!(rows.rows[0][4], Value::Text("2026-11-21".into()));
        assert_eq!(
            rows.rows[0][5],
            Value::Text("2026-11-21 12:34:56.123456".into())
        );
        assert_eq!(rows.rows[1][1], Value::Null);
        assert_eq!(rows.rows[1][4], Value::Null);
        assert_eq!(rows.rows[1][5], Value::Null);
        assert!(rows.warnings.iter().any(|w| w.contains("高精度")));
    }
    if target.config.kind == DbKind::Odbc {
        sql(&mut target, &format!("DROP TABLE {table}")).await;
    }
}

#[tokio::test]
async fn sqlite_join_compare_apply_all_operations() {
    verify(Session::open(config("target")).await.unwrap()).await;
}

#[tokio::test]
async fn guards_prevent_ambiguous_keys_and_preserve_existing_transaction() {
    let mut target = Session::open(config("target")).await.unwrap();
    sql(&mut target, "CREATE TABLE t(id integer, label text)").await;
    sql(&mut target, "INSERT INTO t VALUES(1,'a'),(1,'b')").await;
    let update = request(
        &target,
        "t",
        Operation::Update,
        vec![vec![Value::Int(1), Value::Text("x".into())]],
    );
    assert!(result_apply::apply(&mut target, &update, flag())
        .await
        .is_err());
    assert_eq!(
        sql(&mut target, "SELECT label FROM t ORDER BY label")
            .await
            .rows,
        vec![vec![Value::Text("a".into())], vec![Value::Text("b".into())]]
    );
    let mut duplicate = update.clone();
    duplicate.result.rows.push(duplicate.result.rows[0].clone());
    assert!(result_apply::validate(&duplicate).is_err());
    duplicate.result.rows[0][0] = Value::Null;
    assert!(result_apply::validate(&duplicate).is_err());
    target.begin().await.unwrap();
    assert!(result_apply::apply(&mut target, &update, flag())
        .await
        .is_err());
    assert!(target.in_transaction());
    target.rollback().await.unwrap();
    assert!(
        result_apply::apply(&mut target, &update, Arc::new(AtomicBool::new(true)))
            .await
            .is_err()
    );
    assert!(!target.in_transaction());
    target.config.read_only = true;
    assert!(result_apply::apply(&mut target, &update, flag())
        .await
        .is_err());
}

#[tokio::test]
async fn cancellation_during_batch_rolls_back_completed_rows() {
    let mut target = Session::open(config("target")).await.unwrap();
    sql(
        &mut target,
        "CREATE TABLE t(id integer PRIMARY KEY, label text)",
    )
    .await;
    let insert = request(
        &target,
        "t",
        Operation::Insert,
        (0..5000)
            .map(|i| vec![Value::Int(i), Value::Text("value".into())])
            .collect(),
    );
    let cancelled = flag();
    let flag_for_task = cancelled.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(10));
        flag_for_task.store(true, std::sync::atomic::Ordering::Release);
    });
    assert!(result_apply::apply(&mut target, &insert, cancelled)
        .await
        .is_err());
    stopper.join().unwrap();
    assert!(!target.in_transaction());
    assert_eq!(
        sql(&mut target, "SELECT COUNT(*) FROM t").await.rows[0][0],
        Value::Int(0)
    );
}

#[tokio::test]
#[ignore = "Requires a dedicated test DB configuration in VEQSQL_TEST_TARGET_JSON"]
async fn real_db_join_compare_apply_all_operations() {
    let config: ConnConfig =
        serde_json::from_str(&std::env::var("VEQSQL_TEST_TARGET_JSON").unwrap()).unwrap();
    // ConnConfig intentionally skips passwords when serialized; inject only from the test environment.
    let mut config = config;
    config.password = std::env::var("VEQSQL_TEST_TARGET_PASSWORD").ok();
    #[cfg(all(windows, feature = "odbc-worker-experimental"))]
    let target = if config.kind == DbKind::Odbc {
        Session::open_experimental_odbc(
            config,
            std::path::Path::new(&std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap()),
        )
        .await
        .unwrap()
    } else {
        Session::open(config).await.unwrap()
    };
    #[cfg(not(all(windows, feature = "odbc-worker-experimental")))]
    let target = Session::open(config).await.unwrap();
    verify(target).await;
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
#[tokio::test]
#[ignore = "Requires six dedicated test configurations in VEQSQL_TEST_TARGETS_JSON"]
async fn every_database_pair_can_join_compare_and_apply_update() {
    let configs: Vec<ConnConfig> = serde_json::from_str(&std::env::var("VEQSQL_TEST_TARGETS_JSON").unwrap()).unwrap();
    assert_eq!(configs.len(), 6);
    run_database_pair_matrix(configs).await;
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
#[tokio::test]
#[ignore = "Requires four dedicated test configurations in VEQSQL_TEST_FOUR_TARGETS_JSON"]
async fn four_database_pairs_join_compare_and_apply_update() {
    let configs: Vec<ConnConfig> = serde_json::from_str(&std::env::var("VEQSQL_TEST_FOUR_TARGETS_JSON").unwrap()).unwrap();
    assert_eq!(configs.len(), 4);
    run_database_pair_matrix(configs).await;
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
#[tokio::test]
#[ignore = "Requires five dedicated test configurations in VEQSQL_TEST_FIVE_TARGETS_JSON"]
async fn five_database_pairs_join_compare_and_apply_update() {
    let configs: Vec<ConnConfig> = serde_json::from_str(&std::env::var("VEQSQL_TEST_FIVE_TARGETS_JSON").unwrap()).unwrap();
    assert_eq!(configs.len(), 5);
    run_database_pair_matrix(configs).await;
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
async fn run_database_pair_matrix(configs: Vec<ConnConfig>) {
    let mut sessions = Vec::new();
    let mut tables = Vec::new();
    for (i, mut config) in configs.into_iter().enumerate() {
        config.id = format!("matrix-{i}");
        config.name = format!("DB{i}");
        config.password = Some(if config.kind == DbKind::Mssql {
            std::env::var("VEQSQL_TEST_MSSQL_PASSWORD").unwrap()
        } else {
            String::new()
        });
        let table = if config.kind == DbKind::Mssql {
            "#veq_matrix"
        } else {
            "veq_matrix"
        };
        let mut session = if config.kind == DbKind::Odbc {
            Session::open_experimental_odbc(
                config,
                std::path::Path::new(&std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap()),
            )
            .await
            .unwrap()
        } else {
            Session::open(config).await.unwrap()
        };
        let create = match session.config.kind {
            DbKind::Mysql=>format!("CREATE TEMPORARY TABLE {table}(id int PRIMARY KEY,label varchar(80)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"),
            DbKind::Postgres=>format!("CREATE TEMP TABLE {table}(id integer PRIMARY KEY,label varchar(80))"),
            DbKind::Mssql=>format!("CREATE TABLE {table}(id int PRIMARY KEY,label nvarchar(80))"),
            DbKind::Odbc=>format!("CREATE TABLE {table}(id LONG PRIMARY KEY,label TEXT(80))"),
            _=>format!("CREATE TABLE {table}(id integer PRIMARY KEY,label text)"),
        };
        sql(&mut session, &create).await;
        let args = [safesql_core::Param {
            name: "label".into(),
            ty: safesql_core::ParamType::Text,
            value: Some(format!("日本語{i}")),
        }];
        for r in session
            .run_script(&format!("INSERT INTO {table} VALUES(1,:label)"), &args)
            .await
        {
            r.unwrap();
        }
        sessions.push(session);
        tables.push(table);
    }
    for a in 0..sessions.len() {
        for b in a + 1..sessions.len() {
            let (left, right) = sessions.split_at_mut(b);
            let first = &mut left[a];
            let second = &mut right[0];
            let query = format!("SELECT a.id,b.label FROM \"DB{a}\".\"{}\" a JOIN \"DB{b}\".\"{}\" b ON a.id=b.id ORDER BY a.id",tables[a],tables[b]);
            let joined = safesql_core::federated::execute(
                &query,
                &[],
                &mut [&mut *first, &mut *second],
                flag(),
                100,
                1_000_000,
                100,
            )
            .await
            .unwrap();
            assert_eq!(
                joined.rows,
                vec![vec![Value::Int(1), Value::Text(format!("日本語{b}"))]]
            );
            let before = sql(first, &format!("SELECT id,label FROM {}", tables[a])).await;
            let update = Request {
                namespace: Vec::new(),
                target_id: first.config.id.clone(),
                table: tables[a].into(),
                operation: Operation::Update,
                keys: vec![0],
                result: joined.clone(),
            };
            assert_eq!(
                result_apply::apply(first, &update, flag())
                    .await
                    .unwrap()
                    .affected,
                1
            );
            let after = sql(first, &format!("SELECT id,label FROM {}", tables[a])).await;
            assert_eq!(after.rows[0][1], Value::Text(format!("日本語{b}")));
            assert!(
                safesql_core::comparison::compare(&before, &after, &[0])
                    .unwrap()
                    .before[0]
                    .changed[1]
            );
            first.rollback().await.unwrap();
            assert_eq!(
                sql(first, &format!("SELECT label FROM {}", tables[a]))
                    .await
                    .rows[0][0],
                Value::Text(format!("日本語{a}"))
            );
            let mut insert_rows = joined.clone();
            insert_rows.rows[0][0] = Value::Int(2);
            let insert = Request {
                namespace: Vec::new(), target_id: first.config.id.clone(),
                table: tables[a].into(), operation: Operation::Insert,
                keys: vec![0], result: insert_rows,
            };
            assert_eq!(result_apply::apply(first, &insert, flag()).await.unwrap().affected, 1);
            assert_eq!(sql(first, &format!("SELECT label FROM {} WHERE id=2", tables[a])).await.rows,
                vec![vec![Value::Text(format!("\u{65e5}\u{672c}\u{8a9e}{b}"))]]);
            first.rollback().await.unwrap();
            assert!(sql(first, &format!("SELECT label FROM {} WHERE id=2", tables[a])).await.rows.is_empty());
            let delete = Request {
                namespace: Vec::new(), target_id: first.config.id.clone(),
                table: tables[a].into(), operation: Operation::Delete,
                keys: vec![0], result: joined,
            };
            assert_eq!(result_apply::apply(first, &delete, flag()).await.unwrap().affected, 1);
            assert!(sql(first, &format!("SELECT label FROM {} WHERE id=1", tables[a])).await.rows.is_empty());
            first.rollback().await.unwrap();
            assert_eq!(sql(first, &format!("SELECT label FROM {} WHERE id=1", tables[a])).await.rows,
                vec![vec![Value::Text(format!("\u{65e5}\u{672c}\u{8a9e}{a}"))]]);
            eprintln!("pair DB{a}+DB{b}: JOIN/comparison/insert/update/delete/rollback OK");
        }
    }
    for (i, session) in sessions.iter_mut().enumerate() {
        if session.config.kind == DbKind::Odbc {
            sql(session, &format!("DROP TABLE {}", tables[i])).await;
        }
    }
}
