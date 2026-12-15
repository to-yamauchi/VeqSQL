use super::*;
use serde::Deserialize;
use std::{collections::HashSet, fmt::Write as _};

const MAX_ROWS: usize = 1_000;
const MAX_CELLS: usize = 100_000;
const MAX_BYTES: usize = 5 * 1024 * 1024;
const NO_SOURCE: &str = "SQLにできるのは、取得元が1つの実テーブルだと確認できる結果です";
const NO_KEY: &str = "主キーの全列をSELECT結果に含めてください";
const TOO_LARGE: &str = "コピー範囲が大きすぎます。行・列の選択を絞ってください";
const BAD_VALUE: &str = "SQLに変換できない値が含まれています";
const INSERT_TARGET: &str = "{{target_table}}";

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    Insert,
    Update,
    Delete,
}

fn error(message: &str) -> Error {
    Error::Sql(message.into())
}

async fn base_table(session: &mut Session, parts: &[String]) -> Result<Vec<String>> {
    let table = parts.last().ok_or_else(|| error(NO_SOURCE))?;
    let kind = session.config.kind;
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
            format!("SELECT t.schema,t.name,t.type FROM pragma_table_list t JOIN pragma_database_list d ON d.name=t.schema WHERE t.name=:table COLLATE NOCASE {filter} ORDER BY CASE t.schema WHEN 'temp' THEN -1 WHEN 'main' THEN 0 ELSE d.seq END LIMIT 1")
        }
        DbKind::Postgres if parts.len() <= 2 => {
            params.push(text("relation", &federated_names::quoted(kind, parts)?));
            "SELECT n.nspname,c.relname FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON c.relnamespace=n.oid WHERE c.oid=pg_catalog.to_regclass(:relation) AND c.relkind IN ('r','p') AND c.relpersistence<>'t'".into()
        }
        DbKind::Mysql if parts.len() <= 2 => {
            params.push(text("table", table));
            let schema = if parts.len() == 2 {
                params.push(text("db", &parts[0]));
                ":db"
            } else {
                "DATABASE()"
            };
            format!("SELECT CAST(TABLE_SCHEMA AS CHAR CHARACTER SET utf8mb4),CAST(TABLE_NAME AS CHAR CHARACTER SET utf8mb4) FROM information_schema.tables WHERE BINARY TABLE_SCHEMA=BINARY {schema} AND BINARY TABLE_NAME=BINARY :table AND TABLE_TYPE='BASE TABLE'")
        }
        DbKind::Mssql if !table.starts_with('#') => {
            params.push(text("relation", &federated_names::quoted(kind, parts)?));
            let db = if parts.len() == 3 {
                format!("{}.", federated_names::quoted(kind, &parts[..1])?)
            } else {
                String::new()
            };
            if parts.len() == 3 {
                params.push(text("db", &parts[0]));
            }
            let database = if parts.len() == 3 { ":db" } else { "DB_NAME()" };
            format!("SELECT {database},s.name,t.name FROM {db}sys.tables t JOIN {db}sys.schemas s ON t.schema_id=s.schema_id WHERE t.object_id=OBJECT_ID(:relation,'U')")
        }
        DbKind::Odbc if drivers::uses_oracle_sql(&session.config) && parts.len() <= 2 => {
            params.push(text("table", table));
            let owner = if parts.len() == 2 {
                params.push(text("owner", &parts[0]));
                ":owner"
            } else {
                "SYS_CONTEXT('USERENV','CURRENT_SCHEMA')"
            };
            format!("SELECT OWNER,TABLE_NAME FROM ALL_TABLES WHERE OWNER={owner} AND TABLE_NAME=:table AND TEMPORARY='N'")
        }
        DbKind::Odbc if drivers::uses_access_sql(&session.config) && parts.len() == 1 => {
            let db = session
                .list_children(&[])
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| error(NO_SOURCE))?;
            let tables = session
                .list_children(&[db.key, "folder:tables".into()])
                .await?;
            return tables
                .into_iter()
                .find(|n| n.label.eq_ignore_ascii_case(table))
                .map(|n| vec![n.label])
                .ok_or_else(|| error(NO_SOURCE));
        }
        _ => return Err(error(NO_SOURCE)),
    };
    let result = query(session, &sql, &params).await?;
    let [row] = result.rows.as_slice() else {
        return Err(error(NO_SOURCE));
    };
    let mut qualified = row
        .iter()
        .map(|v| match v {
            Value::Text(s) => Ok(s.clone()),
            _ => Err(error(NO_SOURCE)),
        })
        .collect::<Result<Vec<_>>>()?;
    if kind == DbKind::Sqlite {
        if qualified.pop().as_deref() != Some("table")
            || qualified.first().is_some_and(|db| db == "temp")
        {
            return Err(error(NO_SOURCE));
        }
    }
    if kind == DbKind::Mysql {
        let show = format!(
            "SHOW CREATE TABLE {}",
            federated_names::quoted(kind, &qualified)?
        );
        let definition = query(session, &show, &[]).await?;
        if !matches!(definition.rows.first().and_then(|r| r.get(1)),
            Some(Value::Text(sql)) if sql.starts_with("CREATE TABLE "))
        {
            return Err(error(NO_SOURCE));
        }
    }
    Ok(qualified)
}

