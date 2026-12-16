//! Review protected SQL before sending it to the database.
use crate::{drivers, sqlutil, ConnConfig, DbKind, Error, QueryResult, Result};
use sha2::{Digest, Sha256};
use sqlparser::{
    ast::*,
    dialect::{
        Dialect, GenericDialect, MsSqlDialect, MySqlDialect, OracleDialect, PostgreSqlDialect,
        SQLiteDialect,
    },
    parser::Parser,
    tokenizer::{Token, Tokenizer},
};
use std::{future::Future, ops::ControlFlow, pin::Pin};

pub(crate) const MAX_ROWS: usize = 5_000;
pub const MAX_CONFIGURED_ROWS: usize = 1_000_000;

#[derive(Clone, Copy)]
pub struct ReviewLimit(Option<usize>);

impl Default for ReviewLimit {
    fn default() -> Self {
        Self(Some(MAX_ROWS))
    }
}

impl ReviewLimit {
    pub fn from_saved(value: Option<&serde_json::Value>) -> Self {
        match value {
            Some(value) if value.as_str() == Some("unlimited") => Self(None),
            Some(value) => value
                .as_u64()
                .filter(|n| (1..=MAX_CONFIGURED_ROWS as u64).contains(n))
                .map(|n| Self(Some(n as usize)))
                .unwrap_or_default(),
            None => Self::default(),
        }
    }

    pub(crate) fn max_rows(self) -> Option<usize> {
        self.0
    }
    pub fn unlimited(self) -> bool {
        self.0.is_none()
    }
}

pub type Reviewer<'a> =
    dyn FnMut(Preview) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + 'a;

#[derive(serde::Serialize)]
pub struct Preview {
    pub target_name: String,
    pub table: String,
    pub operation: &'static str,
    pub rows: Option<usize>,
    pub object_names: Option<String>,
    pub unverified: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison_reason: Option<String>,
    pub before: QueryResult,
    pub after: QueryResult,
}

/// Count only identifiers that the dialect parser proves are harmless in the
/// statement's syntax. Everything not proven by the parser remains subject to
/// the conservative keyword checks below.
fn select_identifier_allowances(config: &ConnConfig, sql: &str) -> std::collections::HashMap<String, usize> {
    let dialect: &dyn Dialect = match config.kind {
        DbKind::Postgres => &PostgreSqlDialect {},
        DbKind::Mssql => &MsSqlDialect {},
        DbKind::Mysql => &MySqlDialect {},
        DbKind::Odbc if drivers::uses_access_sql(config) => &MsSqlDialect {},
        DbKind::Sqlite => &SQLiteDialect {},
        _ => &GenericDialect {},
    };
    let Ok(statements) = Parser::parse_sql(dialect, sql) else { return Default::default(); };
    let [Statement::Query(query)] = statements.as_slice() else { return Default::default(); };
    if query.with.is_some() || !matches!(query.body.as_ref(), SetExpr::Select(_)) {
        return Default::default();
    }
    #[derive(Default)]
    struct Allowed(std::collections::HashMap<String, usize>);
    impl Allowed {
        fn identifier(&mut self, ident: &Ident) {
            let word = ident.value.to_ascii_lowercase();
            if ident.quote_style.is_none() && ["merge", "exec", "execute", "call", "replace", "upsert", "commit", "rollback", "into"].contains(&word.as_str()) {
                *self.0.entry(word).or_default() += 1;
            }
        }
    }
    impl Visitor for Allowed {
        type Break = ();
        fn pre_visit_select(&mut self, select: &Select) -> ControlFlow<Self::Break> {
            for item in &select.projection {
                if let SelectItem::ExprWithAlias { alias, .. } = item {
                    self.identifier(alias);
                }
            }
            ControlFlow::Continue(())
        }
        fn pre_visit_expr(&mut self, expr: &Expr) -> ControlFlow<Self::Break> {
            match expr {
                Expr::Identifier(ident) => self.identifier(ident),
                Expr::CompoundIdentifier(parts) => for ident in parts { self.identifier(ident); },
                _ => {}
            }
            if let Expr::Function(function) = expr {
                if let [part] = function.name.0.as_slice() {
                    if let Some(name) = part.as_ident() {
                        if name.quote_style.is_none() && name.value.eq_ignore_ascii_case("replace") {
                            *self.0.entry("replace".into()).or_default() += 1;
                        }
                    }
                }
            }
            ControlFlow::Continue(())
        }
    }
    let mut allowed = Allowed::default();
    let _ = query.visit(&mut allowed);
    allowed.0
}

/// Recognize statements for which the editor cannot preview the affected rows.
/// This classifies visible SQL, not the effects of functions, views or triggers.
pub(crate) fn needs_unverified_review(config: &ConnConfig, sql: &str) -> bool {
    let masked = if drivers::uses_access_sql(config) {
        sqlutil::mask_access(sql)
    } else {
        match config.kind {
            DbKind::Postgres => sqlutil::mask_postgres(sql),
            DbKind::Mssql => sqlutil::mask_mssql(sql),
            _ => sqlutil::mask(sql),
        }
    };
    let text = masked.to_ascii_lowercase();
    let words: Vec<_> = text
        .split(|c: char| {
            !c.is_alphanumeric() && c != '_' && c != '$' && c != '@' && c != '#' && c != ':'
        })
        .filter(|word| !word.is_empty())
        .collect();
    let first = words.first().copied().unwrap_or_default();
    if words.is_empty() {
        return !text.trim().is_empty();
    }
    let ambiguous = ["merge", "exec", "execute", "call", "replace", "upsert", "commit", "rollback", "into"];
    let allowances = if first == "select" && words[1..].iter().any(|word| ambiguous.contains(word)) {
        select_identifier_allowances(config, sql)
    } else {
        Default::default()
    };
    let has = |keywords: &[&str]| keywords.iter().any(|keyword| {
        words[1..].iter().filter(|word| **word == *keyword).count()
            > allowances.get(*keyword).copied().unwrap_or(0)
    });
    let routine_or_merge = has(&["merge", "exec", "execute", "call"]);
    match first {
        // Keep the existing fail-closed row and destructive-DDL review.
        "update" | "delete" | "drop" | "truncate" => false,
        "select" | "with" | "values" | "table" | "show" | "describe" | "desc" => {
            let ordinary_cte_insert = first == "with"
                && has(&["insert"])
                && words.iter().filter(|word| **word == "into").count() == 1;
            routine_or_merge
                || (ordinary_cte_insert && has(&["update"]))
                || has(&["replace", "upsert", "commit", "rollback"])
                || (has(&["into"]) && !ordinary_cte_insert)
                || words.windows(3).any(|w| w == ["next", "value", "for"])
                || has(&["nextval"])
                || config.kind == DbKind::Mssql && has(&["create", "alter", "grant", "revoke"])
        }
        // Plain INSERT retains the existing path. Conflict clauses can replace
        // or update existing rows, so their effects must receive explicit review.
        "insert" => routine_or_merge
            || has(&["replace", "update"])
            || words.iter().filter(|word| **word == "into").count() > 1,
        "create" => {
            !matches!(
                words.get(1).copied(),
                Some("table" | "index" | "unique" | "temp" | "temporary")
            ) || routine_or_merge
                || has(&["select", "replace"])
        }
        "pragma" => {
            !matches!(
                words.last().copied(),
                Some("query_only" | "user_version" | "schema_version")
            ) || text.contains(['=', '('])
        }
        "explain" => !sqlutil::is_read_only_safe_masked(&text),
        "begin" => {
            !matches!(
                &words[..],
                ["begin"]
                    | ["begin", "transaction"]
                    | ["begin", "tran"]
                    | ["begin", "deferred"]
                    | ["begin", "immediate"]
                    | ["begin", "exclusive"]
            ) || drivers::uses_oracle_sql(config)
        }
        "start" => words.get(1) != Some(&"transaction") || routine_or_merge,
        "commit" | "rollback" | "savepoint" | "release" => routine_or_merge || has(&["into"]),
        _ => true,
    }
}

/// Extract a single MySQL insert/replace target without guessing identifier syntax.
/// Unknown shapes are refused because their transactional engine cannot be checked.
pub(crate) fn mysql_unverified_insert_target(sql: &str) -> Result<Option<String>> {
    let masked = sqlutil::mask(sql);
    let first = sqlutil::first_word_masked(&masked);
    if first != "insert" && first != "replace" { return Ok(None); }
    let statements = Parser::parse_sql(&MySqlDialect {}, sql).map_err(|_| unsupported())?;
    let [Statement::Insert(insert)] = statements.as_slice() else { return Err(unsupported()); };
    let TableObject::TableName(name) = &insert.table else { return Err(unsupported()); };
    if name.0.is_empty() || name.0.len() > 2 || name.0.iter().any(|part| part.as_ident().is_none()) { return Err(unsupported()); }
    Ok(Some(name.to_string()))
}

/// Verify explicit TRIGGER access before SHOW TRIGGERS: some servers silently
/// return no rows when triggers are hidden by insufficient privileges.
pub(crate) fn mysql_target_trigger_queries(table: &str) -> Result<(String, String, String)> {
    let sql = format!("SELECT * FROM {table}");
    let statements = Parser::parse_sql(&MySqlDialect {}, &sql).map_err(|_| unsupported())?;
    let [Statement::Query(query)] = statements.as_slice() else { return Err(unsupported()); };
    let SetExpr::Select(select) = query.body.as_ref() else { return Err(unsupported()); };
    let [source] = select.from.as_slice() else { return Err(unsupported()); };
    let TableFactor::Table { name, alias: None, .. } = &source.relation else { return Err(unsupported()); };
    if !source.joins.is_empty() || name.0.is_empty() || name.0.len() > 2 { return Err(unsupported()); }
    let Some(last) = name.0.last().and_then(|part| part.as_ident()) else { return Err(unsupported()); };
    let table_hex = last.value.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();
    let (schema, schema_value) = if name.0.len() == 2 {
        let Some(first) = name.0[0].as_ident() else { return Err(unsupported()); };
        let hex = first.value.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();
        (format!(" FROM {first}"), format!("0x{hex}"))
    } else { (String::new(), "DATABASE()".to_owned()) };
    let grantee = "CONCAT(CHAR(39), REPLACE(SUBSTRING_INDEX(CURRENT_USER(), '@', 1), CHAR(39), CONCAT(CHAR(39), CHAR(39))), CHAR(39), '@', CHAR(39), REPLACE(SUBSTRING_INDEX(CURRENT_USER(), '@', -1), CHAR(39), CONCAT(CHAR(39), CHAR(39))), CHAR(39))";
    // MariaDB stores literal schema-level GRANT patterns with escaped '_' and '%'.
    // Match only the exact encoded identifier, without interpreting wildcards.
    let mariadb_literal_schema = format!(
        "REPLACE(REPLACE(REPLACE(CONVERT({schema_value} USING utf8mb4), CHAR(92), CONCAT(CHAR(92), CHAR(92))), CHAR(95), CONCAT(CHAR(92), CHAR(95))), CHAR(37), CONCAT(CHAR(92), CHAR(37)))"
    );
    let schema_matches = format!(
        "(TABLE_SCHEMA={schema_value} OR (LOCATE('MariaDB', VERSION()) > 0 AND BINARY TABLE_SCHEMA=BINARY {mariadb_literal_schema}))"
    );
    // Accept only privileges proven by the server, directly or through an
    // active role. Unrecognizable grants fail closed.
    let privilege = format!("SELECT COUNT(*) FROM (SELECT GRANTEE FROM information_schema.USER_PRIVILEGES WHERE PRIVILEGE_TYPE='TRIGGER' UNION ALL SELECT GRANTEE FROM information_schema.SCHEMA_PRIVILEGES WHERE PRIVILEGE_TYPE='TRIGGER' AND {schema_matches} UNION ALL SELECT GRANTEE FROM information_schema.TABLE_PRIVILEGES WHERE PRIVILEGE_TYPE='TRIGGER' AND TABLE_SCHEMA={schema_value} AND TABLE_NAME=0x{table_hex}) AS trigger_grants WHERE GRANTEE={grantee}");
    // MySQL exposes table-level role grants separately; ordinary privilege
    // views show only direct grants. Join to active roles to exclude inactive grants.
    let role_privilege = format!("SELECT COUNT(*) FROM information_schema.ROLE_TABLE_GRANTS AS g JOIN information_schema.ENABLED_ROLES AS e ON g.GRANTEE=e.ROLE_NAME AND g.GRANTEE_HOST=e.ROLE_HOST WHERE g.PRIVILEGE_TYPE='TRIGGER' AND g.TABLE_SCHEMA={schema_value} AND g.TABLE_NAME=0x{table_hex}");
    Ok((format!("SHOW TRIGGERS{schema} WHERE `Table` = 0x{table_hex}"), privilege, role_privilege))
}

