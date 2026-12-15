#![cfg(feature = "mysql")]
//! MySQL/MariaDBの実DBテスト。専用のテストDBを指定して手動実行する。

use percent_encoding::percent_decode_str;
use veqsql_core::{drivers, BindValue, ConnConfig, DbKind, Value};
use url::Url;

#[path = "common/format_cases.rs"]
mod format_cases;

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBが必要"]
async fn formatted_queries_preserve_results() {
    let mut session = veqsql_core::Session::open(config(false)).await.unwrap();
    format_cases::verify(&mut session).await;
}

fn config(read_only: bool) -> ConnConfig {
    let raw = std::env::var("SAFESQL_TEST_MYSQL_URL").expect("テスト用の接続先を指定してください");
    let parsed = Url::parse(&raw).expect("テスト用接続先の形式が不正です");
    let decode = |s: &str| percent_decode_str(s).decode_utf8_lossy().into_owned();
    ConnConfig {
        id: "mysql-test".into(),
        name: "mysql-test".into(),
        kind: DbKind::Mysql,
        host: parsed.host_str().unwrap_or("localhost").into(),
        port: parsed.port(),
        database: decode(parsed.path().trim_start_matches('/')),
        user: decode(parsed.username()),
        odbc_conn_str: String::new(),
        read_only,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: Some(parsed.password().map(decode).unwrap_or_default()),
    }
}

#[tokio::test]
#[ignore = "専用MySQL/MariaDBテストDBが必要"]
async fn empty_select_keeps_column_names() {
    let mut driver = drivers::connect(&config(true)).await.unwrap();
    let sql = "SELECT 1 AS customer_id, 'Sample' AS name WHERE 1 = 0";
    let result = driver.execute(sql, &[], 10).await.unwrap();
    assert_eq!(result.columns, ["customer_id", "name"]);
    assert!(result.rows.is_empty());
    assert!(!result.truncated);

    let sql = "SELECT 1 AS customer_id, 'Sample' AS name WHERE 1 = ?";
    for value in [0, 1, 0] {
        let result = driver.execute(sql, &[BindValue::Int(value)], 10).await.unwrap();
        assert_eq!(result.columns, ["customer_id", "name"]);
        assert_eq!(result.rows.len(), value as usize);
    }
}

#[tokio::test]
#[ignore = "専用MySQL/MariaDBテストDBが必要"]
async fn comparison_with_select_preserves_transaction_and_refuses_updates() {
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;
    let mut session = veqsql_core::Session::open(config(false)).await.unwrap();
    for result in session.run_script("CREATE TEMPORARY TABLE safesql_cte (id integer PRIMARY KEY, n integer); INSERT INTO safesql_cte VALUES(1,10)", &[]).await { result.unwrap(); }
    let select = "WITH chosen AS (SELECT id,n FROM safesql_cte) SELECT id,n FROM chosen";
    session.begin().await.unwrap();
    let before = session.run_script(select, &[]).await.remove(0).unwrap();
    session
        .run_script("UPDATE safesql_cte SET n=n+1 WHERE id=1", &[])
        .await
        .remove(0)
        .unwrap();
    let checked = session.comparison_select(select).unwrap();
    let after = session.run_script(&checked, &[]).await.remove(0).unwrap();
    assert_eq!(before.rows[0][1], Value::Int(10));
    assert_eq!(after.rows[0][1], Value::Int(11));
    assert_eq!(
        veqsql_core::comparison::compare(&before, &after, &[0])
            .unwrap()
            .before[0]
            .changed,
        [false, true]
    );
    let pair = veqsql_core::excel::EvidencePair {
        title: "cte".into(),
        before,
        after,
        keys: vec![0],
    };
    let bytes = veqsql_core::excel::evidence_to_xlsx_bytes(&[pair], true).unwrap();
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    let sheet = book.worksheet_range("cte").unwrap();
    assert_eq!(sheet.get_value((2, 2)), Some(&Data::Float(10.0)));
    assert_eq!(sheet.get_value((3, 2)), Some(&Data::Float(11.0)));
    assert!(session
        .comparison_select("WITH c AS (SELECT id FROM safesql_cte) UPDATE safesql_cte SET n=n+1")
        .is_err());
    assert!(session
        .comparison_select(
            "WITH c AS (SELECT id FROM safesql_cte) SELECT id FROM c; UPDATE safesql_cte SET n=n+1"
        )
        .is_err());
    for sql in [
        "SELECT 1 /*! INTO OUTFILE 'safesql_forbidden' */",
        "SELECT 1 /*M! INTO OUTFILE 'safesql_forbidden' */",
        "WITH c AS (SELECT 1) SELECT * FROM c /*! INTO OUTFILE 'safesql_forbidden' */",
    ] {
        assert!(session.comparison_select(sql).is_err());
    }
    assert!(session
        .comparison_select("SELECT '/*! harmless */' /* ordinary comment */")
        .is_ok());
    let locking = "SELECT id FROM safesql_cte LOCK IN SHARE MODE";
    assert!(session.comparison_select(locking).is_err());
    assert!(session.run_script(locking, &[]).await.remove(0).is_ok());
    assert!(session
        .comparison_select("SELECT id FROM safesql_cte FOR SHARE")
        .is_err());
    session.rollback().await.unwrap();
    let result = session
        .run_script("SELECT n FROM safesql_cte", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(10));
}

