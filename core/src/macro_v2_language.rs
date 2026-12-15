//! Version 2 syntax. This parser does not authorize or execute a script.
use crate::macro_v2_expr::{self, Expr};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Program {
    pub name: String,
    pub connection: String,
    pub queries: Vec<String>,
    pub parameters: Vec<Vec<Parameter>>,
    pub error_log_path: Option<String>,
    pub statements: Vec<Statement>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Parameter {
    pub name: String,
    pub value: Expr,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Statement {
    pub line: usize,
    pub kind: StatementKind,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) enum StatementKind {
    Query {
        variable: String,
        index: usize,
    },
    Assign {
        variable: String,
        value: Expr,
    },
    If {
        condition: Expr,
        yes: Vec<Statement>,
        no: Vec<Statement>,
    },
    For {
        variable: String,
        array: String,
        body: Vec<Statement>,
    },
    Try {
        body: Vec<Statement>,
        variable: String,
        handler: Vec<Statement>,
    },
    Command {
        variable: String,
        command: String,
    },
    Log(Expr),
    AddTimestamp { array: String, column: String },
    /// A file import and its saved-result destination, validated before approval.
    Import { step: crate::macro_language::MacroStep, variable: Option<String> },
    ExportExcel {
        path: String,
        array: String,
    },
    Save {
        array: String,
        table: String,
    },
    Compare {
        table: String,
        keys: Vec<String>,
    },
}

impl Program {
    pub fn commands(&self) -> Vec<String> {
        fn visit(statements: &[Statement], out: &mut Vec<String>) {
            for statement in statements {
                match &statement.kind {
                    StatementKind::Command { command, .. } => out.push(command.clone()),
                    StatementKind::If { yes, no, .. } => {
                        visit(yes, out);
                        visit(no, out);
                    }
                    StatementKind::For { body, .. } => visit(body, out),
                    StatementKind::Try { body, handler, .. } => {
                        visit(body, out);
                        visit(handler, out);
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        visit(&self.statements, &mut out);
        out
    }
    pub fn saves(&self) -> Vec<String> {
        fn visit(stmts: &[Statement], out: &mut Vec<String>) {
            for stmt in stmts {
                match &stmt.kind {
                    StatementKind::Save { table, .. } => out.push(table.clone()),
                    StatementKind::If { yes, no, .. } => {
                        visit(yes, out);
                        visit(no, out);
                    }
                    StatementKind::For { body, .. } => visit(body, out),
                    StatementKind::Try { body, handler, .. } => {
                        visit(body, out);
                        visit(handler, out);
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        visit(&self.statements, &mut out);
        out
    }
    pub fn imports(&self) -> Vec<crate::macro_language::MacroStep> {
        fn visit(statements: &[Statement], out: &mut Vec<crate::macro_language::MacroStep>) {
            for statement in statements {
                match &statement.kind {
                    StatementKind::Import { step, .. } => out.push(step.clone()),
                    StatementKind::If { yes, no, .. } => { visit(yes, out); visit(no, out); }
                    StatementKind::For { body, .. } => visit(body, out),
                    StatementKind::Try { body, handler, .. } => { visit(body, out); visit(handler, out); }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        visit(&self.statements, &mut out);
        out
    }
    pub fn exports(&self) -> Vec<String> {
        fn visit(statements: &[Statement], out: &mut Vec<String>) {
            for statement in statements {
                match &statement.kind {
                    StatementKind::ExportExcel { path, .. } => out.push(path.clone()),
                    StatementKind::If { yes, no, .. } => {
                        visit(yes, out);
                        visit(no, out);
                    }
                    StatementKind::For { body, .. } => visit(body, out),
                    StatementKind::Try { body, handler, .. } => {
                        visit(body, out);
                        visit(handler, out);
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        visit(&self.statements, &mut out);
        out
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Error {
    pub line: usize,
    pub message: &'static str,
}

fn name(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
        && ![
            "if",
            "try",
            "catch",
            "command",
            "else",
            "end",
            "for",
            "in",
            "query",
            "log",
            "and",
            "or",
            "true",
            "false",
            "null",
            "today",
            "now",
            "date",
            "datetime",
            "decimal",
            "differences",
        ]
        .iter()
        .any(|reserved| s.eq_ignore_ascii_case(reserved))
}

fn quoted(line: &str, prefix: &str) -> Option<String> {
    let s = line.strip_prefix(prefix)?.trim();
    let value: String = serde_json::from_str(s).ok()?;
    if value.is_empty() || value.chars().any(char::is_control) {
        None
    } else {
        Some(value)
    }
}

struct Parser<'a> {
    lines: Vec<(usize, &'a str)>,
    pos: usize,
    count: usize,
    queries: Vec<String>,
    parameters: Vec<Vec<Parameter>>,
}

impl Parser<'_> {
    fn block(&mut self, depth: usize) -> Result<Vec<Statement>, Error> {
        if depth > 16 {
            return Err(Error {
                line: self.lines.get(self.pos).map_or(1, |x| x.0),
                message: "block nesting limit",
            });
        }
        let mut block = Vec::new();
        while let Some(&(line, text)) = self.lines.get(self.pos) {
            if text == "end" || text == "else" || text == "catch" || text.starts_with("catch ") {
                break;
            }
            self.count += 1;
            if self.count > 1000 {
                return Err(Error {
                    line,
                    message: "too many instructions",
                });
            }
            self.pos += 1;
            let err = |message| Error { line, message };
            let kind = if text == "try" {
                let body = self.block(depth + 1)?;
                let (_, spec) = self
                    .lines
                    .get(self.pos)
                    .copied()
                    .ok_or_else(|| err("missing catch"))?;
                let variable = spec
                    .strip_prefix("catch ")
                    .map(str::trim)
                    .filter(|s| name(s))
                    .ok_or_else(|| err("invalid catch"))?
                    .to_owned();
                self.pos += 1;
                let handler = self.block(depth + 1)?;
                if !self.lines.get(self.pos).is_some_and(|x| x.1 == "end") {
                    return Err(err("missing end"));
                }
                self.pos += 1;
                StatementKind::Try {
                    body,
                    variable,
                    handler,
                }
            } else if let Some(condition) = text.strip_prefix("if ") {
                let condition = macro_v2_expr::parse(condition).map_err(err)?;
                let yes = self.block(depth + 1)?;
                let mut no = Vec::new();
                if self.lines.get(self.pos).is_some_and(|x| x.1 == "else") {
                    self.pos += 1;
                    no = self.block(depth + 1)?;
                }
                if !self.lines.get(self.pos).is_some_and(|x| x.1 == "end") {
                    return Err(err("missing end"));
                }
                self.pos += 1;
                StatementKind::If { condition, yes, no }
            } else if let Some(spec) = text.strip_prefix("for ") {
                let (variable, array) =
                    spec.split_once(" in ").ok_or_else(|| err("invalid for"))?;
                let (variable, array) = (variable.trim(), array.trim());
                if !name(variable) || !name(array) {
                    return Err(err("invalid for"));
                }
                let body = self.block(depth + 1)?;
                if !self.lines.get(self.pos).is_some_and(|x| x.1 == "end") {
                    return Err(err("missing end"));
                }
                self.pos += 1;
                StatementKind::For {
                    variable: variable.into(),
                    array: array.into(),
                    body,
                }
            } else if let Some(value) = text.strip_prefix("log ") {
                StatementKind::Log(macro_v2_expr::parse(value).map_err(err)?)
            } else if let Some(spec) = text.strip_prefix("add column ") {
                let (column, array) = spec.split_once(" = now to ").ok_or_else(|| err("invalid timestamp column"))?;
                let column = quoted(column, "").ok_or_else(|| err("invalid timestamp column"))?;
                if !name(array) || column.len() > 1024 { return Err(err("invalid timestamp column")); }
                StatementKind::AddTimestamp { array: array.into(), column }
            } else if text.starts_with("load csv ") || text.starts_with("load excel ") {
                // Reuse the strict, side-effect-free import spec validation; only
                // the v2 `load` instruction is accepted by this parser.
                let is_csv = text.starts_with("load csv ");
                let prefix = if is_csv { "load csv " } else { "load excel " };
                let (path, variable) = if let Some(path) = quoted(text, prefix) {
                    (path, None)
                } else {
                    let (path, variable) = text.strip_prefix(prefix).and_then(|s| s.rsplit_once(" as ")).ok_or_else(|| err("invalid import"))?;
                    let path = quoted(path, "").ok_or_else(|| err("invalid import"))?;
                    if !name(variable) { return Err(err("invalid import")); }
                    (path, Some(variable.to_owned()))
                };
                if path.contains('"') { return Err(err("invalid import")); }
                let mut body = format!("import {} \"{}\"", if is_csv { "csv" } else { "excel" }, path);
                let prefixes = if is_csv { [Some("encoding "), Some("delimiter "), None, None, Some("replace ")] }
                               else { [Some("sheet "), Some("range "), None, None, Some("replace ")] };
                for prefix in prefixes {
                    let (_, next) = self.lines.get(self.pos).copied().ok_or_else(|| err("invalid import"))?;
                    body.push('\n');
                    if let Some(prefix) = prefix {
                        let value = quoted(next, prefix).ok_or_else(|| err("invalid import"))?;
                        if value.contains('"') { return Err(err("invalid import")); }
                        body.push_str(prefix); body.push('"'); body.push_str(&value); body.push('"');
                    } else { body.push_str(next); }
                    self.pos += 1;
                }
                let source = format!("veqsql-macro 1\nmacro \"v2 import\"\nuse connection \"internal\"\n{body}\n");
                let parsed = crate::macro_language::parse_legacy_import(&source).map_err(|_| err("invalid import"))?;
                let [step] = parsed.steps.as_slice() else { return Err(err("invalid import")); };
                match step {
                    crate::macro_language::MacroStep::ImportCsv { .. } | crate::macro_language::MacroStep::ImportExcel { .. } => StatementKind::Import { step: step.clone(), variable },
                    _ => return Err(err("invalid import")),
                }
            } else if let Some(spec) = text.strip_prefix("save ") {
                let (array, table) = spec
                    .split_once(" into ")
                    .ok_or_else(|| err("invalid save"))?;
                let array = array.trim();
                let table = quoted(table.trim(), "").ok_or_else(|| err("invalid save"))?;
                if !name(array) || table.len() > 1024 || table.chars().any(char::is_control) {
                    return Err(err("invalid save"));
                }
                StatementKind::Save {
                    array: array.into(),
                    table,
                }
            } else if text.starts_with("compare ") {
                let table = quoted(text, "compare ").ok_or_else(|| err("invalid comparison"))?;
                let mut keys = Vec::new();
                while let Some(&(n, next)) = self.lines.get(self.pos) {
                    if !next.starts_with("key ") {
                        break;
                    }
                    let key = quoted(next, "key ").ok_or(Error {
                        line: n,
                        message: "invalid key",
                    })?;
                    if keys.len() >= 32 || keys.contains(&key) {
                        return Err(err("invalid key"));
                    }
                    keys.push(key);
                    self.pos += 1;
                }
                if keys.is_empty()
                    || !self
                        .lines
                        .get(self.pos)
                        .is_some_and(|x| x.1 == "with previous")
                {
                    return Err(err("invalid comparison"));
                }
                self.pos += 1;
                StatementKind::Compare { table, keys }
            } else if let Some(spec) = text.strip_prefix("export excel ") {
                let (path, array) = spec
                    .rsplit_once(" from ")
                    .ok_or_else(|| err("invalid Excel export"))?;
                let path = quoted(path, "").ok_or_else(|| err("invalid Excel export"))?;
                let array = array.trim();
                if !name(array) || crate::macro_export::validate_template(&path).is_err() {
                    return Err(err("invalid Excel export"));
                }
                StatementKind::ExportExcel {
                    path,
                    array: array.into(),
                }
            } else if let Some((variable, value)) = text.split_once('=') {
                let variable = variable.trim();
                let value = value.trim();
                if !name(variable) {
                    return Err(err("invalid variable"));
                }
                if value.starts_with("command ") {
                    let command =
                        quoted(value, "command ").ok_or_else(|| err("invalid command"))?;
                    if command.len() > 16_384 {
                        return Err(err("invalid command"));
                    }
                    StatementKind::Command {
                        variable: variable.into(),
                        command,
                    }
                } else if value.starts_with("query ") {
                    let query = quoted(value, "query ").ok_or_else(|| err("invalid query"))?;
                    if self.queries.len() >= 100 {
                        return Err(err("too many queries"));
                    }
                    let index = self.queries.len();
                    self.queries.push(query);
                    let mut params: Vec<Parameter> = Vec::new();
                    while let Some(&(n, next)) = self.lines.get(self.pos) {
                        let Some(spec) = next.strip_prefix("with ") else {
                            break;
                        };
                        let (param, expression) = spec.split_once('=').ok_or(Error {
                            line: n,
                            message: "invalid parameter",
                        })?;
                        let param = param.trim();
                        if !param
                            .bytes()
                            .next()
                            .is_some_and(|c| c.is_ascii_alphabetic())
                            || !param
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
                            || params.iter().any(|p| p.name == param)
                            || params.len() >= 100
                        {
                            return Err(Error {
                                line: n,
                                message: "invalid parameter",
                            });
                        }
                        let value = macro_v2_expr::parse(expression.trim())
                            .map_err(|message| Error { line: n, message })?;
                        params.push(Parameter {
                            name: param.into(),
                            value,
                        });
                        self.pos += 1;
                    }
                    self.parameters.push(params);
                    StatementKind::Query {
                        variable: variable.into(),
                        index,
                    }
                } else {
                    StatementKind::Assign {
                        variable: variable.into(),
                        value: macro_v2_expr::parse(value).map_err(err)?,
                    }
                }
            } else {
                return Err(err("invalid instruction"));
            };
            block.push(Statement { line, kind });
        }
        Ok(block)
    }
}

pub(crate) fn parse(source: &str) -> Result<Program, Error> {
    if source.len() > 1024 * 1024 {
        return Err(Error {
            line: 1,
            message: "macro too large",
        });
    }
    let lines: Vec<_> = source
        .lines()
        .enumerate()
        .filter_map(|(n, line)| {
            let line = line.trim();
            if line.is_empty() {
                None
            } else {
                Some((n + 1, line))
            }
        })
        .collect();
    let at = |index: usize| {
        lines.get(index).copied().ok_or(Error {
            line: index + 1,
            message: "missing header",
        })
    };
    let (line, version) = at(0)?;
    if version != "veqsql-macro 2" {
        return Err(Error {
            line,
            message: "unsupported version",
        });
    }
    let (line, text) = at(1)?;
    let name = quoted(text, "macro ").ok_or(Error {
        line,
        message: "invalid macro name",
    })?;
    let (line, text) = at(2)?;
    let connection = quoted(text, "use connection ").ok_or(Error {
        line,
        message: "invalid connection",
    })?;
    let mut start = 3;
    let mut error_log_path = None;
    if let Some(&(line, text)) = lines.get(start) {
        if text.starts_with("error log file ") {
            let path = quoted(text, "error log file ").ok_or(Error { line, message: "invalid error handler" })?;
            if crate::macro_external_log::validate_path(&path).is_err() {
                return Err(Error { line, message: "invalid error handler" });
            }
            error_log_path = Some(path);
            start += 1;
        }
    }
    let mut parser = Parser {
        lines,
        pos: start,
        count: 0,
        queries: Vec::new(),
        parameters: Vec::new(),
    };
    let statements = parser.block(0)?;
    if let Some((line, _)) = parser.lines.get(parser.pos) {
        return Err(Error {
            line: *line,
            message: "unexpected block end",
        });
    }
    let program = Program {
        name,
        connection,
        queries: parser.queries,
        parameters: parser.parameters,
        error_log_path,
        statements,
    };
    if program.exports().len() > 16 {
        return Err(Error {
            line: 1,
            message: "too many exports",
        });
    }
    if program.imports().len() > 16 {
        return Err(Error { line: 1, message: "too many imports" });
    }
    if program.saves().len() > 16 {
        return Err(Error {
            line: 1,
            message: "too many saves",
        });
    }
    Ok(program)
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEADER: &str = "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\n";
    #[test]
    fn error_log_directive_requires_an_absolute_approved_path() {
        let path = std::env::temp_dir().join("veqsql-v2-errors.log");
        let path = path.to_string_lossy();
        let quoted_path = serde_json::to_string(&*path).unwrap();
        let parsed = parse(&format!("{HEADER}error log file {quoted_path}\nlog \"hello\"\n")).unwrap();
        assert_eq!(parsed.error_log_path.as_deref(), Some(path.as_ref()));
        assert!(parse(&format!("{HEADER}error log file \"relative.log\"\nlog \"hello\"\n")).is_err());
        assert!(parse(&format!("{HEADER}log \"hello\"\nerror log file {quoted_path}\n")).is_err());
    }
    #[test]
    fn parses_nested_conditions_loops_and_query_dependencies() {
        let p = parse(&format!("{HEADER}売上一覧 = query \"売上一覧\"\n基準 = 1000000\nfor 売上 in 売上一覧\nif 売上.金額 >= 基準 and 売上.状態 = \"確定\"\nlog 売上.金額\nelse\nif false\nlog \"x\"\nend\nend\nend\n")).unwrap();
        assert_eq!(p.queries, ["売上一覧"]);
        assert!(
            matches!(&p.statements[2].kind, StatementKind::For { body, .. } if matches!(&body[0].kind, StatementKind::If { .. }))
        );
    }
    #[test]
    fn rejects_unbalanced_unknown_and_invalid_names() {
        for s in [
            "for x in rows\nlog x\n",
            "if true\nelse\nelse\nend",
            "end",
            "while true",
            "true = 1",
        ] {
            assert!(parse(&format!("{HEADER}{s}\n")).is_err(), "{s}");
        }
        let many = format!(
            "{HEADER}{}log 1\n{}",
            "if true\n".repeat(17),
            "end\n".repeat(17)
        );
        assert!(parse(&many).is_err());
    }

    #[test]
    fn v2_imports_are_validated_and_collected_through_nested_blocks() {
        let path = std::env::temp_dir().join("veqsql-test.csv");
        let quoted_path = serde_json::to_string(path.to_str().unwrap()).unwrap();
        let source = format!("{HEADER}if true\nload csv {quoted_path}\nencoding \"utf8\"\ndelimiter \",\"\nheaders true\ntypes text, integer\nreplace \"inventory\"\nend\n");
        let program = parse(&source).unwrap();
        assert!(matches!(&program.imports()[0], crate::macro_language::MacroStep::ImportCsv { path: actual, destination, .. } if actual == path.to_str().unwrap() && destination == "inventory"));
        let invalid = source.replace("encoding \"utf8\"", "encoding \"unknown\"");
        assert!(parse(&invalid).is_err());
        let legacy = source.replace("load csv", "import csv");
        assert!(parse(&legacy).is_err());
    }
    #[test]
    fn query_parameters_are_bounded_unique_and_parsed_as_expressions() {
        let p = parse(&format!(
            "{HEADER}items = query \"q\"\nwith id = row.id\nwith limit = 10\n"
        ))
        .unwrap();
        assert_eq!(p.parameters[0].len(), 2);
        assert_eq!(p.parameters[0][0].name, "id");
        for spec in [
            "with id = 1\nwith id = 2",
            "with 1bad = 1",
            "with x = missing.",
        ] {
            assert!(
                parse(&format!("{HEADER}items = query \"q\"\n{spec}\n")).is_err(),
                "{spec}"
            );
        }
    }
}
