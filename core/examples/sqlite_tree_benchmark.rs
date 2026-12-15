//! SQLiteツリーの1万テーブル展開を測定する。
//!
//! `cargo run -p safesql-core --example sqlite_tree_benchmark` で実行する。
use safesql_core::{ConnConfig, DbKind, Session};
use std::time::{Duration, Instant};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = ConnConfig {
        id: "benchmark".into(),
        name: "benchmark".into(),
        kind: DbKind::Sqlite,
        host: String::new(),
        port: None,
        database: ":memory:".into(),
        user: String::new(),
        odbc_conn_str: String::new(),
        read_only: false,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
    };
    let mut session = Session::open(config).await?;
    let script: String = (0..10_000)
        .map(|i| format!("CREATE TABLE table_{i:05} (id INTEGER);\n"))
        .collect();
    let prepared = session.run_script(&script, &[]).await;
    if prepared.len() != 10_000 {
        return Err(format!("準備SQLが途中で停止しました: {}文", prepared.len()).into());
    }
    for result in prepared {
        result?;
    }

    let started = Instant::now();
    let nodes = session
        .list_children(&["db:main".into(), "folder:tables".into()])
        .await?;
    let elapsed = started.elapsed();
    println!(
        "テーブル数: {}, 取得時間: {:.3}秒",
        nodes.len(),
        elapsed.as_secs_f64()
    );
    if nodes.len() != 10_000 || elapsed >= Duration::from_secs(3) {
        return Err("ツリー展開の受け入れ条件を満たしていません".into());
    }
    Ok(())
}
