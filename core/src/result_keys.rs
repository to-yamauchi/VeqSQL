//! Catalog keys for result columns that can be traced to a named table.
use crate::{
    drivers, federated_names, DbKind, Error, Param, ParamType, QueryResult, Result, Session, Value,
};
use serde::Serialize;
use sqlparser::{
    ast::{Expr, Ident, SelectItem, SetExpr, Statement, TableFactor},
    dialect::{
        Dialect, GenericDialect, MsSqlDialect, MySqlDialect, PostgreSqlDialect, SQLiteDialect,
    },
    parser::Parser,
};
use std::collections::HashMap;

pub mod dml;

#[derive(Clone, Debug, Serialize)]
pub struct KeyMark {
    table: String,
    name: String,
    position: Option<u32>,
    primary: bool,
}

#[derive(Clone)]
struct Relation {
    parts: Vec<String>,
    visible_name: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Names {
    Postgres,
    Oracle,
    Insensitive,
    Exact,
}

impl Names {
    fn identifier(self, ident: &Ident) -> String {
        match (self, ident.quote_style) {
            (Self::Postgres, None) => ident.value.to_ascii_lowercase(),
            (Self::Oracle, None) => ident.value.to_ascii_uppercase(),
            _ => ident.value.clone(),
        }
    }

