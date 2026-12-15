//! Named SQL definitions used by macros. Execution requires separate approval.
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection, Row,
};
use std::{path::Path, time::Duration};

// Includes repeated references: each will be materialized in the approved snapshot.
const MAX_RESOLVED_QUERY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RegisteredQuery {
    pub name: String,
    pub sql: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
}

async fn open(path: &Path) -> Result<SqliteConnection, String> {
    let mut db = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .busy_timeout(Duration::from_secs(5)),
    )
    .await
    .map_err(|_| "Cannot open registered queries")?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS macro_query (name TEXT PRIMARY KEY, sql TEXT NOT NULL, connection_id TEXT)",
    )
    .execute(&mut db)
    .await
    .map_err(|_| "Cannot initialize registered queries")?;
    // Existing stores predate connection bindings. A competing opener may
    // migrate between the inspection and ALTER; recheck before failing.
    let columns = sqlx::query("PRAGMA table_info(macro_query)").fetch_all(&mut db).await
        .map_err(|_| "Cannot inspect registered queries")?;
    if !columns.iter().any(|row| row.try_get::<String, _>("name").is_ok_and(|n| n == "connection_id")) {
        if sqlx::query("ALTER TABLE macro_query ADD COLUMN connection_id TEXT").execute(&mut db).await.is_err() {
            let columns = sqlx::query("PRAGMA table_info(macro_query)").fetch_all(&mut db).await
                .map_err(|_| "Cannot migrate registered queries")?;
            if !columns.iter().any(|row| row.try_get::<String, _>("name").is_ok_and(|n| n == "connection_id")) {
                return Err("Cannot migrate registered queries".into());
            }
        }
    }
    Ok(db)
}

pub async fn save(path: &Path, name: &str, sql: &str) -> Result<(), String> {
    save_inner(path, name, sql, true, None).await
}

pub async fn create(path: &Path, name: &str, sql: &str) -> Result<(), String> {
    save_inner(path, name, sql, false, None).await
}

/// Create the SQL and its selected connection in one database operation.
pub async fn create_with_connection(path: &Path, name: &str, sql: &str, connection: Option<&str>) -> Result<(), String> {
    if connection.is_some_and(|id| id.is_empty() || id != id.trim() || id.len() > 512 || id.chars().any(char::is_control)) {
        return Err("Invalid registered query connection".into());
    }
    save_inner(path, name, sql, false, connection).await
}

/// Update only the query and binding snapshot the caller actually reviewed.
pub async fn set_connection_if_unchanged(
    path: &Path, name: &str, expected_sql: &str,
    expected_connection: Option<&str>, connection: Option<&str>,
) -> Result<(), String> {
    let valid = |id: &str| !id.is_empty() && id == id.trim()
        && id.len() <= 512 && !id.chars().any(char::is_control);
    if name.is_empty() || expected_sql.trim().is_empty()
        || expected_connection.is_some_and(|v| !valid(v))
        || connection.is_some_and(|v| !valid(v)) {
        return Err("Invalid registered query connection".into());
    }
    let mut db = open(path).await?;
    let result = sqlx::query("UPDATE macro_query SET connection_id=? WHERE name=? AND sql=? AND connection_id IS ?")
        .bind(connection).bind(name).bind(expected_sql).bind(expected_connection)
        .execute(&mut db).await.map_err(|_| "Cannot update registered query connection")?;
    if result.rows_affected() != 1 { return Err("Registered query or connection changed".into()); }
    Ok(())
}

/// Rename only the reviewed definition; a name collision must never overwrite.
pub async fn rename_if_unchanged(
    path: &Path,
    name: &str,
    expected: &str,
    new_name: &str,
) -> Result<(), String> {
    if new_name.trim().is_empty()
        || new_name != new_name.trim()
        || new_name.len() > 512
        || new_name.chars().any(char::is_control)
    {
        return Err("Invalid registered query".into());
    }
    let mut db = open(path).await?;
    let result=sqlx::query("UPDATE macro_query SET name=? WHERE name=? AND sql=? AND NOT EXISTS(SELECT 1 FROM macro_query WHERE name=?)")
        .bind(new_name).bind(name).bind(expected).bind(new_name).execute(&mut db).await.map_err(|_|"Cannot rename registered query")?;
    if result.rows_affected() != 1 {
        return Err("Registered query changed or name already exists".into());
    }
    Ok(())
}

