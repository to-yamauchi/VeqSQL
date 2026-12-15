//! Parser for the first, read-only subset of the macro language.
//!
//! Unsupported instructions are rejected. Parsing does not authorize or run a macro.

/// Decode only the byte snapshot that is authenticated by the registry.
/// UTF-8 takes precedence over Shift_JIS when both are valid; the approval UI
/// compares this result with the editor before permitting confirmation.
pub(crate) fn decode_source(bytes: &[u8]) -> Result<String, &'static str> {
    let utf16 = |body: &[u8], little: bool| -> Result<String, &'static str> {
        if !body.len().is_multiple_of(2) {
            return Err("Invalid macro encoding");
        }
        char::decode_utf16(body.chunks_exact(2).map(|b| {
            if little {
                u16::from_le_bytes([b[0], b[1]])
            } else {
                u16::from_be_bytes([b[0], b[1]])
            }
        }))
        .collect::<Result<String, _>>()
        .map_err(|_| "Invalid macro encoding")
    };
    if let Some(body) = bytes.strip_prefix(&[0xff, 0xfe]) {
        return utf16(body, true);
    }
    if let Some(body) = bytes.strip_prefix(&[0xfe, 0xff]) {
        return utf16(body, false);
    }
    if let Some(body) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return std::str::from_utf8(body)
            .map(str::to_owned)
            .map_err(|_| "Invalid macro encoding");
    }
    // A valid macro starts with an ASCII version line, possibly after blank
    // lines. This detects BOM-less UTF-16 without relying on locale settings.
    let prefix = &bytes[..bytes.len().min(16)];
    if prefix.len() >= 8 && prefix.len() % 2 == 0 {
        let pairs = prefix.chunks_exact(2);
        if pairs.clone().all(|p| p[1] == 0 && p[0].is_ascii()) {
            return utf16(bytes, true);
        }
        if pairs.clone().all(|p| p[0] == 0 && p[1].is_ascii()) {
            return utf16(bytes, false);
        }
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    encoding_rs::SHIFT_JIS
        .decode_without_bom_handling_and_without_replacement(bytes)
        .map(|text| text.into_owned())
        .ok_or("Invalid macro encoding")
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MacroDefinition {
    pub name: String,
    pub connection: String,
    pub queries: Vec<String>,
    /// Destination at the same index as each query; absent means preview only.
    pub destinations: Vec<Option<String>>,
    pub parameters: Vec<Vec<MacroParameter>>,
    /// Columns populated with the execution's UTC timestamp, per query.
    pub added_now_columns: Vec<Vec<String>>,
    pub steps: Vec<MacroStep>,
    pub error_log_path: Option<String>,
    pub os_commands: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) v2: Option<crate::macro_v2_language::Program>,
    #[serde(skip)]
    pub(crate) step_lines: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MacroStep {
    Query {
        index: usize,
    },
    ImportCsv {
        path: String,
        encoding: String,
        delimiter: char,
        headers: bool,
        types: Vec<String>,
        destination: String,
    },
    ImportExcel {
        path: String,
        sheet: String,
        range: String,
        headers: bool,
        types: Vec<String>,
        destination: String,
    },
    Compare {
        table: String,
        keys: Vec<String>,
    },
    IfDifferences {
        operator: ComparisonOperator,
        value: u64,
    },
    Else,
    EndIf,
    Log {
        message: String,
    },
    ExportExcel {
        path: String,
    },
    SaveArray {
        table: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum ComparisonOperator {
    Equal,
    NotEqual,
    Greater,
    Less,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MacroParameter {
    pub name: String,
    pub value: MacroValue,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum MacroValue {
    Text(String),
    Integer(i64),
    Date(String),
    Today,
    Now,
}

fn parameter(line: &str) -> Option<MacroParameter> {
    let (name, value) = line.strip_prefix("with ")?.split_once('=')?;
    let name = name.trim();
    if name.is_empty()
        || !name.bytes().next()?.is_ascii_alphabetic()
        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return None;
    }
    let value = value.trim();
    let value = if value == "today" {
        MacroValue::Today
    } else if value == "now" {
        MacroValue::Now
    } else if let Some(text) = value.strip_prefix("date ") {
        let date: String = serde_json::from_str(text).ok()?;
        chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").ok()?;
        MacroValue::Date(date)
    } else if value.starts_with('"') {
        MacroValue::Text(serde_json::from_str(value).ok()?)
    } else {
        MacroValue::Integer(value.parse().ok()?)
    };
    Some(MacroParameter {
        name: name.into(),
        value,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ParseError {
    pub line: usize,
    pub message: &'static str,
}

fn quoted(line: &str, prefix: &str) -> Option<String> {
    let value = line.strip_prefix(prefix)?.trim();
    let value = value.strip_prefix('"')?.strip_suffix('"')?;
    if value.is_empty() || value.chars().any(|c| c.is_control() || c == '"') {
        return None;
    }
    Some(value.to_owned())
}

/// Replace comments with spaces without changing byte offsets or line numbers.
/// Only double-quoted macro strings can contain comment delimiters literally.
fn strip_comments(source: &str) -> Result<String, ParseError> {
    let input = source.as_bytes();
    // The header cannot be quoted. Discover the version while skipping only
    // leading whitespace/comments so v1 keeps its literal-backslash rules.
    let mut head = 0;
    loop {
        while input.get(head).is_some_and(u8::is_ascii_whitespace) {
            head += 1;
        }
        if input
            .get(head..head + 2)
            .is_some_and(|v| v == b"--" || v == b"//")
        {
            while input.get(head).is_some_and(|v| !matches!(v, b'\r' | b'\n')) {
                head += 1;
            }
        } else if input.get(head..head + 2) == Some(b"/*") {
            head += 2;
            while head < input.len() && input.get(head..head + 2) != Some(b"*/") {
                head += 1;
            }
            if head == input.len() {
                break;
            }
            head += 2;
        } else {
            break;
        }
    }
    let json_escapes = input
        .get(head..)
        .is_some_and(|v| v.starts_with(b"veqsql-macro 2"));
    let mut out = input.to_vec();
    let (mut i, mut line, mut quoted, mut escaped) = (0usize, 1usize, false, false);
    while i < input.len() {
        let ch = input[i];
        if ch == b'\n' {
            line += 1;
        }
        if quoted {
            if escaped {
                escaped = false;
            } else if json_escapes && ch == b'\\' {
                escaped = true;
            } else if ch == b'"' {
                quoted = false;
            }
            i += 1;
            continue;
        }
        if ch == b'"' {
            quoted = true;
            i += 1;
            continue;
        }
        let next = input.get(i + 1).copied();
        if (ch == b'-' && next == Some(b'-')) || (ch == b'/' && next == Some(b'/')) {
            while i < input.len() && !matches!(input[i], b'\r' | b'\n') {
                out[i] = b' ';
                i += 1;
            }
            continue;
        }
        if ch == b'/' && next == Some(b'*') {
            let start = line;
            out[i] = b' ';
            out[i + 1] = b' ';
            i += 2;
            let mut closed = false;
            while i < input.len() {
                if input[i] == b'*' && input.get(i + 1) == Some(&b'/') {
                    out[i] = b' ';
                    out[i + 1] = b' ';
                    i += 2;
                    closed = true;
                    break;
                }
                if input[i] == b'\n' {
                    line += 1;
                }
                if !matches!(input[i], b'\n' | b'\r') {
                    out[i] = b' ';
                }
                i += 1;
            }
            if !closed {
                return Err(ParseError {
                    line: start,
                    message: "unterminated comment",
                });
            }
            continue;
        }
        i += 1;
    }
    String::from_utf8(out).map_err(|_| ParseError {
        line: 1,
        message: "invalid macro encoding",
    })
}

/// Parse a small subset without accepting unknown commands or partial scripts.
pub fn parse(source: &str) -> Result<MacroDefinition, ParseError> {
    if source.len() > 1024 * 1024 {
        return Err(ParseError {
            line: 1,
            message: "macro too large",
        });
    }
    let cleaned = strip_comments(source)?;
    let source = cleaned.as_str();
    if source
        .lines()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|line| line.trim() == "veqsql-macro 2")
    {
        let program = crate::macro_v2_language::parse(source).map_err(|e| ParseError {
            line: e.line,
            message: e.message,
        })?;
        let n = program.queries.len();
        return Ok(MacroDefinition {
            name: program.name.clone(),
            connection: program.connection.clone(),
            queries: program.queries.clone(),
            destinations: vec![None; n],
            parameters: vec![Vec::new(); n],
            added_now_columns: vec![Vec::new(); n],
            steps: (0..n)
                .map(|index| MacroStep::Query { index })
                .chain(program.imports())
                .chain(
                    program
                        .exports()
                        .into_iter()
                        .map(|path| MacroStep::ExportExcel { path }),
                )
                .chain(
                    program
                        .saves()
                        .into_iter()
                        .map(|table| MacroStep::SaveArray { table }),
                )
                .collect(),
            error_log_path: program.error_log_path.clone(),
            os_commands: program.commands(),
            v2: Some(program),
            step_lines: Vec::new(),
        });
    }
    Err(ParseError {
        line: source.lines().position(|line| !line.trim().is_empty()).unwrap_or(0) + 1,
        message: "unsupported version; migrate legacy macros to version 2",
    })
}

// Used only to validate v2 import options, never to approve or run v1.
pub(crate) fn parse_legacy_import(source: &str) -> Result<MacroDefinition, ParseError> {
    if source.len() > 1024 * 1024 {
        return Err(ParseError {
            line: 1,
            message: "macro too large",
        });
    }
    let mut lines = source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .peekable();
    let (line, version) = lines.next().ok_or(ParseError {
        line: 1,
        message: "missing version",
    })?;
    if version.trim() != "veqsql-macro 1" {
        return Err(ParseError {
            line: line + 1,
            message: "unsupported version",
        });
    }
    let (line, name) = lines.next().ok_or(ParseError {
        line: 2,
        message: "missing macro name",
    })?;
    let name = quoted(name.trim(), "macro ").ok_or(ParseError {
        line: line + 1,
        message: "invalid macro name",
    })?;
    let (line, connection) = lines.next().ok_or(ParseError {
        line: 3,
        message: "missing connection",
    })?;
    let connection = quoted(connection.trim(), "use connection ").ok_or(ParseError {
        line: line + 1,
        message: "invalid connection",
    })?;
    let mut queries = Vec::new();
    let mut destinations: Vec<Option<String>> = Vec::new();
    let mut parameters: Vec<Vec<MacroParameter>> = Vec::new();
    let mut added_now_columns: Vec<Vec<String>> = Vec::new();
    let mut steps = Vec::new();
    let mut step_lines = Vec::new();
    let mut in_if = false;
    let mut in_else = false;
    let mut error_log_path = None;
    while let Some((line, instruction)) = lines.next() {
        let before = steps.len();
        if steps.len() >= 1000 {
            return Err(ParseError {
                line: line + 1,
                message: "too many instructions",
            });
        }
        if instruction.trim() == "on error" {
            let error = || ParseError {
                line: line + 1,
                message: "invalid error handler",
            };
            if in_if || steps.is_empty() {
                return Err(error());
            }
            let mut internal = false;
            let mut stop = false;
            let mut ended = false;
            for (n, entry) in lines.by_ref() {
                let entry = entry.trim();
                if entry == "end" {
                    ended = true;
                    break;
                }
                if stop {
                    return Err(ParseError {
                        line: n + 1,
                        message: "invalid error handler",
                    });
                }
                if entry == "log internal" && !internal {
                    internal = true;
                } else if let Some(path) = quoted(entry, "log file ") {
                    if error_log_path.is_some()
                        || crate::macro_external_log::validate_path(&path).is_err()
                    {
                        return Err(ParseError {
                            line: n + 1,
                            message: "invalid error handler",
                        });
                    }
                    error_log_path = Some(path);
                } else if entry == "stop" {
                    stop = true;
                } else {
                    return Err(ParseError {
                        line: n + 1,
                        message: "invalid error handler",
                    });
                }
            }
            if !ended || !stop || lines.next().is_some() {
                return Err(error());
            }
            break;
        } else if let Some(query) = quoted(instruction.trim(), "run query ") {
            steps.push(MacroStep::Query {
                index: queries.len(),
            });
            queries.push(query);
            destinations.push(None);
            parameters.push(Vec::new());
            added_now_columns.push(Vec::new());
        } else if let Some(path) = quoted(instruction.trim(), "import excel ") {
            let error = || ParseError {
                line: line + 1,
                message: "invalid Excel import",
            };
            if steps
                .iter()
                .filter(|s| {
                    matches!(
                        s,
                        MacroStep::ImportCsv { .. } | MacroStep::ImportExcel { .. }
                    )
                })
                .count()
                >= 16
                || !std::path::Path::new(&path).is_absolute()
            {
                return Err(error());
            }
            let (n, sheet) = lines.next().ok_or_else(error)?;
            let sheet = quoted(sheet.trim(), "sheet ").ok_or(ParseError {
                line: n + 1,
                message: "invalid Excel import",
            })?;
            let (n, range) = lines.next().ok_or_else(error)?;
            let range = quoted(range.trim(), "range ").ok_or(ParseError {
                line: n + 1,
                message: "invalid Excel import",
            })?;
            let (n, headers) = lines.next().ok_or_else(error)?;
            let headers = match headers.trim() {
                "headers true" => true,
                "headers false" => false,
                _ => {
                    return Err(ParseError {
                        line: n + 1,
                        message: "invalid Excel import",
                    })
                }
            };
            let (n, types) = lines.next().ok_or_else(error)?;
            let types: Vec<String> = types
                .trim()
                .strip_prefix("types ")
                .ok_or(ParseError {
                    line: n + 1,
                    message: "invalid Excel import",
                })?
                .split(',')
                .map(|s| s.trim().to_owned())
                .collect();
            if types.is_empty()
                || types.len() > 2000
                || types
                    .iter()
                    .any(|s| !matches!(s.as_str(), "text" | "integer" | "decimal" | "date"))
            {
                return Err(error());
            }
            let (n, destination) = lines.next().ok_or_else(error)?;
            let destination = quoted(destination.trim(), "replace ").ok_or(ParseError {
                line: n + 1,
                message: "invalid Excel import",
            })?;
            steps.push(MacroStep::ImportExcel {
                path,
                sheet,
                range,
                headers,
                types,
                destination,
            });
        } else if let Some(path) = quoted(instruction.trim(), "import csv ") {
            let error = || ParseError {
                line: line + 1,
                message: "invalid CSV import",
            };
            if steps
                .iter()
                .filter(|s| {
                    matches!(
                        s,
                        MacroStep::ImportCsv { .. } | MacroStep::ImportExcel { .. }
                    )
                })
                .count()
                >= 16
            {
                return Err(error());
            }
            if !std::path::Path::new(&path).is_absolute() {
                return Err(error());
            }
            let (n, encoding) = lines.next().ok_or_else(error)?;
            let encoding = quoted(encoding.trim(), "encoding ").ok_or(ParseError {
                line: n + 1,
                message: "invalid CSV import",
            })?;
            if !matches!(
                encoding.as_str(),
                "utf8" | "utf16_le" | "utf16_be" | "shift_jis"
            ) {
                return Err(error());
            }
            let (n, delimiter) = lines.next().ok_or_else(error)?;
            let delimiter = quoted(delimiter.trim(), "delimiter ").ok_or(ParseError {
                line: n + 1,
                message: "invalid CSV import",
            })?;
            let delimiter = match delimiter.as_str() {
                "tab" => '\t',
                s if s.chars().count() == 1 => s.chars().next().unwrap(),
                _ => return Err(error()),
            };
            if matches!(delimiter, '"' | '\r' | '\n' | '\0') {
                return Err(error());
            }
            let (n, headers) = lines.next().ok_or_else(error)?;
            let headers = match headers.trim() {
                "headers true" => true,
                "headers false" => false,
                _ => {
                    return Err(ParseError {
                        line: n + 1,
                        message: "invalid CSV import",
                    })
                }
            };
            let (n, types) = lines.next().ok_or_else(error)?;
            let types: Vec<String> = types
                .trim()
                .strip_prefix("types ")
                .ok_or(ParseError {
                    line: n + 1,
                    message: "invalid CSV import",
                })?
                .split(',')
                .map(|s| s.trim().to_owned())
                .collect();
            if types.is_empty()
                || types.len() > 2000
                || types
                    .iter()
                    .any(|s| !matches!(s.as_str(), "text" | "integer" | "decimal" | "date"))
            {
                return Err(error());
            }
            let (n, destination) = lines.next().ok_or_else(error)?;
            let destination = quoted(destination.trim(), "replace ").ok_or(ParseError {
                line: n + 1,
                message: "invalid CSV import",
            })?;
            steps.push(MacroStep::ImportCsv {
                path,
                encoding,
                delimiter,
                headers,
                types,
                destination,
            });
        } else if let Some(table) = quoted(instruction.trim(), "compare ") {
            let error = || ParseError {
                line: line + 1,
                message: "invalid comparison",
            };
            if in_if
                || !destinations
                    .iter()
                    .flatten()
                    .any(|name| name.eq_ignore_ascii_case(&table))
            {
                return Err(error());
            }
            let mut keys = Vec::new();
            while let Some((_, next)) = lines.peek() {
                if !next.trim().starts_with("key ") {
                    break;
                }
                let (n, key) = lines.next().ok_or_else(error)?;
                let key = quoted(key.trim(), "key ").ok_or(ParseError {
                    line: n + 1,
                    message: "invalid comparison",
                })?;
                if keys.len() >= 32 || keys.contains(&key) {
                    return Err(error());
                }
                keys.push(key);
            }
            if keys.is_empty() {
                return Err(error());
            }
            let (n, previous) = lines.next().ok_or_else(error)?;
            if previous.trim() != "with previous" {
                return Err(ParseError {
                    line: n + 1,
                    message: "invalid comparison",
                });
            }
            steps.push(MacroStep::Compare { table, keys });
        } else if let Some(condition) = instruction.trim().strip_prefix("if differences ") {
            let error = || ParseError {
                line: line + 1,
                message: "invalid condition",
            };
            if in_if || !steps.iter().any(|s| matches!(s, MacroStep::Compare { .. })) {
                return Err(error());
            }
            let mut parts = condition.split_whitespace();
            let operator = match parts.next() {
                Some("=") => ComparisonOperator::Equal,
                Some("<>") => ComparisonOperator::NotEqual,
                Some(">") => ComparisonOperator::Greater,
                Some("<") => ComparisonOperator::Less,
                _ => return Err(error()),
            };
            let value = parts
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .ok_or_else(error)?;
            if parts.next().is_some() {
                return Err(error());
            }
            steps.push(MacroStep::IfDifferences { operator, value });
            in_if = true;
            in_else = false;
        } else if instruction.trim() == "else" {
            if !in_if || in_else {
                return Err(ParseError {
                    line: line + 1,
                    message: "invalid condition",
                });
            }
            steps.push(MacroStep::Else);
            in_else = true;
        } else if instruction.trim() == "end" {
            if !in_if {
                return Err(ParseError {
                    line: line + 1,
                    message: "invalid condition",
                });
            }
            steps.push(MacroStep::EndIf);
            in_if = false;
            in_else = false;
        } else if let Some(path) = quoted(instruction.trim(), "export excel ") {
            if steps
                .iter()
                .filter(|s| matches!(s, MacroStep::ExportExcel { .. }))
                .count()
                >= 16
                || crate::macro_export::validate_template(&path).is_err()
                || !steps.iter().any(|s| {
                    matches!(
                        s,
                        MacroStep::Query { .. }
                            | MacroStep::ImportCsv { .. }
                            | MacroStep::ImportExcel { .. }
                    )
                })
            {
                return Err(ParseError {
                    line: line + 1,
                    message: "invalid Excel export",
                });
            }
            steps.push(MacroStep::ExportExcel { path });
        } else if let Some(message) = quoted(instruction.trim(), "log ") {
            if message.chars().count() > 500 {
                return Err(ParseError {
                    line: line + 1,
                    message: "invalid log",
                });
            }
            steps.push(MacroStep::Log { message });
        } else if instruction.trim().starts_with("with ") {
            let param = parameter(instruction.trim()).ok_or(ParseError {
                line: line + 1,
                message: "invalid parameter",
            })?;
            let Some(current) = parameters.last_mut() else {
                return Err(ParseError {
                    line: line + 1,
                    message: "invalid parameter",
                });
            };
            if !matches!(steps.last(), Some(MacroStep::Query { .. }))
                || destinations.last().is_some_and(Option::is_some)
                || current.iter().any(|p| p.name == param.name)
            {
                return Err(ParseError {
                    line: line + 1,
                    message: "invalid parameter",
                });
            }
            current.push(param);
        } else if instruction.trim().starts_with("add column ") {
            let error = || ParseError {
                line: line + 1,
                message: "invalid added column",
            };
            let (name, value) = instruction
                .trim()
                .strip_prefix("add column ")
                .ok_or_else(error)?
                .rsplit_once('=')
                .ok_or_else(error)?;
            let name = quoted(name.trim(), "").ok_or_else(error)?;
            if value.trim() != "now"
                || name.len() > 255
                || !matches!(steps.last(), Some(MacroStep::Query { .. }))
                || destinations.last().is_none_or(Option::is_none)
            {
                return Err(error());
            }
            let columns = added_now_columns.last_mut().ok_or_else(error)?;
            if columns.len() >= 64 || columns.iter().any(|c| c.eq_ignore_ascii_case(&name)) {
                return Err(error());
            }
            columns.push(name);
        } else if let Some(name) = quoted(instruction.trim(), "insert into ") {
            if !matches!(steps.last(), Some(MacroStep::Query { .. }))
                || destinations.is_empty()
                || destinations.last().is_some_and(Option::is_some)
                || destinations
                    .iter()
                    .flatten()
                    .any(|n| n.eq_ignore_ascii_case(&name))
            {
                return Err(ParseError {
                    line: line + 1,
                    message: "invalid destination",
                });
            }
            *destinations.last_mut().unwrap() = Some(name);
        } else {
            return Err(ParseError {
                line: line + 1,
                message: "unsupported instruction",
            });
        }
        step_lines.extend(std::iter::repeat_n(line + 1, steps.len() - before));
    }
    if in_if {
        return Err(ParseError {
            line: source.lines().count() + 1,
            message: "invalid condition",
        });
    }
    if steps.is_empty() {
        return Err(ParseError {
            line: source.lines().count() + 1,
            message: "missing query",
        });
    }
    if steps.len() != 1 || !matches!(&steps[0], MacroStep::ImportCsv { .. } | MacroStep::ImportExcel { .. }) || error_log_path.is_some() {
        return Err(ParseError { line: 1, message: "invalid import" });
    }
    Ok(MacroDefinition {
        name,
        connection,
        queries,
        destinations,
        parameters,
        added_now_columns,
        steps,
        error_log_path,
        os_commands: Vec::new(),
        v2: None,
        step_lines,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn legacy_macros_are_rejected_before_execution_and_v2_remains_accepted() {
        let legacy = "veqsql-macro 1\nmacro \"m\"\nuse connection \"db\"\nrun query \"q\"\n";
        let error = super::parse(legacy).unwrap_err();
        assert_eq!(error.line, 1);
        assert!(error.message.contains("migrate"));
        assert!(super::parse("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n").is_ok());
        assert!(super::parse_legacy_import(legacy).is_err());
    }
    #[test]
    fn comments_work_in_both_versions_and_preserve_strings_and_lines() {
        let good = "-- top\nveqsql-macro 2 // version\nmacro \"m\"\n/* multiline\n comment */\nuse connection \"db\"\nurl = \"https://host/a--b\" -- comment\n";
        assert!(super::parse(good).is_ok());
        let err = super::parse("veqsql-macro 2\nmacro \"m\"\n/* comment\n").unwrap_err();
        assert_eq!((err.line, err.message), (3, "unterminated comment"));
    }

    #[test]
    fn distributed_macro_examples_remain_parseable() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = format!("{}/", dir.path().to_string_lossy().replace('\\', "/"));
        let samples = [
            (
                "sample-sqlite.vqm",
                include_str!("../../docs/acceptance/macro/sample-sqlite.vqm"),
            ),
            (
                "sample-sqlite-append.vqm",
                include_str!("../../docs/acceptance/macro/sample-sqlite-append.vqm"),
            ),
            (
                "sample-timestamp.vqm",
                include_str!("../../docs/acceptance/macro/sample-timestamp.vqm"),
            ),
            (
                "sample-csv-import.vqm",
                include_str!("../../docs/acceptance/macro/sample-csv-import.vqm"),
            ),
            (
                "sample-excel-import.vqm",
                include_str!("../../docs/acceptance/macro/sample-excel-import.vqm"),
            ),
            (
                "sample-compare.vqm",
                include_str!("../../docs/acceptance/macro/sample-compare.vqm"),
            ),
            (
                "sample-excel-export.vqm",
                include_str!("../../docs/acceptance/macro/sample-excel-export.vqm"),
            ),
            (
                "sample-error-log.vqm",
                include_str!("../../docs/acceptance/macro/sample-error-log.vqm"),
            ),
        ];
        for (name, source) in samples {
            let source = source
                .replace("C:/CHANGE_ME/", &prefix)
                .replace("C:/VeqSQL-Macro-Sample/", &prefix);
            super::parse(&source)
                .unwrap_or_else(|error| panic!("{name}: line {}: {}", error.line, error.message));
        }
    }
    #[test]
    fn timestamp_columns_require_a_destination_and_valid_distinct_names() {
        let header="veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\n";
        assert!(super::parse(&format!("{header}rows = query \"q\"\nadd column \"executed_at\" = now to rows\nsave rows into \"r\"\n")).is_ok());
        for body in ["add column \"\" = now to rows\n", "add column \"at\" = today to rows\n", "add column \"at\" = now to 123\n"] { assert!(super::parse(&format!("{header}{body}")).is_err()); }
    }

    #[test]
    fn text_encoding_is_deterministic_and_rejects_invalid_bom_sequences() {
        // These bytes are valid in both UTF-8 and Shift_JIS, but differ when
        // decoded. UTF-8 wins consistently, so a mismatching editor preview
        // cannot be approved.
        assert_eq!(super::decode_source(&[0xc2, 0xa2]).unwrap(), "¢");
        assert!(super::decode_source(&[0xff, 0xfe, 0x41]).is_err());
        assert!(super::decode_source(&[0xef, 0xbb, 0xbf, 0xff]).is_err());
    }
    use super::*;

    #[test]
    fn rejects_invalid_or_nested_condition_blocks() {
        let header="veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\n";
        for body in ["else\n", "if true\nlog \"x\"\n", "if true\nelse\nelse\nend\n"] { assert!(super::parse(&format!("{header}{body}")).is_err()); }
        assert!(super::parse(&format!("{header}if true\nif false\nlog \"x\"\nend\nend\n")).is_ok());
    }

    #[test]
    fn error_handler_requires_a_single_valid_terminal_block() {
        let header="veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\n";
        assert!(super::parse(&format!("{header}error log file \"relative.log\"\nlog \"x\"\n")).is_err());
        assert!(super::parse(&format!("{header}on error\nstop\nend\n")).is_err());
        assert!(super::parse(&format!("{header}try\nlog \"x\"\ncatch error\nlog error\nend\n")).is_ok());
    }

    #[test]
    fn parses_japanese_names_and_multiple_queries() {
        let parsed=super::parse("veqsql-macro 2\nmacro \"検証\"\nuse connection \"接続\"\na = query \"一覧\"\nb = query \"集計\"\n").unwrap();
        assert_eq!(parsed.queries, ["一覧", "集計"]);
    }

    #[test]
    fn rejects_unknown_version_and_unimplemented_or_malformed_instructions() {
        let header="macro \"m\"\nuse connection \"db\"\n";
        assert!(super::parse(&format!("veqsql-macro 1\n{header}run query \"q\"\n")).is_err());
        assert!(super::parse(&format!("veqsql-macro 3\n{header}log \"x\"\n")).is_err());
        assert!(super::parse(&format!("veqsql-macro 2\n{header}run query \"q\"\n")).is_err());
    }

    #[test]
    fn associates_each_insert_destination_with_its_query() {
        let parsed=super::parse("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\na = query \"first\"\nsave a into \"history\"\nb = query \"second\"\nsave b into \"other\"\n").unwrap();
        assert_eq!(parsed.queries,["first", "second"]);
        assert_eq!(parsed.v2.unwrap().saves(), ["history", "other"]);
    }

    #[test]
    fn parameters_are_typed_and_reject_invalid_or_duplicate_values() {
        let header="veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n";
        assert!(super::parse(&format!("{header}with n = 3\nwith value = \"text\"\n")).is_ok());
        for body in ["with n = 1\nwith n = 2\n", "with ? = 1\n", "with n =\n"] { assert!(super::parse(&format!("{header}{body}")).is_err()); }
    }

    #[test]
    fn csv_import_is_explicit_and_preserves_order() {
        let header="veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\n";
        let path=std::env::temp_dir().join("input.csv");
        let quoted=serde_json::to_string(path.to_str().unwrap()).unwrap();
        let source=format!("{header}load csv {quoted}\nencoding \"utf8\"\ndelimiter \",\"\nheaders true\ntypes text, integer\nreplace \"r\"\n");
        assert!(super::parse(&source).is_ok());
        assert!(super::parse(&source.replace("headers true", "headers maybe")).is_err());
    }

}