#[tokio::test]
#[ignore = "専用MySQL/MariaDBテストDBが必要"]
async fn explain_select_returns_plan_and_rejects_unsafe_input() {
    let mut session = veqsql_core::Session::open(config(false)).await.unwrap();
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

#[tokio::test]
#[ignore = "専用MySQL/MariaDBテストDBが必要"]
async fn composite_primary_key_order_is_preserved() {
    let cfg = config(false);
    let mut driver = drivers::connect(&cfg).await.unwrap();
    let table = format!("safesql_pk_order_{}", std::process::id());
    driver
        .execute(
            &format!("CREATE TABLE `{table}` (a INT NOT NULL, b INT NOT NULL, PRIMARY KEY (b,a))"),
            &[],
            10,
        )
        .await
        .unwrap();
    let cols = driver
        .list_children(&[
            format!("db:{}", cfg.database),
            "folder:tables".into(),
            format!("table:{table}"),
        ])
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE `{table}`"), &[], 10)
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
#[ignore = "専用のMySQL/MariaDBテストDBとNode.jsが必要"]
async fn generated_ddl_quotes_special_column_and_primary_key() {
    let cfg = config(false);
    let mut driver = drivers::connect(&cfg).await.unwrap();
    let table = format!("safesql_generated_{}", std::process::id());
    let sentinel = format!("safesql_guard_{}", std::process::id());
    let column = format!("x`; DROP TABLE {sentinel};--");
    driver
        .execute(&format!("CREATE TABLE `{sentinel}` (id INT)"), &[], 10)
        .await
        .unwrap();
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/tests/ddl_emit.cjs");
    let output = std::process::Command::new("node")
        .arg(script)
        .args(["mysql", &cfg.database, "unused", &table, &column])
        .output()
        .unwrap();
    assert!(output.status.success(), "DDL生成に失敗しました");
    let ddl = String::from_utf8(output.stdout).unwrap();
    driver.execute(&ddl, &[], 10).await.unwrap();
    let cols = driver
        .list_children(&[
            format!("db:{}", cfg.database),
            "folder:tables".into(),
            format!("table:{table}"),
        ])
        .await
        .unwrap();
    let guard = driver
        .execute(&format!("SELECT COUNT(*) FROM `{sentinel}`"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE `{table}`"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE `{sentinel}`"), &[], 10)
        .await
        .unwrap();
    assert!(cols.iter().any(|item| item.label == column && item.pk));
    assert_eq!(guard.rows, vec![vec![Value::Int(0)]]);
}

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBが必要"]
async fn selected_query_with_hash_comment_does_not_run_update() {
    let mut session = veqsql_core::Session::open(config(false)).await.unwrap();
    session.run_script("CREATE TEMPORARY TABLE safesql_selected (n INT); INSERT INTO safesql_selected VALUES (42)", &[]).await.into_iter().for_each(|result| { result.unwrap(); });
    let result = session
        .run_script(
            "# :ignored; UPDATE safesql_selected SET n=99\nSELECT n FROM safesql_selected;",
            &[],
        )
        .await;
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].as_ref().unwrap().rows, vec![vec![Value::Int(42)]]);
    let after = session
        .run_script("SELECT n FROM safesql_selected", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(after.rows, vec![vec![Value::Int(42)]]);
}

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBが必要"]
async fn no_backslash_mode_does_not_execute_hidden_later_update() {
    let mut session = veqsql_core::Session::open(config(false)).await.unwrap();
    for item in session.run_script("CREATE TEMPORARY TABLE safesql_mode_probe (n INT, note VARCHAR(20)); INSERT INTO safesql_mode_probe VALUES (0, '')", &[]).await { item.unwrap(); }
    for mode in ["", "NO_BACKSLASH_ESCAPES"] {
        session
            .run_script(&format!("SET SESSION sql_mode='{mode}'"), &[])
            .await
            .remove(0)
            .unwrap();
        for sql in [
            r"UPDATE safesql_mode_probe SET note='abc\'; UPDATE safesql_mode_probe SET n=2;",
            "UPDATE safesql_mode_probe SET n=n--1; UPDATE safesql_mode_probe SET n=2;",
        ] {
            let rejected = session.run_script(sql, &[]).await;
            assert!(rejected[0].is_err(), "曖昧なSQLは実行前に拒否すること");
            let result = session
                .run_script("SELECT n FROM safesql_mode_probe", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(
                result.rows,
                vec![vec![Value::Int(0)]],
                "意図していない後続UPDATEは実行しないこと"
            );
        }
        session
            .run_script("UPDATE safesql_mode_probe SET note='it''s'", &[])
            .await
            .remove(0)
            .unwrap();
        let result = session
            .run_script("SELECT note FROM safesql_mode_probe", &[])
            .await
            .remove(0)
            .unwrap();
        assert_eq!(result.rows, vec![vec![Value::Text("it's".into())]]);
    }
}

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBが必要"]
async fn executable_comment_does_not_run_hidden_later_update() {
    let mut session = veqsql_core::Session::open(config(false)).await.unwrap();
    for item in session.run_script("CREATE TEMPORARY TABLE safesql_exec_comment (n INT); INSERT INTO safesql_exec_comment VALUES (0)", &[]).await { item.unwrap(); }
    for sql in [
        "UPDATE safesql_exec_comment SET n=1 /*!; UPDATE safesql_exec_comment SET n=2 */;",
        "UPDATE safesql_exec_comment SET n=1 /*M!; UPDATE safesql_exec_comment SET n=2 */;",
    ] {
        session
            .run_script("UPDATE safesql_exec_comment SET n=0", &[])
            .await
            .remove(0)
            .unwrap();
        let _ = session.run_script(sql, &[]).await;
        let result = session
            .run_script("SELECT n FROM safesql_exec_comment", &[])
            .await
            .remove(0)
            .unwrap();
        assert_ne!(
            result.rows,
            vec![vec![Value::Int(2)]],
            "コメント内の後続UPDATEは実行しないこと"
        );
    }
}

#[tokio::test]
#[ignore = "FILE権限と専用ファイル出力先があるMySQL/MariaDBテストDBが必要"]
async fn read_only_rejects_executable_comment_outfile() {
    let directory = tempfile::tempdir().unwrap();
    let control = directory.path().join("control.txt");
    let forbidden = directory.path().join("forbidden.txt");
    let path = |p: &std::path::Path| p.to_string_lossy().replace('\\', "/").replace('\'', "''");
    let mut writer = veqsql_core::Session::open(config(false)).await.unwrap();
    writer
        .run_script(&format!("SELECT 42 INTO OUTFILE '{}'", path(&control)), &[])
        .await
        .remove(0)
        .expect("対照のファイル出力が可能であること");
    assert!(control.exists());
    let mut readonly = veqsql_core::Session::open(config(true)).await.unwrap();
    let result = readonly
        .run_script(
            &format!("SELECT 42 /*! INTO OUTFILE '{}' */", path(&forbidden)),
            &[],
        )
        .await
        .remove(0);
    assert!(
        result.is_err(),
        "読み取り専用ではファイル出力を拒否すること"
    );
    assert!(!forbidden.exists(), "読み取り専用でファイルを作らないこと");
    let direct_file = directory.path().join("direct.txt");
    let mut direct = drivers::connect(&config(true)).await.unwrap();
    let direct_result = direct
        .execute(
            &format!("SELECT 42 /*M! INTO OUTFILE '{}' */", path(&direct_file)),
            &[],
            10,
        )
        .await;
    assert!(
        direct_result.is_err(),
        "ドライバー直接呼び出しでも拒否すること"
    );
    assert!(!direct_file.exists());
    let safe = direct
        .execute("SELECT '/*! literal */' /* regular comment */", &[], 10)
        .await
        .unwrap();
    assert_eq!(safe.rows[0][0], Value::Text("/*! literal */".into()));
}

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBとテーブル作成権限が必要"]
async fn deadlock_rollback_updates_transaction_state() {
    let mut first = veqsql_core::Session::open(config(false)).await.unwrap();
    let mut second = veqsql_core::Session::open(config(false)).await.unwrap();
    let table = format!("safesql_deadlock_{}", std::process::id());
    first.run_script(&format!("CREATE TABLE `{table}` (id INT PRIMARY KEY, value INT) ENGINE=InnoDB; INSERT INTO `{table}` VALUES (1,0),(2,0)"), &[]).await.into_iter().for_each(|result| { result.unwrap(); });
    first
        .run_script(
            "SET SESSION innodb_lock_wait_timeout=5; START TRANSACTION",
            &[],
        )
        .await
        .into_iter()
        .for_each(|result| {
            result.unwrap();
        });
    second
        .run_script(
            "SET SESSION innodb_lock_wait_timeout=5; START TRANSACTION",
            &[],
        )
        .await
        .into_iter()
        .for_each(|result| {
            result.unwrap();
        });
    first
        .run_script(&format!("UPDATE `{table}` SET value=1 WHERE id=1"), &[])
        .await
        .remove(0)
        .unwrap();
    second
        .run_script(&format!("UPDATE `{table}` SET value=1 WHERE id=2"), &[])
        .await
        .remove(0)
        .unwrap();
    let first_sql = format!("UPDATE `{table}` SET value=2 WHERE id=2");
    let second_sql = format!("UPDATE `{table}` SET value=2 WHERE id=1");
    let (first_result, second_result) = tokio::join!(
        first.run_script(&first_sql, &[]),
        second.run_script(&second_sql, &[])
    );
    let first_failed = first_result[0].is_err();
    let second_failed = second_result[0].is_err();
    let first_active = first.in_transaction();
    let second_active = second.in_transaction();
    drop(first);
    drop(second);
    let mut cleanup = veqsql_core::Session::open(config(false)).await.unwrap();
    cleanup
        .run_script(&format!("DROP TABLE `{table}`"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_ne!(
        first_failed, second_failed,
        "片方のみデッドロックで失敗すること"
    );
    assert_eq!(
        first_active, !first_failed,
        "自動ロールバックされた側はTx終了"
    );
    assert_eq!(
        second_active, !second_failed,
        "自動ロールバックされた側はTx終了"
    );
}

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBとテーブル作成権限が必要"]
async fn manual_transaction_state_tracks_server_and_implicit_commit() {
    let mut session = veqsql_core::Session::open(config(false)).await.unwrap();
    let table = format!("safesql_state_{}", std::process::id());
    session
        .run_script(
            &format!("CREATE TABLE `{table}` (id INT PRIMARY KEY) ENGINE=InnoDB"),
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    session
        .run_script(
            &format!("START TRANSACTION; INSERT INTO `{table}` VALUES (1); SAVEPOINT s"),
            &[],
        )
        .await
        .into_iter()
        .for_each(|result| {
            result.unwrap();
        });
    assert!(session.in_transaction());
    assert!(session
        .run_script(&format!("INSERT INTO `{table}` VALUES (1)"), &[])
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
    session.run_script("COMMIT", &[]).await.remove(0).unwrap();
    assert!(!session.in_transaction());
    session
        .run_script("START TRANSACTION", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(session.in_transaction());
    session
        .run_script(&format!("ALTER TABLE `{table}` ADD COLUMN extra INT"), &[])
        .await
        .remove(0)
        .unwrap();
    assert!(!session.in_transaction());
    session
        .run_script("START TRANSACTION", &[])
        .await
        .remove(0)
        .unwrap();
    session
        .run_script(&format!("INSERT INTO `{table}` (id) VALUES (2)"), &[])
        .await
        .remove(0)
        .unwrap();
    session.max_rows = 1;
    let limited = session
        .run_script("SELECT 1 UNION ALL SELECT 2", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(limited.truncated);
    assert!(session.in_transaction());
    assert!(session.transaction_state_uncertain());
    session.run_script("ROLLBACK", &[]).await.remove(0).unwrap();
    assert!(!session.in_transaction());
    assert!(!session.transaction_state_uncertain());
    let result = session
        .run_script(&format!("SELECT COUNT(*) FROM `{table}`"), &[])
        .await
        .remove(0)
        .unwrap();
    session
        .run_script(&format!("DROP TABLE `{table}`"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(1));
}

#[tokio::test]
#[ignore = "専用のMariaDBテストDBが必要"]
async fn mariadb_manual_transactions_and_implicit_commit_are_synchronized() {
    let mut session = veqsql_core::Session::open(config(false)).await.unwrap();
    let version = session
        .run_script("SELECT VERSION()", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(
        matches!(&version.rows[0][0], Value::Text(v) if v.to_ascii_lowercase().contains("mariadb"))
    );
    let table = format!("safesql_tx_sync_{}", std::process::id());
    session
        .run_script("START TRANSACTION", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(session.in_transaction());
    session.run_script("ROLLBACK", &[]).await.remove(0).unwrap();
    assert!(!session.in_transaction());
    session.begin().await.unwrap();
    assert!(session.in_transaction());
    let created = session
        .run_script(&format!("CREATE TABLE `{table}` (id INT)"), &[])
        .await
        .remove(0);
    let after_ddl = session.in_transaction();
    if created.is_ok() {
        session
            .run_script(&format!("DROP TABLE `{table}`"), &[])
            .await
            .remove(0)
            .unwrap();
    }
    created.unwrap();
    assert!(!after_ddl, "DDL後の暗黙コミットを検出する");
    session
        .run_script("START TRANSACTION", &[])
        .await
        .remove(0)
        .unwrap();
    session.run_script("COMMIT", &[]).await.remove(0).unwrap();
    assert!(!session.in_transaction());
}

#[tokio::test]
#[ignore = "パスワードなしユーザーを用意した専用MySQL/MariaDBテストDBが必要"]
async fn empty_password_authentication() {
    let user = std::env::var("SAFESQL_TEST_MYSQL_EMPTY_USER")
        .expect("パスワードなしのテストユーザーを指定してください");
    let mut cfg = config(false);
    cfg.user = user;
    for password in [None, Some(String::new())] {
        cfg.password = password;
        let mut driver = drivers::connect(&cfg).await.unwrap();
        assert_eq!(
            driver.execute("SELECT 1", &[], 10).await.unwrap().rows[0][0],
            Value::Int(1)
        );
    }
}

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBが必要"]
async fn values_transactions_and_schema() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    driver.ping().await.unwrap();
    let result = driver
        .execute(
            "SELECT ? AS greeting, CAST(18446744073709551615 AS UNSIGNED) AS big",
            &[BindValue::Text("日本語😀".into())],
            10,
        )
        .await
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Text("日本語😀".into()));
    assert_eq!(
        result.rows[0][1],
        Value::Text("18446744073709551615".into())
    );
    // NO_ZERO_DATE が有効なMySQLではCAST自体がNULLになるため、
    // ゼロ日時を返す互換モードで、NULLとの区別を検証する。
    driver
        .execute("SET SESSION sql_mode = ''", &[], 10)
        .await
        .unwrap();
    let zero = driver
        .execute(
            "SELECT CAST('0000-00-00 00:00:00' AS DATETIME), ?",
            &[BindValue::Int(1)],
            10,
        )
        .await
        .unwrap();
    assert_eq!(zero.rows[0][0], Value::Text("0000-00-00 00:00:00".into()));
    let null = driver
        .execute("SELECT CAST(NULL AS DATETIME), ?", &[BindValue::Int(1)], 10)
        .await
        .unwrap();
    assert_eq!(null.rows[0][0], Value::Null);
    driver.begin().await.unwrap();
    driver.rollback().await.unwrap();
    assert!(!driver.list_children(&[]).await.unwrap().is_empty());
    driver.schema().await.unwrap();
}

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBが必要"]
async fn text_and_prepared_results_preserve_types() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    driver
        .execute("SET SESSION sql_mode = ''", &[], 10)
        .await
        .unwrap();
    let sql = "SELECT CAST('2024-02-29' AS DATE), CAST('2024-02-29 12:34:56.123456' AS DATETIME(6)), CAST('12345678901234567890.1234' AS DECIMAL(30,4)), CAST(X'000102' AS BINARY(3)), CAST('-12:34:56' AS TIME), CAST('0000-00-00' AS DATE), CAST(NULL AS DATETIME)";
    let plain = driver.execute(sql, &[], 10).await.unwrap();
    let prepared = driver
        .execute(&format!("{sql}, ?"), &[BindValue::Int(1)], 10)
        .await
        .unwrap();
    let expected = vec![
        Value::Text("2024-02-29".into()),
        Value::Text("2024-02-29 12:34:56.123456".into()),
        Value::Text("12345678901234567890.1234".into()),
        Value::Bytes(3),
        Value::Text("-12:34:56".into()),
        Value::Text("0000-00-00".into()),
        Value::Null,
    ];
    assert_eq!(plain.rows[0], expected);
    assert_eq!(&prepared.rows[0][..expected.len()], expected);
    let date = chrono::NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
    let datetime = date.and_hms_micro_opt(12, 34, 56, 123456).unwrap();
    let bound = driver
        .execute(
            "SELECT ? AS d, ? AS dt",
            &[BindValue::Date(date), BindValue::Datetime(datetime)],
            10,
        )
        .await
        .unwrap();
    assert_eq!(bound.rows[0], expected[..2]);
}

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBが必要"]
async fn row_limit_keeps_connection_usable() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    let sql =
        "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<100) SELECT x FROM n";
    let result = driver.execute(sql, &[], 7).await.unwrap();
    assert_eq!(result.rows.len(), 7);
    assert!(result.truncated);
    let following = driver.execute("SELECT 42", &[], 1).await.unwrap();
    assert_eq!(following.rows[0][0], Value::Int(42));
    let prepared = driver
        .execute(&format!("{sql} WHERE x > ?"), &[BindValue::Int(0)], 7)
        .await
        .unwrap();
    assert_eq!(prepared.rows.len(), 7);
    assert!(prepared.truncated);
    let following = driver.execute("SELECT 43", &[], 1).await.unwrap();
    assert_eq!(following.rows[0][0], Value::Int(43));
}

#[tokio::test]
#[ignore = "専用MySQL/MariaDBテストDBと大量結果のメモリが必要"]
async fn large_result_limit_preserves_warning_and_recovers_after_rollback() {
    use veqsql_core::{Param, ParamType, Session};
    let mut session = Session::open(config(false)).await.unwrap();
    let sql = "WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<512) SELECT REPEAT('x',90000) FROM seq";
    let bound_sql = "WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<512) SELECT REPEAT(:text,90000) FROM seq";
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
#[ignore = "専用のMySQL/MariaDBテストDBとテーブル作成権限が必要"]
async fn transactions_commit_and_rollback_changes() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    let name = format!("safesql_tx_{}", std::process::id());
    driver
        .execute(
            &format!("CREATE TABLE `{name}` (id INT PRIMARY KEY) ENGINE=InnoDB"),
            &[],
            10,
        )
        .await
        .unwrap();
    driver.begin().await.unwrap();
    driver
        .execute(&format!("INSERT INTO `{name}` VALUES (1)"), &[], 10)
        .await
        .unwrap();
    driver.rollback().await.unwrap();
    let after_rollback = driver
        .execute(&format!("SELECT COUNT(*) FROM `{name}`"), &[], 10)
        .await
        .unwrap();
    driver.begin().await.unwrap();
    driver
        .execute(&format!("INSERT INTO `{name}` VALUES (2)"), &[], 10)
        .await
        .unwrap();
    driver.commit().await.unwrap();
    let after_commit = driver
        .execute(&format!("SELECT id FROM `{name}`"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE `{name}`"), &[], 10)
        .await
        .unwrap();
    assert_eq!(after_rollback.rows[0][0], Value::Int(0));
    assert_eq!(after_commit.rows[0][0], Value::Int(2));
}

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBとテーブル作成権限が必要"]
async fn database_read_only_rejects_direct_delete() {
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
            &format!("CREATE TABLE `{name}` (id INT PRIMARY KEY)"),
            &[],
            10,
        )
        .await
        .unwrap();
    writer
        .execute(&format!("INSERT INTO `{name}` VALUES (1)"), &[], 10)
        .await
        .unwrap();
    let db = config(false).database;
    let folders = writer.list_children(&[format!("db:{db}")]).await.unwrap();
    let tables = writer
        .list_children(&[format!("db:{db}"), "folder:tables".into()])
        .await
        .unwrap();
    let cols = writer
        .list_children(&[
            format!("db:{db}"),
            "folder:tables".into(),
            format!("table:{name}"),
        ])
        .await
        .unwrap();
    let mut reader = drivers::connect(&config(true)).await.unwrap();
    let delete = reader
        .execute(&format!("DELETE FROM `{name}`"), &[], 10)
        .await;
    let remaining = writer
        .execute(&format!("SELECT COUNT(*) FROM `{name}`"), &[], 10)
        .await;
    writer
        .execute(&format!("DROP TABLE `{name}`"), &[], 10)
        .await
        .unwrap();
    assert!(delete.is_err());
    assert_eq!(remaining.unwrap().rows[0][0], Value::Int(1));
    assert!(folders.iter().any(|node| node.key == "folder:tables"));
    assert!(tables.iter().any(|node| node.label == name));
    assert!(cols.iter().any(|node| node.label == "id" && node.pk));
}

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBとビュー作成権限が必要"]
async fn tree_reports_comments_and_views() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    let name = format!("safesql_顧客_{}", std::process::id());
    let view = format!("{name}_view");
    driver.execute(&format!("CREATE TABLE `{name}` (id INT PRIMARY KEY COMMENT '識別子', `名称` VARCHAR(64) COMMENT '表示名') COMMENT='顧客テーブル'"), &[], 10).await.unwrap();
    driver
        .execute(
            &format!("CREATE VIEW `{view}` AS SELECT id, `名称` FROM `{name}`"),
            &[],
            10,
        )
        .await
        .unwrap();
    let db = config(false).database;
    let tables = driver
        .list_children(&[format!("db:{db}"), "folder:tables".into()])
        .await
        .unwrap();
    let views = driver
        .list_children(&[format!("db:{db}"), "folder:views".into()])
        .await
        .unwrap();
    let cols = driver
        .list_children(&[
            format!("db:{db}"),
            "folder:tables".into(),
            format!("table:{name}"),
        ])
        .await
        .unwrap();
    let view_cols = driver
        .list_children(&[
            format!("db:{db}"),
            "folder:views".into(),
            format!("view:{view}"),
        ])
        .await
        .unwrap();
    let schema = driver.schema().await.unwrap();
    driver
        .execute(&format!("DROP VIEW `{view}`"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE `{name}`"), &[], 10)
        .await
        .unwrap();
    assert!(tables
        .iter()
        .any(|n| n.label == name && n.sub.as_deref() == Some("顧客テーブル")));
    assert!(views.iter().any(|n| n.label == view && n.expandable));
    assert!(cols.iter().any(|n| n.label == "id"
        && n.pk
        && n.comment.as_deref().is_some_and(|c| c.contains("識別子"))));
    assert!(cols
        .iter()
        .any(|n| n.label == "名称" && n.comment.as_deref().is_some_and(|c| c.contains("表示名"))));
    assert!(view_cols.iter().any(|n| n.label == "名称"));
    assert!(schema
        .tables
        .iter()
        .any(|(table, columns)| table == &name && columns.iter().any(|column| column == "名称")));
    assert!(schema
        .tables
        .iter()
        .any(|(table, columns)| table == &view && columns.iter().any(|column| column == "名称")));
}

async fn verify_isolated_review_server(session: &mut veqsql_core::Session, port: u16) {
    let expected = match port {
        25494 => "c:/veqsql-safety-mysql-20261130/data",
        25495 => "c:/veqsql-safety-mariadb-20261130/data",
        _ => panic!("unexpected test port"),
    };
    let result = session.run_script("SELECT @@datadir", &[]).await;
    let Some(Value::Text(directory)) = result[0].as_ref().unwrap().rows.first().and_then(|row| row.first()) else { panic!("cannot verify dedicated test server") };
    let directory = directory.replace('\\', "/").trim_end_matches('/').to_ascii_lowercase();
    // The local Windows lab is an exact, checkout-relative disposable directory.
    // Keep the original fixed-path allowlist; never accept arbitrary environment paths.
    let relative = match port {
        25494 => "../test-results/windows/20261203-local/mysql-portable/data",
        25495 => "../test-results/windows/20261203-local/mariadb-portable/data",
        _ => unreachable!(),
    };
    let normalize = |path: std::path::PathBuf| path.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/").trim_end_matches('/').to_ascii_lowercase();
    let workspace_lab = std::fs::canonicalize(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)).ok().map(normalize);
    let server_lab = std::fs::canonicalize(&directory).ok().map(normalize);
    assert!(directory == expected || (workspace_lab.is_some() && workspace_lab == server_lab), "refusing to modify a non-test database");
}

// The partial-revoke integration tests change a server-wide setting. Serialize
// them across test processes and restore the value observed under the lock.
async fn enable_partial_revoke_fixture(session: &mut veqsql_core::Session) -> bool {
    let lock = session.run_script("SELECT GET_LOCK('veqsql_partial_revoke_tests', 30)", &[]).await;
    assert!(matches!(lock[0].as_ref().unwrap().rows[0][0], Value::Int(1)), "could not acquire isolated fixture lock");
    let state = session.run_script("SELECT CAST(@@GLOBAL.partial_revokes AS CHAR)", &[]).await;
    let previous = match &state[0].as_ref().unwrap().rows[0][0] {
        Value::Text(value) if value == "1" => true,
        Value::Text(value) if value == "0" => false,
        other => panic!("unexpected partial_revokes value: {other:?}"),
    };
    assert!(session.run_script("SET GLOBAL partial_revokes = ON", &[]).await[0].is_ok());
    previous
}

async fn restore_partial_revoke_fixture(session: &mut veqsql_core::Session, previous: bool) {
    let sql = if previous { "SET GLOBAL partial_revokes = ON" } else { "SET GLOBAL partial_revokes = OFF" };
    assert!(session.run_script(sql, &[]).await[0].is_ok(), "could not restore isolated server setting");
    let unlock = session.run_script("SELECT RELEASE_LOCK('veqsql_partial_revoke_tests')", &[]).await;
    assert!(matches!(unlock[0].as_ref().unwrap().rows[0][0], Value::Int(1)), "could not release isolated fixture lock");
}

#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_duplicate_insert_requires_approval_and_rolls_back() {
    use veqsql_core::{Error, Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!(cfg.host, "127.0.0.1");
    assert!(matches!(cfg.port, Some(25494 | 25495)));
    assert_eq!(cfg.user, "root");
    assert_eq!(cfg.database, "veqsql_safety_test");
    let name = format!("vqs_review_probe_{}", std::process::id());
    let mut session = Session::open(cfg.clone()).await.unwrap();
    let mut observer = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut session, cfg.port.unwrap()).await;
    for result in session.run_script(&format!("CREATE TABLE {name} (id integer PRIMARY KEY, value varchar(40)) ENGINE=InnoDB; INSERT INTO {name} VALUES (1, 'original')"), &[]).await { result.unwrap(); }
    let update = format!("INSERT INTO {name} VALUES (1, 'modified') ON DUPLICATE KEY UPDATE value=VALUES(value)");
    let replace = format!("REPLACE INTO {name} VALUES (1, 'replacement')");
    for sql in [&update, &replace] {
        let mut count = 0;
        let mut reject = |preview: Preview| {
            assert!(preview.unverified); count += 1;
            Box::pin(std::future::ready(false)) as Pin<Box<dyn Future<Output = bool> + Send>>
        };
        let outcome = session.run_script_with_write_review(sql, &[], None, &mut reject).await;
        assert!(matches!(outcome[0], Err(Error::Cancelled)), "denial must prevent {sql}");
        assert_eq!(count, 1);
        let mut approve = |preview: Preview| {
            assert!(preview.unverified);
            Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>
        };
        let outcome = session.run_script_with_write_review(sql, &[], None, &mut approve).await;
        assert!(outcome[0].is_ok(), "approved statement failed: {:?}", outcome[0].as_ref().err());
        assert!(session.in_transaction());
        let query = format!("SELECT value FROM {name} WHERE id=1");
        let before = observer.run_script(&query, &[]).await;
        assert_eq!(before[0].as_ref().unwrap().rows, vec![vec![Value::Text("original".into())]]);
        session.rollback().await.unwrap();
        let after = observer.run_script(&query, &[]).await;
        assert_eq!(after[0].as_ref().unwrap().rows, vec![vec![Value::Text("original".into())]]);
    }
    assert!(session.run_script(&format!("DROP TABLE {name}"), &[]).await[0].is_ok());
}

#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_nontransactional_conflict_update_is_rejected() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert!(matches!(cfg.port, Some(25494 | 25495)));
    let name = format!("vqs_myisam_probe_{}", std::process::id());
    let mut session = Session::open(cfg.clone()).await.unwrap();
    let mut observer = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut session, cfg.port.unwrap()).await;
    for result in session.run_script(&format!("CREATE TABLE {name} (id integer PRIMARY KEY, value varchar(40)) ENGINE=MyISAM; INSERT INTO {name} VALUES (1, 'original')"), &[]).await { result.unwrap(); }
    let mut approve = |preview: Preview| {
        assert!(preview.unverified);
        Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>
    };
    let result = session.run_script_with_write_review(&format!("INSERT INTO {name} VALUES (1, 'modified') ON DUPLICATE KEY UPDATE value=VALUES(value)"), &[], None, &mut approve).await;
    assert!(result[0].is_err(), "nontransactional table must not be modified");
    assert!(result[0].as_ref().unwrap_err().to_string().contains("InnoDB"));
    assert!(!result[0].as_ref().unwrap_err().to_string().contains("???"));
    assert!(!session.in_transaction());
    let result = observer.run_script(&format!("SELECT value FROM {name} WHERE id=1"), &[]).await;
    assert_eq!(result[0].as_ref().unwrap().rows, vec![vec![Value::Text("original".into())]], "MyISAM row must remain unchanged");
    assert!(session.run_script(&format!("DROP TABLE {name}"), &[]).await[0].is_ok());
}

#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_unverified_insert_holds_metadata_lock_until_rollback() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert!(matches!(cfg.port, Some(25494 | 25495)));
    let name = format!("vqs_lock_probe_{}", std::process::id());
    let mut session = Session::open(cfg.clone()).await.unwrap();
    let mut observer = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut session, cfg.port.unwrap()).await;
    for result in session.run_script(&format!("CREATE TABLE {name} (id integer PRIMARY KEY, value varchar(40)) ENGINE=InnoDB; INSERT INTO {name} VALUES (1, 'original')"), &[]).await { result.unwrap(); }
    assert!(observer.run_script("SET SESSION lock_wait_timeout=1", &[]).await[0].is_ok());
    let mut approve = |preview: Preview| { assert!(preview.unverified); Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>> };
    let sql = format!("INSERT INTO {name} VALUES (1, 'modified') ON DUPLICATE KEY UPDATE value=VALUES(value)");
    assert!(session.run_script_with_write_review(&sql, &[], None, &mut approve).await[0].is_ok());
    let ddl = format!("ALTER TABLE {name} ENGINE=MyISAM");
    let attempted = observer.run_script(&ddl, &[]).await;
    assert!(attempted[0].is_err(), "another connection changed the engine during a pending reviewed write");
    session.rollback().await.unwrap();
    assert!(observer.run_script(&ddl, &[]).await[0].is_ok(), "the metadata lock remained after rollback");
    assert!(observer.run_script(&format!("DROP TABLE {name}"), &[]).await[0].is_ok());
}

#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_reviewed_update_must_not_leave_nontransactional_trigger_effect() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert!(matches!(cfg.port, Some(25494 | 25495)));
    let mut session = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut session, cfg.port.unwrap()).await;
    let mut observer = Session::open(cfg).await.unwrap();
    let table = format!("vqs_trigger_target_{}", std::process::id());
    let audit = format!("vqs_trigger_audit_{}", std::process::id());
    let trigger = format!("vqs_trigger_probe_{}", std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"), format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"), format!("INSERT INTO {table} VALUES(1,1)"), format!("CREATE TRIGGER {trigger} AFTER UPDATE ON {table} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)")] {
        assert!(session.run_script(&sql, &[]).await[0].is_ok(), "fixture failed");
    }
    let mut review = |_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>;
    let outcome = session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"), &[], None, &mut review).await;
    if session.in_transaction() { session.rollback().await.unwrap(); }
    let observed = observer.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    let count = observed[0].as_ref().unwrap().rows[0][0].clone();
    for sql in [format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {table}"),format!("DROP TABLE {audit}")] { assert!(session.run_script(&sql, &[]).await[0].is_ok()); }
    assert!(matches!(count, Value::Int(0)), "nontransactional trigger effect persisted: {count:?}");
    assert!(outcome[0].is_err(), "unsafe trigger update must be stopped before execution");
}

#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_review_refuses_update_without_trigger_visibility() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert!(matches!(cfg.port, Some(25494 | 25495)));
    let mut admin = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin, cfg.port.unwrap()).await;
    let table = format!("vqs_priv_target_{}", std::process::id());
    let audit = format!("vqs_priv_audit_{}", std::process::id());
    let trigger = format!("vqs_priv_trigger_{}", std::process::id());
    let user = format!("vqs_priv_{}", std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE TRIGGER {trigger} AFTER UPDATE ON {table} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)"),format!("CREATE USER '{user}'@'localhost'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "fixture failed: {sql}"); }
    let mut restricted = cfg.clone(); restricted.user = user.clone();
    let mut session = Session::open(restricted).await.unwrap();
    let mut review = |_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>;
    let outcome = session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"), &[], None, &mut review).await;
    if session.in_transaction() { session.rollback().await.unwrap(); }
    let audit_result = admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    let count = audit_result[0].as_ref().unwrap().rows[0][0].clone();
    drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {table}"),format!("DROP TABLE {audit}")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "cleanup failed"); }
    assert!(matches!(count, Value::Int(0)), "hidden trigger effect persisted: {count:?}");
    assert!(outcome[0].is_err(), "missing trigger visibility must fail closed");
}

