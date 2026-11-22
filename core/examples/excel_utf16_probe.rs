//! Dedicated Excel validation fixture; never uses a user's database or files.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use safesql_core::{QueryResult, Value};
    use std::io::Write;
    let path = std::env::args_os().nth(1).ok_or("missing fixture path")?;
    let boundary = format!("{}a", "😀".repeat(16_383));
    let oversized = format!("{boundary}b");
    let result = QueryResult {
        columns: vec!["value".into()],
        rows: vec![vec![Value::Text(boundary)], vec![Value::Text(oversized)]],
        ..Default::default()
    };
    let bytes = safesql_core::excel::to_xlsx_bytes(&[("😀".repeat(20), result)])?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(&bytes)?;
    Ok(())
}
