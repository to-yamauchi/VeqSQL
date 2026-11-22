//! Diagnostic only: run against a dedicated Access file supplied by the test script.
#[cfg(all(windows, feature = "odbc"))]
#[tokio::main(flavor = "current_thread")]
async fn main() {
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::Instant,
    };
    let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").expect("dedicated Access file required");
    let env = odbc_api::environment().expect("ODBC environment");
    let conn = env
        .connect_with_connection_string(
            &format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"),
            odbc_api::ConnectionOptions::default(),
        )
        .expect("dedicated Access connection");
    let calls = AtomicUsize::new(0);
    let now = Instant::now();
    let result = conn
        .execute_polling(
            "SELECT COUNT(*) FROM items AS a, items AS b, items AS c, items AS d, items AS e",
            (),
            || {
                calls.fetch_add(1, Ordering::Relaxed);
                async { tokio::task::yield_now().await }
            },
        )
        .await;
    let outcome = match result {
        Ok(Some(_)) => "cursor_returned".to_owned(),
        Ok(None) => "no_cursor".to_owned(),
        Err(odbc_api::Error::Diagnostics { record, .. }) => {
            format!("odbc_error:{}", record.state.as_str())
        }
        Err(_) => "other_error".to_owned(),
    };
    println!(
        "outcome={outcome};elapsed_ms={};poll_waits={}",
        now.elapsed().as_millis(),
        calls.load(Ordering::Relaxed)
    );
}

#[cfg(not(all(windows, feature = "odbc")))]
fn main() {
    eprintln!("Windows and odbc feature required");
}
