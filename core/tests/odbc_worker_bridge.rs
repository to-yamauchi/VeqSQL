#![cfg(all(windows, feature = "odbc-worker-experimental"))]
//! Dedicated-file diagnostic: Rust talks to the isolated ODBC worker prototype.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use safesql_core::experimental_odbc_worker::WorkerTransport;
use std::{path::Path, time::Duration};

struct Worker {
    transport: WorkerTransport,
}

#[test]
#[ignore = "ハングする試験ワーカーが必要"]
fn worker_open_timeout_terminates_unreturned_process() {
    use safesql_core::experimental_odbc_session::ExperimentalWorkerSession;
    let before = std::env::var("SAFESQL_TEST_ODBC_HANG_BEFORE").unwrap();
    let after = std::env::var("SAFESQL_TEST_ODBC_HANG_AFTER").unwrap();
    for path in [&before, &after] {
        let marker = format!("{path}.marker");
        let started = std::time::Instant::now();
        let result = ExperimentalWorkerSession::connect(
            Path::new(path),
            &"x".repeat(250_000),
            true,
            Duration::from_millis(200),
        );
        assert!(matches!(result, Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut));
        assert!(started.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(1800));
        assert!(
            !Path::new(&marker).exists(),
            "timed out worker kept running"
        );
    }
}
impl Worker {
    fn start(path: &str) -> Self {
        Self {
            transport: WorkerTransport::start(Path::new(path)).expect("start diagnostic worker"),
        }
    }
    fn send(&self, line: &str) {
        self.transport.sender().send(line).unwrap();
    }
    fn expect(&self, expected: &str) {
        assert_eq!(
            self.transport.receive(Duration::from_secs(30)).unwrap(),
            expected
        );
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if self.transport.try_wait().ok().flatten().is_none() {
            let _ = self.transport.force_terminate();
        }
        let _ = self.transport.wait();
    }
}

#[tokio::test]
#[ignore = "専用AccessファイルとODBCワーカーが必要"]
async fn access_worker_formatting_preserves_query_results() {
    use safesql_core::{format::format_sql, ConnConfig, DbKind, Param, ParamType, Session};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let config = ConnConfig {
        id: "access-format".into(),
        name: "access-format".into(),
        kind: DbKind::Odbc,
        host: String::new(),
        port: None,
        database: String::new(),
        user: String::new(),
        odbc_conn_str: format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
    };
    let mut session = Session::open_experimental_odbc(config, Path::new(&exe))
        .await
        .unwrap();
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

#[test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
fn access_stage_protocol_preserves_uncommitted_values_and_binary() {
    use safesql_core::experimental_odbc_worker::{decode_query_result, open_request, StageChunks};
    use safesql_core::federated::StagedValue;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut worker = Worker::start(&exe);
    worker.send(&open_request(&connection));
    worker.expect("OPEN\tOK");
    worker.send("BEGIN");
    worker.expect("BEGIN\tSTARTED");
    worker.expect("BEGIN\tOK");
    worker.send(&format!(
        "MUTATE\tupdate\t{}",
        STANDARD.encode("UPDATE stage_values SET id=2 WHERE id=1")
    ));
    worker.expect("EXEC\tupdate\tSTARTED");
    worker.expect(&format!("RESULT\tupdate\tOK\t{}", STANDARD.encode("1")));
    worker.send(&format!(
        "STAGE_ACCESS\tstage\t{}",
        STANDARD.encode("stage_values")
    ));
    worker.expect("EXEC\tstage\tSTARTED");
    let mut stage = StageChunks::new("stage").unwrap();
    let (chunks, truncated) = loop {
        let line = worker.transport.receive(Duration::from_secs(30)).unwrap();
        if line.starts_with("STAGE_CHUNK\t") {
            stage.push(&line).unwrap();
            continue;
        }
        let encoded = line
            .strip_prefix("RESULT\tstage\tOK\t")
            .expect("Access取込が失敗しました");
        let bytes = STANDARD.decode(encoded).unwrap();
        let end: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        break (
            end["chunks"].as_u64().unwrap() as usize,
            end["truncated"].as_bool().unwrap(),
        );
    };
    let result = stage.finish(chunks, truncated).unwrap();
    assert_eq!(result.columns, ["id", "flag", "stamp", "payload", "data"]);
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0][0], StagedValue::Int(2));
    assert_eq!(result.rows[0][1], StagedValue::Int(-1));
    assert_eq!(
        result.rows[0][2],
        StagedValue::Text("2026-01-02 03:04:05".into())
    );
    assert!(
        matches!(&result.rows[0][3], StagedValue::Text(value) if value.chars().count() == 100_001)
    );
    assert!(matches!(&result.rows[0][4], StagedValue::Binary(value) if value.len() == 12_345));
    worker.send("ROLLBACK");
    worker.expect("ROLLBACK\tSTARTED");
    worker.expect("ROLLBACK\tOK");
    worker.send(&format!(
        "QUERY\tcheck\t{}",
        STANDARD.encode("SELECT id FROM stage_values")
    ));
    worker.expect("EXEC\tcheck\tSTARTED");
    let result = decode_query_result(
        &worker.transport.receive(Duration::from_secs(30)).unwrap(),
        "check",
    )
    .unwrap();
    assert_eq!(result.rows, vec![vec![safesql_core::Value::Int(1)]]);
    worker.send("QUIT");
    worker.expect("CLOSE\tOK");
    assert!(worker.transport.wait().unwrap().success());
}

