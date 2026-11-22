//! 複数接続を参照する更新SQLを、対象行のSELECTと1接続へのパラメータ化DMLに変換する。
use crate::federated_names::{self as names, Relation};
use crate::{
    result_apply::{self, Operation, Request},
    DbKind, Error, Param, ParamType, QueryResult, Result, Session, Value,
};
use serde::{Deserialize, Serialize};
use sqlparser::ast::*;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

pub struct Plan {
    pub target: Relation,
    pub operation: Operation,
    statement: Statement,
}

/// Immutable candidate rows and before-images. Preparing never starts a write transaction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prepared {
    pub request: Request,
    pub before: Option<QueryResult>,
    pub expected_sql: String,
    pub primary_keys: Vec<String>,
    pub target_connection: String,
    pub target_config: String,
    pub target_instance: u64,
}
fn fail() -> Error {
    Error::Unsupported("未対応の複数DB更新構文です。INSERT INTO列指定＋SELECT/VALUES、UPDATE SET＋FROM/JOIN/WHERE、DELETE FROM＋USING/WHEREを使用してください。RETURNING、競合時の上書き、複数表更新は未対応です".into())
}
fn table(t: &TableWithJoins) -> Result<(Relation, String)> {
    let TableFactor::Table { name, alias, .. } = &t.relation else {
        return Err(fail());
    };
    let reference = Relation::parse(name)?;
    let plain = match alias {
        Some(a) if a.columns.is_empty() && a.at.is_none() => format!("{name} {a}"),
        None => name.to_string(),
        _ => return Err(fail()),
    };
    if plain != t.relation.to_string() {
        return Err(fail());
    }
    let prefix = alias
        .as_ref()
        .map(|a| a.name.to_string())
        .unwrap_or_else(|| Ident::with_quote('"', reference.table()).to_string());
    Ok((reference, prefix))
}
fn list<T: std::fmt::Display>(items: &[T]) -> String {
    items
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
fn from_update(u: &Update) -> Result<String> {
    match &u.from {
        None => Ok(String::new()),
        Some(UpdateTableFromKind::AfterSet(t)) => Ok(format!(" FROM {}", list(t))),
        _ => Err(fail()),
    }
}
pub fn plan(sql: &str) -> Result<Option<Plan>> {
    let statement = names::parse_one(sql)?;
    let (target, operation, canonical) = match &statement {
        Statement::Query(_) => return Ok(None),
        Statement::Insert(i) => {
            let TableObject::TableName(n) = &i.table else {
                return Err(fail());
            };
            if i.columns.is_empty() || i.columns.iter().any(|c| c.0.len() != 1) {
                return Err(fail());
            }
            let source = i.source.as_ref().ok_or_else(fail)?;
            (
                Relation::parse(n)?,
                Operation::Insert,
                format!("INSERT INTO {n} ({}) {source}", list(&i.columns)),
            )
        }
        Statement::Update(u) => {
            if u.selection.is_none() {
                return Err(Error::Sql("複数DBのUPDATEにはWHERE条件が必要です".into()));
            }
            let (r, _) = table(&u.table)?;
            if u.assignments.is_empty() {
                return Err(fail());
            }
            (
                r,
                Operation::Update,
                format!(
                    "UPDATE {} SET {}{}{}",
                    u.table,
                    list(&u.assignments),
                    from_update(u)?,
                    u.selection
                        .as_ref()
                        .map(|s| format!(" WHERE {s}"))
                        .unwrap_or_default()
                ),
            )
        }
        Statement::Delete(d) => {
            if d.selection.is_none() {
                return Err(Error::Sql("複数DBのDELETEにはWHERE条件が必要です".into()));
            }
            let FromTable::WithFromKeyword(t) = &d.from else {
                return Err(fail());
            };
            if t.len() != 1 {
                return Err(fail());
            }
            let (r, _) = table(&t[0])?;
            (
                r,
                Operation::Delete,
                format!(
                    "DELETE FROM {}{}{}",
                    t[0],
                    d.using
                        .as_ref()
                        .map(|t| format!(" USING {}", list(t)))
                        .unwrap_or_default(),
                    d.selection
                        .as_ref()
                        .map(|s| format!(" WHERE {s}"))
                        .unwrap_or_default()
                ),
            )
        }
        _ => return Err(fail()),
    };
    // Compare canonical forms so an unhandled AST option is rejected, never silently dropped.
    if names::parse_one(&canonical)?.to_string() != statement.to_string() {
        return Err(fail());
    }
    names::relations(&statement, false)?;
    Ok(Some(Plan {
        target,
        operation,
        statement,
    }))
}
pub fn discover_sources(sql: &str) -> Result<Vec<crate::federated::SourceTable>> {
    let statement = names::parse_one(sql)?;
    plan(sql)?;
    Ok(names::relations(&statement, false)?
        .into_iter()
        .map(|r| crate::federated::SourceTable {
            connection: r.connection,
            table: r.parts.join("."),
        })
        .collect())
}
pub fn target_connection(sql: &str) -> Result<Option<String>> {
    Ok(plan(sql)?.map(|p| p.target.connection))
}

async fn query(session: &mut Session, sql: &str, params: &[Param]) -> Result<QueryResult> {
    let mut results = session.run_script(sql, params).await;
    if results.len() != 1 {
        return Err(Error::Sql("主キー情報を取得できません".into()));
    }
    results.remove(0)
}
async fn primary_keys(session: &mut Session, target: &Relation) -> Result<Vec<String>> {
    let kind = session.config.kind;
    let qualified = names::quoted(
        crate::drivers::identifier_kind(&session.config),
        &target.parts,
    )?;
    let text = |name: &str, value: String| Param {
        name: name.into(),
        ty: ParamType::Text,
        value: Some(value),
    };
    let keys: Vec<String> = match kind {
        DbKind::Postgres => {
            let result=query(session,"SELECT a.attname FROM pg_catalog.pg_index i CROSS JOIN LATERAL unnest(i.indkey) WITH ORDINALITY k(attnum,pos) JOIN pg_catalog.pg_attribute a ON a.attrelid=i.indrelid AND a.attnum=k.attnum WHERE i.indrelid=CAST(:relation AS regclass) AND i.indisprimary AND k.pos<=i.indnkeyatts ORDER BY k.pos",&[text("relation",qualified)]).await?;
            result
                .rows
                .iter()
                .filter_map(|r| match r.first() {
                    Some(Value::Text(s)) => Some(s.clone()),
                    _ => None,
                })
                .collect()
        }
        DbKind::Odbc if crate::drivers::uses_oracle_sql(&session.config) => {
            let mut params = vec![text("table_name", target.table().to_owned())];
            let owner = if let Some(owner) = target.namespace().first() {
                params.push(text("owner", owner.clone()));
                ":owner"
            } else {
                "SYS_CONTEXT('USERENV','CURRENT_SCHEMA')"
            };
            query(session, &format!("SELECT c.COLUMN_NAME FROM ALL_CONSTRAINTS k JOIN ALL_CONS_COLUMNS c ON c.OWNER=k.OWNER AND c.CONSTRAINT_NAME=k.CONSTRAINT_NAME AND c.TABLE_NAME=k.TABLE_NAME WHERE k.CONSTRAINT_TYPE='P' AND k.TABLE_NAME=:table_name AND k.OWNER={owner} ORDER BY c.POSITION"), &params).await?.rows.iter().filter_map(|r| match r.first() {Some(Value::Text(s))=>Some(s.clone()),_=>None}).collect()
        }
        DbKind::Mysql => session.write_primary_keys(&target.parts).await?,
        DbKind::Mssql => {
            let temp = target.table().starts_with('#');
            let db = if temp {
                Some("tempdb".to_owned())
            } else if target.parts.len() == 3 {
                Some(target.parts[0].clone())
            } else {
                None
            };
            let catalog = db
                .as_ref()
                .map(|d| format!("{}.", names::quoted(kind, &[d.clone()]).unwrap()))
                .unwrap_or_default();
            let object = if temp {
                format!("tempdb..{}", target.table())
            } else {
                qualified
            };
            let sql=format!("SELECT c.name FROM {catalog}sys.indexes i JOIN {catalog}sys.index_columns k ON k.object_id=i.object_id AND k.index_id=i.index_id JOIN {catalog}sys.columns c ON c.object_id=k.object_id AND c.column_id=k.column_id WHERE i.object_id=OBJECT_ID(:relation) AND i.is_primary_key=1 ORDER BY k.key_ordinal");
            query(session, &sql, &[text("relation", object)])
                .await?
                .rows
                .iter()
                .filter_map(|r| match r.first() {
                    Some(Value::Text(s)) => Some(s.clone()),
                    _ => None,
                })
                .collect()
        }
        _ => {
            let db = if kind == DbKind::Sqlite {
                target
                    .namespace()
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "main".into())
            } else {
                session.config.name.clone()
            };
            let mut columns = session
                .list_children(&[
                    format!("db:{db}"),
                    "folder:tables".into(),
                    format!("table:{}", target.table()),
                ])
                .await?;
            columns.retain(|n| n.pk);
            columns.sort_by_key(|n| n.pk_position.unwrap_or(u32::MAX));
            columns.into_iter().map(|n| n.label).collect()
        }
    };
    if keys.is_empty() {
        return Err(Error::Unsupported(
            "UPDATE/DELETEには取得可能な主キーが必要です。主キーのない表には反映しません".into(),
        ));
    }
    Ok(keys)
}
impl Plan {
    fn select(&self, keys: &[String]) -> Result<(String, Vec<String>)> {
        let (from, prefix, selection, values, names) = match &self.statement {
            Statement::Insert(i) => {
                return Ok((
                    format!("SELECT * FROM ({})", i.source.as_ref().unwrap()),
                    i.columns
                        .iter()
                        .map(|n| n.0[0].as_ident().unwrap().value.clone())
                        .collect(),
                ))
            }
            Statement::Update(u) => {
                let (_, prefix) = table(&u.table)?;
                let from = match &u.from {
                    Some(UpdateTableFromKind::AfterSet(t)) => format!("{}, {}", u.table, list(t)),
                    None => u.table.to_string(),
                    _ => return Err(fail()),
                };
                let mut values = Vec::new();
                let mut names = Vec::new();
                for a in &u.assignments {
                    let AssignmentTarget::ColumnName(n) = &a.target else {
                        return Err(fail());
                    };
                    let parts =
                        n.0.iter()
                            .map(|p| p.as_ident().ok_or_else(fail))
                            .collect::<Result<Vec<_>>>()?;
                    if parts.len() > 2 || (parts.len() == 2 && parts[0].to_string() != prefix) {
                        return Err(fail());
                    }
                    let name = parts.last().ok_or_else(fail)?.value.clone();
                    if keys.iter().any(|k| k.eq_ignore_ascii_case(&name)) {
                        return Err(Error::Unsupported(
                            "複数DBのUPDATEで主キー自体は変更できません".into(),
                        ));
                    }
                    values.push(a.value.to_string());
                    names.push(name);
                }
                (from, prefix, u.selection.as_ref(), values, names)
            }
            Statement::Delete(d) => {
                let FromTable::WithFromKeyword(t) = &d.from else {
                    return Err(fail());
                };
                let (_, prefix) = table(&t[0])?;
                let from = if let Some(using) = &d.using {
                    format!("{}, {}", t[0], list(using))
                } else {
                    t[0].to_string()
                };
                (from, prefix, d.selection.as_ref(), vec![], vec![])
            }
            _ => return Err(fail()),
        };
        let mut projection = keys
            .iter()
            .map(|k| format!("{prefix}.{}", Ident::with_quote('"', k)))
            .collect::<Vec<_>>();
        projection.extend(values);
        projection.push(format!("{prefix}.*"));
        let sql = format!(
            "SELECT {} FROM {from}{}",
            projection.join(", "),
            selection.map(|s| format!(" WHERE {s}")).unwrap_or_default()
        );
        let mut columns = keys.to_vec();
        columns.extend(names);
        Ok((sql, columns))
    }
}