#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_partial_revoke_of_global_trigger_prevents_hidden_trigger_effect() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert_eq!(cfg.port, Some(25494));
    let mut admin = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin, cfg.port.unwrap()).await;
    let previous_partial_revokes = enable_partial_revoke_fixture(&mut admin).await;
    let table = format!("vqs_revoke_target_{}", std::process::id());
    let audit = format!("vqs_revoke_audit_{}", std::process::id());
    let trigger = format!("vqs_revoke_trigger_{}", std::process::id());
    let user = format!("vqs_revoke_{}", std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE TRIGGER {trigger} AFTER UPDATE ON {table} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)"),format!("CREATE USER '{user}'@'localhost'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON *.* TO '{user}'@'localhost'"),format!("REVOKE TRIGGER ON veqsql_safety_test.* FROM '{user}'@'localhost'")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "fixture failed: {sql}"); }
    let mut restricted = cfg.clone(); restricted.user = user.clone();
    let mut session = Session::open(restricted).await.unwrap();
    let mut review = |_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>;
    let outcome = session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"), &[], None, &mut review).await;
    if session.in_transaction() { session.rollback().await.unwrap(); }
    let audit_result = admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    let count = audit_result[0].as_ref().unwrap().rows[0][0].clone();
    drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {table}"),format!("DROP TABLE {audit}")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "cleanup failed"); }
    restore_partial_revoke_fixture(&mut admin, previous_partial_revokes).await;
    assert!(matches!(count, Value::Int(0)), "hidden trigger effect persisted: {count:?}");
    assert!(outcome[0].is_err(), "missing trigger visibility must fail closed");
}