/// Replace only the exact definition shown to the user.
pub async fn update_if_unchanged(
    path: &Path,
    name: &str,
    expected: &str,
    sql: &str,
) -> Result<(), String> {
    if name.trim().is_empty()
        || name != name.trim()
        || name.len() > 512
        || name.chars().any(char::is_control)
        || sql.trim().is_empty()
        || sql.len() > 256 * 1024
    {
        return Err("Invalid registered query".into());
    }
    let mut db = open(path).await?;
    let result = sqlx::query("UPDATE macro_query SET sql=? WHERE name=? AND sql=?")
        .bind(sql)
        .bind(name)
        .bind(expected)
        .execute(&mut db)
        .await
        .map_err(|_| "Cannot update registered query")?;
    if result.rows_affected() != 1 {
        return Err("Registered query changed".into());
    }
    Ok(())
}

/// Delete only the exact definition that was shown in the confirmation.
pub async fn delete_if_unchanged(path: &Path, name: &str, expected: &str) -> Result<(), String> {
    if name.trim().is_empty()
        || name != name.trim()
        || name.len() > 512
        || name.chars().any(char::is_control)
        || expected.trim().is_empty()
        || expected.len() > 256 * 1024
    {
        return Err("Invalid registered query".into());
    }
    let mut db = open(path).await?;
    let result = sqlx::query("DELETE FROM macro_query WHERE name=? AND sql=?")
        .bind(name)
        .bind(expected)
        .execute(&mut db)
        .await
        .map_err(|_| "Cannot delete registered query")?;
    if result.rows_affected() != 1 {
        return Err("Registered query changed".into());
    }
    Ok(())
}

/// UI mutations must compare the entire reviewed definition, including its
/// connection, so an intervening rebind cannot redirect or delete a query.
pub async fn update_if_unchanged_and_connection(path: &Path, name: &str, expected: &str, expected_connection: Option<&str>, sql: &str) -> Result<(), String> {
    if name.trim().is_empty() || name != name.trim() || name.len()>512 || name.chars().any(char::is_control)
        || expected.trim().is_empty() || expected.len()>256*1024 || sql.trim().is_empty() || sql.len()>256*1024 {
        return Err("Invalid registered query".into());
    }
    let mut db=open(path).await?;
    let result=sqlx::query("UPDATE macro_query SET sql=? WHERE name=? AND sql=? AND connection_id IS ?")
        .bind(sql).bind(name).bind(expected).bind(expected_connection).execute(&mut db).await.map_err(|_|"Cannot update registered query")?;
    if result.rows_affected()!=1 { return Err("Registered query or connection changed".into()); }
    Ok(())
}

pub async fn delete_if_unchanged_and_connection(path: &Path, name: &str, expected: &str, expected_connection: Option<&str>) -> Result<(), String> {
    if name.trim().is_empty() || name != name.trim() || name.len()>512 || name.chars().any(char::is_control)
        || expected.trim().is_empty() || expected.len()>256*1024 { return Err("Invalid registered query".into()); }
    let mut db=open(path).await?;
    let result=sqlx::query("DELETE FROM macro_query WHERE name=? AND sql=? AND connection_id IS ?")
        .bind(name).bind(expected).bind(expected_connection).execute(&mut db).await.map_err(|_|"Cannot delete registered query")?;
    if result.rows_affected()!=1 { return Err("Registered query or connection changed".into()); }
    Ok(())
}

pub async fn rename_if_unchanged_and_connection(path: &Path, name: &str, expected: &str, expected_connection: Option<&str>, new_name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name != name.trim() || name.len()>512 || name.chars().any(char::is_control)
        || expected.trim().is_empty() || expected.len()>256*1024 || new_name.trim().is_empty() || new_name != new_name.trim()
        || new_name.len()>512 || new_name.chars().any(char::is_control) { return Err("Invalid registered query".into()); }
    let mut db=open(path).await?;
    let result=sqlx::query("UPDATE macro_query SET name=? WHERE name=? AND sql=? AND connection_id IS ? AND NOT EXISTS(SELECT 1 FROM macro_query WHERE name=?)")
        .bind(new_name).bind(name).bind(expected).bind(expected_connection).bind(new_name).execute(&mut db).await.map_err(|_|"Cannot rename registered query")?;
    if result.rows_affected()!=1 { return Err("Registered query or connection changed or name already exists".into()); }
    Ok(())
}

