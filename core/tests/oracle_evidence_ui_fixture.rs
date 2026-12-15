#![cfg(all(feature = "odbc", windows))]
//! Dedicated UI fixture only; never prints credentials or uses a business database.
use safesql_core::{
    config::{load_configs, save_configs},
    ConnConfig, DbKind, Session,
};

const ID: &str = "safesql-evidence-ui-test-20261121";
const APP: &str = "jp.local.safesql-evidence-ui-check-20261121";

fn path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap())
        .join(APP)
        .join("connections.json")
}
fn config(password: Option<String>) -> ConnConfig {
    ConnConfig { id:ID.into(), name:"Oracle 専用比較確認".into(), kind:DbKind::Odbc,
        host:String::new(), port:None, database:String::new(), user:"safesql_test".into(),
        odbc_conn_str:"Driver={Oracle in instantclient_23_26};DBQ={//127.0.0.1:11521/FREEPDB1};SAFESQL_MODE={oracle-direct};".into(),
        read_only:false, ssl_mode:None, ssl_root_cert:None, default_schema:None, password }
}

#[tokio::test]
#[ignore = "専用Oracleと分離UIが必要"]
async fn prepare_evidence_ui_fixture() {
    let path = path();
    assert!(!path.exists(), "専用設定が既に存在します");
    let mut existing = config(None);
    existing.load_password().expect("資格情報確認に失敗");
    assert!(existing.password.is_none(), "専用IDが既に使われています");
    let cfg = config(Some(std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap()));
    let mut session = Session::open(cfg.clone())
        .await
        .expect("専用DBへの接続に失敗");
    for result in session.run_script("CREATE TABLE safesql_evidence_ui (id NUMBER(9) PRIMARY KEY, label VARCHAR2(40 BYTE)); INSERT INTO safesql_evidence_ui VALUES (1,UNISTR('\\65E5\\672C\\8A9E'))", &[]).await { result.expect("専用データ作成に失敗"); }
    drop(session);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    cfg.save_password().expect("専用資格情報の保存に失敗");
    if let Err(error) = save_configs(&path, std::slice::from_ref(&cfg)) {
        cfg.delete_password();
        panic!("専用設定保存に失敗: {error}");
    }
}

#[test]
#[ignore = "専用UIの後片付け"]
fn cleanup_evidence_ui_fixture() {
    let path = path();
    let configs = load_configs(&path).expect("専用設定確認に失敗");
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].id, ID);
    configs[0].delete_password();
    let mut verify = config(None);
    verify.load_password().expect("専用資格情報確認に失敗");
    assert!(verify.password.is_none(), "専用資格情報を削除できません");
    std::fs::remove_file(path).expect("専用設定を削除できません");
}
