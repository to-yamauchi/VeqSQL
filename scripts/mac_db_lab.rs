#![cfg(all(feature = "postgres", feature = "mysql", feature = "pro-macros"))]
//! Only for locally provisioned, disposable VeqSQL lab databases.
use safesql_core::{config::SslMode, macro_runner, ConnConfig, DbKind, Session, Value};
use std::time::Duration;

async fn sql(s: &mut Session, statement: &str) -> safesql_core::QueryResult {
    let mut out=s.run_script(statement,&[]).await;
    assert_eq!(out.len(),1,"one statement expected");
    out.remove(0).unwrap_or_else(|e|panic!("SQL failed: {e}"))
}
#[tokio::test]
#[ignore = "Requires the disposable loopback VeqSQL DB lab"]
async fn isolated_server_sql_and_macro_capability() {
    let engine=std::env::var("VEQSQL_LAB_ENGINE").expect("test engine");
    let (kind,port)=match engine.as_str(){"postgres"=>(DbKind::Postgres,15432),"mysql"=>(DbKind::Mysql,13306),"mariadb"=>(DbKind::Mysql,13307),_=>panic!("unknown test engine")};
    let cfg=ConnConfig{id:format!("mac-lab-{engine}"),name:engine.clone(),kind,host:"127.0.0.1".into(),port:Some(port),database:"veqsql_lab".into(),user:"veqsql_lab".into(),password:Some(std::env::var("VEQSQL_LAB_PASSWORD").expect("test password")),odbc_conn_str:String::new(),read_only:false,ssl_mode:Some(SslMode::Disable),ssl_root_cert:None};
    let mut session=tokio::time::timeout(Duration::from_secs(30),Session::open(cfg.clone())).await.expect("connection timeout").expect("dedicated DB connection");
    let table=format!("veqsql_lab_{}",std::process::id());
    sql(&mut session,&format!("CREATE TABLE {table} (id INTEGER PRIMARY KEY, name VARCHAR(100) NOT NULL)")).await;
    session.begin().await.unwrap();
    sql(&mut session,&format!("INSERT INTO {table} (id,name) VALUES (1,'日本語')")).await;
    let row=sql(&mut session,&format!("SELECT name FROM {table} WHERE id=1")).await;
    assert_eq!(row.rows[0][0],Value::Text("日本語".into()));
    session.rollback().await.unwrap();
    let count=sql(&mut session,&format!("SELECT COUNT(*) FROM {table}")).await;
    assert_eq!(count.rows[0][0],Value::Int(0));
    session.begin().await.unwrap();
    sql(&mut session,&format!("INSERT INTO {table} (id,name) VALUES (2,'commit')")).await;
    session.commit().await.unwrap();
    let row=sql(&mut session,&format!("SELECT name FROM {table} WHERE id=2")).await;
    assert_eq!(row.rows[0][0],Value::Text("commit".into()));
    sql(&mut session,&format!("DROP TABLE {table}")).await;
    assert!(!macro_runner::supports_connection(&cfg),"server macro support changed; update this test to execute macros");
    println!("PASS {engine}: connect, Unicode SELECT, rollback, commit, unsupported macro capability");
}