const ACCESS_REPLAY_SHAPE: &str = "同じ実行内で再比較できるのは、同梱Access接続で単一の実テーブルを直接参照するSELECTです。関数や絞り込みを含む場合は、更新の後に同じSELECTを明示してください";

fn access_replay_shape(sql: &str) -> Option<(String, String, String)> {
    use sqlparser::ast::{OrderByKind, OrderBySort};
    let statements = Parser::parse_sql(&MsSqlDialect {}, sql).ok()?;
    let [Statement::Query(query)] = statements.as_slice() else {
        return None;
    };
    let SetExpr::Select(select) = query.body.as_ref() else {
        return None;
    };
    let [from] = select.from.as_slice() else {
        return None;
    };
    let TableFactor::Table { name, .. } = &from.relation else {
        return None;
    };
    let [table] = name.0.as_slice() else {
        return None;
    };
    let table = table.as_ident()?;
    let quote =
        |id: &Ident| federated_names::quoted(DbKind::Odbc, std::slice::from_ref(&id.value)).ok();
    let mut fields = Vec::new();
    for item in &select.projection {
        fields.push(match item {
            SelectItem::Wildcard(_) if item.to_string() == "*" => "*".to_owned(),
            SelectItem::UnnamedExpr(Expr::Identifier(column)) => quote(column)?,
            _ => return None,
        });
    }
    let mut normalized = format!(
        "SELECT {} FROM {table}",
        select
            .projection
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut order_sql = String::new();
    if let Some(order) = &query.order_by {
        let OrderByKind::Expressions(expressions) = &order.kind else {
            return None;
        };
        if order.interpolate.is_some() {
            return None;
        }
        let mut sorted = Vec::new();
        for expression in expressions {
            let Expr::Identifier(column) = &expression.expr else {
                return None;
            };
            let direction = match expression.options.sort {
                Some(OrderBySort::Asc) => " ASC",
                Some(OrderBySort::Desc) => " DESC",
                None => "",
                _ => return None,
            };
            if expression.with_fill.is_some() || expression.options.nulls_first.is_some() {
                return None;
            }
            sorted.push(format!("{}{direction}", quote(column)?));
        }
        normalized.push_str(&format!(" {order}"));
        order_sql = format!(" ORDER BY {}", sorted.join(", "));
    }
    // Check the complete parsed statement, then execute generated SQL containing only quoted identifiers.
    if fields.is_empty() || query.to_string() != normalized || quote(table).is_none() {
        return None;
    }
    Some((table.value.clone(), fields.join(", "), order_sql))
}

pub async fn comparison_access_select(session: &mut Session, sql: &str) -> Result<String> {
    if crate::direct_db_kind(&session.config) != Some(true) || session.transaction_state_uncertain()
    {
        return Err(error(ACCESS_REPLAY_SHAPE));
    }
    let statement = session.comparison_select(sql)?;
    let (table, fields, order) =
        access_replay_shape(&statement).ok_or_else(|| error(ACCESS_REPLAY_SHAPE))?;
    let table = base_table(session, &[table])
        .await
        .map_err(|err| match err {
            Error::Sql(message) if message == NO_SOURCE => error(ACCESS_REPLAY_SHAPE),
            other => other,
        })?;
    let table = federated_names::quoted(DbKind::Odbc, &table)?;
    Ok(format!("SELECT {fields} FROM {table}{order}"))
}

fn literal(kind: DbKind, value: &Value) -> Result<String> {
    let quoted = |s: &str| format!("'{}'", s.replace('\'', "''"));
    Ok(match value {
        Value::Null => "NULL".into(),
        Value::Bool(value) if kind == DbKind::Postgres => {
            if *value { "TRUE" } else { "FALSE" }.into()
        }
        Value::Bool(value) => usize::from(*value).to_string(),
        Value::Int(value) => value.to_string(),
        Value::Float(value) if value.is_finite() => format!("{value:e}"),
        Value::Text(s) if s.len() <= MAX_BYTES / 2 => {
            if kind == DbKind::Mysql && s.contains(['\\', '\0']) {
                let mut hex = String::with_capacity(s.len() * 2);
                for byte in s.bytes() {
                    let _ = write!(hex, "{byte:02x}");
                }
                format!("CONVERT(X'{hex}' USING utf8mb4)")
            } else if s.contains('\0') {
                return Err(error(BAD_VALUE));
            } else if kind == DbKind::Postgres && s.contains('\\') {
                format!("E{}", quoted(&s.replace('\\', "\\\\")))
            } else if kind == DbKind::Mssql {
                format!("N{}", quoted(s))
            } else {
                quoted(s)
            }
        }
        _ => return Err(error(BAD_VALUE)),
    })
}

fn key_predicate(kind: DbKind, column: &str, value: &Value) -> Result<String> {
    let sql = literal(kind, value)?;
    if kind == DbKind::Mysql && matches!(value, Value::Text(_)) {
        // The driver also uses Text for DECIMAL and unsigned BIGINT.
        // MySQL can compare a numeric column and string through floating point.
        return Ok(format!(
            "BINARY CAST({column} AS CHAR CHARACTER SET utf8mb4) = BINARY {sql}"
        ));
    }
    Ok(format!("{column} = {sql}"))
}

fn insert_rows(
    kind: DbKind,
    table: &str,
    fields: &[(usize, String)],
    rows: &[Vec<Value>],
) -> Result<String> {
    let names = fields
        .iter()
        .map(|(_, name)| name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut sql = String::new();
    for row in rows {
        let values = fields
            .iter()
            .map(|(index, _)| literal(kind, &row[*index]))
            .collect::<Result<Vec<_>>>()?
            .join(", ");
        let _ = writeln!(sql, "INSERT INTO {table} ({names}) VALUES ({values});");
        if sql.len() > MAX_BYTES {
            return Err(error(TOO_LARGE));
        }
    }
    Ok(sql)
}

fn insert_template(
    kind: DbKind,
    identifier_style: DbKind,
    columns: &[String],
    selected: &[usize],
    rows: &[Vec<Value>],
) -> Result<String> {
    let mut seen = HashSet::new();
    let mut fields = Vec::with_capacity(selected.len());
    for &index in selected {
        let name = &columns[index];
        if name.trim().is_empty() || !seen.insert(name.to_ascii_lowercase()) {
            return Err(error(
                "空または重複する列名には、SELECTのASで名前を付けてください",
            ));
        }
        fields.push((
            index,
            federated_names::quoted(identifier_style, std::slice::from_ref(name))?,
        ));
    }
    // An incomplete table identifier makes a pasted template fail until the destination is supplied.
    insert_rows(kind, INSERT_TARGET, &fields, rows)
}

pub async fn format_selection(
    session: &mut Session,
    statement: &str,
    columns: &[String],
    rows: &[Vec<Value>],
    selected: &[usize],
    operation: Operation,
) -> Result<String> {
    if rows.is_empty()
        || rows.len() > MAX_ROWS
        || rows.len().saturating_mul(columns.len()) > MAX_CELLS
        || rows.iter().any(|row| row.len() != columns.len())
        || rows
            .iter()
            .flatten()
            .filter_map(|value| match value {
                Value::Text(text) => Some(text.len()),
                _ => None,
            })
            .fold(0usize, usize::saturating_add)
            > MAX_BYTES
    {
        return Err(error(TOO_LARGE));
    }
    if session.transaction_state_uncertain() {
        return Err(error(NO_SOURCE));
    }
    if operation != Operation::Delete
        && (selected.is_empty() || selected.iter().any(|&index| index >= columns.len()))
    {
        return Err(error(BAD_VALUE));
    }
    let kind = session.config.kind;
    let identifier_style = if drivers::uses_oracle_sql(&session.config) {
        DbKind::Postgres
    } else {
        kind
    };
    let without_source = || match operation {
        Operation::Insert => insert_template(kind, identifier_style, columns, selected, rows),
        _ => Err(error(NO_SOURCE)),
    };
    let Some((dialect, names)) = dialect_names(session) else {
        return without_source();
    };
    let Some((tables, origins)) = projection(statement, columns, dialect, names) else {
        return without_source();
    };
    let [relation] = tables.as_slice() else {
        return without_source();
    };
    if operation == Operation::Insert && selected.iter().any(|&index| origins[index].is_none()) {
        return without_source();
    }
    let parts = match base_table(session, &relation.parts).await {
        Err(Error::Sql(message)) if message == NO_SOURCE => return without_source(),
        result => result?,
    };
    let table = federated_names::quoted(identifier_style, &parts)?;
    let ident = |name: &str| federated_names::quoted(identifier_style, &[name.to_owned()]);
    let mut keys = Vec::new();
    if operation != Operation::Insert {
        let relation = Relation {
            parts,
            visible_name: relation.visible_name.clone(),
        };
        let mut primary = catalog(session, &relation)
            .await?
            .into_iter()
            .filter(|key| key.3)
            .collect::<Vec<_>>();
        primary.sort_by_key(|key| key.2);
        if primary.is_empty()
            || (primary.len() > 1
                && primary
                    .iter()
                    .enumerate()
                    .any(|(i, key)| key.2 != Some(i as u32 + 1)))
        {
            return Err(error(NO_KEY));
        }
        for (_, key, _, _) in primary {
            let index = origins
                .iter()
                .position(|origin| {
                    origin
                        .as_ref()
                        .is_some_and(|(_, name)| names.matches(name, &key))
                })
                .ok_or_else(|| error(NO_KEY))?;
            keys.push((index, key));
        }
    }
    let mut fields: Vec<(usize, &str)> = Vec::new();
    if operation != Operation::Delete {
        for &index in selected {
            let (_, name) = origins
                .get(index)
                .and_then(Option::as_ref)
                .ok_or_else(|| error("式や計算結果の列はUPDATEに使えません"))?;
            if operation == Operation::Update
                && keys.iter().any(|(_, key)| names.matches(name, key))
            {
                continue;
            }
            if !fields.iter().any(|(_, field)| names.matches(name, field)) {
                fields.push((index, name));
            }
        }
        if fields.is_empty() {
            return Err(error(if operation == Operation::Update {
                "更新する主キー以外の列を選択してください"
            } else {
                BAD_VALUE
            }));
        }
    }
    let fields = fields
        .into_iter()
        .map(|(i, name)| Ok((i, ident(name)?)))
        .collect::<Result<Vec<_>>>()?;
    if operation == Operation::Insert {
        return insert_rows(kind, &table, &fields, rows);
    }
    let keys = keys
        .into_iter()
        .map(|(i, name)| Ok((i, ident(&name)?)))
        .collect::<Result<Vec<_>>>()?;
    let mut seen = HashSet::new();
    let mut sql = String::new();
    for row in rows {
        let value = |index| literal(kind, &row[index]);
        let mut where_parts = Vec::new();
        for (index, name) in &keys {
            if matches!(row[*index], Value::Null)
                || (drivers::uses_oracle_sql(&session.config)
                    && matches!(&row[*index], Value::Text(text) if text.is_empty()))
            {
                return Err(error(
                    "主キーに空の値または重複があるためSQLを作成できません",
                ));
            }
            where_parts.push(key_predicate(kind, name, &row[*index])?);
        }
        let predicate = where_parts.join(" AND ");
        if !seen.insert(predicate.clone()) {
            return Err(error(
                "主キーに空の値または重複があるためSQLを作成できません",
            ));
        }
        match operation {
            Operation::Insert => unreachable!("INSERT statements were formatted above"),
            Operation::Update => {
                let entries = fields
                    .iter()
                    .map(|(index, name)| Ok(format!("{name} = {}", value(*index)?)))
                    .collect::<Result<Vec<_>>>()?
                    .join(", ");
                let _ = writeln!(sql, "UPDATE {table} SET {entries} WHERE {predicate};");
            }
            Operation::Delete => {
                let _ = writeln!(sql, "DELETE FROM {table} WHERE {predicate};");
            }
        }
        if sql.len() > MAX_BYTES {
            return Err(error(TOO_LARGE));
        }
    }
    Ok(sql)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_access_replay_accepts_identifiers_and_rejects_expressions_and_other_targets() {
        assert_eq!(
            access_replay_shape(
                "SELECT [order id], amount FROM [vqs_change] ORDER BY [order id] DESC"
            ),
            Some((
                "vqs_change".into(),
                "[order id], [amount]".into(),
                " ORDER BY [order id] DESC".into()
            ))
        );
        assert_eq!(
            access_replay_shape("-- before\nSELECT * FROM [vqs_change];")
                .unwrap()
                .1,
            "*"
        );
        for sql in [
            "SELECT dbo.side_effect() FROM t",
            "SELECT * FROM t WHERE change_data(id) = 1",
            "SELECT * FROM t ORDER BY run_code(id)",
            "SELECT * INTO backup FROM t",
            "SELECT * FROM t INNER JOIN x ON t.id=x.id",
            "SELECT * FROM t IN 'other.accdb'",
            "SELECT * FROM dbo.t",
            "SELECT * FROM t; DELETE FROM t",
        ] {
            assert!(access_replay_shape(sql).is_none(), "{sql}");
        }
    }

    #[test]
    fn mysql_key_text_is_compared_without_float_coercion() {
        let text = Value::Text("18446744073709551614".into());
        assert_eq!(
            key_predicate(DbKind::Mysql, "`id`", &text).unwrap(),
            "BINARY CAST(`id` AS CHAR CHARACTER SET utf8mb4) = BINARY '18446744073709551614'"
        );
        assert_eq!(
            key_predicate(DbKind::Mysql, "`id`", &Value::Int(42)).unwrap(),
            "`id` = 42"
        );
    }

    #[tokio::test]
    async fn aggregate_insert_uses_result_labels_and_requires_a_destination() {
        let config = serde_json::from_str(
            r#"{"id":"copy","name":"copy","kind":"sqlite","database":":memory:"}"#,
        )
        .unwrap();
        let mut session = Session::open(config).await.unwrap();
        for outcome in session
            .run_script(
                "CREATE TABLE orders(id INTEGER PRIMARY KEY);
             INSERT INTO orders VALUES (1),(3);
             CREATE TABLE counts(order_count INTEGER, first_id INTEGER, last_id INTEGER)",
                &[],
            )
            .await
        {
            outcome.unwrap();
        }
        let statement =
            "SELECT COUNT(*) AS order_count, MIN(id) AS first_id, MAX(id) AS last_id FROM orders";
        let result = query(&mut session, statement, &[]).await.unwrap();
        let sql = format_selection(
            &mut session,
            statement,
            &result.columns,
            &result.rows,
            &[0, 2, 1],
            Operation::Insert,
        )
        .await
        .unwrap();
        assert_eq!(sql, "INSERT INTO {{target_table}} (\"order_count\", \"last_id\", \"first_id\") VALUES (2, 3, 1);\n");
        assert!(session.run_script(&sql, &[]).await[0].is_err());
        session
            .run_script(&sql.replace(INSERT_TARGET, "counts"), &[])
            .await
            .pop()
            .unwrap()
            .unwrap();
        let replay = query(
            &mut session,
            "SELECT order_count, first_id, last_id FROM counts",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(replay.rows, result.rows);
        assert!(format_selection(
            &mut session,
            statement,
            &result.columns,
            &result.rows,
            &[0],
            Operation::Update,
        )
        .await
        .is_err());
    }

    #[tokio::test]
    async fn copied_sql_quotes_aliases_retains_full_composite_where_and_round_trips() {
        let config = serde_json::from_str(
            r#"{"id":"copy","name":"copy","kind":"sqlite","database":":memory:"}"#,
        )
        .unwrap();
        let mut session = Session::open(config).await.unwrap();
        for outcome in session
            .run_script(
                "CREATE TABLE sample(a INTEGER,b INTEGER,note TEXT,PRIMARY KEY(a,b));
             INSERT INTO sample VALUES (1,1,'one'),(1,2,'two'),(1,3,'three')",
                &[],
            )
            .await
        {
            outcome.unwrap();
        }
        let statement = "SELECT a,b,note AS label FROM sample";
        let columns = ["a", "b", "label"].map(String::from);
        let rows = [
            vec![
                Value::Int(1),
                Value::Int(2),
                Value::Text("日本語 'quote'".into()),
            ],
            vec![Value::Int(1), Value::Int(3), Value::Null],
        ];
        let update = format_selection(
            &mut session,
            statement,
            &columns,
            &rows,
            &[0, 1, 2],
            Operation::Update,
        )
        .await
        .unwrap();
        assert_eq!(update, "UPDATE \"main\".\"sample\" SET \"note\" = '日本語 ''quote''' WHERE \"a\" = 1 AND \"b\" = 2;\nUPDATE \"main\".\"sample\" SET \"note\" = NULL WHERE \"a\" = 1 AND \"b\" = 3;\n");
        let delete = format_selection(
            &mut session,
            statement,
            &columns,
            &rows,
            &[2],
            Operation::Delete,
        )
        .await
        .unwrap();
        assert!(delete
            .lines()
            .all(|line| line.contains("WHERE \"a\" = 1 AND \"b\" = ")));
        let insert = format_selection(
            &mut session,
            statement,
            &columns,
            &rows,
            &[0, 1, 2],
            Operation::Insert,
        )
        .await
        .unwrap();
        let unchanged = query(&mut session, "SELECT note FROM sample WHERE b=2", &[])
            .await
            .unwrap();
        assert_eq!(unchanged.rows, vec![vec![Value::Text("two".into())]]);
        for command in [&update, &delete, &insert] {
            for outcome in session.run_script(command, &[]).await {
                outcome.unwrap();
            }
        }
        let restored = query(
            &mut session,
            "SELECT a,b,note FROM sample WHERE b>=2 ORDER BY b",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(restored.rows, rows);
        assert!(format_selection(
            &mut session,
            "SELECT note AS label FROM sample",
            &["label".into()],
            &[vec![Value::Text("item".into())]],
            &[0],
            Operation::Delete
        )
        .await
        .is_err());
        assert!(format_selection(
            &mut session,
            "SELECT x.a,x.b,x.note FROM sample x JOIN sample y ON x.a=y.a",
            &columns,
            &rows,
            &[2],
            Operation::Delete
        )
        .await
        .is_err());
    }
}
