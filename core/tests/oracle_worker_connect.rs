#![cfg(all(windows, feature = "odbc-worker-experimental"))]
//! 専用の一時Oracle DBと分離ワーカーを使用する接続試験。
use safesql_core::experimental_odbc_session::ExperimentalWorkerSession;
use safesql_core::experimental_odbc_worker::ExecutionOutcome;
use safesql_core::Value;
use std::{path::Path, time::Duration};

#[test]
#[ignore = "専用Oracle DBと分離ワーカーが必要"]
fn oracle_worker_bound_unicode_and_clob_are_exact() {
    use std::time::Instant;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap();
    let connection = format!("Driver={{Oracle in instantclient_23_26}};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd={password};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        false,
        Duration::from_secs(20),
    )
    .unwrap();
    let mut cases = vec![
        ("CAST(UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00') AS VARCHAR2(100))".to_owned(), "日本語😀".to_owned()),
        ("CAST(UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00') AS NVARCHAR2(100))".to_owned(), "日本語😀".to_owned()),
        ("TO_CLOB('A') || TO_CLOB(CHR(0)) || TO_CLOB('B')".to_owned(), "A\0B".to_owned()),
        ("TO_CLOB(UNISTR('\\D83D\\DE00')) || RPAD(TO_CLOB('x'),99999,'x')".to_owned(), format!("😀{}", "x".repeat(99999))),
        ("RPAD(TO_CLOB('x'),49999,'x') || TO_CLOB(UNISTR('\\65E5\\D83D\\DE00')) || RPAD(TO_CLOB('y'),49999,'y')".to_owned(), format!("{}日😀{}", "x".repeat(49999), "y".repeat(49999))),
        ("RPAD(TO_CLOB('x'),99999,'x') || TO_CLOB(UNISTR('\\D83D\\DE00'))".to_owned(), format!("{}😀", "x".repeat(99999))),
        ("TO_NCLOB(UNISTR('\\D83D\\DE00')) || RPAD(TO_NCLOB('x'),99999,'x')".to_owned(), format!("😀{}", "x".repeat(99999))),
        ("12345678901234567890123456789012345678".to_owned(), "12345678901234567890123456789012345678".to_owned()),
        ("-0.1234567890123456789012345678901234567".to_owned(), "-0.1234567890123456789012345678901234567".to_owned()),
        ("TIMESTAMP '2026-11-22 12:34:56.123456789'".to_owned(), "2026-11-22 12:34:56.123456789".to_owned()),
        ("TO_TIMESTAMP_TZ('2026-11-22 12:34:56.123456789 +09:00','YYYY-MM-DD HH24:MI:SS.FF9 TZH:TZM')".to_owned(), "2026-11-22 12:34:56.123456789+09:00".to_owned()),
    ];
    let pattern = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".repeat(2778);
    cases.push(("TO_CLOB(UNISTR('\\65E5\\D83D\\DE00')) || RPAD(TO_CLOB('ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'),99998,'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789')".into(), format!("日😀{}", &pattern[..99998])));
    for (index, (expression, expected)) in cases.iter().enumerate() {
        let id = format!("unicode-exact-{index}");
        let sql = format!("SELECT {expression} AS VALUE_TEXT, TO_CLOB(NULL) AS EMPTY_TEXT, TO_NCLOB(UNISTR('\\65E5\\D83D\\DE00')) AS NATIONAL_TEXT FROM DUAL CONNECT BY LEVEL <= 2");
        session.start_sql(&id, &sql, &[], true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(Instant::now() < deadline);
            match session.poll_sql(Duration::from_millis(100)).unwrap() {
                None => continue,
                Some(ExecutionOutcome::Query(result)) => {
                    assert!(!result.truncated, "case {index} unexpectedly clipped");
                    assert_eq!(result.rows.len(), 2);
                    for row in result.rows {
                        assert_eq!(
                            row[0],
                            Value::Text(expected.clone()),
                            "case {index} differs"
                        );
                        assert_eq!(row[1], Value::Null);
                        assert_eq!(row[2], Value::Text("日😀".into()));
                    }
                    break;
                }
                Some(_) => panic!("Unicode case {index} failed"),
            }
        }
    }
    session.shutdown(Duration::from_secs(10)).unwrap();
}