async fn save_inner(path: &Path, name: &str, sql: &str, replace: bool, connection: Option<&str>) -> Result<(), String> {
    if name.trim().is_empty()
        || name != name.trim()
        || name.len() > 512
        || name.chars().any(char::is_control)
        || sql.trim().is_empty()
        || sql.len() > 256 * 1024
    {
        return Err("Invalid registered query".into());
    }
    let mut db = open(path).await?;
    let statement = if replace {
        "INSERT INTO macro_query(name, sql, connection_id) VALUES(?, ?, ?) ON CONFLICT(name) DO UPDATE SET sql=excluded.sql"
    } else {
        "INSERT INTO macro_query(name, sql, connection_id) VALUES(?, ?, ?) ON CONFLICT(name) DO NOTHING"
    };
    let result = sqlx::query(statement)
        .bind(name)
        .bind(sql)
        .bind(connection)
        .execute(&mut db)
        .await
        .map_err(|_| "Cannot save registered query")?;
    if result.rows_affected() != 1 {
        return Err("Registered query already exists".into());
    }
    Ok(())
}

pub async fn load(path: &Path, name: &str) -> Result<Option<RegisteredQuery>, String> {
    let mut db = open(path).await?;
    let row = sqlx::query("SELECT name, sql, connection_id FROM macro_query WHERE name=?")
        .bind(name)
        .fetch_optional(&mut db)
        .await
        .map_err(|_| "Cannot read registered query")?;
    row.map(|row| {
        Ok(RegisteredQuery {
            name: row
                .try_get("name")
                .map_err(|_| "Invalid registered query")?,
            sql: row.try_get("sql").map_err(|_| "Invalid registered query")?,
            connection_id: row.try_get("connection_id").map_err(|_| "Invalid registered query")?,
        })
    })
    .transpose()
    .map_err(str::to_owned)
}

pub async fn list(path: &Path) -> Result<Vec<RegisteredQuery>, String> {
    let mut db = open(path).await?;
    let rows = sqlx::query("SELECT name, sql, connection_id FROM macro_query ORDER BY name")
        .fetch_all(&mut db)
        .await
        .map_err(|_| "Cannot read registered queries")?;
    rows.into_iter()
        .map(|row| {
            Ok(RegisteredQuery {
                name: row
                    .try_get("name")
                    .map_err(|_| "Invalid registered query")?,
                sql: row.try_get("sql").map_err(|_| "Invalid registered query")?,
            connection_id: row.try_get("connection_id").map_err(|_| "Invalid registered query")?,
            })
        })
        .collect::<Result<Vec<_>, &str>>()
        .map_err(str::to_owned)
}

/// Resolve every name within a single SQLite snapshot, preserving script order.
/// Missing or malformed definitions fail the whole resolution.
pub async fn resolve(path: &Path, names: &[String]) -> Result<Vec<RegisteredQuery>, String> {
    if names.len() > 1000 {
        return Err("Invalid registered query list".into());
    }
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut db = open(path).await?;
    let mut tx = db
        .begin()
        .await
        .map_err(|_| "Cannot read registered queries")?;
    let mut resolved = Vec::with_capacity(names.len());
    let mut total_bytes = 0usize;
    for name in names {
        let row = sqlx::query("SELECT name, sql, connection_id FROM macro_query WHERE name=?")
            .bind(name)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read registered queries")?
            .ok_or("Registered query was not found")?;
        let query = RegisteredQuery {
            name: row
                .try_get("name")
                .map_err(|_| "Invalid registered query")?,
            sql: row.try_get("sql").map_err(|_| "Invalid registered query")?,
            connection_id: row.try_get("connection_id").map_err(|_| "Invalid registered query")?,
        };
        if query.name != *name || query.sql.trim().is_empty() || query.sql.len() > 256 * 1024 {
            return Err("Invalid registered query".into());
        }
        total_bytes = total_bytes
            .checked_add(query.name.len())
            .and_then(|n| n.checked_add(query.sql.len()))
            .ok_or("Registered queries exceed the macro size limit")?;
        if total_bytes > MAX_RESOLVED_QUERY_BYTES {
            return Err("Registered queries exceed the macro size limit".into());
        }
        resolved.push(query);
    }
    tx.commit()
        .await
        .map_err(|_| "Cannot read registered queries")?;
    Ok(resolved)
}

