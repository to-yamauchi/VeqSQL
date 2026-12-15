use super::{AppState, CmdResult};
use safesql_core::profile_backup::{self, EXTENSION};
use std::{fs::OpenOptions, io::{Read, Write}, path::Path};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

#[path = "profile_locales.rs"]
mod profile_locales;

pub(super) fn native_text(language: Option<&str>, english: bool, key: &str) -> &'static str {
    language
        .and_then(|code| profile_locales::text(code, key))
        .or_else(|| profile_locales::text(if english { "en" } else { "ja" }, key))
        .expect("generated native profile text must exist")
}

const STARTUP_LANGUAGE: &str = "startup-language";

pub(super) fn save_startup_language(dir: &Path, language: &str) -> std::io::Result<()> {
    if profile_locales::text(language, "exit").is_none() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "unsupported language"));
    }
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(language.as_bytes())?;
    file.persist(dir.join(STARTUP_LANGUAGE)).map_err(|error| error.error)?;
    Ok(())
}

pub(super) fn startup_language(dir: &Path) -> String {
    let mut bytes = Vec::new();
    let language = std::fs::File::open(dir.join(STARTUP_LANGUAGE))
        .and_then(|file| file.take(17).read_to_end(&mut bytes))
        .ok()
        .and_then(|_| String::from_utf8(bytes).ok());
    language.filter(|value| value.len() <= 16 && profile_locales::text(value, "exit").is_some())
        .unwrap_or_else(|| "ja".into())
}

fn restore_error_text(language: &str, error: &str) -> String {
    if let Some(kind) = error.strip_prefix("バックアップのファイル操作に失敗しました (").and_then(|value| value.strip_suffix(')')) {
        let mut chars = kind.chars();
        if chars.next().is_some_and(|ch| ch.is_ascii_alphabetic()) && chars.all(|ch| ch.is_ascii_alphanumeric()) {
            return native_text(Some(language), false, "profile_backup_storage_error").replace("{kind}", kind);
        }
    }
    let key = match error {
        "VeqSQLのバックアップが破損しているか、未対応の形式です" => "legacy_c9ee14ca93ab",
        "以前のSQLite書き込みが残っているため復元できません" => "legacy_80000000014d",
        _ => return error.to_owned(),
    };
    native_text(Some(language), false, key).to_owned()
}

pub(super) fn open_profile(app: &AppHandle, dir: &Path) -> std::io::Result<bool> {
    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(dir.join("profile.lock"))?;
    if dir.join(profile_backup::PENDING).try_exists()?
        || dir.join("restore-in-progress.veqbackup").try_exists()?
    {
        lock.try_lock().map_err(std::io::Error::other)?;
        let message = tauri::async_runtime::block_on(profile_backup::restore_pending(dir));
        if let Err(error) = message {
            // Show the reason on startup, while the pending bundle and the prior backup remain intact.
            let language = startup_language(dir);
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
            let handle = app.clone();
            app.dialog().message(restore_error_text(&language, &error)).title("VeqSQL").show(move |_| handle.exit(1));
            return Ok(false);
        }
        lock.unlock()?;
    }
    lock.try_lock_shared().map_err(std::io::Error::other)?;
    app.manage(ProfileLock { _lock: lock });
    Ok(true)
}

struct ProfileLock {
    _lock: std::fs::File,
}

#[tauri::command]
pub async fn export_profile_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    english: bool,
    language: Option<String>,
) -> CmdResult<bool> {
    let text = |key| native_text(language.as_deref(), english, key);
    let label = text("profile_native_backup_title");
    let (notice, proceed, cancel) = (
        text("profile_native_backup_notice"),
        text("profile_native_choose_save"),
        text("cancel"),
    );
    let notice = if cfg!(feature = "pro-macros") {
        format!("{}\n\n{}", notice, text("profile_native_backup_macro"))
    } else {
        notice.to_owned()
    };
    if !app
        .dialog()
        .message(notice)
        .title(label)
        .buttons(MessageDialogButtons::OkCancelCustom(
            proceed.into(),
            cancel.into(),
        ))
        .blocking_show()
    {
        return Ok(false);
    }
    let Some(dest) = app
        .dialog()
        .file()
        .set_title(label)
        .add_filter(label, &[EXTENSION])
        .set_file_name("VeqSQL.veqbackup")
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let mut dest = dest.into_path().map_err(|error| error.to_string())?;
    if dest.extension().is_none() {
        dest.set_extension(EXTENSION);
    }
    let _workspace = state.workspace_lock.lock().await;
    let path = state.config_path.lock().await;
    let dir = path
        .parent()
        .ok_or("アプリの保存先が見つかりません")?
        .to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        tauri::async_runtime::block_on(profile_backup::export(&dir, &dest, true))
    })
    .await
    .map_err(|error| error.to_string())??;
    Ok(true)
}

