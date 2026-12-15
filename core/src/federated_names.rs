//! 接続名とDB固有の修飾名を分離する。文字列をSQLとして再解釈しない。
use crate::{ConnConfig, DbKind, Error, Result};
use sqlparser::{
    ast::*,
    dialect::{Dialect, MsSqlDialect, MySqlDialect, PostgreSqlDialect, SQLiteDialect},
    parser::Parser,
    tokenizer::{Token, Tokenizer},
};
use std::ops::ControlFlow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relation {
    pub connection: String,
    pub parts: Vec<String>,
}
impl Relation {
    pub fn parse(name: &ObjectName) -> Result<Self> {
        let values = name
            .0
            .iter()
            .map(|p| {
                p.as_ident()
                    .map(|i| i.value.clone())
                    .filter(|s| !s.is_empty() && !s.contains('\0'))
                    .ok_or_else(|| Error::Sql("識別子が不正です".into()))
            })
            .collect::<Result<Vec<_>>>()?;
        if !(2..=4).contains(&values.len()) {
            return Err(Error::Sql("接続名.テーブル、接続名.スキーマ.テーブル、または接続名.DB.スキーマ.テーブルを指定してください".into()));
        }
        Ok(Self {
            connection: values[0].clone(),
            parts: values[1..].to_vec(),
        })
    }
    pub fn table(&self) -> &str {
        self.parts.last().expect("validated relation")
    }
    pub fn namespace(&self) -> Vec<String> {
        self.parts[..self.parts.len() - 1].to_vec()
    }
    pub fn staged_name(&self) -> String {
        if self.parts.len() == 1 {
            return self.parts[0].clone();
        }
        let encoded = serde_json::to_vec(&self.parts).expect("string array");
        format!(
            "__veq_relation_{}",
            encoded
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        )
    }
}
pub fn quoted(kind: DbKind, parts: &[String]) -> Result<String> {
    let max = match kind {
        DbKind::Mssql => 3,
        DbKind::Odbc => 1,
        _ => 2,
    };
    if parts.is_empty() || parts.len() > max {
        return Err(Error::Unsupported(
            "このDBでは指定された修飾名を使用できません".into(),
        ));
    }
    parts
        .iter()
        .map(|p| {
            if p.is_empty() || p.contains('\0') {
                return Err(Error::Sql("識別子が不正です".into()));
            }
            Ok(match kind {
                DbKind::Mysql => format!("`{}`", p.replace('`', "``")),
                DbKind::Mssql => format!("[{}]", p.replace(']', "]]")),
                DbKind::Odbc => {
                    if p.contains(['[', ']']) {
                        return Err(Error::Sql("Accessの識別子を安全に引用できません".into()));
                    }
                    format!("[{p}]")
                }
                _ => format!("\"{}\"", p.replace('"', "\"\"")),
            })
        })
        .collect::<Result<Vec<_>>>()
        .map(|p| p.join("."))
}
pub(crate) fn parse_one(sql: &str) -> Result<Statement> {
    let mut statements = Parser::parse_sql(&SQLiteDialect {}, sql)
        .map_err(|e| Error::Sql(format!("SQLを解析できません: {e}")))?;
    if statements.len() != 1 {
        return Err(Error::Sql("複数DB実行では1文ずつ実行してください".into()));
    }
    Ok(statements.remove(0))
}

