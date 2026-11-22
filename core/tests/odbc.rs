#![cfg(all(feature = "odbc", windows))]
//! 専用のAccessテストファイルで手動実行する結合テスト。
use safesql_core::{drivers, BindValue, ConnConfig, DbKind, Error, Session, Value};

fn config() -> ConnConfig {
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH")
        .expect("専用Accessテストファイルを指定してください");
    ConnConfig {
        id: format!("safesql-odbc-test-{}", std::process::id()),
        name: "odbc-test".into(),
        kind: DbKind::Odbc,
        host: String::new(),
        port: None,
        database: String::new(),
        user: String::new(),
        odbc_conn_str: format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None,
        password: None,
    }
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_formatting_preserves_query_results() {
    use safesql_core::{format::format_sql, Param, ParamType};
    let mut session = Session::open(config()).await.unwrap();
    for result in session.run_script("CREATE TABLE safesql_format_test (id LONG, [名前] TEXT(40), d DATETIME); INSERT INTO safesql_format_test VALUES (1, '日本語', #2026-11-20#); INSERT INTO safesql_format_test VALUES (2, 'two', #2026-11-21#)", &[]).await { result.unwrap(); }
    let parameter = Param {
        name: "minimum".into(),
        ty: ParamType::Int,
        value: Some("1".into()),
    };
    for sql in [
        "select id from safesql_format_test where id=:minimum",
        "select id,[名前] from safesql_format_test where id>=:minimum order by id",
        "select IIF(id=1,'a,b',[名前]) as label from safesql_format_test order by id",
        "select [名前] -- 日本語コメント\nfrom safesql_format_test where id=:minimum",
        "select id from safesql_format_test where d=#2026-11-20#",
    ] {
        let formatted = format_sql(sql);
        let before = session
            .run_script(sql, std::slice::from_ref(&parameter))
            .await
            .remove(0)
            .unwrap();
        let after = session
            .run_script(&formatted, std::slice::from_ref(&parameter))
            .await
            .remove(0)
            .unwrap();
        assert_eq!(after.columns, before.columns, "{sql} -> {formatted}");
        assert_eq!(after.rows, before.rows, "{sql} -> {formatted}");
        assert_eq!(format_sql(&formatted), formatted, "{sql}");
    }
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_federated_payload_long_text_and_overflow() {
    use safesql_core::federated::Staging;
    use sqlx::Row;
    let cfg = config();
    let mut driver = drivers::connect(&cfg).await.unwrap();
    for name in ["safesql_fed_memo", "safesql_fed_too_long"] {
        driver
            .execute(&format!("CREATE TABLE [{name}] (body MEMO)"), &[], 10)
            .await
            .unwrap();
    }
    let value = "あ".repeat(100_001);
    driver
        .execute(
            "INSERT INTO [safesql_fed_memo] VALUES (?)",
            &[BindValue::Text(value.clone())],
            10,
        )
        .await
        .unwrap();
    driver
        .execute(
            "INSERT INTO [safesql_fed_too_long] VALUES (?)",
            &[BindValue::Text("あ".repeat(1_000_001))],
            10,
        )
        .await
        .unwrap();
    drop(driver);
    let mut session = Session::open(cfg).await.unwrap();
    let mut stage = Staging::new(10, 8_000_000).await.unwrap();
    stage.add_source("A").await.unwrap();
    session
        .stage_table("A", "safesql_fed_memo", &mut stage)
        .await
        .unwrap();
    let mut conn = stage.finish().unwrap();
    let row = sqlx::query("SELECT body FROM A.safesql_fed_memo")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>(0), value);
    let mut too_long = Staging::new(10, 8_000_000).await.unwrap();
    too_long.add_source("A").await.unwrap();
    assert!(session
        .stage_table("A", "safesql_fed_too_long", &mut too_long)
        .await
        .is_err());
    assert!(too_long.finish().is_err());
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_federated_payload_binary_and_null() {
    use odbc_api::IntoParameter;
    use safesql_core::federated::Staging;
    use sqlx::Row;
    let cfg = config();
    let expected = (0..12_345).map(|n| (n % 256) as u8).collect::<Vec<_>>();
    {
        let conn = odbc_api::environment()
            .unwrap()
            .connect_with_connection_string(
                &cfg.odbc_conn_str,
                odbc_api::ConnectionOptions::default(),
            )
            .unwrap();
        conn.execute(
            "CREATE TABLE [safesql_fed_binary] (id LONG, data LONGBINARY)",
            (),
            None,
        )
        .unwrap();
        let data = odbc_api::parameter::WithDataType {
            value: expected.clone().into_parameter(),
            data_type: odbc_api::DataType::LongVarbinary {
                length: std::num::NonZeroUsize::new(expected.len()),
            },
        };
        conn.execute(
            "INSERT INTO [safesql_fed_binary] (id,data) VALUES (1,?)",
            (&data,),
            None,
        )
        .unwrap();
        conn.execute(
            "INSERT INTO [safesql_fed_binary] (id,data) VALUES (2,NULL)",
            (),
            None,
        )
        .unwrap();
        conn.execute(
            "CREATE TABLE [safesql_fed_binary_big] (data LONGBINARY)",
            (),
            None,
        )
        .unwrap();
        let big = odbc_api::parameter::WithDataType {
            value: vec![0x5a; 1_000_001].into_parameter(),
            data_type: odbc_api::DataType::LongVarbinary {
                length: std::num::NonZeroUsize::new(1_000_001),
            },
        };
        conn.execute(
            "INSERT INTO [safesql_fed_binary_big] (data) VALUES (?)",
            (&big,),
            None,
        )
        .unwrap();
    }
    let mut session = Session::open(cfg).await.unwrap();
    let mut stage = Staging::new(10, 8_000_000).await.unwrap();
    stage.add_source("A").await.unwrap();
    session
        .stage_table("A", "safesql_fed_binary", &mut stage)
        .await
        .unwrap();
    let mut conn = stage.finish().unwrap();
    let rows = sqlx::query("SELECT data FROM A.safesql_fed_binary ORDER BY id")
        .fetch_all(&mut conn)
        .await
        .unwrap();
    assert_eq!(rows[0].get::<Vec<u8>, _>(0), expected);
    assert_eq!(rows[1].get::<Option<Vec<u8>>, _>(0), None);
    let mut too_big = Staging::new(10, 8_000_000).await.unwrap();
    too_big.add_source("A").await.unwrap();
    assert!(session
        .stage_table("A", "safesql_fed_binary_big", &mut too_big)
        .await
        .is_err());
    assert!(too_big.finish().is_err());
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_federated_rejects_fractional_seconds_instead_of_truncating() {
    use std::sync::{atomic::AtomicBool, Arc};
    let mut access = Session::open(config()).await.unwrap();
    for sql in [
        "CREATE TABLE [safesql_fraction] (id LONG, event_at DATETIME)",
        "INSERT INTO [safesql_fraction] VALUES (1, #2026-11-20 12:34:56#)",
        "INSERT INTO [safesql_fraction] VALUES (2, CDate(46346.52426068287))",
    ] {
        access.run_script(sql, &[]).await.remove(0).unwrap();
    }
    let result = safesql_core::federated::execute(
        "SELECT * FROM \"odbc-test\".safesql_fraction",
        &[],
        &mut [&mut access],
        Arc::new(AtomicBool::new(false)),
        100,
        100_000,
        100,
    )
    .await;
    assert!(
        matches!(result, Err(Error::Unsupported(ref message)) if message.contains("秒未満")),
        "{result:?}"
    );
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_federated_datetime_matches_sqlite_values() {
    use std::sync::{atomic::AtomicBool, Arc};
    let mut access = Session::open(config()).await.unwrap();
    for sql in [
        "CREATE TABLE [safesql_datetime] (id LONG, event_at DATETIME)",
        "INSERT INTO [safesql_datetime] VALUES (1, #2026-11-20 12:34:56#)",
        "INSERT INTO [safesql_datetime] VALUES (2, #2001-02-03#)",
        "INSERT INTO [safesql_datetime] VALUES (3, NULL)",
    ] {
        access.run_script(sql, &[]).await.remove(0).unwrap();
    }
    let mut sqlite_cfg = config();
    sqlite_cfg.id = "federated-date-sqlite".into();
    sqlite_cfg.name = "SQLite".into();
    sqlite_cfg.kind = DbKind::Sqlite;
    sqlite_cfg.database = ":memory:".into();
    sqlite_cfg.odbc_conn_str.clear();
    let mut sqlite = Session::open(sqlite_cfg).await.unwrap();
    for result in sqlite.run_script("CREATE TABLE events(id INTEGER, event_at TEXT); INSERT INTO events VALUES(1,'2026-11-20 12:34:56'),(2,'2001-02-03 00:00:00'),(3,NULL)", &[]).await { result.unwrap(); }
    let result = safesql_core::federated::execute(
        "SELECT a.id, a.event_at, b.id FROM \"odbc-test\".safesql_datetime a JOIN \"SQLite\".events b ON a.event_at = b.event_at ORDER BY a.id",
        &[], &mut [&mut access, &mut sqlite], Arc::new(AtomicBool::new(false)), 100, 100_000, 100,
    ).await.unwrap();
    assert_eq!(
        result.rows,
        vec![
            vec![
                Value::Int(1),
                Value::Text("2026-11-20 12:34:56".into()),
                Value::Int(1)
            ],
            vec![
                Value::Int(2),
                Value::Text("2001-02-03 00:00:00".into()),
                Value::Int(2)
            ],
        ]
    );
    let null_result = safesql_core::federated::execute(
        "SELECT id FROM \"odbc-test\".safesql_datetime WHERE event_at IS NULL",
        &[],
        &mut [&mut access],
        Arc::new(AtomicBool::new(false)),
        100,
        100_000,
        100,
    )
    .await
    .unwrap();
    assert_eq!(null_result.rows, vec![vec![Value::Int(3)]]);
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_federated_yesno_keeps_numeric_values_for_join() {
    use std::sync::{atomic::AtomicBool, Arc};
    let mut access = Session::open(config()).await.unwrap();
    for sql in [
        "CREATE TABLE [safesql_boolean] (id LONG, enabled YESNO)",
        "INSERT INTO [safesql_boolean] VALUES (1, TRUE)",
        "INSERT INTO [safesql_boolean] VALUES (2, FALSE)",
    ] {
        access.run_script(sql, &[]).await.remove(0).unwrap();
    }
    let mut sqlite_cfg = config();
    sqlite_cfg.id = "federated-bool-sqlite".into();
    sqlite_cfg.name = "SQLite".into();
    sqlite_cfg.kind = DbKind::Sqlite;
    sqlite_cfg.database = ":memory:".into();
    sqlite_cfg.odbc_conn_str.clear();
    let mut sqlite = Session::open(sqlite_cfg).await.unwrap();
    for result in sqlite.run_script("CREATE TABLE flags(value INTEGER, label TEXT); INSERT INTO flags VALUES(-1,'true'),(0,'false')", &[]).await { result.unwrap(); }
    let result = safesql_core::federated::execute(
        "SELECT a.id, a.enabled, b.label FROM \"odbc-test\".safesql_boolean a JOIN \"SQLite\".flags b ON a.enabled = b.value ORDER BY a.id",
        &[], &mut [&mut access, &mut sqlite], Arc::new(AtomicBool::new(false)), 100, 100_000, 100,
    ).await.unwrap();
    assert_eq!(
        result.rows,
        vec![
            vec![Value::Int(1), Value::Int(-1), Value::Text("true".into())],
            vec![Value::Int(2), Value::Int(0), Value::Text("false".into())],
        ]
    );
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_federated_stream_and_sqlite_join() {
    use std::sync::{atomic::AtomicBool, Arc};
    let mut access = Session::open(config()).await.unwrap();
    for result in access.run_script("CREATE TABLE [safesql_federated] (id LONG, label TEXT(80)); INSERT INTO [safesql_federated] VALUES (1,'山田'); INSERT INTO [safesql_federated] VALUES (2,NULL)", &[]).await { result.unwrap(); }
    let mut sqlite_cfg = config();
    sqlite_cfg.id = "federated-sqlite".into();
    sqlite_cfg.name = "SQLite".into();
    sqlite_cfg.kind = DbKind::Sqlite;
    sqlite_cfg.database = ":memory:".into();
    sqlite_cfg.odbc_conn_str.clear();
    let mut sqlite = Session::open(sqlite_cfg).await.unwrap();
    for result in sqlite.run_script("CREATE TABLE users(id INTEGER, dept TEXT); INSERT INTO users VALUES(1,'営業'),(2,'総務')", &[]).await { result.unwrap(); }
    let result = safesql_core::federated::execute("SELECT a.id, a.label, b.dept FROM \"odbc-test\".safesql_federated a JOIN \"SQLite\".users b ON a.id=b.id ORDER BY a.id", &[], &mut [&mut access, &mut sqlite], Arc::new(AtomicBool::new(false)), 100, 100_000, 100).await.unwrap();
    assert_eq!(
        result.rows,
        vec![
            vec![
                Value::Int(1),
                Value::Text("山田".into()),
                Value::Text("営業".into())
            ],
            vec![Value::Int(2), Value::Null, Value::Text("総務".into())]
        ]
    );
    access.begin().await.unwrap();
    access
        .run_script("INSERT INTO [safesql_federated] VALUES (3,'未確定')", &[])
        .await
        .remove(0)
        .unwrap();
    let pending = safesql_core::federated::execute(
        "SELECT label FROM \"odbc-test\".safesql_federated WHERE id=3",
        &[],
        &mut [&mut access],
        Arc::new(AtomicBool::new(false)),
        100,
        100_000,
        100,
    )
    .await
    .unwrap();
    assert_eq!(pending.rows, vec![vec![Value::Text("未確定".into())]]);
    assert!(access.in_transaction());
    let limited = safesql_core::federated::execute(
        "SELECT * FROM \"odbc-test\".safesql_federated",
        &[],
        &mut [&mut access],
        Arc::new(AtomicBool::new(false)),
        1,
        100_000,
        100,
    )
    .await;
    assert!(limited.is_err());
    assert!(access.transaction_state_uncertain());
    access.rollback().await.unwrap();
    let result = safesql_core::federated::execute(
        "SELECT * FROM \"odbc-test\".safesql_precise",
        &[],
        &mut [&mut access],
        Arc::new(AtomicBool::new(false)),
        100,
        100_000,
        100,
    )
    .await;
    assert!(matches!(result, Err(Error::Unsupported(_))));
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_comments_dates_and_bound_parameters_work_in_multiple_statements() {
    use safesql_core::{Param, ParamType};
    let mut session = Session::open(config()).await.unwrap();
    let setup = session
        .run_script(
            "CREATE TABLE [safesql_comment_test] (id LONG, label TEXT(40))",
            &[],
        )
        .await;
    assert!(setup.into_iter().all(|result| result.is_ok()));
    let params = [Param {
        name: "id".into(),
        ty: ParamType::Int,
        value: Some("1".into()),
    }];
    let script = "-- 先頭コメント :ignored\nINSERT INTO [safesql_comment_test] (id,label) VALUES (:id,'a--b');\n/* 中間コメント ; :ignored */ SELECT id, label, #2026-11-20 12:34:56# AS d FROM [safesql_comment_test] WHERE id=:id;\n-- 更新\nUPDATE [safesql_comment_test] SET label='c/*d*/' WHERE id=:id;\nSELECT label FROM [safesql_comment_test] WHERE id=:id";
    let mut outcomes = session.run_script(script, &params).await.into_iter();
    assert_eq!(outcomes.next().unwrap().unwrap().affected, 1);
    let before = outcomes.next().unwrap().unwrap();
    assert_eq!(before.rows[0][1], Value::Text("a--b".into()));
    assert_ne!(before.rows[0][2], Value::Null);
    assert_eq!(outcomes.next().unwrap().unwrap().affected, 1);
    let after = outcomes.next().unwrap().unwrap();
    assert_eq!(after.rows[0][0], Value::Text("c/*d*/".into()));
    assert!(outcomes.next().is_none());
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_structured_file_connection_opens_and_queries() {
    let mut cfg = config();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    cfg.odbc_conn_str = format!(
        "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={{{}}};SAFESQL_MODE={{access}};",
        path.replace('}', "}}")
    );
    let mut session = Session::open(cfg).await.unwrap();
    let result = session
        .run_script("SELECT COUNT(*) FROM safesql_view_source", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(0));
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn currency_preserves_four_decimal_places_in_json_and_excel() {
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;
    let mut session = Session::open(config()).await.unwrap();
    let result = session
        .run_script("SELECT CCur(1234.1234) AS amount", &[])
        .await
        .remove(0)
        .unwrap();
    let json = serde_json::to_string(&result).unwrap();
    let restored: safesql_core::QueryResult = serde_json::from_str(&json).unwrap();
    let bytes = safesql_core::excel::to_xlsx_bytes(&[("Access".into(), restored)]).unwrap();
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    let range = workbook.worksheet_range("Access").unwrap();
    assert_eq!(
        range.get_value((1, 0)),
        Some(&Data::String("1234.1234".into()))
    );
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_decimal_preserves_precision_through_json_and_excel() {
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;
    let mut session = Session::open(config()).await.unwrap();
    let result = session
        .run_script("SELECT amount FROM safesql_precise", &[])
        .await
        .remove(0)
        .unwrap();
    let json = serde_json::to_string(&result).unwrap();
    let restored: safesql_core::QueryResult = serde_json::from_str(&json).unwrap();
    let bytes = safesql_core::excel::to_xlsx_bytes(&[("Access".into(), restored)]).unwrap();
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    assert_eq!(
        workbook
            .worksheet_range("Access")
            .unwrap()
            .get_value((1, 0)),
        Some(&Data::String("12345678901234567890.1234".into()))
    );
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_error_keeps_state_unknown_until_rollback_and_allows_reuse() {
    let mut session = Session::open(config()).await.unwrap();
    let table = format!("safesql_recovery_{}", std::process::id());
    session
        .run_script(&format!("CREATE TABLE [{table}] (id LONG)"), &[])
        .await
        .remove(0)
        .unwrap();
    session.begin().await.unwrap();
    session
        .run_script(&format!("INSERT INTO [{table}] (id) VALUES (1)"), &[])
        .await
        .remove(0)
        .unwrap();
    let result = session
        .run_script("INSERT INTO safesql_missing_table (id) VALUES (1)", &[])
        .await;
    let message = result[0].as_ref().unwrap_err().to_string();
    assert!(message.contains("SQLSTATE:"), "{message}");
    assert!(!message.contains("safesql_missing_table"));
    assert!(session.transaction_state_uncertain());
    assert!(session.in_transaction());
    session.rollback().await.unwrap();
    assert!(!session.transaction_state_uncertain());
    let result = session
        .run_script(&format!("SELECT COUNT(*) FROM [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(0));
    session
        .run_script(&format!("DROP TABLE [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用Accessテストファイルと長時間クエリが必要"]
async fn access_script_stop_waits_for_current_query_and_skips_update() {
    let mut session = Session::open(config()).await.unwrap();
    let table = format!("safesql_stop_boundary_{}", std::process::id());
    session
        .run_script(&format!("CREATE TABLE [{table}] (id LONG)"), &[])
        .await
        .remove(0)
        .unwrap();
    for id in 1..=50 {
        session
            .run_script(&format!("INSERT INTO [{table}] (id) VALUES ({id})"), &[])
            .await
            .remove(0)
            .unwrap();
    }
    let flag = session.script_stop_flag();
    let request_flag = flag.clone();
    let requester = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(10));
        request_flag.store(true, std::sync::atomic::Ordering::Release);
    });
    let sql = format!("SELECT COUNT(*) FROM [{table}] AS a, [{table}] AS b, [{table}] AS c, [{table}] AS d; UPDATE [{table}] SET id=999 WHERE id=1");
    let results = session.run_script(&sql, &[]).await;
    requester.join().unwrap();
    assert_eq!(results.len(), 2);
    assert!(results[0].is_ok(), "現在のSQLは実行を完了する");
    assert!(matches!(results[1], Err(Error::Cancelled)));
    flag.store(false, std::sync::atomic::Ordering::Release);
    let result = session
        .run_script(&format!("SELECT COUNT(*) FROM [{table}] WHERE id=999"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(0));
    session
        .run_script(&format!("DROP TABLE [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用Accessテストファイルと2接続が必要"]
async fn access_stop_during_heavy_select_and_observe_other_connection() {
    let mut first = Session::open(config()).await.unwrap();
    let table = format!("safesql_parallel_probe_{}", std::process::id());
    first
        .run_script(&format!("CREATE TABLE [{table}] ([id] LONG)"), &[])
        .await
        .remove(0)
        .unwrap();
    for id in 1..=35 {
        first
            .run_script(&format!("INSERT INTO [{table}] ([id]) VALUES ({id})"), &[])
            .await
            .remove(0)
            .unwrap();
    }
    drop(first);
    let mut first = Session::open(config()).await.unwrap();
    let mut second = Session::open(config()).await.unwrap();
    let initial = second
        .run_script(&format!("SELECT COUNT(*) FROM [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(initial.rows[0][0], Value::Int(35));
    let flag = first.script_stop_flag();
    let sql = format!("SELECT COUNT(*) FROM [{table}] AS a, [{table}] AS b, [{table}] AS c, [{table}] AS d, [{table}] AS e; UPDATE [{table}] SET [id]=999 WHERE [id]=1");
    let running = tokio::spawn(async move {
        let results = first.run_script(&sql, &[]).await;
        (first, results)
    });
    tokio::task::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(100)))
        .await
        .unwrap();
    assert!(
        !running.is_finished(),
        "停止要求前に重いSQLが完了したため試験は不成立"
    );
    flag.store(true, std::sync::atomic::Ordering::Release);
    let started = std::time::Instant::now();
    let quick = second
        .run_script(&format!("SELECT COUNT(*) FROM [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    let quick_elapsed = started.elapsed();
    let heavy_still_running = !running.is_finished();
    eprintln!(
        "Access別接続SELECT: {}ms、重いSQL実行中={heavy_still_running}",
        quick_elapsed.as_millis()
    );
    assert_eq!(quick.rows[0][0], Value::Int(35));
    let (first, results) = running.await.unwrap();
    assert!(results[0].is_ok());
    assert!(matches!(results.get(1), Some(Err(Error::Cancelled))));
    flag.store(false, std::sync::atomic::Ordering::Release);
    let unchanged = second
        .run_script(
            &format!("SELECT COUNT(*) FROM [{table}] WHERE [id]=999"),
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    assert_eq!(unchanged.rows[0][0], Value::Int(0));
    drop(first);
    second
        .run_script(&format!("DROP TABLE [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用Accessテストファイルと2接続が必要"]
async fn access_locked_update_recovers_after_owner_rolls_back() {
    let mut owner = Session::open(config()).await.unwrap();
    let table = format!("safesql_lock_probe_{}", std::process::id());
    owner
        .run_script(
            &format!("CREATE TABLE [{table}] (id LONG, [value] LONG)"),
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    owner
        .run_script(
            &format!("INSERT INTO [{table}] (id, [value]) VALUES (1, 1)"),
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    // Accessは別接続への変更反映が遅れる場合がある。未コミット変更のない準備段階で接続を開き直す。
    drop(owner);
    let mut owner = Session::open(config()).await.unwrap();
    let mut contender = Session::open(config()).await.unwrap();
    let baseline = contender
        .run_script(&format!("SELECT [value] FROM [{table}] WHERE id=1"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(
        baseline.rows[0][0],
        Value::Int(1),
        "競合前に初期データが見えること"
    );
    owner.begin().await.unwrap();
    owner
        .run_script(&format!("UPDATE [{table}] SET [value]=2 WHERE id=1"), &[])
        .await
        .remove(0)
        .unwrap();
    let update = format!("UPDATE [{table}] SET [value]=3 WHERE id=1");
    let (result, owner_rollback) = tokio::join!(
        async {
            let start = std::time::Instant::now();
            let result = contender.run_script(&update, &[]).await.remove(0);
            (result, start.elapsed())
        },
        async {
            tokio::task::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_secs(2)))
                .await
                .unwrap();
            owner.rollback().await
        }
    );
    owner_rollback.unwrap();
    let (outcome, elapsed) = result;
    let expected = if let Ok(result) = outcome {
        eprintln!(
            "Accessロック競合: 更新成功、影響 {}行、経過 {}ms",
            result.affected,
            elapsed.as_millis()
        );
        assert_eq!(result.affected, 1, "競合対象の更新が成功したこと");
        3
    } else {
        eprintln!(
            "Accessロック競合: 更新エラー、経過 {}ms",
            elapsed.as_millis()
        );
        assert!(contender.transaction_state_uncertain());
        contender.rollback().await.unwrap();
        1
    };
    let result = contender
        .run_script(&format!("SELECT [value] FROM [{table}] WHERE id=1"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(expected));
    assert!(!contender.transaction_state_uncertain());
    drop(contender);
    owner
        .run_script(&format!("DROP TABLE [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用AccessテストファイルとACE OLE DBが必要"]
async fn access_metadata_does_not_discard_uncommitted_changes() {
    let mut session = Session::open(config()).await.unwrap();
    let table = format!("safesql_metadata_tx_{}", std::process::id());
    session.run_script(&format!("CREATE TABLE [{table}] ([id] LONG NOT NULL, [v] LONG, CONSTRAINT [safesql_meta_pk] PRIMARY KEY ([id]))"), &[]).await.remove(0).unwrap();
    session
        .run_script(
            &format!("INSERT INTO [{table}] ([id], [v]) VALUES (1, 10)"),
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    session.begin().await.unwrap();
    session
        .run_script(&format!("UPDATE [{table}] SET [v]=20 WHERE [id]=1"), &[])
        .await
        .remove(0)
        .unwrap();
    let columns = session
        .list_children(&[
            "db:odbc-test".into(),
            "folder:tables".into(),
            format!("table:{table}"),
        ])
        .await
        .unwrap();
    let id = columns
        .iter()
        .find(|column| column.label == "id")
        .expect("列が見えること");
    assert!(
        id.pk
            || id
                .comment
                .as_deref()
                .is_some_and(|comment| comment.contains("主キー情報は取得できません")),
        "主キーまたは取得不能を正しく報告すること"
    );
    eprintln!(
        "未コミット中の主キー情報: {}",
        if id.pk {
            "取得成功"
        } else {
            "取得不能を表示"
        }
    );
    let folders = session
        .list_children(&["db:odbc-test".into()])
        .await
        .unwrap();
    let indexes = folders
        .iter()
        .find(|node| node.key == "folder:indexes")
        .expect("インデックスまたは取得不能を表示すること");
    eprintln!("未コミット中のインデックス: {}", indexes.label);
    if indexes.label == "インデックス" {
        let entries = session
            .list_children(&["db:odbc-test".into(), "folder:indexes".into()])
            .await
            .unwrap();
        assert!(
            entries
                .iter()
                .any(|node| node.sub.as_deref() == Some(table.as_str())),
            "対象テーブルのインデックスを取得すること"
        );
    }
    assert!(session.in_transaction());
    let uncommitted = session
        .run_script(&format!("SELECT [v] FROM [{table}] WHERE [id]=1"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(uncommitted.rows[0][0], Value::Int(20));
    session.rollback().await.unwrap();
    let restored = session
        .run_script(&format!("SELECT [v] FROM [{table}] WHERE [id]=1"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(restored.rows[0][0], Value::Int(10));
    session
        .run_script(&format!("DROP TABLE [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用Accessテストファイルが必要"]
async fn access_result_budget_prevents_following_update() {
    let mut session = Session::open(config()).await.unwrap();
    let table = format!("safesql_limit_{}", std::process::id());
    session
        .run_script(
            &format!("CREATE TABLE [{table}] (id LONG); INSERT INTO [{table}] VALUES (1)"),
            &[],
        )
        .await
        .into_iter()
        .for_each(|r| {
            r.unwrap();
        });
    session.max_script_result_bytes = 1;
    let outcomes = session
        .run_script(
            &format!("SELECT id FROM [{table}]; UPDATE [{table}] SET id=2"),
            &[],
        )
        .await;
    assert_eq!(outcomes.len(), 2);
    assert!(outcomes[1]
        .as_ref()
        .unwrap_err()
        .to_string()
        .contains("後続SQLは実行されませんでした"));
    session.max_script_result_bytes = safesql_core::types::MAX_SCRIPT_RESULT_BYTES;
    let result = session
        .run_script(&format!("SELECT id FROM [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(1));
    session
        .run_script(&format!("DROP TABLE [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用Accessテストファイルと約50MBの空き領域が必要"]
async fn access_large_result_is_limited_with_warning() {
    use safesql_core::{Param, ParamType};
    let mut session = Session::open(config()).await.unwrap();
    let table = format!("safesql_large_{}", std::process::id());
    let seed = format!("safesql_large_seed_{}", std::process::id());
    session
        .run_script(&format!("CREATE TABLE [{table}] (payload LONGTEXT)"), &[])
        .await
        .remove(0)
        .unwrap();
    session
        .run_script(&format!("CREATE TABLE [{seed}] (payload LONGTEXT)"), &[])
        .await
        .remove(0)
        .unwrap();
    let param = Param {
        name: "text".into(),
        ty: ParamType::Text,
        value: Some("x".repeat(90_000)),
    };
    eprintln!("Access大量結果試験: 固定データ作成");
    for _ in 0..8 {
        session
            .run_script(
                &format!("INSERT INTO [{seed}] (payload) VALUES (:text)"),
                std::slice::from_ref(&param),
            )
            .await
            .remove(0)
            .unwrap();
    }
    eprintln!("Access大量結果試験: 512行作成");
    session
        .run_script(
            &format!("INSERT INTO [{table}] (payload) SELECT a.payload FROM [{seed}] AS a, [{seed}] AS b, [{seed}] AS c"),
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    let initial = session
        .run_script(&format!("SELECT COUNT(*) FROM [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(initial.rows[0][0], Value::Int(512));
    eprintln!("Access大量結果試験: 容量上限まで取得");
    session.begin().await.unwrap();
    let result = session
        .run_script(&format!("SELECT payload FROM [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    assert!(result.truncated);
    assert!(result.rows.len() < 512);
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning.contains("容量上限")));
    assert!(session.in_transaction());
    eprintln!("Access大量結果試験: 接続の再利用");
    let follow_up = session
        .run_script(&format!("SELECT COUNT(*) FROM [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(follow_up.rows.len(), 1);
    assert!(session.in_transaction());
    session.rollback().await.unwrap();
    assert!(!session.in_transaction());
    session
        .run_script(&format!("DROP TABLE [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    session
        .run_script(&format!("DROP TABLE [{seed}]"), &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用Accessテストファイル、ACE OLE DB、Node.jsが必要"]
async fn generated_ddl_quotes_access_column_and_primary_key() {
    let mut driver = drivers::connect(&config()).await.unwrap();
    let table = format!("safesql_ddl_{}", std::process::id());
    let sentinel = format!("safesql_guard_{}", std::process::id());
    let column = format!("x\"; DROP TABLE {sentinel};--");
    driver
        .execute(&format!("CREATE TABLE [{sentinel}] (id LONG)"), &[], 10)
        .await
        .unwrap();
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/tests/ddl_emit.cjs");
    let output = std::process::Command::new("node")
        .arg(script)
        .args([
            "odbc",
            "test",
            "dbo",
            &table,
            &column,
            "Driver={Microsoft Access Driver (*.mdb, *.accdb)};",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "DDL生成に失敗しました");
    let ddl = String::from_utf8(output.stdout).unwrap();
    driver.execute(&ddl, &[], 10).await.unwrap();
    let cols = driver
        .list_children(&[
            "db:odbc-test".into(),
            "folder:tables".into(),
            format!("table:{table}"),
        ])
        .await
        .unwrap();
    let composite_table = format!("safesql_composite_{}", std::process::id());
    let composite = std::process::Command::new("node")
        .arg(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/tests/ddl_emit.cjs"))
        .args([
            "odbc",
            "test",
            "dbo",
            &composite_table,
            "x;y",
            "Driver={Microsoft Access Driver (*.mdb, *.accdb)};",
            "select",
        ])
        .output()
        .unwrap();
    assert!(composite.status.success());
    driver
        .execute(&String::from_utf8(composite.stdout).unwrap(), &[], 10)
        .await
        .unwrap();
    let composite_cols = driver
        .list_children(&[
            "db:odbc-test".into(),
            "folder:tables".into(),
            format!("table:{composite_table}"),
        ])
        .await
        .unwrap();
    let quoted_table = format!("safesql_quoted_{}", std::process::id());
    let quoted = std::process::Command::new("node")
        .arg(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/tests/ddl_emit.cjs"))
        .args([
            "odbc",
            "test",
            "dbo",
            &quoted_table,
            &column,
            "Driver={Microsoft Access Driver (*.mdb, *.accdb)};",
            "select",
        ])
        .output()
        .unwrap();
    assert!(quoted.status.success());
    let ddl = String::from_utf8(quoted.stdout).unwrap();
    let mut session = Session::open(config()).await.unwrap();
    let results = session.run_script(&ddl, &[]).await;
    assert_eq!(results.len(), 2);
    for result in results {
        result.unwrap();
    }
    let quoted_cols = session
        .list_children(&[
            "db:odbc-test".into(),
            "folder:tables".into(),
            format!("table:{quoted_table}"),
        ])
        .await
        .unwrap();
    session
        .run_script(&format!("DROP TABLE [{quoted_table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    drop(session);
    let guard = driver
        .execute(&format!("SELECT COUNT(*) FROM [{sentinel}]"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE [{table}]"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE [{sentinel}]"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE [{composite_table}]"), &[], 10)
        .await
        .unwrap();
    assert!(cols.iter().any(|n| n.label == column && n.pk));
    assert!(composite_cols.iter().any(|n| n.label == "x;y" && n.pk));
    assert!(composite_cols.iter().any(|n| n.label == "select" && n.pk));
    assert!(
        quoted_cols.iter().any(|n| n.label == column && n.pk),
        "取得結果: {quoted_cols:?}"
    );
    assert!(quoted_cols.iter().any(|n| n.label == "select" && n.pk));
    assert_eq!(guard.rows, vec![vec![Value::Int(0)]]);
}

#[tokio::test]
#[ignore = "専用のAccessテストファイルが必要"]
async fn dropping_access_session_rolls_back_uncommitted_changes() {
    let cfg = config();
    let table = format!("safesql_disconnect_{}", std::process::id());
    let mut session = Session::open(cfg.clone()).await.unwrap();
    session
        .run_script(&format!("CREATE TABLE [{table}] ([id] LONG)"), &[])
        .await
        .remove(0)
        .unwrap();
    session
        .run_script(&format!("INSERT INTO [{table}] ([id]) VALUES (1)"), &[])
        .await
        .remove(0)
        .unwrap();
    session.begin().await.unwrap();
    session
        .run_script(&format!("UPDATE [{table}] SET [id] = 2"), &[])
        .await
        .remove(0)
        .unwrap();
    tokio::task::spawn_blocking(move || drop(session))
        .await
        .unwrap();
    let mut reopened = Session::open(cfg).await.unwrap();
    let rows = reopened
        .run_script(&format!("SELECT [id] FROM [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    reopened
        .run_script(&format!("DROP TABLE [{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(rows.rows, vec![vec![Value::Int(1)]]);
}

#[tokio::test]
#[ignore = "safesql_acceptance_view クエリを作成した専用Accessテストファイルが必要"]
async fn access_view_tree_and_schema() {
    let mut driver = drivers::connect(&config()).await.unwrap();
    let view = "safesql_acceptance_view";
    let folders = driver.list_children(&["db:odbc-test".into()]).await;
    let views = driver
        .list_children(&["db:odbc-test".into(), "folder:views".into()])
        .await;
    let columns = driver
        .list_children(&[
            "db:odbc-test".into(),
            "folder:views".into(),
            format!("view:{view}"),
        ])
        .await;
    let schema = driver.schema().await;
    assert!(folders.unwrap().iter().any(|n| n.key == "folder:views"));
    assert!(views.unwrap().iter().any(|n| n.label == view));
    assert_eq!(
        columns
            .unwrap()
            .iter()
            .map(|n| n.label.as_str())
            .collect::<Vec<_>>(),
        ["番号", "名前"]
    );
    assert!(schema
        .unwrap()
        .tables
        .iter()
        .any(|(name, cols)| name == view && cols == &["番号", "名前"]));
}

#[tokio::test]
#[ignore = "パスワード付き専用Accessテストファイルと一時パスワードが必要"]
async fn access_password_is_supplied_separately() {
    let path = std::env::var("SAFESQL_TEST_ACCESS_PROTECTED_PATH")
        .expect("保護された専用Accessファイルを指定してください");
    let password = std::env::var("SAFESQL_TEST_ACCESS_PASSWORD")
        .expect("テスト用パスワードを指定してください");
    let mut cfg = config();
    cfg.odbc_conn_str = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    cfg.password = Some(format!("{password}_wrong"));
    let error = match drivers::connect(&cfg).await {
        Ok(_) => panic!("誤ったパスワードで接続できました"),
        Err(error) => error.to_string(),
    };
    assert!(!error.contains(&password));
    cfg.password = Some(password);
    let mut session = Session::open(cfg.clone()).await.unwrap();
    let result = session
        .run_script("SELECT 1 AS n", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(1));
    drop(session);
    let mut driver = drivers::connect(&cfg).await.unwrap();
    let table = format!("safesql_protected_{}", std::process::id());
    driver
        .execute(
            &format!("CREATE TABLE [{table}] ([番号] LONG PRIMARY KEY, [別] LONG)"),
            &[],
            10,
        )
        .await
        .unwrap();
    driver
        .execute(
            &format!("CREATE INDEX [safesql_protected_index] ON [{table}] ([別])"),
            &[],
            10,
        )
        .await
        .unwrap();
    let cols = driver
        .list_children(&[
            "db:odbc-test".into(),
            "folder:tables".into(),
            format!("table:{table}"),
        ])
        .await
        .unwrap();
    let indexes = driver
        .list_children(&["db:odbc-test".into(), "folder:indexes".into()])
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE [{table}]"), &[], 10)
        .await
        .unwrap();
    assert!(cols.iter().any(|node| node.label == "番号" && node.pk));
    assert!(
        indexes
            .iter()
            .any(|node| node.label == "safesql_protected_index"
                && node.sub.as_deref() == Some(&table))
    );
}

#[tokio::test]
#[ignore = "専用のAccessテストファイルが必要"]
async fn read_only_driver_rejects_direct_updates() {
    let cfg = config();
    let mut writer = drivers::connect(&cfg).await.unwrap();
    let table = format!("safesql_readonly_{}", std::process::id());
    writer
        .execute(&format!("CREATE TABLE [{table}] ([id] LONG)"), &[], 10)
        .await
        .unwrap();
    writer
        .execute(&format!("INSERT INTO [{table}] ([id]) VALUES (1)"), &[], 10)
        .await
        .unwrap();
    drop(writer);
    let mut readonly = cfg.clone();
    readonly.read_only = true;
    let mut reader = drivers::connect(&readonly).await.unwrap();
    let rejected = reader
        .execute(&format!("DELETE FROM [{table}]"), &[], 10)
        .await;
    let copy = format!("{table}_copy");
    let into = reader
        .execute(
            &format!("SELECT [id]\nINTO [{copy}] FROM [{table}]"),
            &[],
            10,
        )
        .await;
    let read = reader
        .execute(&format!("SELECT [id] FROM [{table}]"), &[], 10)
        .await;
    drop(reader);
    let mut writer = drivers::connect(&cfg).await.unwrap();
    let tables = writer
        .list_children(&["db:odbc-test".into(), "folder:tables".into()])
        .await
        .unwrap();
    writer
        .execute(&format!("DROP TABLE [{table}]"), &[], 10)
        .await
        .unwrap();
    assert!(rejected.is_err());
    assert!(into.is_err());
    assert!(!tables.iter().any(|n| n.label == copy));
    assert_eq!(read.unwrap().rows[0][0], Value::Int(1));
}

#[tokio::test]
#[ignore = "専用のAccessテストファイルが必要"]
async fn access_unicode_parameters_and_transactions() {
    let mut driver = drivers::connect(&config()).await.unwrap();
    let table = format!("safesql_{}", std::process::id());
    driver
        .execute(
            &format!("CREATE TABLE [{table}] ([番号] LONG PRIMARY KEY, [名前] TEXT(255))"),
            &[],
            10,
        )
        .await
        .unwrap();
    async {
        driver
            .execute(
                &format!("INSERT INTO [{table}] ([番号], [名前]) VALUES (?, ?)"),
                &[BindValue::Int(7), BindValue::Text("日本語".into())],
                10,
            )
            .await
            .unwrap();
        let r = driver
            .execute(&format!("SELECT [番号], [名前] FROM [{table}]"), &[], 10)
            .await
            .unwrap();
        assert_eq!(r.rows[0], vec![Value::Int(7), Value::Text("日本語".into())]);
        let dbs = driver.list_children(&[]).await.unwrap();
        assert_eq!(dbs[0].key, "db:odbc-test");
        let folders = driver
            .list_children(&["db:odbc-test".into()])
            .await
            .unwrap();
        assert!(folders.iter().any(|n| n.key == "folder:tables"));
        let tables = driver
            .list_children(&["db:odbc-test".into(), "folder:tables".into()])
            .await
            .unwrap();
        assert!(tables.iter().any(|n| n.label == table));
        let cols = driver
            .list_children(&[
                "db:odbc-test".into(),
                "folder:tables".into(),
                format!("table:{table}"),
            ])
            .await
            .unwrap();
        assert_eq!(
            cols.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(),
            ["番号", "名前"]
        );
        if !cols[0].pk {
            assert!(cols[0]
                .comment
                .as_deref()
                .unwrap_or_default()
                .contains("主キー情報は取得できません"));
        }
        assert!(!cols[1].pk);
        let schema = driver.schema().await.unwrap();
        assert!(schema
            .tables
            .iter()
            .any(|(name, cols)| name == &table && cols == &["番号", "名前"]));
        let mut read_only = config();
        read_only.read_only = true;
        let mut session = Session::open(read_only).await.unwrap();
        assert!(matches!(
            session
                .run_script(&format!("DELETE FROM [{table}]"), &[])
                .await
                .remove(0),
            Err(Error::Sql(_))
        ));
        drop(session);
        driver.begin().await.unwrap();
        driver
            .execute(&format!("UPDATE [{table}] SET [番号] = 9"), &[], 10)
            .await
            .unwrap();
        driver.rollback().await.unwrap();
        let r = driver
            .execute(&format!("SELECT [番号] FROM [{table}]"), &[], 10)
            .await
            .unwrap();
        assert_eq!(r.rows[0][0], Value::Int(7));
        driver.begin().await.unwrap();
        let inserted = driver
            .execute(
                &format!("INSERT INTO [{table}] ([番号], [名前]) VALUES (?, ?)"),
                &[BindValue::Int(8), BindValue::Null],
                10,
            )
            .await
            .unwrap();
        assert_eq!(inserted.affected, 1);
        driver.commit().await.unwrap();
        let limited = driver
            .execute(
                &format!("SELECT [番号], [名前] FROM [{table}] ORDER BY [番号]"),
                &[],
                1,
            )
            .await
            .unwrap();
        assert_eq!(limited.rows.len(), 1);
        assert_eq!(limited.affected, 1);
        assert!(limited.truncated);
        let all = driver
            .execute(
                &format!("SELECT [番号], [名前] FROM [{table}] ORDER BY [番号]"),
                &[],
                10,
            )
            .await
            .unwrap();
        assert_eq!(all.rows[1], vec![Value::Int(8), Value::Null]);
        let deleted = driver
            .execute(&format!("DELETE FROM [{table}] WHERE [番号] = 8"), &[], 10)
            .await
            .unwrap();
        assert_eq!(deleted.affected, 1);
    }
    .await;
    driver
        .execute(&format!("DROP TABLE [{table}]"), &[], 10)
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "専用のAccessテストファイルが必要"]
async fn access_long_text_is_clipped_and_overflow_is_rejected() {
    let mut driver = drivers::connect(&config()).await.unwrap();
    let table = format!("safesql_long_{}", std::process::id());
    driver
        .execute(&format!("CREATE TABLE [{table}] ([本文] MEMO)"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(
            &format!("INSERT INTO [{table}] ([本文]) VALUES (?)"),
            &[BindValue::Text("あ".repeat(100_001))],
            10,
        )
        .await
        .unwrap();
    let result = driver
        .execute(&format!("SELECT [本文] FROM [{table}]"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE [{table}]"), &[], 10)
        .await
        .unwrap();
    let Value::Text(text) = &result.rows[0][0] else {
        panic!("文字列が必要")
    };
    assert_eq!(
        text.chars().count(),
        100_000 + "…(切り詰め)".chars().count()
    );
    assert!(text.ends_with("…(切り詰め)"));
    assert!(result.truncated);
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning.contains("セルの文字数上限")));
    assert!(safesql_core::comparison::compare(&result, &result, &[0]).is_err());
    assert!(driver
        .execute("SELECT ?", &[BindValue::Int(i64::MAX)], 10)
        .await
        .is_err());
}

#[tokio::test]
#[ignore = "専用のAccessテストファイルが必要"]
async fn access_binary_returns_original_length() {
    use odbc_api::IntoParameter;
    let cfg = config();
    let table = format!("safesql_binary_{}", std::process::id());
    {
        let env = odbc_api::environment().unwrap();
        let conn = env
            .connect_with_connection_string(
                &cfg.odbc_conn_str,
                odbc_api::ConnectionOptions::default(),
            )
            .unwrap();
        conn.execute(
            &format!("CREATE TABLE [{table}] ([data] LONGBINARY)"),
            (),
            None,
        )
        .unwrap();
        let data = odbc_api::parameter::WithDataType {
            value: vec![42u8; 12_345].into_parameter(),
            data_type: odbc_api::DataType::LongVarbinary {
                length: std::num::NonZeroUsize::new(12_345),
            },
        };
        conn.execute(
            &format!("INSERT INTO [{table}] ([data]) VALUES (?)"),
            (&data,),
            None,
        )
        .unwrap();
    }
    let mut driver = drivers::connect(&cfg).await.unwrap();
    let result = driver
        .execute(&format!("SELECT [data] FROM [{table}]"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE [{table}]"), &[], 10)
        .await
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Bytes(12_345));
}

#[tokio::test]
#[ignore = "専用のAccessテストファイルが必要"]
async fn access_binary_lengths_and_nulls_across_rows() {
    use odbc_api::IntoParameter;
    let cfg = config();
    let table = format!("safesql_binary_rows_{}", std::process::id());
    {
        let env = odbc_api::environment().unwrap();
        let conn = env
            .connect_with_connection_string(
                &cfg.odbc_conn_str,
                odbc_api::ConnectionOptions::default(),
            )
            .unwrap();
        conn.execute(
            &format!("CREATE TABLE [{table}] ([id] LONG, [data] LONGBINARY, [label] TEXT(50))"),
            (),
            None,
        )
        .unwrap();
        for (id, len) in [(1_i32, 1_usize), (2, 12_345), (3, 512)] {
            let data = odbc_api::parameter::WithDataType {
                value: vec![42u8; len].into_parameter(),
                data_type: odbc_api::DataType::LongVarbinary {
                    length: std::num::NonZeroUsize::new(len),
                },
            };
            conn.execute(
                &format!("INSERT INTO [{table}] ([id], [data], [label]) VALUES (?, ?, ? )"),
                (&id, &data, &"日本語".into_parameter()),
                None,
            )
            .unwrap();
        }
        conn.execute(
            &format!("INSERT INTO [{table}] ([id], [data], [label]) VALUES (4, NULL, NULL)"),
            (),
            None,
        )
        .unwrap();
    }
    let mut driver = drivers::connect(&cfg).await.unwrap();
    let result = driver
        .execute(
            &format!("SELECT [id], [data], [label] FROM [{table}] ORDER BY [id]"),
            &[],
            10,
        )
        .await;
    driver
        .execute(&format!("DROP TABLE [{table}]"), &[], 10)
        .await
        .unwrap();
    assert_eq!(
        result.unwrap().rows,
        vec![
            vec![Value::Int(1), Value::Bytes(1), Value::Text("日本語".into())],
            vec![
                Value::Int(2),
                Value::Bytes(12_345),
                Value::Text("日本語".into())
            ],
            vec![
                Value::Int(3),
                Value::Bytes(512),
                Value::Text("日本語".into())
            ],
            vec![Value::Int(4), Value::Null, Value::Null],
        ]
    );
}

#[tokio::test]
#[ignore = "専用AccessテストDBが必要。利用中のAccess ODBCドライバーはSQLPrimaryKeys未対応"]
async fn access_primary_key_is_reported() {
    let mut driver = drivers::connect(&config()).await.unwrap();
    let table = format!("safesql_pk_{}", std::process::id());
    driver
        .execute(
            &format!("CREATE TABLE [{table}] ([番号] LONG NOT NULL, [識別] LONG NOT NULL, [別] LONG, CONSTRAINT [safesql_composite_pk] PRIMARY KEY ([識別], [番号]))"),
            &[],
            10,
        )
        .await
        .unwrap();
    driver
        .execute(
            &format!("CREATE UNIQUE INDEX [safesql_other_unique] ON [{table}] ([別])"),
            &[],
            10,
        )
        .await
        .unwrap();
    let other_table = format!("safesql_pk_other_{}", std::process::id());
    driver
        .execute(
            &format!("CREATE TABLE [{other_table}] ([別] LONG)"),
            &[],
            10,
        )
        .await
        .unwrap();
    driver
        .execute(
            &format!("CREATE INDEX [safesql_other_unique] ON [{other_table}] ([別])"),
            &[],
            10,
        )
        .await
        .unwrap();
    let folders = driver
        .list_children(&["db:odbc-test".into()])
        .await
        .unwrap();
    assert!(folders
        .iter()
        .any(|node| node.key == "folder:indexes" && node.count.unwrap_or(0) >= 2));
    let indexes = driver
        .list_children(&["db:odbc-test".into(), "folder:indexes".into()])
        .await
        .unwrap();
    let same_name: Vec<_> = indexes
        .iter()
        .filter(|node| {
            node.label == "safesql_other_unique"
                && [table.as_str(), other_table.as_str()]
                    .contains(&node.sub.as_deref().unwrap_or_default())
        })
        .collect();
    assert_eq!(same_name.len(), 2);
    assert_ne!(same_name[0].key, same_name[1].key);
    let cols = driver
        .list_children(&[
            "db:odbc-test".into(),
            "folder:tables".into(),
            format!("table:{table}"),
        ])
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE [{table}]"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE [{other_table}]"), &[], 10)
        .await
        .unwrap();
    assert!(
        cols.iter().any(|n| n.label == "番号" && n.pk),
        "主キーを取得できること"
    );
    assert!(cols.iter().any(|n| n.label == "識別" && n.pk));
    assert!(cols
        .iter()
        .any(|n| n.label == "番号" && n.pk_position == Some(2)));
    assert!(cols
        .iter()
        .any(|n| n.label == "識別" && n.pk_position == Some(1)));
    assert!(cols.iter().any(|n| n.label == "別" && !n.pk));
}

#[tokio::test]
#[ignore = "インデックスがない専用の空AccessテストDBとACE OLE DBが必要"]
async fn access_empty_database_omits_indexes_folder() {
    let mut driver = drivers::connect(&config()).await.unwrap();
    let folders = driver
        .list_children(&["db:odbc-test".into()])
        .await
        .unwrap();
    assert!(!folders.iter().any(|node| node.key == "folder:indexes"));
}