    fn matches(self, left: &str, right: &str) -> bool {
        if self == Self::Insensitive {
            left.eq_ignore_ascii_case(right)
        } else {
            left == right
        }
    }
}

fn relation(table: &TableFactor, names: Names) -> Option<Relation> {
    let TableFactor::Table {
        name,
        alias,
        args: None,
        version: None,
        json_path: None,
        ..
    } = table
    else {
        return None;
    };
    if alias.as_ref().is_some_and(|a| !a.columns.is_empty()) || name.0.len() > 3 {
        return None;
    }
    let parts = name
        .0
        .iter()
        .map(|part| part.as_ident().map(|id| names.identifier(id)))
        .collect::<Option<Vec<_>>>()?;
    let visible_name = alias
        .as_ref()
        .map(|a| names.identifier(&a.name))
        .unwrap_or(parts.last()?.clone());
    Some(Relation {
        parts,
        visible_name,
    })
}

type ColumnOrigin = Option<(usize, String)>;

fn projection(
    sql: &str,
    columns: &[String],
    dialect: &dyn Dialect,
    names: Names,
) -> Option<(Vec<Relation>, Vec<ColumnOrigin>)> {
    if sql.len() > 64 * 1024 || columns.len() > 1024 {
        return None;
    }
    let statements = Parser::parse_sql(dialect, sql).ok()?;
    let [Statement::Query(query)] = statements.as_slice() else {
        return None;
    };
    if query.with.is_some() {
        return None;
    }
    let SetExpr::Select(select) = query.body.as_ref() else {
        return None;
    };
    let tables = select
        .from
        .iter()
        .flat_map(|from| {
            std::iter::once(&from.relation).chain(from.joins.iter().map(|join| &join.relation))
        })
        .take(5)
        .map(|table| relation(table, names))
        .collect::<Option<Vec<_>>>()?;
    if tables.is_empty() || tables.len() > 4 {
        return None;
    }
    if tables.len() == 1 && select.projection.len() == 1 && select.projection[0].to_string() == "*"
    {
        return Some((
            tables,
            columns
                .iter()
                .map(|column| Some((0, column.clone())))
                .collect(),
        ));
    }
    if select.projection.len() != columns.len() {
        return None;
    }
    let origins = select
        .projection
        .iter()
        .map(|item| {
            let expr = match item {
                SelectItem::UnnamedExpr(expr) | SelectItem::ExprWithAlias { expr, .. } => expr,
                _ => return None,
            };
            match expr {
                Expr::Identifier(column) if tables.len() == 1 => {
                    Some((0, names.identifier(column)))
                }
                Expr::CompoundIdentifier(parts) if parts.len() == 2 => {
                    let alias = names.identifier(&parts[0]);
                    let mut matches = tables
                        .iter()
                        .enumerate()
                        .filter(|(_, table)| names.matches(&table.visible_name, &alias));
                    let (index, _) = matches.next()?;
                    matches
                        .next()
                        .is_none()
                        .then(|| (index, names.identifier(&parts[1])))
                }
                _ => None,
            }
        })
        .collect();
    Some((tables, origins))
}

fn text(name: &str, value: &str) -> Param {
    Param {
        name: name.into(),
        ty: ParamType::Text,
        value: Some(value.into()),
    }
}

async fn query(session: &mut Session, sql: &str, params: &[Param]) -> Result<QueryResult> {
    let mut results = session.run_script(sql, params).await;
    if results.len() != 1 {
        return Err(Error::Sql("キー情報を取得できません".into()));
    }
    let result = results.remove(0)?;
    if result.truncated || !result.warnings.is_empty() {
        return Err(Error::Sql("キー情報を取得できません".into()));
    }
    Ok(result)
}

fn ordinal(value: &Value) -> Option<u32> {
    match value {
        Value::Int(value) => u32::try_from(*value).ok(),
        Value::Text(value) => value.parse().ok(),
        _ => None,
    }
    .filter(|position| *position > 0)
}

async fn access_catalog(
    session: &mut Session,
    parts: &[String],
) -> Result<Vec<(String, String, Option<u32>, bool)>> {
    let [table] = parts else {
        return Ok(Vec::new());
    };
    let Some(root) = session.list_children(&[]).await?.into_iter().next() else {
        return Ok(Vec::new());
    };
    let mut path = vec![root.key, "folder:tables".into()];
    let Some(actual) = session
        .list_children(&path)
        .await?
        .into_iter()
        .find(|node| node.label.eq_ignore_ascii_case(table))
    else {
        return Ok(Vec::new());
    };
    path.push(actual.key);
    let cols = session.list_children(&path).await?;
    let mut keys: Vec<_> = cols
        .into_iter()
        .filter(|col| col.pk)
        .map(|col| ("PRIMARY KEY".into(), col.label, col.pk_position, true))
        .collect();
    if let Ok(Some(indexes)) = session.access_index_keys(&actual.label).await {
        keys.extend(
            indexes
                .into_iter()
                .map(|(name, col, pos)| (name, col, Some(pos), false)),
        );
    }
    Ok(keys)
}

async fn catalog(
    session: &mut Session,
    relation: &Relation,
) -> Result<Vec<(String, String, Option<u32>, bool)>> {
    let kind = session.config.kind;
    let parts = &relation.parts;
    let table = parts.last().unwrap();
    let mut params = Vec::new();
    let sql = match kind {
        DbKind::Sqlite if parts.len() <= 2 => {
            params.push(text("table", table));
            let filter = if parts.len() == 2 {
                params.push(text("db", &parts[0]));
                "AND t.schema=:db COLLATE NOCASE"
            } else {
                ""
            };
            format!("WITH target AS (SELECT t.schema, t.name, t.type FROM pragma_table_list t JOIN pragma_database_list d ON d.name=t.schema WHERE t.name=:table COLLATE NOCASE {filter} ORDER BY CASE t.schema WHEN 'temp' THEN -1 WHEN 'main' THEN 0 ELSE d.seq END LIMIT 1)
                     SELECT 'PRIMARY KEY', c.name, c.pk, 1 FROM target t JOIN pragma_table_xinfo(t.name,t.schema) c WHERE t.type='table' AND c.pk>0
                     UNION ALL SELECT i.name, c.name, c.seqno+1, 0 FROM target t JOIN pragma_index_list(t.name,t.schema) i JOIN pragma_index_info(i.name,t.schema) c WHERE t.type='table' AND i.origin<>'pk' AND c.name IS NOT NULL")
        }
        DbKind::Postgres if parts.len() <= 2 => {
            params.push(text("relation", &federated_names::quoted(kind, parts)?));
            "SELECT c.relname, a.attname, k.pos, CASE WHEN i.indisprimary THEN 1 ELSE 0 END FROM pg_catalog.pg_index i JOIN pg_catalog.pg_class c ON c.oid=i.indexrelid CROSS JOIN LATERAL unnest(i.indkey) WITH ORDINALITY k(attnum,pos) JOIN pg_catalog.pg_attribute a ON a.attrelid=i.indrelid AND a.attnum=k.attnum WHERE i.indrelid=pg_catalog.to_regclass(:relation) AND i.indisvalid AND k.pos<=i.indnkeyatts".into()
        }
        DbKind::Mysql if parts.len() <= 2 => {
            params.push(text("table", table));
            let schema = if parts.len() == 2 {
                params.push(text("db", &parts[0]));
                ":db"
            } else {
                "DATABASE()"
            };
            format!("SELECT INDEX_NAME,COLUMN_NAME,CAST(SEQ_IN_INDEX AS SIGNED),CASE WHEN INDEX_NAME='PRIMARY' THEN 1 ELSE 0 END FROM information_schema.statistics WHERE BINARY TABLE_SCHEMA=BINARY {schema} AND BINARY TABLE_NAME=BINARY :table AND COLUMN_NAME IS NOT NULL")
        }
        DbKind::Mssql if !table.starts_with('#') => {
            params.push(text("relation", &federated_names::quoted(kind, parts)?));
            let db = if parts.len() == 3 {
                format!("{}.", federated_names::quoted(kind, &parts[..1])?)
            } else {
                String::new()
            };
            format!("SELECT i.name,c.name,CAST(ic.key_ordinal AS int),CAST(i.is_primary_key AS int) FROM {db}sys.indexes i JOIN {db}sys.index_columns ic ON i.object_id=ic.object_id AND i.index_id=ic.index_id JOIN {db}sys.columns c ON c.object_id=i.object_id AND c.column_id=ic.column_id WHERE i.object_id=OBJECT_ID(:relation,'U') AND i.is_disabled=0 AND i.is_hypothetical=0 AND ic.key_ordinal>0")
        }
        DbKind::Odbc if drivers::uses_oracle_sql(&session.config) && parts.len() <= 2 => {
            params.push(text("table", table));
            let owner = if parts.len() == 2 {
                params.push(text("owner", &parts[0]));
                ":owner"
            } else {
                "SYS_CONTEXT('USERENV','CURRENT_SCHEMA')"
            };
            format!("SELECT NVL(k.CONSTRAINT_NAME,'PRIMARY KEY'), c.COLUMN_NAME, c.POSITION, 1 FROM ALL_CONSTRAINTS k JOIN ALL_CONS_COLUMNS c ON c.OWNER=k.OWNER AND c.CONSTRAINT_NAME=k.CONSTRAINT_NAME AND c.TABLE_NAME=k.TABLE_NAME WHERE k.CONSTRAINT_TYPE='P' AND k.OWNER={owner} AND k.TABLE_NAME=:table
                     UNION ALL SELECT i.INDEX_NAME,i.COLUMN_NAME,i.COLUMN_POSITION,0 FROM ALL_IND_COLUMNS i JOIN ALL_TAB_COLS c ON c.OWNER=i.TABLE_OWNER AND c.TABLE_NAME=i.TABLE_NAME AND c.COLUMN_NAME=i.COLUMN_NAME WHERE i.TABLE_OWNER={owner} AND i.TABLE_NAME=:table AND c.HIDDEN_COLUMN='NO' AND NOT EXISTS(SELECT 1 FROM ALL_CONSTRAINTS k WHERE k.INDEX_OWNER=i.INDEX_OWNER AND k.INDEX_NAME=i.INDEX_NAME AND k.CONSTRAINT_TYPE='P')")
        }
        DbKind::Odbc if drivers::uses_access_sql(&session.config) => {
            return access_catalog(session, parts).await
        }
        _ => return Ok(Vec::new()),
    };
    query(session, &sql, &params)
        .await?
        .rows
        .into_iter()
        .map(|row| {
            let [Value::Text(name), Value::Text(column), position, primary] = row.as_slice() else {
                return Err(Error::Sql("キー情報を取得できません".into()));
            };
            let position = ordinal(position).ok_or_else(|| Error::Sql("キー情報を取得できません".into()))?;
            let primary = match primary {
                Value::Int(0) => false, Value::Int(1) => true,
                Value::Text(value) if value == "0" => false,
                Value::Text(value) if value == "1" => true,
                _ => return Err(Error::Sql("キー情報を取得できません".into())),
            };
            Ok((name.clone(), column.clone(), Some(position), primary))
        })
        .collect()
}

pub async fn lookup(
    session: &mut Session,
    sql: &str,
    columns: &[String],
) -> Option<Vec<Vec<KeyMark>>> {
    if session.transaction_state_uncertain() {
        return None;
    }
    let (dialect, names) = dialect_names(session)?;
    let (tables, origins) = projection(sql, columns, dialect, names)?;
    let mut keys = HashMap::new();
    for (index, _) in origins.iter().flatten() {
        if let std::collections::hash_map::Entry::Vacant(entry) = keys.entry(*index) {
            entry.insert(catalog(session, &tables[*index]).await.ok()?);
        }
    }
    Some(
        origins
            .into_iter()
            .map(|origin| {
                let Some((index, column)) = origin else {
                    return Vec::new();
                };
                keys[&index]
                    .iter()
                    .filter(|(_, name, _, _)| names.matches(&column, name))
                    .map(|(name, _, position, primary)| KeyMark {
                        table: tables[index].parts.join("."),
                        name: name.clone(),
                        position: *position,
                        primary: *primary,
                    })
                    .collect()
            })
            .collect(),
    )
}

#[derive(Serialize, Default)]
pub struct ComparisonOrder {
    pub primary_key: Vec<usize>,
    pub order_by: Vec<ComparisonOrderColumn>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct ComparisonOrderColumn {
    pub column: usize,
    pub descending: bool,
    pub nulls_first: bool,
}

fn projected_order(
    sql: &str,
    columns: &[String],
    dialect: &dyn Dialect,
    names: Names,
    origins: &[ColumnOrigin],
) -> Option<Vec<ComparisonOrderColumn>> {
    use sqlparser::ast::{OrderByKind, OrderBySort};

    let statements = Parser::parse_sql(dialect, sql).ok()?;
    let [Statement::Query(query)] = statements.as_slice() else {
        return None;
    };
    let order = query.order_by.as_ref()?;
    let OrderByKind::Expressions(expressions) = &order.kind else {
        return None;
    };
    let unique_column = |name: &str| {
        let mut positions = columns
            .iter()
            .enumerate()
            .filter(|(_, c)| names.matches(c, name));
        let position = positions.next()?.0;
        positions.next().is_none().then_some(position)
    };
    if order.interpolate.is_some() {
        return None;
    }
    expressions
        .iter()
        .map(|item| {
            if item.with_fill.is_some() {
                return None;
            }
            let column = match &item.expr {
                Expr::Identifier(id) => unique_column(&names.identifier(id))?,
                Expr::CompoundIdentifier(parts) if parts.len() == 2 => {
                    // A projected identifier with the same origin can have an output alias.
                    // Require an unambiguous qualifier and column.
                    let SetExpr::Select(select) = query.body.as_ref() else {
                        return None;
                    };
                    let [from] = select.from.as_slice() else {
                        return None;
                    };
                    let source = relation(&from.relation, names)?;
                    if !from.joins.is_empty()
                        || !names.matches(&source.visible_name, &names.identifier(&parts[0]))
                    {
                        return None;
                    }
                    let name = names.identifier(&parts[1]);
                    let mut matches = origins.iter().enumerate().filter(|(_, origin)| {
                        origin
                            .as_ref()
                            .is_some_and(|(_, value)| names.matches(&name, value))
                    });
                    let index = matches.next()?.0;
                    matches.next().is_none().then_some(index)?
                }
                Expr::Value(value) => match &value.value {
                    sqlparser::ast::Value::Number(number, _) => {
                        number.parse::<usize>().ok()?.checked_sub(1)?
                    }
                    _ => return None,
                },
                _ => return None,
            };
            if column >= columns.len() {
                return None;
            }
            let descending = match item.options.sort {
                None | Some(OrderBySort::Asc) => false,
                Some(OrderBySort::Desc) => true,
                _ => return None,
            };
            let nulls_first = item.options.nulls_first.unwrap_or_else(|| {
                if matches!(names, Names::Postgres | Names::Oracle) {
                    descending
                } else {
                    !descending
                }
            });
            Some(ComparisonOrderColumn {
                column,
                descending,
                nulls_first,
            })
        })
        .collect()
}

async fn projected_primary_key(
    session: &mut Session,
    tables: &[Relation],
    origins: &[ColumnOrigin],
    names: Names,
) -> Option<Vec<usize>> {
    let [table] = tables else {
        return None;
    };
    let mut key: Vec<_> = catalog(session, table)
        .await
        .ok()?
        .into_iter()
        .filter(|item| item.3)
        .collect();
    key.sort_by_key(|item| item.2);
    if key.len() > 1
        && key
            .iter()
            .enumerate()
            .any(|(i, item)| item.2 != Some(i as u32 + 1))
    {
        return None;
    }
    key.into_iter()
        .map(|(_, column, _, _)| {
            origins.iter().position(|origin| {
                origin
                    .as_ref()
                    .is_some_and(|(_, name)| names.matches(name, &column))
            })
        })
        .collect()
}

/// Unlike the optional display lookup, propagate catalog errors so an unsafe
/// fallback can never be inferred from a failed metadata query.
pub(crate) async fn strict_primary_key(
    session: &mut Session, sql: &str, columns: &[String],
) -> Result<Vec<usize>> {
    if session.transaction_state_uncertain() || sql.len() > 64 * 1024 || columns.len() > 1024 {
        return Err(Error::Sql("キー情報を取得できません".into()));
    }
    let (dialect, names) = dialect_names(session).ok_or_else(|| Error::Unsupported("主キー情報の取得に対応していません".into()))?;
    let (tables, origins) = projection(sql, columns, dialect, names)
        .ok_or_else(|| Error::Sql("キー情報を取得できません".into()))?;
    let [table] = tables.as_slice() else { return Err(Error::Sql("キー情報を取得できません".into())); };
    let mut key: Vec<_> = catalog(session, table).await?.into_iter().filter(|item| item.3).collect();
    key.sort_by_key(|item| item.2);
    if key.iter().enumerate().any(|(index, item)| item.2 != Some(index as u32 + 1)) {
        return Err(Error::Sql("キー情報を取得できません".into()));
    }
    key.into_iter().map(|(_, column, _, _)| {
        let matches: Vec<_> = origins.iter().enumerate().filter(|(_, origin)|
            origin.as_ref().is_some_and(|(_, name)| names.matches(name, &column))).collect();
        if matches.len() != 1 { return Err(Error::Sql("キー情報を取得できません".into())); }
        Ok(matches[0].0)
    }).collect()
}

pub async fn comparison_order(
    session: &mut Session,
    sql: &str,
    columns: &[String],
) -> ComparisonOrder {
    let mut order = ComparisonOrder::default();
    if session.transaction_state_uncertain() || sql.len() > 64 * 1024 || columns.len() > 1024 {
        return order;
    }
    let Some((dialect, names)) = dialect_names(session) else {
        return order;
    };
    let projection = projection(sql, columns, dialect, names);
    let origins = projection.as_ref().map_or(&[][..], |(_, origins)| origins);
    order.order_by = projected_order(sql, columns, dialect, names, origins).unwrap_or_default();
    if let Some((tables, origins)) = projection {
        order.primary_key = projected_primary_key(session, &tables, &origins, names)
            .await
            .unwrap_or_default();
    }
    order
}

fn dialect_names(session: &Session) -> Option<(&'static dyn Dialect, Names)> {
    Some(match session.config.kind {
        DbKind::Sqlite => (&SQLiteDialect {}, Names::Insensitive),
        DbKind::Mysql => (&MySqlDialect {}, Names::Exact),
        DbKind::Postgres => (&PostgreSqlDialect {}, Names::Postgres),
        // SQL Server catalogs can distinguish names differing only in case.
        DbKind::Mssql => (&MsSqlDialect {}, Names::Exact),
        DbKind::Odbc if drivers::uses_oracle_sql(&session.config) => {
            (&GenericDialect {}, Names::Oracle)
        }
        DbKind::Odbc if drivers::uses_access_sql(&session.config) => {
            (&MsSqlDialect {}, Names::Insensitive)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn comparison_order_keeps_full_primary_key_and_projected_sort_order() {
        let config = serde_json::from_str(
            r#"{"id":"compare-order","name":"compare-order","kind":"sqlite","database":":memory:"}"#,
        ).unwrap();
        let mut session = Session::open(config).await.unwrap();
        session
            .run_script(
                "CREATE TABLE t (a INTEGER, b INTEGER, label TEXT, PRIMARY KEY(b,a))",
                &[],
            )
            .await
            .remove(0)
            .unwrap();
        let columns = ["alias", "label", "b"].map(String::from);
        let order = comparison_order(
            &mut session,
            "SELECT a AS alias,label,b FROM t ORDER BY label DESC NULLS LAST, 1 ASC",
            &columns,
        )
        .await;
        assert_eq!(order.primary_key, [2, 0]);
        assert_eq!(
            order.order_by,
            [
                ComparisonOrderColumn {
                    column: 1,
                    descending: true,
                    nulls_first: false
                },
                ComparisonOrderColumn {
                    column: 0,
                    descending: false,
                    nulls_first: true
                },
            ]
        );
        let order = comparison_order(
            &mut session,
            "SELECT a FROM t ORDER BY length(label)",
            &["a".into()],
        )
        .await;
        assert!(order.primary_key.is_empty());
        assert!(order.order_by.is_empty());
    }

    #[tokio::test]
    async fn sqlite_join_retains_source_column_aliases_and_composite_order() {
        let config = serde_json::from_str(
            r#"{"id":"key-test","name":"key-test","kind":"sqlite","database":":memory:"}"#,
        )
        .unwrap();
        let mut session = Session::open(config).await.unwrap();
        for result in session
            .run_script(
                "CREATE TABLE tag(id INTEGER, seq INTEGER, label TEXT, PRIMARY KEY(seq,id));
             CREATE INDEX by_label ON tag(label,id);
             CREATE TABLE orders(id INTEGER PRIMARY KEY, memo TEXT);",
                &[],
            )
            .await
        {
            result.unwrap();
        }
        let columns = ["tag_alias", "seq", "label", "id", "memo", "fake_id"].map(String::from);
        let keys = lookup(&mut session,
            "SELECT t.id AS tag_alias,t.seq,t.label,o.id,o.memo,t.id+1 AS fake_id FROM tag t JOIN orders o ON t.id=o.id",
            &columns,
        ).await.unwrap();
        assert!(keys[0]
            .iter()
            .any(|m| m.primary && m.position == Some(2) && m.table == "tag"));
        assert!(keys[0]
            .iter()
            .any(|m| !m.primary && m.name == "by_label" && m.position == Some(2)));
        assert!(keys[1].iter().any(|m| m.primary && m.position == Some(1)));
        assert!(keys[2].iter().any(|m| !m.primary && m.position == Some(1)));
        assert!(keys[3].iter().any(|m| m.primary && m.table == "orders"));
        assert!(keys[4].is_empty() && keys[5].is_empty());
        assert!(lookup(
            &mut session,
            "WITH tag AS (SELECT id FROM orders) SELECT * FROM tag",
            &["id".into()]
        )
        .await
        .is_none());
        for result in session
            .run_script(
                "CREATE TEMP TABLE tag(id INTEGER, seq INTEGER PRIMARY KEY)",
                &[],
            )
            .await
        {
            result.unwrap();
        }
        let temp = lookup(
            &mut session,
            "SELECT * FROM tag",
            &["id".into(), "seq".into()],
        )
        .await
        .unwrap();
        assert!(temp[0].is_empty());
        assert_eq!(temp[1][0].position, Some(1));
    }
}
