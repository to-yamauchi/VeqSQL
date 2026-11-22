use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection, Row,
};
use std::path::Path;

async fn open(path: &Path) -> Result<SqliteConnection, String> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true);
    let mut db = SqliteConnection::connect_with(&options)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query("CREATE TABLE IF NOT EXISTS workspace (id INTEGER PRIMARY KEY CHECK(id=1), snapshot TEXT NOT NULL)")
        .execute(&mut db).await.map_err(|e| e.to_string())?;
    Ok(db)
}

pub async fn load(path: &Path) -> Result<Option<String>, String> {
    let mut db = open(path).await?;
    let row = sqlx::query("SELECT snapshot FROM workspace WHERE id=1")
        .fetch_optional(&mut db)
        .await
        .map_err(|e| e.to_string())?;
    Ok(row.map(|r| r.get(0)))
}

pub async fn save(path: &Path, snapshot: &str) -> Result<(), String> {
    // The single-row update is atomic; do not replace a valid snapshot on invalid input.
    let _: serde_json::Value = serde_json::from_str(snapshot).map_err(|e| e.to_string())?;
    let mut db = open(path).await?;
    sqlx::query("INSERT INTO workspace(id,snapshot) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET snapshot=excluded.snapshot")
        .bind(snapshot).execute(&mut db).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn snapshot_survives_reopen_and_bad_json_cannot_replace_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.db");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            super::save(
                &path,
                r#"{"open":[{"sql":"SELECT 1"}],"closed":[{"sql":"SELECT 2"}]}"#,
            )
            .await
            .unwrap();
            assert!(super::save(&path, "bad").await.is_err());
            assert!(super::load(&path)
                .await
                .unwrap()
                .unwrap()
                .contains("SELECT 2"));
        });
    }
}