/// Return an explicit schema, if one was supplied in the parsed target.
pub(crate) fn mysql_target_schema(table: &str) -> Result<Option<String>> {
    let statements = Parser::parse_sql(&MySqlDialect {}, &format!("SELECT * FROM {table}")).map_err(|_| unsupported())?;
    let [Statement::Query(query)] = statements.as_slice() else { return Err(unsupported()); };
    let SetExpr::Select(select) = query.body.as_ref() else { return Err(unsupported()); };
    let [source] = select.from.as_slice() else { return Err(unsupported()); };
    let TableFactor::Table { name, alias: None, .. } = &source.relation else { return Err(unsupported()); };
    if !source.joins.is_empty() || name.0.is_empty() || name.0.len() > 2 { return Err(unsupported()); }
    if name.0.len() == 1 { return Ok(None); }
    Ok(Some(name.0[0].as_ident().ok_or_else(unsupported)?.value.clone()))
}

/// Extract the exact target table identifier after parsing its qualified name.
pub(crate) fn mysql_target_table(table: &str) -> Result<String> {
    let statements = Parser::parse_sql(&MySqlDialect {}, &format!("SELECT * FROM {table}")).map_err(|_| unsupported())?;
    let [Statement::Query(query)] = statements.as_slice() else { return Err(unsupported()); };
    let SetExpr::Select(select) = query.body.as_ref() else { return Err(unsupported()); };
    let [source] = select.from.as_slice() else { return Err(unsupported()); };
    let TableFactor::Table { name, alias: None, .. } = &source.relation else { return Err(unsupported()); };
    if !source.joins.is_empty() || name.0.is_empty() || name.0.len() > 2 { return Err(unsupported()); }
    Ok(name.0.last().and_then(|part| part.as_ident()).ok_or_else(unsupported)?.value.clone())
}

/// Accept a parsed exact schema-wide grant or, when requested, an exact table
/// grant. Any partial revoke fails closed; global grants remain unsupported.
pub(crate) fn mysql_grants_prove_schema_trigger(grants: &[String], schema: &str, target: Option<&str>) -> bool {
    if grants.iter().any(|grant| grant.trim_start().to_ascii_uppercase().starts_with("REVOKE ")) { return false; }
    grants.iter().any(|grant| {
        let Ok(statements) = Parser::parse_sql(&MySqlDialect {}, grant) else { return false; };
        let [Statement::Grant(grant)] = statements.as_slice() else { return false; };
        let permitted = match &grant.privileges { Privileges::All { .. } => true, Privileges::Actions(actions) => actions.iter().any(|a| matches!(a, Action::Trigger)) };
        let Some(GrantObjects::Tables(objects)) = &grant.objects else { return false; };
        permitted && objects.iter().any(|object| {
            let [database, star] = object.0.as_slice() else { return false; };
            let (Some(database), Some(star)) = (database.as_ident(), star.as_ident()) else { return false; };
            database.value == schema && ((star.value == "*" && star.quote_style.is_none()) || (target == Some(star.value.as_str()) && (star.value != "*" || star.quote_style.is_some())))
        })
    })
}

/// A strictly limited INSERT VALUES shape suitable for later comparison.
/// SQL with conflict actions, expressions or INSERT SELECT is left for the
/// explicitly reviewed fallback until those cases can be verified separately.
#[derive(Debug)]
pub(crate) struct InsertValuesPlan {
    pub table: String,
    pub table_ident: Option<String>,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Expr>>,
}

impl InsertValuesPlan {
    /// Build read-only previews of literal/parameter values. This is a
    /// proposed input, not the stored row (defaults and DB coercion may differ).
    pub(crate) fn preview_selects(&self, config: &ConnConfig, limit: ReviewLimit) -> Result<Vec<String>> {
        if self.columns.is_empty() || self.rows.is_empty() || limit.max_rows().is_some_and(|max| self.rows.len() > max) {
            return Err(Error::ComparisonUnavailable("このSQLは自動比較の対象にできません。".into()));
        }
        let aliases = self.columns.iter().map(|name| crate::federated_names::quoted(drivers::identifier_kind(config), std::slice::from_ref(name))).collect::<Result<Vec<_>>>()?;
        self.rows.iter().map(|row| {
            if row.len() != aliases.len() { return Err(unsupported()); }
            Ok(format!("SELECT {}", row.iter().zip(&aliases).map(|(value, alias)| format!("{value} AS {alias}")).collect::<Vec<_>>().join(", ")))
        }).collect()
    }
}

pub(crate) fn insert_values_plan(config: &ConnConfig, sql: &str) -> Result<Option<InsertValuesPlan>> {
    let dialect: &dyn Dialect = match config.kind {
        DbKind::Sqlite => &SQLiteDialect {}, DbKind::Postgres => &PostgreSqlDialect {},
        _ => return Ok(None),
    };
    let parsed = Parser::parse_sql(dialect, sql).map_err(|_| unsupported())?;
    let [Statement::Insert(insert)] = parsed.as_slice() else { return Ok(None); };
    let TableObject::TableName(name) = &insert.table else { return Ok(None); };
    if !insert.into || name.0.is_empty() || name.0.len() > 2 || name.0.iter().any(|p| p.as_ident().is_none())
        || insert.or.is_some() || insert.ignore || insert.overwrite || insert.by_name
        || insert.table_alias.is_some() || insert.on.is_some() || insert.returning.is_some()
        || insert.output.is_some() || insert.replace_into || insert.partitioned.is_some()
        || !insert.assignments.is_empty() || !insert.after_columns.is_empty()
        || insert.overriding.is_some() || insert.priority.is_some() || insert.insert_alias.is_some()
        || insert.settings.is_some() || insert.format_clause.is_some() || insert.multi_table_insert_type.is_some()
        || !insert.multi_table_into_clauses.is_empty() || !insert.multi_table_when_clauses.is_empty()
        || insert.multi_table_else_clause.is_some() || !insert.optimizer_hints.is_empty() {
        return Ok(None);
    }
    let Some(source) = &insert.source else { return Ok(None); };
    if source.with.is_some() || source.order_by.is_some() || source.limit_clause.is_some()
        || source.fetch.is_some() || !source.locks.is_empty() || source.for_clause.is_some()
        || source.settings.is_some() || source.format_clause.is_some() || !source.pipe_operators.is_empty() {
        return Ok(None);
    }
    let SetExpr::Values(values) = source.body.as_ref() else { return Ok(None); };
    if values.rows.is_empty() || values.rows.len() > MAX_CONFIGURED_ROWS { return Ok(None); }
    let mut columns = Vec::with_capacity(insert.columns.len());
    for name in &insert.columns {
        let [part] = name.0.as_slice() else { return Ok(None); };
        let Some(ident) = part.as_ident() else { return Ok(None); };
        if columns.iter().any(|value: &String| value.eq_ignore_ascii_case(&ident.value)) { return Ok(None); }
        columns.push(ident.value.clone());
    }
    let mut rows=Vec::with_capacity(values.rows.len());
    let expected_width = values.rows[0].len();
    for row in &values.rows {
        if row.is_empty() || row.len()!=expected_width || (!columns.is_empty() && row.len()!=columns.len()) { return Ok(None); }
        let supported = row.iter().all(|expr| match expr {
            Expr::Value(value) => match &value.value {
                sqlparser::ast::Value::Number(_, _) | sqlparser::ast::Value::SingleQuotedString(_)
                    | sqlparser::ast::Value::Boolean(_) | sqlparser::ast::Value::Null => true,
                sqlparser::ast::Value::Placeholder(name) => name.strip_prefix(':')
                    .is_some_and(|name| !name.is_empty() && sqlutil::find_params(&format!(":{name}")) == [name]),
                _ => false,
            },
            Expr::UnaryOp {op: UnaryOperator::Plus | UnaryOperator::Minus, expr} => matches!(expr.as_ref(), Expr::Value(value) if matches!(&value.value, sqlparser::ast::Value::Number(_, _))),
            _ => false,
        });
        if !supported { return Ok(None); }
        rows.push(row.iter().cloned().collect());
    }
    let table_ident = if name.0.len()==1 { name.0[0].as_ident().map(|value|value.value.clone()) } else { None };
    Ok(Some(InsertValuesPlan { table: name.to_string(), table_ident, columns, rows }))
}

pub(crate) enum Plan {
    Rows(RowPlan),
    Destructive {
        operation: &'static str,
        statement: String,
        object_names: String,
    },
}

/// Actual before/after data produced by an uncommitted reviewed write.
#[derive(Debug, serde::Serialize)]
pub struct ComparedWrite {
    pub result: QueryResult,
    pub before: QueryResult,
    pub after: QueryResult,
    pub keys: Vec<usize>,
    pub comparison: crate::comparison::Comparison,
}

/// Per-statement outcome for scripts using automatic write comparison.
#[derive(Debug)]
pub struct AutomaticWriteOutcome {
    pub statement: String,
    pub result: Result<AutomaticWriteResult>,
}

#[derive(Debug)]
pub enum AutomaticWriteResult {
    Normal(QueryResult),
    Compared(ComparedWrite),
    /// The user explicitly accepted execution without an automatic comparison.
    Uncompared(QueryResult),
}

pub(crate) struct RowPlan {
    pub sql: String,
    pub verify_sql: String,
    pub count_sql: String,
    pub mysql_table_ddl: Option<String>,
    pub(crate) table: String,
    assignments: Vec<String>,
}

fn unsupported() -> Error {
    Error::Unsupported("事前確認できない更新SQLです。単一テーブルに対し、WHEREと列・リテラル・パラメーターによる条件や計算式を指定してください".into())
}

fn unknown_ddl_target() -> Error {
    Error::Sql("DROP・TRUNCATEの対象名を確認できなかったため、実行を中止しました。構文と対象名を確認してください".into())
}

fn ddl_name(name: &ObjectName) -> Result<String> {
    if name.0.is_empty()
        || name.0.iter().any(|part| {
            part.as_ident()
                .is_none_or(|id| id.value.is_empty() || id.value.chars().any(char::is_control))
        })
    {
        return Err(unknown_ddl_target());
    }
    Ok(name.to_string())
}

