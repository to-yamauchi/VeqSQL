//! Limited tnsnames.ora local alias resolution without process-wide environment changes.
use crate::error::{Error, Result};
use std::{io::Read, path::Path};

const MAX_TNS_BYTES: u64 = 1024 * 1024;
fn invalid(message: &str) -> Error {
    Error::Connect(format!("tnsnames.ora: {message}"))
}

pub(super) fn resolve_file(path: &str, alias: &str) -> Result<String> {
    let path = Path::new(path);
    if !path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("tnsnames.ora"))
    {
        return Err(invalid("tnsnames.oraを指定してください"));
    }
    let file = std::fs::File::open(path).map_err(|_| invalid("ファイルを開けません"))?;
    let mut bytes = Vec::new();
    file.take(MAX_TNS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid("ファイルを読めません"))?;
    if bytes.len() as u64 > MAX_TNS_BYTES {
        return Err(invalid("ファイルが1 MiBを超えています"));
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| invalid("UTF-8として読み取れません"))?
        .trim_start_matches('\u{feff}');
    resolve(text, alias)
}

fn resolve(text: &str, alias: &str) -> Result<String> {
    if alias.is_empty()
        || !alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(invalid("接続名が不正です"));
    }
    let mut clean = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut comment = false;
    for c in text.chars() {
        if comment {
            if c == '\n' {
                comment = false;
                clean.push('\n');
            }
            continue;
        }
        if let Some(q) = quote {
            clean.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
        } else if c == '#' {
            comment = true;
        } else {
            if c == '"' || c == '\'' {
                quote = Some(c);
            }
            clean.push(c);
        }
    }
    if quote.is_some() {
        return Err(invalid("引用符が閉じていません"));
    }
    let bytes = clean.as_bytes();
    let mut pos = 0;
    let mut found = None;
    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos == bytes.len() {
            break;
        }
        let start = pos;
        while pos < bytes.len() && bytes[pos] != b'=' {
            pos += 1;
        }
        if pos == bytes.len() {
            return Err(invalid("接続名の定義が不正です"));
        }
        let names = clean[start..pos].trim();
        pos += 1;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos == bytes.len() || bytes[pos] != b'(' {
            return Err(invalid("IFILE等の参照または非対応の定義があります"));
        }
        let descriptor_start = pos;
        let mut depth = 0usize;
        let mut quoted = None;
        let mut escaped = false;
        while pos < bytes.len() {
            let c = bytes[pos];
            pos += 1;
            if let Some(q) = quoted {
                if escaped {
                    escaped = false;
                } else if c == b'\\' {
                    escaped = true;
                } else if c == q {
                    quoted = None;
                }
            } else if c == b'"' || c == b'\'' {
                quoted = Some(c);
            } else if c == b'(' {
                depth += 1;
            } else if c == b')' {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| invalid("括弧が不正です"))?;
                if depth == 0 {
                    break;
                }
            }
        }
        if depth != 0 || quoted.is_some() {
            return Err(invalid("接続記述子の括弧または引用符が不正です"));
        }
        if names
            .split(',')
            .any(|name| name.trim().eq_ignore_ascii_case(alias))
        {
            if found.is_some() {
                return Err(invalid("同じ接続名が複数あります"));
            }
            found = Some(clean[descriptor_start..pos].to_string());
        }
    }
    found.ok_or_else(|| invalid("指定した接続名が見つかりません"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_aliases_nested_descriptors_and_comments() {
        let text = "# comment\nPROD, prod.example = (DESCRIPTION=(ADDRESS=(HOST=server))(CONNECT_DATA=(SERVICE_NAME=\"db#1\"))) # end\nOTHER=(DESCRIPTION=(ADDRESS=(HOST=x)))";
        assert_eq!(
            resolve(text, "prod.example").unwrap(),
            "(DESCRIPTION=(ADDRESS=(HOST=server))(CONNECT_DATA=(SERVICE_NAME=\"db#1\")))"
        );
        assert!(resolve(text, "absent").is_err());
    }
    #[test]
    fn refuses_invalid_or_ambiguous_input() {
        assert!(resolve("A=(DESCRIPTION=(HOST=x)", "A").is_err());
        assert!(resolve("A=(X=1)\nA=(X=2)", "A").is_err());
        assert!(resolve("IFILE=other.ora", "A").is_err());
        assert!(resolve("A=(X=1)", "A;PWD=x").is_err());
    }
}
