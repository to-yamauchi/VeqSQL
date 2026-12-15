#![cfg(all(feature = "odbc", windows))]
//! 専用Oracle UI検証だけのデータと資格情報。秘密は出力しない。
use safesql_core::{
    config::{load_configs, save_configs},
    ConnConfig, DbKind, Session,
};

const ID: &str = "oracle-ui-7cf4ce11f55448f3b82f9d462648fb80";
const APP: &str = "jp.local.safesql.oracleui7cf4ce11f55448f3b82f9d462648fb80";

fn path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap())
        .join(APP)
        .join("connections.json")
}

#[tokio::test]
#[ignore = "専用Oracle DBと専用UI構成が必要"]
async fn prepare_oracle_ui_fixture() {
    let path = path();
    assert!(!path.exists(), "専用設定が既に存在します");
    let config = ConnConfig {
        id:ID.into(), name:"Oracle専用検証".into(), kind:DbKind::Odbc,
        host:String::new(), port:None, database:String::new(), user:"safesql_test".into(),
        odbc_conn_str:"Driver={Oracle in instantclient_23_26};DBQ={//127.0.0.1:11521/FREEPDB1};SAFESQL_MODE={oracle-direct};".into(),
        read_only:false, ssl_mode:None, ssl_root_cert:None, default_schema:None, password:Some(std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap()),
    };
    let mut existing = config.clone();
    existing.password = None;
    existing
        .load_password()
        .expect("既存資格情報を確認できません");
    assert!(
        existing.password.is_none(),
        "専用IDに既存資格情報があります"
    );
    let mut session = Session::open(config.clone()).await.expect("専用DB接続失敗");
    for result in session.run_script("CREATE TABLE safesql_ui_verify (id NUMBER(9) PRIMARY KEY, label VARCHAR2(80 CHAR)); INSERT INTO safesql_ui_verify VALUES (1,'初期値')", &[]).await { result.expect("専用データ準備失敗"); }
    drop(session);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    config.save_password().expect("一時資格情報の保存失敗");
    if let Err(error) = save_configs(&path, std::slice::from_ref(&config)) {
        config.delete_password();
        panic!("専用設定保存失敗: {error}");
    }
}

#[test]
#[ignore = "専用Oracle UI構成の後片付け"]
fn cleanup_oracle_ui_fixture() {
    let path = path();
    let configs = load_configs(&path).expect("専用設定を確認できません");
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].id, ID);
    configs[0].delete_password();
    let mut check = configs[0].clone();
    check.load_password().expect("一時資格情報を確認できません");
    assert!(
        check.password.is_none(),
        "一時資格情報の削除を確認できません"
    );
    std::fs::remove_file(path).expect("専用設定の削除失敗");
}