#[test]
#[ignore = "専用Oracle DBと試作ワーカーが必要"]
fn oracle_worker_streams_and_discards_partial_results_on_stop() {
    use safesql_core::experimental_odbc_session::ControlOutcome;
    use std::time::Instant;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap();
    let connection = format!("Driver={{Oracle in instantclient_23_26}};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd={password};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        false,
        Duration::from_secs(20),
    )
    .unwrap();
    for (id, sql, expected) in [
        (
            "many-rows",
            "SELECT LEVEL AS n FROM dual CONNECT BY LEVEL <= 1500 ORDER BY n",
            1500,
        ),
        (
            "many-text",
            "SELECT RPAD(TO_CLOB('x'),25000,'x') AS payload FROM dual CONNECT BY LEVEL <= 60",
            60,
        ),
    ] {
        session.start_sql(id, sql, &[], true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(Instant::now() < deadline, "Oracle結果の受信が時間切れ");
            match session.poll_sql(Duration::from_millis(200)).unwrap() {
                None => continue,
                Some(ExecutionOutcome::Query(result)) => {
                    assert_eq!(result.rows.len(), expected);
                    assert!(!result.truncated);
                    if id == "many-text" {
                        assert!(result.rows.iter().all(
                            |row| matches!(&row[0], Value::Text(text) if text.len() == 25_000)
                        ));
                    }
                    break;
                }
                Some(_) => panic!("Oracle結果を取得できません"),
            }
        }
    }
    for (id, sql, maximum, expected, truncated) in [
        (
            "limit-3",
            "SELECT LEVEL FROM dual CONNECT BY LEVEL <= 4",
            3,
            3,
            true,
        ),
        (
            "limit-exact",
            "SELECT LEVEL FROM dual CONNECT BY LEVEL <= 3",
            3,
            3,
            false,
        ),
        (
            "limit-zero",
            "SELECT LEVEL FROM dual CONNECT BY LEVEL <= 1",
            0,
            0,
            true,
        ),
    ] {
        session
            .start_sql_with_limit(id, sql, &[], true, maximum)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            assert!(Instant::now() < deadline, "Oracle結果の受信が時間切れ");
            match session.poll_sql(Duration::from_millis(200)).unwrap() {
                None => continue,
                Some(ExecutionOutcome::Query(result)) => {
                    assert_eq!(result.rows.len(), expected);
                    assert_eq!(result.truncated, truncated);
                    break;
                }
                Some(_) => panic!("Oracle結果を取得できません"),
            }
        }
    }
    let stop = session
        .start_sql(
            "stream-stop",
            "SELECT LEVEL AS n FROM dual CONNECT BY LEVEL <= 100000",
            &[],
            true,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while session.buffered_chunks() == 0 {
        assert!(Instant::now() < deadline, "Oracleチャンク受信が時間切れ");
        assert!(session
            .poll_sql(Duration::from_millis(200))
            .unwrap()
            .is_none());
    }
    assert!(stop.request().unwrap());
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        assert!(Instant::now() < deadline, "Oracle停止応答が時間切れ");
        match session.poll_sql(Duration::from_millis(200)).unwrap() {
            None => continue,
            Some(ExecutionOutcome::Unknown { .. }) => break,
            Some(_) => panic!("停止要求後に部分結果を返してはいけません"),
        }
    }
    assert!(session.state_uncertain());
    assert_eq!(
        session.discard_and_close(Duration::from_secs(10)).unwrap(),
        ControlOutcome::Unknown
    );
}

