//! Versioned local workspace backup. Includes only the three application-owned stores.
use crate::{config, workspace, DbKind};
use sha2::{Digest, Sha256};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection,
};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::Path,
    time::Duration,
};

const MAGIC: &[u8] = b"VEQSQL-BACKUP\x01";
const NAMES: [&str; 3] = ["connections.json", "workspace.db", "saved-results.sqlite3"];
const LIMITS: [u64; 3] = [16 * 1024 * 1024, 256 * 1024 * 1024, 16 * 1024 * 1024 * 1024];
pub const EXTENSION: &str = "veqbackup";
pub const PENDING: &str = "restore-pending.veqbackup";
const RECOVERY: &str = "restore-in-progress.veqbackup";

fn invalid() -> String {
    "VeqSQLのバックアップが破損しているか、未対応の形式です".into()
}
fn storage(error: io::Error) -> String {
    format!(
        "バックアップのファイル操作に失敗しました ({:?})",
        error.kind()
    )
}

async fn database(path: &Path, read_only: bool) -> Result<SqliteConnection, String> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(read_only)
        .create_if_missing(!read_only)
        .busy_timeout(Duration::from_secs(3))
        .pragma("trusted_schema", "OFF");
    SqliteConnection::connect_with(&options)
        .await
        .map_err(|_| invalid())
}

fn checked_configs(path: &Path) -> Result<Vec<config::ConnConfig>, String> {
    let configs = config::load_configs(path).map_err(|_| invalid())?;
    let mut ids = HashSet::new();
    if configs.iter().any(|item| {
        item.id.is_empty()
            || item.id == "__veqsql_saved_results"
            || !ids.insert(&item.id)
            || (item.kind == DbKind::Odbc
                && config::odbc_attributes(&item.odbc_conn_str)
                    .iter()
                    .any(|(key, _)| {
                        key.eq_ignore_ascii_case("pwd") || key.eq_ignore_ascii_case("password")
                    }))
    }) {
        return Err(invalid());
    }
    Ok(configs)
}

async fn snapshot(dir: &Path, work: &Path) -> Result<(), String> {
    let configs = checked_configs(&dir.join(NAMES[0]))?;
    config::save_configs(&work.join(NAMES[0]), &configs).map_err(|_| invalid())?;
    for name in &NAMES[1..] {
        let target = work.join(name);
        let source = dir.join(name);
        match source.try_exists().map_err(storage)? {
            true => {
                let mut db = database(&source, true).await?;
                sqlx::query("VACUUM INTO ?")
                    .bind(target.to_str().ok_or_else(invalid)?)
                    .execute(&mut db)
                    .await
                    .map_err(|_| "SQLiteのスナップショットを作成できませんでした".to_string())?;
                db.close().await.map_err(|_| invalid())?;
            }
            false if name == &NAMES[1] => {
                workspace::save(&target, "{}").await?;
            }
            false => {
                let mut db = database(&target, false).await?;
                sqlx::query("VACUUM")
                    .execute(&mut db)
                    .await
                    .map_err(|_| invalid())?;
                db.close().await.map_err(|_| invalid())?;
            }
        }
    }
    Ok(())
}

fn copy_hash(from: &mut impl Read, to: &mut impl Write, size: u64) -> Result<[u8; 32], String> {
    let mut buffer = [0; 8192];
    let mut left = size;
    let mut hash = Sha256::new();
    while left != 0 {
        let chunk = left.min(buffer.len() as u64) as usize;
        from.read_exact(&mut buffer[..chunk]).map_err(storage)?;
        to.write_all(&buffer[..chunk]).map_err(storage)?;
        hash.update(&buffer[..chunk]);
        left -= chunk as u64;
    }
    Ok(hash.finalize().into())
}

fn pack(work: &Path, path: &Path, overwrite: bool) -> Result<(), String> {
    let parent = path.parent().ok_or_else(invalid)?;
    let mut out = tempfile::NamedTempFile::new_in(parent).map_err(storage)?;
    out.write_all(MAGIC).map_err(storage)?;
    for (name, limit) in NAMES.into_iter().zip(LIMITS) {
        let mut input = File::open(work.join(name)).map_err(storage)?;
        let size = input.metadata().map_err(storage)?.len();
        if size == 0 || size > limit {
            return Err(invalid());
        }
        out.write_all(&size.to_le_bytes()).map_err(storage)?;
        let hash = copy_hash(&mut input, &mut out, size)?;
        out.write_all(&hash).map_err(storage)?;
    }
    out.as_file().sync_all().map_err(storage)?;
    if overwrite {
        out.persist(path)
    } else {
        out.persist_noclobber(path)
    }
    .map_err(|error| storage(error.error))?;
    Ok(())
}