fn ddl_name_on(name: &ObjectName, table: Option<&ObjectName>) -> Result<String> {
    let name = ddl_name(name)?;
    match table {
        Some(table) => Ok(format!("{name} ON {}", ddl_name(table)?)),
        None => Ok(name),
    }
}

fn routine_name(routine: &FunctionDesc) -> Result<String> {
    ddl_name(&routine.name)?;
    let signature = routine.to_string();
    if signature.chars().any(char::is_control) {
        return Err(unknown_ddl_target());
    }
    Ok(signature)
}

// Some Oracle storage clauses are outside sqlparser's generic AST. Strip only
// an exact Oracle suffix when identifying the table. Execute the original SQL.
fn oracle_table_ddl(sql: &str, truncate: bool) -> Option<Statement> {
    let dialect = OracleDialect {};
    let mut tokens = Tokenizer::new(&dialect, sql).tokenize().ok()?;
    tokens.retain(|token| !matches!(token, Token::Whitespace(_)));
    if tokens.last() == Some(&Token::SemiColon) {
        tokens.pop();
    }
    let keyword = |token: &Token, word: &str| matches!(token, Token::Word(token) if token.quote_style.is_none() && token.value.eq_ignore_ascii_case(word));
    let [verb, table, ..] = tokens.as_slice() else {
        return None;
    };
    if !keyword(verb, if truncate { "TRUNCATE" } else { "DROP" }) || !keyword(table, "TABLE") {
        return None;
    }
    let original_count = tokens.len();
    let mut remove_suffix = |words: &[&str]| {
        if tokens.len() >= words.len() + 3
            && tokens[tokens.len() - words.len()..]
                .iter()
                .zip(words)
                .all(|(token, word)| keyword(token, word))
        {
            tokens.truncate(tokens.len() - words.len());
            return true;
        }
        false
    };
    if truncate {
        remove_suffix(&["CASCADE"]);
        if !remove_suffix(&["DROP", "ALL", "STORAGE"]) && !remove_suffix(&["DROP", "STORAGE"]) {
            remove_suffix(&["REUSE", "STORAGE"]);
        }
        if !remove_suffix(&["PRESERVE", "MATERIALIZED", "VIEW", "LOG"]) {
            remove_suffix(&["PURGE", "MATERIALIZED", "VIEW", "LOG"]);
        }
    } else {
        remove_suffix(&["PURGE"]);
        remove_suffix(&["CASCADE", "CONSTRAINTS"]);
    }
    if tokens.len() == original_count {
        return None;
    }
    let parsed = Parser::new(&dialect)
        .with_tokens(tokens)
        .parse_statements()
        .ok()?;
    let [statement]: [Statement; 1] = parsed.try_into().ok()?;
    match &statement {
        Statement::Drop {
            object_type: ObjectType::Table,
            names,
            cascade: false,
            restrict: false,
            purge: false,
            ..
        } if !truncate && names.len() == 1 => Some(statement),
        Statement::Truncate(item)
            if truncate
                && item.table_names.len() == 1
                && item.cascade.is_none()
                && item.identity.is_none()
                && item.partitions.is_none()
                && item.on_cluster.is_none()
                && !item.table_names[0].only
                && !item.table_names[0].has_asterisk =>
        {
            Some(statement)
        }
        _ => None,
    }
}

fn destructive_plan(
    config: &ConnConfig,
    dialect: &dyn Dialect,
    sql: &str,
    truncate: bool,
) -> Result<Plan> {
    let oracle = drivers::uses_oracle_sql(config);
    // The Oracle-specific parser is limited to this DDL path.
    let dialect = if oracle {
        &OracleDialect {} as &dyn Dialect
    } else {
        dialect
    };
    let statement = Parser::parse_sql(dialect, sql)
        .ok()
        .and_then(|items| <[Statement; 1]>::try_from(items).ok())
        .map(|[statement]| statement)
        .or_else(|| {
            if oracle {
                oracle_table_ddl(sql, truncate)
            } else {
                None
            }
        })
        .ok_or_else(unknown_ddl_target)?;
    let targets: Vec<String> = match &statement {
        Statement::Drop { names, table, .. } if !truncate => names
            .iter()
            .map(|name| ddl_name_on(name, table.as_ref()))
            .collect::<Result<_>>()?,
        Statement::DropFunction(function) if !truncate => function
            .func_desc
            .iter()
            .map(routine_name)
            .collect::<Result<_>>()?,
        Statement::DropProcedure { proc_desc, .. } if !truncate => {
            proc_desc.iter().map(routine_name).collect::<Result<_>>()?
        }
        Statement::DropTrigger(trigger) if !truncate => vec![ddl_name_on(
            &trigger.trigger_name,
            trigger.table_name.as_ref(),
        )?],
        Statement::Truncate(item) if truncate => item
            .table_names
            .iter()
            .map(|target| ddl_name(&target.name))
            .collect::<Result<_>>()?,
        _ => return Err(unknown_ddl_target()),
    };
    if targets.is_empty() {
        return Err(unknown_ddl_target());
    }
    Ok(Plan::Destructive {
        operation: if truncate { "truncate" } else { "drop" },
        statement: sql.to_owned(),
        object_names: targets.join(", "),
    })
}

fn expression(expr: &Expr) -> Result<()> {
    let check = visit_expressions(expr, |part| {
        let allowed = match part {
            Expr::Identifier(_)
            | Expr::CompoundIdentifier(_)
            | Expr::Value(_)
            | Expr::Nested(_)
            | Expr::IsNull(_)
            | Expr::IsNotNull(_)
            | Expr::In {
                target: InTarget::List(_),
                global: false,
                ..
            }
            | Expr::Between { .. }
            | Expr::Like { .. }
            | Expr::ILike { .. } => true,
            Expr::UnaryOp { op, .. } => matches!(
                op,
                UnaryOperator::Plus | UnaryOperator::Minus | UnaryOperator::Not
            ),
            Expr::BinaryOp { op, .. } => matches!(
                op,
                BinaryOperator::Plus
                    | BinaryOperator::Minus
                    | BinaryOperator::Multiply
                    | BinaryOperator::Divide
                    | BinaryOperator::Modulo
                    | BinaryOperator::StringConcat
                    | BinaryOperator::Gt
                    | BinaryOperator::Lt
                    | BinaryOperator::GtEq
                    | BinaryOperator::LtEq
                    | BinaryOperator::Eq
                    | BinaryOperator::NotEq
                    | BinaryOperator::And
                    | BinaryOperator::Or
            ),
            _ => false,
        };
        if allowed {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    });
    if check.is_break() {
        Err(unsupported())
    } else {
        Ok(())
    }
}

fn table(source: &TableWithJoins) -> Result<(String, String)> {
    let TableFactor::Table {
        name, alias: None, ..
    } = &source.relation
    else {
        return Err(unsupported());
    };
    let full = name.to_string();
    if !source.joins.is_empty() || source.relation.to_string() != full {
        return Err(unsupported());
    }
    let short = name
        .0
        .last()
        .and_then(|part| part.as_ident())
        .ok_or_else(unsupported)?
        .to_string();
    Ok((full, short))
}

pub(crate) fn plan(config: &ConnConfig, sql: &str) -> Result<Option<Plan>> {
    let (dialect, masked): (&dyn Dialect, _) = match config.kind {
        DbKind::Postgres => (&PostgreSqlDialect {}, sqlutil::mask_postgres(sql)),
        DbKind::Mssql => (&MsSqlDialect {}, sqlutil::mask_mssql(sql)),
        DbKind::Mysql => (&MySqlDialect {}, sqlutil::mask(sql)),
        DbKind::Odbc if drivers::uses_access_sql(config) => {
            (&MsSqlDialect {}, sqlutil::mask_access(sql))
        }
        DbKind::Sqlite => (&SQLiteDialect {}, sqlutil::mask(sql)),
        _ => (&GenericDialect {}, sqlutil::mask(sql)),
    };
    if config.kind == DbKind::Mysql && (sql.contains("/*!") || sql.contains("/*M!")) {
        return Err(unsupported());
    }
    let mut words = masked
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '$')
        .filter(|word| !word.is_empty());
    let first = words.next().unwrap_or_default();
    let is_write = |w: &str| {
        ["update", "delete", "drop", "truncate"]
            .iter()
            .any(|word| w.eq_ignore_ascii_case(word))
    };
    if !is_write(first) && !words.any(is_write) {
        return Ok(None);
    }
    let truncate = first.eq_ignore_ascii_case("truncate");
    if truncate || first.eq_ignore_ascii_case("drop") {
        return destructive_plan(config, dialect, sql, truncate).map(Some);
    }
    let parse = |input: &str| Parser::parse_sql(dialect, input).map_err(|_| unsupported());
    let statements = parse(sql)?;
    let [statement] = statements.as_slice() else {
        return Err(unsupported());
    };
    let no_where =
        || Error::Sql("UPDATE・DELETEにはWHERE条件が必要です。対象行を指定してください".into());
    let (table, condition, assignments, canonical) = match statement {
        Statement::Update(update) => {
            let condition = update.selection.as_ref().ok_or_else(no_where)?;
            let (table, short) = table(&update.table)?;
            let mut assignments = Vec::new();
            for assignment in &update.assignments {
                let AssignmentTarget::ColumnName(name) = &assignment.target else {
                    return Err(unsupported());
                };
                let [part] = name.0.as_slice() else {
                    return Err(unsupported());
                };
                let column = part.as_ident().ok_or_else(unsupported)?;
                expression(&assignment.value)?;
                if assignments
                    .iter()
                    .any(|(name, _): &(String, String)| name.eq_ignore_ascii_case(&column.value))
                {
                    return Err(unsupported());
                }
                assignments.push((column.value.clone(), assignment.value.to_string()));
            }
            let set = update
                .assignments
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            let canonical = format!("UPDATE {table} SET {set} WHERE {condition}");
            ((table, short), condition, assignments, canonical)
        }
        Statement::Delete(delete) => {
            let condition = delete.selection.as_ref().ok_or_else(no_where)?;
            let FromTable::WithFromKeyword(tables) = &delete.from else {
                return Err(unsupported());
            };
            let [source] = tables.as_slice() else {
                return Err(unsupported());
            };
            let (table, short) = table(source)?;
            let canonical = format!("DELETE FROM {table} WHERE {condition}");
            ((table, short), condition, Vec::new(), canonical)
        }
        _ => {
            let nested_write = visit_statements(statement, |node| match node {
                Statement::Update(_)
                | Statement::Delete(_)
                | Statement::Drop { .. }
                | Statement::Truncate(_) => ControlFlow::Break(()),
                _ => ControlFlow::Continue(()),
            });
            return if nested_write.is_break() || is_write(first) {
                Err(unsupported())
            } else {
                Ok(None)
            };
        }
    };
    expression(condition)?;
    if parse(&canonical)?
        .first()
        .map(ToString::to_string)
        .as_deref()
        != Some(&statement.to_string())
    {
        return Err(unsupported());
    }
    // MySQL evaluates assignments from left to right. A SELECT does not reproduce those semantics.
    if config.kind == DbKind::Mysql && assignments.len() > 1 {
        return Err(unsupported());
    }
    let (table, short) = table;
    let expressions = assignments
        .iter()
        .map(|(_, value)| format!(", {value}"))
        .collect::<String>();
    Ok(Some(Plan::Rows(RowPlan {
        sql: format!("SELECT {short}.*{expressions} FROM {table} WHERE {condition}"),
        verify_sql: match config.kind {
            DbKind::Mssql => format!("SELECT {short}.*{expressions} FROM {table} WITH (UPDLOCK, HOLDLOCK) WHERE {condition}"),
            DbKind::Postgres | DbKind::Mysql => format!("SELECT {short}.*{expressions} FROM {table} WHERE {condition} FOR UPDATE"),
            _ if drivers::uses_oracle_sql(config) => format!("SELECT {short}.*{expressions} FROM {table} WHERE {condition} FOR UPDATE"),
            _ => format!("SELECT {short}.*{expressions} FROM {table} WHERE {condition}"),
        },
        count_sql: format!("SELECT {} FROM {table} WHERE {condition}", if config.kind == DbKind::Mssql { "COUNT_BIG(*)" } else { "COUNT(*)" }),
        mysql_table_ddl: (config.kind == DbKind::Mysql).then(|| format!("SHOW CREATE TABLE {table}")),
        table,
        assignments: assignments.into_iter().map(|(name, _)| name).collect(),
    })))
}

