//! 大規模スキーマでの補完時間を測る。
//! `cargo run --release -p safesql-core --example completion_benchmark`
use safesql_core::{complete, Schema};
use std::{hint::black_box, time::Instant};

fn main() {
    let schema = Schema {
        tables: (0..5_000)
            .map(|t| {
                (
                    format!("table_{t:05}"),
                    (0..20).map(|c| format!("column_{t:05}_{c:02}")).collect(),
                )
            })
            .collect(),
    };
    let duplicated = Schema {
        tables: (0..5_000)
            .map(|t| {
                (
                    format!("table_{t:05}"),
                    (0..20).map(|c| format!("column_{c:02}")).collect(),
                )
            })
            .collect(),
    };
    let mut reversed = schema.clone();
    reversed.tables.reverse();
    for (_, columns) in &mut reversed.tables {
        columns.reverse();
    }
    let japanese = Schema {
        tables: (0..5_000)
            .rev()
            .map(|t| {
                (
                    format!("表_{t:05}"),
                    (0..20).rev().map(|c| format!("列_{t:05}_{c:02}")).collect(),
                )
            })
            .collect(),
    };
    for (label, sql, data) in [
        ("テーブル", "SELECT * FROM table_04", &schema),
        ("異なる列", "SELECT column_ FROM table_00001", &schema),
        ("重複する列", "SELECT column_ FROM table_00001", &duplicated),
        ("逆順の列", "SELECT column_ FROM table_00001", &reversed),
        ("日本語逆順", "SELECT 列_ FROM 表_00001", &japanese),
    ] {
        let byte_cursor = sql.find(" FROM ").unwrap_or(sql.len());
        let cursor = sql[..byte_cursor].chars().count();
        let cursor = if sql.starts_with("SELECT *") {
            sql.chars().count()
        } else {
            cursor
        };
        let mut times = Vec::new();
        for _ in 0..20 {
            let start = Instant::now();
            let result = complete::complete(black_box(sql), cursor, black_box(data));
            times.push(start.elapsed());
            assert!(!result.is_empty() && result.len() <= 50);
            black_box(result);
        }
        times.sort();
        println!(
            "{label}: 中央値 {:.3}ms、最大 {:.3}ms",
            times[10].as_secs_f64() * 1000.0,
            times[19].as_secs_f64() * 1000.0
        );
    }
}
