#![cfg(all(feature = "odbc", windows))]
//! 専用Oracle実DBで実行するODBC結合試験。
use safesql_core::{ConnConfig, DbKind, Session, Value};

#[test]
#[ignore = "専用Oracle DBと試験用別プロセスが必要"]
fn oracle_unicode_through_rust_process() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::var_os("SAFESQL_TEST_WIDE_PROCESS").unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut request = |message: serde_json::Value| {
        writeln!(input, "{message}").unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        assert!(output.read_line(&mut line).unwrap() > 0);
        let response: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["ok"], true, "test process reported failure");
        response
    };
    request(
        serde_json::json!({"action":"open", "connection":std::env::var("SAFESQL_TEST_ORACLE_ODBC").unwrap(), "user":"safesql_test", "password":std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap()}),
    );
    request(
        serde_json::json!({"action":"sql", "sql":"CREATE TABLE safesql_wide_proc (id NUMBER(9), label VARCHAR2(100 BYTE))"}),
    );
    request(serde_json::json!({"action":"begin"}));
    request(
        serde_json::json!({"action":"sql", "sql":"INSERT INTO safesql_wide_proc VALUES (1,:text)", "params":[{"name":"text", "type":"text", "value":"日本語😀"}]}),
    );
    request(
        serde_json::json!({"action":"sql", "sql":"INSERT INTO safesql_wide_proc VALUES (2,NULL)"}),
    );
    let result = request(
        serde_json::json!({"action":"sql", "sql":"SELECT label FROM safesql_wide_proc ORDER BY id"}),
    );
    assert_eq!(
        result["result"]["rows"][0][0],
        serde_json::json!({"t":"Text","v":"日本語😀"})
    );
    assert_eq!(
        result["result"]["rows"][1][0],
        serde_json::json!({"t":"Null"})
    );
    request(serde_json::json!({"action":"rollback"}));
    let result =
        request(serde_json::json!({"action":"sql", "sql":"SELECT id FROM safesql_wide_proc"}));
    assert_eq!(result["result"]["rows"].as_array().unwrap().len(), 0);
    request(serde_json::json!({"action":"sql", "sql":"DROP TABLE safesql_wide_proc PURGE"}));
    request(serde_json::json!({"action":"close"}));
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[tokio::test]
#[ignore = "専用Oracle DBとOracle ODBCが必要"]
async fn oracle_unicode_byte_same_transaction() {
    use safesql_core::{Param, ParamType};
    let mut session = Session::open(config()).await.unwrap();
    session
        .run_script(
            "CREATE TABLE safesql_unicode_tx (id NUMBER(9), label VARCHAR2(100 BYTE))",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    session.begin().await.unwrap();
    session
        .run_script(
            "INSERT INTO safesql_unicode_tx VALUES (1,UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00'))",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    session
        .run_script("INSERT INTO safesql_unicode_tx VALUES (2,NULL)", &[])
        .await
        .remove(0)
        .unwrap();
    let parameter = Param {
        name: "text".into(),
        ty: ParamType::Text,
        value: Some("日本語😀".into()),
    };
    session
        .run_script(
            "INSERT INTO safesql_unicode_tx VALUES (3,:text)",
            &[parameter],
        )
        .await
        .remove(0)
        .unwrap();
    let result = session
        .run_script("SELECT id,label FROM safesql_unicode_tx ORDER BY id", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows.len(), 3);
    assert_eq!(result.rows[0][1], Value::Text("日本語😀".into()));
    assert_eq!(result.rows[1][1], Value::Null);
    assert_eq!(result.rows[2][1], Value::Text("日本語😀".into()));
    assert!(!result.truncated);
    session.rollback().await.unwrap();
    let result = session
        .run_script("SELECT id FROM safesql_unicode_tx", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(result.rows.is_empty());
    session
        .run_script("DROP TABLE safesql_unicode_tx PURGE", &[])
        .await
        .remove(0)
        .unwrap();
}

fn config() -> ConnConfig {
    ConnConfig {
        id: "oracle-test".into(),
        name: "oracle-test".into(),
        kind: DbKind::Odbc,
        host: String::new(),
        port: None,
        database: String::new(),
        user: "safesql_test".into(),
        odbc_conn_str: std::env::var("SAFESQL_TEST_ORACLE_ODBC").expect("専用ODBC接続先が必要"),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: Some(std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").expect("一時認証情報が必要")),
    }
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn oracle_long_clob_reports_incomplete_result() {
    let mut session = Session::open(config()).await.unwrap();
    let result = session
        .run_script(
            "SELECT RPAD(TO_CLOB('x'), 100001, 'x') AS payload FROM dual",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    let Value::Text(text) = &result.rows[0][0] else {
        panic!("文字列が必要")
    };
    assert_eq!(text, &"x".repeat(100_000));
    assert!(result.truncated);
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning.contains("セルの文字数上限")));
    assert!(safesql_core::comparison::compare(&result, &result, &[0]).is_err());
    assert!(session
        .run_script("SELECT 1 FROM dual", &[])
        .await
        .remove(0)
        .is_ok());
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn oracle_unicode_lobs_are_not_silently_corrupted() {
    let mut session = Session::open(config()).await.unwrap();
    let result = session.run_script(
        "SELECT 1 AS id, TO_CLOB(UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00')) || RPAD(TO_CLOB('x'), 49996, 'x') AS payload FROM dual UNION ALL SELECT 2, NULL FROM dual ORDER BY id", &[]
    ).await.remove(0).unwrap();
    let expected = format!("日本語😀{}", "x".repeat(49996));
    assert_eq!(result.rows.len(), 2);
    assert!(
        matches!(&result.rows[0][1], Value::Text(text) if text == &expected),
        "CLOB must preserve every character"
    );
    assert_eq!(result.rows[1][1], Value::Null);
    assert!(!result.truncated);
    let result = session.run_script("SELECT TO_NCLOB(UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00')) || RPAD(TO_NCLOB('x'), 49996, 'x') FROM dual", &[]).await.remove(0).unwrap();
    assert!(
        matches!(&result.rows[0][0], Value::Text(text) if text == &expected),
        "NCLOB must preserve every character"
    );
    assert!(!result.truncated);
    assert!(session
        .run_script("SELECT 1 FROM dual", &[])
        .await
        .remove(0)
        .is_ok());
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn oracle_unicode_lob_warning_blocks_comparison() {
    let mut session = Session::open(config()).await.unwrap();
    let result = session
        .run_script(
            "SELECT TO_CLOB(UNISTR('\\D83D\\DE00')) || RPAD(TO_CLOB('x'), 49996, 'x') FROM dual",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning == safesql_core::types::ORACLE_WORKER_TEXT_WARNING));
    assert!(safesql_core::comparison::compare(&result, &result, &[0]).is_err());
    assert!(session
        .run_script("SELECT 1 FROM dual", &[])
        .await
        .remove(0)
        .is_ok());
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn oracle_unicode_lob_nclob_remains_exact() {
    let mut session = Session::open(config()).await.unwrap();
    let result = session.run_script("SELECT TO_NCLOB(UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00')) || RPAD(TO_NCLOB('x'), 49996, 'x') FROM dual", &[]).await.remove(0).unwrap();
    let expected = format!("日本語😀{}", "x".repeat(49996));
    assert!(
        matches!(&result.rows[0][0], Value::Text(text) if text == &expected),
        "NCLOB must preserve every character"
    );
    assert!(!result.truncated);
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning == safesql_core::types::ORACLE_WORKER_TEXT_WARNING));
    assert!(session
        .run_script("SELECT 1 FROM dual", &[])
        .await
        .remove(0)
        .is_ok());
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn connects_executes_and_reconnects() {
    let mut session = Session::open(config()).await.unwrap();
    println!("Oracle ODBC connection opened");
    session.ping().await.expect("Oracle接続テスト失敗");
    let result = session
        .run_script("SELECT 42 AS answer FROM dual", &[])
        .await
        .remove(0)
        .unwrap();
    println!("Oracle SELECT completed");
    assert_eq!(result.rows.len(), 1);
    assert!(
        matches!(&result.rows[0][0], Value::Int(42) | Value::Float(42.0))
            || matches!(&result.rows[0][0], Value::Text(v) if v == "42")
    );
    drop(session);
    println!("Oracle first connection closed");
    let mut session = Session::open(config()).await.unwrap();
    println!("Oracle second connection opened");
    assert!(session
        .run_script("SELECT 1 FROM dual", &[])
        .await
        .remove(0)
        .is_ok());
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn structured_direct_connection_and_ping() {
    let mut config = config();
    config.odbc_conn_str = "Driver={Oracle in instantclient_23_26};DBQ={//127.0.0.1:11521/FREEPDB1};SAFESQL_MODE={oracle-direct};".into();
    let mut session = Session::open(config)
        .await
        .expect("直接指定のOracle接続失敗");
    session.ping().await.expect("Oracle接続テスト失敗");
    let result = session
        .run_script("SELECT 42 FROM dual", &[])
        .await
        .remove(0)
        .expect("SELECT失敗");
    assert!(
        matches!(&result.rows[0][0], Value::Int(42) | Value::Float(42.0))
            || matches!(&result.rows[0][0], Value::Text(v) if v == "42")
    );
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn structured_tns_connection_and_ping() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tnsnames.ora");
    std::fs::write(&path, "TEST=(DESCRIPTION=(ADDRESS=(PROTOCOL=TCP)(HOST=127.0.0.1)(PORT=11521))(CONNECT_DATA=(SERVICE_NAME=FREEPDB1)))").unwrap();
    let mut config = config();
    config.odbc_conn_str = format!("Driver={{Oracle in instantclient_23_26}};DBQ={{TEST}};SAFESQL_MODE={{oracle-tns}};SAFESQL_TNS_FILE={{{}}};", path.display());
    let mut session = Session::open(config).await.expect("tnsnames接続失敗");
    session.ping().await.expect("tnsnames接続テスト失敗");
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn bound_japanese_and_transaction_rollback() {
    use safesql_core::{Param, ParamType};
    let mut session = Session::open(config()).await.expect("専用Oracle接続失敗");
    session
        .run_script(
            "CREATE TABLE safesql_verify (id NUMBER(9) PRIMARY KEY, label VARCHAR2(100 CHAR))",
            &[],
        )
        .await
        .remove(0)
        .expect("テーブル作成失敗");
    session.begin().await.expect("トランザクション開始失敗");
    let params = [Param {
        name: "label".into(),
        ty: ParamType::Text,
        value: Some("日本語テスト".into()),
    }];
    session
        .run_script(
            "INSERT INTO safesql_verify (id,label) VALUES (1,:label)",
            &params,
        )
        .await
        .remove(0)
        .expect("バインドINSERT失敗");
    let result = session
        .run_script("SELECT label FROM safesql_verify WHERE id=1", &[])
        .await
        .remove(0)
        .expect("SELECT失敗");
    assert_eq!(result.rows[0][0], Value::Text("日本語テスト".into()));
    session.rollback().await.expect("ロールバック失敗");
    let result = session
        .run_script("SELECT label FROM safesql_verify WHERE id=1", &[])
        .await
        .remove(0)
        .expect("確認SELECT失敗");
    assert!(result.rows.is_empty());
    session
        .run_script("DROP TABLE safesql_verify PURGE", &[])
        .await
        .remove(0)
        .expect("テーブル削除失敗");
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn high_precision_numbers_and_null_are_preserved() {
    let mut session = Session::open(config()).await.expect("専用Oracle接続失敗");
    let result = session.run_script("SELECT CAST(9007199254740993 AS NUMBER(20,0)) AS big_n, CAST(1234567890123456789012345678.1234567891 AS NUMBER(38,10)) AS precise_n, CAST(NULL AS NUMBER(10)) AS missing_n FROM dual", &[]).await.remove(0).expect("高精度数値のSELECT失敗");
    assert_eq!(result.rows.len(), 1);
    assert!(
        matches!(&result.rows[0][0], Value::Int(9007199254740993))
            || matches!(&result.rows[0][0], Value::Text(v) if v == "9007199254740993")
    );
    assert!(
        matches!(&result.rows[0][1], Value::Text(v) if v == "1234567890123456789012345678.1234567891"),
        "unexpected precision result: {:?}",
        result.rows[0][1]
    );
    assert_eq!(result.rows[0][2], Value::Null);
    use calamine::{Data, Reader, Xlsx};
    let json = serde_json::to_string(&result).unwrap();
    let restored = serde_json::from_str(&json).unwrap();
    let bytes = safesql_core::excel::to_xlsx_bytes(&[("Oracle".into(), restored)]).unwrap();
    let mut workbook: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes)).unwrap();
    let range = workbook.worksheet_range("Oracle").unwrap();
    assert_eq!(
        range.get_value((1, 0)),
        Some(&Data::String("9007199254740993".into()))
    );
    assert_eq!(
        range.get_value((1, 1)),
        Some(&Data::String(
            "1234567890123456789012345678.1234567891".into()
        ))
    );
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn update_delete_commit_and_read_only() {
    let mut session = Session::open(config()).await.unwrap();
    session
        .run_script(
            "CREATE TABLE safesql_mutation (id NUMBER(9) PRIMARY KEY, label VARCHAR2(30))",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    session.begin().await.unwrap();
    for result in session.run_script("INSERT INTO safesql_mutation VALUES (1,'before'); UPDATE safesql_mutation SET label='after' WHERE id=1", &[]).await { result.unwrap(); }
    session.commit().await.unwrap();
    drop(session);
    let mut readonly = config();
    readonly.read_only = true;
    let mut session = Session::open(readonly).await.unwrap();
    let result = session
        .run_script("SELECT label FROM safesql_mutation WHERE id=1", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Text("after".into()));
    assert!(session
        .run_script("DELETE FROM safesql_mutation WHERE id=1", &[])
        .await
        .remove(0)
        .is_err());
    drop(session);
    let mut session = Session::open(config()).await.unwrap();
    session.begin().await.unwrap();
    session
        .run_script("DELETE FROM safesql_mutation WHERE id=1", &[])
        .await
        .remove(0)
        .unwrap();
    session.commit().await.unwrap();
    assert!(session
        .run_script("SELECT id FROM safesql_mutation", &[])
        .await
        .remove(0)
        .unwrap()
        .rows
        .is_empty());
    session
        .run_script("DROP TABLE safesql_mutation PURGE", &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn catalog_finds_objects_and_composite_primary_key() {
    let mut session = Session::open(config()).await.unwrap();
    for statement in ["CREATE TABLE safesql_catalog (a NUMBER(9), b NUMBER(9), CONSTRAINT safesql_pk PRIMARY KEY (b,a))", "CREATE INDEX safesql_idx ON safesql_catalog (a)", "CREATE VIEW safesql_view AS SELECT a,b FROM safesql_catalog"] {
        session.run_script(statement, &[]).await.remove(0).unwrap();
    }
    let root = vec!["db:oracle-test".into()];
    let folders = session.list_children(&root).await.expect("ルート取得失敗");
    assert!(folders.iter().any(|n| n.key == "folder:tables"));
    assert!(folders.iter().any(|n| n.key == "folder:views"));
    let tables = session
        .list_children(&[root[0].clone(), "folder:tables".into()])
        .await
        .expect("表取得失敗");
    assert!(
        tables
            .iter()
            .any(|n| n.label.eq_ignore_ascii_case("safesql_catalog")),
        "table not found"
    );
    let views = session
        .list_children(&[root[0].clone(), "folder:views".into()])
        .await
        .expect("ビュー取得失敗");
    assert!(
        views
            .iter()
            .any(|n| n.label.eq_ignore_ascii_case("safesql_view")),
        "view not found"
    );
    let cols = session
        .list_children(&[
            root[0].clone(),
            "folder:tables".into(),
            "table:SAFESQL_CATALOG".into(),
        ])
        .await
        .expect("列取得失敗");
    assert!(
        cols.iter()
            .any(|n| n.label == "B" && n.pk && n.pk_position == Some(1)),
        "first PK missing"
    );
    assert!(
        cols.iter()
            .any(|n| n.label == "A" && n.pk && n.pk_position == Some(2)),
        "second PK missing"
    );
    assert!(
        folders.iter().any(|n| n.key == "folder:indexes"),
        "index folder or explicit unavailable indicator missing"
    );
    let indexes = session
        .list_children(&[root[0].clone(), "folder:indexes".into()])
        .await
        .expect("インデックス取得失敗");
    assert!(indexes
        .iter()
        .any(|n| n.label == "SAFESQL_IDX" && n.sub.as_deref() == Some("SAFESQL_CATALOG")));
    session
        .run_script(
            "DROP VIEW safesql_view; DROP TABLE safesql_catalog PURGE",
            &[],
        )
        .await
        .into_iter()
        .for_each(|r| {
            r.unwrap();
        });
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn catalog_distinguishes_quoted_identifier_case() {
    let mut session = Session::open(config()).await.unwrap();
    session.run_script("CREATE TABLE \"SafeSqlCase\" (\"a\" NUMBER(9), \"A\" NUMBER(9), \"B\" NUMBER(9), CONSTRAINT \"PkCase\" PRIMARY KEY (\"B\", \"a\"))", &[]).await.remove(0).unwrap();
    let columns = session
        .list_children(&[
            "db:oracle-test".into(),
            "folder:tables".into(),
            "table:SafeSqlCase".into(),
        ])
        .await
        .expect("引用符付き列取得失敗");
    let small = columns
        .iter()
        .find(|n| n.label == "a")
        .expect("小文字列がありません");
    let capital = columns
        .iter()
        .find(|n| n.label == "A")
        .expect("大文字列がありません");
    let other = columns
        .iter()
        .find(|n| n.label == "B")
        .expect("複合主キー列がありません");
    assert!(small.pk && small.pk_position == Some(2));
    assert!(
        !capital.pk && capital.pk_position.is_none(),
        "大文字列は主キーではありません"
    );
    assert!(other.pk && other.pk_position == Some(1));
    session
        .run_script("DROP TABLE \"SafeSqlCase\" PURGE", &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn catalog_reports_owned_table_without_primary_key() {
    let mut session = Session::open(config()).await.unwrap();
    session
        .run_script("CREATE TABLE safesql_no_pk (id NUMBER)", &[])
        .await
        .remove(0)
        .unwrap();
    let columns = session
        .list_children(&[
            "db:oracle-test".into(),
            "folder:tables".into(),
            "table:SAFESQL_NO_PK".into(),
        ])
        .await
        .unwrap();
    let id = columns
        .iter()
        .find(|node| node.label == "ID")
        .expect("列がありません");
    assert!(!id.pk && id.pk_position.is_none());
    assert!(!id
        .comment
        .as_deref()
        .unwrap_or("")
        .contains("主キー情報は取得できません"));
    session
        .run_script("DROP TABLE safesql_no_pk PURGE", &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "2スキーマを持つ専用Oracle実DBが必要"]
async fn catalog_does_not_mix_same_named_tables_across_schemas() {
    assert_eq!(
        std::env::var("SAFESQL_TEST_ORACLE_TWO_SCHEMAS").as_deref(),
        Ok("1"),
        "2スキーマの準備が必要"
    );
    let mut session = Session::open(config()).await.unwrap();
    session
        .run_script(
            "CREATE TABLE safesql_shared (own_only NUMBER PRIMARY KEY)",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    let root = session.list_children(&["db:oracle-test".into()]).await;
    assert!(
        matches!(root, Err(error) if error.to_string().contains("スキーマ")),
        "同名表を一覧で黙って統合してはいけません"
    );
    let result = session
        .list_children(&[
            "db:oracle-test".into(),
            "folder:tables".into(),
            "table:SAFESQL_SHARED".into(),
        ])
        .await;
    match result {
        Ok(columns) => {
            assert!(columns.iter().any(|n| n.label == "OWN_ONLY" && n.pk));
            assert!(
                !columns.iter().any(|n| n.label == "FOREIGN_ONLY"),
                "別スキーマの列が混入しました"
            );
        }
        Err(error) => assert!(error.to_string().contains("スキーマ")),
    }
    match session.schema().await {
        Ok(schema) => {
            let own = schema
                .tables
                .iter()
                .find(|(name, _)| name == "SAFESQL_SHARED")
                .expect("補完対象がありません");
            assert!(own.1.iter().any(|column| column == "OWN_ONLY"));
            assert!(
                !own.1.iter().any(|column| column == "FOREIGN_ONLY"),
                "補完に別スキーマの列が混入しました"
            );
        }
        Err(error) => assert!(error.to_string().contains("スキーマ")),
    }
    session
        .run_script("DROP TABLE safesql_shared PURGE", &[])
        .await
        .remove(0)
        .unwrap();
}

#[tokio::test]
#[ignore = "専用Oracle実DBとOracle ODBCが必要"]
async fn connects_with_unbraced_test_credentials() {
    let mut config = config();
    let password = config.password.take().expect("一時認証情報が必要");
    config.user.clear();
    config
        .odbc_conn_str
        .push_str(&format!("UID=safesql_test;PWD={password};"));
    let mut session = Session::open(config).await.expect("専用Oracle接続失敗");
    let result = session
        .run_script("SELECT 42 FROM dual", &[])
        .await
        .remove(0)
        .expect("SELECT失敗");
    assert_eq!(result.rows.len(), 1);
    assert!(
        matches!(&result.rows[0][0], Value::Int(42) | Value::Float(42.0))
            || matches!(&result.rows[0][0], Value::Text(v) if v == "42")
    );
}
