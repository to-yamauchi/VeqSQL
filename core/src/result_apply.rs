//! SQL結果を名前で対応する列へ反映する。反映先は1接続、成功後も未コミット。
use crate::{DbKind, Error, Param, ParamType, QueryResult, Result, Session, Value};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    Insert,
    Update,
    Delete,
}

/// 結合または通常SELECTの結果。列名を反映先列名として扱う。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub target_id: String,
    pub table: String,
    #[serde(default)]
    pub namespace: Vec<String>,
    pub operation: Operation,
    pub keys: Vec<usize>,
    pub result: QueryResult,
}

/// プレビュー時点で構造を確認する。DB操作は行わない。
pub fn validate(request: &Request) -> Result<()> {
    let fail = |s: &str| Error::Sql(s.into());
    if request.target_id.is_empty()
        || request.table.trim().is_empty()
        || request.table.contains('\0')
        || request
            .namespace
            .iter()
            .any(|n| n.is_empty() || n.contains('\0'))
    {
        return Err(fail("反映先の接続とテーブルを指定してください"));
    }
    let result = &request.result;
    if result.truncated
        || result.rows.is_empty()
        || result.rows.len() > 5_000
        || result.estimated_bytes() > 16 * 1024 * 1024
    {
        return Err(fail(
            "反映できるのは切り詰めのない1～5,000行・概算16MiB以内の結果です",
        ));
    }
    let mut names = HashSet::new();
    if result.columns.is_empty()
        || result
            .columns
            .iter()
            .any(|c| c.is_empty() || c.contains('\0') || !names.insert(c.to_ascii_lowercase()))
    {
        return Err(fail(
            "列名が空または重複しています。SQLの別名で反映先列名を指定してください",
        ));
    }
    let mut keys = HashSet::new();
    if request
        .keys
        .iter()
        .any(|i| *i >= result.columns.len() || !keys.insert(*i))
    {
        return Err(fail("照合キーの指定が不正です"));
    }
    if request.operation != Operation::Insert && keys.is_empty() {
        return Err(fail("UPDATE・DELETEには照合キーを1列以上指定してください"));
    }
    if request.operation == Operation::Update && keys.len() == result.columns.len() {
        return Err(fail(
            "更新する列がありません。キー以外の列も取得してください",
        ));
    }
    let mut seen = HashSet::new();
    for row in &result.rows {
        if row.len() != result.columns.len() {
            return Err(fail("結果の列数が一致しません"));
        }
        for value in row {
            if matches!(value, Value::Bytes(_))
                || matches!(value, Value::Float(v) if !v.is_finite())
            {
                return Err(fail("バイナリや取得できない数値を含む結果は反映できません"));
            }
        }
        if request.operation != Operation::Insert {
            let mut key_values = Vec::new();
            for i in &request.keys {
                let value = row.get(*i).ok_or_else(|| fail("照合キーがありません"))?;
                if matches!(value, Value::Null | Value::Float(_)) {
                    return Err(fail("照合キーにNULLや浮動小数点数は使えません"));
                }
                key_values.push(value);
            }
            let encoded =
                serde_json::to_string(&key_values).map_err(|_| fail("照合キーを確認できません"))?;
            if !seen.insert(encoded) {
                return Err(fail(
                    "結果内の照合キーが重複しています。JOIN条件を確認してください",
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn quote(kind: DbKind, name: &str) -> Result<String> {
    if name.is_empty() || name.contains('\0') {
        return Err(Error::Sql("識別子が不正です".into()));
    }
    Ok(match kind {
        DbKind::Mysql => format!("`{}`", name.replace('`', "``")),
        DbKind::Mssql => format!("[{}]", name.replace(']', "]]")),
        DbKind::Odbc => {
            if name.contains(']') {
                return Err(Error::Sql(
                    "Accessの反映先識別子に閉じ角括弧は使えません".into(),
                ));
            }
            format!("[{name}]")
        }
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    })
}

pub(crate) fn table_sql(request: &Request, kind: DbKind) -> Result<String> {
    let mut parts = request.namespace.clone();
    parts.push(request.table.clone());
    if request.namespace.is_empty() {
        return quote(kind, &request.table);
    }
    #[cfg(feature = "sqlite")]
    {
        return crate::federated_names::quoted(kind, &parts);
    }
    #[cfg(not(feature = "sqlite"))]
    {
        Err(Error::Unsupported(
            "Qualified targets require sqlite support".into(),
        ))
    }
}
fn param(index: usize, value: &Value) -> Param {
    let (ty, value) = match value {
        Value::Null => (ParamType::Null, None),
        Value::Bool(v) => (ParamType::Bool, Some(v.to_string())),
        Value::Int(v) => (ParamType::Int, Some(v.to_string())),
        Value::Float(v) => (ParamType::Float, Some(v.to_string())),
        Value::Text(v) => (ParamType::Text, Some(v.clone())),
        Value::Bytes(_) => (ParamType::Null, None), // validate rejects binary before SQL execution.
    };
    Param {
        name: format!("veq_{index}"),
        ty,
        value,
    }
}

fn checked_affected(result: &QueryResult, operation: Operation) -> Result<u64> {
    if result.affected_unknown {
        return Err(Error::Sql(
            "DBから反映件数を取得できないため、今回の反映を取り消します".into(),
        ));
    }
    if result.affected > 1 || (operation == Operation::Insert && result.affected != 1) {
        return Err(Error::Sql(
            "1行の反映件数を確認できません。照合キーを確認してください".into(),
        ));
    }
    Ok(result.affected)
}

#[cfg(test)]
mod affected_tests {
    use super::*;
    #[test]
    fn unreported_affected_rows_are_never_accepted_as_zero() {
        let unknown = QueryResult {
            affected_unknown: true,
            ..Default::default()
        };
        for operation in [Operation::Insert, Operation::Update, Operation::Delete] {
            assert!(checked_affected(&unknown, operation).is_err());
        }
        let multiple = QueryResult {
            affected: 2,
            ..Default::default()
        };
        assert!(checked_affected(&multiple, Operation::Update).is_err());
        assert_eq!(
            checked_affected(&QueryResult::default(), Operation::Update).unwrap(),
            0
        );
    }
}

#[cfg(feature = "mysql")]
fn is_innodb(ddl: &str) -> bool {
    use sqlparser::{
        ast::{CreateTableOptions, SqlOption, Statement},
        dialect::MySqlDialect,
        parser::Parser,
    };
    let Ok(statements) = Parser::parse_sql(&MySqlDialect {}, ddl) else {
        return false;
    };
    let [Statement::CreateTable(table)] = statements.as_slice() else {
        return false;
    };
    let CreateTableOptions::Plain(options) = &table.table_options else {
        return false;
    };
    let engines = options
        .iter()
        .filter_map(|option| match option {
            SqlOption::NamedParenthesizedList(engine)
                if engine.key.value.eq_ignore_ascii_case("engine") =>
            {
                Some(engine)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    matches!(engines.as_slice(), [engine] if engine.values.is_empty() && engine.name.as_ref().is_some_and(|name|name.value.eq_ignore_ascii_case("InnoDB")))
}
#[cfg(not(feature = "mysql"))]
fn is_innodb(_ddl: &str) -> bool {
    false
}

#[cfg(all(test, feature = "mysql"))]
mod engine_tests {
    use super::is_innodb;
    #[test]
    fn nontransactional_engine_cannot_be_hidden_by_table_or_column_comments() {
        assert!(is_innodb("CREATE TEMPORARY TABLE `t` (`id` int, `label` varchar(80)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci"));
        for ddl in [
            "CREATE TABLE `t` (`id` int) ENGINE=MyISAM COMMENT=') ENGINE=InnoDB '",
            "CREATE TABLE `t` (`id` int COMMENT ') ENGINE=InnoDB ') ENGINE=Aria",
            "CREATE TABLE `t` (`id` int) ENGINE=MyISAM; CREATE TABLE x(id int) ENGINE=InnoDB",
            "CREATE VIEW t AS SELECT 1",
        ] {
            assert!(!is_innodb(ddl), "{ddl}");
        }
    }
}
/// 反映先DBの識別子引用とパラメータを使いSQLを組み立てる。
pub fn statement(request: &Request, kind: DbKind) -> Result<String> {
    build_statement(request, kind, &std::collections::HashMap::new())
}
fn build_statement(
    request: &Request,
    kind: DbKind,
    casts: &std::collections::HashMap<usize, String>,
) -> Result<String> {
    validate(request)?;
    let placeholder = |i: usize| value_expression("veq", i, casts.get(&i));
    let table = table_sql(request, kind)?;
    let columns = request
        .result
        .columns
        .iter()
        .map(|c| quote(kind, c))
        .collect::<Result<Vec<_>>>()?;
    let where_sql = request
        .keys
        .iter()
        .map(|i| {
            columns
                .get(*i)
                .map(|c| format!("{c} = {}", placeholder(*i)))
                .ok_or_else(|| Error::Sql("照合キーが不正です".into()))
        })
        .collect::<Result<Vec<_>>>()?
        .join(" AND ");
    Ok(match request.operation {
        Operation::Insert => format!(
            "INSERT INTO {table} ({}) VALUES ({})",
            columns.join(", "),
            (0..columns.len())
                .map(placeholder)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Operation::Update => format!(
            "UPDATE {table} SET {} WHERE {where_sql}",
            columns
                .iter()
                .enumerate()
                .filter(|(i, _)| !request.keys.contains(i))
                .map(|(i, c)| format!("{c} = {}", placeholder(i)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Operation::Delete => format!("DELETE FROM {table} WHERE {where_sql}"),
    })
}

/// PostgreSQLでは文字列・NULLも反映先の型へ明示変換する。数値は文字列のままバインドし精度を保つ。
pub async fn prepared_statement(target: &mut Session, request: &Request) -> Result<String> {
    let casts = prepared_casts(target, request).await?;
    build_statement(
        request,
        crate::drivers::identifier_kind(&target.config),
        &casts,
    )
}
fn value_expression(prefix: &str, i: usize, ty: Option<&String>) -> String {
    match ty {
        Some(ty) if ty == "boolean" => format!("CAST(CAST(:{prefix}_{i} AS text) AS boolean)"),
        Some(ty) => format!("CAST(:{prefix}_{i} AS {ty})"),
        None => format!(":{prefix}_{i}"),
    }
}
async fn prepared_casts(
    target: &mut Session,
    request: &Request,
) -> Result<std::collections::HashMap<usize, String>> {
    validate(request)?;
    if target.config.kind == DbKind::Mysql {
        let mut parts = request.namespace.clone();
        parts.push(request.table.clone());
        let metadata = target.write_column_types(&parts).await?;
        let mut casts = std::collections::HashMap::new();
        for (i, column) in request.result.columns.iter().enumerate() {
            let data = metadata
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(column))
                .map(|(_, ty)| ty.to_ascii_lowercase())
                .ok_or_else(|| Error::Sql(format!("Column not found: {column}")))?;
            let decimal = data.split_whitespace().next().unwrap_or("");
            if decimal.starts_with("decimal(")
                && decimal.ends_with(')')
                && decimal[8..decimal.len() - 1]
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == ',')
            {
                casts.insert(i, decimal.to_owned());
            } else if [
                "tinyint",
                "smallint",
                "mediumint",
                "int",
                "integer",
                "bigint",
            ]
            .iter()
            .any(|n| {
                data == *n
                    || data.starts_with(&format!("{n}("))
                    || data.starts_with(&format!("{n} "))
            }) {
                casts.insert(
                    i,
                    if data.contains("unsigned") {
                        "UNSIGNED"
                    } else {
                        "SIGNED"
                    }
                    .into(),
                );
            }
        }
        return Ok(casts);
    }
    if target.config.kind != DbKind::Postgres {
        return Ok(std::collections::HashMap::new());
    }
    let parameter = Param {
        name: "veq_relation".into(),
        ty: ParamType::Text,
        value: Some(table_sql(request, DbKind::Postgres)?),
    };
    let outcomes = target.run_script("SELECT attname,pg_catalog.format_type(atttypid,atttypmod) FROM pg_catalog.pg_attribute WHERE attrelid=CAST(:veq_relation AS regclass) AND attnum>0 AND NOT attisdropped", &[parameter]).await;
    let [Ok(metadata)] = outcomes.as_slice() else {
        return Err(Error::Sql("反映先の列型を取得できません".into()));
    };
    let mut casts = std::collections::HashMap::new();
    for (i, name) in request.result.columns.iter().enumerate() {
        if request.operation == Operation::Delete && !request.keys.contains(&i) {
            continue;
        }
        let ty = metadata
            .rows
            .iter()
            .find_map(|row| match row.as_slice() {
                [Value::Text(column), Value::Text(ty)] if column == name => Some(ty),
                _ => None,
            })
            .ok_or_else(|| Error::Sql(format!("反映先に列 {name} がありません")))?;
        casts.insert(i, ty.clone());
    }
    Ok(casts)
}

/// 1接続の新規Tx内で反映し、成功時は確認・明示コミットを待つ。失敗時は全反映をロールバックする。
async fn text_snapshot_columns(target: &mut Session, request: &Request) -> Result<HashSet<String>> {
    let mut parts = request.namespace.clone();
    parts.push(request.table.clone());
    if target.config.kind == DbKind::Mysql {
        return Ok(target
            .write_column_types(&parts)
            .await?
            .into_iter()
            .filter(|(_, ty)| {
                let ty = ty.to_ascii_lowercase();
                [
                    "char",
                    "varchar",
                    "tinytext",
                    "text",
                    "mediumtext",
                    "longtext",
                    "enum",
                    "set",
                ]
                .iter()
                .any(|prefix| ty == *prefix || ty.starts_with(&format!("{prefix}(")))
            })
            .map(|(name, _)| name.to_ascii_lowercase())
            .collect());
    }
    if target.config.kind == DbKind::Odbc && crate::drivers::uses_access_sql(&target.config) {
        let path = vec![
            format!("db:{}", target.config.name),
            "folder:tables".into(),
            format!("table:{}", request.table),
        ];
        return Ok(target
            .list_children(&path)
            .await?
            .into_iter()
            .filter(|node| {
                let ty = node.sub.as_deref().unwrap_or("").to_ascii_uppercase();
                ty.contains("CHAR") || ty.contains("TEXT") || ty.contains("MEMO")
            })
            .map(|node| node.label.to_ascii_lowercase())
            .collect());
    }
    let mut params = Vec::new();
    let text = |name: &str, value: String| Param {
        name: name.into(),
        ty: ParamType::Text,
        value: Some(value),
    };
    let sql = if target.config.kind == DbKind::Mssql {
        let temporary = request.table.starts_with('#');
        let catalog = if temporary {
            "[tempdb].".into()
        } else if request.namespace.len() == 2 {
            format!("{}.", quote(DbKind::Mssql, &request.namespace[0])?)
        } else {
            String::new()
        };
        let relation = if temporary {
            format!("tempdb..{}", request.table)
        } else {
            table_sql(request, DbKind::Mssql)?
        };
        params.push(text("relation", relation));
        format!("SELECT c.name FROM {catalog}sys.columns c JOIN {catalog}sys.types t ON t.user_type_id=c.system_type_id WHERE c.object_id=OBJECT_ID(:relation) AND t.name IN ('char','varchar','text','nchar','nvarchar','ntext','sysname')")
    } else if crate::drivers::uses_oracle_sql(&target.config) {
        params.push(text("table_name", request.table.clone()));
        let owner = if let Some(owner) = request.namespace.first() {
            params.push(text("owner", owner.clone()));
            ":owner"
        } else {
            "SYS_CONTEXT('USERENV','CURRENT_SCHEMA')"
        };
        format!("SELECT COLUMN_NAME FROM ALL_TAB_COLUMNS WHERE TABLE_NAME=:table_name AND OWNER={owner} AND DATA_TYPE IN ('CHAR','VARCHAR2','NCHAR','NVARCHAR2','CLOB','NCLOB')")
    } else {
        return Ok(HashSet::new());
    };
    let outcomes = target.run_script(&sql, &params).await;
    let [Ok(result)] = outcomes.as_slice() else {
        return Err(Error::Sql("更新前の文字列列型を確認できません".into()));
    };
    if result.truncated {
        return Err(Error::Sql("更新前の列型情報が上限を超えました".into()));
    }
    result
        .rows
        .iter()
        .map(|row| match row.first() {
            Some(Value::Text(name)) => Ok(name.to_ascii_lowercase()),
            _ => Err(Error::Sql("更新前の列型情報が不正です".into())),
        })
        .collect()
}
fn snapshot_comparison(
    kind: DbKind,
    oracle: bool,
    column: &str,
    expression: &str,
    text: bool,
) -> String {
    if !text {
        return format!("{column} = {expression}");
    }
    match kind {
        DbKind::Sqlite=>format!("{column} COLLATE BINARY = {expression} COLLATE BINARY"),
        DbKind::Postgres=>format!("CAST({column} AS text) COLLATE \"C\" = CAST({expression} AS text) COLLATE \"C\""),
        DbKind::Mysql=>format!("CAST({column} AS BINARY) = CAST({expression} AS BINARY)"),
        DbKind::Mssql=>format!("CONVERT(varbinary(max),CONVERT(nvarchar(max),{column})) = CONVERT(varbinary(max),CONVERT(nvarchar(max),{expression}))"),
        DbKind::Odbc if oracle=>format!("DBMS_LOB.COMPARE(TO_NCLOB({column}),TO_NCLOB({expression})) = 0"),
        DbKind::Odbc=>format!("StrComp({column},{expression},0) = 0"),
    }
}
pub async fn apply(
    target: &mut Session,
    request: &Request,
    cancellation: Arc<AtomicBool>,
) -> Result<QueryResult> {
    apply_checked(target, request, None, cancellation).await
}

/// プレビューと実行の間に列型が変わった場合は、更新前に再確認を要求する。
pub async fn apply_checked(
    target: &mut Session,
    request: &Request,
    expected_sql: Option<&str>,
    cancellation: Arc<AtomicBool>,
) -> Result<QueryResult> {
    apply_internal(target, request, expected_sql, None, cancellation).await
}
pub async fn apply_with_snapshot(
    target: &mut Session,
    request: &Request,
    before: &QueryResult,
    cancellation: Arc<AtomicBool>,
) -> Result<QueryResult> {
    apply_internal(target, request, None, Some(before), cancellation).await
}

pub async fn apply_with_snapshot_checked(
    target: &mut Session,
    request: &Request,
    before: &QueryResult,
    expected_sql: &str,
    cancellation: Arc<AtomicBool>,
) -> Result<QueryResult> {
    apply_internal(
        target,
        request,
        Some(expected_sql),
        Some(before),
        cancellation,
    )
    .await
}
async fn apply_internal(
    target: &mut Session,
    request: &Request,
    expected_sql: Option<&str>,
    before: Option<&QueryResult>,
    cancellation: Arc<AtomicBool>,
) -> Result<QueryResult> {
    validate(request)?;
    if target.config.id != request.target_id {
        return Err(Error::Sql("反映先の接続が一致しません".into()));
    }
    if target.config.read_only {
        return Err(Error::Sql("読み取り専用接続には反映できません".into()));
    }
    if target.in_transaction() || target.transaction_state_uncertain() {
        return Err(Error::Transaction(
            "反映先の既存トランザクションを先に完了してください".into(),
        ));
    }
    if target.config.kind == DbKind::Odbc
        && !crate::drivers::uses_access_sql(&target.config)
        && !crate::drivers::uses_oracle_sql(&target.config)
    {
        return Err(Error::Unsupported(
            "ODBCの結果反映はAccessに対応しています".into(),
        ));
    }
    // MyISAM/Aria cannot provide the rollback contract. Temporary tables may shadow
    // catalog entries, so verify the actual table's DDL as well.
    if target.config.kind == DbKind::Mysql {
        let check = format!("SHOW CREATE TABLE {}", table_sql(request, DbKind::Mysql)?);
        let outcomes = target.run_script(&check, &[]).await;
        let ddl = match outcomes.as_slice() {
            [Ok(result)] if result.rows.len() == 1 => result.rows[0].get(1),
            _ => None,
        };
        let transactional = match ddl {
            Some(Value::Text(ddl)) => is_innodb(ddl),
            _ => false,
        };
        if !transactional {
            return Err(Error::Unsupported(
                "MySQL/MariaDBの反映先はInnoDBテーブルに限定しています".into(),
            ));
        }
    }
    let sql = prepared_statement(target, request).await?;
    if expected_sql.is_some_and(|expected| expected != sql) {
        return Err(Error::Sql(
            "反映先の定義が変わりました。プレビューをやり直してください".into(),
        ));
    }
    let snapshot = if let Some(before) = before {
        if request.operation == Operation::Insert || before.rows.len() != request.result.rows.len()
        {
            return Err(Error::Sql("反映前の対象行を確認できません".into()));
        }
        let original = Request {
            target_id: request.target_id.clone(),
            table: request.table.clone(),
            namespace: request.namespace.clone(),
            operation: Operation::Insert,
            keys: vec![],
            result: before.clone(),
        };
        validate(&original)?;
        Some(prepared_casts(target, &original).await?)
    } else {
        None
    };
    let text_columns = if before.is_some() {
        text_snapshot_columns(target, request).await?
    } else {
        HashSet::new()
    };
    if cancellation.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    target.begin().await?;
    let applied = async {
        let mut affected = 0u64;
        for (row_index, row) in request.result.rows.iter().enumerate() {
            if cancellation.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let mut params = row
                .iter()
                .enumerate()
                .map(|(i, v)| param(i, v))
                .collect::<Vec<_>>();
            let mut row_sql = sql.clone();
            if let (Some(before), Some(casts)) = (before, snapshot.as_ref()) {
                let mut conditions = Vec::new();
                for (i, (column, value)) in before
                    .columns
                    .iter()
                    .zip(&before.rows[row_index])
                    .enumerate()
                {
                    let textual = matches!(value, Value::Text(_))
                        && (matches!(target.config.kind, DbKind::Sqlite | DbKind::Postgres)
                            || text_columns.contains(&column.to_ascii_lowercase()));
                    let column = quote(crate::drivers::identifier_kind(&target.config), column)?;
                    if matches!(value, Value::Null) {
                        conditions.push(format!("{column} IS NULL"));
                    } else {
                        conditions.push(snapshot_comparison(
                            target.config.kind,
                            crate::drivers::uses_oracle_sql(&target.config),
                            &column,
                            &value_expression("veq_original", i, casts.get(&i)),
                            textual,
                        ));
                        let mut original = param(i, value);
                        original.name = format!("veq_original_{i}");
                        params.push(original);
                    }
                }
                row_sql.push_str(&format!(" AND ({})", conditions.join(" AND ")));
            }
            let outcomes = target.run_script(&row_sql, &params).await;
            let [outcome] = outcomes.as_slice() else {
                return Err(Error::Sql("反映結果を確認できません".into()));
            };
            let count = match outcome {
                Ok(r) => checked_affected(r, request.operation)?,
                Err(e) => return Err(Error::Sql(e.to_string())),
            };
            if before.is_some() && count != 1 {
                return Err(Error::Sql(
                    "取得後に対象行が変更または削除されました。今回の反映は全件取り消します".into(),
                ));
            }
            if target.transaction_state_uncertain() {
                return Err(Error::Transaction(
                    "反映後のトランザクション状態が不明です".into(),
                ));
            }
            affected += count;
        }
        if cancellation.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        Ok(affected)
    }
    .await;
    match applied {
        Ok(affected) => Ok(QueryResult {
            affected,
            warnings: vec![
                "反映は未コミットです。内容を確認し、コミットまたはロールバックしてください。"
                    .into(),
                "反映先だけのトランザクションです。参照元と同一時点の整合性は保証しません。".into(),
            ],
            ..QueryResult::default()
        }),
        Err(error) => {
            if let Some(flag) = target.cancellation_flag() {
                flag.store(false, Ordering::Release);
            }
            target.script_stop_flag().store(false, Ordering::Release);
            // SQLite can roll back the whole transaction on SQLITE_INTERRUPT or
            // RAISE(ROLLBACK). Session has already read sqlite3's transaction state.
            // This function owns a newly started transaction and never commits it.
            // Do not send a second ROLLBACK after that confirmed automatic rollback.
            // Other drivers (or an uncertain SQLite state) still require rollback.
            let rollback = if target.config.kind == DbKind::Sqlite
                && !target.in_transaction()
                && !target.transaction_state_uncertain()
            {
                Ok(())
            } else {
                target.rollback().await
            };
            match rollback {
                Ok(()) => Err(Error::Sql(format!("反映を中止し、全件ロールバックしました: {error}"))),
                Err(_) => Err(Error::Transaction(format!("反映を中止しましたがロールバックを確認できません。結果と接続状態を確認してください: {error}"))),
            }
        }
    }
}
