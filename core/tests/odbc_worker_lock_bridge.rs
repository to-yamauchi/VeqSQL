#![cfg(all(windows, feature = "odbc-worker-experimental"))]
//! A caller must hold a write lock on the dedicated Access test row.
use safesql_core::experimental_odbc_session::{
    ControlOutcome, ExperimentalWorkerSession, TransactionOperation,
};
use std::{path::Path, time::Duration};

#[test]
#[ignore = "専用Accessファイルの別接続による行ロックと試作ワーカーが必要"]
fn forced_termination_during_locked_update_keeps_outcome_unknown() {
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
    if std::env::var("SAFESQL_TEST_TRANSACTIONAL").as_deref() == Ok("1") {
        session
            .start_transaction(TransactionOperation::Begin)
            .unwrap();
        while session.poll_transaction(Duration::from_secs(20)).unwrap()
            != Some(ControlOutcome::Applied)
        {}
        assert!(session.in_transaction());
    }
    let stop = session
        .start_sql(
            "locked-update",
            "UPDATE items SET value_col=3 WHERE id=1",
            &[],
            false,
        )
        .unwrap();
    assert!(session.poll_sql(Duration::from_secs(20)).unwrap().is_none());
    assert!(stop.request().unwrap());
    assert!(session.poll_sql(Duration::from_secs(20)).unwrap().is_none());
    assert!(session
        .poll_sql(Duration::from_millis(1200))
        .unwrap()
        .is_none());
    assert!(session.is_busy());
    assert_eq!(session.force_terminate().unwrap(), ControlOutcome::Unknown);
    assert!(session.state_uncertain());
    assert!(!stop.request().unwrap());
    assert!(session.start_sql("after", "SELECT 1", &[], true).is_err());
    assert!(session.poll_sql(Duration::from_millis(1)).is_err());
}
