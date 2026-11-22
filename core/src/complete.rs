//! SQL補完。
//!
//! 現在の文の文脈とスキーマから候補を生成する。

use crate::types::Schema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub label: String,
    pub kind: CandidateKind,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CandidateKind {
    Keyword,
    Table,
    Column,
}

const KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "WHERE", "AND", "OR", "NOT", "IN", "IS", "NULL", "LIKE", "BETWEEN", "JOIN",
    "LEFT", "RIGHT", "INNER", "OUTER", "FULL", "CROSS", "ON", "AS", "GROUP BY", "ORDER BY",
    "HAVING", "LIMIT", "OFFSET", "TOP", "DISTINCT", "UNION", "ALL", "INSERT", "INTO", "VALUES",
    "UPDATE", "SET", "DELETE", "CREATE", "ALTER", "DROP", "TABLE", "VIEW", "INDEX", "BEGIN",
    "COMMIT", "ROLLBACK", "CASE", "WHEN", "THEN", "ELSE", "END", "EXISTS", "ASC", "DESC", "WITH",
    "COUNT", "SUM", "AVG", "MIN", "MAX",
];
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$' || !c.is_ascii()
}
fn matches_prefix(s: &str, prefix: &str) -> bool {
    s.to_lowercase().starts_with(&prefix.to_lowercase())
}

fn folded_name(name: &str) -> std::borrow::Cow<'_, str> {
    let unchanged = if name.is_ascii() {
        !name.bytes().any(|c| c.is_ascii_uppercase())
    } else {
        name.chars().all(|c| {
            (c.is_ascii() && !c.is_ascii_uppercase())
                || matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}')
        })
    };
    if unchanged {
        std::borrow::Cow::Borrowed(name)
    } else {
        std::borrow::Cow::Owned(name.to_lowercase())
    }
}

