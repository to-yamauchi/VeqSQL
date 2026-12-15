#![cfg(feature = "mssql")]
//! 専用SQL ServerテストDBで手動実行する結合テスト。
use connection_string::AdoNetString;
use safesql_core::{
    drivers, BindValue, ConnConfig, DbKind, Error, Param, ParamType, Session, Value,
};

fn config(read_only: bool) -> ConnConfig {
    let raw = std::env::var("SAFESQL_TEST_MSSQL").expect("テスト用接続先を指定してください");
    let parsed: AdoNetString = raw.parse().expect("テスト用接続先の形式が不正です");
    let get = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| parsed.get(*n))
            .map(String::as_str)
            .unwrap_or("")
    };
    let server = get(&[
        "server",
        "data source",
        "address",
        "addr",
        "network address",
    ]);
    let server = server.strip_prefix("tcp:").unwrap_or(server);
    let (host, port) = match server.rsplit_once(',') {
        Some((h, p)) => (h, Some(p.parse::<u16>().expect("ポート番号が不正です"))),
        None => (server, None),
    };
    ConnConfig {
        id: "mssql-test".into(),
        name: "mssql-test".into(),
        kind: DbKind::Mssql,
        host: host.into(),
        port,
        database: get(&["database", "initial catalog"]).into(),
        user: get(&["user", "user id", "uid"]).into(),
        odbc_conn_str: String::new(),
        read_only,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: Some(get(&["password", "pwd"]).into()),
    }
}

#[tokio::test]
#[ignore = "専用SQL ServerテストDBが必要"]
async fn comparison_with_select_preserves_transaction_and_refuses_updates() {
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;
    let mut session = Session::open(config(false)).await.unwrap();
    for result in session.run_script("CREATE TABLE #safesql_cte (id int PRIMARY KEY, n int); INSERT INTO #safesql_cte VALUES(1,10)", &[]).await { result.unwrap(); }
    let select = "WITH chosen AS (SELECT id,n FROM #safesql_cte) SELECT id,n FROM chosen";
    session.begin().await.unwrap();
    session
        .run_script(
            "CREATE SEQUENCE dbo.safesql_compare_sequence AS int START WITH 1 INCREMENT BY 1",
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    let sequence_sql = "SELECT NEXT VALUE FOR dbo.safesql_compare_sequence";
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
    assert_eq!(
        session
            .run_script(sequence_sql, &[])
            .await
            .remove(0)
            .unwrap()
            .rows[0][0],
        Value::Int(2)
    );
    let before = session.run_script(select, &[]).await.remove(0).unwrap();
    session
        .run_script("UPDATE #safesql_cte SET n=n+1 WHERE id=1", &[])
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
    assert_eq!(sheet.get_value((2, 2)), Some(&Data::Float(10.0)));
    assert_eq!(sheet.get_value((3, 2)), Some(&Data::Float(11.0)));
    assert!(session
        .comparison_select("WITH c AS (SELECT id,n FROM #safesql_cte) UPDATE c SET n=n+1")
        .is_err());
    assert!(session.comparison_select("WITH c AS (SELECT id,n FROM #safesql_cte) SELECT id,n FROM c UPDATE #safesql_cte SET n=n+1").is_err());
    for hint in [
        "WITH (UPDLOCK)",
        "(XLOCK)",
        "WITH (ROWLOCK, HOLDLOCK)",
        "WITH (TABLOCKX)",
        "WITH (REPEATABLEREAD)",
        "WITH (SERIALIZABLE)",
    ] {
        let sql = format!("SELECT id FROM #safesql_cte {hint}");
        assert!(session.comparison_select(&sql).is_err(), "{hint}");
        assert!(
            session.run_script(&sql, &[]).await.remove(0).is_ok(),
            "{hint}"
        );
    }
    let safe =
        "SELECT n AS [UPDLOCK], 'HOLDLOCK' AS value FROM #safesql_cte WITH (NOLOCK) /* XLOCK */";
    assert!(session.comparison_select(safe).is_ok());
    assert!(session.run_script(safe, &[]).await.remove(0).is_ok());
    session.rollback().await.unwrap();
    let result = session
        .run_script("SELECT n FROM #safesql_cte", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Int(10));
}

#[tokio::test]
#[ignore = "専用SQL ServerテストDBが必要"]
async fn large_result_budget_keeps_transaction_and_connection_usable() {
    let mut session = Session::open(config(false)).await.unwrap();
    session.begin().await.unwrap();
    let result = session.run_script(
        "SELECT TOP (500) REPLICATE(CAST(N'x' AS nvarchar(max)), 90000) AS payload FROM sys.all_objects a CROSS JOIN sys.all_objects b",
        &[],
    ).await.remove(0).unwrap();
    assert!(result.truncated);
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning.contains("容量上限")));
    assert!(!result.rows.is_empty());
    assert!(session.in_transaction());
    let next = session
        .run_script("SELECT 42 AS answer", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(next.rows, vec![vec![Value::Int(42)]]);
    assert!(session.in_transaction());
    session.rollback().await.unwrap();
    assert!(!session.in_transaction());
}

