//! 複数DBの結合に使う、一時SQLiteへの損失しない値の取り込み基盤。
//!
//! SQLite、Access、PostgreSQL、MySQL/MariaDB、SQL Serverから取り込み、一時SQLiteで検索する。
//! 直接の更新SQLはfederated_dmlが解析し、対象DBへの反映はresult_applyで管理する。
//! 接続先間の同一時点は保証されず、SQLiteの型や照合規則が適用される。
//! 対応できない型や取込量の超過は、結果を返さずエラーにする。
use crate::error::{Error, Result};
use sqlx::{sqlite::SqliteConnectOptions, Connection, SqliteConnection};
use std::{
    collections::{HashMap, HashSet},
    str::FromStr,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};

/// 現在の取込元と世代。強制終了の確認後に対象が変わっていれば拒否する。
#[derive(Default)]
pub struct FederatedActivity {
    state: Mutex<(u64, Option<(usize, u64)>)>,
}

impl FederatedActivity {
    pub(crate) fn enter(&self, index: usize) -> Result<SourceGuard<'_>> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| Error::Sql("取込中の接続を確認できません".into()))?;
        if state.1.is_some() {
            return Err(Error::Sql("取込中の接続が重複しています".into()));
        }
        state.0 = state
            .0
            .checked_add(1)
            .ok_or_else(|| Error::Sql("取込中の接続を確認できません".into()))?;
        let generation = state.0;
        state.1 = Some((index, generation));
        Ok(SourceGuard {
            activity: self,
            generation,
        })
    }
    pub fn current(&self) -> Option<(usize, u64)> {
        self.state.lock().ok().and_then(|state| state.1)
    }
    /// 対象の確認と操作中は取込元の切替を防ぐ。失効した確認は実行しない。
    pub fn with_source<T>(
        &self,
        index: usize,
        generation: u64,
        action: impl FnOnce() -> T,
    ) -> Option<T> {
        let state = self.state.lock().ok()?;
        if state.1 != Some((index, generation)) {
            return None;
        }
        Some(action())
    }
}
pub(crate) struct SourceGuard<'a> {
    activity: &'a FederatedActivity,
    generation: u64,
}
impl Drop for SourceGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.activity.state.lock() {
            if state
                .1
                .is_some_and(|(_, generation)| generation == self.generation)
            {
                state.1 = None;
            }
        }
    }
}

/// 明示されたセッションを使って結合する。
/// SQLiteの取込・一時インデックス・検索で共通の停止フラグを確認する。
pub async fn execute(
    sql: &str,
    params: &[crate::Param],
    sessions: &mut [&mut crate::Session],
    cancellation: Arc<AtomicBool>,
    max_source_rows: usize,
    max_source_bytes: usize,
    max_result_rows: usize,
) -> Result<crate::QueryResult> {
    execute_with_progress(
        sql,
        params,
        sessions,
        cancellation,
        max_source_rows,
        max_source_bytes,
        max_result_rows,
        None,
    )
    .await
}

/// 進捗は 1=取込、2=インデックス作成、3=SQLite検索。DB内部の進捗ではない。
#[expect(
    clippy::too_many_arguments,
    reason = "既存の公開APIとの互換性を維持する"
)]
pub async fn execute_with_progress(
    sql: &str,
    params: &[crate::Param],
    sessions: &mut [&mut crate::Session],
    cancellation: Arc<AtomicBool>,
    max_source_rows: usize,
    max_source_bytes: usize,
    max_result_rows: usize,
    progress: Option<Arc<AtomicUsize>>,
) -> Result<crate::QueryResult> {
    execute_with_activity(
        sql,
        params,
        sessions,
        cancellation,
        max_source_rows,
        max_source_bytes,
        max_result_rows,
        progress,
        None,
    )
    .await
}

