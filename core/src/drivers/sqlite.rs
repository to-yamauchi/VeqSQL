mod declarations;
use crate::{
    config::ConnConfig,
    drivers::Driver,
    error::{Error, Result},
    sqlutil::{self, Placeholder},
    types::{
        clip, BindValue, Node, NodeKind, QueryResult, ResultBudget, Schema, Value, MAX_RESULT_BYTES,
    },
};
use async_trait::async_trait;
use futures_util::{StreamExt, TryStreamExt};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection, SqliteRow},
    Column, Connection, Row, TypeInfo, ValueRef,
};
use sqlx::{Executor, Statement};
use std::str::FromStr;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

pub struct SqliteDriver {
    conn: SqliteConnection,
    read_only: bool,
    cancellation: Arc<AtomicBool>,
    federation_cancellation: Arc<Mutex<Option<Arc<AtomicBool>>>>,
}

struct FederationCancellation(Arc<Mutex<Option<Arc<AtomicBool>>>>);
impl Drop for FederationCancellation {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}
impl SqliteDriver {
    pub(crate) async fn from_staging(
        mut conn: SqliteConnection,
        cancellation: Arc<AtomicBool>,
    ) -> Result<Self> {
        conn.execute("PRAGMA query_only = ON").await?;
        let callback_flag = cancellation.clone();
        conn.lock_handle()
            .await?
            .set_progress_handler(1000, move || !callback_flag.load(Ordering::Acquire));
        Ok(Self {
            conn,
            read_only: true,
            cancellation,
            federation_cancellation: Arc::new(Mutex::new(None)),
        })
    }
    pub async fn connect(cfg: &ConnConfig) -> Result<Self> {
        let options = if cfg.database == ":memory:" {
            SqliteConnectOptions::from_str("sqlite::memory:")
                .map_err(|e| Error::Connect(format!("接続設定が不正です: {e}")))?
        } else {
            SqliteConnectOptions::new().filename(&cfg.database)
        };
        let options = options
            .create_if_missing(false)
            .read_only(cfg.read_only && cfg.database != ":memory:")
            .foreign_keys(true);
        let mut conn = SqliteConnection::connect_with(&options)
            .await
            .map_err(|e| Error::Connect(format!("SQLiteに接続できません: {e}")))?;
        if cfg.read_only {
            conn.execute("PRAGMA query_only = ON").await.map_err(|e| {
                Error::Connect(format!("SQLiteの読み取り専用設定に失敗しました: {e}"))
            })?;
        }
        let cancellation = Arc::new(AtomicBool::new(false));
        let callback_flag = cancellation.clone();
        let federation_cancellation: Arc<Mutex<Option<Arc<AtomicBool>>>> =
            Arc::new(Mutex::new(None));
        let federation_flag = federation_cancellation.clone();
        conn.lock_handle()
            .await
            .map_err(|e| Error::Connect(format!("SQLiteの停止設定に失敗しました: {e}")))?
            .set_progress_handler(1000, move || {
                !callback_flag.load(Ordering::Acquire)
                    && !federation_flag
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_ref()
                        .is_some_and(|flag| flag.load(Ordering::Acquire))
            });
        Ok(Self {
            conn,
            read_only: cfg.read_only,
            cancellation,
            federation_cancellation,
        })
    }
}
impl SqliteDriver {
    async fn execute_inner(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        if self.read_only && sqlutil::changes_sqlite_query_only(sql) {
            return Err(Error::Sql("読み取り専用設定を変更できません。".into()));
        }
        let mut result = QueryResult::default();
        let mut budget = ResultBudget::for_clipped_cells(MAX_RESULT_BYTES);
        if !sqlutil::is_query(sql) {
            result.affected = if args.is_empty() {
                raw_execute(&mut self.conn, sql).await?
            } else {
                let mut q = sqlx::query(sql);
                for arg in args {
                    q = bind(q, arg);
                }
                q.execute(&mut self.conn).await?.rows_affected()
            };
            return Ok(result);
        }
        let statement = self.conn.prepare(sql).await?;
        result.columns = statement
            .columns()
            .iter()
            .map(|c| c.name().to_string())
            .collect();

        // WITH は検索と更新のどちらにも使われる。結果列のない文は
        // fetch ではなく execute で実行し、変更行数を取得する。
        if result.columns.is_empty() {
            result.affected = if args.is_empty() {
                raw_execute(&mut self.conn, sql).await?
            } else {
                let mut q = sqlx::query(sql);
                for arg in args {
                    q = bind(q, arg);
                }
                q.execute(&mut self.conn).await?.rows_affected()
            };
            return Ok(result);
        }

        if args.is_empty() {
            let mut stream = (&mut self.conn).fetch(sql).boxed();
            while let Some(row) = stream.try_next().await? {
                if result.columns.is_empty() {
                    result.columns = row.columns().iter().map(|c| c.name().to_string()).collect();
                }
                if result.rows.len() >= max_rows {
                    result.truncated = true;
                    break;
                }
                if !budget.push(&mut result, convert(&row)?) {
                    break;
                }
            }
        } else {
            let mut q = sqlx::query(sql);
            for arg in args {
                q = bind(q, arg);
            }
            let mut stream = q.fetch(&mut self.conn).boxed();
            while let Some(row) = stream.try_next().await? {
                if result.columns.is_empty() {
                    result.columns = row.columns().iter().map(|c| c.name().to_string()).collect();
                }
                if result.rows.len() >= max_rows {
                    result.truncated = true;
                    break;
                }
                if !budget.push(&mut result, convert(&row)?) {
                    break;
                }
            }
        }
        result.affected = result.rows.len() as u64;
        Ok(result)
    }
}
fn raw_execute<'a>(
    conn: &'a mut SqliteConnection,
    sql: &'a str,
) -> futures_util::future::BoxFuture<'a, Result<u64>> {
    use sqlx::Executor;
    Box::pin(async move { Ok(conn.execute(sql).await?.rows_affected()) })
}
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
fn convert(row: &SqliteRow) -> Result<Vec<Value>> {
    row.columns()
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let v = row.try_get_raw(i)?;
            if v.is_null() {
                return Ok(Value::Null);
            }
            Ok(match v.type_info().name() {
                "INTEGER" | "INT" | "INT4" | "INT8" | "BOOLEAN" => Value::Int(row.try_get(i)?),
                "REAL" | "FLOAT" | "DOUBLE" => Value::Float(row.try_get(i)?),
                "BLOB" => Value::Bytes(row.try_get::<&[u8], _>(i)?.len()),
                _ => Value::Text(clip(row.try_get::<String, _>(i)?)),
            })
        })
        .collect()
}
#[async_trait]
impl Driver for SqliteDriver {
    async fn stage_table(
        &mut self,
        source: &str,
        table: &str,
        staging: &mut crate::federated::Staging,
        cancellation: Arc<AtomicBool>,
    ) -> Result<()> {
        use crate::federated::{PrimaryKeyColumn, SqliteAffinity, SqliteCollation, StagedValue};
        *self
            .federation_cancellation
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cancellation.clone());
        let _registration = FederationCancellation(self.federation_cancellation.clone());
        if table.is_empty() || table.contains('\0') {
            return Err(Error::Sql("表名が不正です".into()));
        }
        if self.cancellation.load(Ordering::Acquire) || cancellation.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let native_parts = staging.native_parts(source, table);
        if native_parts.len() > 2 || (native_parts.len() == 2 && native_parts[0] != "main") {
            return Err(Error::Unsupported(
                "SQLiteの複数DB参照はmainスキーマに対応しています".into(),
            ));
        }
        let native_table = native_parts.last().unwrap();
        let definition = sqlx::query("SELECT type, sql FROM main.sqlite_master WHERE name = ? COLLATE NOCASE AND type IN ('table', 'view')")
            .bind(native_table).fetch_optional(&mut self.conn).await?
            .ok_or_else(|| Error::Sql("取込元の表が見つかりません".into()))?;
        let kind: String = definition.try_get(0)?;
        if kind != "table" {
            return Err(Error::Unsupported(
                "SQLiteビューは型と照合順序を保持できないため結合用に取り込めません".into(),
            ));
        }
        let ddl: Option<String> = definition.try_get(1)?;
        let collations = ddl
            .as_deref()
            .and_then(declarations::declared_collations)
            .ok_or_else(|| {
                Error::Unsupported(
                    "SQLite表の照合順序を確認できません。仮想表などは結合用に取り込めません".into(),
                )
            })?;
        let sql = format!("SELECT * FROM main.{}", quote(native_table));
        let statement = self.conn.prepare(&sql).await?;
        let columns: Vec<String> = statement
            .columns()
            .iter()
            .map(|c| c.name().to_string())
            .collect();
        drop(statement);
        let metadata = sqlx::query(
            "SELECT name, type FROM pragma_table_xinfo(?, 'main') WHERE hidden != 1 ORDER BY cid",
        )
        .bind(native_table)
        .fetch_all(&mut self.conn)
        .await?;
        if metadata.len() != columns.len()
            || metadata
                .iter()
                .zip(&columns)
                .any(|(row, name)| row.get::<String, _>(0) != *name)
        {
            return Err(Error::Sql(
                "元表の列情報が変化したため取り込めません".into(),
            ));
        }
        let table_info = sqlx::query("SELECT \"strict\", wr FROM pragma_table_list WHERE schema = 'main' AND name = ? COLLATE NOCASE")
            .bind(native_table).fetch_optional(&mut self.conn).await?
            .ok_or_else(|| Error::Sql("元表の属性を確認できません".into()))?;
        let strict: i64 = table_info.try_get(0)?;
        let without_rowid: i64 = table_info.try_get(1)?;
        let primary_key = if without_rowid != 0 {
            let name: String = sqlx::query_scalar(
                "SELECT name FROM pragma_index_list(?, 'main') WHERE origin = 'pk'",
            )
            .bind(native_table)
            .fetch_optional(&mut self.conn)
            .await?
            .ok_or_else(|| Error::Sql("元表の主キーを取得できません".into()))?;
            let rows = sqlx::query("SELECT name, coll, \"desc\" FROM pragma_index_xinfo(?, 'main') WHERE \"key\" = 1 ORDER BY seqno")
                .bind(name).fetch_all(&mut self.conn).await?;
            let mut columns = Vec::with_capacity(rows.len());
            for row in rows {
                let name: Option<String> = row.try_get(0)?;
                let collation: String = row.try_get(1)?;
                let descending: i64 = row.try_get(2)?;
                columns.push(PrimaryKeyColumn {
                    name: name.ok_or_else(|| {
                        Error::Unsupported("式を使う主キーは結合用に再現できません".into())
                    })?,
                    collation: SqliteCollation::from_name(&collation)?,
                    descending: descending != 0,
                });
            }
            Some(columns)
        } else {
            None
        };
        let affinities: Vec<_> = metadata
            .iter()
            .map(|row| {
                let declared = row.get::<String, _>(1);
                if strict != 0 && declared.eq_ignore_ascii_case("ANY") {
                    SqliteAffinity::Blob
                } else {
                    SqliteAffinity::from_declared_type(&declared)
                }
            })
            .collect();
        let collations: Vec<_> = columns
            .iter()
            .map(|name| {
                collations
                    .get(&name.to_ascii_lowercase())
                    .ok_or_else(|| Error::Sql("元表の照合順序を確認できません".into()))
                    .and_then(|name| SqliteCollation::from_name(name))
            })
            .collect::<Result<_>>()?;
        staging
            .add_table_with_primary_key(
                source,
                table,
                &columns,
                &affinities,
                &collations,
                primary_key.as_deref(),
            )
            .await?;
        let rowid_alias = if without_rowid != 0 {
            None
        } else {
            ["rowid", "_rowid_", "oid"].into_iter().find(|alias| {
                !columns
                    .iter()
                    .any(|column| column.eq_ignore_ascii_case(alias))
            })
        };
        let fetch_sql = match rowid_alias {
            Some(alias) => format!(
                "SELECT {}, * FROM main.{}",
                quote(alias),
                quote(native_table)
            ),
            None => sql,
        };
        let mut stream = sqlx::query(&fetch_sql).fetch(&mut self.conn);
        while let Some(row) = stream.try_next().await? {
            if self.cancellation.load(Ordering::Acquire) || cancellation.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let rowid = if rowid_alias.is_some() {
                Some(row.try_get::<i64, _>(0)?)
            } else {
                None
            };
            let values = (usize::from(rowid_alias.is_some())..row.columns().len())
                .map(|i| {
                    let value = row.try_get_raw(i)?;
                    if value.is_null() {
                        return Ok(StagedValue::Null);
                    }
                    Ok(match value.type_info().name() {
                        "INTEGER" | "INT" | "INT4" | "INT8" | "BOOLEAN" => {
                            StagedValue::Int(row.try_get(i)?)
                        }
                        "REAL" | "FLOAT" | "DOUBLE" => StagedValue::Float(row.try_get(i)?),
                        "BLOB" => StagedValue::Binary(row.try_get(i)?),
                        "TEXT" => StagedValue::Text(row.try_get(i)?),
                        other => {
                            return Err(Error::Sql(format!(
                                "SQLite値の型 {other} は結合用に取り込めません"
                            )))
                        }
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            staging
                .push_row_with_rowid(source, table, &values, rowid_alias.zip(rowid))
                .await?;
        }
        if self.cancellation.load(Ordering::Acquire) || cancellation.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        staging.seal_table(source, table)
    }
    fn cancellation_flag(&self) -> Option<Arc<AtomicBool>> {
        Some(self.cancellation.clone())
    }
    async fn execute(
        &mut self,
        sql: &str,
        args: &[BindValue],
        max_rows: usize,
    ) -> Result<QueryResult> {
        self.execute_inner(sql, args, max_rows).await
    }
    fn placeholder_style(&self) -> Placeholder {
        Placeholder::Question
    }
    async fn begin(&mut self) -> Result<()> {
        sqlx::query("BEGIN").execute(&mut self.conn).await?;
        Ok(())
    }
    async fn commit(&mut self) -> Result<()> {
        sqlx::query("COMMIT").execute(&mut self.conn).await?;
        Ok(())
    }
    async fn rollback(&mut self) -> Result<()> {
        sqlx::query("ROLLBACK").execute(&mut self.conn).await?;
        Ok(())
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        let mut handle = self.conn.lock_handle().await.map_err(|_| {
            Error::Transaction("SQLiteのトランザクション状態を取得できません".into())
        })?;
        Ok(Some(handle.in_transaction()))
    }
    async fn ping(&mut self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&mut self.conn).await?;
        Ok(())
    }
    async fn list_children(&mut self, path: &[String]) -> Result<Vec<Node>> {
        if path.is_empty() {
            let rows = sqlx::query("PRAGMA database_list")
                .fetch_all(&mut self.conn)
                .await?;
            return rows
                .iter()
                .map(|r| Ok(Node::new(NodeKind::Db, &r.try_get::<String, _>(1)?, true)))
                .collect();
        }
        let Some(db) = path.first().and_then(|s| s.strip_prefix("db:")) else {
            return Ok(vec![]);
        };
        let dbq = quote(db);
        if path.len() == 1 {
            let sql = format!("SELECT type, count(*) AS n FROM {dbq}.sqlite_master WHERE type IN ('table','view','index') AND name NOT GLOB 'sqlite_*' GROUP BY type");
            let rows = sqlx::query(&sql).fetch_all(&mut self.conn).await?;
            let mut nodes = Vec::new();
            for (ty, key, label) in [
                ("table", "tables", "テーブル"),
                ("view", "views", "ビュー"),
                ("index", "indexes", "インデックス"),
            ] {
                let count = rows
                    .iter()
                    .find(|r| r.get::<String, _>(0) == ty)
                    .map(|r| r.get::<i64, _>(1))
                    .unwrap_or(0);
                if ty == "table" || count > 0 {
                    let mut n = Node::new(NodeKind::Folder, key, true);
                    n.label = label.into();
                    n.count = Some(count as u64);
                    nodes.push(n);
                }
            }
            return Ok(nodes);
        }
        if path.len() == 2 {
            let (ty, kind, expandable) = match path.get(1).map(String::as_str) {
                Some("folder:tables") => ("table", NodeKind::Table, true),
                Some("folder:views") => ("view", NodeKind::View, true),
                Some("folder:indexes") => ("index", NodeKind::Index, false),
                _ => return Ok(vec![]),
            };
            let sql = format!("SELECT name FROM {dbq}.sqlite_master WHERE type = ? AND name NOT GLOB 'sqlite_*' ORDER BY name COLLATE NOCASE");
            let rows = sqlx::query(&sql).bind(ty).fetch_all(&mut self.conn).await?;
            return rows
                .iter()
                .map(|r| Ok(Node::new(kind, &r.try_get::<String, _>(0)?, expandable)))
                .collect();
        }
        if path.len() == 3 {
            let Some(name) = path
                .get(2)
                .and_then(|s| s.strip_prefix("table:").or_else(|| s.strip_prefix("view:")))
            else {
                return Ok(vec![]);
            };
            let declared = if path[2].starts_with("table:") {
                let sql = format!(
                    "SELECT sql FROM {dbq}.sqlite_master WHERE type = 'table' AND name = ?"
                );
                let ddl: Option<Option<String>> = sqlx::query_scalar(&sql)
                    .bind(name)
                    .fetch_optional(&mut self.conn)
                    .await?;
                ddl.flatten()
                    .map(|s| declarations::declared_types(&s))
                    .unwrap_or_default()
            } else {
                Default::default()
            };
            let sql = format!("PRAGMA {dbq}.table_info({})", quote(name));
            let rows = sqlx::query(&sql).fetch_all(&mut self.conn).await?;
            return rows
                .iter()
                .map(|r| {
                    let mut n =
                        Node::new(NodeKind::Column, &r.try_get::<String, _>("name")?, false);
                    let ty: String = r.try_get("type")?;
                    let ty = declared
                        .get(&n.label.to_ascii_lowercase())
                        .filter(|original| original.eq_ignore_ascii_case(&ty))
                        .cloned()
                        .unwrap_or(ty);
                    n.sub = Some(ty.clone());
                    n.comment = Some(ty);
                    n.pk_position = u32::try_from(r.try_get::<i64, _>("pk")?)
                        .ok()
                        .filter(|p| *p > 0);
                    n.pk = n.pk_position.is_some();
                    Ok(n)
                })
                .collect();
        }
        Ok(vec![])
    }
    async fn schema(&mut self) -> Result<Schema> {
        let mut stream = sqlx::query("SELECT m.name, p.name FROM sqlite_master m LEFT JOIN pragma_table_info(m.name) p WHERE m.type IN ('table','view') AND m.name NOT GLOB 'sqlite_*' ORDER BY m.name COLLATE NOCASE, p.cid").fetch(&mut self.conn);
        let mut schema = Schema::default();
        let mut columns = 0usize;
        while let Some(row) = stream.try_next().await? {
            let name: String = row.try_get(0)?;
            if schema.tables.last().map(|t| t.0.as_str()) != Some(name.as_str()) {
                if schema.tables.len() >= 5000 {
                    break;
                }
                schema.tables.push((name, Vec::new()));
            }
            if let Some(col) = row.try_get::<Option<String>, _>(1)? {
                if columns >= 100000 {
                    break;
                }
                if let Some(t) = schema.tables.last_mut() {
                    t.1.push(col);
                    columns += 1;
                }
            }
        }
        Ok(schema)
    }
}
fn bind<'q>(
    q: sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments<'q>>,
    arg: &BindValue,
) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments<'q>> {
    match arg {
        BindValue::Null => q.bind(Option::<String>::None),
        BindValue::Bool(v) => q.bind(*v),
        BindValue::Int(v) => q.bind(*v),
        BindValue::Int32(v) => q.bind(*v),
        BindValue::Float(v) => q.bind(*v),
        BindValue::Text(v) => q.bind(v.clone()),
        BindValue::Date(v) => q.bind(v.format("%Y-%m-%d").to_string()),
        BindValue::Datetime(v) => q.bind(v.format("%Y-%m-%d %H:%M:%S").to_string()),
    }
}

