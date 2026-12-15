#![cfg(feature = "sqlite")]
use safesql_core::{ConnConfig, Session};
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

#[tokio::test]
async fn ordinary_selects_show_which_ones_trigger_unverified_review() {
    let cfg: ConnConfig = serde_json::from_value(serde_json::json!({"id":"audit","name":"audit","kind":"sqlite","database":":memory:","read_only":false})).unwrap();
    let mut session = Session::open(cfg).await.unwrap();
    for result in session.run_script("CREATE TABLE audit_keywords(merge INTEGER); INSERT INTO audit_keywords VALUES(1)", &[]).await { result.unwrap(); }
    let calls = Arc::new(AtomicUsize::new(0));
    for (sql, expected) in [("SELECT REPLACE('a-b','-','')", 0), ("SELECT COALESCE(NULL, 1)", 0), ("SELECT 1 AS merge", 0), ("SELECT merge FROM audit_keywords", 0), ("SELECT audit_keywords.merge FROM audit_keywords", 0)] {
        calls.store(0, Ordering::SeqCst);
        let seen = calls.clone();
        let mut approve = move |_preview| {
            seen.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { true }) as std::pin::Pin<Box<dyn std::future::Future<Output=bool> + Send>>
        };
        let result = session.run_script_with_write_review(sql, &[], None, &mut approve).await;
        assert!(result[0].is_ok(), "{sql}: {:?}", result[0]);
        assert_eq!(calls.load(Ordering::SeqCst), expected, "{sql}");
    }
}

#[tokio::test]
async fn readonly_select_replace_executes_without_review() {
    let cfg: ConnConfig = serde_json::from_value(serde_json::json!({"id":"audit-ro","name":"audit-ro","kind":"sqlite","database":":memory:","read_only":true})).unwrap();
    let mut session = Session::open(cfg).await.unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let mut approve = move |_preview| {
        seen.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { true }) as std::pin::Pin<Box<dyn std::future::Future<Output=bool> + Send>>
    };
    let result = session.run_script_with_write_review("SELECT REPLACE('a-b','-','')", &[], None, &mut approve).await;
    assert!(result[0].is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn delete_review_count_does_not_include_cascaded_rows() {
    let cfg: ConnConfig = serde_json::from_value(serde_json::json!({"id":"audit","name":"audit","kind":"sqlite","database":":memory:","read_only":false})).unwrap();
    let mut session = Session::open(cfg).await.unwrap();
    for result in session.run_script("CREATE TABLE p(id INTEGER PRIMARY KEY); CREATE TABLE c(id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES p(id) ON DELETE CASCADE); INSERT INTO p VALUES(1); INSERT INTO c VALUES(10,1),(11,1)", &[]).await { result.unwrap(); }
    let rows = Arc::new(AtomicUsize::new(usize::MAX));
    let seen = rows.clone();
    let mut approve = move |preview: safesql_core::write_review::Preview| {
        seen.store(preview.rows.unwrap(), Ordering::SeqCst);
        Box::pin(async { true }) as std::pin::Pin<Box<dyn std::future::Future<Output=bool> + Send>>
    };
    let result = session.run_script_with_write_review("DELETE FROM p WHERE id=1", &[], None, &mut approve).await;
    assert!(result[0].is_ok(), "{:?}", result[0]);
    assert_eq!(rows.load(Ordering::SeqCst), 1);
    let result = session.run_script("SELECT COUNT(*) FROM c", &[]).await.remove(0).unwrap();
    assert_eq!(result.rows[0][0], safesql_core::Value::Int(0));
    session.rollback().await.unwrap();
    let result = session.run_script("SELECT COUNT(*) FROM c", &[]).await.remove(0).unwrap();
    assert_eq!(result.rows[0][0], safesql_core::Value::Int(2));
}