#[expect(
    clippy::too_many_arguments,
    reason = "既存の公開APIとの互換性を維持する"
)]
pub async fn execute_with_activity(
    sql: &str,
    params: &[crate::Param],
    sessions: &mut [&mut crate::Session],
    cancellation: Arc<AtomicBool>,
    max_source_rows: usize,
    max_source_bytes: usize,
    max_result_rows: usize,
    progress: Option<Arc<AtomicUsize>>,
    activity: Option<Arc<FederatedActivity>>,
) -> Result<crate::QueryResult> {
    use crate::drivers::Driver;
    let started = Instant::now();
    let (normalized, relations) = crate::federated_names::normalize_select(sql, true)?;
    let sql = normalized.as_str();
    let sources = if relations.is_empty() {
        Vec::new()
    } else {
        discover_sources(sql)?
    };
    let mut by_name = HashMap::new();
    for (i, session) in sessions.iter().enumerate() {
        if by_name.insert(key(&session.config.name), i).is_some() {
            return Err(Error::Config(
                "同じ名前の接続が複数あるため結合できません".into(),
            ));
        }
    }
    let mut stage =
        Staging::new_with_cancel(max_source_rows, max_source_bytes, cancellation.clone()).await?;
    for relation in relations {
        let index = *by_name.get(&key(&relation.connection)).ok_or_else(|| {
            Error::Config(format!("接続が見つかりません: {}", relation.connection))
        })?;
        crate::federated_names::quoted(
            crate::drivers::identifier_kind(&sessions[index].config),
            &relation.parts,
        )?;
        stage.register_relation(&relation)?;
    }
    let mut attached = HashSet::new();
    let mut loaded = HashSet::new();
    if let Some(progress) = &progress {
        progress.store(1, Ordering::Release);
    }
    for source in &sources {
        if cancellation.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let name = key(&source.connection);
        let index = *by_name
            .get(&name)
            .ok_or_else(|| Error::Config(format!("接続が見つかりません: {}", source.connection)))?;
        if attached.insert(name.clone()) {
            stage.add_source(&source.connection).await?;
        }
        if loaded.insert((name, key(&source.table))) {
            let _source_guard = activity
                .as_ref()
                .map(|activity| activity.enter(index))
                .transpose()?;
            sessions[index]
                .stage_table_with_cancel(
                    &source.connection,
                    &source.table,
                    &mut stage,
                    cancellation.clone(),
                )
                .await?;
        }
    }
    if cancellation.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    if let Some(progress) = &progress {
        progress.store(2, Ordering::Release);
    }
    stage.add_join_indexes(sql).await?;
    if cancellation.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let has_decimal = stage.has_decimal;
    let conn = if sources.is_empty() {
        stage.finish_constant()?
    } else {
        stage.finish()?
    };
    let mut driver = crate::drivers::SqliteDriver::from_staging(conn, cancellation.clone()).await?;
    let (rewritten, order) =
        crate::sqlutil::rewrite_params(sql, crate::sqlutil::Placeholder::Question);
    let mut args = Vec::with_capacity(order.len());
    for name in order {
        let param = params
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| Error::Sql(format!("パラメータ :{name} の値が指定されていません")))?;
        args.push(param.to_bind().map_err(Error::Sql)?);
    }
    if cancellation.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    if let Some(progress) = &progress {
        progress.store(3, Ordering::Release);
    }
    let mut result = driver.execute(&rewritten, &args, max_result_rows).await?;
    if cancellation.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    result.elapsed_ms = started.elapsed().as_millis();
    result
        .warnings
        .push("複数の接続先は順に取り込むため、同一時点のデータとは限りません。".into());
    result.warnings.push(
        "検索にはSQLiteの型と照合順序が適用され、接続元の結果と異なる場合があります。".into(),
    );
    if has_decimal {
        result.warnings.push("高精度数値は文字列として取り込みました。比較・並び順・演算はSQLiteの規則に従い、元DBの数値演算と異なる場合があります。".into());
    }
    Ok(result)
}

/// SQL解析で見つかった、接続名で修飾された参照先。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceTable {
    pub connection: String,
    pub table: String,
}

/// 単純なJOINのON句で参照される列。最適化の候補であり、SQLの検証結果ではない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinIndex {
    pub source: SourceTable,
    pub column: String,
}

/// 最上位の単純な表参照についてのみ、別名付きの列同士の等値結合を発見する。
/// サブクエリ・OR・関数などは推測せず無視する。SQLの意味には影響しない補助情報。
pub fn discover_join_indexes(sql: &str) -> Result<Vec<JoinIndex>> {
    use sqlparser::{
        ast::{
            BinaryOperator, Expr, JoinConstraint, JoinOperator, SetExpr, Statement, TableFactor,
        },
        dialect::SQLiteDialect,
        parser::Parser,
    };
    let statements = Parser::parse_sql(&SQLiteDialect {}, sql)
        .map_err(|e| Error::Sql(format!("SQLを解析できません: {e}")))?;
    let [Statement::Query(query)] = statements.as_slice() else {
        return Err(Error::Sql("単一のSELECT文を指定してください".into()));
    };
    let SetExpr::Select(select) = query.body.as_ref() else {
        return Ok(Vec::new());
    };
    if query.with.is_some() {
        return Ok(Vec::new());
    }
    let mut aliases: HashMap<String, Option<SourceTable>> = HashMap::new();
    let mut conditions = Vec::new();
    for from in &select.from {
        for factor in std::iter::once(&from.relation).chain(from.joins.iter().map(|j| &j.relation))
        {
            let TableFactor::Table {
                name,
                alias,
                args: None,
                ..
            } = factor
            else {
                continue;
            };
            let [connection, table] = name.0.as_slice() else {
                continue;
            };
            let (Some(connection), Some(table)) = (connection.as_ident(), table.as_ident()) else {
                continue;
            };
            let alias_name = alias
                .as_ref()
                .map(|a| a.name.value.as_str())
                .unwrap_or(&table.value);
            let entry = aliases.entry(key(alias_name));
            let source = SourceTable {
                connection: connection.value.clone(),
                table: table.value.clone(),
            };
            match entry {
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(Some(source));
                }
                std::collections::hash_map::Entry::Occupied(mut e) => {
                    e.insert(None);
                }
            }
        }
        for join in &from.joins {
            let constraint = match &join.join_operator {
                JoinOperator::Join(c)
                | JoinOperator::Inner(c)
                | JoinOperator::Left(c)
                | JoinOperator::LeftOuter(c)
                | JoinOperator::Right(c)
                | JoinOperator::RightOuter(c)
                | JoinOperator::FullOuter(c)
                | JoinOperator::CrossJoin(c) => c,
                _ => continue,
            };
            if let JoinConstraint::On(expr) = constraint {
                conditions.push(expr);
            }
        }
    }
    fn collect(
        expr: &Expr,
        aliases: &HashMap<String, Option<SourceTable>>,
        out: &mut Vec<JoinIndex>,
    ) {
        match expr {
            Expr::Nested(inner) => collect(inner, aliases, out),
            Expr::BinaryOp {
                left,
                op: BinaryOperator::And,
                right,
            } => {
                collect(left, aliases, out);
                collect(right, aliases, out);
            }
            Expr::BinaryOp {
                left,
                op: BinaryOperator::Eq,
                right,
            } => {
                let (Expr::CompoundIdentifier(l), Expr::CompoundIdentifier(r)) =
                    (left.as_ref(), right.as_ref())
                else {
                    return;
                };
                let ([la, lc], [ra, rc]) = (l.as_slice(), r.as_slice()) else {
                    return;
                };
                if key(&la.value) == key(&ra.value) {
                    return;
                }
                let (Some(Some(ls)), Some(Some(rs))) =
                    (aliases.get(&key(&la.value)), aliases.get(&key(&ra.value)))
                else {
                    return;
                };
                for (source, column) in [(ls, &lc.value), (rs, &rc.value)] {
                    let candidate = JoinIndex {
                        source: source.clone(),
                        column: column.clone(),
                    };
                    if !out.contains(&candidate) {
                        out.push(candidate);
                    }
                }
            }
            _ => {}
        }
    }
    let mut result = Vec::new();
    for condition in conditions {
        collect(condition, &aliases, &mut result);
    }
    Ok(result)
}

