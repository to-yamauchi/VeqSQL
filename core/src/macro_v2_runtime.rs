//! Bounded, resumable v2 interpreter. Query execution and logging remain the
//! caller's responsibility so they can use the existing approved I/O path.
use crate::macro_v2_expr::{Environment, Expr, Scalar};
use crate::macro_v2_language::{Program, Statement, StatementKind};
use crate::types::{QueryResult, Value, MAX_SCRIPT_RESULT_BYTES};
use std::collections::{HashMap, HashSet};

const MAX_STEPS: usize = 1_000_000;
const MAX_ROWS: usize = 100_000;

#[derive(Debug)]
enum Instruction {
    Assign(String, Expr),
    Query(String, usize),
    Log(Expr),
    Import(crate::macro_language::MacroStep, Option<String>),
    AddTimestamp(String, String),
    ExportExcel(String, String),
    Save(String, String),
    Compare(String, Vec<String>),
    If(Expr, usize),
    Jump(usize),
    For(String, String, usize),
    Next(usize),
    TryPush(usize, String),
    TryPop,
    Command(String, String),
}

fn compile(statements: &[Statement], code: &mut Vec<(usize, Instruction)>) {
    for s in statements {
        let line = s.line;
        match &s.kind {
            StatementKind::Assign { variable, value } => {
                code.push((line, Instruction::Assign(variable.clone(), value.clone())))
            }
            StatementKind::Query { variable, index } => {
                code.push((line, Instruction::Query(variable.clone(), *index)))
            }
            StatementKind::Log(expr) => code.push((line, Instruction::Log(expr.clone()))),
            StatementKind::Import { step, variable } => code.push((line, Instruction::Import(step.clone(), variable.clone()))),
            StatementKind::AddTimestamp { array, column } => code.push((line, Instruction::AddTimestamp(array.clone(), column.clone()))),
            StatementKind::ExportExcel { path, array } => {
                code.push((line, Instruction::ExportExcel(path.clone(), array.clone())))
            }
            StatementKind::Save { array, table } => {
                code.push((line, Instruction::Save(array.clone(), table.clone())))
            }
            StatementKind::Compare { table, keys } => {
                code.push((line, Instruction::Compare(table.clone(), keys.clone())))
            }
            StatementKind::If { condition, yes, no } => {
                let at = code.len();
                code.push((line, Instruction::If(condition.clone(), 0)));
                compile(yes, code);
                let jump = code.len();
                code.push((line, Instruction::Jump(0)));
                let otherwise = code.len();
                compile(no, code);
                let end = code.len();
                code[at].1 = Instruction::If(condition.clone(), otherwise);
                code[jump].1 = Instruction::Jump(end);
            }
            StatementKind::For {
                variable,
                array,
                body,
            } => {
                let at = code.len();
                code.push((line, Instruction::For(variable.clone(), array.clone(), 0)));
                compile(body, code);
                code.push((line, Instruction::Next(at)));
                let end = code.len();
                code[at].1 = Instruction::For(variable.clone(), array.clone(), end);
            }
            StatementKind::Try {
                body,
                variable,
                handler,
            } => {
                let at = code.len();
                code.push((line, Instruction::TryPush(0, variable.clone())));
                compile(body, code);
                code.push((line, Instruction::TryPop));
                let jump = code.len();
                code.push((line, Instruction::Jump(0)));
                let catch = code.len();
                compile(handler, code);
                let end = code.len();
                code[at].1 = Instruction::TryPush(catch, variable.clone());
                code[jump].1 = Instruction::Jump(end);
            }
            StatementKind::Command { variable, command } => code.push((
                line,
                Instruction::Command(variable.clone(), command.clone()),
            )),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Query(usize),
    Log(String),
    Import(crate::macro_language::MacroStep, Option<String>),
    ExportExcel(String, String),
    Save(String, String),
    Compare(String, Vec<String>),
    Command(String, String),
    Paused(usize),
    Yield,
    Done,
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Error {
    pub line: usize,
    pub message: &'static str,
}
struct Loop {
    start: usize,
    array: String,
    variable: String,
    index: usize,
    old_row: Option<HashMap<String, Scalar>>,
}

pub(crate) struct Runtime {
    code: Vec<(usize, Instruction)>,
    pc: usize,
    steps: usize,
    env: Environment,
    arrays: HashMap<String, QueryResult>,
    loops: Vec<Loop>,
    pending: Option<(String, usize, usize)>,
    origins: HashMap<String, usize>,
    bytes: usize,
    log_count: usize,
    debug: Option<DebugState>,
    handlers: Vec<(usize, String, usize)>,
}

struct DebugState {
    breakpoints: HashSet<usize>,
    stepping: bool,
    paused: bool,
    skip_once: bool,
}

use crate::macro_debug::DebugValue;

impl Runtime {
    pub fn enable_debug(&mut self, breakpoints: impl IntoIterator<Item = usize>) {
        self.debug = Some(DebugState {
            breakpoints: breakpoints.into_iter().collect(),
            stepping: true,
            paused: false,
            skip_once: false,
        });
    }
    pub fn debug_resume(&mut self, step: bool) -> Result<(), &'static str> {
        let debug = self.debug.as_mut().ok_or("debug is not enabled")?;
        if !debug.paused {
            return Err("debug is not paused");
        }
        debug.paused = false;
        debug.skip_once = true;
        debug.stepping = step;
        Ok(())
    }
    pub fn debug_inspect(&self, name: &str) -> Result<DebugValue, &'static str> {
        if !self.debug.as_ref().is_some_and(|state| state.paused) {
            return Err("debug is not paused");
        }
        if name.is_empty() || name.len() > 512 || name.chars().any(char::is_control) {
            return Err("invalid variable name");
        }
        if let Some(result) = self.arrays.get(name) {
            return Ok(crate::macro_debug::table_view(result));
        }
        let value = if let Some((row, field)) = name.split_once('.') {
            self.env.rows.get(row).and_then(|fields| fields.get(field))
        } else {
            self.env.values.get(name)
        }
        .ok_or("unknown variable")?;
        let value = match value {
            Scalar::Null => "NULL".into(),
            Scalar::Bool(v) => v.to_string(),
            Scalar::Integer(v) => v.to_string(),
            Scalar::Decimal(v) => v.to_string(),
            Scalar::Float(v) => v.to_string(),
            Scalar::Text(v) => v.clone(),
            Scalar::Date(v) => v.to_string(),
            Scalar::DateTime(v) => v.to_string(),
        };
        if value.len() > 100_000 {
            return Err("variable too large");
        }
        Ok(DebugValue::Scalar { value })
    }
    pub fn array(&self, name: &str) -> Option<&QueryResult> {
        self.arrays.get(name)
    }
    pub fn query_index(&self, name: &str) -> Option<usize> {
        self.origins.get(name).copied()
    }
    pub fn pending_query_variable(&self) -> Option<&str> {
        self.pending.as_ref().map(|(name, _, _)| name.as_str())
    }
    /// Preflight before replacing the saved result; a rejected import must not
    /// replace an existing variable or change interpreter state.
    pub fn validate_import(&self, name: &str, result: &QueryResult) -> Result<(), Error> {
        if self.pending.is_some() { return Err(Error { line: 0, message: "query result required" }); }
        self.validate_array(name, result, 0).map(|_| ())
    }
    pub fn supply_import(&mut self, name: String, result: QueryResult) -> Result<(), Error> {
        if self.pending.is_some() { return Err(Error { line: 0, message: "query result required" }); }
        self.pending = Some((name.clone(), 0, usize::MAX));
        self.supply_query(result)?;
        self.origins.remove(&name);
        Ok(())
    }
    pub fn bind(
        &self,
        parameters: &[crate::macro_v2_language::Parameter],
    ) -> Result<Vec<crate::Param>, &'static str> {
        parameters
            .iter()
            .map(|parameter| {
                use crate::types::ParamType;
                let (ty, value) = match self.env.eval(&parameter.value)? {
                    Scalar::Null => (ParamType::Null, None),
                    Scalar::Bool(v) => (ParamType::Bool, Some(v.to_string())),
                    Scalar::Integer(v) => (ParamType::Int, Some(v.to_string())),
                    Scalar::Float(v) if v.is_finite() => (ParamType::Float, Some(v.to_string())),
                    // SQLite has no exact decimal bind type. Pass its decimal representation
                    // as text, never through a lossy floating-point conversion.
                    Scalar::Decimal(v) => (ParamType::Text, Some(v.to_string())),
                    Scalar::Text(v) => (ParamType::Text, Some(v)),
                    Scalar::Date(v) => (ParamType::Date, Some(v.to_string())),
                    Scalar::DateTime(v) => (ParamType::Datetime, Some(v.to_string())),
                    _ => return Err("invalid parameter"),
                };
                Ok(crate::Param {
                    name: parameter.name.clone(),
                    ty,
                    value,
                })
            })
            .collect()
    }
    pub fn set_differences(&mut self, count: usize) -> Result<(), &'static str> {
        let count = i64::try_from(count).map_err(|_| "result limit")?;
        self.env
            .values
            .insert("differences".into(), Scalar::Integer(count));
        Ok(())
    }
    pub fn new(program: &Program) -> Self {
        let mut code = Vec::new();
        compile(&program.statements, &mut code);
        Self {
            code,
            pc: 0,
            steps: 0,
            env: Environment::default(),
            arrays: HashMap::new(),
            loops: Vec::new(),
            pending: None,
            origins: HashMap::new(),
            bytes: 0,
            log_count: 0,
            debug: None,
            handlers: Vec::new(),
        }
    }
    pub fn set_clock(
        &mut self,
        clock: &crate::macro_clock::MacroClock,
    ) -> Result<(), &'static str> {
        let date = chrono::NaiveDate::parse_from_str(&clock.today, "%Y-%m-%d")
            .map_err(|_| "invalid clock")?;
        let now = chrono::NaiveDateTime::parse_from_str(&clock.now, "%Y-%m-%d %H:%M:%S")
            .map_err(|_| "invalid clock")?;
        self.env.values.insert("today".into(), Scalar::Date(date));
        self.env.values.insert("now".into(), Scalar::DateTime(now));
        Ok(())
    }
    pub fn supply_query(&mut self, result: QueryResult) -> Result<(), Error> {
        let (name, line, query_index) = self.pending.take().ok_or(Error {
            line: 0,
            message: "no query pending",
        })?;
        let size = self.validate_array(&name, &result, line)?;
        self.bytes = size;
        self.origins.insert(name.clone(), query_index);
        self.arrays.insert(name, result);
        Ok(())
    }

    fn validate_array(&self, name: &str, result: &QueryResult, line: usize) -> Result<usize, Error> {
        let err = |message| Error { line, message };
        if result.truncated || result.rows.len() > MAX_ROWS {
            return Err(err("result incomplete or too large"));
        }
        let mut names = HashSet::new();
        if result.columns.iter().any(|c| !names.insert(c))
            || result.rows.iter().any(|r| r.len() != result.columns.len())
        {
            return Err(err("ambiguous or invalid result columns"));
        }
        if self.loops.iter().any(|frame| frame.array == name) {
            return Err(err("cannot replace array during iteration"));
        }
        let previous = self
            .arrays
            .get(name)
            .map_or(0, QueryResult::estimated_bytes);
        let size = self
            .bytes
            .saturating_sub(previous)
            .checked_add(result.estimated_bytes())
            .ok_or_else(|| err("result limit"))?;
        if size > MAX_SCRIPT_RESULT_BYTES {
            return Err(err("result limit"));
        }
        Ok(size)
    }
    fn load_row(&mut self, array: &str, index: usize, variable: &str) -> Result<(), &'static str> {
        let result = self.arrays.get(array).ok_or("unknown array")?;
        let row = result.rows.get(index).ok_or("invalid row")?;
        let mut fields = HashMap::new();
        for (name, value) in result.columns.iter().zip(row) {
            let scalar = match value {
                Value::Null => Scalar::Null,
                Value::Bool(v) => Scalar::Bool(*v),
                Value::Int(v) => Scalar::Integer(*v),
                Value::Float(v) if v.is_finite() => Scalar::Float(*v),
                Value::Text(v) => Scalar::Text(v.clone()),
                _ => return Err("unsupported value"),
            };
            fields.insert(name.clone(), scalar);
        }
        self.env.rows.insert(variable.to_owned(), fields);
        Ok(())
    }
    pub fn catch_error(&mut self, message: &str) -> bool {
        let Some((target, variable, loop_depth)) = self.handlers.pop() else {
            return false;
        };
        while self.loops.len() > loop_depth {
            if let Some(frame) = self.loops.pop() {
                if let Some(old) = frame.old_row {
                    self.env.rows.insert(frame.variable, old);
                } else {
                    self.env.rows.remove(&frame.variable);
                }
            }
        }
        self.pending = None;
        self.env
            .values
            .insert(variable, Scalar::Text(message.to_owned()));
        self.pc = target;
        true
    }
    pub fn command_result(&mut self, name: String, output: crate::macro_command::Output) {
        self.env
            .values
            .insert(name, Scalar::Integer(i64::from(output.code)));
        self.env
            .values
            .insert("command_stdout".into(), Scalar::Text(output.stdout));
        self.env
            .values
            .insert("command_stderr".into(), Scalar::Text(output.stderr));
    }
    pub fn next(&mut self) -> Result<Action, Error> {
        loop {
            match self.next_inner() {
                Err(error)
                    if !error.message.contains("limit")
                        && !error.message.contains("too large")
                        && self.catch_error(error.message) =>
                {
                    continue
                }
                result => return result,
            }
        }
    }
    fn next_inner(&mut self) -> Result<Action, Error> {
        if self.pending.is_some() {
            return Err(Error {
                line: 0,
                message: "query result required",
            });
        }
        loop {
            let Some((line, instruction)) = self.code.get(self.pc) else {
                return Ok(Action::Done);
            };
            let line = *line;
            if let Some(debug) = self.debug.as_mut() {
                let visible = !matches!(
                    instruction,
                    Instruction::Jump(_)
                        | Instruction::Next(_)
                        | Instruction::TryPush(..)
                        | Instruction::TryPop
                );
                if debug.paused {
                    return Ok(Action::Paused(line));
                }
                if visible
                    && !debug.skip_once
                    && (debug.stepping || debug.breakpoints.contains(&line))
                {
                    debug.paused = true;
                    return Ok(Action::Paused(line));
                }
                if visible {
                    debug.skip_once = false;
                }
            }
            self.steps += 1;
            if self.steps > MAX_STEPS {
                return Err(Error {
                    line,
                    message: "execution step limit",
                });
            }
            if self.steps % 1024 == 0 {
                return Ok(Action::Yield);
            }
            let err = |message| Error { line, message };
            match instruction {
                Instruction::TryPush(target, variable) => {
                    self.handlers
                        .push((*target, variable.clone(), self.loops.len()));
                    self.pc += 1;
                }
                Instruction::TryPop => {
                    self.handlers.pop().ok_or_else(|| err("invalid try"))?;
                    self.pc += 1;
                }
                Instruction::Import(step, variable) => {
                    let action = Action::Import(step.clone(), variable.clone());
                    self.pc += 1;
                    return Ok(action);
                }
                Instruction::AddTimestamp(array, column) => {
                    if self.loops.iter().any(|frame| frame.array == *array) {
                        return Err(err("cannot change array during iteration"));
                    }
                    let stamp = match self.env.values.get("now") {
                        Some(Scalar::DateTime(value)) => value.format("%Y-%m-%d %H:%M:%S").to_string(),
                        _ => return Err(err("invalid clock")),
                    };
                    let result = self.arrays.get_mut(array).ok_or_else(|| err("unknown array"))?;
                    let previous = result.estimated_bytes();
                    let other = self.bytes.saturating_sub(previous);
                    crate::macro_runner::add_timestamp_columns(result, std::slice::from_ref(column), &stamp, MAX_SCRIPT_RESULT_BYTES.saturating_sub(other))
                        .map_err(|code| err(if code == "RESULT_LIMIT" { "result limit" } else { "invalid timestamp column" }))?;
                    self.bytes = other.checked_add(result.estimated_bytes()).ok_or_else(|| err("result limit"))?;
                    self.pc += 1;
                }
                Instruction::Command(variable, command) => {
                    let action = Action::Command(variable.clone(), command.clone());
                    self.pc += 1;
                    return Ok(action);
                }
                Instruction::Assign(name, expr) => {
                    let value = self.env.eval(expr).map_err(err)?;
                    self.env.values.insert(name.clone(), value);
                    self.pc += 1;
                }
                Instruction::Query(name, index) => {
                    self.pending = Some((name.clone(), line, *index));
                    self.pc += 1;
                    return Ok(Action::Query(*index));
                }
                Instruction::Log(expr) => {
                    let text = match self.env.eval(expr).map_err(err)? {
                        Scalar::Text(s) => s,
                        Scalar::Integer(n) => n.to_string(),
                        Scalar::Decimal(n) => n.to_string(),
                        Scalar::Float(n) => n.to_string(),
                        Scalar::Bool(b) => b.to_string(),
                        Scalar::Null => "NULL".into(),
                        Scalar::Date(d) => d.to_string(),
                        Scalar::DateTime(d) => d.to_string(),
                    };
                    if text.is_empty()
                        || text.chars().count() > 500
                        || text.chars().any(char::is_control)
                    {
                        return Err(err("invalid log value"));
                    }
                    if self.log_count >= 256 {
                        return Err(err("log limit"));
                    }
                    self.log_count += 1;
                    self.pc += 1;
                    return Ok(Action::Log(text));
                }
                Instruction::ExportExcel(path, array) => {
                    if !self.arrays.contains_key(array) {
                        return Err(err("unknown array"));
                    }
                    self.pc += 1;
                    return Ok(Action::ExportExcel(path.clone(), array.clone()));
                }
                Instruction::Save(array, table) => {
                    if !self.arrays.contains_key(array) {
                        return Err(err("unknown array"));
                    }
                    self.pc += 1;
                    return Ok(Action::Save(array.clone(), table.clone()));
                }
                Instruction::Compare(table, keys) => {
                    self.pc += 1;
                    return Ok(Action::Compare(table.clone(), keys.clone()));
                }
                Instruction::If(expr, target) => {
                    self.pc = if self.env.condition(expr).map_err(err)? {
                        self.pc + 1
                    } else {
                        *target
                    };
                }
                Instruction::Jump(target) => self.pc = *target,
                Instruction::For(variable, array, end) => {
                    let (variable, array, end) = (variable.clone(), array.clone(), *end);
                    let result = self
                        .arrays
                        .get(&array)
                        .ok_or_else(|| err("unknown array"))?;
                    if result.rows.is_empty() {
                        self.pc = end;
                        continue;
                    }
                    let old_row = self.env.rows.get(&variable).cloned();
                    self.load_row(&array, 0, &variable).map_err(err)?;
                    self.loops.push(Loop {
                        start: self.pc,
                        array,
                        variable,
                        index: 0,
                        old_row,
                    });
                    self.pc += 1;
                }
                Instruction::Next(start) => {
                    let start = *start;
                    let frame = self.loops.last_mut().ok_or_else(|| err("invalid loop"))?;
                    if frame.start != start {
                        return Err(err("invalid loop"));
                    }
                    frame.index += 1;
                    let (array, variable, index) =
                        (frame.array.clone(), frame.variable.clone(), frame.index);
                    if index
                        < self
                            .arrays
                            .get(&array)
                            .ok_or_else(|| err("unknown array"))?
                            .rows
                            .len()
                    {
                        self.load_row(&array, index, &variable).map_err(err)?;
                        self.pc = start + 1;
                    } else {
                        let frame = self.loops.pop().ok_or_else(|| err("invalid loop"))?;
                        if let Some(row) = frame.old_row {
                            self.env.rows.insert(frame.variable, row);
                        } else {
                            self.env.rows.remove(&frame.variable);
                        }
                        self.pc += 1;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v2_timestamp_column_is_bounded_and_cannot_change_an_active_loop() {
        let header = "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n";
        let clock = crate::macro_clock::at("Asia/Tokyo", chrono::Utc::now()).unwrap();
        let p = crate::macro_v2_language::parse(&format!("{header}add column \"executed_at\" = now to rows\n")).unwrap();
        let mut r = Runtime::new(&p); r.set_clock(&clock).unwrap();
        assert_eq!(r.next().unwrap(), Action::Query(0));
        r.supply_query(QueryResult { columns: vec!["id".into()], rows: vec![vec![Value::Int(1)]], ..Default::default() }).unwrap();
        assert_eq!(r.next().unwrap(), Action::Done);
        let rows = r.array("rows").unwrap();
        assert_eq!(rows.columns, ["id", "executed_at"]);
        assert_eq!(rows.rows[0][1], Value::Text(clock.now.clone()));
        let p = crate::macro_v2_language::parse(&format!("{header}for row in rows\nadd column \"x\" = now to rows\nend\n")).unwrap();
        let mut r = Runtime::new(&p); r.set_clock(&clock).unwrap();
        assert_eq!(r.next().unwrap(), Action::Query(0));
        r.supply_query(QueryResult { columns: vec!["id".into()], rows: vec![vec![Value::Int(1)]], ..Default::default() }).unwrap();
        assert_eq!(r.next().unwrap_err().message, "cannot change array during iteration");
        let p = crate::macro_v2_language::parse(&format!("{header}add column \"ID\" = now to rows\n")).unwrap();
        let mut r = Runtime::new(&p); r.set_clock(&clock).unwrap();
        assert_eq!(r.next().unwrap(), Action::Query(0));
        r.supply_query(QueryResult { columns: vec!["id".into()], rows: vec![vec![Value::Int(1)]], ..Default::default() }).unwrap();
        assert_eq!(r.next().unwrap_err().message, "invalid timestamp column");
    }
    #[test]
    fn try_catches_expression_errors_and_nested_handlers_without_losing_outer_handler() {
        let source="veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\ntry\ntry\nx = missing\ncatch inner\nlog inner\nend\ny = missing_again\ncatch outer\nlog outer\nend\nlog \"finished\"\n";
        let program = crate::macro_v2_language::parse(source).unwrap();
        let mut runtime = Runtime::new(&program);
        assert!(
            matches!(runtime.next().unwrap(), Action::Log(message) if message=="unknown variable")
        );
        assert!(
            matches!(runtime.next().unwrap(), Action::Log(message) if message=="unknown variable")
        );
        assert!(matches!(runtime.next().unwrap(), Action::Log(message) if message=="finished"));
        assert_eq!(runtime.next().unwrap(), Action::Done);
    }
    #[test]
    fn catch_unwinds_nested_loop_and_preserves_outer_iteration_variable() {
        let source="veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nfor outer in rows\ntry\nfor inner in rows\nx = missing\nend\ncatch problem\nlog outer.id\nend\nend\n";
        let program=crate::macro_v2_language::parse(source).unwrap();
        let mut runtime=Runtime::new(&program);
        assert_eq!(runtime.next().unwrap(),Action::Query(0));
        runtime.supply_query(QueryResult {columns:vec!["id".into()], rows:vec![vec![Value::Int(1)],vec![Value::Int(2)]],..Default::default()}).unwrap();
        assert_eq!(runtime.next().unwrap(),Action::Log("1".into()));
        assert_eq!(runtime.next().unwrap(),Action::Log("2".into()));
        assert_eq!(runtime.next().unwrap(),Action::Done);
    }
    #[test]
    fn debug_pauses_steps_and_inspects_scalars_and_arrays_without_evaluating_code() {
        let source="veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\namount = 42\nrows = query \"q\"\nfor row in rows\nlog row.name\nend\n";
        let p = crate::macro_v2_language::parse(source).unwrap();
        let mut r = Runtime::new(&p);
        r.enable_debug([7]);
        assert_eq!(r.next().unwrap(), Action::Paused(4));
        assert!(r.debug_inspect("amount").is_err());
        r.debug_resume(true).unwrap();
        assert_eq!(r.next().unwrap(), Action::Paused(5));
        assert!(
            matches!(r.debug_inspect("amount").unwrap(),DebugValue::Scalar { value } if value=="42")
        );
        r.debug_resume(false).unwrap();
        assert_eq!(r.next().unwrap(), Action::Query(0));
        r.supply_query(QueryResult {
            columns: vec!["name".into()],
            rows: vec![vec![Value::Text("Alice".into())]],
            ..Default::default()
        })
        .unwrap();
        assert_eq!(r.next().unwrap(), Action::Paused(7));
        assert!(matches!(
            r.debug_inspect("rows").unwrap(),
            DebugValue::Table { total_rows: 1, .. }
        ));
        assert!(
            matches!(r.debug_inspect("row.name").unwrap(),DebugValue::Scalar { value } if value=="Alice")
        );
        assert!(r.debug_inspect("row.name() ").is_err());
        r.debug_resume(false).unwrap();
        assert_eq!(r.next().unwrap(), Action::Log("Alice".into()));
        assert_eq!(r.next().unwrap(), Action::Done);
    }
    #[test]
    fn array_loop_executes_only_matching_branch_and_preserves_large_integers() {
        let source = "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\n売上一覧 = query \"q\"\n基準 = 1000000\nfor 売上 in 売上一覧\nif 売上.金額 >= 基準\nlog 売上.取引先\nend\nend\n";
        let program = crate::macro_v2_language::parse(source).unwrap();
        let mut r = Runtime::new(&program);
        assert_eq!(r.next().unwrap(), Action::Query(0));
        r.supply_query(QueryResult {
            columns: vec!["金額".into(), "取引先".into()],
            rows: vec![
                vec![Value::Int(999), Value::Text("small".into())],
                vec![
                    Value::Int(9_007_199_254_740_993),
                    Value::Text("large".into()),
                ],
            ],
            ..Default::default()
        })
        .unwrap();
        assert_eq!(r.next().unwrap(), Action::Log("large".into()));
        assert_eq!(r.next().unwrap(), Action::Done);
    }
    #[test]
    fn rejects_duplicate_columns_and_truncated_results() {
        let p = crate::macro_v2_language::parse(
            "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\na = query \"q\"\n",
        )
        .unwrap();
        for result in [
            QueryResult {
                columns: vec!["a".into(), "a".into()],
                ..Default::default()
            },
            QueryResult {
                truncated: true,
                ..Default::default()
            },
        ] {
            let mut r = Runtime::new(&p);
            r.next().unwrap();
            assert!(r.supply_query(result).is_err());
        }
    }

    #[test]
    fn log_limits_are_rejected_before_history_write() {
        let p=crate::macro_v2_language::parse("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\na = query \"q\"\nfor row in a\nlog row.v\nend\n").unwrap();
        let mut r = Runtime::new(&p);
        assert_eq!(r.next().unwrap(), Action::Query(0));
        r.supply_query(QueryResult {
            columns: vec!["v".into()],
            rows: (0..257).map(|_| vec![Value::Text("x".into())]).collect(),
            ..Default::default()
        })
        .unwrap();
        for _ in 0..256 {
            assert_eq!(r.next().unwrap(), Action::Log("x".into()));
        }
        assert_eq!(r.next().unwrap_err().message, "log limit");
        for value in ["".to_owned(), "bad\nline".to_owned(), "x".repeat(501)] {
            let mut r = Runtime::new(&p);
            r.next().unwrap();
            r.supply_query(QueryResult {
                columns: vec!["v".into()],
                rows: vec![vec![Value::Text(value)]],
                ..Default::default()
            })
            .unwrap();
            assert_eq!(r.next().unwrap_err().message, "invalid log value");
        }
    }

    #[test]
    fn nested_loops_yield_cooperatively_and_stop_at_execution_limit() {
        let p=crate::macro_v2_language::parse("veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nfor outer in rows\nfor inner in rows\nvalue = inner.x\nend\nend\n").unwrap();
        let mut r = Runtime::new(&p);
        assert_eq!(r.next().unwrap(), Action::Query(0));
        r.supply_query(QueryResult {
            columns: vec!["x".into()],
            rows: (0..1200).map(|n| vec![Value::Int(n)]).collect(),
            ..Default::default()
        })
        .unwrap();
        let mut yields = 0;
        loop {
            match r.next() {
                Ok(Action::Yield) => yields += 1,
                Err(error) => {
                    assert_eq!(error.message, "execution step limit");
                    break;
                }
                other => panic!("unexpected action: {other:?}"),
            }
        }
        assert!(yields > 100);
    }
}