#[test]
#[ignore = "専用Oracle DBと試作ワーカーが必要"]
fn oracle_worker_can_request_catalog_cancellation() {
    use safesql_core::experimental_odbc_session::ControlOutcome;
    use std::time::Instant;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap();
    let connection = format!("Driver={{Oracle in instantclient_23_26}};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd={password};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        false,
        Duration::from_secs(20),
    )
    .unwrap();
    let stop = session
        .start_metadata("oracle-catalog-stop", "OracleColumns")
        .unwrap();
    assert!(
        session.poll_sql(Duration::from_secs(10)).unwrap().is_none(),
        "開始応答がありません"
    );
    let requested = Instant::now();
    assert!(stop.request().unwrap(), "停止前に取得が終了しました");
    assert!(
        requested.elapsed() < Duration::from_secs(2),
        "停止要求が応答しません"
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match session.poll_sql(Duration::from_millis(100)).unwrap() {
            Some(ExecutionOutcome::Unknown { stop_failed, .. }) => {
                assert!(!stop_failed, "ドライバーへの停止要求が失敗しました");
                break;
            }
            Some(_) => panic!("停止後の結果が不明として扱われませんでした"),
            None if Instant::now() >= deadline => {
                session.force_terminate().unwrap();
                panic!("停止応答が時間切れです")
            }
            None => {}
        }
    }
    assert!(session.state_uncertain());
    assert!(session
        .start_sql("after-catalog-stop", "SELECT 1 FROM dual", &[], true)
        .is_err());
    assert_eq!(
        session.discard_and_close(Duration::from_secs(10)).unwrap(),
        ControlOutcome::Unknown
    );
    let mut fresh = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        false,
        Duration::from_secs(20),
    )
    .unwrap();
    fresh
        .start_sql("after-catalog-reconnect", "SELECT 1 FROM dual", &[], true)
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match fresh.poll_sql(Duration::from_millis(100)).unwrap() {
            Some(ExecutionOutcome::Query(result)) => {
                assert_eq!(result.rows.len(), 1);
                break;
            }
            Some(_) => panic!("再接続後のSELECTに失敗しました"),
            None if Instant::now() >= deadline => {
                fresh.force_terminate().unwrap();
                panic!("再接続後のSELECTが時間切れです")
            }
            None => {}
        }
    }
    fresh.shutdown(Duration::from_secs(10)).unwrap();
}

