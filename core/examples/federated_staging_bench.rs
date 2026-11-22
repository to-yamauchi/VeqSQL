//! 専用メモリ上で取込の時間と行数・合計値を測る。業務DBを使わない。
use safesql_core::federated::{StagedValue, Staging};
use std::time::Instant;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    for run in 0..3 {
        let mut stage = Staging::new(20_000, 64 * 1024 * 1024).await?;
        stage.add_source("benchmark").await?;
        let columns: Vec<_> = (0..8).map(|i| format!("column_{i}")).collect();
        stage.add_table("benchmark", "sample", &columns).await?;
        let started = Instant::now();
        for i in 0..10_000_i64 {
            let row: Vec<_> = (0..8).map(|n| StagedValue::Int(i + n)).collect();
            stage.push_row("benchmark", "sample", &row).await?;
        }
        stage.seal_table("benchmark", "sample")?;
        let mut conn = stage.finish()?;
        let elapsed = started.elapsed();
        let (count, sum): (i64, i64) =
            sqlx::query_as("SELECT COUNT(*), SUM(column_0) FROM benchmark.sample")
                .fetch_one(&mut conn)
                .await?;
        assert_eq!((count, sum), (10_000, 49_995_000));
        println!("run={run} rows={count} elapsed_ms={}", elapsed.as_millis());
    }
    Ok(())
}