// ABC's MySQL driver uses ANSI_QUOTES and NO_BACKSLASH_ESCAPES. Its
// SHOW CREATE TABLE output quotes identifiers with double quotes.
#[derive(Debug)]
struct MySqlAnsiMetadataDialect;

impl Dialect for MySqlAnsiMetadataDialect {
    fn dialect(&self) -> std::any::TypeId {
        std::any::TypeId::of::<MySqlDialect>()
    }

    fn is_identifier_start(&self, ch: char) -> bool {
        MySqlDialect {}.is_identifier_start(ch)
    }

    fn is_identifier_part(&self, ch: char) -> bool {
        MySqlDialect {}.is_identifier_part(ch)
    }

    fn is_delimited_identifier_start(&self, ch: char) -> bool {
        matches!(ch, '`' | '"')
    }

    fn supports_string_literal_concatenation(&self) -> bool {
        MySqlDialect {}.supports_string_literal_concatenation()
    }
}

pub(crate) fn mysql_table_can_roll_back(ddl: &str) -> bool {
    let statements = Parser::parse_sql(&MySqlDialect {}, ddl)
        .or_else(|_| Parser::parse_sql(&MySqlAnsiMetadataDialect, ddl));
    let Ok(statements) = statements else {
        return false;
    };
    let [Statement::CreateTable(table)] = statements.as_slice() else {
        return false;
    };
    let CreateTableOptions::Plain(options) = &table.table_options else {
        return false;
    };
    options.iter().any(|item| {
        matches!(item, SqlOption::NamedParenthesizedList(spec)
        if spec.key.value.eq_ignore_ascii_case("engine") && spec.values.is_empty()
        && spec.name.as_ref().is_some_and(|name| name.value.eq_ignore_ascii_case("innodb")))
    })
}

pub(crate) fn formatted_count(n: impl ToString) -> String {
    let digits = n.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.bytes().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            formatted.push(',');
        }
        formatted.push(char::from(digit));
    }
    formatted
}

impl RowPlan {
    pub(crate) fn is_delete(&self) -> bool { self.assignments.is_empty() }

    pub(crate) fn check(&self, result: &QueryResult) -> Result<()> {
        if result.truncated || !result.warnings.is_empty() {
            return Err(Error::Sql(
                "対象行を完全に確認できません。取得容量・ドライバー上限、または切り詰めや精度不明の値を確認し、WHERE条件で対象を絞ってください。"
                    .into(),
            ));
        }
        if result
            .rows
            .iter()
            .flatten()
            .any(|value| matches!(value, crate::Value::Bytes(_)))
        {
            return Err(Error::Sql("バイナリの内容を照合できないため、対象行を完全に確認できません。更新を中止しました。".into()));
        }
        Ok(())
    }

    /// Keep all confirmed source columns for actual post-write comparison.
    /// The trailing columns are calculated update previews, not table columns.
    pub(crate) fn comparison_before(&self, result: &QueryResult) -> Result<QueryResult> {
        self.check(result)?;
        let width = result.columns.len().checked_sub(self.assignments.len()).ok_or_else(unsupported)?;
        if width == 0 || result.rows.iter().any(|row| row.len() != result.columns.len()) {
            return Err(unsupported());
        }
        Ok(QueryResult {
            columns: result.columns[..width].to_vec(),
            rows: result.rows.iter().map(|row| row[..width].to_vec()).collect(),
            ..Default::default()
        })
    }

    pub(crate) fn preview(&self, target_name: String, result: &QueryResult) -> Result<Preview> {
        self.check(result)?;
        let keys = result
            .columns
            .len()
            .checked_sub(self.assignments.len())
            .ok_or_else(unsupported)?;
        let before = QueryResult {
            columns: result.columns[..keys].to_vec(),
            rows: result
                .rows
                .iter()
                .take(50)
                .map(|row| row[..keys].to_vec())
                .collect(),
            truncated: result.rows.len() > 50,
            ..Default::default()
        };
        let positions = self
            .assignments
            .iter()
            .map(|name| {
                let mut matches = before
                    .columns
                    .iter()
                    .enumerate()
                    .filter(|(_, column)| column.eq_ignore_ascii_case(name));
                match (matches.next(), matches.next()) {
                    (Some((index, _)), None) => Ok(index),
                    _ => Err(unsupported()),
                }
            })
            .collect::<Result<Vec<_>>>()?;
        let after = QueryResult {
            columns: positions
                .iter()
                .map(|&index| before.columns[index].clone())
                .collect(),
            rows: if positions.is_empty() {
                Vec::new()
            } else {
                result
                    .rows
                    .iter()
                    .take(50)
                    .map(|row| row[keys..].to_vec())
                    .collect()
            },
            truncated: result.rows.len() > 50,
            ..Default::default()
        };
        Ok(Preview {
            target_name,
            table: self.table.clone(),
            operation: if positions.is_empty() {
                "delete"
            } else {
                "update"
            },
            rows: Some(result.rows.len()),
            object_names: None,
            unverified: false,
            comparison_reason: None,
            before,
            after,
        })
    }
}

pub(crate) struct Snapshot {
    columns: Vec<String>,
    rows: Vec<[u8; 32]>,
}

impl Snapshot {
    pub(crate) fn capture(result: &QueryResult) -> Result<Self> {
        let mut rows = result
            .rows
            .iter()
            .map(|row| serde_json::to_vec(row).map(|bytes| Sha256::digest(bytes).into()))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| unsupported())?;
        rows.sort_unstable();
        Ok(Self {
            columns: result.columns.clone(),
            rows,
        })
    }

    pub(crate) fn verify(&self, current: &QueryResult) -> Result<()> {
        if self.columns != current.columns
            || self.rows.len() != current.rows.len()
            || self.rows != Self::capture(current)?.rows
        {
            return Err(Error::Sql(
                "確認後に対象行が変わったため、更新せず中止しました。再実行して確認してください"
                    .into(),
            ));
        }
        Ok(())
    }
}

/// Build bounded, parameterized reads using the exact pre-update primary keys.
/// The table identifier comes only from the already-parsed review plan.
/// A changed primary key cannot be tracked by its old value and is rejected.
pub(crate) fn comparison_after_key_reads(
    config: &ConnConfig, plan: &RowPlan, before: &QueryResult, keys: &[String],
) -> Result<Vec<(String, Vec<crate::Param>)>> {
    if keys.iter().any(|key| plan.assignments.iter().any(|name| name.eq_ignore_ascii_case(key))) {
        return Err(Error::Sql("更新後の行を主キーで追跡できません。比較できない理由を確認してください".into()));
    }
    comparison_key_reads(config, &plan.table, before, keys)
}

/// Construct keyed reads from actual database values, including values
/// returned by a future INSERT implementation. `table` must be parsed SQL.
pub(crate) fn comparison_key_reads(
    config: &ConnConfig, table: &str, before: &QueryResult, keys: &[String],
) -> Result<Vec<(String, Vec<crate::Param>)>> {
    use crate::{Param, ParamType, Value};
    use std::collections::HashSet;
    let invalid = || Error::Sql("更新後の行を主キーで追跡できません。比較できない理由を確認してください".into());
    let supported = matches!(config.kind, DbKind::Sqlite | DbKind::Postgres | DbKind::Mysql | DbKind::Mssql)
        || (config.kind == DbKind::Odbc && (drivers::uses_access_sql(config) || drivers::uses_oracle_sql(config)));
    if !supported || keys.is_empty() || keys.len() > 64 || before.truncated || !before.warnings.is_empty() {
        return Err(invalid());
    }
    let mut positions = Vec::with_capacity(keys.len());
    for key in keys {
        let matches: Vec<_> = before.columns.iter().enumerate().filter(|(_, name)| name.eq_ignore_ascii_case(key)).collect();
        if matches.len() != 1 || positions.contains(&matches[0].0) { return Err(invalid()); }
        positions.push(matches[0].0);
    }
    let quoted = keys.iter().map(|key| crate::federated_names::quoted(drivers::identifier_kind(config), std::slice::from_ref(key))).collect::<Result<Vec<_>>>()?;
    let per_batch = 200usize.min(900 / keys.len());
    let mut unique = HashSet::new();
    let mut reads = Vec::new();
    for rows in before.rows.chunks(per_batch) {
        let mut clauses = Vec::with_capacity(rows.len());
        let mut params = Vec::new();
        for (row_index, row) in rows.iter().enumerate() {
            if row.len() != before.columns.len() { return Err(invalid()); }
            let mut terms = Vec::with_capacity(keys.len());
            let mut key_values = Vec::with_capacity(keys.len());
            for (key_index, &position) in positions.iter().enumerate() {
                let value = &row[position];
                let (ty, text) = match value {
                    Value::Int(n) => (ParamType::Int, n.to_string()),
                    Value::Text(s) => (ParamType::Text, s.clone()),
                    // Floating point, NULL and binary keys cannot be faithfully tracked here.
                    _ => return Err(invalid()),
                };
                key_values.push(value);
                let name = format!("veqkey_{row_index}_{key_index}");
                terms.push(format!("{} = :{name}", quoted[key_index]));
                params.push(Param { name, ty, value: Some(text) });
            }
            let identity = serde_json::to_string(&key_values).map_err(|_| invalid())?;
            if !unique.insert(identity) { return Err(invalid()); }
            clauses.push(format!("({})", terms.join(" AND ")));
        }
        if !clauses.is_empty() {
            reads.push((format!("SELECT * FROM {} WHERE {}", table, clauses.join(" OR ")), params));
        }
    }
    Ok(reads)
}

#[cfg(test)]
mod tests {
    #[test]
    fn mysql_trigger_queries_limit_mariadb_fallback_to_exact_schema_grants() {
        for (table, schema) in [
            ("orders", "DATABASE()"),
            ("`tenant_db`.`orders`", "0x74656e616e745f6462"),
        ] {
            let (show, direct, role) = mysql_target_trigger_queries(table).unwrap();
            assert!(direct.contains(&format!("PRIVILEGE_TYPE='TRIGGER' AND (TABLE_SCHEMA={schema} OR (LOCATE('MariaDB', VERSION()) > 0 AND BINARY TABLE_SCHEMA=BINARY REPLACE(REPLACE(REPLACE(CONVERT({schema} USING utf8mb4), CHAR(92)")));
            assert!(direct.contains("CHAR(95), CONCAT(CHAR(92), CHAR(95))), CHAR(37), CONCAT(CHAR(92), CHAR(37)))"));
            assert!(direct.contains(&format!("information_schema.TABLE_PRIVILEGES WHERE PRIVILEGE_TYPE='TRIGGER' AND TABLE_SCHEMA={schema} AND TABLE_NAME=0x6f7264657273")));
            assert!(direct.contains("WHERE GRANTEE=CONCAT("));
            assert!(!direct.contains(" LIKE "));
            assert!(show.contains("SHOW TRIGGERS"));
            assert!(!role.contains("LOCATE('MariaDB'"));
        }
    }