#[tokio::test]
#[ignore = "専用Oracle DBと試作ワーカーが必要"]
async fn oracle_worker_completion_schema_rejects_ambiguous_tables() {
    use safesql_core::{ConnConfig, DbKind, Session};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap();
    let config = ConnConfig {
        id: "catalog-test".into(),
        name: "catalog-test".into(),
        kind: DbKind::Odbc,
        host: String::new(),
        port: None,
        database: String::new(),
        user: "safesql_test".into(),
        odbc_conn_str: "Driver={Oracle in instantclient_23_26};DBQ=//127.0.0.1:11521/FREEPDB1;"
            .into(),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: Some(password),
    };
    let mut session = Session::open_experimental_odbc(config, Path::new(&exe))
        .await
        .unwrap();
    session
        .run_script(
            "CREATE TABLE \"Catalog'One\" (\"first\" NUMBER, \"second\" VARCHAR2(20), CONSTRAINT \"Catalog'PK\" PRIMARY KEY (\"second\", \"first\"))",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    let schema = session.schema().await.expect("補完用カタログ取得失敗");
    let table = schema
        .tables
        .iter()
        .find(|table| table.0 == "Catalog'One")
        .expect("専用表がありません");
    assert_eq!(table.1, ["first", "second"]);
    let prefix = "SELECT * FROM Catalog";
    let suggestions = safesql_core::complete::complete(prefix, prefix.chars().count(), &schema);
    assert!(
        suggestions
            .iter()
            .any(|candidate| candidate.label == "Catalog'One"),
        "取得したOracle表が補完候補にありません"
    );
    session
        .run_script(
            "CREATE VIEW \"Catalog'View\" AS SELECT \"first\" FROM \"Catalog'One\"",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    session
        .run_script(
            "CREATE INDEX \"Catalog'Index\" ON \"Catalog'One\" (\"first\")",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    let db = "db:catalog-test".to_string();
    let root = session
        .list_children(std::slice::from_ref(&db))
        .await
        .expect("ツリー取得失敗");
    assert!(root.iter().any(|n| n.key == "folder:tables"));
    assert!(root.iter().any(|n| n.key == "folder:views"));
    assert!(root.iter().any(|n| n.key == "folder:indexes"));
    let tables = session
        .list_children(&[db.clone(), "folder:tables".into()])
        .await
        .unwrap();
    assert!(tables.iter().any(|n| n.key == "table:Catalog'One"));
    let views = session
        .list_children(&[db.clone(), "folder:views".into()])
        .await
        .unwrap();
    assert!(views.iter().any(|n| n.key == "view:Catalog'View"));
    let columns = session
        .list_children(&[
            db.clone(),
            "folder:tables".into(),
            "table:Catalog'One".into(),
        ])
        .await
        .unwrap();
    assert_eq!(columns.len(), 2);
    assert_eq!(columns[0].pk_position, Some(2));
    assert_eq!(columns[1].pk_position, Some(1));
    let indexes = session
        .list_children(&[db.clone(), "folder:indexes".into()])
        .await
        .unwrap();
    assert!(indexes
        .iter()
        .any(|n| n.label == "Catalog'Index" && n.sub.as_deref() == Some("Catalog'One")));
    if std::env::var_os("SAFESQL_TEST_ORACLE_TWO_SCHEMAS").is_some() {
        session
            .run_script("CREATE TABLE safesql_shared (local_only NUMBER)", &[])
            .await
            .remove(0)
            .unwrap();
        assert!(
            session.schema().await.is_err(),
            "別スキーマ同名表が混在しました"
        );
        assert!(
            session
                .list_children(std::slice::from_ref(&db))
                .await
                .is_err(),
            "別スキーマ同名表が一覧に混在しました"
        );
        session
            .run_script("DROP TABLE safesql_shared PURGE", &[])
            .await
            .remove(0)
            .unwrap();
    }
    session
        .run_script("DROP VIEW \"Catalog'View\"", &[])
        .await
        .remove(0)
        .unwrap();
    session
        .run_script("DROP TABLE \"Catalog'One\" PURGE", &[])
        .await
        .remove(0)
        .unwrap();
    session.experimental_shutdown().await.unwrap();
}

#[test]
#[ignore = "専用Oracle DBと新しい試作ワーカーが必要"]
fn oracle_worker_catalog_transfer_exceeds_normal_row_limit() {
    use std::time::Instant;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").expect("専用ワーカーが必要");
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").expect("一時認証情報が必要");
    let connection = format!("Driver={{Oracle in instantclient_23_26}};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd={password};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        false,
        Duration::from_secs(20),
    )
    .expect("専用Oracle接続失敗");
    session
        .start_metadata("oracle-columns", "OracleColumns")
        .expect("カタログ開始失敗");
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match session
            .poll_sql(Duration::from_millis(100))
            .expect("カタログ応答失敗")
        {
            Some(ExecutionOutcome::Query(result)) => {
                assert!(
                    !result.truncated && result.rows.len() > 1000,
                    "カタログが不足しています"
                );
                assert_eq!(
                    result.columns,
                    [
                        "TABLE_SCHEM",
                        "TABLE_NAME",
                        "COLUMN_NAME",
                        "TYPE_NAME",
                        "ORDINAL_POSITION"
                    ]
                );
                assert!(result
                    .rows
                    .iter()
                    .all(|row| row.len() == 5 && !row[0].display().is_empty()));
                println!("oracle_catalog_rows={}", result.rows.len());
                break;
            }
            Some(_) => panic!("カタログの結果が不明です"),
            None if Instant::now() >= deadline => {
                let _ = session.force_terminate();
                panic!("カタログが時間切れです")
            }
            None => {}
        }
    }
    session
        .shutdown(Duration::from_secs(10))
        .expect("ワーカー終了失敗");
}

#[test]
#[ignore = "専用Oracle DBと試作ワーカーが必要"]
fn oracle_worker_catalog_queries_keep_identifier_and_key_order() {
    use safesql_core::{types::BindValue, QueryResult};
    use std::time::Instant;
    fn execute(
        session: &mut ExperimentalWorkerSession,
        id: &str,
        sql: &str,
        args: &[BindValue],
        query: bool,
    ) -> QueryResult {
        session
            .start_sql(id, sql, args, query)
            .expect("カタログ検証SQL開始失敗");
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match session
                .poll_sql(Duration::from_millis(100))
                .expect("カタログ検証SQL応答失敗")
            {
                Some(ExecutionOutcome::Query(result)) if query => return result,
                Some(ExecutionOutcome::Mutation(_)) if !query => return QueryResult::default(),
                Some(_) => panic!("カタログ検証SQLの結果が不明です"),
                None if Instant::now() >= deadline => {
                    let _ = session.force_terminate();
                    panic!("カタログ検証SQLが時間切れです")
                }
                None => {}
            }
        }
    }
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").expect("専用ワーカーが必要");
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").expect("一時認証情報が必要");
    let connection = format!("Driver={{Oracle in instantclient_23_26}};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd={password};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        false,
        Duration::from_secs(20),
    )
    .expect("専用Oracle接続失敗");
    execute(&mut session, "cat-create", "CREATE TABLE \"safesql'catalog\" (\"a\" NUMBER, \"b\" NUMBER, CONSTRAINT \"safesql'pk\" PRIMARY KEY (\"b\", \"a\"))", &[], false);
    let args = [
        BindValue::Text("SAFESQL_TEST".into()),
        BindValue::Text("safesql'catalog".into()),
    ];
    let columns = execute(&mut session, "cat-columns", "SELECT owner, table_name, column_name, data_type, column_id FROM all_tab_columns WHERE owner=? AND table_name=? ORDER BY column_id", &args, true);
    assert!(!columns.truncated && columns.rows.len() == 2);
    assert_eq!(columns.rows[0][2].display(), "a");
    assert_eq!(columns.rows[1][2].display(), "b");
    let keys = execute(&mut session, "cat-keys", "SELECT c.column_name, c.position FROM user_constraints k JOIN user_cons_columns c ON c.constraint_name=k.constraint_name AND c.table_name=k.table_name WHERE k.constraint_type='P' AND k.table_name=? ORDER BY c.position", &[args[1].clone()], true);
    assert!(!keys.truncated && keys.rows.len() == 2);
    assert_eq!(keys.rows[0][0].display(), "b");
    assert_eq!(keys.rows[0][1].display(), "1");
    assert_eq!(keys.rows[1][0].display(), "a");
    assert_eq!(keys.rows[1][1].display(), "2");
    execute(
        &mut session,
        "cat-drop",
        "DROP TABLE \"safesql'catalog\" PURGE",
        &[],
        false,
    );
    session
        .shutdown(Duration::from_secs(10))
        .expect("ワーカー終了失敗");
}

#[test]
#[ignore = "専用Oracle DBと試作ワーカーが必要"]
fn oracle_worker_connect_select_and_close() {
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").expect("専用ワーカーが必要");
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").expect("一時認証情報が必要");
    let mode = std::env::var("SAFESQL_TEST_BRACE_MODE").unwrap_or_default();
    let user = if mode == "uid" {
        "{safesql_test}"
    } else {
        "safesql_test"
    };
    let encoded_password = if mode == "pwd" {
        format!("{{{password}}}")
    } else {
        password
    };
    let dbq = if mode == "dbq" {
        "{//127.0.0.1:11521/FREEPDB1}"
    } else {
        "//127.0.0.1:11521/FREEPDB1"
    };
    let connection = format!(
        "Driver={{Oracle in instantclient_23_26}};Dbq={dbq};Uid={user};Pwd={encoded_password};"
    );
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        false,
        Duration::from_secs(20),
    )
    .expect("Oracle ODBC接続の失敗または制限時間超過");
    session
        .start_sql("oracle-check", "SELECT 42 AS answer FROM dual", &[], true)
        .expect("SELECT開始失敗");
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        match session
            .poll_sql(Duration::from_millis(100))
            .expect("SELECT応答エラー")
        {
            Some(ExecutionOutcome::Query(result)) => {
                assert_eq!(result.rows.len(), 1);
                assert!(
                    matches!(&result.rows[0][0], Value::Int(42))
                        || matches!(&result.rows[0][0], Value::Float(v) if *v == 42.0)
                        || matches!(&result.rows[0][0], Value::Text(v) if v == "42"),
                    "unexpected constant result: {:?}",
                    result.rows[0][0]
                );
                break;
            }
            Some(_) => panic!("SELECTの結果を確認できません"),
            None if std::time::Instant::now() >= deadline => {
                let _ = session.force_terminate();
                panic!("SELECT応答時間超過");
            }
            None => {}
        }
    }
    session
        .shutdown(Duration::from_secs(10))
        .expect("ワーカー終了失敗");
}