#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_partial_revoke_rejection_preserves_prior_transaction() {
    use veqsql_core::{write_review::Preview, Session};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, cfg.port, &*cfg.database), ("127.0.0.1", Some(25494), "veqsql_safety_test"));
    let mut admin = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin, cfg.port.unwrap()).await;
    let previous = enable_partial_revoke_fixture(&mut admin).await;
    let id = std::process::id();
    let target = format!("vqs_rprior_target_{id}");
    let pending = format!("vqs_rprior_pending_{id}");
    let audit = format!("vqs_rprior_audit_{id}");
    let trigger = format!("vqs_rprior_trigger_{id}");
    let user = format!("vqs_rprior_{id}");
    for sql in [format!("CREATE TABLE {target}(id INT PRIMARY KEY,n INT) ENGINE=InnoDB"), format!("CREATE TABLE {pending}(id INT PRIMARY KEY) ENGINE=InnoDB"), format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"), format!("INSERT INTO {target} VALUES(1,1)"), format!("CREATE TRIGGER {trigger} AFTER UPDATE ON {target} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)"), format!("CREATE USER '{user}'@'localhost'"), format!("GRANT SELECT,UPDATE ON veqsql_safety_test.{target} TO '{user}'@'localhost'"), format!("GRANT SELECT,INSERT ON veqsql_safety_test.{pending} TO '{user}'@'localhost'"), format!("GRANT TRIGGER ON *.* TO '{user}'@'localhost'"), format!("REVOKE TRIGGER ON veqsql_safety_test.* FROM '{user}'@'localhost'")] {
        assert!(admin.run_script(&sql, &[]).await[0].is_ok(), "fixture failed: {sql}");
    }
    let mut restricted = cfg.clone(); restricted.user = user.clone();
    let mut session = Session::open(restricted).await.unwrap();
    session.begin().await.unwrap();
    assert!(session.run_script(&format!("INSERT INTO {pending} VALUES(10)"), &[]).await[0].is_ok());
    let mut review = |_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome = session.run_script_with_write_review(&format!("UPDATE {target} SET n=2 WHERE id=1"), &[], None, &mut review).await;
    let still_in_tx = session.in_transaction() && !session.transaction_state_uncertain();
    let own = session.run_script(&format!("SELECT COUNT(*) FROM {pending}"), &[]).await;
    let outside = admin.run_script(&format!("SELECT COUNT(*) FROM {pending}"), &[]).await;
    let own_count = own[0].as_ref().unwrap().rows[0][0].clone();
    let outside_count = outside[0].as_ref().unwrap().rows[0][0].clone();
    session.rollback().await.unwrap(); drop(session);
    let after = admin.run_script(&format!("SELECT COUNT(*) FROM {pending}"), &[]).await;
    let after_count = after[0].as_ref().unwrap().rows[0][0].clone();
    let audit_rows = admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    let audit_count = audit_rows[0].as_ref().unwrap().rows[0][0].clone();
    for sql in [format!("DROP USER '{user}'@'localhost'"), format!("DROP TRIGGER {trigger}"), format!("DROP TABLE {target}"), format!("DROP TABLE {pending}"), format!("DROP TABLE {audit}")] {
        assert!(admin.run_script(&sql, &[]).await[0].is_ok(), "cleanup failed: {sql}");
    }
    restore_partial_revoke_fixture(&mut admin, previous).await;
    assert!(outcome[0].is_err(), "restricted update must be rejected");
    assert!(still_in_tx, "prior transaction must remain active and known");
    assert!(matches!(own_count, Value::Int(1)) && matches!(outside_count, Value::Int(0)) && matches!(after_count, Value::Int(0)) && matches!(audit_count, Value::Int(0)), "pending or audit data changed unexpectedly");
}