    use super::*;
    use crate::{Param, ParamType, Session, Value};

    fn config(kind: DbKind, database: &str) -> ConnConfig {
        serde_json::from_value(serde_json::json!({
            "id": "test", "name": "Review DB", "kind": kind, "database": database,
        }))
        .unwrap()
    }

    #[test]
    fn insert_values_plan_accepts_only_unambiguous_literal_rows() {
        for kind in [DbKind::Sqlite,DbKind::Postgres] {
            let cfg=config(kind,"test");
            let plan=insert_values_plan(&cfg,"INSERT INTO sample(id,label) VALUES (1,'a'),(2,:name)").unwrap().unwrap();
            assert_eq!(plan.table,"sample");assert_eq!(plan.columns,["id","label"]);assert_eq!(plan.rows.len(),2);
            for sql in ["INSERT INTO sample(id,label) SELECT id,label FROM source", "INSERT INTO sample(id,label) VALUES (1,lower('X'))", "INSERT INTO sample(id,label) VALUES (1,?)", "INSERT INTO sample(id,label) VALUES (1,$1)", "INSERT INTO sample(id,label) VALUES (1,'x') ON CONFLICT (id) DO UPDATE SET label='y'", "INSERT INTO sample(id,id) VALUES (1,2)"] {
                assert!(!matches!(insert_values_plan(&cfg,sql),Ok(Some(_))),"{kind:?}: {sql}");
            }
        }
        let sqlite=config(DbKind::Sqlite,"test");
        assert!(insert_values_plan(&sqlite,"INSERT OR REPLACE INTO sample(id) VALUES(1)").unwrap().is_none());
        assert!(insert_values_plan(&sqlite,"INSERT INTO sample VALUES (1), (2, 'different width')").unwrap().is_none());
    }

    #[tokio::test]
    async fn insert_preview_reads_values_without_mutating_target() {
        let cfg=config(DbKind::Sqlite, ":memory:");
        let mut db=Session::open(cfg.clone()).await.unwrap();
        db.run_script("CREATE TABLE sample(id INTEGER PRIMARY KEY, \"a\"\"b\" TEXT)",&[]).await.remove(0).unwrap();
        let plan=insert_values_plan(&cfg,"INSERT INTO sample(id,\"a\"\"b\") VALUES (1,:name),(2,'quoted''value')").unwrap().unwrap();
        let sql=plan.preview_selects(&cfg,ReviewLimit::default()).unwrap();
        let secret="x' OR 1=1 --";
        let params=[Param{name:"name".into(),ty:ParamType::Text,value:Some(secret.into())}];
        assert!(!sql[0].contains(secret));
        let first=db.run_script(&sql[0],&params).await.remove(0).unwrap();
        let second=db.run_script(&sql[1],&params).await.remove(0).unwrap();
        assert_eq!(first.columns,vec!["id","a\"b"]);
        assert_eq!(first.rows,vec![vec![Value::Int(1),Value::Text(secret.into())]]);
        assert_eq!(second.rows,vec![vec![Value::Int(2),Value::Text("quoted'value".into())]]);
        assert!(db.run_script("SELECT * FROM sample",&[]).await.remove(0).unwrap().rows.is_empty());
        let mut no_columns=plan; no_columns.columns.clear();
        assert!(matches!(no_columns.preview_selects(&cfg,ReviewLimit::default()),Err(Error::ComparisonUnavailable(_))));
    }

    #[cfg(feature = "postgres")]
    #[tokio::test]
    #[ignore = "requires dedicated localhost PostgreSQL"]
    async fn postgres_insert_preview_reads_literals_without_mutation() {
        let port:u16=std::env::var("VEQSQL_MACRO_TEST_PG_PORT").unwrap().parse().unwrap();
        assert_eq!(port,25496);
        let cfg:ConnConfig=serde_json::from_value(serde_json::json!({"id":"test","name":"test","kind":"postgres","host":"127.0.0.1","port":port,"database":"postgres","user":"postgres","read_only":true,"ssl_mode":"disable"})).unwrap();
        let plan=insert_values_plan(&cfg,"INSERT INTO sample(id,label) VALUES (1,'hello'), (2,:label)").unwrap().unwrap();
        let selects=plan.preview_selects(&cfg,ReviewLimit::default()).unwrap();
        let mut db=Session::open(cfg).await.unwrap();
        let first=db.run_script(&selects[0],&[]).await.remove(0).unwrap();
        let second=db.run_script(&selects[1],&[Param{name:"label".into(),ty:ParamType::Text,value:Some("quoted'value".into())}]).await.remove(0).unwrap();
        assert_eq!(first.rows[0][0],Value::Int(1));
        assert_eq!(second.rows[0][1],Value::Text("quoted'value".into()));
    }

    #[test]
    fn comparison_before_preserves_all_rows_and_excludes_predicted_columns() {
        let cfg=config(DbKind::Sqlite, ":memory:");
        let Plan::Rows(plan)=plan(&cfg, "UPDATE t SET state='done' WHERE id>0").unwrap().unwrap() else { panic!("row plan") };
        let data=QueryResult { columns:vec!["id".into(),"state".into(),"predicted".into()],
            rows:(1..=65).map(|id| vec![Value::Int(id),Value::Text("old".into()),Value::Text("done".into())]).collect(), ..Default::default() };
        let before=plan.comparison_before(&data).unwrap();
        assert_eq!(before.columns, ["id","state"]);
        assert_eq!(before.rows.len(),65);
        assert_eq!(before.rows[64],vec![Value::Int(65),Value::Text("old".into())]);
        let mut incomplete=data.clone();incomplete.rows[0].pop();assert!(plan.comparison_before(&incomplete).is_err());
        incomplete=data;incomplete.truncated=true;assert!(plan.comparison_before(&incomplete).is_err());
    }

    #[tokio::test]
    async fn comparison_after_key_reads_follow_original_keys_after_where_changes() {
        let cfg=config(DbKind::Sqlite, ":memory:");
        let Plan::Rows(plan)=plan(&cfg, "UPDATE t SET state='done' WHERE state='ready'").unwrap().unwrap() else { panic!("row plan") };
        let key="x' OR 1=1 --";
        let before=QueryResult { columns:vec!["id".into(),"state".into()], rows:vec![vec![Value::Text(key.into()),Value::Text("ready".into())]], ..Default::default() };
        let reads=comparison_after_key_reads(&cfg,&plan,&before,&["id".into()]).unwrap();
        assert_eq!(reads.len(),1); assert!(!reads[0].0.contains(key)); assert_eq!(reads[0].1[0].value.as_deref(),Some(key));
        let mut session=Session::open(cfg).await.unwrap();
        for result in session.run_script("CREATE TABLE t(id TEXT PRIMARY KEY, state TEXT); INSERT INTO t VALUES (:id,'ready')", &[Param{name:"id".into(),ty:ParamType::Text,value:Some(key.into())}]).await { result.unwrap(); }
        for result in session.run_script("UPDATE t SET state='done' WHERE state='ready'",&[]).await { result.unwrap(); }
        let result=session.run_script(&reads[0].0,&reads[0].1).await.remove(0).unwrap();
        assert_eq!(result.rows,vec![vec![Value::Text(key.into()),Value::Text("done".into())]]);
    }

    #[test]
    fn comparison_after_key_reads_reject_unsafe_keys_and_key_changes() {
        let cfg=config(DbKind::Sqlite, ":memory:");
        let Plan::Rows(reviewed)=plan(&cfg, "UPDATE t SET state='done' WHERE id=1").unwrap().unwrap() else { panic!("row plan") };
        let mut before=QueryResult { columns:vec!["id".into(),"state".into()], rows:vec![vec![Value::Int(1),Value::Text("ready".into())]], ..Default::default() };
        assert!(comparison_after_key_reads(&cfg,&reviewed,&before,&["id".into()]).is_ok());
        before.rows.push(before.rows[0].clone());
        assert!(comparison_after_key_reads(&cfg,&reviewed,&before,&["id".into()]).is_err());
        before.rows=vec![vec![Value::Null,Value::Text("ready".into())]];
        assert!(comparison_after_key_reads(&cfg,&reviewed,&before,&["id".into()]).is_err());
        let Plan::Rows(changed)=plan(&cfg, "UPDATE t SET id=2 WHERE id=1").unwrap().unwrap() else { panic!("row plan") };
        assert!(comparison_after_key_reads(&cfg,&changed,&before,&["id".into()]).is_err());
    }

    #[tokio::test]
    async fn comparison_key_reads_support_inserted_composite_keys_without_sql_interpolation() {
        let cfg=config(DbKind::Sqlite, ":memory:");
        let mut db=Session::open(cfg.clone()).await.unwrap();
        for result in db.run_script("CREATE TABLE t(id INTEGER, code TEXT, PRIMARY KEY(id,code)); INSERT INTO t VALUES (1,'safe')",&[]).await {result.unwrap();}
        let special="x' OR 1=1 --";
        let input=QueryResult {columns:vec!["id".into(),"code".into()],rows:vec![vec![Value::Int(2),Value::Text(special.into())]],..Default::default()};
        let reads=comparison_key_reads(&cfg,"t",&input,&["id".into(),"code".into()]).unwrap();
        assert_eq!(reads.len(),1); assert!(!reads[0].0.contains(special));
        let absent=db.run_script(&reads[0].0,&reads[0].1).await.remove(0).unwrap(); assert!(absent.rows.is_empty());
        for result in db.run_script("INSERT INTO t VALUES (:id,:code)",&[Param{name:"id".into(),ty:ParamType::Int,value:Some("2".into())},Param{name:"code".into(),ty:ParamType::Text,value:Some(special.into())}]).await {result.unwrap();}
        let actual=db.run_script(&reads[0].0,&reads[0].1).await.remove(0).unwrap(); assert_eq!(actual.rows,input.rows);
        let mut duplicate=input.clone(); duplicate.rows.push(input.rows[0].clone());
        assert!(comparison_key_reads(&cfg,"t",&duplicate,&["id".into(),"code".into()]).is_err());
    }

    #[test]
    fn comparison_after_key_reads_quote_identifiers_per_database_and_bind_values() {
        for (kind, sql, expected) in [
            (DbKind::Sqlite, "UPDATE t SET state='x' WHERE id=1", "\"id\""),
            (DbKind::Postgres, "UPDATE t SET state='x' WHERE id=1", "\"id\""),
            (DbKind::Mysql, "UPDATE t SET state='x' WHERE id=1", "`id`"),
            (DbKind::Mssql, "UPDATE t SET state='x' WHERE id=1", "[id]"),
        ] {
            let cfg=config(kind, "test");
            let Plan::Rows(reviewed)=plan(&cfg,sql).unwrap().unwrap() else {panic!("row plan")};
            let before=QueryResult {columns:vec!["id".into()],rows:vec![vec![Value::Text("1' OR 1=1 --".into())]],..Default::default()};
            let reads=comparison_after_key_reads(&cfg,&reviewed,&before,&["id".into()]).unwrap();
            assert!(reads[0].0.contains(expected),"{kind:?}: {}",reads[0].0);
            assert!(!reads[0].0.contains("OR 1=1"));
            assert_eq!(reads[0].1[0].value.as_deref(),Some("1' OR 1=1 --"));
        }
    }