/// 参照先の発見のみを行う。SQLの安全性や実行可能性は保証しない。
/// 単一SELECT以外と、接続名のない表やCTEは現在受け付けない。
pub fn discover_sources(sql: &str) -> Result<Vec<SourceTable>> {
    let statement = crate::federated_names::parse_one(sql)?;
    if !matches!(statement, sqlparser::ast::Statement::Query(_)) {
        return Err(Error::Sql("単一のSELECT文を指定してください".into()));
    }
    Ok(crate::federated_names::relations(&statement, false)?
        .into_iter()
        .map(|r| SourceTable {
            connection: r.connection,
            table: r.parts.join("."),
        })
        .collect())
}

#[cfg(test)]
mod discovery_tests {
    use super::*;

    #[test]
    fn active_source_rejects_stale_confirmation() {
        let activity = FederatedActivity::default();
        let first = activity.enter(0).unwrap();
        let old = activity.current().unwrap();
        assert_eq!(activity.with_source(old.0, old.1, || 7), Some(7));
        drop(first);
        assert!(activity.current().is_none());
        let second = activity.enter(1).unwrap();
        let current = activity.current().unwrap();
        assert_ne!(old.1, current.1);
        assert!(activity
            .with_source(old.0, old.1, || panic!(
                "失効した対象を操作してはいけません"
            ))
            .is_none());
        assert_eq!(activity.with_source(current.0, current.1, || 8), Some(8));
        drop(second);
        assert!(activity.current().is_none());
    }

    #[test]
    fn active_source_cannot_change_during_confirmed_action() {
        let activity = FederatedActivity::default();
        std::thread::scope(|scope| {
            let guard = activity.enter(0).unwrap();
            let (index, generation) = activity.current().unwrap();
            let (started_tx, started_rx) = std::sync::mpsc::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            let (dropped_tx, dropped_rx) = std::sync::mpsc::channel();
            let activity_ref = &activity;
            scope.spawn(move || {
                activity_ref.with_source(index, generation, || {
                    started_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                })
            });
            started_rx.recv().unwrap();
            scope.spawn(move || {
                drop(guard);
                dropped_tx.send(()).unwrap();
            });
            assert!(dropped_rx
                .recv_timeout(std::time::Duration::from_millis(50))
                .is_err());
            release_tx.send(()).unwrap();
            dropped_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
        });
        assert!(activity.current().is_none());
    }

    #[test]
    fn sqlite_affinity_follows_documented_priority() {
        use SqliteAffinity::*;
        for (name, affinity) in [
            ("CHARINT", Integer),
            ("VARCHAR(20)", Text),
            ("", Blob),
            ("BLOB", Blob),
            ("FLOAT", Real),
            ("FLOATING POINT", Integer),
            ("DECIMAL(10,2)", Numeric),
        ] {
            assert_eq!(SqliteAffinity::from_declared_type(name), affinity, "{name}");
        }
    }

    #[test]
    fn finds_quoted_names_and_nested_queries_without_reading_literals() {
        let sources = discover_sources(
            "SELECT a.id, 'fake.table' FROM \"営業DB\".\"users\" a JOIN \"人事DB\".staff b ON a.id=b.id WHERE EXISTS (SELECT 1 FROM \"営業DB\".\"users\" x WHERE x.id=a.id) -- ignored.db"
        ).unwrap();
        assert_eq!(
            sources,
            vec![
                SourceTable {
                    connection: "営業DB".into(),
                    table: "users".into()
                },
                SourceTable {
                    connection: "人事DB".into(),
                    table: "staff".into()
                },
            ]
        );
    }