#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_partial_revoke_prevents_hidden_insert_trigger_effect() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert_eq!(cfg.port, Some(25494));
    let mut admin = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin, cfg.port.unwrap()).await;
    let previous_partial_revokes = enable_partial_revoke_fixture(&mut admin).await;
    let table = format!("vqs_rins_target_{}", std::process::id());
    let audit = format!("vqs_rins_audit_{}", std::process::id());
    let trigger = format!("vqs_rins_trigger_{}", std::process::id());
    let user = format!("vqs_rins_{}", std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE TRIGGER {trigger} AFTER INSERT ON {table} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)"),format!("CREATE USER '{user}'@'localhost'"),format!("GRANT SELECT, INSERT ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON *.* TO '{user}'@'localhost'"),format!("REVOKE TRIGGER ON veqsql_safety_test.* FROM '{user}'@'localhost'")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "fixture failed: {sql}"); }
    let mut restricted = cfg.clone(); restricted.user = user.clone();
    let mut session = Session::open(restricted).await.unwrap();
    // Positive control: the restricted user can perform INSERT and its hidden
    // MyISAM trigger really does persist outside a rolled-back transaction.
    session.begin().await.unwrap();
    let control = session.run_script(&format!("INSERT INTO {table}(id,n) VALUES(3,3)"), &[]).await;
    assert!(control[0].is_ok(), "fixture user cannot insert: {:?}", control[0].as_ref().err());
    session.rollback().await.unwrap();
    let control_count = admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    assert!(matches!(control_count[0].as_ref().unwrap().rows[0][0], Value::Int(1)), "fixture did not produce the expected nontransactional effect");
    assert!(admin.run_script(&format!("DELETE FROM {audit}"), &[]).await[0].is_ok());
    let mut review = |_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>;
    let outcome = session.run_script_with_write_review(&format!("INSERT INTO {table}(id,n) VALUES(2,2)"), &[], None, &mut review).await;
    if session.in_transaction() { session.rollback().await.unwrap(); }
    let audit_result = admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    let count = audit_result[0].as_ref().unwrap().rows[0][0].clone();
    drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {table}"),format!("DROP TABLE {audit}")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "cleanup failed"); }
    restore_partial_revoke_fixture(&mut admin, previous_partial_revokes).await;
    assert!(matches!(count, Value::Int(0)), "hidden trigger effect persisted: {count:?}");
    assert!(outcome[0].is_err(), "missing trigger visibility must fail closed");
}



#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_partial_revoke_prevents_hidden_upsert_trigger_effect() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert_eq!(cfg.port, Some(25494));
    let mut admin = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin, cfg.port.unwrap()).await;
    let previous_partial_revokes = enable_partial_revoke_fixture(&mut admin).await;
    let table = format!("vqs_rdup_target_{}", std::process::id());
    let audit = format!("vqs_rdup_audit_{}", std::process::id());
    let trigger = format!("vqs_rdup_trigger_{}", std::process::id());
    let user = format!("vqs_rdup_{}", std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE TRIGGER {trigger} AFTER UPDATE ON {table} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)"),format!("CREATE USER '{user}'@'localhost'"),format!("GRANT SELECT, INSERT, UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON *.* TO '{user}'@'localhost'"),format!("REVOKE TRIGGER ON veqsql_safety_test.* FROM '{user}'@'localhost'")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "fixture failed: {sql}"); }
    let mut restricted = cfg.clone(); restricted.user = user.clone();
    let mut session = Session::open(restricted).await.unwrap();
    // Positive control: the restricted user can perform an upsert and its hidden
    // MyISAM trigger really does persist outside a rolled-back transaction.
    session.begin().await.unwrap();
    let control = session.run_script(&format!("INSERT INTO {table}(id,n) VALUES(1,3) ON DUPLICATE KEY UPDATE n=3"), &[]).await;
    assert!(control[0].is_ok(), "fixture user cannot upsert: {:?}", control[0].as_ref().err());
    session.rollback().await.unwrap();
    let control_count = admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    assert!(matches!(control_count[0].as_ref().unwrap().rows[0][0], Value::Int(1)), "fixture did not produce the expected nontransactional effect");
    assert!(admin.run_script(&format!("DELETE FROM {audit}"), &[]).await[0].is_ok());
    let mut review = |preview: Preview| { assert!(preview.unverified); Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>> };
    let outcome = session.run_script_with_write_review(&format!("INSERT INTO {table}(id,n) VALUES(1,2) ON DUPLICATE KEY UPDATE n=2"), &[], None, &mut review).await;
    if session.in_transaction() { session.rollback().await.unwrap(); }
    let audit_result = admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    let count = audit_result[0].as_ref().unwrap().rows[0][0].clone();
    drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {table}"),format!("DROP TABLE {audit}")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "cleanup failed"); }
    restore_partial_revoke_fixture(&mut admin, previous_partial_revokes).await;
    assert!(matches!(count, Value::Int(0)), "hidden trigger effect persisted: {count:?}");
    assert!(outcome[0].is_err(), "missing trigger visibility must fail closed");
}