    #[test]
    fn mysql_schema_grants_require_exact_scope_and_no_revoke() {
        let good = "GRANT TRIGGER ON `veqsql_safety_test`.* TO `user`@`localhost`".to_owned();
        assert!(mysql_grants_prove_schema_trigger(&[good.clone()], "veqsql_safety_test", None));
        assert!(!mysql_grants_prove_schema_trigger(&[good.clone()], "other", None));
        assert!(!mysql_grants_prove_schema_trigger(&["GRANT TRIGGER ON *.* TO `user`@`localhost`".into()], "veqsql_safety_test", None));
        assert!(!mysql_grants_prove_schema_trigger(&[good, "REVOKE TRIGGER ON `veqsql_safety_test`.* FROM `user`@`localhost`".into()], "veqsql_safety_test", None));
        assert!(!mysql_grants_prove_schema_trigger(&["GRANT SELECT ON `veqsql_safety_test`.* TO `user`@`localhost`".into()], "veqsql_safety_test", None));
        let table = "GRANT TRIGGER ON `veqsql_safety_test`.`orders` TO `role`".to_string();
        assert!(mysql_grants_prove_schema_trigger(&[table.clone()], "veqsql_safety_test", Some("orders")));
        assert!(!mysql_grants_prove_schema_trigger(&[table.clone()], "veqsql_safety_test", Some("other")));
        assert!(!mysql_grants_prove_schema_trigger(&[table], "other", Some("orders")));
        assert!(!mysql_grants_prove_schema_trigger(&["GRANT TRIGGER ON *.* TO `role`".into()], "veqsql_safety_test", Some("orders")));

    }

    #[test]
    fn parsed_select_identifiers_do_not_hide_write_syntax() {
        for kind in [DbKind::Sqlite, DbKind::Postgres, DbKind::Mysql, DbKind::Mssql] {
            let config = config(kind, ":memory:");
            assert!(!needs_unverified_review(&config, "SELECT REPLACE('a-b','-','')"), "{kind:?}");
            assert!(needs_unverified_review(&config, "SELECT REPLACE('a-b','-','') INTO copy"), "{kind:?}");
            assert!(needs_unverified_review(&config, "SELECT REPLACE('a-b','-',''), nextval('s')"), "{kind:?}");
            let cte = "WITH x AS (DELETE FROM t RETURNING *) SELECT REPLACE('a-b','-','')";
            assert!(plan(&config, cte).is_err() || needs_unverified_review(&config, cte), "{kind:?}");
        }
        let sqlite = config(DbKind::Sqlite, ":memory:");
        assert!(!needs_unverified_review(&sqlite, "SELECT 1 AS merge"));
        assert!(!needs_unverified_review(&sqlite, "SELECT merge FROM items"));
        assert!(!needs_unverified_review(&sqlite, "SELECT items.merge FROM items"));
        assert!(needs_unverified_review(&sqlite, "SELECT 1 AS merge, nextval('s')"));
        assert!(needs_unverified_review(&sqlite, "SELECT merge FROM items; DELETE FROM items"));
    }

    #[test]
    fn unverified_writes_use_dialect_masks_and_keep_existing_reviews() {
        for (kind, sql) in [
            (DbKind::Sqlite, "CREATE TABLE copy AS SELECT id FROM items"),
            (DbKind::Sqlite, "INSERT OR REPLACE INTO items VALUES (1)"),
            (DbKind::Sqlite, "INSERT INTO items VALUES (1) ON CONFLICT(id) DO UPDATE SET id=2"),
            (DbKind::Postgres, "INSERT INTO items VALUES (1) ON CONFLICT(id) DO UPDATE SET id=2"),
            (DbKind::Postgres, "WITH source AS (SELECT 1) INSERT INTO items SELECT * FROM source ON CONFLICT(id) DO UPDATE SET id=2"),
            (DbKind::Mysql, "INSERT INTO items VALUES (1) ON DUPLICATE KEY UPDATE id=2"),
            (
                DbKind::Postgres,
                "WITH x AS (SELECT 1 AS id) SELECT id INTO copy FROM x",
            ),
            (
                DbKind::Postgres,
                "MERGE INTO items USING source ON items.id=source.id WHEN MATCHED THEN DELETE",
            ),
            (DbKind::Mysql, "SELECT 1 INTO @session_value"),
            (DbKind::Mysql, "CALL maintain()"),
            (DbKind::Mssql, "SELECT 1 AS id INTO #copy"),
            (DbKind::Mssql, "EXEC maintain"),
            (DbKind::Odbc, "SELECT [id] INTO [copy] FROM [items]"),
            (DbKind::Odbc, "CALL maintain()"),
            (DbKind::Sqlite, "UNKNOWN COMMAND"),
        ] {
            assert!(
                needs_unverified_review(&config(kind, ":memory:"), sql),
                "{kind:?}: {sql}"
            );
        }
        for kind in [
            DbKind::Sqlite,
            DbKind::Postgres,
            DbKind::Mysql,
            DbKind::Mssql,
            DbKind::Odbc,
        ] {
            for sql in [
                "SELECT 'MERGE EXEC INTO CALL' /* SELECT INTO */",
                "UPDATE items SET id=2 WHERE id=1",
                "DELETE FROM items WHERE id=1",
                "DROP TABLE items",
                "INSERT INTO items VALUES(1)",
                "CREATE TABLE items(id INTEGER)",
            ] {
                assert!(
                    !needs_unverified_review(&config(kind, ":memory:"), sql),
                    "{kind:?}: {sql}"
                );
            }
        }
    }

    #[tokio::test]
    async fn unverified_write_requires_approval_and_stops_on_cancel_or_rejection() {
        let mut session = crate::Session::open(config(DbKind::Sqlite, ":memory:"))
            .await
            .unwrap();
        let sql =
            "CREATE TABLE unverified_target AS SELECT 1 AS id; CREATE TABLE subsequent(id INTEGER)";
        let mut cancel = |preview: Preview| -> Pin<Box<dyn Future<Output = bool> + Send>> {
            assert!(preview.unverified);
            assert_eq!(preview.rows, None);
            assert!(preview.table.starts_with("CREATE TABLE unverified_target"));
            Box::pin(async { false })
        };
        let cancelled = session
            .run_script_with_write_review(sql, &[], None, &mut cancel)
            .await;
        assert!(matches!(&cancelled[..], [Err(Error::Cancelled)]));
        let mut forbidden = |_: Preview| -> Pin<Box<dyn Future<Output = bool> + Send>> {
            panic!("Strict mode cannot request approval");
        };
        let rejected = session
            .run_script_with_write_policy(sql, &[], None, Default::default(), true, &mut forbidden)
            .await;
        assert!(matches!(&rejected[..], [Err(Error::Sql(_))]));
        let mut readonly = config(DbKind::Sqlite, ":memory:");
        readonly.read_only = true;
        let mut readonly = crate::Session::open(readonly).await.unwrap();
        let rejected = readonly
            .run_script_with_write_review(sql, &[], None, &mut forbidden)
            .await;
        assert!(matches!(&rejected[..], [Err(Error::Sql(_))]));
        let count =
            "SELECT COUNT(*) FROM sqlite_schema WHERE name IN ('unverified_target','subsequent')";
        assert_eq!(
            session.run_script(count, &[]).await.remove(0).unwrap().rows[0][0],
            crate::Value::Int(0)
        );
        let mut approve = |preview: Preview| -> Pin<Box<dyn Future<Output = bool> + Send>> {
            assert!(preview.unverified);
            Box::pin(async { true })
        };
        let accepted = session
            .run_script_with_write_review(sql, &[], None, &mut approve)
            .await;
        assert_eq!(accepted.len(), 2);
        assert!(accepted.iter().all(Result::is_ok));
        assert_eq!(
            session.run_script(count, &[]).await.remove(0).unwrap().rows[0][0],
            crate::Value::Int(2)
        );
    }

    #[test]
    fn ddl_help_matches_the_pre_execution_guard() {
        let cases: Vec<(String, String, Option<String>)> =
            serde_json::from_str(include_str!("../tests/fixtures/ddl-compatibility.json")).unwrap();
        let mut mismatches = Vec::new();
        for (db, sql, expected) in cases {
            let kind = match db.as_str() {
                "SQLite" => DbKind::Sqlite,
                "PostgreSQL" => DbKind::Postgres,
                "MySQL" | "MariaDB" => DbKind::Mysql,
                "SQL Server" => DbKind::Mssql,
                "Access" | "Oracle" => DbKind::Odbc,
                _ => panic!("Unknown DDL help database {db}"),
            };
            let mut config = config(kind, "");
            match db.as_str() {
                "Oracle" => config.odbc_conn_str = "Driver={VeqSQL Oracle Direct};".into(),
                "Access" => config.odbc_conn_str = "Driver={VeqSQL Access Direct};".into(),
                _ => {}
            };
            match plan(&config, &sql) {
                Ok(Some(Plan::Destructive { object_names, .. }))
                    if expected.as_deref() == Some(object_names.as_str()) => {}
                Err(Error::Sql(message))
                    if expected.is_none() && message.contains("対象名を確認できなかった") =>
                    {}
                result => {
                    let actual = match result {
                        Ok(Some(Plan::Destructive { object_names, .. })) => object_names,
                        Ok(_) => "no destructive review".to_string(),
                        Err(error) => error.to_string(),
                    };
                    mismatches.push(format!("{db}: {sql} (expected {expected:?}, got {actual})"));
                }
            }
        }
        assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    }

    #[test]
    fn guarded_parser_requires_outer_where_and_keeps_non_writes() {
        let sqlite = config(DbKind::Sqlite, ":memory:");
        for sql in [
            "UPDATE items SET n=2",
            "DELETE FROM items /* WHERE n=3 */",
            "UPDATE items SET n=(SELECT n FROM items WHERE n=3)",
            "WITH item AS (SELECT 1) DELETE FROM items WHERE n=1",
            "UPDATE items SET n=random() WHERE n=2",
        ] {
            assert!(plan(&sqlite, sql).is_err(), "{sql}");
        }
        assert!(plan(&sqlite, "SELECT 'DELETE FROM items'")
            .unwrap()
            .is_none());
        assert!(plan(&sqlite, "UPDATE items SET n=:n WHERE id IN (1, 2)")
            .unwrap()
            .is_some());
        let pg = config(DbKind::Postgres, "");
        assert!(plan(
            &pg,
            "WITH gone AS (DELETE FROM items WHERE n=1 RETURNING n) SELECT * FROM gone"
        )
        .is_err());
        assert!(plan(&pg, "SELECT $$UPDATE items SET n=1$$")
            .unwrap()
            .is_none());
    }

    #[test]
    fn guarded_keywords_handle_comments_literals_and_line_breaks() {
        let sqlite = config(DbKind::Sqlite, ":memory:");
        for sql in [
            "SELECT 'DELETE', 'ＵＰＤＡＴＥ'",
            "/* UPDATE items SET n=0 */ SELECT 1",
        ] {
            assert!(plan(&sqlite, sql).unwrap().is_none(), "{sql}");
        }
        for sql in [
            "-- DELETE FROM items\nUpDaTe\nitems SET n=2\nWHERE id=1",
            "/* ＵＰＤＡＴＥ */\nDELETE FROM items\r\nWHERE id=1",
        ] {
            assert!(
                matches!(plan(&sqlite, sql), Ok(Some(Plan::Rows(_)))),
                "{sql}"
            );
        }
        for sql in [
            "UPDATE items SET n=2 /* WHERE id=1 */",
            "DELETE FROM items; SELECT 'WHERE id=1'",
            "UPDATE items SET n=2 WHERE id=1; DELETE FROM items WHERE id=2",
        ] {
            assert!(plan(&sqlite, sql).is_err(), "{sql}");
        }
        let pg = config(DbKind::Postgres, "");
        assert!(plan(&pg, "UPDATE items SET n=2 WHERE id=1 RETURNING id").is_err());
    }