pub fn uses_registered_connection(
    sql: &str,
    selected: &ConnConfig,
    connections: &[ConnConfig],
) -> bool {
    let dialect: &dyn Dialect = match selected.kind {
        DbKind::Postgres => &PostgreSqlDialect {},
        DbKind::Mysql => &MySqlDialect {},
        DbKind::Mssql => &MsSqlDialect {},
        DbKind::Odbc if crate::drivers::uses_access_sql(selected) => &MsSqlDialect {},
        _ => &SQLiteDialect {},
    };
    let matches = |name: &str, quote_style: Option<char>| {
        if quote_style.is_none()
            && (name.eq_ignore_ascii_case(&selected.database)
                || match selected.kind {
                    DbKind::Sqlite => ["main", "temp"]
                        .iter()
                        .any(|part| name.eq_ignore_ascii_case(part)),
                    DbKind::Postgres => name.eq_ignore_ascii_case("public"),
                    DbKind::Mssql => name.eq_ignore_ascii_case("dbo"),
                    _ => false,
                })
        {
            return false;
        }
        matches!(quote_style, None | Some('"'))
            && connections
                .iter()
                .any(|config| config.name.eq_ignore_ascii_case(name))
    };
    if let Ok(statements) = Parser::parse_sql(dialect, sql) {
        return statements.iter().any(|statement| {
            visit_relations(statement, |name| {
                if name.0.len() > 1
                    && name.0[0]
                        .as_ident()
                        .is_some_and(|id| matches(&id.value, id.quote_style))
                {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            })
            .is_break()
        });
    }
    // If a later statement is malformed, keep recognizable qualified table
    // references out of native execution, including any earlier statements.
    let Ok(tokens) = Tokenizer::new(dialect, sql).tokenize() else {
        return false;
    };
    let tokens: Vec<_> = tokens
        .iter()
        .filter(|token| !matches!(token, Token::Whitespace(_)))
        .collect();
    tokens.windows(4).any(|window| {
        let [Token::Word(keyword), prefix, Token::Period, Token::Word(_) | Token::DoubleQuotedString(_)] = window else {
            return false;
        };
        keyword.quote_style.is_none()
            && ["FROM", "JOIN", "UPDATE", "INTO", "USING"].iter().any(|word| keyword.value.eq_ignore_ascii_case(word))
            && match prefix {
                Token::Word(word) => matches(&word.value, word.quote_style),
                Token::DoubleQuotedString(name) => matches(name, Some('"')),
                _ => false,
            }
    })
}

pub(crate) fn relations(statement: &Statement, allow_empty: bool) -> Result<Vec<Relation>> {
    let mut found = Vec::new();
    let flow = visit_relations(statement, |name| match Relation::parse(name) {
        Ok(r) => {
            if !found.contains(&r) {
                found.push(r);
            }
            ControlFlow::Continue(())
        }
        Err(e) => ControlFlow::Break(e),
    });
    if let ControlFlow::Break(e) = flow {
        return Err(e);
    }
    if found.is_empty() && !allow_empty {
        return Err(Error::Sql(
            "参照する表を接続名付きで指定してください（CTEは未対応）".into(),
        ));
    }
    Ok(found)
}
fn original_prefix(name: &ObjectName, refs: &[Relation]) -> Option<String> {
    let r = Relation::parse(name).ok()?;
    refs.iter()
        .find(|x| **x == r && x.parts.len() > 1)
        .map(|x| x.table().to_owned())
}
struct Normalize {
    refs: Vec<Relation>,
}
impl VisitorMut for Normalize {
    type Break = Error;
    fn post_visit_table_factor(&mut self, factor: &mut TableFactor) -> ControlFlow<Error> {
        if let TableFactor::Table { name, alias, .. } = factor {
            match Relation::parse(name) {
                Ok(r) if r.parts.len() > 1 => {
                    if alias.is_none() {
                        *alias = Some(TableAlias {
                            name: Ident::with_quote('"', r.table()),
                            columns: vec![],
                            explicit: true,
                            at: None,
                        });
                    }
                    *name = ObjectName::from(vec![
                        Ident::with_quote('"', &r.connection),
                        Ident::with_quote('"', r.staged_name()),
                    ]);
                }
                Ok(_) => {}
                Err(e) => return ControlFlow::Break(e),
            }
        }
        ControlFlow::Continue(())
    }
    fn post_visit_expr(&mut self, expr: &mut Expr) -> ControlFlow<Error> {
        if let Expr::CompoundIdentifier(parts) = expr {
            if parts.len() >= 4 {
                let prefix = ObjectName::from(parts[..parts.len() - 1].to_vec());
                if let Some(table) = original_prefix(&prefix, &self.refs) {
                    *parts = vec![Ident::with_quote('"', table), parts.last().unwrap().clone()];
                }
            }
        }
        ControlFlow::Continue(())
    }
    fn post_visit_query(&mut self, q: &mut Query) -> ControlFlow<Error> {
        if let SetExpr::Select(s) = q.body.as_mut() {
            for item in &mut s.projection {
                if let SelectItem::QualifiedWildcard(
                    SelectItemQualifiedWildcardKind::ObjectName(name),
                    _,
                ) = item
                {
                    if let Some(table) = original_prefix(name, &self.refs) {
                        *name = ObjectName::from(vec![Ident::with_quote('"', table)]);
                    }
                }
            }
        }
        ControlFlow::Continue(())
    }
}
pub(crate) fn normalize_select(sql: &str, allow_empty: bool) -> Result<(String, Vec<Relation>)> {
    let mut statement = parse_one(sql)?;
    if !matches!(statement, Statement::Query(_)) {
        return Err(Error::Sql("単一のSELECTを指定してください".into()));
    }
    let refs = relations(&statement, allow_empty)?;
    let mut visitor = Normalize { refs: refs.clone() };
    if let ControlFlow::Break(e) = VisitMut::visit(&mut statement, &mut visitor) {
        return Err(e);
    }
    Ok((statement.to_string(), refs))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_registered_names_only_in_table_references() {
        let sqlite: ConnConfig =
            serde_json::from_str(r#"{"id":"s","name":"LabSQLite","kind":"sqlite"}"#).unwrap();
        let pg: ConnConfig =
            serde_json::from_str(r#"{"id":"p","name":"LabPostgreSQL","kind":"postgres"}"#).unwrap();
        let ms: ConnConfig =
            serde_json::from_str(r#"{"id":"m","name":"Sales","kind":"mssql"}"#).unwrap();
        let connections = [sqlite, pg, ms];
        for sql in [
            r#"SELECT * FROM "LabSQLite".t JOIN "LabPostgreSQL".public.t p ON 1=1"#,
            "INSERT INTO LabSQLite.t SELECT * FROM LabPostgreSQL.public.t",
            r#"SELECT * FROM "LabSQLite".t; SELECT * FROM"#,
        ] {
            assert!(
                uses_registered_connection(sql, &connections[0], &connections),
                "{sql}"
            );
        }
        assert!(!uses_registered_connection(
            r#"SELECT $$FROM "LabSQLite".t$$ FROM public.t"#,
            &connections[1],
            &connections
        ));
        assert!(!uses_registered_connection(
            r#"SELECT * FROM main.t /* JOIN "LabSQLite".t */"#,
            &connections[0],
            &connections
        ));
        assert!(!uses_registered_connection(
            "SELECT * FROM [Sales].[dbo].[t]",
            &connections[2],
            &connections
        ));
    }
    #[test]
    fn namespace_components_are_not_split_on_literal_dots() {
        let (_, a) = normalize_select("SELECT * FROM \"conn\".\"a.b\".\"t\"", false).unwrap();
        let (_, b) = normalize_select("SELECT * FROM \"conn\".\"a\".\"b.t\"", false).unwrap();
        assert_ne!(a[0].staged_name(), b[0].staged_name());
        assert_eq!(
            quoted(DbKind::Postgres, &a[0].parts).unwrap(),
            "\"a.b\".\"t\""
        );
    }
    #[test]
    fn full_column_and_star_names_follow_normalized_relations() {
        let (sql, _) = normalize_select(
            "SELECT \"PG\".public.items.id, \"PG\".public.items.* FROM \"PG\".public.items",
            false,
        )
        .unwrap();
        assert!(sql.contains("\"items\".id"));
        assert!(sql.contains("\"items\".*"));
        assert!(sql.contains("AS \"items\""));
    }
    #[test]
    fn quote_identifiers_and_reject_cross_database_postgres_paths() {
        assert_eq!(
            quoted(DbKind::Mysql, &["db`x".into(), "t".into()]).unwrap(),
            "`db``x`.`t`"
        );
        assert!(quoted(
            DbKind::Postgres,
            &["db".into(), "public".into(), "t".into()]
        )
        .is_err());
        assert!(quoted(DbKind::Odbc, &["schema".into(), "t".into()]).is_err());
    }
}
