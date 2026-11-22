#![cfg(feature = "mysql")]
//! MySQL/MariaDBの実DBテスト。専用のテストDBを指定して手動実行する。

use percent_encoding::percent_decode_str;
use safesql_core::{drivers, BindValue, ConnConfig, DbKind, Value};
use url::Url;

#[path = "common/format_cases.rs"]
mod format_cases;

#[tokio::test]
#[ignore = "専用のMySQL/MariaDBテストDBが必要"]
async fn formatted_queries_preserve_results() {
    let mut session = safesql_core::Session::open(config(false)).await.unwrap();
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
        ssl_root_cert: None,
        password: Some(parsed.password().map(decode).unwrap_or_default()),
    }
}

#[tokio::test]
#[ignore = "専用MySQL/MariaDBテストDBが必要"]
async fn comparison_with_select_preserves_transaction_and_refuses_updates() {
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;
    let mut session = safesql_core::Session::open(config(false)).await.unwrap();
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
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    let sheet = book.worksheet_range("cte").unwrap();
    assert_eq!(sheet.get_value((3, 1)), Some(&Data::Float(10.0)));
    assert_eq!(sheet.get_value((7, 1)), Some(&Data::Float(11.0)));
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
    let mut session = safesql_core::Session::open(config(false)).await.unwrap();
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
    let mut session = safesql_core::Session::open(config(false)).await.unwrap();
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
    let mut session = safesql_core::Session::open(config(false)).await.unwrap();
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
    let mut session = safesql_core::Session::open(config(false)).await.unwrap();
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
    let mut writer = safesql_core::Session::open(config(false)).await.unwrap();
    writer
        .run_script(&format!("SELECT 42 INTO OUTFILE '{}'", path(&control)), &[])
        .await
        .remove(0)
        .expect("対照のファイル出力が可能であること");
    assert!(control.exists());
    let mut readonly = safesql_core::Session::open(config(true)).await.unwrap();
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
    let mut first = safesql_core::Session::open(config(false)).await.unwrap();
    let mut second = safesql_core::Session::open(config(false)).await.unwrap();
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
    let mut cleanup = safesql_core::Session::open(config(false)).await.unwrap();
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
    let mut session = safesql_core::Session::open(config(false)).await.unwrap();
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
    let mut session = safesql_core::Session::open(config(false)).await.unwrap();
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
    use safesql_core::{Param, ParamType, Session};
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