    #[test]
    fn destructive_ddl_uses_its_own_review_without_inventing_row_counts() {
        let pg = config(DbKind::Postgres, "");
        assert!(matches!(plan(&pg, "TRUNCATE TABLE a, b CASCADE").unwrap(),
            Some(Plan::Destructive { operation: "truncate", statement, object_names }) if statement.ends_with("CASCADE") && object_names == "a, b"));
        assert!(
            matches!(plan(&pg, r#"DROP TABLE public."業務 表""#).unwrap(),
            Some(Plan::Destructive { object_names, .. }) if object_names == r#"public."業務 表""#)
        );
        assert!(
            matches!(plan(&pg, "DROP TABLE"), Err(error) if error.to_string().contains("対象名を確認"))
        );
        assert!(plan(&pg, "SELECT 'DROP TABLE a'").unwrap().is_none());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut session = Session::open(config(DbKind::Sqlite, ":memory:"))
                .await
                .unwrap();
            session
                .run_script("CREATE TABLE a(id INTEGER); INSERT INTO a VALUES(1)", &[])
                .await[0]
                .as_ref()
                .unwrap();
            for allow in [false, true] {
                let mut approve = |preview: Preview| {
                    assert_eq!(preview.operation, "drop");
                    assert_eq!(preview.rows, None);
                    assert_eq!(preview.object_names.as_deref(), Some("a"));
                    assert_eq!(preview.table, "DROP TABLE a");
                    Box::pin(std::future::ready(allow))
                        as Pin<Box<dyn Future<Output = bool> + Send>>
                };
                let results = session
                    .run_script_with_write_review("DROP TABLE a; SELECT 1", &[], None, &mut approve)
                    .await;
                assert_eq!(results.len(), if allow { 2 } else { 1 });
                assert_eq!(results[0].is_ok(), allow);
                assert_eq!(
                    session.run_script("SELECT id FROM a", &[]).await[0].is_ok(),
                    !allow
                );
            }
        });
    }

    #[test]
    fn ddl_review_keeps_routine_signatures_trigger_tables_and_oracle_options() {
        let pg = config(DbKind::Postgres, "");
        let mut oracle = config(DbKind::Odbc, "");
        oracle.odbc_conn_str = "Driver={VeqSQL Oracle Direct};DBQ={//localhost/FREEPDB1};SAFESQL_MODE={oracle-direct};".into();
        for (config, sql, expected) in [
            (
                &pg,
                "DROP FUNCTION public.f(INTEGER), public.f(TEXT)",
                "public.f(INTEGER), public.f(TEXT)",
            ),
            (&pg, "DROP PROCEDURE public.p(INTEGER)", "public.p(INTEGER)"),
            (&pg, "DROP TRIGGER t ON public.items", "t ON public.items"),
            (
                &oracle,
                r#"DROP TABLE app."Data A" CASCADE CONSTRAINTS PURGE"#,
                r#"app."Data A""#,
            ),
            (
                &oracle,
                "TRUNCATE TABLE app.items REUSE /* retain allocated space */ STORAGE",
                "app.items",
            ),
            (
                &oracle,
                "TRUNCATE TABLE app.items DROP ALL STORAGE CASCADE",
                "app.items",
            ),
        ] {
            let item = plan(config, sql).unwrap_or_else(|error| panic!("{sql}: {error}"));
            assert!(
                matches!(item, Some(Plan::Destructive { object_names, statement, .. })
                if object_names == expected && statement == sql),
                "{sql}"
            );
        }
        assert!(plan(&oracle, "DROP TABLE x CASCADE CONSTRAINTS PURGE another").is_err());
        assert!(plan(&oracle, "TRUNCATE TABLE x REUSE STORAGE; DROP TABLE y").is_err());
    }

    #[tokio::test]
    async fn sqlite_insert_or_replace_must_not_delete_existing_rows_without_approval() {
        let mut session = Session::open(config(DbKind::Sqlite, ":memory:")).await.unwrap();
        for result in session.run_script("CREATE TABLE items(id INTEGER PRIMARY KEY, value TEXT); INSERT INTO items VALUES(1, 'original')", &[]).await { result.unwrap(); }
        let mut approvals = 0;
        let mut reject = |preview: Preview| {
            approvals += 1;
            assert!(preview.unverified);
            Box::pin(std::future::ready(false)) as Pin<Box<dyn Future<Output = bool> + Send>>
        };
        let results = session.run_script_with_write_review("INSERT OR REPLACE INTO items VALUES(1, 'changed')", &[], None, &mut reject).await;
        assert!(matches!(results[0], Err(Error::Cancelled)), "replacement must be rejected when approval is denied");
        assert_eq!(approvals, 1);
        let current = session.run_script("SELECT value FROM items WHERE id=1", &[]).await;
        assert!(matches!(&current[0].as_ref().unwrap().rows[0][0], Value::Text(value) if value == "original"));
    }

    #[tokio::test]
    async fn sqlite_replacement_with_pending_changes_is_rejected_without_losing_them() {
        let mut session = Session::open(config(DbKind::Sqlite, ":memory:")).await.unwrap();
        for result in session.run_script("CREATE TABLE items(id INTEGER PRIMARY KEY, value TEXT); INSERT INTO items VALUES(1, 'original')", &[]).await { result.unwrap(); }
        let mut review = |_preview: Preview| -> Pin<Box<dyn Future<Output = bool> + Send>> { panic!("unverified writes must not be approved inside an existing transaction") };
        let pending = session.run_script_with_write_review("INSERT INTO items VALUES(2, 'pending')", &[], None, &mut review).await;
        assert!(pending[0].is_ok());
        assert!(session.in_transaction());
        let result = session.run_script_with_write_review("INSERT OR REPLACE INTO items VALUES(1, 'replaced')", &[], None, &mut review).await;
        assert!(result[0].is_err());
        let values = session.run_script("SELECT value FROM items ORDER BY id", &[]).await;
        assert!(matches!(&values[0].as_ref().unwrap().rows[..], [a, b] if matches!(&a[0], Value::Text(value) if value == "original") && matches!(&b[0], Value::Text(value) if value == "pending")));
        session.rollback().await.unwrap();
        let values = session.run_script("SELECT value FROM items ORDER BY id", &[]).await;
        assert!(matches!(&values[0].as_ref().unwrap().rows[..], [a] if matches!(&a[0], Value::Text(value) if value == "original")));
    }