    #[test]
    fn rejects_unqualified_or_multiple_statements() {
        for sql in [
            "SELECT * FROM users",
            "SELECT * FROM a.b; DELETE FROM a.b",
            "DELETE FROM a.b",
            "SELECT 1",
            "SELECT * FROM a.b.c.d.e",
            "SELECT * FROM a.",
        ] {
            assert!(discover_sources(sql).is_err(), "{sql}");
        }
    }

    #[test]
    fn extracts_only_unambiguous_conjunctive_join_columns() {
        let sql = "SELECT * FROM \"営業DB\".users a JOIN \"人事DB\".staff b ON (a.id = b.id AND a.dept = b.dept) AND (a.x = b.x OR a.y = b.y)";
        let found = discover_join_indexes(sql).unwrap();
        assert_eq!(
            found
                .iter()
                .map(|c| (
                    c.source.connection.as_str(),
                    c.source.table.as_str(),
                    c.column.as_str()
                ))
                .collect::<Vec<_>>(),
            vec![
                ("営業DB", "users", "id"),
                ("人事DB", "staff", "id"),
                ("営業DB", "users", "dept"),
                ("人事DB", "staff", "dept")
            ]
        );
        assert!(
            discover_join_indexes("SELECT * FROM a.t x JOIN b.t x ON x.id = x.id")
                .unwrap()
                .is_empty()
        );
        assert!(discover_join_indexes(
            "SELECT * FROM a.t x JOIN (SELECT * FROM b.t) y ON x.id = y.id"
        )
        .unwrap()
        .is_empty());
        assert!(
            discover_join_indexes("SELECT * FROM a.t x JOIN b.t y ON x.id = 5")
                .unwrap()
                .is_empty()
        );
    }
}

/// 通常の画面用結果と異なり、バイナリと長い文字列も元のまま扱う値。
#[derive(Debug, Clone, PartialEq)]
pub enum StagedValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Decimal(String),
    Binary(Vec<u8>),
}

/// SQLiteの型親和性。SQLへはこの固定文字列だけを出力する。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqliteAffinity {
    Integer,
    Text,
    Blob,
    Real,
    Numeric,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqliteCollation {
    Binary,
    NoCase,
    RTrim,
}

pub(crate) struct PrimaryKeyColumn {
    pub name: String,
    pub collation: SqliteCollation,
    pub descending: bool,
}
impl SqliteCollation {
    pub fn from_name(name: &str) -> Result<Self> {
        if name.eq_ignore_ascii_case("BINARY") {
            Ok(Self::Binary)
        } else if name.eq_ignore_ascii_case("NOCASE") {
            Ok(Self::NoCase)
        } else if name.eq_ignore_ascii_case("RTRIM") {
            Ok(Self::RTrim)
        } else {
            Err(Error::Unsupported(
                "SQLiteの独自照合順序は結合用に再現できません".into(),
            ))
        }
    }
    fn sql(self) -> &'static str {
        match self {
            Self::Binary => "BINARY",
            Self::NoCase => "NOCASE",
            Self::RTrim => "RTRIM",
        }
    }
}

impl SqliteAffinity {
    pub fn from_declared_type(declared: &str) -> Self {
        let name = declared.to_ascii_uppercase();
        if name.contains("INT") {
            Self::Integer
        } else if ["CHAR", "CLOB", "TEXT"].iter().any(|s| name.contains(s)) {
            Self::Text
        } else if name.is_empty() || name.contains("BLOB") {
            Self::Blob
        } else if ["REAL", "FLOA", "DOUB"].iter().any(|s| name.contains(s)) {
            Self::Real
        } else {
            Self::Numeric
        }
    }
    fn sql(self) -> &'static str {
        match self {
            Self::Integer => "INTEGER",
            Self::Text => "TEXT",
            Self::Blob => "BLOB",
            Self::Real => "REAL",
            Self::Numeric => "NUMERIC",
        }
    }
}

fn ident(value: &str) -> Result<String> {
    if value.is_empty() || value.contains('\0') {
        return Err(Error::Sql("接続名・表名・列名が不正です".into()));
    }
    Ok(format!("\"{}\"", value.replace('"', "\"\"")))
}

fn key(name: &str) -> String {
    name.to_ascii_lowercase()
}

struct Table {
    columns: Vec<String>,
    sealed: bool,
    insert_sql: String,
    rowid_inserts: HashMap<&'static str, String>,
}

/// 全表の取込完了前、またはいずれかの操作の失敗後には接続を取得できない。
pub struct Staging {
    conn: SqliteConnection,
    tables: HashMap<(String, String), Table>,
    relations: HashMap<(String, String), Vec<String>>,
    sources: Vec<String>,
    max_rows: usize,
    max_bytes: usize,
    rows: usize,
    bytes: usize,
    failed: bool,
    has_decimal: bool,
    next_index: u64,
    cancellation: Arc<AtomicBool>,
}