/// 上位候補の入れ替えが多いとき、部分選択により更新回数を抑える。
fn select_columns<'a>(
    schema: &'a Schema,
    referenced: &[&str],
    preferred: bool,
    prefix: &str,
    excluded: &std::collections::HashSet<String>,
    limit: usize,
) -> Vec<&'a str> {
    let mut candidates = Vec::new();
    for (table, columns) in &schema.tables {
        if referenced.contains(&table.as_str()) != preferred {
            continue;
        }
        for column in columns {
            let folded = folded_name(column);
            if folded.starts_with(prefix) {
                candidates.push((folded, candidates.len(), column.as_str()));
            }
        }
    }
    let compare = |a: &(std::borrow::Cow<'_, str>, usize, &str),
                   b: &(std::borrow::Cow<'_, str>, usize, &str)| {
        a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1))
    };
    let mut take = limit.min(candidates.len());
    while take > 0 {
        if take < candidates.len() {
            candidates.select_nth_unstable_by(take, compare);
        }
        candidates[..take].sort_unstable_by(compare);
        let mut seen = excluded.clone();
        let mut result = Vec::with_capacity(limit);
        for (_, _, label) in &candidates[..take] {
            if seen.insert(label.to_ascii_lowercase()) {
                result.push(*label);
                if result.len() == limit {
                    return result;
                }
            }
        }
        if take == candidates.len() {
            return result;
        }
        take = take.saturating_mul(2).min(candidates.len());
    }
    Vec::new()
}
fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            while let Some(x) = chars.next() {
                if x == '\'' {
                    if chars.peek() == Some(&'\'') {
                        chars.next();
                    } else {
                        break;
                    }
                } else if x == '\\' {
                    chars.next();
                }
            }
        } else if c == '-' && chars.peek() == Some(&'-') {
            chars.next();
            for x in chars.by_ref() {
                if x == '\n' {
                    break;
                }
            }
        } else if c == '#' {
            for x in chars.by_ref() {
                if x == '\n' {
                    break;
                }
            }
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            while let Some(x) = chars.next() {
                if x == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
        } else if word(c) || c == '"' || c == '`' || c == '[' {
            let mut t = String::new();
            let mut part = Some(c);
            while let Some(ch) = part.take() {
                if ch == '"' || ch == '`' || ch == '[' {
                    let end = if ch == '[' { ']' } else { ch };
                    while let Some(x) = chars.next() {
                        if x == end {
                            if chars.peek() == Some(&end) {
                                chars.next();
                                t.push(end);
                            } else {
                                break;
                            }
                        } else {
                            t.push(x);
                        }
                    }
                } else {
                    t.push(ch);
                    while chars.peek().is_some_and(|c| word(*c)) {
                        if let Some(x) = chars.next() {
                            t.push(x);
                        }
                    }
                }
                if chars.peek() == Some(&'.') {
                    chars.next();
                    t.push('.');
                    part = chars.next_if(|x| word(*x) || *x == '"' || *x == '`' || *x == '[');
                }
            }
            out.push(t);
        } else if c == ',' {
            out.push(",".into());
        }
    }
    out
}
/// `cursor` はUnicode文字数として扱う。
pub fn complete(sql: &str, cursor: usize, schema: &Schema) -> Vec<Candidate> {
    let byte = sql
        .char_indices()
        .nth(cursor)
        .map(|(i, _)| i)
        .unwrap_or(sql.len());
    let before = &sql[..byte];
    // 番兵がマスクされる場合は文字列またはコメントの内部。
    if !crate::sqlutil::mask(&format!("{before}Z")).ends_with('Z') {
        return vec![];
    }
    // マスクは文字数を維持するため、セミコロンの文字位置を元のSQLに戻せる。
    let masked = crate::sqlutil::mask_keep_len(sql);
    let masked_chars: Vec<char> = masked.chars().collect();
    let cursor_chars = before.chars().count();
    let start_chars = masked_chars
        .iter()
        .take(cursor_chars)
        .rposition(|c| *c == ';')
        .map_or(0, |i| i + 1);
    let end_chars = masked_chars
        .iter()
        .enumerate()
        .skip(cursor_chars)
        .find(|(_, c)| **c == ';')
        .map_or(masked_chars.len(), |(i, _)| i);
    let byte_at = |n| sql.char_indices().nth(n).map_or(sql.len(), |(i, _)| i);
    let current = &sql[byte_at(start_chars)..byte_at(end_chars)];
    let prefix: String = before
        .chars()
        .rev()
        .take_while(|c| word(*c))
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let head = &before[byte_at(start_chars)..before.len().saturating_sub(prefix.len())];
    let qualified = head.ends_with('.');
    let qualifier = if qualified {
        tokens(&head[..head.len() - 1]).pop().unwrap_or_default()
    } else {
        String::new()
    };
    let ts = tokens(current);
    let mut refs: Vec<(&str, &str)> = Vec::new();
    let mut from_list = false;
    for (i, t) in ts.iter().enumerate() {
        if [
            "WHERE", "ON", "GROUP", "ORDER", "HAVING", "LIMIT", "SET", "VALUES", "UNION",
        ]
        .iter()
        .any(|k| t.eq_ignore_ascii_case(k))
        {
            from_list = false;
        }
        if t.eq_ignore_ascii_case("FROM") {
            from_list = true;
        }
        if ["FROM", "JOIN", "UPDATE", "INTO"]
            .iter()
            .any(|k| t.eq_ignore_ascii_case(k))
            || (from_list && t == ",")
        {
            if let Some(table) = ts.get(i + 1) {
                let alias = ts
                    .get(i + 2)
                    .filter(|x| x.eq_ignore_ascii_case("AS"))
                    .and_then(|_| ts.get(i + 3))
                    .or_else(|| ts.get(i + 2))
                    .filter(|x| !KEYWORDS.iter().any(|k| k.eq_ignore_ascii_case(x)) && *x != ",")
                    .map(String::as_str)
                    .unwrap_or(table);
                refs.push((table, alias));
            }
        }
    }
    let resolve = |name: &str| {
        schema
            .tables
            .iter()
            .find(|(table, _)| table.eq_ignore_ascii_case(name))
            .or_else(|| {
                schema.tables.iter().find(|(table, _)| {
                    table
                        .rsplit('.')
                        .next()
                        .zip(name.rsplit('.').next())
                        .is_some_and(|(last, wanted)| last.eq_ignore_ascii_case(wanted))
                })
            })
    };
    let mut out = Vec::new();
    if qualified {
        let target = refs
            .iter()
            .find(|(table, alias)| {
                alias.eq_ignore_ascii_case(&qualifier) || table.eq_ignore_ascii_case(&qualifier)
            })
            .map(|(t, _)| *t)
            .unwrap_or(&qualifier);
        if let Some((_, cols)) = resolve(target) {
            for col in cols {
                if matches_prefix(col, &prefix) {
                    out.push(Candidate {
                        label: col.clone(),
                        kind: CandidateKind::Column,
                    });
                }
            }
        }
        out.truncate(50);
        return out;
    }
    let prior = tokens(head);
    let last = prior.last().map(String::as_str).unwrap_or("");
    let table_context = ["FROM", "JOIN", "INTO", "UPDATE", "TABLE"]
        .iter()
        .any(|k| last.eq_ignore_ascii_case(k))
        || (last == ","
            && prior
                .iter()
                .rev()
                .find(|t| {
                    [
                        "FROM", "WHERE", "SELECT", "ON", "SET", "BY", "HAVING", "VALUES",
                    ]
                    .iter()
                    .any(|k| t.eq_ignore_ascii_case(k))
                })
                .is_some_and(|t| t.eq_ignore_ascii_case("FROM")));
    let column_context = ["SELECT", "WHERE", "ON", "AND", "OR", "HAVING", "BY", "SET"]
        .iter()
        .any(|k| last.eq_ignore_ascii_case(k))
        || head
            .trim_end()
            .ends_with(['=', '<', '>', '+', '-', '*', '/']);
    let mut add = |label: &str, kind: CandidateKind| {
        if out.len() < 50
            && matches_prefix(label, &prefix)
            && !out
                .iter()
                .any(|c: &Candidate| c.kind == kind && c.label.eq_ignore_ascii_case(label))
        {
            out.push(Candidate {
                label: label.into(),
                kind,
            });
        }
    };
    if table_context {
        let mut names: Vec<_> = schema.tables.iter().map(|(t, _)| t.as_str()).collect();
        names.sort_by_key(|s| s.to_lowercase());
        for name in names {
            add(name, CandidateKind::Table);
        }
    } else if column_context {
        let prefix_lower = prefix.to_lowercase();
        let referenced: Vec<&str> = refs
            .iter()
            .filter_map(|(table, _)| resolve(table).map(|(name, _)| name.as_str()))
            .collect();
        let mut selected: Vec<&str> = Vec::new();
        let mut seen = std::collections::HashSet::<String>::new();
        // 参照済みテーブルを先に扱い、それぞれ上位50件だけを保持する。
        for preferred in [true, false] {
            let limit = 50 - selected.len();
            if limit == 0 {
                break;
            }
            let mut best = std::collections::BTreeMap::new();
            let mut order = 0usize;
            let previously_seen = seen.clone();
            let mut changes = 0usize;
            let mut use_selection = false;
            'tables: for (name, columns) in &schema.tables {
                if referenced.contains(&name.as_str()) != preferred {
                    continue;
                }
                for c in columns {
                    let folded = folded_name(c);
                    if !folded.starts_with(&prefix_lower) {
                        continue;
                    }
                    order += 1;
                    if best.len() == limit
                        && best
                            .last_key_value()
                            .is_some_and(|(last, _): (&(String, usize), _)| {
                                folded.as_ref() >= last.0.as_str()
                            })
                    {
                        continue;
                    }
                    let identity = if c.is_ascii() {
                        std::borrow::Cow::Borrowed(folded.as_ref())
                    } else {
                        std::borrow::Cow::Owned(c.to_ascii_lowercase())
                    };
                    if seen.contains(identity.as_ref()) {
                        continue;
                    }
                    seen.insert(identity.into_owned());
                    best.insert((folded.into_owned(), order), c.as_str());
                    changes += 1;
                    if changes > 256 {
                        use_selection = true;
                        break 'tables;
                    }
                    if best.len() > limit {
                        if let Some((_, removed)) = best.pop_last() {
                            seen.remove(&removed.to_ascii_lowercase());
                        }
                    }
                }
            }
            if use_selection {
                seen = previously_seen;
                let chosen =
                    select_columns(schema, &referenced, preferred, &prefix_lower, &seen, limit);
                for label in chosen {
                    seen.insert(label.to_ascii_lowercase());
                    selected.push(label);
                }
            } else {
                selected.extend(best.into_values());
            }
        }
        for c in selected {
            add(c, CandidateKind::Column);
        }
        for k in KEYWORDS {
            add(k, CandidateKind::Keyword);
        }
    } else {
        for k in KEYWORDS {
            add(k, CandidateKind::Keyword);
        }
        let mut names: Vec<_> = schema.tables.iter().map(|(t, _)| t.as_str()).collect();
        names.sort_by_key(|s| s.to_lowercase());
        for n in names {
            add(n, CandidateKind::Table);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn schema() -> Schema {
        Schema {
            tables: vec![
                (
                    "customers".into(),
                    vec!["id".into(), "name".into(), "email".into()],
                ),
                (
                    "orders".into(),
                    vec!["id".into(), "customer_id".into(), "total".into()],
                ),
            ],
        }
    }
    fn candidates(input: &str) -> Vec<Candidate> {
        let pos = input.find('|').unwrap();
        let cursor = input[..pos].chars().count();
        complete(&input.replace('|', ""), cursor, &schema())
    }
    #[test]
    fn acceptance() {
        for (input, first) in [
            ("sel|", "SELECT"),
            ("SELECT * FROM cu|", "customers"),
            ("SELECT * FROM customers WHERE na|", "name"),
            ("select 1; select * from cu|", "customers"),
        ] {
            assert_eq!(
                candidates(input).first().map(|c| c.label.as_str()),
                Some(first),
                "{input}"
            );
        }
        for input in [
            "SELECT c.| FROM customers c",
            "SELECT '日本語', c.| FROM customers c",
        ] {
            assert_eq!(
                candidates(input)
                    .iter()
                    .map(|c| c.label.as_str())
                    .collect::<Vec<_>>(),
                ["id", "name", "email"]
            );
        }
        assert_eq!(
            candidates("SELECT * FROM customers c JOIN orders o ON o.|")
                .iter()
                .map(|c| c.label.as_str())
                .collect::<Vec<_>>(),
            ["id", "customer_id", "total"]
        );
        for input in ["SELECT 'cu|'", "-- cu|", "SELECT x.| FROM customers c"] {
            assert!(candidates(input).is_empty(), "{input}");
        }
        assert!(candidates("|").len() <= 50);
    }

    #[test]
    fn previous_statements_and_comments_do_not_change_context() {
        assert_eq!(candidates("select * from orders; sel|")[0].label, "SELECT");
        assert_eq!(
            candidates("select * from orders; select na| from customers")[0].label,
            "name"
        );
        let cols = candidates("select c.| from customers c -- join orders c\n");
        assert_eq!(
            cols.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
            ["id", "name", "email"]
        );
        let cols = candidates("select c.|, 'from orders c' from customers c");
        assert_eq!(
            cols.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
            ["id", "name", "email"]
        );
    }

    #[test]
    fn quoted_and_schema_qualified_table_aliases_resolve() {
        for input in [
            "select c.| from \"customers\" as c",
            "select c.| from `customers` c",
            "select c.| from [customers] c",
            "select c.| from \"public\".\"customers\" c",
            "select \"c\".| from customers c",
        ] {
            let cols = candidates(input);
            assert_eq!(
                cols.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
                ["id", "name", "email"],
                "{input}"
            );
        }
        let cols = candidates("select o.| from customers c, orders o");
        assert_eq!(
            cols.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
            ["id", "customer_id", "total"]
        );
    }

    #[test]
    fn column_limit_keeps_priority_order_and_case_insensitive_duplicates() {
        let mut columns: Vec<String> = (0..100).rev().map(|n| format!("col_{n:03}")).collect();
        columns.push("COL_001".into());
        let schema = Schema {
            tables: vec![
                ("other".into(), columns),
                ("preferred".into(), vec!["col_z".into(), "col_001".into()]),
            ],
        };
        let sql = "SELECT col_ FROM preferred";
        let candidates = complete(sql, "SELECT col_".chars().count(), &schema);
        let labels: Vec<&str> = candidates.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels.len(), 50);
        assert_eq!(&labels[..3], &["col_001", "col_z", "col_000"]);
        assert_eq!(
            labels
                .iter()
                .filter(|s| s.eq_ignore_ascii_case("col_001"))
                .count(),
            1
        );
        assert_eq!(labels.last(), Some(&"col_048"));
    }

    #[test]
    fn reverse_order_fallback_returns_same_first_unique_columns() {
        let mut columns: Vec<String> = (0..1_000).rev().map(|n| format!("col_{n:04}")).collect();
        columns.extend((0..100).rev().map(|n| format!("COL_{n:04}")));
        let schema = Schema {
            tables: vec![("other".into(), columns)],
        };
        let sql = "SELECT col_";
        let result = complete(sql, sql.chars().count(), &schema);
        let actual: Vec<_> = result
            .iter()
            .map(|candidate| candidate.label.to_ascii_lowercase())
            .collect();
        let expected: Vec<_> = (0..50).map(|n| format!("col_{n:04}")).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn folded_names_match_unicode_lowercase() {
        for name in [
            "列_日本語",
            "col_name",
            "COL_Name",
            "İstanbul",
            "ǅ_表",
            "表😀",
        ] {
            assert_eq!(folded_name(name), name.to_lowercase(), "{name}");
        }
    }
}