fn unpack(path: &Path, work: &Path) -> Result<(), String> {
    let mut input = File::open(path).map_err(storage)?;
    let size = input.metadata().map_err(storage)?.len();
    let mut magic = [0; MAGIC.len()];
    input.read_exact(&mut magic).map_err(|_| invalid())?;
    if magic != MAGIC {
        return Err(invalid());
    }
    for (name, limit) in NAMES.into_iter().zip(LIMITS) {
        let mut length = [0; 8];
        input.read_exact(&mut length).map_err(|_| invalid())?;
        let length = u64::from_le_bytes(length);
        if length == 0
            || length > limit
            || length + 32 > size.saturating_sub(input.stream_position().map_err(storage)?)
        {
            return Err(invalid());
        }
        let mut output = File::create(work.join(name)).map_err(storage)?;
        let hash = copy_hash(&mut input, &mut output, length)?;
        let mut expected = [0; 32];
        input.read_exact(&mut expected).map_err(|_| invalid())?;
        if hash != expected {
            return Err(invalid());
        }
    }
    if input.stream_position().map_err(storage)? != size {
        return Err(invalid());
    }
    Ok(())
}

async fn verify(work: &Path) -> Result<(), String> {
    checked_configs(&work.join(NAMES[0]))?;
    for name in &NAMES[1..] {
        let mut db = database(&work.join(name), true).await?;
        let checks: Vec<String> = sqlx::query_scalar("PRAGMA quick_check")
            .fetch_all(&mut db)
            .await
            .map_err(|_| invalid())?;
        let unsupported: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM sqlite_schema WHERE type NOT IN ('table','index') OR upper(sql) LIKE 'CREATE VIRTUAL TABLE%'",
        ).fetch_one(&mut db).await.map_err(|_| invalid())?;
        if checks.as_slice() != ["ok"] || unsupported != 0 {
            return Err(invalid());
        }
        if name == &NAMES[1] {
            let value: Option<String> =
                sqlx::query_scalar("SELECT snapshot FROM workspace WHERE id=1")
                    .fetch_optional(&mut db)
                    .await
                    .map_err(|_| invalid())?;
            if let Some(value) = value {
                let value: serde_json::Value =
                    serde_json::from_str(&value).map_err(|_| invalid())?;
                if !value.is_object() {
                    return Err(invalid());
                }
            }
        }
        db.close().await.map_err(|_| invalid())?;
    }
    Ok(())
}

pub async fn export(dir: &Path, dest: &Path, overwrite: bool) -> Result<(), String> {
    if !dest
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(EXTENSION))
    {
        return Err("保存先の拡張子は .veqbackup にしてください".into());
    }
    for name in [PENDING, RECOVERY] {
        if dest
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
        {
            return Err("アプリの復元用ファイルには上書きできません".into());
        }
    }
    let work = tempfile::tempdir_in(dir).map_err(storage)?;
    snapshot(dir, work.path()).await?;
    pack(work.path(), dest, overwrite)
}