#[cfg(test)]
mod read_only_tests {
    use super::*;

    #[tokio::test]
    async fn file_connection_is_read_only_even_if_query_only_is_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.sqlite");
        let mut original = SqliteConnection::connect_with(
            &SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        original
            .execute("CREATE TABLE items(id INTEGER)")
            .await
            .unwrap();
        original
            .execute("INSERT INTO items VALUES(1)")
            .await
            .unwrap();
        let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"test","name":"test","kind":"sqlite","database":path.to_str().unwrap(),"read_only":true})).unwrap();
        let mut driver = SqliteDriver::connect(&config).await.unwrap();
        let flag: i64 = sqlx::query_scalar("PRAGMA query_only")
            .fetch_one(&mut driver.conn)
            .await
            .unwrap();
        assert_eq!(flag, 1);
        assert!(driver
            .execute("PRAGMA query_only=OFF", &[], 10)
            .await
            .is_err());
        // Bypass the driver's guard to test the file-open mode independently.
        driver.conn.execute("PRAGMA query_only=OFF").await.unwrap();
        assert!(driver.conn.execute("UPDATE items SET id=2").await.is_err());
        let value: i64 = sqlx::query_scalar("SELECT id FROM items")
            .fetch_one(&mut original)
            .await
            .unwrap();
        assert_eq!(value, 1);
    }
}