#[expect(clippy::too_many_arguments)]
pub async fn prepare(
    sql: &str,
    params: &[Param],
    sessions: &mut [&mut Session],
    cancellation: Arc<AtomicBool>,
    max_rows: usize,
    max_bytes: usize,
    max_result_rows: usize,
    progress: Option<Arc<AtomicUsize>>,
    activity: Option<Arc<crate::federated::FederatedActivity>>,
) -> Result<Prepared> {
    let plan = plan(sql)?.ok_or_else(|| Error::Sql("更新SQLを指定してください".into()))?;
    let target_index = sessions
        .iter()
        .position(|s| s.config.name.eq_ignore_ascii_case(&plan.target.connection))
        .ok_or_else(|| Error::Config("更新先が未接続です".into()))?;
    let target = &mut sessions[target_index];
    if target.config.read_only {
        return Err(Error::Sql("更新先が読み取り専用です".into()));
    }
    if target.in_transaction() || target.transaction_state_uncertain() {
        return Err(Error::Transaction(
            "更新先の既存トランザクションを先に完了してください".into(),
        ));
    }
    if cancellation.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let keys = {
        let _guard = activity
            .as_ref()
            .map(|a| a.enter(target_index))
            .transpose()?;
        if plan.operation == Operation::Insert {
            vec![]
        } else {
            primary_keys(target, &plan.target).await?
        }
    };
    let (select, columns) = plan.select(&keys)?;
    let mut selected = crate::federated::execute_with_activity(
        &select,
        params,
        sessions,
        cancellation.clone(),
        max_rows,
        max_bytes,
        max_result_rows.min(5001),
        progress.clone(),
        activity.clone(),
    )
    .await?;
    if selected.truncated
        || (plan.operation == Operation::Insert && selected.columns.len() != columns.len())
        || selected.columns.len() < columns.len()
    {
        return Err(Error::Sql(
            "更新対象が切り詰められたか、INSERTの列数が一致しません".into(),
        ));
    }
    let before = if plan.operation != Operation::Insert {
        let before = QueryResult {
            columns: selected.columns[columns.len()..].to_vec(),
            rows: selected
                .rows
                .iter()
                .map(|row| row[columns.len()..].to_vec())
                .collect(),
            ..Default::default()
        };
        for row in &mut selected.rows {
            row.truncate(columns.len());
        }
        Some(before)
    } else {
        None
    };
    selected.columns = columns;
    if selected.warnings.iter().any(|w| w.contains("高精度数値"))
        && selected
            .rows
            .iter()
            .flatten()
            .any(|v| matches!(v, Value::Float(_)))
    {
        return Err(Error::Unsupported("高精度数値を含む複数DB検索の浮動小数点結果は反映できません。高精度数値は演算せず文字列のまま反映してください".into()));
    }
    let request = Request {
        target_id: sessions[target_index].config.id.clone(),
        table: plan.target.table().into(),
        namespace: plan.target.namespace(),
        operation: plan.operation,
        keys: (0..keys.len()).collect(),
        result: selected,
    };
    if !request.result.rows.is_empty() {
        result_apply::validate(&request)?;
    }
    let expected_sql = if request.result.rows.is_empty() {
        String::new()
    } else {
        result_apply::prepared_statement(sessions[target_index], &request).await?
    };
    Ok(Prepared {
        target_connection: plan.target.connection,
        target_config: serde_json::to_string(&sessions[target_index].config)
            .map_err(|e| Error::Config(e.to_string()))?,
        target_instance: sessions[target_index].instance_id(),
        request,
        before,
        expected_sql,
        primary_keys: keys,
    })
}
#[expect(clippy::too_many_arguments)]
pub async fn execute(
    sql: &str,
    params: &[Param],
    sessions: &mut [&mut Session],
    cancellation: Arc<AtomicBool>,
    max_rows: usize,
    max_bytes: usize,
    max_result_rows: usize,
    progress: Option<Arc<AtomicUsize>>,
    activity: Option<Arc<crate::federated::FederatedActivity>>,
) -> Result<QueryResult> {
    if plan(sql)?.is_none() {
        return crate::federated::execute_with_activity(
            sql,
            params,
            sessions,
            cancellation,
            max_rows,
            max_bytes,
            max_result_rows,
            progress,
            activity,
        )
        .await;
    }
    let prepared = prepare(
        sql,
        params,
        sessions,
        cancellation.clone(),
        max_rows,
        max_bytes,
        max_result_rows,
        progress.clone(),
        activity.clone(),
    )
    .await?;
    let target = sessions
        .iter()
        .position(|s| s.config.id == prepared.request.target_id)
        .ok_or_else(|| Error::Config("更新先が未接続です".into()))?;
    let _guard = activity.as_ref().map(|a| a.enter(target)).transpose()?;
    if let Some(progress) = progress {
        progress.store(4, Ordering::Release);
    }
    apply_prepared(sessions[target], prepared, cancellation).await
}

