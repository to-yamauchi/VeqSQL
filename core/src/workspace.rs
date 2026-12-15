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

/// Store the macro clock separately from the editor snapshot so a UI save
/// cannot accidentally reset or overwrite it. Invalid values fail closed.
#[cfg(feature = "pro-macros")]
async fn open_macro_settings(path: &Path) -> Result<SqliteConnection, String> {
    let mut db = open(path).await?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_settings (id INTEGER PRIMARY KEY CHECK(id=1), timezone TEXT NOT NULL)")
        .execute(&mut db).await.map_err(|_|"Cannot open macro settings")?;
    Ok(db)
}

#[cfg(feature = "pro-macros")]
pub async fn macro_timezone(path: &Path) -> Result<String, String> {
    let mut db = open_macro_settings(path).await?;
    let zone: Option<String> = sqlx::query_scalar("SELECT timezone FROM macro_settings WHERE id=1")
        .fetch_optional(&mut db)
        .await
        .map_err(|_| "Cannot read macro settings")?;
    let zone = zone.unwrap_or_else(|| "UTC".into());
    crate::macro_clock::at(&zone, chrono::DateTime::UNIX_EPOCH).map_err(str::to_owned)?;
    Ok(zone)
}

#[cfg(feature = "pro-macros")]
pub async fn set_macro_timezone(path: &Path, zone: &str) -> Result<(), String> {
    crate::macro_clock::at(zone, chrono::DateTime::UNIX_EPOCH).map_err(str::to_owned)?;
    let mut db = open_macro_settings(path).await?;
    sqlx::query("INSERT INTO macro_settings(id,timezone) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET timezone=excluded.timezone")
        .bind(zone).execute(&mut db).await.map_err(|_|"Cannot save macro settings")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "pro-macros")]
    #[tokio::test]
    async fn macro_timezone_survives_workspace_saves_and_rejects_invalid_values() {
        use sqlx::{sqlite::SqliteConnectOptions, Connection};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.db");
        assert_eq!(super::macro_timezone(&path).await.unwrap(), "UTC");
        super::set_macro_timezone(&path, "Asia/Tokyo")
            .await
            .unwrap();
        super::save(&path, r#"{"open":[]}"#).await.unwrap();
        assert_eq!(super::macro_timezone(&path).await.unwrap(), "Asia/Tokyo");
        assert!(super::set_macro_timezone(&path, "Not/AZone").await.is_err());
        assert_eq!(super::macro_timezone(&path).await.unwrap(), "Asia/Tokyo");
        let mut db =
            sqlx::SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&path))
                .await
                .unwrap();
        sqlx::query("UPDATE macro_settings SET timezone='bad' WHERE id=1")
            .execute(&mut db)
            .await
            .unwrap();
        assert!(super::macro_timezone(&path).await.is_err());
    }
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