pub async fn stage_restore(dir: &Path, source: &Path) -> Result<(), String> {
    let pending = dir.join(PENDING);
    if pending.try_exists().map_err(storage)? {
        return Err("次回起動時に行う復元がすでに予約されています".into());
    }
    let work = tempfile::tempdir_in(dir).map_err(storage)?;
    unpack(source, work.path())?;
    verify(work.path()).await?;
    // Restored connection definitions must not reuse credentials belonging to old connection IDs.
    let path = work.path().join(NAMES[0]);
    let mut connections = checked_configs(&path)?;
    let nonce = tempfile::Builder::new()
        .prefix("restored-")
        .rand_bytes(24)
        .tempdir_in(work.path())
        .map_err(storage)?;
    let prefix = nonce
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(invalid)?;
    let mut mapping = HashMap::new();
    for (index, connection) in connections.iter_mut().enumerate() {
        let id = format!("{prefix}-{index}");
        mapping.insert(std::mem::replace(&mut connection.id, id.clone()), id);
    }
    config::save_configs(&path, &connections).map_err(|_| invalid())?;
    let path = work.path().join(NAMES[1]);
    if let Some(raw) = workspace::load(&path).await? {
        let mut snapshot: serde_json::Value = serde_json::from_str(&raw).map_err(|_| invalid())?;
        for key in ["open", "closed"] {
            if let Some(tabs) = snapshot
                .get_mut(key)
                .and_then(serde_json::Value::as_array_mut)
            {
                for tab in tabs {
                    let Some(tab) = tab.as_object_mut() else {
                        return Err(invalid());
                    };
                    let replacement = tab
                        .get("conn")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|id| mapping.get(id));
                    if let Some(id) = replacement {
                        tab.insert("conn".into(), serde_json::Value::String(id.clone()));
                        tab.remove("previewKey");
                    }
                }
            }
        }
        if let Some(assignments) = snapshot.get_mut("connectionFolderAssignments") {
            let assignments = assignments.as_object_mut().ok_or_else(invalid)?;
            let old = std::mem::take(assignments);
            for (old_id, folder) in old {
                if !folder.is_string() {
                    return Err(invalid());
                }
                if let Some(new_id) = mapping.get(&old_id) {
                    assignments.insert(new_id.clone(), folder);
                }
            }
        }
        if let Some(colors) = snapshot.get_mut("connectionColors") {
            let colors = colors.as_object_mut().ok_or_else(invalid)?;
            if let Some(assignments) = colors.get_mut("assignments") {
                let assignments = assignments.as_object_mut().ok_or_else(invalid)?;
                let old = std::mem::take(assignments);
                for (old_id, entry) in old {
                    if let Some(new_id) = mapping.get(&old_id) {
                        assignments.insert(new_id.clone(), entry);
                    }
                }
            }
        }
        workspace::save(&path, &snapshot.to_string()).await?;
    }
    // Repack the verified files so a later change to the chosen archive cannot change the restore.
    pack(work.path(), &pending, false)
}