    #[tokio::test]
    async fn sqlite_conflict_update_after_approval_is_rolled_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("conflict-update.sqlite");
        std::fs::File::create(&path).unwrap();
        let cfg = config(DbKind::Sqlite, path.to_str().unwrap());
        let mut session = Session::open(cfg.clone()).await.unwrap();
        for result in session.run_script("CREATE TABLE items(id INTEGER PRIMARY KEY, value TEXT); INSERT INTO items VALUES(1, 'original')", &[]).await { result.unwrap(); }
        let mut approvals = 0;
        let mut approve = |preview: Preview| {
            approvals += 1;
            assert!(preview.unverified);
            Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>
        };
        let results = session.run_script_with_write_review("INSERT INTO items VALUES(1, 'changed') ON CONFLICT(id) DO UPDATE SET value=excluded.value", &[], None, &mut approve).await;
        assert!(results[0].is_ok());
        assert_eq!(approvals, 1);
        assert!(session.in_transaction());
        let mut observer = Session::open(cfg).await.unwrap();
        let before = observer.run_script("SELECT value FROM items WHERE id=1", &[]).await;
        assert!(matches!(&before[0].as_ref().unwrap().rows[0][0], Value::Text(value) if value == "original"));
        session.rollback().await.unwrap();
        let after = observer.run_script("SELECT value FROM items WHERE id=1", &[]).await;
        assert!(matches!(&after[0].as_ref().unwrap().rows[0][0], Value::Text(value) if value == "original"));
    }

    #[tokio::test]
    async fn insert_without_preview_keeps_values_and_select_uncommitted_until_rollback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("insert-review.sqlite");
        std::fs::File::create(&path).unwrap();
        let cfg = config(DbKind::Sqlite, path.to_str().unwrap());
        let mut session = Session::open(cfg.clone()).await.unwrap();
        for result in session.run_script(
            "CREATE TABLE items(id INTEGER PRIMARY KEY); CREATE TABLE source(id INTEGER); INSERT INTO source VALUES (2);",
            &[],
        ).await { result.unwrap(); }
        let mut approvals = 0;
        let mut review = |_preview: Preview| {
            approvals += 1;
            Box::pin(std::future::ready(false)) as Pin<Box<dyn Future<Output = bool> + Send>>
        };
        let outcomes = session.run_script_with_write_review(
            "INSERT INTO items VALUES (1); INSERT INTO items SELECT id FROM source", &[], None, &mut review,
        ).await;
        assert_eq!(outcomes.len(), 2);
        assert!(outcomes.iter().all(Result::is_ok));
        assert_eq!(approvals, 0, "current INSERT path does not ask for approval");
        assert!(session.in_transaction());
        let mut observer = Session::open(cfg).await.unwrap();
        let before = observer.run_script("SELECT COUNT(*) FROM items", &[]).await;
        assert!(matches!(before[0].as_ref().unwrap().rows[0][0], Value::Int(0)));
        session.rollback().await.unwrap();
        let after = observer.run_script("SELECT COUNT(*) FROM items", &[]).await;
        assert!(matches!(after[0].as_ref().unwrap().rows[0][0], Value::Int(0)));
    }

    #[test]
    fn sqlite_script_waits_for_approval_and_preserves_manual_rollback() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut session = Session::open(config(DbKind::Sqlite, ":memory:")).await.unwrap();
            for result in session.run_script("CREATE TABLE items(id INTEGER PRIMARY KEY, n INTEGER); INSERT INTO items VALUES (1, 2), (2, 9)", &[]).await {
                result.unwrap();
            }
            let params = [Param { name: "delta".into(), ty: ParamType::Int, value: Some("4".into()) }];
            let mut checks = Vec::new();
            let mut review = |preview: Preview| {
                checks.push((preview.operation, preview.rows, preview.before.rows, preview.after.rows));
                let approved = preview.operation == "update";
                Box::pin(std::future::ready(approved)) as Pin<Box<dyn Future<Output = bool> + Send>>
            };
            let outcomes = session.run_script_with_write_review(
                "UPDATE main.items SET n=n+:delta WHERE id=1; DELETE FROM items WHERE id=2; INSERT INTO items VALUES (3, 8)",
                &params, None, &mut review,
            ).await;
            assert_eq!(outcomes.len(), 2);
            assert_eq!(outcomes[0].as_ref().unwrap().affected, 1);
            assert!(matches!(outcomes[1], Err(Error::Cancelled)));
            assert_eq!(checks[0].1, Some(1));
            assert!(matches!(checks[0].2[0][1], Value::Int(2)));
            assert!(matches!(checks[0].3[0][0], Value::Int(6)));
            assert_eq!(checks[1].0, "delete");
            assert!(checks[1].3.is_empty());
            assert!(session.in_transaction());
            session.rollback().await.unwrap();
            let results = session.run_script("SELECT n FROM items ORDER BY id", &[]).await;
            assert!(matches!(results[0].as_ref().unwrap().rows.as_slice(), [a,b]
                if matches!(a[0], Value::Int(2)) && matches!(b[0], Value::Int(9))));
        });
    }

    #[test]
    fn sqlite_refuses_changed_targets_and_skips_empty_writes() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("review.sqlite");
            std::fs::File::create(&path).unwrap();
            let cfg = config(DbKind::Sqlite, path.to_str().unwrap());
            let mut session = Session::open(cfg.clone()).await.unwrap();
            let setup = "CREATE TABLE items(id INTEGER PRIMARY KEY, n INTEGER); INSERT INTO items VALUES (1, 2)";
            assert!(session.run_script(setup, &[]).await.iter().all(Result::is_ok));
            let mut review = move |_preview: Preview| {
                let cfg = cfg.clone();
                Box::pin(async move {
                    let mut other = Session::open(cfg).await.unwrap();
                    other.run_script("UPDATE items SET n=3 WHERE id=1", &[]).await[0]
                        .as_ref().unwrap();
                    true
                }) as Pin<Box<dyn Future<Output = bool> + Send>>
            };
            let results = session.run_script_with_write_review(
                "DELETE FROM items WHERE id=1", &[], None, &mut review
            ).await;
            assert!(results[0].as_ref().unwrap_err().to_string().contains("対象行が変わった"));
            assert!(!session.in_transaction());
            let mut empty_review = |_preview: Preview| -> Pin<Box<dyn Future<Output = bool> + Send>> {
                panic!("an empty write should not need approval");
            };
            let results = session.run_script_with_write_review(
                "DELETE FROM items WHERE id=2; SELECT n FROM items", &[], None, &mut empty_review
            ).await;
            assert_eq!(results[0].as_ref().unwrap().affected, 0);
            assert!(matches!(results[1].as_ref().unwrap().rows[0][0], Value::Int(3)));
        });
    }

    #[tokio::test]
    async fn sqlite_refuses_new_matching_rows_and_stops_the_batch() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("review.sqlite");
        std::fs::File::create(&file).unwrap();
        let cfg = config(DbKind::Sqlite, file.to_str().unwrap());
        let mut session = Session::open(cfg.clone()).await.unwrap();
        let setup = "CREATE TABLE items(id INTEGER PRIMARY KEY, n INTEGER); INSERT INTO items VALUES (1, 2)";
        assert!(session
            .run_script(setup, &[])
            .await
            .iter()
            .all(Result::is_ok));
        let mut approve = |preview: Preview| {
            assert_eq!(preview.rows, Some(1));
            let cfg = cfg.clone();
            Box::pin(async move {
                let mut other = Session::open(cfg).await.unwrap();
                assert!(other
                    .run_script("INSERT INTO items VALUES (2, 2)", &[])
                    .await[0]
                    .is_ok());
                true
            }) as Pin<Box<dyn Future<Output = bool> + Send>>
        };
        let outcomes = session
            .run_script_with_write_review(
                "DELETE FROM items WHERE n=2; INSERT INTO items VALUES (3, 2)",
                &[],
                None,
                &mut approve,
            )
            .await;
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0]
            .as_ref()
            .unwrap_err()
            .to_string()
            .contains("対象行が変わった"));
        assert!(!session.in_transaction());
        let result = session
            .run_script("SELECT id FROM items ORDER BY id", &[])
            .await;
        assert!(
            matches!(result[0].as_ref().unwrap().rows.as_slice(), [one, two]
            if matches!(one[0], Value::Int(1)) && matches!(two[0], Value::Int(2)))
        );
    }

    #[tokio::test]
    async fn sqlite_refuses_writes_above_the_review_limit_before_approval() {
        let mut session = Session::open(config(DbKind::Sqlite, ":memory:"))
            .await
            .unwrap();
        let setup = format!(
            "CREATE TABLE items(id INTEGER PRIMARY KEY, n INTEGER); \
            WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<{count}) \
            INSERT INTO items SELECT i, 2 FROM seq",
            count = MAX_ROWS + 1
        );
        assert!(session
            .run_script(&setup, &[])
            .await
            .iter()
            .all(Result::is_ok));
        let mut approve = |_preview: Preview| -> Pin<Box<dyn Future<Output = bool> + Send>> {
            panic!("an incomplete preview must not reach approval");
        };
        let outcomes = session
            .run_script_with_write_review(
                "UPDATE items SET n=3 WHERE n=2; DELETE FROM items WHERE id=1",
                &[],
                None,
                &mut approve,
            )
            .await;
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0]
            .as_ref()
            .unwrap_err()
            .to_string()
            .contains("5,000"));
        assert!(!session.in_transaction());
        let result = session
            .run_script("SELECT COUNT(*) FROM items WHERE n=2", &[])
            .await;
        assert!(
            matches!(result[0].as_ref().unwrap().rows[0][0], Value::Int(n) if n == (MAX_ROWS + 1) as i64)
        );
    }

    #[test]
    fn saved_review_limit_rejects_invalid_values() {
        use serde_json::json;
        for value in [
            json!(null),
            json!("5000"),
            json!("broken"),
            json!(-1),
            json!(0),
            json!(1.5),
            json!(1_000_001),
            json!(u64::MAX),
            json!({}),
        ] {
            assert_eq!(ReviewLimit::from_saved(Some(&value)).max_rows(), Some(5000));
        }
        assert_eq!(ReviewLimit::from_saved(None).max_rows(), Some(5000));
        assert_eq!(
            ReviewLimit::from_saved(Some(&json!(10000))).max_rows(),
            Some(10000)
        );
        assert!(ReviewLimit::from_saved(Some(&json!("unlimited"))).unlimited());
    }

    #[test]
    fn mysql_review_requires_transactional_target_storage() {
        assert!(mysql_table_can_roll_back(
            r#"CREATE TABLE "items" ("id" int(11) NOT NULL, PRIMARY KEY ("id")) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_general_ci"#
        ));
        assert!(!mysql_table_can_roll_back(
            r#"CREATE TABLE "items" ("id" int(11) COMMENT 'ENGINE=InnoDB') ENGINE=MyISAM"#
        ));
        assert!(mysql_table_can_roll_back("CREATE TABLE `items` (`id` int(11) NOT NULL, `value` int(11) NOT NULL, PRIMARY KEY (`id`)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_general_ci"));
        assert!(mysql_table_can_roll_back("CREATE TABLE `items` (`id` int NOT NULL, PRIMARY KEY (`id`)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"));
        assert!(!mysql_table_can_roll_back(
            "CREATE TEMPORARY TABLE `items` (`id` int) ENGINE=MyISAM COMMENT='ENGINE=InnoDB'"
        ));
        assert!(!mysql_table_can_roll_back("CREATE TABLE items (id INT)"));
    }

    #[tokio::test]
    async fn sqlite_default_custom_and_unlimited_confirm_their_actual_counts() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("large-review.sqlite");
        std::fs::File::create(&file).unwrap();
        let mut session = Session::open(config(DbKind::Sqlite, file.to_str().unwrap()))
            .await
            .unwrap();
        assert!(session.run_script("CREATE TABLE items(id INTEGER PRIMARY KEY, n INTEGER); \
            WITH RECURSIVE numbers(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM numbers WHERE i<100000) \
            INSERT INTO items SELECT i, 2 FROM numbers", &[]).await.iter().all(Result::is_ok));
        for (value, expected) in [
            (None, 5000),
            (Some(serde_json::json!(10000)), 5001),
            (Some(serde_json::json!("unlimited")), 100000),
        ] {
            let limit = ReviewLimit::from_saved(value.as_ref());
            let mut confirmed = false;
            let mut approve = |preview: Preview| {
                assert_eq!(preview.rows, Some(expected));
                assert_eq!(preview.before.rows.len(), 50);
                assert_eq!(preview.after.rows.len(), 50);
                confirmed = true;
                Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>
            };
            let sql = format!("UPDATE items SET n=3 WHERE id<={expected}");
            let outcomes = session
                .run_script_with_write_review_limit(&sql, &[], None, limit, &mut approve)
                .await;
            assert!(confirmed);
            assert_eq!(outcomes[0].as_ref().unwrap().affected, expected as u64);
            assert!(session.in_transaction());
            let result = session
                .run_script("SELECT COUNT(*) FROM items WHERE n=3", &[])
                .await;
            assert_eq!(
                result[0].as_ref().unwrap().rows[0][0],
                Value::Int(expected as i64)
            );
            session.rollback().await.unwrap();
        }
    }

    #[tokio::test]
    async fn sqlite_rolls_back_on_mismatch_and_never_runs_later_statements() {
        let mut session = Session::open(config(DbKind::Sqlite, ":memory:"))
            .await
            .unwrap();
        assert!(session
            .run_script(
                "CREATE TABLE items(id INTEGER PRIMARY KEY, n INTEGER UNIQUE ON CONFLICT IGNORE); \
            INSERT INTO items VALUES (1, 2), (2, 3)",
                &[]
            )
            .await
            .iter()
            .all(Result::is_ok));
        session.begin().await.unwrap();
        assert!(session
            .run_script("INSERT INTO items VALUES (3, 4)", &[])
            .await[0]
            .is_ok());
        let mut approve = |preview: Preview| {
            assert_eq!(preview.rows, Some(1));
            Box::pin(std::future::ready(true)) as Pin<Box<dyn Future<Output = bool> + Send>>
        };
        let outcomes = session
            .run_script_with_write_review(
                "UPDATE items SET n=3 WHERE id=1; INSERT INTO items VALUES(4, 5)",
                &[],
                None,
                &mut approve,
            )
            .await;
        assert_eq!(outcomes.len(), 1);
        let message = outcomes[0].as_ref().unwrap_err().to_string();
        assert!(message.contains("実際の影響件数（0件）"), "{message}");
        assert!(!session.in_transaction());
        let result = session
            .run_script("SELECT id FROM items ORDER BY id", &[])
            .await;
        assert_eq!(
            result[0].as_ref().unwrap().rows,
            [vec![Value::Int(1)], vec![Value::Int(2)]]
        );
    }

    #[tokio::test]
    async fn sqlite_unlimited_stops_on_preview_capacity_before_approval() {
        let mut session = Session::open(config(DbKind::Sqlite, ":memory:"))
            .await
            .unwrap();
        assert!(session
            .run_script(
                "CREATE TABLE wide(id INTEGER PRIMARY KEY, n INTEGER, payload TEXT); \
            WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<350) \
            INSERT INTO wide SELECT i, 2, printf('%0100000d', i) FROM seq",
                &[]
            )
            .await
            .iter()
            .all(Result::is_ok));
        let mut approve = |_preview: Preview| -> Pin<Box<dyn Future<Output = bool> + Send>> {
            panic!("a truncated read must never reach approval");
        };
        let limit = ReviewLimit::from_saved(Some(&serde_json::json!("unlimited")));
        let outcomes = session
            .run_script_with_write_review_limit(
                "UPDATE wide SET n=3 WHERE id>0",
                &[],
                None,
                limit,
                &mut approve,
            )
            .await;
        let message = outcomes[0].as_ref().unwrap_err().to_string();
        assert!(message.contains("取得容量"), "{message}");
        assert!(!session.in_transaction());
        let result = session
            .run_script("SELECT COUNT(*) FROM wide WHERE n=2", &[])
            .await;
        assert_eq!(result[0].as_ref().unwrap().rows[0][0], Value::Int(350));
    }
}