impl Staging {
    fn finish_constant(self) -> Result<SqliteConnection> {
        self.check()?;
        if !self.sources.is_empty() || !self.tables.is_empty() {
            return Err(Error::Sql("定数式の評価領域が不正です".into()));
        }
        Ok(self.conn)
    }
    fn register_relation(&mut self, relation: &crate::federated_names::Relation) -> Result<()> {
        let id = (key(&relation.connection), key(&relation.staged_name()));
        if let Some(previous) = self.relations.insert(id, relation.parts.clone()) {
            if previous != relation.parts {
                return Err(Error::Sql("修飾名の取り込み先が衝突しています".into()));
            }
        }
        Ok(())
    }
    pub(crate) fn native_parts(&self, source: &str, table: &str) -> Vec<String> {
        self.relations
            .get(&(key(source), key(table)))
            .cloned()
            .unwrap_or_else(|| vec![table.into()])
    }
    pub(crate) fn source_sql(
        &self,
        source: &str,
        table: &str,
        kind: crate::DbKind,
    ) -> Result<String> {
        Ok(format!(
            "SELECT * FROM {}",
            crate::federated_names::quoted(kind, &self.native_parts(source, table))?
        ))
    }
    #[cfg(any(
        feature = "postgres",
        feature = "mysql",
        feature = "mssql",
        feature = "odbc-worker-experimental"
    ))]
    pub(crate) fn mark_decimal(&mut self) {
        self.has_decimal = true;
    }
    pub(crate) fn abort(&mut self) {
        self.failed = true;
    }
    /// メモリ内の独立した一時SQLite領域を用意する。
    pub async fn new(max_rows: usize, max_bytes: usize) -> Result<Self> {
        Self::new_with_cancel(max_rows, max_bytes, Arc::new(AtomicBool::new(false))).await
    }

    async fn new_with_cancel(
        max_rows: usize,
        max_bytes: usize,
        cancellation: Arc<AtomicBool>,
    ) -> Result<Self> {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")?;
        let mut conn = SqliteConnection::connect_with(&options).await?;
        let progress_cancellation = cancellation.clone();
        conn.lock_handle()
            .await?
            .set_progress_handler(1000, move || !progress_cancellation.load(Ordering::Acquire));
        Ok(Self {
            conn,
            tables: HashMap::new(),
            relations: HashMap::new(),
            sources: Vec::new(),
            max_rows,
            max_bytes,
            rows: 0,
            bytes: 0,
            failed: false,
            has_decimal: false,
            next_index: 0,
            cancellation,
        })
    }

    fn check(&self) -> Result<()> {
        if self.failed {
            Err(Error::Sql("取込が失敗したため結合できません".into()))
        } else {
            Ok(())
        }
    }

    /// 接続名で独立した一時スキーマを作る。
    pub async fn add_source(&mut self, name: &str) -> Result<()> {
        self.check()?;
        let result = async {
            let quoted = ident(name)?;
            if matches!(key(name).as_str(), "main" | "temp")
                || self.sources.iter().any(|n| key(n) == key(name))
            {
                return Err(Error::Sql("接続名が重複しているか予約されています".into()));
            }
            sqlx::query(&format!("ATTACH DATABASE ? AS {quoted}"))
                .bind(":memory:")
                .execute(&mut self.conn)
                .await?;
            self.sources.push(name.to_string());
            Ok(())
        }
        .await;
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    /// 取込先の表を作る。型親和性による数値や文字列の暗黙変換は行わない。
    pub async fn add_table(&mut self, source: &str, table: &str, columns: &[String]) -> Result<()> {
        self.add_table_with_affinities(
            source,
            table,
            columns,
            &vec![SqliteAffinity::Blob; columns.len()],
        )
        .await
    }

    pub async fn add_table_with_affinities(
        &mut self,
        source: &str,
        table: &str,
        columns: &[String],
        affinities: &[SqliteAffinity],
    ) -> Result<()> {
        self.add_table_with_schema(
            source,
            table,
            columns,
            affinities,
            &vec![SqliteCollation::Binary; columns.len()],
        )
        .await
    }

    pub async fn add_table_with_schema(
        &mut self,
        source: &str,
        table: &str,
        columns: &[String],
        affinities: &[SqliteAffinity],
        collations: &[SqliteCollation],
    ) -> Result<()> {
        self.add_table_with_primary_key(source, table, columns, affinities, collations, None)
            .await
    }

    pub(crate) async fn add_table_with_primary_key(
        &mut self,
        source: &str,
        table: &str,
        columns: &[String],
        affinities: &[SqliteAffinity],
        collations: &[SqliteCollation],
        primary_key: Option<&[PrimaryKeyColumn]>,
    ) -> Result<()> {
        self.check()?;
        let result = async {
            let source_sql = ident(source)?;
            let table_sql = ident(table)?;
            if !self.sources.iter().any(|name| key(name) == key(source))
                || columns.is_empty()
                || columns.len() != affinities.len()
                || columns.len() != collations.len()
            {
                return Err(Error::Sql("接続先または列がありません".into()));
            }
            let table_key = (key(source), key(table));
            if self.tables.contains_key(&table_key) {
                return Err(Error::Sql("表名が重複しています".into()));
            }
            let mut names = Vec::with_capacity(columns.len());
            for column in columns {
                let quoted = ident(column)?;
                if names.iter().any(|name: &String| key(name) == key(column)) {
                    return Err(Error::Sql("列名が重複しています".into()));
                }
                names.push(column.clone());
                let _ = quoted;
            }
            let quoted_columns = columns
                .iter()
                .zip(affinities)
                .zip(collations)
                .map(|((name, affinity), collation)| {
                    Ok(format!(
                        "{} {} COLLATE {}",
                        ident(name)?,
                        affinity.sql(),
                        collation.sql()
                    ))
                })
                .collect::<Result<Vec<_>>>()?
                .join(",");
            let suffix = if let Some(primary_key) = primary_key {
                if primary_key.is_empty() {
                    return Err(Error::Sql("WITHOUT ROWID表の主キーがありません".into()));
                }
                let mut seen = std::collections::HashSet::new();
                let mut pk = Vec::new();
                for column in primary_key {
                    if !names.iter().any(|name| key(name) == key(&column.name))
                        || !seen.insert(key(&column.name))
                    {
                        return Err(Error::Sql("WITHOUT ROWID表の主キーが不正です".into()));
                    }
                    pk.push(format!(
                        "{} COLLATE {} {}",
                        ident(&column.name)?,
                        column.collation.sql(),
                        if column.descending { "DESC" } else { "ASC" }
                    ));
                }
                format!(", PRIMARY KEY ({}) ) WITHOUT ROWID", pk.join(","))
            } else {
                ")".into()
            };
            sqlx::query(&format!(
                "CREATE TABLE {source_sql}.{table_sql} ({quoted_columns}{suffix}"
            ))
            .execute(&mut self.conn)
            .await?;
            let insert_sql = format!(
                "INSERT INTO {source_sql}.{table_sql} VALUES ({})",
                vec!["?"; columns.len()].join(",")
            );
            self.tables.insert(
                table_key,
                Table {
                    columns: names,
                    sealed: false,
                    insert_sql,
                    rowid_inserts: HashMap::new(),
                },
            );
            Ok(())
        }
        .await;
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    /// 行を一つずつバインドして取り込む。容量超過や不正な値は全体を失敗にする。
    pub async fn push_row(
        &mut self,
        source: &str,
        table: &str,
        values: &[StagedValue],
    ) -> Result<()> {
        self.push_row_with_rowid(source, table, values, None).await
    }

    pub(crate) async fn push_row_with_rowid(
        &mut self,
        source: &str,
        table: &str,
        values: &[StagedValue],
        rowid: Option<(&str, i64)>,
    ) -> Result<()> {
        self.check()?;
        let result = async {
            let metadata = self
                .tables
                .get_mut(&(key(source), key(table)))
                .ok_or_else(|| Error::Sql("取込先の表がありません".into()))?;
            if metadata.sealed || values.len() != metadata.columns.len() {
                return Err(Error::Sql("取込行の列数または状態が不正です".into()));
            }
            let mut size = values
                .len()
                .saturating_mul(std::mem::size_of::<StagedValue>());
            for value in values {
                size = size.saturating_add(match value {
                    StagedValue::Text(s) | StagedValue::Decimal(s) => s.len(),
                    StagedValue::Binary(b) => b.len(),
                    StagedValue::Float(n) if !n.is_finite() => {
                        return Err(Error::Sql("有限でない数値は取り込めません".into()))
                    }
                    _ => 0,
                });
            }
            if self.rows >= self.max_rows || size > self.max_bytes.saturating_sub(self.bytes) {
                return Err(Error::Sql(
                    "結合用データの行数または容量が上限を超えました".into(),
                ));
            }
            let sql = if let Some((alias, _)) = rowid {
                let alias = ["rowid", "_rowid_", "oid"]
                    .into_iter()
                    .find(|name| name.eq_ignore_ascii_case(alias))
                    .ok_or_else(|| Error::Sql("rowidの別名が不正です".into()))?;
                if metadata
                    .columns
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(alias))
                {
                    return Err(Error::Sql("rowidの別名が不正です".into()));
                }
                if !metadata.rowid_inserts.contains_key(alias) {
                    let mut names = vec![ident(alias)?];
                    names.extend(
                        metadata
                            .columns
                            .iter()
                            .map(|name| ident(name))
                            .collect::<Result<Vec<_>>>()?,
                    );
                    let sql = format!(
                        "INSERT INTO {}.{} ({}) VALUES ({})",
                        ident(source)?,
                        ident(table)?,
                        names.join(","),
                        vec!["?"; values.len() + 1].join(",")
                    );
                    metadata.rowid_inserts.insert(alias, sql);
                }
                metadata.rowid_inserts.get(alias).expect("rowid SQL added")
            } else {
                &metadata.insert_sql
            };
            let mut query = sqlx::query(sql);
            if let Some((_, value)) = rowid {
                query = query.bind(value);
            }
            for value in values {
                query = match value {
                    StagedValue::Null => query.bind(Option::<i64>::None),
                    StagedValue::Bool(v) => query.bind(*v),
                    StagedValue::Int(v) => query.bind(*v),
                    StagedValue::Float(v) => query.bind(*v),
                    StagedValue::Text(v) | StagedValue::Decimal(v) => query.bind(v),
                    StagedValue::Binary(v) => query.bind(v),
                };
            }
            query.execute(&mut self.conn).await?;
            self.rows += 1;
            self.bytes += size;
            Ok(())
        }
        .await;
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    /// 取得元が末尾まで正常に読み終わった表だけを完了にする。
    pub fn seal_table(&mut self, source: &str, table: &str) -> Result<()> {
        self.check()?;
        match self.tables.get_mut(&(key(source), key(table))) {
            Some(metadata) if !metadata.sealed => {
                metadata.sealed = true;
                Ok(())
            }
            _ => {
                self.failed = true;
                Err(Error::Sql("取込先の表または状態が不正です".into()))
            }
        }
    }

    /// 結合条件の解析結果に基づき、取込済みの列へ一時インデックスを作る。
    pub async fn add_join_index(
        &mut self,
        source: &str,
        table: &str,
        columns: &[String],
    ) -> Result<()> {
        self.check()?;
        let result = async {
            let metadata = self
                .tables
                .get(&(key(source), key(table)))
                .ok_or_else(|| Error::Sql("取込先の表がありません".into()))?;
            if !metadata.sealed
                || columns.is_empty()
                || columns.iter().any(|name| {
                    !metadata
                        .columns
                        .iter()
                        .any(|column| key(column) == key(name))
                })
            {
                return Err(Error::Sql("インデックスの表または列が不正です".into()));
            }
            let index_name = format!("safesql_join_{}", self.next_index);
            let names = columns
                .iter()
                .map(|name| ident(name))
                .collect::<Result<Vec<_>>>()?
                .join(",");
            let sql = format!(
                "CREATE INDEX {}.{} ON {} ({names})",
                ident(source)?,
                ident(&index_name)?,
                ident(table)?
            );
            sqlx::query(&sql).execute(&mut self.conn).await?;
            self.next_index = self
                .next_index
                .checked_add(1)
                .ok_or_else(|| Error::Sql("インデックス数が上限を超えました".into()))?;
            Ok(())
        }
        .await;
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    /// SQLから安全に特定できた結合列にインデックスを追加する。
    pub async fn add_join_indexes(&mut self, sql: &str) -> Result<Vec<JoinIndex>> {
        let indexes = match discover_join_indexes(sql) {
            Ok(indexes) => indexes,
            Err(error) => {
                self.abort();
                return Err(error);
            }
        };
        for index in &indexes {
            self.add_join_index(
                &index.source.connection,
                &index.source.table,
                std::slice::from_ref(&index.column),
            )
            .await?;
        }
        Ok(indexes)
    }

    /// 全表の完全な取込を確認し、内部SQLite接続を次の処理に渡す。
    pub fn finish(self) -> Result<SqliteConnection> {
        self.check()?;
        if self.tables.is_empty() || self.tables.values().any(|table| !table.sealed) {
            return Err(Error::Sql("取込が完了していない表があります".into()));
        }
        if self.cancellation.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        Ok(self.conn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Row;

    #[tokio::test]
    async fn completed_staging_supports_interleaved_attachments_and_rejects_cancel() {
        let flag = Arc::new(AtomicBool::new(false));
        let mut stage = Staging::new_with_cancel(10, 10000, flag.clone())
            .await
            .unwrap();
        stage.add_source("A").await.unwrap();
        stage.add_table("A", "t", &["id".into()]).await.unwrap();
        stage
            .push_row("A", "t", &[StagedValue::Int(1)])
            .await
            .unwrap();
        stage.seal_table("A", "t").unwrap();
        // A new source can be attached after an earlier source has been written.
        stage.add_source("B").await.unwrap();
        stage.add_table("B", "t", &["id".into()]).await.unwrap();
        stage
            .push_row("B", "t", &[StagedValue::Int(1)])
            .await
            .unwrap();
        stage.seal_table("B", "t").unwrap();
        stage
            .add_join_indexes("SELECT * FROM A.t a JOIN B.t b ON a.id=b.id")
            .await
            .unwrap();
        let mut conn = stage.finish().unwrap();
        // The returned connection must allow a new transaction.
        sqlx::query("BEGIN").execute(&mut conn).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM A.t a JOIN B.t b ON a.id=b.id")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(count, 1);
        sqlx::query("ROLLBACK").execute(&mut conn).await.unwrap();

        let mut cancelled = Staging::new_with_cancel(10, 10000, flag.clone())
            .await
            .unwrap();
        cancelled.add_source("A").await.unwrap();
        cancelled.add_table("A", "t", &["id".into()]).await.unwrap();
        cancelled
            .push_row("A", "t", &[StagedValue::Int(1)])
            .await
            .unwrap();
        cancelled.seal_table("A", "t").unwrap();
        flag.store(true, Ordering::Release);
        assert!(matches!(cancelled.finish(), Err(Error::Cancelled)));
    }

    #[tokio::test]
    async fn cancellation_interrupts_index_creation_and_invalidates_staging() {
        let flag = Arc::new(AtomicBool::new(false));
        let mut stage = Staging::new_with_cancel(100_000, 20_000_000, flag.clone())
            .await
            .unwrap();
        stage.add_source("A").await.unwrap();
        stage.add_table("A", "t", &["id".into()]).await.unwrap();
        sqlx::query("WITH RECURSIVE x(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM x WHERE n<50000) INSERT INTO A.t SELECT n FROM x").execute(&mut stage.conn).await.unwrap();
        stage.seal_table("A", "t").unwrap();
        flag.store(true, Ordering::Release);
        assert!(matches!(
            stage.add_join_index("A", "t", &["id".into()]).await,
            Err(Error::Cancelled)
        ));
        assert!(stage.finish().is_err());
    }

    #[tokio::test]
    async fn preserves_full_values_and_joins_quoted_sources() {
        let mut stage = Staging::new(10, 1024 * 1024).await.unwrap();
        stage.add_source("営業\"DB").await.unwrap();
        stage.add_source("人事DB").await.unwrap();
        stage
            .add_table(
                "営業\"DB",
                "users",
                &["id".into(), "本文".into(), "blob".into(), "金額".into()],
            )
            .await
            .unwrap();
        stage
            .add_table("人事DB", "staff", &["id".into(), "氏名".into()])
            .await
            .unwrap();
        let long = "あ".repeat(100_001);
        stage
            .push_row(
                "営業\"DB",
                "users",
                &[
                    StagedValue::Int(9_007_199_254_740_993),
                    StagedValue::Text(long.clone()),
                    StagedValue::Binary(vec![0, 1, 255]),
                    StagedValue::Decimal("12345678901234567890.1234".into()),
                ],
            )
            .await
            .unwrap();
        stage
            .push_row(
                "人事DB",
                "staff",
                &[
                    StagedValue::Int(9_007_199_254_740_993),
                    StagedValue::Text("山田".into()),
                ],
            )
            .await
            .unwrap();
        stage
            .push_row("人事DB", "staff", &[StagedValue::Int(2), StagedValue::Null])
            .await
            .unwrap();
        stage.seal_table("営業\"DB", "users").unwrap();
        stage.seal_table("人事DB", "staff").unwrap();
        stage
            .add_join_index("人事DB", "staff", &["id".into()])
            .await
            .unwrap();
        let mut db = stage.finish().unwrap();
        let index = sqlx::query("SELECT name FROM \"人事DB\".sqlite_master WHERE type='index' AND name='safesql_join_0'").fetch_one(&mut db).await.unwrap();
        assert_eq!(index.get::<String, _>(0), "safesql_join_0");
        let row = sqlx::query("SELECT a.本文,a.blob,a.金額,b.氏名 FROM \"営業\"\"DB\".users a JOIN \"人事DB\".staff b ON a.id=b.id").fetch_one(&mut db).await.unwrap();
        assert_eq!(row.get::<String, _>(0), long);
        assert_eq!(row.get::<Vec<u8>, _>(1), vec![0, 1, 255]);
        assert_eq!(row.get::<String, _>(2), "12345678901234567890.1234");
        assert_eq!(row.get::<String, _>(3), "山田");
        let null_row = sqlx::query("SELECT 氏名 FROM \"人事DB\".staff WHERE id=2")
            .fetch_one(&mut db)
            .await
            .unwrap();
        assert_eq!(null_row.get::<Option<String>, _>(0), None);
    }

    #[tokio::test]
    async fn rejects_incomplete_or_oversized_data_without_releasing_connection() {
        let mut stage = Staging::new(1, 1024).await.unwrap();
        stage.add_source("A").await.unwrap();
        stage.add_table("A", "t", &["id".into()]).await.unwrap();
        stage
            .push_row("A", "t", &[StagedValue::Int(1)])
            .await
            .unwrap();
        assert!(stage
            .push_row("A", "t", &[StagedValue::Int(2)])
            .await
            .is_err());
        assert!(stage.finish().is_err());
        let mut incomplete = Staging::new(1, 1024).await.unwrap();
        incomplete.add_source("A").await.unwrap();
        incomplete
            .add_table("A", "t", &["id".into()])
            .await
            .unwrap();
        assert!(incomplete.finish().is_err());

        let mut too_large = Staging::new(10, 1).await.unwrap();
        too_large.add_source("A").await.unwrap();
        too_large
            .add_table("A", "t", &["payload".into()])
            .await
            .unwrap();
        assert!(too_large
            .push_row("A", "t", &[StagedValue::Binary(vec![1, 2])])
            .await
            .is_err());
        assert!(too_large.finish().is_err());
    }

    #[tokio::test]
    async fn rejects_duplicate_sources_and_invalid_index_columns() {
        let mut duplicate = Staging::new(10, 1024).await.unwrap();
        duplicate.add_source("Accounts").await.unwrap();
        assert!(duplicate.add_source("accounts").await.is_err());
        assert!(duplicate.finish().is_err());

        let mut stage = Staging::new(10, 1024).await.unwrap();
        stage.add_source("source").await.unwrap();
        stage
            .add_table("source", "table", &["id".into()])
            .await
            .unwrap();
        stage.seal_table("source", "table").unwrap();
        assert!(stage
            .add_join_index("source", "table", &["missing".into()])
            .await
            .is_err());
        assert!(stage.finish().is_err());
    }
}