pub async fn restore_pending(dir: &Path) -> Result<(), String> {
    let pending = dir.join(PENDING);
    let recovery = dir.join(RECOVERY);
    if pending.try_exists().map_err(storage)? {
        let work = tempfile::tempdir_in(dir).map_err(storage)?;
        unpack(&pending, work.path())?;
        verify(work.path()).await?;
        if !recovery.try_exists().map_err(storage)? {
            let original = tempfile::tempdir_in(dir).map_err(storage)?;
            snapshot(dir, original.path()).await?;
            pack(original.path(), &recovery, false)?;
        }
        // The last SQLite connection closed before restore. Never attach an old WAL to a restored DB.
        for name in &NAMES[1..] {
            let wal = dir.join(format!("{name}-wal"));
            if wal.try_exists().map_err(storage)? && fs::metadata(&wal).map_err(storage)?.len() != 0
            {
                let mut db = database(&dir.join(name), false).await?;
                let status: (i64, i64, i64) = sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)")
                    .fetch_one(&mut db)
                    .await
                    .map_err(|_| invalid())?;
                db.close().await.map_err(|_| invalid())?;
                if status.0 != 0
                    || (wal.try_exists().map_err(storage)?
                        && fs::metadata(wal).map_err(storage)?.len() != 0)
                {
                    return Err("以前のSQLite書き込みが残っているため復元できません".into());
                }
            }
        }
        for name in NAMES {
            let mut input = File::open(work.path().join(name)).map_err(storage)?;
            let mut dest = tempfile::NamedTempFile::new_in(dir).map_err(storage)?;
            io::copy(&mut input, &mut dest).map_err(storage)?;
            dest.as_file().sync_all().map_err(storage)?;
            dest.persist(dir.join(name))
                .map_err(|error| storage(error.error))?;
        }
        fs::remove_file(pending).map_err(storage)?;
    }
    if recovery.try_exists().map_err(storage)? {
        let timestamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%f");
        fs::rename(
            recovery,
            dir.join(format!("before-restore-{timestamp}.{EXTENSION}")),
        )
        .map_err(storage)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{saved_results, QueryResult, Value};

    #[test]
    fn round_trip_relinks_tabs_and_keeps_pre_restore_data() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let source = tempfile::tempdir().unwrap();
            let dest = tempfile::tempdir().unwrap();
            let archive = source.path().join("sample.veqbackup");
            let connection: config::ConnConfig = serde_json::from_value(serde_json::json!({
                "id": "source", "name": "Lab", "kind": "sqlite", "database": "lab.db",
            })).unwrap();
            config::save_configs(&source.path().join(NAMES[0]), &[connection]).unwrap();
            workspace::save(&source.path().join(NAMES[1]),
                r##"{"version":1,"open":[{"conn":"source","sql":"SELECT 42"}],"closed":[{"conn":"source"}],"connectionFolders":[{"id":"f1","name":"Production","open":true}],"connectionFolderAssignments":{"source":"f1","missing":"f1"},"connectionColors":{"palette":{"production":"#123456"},"assignments":{"source":{"category":"production"},"missing":{"category":"custom","color":"#ffffff"}}}}"##).await.unwrap();
            #[cfg(feature="pro-macros")]
            workspace::set_macro_timezone(&source.path().join(NAMES[1]),"Asia/Tokyo").await.unwrap();
            #[cfg(feature="pro-macros")]
            {
                crate::macro_queries::create(&source.path().join("macro-queries.sqlite3"),"source query","SELECT 1").await.unwrap();
                crate::macro_queries::create(&dest.path().join("macro-queries.sqlite3"),"existing query","SELECT 2").await.unwrap();
            }
            saved_results::save_with_sql(&source.path().join(NAMES[2]), "saved", &QueryResult {
                columns: vec!["id".into()], rows: vec![vec![Value::Int(42)]], ..Default::default()
            }, Some("SELECT 42")).await.unwrap();
            workspace::save(&dest.path().join(NAMES[1]), r#"{"old":true}"#).await.unwrap();
            export(source.path(), &archive, false).await.unwrap();
            stage_restore(dest.path(), &archive).await.unwrap();
            assert!(workspace::load(&dest.path().join(NAMES[1])).await.unwrap().unwrap().contains("old"));
            restore_pending(dest.path()).await.unwrap();
            let connections = checked_configs(&dest.path().join(NAMES[0])).unwrap();
            assert_eq!(connections[0].name, "Lab");
            assert_ne!(connections[0].id, "source");
            let raw = workspace::load(&dest.path().join(NAMES[1])).await.unwrap().unwrap();
            #[cfg(feature="pro-macros")]
            assert_eq!(workspace::macro_timezone(&dest.path().join(NAMES[1])).await.unwrap(),"Asia/Tokyo");
            #[cfg(feature="pro-macros")]
            {
                let queries=dest.path().join("macro-queries.sqlite3");
                assert_eq!(crate::macro_queries::load(&queries,"existing query").await.unwrap().unwrap().sql,"SELECT 2");
                assert!(crate::macro_queries::load(&queries,"source query").await.unwrap().is_none());
            }
            let workspace: serde_json::Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(workspace["open"][0]["conn"], connections[0].id);
            assert_eq!(workspace["closed"][0]["conn"], connections[0].id);
            assert_eq!(workspace["open"][0]["sql"], "SELECT 42");
            assert_eq!(workspace["connectionFolders"][0]["name"], "Production");
            assert_eq!(workspace["connectionFolderAssignments"][&connections[0].id], "f1");
            assert!(workspace["connectionFolderAssignments"].get("source").is_none());
            assert!(workspace["connectionFolderAssignments"].get("missing").is_none());
            assert_eq!(workspace["connectionColors"]["palette"]["production"], "#123456");
            assert_eq!(workspace["connectionColors"]["assignments"][&connections[0].id]["category"], "production");
            assert!(workspace["connectionColors"]["assignments"].get("source").is_none());
            assert!(workspace["connectionColors"]["assignments"].get("missing").is_none());
            let info = saved_results::info(&dest.path().join(NAMES[2]), "saved").await.unwrap().unwrap();
            assert_eq!(info.sql.as_deref(), Some("SELECT 42"));
            let preserved = fs::read_dir(dest.path()).unwrap().map(|entry| entry.unwrap().path())
                .find(|file| file.file_name().unwrap().to_string_lossy().starts_with("before-restore-")).unwrap();
            let prior = tempfile::tempdir().unwrap();
            unpack(&preserved, prior.path()).unwrap();
            assert!(workspace::load(&prior.path().join(NAMES[1])).await.unwrap().unwrap().contains("old"));
            let mut bytes = fs::read(&archive).unwrap();
            *bytes.last_mut().unwrap() ^= 1;
            fs::write(&archive, bytes).unwrap();
            assert!(stage_restore(dest.path(), &archive).await.is_err());
            assert!(!dest.path().join(PENDING).exists());
        });
    }
}