pub async fn apply_prepared_with_activity(
    target: &mut Session,
    prepared: Prepared,
    cancellation: Arc<AtomicBool>,
    activity: Arc<crate::federated::FederatedActivity>,
    index: usize,
) -> Result<QueryResult> {
    let _guard = activity.enter(index)?;
    apply_prepared(target, prepared, cancellation).await
}
pub async fn apply_prepared(
    target: &mut Session,
    prepared: Prepared,
    cancellation: Arc<AtomicBool>,
) -> Result<QueryResult> {
    let started = std::time::Instant::now();
    if target.instance_id() != prepared.target_instance
        || target.config.id != prepared.request.target_id
        || serde_json::to_string(&target.config).map_err(|e| Error::Config(e.to_string()))?
            != prepared.target_config
    {
        return Err(Error::Config(
            "プレビュー後に反映先の接続設定が変わりました".into(),
        ));
    }
    if target.in_transaction() || target.transaction_state_uncertain() || target.config.read_only {
        return Err(Error::Transaction(
            "反映先の接続・トランザクション状態を確認してください".into(),
        ));
    }
    if cancellation.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    if prepared.request.result.rows.is_empty() {
        return Ok(QueryResult {
            warnings: vec!["更新対象は0件です。変更は行っていません。".into()],
            ..Default::default()
        });
    }
    if prepared.request.operation != Operation::Insert {
        let mut parts = prepared.request.namespace.clone();
        parts.push(prepared.request.table.clone());
        let relation = Relation {
            connection: prepared.target_connection.clone(),
            parts,
        };
        if primary_keys(target, &relation).await? != prepared.primary_keys {
            return Err(Error::Sql("プレビュー後に主キー定義が変わりました".into()));
        }
    }
    let warnings = prepared.request.result.warnings.clone();
    let mut result = if let Some(before) = prepared.before {
        result_apply::apply_with_snapshot_checked(
            target,
            &prepared.request,
            &before,
            &prepared.expected_sql,
            cancellation,
        )
        .await?
    } else {
        result_apply::apply_checked(
            target,
            &prepared.request,
            Some(&prepared.expected_sql),
            cancellation,
        )
        .await?
    };
    result.warnings.extend(warnings);
    result.elapsed_ms = started.elapsed().as_millis();
    result.warnings.push(format!(
        "更新先: {}。この接続で確認し、コミットまたはロールバックしてください。",
        prepared.target_connection
    ));
    Ok(result)
}