#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_partial_revoke_prevents_hidden_delete_trigger_effect() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert_eq!(cfg.port, Some(25494));
    let mut admin = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin, cfg.port.unwrap()).await;
    let previous_partial_revokes = enable_partial_revoke_fixture(&mut admin).await;
    let table = format!("vqs_rdel_target_{}", std::process::id());
    let audit = format!("vqs_rdel_audit_{}", std::process::id());
    let trigger = format!("vqs_rdel_trigger_{}", std::process::id());
    let user = format!("vqs_rdel_{}", std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE TRIGGER {trigger} AFTER DELETE ON {table} FOR EACH ROW INSERT INTO {audit} VALUES(OLD.id)"),format!("CREATE USER '{user}'@'localhost'"),format!("GRANT SELECT, DELETE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON *.* TO '{user}'@'localhost'"),format!("REVOKE TRIGGER ON veqsql_safety_test.* FROM '{user}'@'localhost'")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "fixture failed: {sql}"); }
    let mut restricted = cfg.clone(); restricted.user = user.clone();
    let mut session = Session::open(restricted).await.unwrap();
    // Positive control: the restricted user can perform DELETE and its hidden
    // MyISAM trigger really does persist outside a rolled-back transaction.
    session.begin().await.unwrap();
    let control = session.run_script(&format!("DELETE FROM {table} WHERE id=1"), &[]).await;
    assert!(control[0].is_ok(), "fixture user cannot delete: {:?}", control[0].as_ref().err());
    session.rollback().await.unwrap();
    let control_count = admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    assert!(matches!(control_count[0].as_ref().unwrap().rows[0][0], Value::Int(1)), "fixture did not produce the expected nontransactional effect");
    assert!(admin.run_script(&format!("DELETE FROM {audit}"), &[]).await[0].is_ok());
    let mut review = |_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>;
    let outcome = session.run_script_with_write_review(&format!("DELETE FROM {table} WHERE id=1"), &[], None, &mut review).await;
    if session.in_transaction() { session.rollback().await.unwrap(); }
    let audit_result = admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    let count = audit_result[0].as_ref().unwrap().rows[0][0].clone();
    drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {table}"),format!("DROP TABLE {audit}")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "cleanup failed"); }
    restore_partial_revoke_fixture(&mut admin, previous_partial_revokes).await;
    assert!(matches!(count, Value::Int(0)), "hidden trigger effect persisted: {count:?}");
    assert!(outcome[0].is_err(), "missing trigger visibility must fail closed");
}




#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_trigger_privilege_allows_review_of_trigger_free_table() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert!(matches!(cfg.port, Some(25494 | 25495)));
    let mut admin = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin, cfg.port.unwrap()).await;
    let table = format!("vqs_granted_target_{}", std::process::id());
    let user = format!("vqs_granted_{}", std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE USER '{user}'@'localhost'"),format!("GRANT SELECT, UPDATE, TRIGGER ON veqsql_safety_test.{table} TO '{user}'@'localhost'")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "fixture failed: {sql}"); }
    let mut restricted = cfg.clone(); restricted.user = user.clone();
    let mut session = Session::open(restricted).await.unwrap();
    let mut review = |_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>;
    let outcome = session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"), &[], None, &mut review).await;
    let ok = outcome[0].is_ok();
    if session.in_transaction() { session.rollback().await.unwrap(); }
    drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP TABLE {table}")] { assert!(admin.run_script(&sql,&[]).await[0].is_ok(), "cleanup failed"); }
    assert!(ok, "explicit trigger privilege on a trigger-free table should permit review: {:?}",outcome[0].as_ref().err());
}

#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_direct_global_trigger_privilege_allows_safe_review() {
    use veqsql_core::{write_review::Preview, Session};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert!(matches!(cfg.port, Some(25494 | 25495)));
    let mut admin = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin, cfg.port.unwrap()).await;
    let table = format!("vqs_global_direct_target_{}", std::process::id());
    let user = format!("vqs_gdirect_{}", std::process::id());
    let trigger = format!("vqs_gdirect_trigger_{}", std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY,n INT) ENGINE=InnoDB"), format!("INSERT INTO {table} VALUES(1,1)"), format!("CREATE USER '{user}'@'localhost'"), format!("GRANT SELECT,UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"), format!("GRANT TRIGGER ON *.* TO '{user}'@'localhost'")] {
        assert!(admin.run_script(&sql, &[]).await[0].is_ok(), "fixture failed: {sql}");
    }
    let mut restricted = cfg.clone(); restricted.user = user.clone();
    let mut session = Session::open(restricted).await.unwrap();
    let mut review = |_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let sql = format!("UPDATE {table} SET n=2 WHERE id=1");
    let safe = session.run_script_with_write_review(&sql, &[], None, &mut review).await;
    if session.in_transaction() { session.rollback().await.unwrap(); }
    assert!(admin.run_script(&format!("CREATE TRIGGER {trigger} BEFORE UPDATE ON {table} FOR EACH ROW SET NEW.n=NEW.n"), &[]).await[0].is_ok());
    let guarded = session.run_script_with_write_review(&sql, &[], None, &mut review).await;
    if session.in_transaction() { session.rollback().await.unwrap(); }
    drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"), format!("DROP TRIGGER {trigger}"), format!("DROP TABLE {table}")] {
        assert!(admin.run_script(&sql, &[]).await[0].is_ok(), "cleanup failed: {sql}");
    }
    assert!(safe[0].is_ok(), "unrestricted global trigger privilege must allow safe review: {:?}", safe[0].as_ref().err());
    assert!(guarded[0].is_err(), "visible trigger must prevent execution");
}

#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_plain_insert_must_not_leave_nontransactional_trigger_effect() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.database), ("127.0.0.1", "veqsql_safety_test"));
    assert!(matches!(cfg.port, Some(25494 | 25495)));
    let mut session = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut session, cfg.port.unwrap()).await;
    let mut observer = Session::open(cfg).await.unwrap();
    let table = format!("vqs_insert_target_{}", std::process::id());
    let audit = format!("vqs_insert_audit_{}", std::process::id());
    let trigger = format!("vqs_insert_trigger_{}", std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY) ENGINE=InnoDB"), format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"), format!("CREATE TRIGGER {trigger} AFTER INSERT ON {table} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)")] {
        assert!(session.run_script(&sql, &[]).await[0].is_ok(), "fixture failed");
    }
    let mut review = |_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>;
    let outcome = session.run_script_with_write_review(&format!("INSERT INTO {table} VALUES(1)"), &[], None, &mut review).await;
    if session.in_transaction() { session.rollback().await.unwrap(); }
    let observed = observer.run_script(&format!("SELECT COUNT(*) FROM {audit}"), &[]).await;
    let count = observed[0].as_ref().unwrap().rows[0][0].clone();
    for sql in [format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {table}"),format!("DROP TABLE {audit}")] { assert!(session.run_script(&sql, &[]).await[0].is_ok()); }
    assert!(matches!(count, Value::Int(0)), "nontransactional trigger effect persisted: {count:?}");
    assert!(outcome[0].is_err(), "unsafe triggered insert must be stopped before execution");
}

#[tokio::test]
#[ignore = "isolated local MySQL cluster required"]
async fn isolated_rejected_plain_insert_preserves_prior_transaction() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,&*cfg.database), ("127.0.0.1","veqsql_safety_test"));
    assert!(matches!(cfg.port,Some(25494 | 25495)));
    let mut session=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut session,cfg.port.unwrap()).await;
    let mut observer=Session::open(cfg).await.unwrap();
    let a=format!("vqs_prior_{}",std::process::id());
    let b=format!("vqs_reject_{}",std::process::id());
    let trigger=format!("vqs_reject_trigger_{}",std::process::id());
    for sql in [format!("CREATE TABLE {a}(id INT PRIMARY KEY) ENGINE=InnoDB"),format!("CREATE TABLE {b}(id INT PRIMARY KEY) ENGINE=InnoDB"),format!("CREATE TRIGGER {trigger} BEFORE INSERT ON {b} FOR EACH ROW SET NEW.id=NEW.id")] { assert!(session.run_script(&sql,&[]).await[0].is_ok()); }
    let mut review=|_preview: Preview| -> Pin<Box<dyn Future<Output=bool>+Send>> { panic!("ordinary insert does not have a preview") };
    assert!(session.run_script_with_write_review(&format!("INSERT INTO {a} VALUES(1)"),&[],None,&mut review).await[0].is_ok());
    let result=session.run_script_with_write_review(&format!("INSERT INTO {b} VALUES(1)"),&[],None,&mut review).await;
    assert!(result[0].is_err()); assert!(session.in_transaction());
    let own=session.run_script(&format!("SELECT COUNT(*) FROM {a}"),&[]).await;
    assert!(matches!(own[0].as_ref().unwrap().rows[0][0],Value::Int(1)));
    let external=observer.run_script(&format!("SELECT COUNT(*) FROM {a}"),&[]).await;
    assert!(matches!(external[0].as_ref().unwrap().rows[0][0],Value::Int(0)));
    session.rollback().await.unwrap();
    for sql in [format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {b}"),format!("DROP TABLE {a}")] { assert!(session.run_script(&sql,&[]).await[0].is_ok()); }
}

