#![cfg(all(
    feature = "sqlite",
    feature = "postgres",
    feature = "mysql",
    feature = "mssql"
))]

use calamine::{Data, Reader, Xlsx};
use safesql_core::{ConnConfig, DbKind, QueryResult, Session, Value};
use std::{env, fs, io::Cursor, path::Path, time::Duration};

fn sql(root: &Path, file: &str) -> String {
    fs::read_to_string(root.join(file)).unwrap_or_else(|error| panic!("{file}: {error}"))
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Int(value) => *value as f64,
        Value::Float(value) => *value,
        Value::Text(value) => value.parse().expect("numeric result"),
        _ => panic!("expected a number, got {value:?}"),
    }
}

async fn editor_sql(session: &mut Session, statement: &str) -> QueryResult {
    let mut results = session
        .run_script_with_auto_transaction(statement, &[], None)
        .await;
    assert_eq!(results.len(), 1, "expected one SQL result");
    results
        .remove(0)
        .unwrap_or_else(|err| panic!("{statement}: {err}"))
}

async fn open(config: &ConnConfig) -> Session {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(90);
    loop {
        let attempt =
            tokio::time::timeout(Duration::from_secs(5), Session::open(config.clone())).await;
        match attempt {
            Ok(Ok(session)) => return session,
            Ok(Err(error)) if tokio::time::Instant::now() >= deadline => {
                panic!("{} connection: {error}", config.name)
            }
            Err(_) if tokio::time::Instant::now() >= deadline => {
                panic!("{} connection timed out", config.name)
            }
            _ => tokio::time::sleep(Duration::from_secs(2)).await,
        }
    }
}

#[tokio::test]
#[ignore = "run from the desktop build kit with dedicated sample databases"]
async fn desktop_sample_db() {
    let root = env::var("VEQSQL_SMOKE_FIXTURE").expect("sample directory");
    let root = Path::new(&root);
    let engine = env::var("VEQSQL_SMOKE_ENGINE").expect("sample DB engine");
    let scratch = tempfile::tempdir().unwrap();
    let mut config = ConnConfig {
        id: format!("desktop-db-smoke-{engine}"),
        name: engine.clone(),
        kind: DbKind::Sqlite,
        host: "127.0.0.1".into(),
        port: None,
        database: "veqsql_test".into(),
        user: "veqsql".into(),
        odbc_conn_str: String::new(),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: env::var("VEQSQL_TEST_PASSWORD").ok(),
    };
    match engine.as_str() {
        "sqlite" => {
            let db = scratch.path().join("veqsql-test.sqlite");
            fs::copy(root.join("sqlite/veqsql-test.sqlite"), &db).unwrap();
            config.database = db.to_str().expect("UTF-8 database path").into();
        }
        "postgres" => (config.kind, config.port) = (DbKind::Postgres, Some(15432)),
        "mysql" => (config.kind, config.port) = (DbKind::Mysql, Some(13306)),
        "mariadb" => (config.kind, config.port) = (DbKind::Mysql, Some(13307)),
        "sqlserver" => {
            config.kind = DbKind::Mssql;
            config.host = env::var("VEQSQL_SQLSERVER_HOST").expect("SQL Server host");
            config.port = Some(
                env::var("VEQSQL_SQLSERVER_PORT")
                    .unwrap_or_else(|_| "1433".into())
                    .parse()
                    .expect("SQL Server port"),
            );
            config.user = env::var("VEQSQL_SQLSERVER_USER").expect("SQL Server login");
            config.password =
                Some(env::var("VEQSQL_SQLSERVER_PASSWORD").expect("SQL Server password"));
        }
        _ => panic!("unknown sample DB engine: {engine}"),
    }
    let mut session = open(&config).await;
    if engine == "sqlserver" && env::var_os("VEQSQL_SQLSERVER_SEED").is_some() {
        // CREATE TABLE is first and has no IF NOT EXISTS, so existing tables stop the script.
        for result in session
            .run_script(&sql(root, "sqlserver/01-setup.sql"), &[])
            .await
        {
            result.expect("initialize a dedicated empty veqsql_test database");
        }
    }

    let join = editor_sql(&mut session, &sql(root, "00-SELECT-test.sql")).await;
    assert_eq!(join.rows.len(), 4);
    assert_eq!(join.rows[0][1], Value::Text("青空商店".into()));
    assert_eq!(join.rows[1][6], Value::Null);
    let summary = editor_sql(&mut session, &sql(root, "sql/11-summary.sql")).await;
    assert_eq!(number(&summary.rows[0][0]), 3.0);
    assert_eq!(number(&summary.rows[0][1]), 6550.0);
    assert!(
        !session.in_transaction(),
        "SELECT should not open a transaction"
    );

    let read_order = sql(root, "sql/21-check-order.sql");
    let update_order = sql(root, "sql/20-update-order.sql");
    let original = editor_sql(&mut session, &read_order).await;
    assert_eq!(number(&original.rows[0][1]), 1200.50);
    assert_eq!(editor_sql(&mut session, &update_order).await.affected, 1);
    assert!(
        session.in_transaction(),
        "UPDATE should leave a transaction open"
    );
    assert_eq!(
        number(&editor_sql(&mut session, &read_order).await.rows[0][1]),
        1300.50
    );
    session.rollback().await.unwrap();
    assert!(!session.in_transaction());
    assert_eq!(
        number(&editor_sql(&mut session, &read_order).await.rows[0][1]),
        1200.50
    );

    if config.kind == DbKind::Mysql {
        editor_sql(&mut session, &update_order).await;
        let ddl = session
            .run_script_with_auto_transaction(
                "CREATE TABLE veqsql_smoke_must_not_exist (id INT)",
                &[],
                None,
            )
            .await;
        assert!(matches!(
            &ddl[..],
            [Err(safesql_core::Error::Transaction(_))]
        ));
        assert!(session.in_transaction());
        session.rollback().await.unwrap();
        assert_eq!(
            number(&editor_sql(&mut session, &read_order).await.rows[0][1]),
            1200.50
        );
    }

    // Commit a no-op update to exercise finalization without changing the fixture.
    assert_eq!(
        editor_sql(
            &mut session,
            "UPDATE veqsql_test_orders SET amount=amount WHERE order_id=101"
        )
        .await
        .columns
        .len(),
        0
    );
    assert!(session.in_transaction());
    session.commit().await.unwrap();
    assert!(!session.in_transaction());

    let bytes = safesql_core::excel::to_xlsx_bytes(&[("Orders".into(), join)]).unwrap();
    let mut workbook: Xlsx<_> = calamine::open_workbook_from_rs(Cursor::new(bytes)).unwrap();
    let sheet = workbook.worksheet_range("Orders").unwrap();
    assert_eq!(sheet.height(), 5);
    assert_eq!(sheet.get((1, 1)), Some(&Data::String("青空商店".into())));
    println!(
        "PASS {engine}: connect, JOIN, aggregation, automatic transaction, rollback, commit, XLSX"
    );
}