#[tauri::command]
pub async fn stage_profile_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    english: bool,
    language: Option<String>,
) -> CmdResult<bool> {
    let text = |key| native_text(language.as_deref(), english, key);
    let label = text("profile_native_restore_title");
    let Some(source) = app
        .dialog()
        .file()
        .set_title(label)
        .add_filter(label, &[EXTENSION])
        .blocking_pick_file()
    else {
        return Ok(false);
    };
    let (notice, approve, cancel) = (
        text("profile_native_restore_notice"),
        text("profile_native_restore_schedule"),
        text("cancel"),
    );
    let notice = if cfg!(feature = "pro-macros") {
        format!("{}\n\n{}", notice, text("profile_native_restore_macro"))
    } else {
        notice.to_owned()
    };
    if !app
        .dialog()
        .message(notice)
        .title(label)
        .buttons(MessageDialogButtons::OkCancelCustom(
            approve.into(),
            cancel.into(),
        ))
        .blocking_show()
    {
        return Ok(false);
    }
    let source = source.into_path().map_err(|error| error.to_string())?;
    let dir = state
        .config_path
        .lock()
        .await
        .parent()
        .ok_or("アプリの保存先が見つかりません")?
        .to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        tauri::async_runtime::block_on(profile_backup::stage_restore(&dir, &source))
    })
    .await
    .map_err(|error| error.to_string())??;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_language_and_restore_error_are_safe() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(startup_language(dir.path()), "ja");
        for language in ["ja", "en", "zh-CN", "ko", "es", "de", "fr", "ar", "pt-BR", "hi"] {
            save_startup_language(dir.path(), language).unwrap();
            assert_eq!(startup_language(dir.path()), language);
            let raw = "以前のSQLite書き込みが残っているため復元できません";
            assert_eq!(restore_error_text(language, raw), native_text(Some(language), false, "legacy_80000000014d"));
            assert_eq!(restore_error_text(language, "vendor 日本語 <raw>"), "vendor 日本語 <raw>");
            let storage = "バックアップのファイル操作に失敗しました (PermissionDenied)";
            assert_eq!(restore_error_text(language, storage), native_text(Some(language), false, "profile_backup_storage_error").replace("{kind}", "PermissionDenied"));
            let unknown = "バックアップのファイル操作に失敗しました (vendor 日本語 <raw>)";
            assert_eq!(restore_error_text(language, unknown), unknown);
        }
        assert!(save_startup_language(dir.path(), "../../x").is_err());
        assert_eq!(startup_language(dir.path()), "hi");
        std::fs::write(dir.path().join(STARTUP_LANGUAGE), "bad\n").unwrap();
        assert_eq!(startup_language(dir.path()), "ja");
        std::fs::write(dir.path().join(STARTUP_LANGUAGE), vec![b'x'; 1024]).unwrap();
        assert_eq!(startup_language(dir.path()), "ja");
    }

    #[test]
    fn native_notices_cover_all_locales_and_preserve_legacy_fallback() {
        let keys = [
            "profile_native_backup_title",
            "profile_native_restore_title",
            "profile_native_backup_notice",
            "profile_native_backup_macro",
            "profile_native_choose_save",
            "profile_native_restore_notice",
            "profile_native_restore_macro",
            "profile_native_restore_schedule",
            "cancel",
        ];
        for lang in [
            "ja", "en", "zh-CN", "ko", "es", "de", "fr", "ar", "pt-BR", "hi",
        ] {
            for key in keys {
                assert!(
                    !native_text(Some(lang), false, key).trim().is_empty(),
                    "{lang}/{key}"
                );
            }
        }
        assert!(
            native_text(Some("es"), false, "profile_native_backup_notice")
                .contains("no está cifrada")
        );
        assert_eq!(
            native_text(None, true, "profile_native_backup_title"),
            "VeqSQL backup"
        );
        assert_eq!(
            native_text(Some("unsupported"), false, "profile_native_backup_title"),
            "VeqSQL バックアップ"
        );
    }
}
