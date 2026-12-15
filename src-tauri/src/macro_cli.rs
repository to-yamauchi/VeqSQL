//! Headless execution uses the same approval, locking and history path as the UI.
use std::{path::Path, sync::atomic::AtomicBool};

pub(super) async fn run(profile: &Path, name: &str) -> Result<(), &'static str> {
    run_with_key(profile, name, |registry| {
        safesql_core::macro_key::load(registry).map_err(|_| "Macro approval key is unavailable")
    })
    .await
}

async fn run_with_key(
    profile: &Path,
    name: &str,
    key_loader: impl FnOnce(&Path) -> Result<[u8; 32], &'static str>,
) -> Result<(), &'static str> {
    if !profile.is_absolute() || name.is_empty() || name.chars().count() > 256 {
        return Err("Invalid macro name or profile");
    }
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(profile.join("profile.lock"))
        .map_err(|_| "Profile is unavailable")?;
    lock.try_lock_shared().map_err(|_| "Profile is busy")?;
    if profile.join(safesql_core::profile_backup::PENDING).exists()
        || profile.join("restore-in-progress.veqbackup").exists()
    {
        return Err("Profile restoration is pending");
    }
    let registry = profile.join("macro-registry.sqlite3");
    if !registry.is_file() {
        return Err("Macro is not approved");
    }
    let entry = safesql_core::macro_registry::load(&registry, name)
        .await
        .map_err(|_| "Macro approval is unavailable")?
        .ok_or("Macro is not approved")?;
    let key = key_loader(&registry)?;
    let connections = safesql_core::config::load_configs(&profile.join("connections.json"))
        .map_err(|_| "Connection settings are unavailable")?;
    let zone = safesql_core::workspace::macro_timezone(&profile.join("workspace.db"))
        .await
        .map_err(|_| "Macro time zone is unavailable")?;
    safesql_core::macro_runner::run_for_zone_with_cancel(
        &registry,
        &profile.join("macro-queries.sqlite3"),
        &profile.join("macro-history.sqlite3"),
        &profile.join("macro-emergency"),
        &profile.join("saved-results.sqlite3"),
        name,
        Path::new(&entry.path),
        &key,
        &connections,
        &zone,
        &AtomicBool::new(false),
    )
    .await
    .map_err(|_| "Macro execution failed")?;
    drop(lock);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_macro_runs_headless_and_changed_macro_is_rejected() {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            std::fs::write(root.join("profile.lock"), "").unwrap();
            let db = root.join("source.sqlite");
            std::fs::File::create(&db).unwrap();
            let config: safesql_core::ConnConfig = serde_json::from_value(serde_json::json!({
                "id":"db", "name":"db", "kind":"sqlite", "database":db.to_str().unwrap()
            }))
            .unwrap();
            safesql_core::config::save_configs(&root.join("connections.json"), &[config.clone()])
                .unwrap();
            let file = root.join("macro.vqm");
            std::fs::write(
                &file,
                "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n",
            )
            .unwrap();
            let queries = root.join("macro-queries.sqlite3");
            let registry = root.join("macro-registry.sqlite3");
            safesql_core::macro_queries::create(&queries, "q", "SELECT 42")
                .await
                .unwrap();
            let key = [9; 32];
            let approval = safesql_core::macro_execution::prepare_guarded_approval_for_zone(
                &file,
                "m",
                &registry,
                &queries,
                &[config.clone()],
                "UTC",
            )
            .await
            .unwrap();
            safesql_core::macro_execution::confirm_approval_for_zone(
                approval,
                &registry,
                &queries,
                &key,
                &[config],
                "UTC",
            )
            .await
            .unwrap();
            assert!(run_with_key(root, "m", |_| Ok(key)).await.is_ok());
            assert!(run_with_key(root, "unknown", |_| Ok(key)).await.is_err());
            std::fs::write(&file, "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\nlog \"changed\"\n").unwrap();
            assert!(run_with_key(root, "m", |_| Ok(key)).await.is_err());
            std::fs::write(root.join(safesql_core::profile_backup::PENDING), "pending").unwrap();
            assert_eq!(
                run_with_key(root, "m", |_| Ok(key)).await,
                Err("Profile restoration is pending")
            );
        });
    }
}