#[test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
fn access_stage_protocol_refuses_fractional_dates_and_decimal() {
    use safesql_core::experimental_odbc_worker::open_request;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    for (table, code) in [("stage_fraction", "PRECISION"), ("stage_decimal", "TYPE")] {
        let mut worker = Worker::start(&exe);
        worker.send(&open_request(&connection));
        worker.expect("OPEN\tOK");
        worker.send(&format!("STAGE_ACCESS\tstage\t{}", STANDARD.encode(table)));
        worker.expect("EXEC\tstage\tSTARTED");
        loop {
            let response = worker.transport.receive(Duration::from_secs(30)).unwrap();
            if response.starts_with("STAGE_CHUNK\t") {
                continue;
            }
            assert_eq!(response, format!("RESULT\tstage\tERROR_STAGE\t{code}"));
            break;
        }
        worker.send("DISCARD");
        worker.expect("DISCARD\tCLOSED_OUTCOME_UNKNOWN");
        worker.send("QUIT");
        worker.expect("CLOSE\tOK");
        assert!(worker.transport.wait().unwrap().success());
    }
    let mut worker = Worker::start(&exe);
    worker.send(&open_request(&connection));
    worker.expect("OPEN\tOK");
    worker.send(&format!(
        "STAGE_ACCESS\tbad\t{}",
        STANDARD.encode("unsafe]name")
    ));
    worker.expect("EXEC\tbad\tPARAMETER_REJECTED");
    worker.send("QUIT");
    worker.expect("CLOSE\tOK");
    assert!(worker.transport.wait().unwrap().success());
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn experimental_access_federation_uses_uncommitted_worker_session() {
    use safesql_core::{ConnConfig, DbKind, Session, Value};
    use std::sync::{atomic::AtomicBool, Arc};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let config = ConnConfig {
        id: "access-stage".into(),
        name: "A".into(),
        kind: DbKind::Odbc,
        host: String::new(),
        port: None,
        database: String::new(),
        user: String::new(),
        odbc_conn_str: format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
    };
    let mut access = Session::open_experimental_odbc(config, Path::new(&exe))
        .await
        .unwrap();
    let config = ConnConfig {
        id: "sqlite-stage".into(),
        name: "B".into(),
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
    };
    let mut sqlite = Session::open(config).await.unwrap();
    for result in sqlite
        .run_script(
            "CREATE TABLE lookup(id INTEGER, label TEXT); INSERT INTO lookup VALUES(2,'一致')",
            &[],
        )
        .await
    {
        result.unwrap();
    }
    access.begin().await.unwrap();
    access
        .run_script("UPDATE stage_values SET id=2 WHERE id=1", &[])
        .await
        .remove(0)
        .unwrap();
    let result = safesql_core::federated::execute("SELECT a.id,a.flag,a.stamp,length(a.payload),length(a.data),b.label FROM A.stage_values a JOIN B.lookup b ON a.id=b.id", &[], &mut [&mut access, &mut sqlite], Arc::new(AtomicBool::new(false)), 100, 4_000_000, 100).await.unwrap();
    assert_eq!(
        result.rows,
        vec![vec![
            Value::Int(2),
            Value::Int(-1),
            Value::Text("2026-01-02 03:04:05".into()),
            Value::Int(100_001),
            Value::Int(12_345),
            Value::Text("一致".into())
        ]]
    );
    assert!(access.in_transaction());
    access.rollback().await.unwrap();
    let after = access
        .run_script("SELECT id FROM stage_values", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(after.rows, vec![vec![Value::Int(1)]]);
    access.experimental_shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn experimental_access_federation_explains_unsupported_values() {
    use safesql_core::{ConnConfig, DbKind, Error, Session};
    use std::sync::{atomic::AtomicBool, Arc};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    for (table, expected) in [("stage_fraction", "秒未満"), ("stage_decimal", "列型")] {
        let config = ConnConfig {
            id: "access-error".into(),
            name: "A".into(),
            kind: DbKind::Odbc,
            host: String::new(),
            port: None,
            database: String::new(),
            user: String::new(),
            odbc_conn_str: format!(
                "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
            ),
            read_only: false,
            ssl_mode: None,
            ssl_root_cert: None, default_schema: None,
            password: None,
        };
        let mut access = Session::open_experimental_odbc(config, Path::new(&exe))
            .await
            .unwrap();
        let sql = format!("SELECT * FROM A.{table}");
        let result = safesql_core::federated::execute(
            &sql,
            &[],
            &mut [&mut access],
            Arc::new(AtomicBool::new(false)),
            100,
            4_000_000,
            100,
        )
        .await;
        assert!(matches!(result, Err(Error::Sql(message)) if message.contains(expected)));
        assert!(access.transaction_state_uncertain());
        access.experimental_discard().await.unwrap();
    }
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn experimental_access_federation_stop_discards_partial_data() {
    use safesql_core::{ConnConfig, DbKind, Session};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let config = ConnConfig {
        id: "access-stop".into(),
        name: "A".into(),
        kind: DbKind::Odbc,
        host: String::new(),
        port: None,
        database: String::new(),
        user: String::new(),
        odbc_conn_str: format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
    };
    let mut access = Session::open_experimental_odbc(config, Path::new(&exe))
        .await
        .unwrap();
    let terminator = access.experimental_terminator().unwrap();
    let cancellation = Arc::new(AtomicBool::new(false));
    let worker_flag = cancellation.clone();
    let mut task = tokio::spawn(async move {
        let result = safesql_core::federated::execute(
            "SELECT COUNT(*) FROM A.stage_many",
            &[],
            &mut [&mut access],
            worker_flag,
            100_000,
            8_000_000,
            100,
        )
        .await;
        (result, access)
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    cancellation.store(true, Ordering::Release);
    let (result, mut access) = match tokio::time::timeout(Duration::from_secs(20), &mut task).await
    {
        Ok(result) => result.unwrap(),
        Err(_) => {
            let _ = terminator.terminate();
            let _ = tokio::time::timeout(Duration::from_secs(10), task).await;
            panic!("停止応答が時間切れ");
        }
    };
    assert!(result.is_err());
    assert!(access.transaction_state_uncertain());
    assert!(access
        .run_script("SELECT id FROM stage_values", &[])
        .await
        .remove(0)
        .is_err());
    access.experimental_discard().await.unwrap();
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn experimental_driver_marks_clipped_text_incomplete() {
    use safesql_core::{drivers::Driver, experimental_odbc_driver::ExperimentalOdbcDriver};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut driver = ExperimentalOdbcDriver::connect(Path::new(&exe), &connection, true, false)
        .await
        .unwrap();
    let result = driver
        .execute("SELECT payload FROM long_values", &[], 100)
        .await
        .unwrap();
    assert!(result.truncated);
    assert!(!result.warnings.is_empty());
    assert!(safesql_core::comparison::compare(&result, &result, &[0]).is_err());
    assert!(driver
        .execute("SELECT COUNT(*) FROM items", &[], 100)
        .await
        .is_ok());
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn experimental_driver_streams_large_results_without_clipping() {
    use safesql_core::{drivers::Driver, experimental_odbc_driver::ExperimentalOdbcDriver, Value};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut driver = ExperimentalOdbcDriver::connect(Path::new(&exe), &connection, true, false)
        .await
        .unwrap();
    let rows = driver
        .execute(
            "SELECT a.id, b.id FROM items AS a, items AS b ORDER BY a.id, b.id",
            &[],
            2000,
        )
        .await
        .unwrap();
    assert_eq!(rows.rows.len(), 1225);
    assert!(!rows.truncated);
    assert_eq!(rows.rows.first(), Some(&vec![Value::Int(0), Value::Int(0)]));
    assert_eq!(
        rows.rows.last(),
        Some(&vec![Value::Int(34), Value::Int(34)])
    );
    let limited = driver
        .execute(
            "SELECT id FROM items WHERE id >= ? ORDER BY id",
            &[safesql_core::BindValue::Int(0)],
            3,
        )
        .await
        .unwrap();
    assert_eq!(
        limited.rows,
        vec![
            vec![Value::Int(0)],
            vec![Value::Int(1)],
            vec![Value::Int(2)]
        ]
    );
    assert!(limited.truncated);
    let exact = driver
        .execute("SELECT id FROM items WHERE id < 3 ORDER BY id", &[], 3)
        .await
        .unwrap();
    assert_eq!(exact.rows.len(), 3);
    assert!(!exact.truncated);
    let zero = driver
        .execute("SELECT id FROM items", &[], 0)
        .await
        .unwrap();
    assert!(zero.rows.is_empty() && zero.truncated);
    driver
        .execute("CREATE TABLE bulk_long (payload MEMO)", &[], 10)
        .await
        .unwrap();
    let payload = "あ".repeat(25_000);
    for _ in 0..35 {
        driver
            .execute(
                "INSERT INTO bulk_long (payload) VALUES (?)",
                &[safesql_core::BindValue::Text(payload.clone())],
                10,
            )
            .await
            .unwrap();
    }
    let text = driver
        .execute("SELECT payload FROM bulk_long", &[], 100)
        .await
        .unwrap();
    assert_eq!(text.rows.len(), 35);
    assert!(!text.truncated);
    assert!(text
        .rows
        .iter()
        .all(|row| matches!(&row[0], Value::Text(value) if value.chars().count() == 25_000)));
    driver
        .execute("DROP TABLE bulk_long", &[], 10)
        .await
        .unwrap();
    assert!(driver
        .execute("SELECT COUNT(*) FROM items", &[], 100)
        .await
        .is_ok());
    driver.shutdown().await.unwrap();
}

#[test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
fn stopping_after_first_chunk_never_publishes_partial_result() {
    use safesql_core::experimental_odbc_session::{ControlOutcome, ExperimentalWorkerSession};
    use safesql_core::experimental_odbc_worker::ExecutionOutcome;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        true,
        Duration::from_secs(30),
    )
    .unwrap();
    let stop = session
        .start_sql(
            "chunk-stop",
            "SELECT a.id,b.id,c.id,d.id FROM items AS a,items AS b,items AS c,items AS d",
            &[],
            true,
        )
        .unwrap();
    let until_chunk = std::time::Instant::now();
    while session.buffered_chunks() == 0 {
        assert!(
            until_chunk.elapsed() < Duration::from_secs(20),
            "チャンク受信が時間切れ"
        );
        assert!(session
            .poll_sql(Duration::from_millis(200))
            .unwrap()
            .is_none());
    }
    assert!(stop.request().unwrap());
    let started = std::time::Instant::now();
    loop {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "停止応答が時間切れ"
        );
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

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn access_worker_exact_decimal_survives_excel_export() {
    use calamine::{Data, Reader, Xlsx};
    use safesql_core::{
        drivers::Driver, excel, experimental_odbc_driver::ExperimentalOdbcDriver, Value,
    };
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut driver = ExperimentalOdbcDriver::connect(Path::new(&exe), &connection, true, false)
        .await
        .unwrap();
    let result = driver
        .execute("SELECT amount FROM safesql_precise", &[], 10)
        .await
        .unwrap();
    assert_eq!(
        result.rows[0][0],
        Value::Text("12345678901234567890.1234".into())
    );
    let bytes = excel::to_xlsx_bytes(&[("Access".into(), result)]).unwrap();
    let mut workbook: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes)).unwrap();
    assert_eq!(
        workbook
            .worksheet_range("Access")
            .unwrap()
            .get_value((1, 0)),
        Some(&Data::String("12345678901234567890.1234".into()))
    );
    driver.shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn access_worker_empty_database_returns_empty_catalog() {
    use safesql_core::{drivers::Driver, experimental_odbc_driver::ExperimentalOdbcDriver};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut driver = ExperimentalOdbcDriver::connect(Path::new(&exe), &connection, true, false)
        .await
        .unwrap();
    let folders = driver.list_children(&["db:ODBC".into()]).await.unwrap();
    assert!(folders
        .iter()
        .any(|node| node.key == "folder:tables" && node.count == Some(0)));
    assert!(!folders.iter().any(|node| node.key == "folder:views"));
    assert!(driver.schema().await.unwrap().tables.is_empty());
    driver.shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn access_worker_empty_views_are_not_a_metadata_failure() {
    use safesql_core::{drivers::Driver, experimental_odbc_driver::ExperimentalOdbcDriver, Value};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut driver = ExperimentalOdbcDriver::connect(Path::new(&exe), &connection, true, false)
        .await
        .unwrap();
    let folders = driver.list_children(&["db:ODBC".into()]).await.unwrap();
    assert!(folders.iter().any(|node| node.key == "folder:tables"));
    assert!(!folders.iter().any(|node| node.key == "folder:views"));
    let result = driver
        .execute("SELECT COUNT(*) FROM items", &[], 10)
        .await
        .unwrap();
    assert!(matches!(result.rows[0][0], Value::Int(_)));
    driver
        .execute(
            "CREATE VIEW safesql_worker_view AS SELECT id FROM items",
            &[],
            10,
        )
        .await
        .unwrap();
    let folders = driver.list_children(&["db:ODBC".into()]).await.unwrap();
    assert!(folders.iter().any(|node| node.key == "folder:views"));
    let views = driver
        .list_children(&["db:ODBC".into(), "folder:views".into()])
        .await
        .unwrap();
    assert!(views.iter().any(|node| node.label == "safesql_worker_view"));
    // Access ODBCは保存クエリのDROP VIEWを受け付けないため、使い捨ての専用ファイルを使用する。
    driver.shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn experimental_driver_cancels_and_rolls_back() {
    use safesql_core::{
        drivers::Driver, experimental_odbc_driver::ExperimentalOdbcDriver, Error, Value,
    };
    use std::sync::atomic::Ordering;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut driver =
        ExperimentalOdbcDriver::connect(std::path::Path::new(&exe), &connection, true, false)
            .await
            .unwrap();
    let folders = driver.list_children(&["db:ODBC".into()]).await.unwrap();
    assert!(folders
        .iter()
        .any(|n| n.key == "folder:indexes" && !n.expandable && n.label.contains("取得できません")));
    assert!(driver
        .execute("SELECT id FROM items; DELETE FROM items", &[], 100)
        .await
        .is_err());
    driver.begin().await.unwrap();
    driver
        .execute("UPDATE items SET id=100 WHERE id=0", &[], 100)
        .await
        .unwrap();
    let flag = driver.cancellation_flag().unwrap();
    let stop = flag.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::Release);
    });
    let result = driver
        .execute(
            "SELECT COUNT(*) FROM items a, items b, items c, items d, items e",
            &[],
            100,
        )
        .await;
    stopper.join().unwrap();
    if std::env::var("SAFESQL_WORKER_TEST_CANCEL_FAIL").as_deref() == Ok("1") {
        assert!(
            matches!(result, Err(Error::CancellationFailedOutcomeUnknown)),
            "{result:?}"
        );
    } else {
        assert!(
            matches!(result, Err(Error::CancellationOutcomeUnknown)),
            "{result:?}"
        );
    }
    assert_eq!(driver.transaction_state().await.unwrap(), None);
    flag.store(false, Ordering::Release);
    assert!(driver
        .execute("UPDATE items SET id=200 WHERE id=1", &[], 100)
        .await
        .is_err());
    driver.rollback().await.unwrap();
    let result = driver
        .execute("SELECT COUNT(*) FROM items WHERE id=0", &[], 100)
        .await
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(1));
    driver.shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn stopped_autocommit_explains_reconnect_without_claiming_rollback() {
    use safesql_core::{drivers::Driver, experimental_odbc_driver::ExperimentalOdbcDriver, Error};
    use std::sync::atomic::Ordering;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut driver = ExperimentalOdbcDriver::connect(Path::new(&exe), &connection, true, false)
        .await
        .unwrap();
    let flag = driver.cancellation_flag().unwrap();
    let stop = flag.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::Release);
    });
    let result = driver
        .execute(
            "SELECT COUNT(*) FROM items a, items b, items c, items d, items e",
            &[],
            100,
        )
        .await;
    stopper.join().unwrap();
    assert!(matches!(
        result,
        Err(Error::CancellationOutcomeUnknown) | Err(Error::CancellationFailedOutcomeUnknown)
    ));
    flag.store(false, Ordering::Release);
    let error = driver.rollback().await.unwrap_err().to_string();
    assert!(error.contains("再接続"), "{error}");
    assert_eq!(driver.transaction_state().await.unwrap(), None);
    assert!(driver
        .execute("SELECT id FROM items", &[], 100)
        .await
        .is_err());
    drop(driver);
    let mut reconnected =
        ExperimentalOdbcDriver::connect(Path::new(&exe), &connection, true, false)
            .await
            .unwrap();
    let result = reconnected
        .execute("SELECT id FROM items WHERE id=2", &[], 100)
        .await
        .unwrap();
    assert_eq!(result.rows.len(), 1);
    reconnected.shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn sql_error_without_cancel_does_not_claim_stop_request() {
    use safesql_core::{drivers::Driver, experimental_odbc_driver::ExperimentalOdbcDriver, Error};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut driver = ExperimentalOdbcDriver::connect(Path::new(&exe), &connection, true, false)
        .await
        .unwrap();
    let error = driver
        .execute("SELECT * FROM nonexistent_safesql_test", &[], 100)
        .await
        .unwrap_err();
    assert!(
        matches!(&error, Error::OdbcOutcomeUnknown(code) if code.len() == 5),
        "{error:?}"
    );
    assert!(!error.to_string().contains("停止"));
    assert_eq!(driver.transaction_state().await.unwrap(), None);
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn session_termination_handle_works_while_sql_owns_session() {
    use safesql_core::{ConnConfig, DbKind, Session, Value};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let config = ConnConfig {
        id: "force-handle-test".into(),
        name: "test".into(),
        kind: DbKind::Odbc,
        host: String::new(),
        port: None,
        database: String::new(),
        user: String::new(),
        odbc_conn_str: format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
    };
    let mut session = Session::open_experimental_odbc(config.clone(), Path::new(&exe))
        .await
        .unwrap();
    session.begin().await.unwrap();
    let update = session
        .run_script("UPDATE items SET id=100 WHERE id=1", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(update.affected, 1);
    let terminator = session.experimental_terminator().unwrap();
    let task = tokio::spawn(async move {
        let result = session.run_script("SELECT COUNT(*) FROM items a, items b, items c, items d, items e; UPDATE items SET id=200 WHERE id=2", &[]).await;
        (session, result)
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(terminator.terminate().unwrap());
    let (mut session, result) = task.await.unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].is_err());
    assert!(session.transaction_state_uncertain());
    assert!(session.commit().await.is_err());
    drop(session);
    let mut fresh = Session::open_experimental_odbc(config, Path::new(&exe))
        .await
        .unwrap();
    let result = fresh
        .run_script("SELECT id FROM items WHERE id=1 OR id=200 ORDER BY id", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows, vec![vec![Value::Int(1)]]);
    fresh.experimental_shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
async fn experimental_session_stops_script_and_recovers_transaction() {
    use safesql_core::{ConnConfig, DbKind, Error, Session, Value};
    use std::sync::atomic::Ordering;
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let config = ConnConfig {
        id: "worker-session-test".into(),
        name: "test".into(),
        kind: DbKind::Odbc,
        host: String::new(),
        port: None,
        database: String::new(),
        user: String::new(),
        odbc_conn_str: format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
    };
    let mut session = Session::open_experimental_odbc(config, std::path::Path::new(&exe))
        .await
        .unwrap();
    session.ping().await.unwrap();
    assert_eq!(session.list_children(&[]).await.unwrap()[0].key, "db:test");
    let folders = session.list_children(&["db:test".into()]).await.unwrap();
    assert!(folders.iter().any(|n| n.key == "folder:tables"));
    assert!(folders.iter().any(|n| n.key == "folder:views"));
    assert!(folders
        .iter()
        .any(|n| n.key == "folder:indexes" && n.expandable));
    let indexes = session
        .list_children(&["db:test".into(), "folder:indexes".into()])
        .await
        .unwrap();
    let same: Vec<_> = indexes
        .iter()
        .filter(|n| n.label.eq_ignore_ascii_case("worker_same"))
        .collect();
    assert_eq!(same.len(), 2);
    assert_ne!(same[0].key, same[1].key);
    let tables = session
        .list_children(&["db:test".into(), "folder:tables".into()])
        .await
        .unwrap();
    assert!(tables.iter().any(|n| n.key == "table:items"));
    let views = session
        .list_children(&["db:test".into(), "folder:views".into()])
        .await
        .unwrap();
    assert!(views.iter().any(|n| n.key == "view:worker_sample_view"));
    let cols = session
        .list_children(&[
            "db:test".into(),
            "folder:tables".into(),
            "table:items".into(),
        ])
        .await
        .unwrap();
    assert!(cols.iter().any(|n| n.label == "id" && !n.pk));
    let pk = session
        .list_children(&[
            "db:test".into(),
            "folder:tables".into(),
            "table:worker_keys".into(),
        ])
        .await
        .unwrap();
    assert!(pk
        .iter()
        .any(|n| n.label == "a" && n.pk && n.pk_position == Some(2)));
    assert!(pk
        .iter()
        .any(|n| n.label == "b" && n.pk && n.pk_position == Some(1)));
    let schema = session.schema().await.unwrap();
    assert!(schema
        .tables
        .iter()
        .any(|(name, cols)| name == "items" && cols.iter().any(|c| c == "id")));
    session.begin().await.unwrap();
    assert!(session.experimental_shutdown().await.is_err());
    session
        .run_script("UPDATE items SET id=100 WHERE id=0", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(session
        .schema()
        .await
        .unwrap()
        .tables
        .iter()
        .any(|(name, _)| name == "items"));
    assert!(session.in_transaction());
    let flag = session.cancellation_flag().unwrap();
    let stop = flag.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::Release);
    });
    let result = session.run_script("SELECT COUNT(*) FROM items a, items b, items c, items d, items e; UPDATE items SET id=200 WHERE id=1", &[]).await;
    stopper.join().unwrap();
    assert_eq!(result.len(), 1);
    assert!(matches!(
        result[0],
        Err(Error::CancellationOutcomeUnknown) | Err(Error::CancellationFailedOutcomeUnknown)
    ));
    assert!(session.transaction_state_uncertain());
    flag.store(false, Ordering::Release);
    session.rollback().await.unwrap();
    assert!(!session.transaction_state_uncertain());
    let result = session
        .run_script("SELECT COUNT(*) FROM items WHERE id=0 OR id=200", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(1));
    session.experimental_shutdown().await.unwrap();
}

#[test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
fn rust_worker_cancel_transaction_and_excel_round_trip() {
    use calamine::{Data, Reader, Xlsx};
    use safesql_core::{
        excel,
        experimental_odbc_worker::{
            decode_query_result, open_request, statement_request, ActiveExecution,
            ExecutionOutcome, ExecutionState,
        },
        BindValue, Value,
    };
    use std::io::Cursor;

    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").expect("worker executable required");
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").expect("dedicated Access file required");
    let worker = Worker::start(&exe);
    assert_eq!(
        worker
            .transport
            .receive(Duration::from_millis(20))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::TimedOut
    );
    assert_eq!(
        worker
            .transport
            .sender()
            .send("invalid\nline")
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidInput
    );
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    worker.send(&open_request(&connection));
    worker.expect("OPEN\tOK");
    worker.send(
        &statement_request(
            "bound",
            "SELECT COUNT(*) FROM sample_values WHERE label=?",
            &[BindValue::Text("' OR 1=1 --".into())],
            true,
            true,
        )
        .unwrap(),
    );
    worker.expect("EXEC\tbound\tSTARTED");
    let bound = worker.transport.receive(Duration::from_secs(30)).unwrap();
    assert_eq!(
        decode_query_result(&bound, "bound").unwrap().rows[0][0],
        Value::Int(0)
    );
    worker.send("BEGIN");
    worker.expect("BEGIN\tSTARTED");
    worker.expect("BEGIN\tOK");
    let (mut update, _) = ActiveExecution::start(
        &worker.transport,
        "change",
        "UPDATE items SET id=? WHERE id=?",
        &[BindValue::Int(100), BindValue::Int(0)],
        false,
        true,
    )
    .unwrap();
    let update_outcome = loop {
        if let Some(outcome) = update
            .poll(&worker.transport, Duration::from_secs(30))
            .unwrap()
        {
            break outcome;
        }
    };
    assert!(matches!(
        update_outcome,
        ExecutionOutcome::Mutation(Some(1))
    ));
    let (mut execution, stop) = ActiveExecution::start(
        &worker.transport,
        "heavy",
        "SELECT COUNT(*) FROM items a, items b, items c, items d, items e",
        &[],
        true,
        true,
    )
    .unwrap();
    assert!(execution
        .poll(&worker.transport, Duration::from_secs(30))
        .unwrap()
        .is_none());
    assert_eq!(execution.state(), ExecutionState::Running);
    assert!(execution
        .poll(&worker.transport, Duration::from_millis(10))
        .unwrap()
        .is_none());
    assert_eq!(execution.state(), ExecutionState::Running);
    let stop_thread = stop.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        assert!(stop_thread.request().unwrap());
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let outcome = loop {
        assert!(
            std::time::Instant::now() < deadline,
            "worker did not finish"
        );
        if let Some(outcome) = execution
            .poll(&worker.transport, Duration::from_millis(100))
            .unwrap()
        {
            break outcome;
        }
    };
    let expected_failure = std::env::var("SAFESQL_WORKER_TEST_CANCEL_FAIL").as_deref() == Ok("1");
    match outcome {
        ExecutionOutcome::Unknown { stop_failed, .. } => assert_eq!(stop_failed, expected_failure),
        _ => panic!("stop must leave the result unknown"),
    }
    stopper.join().unwrap();
    assert!(!stop.request().unwrap());
    worker.send(&format!(
        "QUERY\tblocked\t{}",
        STANDARD.encode("SELECT * FROM items")
    ));
    worker.expect("EXEC\tblocked\tSTATE_UNKNOWN");
    worker.send("ROLLBACK");
    worker.expect("ROLLBACK\tSTARTED");
    worker.expect("ROLLBACK\tOK");
    worker.send(&format!(
        "EXEC\tcheck\t{}",
        STANDARD.encode("SELECT COUNT(*) FROM items WHERE id=0")
    ));
    worker.expect("EXEC\tcheck\tSTARTED");
    worker.expect(&format!("RESULT\tcheck\tOK\t{}", STANDARD.encode("1")));
    let (mut query, _) = ActiveExecution::start(
        &worker.transport,
        "decimal",
        "SELECT amount FROM sample_values WHERE id=?",
        &[BindValue::Int(1)],
        true,
        true,
    )
    .unwrap();
    let result = loop {
        if let Some(outcome) = query
            .poll(&worker.transport, Duration::from_secs(30))
            .unwrap()
        {
            match outcome {
                ExecutionOutcome::Query(result) => break result,
                _ => panic!("unexpected outcome"),
            }
        }
    };
    let decimal = "12345678901234567890.1234";
    assert_eq!(result.rows[0][0], Value::Text(decimal.into()));
    let bytes = excel::to_xlsx_bytes(&[("Access".into(), result)]).unwrap();
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    assert_eq!(
        workbook
            .worksheet_range("Access")
            .unwrap()
            .get_value((1, 0)),
        Some(&Data::String(decimal.into()))
    );
    worker.send("QUIT");
    worker.expect("CLOSE\tOK");
}

#[test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
fn session_blocks_overlapping_sql_and_requires_rollback_after_stop() {
    use safesql_core::{
        experimental_odbc_session::{
            ControlOutcome, ExperimentalWorkerSession, TransactionOperation,
        },
        experimental_odbc_worker::{ExecutionOutcome, ExecutionState},
        BindValue, Value,
    };
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        true,
        Duration::from_secs(30),
    )
    .unwrap();
    session
        .start_transaction(TransactionOperation::Begin)
        .unwrap();
    assert!(session.start_sql("busy", "SELECT 1", &[], true).is_err());
    while session.poll_transaction(Duration::from_secs(30)).unwrap()
        != Some(ControlOutcome::Applied)
    {}
    assert!(session.in_transaction());
    session
        .start_sql(
            "update",
            "UPDATE items SET id=? WHERE id=?",
            &[BindValue::Int(100), BindValue::Int(0)],
            false,
        )
        .unwrap();
    assert!(session.start_sql("other", "SELECT 1", &[], true).is_err());
    let update = loop {
        if let Some(outcome) = session.poll_sql(Duration::from_secs(30)).unwrap() {
            break outcome;
        }
    };
    assert!(matches!(update, ExecutionOutcome::Mutation(Some(1))));
    let stop = session
        .start_sql(
            "heavy",
            "SELECT COUNT(*) FROM items a, items b, items c, items d, items e",
            &[],
            true,
        )
        .unwrap();
    assert!(session.poll_sql(Duration::from_secs(30)).unwrap().is_none());
    assert_eq!(session.execution_state(), Some(ExecutionState::Running));
    std::thread::sleep(Duration::from_millis(200));
    assert!(stop.request().unwrap());
    assert!(stop.request().unwrap());
    let outcome = loop {
        if let Some(outcome) = session.poll_sql(Duration::from_secs(30)).unwrap() {
            break outcome;
        }
    };
    assert!(matches!(outcome, ExecutionOutcome::Unknown { .. }));
    assert!(session.in_transaction() && session.state_uncertain());
    assert!(session.start_sql("blocked", "SELECT 1", &[], true).is_err());
    assert!(session
        .start_transaction(TransactionOperation::Commit)
        .is_err());
    assert!(session.shutdown(Duration::from_secs(1)).is_err());
    session
        .start_transaction(TransactionOperation::Rollback)
        .unwrap();
    while session.poll_transaction(Duration::from_secs(30)).unwrap()
        != Some(ControlOutcome::Applied)
    {}
    assert!(!session.in_transaction() && !session.state_uncertain());
    session
        .start_sql("check", "SELECT COUNT(*) FROM items WHERE id=0", &[], true)
        .unwrap();
    let result = loop {
        if let Some(outcome) = session.poll_sql(Duration::from_secs(30)).unwrap() {
            break outcome;
        }
    };
    match result {
        ExecutionOutcome::Query(result) => assert_eq!(result.rows[0][0], Value::Int(1)),
        _ => panic!("unexpected result"),
    }
    session.shutdown(Duration::from_secs(30)).unwrap();

    let mut failed = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        true,
        Duration::from_secs(30),
    )
    .unwrap();
    failed
        .start_sql("invalid", "SELECT * FROM safesql_missing_table", &[], true)
        .unwrap();
    let failure = loop {
        if let Some(outcome) = failed.poll_sql(Duration::from_secs(30)).unwrap() {
            break outcome;
        }
    };
    assert!(matches!(failure, ExecutionOutcome::Unknown { .. }));
    assert!(failed.state_uncertain() && !failed.in_transaction());
    assert!(failed.shutdown(Duration::from_secs(1)).is_err());
    let terminator = failed.terminator();
    assert_eq!(
        failed.discard_and_close(Duration::from_secs(30)).unwrap(),
        ControlOutcome::Unknown
    );
    assert!(
        !terminator.terminate().unwrap(),
        "discard returned before worker exit"
    );
    let mut fresh = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        true,
        Duration::from_secs(30),
    )
    .unwrap();
    fresh
        .start_sql("reconnect", "SELECT COUNT(*) FROM items", &[], true)
        .unwrap();
    loop {
        if let Some(outcome) = fresh.poll_sql(Duration::from_secs(30)).unwrap() {
            assert!(matches!(outcome, ExecutionOutcome::Query(_)));
            break;
        }
    }
    fresh.shutdown(Duration::from_secs(30)).unwrap();
}

#[test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
fn late_stop_ack_is_drained_before_next_control_operation() {
    use safesql_core::{
        experimental_odbc_session::{ControlOutcome, ExperimentalWorkerSession},
        experimental_odbc_worker::{ExecutionOutcome, ExecutionState},
    };
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        true,
        Duration::from_secs(30),
    )
    .unwrap();
    let stop = session
        .start_sql("late-stop-test", "SELECT COUNT(*) FROM items", &[], true)
        .unwrap();
    assert!(stop.request().unwrap());
    // STARTED, CHUNK and RESULT arrive before the deliberately delayed STOP response.
    assert!(session.poll_sql(Duration::from_secs(5)).unwrap().is_none());
    assert!(session.poll_sql(Duration::from_secs(5)).unwrap().is_none());
    assert!(session.poll_sql(Duration::from_secs(5)).unwrap().is_none());
    assert_eq!(
        session.execution_state(),
        Some(ExecutionState::OutcomeUnknown)
    );
    assert!(session.is_busy());
    assert!(matches!(
        session.poll_sql(Duration::from_secs(5)).unwrap(),
        Some(ExecutionOutcome::Unknown { .. })
    ));
    assert!(!stop.request().unwrap());
    assert!(session.state_uncertain());
    // A stale STOP must not be mistaken for the DISCARD response.
    assert_eq!(
        session.discard_and_close(Duration::from_secs(5)).unwrap(),
        ControlOutcome::Unknown
    );
}

#[test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
fn worker_wait_does_not_block_independent_termination() {
    use std::{sync::mpsc, time::Instant};
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let mut transport = WorkerTransport::start(Path::new(&exe)).unwrap();
    let terminator = transport.terminator();
    let (ready, started) = mpsc::channel();
    let waiter = std::thread::spawn(move || {
        ready.send(()).unwrap();
        transport.wait().unwrap()
    });
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    let begin = Instant::now();
    assert!(terminator.terminate().unwrap());
    assert!(begin.elapsed() < Duration::from_secs(3));
    assert!(!waiter.join().unwrap().success());
    assert!(!terminator.terminate().unwrap());
}

#[test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
fn independent_termination_interrupts_waiting_session_without_locking_it() {
    use safesql_core::experimental_odbc_session::{
        ControlOutcome, ExperimentalWorkerSession, TransactionOperation,
    };
    use std::{
        sync::{mpsc, Arc, Mutex},
        time::Instant,
    };
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        true,
        Duration::from_secs(30),
    )
    .unwrap();
    session
        .start_transaction(TransactionOperation::Begin)
        .unwrap();
    while session.poll_transaction(Duration::from_secs(30)).unwrap()
        != Some(ControlOutcome::Applied)
    {}
    session
        .start_sql(
            "prepare-update",
            "UPDATE items SET id=100 WHERE id=1",
            &[],
            false,
        )
        .unwrap();
    loop {
        if let Some(outcome) = session.poll_sql(Duration::from_secs(30)).unwrap() {
            assert!(matches!(
                outcome,
                safesql_core::experimental_odbc_worker::ExecutionOutcome::Mutation(Some(1))
            ));
            break;
        }
    }
    let stop = session
        .start_sql(
            "wait-for-termination",
            "SELECT COUNT(*) FROM items a, items b, items c, items d, items e",
            &[],
            true,
        )
        .unwrap();
    let terminator = session.terminator();
    let shared = Arc::new(Mutex::new(session));
    let thread_session = shared.clone();
    let (ready, started) = mpsc::channel();
    let waiter = std::thread::spawn(move || {
        let mut locked = thread_session.lock().unwrap();
        assert!(locked.poll_sql(Duration::from_secs(30)).unwrap().is_none());
        assert!(stop.request().unwrap());
        ready.send(()).unwrap();
        let response = loop {
            match locked.poll_sql(Duration::from_secs(30)) {
                Ok(None) => continue,
                other => break other,
            }
        };
        assert!(
            response.is_err(),
            "forced termination must not report SQL success"
        );
        assert!(locked.state_uncertain());
        assert!(locked
            .start_transaction(TransactionOperation::Commit)
            .is_err());
    });
    started.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(
        shared.try_lock().is_err(),
        "the SQL waiter should own the session lock"
    );
    let begin = Instant::now();
    assert!(terminator.terminate().unwrap());
    assert!(begin.elapsed() < Duration::from_secs(3));
    waiter.join().unwrap();
    assert!(!terminator.terminate().unwrap());
    drop(shared);
    let mut fresh = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        true,
        Duration::from_secs(30),
    )
    .unwrap();
    fresh
        .start_sql(
            "verify-after-termination",
            "SELECT COUNT(*) FROM items WHERE id=1",
            &[],
            true,
        )
        .unwrap();
    loop {
        if let Some(outcome) = fresh.poll_sql(Duration::from_secs(30)).unwrap() {
            match outcome {
                safesql_core::experimental_odbc_worker::ExecutionOutcome::Query(result) => {
                    assert_eq!(result.rows[0][0], safesql_core::Value::Int(1))
                }
                _ => panic!("unexpected verification result"),
            }
            break;
        }
    }
    fresh.shutdown(Duration::from_secs(5)).unwrap();
}