/// Inspect query names and their explicit connection IDs in one read snapshot.
/// This is advisory; execution independently resolves and authenticates them.
pub async fn inspect_references(path: &Path, names: &[String]) -> Result<(Vec<String>, Vec<(String,String)>), String> {
    if names.len() > 1000 { return Err("Invalid registered query list".into()); }
    let mut db = open(path).await?;
    let mut tx = db.begin().await.map_err(|_| "Cannot read registered queries")?;
    let mut missing = Vec::new();
    let mut bindings = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for name in names {
        if !seen.insert(name) { continue; }
        let row = sqlx::query("SELECT connection_id FROM macro_query WHERE name=?")
            .bind(name).fetch_optional(&mut *tx).await.map_err(|_| "Cannot read registered queries")?;
        match row {
            None => missing.push(name.clone()),
            Some(row) => {
                let id: Option<String> = row.try_get("connection_id").map_err(|_| "Invalid registered query")?;
                if let Some(id) = id { bindings.push((name.clone(), id)); }
            }
        }
    }
    tx.commit().await.map_err(|_| "Cannot read registered queries")?;
    Ok((missing, bindings))
}

/// Check references without materializing every registered SQL definition.
pub async fn missing_names(path: &Path, names: &[String]) -> Result<Vec<String>, String> {
    if names.len() > 1000 {
        return Err("Invalid registered query list".into());
    }
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut db = open(path).await?;
    let mut tx = db
        .begin()
        .await
        .map_err(|_| "Cannot read registered queries")?;
    let mut missing = Vec::new();
    for name in names {
        let exists: i64 =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM macro_query WHERE name=?)")
                .bind(name)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| "Cannot read registered queries")?;
        if exists == 0 {
            missing.push(name.clone());
        }
    }
    tx.commit()
        .await
        .map_err(|_| "Cannot read registered queries")?;
    Ok(missing)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn create_saves_connection_atomically_and_collision_preserves_original() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queries.db");
        super::create_with_connection(&path, "sales", "SELECT 1", Some("db-a")).await.unwrap();
        let query = super::load(&path, "sales").await.unwrap().unwrap();
        assert_eq!(query.connection_id.as_deref(), Some("db-a"));
        assert!(super::create_with_connection(&path, "sales", "SELECT 2", Some("db-b")).await.is_err());
        assert_eq!(super::load(&path, "sales").await.unwrap().unwrap(), query);
        assert!(super::create_with_connection(&path, "invalid", "SELECT 1", Some(" bad ")).await.is_err());
        assert!(super::load(&path, "invalid").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn reference_inspection_reports_unique_missing_names_and_bound_ids() {
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("queries.sqlite");
        create(&path,"a","SELECT 1").await.unwrap();create(&path,"b","SELECT 2").await.unwrap();
        set_connection_if_unchanged(&path,"b","SELECT 2",None,Some("db-b")).await.unwrap();
        let (missing,bindings)=inspect_references(&path,&["a".into(),"b".into(),"b".into(),"missing".into(),"missing".into()]).await.unwrap();
        assert_eq!(missing,vec!["missing"]);assert_eq!(bindings,vec![("b".into(),"db-b".into())]);
    }

    #[tokio::test]
    async fn concurrent_openers_migrate_the_same_legacy_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.sqlite");
        let mut old = SqliteConnection::connect_with(&SqliteConnectOptions::new()
            .filename(&path).create_if_missing(true)).await.unwrap();
        sqlx::query("CREATE TABLE macro_query (name TEXT PRIMARY KEY, sql TEXT NOT NULL)")
            .execute(&mut old).await.unwrap();
        sqlx::query("INSERT INTO macro_query VALUES('q','SELECT 1')").execute(&mut old).await.unwrap();
        drop(old);
        let (a,b,c,d) = tokio::join!(load(&path,"q"), load(&path,"q"), load(&path,"q"), load(&path,"q"));
        for result in [a,b,c,d] {
            let query = result.unwrap().unwrap();
            assert_eq!(query.sql,"SELECT 1");
            assert_eq!(query.connection_id,None);
        }
    }

    #[tokio::test]
    async fn legacy_store_migrates_and_binding_updates_are_guarded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.sqlite");
        let mut old = SqliteConnection::connect_with(&SqliteConnectOptions::new()
            .filename(&path).create_if_missing(true)).await.unwrap();
        sqlx::query("CREATE TABLE macro_query (name TEXT PRIMARY KEY, sql TEXT NOT NULL)")
            .execute(&mut old).await.unwrap();
        sqlx::query("INSERT INTO macro_query VALUES('q','SELECT 1')").execute(&mut old).await.unwrap();
        drop(old);
        assert_eq!(load(&path,"q").await.unwrap().unwrap().connection_id, None);
        assert!(set_connection_if_unchanged(&path,"q","SELECT 2",None,Some("db-a")).await.is_err());
        set_connection_if_unchanged(&path,"q","SELECT 1",None,Some("db-a")).await.unwrap();
        assert!(set_connection_if_unchanged(&path,"q","SELECT 1",None,Some("db-b")).await.is_err());
        assert_eq!(resolve(&path,&["q".into()]).await.unwrap()[0].connection_id.as_deref(),Some("db-a"));
        rename_if_unchanged(&path,"q","SELECT 1","renamed").await.unwrap();
        assert_eq!(list(&path).await.unwrap()[0].connection_id.as_deref(),Some("db-a"));
        set_connection_if_unchanged(&path,"renamed","SELECT 1",Some("db-a"),None).await.unwrap();
        assert_eq!(load(&path,"renamed").await.unwrap().unwrap().connection_id,None);
    }

    #[tokio::test]
    async fn stale_binding_prevents_query_update_rename_and_delete() {
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("queries.sqlite");
        create_with_connection(&path,"q","SELECT 1",Some("db-a")).await.unwrap();
        set_connection_if_unchanged(&path,"q","SELECT 1",Some("db-a"),Some("db-b")).await.unwrap();
        assert!(update_if_unchanged_and_connection(&path,"q","SELECT 1",Some("db-a"),"SELECT 2").await.is_err());
        assert!(rename_if_unchanged_and_connection(&path,"q","SELECT 1",Some("db-a"),"new").await.is_err());
        assert!(delete_if_unchanged_and_connection(&path,"q","SELECT 1",Some("db-a")).await.is_err());
        let current=load(&path,"q").await.unwrap().unwrap();
        assert_eq!(current.connection_id.as_deref(),Some("db-b"));assert_eq!(current.sql,"SELECT 1");
        update_if_unchanged_and_connection(&path,"q","SELECT 1",Some("db-b"),"SELECT 2").await.unwrap();
        rename_if_unchanged_and_connection(&path,"q","SELECT 2",Some("db-b"),"new").await.unwrap();
        delete_if_unchanged_and_connection(&path,"new","SELECT 2",Some("db-b")).await.unwrap();
        assert!(load(&path,"new").await.unwrap().is_none());
        create(&path,"legacy","SELECT 1").await.unwrap();
        update_if_unchanged_and_connection(&path,"legacy","SELECT 1",None,"SELECT 2").await.unwrap();
        rename_if_unchanged_and_connection(&path,"legacy","SELECT 2",None,"legacy-renamed").await.unwrap();
        delete_if_unchanged_and_connection(&path,"legacy-renamed","SELECT 2",None).await.unwrap();
        assert!(load(&path,"legacy-renamed").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn simultaneous_rebind_and_edit_cannot_both_apply_to_stale_snapshot() {
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("queries.sqlite");
        for index in 0..12 {
            let name=format!("query-{index}");
            create_with_connection(&path,&name,"SELECT 1",Some("db-a")).await.unwrap();
            let (rebind,edit)=tokio::join!(
                set_connection_if_unchanged(&path,&name,"SELECT 1",Some("db-a"),Some("db-b")),
                update_if_unchanged_and_connection(&path,&name,"SELECT 1",Some("db-a"),"SELECT 2")
            );
            assert_ne!(rebind.is_ok(),edit.is_ok(),"exactly one reviewed change must succeed");
            let current=load(&path,&name).await.unwrap().unwrap();
            if rebind.is_ok() { assert_eq!((current.sql.as_str(),current.connection_id.as_deref()),("SELECT 1",Some("db-b"))); }
            else { assert_eq!((current.sql.as_str(),current.connection_id.as_deref()),("SELECT 2",Some("db-a"))); }
        }
    }
    #[tokio::test]
    async fn rename_preserves_sql_and_rejects_conflicts_and_stale_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queries.sqlite");
        create(&path, "Old", "SELECT 1").await.unwrap();
        create(&path, "Taken", "SELECT 2").await.unwrap();
        assert!(rename_if_unchanged(&path, "Old", "stale", "New")
            .await
            .is_err());
        assert!(rename_if_unchanged(&path, "Old", "SELECT 1", "Taken")
            .await
            .is_err());
        assert!(rename_if_unchanged(&path, "Old", "SELECT 1", " ")
            .await
            .is_err());
        rename_if_unchanged(&path, "Old", "SELECT 1", "新しい名前")
            .await
            .unwrap();
        assert!(load(&path, "Old").await.unwrap().is_none());
        assert_eq!(
            load(&path, "新しい名前").await.unwrap().unwrap().sql,
            "SELECT 1"
        );
        assert_eq!(load(&path, "Taken").await.unwrap().unwrap().sql, "SELECT 2");
        assert!(resolve(&path, &["Old".into()]).await.is_err());
        assert!(rename_if_unchanged(&path, "Old", "SELECT 1", "Again")
            .await
            .is_err());
    }
    #[tokio::test]
    async fn names_and_sql_survive_reopen_and_invalid_edits_do_not_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queries.sqlite");
        save(&path, "在庫", "SELECT 1").await.unwrap();
        assert!(create(&path, "在庫", "SELECT 3").await.is_err());
        assert!(save(&path, "在庫", " ").await.is_err());
        assert_eq!(load(&path, "在庫").await.unwrap().unwrap().sql, "SELECT 1");
        assert!(update_if_unchanged(&path, "在庫", "old", "SELECT 9")
            .await
            .is_err());
        update_if_unchanged(&path, "在庫", "SELECT 1", "SELECT 7")
            .await
            .unwrap();
        assert!(update_if_unchanged(&path, "在庫", "SELECT 1", "SELECT 8")
            .await
            .is_err());
        assert_eq!(load(&path, "在庫").await.unwrap().unwrap().sql, "SELECT 7");
        save(&path, "在庫", "SELECT 2").await.unwrap();
        assert_eq!(list(&path).await.unwrap()[0].sql, "SELECT 2");
        assert!(load(&path, "存在しない").await.unwrap().is_none());
        let ordered = resolve(&path, &["在庫".into(), "在庫".into()])
            .await
            .unwrap();
        assert_eq!(ordered.len(), 2);
        assert!(resolve(&path, &["在庫".into(), "存在しない".into()])
            .await
            .is_err());
        assert!(delete_if_unchanged(&path, "在庫", "SELECT 7")
            .await
            .is_err());
        assert_eq!(load(&path, "在庫").await.unwrap().unwrap().sql, "SELECT 2");
        delete_if_unchanged(&path, "在庫", "SELECT 2")
            .await
            .unwrap();
        assert!(load(&path, "在庫").await.unwrap().is_none());
        assert!(delete_if_unchanged(&path, "在庫", "SELECT 2")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn repeated_queries_obey_snapshot_byte_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queries.sqlite");
        let sql = format!("SELECT {}", " ".repeat(256 * 1024 - 7));
        create(&path, "q", &sql).await.unwrap();
        assert_eq!(
            resolve(&path, &vec!["q".into(); 63]).await.unwrap().len(),
            63
        );
        assert_eq!(
            resolve(&path, &vec!["q".into(); 64]).await.unwrap_err(),
            "Registered queries exceed the macro size limit"
        );
        assert_eq!(
            missing_names(&path, &["q".into(), "missing".into()])
                .await
                .unwrap(),
            vec!["missing"]
        );
    }
}