#[test]
#[ignore = "専用Oracle DBと試作ワーカーが必要"]
fn oracle_worker_requests_cancel_and_reconnects() {
    use safesql_core::experimental_odbc_session::ControlOutcome;
    use std::time::Instant;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").expect("専用ワーカーが必要");
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").expect("一時認証情報が必要");
    let connection = format!("Driver={{Oracle in instantclient_23_26}};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd={password};");
    let open = || {
        ExperimentalWorkerSession::connect(
            Path::new(&exe),
            &connection,
            false,
            Duration::from_secs(20),
        )
        .expect("専用Oracle接続失敗")
    };
    let mut session = open();
    let sql = "SELECT SUM(a.n*b.n) FROM (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) a CROSS JOIN (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) b";
    let stop = session
        .start_sql("oracle-heavy", sql, &[], true)
        .expect("SQL開始失敗");
    assert!(
        session.poll_sql(Duration::from_secs(10)).unwrap().is_none(),
        "実行開始応答が不正です"
    );
    assert!(
        session.poll_sql(Duration::from_secs(1)).unwrap().is_none(),
        "停止前にSQLが終了しました"
    );
    let requested_at = Instant::now();
    assert!(stop.request().expect("停止要求送信失敗"));
    assert!(
        requested_at.elapsed() < Duration::from_secs(2),
        "停止要求が応答しません"
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut forced = false;
    loop {
        match session
            .poll_sql(Duration::from_millis(100))
            .expect("停止結果受信失敗")
        {
            Some(ExecutionOutcome::Unknown { stop_failed, .. }) => {
                println!(
                    "stop_response=unknown;stop_failed={stop_failed};elapsed_ms={}",
                    requested_at.elapsed().as_millis()
                );
                break;
            }
            Some(_) => panic!("停止後の結果が不明として扱われませんでした"),
            None if Instant::now() >= deadline => {
                assert_eq!(session.force_terminate().unwrap(), ControlOutcome::Unknown);
                forced = true;
                println!("stop_response=pending;forced_termination=true");
                break;
            }
            None => {}
        }
    }
    assert!(session.state_uncertain());
    assert!(session
        .start_sql("unsafe-reuse", "SELECT 42 FROM dual", &[], true)
        .is_err());
    if !forced {
        assert_eq!(
            session.discard_and_close(Duration::from_secs(10)).unwrap(),
            ControlOutcome::Unknown
        );
    }
    drop(session);
    let mut fresh = open();
    fresh
        .start_sql("after-stop", "SELECT 42 FROM dual", &[], true)
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match fresh.poll_sql(Duration::from_millis(100)).unwrap() {
            Some(ExecutionOutcome::Query(result)) => {
                assert_eq!(result.rows.len(), 1);
                break;
            }
            Some(_) => panic!("再接続後のSELECTに失敗しました"),
            None if Instant::now() >= deadline => {
                let _ = fresh.force_terminate();
                panic!("再接続後のSELECTが時間切れです");
            }
            None => {}
        }
    }
    fresh.shutdown(Duration::from_secs(10)).unwrap();
}