#[test]
#[ignore = "専用Accessファイルと試作ワーカーが必要"]
fn forced_worker_termination_keeps_outcome_unknown_and_does_not_reuse_connection() {
    use safesql_core::{
        experimental_odbc_session::{
            ControlOutcome, ExperimentalWorkerSession, TransactionOperation,
        },
        experimental_odbc_worker::ExecutionOutcome,
        BindValue, Value,
    };
    let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
    let connection = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};");
    let mut session = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        true,
        Duration::from_secs(30),
    )
    .unwrap();
    session
        .start_transaction(TransactionOperation::Begin)
        .unwrap();
    while session.poll_transaction(Duration::from_secs(30)).unwrap()
        != Some(ControlOutcome::Applied)
    {}
    session
        .start_sql(
            "update-kill",
            "UPDATE items SET id=? WHERE id=?",
            &[BindValue::Int(100), BindValue::Int(0)],
            false,
        )
        .unwrap();
    loop {
        if let Some(result) = session.poll_sql(Duration::from_secs(30)).unwrap() {
            assert!(matches!(result, ExecutionOutcome::Mutation(Some(1))));
            break;
        }
    }
    let stop = session
        .start_sql(
            "kill-heavy",
            "SELECT COUNT(*) FROM items a, items b, items c, items d, items e",
            &[],
            true,
        )
        .unwrap();
    assert!(session.poll_sql(Duration::from_secs(30)).unwrap().is_none());
    assert!(stop.request().unwrap());
    assert_eq!(session.force_terminate().unwrap(), ControlOutcome::Unknown);
    assert!(session.state_uncertain());
    assert!(!stop.request().unwrap());
    assert!(session.poll_sql(Duration::from_millis(1)).is_err());
    assert!(session.poll_transaction(Duration::from_millis(1)).is_err());
    assert!(session
        .start_sql("must-not-run", "SELECT 1", &[], true)
        .is_err());
    assert!(session
        .start_transaction(TransactionOperation::Commit)
        .is_err());
    assert!(session.force_terminate().is_err());

    // The old process is no longer reused. Reopen the dedicated file and observe
    // the value; this observation does not generalize to other failures or drivers.
    std::thread::sleep(Duration::from_millis(500));
    let mut fresh = ExperimentalWorkerSession::connect(
        Path::new(&exe),
        &connection,
        true,
        Duration::from_secs(30),
    )
    .unwrap();
    fresh
        .start_sql(
            "after-kill",
            "SELECT COUNT(*) FROM items WHERE id=0",
            &[],
            true,
        )
        .unwrap();
    let result = loop {
        if let Some(result) = fresh.poll_sql(Duration::from_secs(30)).unwrap() {
            break result;
        }
    };
    match result {
        ExecutionOutcome::Query(result) => assert_eq!(result.rows[0][0], Value::Int(1)),
        _ => panic!("unexpected result"),
    }
    fresh.shutdown(Duration::from_secs(30)).unwrap();
}