#[tokio::test]
#[ignore = "専用SQL ServerテストDBが必要"]
async fn composite_primary_key_order_is_preserved() {
    let cfg = config(false);
    let mut driver = drivers::connect(&cfg).await.unwrap();
    let table = format!("safesql_pk_order_{}", std::process::id());
    driver
        .execute(
            &format!("CREATE TABLE [{table}] (a INT NOT NULL, b INT NOT NULL, PRIMARY KEY (b,a))"),
            &[],
            10,
        )
        .await
        .unwrap();
    let cols = driver
        .list_children(&[
            format!("db:{}", cfg.database),
            "schema:dbo".into(),
            "folder:tables".into(),
            format!("table:{table}"),
        ])
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE [{table}]"), &[], 10)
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
#[ignore = "専用SQL ServerテストDBとNode.jsが必要"]
async fn generated_ddl_quotes_special_column_and_primary_key() {
    let cfg = config(false);
    let mut driver = drivers::connect(&cfg).await.unwrap();
    let table = format!("safesql_generated_{}", std::process::id());
    let sentinel = format!("safesql_guard_{}", std::process::id());
    let column = format!("x]; DROP TABLE [{sentinel}];--");
    driver
        .execute(&format!("CREATE TABLE [{sentinel}] (id INT)"), &[], 10)
        .await
        .unwrap();
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/tests/ddl_emit.cjs");
    let output = std::process::Command::new("node")
        .arg(script)
        .args(["mssql", &cfg.database, "dbo", &table, &column])
        .output()
        .unwrap();
    assert!(output.status.success(), "DDL生成に失敗しました");
    let ddl = String::from_utf8(output.stdout).unwrap();
    driver.execute(&ddl, &[], 10).await.unwrap();
    let columns = driver
        .list_children(&[
            format!("db:{}", cfg.database),
            "schema:dbo".into(),
            "folder:tables".into(),
            format!("table:{table}"),
        ])
        .await
        .unwrap();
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
    assert!(columns.iter().any(|item| item.label == column && item.pk));
    assert_eq!(guard.rows, vec![vec![Value::Int(0)]]);
}

#[tokio::test]
#[ignore = "証明書が信頼された専用SQL ServerテストDBが必要"]
async fn formatted_queries_preserve_sql_server_results() {
    let mut session = Session::open(config(false)).await.unwrap();
    let parameter = Param {
        name: "minimum".into(),
        ty: ParamType::Int,
        value: Some("1".into()),
    };
    for sql in [
        "select 'where ; and' as val where :minimum=1",
        "select 1 as id, 'two' as name where :minimum=1",
        "select coalesce(NULL, 'a,b') as val",
        "select case when 1 in (1,2) then 'yes' else 'x,y' end as val",
        "select (select max(id) from (select 1 as id union all select 2 as id) s) as max_id, 'name' as name",
        "select 1 as id -- comment\nwhere :minimum=1",
    ] {
        let formatted = safesql_core::format::format_sql(sql);
        let original = session.run_script(sql, std::slice::from_ref(&parameter)).await.remove(0).unwrap();
        let actual = session.run_script(&formatted, std::slice::from_ref(&parameter)).await.remove(0).unwrap();
        assert_eq!(actual.columns, original.columns, "{sql} -> {formatted}");
        assert_eq!(actual.rows, original.rows, "{sql} -> {formatted}");
        assert_eq!(safesql_core::format::format_sql(&formatted), formatted);
    }
}

#[tokio::test]
#[ignore = "証明書が信頼された専用SQL ServerテストDBが必要"]
async fn manual_transactions_keep_session_state_in_sync() {
    let mut session = Session::open(config(false)).await.unwrap();
    for (sql, expected) in [
        ("BEGIN TRANSACTION", true),
        ("BEGIN TRANSACTION", true),
        ("COMMIT TRANSACTION", true),
        ("SAVE TRANSACTION safesql_save", true),
        ("ROLLBACK TRANSACTION safesql_save", true),
        ("ROLLBACK TRANSACTION", false),
    ] {
        let result = session.run_script(sql, &[]).await;
        assert!(result.into_iter().all(|item| item.is_ok()), "{sql}");
        assert_eq!(session.in_transaction(), expected, "{sql}");
    }
    session
        .run_script("BEGIN TRANSACTION", &[])
        .await
        .remove(0)
        .unwrap();
    assert!(session
        .run_script("SELECT 1 / 0", &[])
        .await
        .remove(0)
        .is_err());
    let state = session
        .run_script("SELECT @@TRANCOUNT", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(session.in_transaction(), state.rows[0][0] != Value::Int(0));
    if session.in_transaction() {
        session.rollback().await.unwrap();
    }
}

#[tokio::test]
#[ignore = "証明書が信頼された専用SQL ServerテストDBが必要"]
async fn multiple_result_sets_leave_connection_usable() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    let result = driver
        .execute(
            "EXEC sys.sp_executesql N'SELECT 1 AS first_value; SELECT 2 AS second_value'",
            &[],
            10,
        )
        .await
        .unwrap();
    assert_eq!(result.columns, ["first_value"]);
    assert_eq!(result.rows, [vec![Value::Int(1)]]);
    let next = driver
        .execute("SELECT 3 AS next_value", &[], 10)
        .await
        .unwrap();
    assert_eq!(next.rows, [vec![Value::Int(3)]]);
}

#[tokio::test]
#[ignore = "テーブル作成権限のある専用SQL ServerテストDBが必要"]
async fn transaction_commit_and_rollback_persist_expected_rows() {
    let mut session = Session::open(config(false)).await.unwrap();
    let table = format!("safesql_tx_{}", std::process::id());
    session
        .run_script(
            &format!("CREATE TABLE dbo.[{table}] (id int NOT NULL)"),
            &[],
        )
        .await
        .remove(0)
        .unwrap();
    session.begin().await.unwrap();
    session
        .run_script(&format!("INSERT INTO dbo.[{table}] VALUES (1)"), &[])
        .await
        .remove(0)
        .unwrap();
    session.rollback().await.unwrap();
    session.begin().await.unwrap();
    session
        .run_script(&format!("INSERT INTO dbo.[{table}] VALUES (2)"), &[])
        .await
        .remove(0)
        .unwrap();
    session.commit().await.unwrap();
    let rows = session
        .run_script(&format!("SELECT id FROM dbo.[{table}] ORDER BY id"), &[])
        .await
        .remove(0)
        .unwrap()
        .rows;
    session
        .run_script(&format!("DROP TABLE dbo.[{table}]"), &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(rows, [vec![Value::Int(2)]]);
}

#[tokio::test]
#[ignore = "テーブル・ビュー作成権限のある専用SQL ServerテストDBが必要"]
async fn catalog_handles_special_names_primary_keys_and_comments() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    let name = format!("safesql:特殊]{};表", std::process::id());
    let view = format!("safesql_view_{}", std::process::id());
    let quoted = format!("[{}]", name.replace(']', "]]"));
    driver
        .execute(
            &format!(
                "CREATE TABLE dbo.{quoted} ([番号] int NOT NULL PRIMARY KEY, [名前] nvarchar(40))"
            ),
            &[],
            10,
        )
        .await
        .unwrap();
    driver
        .execute(
            &format!("CREATE VIEW dbo.[{view}] AS SELECT [番号], [名前] FROM dbo.{quoted}"),
            &[],
            10,
        )
        .await
        .unwrap();
    driver.execute("EXEC sys.sp_addextendedproperty @name=N'MS_Description', @value=N'顧客テーブル', @level0type=N'SCHEMA', @level0name=N'dbo', @level1type=N'TABLE', @level1name=@P1", &[BindValue::Text(name.clone())], 10).await.unwrap();
    driver.execute("EXEC sys.sp_addextendedproperty @name=N'MS_Description', @value=N'顧客名', @level0type=N'SCHEMA', @level0name=N'dbo', @level1type=N'TABLE', @level1name=@P1, @level2type=N'COLUMN', @level2name=N'名前'", &[BindValue::Text(name.clone())], 10).await.unwrap();
    let db = format!("db:{}", config(false).database);
    let prefix = [db.clone(), "schema:dbo".into()];
    let tables = driver
        .list_children(&[prefix[0].clone(), prefix[1].clone(), "folder:tables".into()])
        .await
        .unwrap();
    let views = driver
        .list_children(&[prefix[0].clone(), prefix[1].clone(), "folder:views".into()])
        .await
        .unwrap();
    let columns = driver
        .list_children(&[
            prefix[0].clone(),
            prefix[1].clone(),
            "folder:tables".into(),
            format!("table:{name}"),
        ])
        .await
        .unwrap();
    let schema = driver.schema().await.unwrap();
    driver
        .execute(&format!("DROP VIEW dbo.[{view}]"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE dbo.{quoted}"), &[], 10)
        .await
        .unwrap();
    assert!(tables
        .iter()
        .any(|n| n.label == name && n.comment.as_deref() == Some("顧客テーブル")));
    assert!(views.iter().any(|n| n.label == view));
    assert!(columns.iter().any(|n| n.label == "番号" && n.pk));
    assert!(columns
        .iter()
        .any(|n| n.label == "名前" && n.comment.as_deref().is_some_and(|s| s.contains("顧客名"))));
    assert!(schema
        .tables
        .iter()
        .any(|(table, cols)| table == &name && cols == &["番号", "名前"]));
}

#[tokio::test]
#[ignore = "ビュー作成権限のある専用SQL ServerテストDBが必要"]
async fn creates_simple_view_without_parameters() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    let name = format!("safesql_simple_view_{}", std::process::id());
    driver
        .execute(
            &format!("CREATE VIEW dbo.[{name}] AS SELECT 1 AS id"),
            &[],
            10,
        )
        .await
        .unwrap();
    let result = driver
        .execute(&format!("SELECT id FROM dbo.[{name}]"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP VIEW dbo.[{name}]"), &[], 10)
        .await
        .unwrap();
    assert_eq!(result.rows, [vec![Value::Int(1)]]);
}

#[tokio::test]
#[ignore = "証明書が信頼された専用SQL ServerテストDBが必要"]
async fn temporary_table_and_escaped_brackets_in_script() {
    let mut session = Session::open(config(false)).await.unwrap();
    let sql = "CREATE TABLE #safesql_temp ([列]];:ignored] int); INSERT INTO #safesql_temp ([列]];:ignored]) VALUES (7); SELECT [列]];:ignored] FROM #safesql_temp WHERE [列]];:ignored] = :value";
    let param = Param {
        name: "value".into(),
        ty: ParamType::Int,
        value: Some("7".into()),
    };
    let results = session.run_script(sql, &[param]).await;
    assert_eq!(results.len(), 3, "{results:?}");
    assert!(results[0].is_ok());
    assert!(results[1].is_ok());
    assert_eq!(results[2].as_ref().unwrap().rows, [vec![Value::Int(7)]]);
}

#[tokio::test]
#[ignore = "データベース作成権限のある専用SQL Serverが必要"]
async fn named_parameters_work_in_case_sensitive_database() {
    let mut admin_config = config(false);
    admin_config.database = "master".into();
    let mut admin = drivers::connect(&admin_config).await.unwrap();
    let db = format!("safesql_cs_{}", std::process::id());
    admin
        .execute(
            &format!("CREATE DATABASE [{db}] COLLATE Latin1_General_100_CS_AS"),
            &[],
            10,
        )
        .await
        .unwrap();
    let mut test_config = config(false);
    test_config.database = db.clone();
    let mut session = Session::open(test_config).await.unwrap();
    let param = Param {
        name: "n".into(),
        ty: ParamType::Int,
        value: Some("42".into()),
    };
    let result = session
        .run_script("SELECT :n AS a, :n AS b", &[param])
        .await
        .remove(0);
    drop(session);
    admin
        .execute(&format!("DROP DATABASE [{db}]"), &[], 10)
        .await
        .unwrap();
    assert_eq!(
        result.unwrap().rows[0],
        vec![Value::Int(42), Value::Int(42)]
    );
}

#[tokio::test]
#[ignore = "証明書が信頼された専用SQL ServerテストDBが必要"]
async fn typed_values_date_and_row_limit() {
    let mut s = Session::open(config(false)).await.unwrap();
    let date = Param {
        name: "d".into(),
        ty: ParamType::Date,
        value: Some("2026-11-19".into()),
    };
    let result = s.run_script("SELECT CAST(1234.50 AS decimal(10,2)) AS n, N'日本語😀' AS t WHERE CAST('2026-11-19' AS date) >= :d", &[date]).await.remove(0).unwrap();
    assert_eq!(result.rows[0][0], Value::Text("1234.50".into()));
    assert_eq!(result.rows[0][1], Value::Text("日本語😀".into()));
    s.max_rows = 10;
    let result = s
        .run_script("SELECT TOP 100 object_id FROM sys.all_objects", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows.len(), 10);
    assert!(result.truncated);
    s.begin().await.unwrap();
    s.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "証明書が信頼された専用SQL ServerテストDBとNode.jsが必要"]
async fn money_preserves_precision() {
    use calamine::{Data, Reader, Xlsx};
    use std::{
        io::{Cursor, Write},
        process::{Command, Stdio},
    };
    let mut s = Session::open(config(false)).await.unwrap();
    let result = s
        .run_script("SELECT CAST(1234.50 AS money)", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(result.rows[0][0], Value::Text("1234.5000".into()));
    let result = s.run_script("SELECT CAST('-922337203685477.5808' AS money), CAST('922337203685477.5807' AS money), CAST('-214748.3648' AS smallmoney), CAST('214748.3647' AS smallmoney), CAST(NULL AS money), CAST(NULL AS smallmoney)", &[]).await.remove(0).unwrap();
    assert_eq!(
        result.rows[0],
        vec![
            Value::Text("-922337203685477.5808".into()),
            Value::Text("922337203685477.5807".into()),
            Value::Text("-214748.3648".into()),
            Value::Text("214748.3647".into()),
            Value::Null,
            Value::Null,
        ]
    );
    let json = serde_json::to_vec(&result).unwrap();
    let mut js = Command::new("node")
        .args(["-e", "let s='';process.stdin.setEncoding('utf8');process.stdin.on('data',x=>s+=x);process.stdin.on('end',()=>process.stdout.write(JSON.stringify(JSON.parse(s))))"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    js.stdin.take().unwrap().write_all(&json).unwrap();
    let output = js.wait_with_output().unwrap();
    assert!(output.status.success());
    let restored = serde_json::from_slice(&output.stdout).unwrap();
    let bytes = safesql_core::excel::to_xlsx_bytes(&[("money".into(), restored)]).unwrap();
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    let sheet = book.worksheet_range("money").unwrap();
    for (column, expected) in [
        "-922337203685477.5808",
        "922337203685477.5807",
        "-214748.3648",
        "214748.3647",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            sheet.get_value((1, column as u32)),
            Some(&Data::String(expected.into()))
        );
    }
    assert!(sheet
        .get_value((1, 4))
        .is_none_or(|value| *value == Data::Empty));
    assert!(sheet
        .get_value((1, 5))
        .is_none_or(|value| *value == Data::Empty));
}

#[tokio::test]
#[ignore = "証明書が信頼された専用SQL ServerテストDBが必要"]
async fn catalog_and_read_only_session() {
    let mut driver = drivers::connect(&config(false)).await.unwrap();
    driver.ping().await.unwrap();
    let dbs = driver.list_children(&[]).await.unwrap();
    assert!(dbs.iter().any(|node| node.label == config(false).database));
    let db = format!("db:{}", config(false).database);
    let schemas = driver.list_children(&[db]).await.unwrap();
    assert!(!schemas.is_empty());
    driver.schema().await.unwrap();
    let table = format!("safesql_readonly_{}", std::process::id());
    driver
        .execute(&format!("CREATE TABLE [{table}] (id INT)"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("INSERT INTO [{table}] VALUES (1)"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("SELECT 1 DELETE FROM [{table}]"), &[], 10)
        .await
        .unwrap();
    let control = driver
        .execute(&format!("SELECT id FROM [{table}]"), &[], 10)
        .await
        .unwrap();
    assert!(
        control.rows.is_empty(),
        "通常接続では区切りなしのDELETEが実行されること"
    );
    driver
        .execute(&format!("INSERT INTO [{table}] VALUES (1)"), &[], 10)
        .await
        .unwrap();
    driver
        .execute("CREATE TABLE ##delete (id INT)", &[], 10)
        .await
        .unwrap();
    driver
        .execute("INSERT INTO ##delete VALUES (3)", &[], 10)
        .await
        .unwrap();
    let mut s = Session::open(config(true)).await.unwrap();
    let temp = s
        .run_script("SELECT id FROM ##delete", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(temp.rows, vec![vec![Value::Int(3)]]);
    let temp_cte = s
        .run_script("WITH c AS (SELECT id FROM ##delete) SELECT id FROM c", &[])
        .await
        .remove(0)
        .unwrap();
    assert_eq!(temp_cte.rows, vec![vec![Value::Int(3)]]);
    assert!(matches!(
        s.run_script("DELETE FROM test_table", &[]).await.remove(0),
        Err(Error::Sql(_))
    ));
    assert!(matches!(
        s.run_script(&format!("SELECT 1 DELETE FROM [{table}]"), &[])
            .await
            .remove(0),
        Err(Error::Sql(_))
    ));
    let rows = driver
        .execute(&format!("SELECT id FROM [{table}]"), &[], 10)
        .await
        .unwrap();
    driver
        .execute(&format!("DROP TABLE [{table}]"), &[], 10)
        .await
        .unwrap();
    driver
        .execute("DROP TABLE ##delete", &[], 10)
        .await
        .unwrap();
    assert_eq!(rows.rows, vec![vec![Value::Int(1)]]);
}