#[tokio::test]
#[ignore = "専用Oracle DBと試作ワーカーが必要"]
async fn oracle_worker_stops_script_and_rolls_back_transaction() {
    use safesql_core::{ConnConfig, DbKind, Session};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").expect("専用ワーカーが必要");
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").expect("一時認証情報が必要");
    let config = ConnConfig {
        id: "oracle-worker".into(),
        name: "oracle-worker".into(),
        kind: DbKind::Odbc,
        host: String::new(),
        port: None,
        database: String::new(),
        user: "safesql_test".into(),
        odbc_conn_str: "Driver={Oracle in instantclient_23_26};DBQ=//127.0.0.1:11521/FREEPDB1;"
            .into(),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: Some(password),
    };
    let mut session = Session::open_experimental_odbc(config, Path::new(&exe))
        .await
        .expect("専用Oracle接続失敗");
    session
        .run_script(
            "CREATE TABLE safesql_stop_verify (id NUMBER(9) PRIMARY KEY)",
            &[],
        )
        .await
        .remove(0)
        .expect("専用表作成失敗");
    session.begin().await.expect("トランザクション開始失敗");
    session
        .run_script("INSERT INTO safesql_stop_verify VALUES (1)", &[])
        .await
        .remove(0)
        .expect("事前INSERT失敗");
    let flag = session.cancellation_flag().expect("停止経路がありません");
    let script_stop = session.script_stop_flag();
    let terminator = session
        .experimental_terminator()
        .expect("終了経路がありません");
    let finished = Arc::new(AtomicBool::new(false));
    let watcher_done = finished.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1000));
        script_stop.store(true, Ordering::Release);
        flag.store(true, Ordering::Release);
        for _ in 0..150 {
            if watcher_done.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = terminator.terminate();
    });
    let sql = "SELECT SUM(a.n*b.n) FROM (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) a CROSS JOIN (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) b; INSERT INTO safesql_stop_verify VALUES (2)";
    let results = session.run_script(sql, &[]).await;
    finished.store(true, Ordering::Release);
    stopper.join().unwrap();
    assert_eq!(results.len(), 1, "後続SQLが開始されました");
    assert!(results[0].is_err() && session.transaction_state_uncertain());
    session
        .cancellation_flag()
        .unwrap()
        .store(false, Ordering::Release);
    session.script_stop_flag().store(false, Ordering::Release);
    session.rollback().await.expect("停止後のロールバック失敗");
    let result = session
        .run_script("SELECT id FROM safesql_stop_verify", &[])
        .await
        .remove(0)
        .expect("ロールバック後SELECT失敗");
    assert!(
        result.rows.is_empty(),
        "未コミットまたは後続のINSERTが残りました"
    );
    session
        .run_script("DROP TABLE safesql_stop_verify PURGE", &[])
        .await
        .remove(0)
        .expect("専用表削除失敗");
    session
        .experimental_shutdown()
        .await
        .expect("専用ワーカー終了失敗");
}

