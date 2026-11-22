//! SELECT結果をユーザー指定のキーで照合する。
use crate::{Error, QueryResult, Result, Value};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

/// 行ごとに、反対側の対応行と変更されたセルを保持する。
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct ComparedRow {
    pub counterpart: Option<usize>,
    pub changed: Vec<bool>,
}

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Comparison {
    pub before: Vec<ComparedRow>,
    pub after: Vec<ComparedRow>,
}

fn invalid(message: &str) -> Error {
    Error::Export(message.into())
}

fn encode_key(row: &[Value], keys: &[usize]) -> Result<String> {
    let values: Vec<Cow<'_, Value>> = keys
        .iter()
        .map(|&column| match &row[column] {
            Value::Float(value) if *value == 0.0 => Cow::Owned(Value::Float(0.0)),
            value => Cow::Borrowed(value),
        })
        .collect();
    serde_json::to_string(&values).map_err(|_| invalid("比較キーを読み取れません"))
}

fn index(result: &QueryResult, keys: &[usize]) -> Result<HashMap<String, usize>> {
    let mut indexed = HashMap::new();
    for (i, row) in result.rows.iter().enumerate() {
        if row.len() != result.columns.len() {
            return Err(invalid("結果の列数と行の値の数が一致しません"));
        }
        for value in row {
            match value {
                Value::Bytes(_) => return Err(invalid("バイナリ値は内容を比較できません")),
                Value::Float(n) if !n.is_finite() => {
                    return Err(invalid("非有限数は比較できません"))
                }
                _ => (),
            }
        }
        let key = encode_key(row, keys)?;
        if indexed.insert(key, i).is_some() {
            return Err(invalid(
                "比較キーが重複しています。一意になる列を選択してください",
            ));
        }
    }
    Ok(indexed)
}

/// 列名と順序を一致させ、一意なキーにより行を照合する。
pub fn compare(before: &QueryResult, after: &QueryResult, keys: &[usize]) -> Result<Comparison> {
    if before
        .warnings
        .iter()
        .chain(&after.warnings)
        .any(|warning| warning == crate::types::ORACLE_WORKER_TEXT_WARNING)
    {
        return Err(invalid(crate::types::ORACLE_WORKER_TEXT_WARNING));
    }
    if before.columns.is_empty() || before.columns != after.columns {
        return Err(invalid("比較前後の列名または列順が一致しません"));
    }
    if before.truncated || after.truncated {
        return Err(invalid(
            "取得上限で打ち切られた結果は比較できません。実行結果の警告を確認してください",
        ));
    }
    let unique: HashSet<_> = keys.iter().copied().collect();
    if keys.is_empty()
        || unique.len() != keys.len()
        || keys.iter().any(|&i| i >= before.columns.len())
    {
        return Err(invalid("比較キー列を正しく選択してください"));
    }
    let before_index = index(before, keys)?;
    let after_index = index(after, keys)?;
    let rows = |this: &QueryResult, other: &QueryResult, lookup: &HashMap<String, usize>| {
        this.rows
            .iter()
            .map(|row| {
                let encoded = encode_key(row, keys).expect("検証済みの比較キー");
                let counterpart = lookup.get(&encoded).copied();
                let changed = match counterpart {
                    Some(i) => row
                        .iter()
                        .zip(&other.rows[i])
                        .map(|(a, b)| a != b)
                        .collect(),
                    None => vec![true; row.len()],
                };
                ComparedRow {
                    counterpart,
                    changed,
                }
            })
            .collect()
    };
    Ok(Comparison {
        before: rows(before, after, &after_index),
        after: rows(after, before, &before_index),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_zero_keys_match_and_cannot_be_duplicates() {
        let make = |values: Vec<Value>| QueryResult {
            columns: vec!["key".into()],
            rows: values.into_iter().map(|v| vec![v]).collect(),
            ..Default::default()
        };
        let before = make(vec![Value::Float(-0.0)]);
        let after = make(vec![Value::Float(0.0)]);
        assert_eq!(
            compare(&before, &after, &[0]).unwrap().before[0].counterpart,
            Some(0)
        );
        let duplicate = make(vec![Value::Float(-0.0), Value::Float(0.0)]);
        assert!(compare(&duplicate, &after, &[0]).is_err());
        let other = make(vec![Value::Float(1.0), Value::Int(0)]);
        assert!(compare(&other, &after, &[0])
            .unwrap()
            .before
            .iter()
            .all(|row| row.counterpart.is_none()));
    }

    #[test]
    fn rejects_oracle_worker_results_with_unverified_text() {
        let before = result(vec![vec![Value::Int(1), Value::Text("?".into())]]);
        let mut after = result(vec![vec![Value::Int(1), Value::Text("?".into())]]);
        assert!(compare(&before, &after, &[0]).is_ok());
        after
            .warnings
            .push(crate::types::ORACLE_WORKER_TEXT_WARNING.into());
        assert!(compare(&before, &after, &[0]).is_err());
        assert!(compare(&after, &before, &[0]).is_err());
    }

    fn result(rows: Vec<Vec<Value>>) -> QueryResult {
        QueryResult {
            columns: vec!["id".into(), "name".into()],
            rows,
            ..Default::default()
        }
    }
    fn row(id: i64, name: &str) -> Vec<Value> {
        vec![Value::Int(id), Value::Text(name.into())]
    }

    #[test]
    fn matches_reordered_rows_and_marks_changes_additions_and_deletions() {
        let a = result(vec![row(1, "old"), row(2, "same"), row(3, "deleted")]);
        let b = result(vec![row(2, "same"), row(1, "new"), row(4, "added")]);
        let result = compare(&a, &b, &[0]).unwrap();
        assert_eq!(
            result.before[0],
            ComparedRow {
                counterpart: Some(1),
                changed: vec![false, true]
            }
        );
        assert_eq!(result.before[1].changed, [false, false]);
        assert_eq!(
            result.before[2],
            ComparedRow {
                counterpart: None,
                changed: vec![true, true]
            }
        );
        assert_eq!(
            result.after[2],
            ComparedRow {
                counterpart: None,
                changed: vec![true, true]
            }
        );
    }

    #[test]
    fn rejects_ambiguous_or_incomplete_data() {
        let a = result(vec![row(1, "a"), row(1, "b")]);
        assert!(compare(&a, &a, &[0]).is_err());
        assert!(compare(&a, &a, &[]).is_err());
        let mut b = result(vec![row(1, "a")]);
        b.truncated = true;
        assert!(compare(&b, &b, &[0]).is_err());
        let c = result(vec![vec![Value::Int(1), Value::Bytes(3)]]);
        assert!(compare(&c, &c, &[0]).is_err());
    }
}
