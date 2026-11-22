//! CREATE TABLEから列の宣言型を取り出す補助。曖昧な場合はSQLiteの値を使う。
use std::collections::HashMap;

#[derive(Debug)]
struct Token<'a> {
    text: &'a str,
    start: usize,
    end: usize,
    depth: usize,
    quoted: bool,
}

fn tokens(sql: &str) -> Option<Vec<Token<'_>>> {
    let bytes = sql.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut depth = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if bytes.get(i..i + 2) == Some(b"--") {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes.get(i..i + 2) == Some(b"/*") {
            i += 2;
            while i + 1 < bytes.len() && &bytes[i..i + 2] != b"*/" {
                i += 1;
            }
            if i + 1 >= bytes.len() {
                return None;
            }
            i += 2;
            continue;
        }
        let start = i;
        let quoted = matches!(b, b'\'' | b'"' | b'`' | b'[');
        if quoted {
            let close = if b == b'[' { b']' } else { b };
            i += 1;
            let mut closed = false;
            while i < bytes.len() {
                if bytes[i] == close {
                    if close != b']' && bytes.get(i + 1) == Some(&close) {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return None;
            }
        } else if b == b'(' {
            i += 1;
            out.push(Token {
                text: &sql[start..i],
                start,
                end: i,
                depth,
                quoted: false,
            });
            depth += 1;
            continue;
        } else if b == b')' {
            depth = depth.checked_sub(1)?;
            i += 1;
        } else if b == b',' || b == b';' {
            i += 1;
        } else {
            i += 1;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(
                    bytes[i],
                    b'(' | b')' | b',' | b';' | b'\'' | b'"' | b'`' | b'['
                )
                && bytes.get(i..i + 2) != Some(b"--")
                && bytes.get(i..i + 2) != Some(b"/*")
            {
                i += 1;
            }
        }
        out.push(Token {
            text: &sql[start..i],
            start,
            end: i,
            depth,
            quoted,
        });
    }
    if depth != 0 {
        return None;
    }
    Some(out)
}

fn identifier(token: &Token<'_>) -> String {
    if !token.quoted {
        return token.text.to_owned();
    }
    let text = &token.text[1..token.text.len() - 1];
    match token.text.as_bytes()[0] {
        b'"' => text.replace("\"\"", "\""),
        b'`' => text.replace("``", "`"),
        b'\'' => text.replace("''", "'"),
        _ => text.to_owned(),
    }
}

/// 通常のCREATE TABLEから列の照合順序を得る。解析できない定義はNone。
pub(super) fn declared_collations(sql: &str) -> Option<HashMap<String, String>> {
    let tokens = tokens(sql)?;
    if !tokens.first()?.text.eq_ignore_ascii_case("CREATE")
        || !tokens.get(1)?.text.eq_ignore_ascii_case("TABLE")
    {
        return None;
    }
    let open = tokens.iter().position(|t| t.text == "(" && t.depth == 0)?;
    let mut result = HashMap::new();
    let mut start = open + 1;
    let mut closed = false;
    for end in (open + 1)..tokens.len() {
        if !((tokens[end].text == "," && tokens[end].depth == 1)
            || (tokens[end].text == ")" && tokens[end].depth == 0))
        {
            continue;
        }
        let parts = &tokens[start..end];
        start = end + 1;
        if tokens[end].text == ")" {
            closed = true;
        }
        if parts.is_empty() {
            return None;
        }
        let name = &parts[0];
        if !name.quoted
            && ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"]
                .iter()
                .any(|k| name.text.eq_ignore_ascii_case(k))
        {
            continue;
        }
        let mut collation = "BINARY".to_string();
        for (i, token) in parts.iter().enumerate().skip(1) {
            if !token.quoted && token.depth == 1 && token.text.eq_ignore_ascii_case("COLLATE") {
                let next = parts.get(i + 1)?;
                if next.depth != 1 || (!next.quoted && [",", "(", ")"].contains(&next.text)) {
                    return None;
                }
                collation = identifier(next);
            }
        }
        if result
            .insert(identifier(name).to_ascii_lowercase(), collation)
            .is_some()
        {
            return None;
        }
        if closed {
            break;
        }
    }
    if !closed {
        return None;
    }
    Some(result)
}

pub(super) fn declared_types(sql: &str) -> HashMap<String, String> {
    let Some(tokens) = tokens(sql) else {
        return HashMap::new();
    };
    let Some(open) = tokens.iter().position(|t| t.text == "(" && t.depth == 0) else {
        return HashMap::new();
    };
    let mut result = HashMap::new();
    let mut start = open + 1;
    for end in (open + 1)..tokens.len() {
        if !((tokens[end].text == "," && tokens[end].depth == 1)
            || (tokens[end].text == ")" && tokens[end].depth == 0))
        {
            continue;
        }
        let parts = &tokens[start..end];
        start = end + 1;
        if parts.len() < 2 {
            continue;
        }
        let name = &parts[0];
        if !name.quoted
            && ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"]
                .iter()
                .any(|k| name.text.eq_ignore_ascii_case(k))
        {
            continue;
        }
        let stop = parts
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, t)| {
                !t.quoted
                    && t.depth == 1
                    && [
                        "CONSTRAINT",
                        "PRIMARY",
                        "NOT",
                        "NULL",
                        "UNIQUE",
                        "CHECK",
                        "DEFAULT",
                        "COLLATE",
                        "REFERENCES",
                        "GENERATED",
                        "AS",
                    ]
                    .iter()
                    .any(|k| t.text.eq_ignore_ascii_case(k))
            })
            .map_or(parts.len(), |(i, _)| i);
        if stop > 1 {
            let ty = sql[parts[1].start..parts[stop - 1].end].trim();
            result.insert(identifier(name).to_ascii_lowercase(), ty.to_owned());
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handles_nested_expressions_comments_and_quoted_identifiers() {
        let sql = r#"CREATE TABLE "t" ("n,ame" text NOT NULL, [value] DeCiMaL(10,2) DEFAULT (round(1,2)), /* x,y */ `q``uote` INTEGER, CONSTRAINT pk PRIMARY KEY("n,ame"))"#;
        let types = declared_types(sql);
        assert_eq!(types.get("n,ame").map(String::as_str), Some("text"));
        assert_eq!(
            types.get("value").map(String::as_str),
            Some("DeCiMaL(10,2)")
        );
        assert_eq!(types.get("q`uote").map(String::as_str), Some("INTEGER"));
        assert_eq!(types.len(), 3);
    }

    #[test]
    fn malformed_or_non_table_declarations_fall_back() {
        for sql in [
            "CREATE TABLE t (name TEXT",
            "CREATE TABLE t (name 'TEXT)",
            "CREATE TABLE t (name TEXT /*",
            "CREATE TABLE t AS SELECT 1",
        ] {
            assert!(declared_types(sql).is_empty(), "{sql}");
        }
    }
}