#[test]
#[ignore = "専用Oracle DBと試作ワーカーが必要"]
fn oracle_worker_cancels_locked_update_and_recovers() {
    use safesql_core::experimental_odbc_session::{ControlOutcome, TransactionOperation};
    use std::time::Instant;
    fn control(session: &mut ExperimentalWorkerSession, operation: TransactionOperation) {
        session.start_transaction(operation).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            match session
                .poll_transaction(Duration::from_millis(100))
                .unwrap()
            {
                Some(ControlOutcome::Applied) => return,
                Some(_) => panic!("トランザクション状態を確認できません"),
                None if Instant::now() >= deadline => {
                    let _ = session.force_terminate();
                    panic!("トランザクション応答時間超過");
                }
                None => {}
            }
        }
    }
    fn execute(
        session: &mut ExperimentalWorkerSession,
        id: &str,
        sql: &str,
        query: bool,
    ) -> ExecutionOutcome {
        session.start_sql(id, sql, &[], query).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            match session.poll_sql(Duration::from_millis(100)).unwrap() {
                Some(result) => return result,
                None if Instant::now() >= deadline => {
                    let _ = session.force_terminate();
                    panic!("SQL応答時間超過");
                }
                None => {}
            }
        }
    }
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap();
    let connection = format!("Driver={{Oracle in instantclient_23_26}};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd={password};");
    let open = || {
        ExperimentalWorkerSession::connect(
            Path::new(&exe),
            &connection,
            false,
            Duration::from_secs(20),
        )
        .unwrap()
    };
    let mut owner = open();
    assert!(matches!(
        execute(
            &mut owner,
            "create",
            "CREATE TABLE safesql_lock_verify (id NUMBER PRIMARY KEY, val NUMBER)",
            false
        ),
        ExecutionOutcome::Mutation(_)
    ));
    assert!(matches!(
        execute(
            &mut owner,
            "insert",
            "INSERT INTO safesql_lock_verify VALUES (1,1)",
            false
        ),
        ExecutionOutcome::Mutation(_)
    ));
    let mut waiter = open();
    control(&mut owner, TransactionOperation::Begin);
    assert!(matches!(
        execute(
            &mut owner,
            "hold",
            "UPDATE safesql_lock_verify SET val=2 WHERE id=1",
            false
        ),
        ExecutionOutcome::Mutation(_)
    ));
    control(&mut waiter, TransactionOperation::Begin);
    let stop = waiter
        .start_sql(
            "locked",
            "UPDATE safesql_lock_verify SET val=3 WHERE id=1",
            &[],
            false,
        )
        .unwrap();
    assert!(waiter.poll_sql(Duration::from_secs(10)).unwrap().is_none());
    assert!(
        waiter.poll_sql(Duration::from_secs(1)).unwrap().is_none(),
        "ロック待ちを確認できません"
    );
    let requested = Instant::now();
    assert!(stop.request().unwrap());
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut forced = false;
    loop {
        match waiter.poll_sql(Duration::from_millis(100)).unwrap() {
            Some(ExecutionOutcome::Unknown { stop_failed, .. }) => {
                println!(
                    "locked_stop=unknown;stop_failed={stop_failed};elapsed_ms={}",
                    requested.elapsed().as_millis()
                );
                break;
            }
            Some(_) => panic!("停止後の結果を不明として扱っていません"),
            None if Instant::now() >= deadline => {
                assert_eq!(waiter.force_terminate().unwrap(), ControlOutcome::Unknown);
                forced = true;
                println!("locked_stop=pending;forced_termination=true");
                break;
            }
            None => {}
        }
    }
    assert!(waiter.state_uncertain());
    control(&mut owner, TransactionOperation::Rollback);
    if forced {
        drop(waiter);
        waiter = open();
    } else {
        control(&mut waiter, TransactionOperation::Rollback);
    }
    let before = execute(
        &mut waiter,
        "verify-before",
        "SELECT val FROM safesql_lock_verify WHERE id=1",
        true,
    );
    assert!(
        matches!(before, ExecutionOutcome::Query(result) if result.rows.len()==1 && (matches!(&result.rows[0][0], Value::Int(1) | Value::Float(1.0)) || matches!(&result.rows[0][0], Value::Text(v) if v == "1")))
    );
    control(&mut waiter, TransactionOperation::Begin);
    assert!(matches!(
        execute(
            &mut waiter,
            "retry",
            "UPDATE safesql_lock_verify SET val=4 WHERE id=1",
            false
        ),
        ExecutionOutcome::Mutation(_)
    ));
    control(&mut waiter, TransactionOperation::Commit);
    let after = execute(
        &mut owner,
        "verify-after",
        "SELECT val FROM safesql_lock_verify WHERE id=1",
        true,
    );
    assert!(
        matches!(after, ExecutionOutcome::Query(result) if result.rows.len()==1 && (matches!(&result.rows[0][0], Value::Int(4) | Value::Float(4.0)) || matches!(&result.rows[0][0], Value::Text(v) if v == "4")))
    );
    assert!(matches!(
        execute(
            &mut owner,
            "drop",
            "DROP TABLE safesql_lock_verify PURGE",
            false
        ),
        ExecutionOutcome::Mutation(_)
    ));
    waiter.shutdown(Duration::from_secs(10)).unwrap();
    owner.shutdown(Duration::from_secs(10)).unwrap();
}

