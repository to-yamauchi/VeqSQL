#![cfg(feature = "sqlite")]
use safesql_core::{ConnConfig, DbKind, QueryResult, Session, Value};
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
        odbc_conn_str: String::new(),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
    }
}
async fn native(s: &mut Session, sql: &str) -> QueryResult {
    s.run_script(sql, &[]).await.remove(0).unwrap()
}
async fn setup() -> (Session, Session) {
    let mut a = Session::open(config("Target")).await.unwrap();
    let mut b = Session::open(config("Source")).await.unwrap();
    native(
        &mut a,
        "CREATE TABLE t(id integer PRIMARY KEY,label text,n integer)",
    )
    .await;
    native(
        &mut b,
        "CREATE TABLE input(id integer PRIMARY KEY,label text,n integer)",
    )
    .await;
    native(
        &mut b,
        "INSERT INTO input VALUES(1,'日本語',10),(2,NULL,20)",
    )
    .await;
    (a, b)
}
async fn run(a: &mut Session, b: &mut Session, sql: &str) -> safesql_core::Result<QueryResult> {
    safesql_core::federated_dml::execute(
        sql,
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

async fn preview(
    a: &mut Session,
    b: &mut Session,
    sql: &str,
) -> safesql_core::Result<safesql_core::federated_dml::Prepared> {
    safesql_core::federated_dml::prepare(
        sql,
        &[],
        &mut [a, b],
        Arc::new(AtomicBool::new(false)),
        100000,
        64 * 1024 * 1024,
        100000,
        None,
        None,
    )
    .await
}

#[tokio::test]
async fn approved_rows_are_frozen_and_preview_does_not_write() {
    let (mut a, mut b) = setup().await;
    native(&mut a, "INSERT INTO t VALUES(1,'元の値',1),(2,'元の値',2)").await;
    let prepared = preview(
        &mut a,
        &mut b,
        "UPDATE Target.t AS t SET label=s.label FROM Source.input AS s WHERE t.id=s.id",
    )
    .await
    .unwrap();
    assert!(!a.in_transaction());
    assert_eq!(
        native(&mut a, "SELECT label FROM t WHERE id=1").await.rows[0][0],
        Value::Text("元の値".into())
    );
    native(
        &mut b,
        "UPDATE input SET label='確認後に変わった参照元' WHERE id=1",
    )
    .await;
    assert_eq!(
        safesql_core::federated_dml::apply_prepared(
            &mut a,
            prepared,
            Arc::new(AtomicBool::new(false))
        )
        .await
        .unwrap()
        .affected,
        2
    );
    assert_eq!(
        native(&mut a, "SELECT label FROM t WHERE id=1").await.rows[0][0],
        Value::Text("日本語".into())
    );
    a.rollback().await.unwrap();
    assert_eq!(
        native(&mut a, "SELECT label FROM t WHERE id=1").await.rows[0][0],
        Value::Text("元の値".into())
    );
}

#[tokio::test]
async fn changes_after_preview_abort_and_roll_back_preceding_rows() {
    let (mut a, mut b) = setup().await;
    native(&mut a, "INSERT INTO t VALUES(1,'元の値',1),(2,'元の値',2)").await;
    let prepared = preview(
        &mut a,
        &mut b,
        "UPDATE Target.t AS t SET n=s.n FROM Source.input AS s WHERE t.id=s.id",
    )
    .await
    .unwrap();
    native(&mut a, "UPDATE t SET label='別の更新' WHERE id=2").await;
    assert!(safesql_core::federated_dml::apply_prepared(
        &mut a,
        prepared,
        Arc::new(AtomicBool::new(false))
    )
    .await
    .is_err());
    assert!(!a.in_transaction());
    let rows = native(&mut a, "SELECT n,label FROM t ORDER BY id")
        .await
        .rows;
    assert_eq!(
        rows,
        vec![
            vec![Value::Int(1), Value::Text("元の値".into())],
            vec![Value::Int(2), Value::Text("別の更新".into())]
        ]
    );
}

#[tokio::test]
async fn case_insensitive_collation_cannot_hide_changes_after_preview() {
    let (mut a, mut b) = setup().await;
    native(&mut a,"CREATE TABLE cases(id integer PRIMARY KEY,label text COLLATE NOCASE); INSERT INTO cases VALUES(1,'ORIGINAL')").await;
    let prepared = preview(
        &mut a,
        &mut b,
        "UPDATE Target.cases SET label='approved' WHERE id=1",
    )
    .await
    .unwrap();
    native(&mut a, "UPDATE cases SET label='original' WHERE id=1").await;
    assert!(safesql_core::federated_dml::apply_prepared(
        &mut a,
        prepared,
        Arc::new(AtomicBool::new(false))
    )
    .await
    .is_err());
    assert_eq!(
        native(&mut a, "SELECT label FROM cases").await.rows[0][0],
        Value::Text("original".into())
    );
    assert!(!a.in_transaction());
}

#[tokio::test]
async fn reconnecting_to_the_same_configuration_invalidates_preview() {
    let (mut a, mut b) = setup().await;
    let prepared = preview(
        &mut a,
        &mut b,
        "INSERT INTO Target.t(id,label,n) SELECT id,label,n FROM Source.input",
    )
    .await
    .unwrap();
    let mut replacement = Session::open(a.config.clone()).await.unwrap();
    native(
        &mut replacement,
        "CREATE TABLE t(id integer PRIMARY KEY,label text,n integer)",
    )
    .await;
    assert!(safesql_core::federated_dml::apply_prepared(
        &mut replacement,
        prepared,
        Arc::new(AtomicBool::new(false))
    )
    .await
    .is_err());
    assert!(!replacement.in_transaction());
    assert!(native(&mut replacement, "SELECT id FROM t")
        .await
        .rows
        .is_empty());
}

#[tokio::test]
async fn primary_key_changes_after_preview_prevent_updates() {
    let (mut a, mut b) = setup().await;
    native(&mut a, "INSERT INTO t VALUES(1,'元の値',1)").await;
    let prepared = preview(
        &mut a,
        &mut b,
        "UPDATE Target.t AS t SET label=s.label FROM Source.input AS s WHERE t.id=s.id",
    )
    .await
    .unwrap();
    native(&mut a,"DROP TABLE t; CREATE TABLE t(id integer,label text,n integer PRIMARY KEY); INSERT INTO t VALUES(1,'別の表',1)").await;
    assert!(safesql_core::federated_dml::apply_prepared(
        &mut a,
        prepared,
        Arc::new(AtomicBool::new(false))
    )
    .await
    .is_err());
    assert!(!a.in_transaction());
    assert_eq!(
        native(&mut a, "SELECT label FROM t").await.rows[0][0],
        Value::Text("別の表".into())
    );
}

#[tokio::test]
async fn zero_rows_and_cancelled_previews_never_open_write_transactions() {
    let (mut a, mut b) = setup().await;
    let prepared = preview(&mut a, &mut b, "UPDATE Target.t SET n=10 WHERE id=999")
        .await
        .unwrap();
    assert_eq!(prepared.request.result.rows.len(), 0);
    assert_eq!(
        safesql_core::federated_dml::apply_prepared(
            &mut a,
            prepared,
            Arc::new(AtomicBool::new(false))
        )
        .await
        .unwrap()
        .affected,
        0
    );
    assert!(!a.in_transaction());
    assert!(safesql_core::federated_dml::prepare(
        "INSERT INTO Target.t(id,label,n) SELECT id,label,n FROM Source.input",
        &[],
        &mut [&mut a, &mut b],
        Arc::new(AtomicBool::new(true)),
        100000,
        64 * 1024 * 1024,
        100000,
        None,
        None
    )
    .await
    .is_err());
    assert!(!a.in_transaction());
    for sql in ["UPDATE Target.t SET n=1", "DELETE FROM Target.t"] {
        assert!(safesql_core::federated_dml::plan(sql).is_err());
    }
}
#[tokio::test]
async fn insert_select_values_update_from_and_delete_using_are_real_sql() {
    let (mut a, mut b) = setup().await;
    assert_eq!(
        run(
            &mut a,
            &mut b,
            "INSERT INTO \"Target\".t(id,label,n) SELECT id,label,n FROM \"Source\".input"
        )
        .await
        .unwrap()
        .affected,
        2
    );
    assert!(a.in_transaction());
    a.commit().await.unwrap();
    assert_eq!(run(&mut a,&mut b,"UPDATE \"Target\".t AS t SET n=s.n+5,label=s.label FROM \"Source\".input AS s WHERE t.id=s.id").await.unwrap().affected,2);
    assert_eq!(
        native(&mut a, "SELECT n FROM t WHERE id=1").await.rows[0][0],
        Value::Int(15)
    );
    a.rollback().await.unwrap();
    assert_eq!(
        native(&mut a, "SELECT n FROM t WHERE id=1").await.rows[0][0],
        Value::Int(10)
    );
    assert_eq!(
        run(
            &mut a,
            &mut b,
            "DELETE FROM \"Target\".t AS t USING \"Source\".input AS s WHERE t.id=s.id AND s.n=10"
        )
        .await
        .unwrap()
        .affected,
        1
    );
    a.rollback().await.unwrap();
    assert_eq!(
        run(
            &mut a,
            &mut b,
            "INSERT INTO \"Target\".t(id,label,n) VALUES(3,'values',30),(4,NULL,40)"
        )
        .await
        .unwrap()
        .affected,
        2
    );
    a.rollback().await.unwrap();
    assert_eq!(
        native(&mut a, "SELECT COUNT(*) FROM t").await.rows[0][0],
        Value::Int(2)
    );
    assert_eq!(
        native(&mut b, "SELECT COUNT(*) FROM input").await.rows[0][0],
        Value::Int(2)
    );
}
#[tokio::test]
async fn qualified_names_and_duplicate_join_keys_are_checked() {
    let (mut a, mut b) = setup().await;
    run(
        &mut a,
        &mut b,
        "INSERT INTO \"Target\".main.t(id,label,n) SELECT id,label,n FROM \"Source\".main.input",
    )
    .await
    .unwrap();
    a.commit().await.unwrap();
    let result=run(&mut a,&mut b,"SELECT t.id,s.label FROM \"Target\".main.t AS t JOIN \"Source\".main.input AS s ON t.id=s.id").await.unwrap();
    assert_eq!(result.rows.len(), 2);
    let result = run(
        &mut a,
        &mut b,
        "SELECT \"Target\".main.t.id FROM \"Target\".main.t",
    )
    .await
    .unwrap();
    assert_eq!(result.rows.len(), 2);
    assert!(run(&mut a,&mut b,"UPDATE \"Target\".main.t AS t SET label=s.label FROM \"Source\".main.input AS s WHERE t.id=1").await.is_err());
    assert!(!a.in_transaction());
    a.config.read_only = true;
    assert!(run(&mut a, &mut b, "DELETE FROM \"Target\".t")
        .await
        .is_err());
    assert_eq!(
        native(&mut a, "SELECT COUNT(*) FROM t").await.rows[0][0],
        Value::Int(2)
    );
}
#[tokio::test]
async fn insert_failure_rolls_back_all_rows_and_no_primary_key_is_rejected() {
    let (mut a, mut b) = setup().await;
    native(&mut a, "INSERT INTO t VALUES(2,'existing',5)").await;
    assert!(run(
        &mut a,
        &mut b,
        "INSERT INTO \"Target\".t(id,label,n) SELECT id,label,n FROM \"Source\".input ORDER BY id"
    )
    .await
    .is_err());
    assert!(!a.in_transaction());
    assert_eq!(
        native(&mut a, "SELECT COUNT(*) FROM t").await.rows[0][0],
        Value::Int(1)
    );
    native(&mut a, "CREATE TABLE no_pk(id integer,label text)").await;
    assert!(run(&mut a, &mut b, "DELETE FROM \"Target\".no_pk")
        .await
        .is_err());
    assert!(run(&mut a, &mut b, "UPDATE \"Target\".t SET id=3")
        .await
        .is_err());
    assert!(run(
        &mut a,
        &mut b,
        "INSERT OR REPLACE INTO \"Target\".t(id) VALUES(2)"
    )
    .await
    .is_err());
}

#[tokio::test]
async fn named_parameters_and_optimistic_snapshot_protect_existing_rows() {
    let (mut a, mut b) = setup().await;
    let params = vec![safesql_core::Param {
        name: "label".into(),
        ty: safesql_core::ParamType::Text,
        value: Some("x'); DELETE FROM t;--".into()),
    }];
    safesql_core::federated_dml::execute(
        "INSERT INTO \"Target\".t(id,label,n) SELECT id,:label,n FROM \"Source\".input WHERE id=1",
        &params,
        &mut [&mut a, &mut b],
        Arc::new(AtomicBool::new(false)),
        1000,
        1_000_000,
        1000,
        None,
        None,
    )
    .await
    .unwrap();
    a.commit().await.unwrap();
    assert_eq!(
        native(&mut a, "SELECT label FROM t").await.rows[0][0],
        Value::Text("x'); DELETE FROM t;--".into())
    );
    let before = native(&mut a, "SELECT id,label,n FROM t").await;
    native(&mut a, "UPDATE t SET n=999 WHERE id=1").await;
    let request = safesql_core::result_apply::Request {
        target_id: a.config.id.clone(),
        table: "t".into(),
        namespace: vec![],
        operation: safesql_core::result_apply::Operation::Update,
        keys: vec![0],
        result: QueryResult {
            columns: vec!["id".into(), "n".into()],
            rows: vec![vec![Value::Int(1), Value::Int(15)]],
            ..Default::default()
        },
    };
    assert!(safesql_core::result_apply::apply_with_snapshot(
        &mut a,
        &request,
        &before,
        Arc::new(AtomicBool::new(false))
    )
    .await
    .is_err());
    assert_eq!(
        native(&mut a, "SELECT n FROM t").await.rows[0][0],
        Value::Int(999)
    );
    assert!(!a.in_transaction());
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
#[tokio::test]
#[ignore = "Requires dedicated DB in VEQSQL_TEST_TARGET_JSON"]
async fn real_database_direct_dml_and_qualified_names() {
    use safesql_core::federated_names::quoted;
    let mut c: ConnConfig =
        serde_json::from_str(&std::env::var("VEQSQL_TEST_TARGET_JSON").unwrap()).unwrap();
    c.name = "Target".into();
    c.password = std::env::var("VEQSQL_TEST_TARGET_PASSWORD").ok();
    let kind = c.kind;
    let database = c.database.clone();
    let mut a = if kind == DbKind::Odbc {
        Session::open_experimental_odbc(
            c,
            std::path::Path::new(&std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap()),
        )
        .await
        .unwrap()
    } else {
        Session::open(c).await.unwrap()
    };
    let (_, mut b) = setup().await;
    let parts = match kind {
        DbKind::Postgres => {
            native(&mut a, "CREATE SCHEMA IF NOT EXISTS veq_direct_schema").await;
            vec!["veq_direct_schema".into(), "veq_direct".into()]
        }
        DbKind::Mysql => vec![database, "veq_direct".into()],
        DbKind::Mssql => vec!["master".into(), "dbo".into(), "veq_direct".into()],
        _ => vec!["veq_direct".into()],
    };
    let table = quoted(kind, &parts).unwrap();
    let relation = format!(
        "\"Target\".{}",
        parts
            .iter()
            .map(|p| format!("\"{p}\""))
            .collect::<Vec<_>>()
            .join(".")
    );
    if kind == DbKind::Odbc {
        let tables = a
            .list_children(&["db:Target".into(), "folder:tables".into()])
            .await
            .unwrap();
        if tables.iter().any(|n| n.label == "veq_direct") {
            native(&mut a, &format!("DROP TABLE {table}")).await;
        }
    } else {
        native(&mut a, &format!("DROP TABLE IF EXISTS {table}")).await;
    }
    let create=match kind {
        DbKind::Postgres=>format!("CREATE TABLE {table}(id integer PRIMARY KEY,label varchar(80),n integer,active boolean,d date,amount numeric(30,6))"),
        DbKind::Mysql=>format!("CREATE TABLE {table}(id integer PRIMARY KEY,label varchar(80),n integer,active boolean,d date,amount decimal(30,6) unsigned) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"),
        DbKind::Mssql=>format!("CREATE TABLE {table}(id int PRIMARY KEY,label nvarchar(80),n int,active bit,d date,amount decimal(30,6))"),
        DbKind::Odbc=>format!("CREATE TABLE {table}(id LONG PRIMARY KEY,label TEXT(80),n LONG,active YESNO,d DATETIME)"),_=>unreachable!(),
    };
    native(&mut a, &create).await;
    assert_eq!(
        run(
            &mut a,
            &mut b,
            &format!(
                "INSERT INTO {relation}(id,label,n) SELECT id,label,n FROM \"Source\".main.input"
            )
        )
        .await
        .unwrap()
        .affected,
        2
    );
    assert!(a.in_transaction());
    a.commit().await.unwrap();
    let initialize = match kind {
        DbKind::Odbc => format!("UPDATE {table} SET active=-1,d=#2026-11-21#"),
        DbKind::Postgres => format!(
            "UPDATE {table} SET active=true,d='2026-11-21',amount=123456789012345678901234.123456"
        ),
        _ => format!(
            "UPDATE {table} SET active=1,d='2026-11-21',amount=123456789012345678901234.123456"
        ),
    };
    native(&mut a, &initialize).await;
    assert_eq!(run(&mut a,&mut b,&format!("UPDATE {relation} AS t SET n=s.n+5,label=s.label FROM \"Source\".main.input AS s WHERE t.id=s.id")).await.unwrap().affected,2);
    assert_eq!(
        native(&mut a, &format!("SELECT n FROM {table} WHERE id=1"))
            .await
            .rows[0][0],
        Value::Int(15)
    );
    a.rollback().await.unwrap();
    assert_eq!(
        native(&mut a, &format!("SELECT n FROM {table} WHERE id=1"))
            .await
            .rows[0][0],
        Value::Int(10)
    );
    assert_eq!(run(&mut a,&mut b,&format!("DELETE FROM {relation} AS t USING \"Source\".main.input AS s WHERE t.id=s.id AND s.n=10")).await.unwrap().affected,1);
    a.rollback().await.unwrap();
    assert_eq!(
        run(
            &mut a,
            &mut b,
            &format!("INSERT INTO {relation}(id,label,n) VALUES(3,'values',30),(4,NULL,40)")
        )
        .await
        .unwrap()
        .affected,
        2
    );
    a.rollback().await.unwrap();
    assert!(run(
        &mut a,
        &mut b,
        &format!("INSERT INTO {relation}(id,label,n) VALUES(3,'temporary',30),(1,'duplicate',0)")
    )
    .await
    .is_err());
    assert_eq!(
        native(&mut a, &format!("SELECT COUNT(*) FROM {table}"))
            .await
            .rows[0][0],
        Value::Int(2)
    );
    if kind != DbKind::Odbc {
        let before = native(&mut a, &format!("SELECT * FROM {table} WHERE id=1")).await;
        native(
            &mut a,
            &format!("UPDATE {table} SET amount=123456789012345678901234.123457 WHERE id=1"),
        )
        .await;
        let request = safesql_core::result_apply::Request {
            target_id: a.config.id.clone(),
            namespace: parts[..parts.len() - 1].to_vec(),
            table: parts.last().unwrap().clone(),
            operation: safesql_core::result_apply::Operation::Update,
            keys: vec![0],
            result: QueryResult {
                columns: vec!["id".into(), "n".into()],
                rows: vec![vec![Value::Int(1), Value::Int(99)]],
                ..Default::default()
            },
        };
        assert!(safesql_core::result_apply::apply_with_snapshot(
            &mut a,
            &request,
            &before,
            Arc::new(AtomicBool::new(false))
        )
        .await
        .is_err());
        assert_eq!(
            native(&mut a, &format!("SELECT n FROM {table} WHERE id=1"))
                .await
                .rows[0][0],
            Value::Int(10)
        );
        assert!(run(
            &mut a,
            &mut b,
            &format!("UPDATE {relation} SET amount=amount+0.01 WHERE id=1")
        )
        .await
        .is_err());
    }
    if kind == DbKind::Odbc {
        // Actual supplied Access sample includes memo, nulls, and true stored as -1.
        assert_eq!(run(&mut a,&mut b,"UPDATE \"Target\".Customers AS c SET City=s.label FROM \"Source\".input AS s WHERE c.CustomerID=s.id").await.unwrap().affected,2);
        a.rollback().await.unwrap();
    } else {
        let other = match kind {
            DbKind::Postgres => {
                native(&mut a, "CREATE SCHEMA IF NOT EXISTS veq_direct_other").await;
                vec!["veq_direct_other".into(), "veq_direct".into()]
            }
            DbKind::Mysql => {
                native(
                    &mut a,
                    "CREATE DATABASE IF NOT EXISTS veq_direct_other CHARACTER SET utf8mb4",
                )
                .await;
                vec!["veq_direct_other".into(), "veq_direct".into()]
            }
            DbKind::Mssql => {
                native(&mut a,"IF SCHEMA_ID('veq_direct_other') IS NULL EXEC('CREATE SCHEMA veq_direct_other')").await;
                vec![
                    "master".into(),
                    "veq_direct_other".into(),
                    "veq_direct".into(),
                ]
            }
            _ => unreachable!(),
        };
        let other_table = quoted(kind, &other).unwrap();
        let other_relation = format!(
            "\"Target\".{}",
            other
                .iter()
                .map(|p| format!("\"{p}\""))
                .collect::<Vec<_>>()
                .join(".")
        );
        let _ = a
            .run_script(&format!("DROP TABLE {other_table}"), &[])
            .await;
        native(
            &mut a,
            &format!("CREATE TABLE {other_table}(id integer PRIMARY KEY,n integer)"),
        )
        .await;
        native(&mut a, &format!("INSERT INTO {other_table} VALUES(1,777)")).await;
        let join = run(
            &mut a,
            &mut b,
            &format!("SELECT a.n,b.n FROM {relation} AS a JOIN {other_relation} AS b ON a.id=b.id"),
        )
        .await
        .unwrap();
        assert_eq!(join.rows, vec![vec![Value::Int(10), Value::Int(777)]]);
        native(&mut a, &format!("DROP TABLE {other_table}")).await;
    }
    if kind == DbKind::Mysql {
        let on = "SET SESSION autocommit=0";
        let off = "SET SESSION autocommit=1";
        native(&mut a, on).await;
        run(&mut a, &mut b, &format!("SELECT id FROM {relation}"))
            .await
            .unwrap();
        assert!(a.in_transaction());
        a.rollback().await.unwrap();
        native(&mut a, off).await;
    }
    native(&mut a, &format!("DROP TABLE {table}")).await;
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
#[tokio::test]
#[ignore = "Requires dedicated Access sample and local SQLite sample"]
async fn supplied_sample_files_execute_insert_update_and_delete() {
    let mut c: ConnConfig =
        serde_json::from_str(&std::env::var("VEQSQL_TEST_TARGET_JSON").unwrap()).unwrap();
    assert_eq!(c.kind, DbKind::Odbc);
    c.name = "Accessサンプル".into();
    c.password = Some(String::new());
    let mut a = Session::open_experimental_odbc(
        c,
        std::path::Path::new(&std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap()),
    )
    .await
    .unwrap();
    let mut c = config("SQLiteサンプル");
    c.database = std::env::var("VEQSQL_TEST_SAMPLE_SQLITE").unwrap();
    c.read_only = true;
    let mut b = Session::open(c).await.unwrap();
    let insert = include_str!("../../samples/CrossDatabase/02-insert-source.sql");
    let update = include_str!("../../samples/CrossDatabase/04-update.sql");
    let delete = include_str!("../../samples/CrossDatabase/05-delete.sql");
    assert_eq!(run(&mut a, &mut b, insert).await.unwrap().affected, 1);
    a.commit().await.unwrap();
    assert_eq!(run(&mut a, &mut b, update).await.unwrap().affected, 3);
    a.rollback().await.unwrap();
    assert_eq!(run(&mut a, &mut b, delete).await.unwrap().affected, 1);
    a.rollback().await.unwrap();
    assert_eq!(
        native(
            &mut a,
            "SELECT CustomerName FROM Customers WHERE CustomerID=101"
        )
        .await
        .rows
        .len(),
        1
    );
    native(&mut a, "DELETE FROM Customers WHERE CustomerID=101").await;
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
#[tokio::test]
#[ignore = "Requires seven dedicated database configurations"]
async fn every_database_pair_supports_direct_insert_update_delete() {
    let configs: Vec<ConnConfig> = serde_json::from_str(&std::env::var("VEQSQL_TEST_TARGETS_JSON").unwrap()).unwrap();
    assert_eq!(configs.len(), 7);
    run_direct_matrix(configs).await;
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
#[tokio::test]
#[ignore = "Requires five dedicated database configurations"]
async fn five_database_pairs_support_direct_insert_update_delete() {
    let configs: Vec<ConnConfig> = serde_json::from_str(&std::env::var("VEQSQL_TEST_FIVE_TARGETS_JSON").unwrap()).unwrap();
    assert_eq!(configs.len(), 5);
    run_direct_matrix(configs).await;
}

#[cfg(all(windows, feature = "odbc-worker-experimental"))]
async fn run_direct_matrix(configs: Vec<ConnConfig>) {
    let mut sessions = Vec::new();
    let mut tables = Vec::new();
    for (i, mut config) in configs.into_iter().enumerate() {
        config.id = format!("matrix-{i}");
        config.name = format!("DB{i}");
        config.password = Some(if config.kind == DbKind::Mssql {
            std::env::var("VEQSQL_TEST_MSSQL_PASSWORD").unwrap()
        } else if safesql_core::drivers::experimental_is_oracle(&config) {
            std::env::var("VEQSQL_TEST_ORACLE_PASSWORD").unwrap()
        } else {
            String::new()
        });
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros();
        let table = format!(
            "{}veq_m_{suffix}",
            if config.kind == DbKind::Mssql {
                "#"
            } else {
                ""
            }
        );
        let oracle = safesql_core::drivers::experimental_is_oracle(&config);
        let native_table = if oracle {
            format!("\"{table}\"")
        } else {
            table.clone()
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
            DbKind::Mysql=>format!("CREATE TEMPORARY TABLE {table}(id int PRIMARY KEY,label varchar(80) COLLATE utf8mb4_general_ci) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"),
            DbKind::Postgres=>format!("CREATE TEMP TABLE {table}(id integer PRIMARY KEY,label varchar(80))"),
            DbKind::Mssql=>format!("CREATE TABLE {table}(id int PRIMARY KEY,label nvarchar(80) COLLATE Latin1_General_100_CI_AS)"),
            DbKind::Odbc if oracle=>format!("CREATE TABLE {native_table}(\"id\" NUMBER(9) PRIMARY KEY,\"label\" NVARCHAR2(80))"),
            DbKind::Odbc=>format!("CREATE TABLE {table}(id LONG PRIMARY KEY,label TEXT(80))"),
            _=>format!("CREATE TABLE {table}(id integer PRIMARY KEY,label text COLLATE NOCASE)"),
        };
        native(&mut session, &create).await;
        let args = [safesql_core::Param {
            name: "label".into(),
            ty: safesql_core::ParamType::Text,
            value: Some(format!("日本語{i}")),
        }];
        for r in session
            .run_script(
                &format!("INSERT INTO {native_table} VALUES(1,:label)"),
                &args,
            )
            .await
        {
            r.unwrap();
        }
        sessions.push(session);
        tables.push(table);
    }
    for (index, session) in sessions.iter_mut().enumerate() {
        let oracle = safesql_core::drivers::experimental_is_oracle(&session.config);
        let native_table = if oracle {
            format!("\"{}\"", tables[index])
        } else {
            tables[index].clone()
        };
        let label = if oracle { "\"label\"" } else { "label" };
        if oracle {
            native(session, "ALTER SESSION SET NLS_COMP=LINGUISTIC").await;
            native(session, "ALTER SESSION SET NLS_SORT=BINARY_CI").await;
        }
        native(
            session,
            &format!("UPDATE {native_table} SET {label}='ORIGINAL'"),
        )
        .await;
        let prepared = safesql_core::federated_dml::prepare(
            &format!(
                "UPDATE \"DB{index}\".\"{}\" SET label='APPROVED' WHERE id=1",
                tables[index]
            ),
            &[],
            &mut [&mut *session],
            Arc::new(AtomicBool::new(false)),
            100000,
            64 * 1024 * 1024,
            100000,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(!session.in_transaction());
        native(
            session,
            &format!("UPDATE {native_table} SET {label}='original'"),
        )
        .await;
        assert!(
            safesql_core::federated_dml::apply_prepared(
                session,
                prepared,
                Arc::new(AtomicBool::new(false))
            )
            .await
            .is_err(),
            "DB{index} must reject changes even under case-insensitive collation"
        );
        assert!(!session.in_transaction());
        assert_eq!(
            native(session, &format!("SELECT {label} FROM {native_table}"))
                .await
                .rows[0][0],
            Value::Text("original".into())
        );
        let args = [safesql_core::Param {
            name: "label".into(),
            ty: safesql_core::ParamType::Text,
            value: Some(format!("日本語{index}")),
        }];
        for result in session
            .run_script(&format!("UPDATE {native_table} SET {label}=:label"), &args)
            .await
        {
            result.unwrap();
        }
        if oracle {
            native(session, "ALTER SESSION SET NLS_COMP=BINARY").await;
            native(session, "ALTER SESSION SET NLS_SORT=BINARY").await;
        }
        eprintln!("DB{index}: preview without write / changed case rejected / rollback verified");
    }
    if sessions.len() == 7 {
        let oracle_index = 6;
        let qualified = format!("\"DB6\".\"SAFESQL_TEST\".\"{}\"", tables[oracle_index]);
        let sql = format!(
            "SELECT o.label,s.label FROM {qualified} o JOIN \"DB0\".\"{}\" s ON o.id=s.id",
            tables[0]
        );
        let mut refs = sessions.iter_mut().collect::<Vec<_>>();
        let result = safesql_core::federated::execute(
            &sql,
            &[],
            &mut refs,
            Arc::new(AtomicBool::new(false)),
            100000,
            64 * 1024 * 1024,
            100000,
        )
        .await
        .unwrap();
        assert_eq!(
            result.rows,
            vec![vec![
                Value::Text("日本語6".into()),
                Value::Text("日本語0".into())
            ]]
        );
        let result = safesql_core::federated_dml::execute(
            &format!(
                "UPDATE {qualified} AS o SET label=s.label FROM \"DB0\".\"{}\" s WHERE o.id=s.id",
                tables[0]
            ),
            &[],
            &mut refs,
            Arc::new(AtomicBool::new(false)),
            100000,
            64 * 1024 * 1024,
            100000,
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(result.affected, 1);
        sessions[oracle_index].rollback().await.unwrap();
        eprintln!("Oracle owner-qualified SELECT / UPDATE / rollback OK");
    }
    let count = sessions.len();
    let last = count - 1;
    let from = (0..sessions.len())
        .map(|i| {
            let relation = format!("\"DB{i}\".\"{}\" AS t{i}", tables[i]);
            if i == 0 {
                relation
            } else {
                format!("JOIN {relation} ON t0.id=t{i}.id")
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let columns = (0..sessions.len())
        .map(|i| format!("t{i}.label"))
        .collect::<Vec<_>>()
        .join(",");
    {
        let mut refs = sessions.iter_mut().collect::<Vec<_>>();
        let result = safesql_core::federated_dml::execute(
            &format!("SELECT {columns} FROM {from}"),
            &[],
            &mut refs,
            Arc::new(AtomicBool::new(false)),
            100000,
            64 * 1024 * 1024,
            100000,
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            result.rows,
            vec![(0..count)
                .map(|i| Value::Text(format!("日本語{i}")))
                .collect::<Vec<_>>()]
        );
        eprintln!("all configured databases joined: SELECT exact OK");
    }
    for target_index in 0..sessions.len() {
        let target = format!("\"DB{target_index}\".\"{}\"", tables[target_index]);
        for sql in [
            format!("INSERT INTO {target}(id,label) SELECT t0.id+100,t{last}.label FROM {from}"),
            format!("UPDATE {target} AS dst SET label=src.label FROM (SELECT t0.id,t{last}.label FROM {from}) AS src WHERE dst.id=src.id"),
            format!("DELETE FROM {target} AS dst WHERE EXISTS(SELECT 1 FROM {from} WHERE t0.id=dst.id)"),
        ] {
            let mut refs=sessions.iter_mut().collect::<Vec<_>>();
            let result=safesql_core::federated_dml::execute(&sql,&[],&mut refs,Arc::new(AtomicBool::new(false)),100000,64*1024*1024,100000,None,None).await.unwrap();
            assert_eq!(result.affected,1,"{sql}");
            sessions[target_index].rollback().await.unwrap();
        }
        eprintln!("all configured joined -> DB{target_index}: INSERT/UPDATE/DELETE/rollback OK");
    }
    for a in 0..sessions.len() {
        for b in a + 1..sessions.len() {
            let (left, right) = sessions.split_at_mut(b);
            for reverse in [false, true] {
                let (first, second, x, y) = if reverse {
                    (&mut right[0], &mut left[a], b, a)
                } else {
                    (&mut left[a], &mut right[0], a, b)
                };
                let t = format!("\"DB{x}\".\"{}\"", tables[x]);
                let s = format!("\"DB{y}\".\"{}\"", tables[y]);
                let capture = if safesql_core::drivers::experimental_is_oracle(&first.config) {
                    format!("SELECT \"id\",\"label\" FROM \"{}\"", tables[x])
                } else {
                    format!("SELECT id,label FROM {}", tables[x])
                };
                let before = native(first, &capture).await;
                assert_eq!(
                    run(
                        first,
                        second,
                        &format!("UPDATE {t} AS a SET label=b.label FROM {s} AS b WHERE a.id=b.id")
                    )
                    .await
                    .unwrap()
                    .affected,
                    1
                );
                assert_eq!(
                    native(
                        first,
                        &if safesql_core::drivers::experimental_is_oracle(&first.config) {
                            format!("SELECT \"label\" FROM \"{}\"", tables[x])
                        } else {
                            format!("SELECT label FROM {}", tables[x])
                        }
                    )
                    .await
                    .rows[0][0],
                    Value::Text(format!("日本語{y}"))
                );
                let after = native(first, &capture).await;
                let comparison = safesql_core::comparison::compare(&before, &after, &[0]).unwrap();
                assert_eq!(comparison.before[0].changed, vec![false, true]);
                assert_eq!(comparison.after[0].changed, vec![false, true]);
                first.rollback().await.unwrap();
                assert_eq!(
                    run(
                        first,
                        second,
                        &format!("INSERT INTO {t}(id,label) SELECT b.id+100,b.label FROM {s} AS b")
                    )
                    .await
                    .unwrap()
                    .affected,
                    1
                );
                first.rollback().await.unwrap();
                assert_eq!(
                    run(
                        first,
                        second,
                        &format!("DELETE FROM {t} AS a USING {s} AS b WHERE a.id=b.id")
                    )
                    .await
                    .unwrap()
                    .affected,
                    1
                );
                first.rollback().await.unwrap();
                assert_eq!(
                    native(
                        first,
                        &if safesql_core::drivers::experimental_is_oracle(&first.config) {
                            format!("SELECT \"label\" FROM \"{}\"", tables[x])
                        } else {
                            format!("SELECT label FROM {}", tables[x])
                        }
                    )
                    .await
                    .rows[0][0],
                    Value::Text(format!("日本語{x}"))
                );
                eprintln!("direct SQL DB{x} <- DB{y}: INSERT/UPDATE/DELETE/comparison/rollback OK");
            }
        }
    }
    for (i, session) in sessions.iter_mut().enumerate() {
        if session.config.kind == DbKind::Odbc {
            let table = if safesql_core::drivers::experimental_is_oracle(&session.config) {
                format!("\"{}\"", tables[i])
            } else {
                tables[i].clone()
            };
            native(session, &format!("DROP TABLE {table}")).await;
        }
    }
}