#[tokio::test]
#[ignore = "isolated local MySQL 8 cluster required"]
async fn isolated_active_role_trigger_privilege_allows_safe_review() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25494),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let table=format!("vqs_role_target_{}",std::process::id());
    let role=format!("vqs_role_{}",std::process::id());
    let user=format!("vqs_user_{}",std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON veqsql_safety_test.{table} TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' TO '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    let trigger=format!("vqs_role_trigger_{}",std::process::id());
    assert!(admin.run_script(&format!("CREATE TRIGGER {trigger} BEFORE UPDATE ON {table} FOR EACH ROW SET NEW.n=NEW.n"),&[]).await[0].is_ok());
    let guarded=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    assert!(admin.run_script(&format!("DROP TRIGGER {trigger}"),&[]).await[0].is_ok());
    assert!(session.run_script("SET ROLE NONE",&[]).await[0].is_ok());
    let inactive=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();} drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP TABLE {table}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(outcome[0].is_ok(),"active role was not accepted: {:?}",outcome[0].as_ref().err());
    assert!(guarded[0].is_err(),"active role must not allow a triggered table");
    assert!(inactive[0].is_err(),"inactive role must not grant trigger visibility");
}

#[tokio::test]
#[ignore = "isolated local MySQL 8 cluster required"]
async fn isolated_role_privilege_on_other_table_cannot_authorize_hidden_trigger() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25494),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let id=std::process::id();
    let target=format!("vqs_scope_target_{id}"); let other=format!("vqs_scope_other_{id}");
    let audit=format!("vqs_scope_audit_{id}"); let trigger=format!("vqs_scope_trigger_{id}");
    let role=format!("vqs_scope_role_{id}"); let user=format!("vqs_scope_user_{id}");
    for sql in [format!("CREATE TABLE {target}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("CREATE TABLE {other}(id INT PRIMARY KEY) ENGINE=InnoDB"),format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"),format!("INSERT INTO {target} VALUES(1,1)"),format!("CREATE TRIGGER {trigger} AFTER UPDATE ON {target} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{target} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON veqsql_safety_test.{other} TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' TO '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {target} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction(){session.rollback().await.unwrap();} drop(session);
    let observed=admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"),&[]).await;
    let count=observed[0].as_ref().unwrap().rows[0][0].clone();
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {target}"),format!("DROP TABLE {other}"),format!("DROP TABLE {audit}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(matches!(count,Value::Int(0)),"hidden trigger wrote data: {count:?}");
    assert!(outcome[0].is_err(),"unrelated role grant must not authorize the update");
}

#[tokio::test]
#[ignore = "isolated local MySQL 8 cluster required"]
async fn isolated_schema_role_trigger_privilege_allows_safe_review() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25494),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let table=format!("vqs_srole_target_{}",std::process::id());
    let role=format!("vqs_srole_{}",std::process::id());
    let user=format!("vqs_suser_{}",std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON veqsql_safety_test.* TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' TO '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    let trigger=format!("vqs_srole_trigger_{}",std::process::id());
    assert!(admin.run_script(&format!("CREATE TRIGGER {trigger} BEFORE UPDATE ON {table} FOR EACH ROW SET NEW.n=NEW.n"),&[]).await[0].is_ok());
    let guarded=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    assert!(admin.run_script(&format!("DROP TRIGGER {trigger}"),&[]).await[0].is_ok());
    assert!(session.run_script("SET ROLE NONE",&[]).await[0].is_ok());
    let inactive=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();} drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP TABLE {table}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(outcome[0].is_ok(),"active role was not accepted: {:?}",outcome[0].as_ref().err());
    assert!(guarded[0].is_err(),"active role must not allow a triggered table");
    assert!(inactive[0].is_err(),"inactive role must not grant trigger visibility");
}

#[tokio::test]
#[ignore = "isolated local MySQL 8 cluster required"]
async fn isolated_global_role_trigger_privilege_fails_closed() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25494),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let table=format!("vqs_grole_target_{}",std::process::id());
    let role=format!("vqs_grole_{}",std::process::id());
    let user=format!("vqs_guser_{}",std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON *.* TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' TO '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    let trigger=format!("vqs_grole_trigger_{}",std::process::id());
    assert!(admin.run_script(&format!("CREATE TRIGGER {trigger} BEFORE UPDATE ON {table} FOR EACH ROW SET NEW.n=NEW.n"),&[]).await[0].is_ok());
    let guarded=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    assert!(admin.run_script(&format!("DROP TRIGGER {trigger}"),&[]).await[0].is_ok());
    assert!(session.run_script("SET ROLE NONE",&[]).await[0].is_ok());
    let inactive=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();} drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP TABLE {table}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(outcome[0].is_err(),"unverified global role should fail closed");
    assert!(guarded[0].is_err(),"active role must not allow a triggered table");
    assert!(inactive[0].is_err(),"inactive role must not grant trigger visibility");
}


#[tokio::test]
#[ignore = "isolated local MySQL 8 cluster required"]
async fn isolated_role_privilege_on_other_schema_cannot_authorize_hidden_trigger() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25494),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let id=std::process::id();
    let target=format!("vqs_db_scope_target_{id}"); let other=format!("vqs_db_scope_other_{id}");
    let audit=format!("vqs_db_scope_audit_{id}"); let trigger=format!("vqs_db_scope_trigger_{id}");
    let role=format!("vqs_db_scope_role_{id}"); let user=format!("vqs_db_scope_user_{id}");
    let other_schema=format!("vqs_other_db_{id}");
    for sql in [format!("CREATE DATABASE {other_schema}"),format!("CREATE TABLE {target}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("CREATE TABLE {other}(id INT PRIMARY KEY) ENGINE=InnoDB"),format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"),format!("INSERT INTO {target} VALUES(1,1)"),format!("CREATE TRIGGER {trigger} AFTER UPDATE ON {target} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{target} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON {other_schema}.* TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' TO '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {target} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction(){session.rollback().await.unwrap();} drop(session);
    let observed=admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"),&[]).await;
    let count=observed[0].as_ref().unwrap().rows[0][0].clone();
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {target}"),format!("DROP TABLE {other}"),format!("DROP TABLE {audit}"),format!("DROP DATABASE {other_schema}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(matches!(count,Value::Int(0)),"hidden trigger wrote data: {count:?}");
    assert!(outcome[0].is_err(),"unrelated role grant must not authorize the update");
}

#[tokio::test]
#[ignore = "isolated local MySQL 8 cluster required"]
async fn isolated_nested_schema_role_trigger_privilege_allows_safe_review() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25494),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let table=format!("vqs_nrole_target_{}",std::process::id());
    let role=format!("vqs_nrole_{}",std::process::id());
    let user=format!("vqs_nuser_{}",std::process::id());
    let inner=format!("vqs_inner_{}",std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("CREATE ROLE '{inner}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON veqsql_safety_test.* TO '{inner}'"),format!("GRANT '{inner}' TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' TO '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    let trigger=format!("vqs_nrole_trigger_{}",std::process::id());
    assert!(admin.run_script(&format!("CREATE TRIGGER {trigger} BEFORE UPDATE ON {table} FOR EACH ROW SET NEW.n=NEW.n"),&[]).await[0].is_ok());
    let guarded=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    assert!(admin.run_script(&format!("DROP TRIGGER {trigger}"),&[]).await[0].is_ok());
    assert!(session.run_script("SET ROLE NONE",&[]).await[0].is_ok());
    let inactive=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();} drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP ROLE '{inner}'"),format!("DROP TABLE {table}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(outcome[0].is_ok(),"active role was not accepted: {:?}",outcome[0].as_ref().err());
    assert!(guarded[0].is_err(),"active role must not allow a triggered table");
    assert!(inactive[0].is_err(),"inactive role must not grant trigger visibility");
}

#[tokio::test]
#[ignore = "isolated local MariaDB cluster required"]
async fn isolated_mariadb_schema_role_trigger_privilege_allows_safe_review() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25495),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let table=format!("vqs_mrole_target_{}",std::process::id());
    let role=format!("vqs_mrole_{}",std::process::id());
    let user=format!("vqs_muser_{}",std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON veqsql_safety_test.* TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' FOR '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    let trigger=format!("vqs_mrole_trigger_{}",std::process::id());
    assert!(admin.run_script(&format!("CREATE TRIGGER {trigger} BEFORE UPDATE ON {table} FOR EACH ROW SET NEW.n=NEW.n"),&[]).await[0].is_ok());
    let guarded=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    assert!(admin.run_script(&format!("DROP TRIGGER {trigger}"),&[]).await[0].is_ok());
    assert!(session.run_script("SET ROLE NONE",&[]).await[0].is_ok());
    let inactive=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();} drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP TABLE {table}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(outcome[0].is_ok(),"active role was not accepted: {:?}",outcome[0].as_ref().err());
    assert!(guarded[0].is_err(),"active role must not allow a triggered table");
    assert!(inactive[0].is_err(),"inactive role must not grant trigger visibility");
}