#[test]
#[ignore = "専用Oracleコンテナーを強制停止するため明示的な実行が必要"]
fn oracle_worker_server_loss_during_query() {
    use std::{process::Command, time::Instant};
    let container_id =
        std::env::var("SAFESQL_TEST_ORACLE_CONTAINER_ID").expect("障害試験用コンテナーのIDが必要");
    assert!(container_id.len() == 64 && container_id.bytes().all(|b| b.is_ascii_hexdigit()));
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").expect("専用ワーカーが必要");
    let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").expect("一時認証情報が必要");
    let connection = format!("Driver={{Oracle in instantclient_23_26}};Dbq=//127.0.0.1:11521/FREEPDB1;Uid=safesql_test;Pwd={password};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        false,
        Duration::from_secs(20),
    )
    .expect("専用Oracle接続失敗");
    let stop = session.start_sql("server-loss", "SELECT SUM(a.n*b.n) FROM (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) a CROSS JOIN (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) b", &[], true).expect("SQL開始失敗");
    assert!(
        session.poll_sql(Duration::from_secs(10)).unwrap().is_none(),
        "実行開始応答が不正です"
    );
    assert!(
        session.poll_sql(Duration::from_secs(1)).unwrap().is_none(),
        "障害前にSQLが終了しました"
    );
    let status = Command::new("docker")
        .args(["kill", container_id.as_str()])
        .status()
        .expect("専用コンテナーを停止できません");
    assert!(status.success(), "専用コンテナーの停止に失敗しました");
    let requested = Instant::now();
    let _ = stop.request();
    assert!(
        requested.elapsed() < Duration::from_secs(2),
        "停止要求が応答しません"
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    let forced;
    loop {
        match session.poll_sql(Duration::from_millis(100)) {
            Ok(Some(ExecutionOutcome::Unknown { .. })) | Err(_) => {
                forced = false;
                break;
            }
            Ok(Some(_)) => panic!("サーバー停止後に成功と判定されました"),
            Ok(None) if Instant::now() >= deadline => {
                session.force_terminate().expect("試作ワーカー終了失敗");
                forced = true;
                break;
            }
            Ok(None) => {}
        }
    }
    assert!(
        session.state_uncertain(),
        "接続状態が不明と判定されませんでした"
    );
    assert!(
        session
            .start_sql("after-loss", "SELECT 1 FROM dual", &[], true)
            .is_err(),
        "不明な接続を再利用できてしまいます"
    );
    if !forced {
        let _ = session.discard_and_close(Duration::from_secs(10));
    }
    println!(
        "server_loss=observed;forced_termination={forced};elapsed_ms={}",
        requested.elapsed().as_millis()
    );
}
