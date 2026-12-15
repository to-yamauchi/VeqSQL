#![cfg(all(feature = "postgres", feature = "mysql", feature = "mssql"))]

use safesql_core::config::{SslMode, TlsState};
use safesql_core::{ConnConfig, DbKind, Session};
use std::path::PathBuf;

async fn matrix(prefix: &str, kind: DbKind) {
    use SslMode::{Disable, Prefer, Require, VerifyCa, VerifyFull};
    use TlsState::{Unencrypted, Unverified, Verified};
    let var = |name: &str| std::env::var(format!("VEQSQL_TLS_{prefix}_{name}")).unwrap_or_default();
    let port = |name: &str| {
        var(name)
            .parse::<u16>()
            .expect("dedicated test port is missing")
    };
    let ca = PathBuf::from(std::env::var_os("VEQSQL_TLS_CA").expect("test CA is missing"));
    let wrong =
        PathBuf::from(std::env::var_os("VEQSQL_TLS_WRONG_CA").expect("wrong test CA is missing"));
    let config = ConnConfig {
        id: "tls-matrix".into(),
        name: "TLS fixture".into(),
        kind,
        host: "localhost".into(),
        port: None,
        database: var("DATABASE"),
        user: var("USER"),
        odbc_conn_str: "".into(),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: Some(var("PASSWORD")),
    };
    let check = |port, mode, host: &str, root: Option<&PathBuf>, expected| {
        let mut cfg = config.clone();
        cfg.port = Some(port);
        cfg.host = host.to_owned();
        cfg.ssl_mode = mode;
        cfg.ssl_root_cert = root.cloned();
        async move {
            match (Session::open(cfg).await, expected) {
                (Ok(mut session), Some(expected)) => {
                    assert_eq!(session.tls_state(), expected, "{mode:?}");
                    session
                        .ping()
                        .await
                        .expect("fixture session remains usable");
                }
                (Err(error), None) => assert!(
                    error.to_string().contains("TLS接続または証明書検証"),
                    "{mode:?}: {error}"
                ),
                (Err(error), Some(_)) => {
                    panic!("{mode:?} on dedicated port {port} should connect: {error}");
                }
                (Ok(_), None) => {
                    panic!("{mode:?} on dedicated port {port} should reject the connection");
                }
            }
        }
    };
    let off = port("OFF");
    let on = port("ON");
    let expired = port("EXPIRED");
    check(off, Some(Prefer), "localhost", None, Some(Unencrypted)).await;
    check(off, Some(Disable), "localhost", None, Some(Unencrypted)).await;
    if kind != DbKind::Mssql {
        check(off, None, "localhost", None, Some(Unencrypted)).await;
        for mode in [Require, VerifyCa, VerifyFull] {
            check(off, Some(mode), "localhost", None, None).await;
        }
    }
    check(on, Some(Require), "localhost", None, Some(Unverified)).await;
    check(on, Some(VerifyCa), "127.0.0.1", Some(&ca), Some(Verified)).await;
    check(on, Some(VerifyCa), "localhost", Some(&wrong), None).await;
    check(on, Some(VerifyFull), "localhost", Some(&ca), Some(Verified)).await;
    check(on, Some(VerifyFull), "127.0.0.1", Some(&ca), None).await;
    for mode in [VerifyCa, VerifyFull] {
        check(expired, Some(mode), "localhost", Some(&ca), None).await;
    }
}

macro_rules! test_matrix {
    ($name:ident, $prefix:literal, $kind:ident) => {
        #[tokio::test]
        #[ignore = "専用TLSテストDBとCAが必要"]
        async fn $name() {
            matrix($prefix, DbKind::$kind).await;
        }
    };
}

test_matrix!(postgres_tls, "PG", Postgres);
test_matrix!(mysql_tls, "MY", Mysql);
test_matrix!(mariadb_tls, "MARIA", Mysql);
test_matrix!(mssql_tls, "MS", Mssql);