#[tokio::test]
#[ignore = "isolated local MariaDB cluster required"]
async fn isolated_mariadb_role_on_other_schema_cannot_authorize_hidden_trigger() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25495),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let id=std::process::id();
    let target=format!("vqs_mdb_scope_target_{id}"); let other=format!("vqs_mdb_scope_other_{id}");
    let audit=format!("vqs_mdb_scope_audit_{id}"); let trigger=format!("vqs_mdb_scope_trigger_{id}");
    let role=format!("vqs_mdb_scope_role_{id}"); let user=format!("vqs_mdb_scope_user_{id}");
    let other_schema=format!("vqs_mother_db_{id}");
    for sql in [format!("CREATE DATABASE {other_schema}"),format!("CREATE TABLE {target}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("CREATE TABLE {other}(id INT PRIMARY KEY) ENGINE=InnoDB"),format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"),format!("INSERT INTO {target} VALUES(1,1)"),format!("CREATE TRIGGER {trigger} AFTER UPDATE ON {target} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{target} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON {other_schema}.* TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' FOR '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {target} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction(){session.rollback().await.unwrap();} drop(session);
    let observed=admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"),&[]).await;
    let count=observed[0].as_ref().unwrap().rows[0][0].clone();
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {target}"),format!("DROP TABLE {other}"),format!("DROP TABLE {audit}"),format!("DROP DATABASE {other_schema}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(matches!(count,Value::Int(0)),"hidden trigger wrote data: {count:?}");
    assert!(outcome[0].is_err(),"unrelated role grant must not authorize the update");
}

#[tokio::test]
#[ignore = "isolated local MariaDB cluster required"]
async fn isolated_mariadb_table_role_trigger_privilege_allows_safe_review() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25495),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let table=format!("vqs_mtrole_target_{}",std::process::id());
    let role=format!("vqs_mtrole_{}",std::process::id());
    let user=format!("vqs_mtuser_{}",std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON veqsql_safety_test.{table} TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' FOR '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    let trigger=format!("vqs_mtrole_trigger_{}",std::process::id());
    assert!(admin.run_script(&format!("CREATE TRIGGER {trigger} BEFORE UPDATE ON {table} FOR EACH ROW SET NEW.n=NEW.n"),&[]).await[0].is_ok());
    let guarded=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    assert!(admin.run_script(&format!("DROP TRIGGER {trigger}"),&[]).await[0].is_ok());
    assert!(session.run_script("SET ROLE NONE",&[]).await[0].is_ok());
    let inactive=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();} drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP TABLE {table}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(outcome[0].is_ok(),"active role was not accepted: {:?}",outcome[0].as_ref().err());
    assert!(guarded[0].is_err(),"active role must not allow a triggered table");
    assert!(inactive[0].is_err(),"inactive role must not grant trigger visibility");
}


#[tokio::test]
#[ignore = "isolated local MariaDB cluster required"]
async fn isolated_mariadb_role_on_other_table_cannot_authorize_hidden_trigger() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25495),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let id=std::process::id();
    let target=format!("vqs_mtable_scope_target_{id}"); let other=format!("vqs_mtable_scope_other_{id}");
    let audit=format!("vqs_mtable_scope_audit_{id}"); let trigger=format!("vqs_mtable_scope_trigger_{id}");
    let role=format!("vqs_mtable_scope_role_{id}"); let user=format!("vqs_mtable_scope_user_{id}");
    let other_schema=format!("vqs_mtable_db_{id}");
    for sql in [format!("CREATE DATABASE {other_schema}"),format!("CREATE TABLE {target}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("CREATE TABLE {other}(id INT PRIMARY KEY) ENGINE=InnoDB"),format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"),format!("INSERT INTO {target} VALUES(1,1)"),format!("CREATE TRIGGER {trigger} AFTER UPDATE ON {target} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{target} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON veqsql_safety_test.{other} TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' FOR '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {target} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction(){session.rollback().await.unwrap();} drop(session);
    let observed=admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"),&[]).await;
    let count=observed[0].as_ref().unwrap().rows[0][0].clone();
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {target}"),format!("DROP TABLE {other}"),format!("DROP TABLE {audit}"),format!("DROP DATABASE {other_schema}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(matches!(count,Value::Int(0)),"hidden trigger wrote data: {count:?}");
    assert!(outcome[0].is_err(),"unrelated role grant must not authorize the update");
}


#[tokio::test]
#[ignore = "isolated local MariaDB cluster required"]
async fn isolated_mariadb_nested_schema_role_trigger_privilege_allows_safe_review() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25495),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let table=format!("vqs_mnrole_target_{}",std::process::id());
    let role=format!("vqs_mnrole_{}",std::process::id());
    let user=format!("vqs_mnuser_{}",std::process::id());
    let inner=format!("vqs_minner_{}",std::process::id());
    for sql in [format!("CREATE TABLE {table}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("INSERT INTO {table} VALUES(1,1)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("CREATE ROLE '{inner}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{table} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON veqsql_safety_test.* TO '{inner}'"),format!("GRANT '{inner}' TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' FOR '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    let trigger=format!("vqs_mnrole_trigger_{}",std::process::id());
    assert!(admin.run_script(&format!("CREATE TRIGGER {trigger} BEFORE UPDATE ON {table} FOR EACH ROW SET NEW.n=NEW.n"),&[]).await[0].is_ok());
    let guarded=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();}
    assert!(admin.run_script(&format!("DROP TRIGGER {trigger}"),&[]).await[0].is_ok());
    assert!(session.run_script("SET ROLE NONE",&[]).await[0].is_ok());
    let inactive=session.run_script_with_write_review(&format!("UPDATE {table} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction() {session.rollback().await.unwrap();} drop(session);
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP ROLE '{inner}'"),format!("DROP TABLE {table}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(outcome[0].is_ok(),"active role was not accepted: {:?}",outcome[0].as_ref().err());
    assert!(guarded[0].is_err(),"active role must not allow a triggered table");
    assert!(inactive[0].is_err(),"inactive role must not grant trigger visibility");
}


#[tokio::test]
#[ignore = "isolated local MariaDB cluster required"]
async fn isolated_mariadb_nested_role_on_other_schema_cannot_authorize_hidden_trigger() {
    use veqsql_core::{Session, write_review::Preview};
    use std::{future::Future, pin::Pin};
    let cfg=config(false);
    assert_eq!((&*cfg.host,cfg.port,&*cfg.database),("127.0.0.1",Some(25495),"veqsql_safety_test"));
    let mut admin=Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut admin,cfg.port.unwrap()).await;
    let id=std::process::id();
    let target=format!("vqs_mnscope_target_{id}"); let other=format!("vqs_mnscope_other_{id}");
    let audit=format!("vqs_mnscope_audit_{id}"); let trigger=format!("vqs_mnscope_trigger_{id}");
    let role=format!("vqs_mnscope_role_{id}"); let user=format!("vqs_mnscope_user_{id}");
    let inner=format!("vqs_mninner_{id}");
    let other_schema=format!("vqs_mnother_db_{id}");
    for sql in [format!("CREATE DATABASE {other_schema}"),format!("CREATE TABLE {target}(id INT PRIMARY KEY, n INT) ENGINE=InnoDB"),format!("CREATE TABLE {other}(id INT PRIMARY KEY) ENGINE=InnoDB"),format!("CREATE TABLE {audit}(id INT) ENGINE=MyISAM"),format!("INSERT INTO {target} VALUES(1,1)"),format!("CREATE TRIGGER {trigger} AFTER UPDATE ON {target} FOR EACH ROW INSERT INTO {audit} VALUES(NEW.id)"),format!("CREATE USER '{user}'@'localhost'"),format!("CREATE ROLE '{role}'"),format!("CREATE ROLE '{inner}'"),format!("GRANT SELECT, UPDATE ON veqsql_safety_test.{target} TO '{user}'@'localhost'"),format!("GRANT TRIGGER ON {other_schema}.* TO '{inner}'"),format!("GRANT '{inner}' TO '{role}'"),format!("GRANT '{role}' TO '{user}'@'localhost'"),format!("SET DEFAULT ROLE '{role}' FOR '{user}'@'localhost'")] { let r=admin.run_script(&sql,&[]).await; assert!(r[0].is_ok(),"fixture: {sql}: {:?}",r[0].as_ref().err()); }
    let mut restricted=cfg.clone(); restricted.user=user.clone();
    let mut session=Session::open(restricted).await.unwrap();
    let mut review=|_preview: Preview| Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output=bool>+Send>>;
    let outcome=session.run_script_with_write_review(&format!("UPDATE {target} SET n=2 WHERE id=1"),&[],None,&mut review).await;
    if session.in_transaction(){session.rollback().await.unwrap();} drop(session);
    let observed=admin.run_script(&format!("SELECT COUNT(*) FROM {audit}"),&[]).await;
    let count=observed[0].as_ref().unwrap().rows[0][0].clone();
    for sql in [format!("DROP USER '{user}'@'localhost'"),format!("DROP ROLE '{role}'"),format!("DROP ROLE '{inner}'"),format!("DROP TRIGGER {trigger}"),format!("DROP TABLE {target}"),format!("DROP TABLE {other}"),format!("DROP TABLE {audit}"),format!("DROP DATABASE {other_schema}")] {assert!(admin.run_script(&sql,&[]).await[0].is_ok(),"cleanup failed");}
    assert!(matches!(count,Value::Int(0)),"hidden trigger wrote data: {count:?}");
    assert!(outcome[0].is_err(),"unrelated role grant must not authorize the update");
}


#[tokio::test]
#[ignore = "isolated local MySQL or MariaDB cluster required"]
async fn isolated_review_rejects_changed_or_new_rows_before_approval_mysql() {
    use veqsql_core::{write_review::Preview, Session};
    use std::{future::Future, pin::Pin, sync::Arc};
    let cfg = config(false);
    assert_eq!((&*cfg.host, &*cfg.user, &*cfg.database), ("127.0.0.1", "root", "veqsql_safety_test"));
    assert!(matches!(cfg.port, Some(25494 | 25495)));
    let mut session = Session::open(cfg.clone()).await.unwrap();
    verify_isolated_review_server(&mut session, cfg.port.unwrap()).await;
    let other = Arc::new(tokio::sync::Mutex::new(Session::open(cfg).await.unwrap()));
    for operation in ["update", "delete"] {
    for scenario in ["changed", "added", "removed"] {
        let table = format!("vqs_review_race_{}_{}", std::process::id(), scenario);
        for result in session.run_script(&format!("CREATE TABLE {table}(id integer primary key, n integer) ENGINE=InnoDB; INSERT INTO {table} VALUES(1,10)"), &[]).await { result.unwrap(); }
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
