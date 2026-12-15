#![cfg(feature = "postgres")]
//! 専用のPostgreSQLテストDBで手動実行する結合テスト。
use percent_encoding::percent_decode_str;
use safesql_core::{drivers, ConnConfig, DbKind, Error, Param, ParamType, Session, Value};
use url::Url;

#[path = "common/format_cases.rs"]
mod format_cases;

// The marker is freshly generated in the dedicated workspace data directory.
// This preserves the fixed legacy path check and supports Windows paths that
// the server cannot round-trip in its reported data_directory encoding.
async fn verify_dedicated_datadir(session: &mut Session) {
    if let Ok(expected) = std::env::var("VEQSQL_SAFETY_PG_MARKER") {
        assert!(expected.len() == 32 && expected.bytes().all(|c| c.is_ascii_hexdigit()), "invalid fixture marker");
        let result = session.run_script("SELECT pg_read_file('veqsql-isolated-test-marker')", &[]).await;
        assert_eq!(result[0].as_ref().unwrap().rows, vec![vec![Value::Text(expected)]], "refusing non-test server");
    } else {
        let result = session.run_script("SHOW data_directory", &[]).await;
        let Some(Value::Text(directory)) = result[0].as_ref().unwrap().rows.first().and_then(|row| row.first()) else { panic!("cannot verify dedicated PostgreSQL test server") };
        assert!(directory.replace('\\', "/").trim_end_matches('/').eq_ignore_ascii_case("C:/VeqSQL-safety-pg-20261130/data"), "refusing non-test server");
    }
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBが必要"]
async fn formatted_queries_preserve_results() {
    let mut session = Session::open(config(false)).await.unwrap();
    format_cases::verify(&mut session).await;
}

fn config(read_only: bool) -> ConnConfig {
    let raw = std::env::var("SAFESQL_TEST_PG_URL").expect("テスト用の接続先を指定してください");
    let url = Url::parse(&raw).expect("テスト用接続先の形式が不正です");
    let decode = |s: &str| percent_decode_str(s).decode_utf8_lossy().into_owned();
    ConnConfig {
        id: "pg-test".into(),
        name: "pg-test".into(),
        kind: DbKind::Postgres,
        host: url.host_str().unwrap_or("localhost").into(),
        port: url.port(),
        database: decode(url.path().trim_start_matches('/')),
        user: decode(url.username()),
        odbc_conn_str: String::new(),
        read_only,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: Some(url.password().map(decode).unwrap_or_default()),
    }
}

#[tokio::test]
#[ignore = "専用PostgreSQLテストDBとローカルTCPプロキシが必要"]
async fn lost_commit_response_keeps_outcome_unknown_until_checked_on_new_connection() {
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::time::Duration;

    let mut direct = config(false);
    if let Some(ca) = std::env::var_os("VEQSQL_SAFETY_PG_TLS_CA") {
        direct.ssl_mode = Some(safesql_core::config::SslMode::VerifyFull);
        direct.ssl_root_cert = Some(ca.into());
    } else {
        direct.ssl_mode = Some(safesql_core::config::SslMode::Disable);
    }
    assert_eq!((&*direct.host, direct.port, &*direct.user, &*direct.database), ("127.0.0.1", Some(25493), "veqsql_test", "postgres"));
    let server = (direct.host.clone(), direct.port.unwrap_or(5432));
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let proxy_address = listener.local_addr().unwrap();
    let (peer_tx, peer_rx) = std::sync::mpsc::channel();
    let relay = std::thread::spawn(move || {
        let (client, _) = listener.accept().unwrap();
        let server = TcpStream::connect(server).unwrap();
        peer_tx
            .send((client.try_clone().unwrap(), server.try_clone().unwrap()))
            .unwrap();
        let mut client_read = client.try_clone().unwrap();
        let mut server_write = server.try_clone().unwrap();
        let upstream = std::thread::spawn(move || {
            let _ = std::io::copy(&mut client_read, &mut server_write);
        });
        let _ = std::io::copy(&mut &server, &mut &client);
        upstream.join().unwrap();
    });

    let mut observer = Session::open(direct.clone()).await.unwrap();
    verify_dedicated_datadir(&mut observer).await;
    let setup = "CREATE TABLE safesql_wire_commit (id integer PRIMARY KEY);
        CREATE FUNCTION safesql_wire_commit_delay() RETURNS trigger LANGUAGE plpgsql AS
        $$ BEGIN PERFORM pg_sleep(3); RETURN NEW; END; $$;
        CREATE CONSTRAINT TRIGGER safesql_wire_commit_delay AFTER INSERT ON safesql_wire_commit
        DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION safesql_wire_commit_delay()";
    for result in observer.run_script(setup, &[]).await {
        result.unwrap();
    }
    let mut proxy = direct.clone();
    proxy.host = proxy_address.ip().to_string();
    proxy.port = Some(proxy_address.port());
    let mut client = Session::open(proxy).await.unwrap();
    if direct.ssl_root_cert.is_some() { assert_eq!(client.tls_state(), safesql_core::config::TlsState::Verified); }
    let (client_socket, server_socket) = peer_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    client.begin().await.unwrap();
    client
        .run_script("INSERT INTO safesql_wire_commit VALUES (1)", &[])
        .await
        .remove(0)
        .unwrap();
    let commit = tokio::spawn(async move {
        let outcome = client.commit().await;
        (outcome, client.transaction_state_uncertain())
    });
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let active = observer
                .run_script(
                    "SELECT count(*) FROM pg_stat_activity WHERE query = 'COMMIT' AND wait_event = 'PgSleep'",
                    &[],
                )
                .await
                .remove(0)
                .unwrap();
            if active.rows == vec![vec![Value::Int(1)]] {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("deferred trigger did not hold COMMIT");
    client_socket.shutdown(Shutdown::Both).unwrap();
    server_socket.shutdown(Shutdown::Both).unwrap();
    let (outcome, uncertain) = tokio::time::timeout(Duration::from_secs(3), commit)
        .await
        .expect("client waited after its TCP connection closed")
        .unwrap();
    assert!(outcome.is_err() && uncertain);
    relay.join().unwrap();

    let mut reopened = Session::open(direct).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let result = reopened
                .run_script("SELECT id FROM safesql_wire_commit", &[])
                .await
                .remove(0)
                .unwrap();
            if result.rows == vec![vec![Value::Int(1)]] {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the server may commit even when the client loses the response");
    for result in reopened
        .run_script(
            "DROP TABLE safesql_wire_commit; DROP FUNCTION safesql_wire_commit_delay()",
            &[],
        )
        .await
    {
        result.unwrap();
    }
}

#[tokio::test]
#[ignore = "専用PostgreSQLテストDBが必要"]
async fn comparison_with_select_preserves_transaction_and_refuses_write_cte() {
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;
    let mut session = Session::open(config(false)).await.unwrap();
    for result in session.run_script("CREATE TEMP TABLE safesql_compare_cte (id integer PRIMARY KEY, n integer); INSERT INTO safesql_compare_cte VALUES (1,10)", &[]).await { result.unwrap(); }
    let select = "WITH chosen AS (SELECT id,n FROM safesql_compare_cte) SELECT id,n FROM chosen";
    session.begin().await.unwrap();
    session
        .run_script("CREATE TEMP SEQUENCE safesql_compare_sequence START 1", &[])
        .await
        .remove(0)
        .unwrap();
    let sequence_sql = "SELECT nextval('safesql_compare_sequence')";
    assert_eq!(
        session
            .run_script(sequence_sql, &[])
            .await
            .remove(0)
            .unwrap()
            .rows[0][0],
        Value::Int(1)
    );
    assert!(session.comparison_select(sequence_sql).is_err());
    assert!(session
        .comparison_select("SELECT pg_catalog.\"nextval\"('safesql_compare_sequence')")
        .is_err());
    let escaped_sequence_sql = "SELECT pg_catalog.U&\"next\\0076al\"('safesql_compare_sequence')";
    assert!(session.comparison_select(escaped_sequence_sql).is_err());
    assert_eq!(
        session
            .run_script(escaped_sequence_sql, &[])
            .await
            .remove(0)
            .unwrap()
            .rows[0][0],
        Value::Int(2)
    );
    let ambiguous_sql = "SELECT '\\' || nextval('safesql_compare_sequence')::text";
    assert!(session.comparison_select(ambiguous_sql).is_err());
    assert!(session
        .run_script(ambiguous_sql, &[])
        .await
        .remove(0)
        .is_err());
    assert!(session
        .run_script("SELECT '\\'; SELECT 2", &[])
        .await
        .remove(0)
        .is_err());
    assert!(session
        .run_script(
            "SELECT '\\'; UPDATE safesql_compare_cte SET n=99; SELECT 'x'",
            &[]
        )
        .await
        .remove(0)
        .is_err());
    assert_eq!(
        session
            .run_script("SELECT n FROM safesql_compare_cte", &[])
            .await
            .remove(0)
            .unwrap()
            .rows[0][0],
        Value::Int(10)
    );
    let safe_sql = "SELECT $$\\$$ || nextval('safesql_compare_sequence')::text";
    assert_eq!(
        session
            .run_script(safe_sql, &[])
            .await
            .remove(0)
            .unwrap()
            .rows[0][0],
        Value::Text("\\3".into())
    );
    let mut reader = Session::open(config(true)).await.unwrap();
    assert!(reader
        .run_script("SELECT '\\'; SELECT 2", &[])
        .await
        .remove(0)
        .is_err());
    assert_eq!(
        reader
            .run_script("SELECT $$\\$$", &[])
            .await
            .remove(0)
            .unwrap()
            .rows[0][0],
        Value::Text("\\".into())
    );
    for current in [&mut session, &mut reader] {
        let outcomes = current
            .run_script("SELECT E'can\\'t;:ignored' AS value; SELECT 9", &[])
            .await;
        assert_eq!(outcomes.len(), 2);
        assert_eq!(
            outcomes[0].as_ref().unwrap().rows[0][0],
            Value::Text("can't;:ignored".into())
        );
        assert_eq!(outcomes[1].as_ref().unwrap().rows[0][0], Value::Int(9));
        let param = Param {
            name: "n".into(),
            ty: ParamType::Int,
            value: Some("12".into()),
        };
        let bound = current
            .run_script("SELECT E'can\\'t;:ignored', :n::bigint", &[param])
            .await
            .remove(0)
            .unwrap();
        assert_eq!(
            bound.rows[0],
            vec![Value::Text("can't;:ignored".into()), Value::Int(12)]
        );
    }
    assert!(session
        .comparison_select("SELECT setval('safesql_compare_sequence',99)")
        .is_err());
    assert_eq!(
        session
            .run_script("SELECT currval('safesql_compare_sequence')", &[])
            .await
            .remove(0)
            .unwrap()
            .rows[0][0],
        Value::Int(3)
    );
    let before = session.run_script(select, &[]).await.remove(0).unwrap();
    session
        .run_script("UPDATE safesql_compare_cte SET n=n+1 WHERE id=1", &[])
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
    let pair = safesql_core::excel::EvidencePair {
        title: "cte".into(),
        before,
        after,
        keys: vec![0],
    };
    let bytes = safesql_core::excel::evidence_to_xlsx_bytes(&[pair], true).unwrap();
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    let sheet = workbook.worksheet_range("cte").unwrap();
    assert_eq!(sheet.get_value((2, 2)), Some(&Data::Float(10.0)));
    assert_eq!(sheet.get_value((3, 2)), Some(&Data::Float(11.0)));
    assert!(session.comparison_select("WITH changed AS (UPDATE safesql_compare_cte SET n=n+1 RETURNING n) SELECT n FROM changed").is_err());
    for suffix in [
        "FOR SHARE",
        "FOR KEY SHARE",
        "FOR NO KEY UPDATE",
        "FOR UPDATE",
    ] {
        let locking = format!("SELECT id FROM safesql_compare_cte {suffix}");
        assert!(session.comparison_select(&locking).is_err());
        assert!(session.run_script(&locking, &[]).await.remove(0).is_ok());
    }
    session.rollback().await.unwrap();
    let result = session
        .run_script("SELECT n FROM safesql_compare_cte", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(10));
}

#[cfg(feature = "sqlite")]
#[tokio::test]
#[ignore = "専用PostgreSQLテストDBが必要"]
async fn federation_postgres_sqlite_preserves_transaction_and_rejects_loss() {
    use std::sync::{atomic::AtomicBool, Arc};
    let mut cfg = config(false);
    cfg.name = "営業DB".into();
    let mut pg = Session::open(cfg).await.unwrap();
    let mut sqlite = Session::open(ConnConfig {
        id: "sqlite".into(),
        name: "人事DB".into(),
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
    })
    .await
    .unwrap();
    for outcome in pg.run_script("CREATE TABLE \"p\"\"g\" (id BIGINT, name TEXT, payload BYTEA, happened TIMESTAMP, flag BOOLEAN); INSERT INTO \"p\"\"g\" VALUES (1,'元',decode('0001ff','hex'),'2024-02-03 04:05:06.123456',true),(2,NULL,NULL,NULL,false); CREATE TABLE precise (id INT, value NUMERIC(38,10)); INSERT INTO precise VALUES (1,1234567890123456789012345678.1234567890),(2,NULL); CREATE TABLE unsupported (value UUID)", &[]).await { outcome.unwrap(); }
    for outcome in sqlite
        .run_script(
            "CREATE TABLE staff(id INTEGER, label TEXT); INSERT INTO staff VALUES(1,'部門')",
            &[],
        )
        .await
    {
        outcome.unwrap();
    }
    pg.begin().await.unwrap();
    pg.run_script("UPDATE \"p\"\"g\" SET name='変更後' WHERE id=1", &[])
        .await
        .remove(0)
        .unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let result = safesql_core::federated::execute(
        "SELECT a.name,b.label,hex(a.payload),a.happened,a.flag FROM \"営業DB\".\"p\"\"g\" a JOIN \"人事DB\".staff b ON a.id=b.id",
        &[], &mut [&mut pg, &mut sqlite], cancel.clone(), 100, 1_000_000, 100,
    ).await.unwrap();
    assert_eq!(
        result.rows,
        vec![vec![
            Value::Text("変更後".into()),
            Value::Text("部門".into()),
            Value::Text("0001FF".into()),
            Value::Text("2024-02-03 04:05:06.123456".into()),
            Value::Int(1)
        ]]
    );
    assert!(pg.in_transaction());
    assert!(!pg.transaction_state_uncertain());
    let nulls = safesql_core::federated::execute(
        "SELECT name,payload,happened,flag FROM \"営業DB\".\"p\"\"g\" WHERE id=2",
        &[],
        &mut [&mut pg],
        cancel.clone(),
        100,
        1_000_000,
        100,
    )
    .await
    .unwrap();
    assert_eq!(
        nulls.rows,
        vec![vec![Value::Null, Value::Null, Value::Null, Value::Int(0)]]
    );
    let numeric = safesql_core::federated::execute(
        "SELECT value FROM \"営業DB\".precise ORDER BY id",
        &[],
        &mut [&mut pg],
        cancel.clone(),
        100,
        1_000_000,
        100,
    )
    .await
    .unwrap();
    let exact = "1234567890123456789012345678.1234567890";
    assert_eq!(
        numeric.rows,
        vec![vec![Value::Text(exact.into())], vec![Value::Null]]
    );
    assert!(numeric
        .warnings
        .iter()
        .any(|warning| warning.contains("高精度数値")));
    use calamine::{Data, Reader, Xlsx};
    let bytes = safesql_core::excel::to_xlsx_bytes(&[("numeric".into(), numeric)]).unwrap();
    let mut book: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes)).unwrap();
    let sheet = book.worksheet_range("numeric").unwrap();
    assert!(sheet
        .rows()
        .flatten()
        .any(|cell| cell == &Data::String(exact.into())));
    assert!(sheet
        .rows()
        .flatten()
        .any(|cell| matches!(cell, Data::String(text) if text.contains("高精度数値"))));
    let unsupported = safesql_core::federated::execute(
        "SELECT * FROM \"営業DB\".unsupported",
        &[],
        &mut [&mut pg],
        cancel.clone(),
        100,
        1_000_000,
        100,
    )
    .await
    .unwrap_err();
    assert!(unsupported.to_string().contains("UUID"));
    assert!(pg.in_transaction());
    assert!(!pg.transaction_state_uncertain());
    pg.run_script("INSERT INTO precise VALUES (3,'NaN')", &[])
        .await
        .remove(0)
        .unwrap();
    let nonfinite = safesql_core::federated::execute(
        "SELECT * FROM \"営業DB\".precise",
        &[],
        &mut [&mut pg],
        cancel.clone(),
        100,
        1_000_000,
        100,
    )
    .await
    .unwrap_err();
    assert!(nonfinite.to_string().contains("有限でないNUMERIC"));
    assert!(pg.transaction_state_uncertain());
    pg.rollback().await.unwrap();
    pg.begin().await.unwrap();
    let limited = safesql_core::federated::execute(
        "SELECT * FROM \"営業DB\".\"p\"\"g\"",
        &[],
        &mut [&mut pg],
        cancel,
        1,
        1_000_000,
        100,
    )
    .await
    .unwrap_err();
    assert!(limited.to_string().contains("上限"));
    assert!(pg.transaction_state_uncertain());
    pg.rollback().await.unwrap();
    let result = pg
        .run_script("SELECT name FROM \"p\"\"g\" WHERE id=1", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows, vec![vec![Value::Text("元".into())]]);
    pg.run_script(
        "DROP TABLE \"p\"\"g\"; DROP TABLE precise; DROP TABLE unsupported",
        &[],
    )
    .await
    .into_iter()
    .for_each(|r| {
        r.unwrap();
    });
}

#[tokio::test]
#[ignore = "専用PostgreSQLテストDBが必要"]
async fn explain_select_returns_plan_and_rejects_unsafe_input() {
    let mut session = Session::open(config(false)).await.unwrap();
    let plan = session
        .explain_statement("-- 計画\nSELECT 1 AS value")
        .unwrap();
    let result = session.run_script(&plan, &[]).await.remove(0).unwrap();
    assert!(!result.columns.is_empty());
    assert!(!result.rows.is_empty());
    assert!(session
        .explain_statement("UPDATE nonexistent SET value=1")
        .is_err());
    assert!(session
        .explain_statement("SELECT 1; UPDATE nonexistent SET value=1")
        .is_err());
}

#[cfg(feature = "sqlite")]
#[tokio::test]
#[ignore = "専用PostgreSQLテストDBが必要"]
async fn federation_lock_wait_stop_discards_result_and_keeps_transaction() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    use std::time::Duration;
    let mut owner = Session::open(config(false)).await.unwrap();
    let mut source_cfg = config(false);
    source_cfg.name = "source".into();
    let mut source = Session::open(source_cfg).await.unwrap();
    owner.run_script("CREATE TABLE safesql_federation_lock (id INTEGER); INSERT INTO safesql_federation_lock VALUES (1)", &[]).await.into_iter().for_each(|result| { result.unwrap(); });
    owner.begin().await.unwrap();
    owner
        .run_script(
            "LOCK TABLE safesql_federation_lock IN ACCESS EXCLUSIVE MODE",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    source.begin().await.unwrap();
    let cancellation = Arc::new(AtomicBool::new(false));
    let task_cancel = cancellation.clone();
    let mut task = tokio::spawn(async move {
        let result = safesql_core::federated::execute(
            "SELECT * FROM source.safesql_federation_lock",
            &[],
            &mut [&mut source],
            task_cancel,
            100,
            100_000,
            100,
        )
        .await;
        (source, result)
    });
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let result = owner.run_script("SELECT count(*) FROM pg_locks WHERE relation='safesql_federation_lock'::regclass AND NOT granted", &[]).await.remove(0).unwrap();
        if result.rows == vec![vec![Value::Int(1)]] {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "取込のロック待ちを確認できません"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    cancellation.store(true, Ordering::Release);
    assert!(
        tokio::time::timeout(Duration::from_millis(250), &mut task)
            .await
            .is_err(),
        "ロック待ち中に停止完了とは扱えません"
    );
    owner.rollback().await.unwrap();
    let (mut source, result) = tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(result, Err(Error::Cancelled)));
    assert!(source.in_transaction());
    assert!(!source.transaction_state_uncertain());
    let verify = source
        .run_script("SELECT id FROM safesql_federation_lock", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(verify.rows, vec![vec![Value::Int(1)]]);
    source.rollback().await.unwrap();
    owner
        .run_script("DROP TABLE safesql_federation_lock", &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用PostgreSQLテストDBが必要"]
async fn independent_cancel_request_interrupts_long_query_and_connection_recovers() {
    use sqlx::{Connection, Executor};
    use std::time::Duration;
    let raw = std::env::var("SAFESQL_TEST_PG_URL").unwrap();
    let options: sqlx::postgres::PgConnectOptions = raw.parse().unwrap();
    let mut connection = sqlx::PgConnection::connect_with(&options).await.unwrap();
    let cancel = connection.safesql_cancel_handle().unwrap();
    let task = tokio::spawn(async move {
        let result = connection.execute("SELECT pg_sleep(30)").await;
        (connection, result)
    });
    let mut monitor = Session::open(config(false)).await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let result = monitor.run_script("SELECT count(*) FROM pg_stat_activity WHERE query='SELECT pg_sleep(30)' AND state='active' AND wait_event='PgSleep'", &[]).await.remove(0).unwrap();
        if result.rows == vec![vec![Value::Int(1)]] {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "長時間SQLの開始を確認できません"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::timeout(Duration::from_secs(5), cancel.request())
        .await
        .unwrap()
        .unwrap();
    assert!(cancel.request().await.is_err());
    let (mut connection, result) = tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .unwrap()
        .unwrap();
    let error = result.unwrap_err();
    assert_eq!(
        error
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref(),
        Some("57014")
    );
    let value: i32 = sqlx::query_scalar("SELECT 42")
        .fetch_one(&mut connection)
        .await
        .unwrap();
    assert_eq!(value, 42);
}

#[tokio::test]
#[ignore = "専用PostgreSQLテストDBが必要"]
async fn composite_primary_key_order_is_preserved() {
    let cfg = config(false);
    let mut driver = drivers::connect(&cfg).await.unwrap();
    let table = format!("safesql_pk_order_{}", std::process::id());
    driver
        .execute(
            &format!("CREATE TABLE \"{table}\" (a INT, b INT, PRIMARY KEY (b,a))"),
            &[],
            10,
        )
        .await
        .unwrap();
    let cols = driver
        .list_children(&[
            format!("db:{}", cfg.database),
            "schema:public".into(),
            "folder:tables".into(),
            format!("table:{table}"),
        ])
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE \"{table}\""), &[], 10)
        .await
        .unwrap();
    assert!(cols
        .iter()
        .any(|n| n.label == "a" && n.pk_position == Some(2)));
    assert!(cols
        .iter()
        .any(|n| n.label == "b" && n.pk_position == Some(1)));
}

#[tokio::test]
#[ignore = "専用PostgreSQLテストDBとNode.jsが必要"]
async fn generated_ddl_quotes_special_column_and_primary_key() {
    let cfg = config(false);
    let mut driver = drivers::connect(&cfg).await.unwrap();
    let table = format!("safesql_generated_{}", std::process::id());
    let sentinel = format!("safesql_guard_{}", std::process::id());
    let column = format!("x\"; DROP TABLE {sentinel};--");
    driver
        .execute(&format!("CREATE TABLE \"{sentinel}\" (id INT)"), &[], 10)
        .await
        .unwrap();
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/tests/ddl_emit.cjs");
    let output = std::process::Command::new("node")
        .arg(script)
        .args(["postgres", &cfg.database, "public", &table, &column])
        .output()
        .unwrap();
    assert!(output.status.success(), "DDL生成に失敗しました");
    let ddl = String::from_utf8(output.stdout).unwrap();
    driver.execute(&ddl, &[], 10).await.unwrap();
    let cols = driver
        .list_children(&[
            format!("db:{}", cfg.database),
            "schema:public".into(),
            "folder:tables".into(),
            format!("table:{table}"),
        ])
        .await
        .unwrap();
    let guard = driver
        .execute(&format!("SELECT COUNT(*) FROM \"{sentinel}\""), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE \"{table}\""), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE \"{sentinel}\""), &[], 10)
        .await
        .unwrap();
    assert!(cols.iter().any(|item| item.label == column && item.pk));
    assert_eq!(guard.rows, vec![vec![Value::Int(0)]]);
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBとテーブル作成権限が必要"]
async fn deadlock_preserves_transaction_state_until_rollback() {
    let mut first = Session::open(config(false)).await.unwrap();
    let mut second = Session::open(config(false)).await.unwrap();
    let table = format!("safesql_deadlock_{}", std::process::id());
    first.run_script(&format!("CREATE TABLE {table} (id integer PRIMARY KEY, value integer); INSERT INTO {table} VALUES (1,0),(2,0)"), &[]).await.into_iter().for_each(|result| { result.unwrap(); });
    for session in [&mut first, &mut second] {
        session
            .run_script("BEGIN; SET LOCAL lock_timeout = '5s'", &[])
            .await
            .into_iter()
            .for_each(|result| {
                result.unwrap();
            });
    }
    first
        .run_script(&format!("UPDATE {table} SET value=1 WHERE id=1"), &[])
        .await
        .remove(0)
        .unwrap();
    second
        .run_script(&format!("UPDATE {table} SET value=1 WHERE id=2"), &[])
        .await
        .remove(0)
        .unwrap();
    let first_sql = format!("UPDATE {table} SET value=2 WHERE id=2");
    let second_sql = format!("UPDATE {table} SET value=2 WHERE id=1");
    let (first_result, second_result) = tokio::join!(
        first.run_script(&first_sql, &[]),
        second.run_script(&second_sql, &[])
    );
    let failed = (first_result[0].is_err(), second_result[0].is_err());
    let active = (first.in_transaction(), second.in_transaction());
    let first_rollback = first.rollback().await;
    let second_rollback = second.rollback().await;
    let after_rollback = (first.in_transaction(), second.in_transaction());
    drop(first);
    drop(second);
    let mut cleanup = Session::open(config(false)).await.unwrap();
    cleanup
        .run_script(&format!("DROP TABLE {table}"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_ne!(failed.0, failed.1, "片方のみデッドロックで失敗すること");
    assert_eq!(active, (true, true), "失敗側もロールバックまでTxが残ること");
    first_rollback.unwrap();
    second_rollback.unwrap();
    assert_eq!(after_rollback, (false, false));
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBが必要"]
async fn manual_transaction_state_tracks_server_after_errors_and_truncation() {
    let mut session = Session::open(config(false)).await.unwrap();
    session
        .run_script("CREATE TEMP TABLE safesql_tx_state (n integer)", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(!session.in_transaction());
    session
        .run_script(
            "BEGIN; INSERT INTO safesql_tx_state VALUES (1); SAVEPOINT s",
            &[],
        )
        .await
        .into_iter()
        .for_each(|result| {
            result.unwrap();
        });
    assert!(session.in_transaction());
    assert!(session
        .run_script("SELECT 1 / 0", &[])
        .await
        .remove(0)
        .is_err());
    assert!(session.in_transaction());
    session
        .run_script("ROLLBACK TO SAVEPOINT s", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(session.in_transaction());
    session.max_rows = 1;
    let limited = session
        .run_script("SELECT generate_series(1, 1000)", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(limited.truncated);
    assert!(session.in_transaction());
    assert!(session.transaction_state_uncertain());
    session.run_script("COMMIT", &[]).await.remove(0).unwrap();
    assert!(!session.in_transaction());
    assert!(!session.transaction_state_uncertain());
    session.begin().await.unwrap();
    assert!(session.in_transaction());
    session.rollback().await.unwrap();
    assert!(!session.in_transaction());
    session
        .run_script("BEGIN; INSERT INTO safesql_tx_state VALUES (2)", &[])
        .await
        .into_iter()
        .for_each(|result| {
            result.unwrap();
        });
    assert!(session.in_transaction());
    session.run_script("ROLLBACK", &[]).await.remove(0).unwrap();
    assert!(!session.in_transaction());
    let result = session
        .run_script("SELECT count(*) FROM safesql_tx_state", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(1));
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBとテーブル作成権限が必要"]
async fn read_only_rejects_explain_analyze_update() {
    let name = format!("safesql_explain_{}", std::process::id());
    let mut writer = Session::open(config(false)).await.unwrap();
    writer
        .run_script(&format!("CREATE TABLE {name} (value integer)"), &[])
        .await
        .remove(0)
        .unwrap();
    writer
        .run_script(&format!("INSERT INTO {name} VALUES (1)"), &[])
        .await
        .remove(0)
        .unwrap();
    let mut reader = Session::open(config(true)).await.unwrap();
    let explained = writer
        .run_script(
            &format!("EXPLAIN ANALYZE UPDATE {name} SET value = value + 1"),
            &[],
        )
        .await
        .remove(0);
    let denied = reader
        .run_script(
            &format!("EXPLAIN ANALYZE UPDATE {name} SET value = value + 1"),
            &[],
        )
        .await
        .remove(0);
    let select_plan = reader
        .run_script("EXPLAIN ANALYZE SELECT 1", &[])
        .await
        .remove(0);
    let remaining = writer
        .run_script(&format!("SELECT value FROM {name}"), &[])
        .await
        .remove(0);
    writer
        .run_script(&format!("DROP TABLE {name}"), &[])
        .await
        .remove(0)
        .unwrap();
    assert!(explained.is_ok());
    assert!(matches!(denied, Err(Error::Sql(message)) if message.contains("読み取り専用")));
    assert!(select_plan.is_ok());
    assert_eq!(remaining.unwrap().rows[0][0], Value::Int(2));
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBが必要"]
async fn operators_array_parameters_and_nested_comments() {
    let mut session = Session::open(config(false)).await.unwrap();
    let sql = "/* outer /* inner */ end */ SELECT 7 # 2, (ARRAY[:n]::bigint[])[1] /* outer /* :fake; */ still :fake; */; SELECT :n::bigint";
    let param = Param {
        name: "n".into(),
        ty: ParamType::Int,
        value: Some("12".into()),
    };
    let results = session.run_script(sql, &[param]).await;
    assert_eq!(results.len(), 2, "{results:?}");
    assert_eq!(
        results[0].as_ref().unwrap().rows[0],
        vec![Value::Int(5), Value::Int(12)]
    );
    assert_eq!(results[1].as_ref().unwrap().rows[0], vec![Value::Int(12)]);
    let mut read_only = Session::open(config(true)).await.unwrap();
    assert!(read_only
        .run_script("SELECT 7 # 2", &[])
        .await
        .remove(0)
        .is_ok());
    assert!(read_only
        .run_script("SELECT 7 # 2 INTO safesql_forbidden_test", &[])
        .await
        .remove(0)
        .is_err());
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBが必要"]
async fn dollar_quoted_function_and_parameters_in_script() {
    let mut session = Session::open(config(false)).await.unwrap();
    let sql = "CREATE OR REPLACE FUNCTION pg_temp.safesql_dollar_test() RETURNS text LANGUAGE plpgsql AS $body$ BEGIN RETURN ':inside; value'; END $body$; SELECT pg_temp.safesql_dollar_test(), :value::text, $$:literal;$$";
    let param = Param {
        name: "value".into(),
        ty: ParamType::Text,
        value: Some("外側".into()),
    };
    let results = session.run_script(sql, &[param]).await;
    assert_eq!(results.len(), 2, "{results:?}");
    assert!(results[0].is_ok(), "{:?}", results[0]);
    assert_eq!(
        results[1].as_ref().unwrap().rows[0],
        vec![
            Value::Text(":inside; value".into()),
            Value::Text("外側".into()),
            Value::Text(":literal;".into())
        ]
    );
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBが必要"]
async fn typed_values_date_and_transaction_failure() {
    let mut s = Session::open(config(false)).await.unwrap();
    let date = Param {
        name: "d".into(),
        ty: ParamType::Date,
        value: Some("2026-11-19".into()),
    };
    let result = s.run_script("SELECT 1234.50::numeric AS n, '日本語😀'::text AS t, decode('000102','hex') AS b WHERE DATE '2026-11-19' >= :d", &[date]).await.remove(0).unwrap();
    assert_eq!(
        result.rows[0],
        vec![
            Value::Text("1234.50".into()),
            Value::Text("日本語😀".into()),
            Value::Bytes(3)
        ]
    );
    s.begin().await.unwrap();
    assert!(s.run_script("SELECT 1/0", &[]).await.remove(0).is_err());
    assert!(s.run_script("SELECT 1", &[]).await.remove(0).is_err());
    assert!(matches!(s.commit().await, Err(Error::Transaction(_))));
    assert!(!s.in_transaction());
    assert!(s.run_script("SELECT 1", &[]).await.remove(0).is_ok());
    s.begin().await.unwrap();
    assert!(s.run_script("SELECT 1/0", &[]).await.remove(0).is_err());
    s.rollback().await.unwrap();
    assert!(s.run_script("SELECT 1", &[]).await.remove(0).is_ok());
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBが必要"]
async fn result_types_empty_result_and_row_limit() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    let sql = "SELECT true AS b, 42::int2 AS i, 1.25::float8 AS f, decode('00ff','hex') AS bin, 1234.50::numeric(10,2) AS n, '550e8400-e29b-41d4-a716-446655440000'::uuid AS u, '{\"a\":1}'::jsonb AS j, NULL::text AS nul";
    let result = driver.execute(sql, &[], 10).await.unwrap();
    assert_eq!(
        result.rows[0],
        vec![
            Value::Bool(true),
            Value::Int(42),
            Value::Float(1.25),
            Value::Bytes(2),
            Value::Text("1234.50".into()),
            Value::Text("550e8400-e29b-41d4-a716-446655440000".into()),
            Value::Text("{\"a\":1}".into()),
            Value::Null
        ]
    );
    let empty = driver
        .execute("SELECT 1 AS x WHERE false", &[], 10)
        .await
        .unwrap();
    assert_eq!(empty.columns, ["x"]);
    assert!(empty.rows.is_empty());
    let limited = driver
        .execute("SELECT generate_series(1,100)", &[], 10)
        .await
        .unwrap();
    assert_eq!(limited.rows.len(), 10);
    assert!(limited.truncated);
    assert!(driver.execute("SELECT 1", &[], 10).await.is_ok());
}

#[tokio::test]
#[ignore = "専用PostgreSQLテストDBと大量結果のメモリが必要"]
async fn large_result_limit_preserves_warning_and_recovers_after_rollback() {
    let mut session = Session::open(config(false)).await.unwrap();
    let sql = "SELECT repeat('x',90000) FROM generate_series(1,512)";
    let bound_sql = "SELECT repeat(:text,90000) FROM generate_series(1,512)";
    let param = Param {
        name: "text".into(),
        ty: ParamType::Text,
        value: Some("x".into()),
    };
    for (query, args) in [(sql, &[][..]), (bound_sql, std::slice::from_ref(&param))] {
        let result = session.run_script(query, args).await.remove(0).unwrap();
        assert!(result.truncated);
        assert!(result.rows.len() < 512);
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.contains("容量上限")));
        assert!(session.transaction_state_uncertain());
        session.rollback().await.unwrap();
        assert!(!session.transaction_state_uncertain());
        let follow = session
            .run_script("SELECT 42", &[])
            .await
            .remove(0)
            .unwrap();
        assert_eq!(follow.rows[0][0], Value::Int(42));
    }
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBが必要"]
async fn temporal_types_work_with_and_without_parameters() {
    use safesql_core::BindValue;
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    let sql = "SELECT DATE '2024-02-29', TIMESTAMP '2024-02-29 12:34:56.123456', TIMESTAMPTZ '2024-02-29 12:34:56+09', TIME '12:34:56', TIMETZ '12:34:56+09'";
    let plain = driver.execute(sql, &[], 10).await.unwrap();
    let bound = driver
        .execute(&format!("{sql}, $1::int"), &[BindValue::Int(1)], 10)
        .await
        .unwrap();
    let expected = vec![
        Value::Text("2024-02-29".into()),
        Value::Text("2024-02-29 12:34:56.123456".into()),
        Value::Text("2024-02-29T03:34:56+00:00".into()),
        Value::Text("12:34:56".into()),
        Value::Text("12:34:56+09:00".into()),
    ];
    assert_eq!(plain.rows[0], expected);
    assert_eq!(&bound.rows[0][..expected.len()], expected);
}

#[tokio::test]
#[ignore = "専用のPostgreSQL 14以降のテストDBが必要"]
async fn numeric_special_values_work_with_and_without_parameters() {
    use safesql_core::BindValue;
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    let sql = "SELECT 'NaN'::numeric, 'Infinity'::numeric, '-Infinity'::numeric";
    let plain = driver.execute(sql, &[], 10).await.unwrap();
    let prepared = driver
        .execute(&format!("{sql}, $1::int"), &[BindValue::Int(1)], 10)
        .await
        .unwrap();
    let expected = vec![
        Value::Text("NaN".into()),
        Value::Text("Infinity".into()),
        Value::Text("-Infinity".into()),
    ];
    assert_eq!(plain.rows[0], expected);
    assert_eq!(&prepared.rows[0][..expected.len()], expected);
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBとテーブル作成権限が必要"]
async fn catalog_and_direct_read_only_enforcement() {
    let mut writer = drivers::connect(&config(false)).await.unwrap();
    let name = format!(
        "safesql_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    writer
        .execute(
            &format!("CREATE TABLE \"{name}\" (id integer primary key)"),
            &[],
            10,
        )
        .await
        .unwrap();
    writer
        .execute(&format!("INSERT INTO \"{name}\" VALUES (1)"), &[], 10)
        .await
        .unwrap();
    let dbs = writer.list_children(&[]).await.unwrap();
    let db = dbs[0].key.clone();
    let schema = writer
        .execute("SELECT current_schema()", &[], 10)
        .await
        .unwrap();
    let Value::Text(schema) = &schema.rows[0][0] else {
        panic!("スキーマ名が必要")
    };
    let schema_key = format!("schema:{schema}");
    let tables = writer
        .list_children(&[db.clone(), schema_key.clone(), "folder:tables".into()])
        .await
        .unwrap();
    let cols = writer
        .list_children(&[
            db,
            schema_key,
            "folder:tables".into(),
            format!("table:{name}"),
        ])
        .await
        .unwrap();
    let mut reader = drivers::connect(&config(true)).await.unwrap();
    let delete = reader
        .execute(&format!("DELETE FROM \"{name}\""), &[], 10)
        .await;
    let remaining = writer
        .execute(&format!("SELECT COUNT(*) FROM \"{name}\""), &[], 10)
        .await;
    writer
        .execute(&format!("DROP TABLE \"{name}\""), &[], 10)
        .await
        .unwrap();
    assert!(delete.is_err());
    assert_eq!(remaining.unwrap().rows[0][0], Value::Int(1));
    assert!(tables.iter().any(|node| node.label == name));
    assert!(cols.iter().any(|node| node.label == "id" && node.pk));
}

#[tokio::test]
#[ignore = "専用のPostgreSQLテストDBとスキーマ作成権限が必要"]
async fn catalog_handles_other_schema_comments_and_materialized_views() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    let schema = format!("safesql_catalog_{}", std::process::id());
    for sql in [
        format!("CREATE SCHEMA \"{schema}\""),
        format!("CREATE TABLE \"{schema}\".\"we\"\"ird:表\" (\"番号\" INTEGER PRIMARY KEY, \"名前\" TEXT)"),
        format!("COMMENT ON TABLE \"{schema}\".\"we\"\"ird:表\" IS '顧客表'"),
        format!("COMMENT ON COLUMN \"{schema}\".\"we\"\"ird:表\".\"番号\" IS '顧客番号'"),
        format!("CREATE MATERIALIZED VIEW \"{schema}\".\"集計\" AS SELECT \"番号\" FROM \"{schema}\".\"we\"\"ird:表\""),
    ] {
        driver.execute(&sql, &[], 10).await.unwrap();
    }
    let db = driver.list_children(&[]).await.unwrap()[0].key.clone();
    let schema_key = format!("schema:{schema}");
    let tables = driver
        .list_children(&[db.clone(), schema_key.clone(), "folder:tables".into()])
        .await
        .unwrap();
    let columns = driver
        .list_children(&[
            db.clone(),
            schema_key.clone(),
            "folder:tables".into(),
            "table:we\"ird:表".into(),
        ])
        .await
        .unwrap();
    let views = driver
        .list_children(&[db.clone(), schema_key.clone(), "folder:views".into()])
        .await
        .unwrap();
    let view_columns = driver
        .list_children(&[db, schema_key, "folder:views".into(), "view:集計".into()])
        .await
        .unwrap();
    let completion = driver.schema().await.unwrap();
    driver
        .execute(&format!("DROP SCHEMA \"{schema}\" CASCADE"), &[], 10)
        .await
        .unwrap();
    assert!(tables
        .iter()
        .any(|n| n.label == "we\"ird:表" && n.sub.as_deref() == Some("顧客表")));
    assert!(columns.iter().any(|n| n.label == "番号"
        && n.pk
        && n.comment.as_deref().is_some_and(|c| c.contains("顧客番号"))));
    assert!(views.iter().any(|n| n.label == "集計" && n.expandable));
    assert!(view_columns.iter().any(|n| n.label == "番号"));
    assert!(completion
        .tables
        .iter()
        .any(|(name, cols)| name == &format!("{schema}.we\"ird:表")
            && cols.iter().any(|c| c == "名前")));
}

#[tokio::test]
#[ignore = "isolated local PostgreSQL cluster required"]
async fn isolated_write_review_upsert_merge_and_rollback() {
    use safesql_core::write_review::Preview;
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!(cfg.host, "127.0.0.1");
    assert_eq!(cfg.port, Some(25493));
    assert_eq!(cfg.user, "veqsql_test");
    assert_eq!(cfg.database, "postgres");
    let name = format!("vqs_review_probe_{}", std::process::id());
    let mut session = Session::open(cfg.clone()).await.unwrap();
    let mut observer = Session::open(cfg).await.unwrap();
    verify_dedicated_datadir(&mut session).await;
    for result in session.run_script(&format!("CREATE TABLE {name} (id integer PRIMARY KEY, value text); INSERT INTO {name} VALUES (1, 'original')"), &[]).await { result.unwrap(); }
    let upsert = format!("INSERT INTO {name} VALUES (1, 'modified') ON CONFLICT(id) DO UPDATE SET value=EXCLUDED.value");
    let merge = format!("MERGE INTO {name} AS t USING (VALUES (1, 'merged')) AS s(id, value) ON t.id=s.id WHEN MATCHED THEN UPDATE SET value=s.value");
    let cte = format!("WITH source(id, value) AS (VALUES (1, 'cte')) INSERT INTO {name} SELECT * FROM source ON CONFLICT(id) DO UPDATE SET value=EXCLUDED.value");
    for sql in [&upsert, &merge, &cte] {
        let mut count = 0;
        let mut reject = |preview: Preview| {
            assert!(preview.unverified);
            count += 1;
            Box::pin(std::future::ready(false)) as Pin<Box<dyn Future<Output = bool> + Send>>
        };
        let outcome = session.run_script_with_write_review(sql, &[], None, &mut reject).await;
        assert!(matches!(outcome[0], Err(Error::Cancelled)), "denial must prevent: {sql}");
        assert_eq!(count, 1);
        let mut approve = |preview: Preview| {
            assert!(preview.unverified);
            Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>
        };
        let outcome = session.run_script_with_write_review(sql, &[], None, &mut approve).await;
        assert!(outcome[0].is_ok(), "approved SQL failed: {sql}: {:?}", outcome[0].as_ref().err());
        assert!(session.in_transaction(), "approved SQL must remain pending: {sql}");
        let query = format!("SELECT value FROM {name} WHERE id=1");
        let visible = observer.run_script(&query, &[]).await;
        assert_eq!(visible[0].as_ref().unwrap().rows, vec![vec![Value::Text("original".into())]]);
        session.rollback().await.unwrap();
        let after = observer.run_script(&query, &[]).await;
        assert_eq!(after[0].as_ref().unwrap().rows, vec![vec![Value::Text("original".into())]]);
    }
    assert!(session.run_script(&format!("DROP TABLE {name}"), &[]).await[0].is_ok());
}

#[tokio::test]
#[ignore = "isolated local PostgreSQL cluster required"]
async fn isolated_cancelled_session_refuses_reuse_until_reconnected() {
    use std::time::Duration;
    let mut cfg = config(false);
    if let Some(ca) = std::env::var_os("VEQSQL_SAFETY_PG_TLS_CA") {
        cfg.ssl_mode = Some(safesql_core::config::SslMode::VerifyFull);
        cfg.ssl_root_cert = Some(ca.into());
    }
    assert_eq!((&*cfg.host, cfg.port, &*cfg.user, &*cfg.database), ("127.0.0.1", Some(25493), "veqsql_test", "postgres"));
    let mut session = Session::open(cfg.clone()).await.unwrap();
    if cfg.ssl_root_cert.is_some() { assert_eq!(session.tls_state(), safesql_core::config::TlsState::Verified); }
    verify_dedicated_datadir(&mut session).await;
    let syntax_error = session.run_script("SELECT FROM no_such_table_for_cancel_test", &[]).await;
    assert!(syntax_error[0].is_err());
    assert!(!matches!(syntax_error[0], Err(Error::Cancelled)), "unrelated SQL error classified as cancellation");
    let cancellation = session.postgres_cancellation().unwrap();
    let task = tokio::spawn(async move {
        let result = session.run_script("SELECT pg_sleep(30); SELECT 42", &[]).await;
        (session, result)
    });
    let mut monitor = Session::open(cfg.clone()).await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let result = monitor.run_script("SELECT count(*) FROM pg_stat_activity WHERE query='SELECT pg_sleep(30)' AND state='active' AND wait_event='PgSleep'", &[]).await.remove(0).unwrap();
        if result.rows == vec![vec![Value::Int(1)]] { break; }
        assert!(tokio::time::Instant::now() < deadline, "query did not start");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(tokio::time::timeout(Duration::from_secs(5), cancellation.request()).await.unwrap());
    let (mut session, result) = tokio::time::timeout(Duration::from_secs(10), task).await.unwrap().unwrap();
    assert!(matches!(result[0], Err(Error::Cancelled)), "confirmed PostgreSQL cancellation was not classified as stopped: {:?}", result[0]);
    assert_eq!(result.len(), 1, "following statement must not execute");
    assert!(session.transaction_state_uncertain());
    assert!(session.run_script("SELECT 42", &[]).await[0].is_err(), "cancelled session was reused");
    let mut fresh = Session::open(cfg).await.unwrap();
    let value = fresh.run_script("SELECT 42", &[]).await.remove(0).unwrap();
    assert_eq!(value.rows, vec![vec![Value::Int(42)]]);
}

#[tokio::test]
#[ignore = "isolated local PostgreSQL cluster required"]
async fn isolated_cancel_with_pending_update_preserves_other_session_data() {
    use std::time::Duration;
    let mut cfg = config(false);
    if let Some(ca) = std::env::var_os("VEQSQL_SAFETY_PG_TLS_CA") {
        cfg.ssl_mode = Some(safesql_core::config::SslMode::VerifyFull);
        cfg.ssl_root_cert = Some(ca.into());
    } else {
        cfg.ssl_mode = Some(safesql_core::config::SslMode::Disable);
    }
    assert_eq!((&*cfg.host, cfg.port, &*cfg.user, &*cfg.database), ("127.0.0.1", Some(25493), "veqsql_test", "postgres"));
    let mut session = Session::open(cfg.clone()).await.unwrap();
    if cfg.ssl_root_cert.is_some() { assert_eq!(session.tls_state(), safesql_core::config::TlsState::Verified); }
    verify_dedicated_datadir(&mut session).await;
    let mut monitor = Session::open(cfg.clone()).await.unwrap();
    let table = format!("vqs_cancel_pending_{}", std::process::id());
    for result in monitor.run_script(&format!("CREATE TABLE {table}(id integer primary key, n integer); INSERT INTO {table} VALUES(1,1)"), &[]).await { result.unwrap(); }
    let backend = session.run_script("SELECT pg_backend_pid()", &[]).await.remove(0).unwrap();
    let pid = match backend.rows[0][0] { Value::Int(value) => value, _ => panic!("invalid backend pid") };
    session.begin().await.unwrap();
    session.run_script(&format!("UPDATE {table} SET n=2 WHERE id=1"), &[]).await.remove(0).unwrap();
    let cancellation = session.postgres_cancellation().unwrap();
    let later = format!("SELECT pg_sleep(30); UPDATE {table} SET n=3 WHERE id=1");
    let task = tokio::spawn(async move {
        let result = session.run_script(&later, &[]).await;
        (session, result)
    });
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let result = monitor.run_script("SELECT count(*) FROM pg_stat_activity WHERE query='SELECT pg_sleep(30)' AND state='active' AND wait_event='PgSleep'", &[]).await.remove(0).unwrap();
        if result.rows == vec![vec![Value::Int(1)]] { break; }
        assert!(tokio::time::Instant::now() < deadline, "query did not start");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(tokio::time::timeout(Duration::from_secs(5), cancellation.request()).await.unwrap());
    let (mut session, result) = tokio::time::timeout(Duration::from_secs(10), task).await.unwrap().unwrap();
    assert!(result[0].is_err(), "cancelled query was reported as successful");
    assert_eq!(result.len(), 1, "following statement must not execute");
    assert!(session.transaction_state_uncertain());
    assert!(session.run_script("SELECT 42", &[]).await[0].is_err(), "cancelled session was reused");
    let before = monitor.run_script(&format!("SELECT n FROM {table} WHERE id=1"), &[]).await.remove(0).unwrap();
    assert_eq!(before.rows, vec![vec![Value::Int(1)]], "uncommitted update became visible");
    drop(session);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let active = monitor.run_script(&format!("SELECT count(*) FROM pg_stat_activity WHERE pid={pid}"), &[]).await.remove(0).unwrap();
        if active.rows == vec![vec![Value::Int(0)]] { break; }
        assert!(tokio::time::Instant::now() < deadline, "cancelled backend did not disconnect");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut fresh = Session::open(cfg).await.unwrap();
    let value = fresh.run_script(&format!("SELECT n FROM {table} WHERE id=1"), &[]).await.remove(0).unwrap();
    assert_eq!(value.rows, vec![vec![Value::Int(1)]], "cancelled session committed its update");
    monitor.run_script(&format!("DROP TABLE {table}"), &[]).await.remove(0).unwrap();
}

#[tokio::test]
#[ignore = "isolated local PostgreSQL cluster required"]
async fn isolated_review_rejects_changed_or_new_rows_before_approval() {
    use safesql_core::write_review::Preview;
    use std::{future::Future, pin::Pin, sync::Arc};
    let cfg = config(false);
    assert_eq!((&*cfg.host, cfg.port, &*cfg.user, &*cfg.database), ("127.0.0.1", Some(25493), "veqsql_test", "postgres"));
    let mut session = Session::open(cfg.clone()).await.unwrap();
    verify_dedicated_datadir(&mut session).await;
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

#[cfg(feature = "sqlite")]
#[tokio::test]
#[ignore = "requires a new disposable initlab database on localhost:25496"]
async fn sample_postgres_init_can_run_twice_through_write_review() {
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!(cfg.host, "127.0.0.1");
    assert_eq!(cfg.port, Some(25496));
    assert!(cfg.database.starts_with("initlab_") && cfg.database.ends_with("_ui"));
    let mut session = Session::open(cfg).await.unwrap();
    let initial = session.run_script("SELECT to_regclass('customers')::text", &[]).await;
    assert!(matches!(initial[0].as_ref().unwrap().rows[0][0], Value::Null));
    let script = include_str!("../../veqsql-testdb/postgres/01-init.sql");
    let expected = session.split_script(script).len();
    assert!(expected > 100);
    for attempt in 0..2 {
        let mut approve = |_: safesql_core::write_review::Preview| -> Pin<Box<dyn Future<Output=bool> + Send>> {
            Box::pin(std::future::ready(true))
        };
        let outcomes = session.run_script_with_write_review(script, &[], None, &mut approve).await;
        assert_eq!(outcomes.len(), expected, "attempt {attempt}: last={:?}", outcomes.last());
        for (index, outcome) in outcomes.into_iter().enumerate() {
            assert!(outcome.is_ok(), "attempt {attempt} statement {} failed: {:?}",index+1,outcome.err());
        }
        if session.in_transaction() { session.commit().await.unwrap(); }
    }
    let result = session.run_script("SELECT count(*) FROM customers", &[]).await;
    assert_eq!(result[0].as_ref().unwrap().rows[0][0], Value::Int(12));
}
