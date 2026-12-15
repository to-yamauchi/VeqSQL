//! User-selected macro file links. These links never constitute approval.
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection,
};
use std::{path::Path, time::Duration};

async fn open(path: &Path) -> Result<SqliteConnection, String> {
    let mut db = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .busy_timeout(Duration::from_secs(5)),
    )
    .await
    .map_err(|_| "Cannot open macro links")?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_link (path TEXT PRIMARY KEY NOT NULL)")
        .execute(&mut db)
        .await
        .map_err(|_| "Cannot initialize macro links")?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_link_label (path TEXT PRIMARY KEY NOT NULL, label TEXT NOT NULL)")
        .execute(&mut db).await.map_err(|_|"Cannot initialize macro links")?;
    Ok(db)
}
pub async fn labels(store: &Path) -> Result<Vec<(String, String)>, String> {
    let mut db = open(store).await?;
    sqlx::query_as("SELECT path,label FROM macro_link_label ORDER BY path LIMIT 10001")
        .fetch_all(&mut db)
        .await
        .map_err(|_| "Cannot read macro links".into())
}
pub async fn rename(
    store: &Path,
    file: &Path,
    expected: Option<&str>,
    label: &str,
) -> Result<(), String> {
    let path = file.to_str().ok_or("Invalid macro path")?;
    if !file.is_absolute()
        || label.trim().is_empty()
        || label != label.trim()
        || label.len() > 512
        || label.chars().any(char::is_control)
    {
        return Err("Invalid macro name".into());
    }
    let mut db = open(store).await?;
    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "Cannot update macro link")?;
    let old: Option<String> = sqlx::query_scalar("SELECT label FROM macro_link_label WHERE path=?")
        .bind(path)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| "Cannot read macro links")?;
    if old.as_deref() != expected {
        return Err("Macro link changed".into());
    }
    sqlx::query("INSERT INTO macro_link(path) VALUES(?) ON CONFLICT(path) DO NOTHING")
        .bind(path)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot update macro link")?;
    sqlx::query("INSERT INTO macro_link_label(path,label) VALUES(?,?) ON CONFLICT(path) DO UPDATE SET label=excluded.label")
        .bind(path).bind(label).execute(&mut *tx).await.map_err(|_|"Cannot update macro link")?;
    tx.commit()
        .await
        .map_err(|_| "Cannot update macro link".into())
}
pub async fn remember(store: &Path, file: &Path) -> Result<(), String> {
    let path = file.to_str().ok_or("Invalid macro path")?;
    if !file.is_absolute() || path.len() > 32768 || path.chars().any(char::is_control) {
        return Err("Invalid macro path".into());
    }
    let mut db = open(store).await?;
    sqlx::query("INSERT INTO macro_link(path) VALUES(?) ON CONFLICT(path) DO NOTHING")
        .bind(path)
        .execute(&mut db)
        .await
        .map_err(|_| "Cannot save macro link")?;
    Ok(())
}
pub async fn list(store: &Path) -> Result<Vec<String>, String> {
    let mut db = open(store).await?;
    let links: Vec<String> =
        sqlx::query_scalar("SELECT path FROM macro_link ORDER BY path LIMIT 10001")
            .fetch_all(&mut db)
            .await
            .map_err(|_| "Cannot read macro links")?;
    if links.len() > 10000 {
        return Err("Too many macro files".into());
    }
    Ok(links)
}
pub async fn contains(store: &Path, file: &Path) -> Result<bool, String> {
    let path = file.to_str().ok_or("Invalid macro path")?;
    let mut db = open(store).await?;
    let found: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM macro_link WHERE path=?)")
        .bind(path)
        .fetch_one(&mut db)
        .await
        .map_err(|_| "Cannot read macro links")?;
    Ok(found != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn display_name_survives_reopen_without_changing_file_and_rejects_stale_edits() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("links.sqlite");
        let file = dir.path().join("macro.vqm");
        std::fs::write(&file, b"macro original contents").unwrap();
        remember(&store, &file).await.unwrap();
        rename(&store, &file, None, "表示名").await.unwrap();
        assert_eq!(labels(&store).await.unwrap()[0].1, "表示名");
        assert_eq!(std::fs::read(&file).unwrap(), b"macro original contents");
        assert!(rename(&store, &file, None, "stale").await.is_err());
        assert!(rename(&store, &file, Some("表示名"), " ").await.is_err());
        rename(&store, &file, Some("表示名"), "新表示名")
            .await
            .unwrap();
        assert_eq!(labels(&store).await.unwrap()[0].1, "新表示名");
        assert!(contains(&store, &file).await.unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), b"macro original contents");
    }
    #[tokio::test]
    async fn links_survive_reopen_and_missing_files_are_retained() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("links.sqlite");
        let file = dir.path().join("missing.vqm");
        remember(&store, &file).await.unwrap();
        remember(&store, &file).await.unwrap();
        assert_eq!(
            list(&store).await.unwrap(),
            vec![file.to_str().unwrap().to_owned()]
        );
        assert!(contains(&store, &file).await.unwrap());
        assert!(!file.is_file());
        assert!(!contains(&store, &dir.path().join("other.vqm"))
            .await
            .unwrap());
        assert!(remember(&store, Path::new("relative.vqm")).await.is_err());
    }
}
