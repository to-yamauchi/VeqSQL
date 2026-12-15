//! OSの選択操作で許可されたパスだけをファイルコアへ渡す。
use safesql_core::fileio::{self, FileError, FileVersion, LineEnding, TextEncoding, TextFile};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

#[derive(Default, Clone)]
pub struct FileAccess {
    inner: Arc<Mutex<AllowedPaths>>,
}

#[derive(Default)]
struct AllowedPaths {
    next: u64,
    paths: HashMap<u64, PathBuf>,
    versions: HashMap<u64, (FileVersion, String)>,
    next_revision: u64,
    operations: HashMap<u64, Arc<Mutex<()>>>,
    recent: Vec<PathBuf>,
    recent_path: Option<PathBuf>,
}

#[derive(Clone, Serialize)]
pub struct SelectedFile {
    id: u64,
    path: String,
}

pub(crate) fn is_dropped_sql_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "sql" | "txt"))
}

pub(crate) fn is_dropped_access_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "accdb" | "mdb"))
}

pub(crate) fn is_dropped_sqlite_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "db" | "sqlite" | "sqlite3" | "db3"
            )
        })
}

#[derive(Serialize)]
pub(crate) struct DroppedFiles {
    pub text_files: Vec<SelectedFile>,
    pub access_files: Vec<String>,
    pub sqlite_files: Vec<String>,
}

#[derive(Serialize)]
pub struct ReadFileResult {
    #[serde(flatten)]
    file: TextFile,
    revision: String,
    history_warning: bool,
}

#[derive(Serialize)]
pub struct WriteFileResult {
    mtime_ms: u64,
    revision: String,
    history_warning: bool,
}

#[derive(Deserialize)]
pub struct ExpectedFileVersion {
    mtime_ms: u64,
    revision: String,
}

#[derive(Debug, Serialize)]
pub struct FileCommandError {
    code: &'static str,
    message: String,
}

impl From<FileError> for FileCommandError {
    fn from(error: FileError) -> Self {
        let code = match error {
            FileError::Changed => "changed",
            FileError::SavedButUnverified => "saved_unverified",
            FileError::ReadOnly => "readonly",
            FileError::Encoding => "encoding",
            FileError::TooLarge => "too_large",
            FileError::Unmappable { .. } => "unmappable",
            FileError::Io(_) => "io",
        };
        Self {
            code,
            message: error.to_string(),
        }
    }
}

fn same_selected_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use std::path::{Component, Prefix};
        let mut left = a.components();
        let mut right = b.components();
        let unc = |component| match component {
            Some(Component::Prefix(prefix)) => match prefix.kind() {
                Prefix::UNC(host, share) | Prefix::VerbatimUNC(host, share) => Some((host, share)),
                _ => None,
            },
            _ => None,
        };
        let left_unc = unc(left.next());
        let right_unc = unc(right.next());
        if let (Some((left_host, left_share)), Some((right_host, right_share))) =
            (left_unc, right_unc)
        {
            let fold = |value: &std::ffi::OsStr| {
                value
                    .encode_wide()
                    .map(|c| {
                        if (b'A' as u16..=b'Z' as u16).contains(&c) {
                            c + 32
                        } else {
                            c
                        }
                    })
                    .collect::<Vec<_>>()
            };
            return fold(left_host) == fold(right_host)
                && left_share == right_share
                && left.eq(right);
        }
        // A local path and a loopback share may refer to the same file. Keep
        // both handles open while comparing filesystem identity; if either
        // cannot be inspected, preserve the previous conservative behavior.
        if left_unc.is_some() != right_unc.is_some() {
            return same_file::is_same_file(a, b).unwrap_or(false);
        }
    }
    false
}

impl FileAccess {
    pub(crate) fn configure(&self, path: PathBuf) -> Result<(), String> {
        let recent = std::fs::read(&path)
            .ok()
            .and_then(|data| serde_json::from_slice::<Vec<PathBuf>>(&data).ok())
            .unwrap_or_default();
        let mut state = self
            .inner
            .lock()
            .map_err(|_| "ファイルのアクセス状態を取得できません".to_string())?;
        state.recent = recent.into_iter().take(10).collect();
        state.recent_path = Some(path);
        Ok(())
    }

    fn remember(&self, path: &std::path::Path) -> bool {
        if let Ok(mut state) = self.inner.lock() {
            state.recent.retain(|item| item != path);
            state.recent.insert(0, path.to_owned());
            state.recent.truncate(10);
            if let (Some(target), Ok(data)) =
                (&state.recent_path, serde_json::to_string(&state.recent))
            {
                return fileio::write_text_file(
                    target,
                    &data,
                    TextEncoding::Utf8,
                    false,
                    LineEnding::Lf,
                    None,
                )
                .is_err();
            }
        }
        true
    }
    pub(crate) fn grant(&self, path: PathBuf) -> Result<SelectedFile, String> {
        let display = path.to_string_lossy().into_owned();
        let path = if path.exists() {
            std::fs::canonicalize(&path).map_err(|e| e.to_string())?
        } else {
            let name = path.file_name().ok_or("ファイル名がありません")?;
            let parent = path.parent().ok_or("保存先フォルダーがありません")?;
            std::fs::canonicalize(parent)
                .map_err(|e| e.to_string())?
                .join(name)
        };
        let mut state = self
            .inner
            .lock()
            .map_err(|_| "ファイルのアクセス状態を取得できません".to_string())?;
        if let Some((&id, _)) = state
            .paths
            .iter()
            .find(|(_, value)| same_selected_path(value, &path))
        {
            return Ok(SelectedFile { id, path: display });
        }
        state.next = state
            .next
            .checked_add(1)
            .ok_or("ファイル数が上限を超えました")?;
        let id = state.next;
        state.paths.insert(id, path.clone());
        Ok(SelectedFile { id, path: display })
    }

    pub(crate) fn grant_dropped(&self, paths: &[PathBuf]) -> Vec<SelectedFile> {
        paths
            .iter()
            .filter(|path| is_dropped_sql_file(path) && path.is_file())
            .filter_map(|path| self.grant(path.clone()).ok())
            .collect()
    }

    /// Top-level Tauri windows deliver native drops as WindowEvent, not WebviewEvent.
    pub(crate) fn window_drop(&self, event: &tauri::WindowEvent) -> Option<DroppedFiles> {
        let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event else {
            return None;
        };
        Some(DroppedFiles {
            text_files: self.grant_dropped(paths),
            access_files: paths
                .iter()
                .filter(|path| is_dropped_access_file(path) && path.is_file())
                .filter_map(|path| path.to_str().map(str::to_owned))
                .collect(),
            sqlite_files: paths
                .iter()
                .filter(|path| is_dropped_sqlite_file(path) && path.is_file())
                .filter_map(|path| path.to_str().map(str::to_owned))
                .collect(),
        })
    }

    pub(crate) fn path(&self, id: u64) -> Result<PathBuf, FileCommandError> {
        self.inner
            .lock()
            .ok()
            .and_then(|s| s.paths.get(&id).cloned())
            .ok_or_else(|| FileCommandError {
                code: "not_allowed",
                message: "選択されていないファイルにはアクセスできません".into(),
            })
    }

    fn operation(&self, id: u64) -> Result<Arc<Mutex<()>>, FileCommandError> {
        let mut state = self.inner.lock().map_err(|_| FileCommandError {
            code: "io",
            message: "ファイルの操作状態を取得できません".into(),
        })?;
        if !state.paths.contains_key(&id) {
            return Err(FileCommandError {
                code: "not_allowed",
                message: "選択されていないファイルにはアクセスできません".into(),
            });
        }
        Ok(state.operations.entry(id).or_default().clone())
    }

    fn remember_version(&self, id: u64, version: FileVersion) -> Result<String, FileCommandError> {
        let mut state = self.inner.lock().map_err(|_| FileCommandError {
            code: "io",
            message: "ファイルの更新日時を記録できません".into(),
        })?;
        state.next_revision =
            state
                .next_revision
                .checked_add(1)
                .ok_or_else(|| FileCommandError {
                    code: "io",
                    message: "ファイルの更新状態を記録できません".into(),
                })?;
        let revision = state.next_revision.to_string();
        state.versions.insert(id, (version, revision.clone()));
        Ok(revision)
    }

    fn verify_version(
        &self,
        id: u64,
        path: &std::path::Path,
        revision: Option<&str>,
    ) -> Result<FileVersion, FileCommandError> {
        let expected = self
            .inner
            .lock()
            .ok()
            .and_then(|state| state.versions.get(&id).cloned());
        let actual = std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok();
        if expected.as_ref().map(|(_, r)| r.as_str()) != revision
            || revision.is_none()
            || expected.as_ref().map(|(version, _)| version.modified_time) != actual
        {
            return Err(FileError::Changed.into());
        }
        expected
            .map(|(version, _)| version)
            .ok_or_else(|| FileError::Changed.into())
    }

    fn recent_path(&self, index: usize, expected_path: &str) -> Result<PathBuf, String> {
        let path = self
            .inner
            .lock()
            .map_err(|_| "最近使ったファイルを取得できません".to_string())?
            .recent
            .get(index)
            .cloned()
            .ok_or("履歴が見つかりません")?;
        if path.to_string_lossy() != expected_path {
            return Err("履歴が更新されました。もう一度選択してください".into());
        }
        Ok(path)
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDialogLabels {
    sql_text: String,
    all_files: String,
    text: String,
}

pub(crate) fn safe_dialog_label<'a>(value: Option<&'a str>, fallback: &'a str) -> &'a str {
    value
        .filter(|text| {
            !text.trim().is_empty()
                && text.chars().count() <= 80
                && !text.chars().any(char::is_control)
        })
        .unwrap_or(fallback)
}

/// システムのファイル選択画面で選んだファイルだけを登録する。
#[tauri::command]
pub async fn choose_text_files(
    app: AppHandle,
    access: State<'_, FileAccess>,
    english: Option<bool>,
    labels: Option<FileDialogLabels>,
    macro_file: Option<bool>,
) -> Result<Vec<SelectedFile>, String> {
    let all = safe_dialog_label(
        labels.as_ref().map(|v| v.all_files.as_str()),
        if english == Some(true) {
            "All files"
        } else {
            "すべて"
        },
    );
    if macro_file == Some(true) {
        return app
            .dialog()
            .file()
            .add_filter("VeqSQL Macro", &["vqm", "txt"])
            .add_filter(all, &["*"])
            .blocking_pick_file()
            .map(|p| {
                p.into_path()
                    .map_err(|e| e.to_string())
                    .and_then(|p| access.grant(p))
            })
            .transpose()
            .map(|selected| selected.into_iter().collect());
    }
    let text_files = safe_dialog_label(
        labels.as_ref().map(|v| v.sql_text.as_str()),
        if english == Some(true) {
            "SQL / Text"
        } else {
            "SQL / テキスト"
        },
    );
    let files = app
        .dialog()
        .file()
        .add_filter(text_files, &["sql", "txt"])
        .add_filter(all, &["*"])
        .blocking_pick_files()
        .unwrap_or_default();
    files
        .into_iter()
        .map(|p| {
            p.into_path()
                .map_err(|e| e.to_string())
                .and_then(|p| access.grant(p))
        })
        .collect()
}

/// 保存先をシステムの保存画面で選択する。
#[tauri::command]
pub async fn choose_text_save_path(
    app: AppHandle,
    access: State<'_, FileAccess>,
    english: Option<bool>,
    labels: Option<FileDialogLabels>,
    result_sql: Option<bool>,
    macro_file: Option<bool>,
) -> Result<Option<SelectedFile>, String> {
    let dialog = app.dialog().file();
    if macro_file == Some(true) {
        return dialog
            .add_filter("VeqSQL Macro", &["vqm", "txt"])
            .set_file_name("macro.vqm")
            .blocking_save_file()
            .map(|p| {
                p.into_path()
                    .map_err(|e| e.to_string())
                    .and_then(|p| access.grant(p))
            })
            .transpose();
    }
    let dialog = dialog.add_filter("SQL", &["sql"]);
    let dialog = if result_sql == Some(true) {
        dialog.set_file_name("result.sql")
    } else {
        dialog
            .add_filter(
                safe_dialog_label(
                    labels.as_ref().map(|v| v.text.as_str()),
                    if english == Some(true) {
                        "Text"
                    } else {
                        "テキスト"
                    },
                ),
                &["txt"],
            )
            .set_file_name("query.sql")
    };
    dialog
        .blocking_save_file()
        .map(|p| {
            p.into_path()
                .map_err(|e| e.to_string())
                .and_then(|p| access.grant(p))
        })
        .transpose()
}

/// 選択済みファイルを読み込む。
#[tauri::command]
pub async fn read_text_file(
    access: State<'_, FileAccess>,
    id: u64,
    encoding: Option<TextEncoding>,
) -> Result<ReadFileResult, FileCommandError> {
    let access = access.inner().clone();
    tauri::async_runtime::spawn_blocking(move || read_selected(&access, id, encoding))
        .await
        .map_err(|_| FileCommandError {
            code: "io",
            message: "ファイルの読み込み処理を完了できません".into(),
        })?
}

fn read_selected(
    access: &FileAccess,
    id: u64,
    encoding: Option<TextEncoding>,
) -> Result<ReadFileResult, FileCommandError> {
    let operation = access.operation(id)?;
    let _guard = operation.lock().map_err(|_| FileCommandError {
        code: "io",
        message: "ファイルの操作状態を取得できません".into(),
    })?;
    let path = access.path(id)?;
    let file = fileio::read_text_file(&path, encoding)?;
    let revision = access.remember_version(
        id,
        FileVersion {
            modified_time: file.modified_time,
            fingerprint: file.fingerprint,
        },
    )?;
    let history_warning = access.remember(&path);
    Ok(ReadFileResult {
        file,
        revision,
        history_warning,
    })
}

/// 選択済みファイルへ保存する。
#[tauri::command]
pub async fn write_text_file(
    access: State<'_, FileAccess>,
    id: u64,
    text: String,
    encoding: TextEncoding,
    bom: bool,
    eol: LineEnding,
    expected: Option<ExpectedFileVersion>,
) -> Result<WriteFileResult, FileCommandError> {
    let access = access.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        write_selected(&access, id, text, encoding, bom, eol, expected)
    })
    .await
    .map_err(|_| FileCommandError {
        code: "io",
        message: "ファイルの保存処理を完了できません。保存先の内容を確認してください".into(),
    })?
}

fn write_selected(
    access: &FileAccess,
    id: u64,
    text: String,
    encoding: TextEncoding,
    bom: bool,
    eol: LineEnding,
    expected: Option<ExpectedFileVersion>,
) -> Result<WriteFileResult, FileCommandError> {
    let operation = access.operation(id)?;
    let _guard = operation.lock().map_err(|_| FileCommandError {
        code: "io",
        message: "ファイルの操作状態を取得できません".into(),
    })?;
    let path = access.path(id)?;
    let expected_version = if let Some(expected) = &expected {
        Some(access.verify_version(id, &path, Some(&expected.revision))?)
    } else {
        None
    };
    let saved = fileio::write_text_file_checked(
        &path,
        &text,
        encoding,
        bom,
        eol,
        expected.map(|value| value.mtime_ms),
        expected_version,
    )?;
    let revision = access.remember_version(id, saved.version)?;
    let history_warning = access.remember(&path);
    Ok(WriteFileResult {
        mtime_ms: saved.mtime_ms,
        revision,
        history_warning,
    })
}

/// 過去に開いたファイルのパスを最大10件返す。
#[tauri::command]
pub async fn recent_files(access: State<'_, FileAccess>) -> Result<Vec<String>, String> {
    let state = access
        .inner
        .lock()
        .map_err(|_| "最近使ったファイルを取得できません".to_string())?;
    Ok(state
        .recent
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}

/// 保存された履歴の番号からファイルを選択する。
#[tauri::command]
pub async fn choose_recent_file(
    access: State<'_, FileAccess>,
    index: usize,
    expected_path: String,
) -> Result<SelectedFile, String> {
    let path = access.recent_path(index, &expected_path)?;
    access.grant(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translated_dialog_labels_are_validated_and_legacy_fallback_remains() {
        let labels: FileDialogLabels =
            serde_json::from_str(r#"{"sqlText":"SQL / Texto","allFiles":"Todos","text":"Texto"}"#)
                .unwrap();
        assert_eq!(
            safe_dialog_label(Some(&labels.all_files), "All files"),
            "Todos"
        );
        assert_eq!(safe_dialog_label(Some(""), "All files"), "All files");
        assert_eq!(
            safe_dialog_label(Some("bad\nlabel"), "All files"),
            "All files"
        );
        assert_eq!(
            safe_dialog_label(Some(&"x".repeat(81)), "All files"),
            "All files"
        );
        assert_eq!(safe_dialog_label(None, "すべて"), "すべて");
    }

    #[test]
    fn all_catalog_file_filter_labels_pass_native_validation() {
        for (language, json) in [
            ("ja", include_str!("../../ui/locales/ja.json")),
            ("en", include_str!("../../ui/locales/en.json")),
            ("zh-CN", include_str!("../../ui/locales/zh-CN.json")),
            ("ko", include_str!("../../ui/locales/ko.json")),
            ("es", include_str!("../../ui/locales/es.json")),
            ("de", include_str!("../../ui/locales/de.json")),
            ("fr", include_str!("../../ui/locales/fr.json")),
            ("ar", include_str!("../../ui/locales/ar.json")),
            ("pt-BR", include_str!("../../ui/locales/pt-BR.json")),
            ("hi", include_str!("../../ui/locales/hi.json")),
        ] {
            let catalog: serde_json::Value = serde_json::from_str(json).unwrap();
            for key in [
                "file_filter_sql_text",
                "file_filter_all",
                "file_filter_text",
            ] {
                let value = catalog[key].as_str().expect("filter label must exist");
                assert_eq!(
                    safe_dialog_label(Some(value), "fallback"),
                    value,
                    "{language}/{key}"
                );
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn unc_host_case_is_ignored_but_path_and_share_are_preserved() {
        let first = std::path::Path::new(r"\\?\UNC\SERVER\share\folder\File.sql");
        let host_case = std::path::Path::new(r"\\?\UNC\server\share\folder\File.sql");
        let different_file = std::path::Path::new(r"\\?\UNC\server\share\folder\file.sql");
        let different_share = std::path::Path::new(r"\\?\UNC\server\other\folder\File.sql");
        assert!(same_selected_path(first, host_case));
        assert!(!same_selected_path(first, different_file));
        assert!(!same_selected_path(first, different_share));
    }

    #[test]
    #[ignore = "同じ共有先のドライブ文字とUNCパスが必要"]
    fn same_network_file_via_drive_and_unc_uses_same_id() {
        let drive = PathBuf::from(std::env::var_os("SAFESQL_TEST_NETWORK_DIR").unwrap());
        let unc = PathBuf::from(std::env::var_os("SAFESQL_TEST_NETWORK_UNC_DIR").unwrap());
        let filename = format!("safesql-alias-test-{}.sql", std::process::id());
        let path = drive.join(&filename);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let access = FileAccess::default();
        let first = access.grant(path.clone()).unwrap();
        let second = access.grant(unc.join(&filename)).unwrap();
        assert_eq!(first.id, second.id);
        let other_name = format!("safesql-alias-other-{}.sql", std::process::id());
        let other = drive.join(&other_name);
        std::fs::write(&other, b"other").unwrap();
        let different = access.grant(unc.join(&other_name)).unwrap();
        assert_ne!(first.id, different.id);
        std::fs::remove_file(other).unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn unselected_file_ids_are_rejected() {
        let access = FileAccess::default();
        assert!(access.path(1).is_err());
        let dir = std::env::temp_dir();
        let selected = access
            .grant(dir.join("safesql-file-selection-test.sql"))
            .unwrap();
        assert!(access.path(selected.id).is_ok());
        assert!(access.path(selected.id + 1).is_err());
    }

    #[test]
    fn native_window_drop_routes_sql_and_access_without_reading_database_as_text() {
        let root = tempfile::tempdir().unwrap();
        let sql = root.path().join("query.SQL");
        let accdb = root.path().join("customers.ACCDB");
        let mdb = root.path().join("legacy.mdb");
        let directory = root.path().join("folder.accdb");
        for path in [&sql, &accdb, &mdb] {
            std::fs::write(path, "test").unwrap();
        }
        std::fs::create_dir(&directory).unwrap();
        let access = FileAccess::default();
        let event = tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop {
            paths: vec![
                sql.clone(),
                accdb.clone(),
                mdb.clone(),
                directory,
                root.path().join("missing.accdb"),
            ],
            position: tauri::PhysicalPosition::new(0.0, 0.0),
        });
        let selected = access.window_drop(&event).unwrap();
        assert_eq!(selected.text_files.len(), 1);
        assert_eq!(selected.text_files[0].id, access.grant(sql).unwrap().id);
        assert_eq!(
            selected.access_files,
            vec![accdb.to_str().unwrap(), mdb.to_str().unwrap()]
        );
        assert!(access.path(selected.text_files[0].id + 1).is_err());
        let leave = tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Leave);
        assert!(access.window_drop(&leave).is_none());
    }

    #[test]
    fn sqlite_drop_accepts_database_extensions_but_not_wal_missing_files_or_directories() {
        let root = tempfile::tempdir().unwrap();
        let mut paths = Vec::new();
        for name in [
            "sample.db",
            "sample.SQLITE",
            "sample.sqlite3",
            "sample.db3",
            "sample.db-wal",
        ] {
            let path = root.path().join(name);
            std::fs::write(&path, "test").unwrap();
            paths.push(path);
        }
        let directory = root.path().join("directory.db");
        std::fs::create_dir(&directory).unwrap();
        paths.push(directory);
        paths.push(root.path().join("missing.db"));
        let access = FileAccess::default();
        let event = tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop {
            paths: paths.clone(),
            position: tauri::PhysicalPosition::new(0.0, 0.0),
        });
        let selected = access.window_drop(&event).unwrap();
        assert_eq!(
            selected.sqlite_files,
            paths[..4]
                .iter()
                .map(|p| p.to_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        );
        assert!(selected.text_files.is_empty());
        assert!(selected.access_files.is_empty());
        assert!(access.path(1).is_err());
    }

    #[test]
    fn dropped_paths_grant_only_supported_existing_files() {
        let root = tempfile::tempdir().unwrap();
        let sql = root.path().join("確認.SQL");
        let txt = root.path().join("notes.txt");
        let folder = root.path().join("folder.sql");
        let unsupported = root.path().join("archive.zip");
        for file in [&sql, &txt, &unsupported] {
            std::fs::write(file, "SELECT 1;").unwrap();
        }
        std::fs::create_dir(&folder).unwrap();
        let access = FileAccess::default();
        let selected = access.grant_dropped(&[
            sql.clone(),
            txt,
            folder,
            unsupported,
            root.path().join("missing.sql"),
        ]);
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].id, access.grant(sql).unwrap().id);
        assert_eq!(
            read_selected(&access, selected[0].id, None)
                .unwrap()
                .file
                .text,
            "SELECT 1;"
        );
    }

    #[test]
    fn cloned_access_preserves_selection_and_version_on_save() {
        let path =
            std::env::temp_dir().join(format!("safesql-cloned-access-{}.sql", std::process::id()));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let access = FileAccess::default();
        let selected = access.grant(path.clone()).unwrap();
        let worker = access.clone();
        let loaded = read_selected(&worker, selected.id, None).unwrap();
        let saved = write_selected(
            &worker,
            selected.id,
            "SELECT 42".into(),
            TextEncoding::Utf8,
            false,
            LineEnding::Lf,
            Some(ExpectedFileVersion {
                mtime_ms: loaded.file.mtime_ms,
                revision: loaded.revision,
            }),
        )
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"SELECT 42");
        assert_eq!(
            access
                .verify_version(selected.id, &path, Some(&saved.revision))
                .unwrap()
                .modified_time,
            std::fs::metadata(&path).unwrap().modified().unwrap()
        );
        assert!(saved.mtime_ms > 0);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn stale_read_cannot_use_a_newer_read_version_to_overwrite() {
        let path = std::env::temp_dir().join(format!("safesql-version-{}.sql", std::process::id()));
        check_stale_read(&path);
    }

    #[test]
    #[ignore = "検証用の共有ドライブ上ディレクトリが必要"]
    fn stale_network_read_cannot_overwrite_changed_file() {
        let root = PathBuf::from(std::env::var_os("SAFESQL_TEST_NETWORK_DIR").unwrap());
        let path = root.join(format!("safesql-古い基準-{}.sql", std::process::id()));
        check_stale_read(&path);
    }

    fn check_stale_read(path: &std::path::Path) {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap()
            .write_all(b"before")
            .unwrap();
        let access = FileAccess::default();
        let selected = access.grant(path.to_path_buf()).unwrap();
        let first = read_selected(&access, selected.id, None).unwrap();
        std::fs::write(path, b"edited").unwrap();
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(first.file.modified_time))
            .unwrap();
        let second = read_selected(&access, selected.id, None).unwrap();
        assert_eq!(first.file.modified_time, second.file.modified_time);
        assert_eq!(first.file.mtime_ms, second.file.mtime_ms);
        let stale = write_selected(
            &access,
            selected.id,
            "local".into(),
            TextEncoding::Utf8,
            false,
            LineEnding::Lf,
            Some(ExpectedFileVersion {
                mtime_ms: first.file.mtime_ms,
                revision: first.revision,
            }),
        );
        assert_eq!(stale.err().unwrap().code, "changed");
        assert_eq!(std::fs::read(path).unwrap(), b"edited");
        let saved = write_selected(
            &access,
            selected.id,
            "current".into(),
            TextEncoding::Utf8,
            false,
            LineEnding::Lf,
            Some(ExpectedFileVersion {
                mtime_ms: second.file.mtime_ms,
                revision: second.revision,
            }),
        )
        .unwrap();
        write_selected(
            &access,
            selected.id,
            "again".into(),
            TextEncoding::Utf8,
            false,
            LineEnding::Lf,
            Some(ExpectedFileVersion {
                mtime_ms: saved.mtime_ms,
                revision: saved.revision,
            }),
        )
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"again");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn concurrent_writes_with_same_version_only_save_once() {
        let path =
            std::env::temp_dir().join(format!("safesql-concurrent-{}.sql", std::process::id()));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let access = FileAccess::default();
        let selected = access.grant(path.clone()).unwrap();
        let loaded = read_selected(&access, selected.id, None).unwrap();
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let mut threads = Vec::new();
        for text in ["first", "second"] {
            let access = access.clone();
            let barrier = barrier.clone();
            let revision = loaded.revision.clone();
            let mtime_ms = loaded.file.mtime_ms;
            let id = selected.id;
            threads.push(std::thread::spawn(move || {
                barrier.wait();
                write_selected(
                    &access,
                    id,
                    text.into(),
                    TextEncoding::Utf8,
                    false,
                    LineEnding::Lf,
                    Some(ExpectedFileVersion { mtime_ms, revision }),
                )
            }));
        }
        barrier.wait();
        let results: Vec<_> = threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|result| matches!(result, Err(error) if error.code == "changed"))
                .count(),
            1
        );
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved == "first" || saved == "second");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "検証用の共有ドライブ上ディレクトリが必要"]
    fn selected_network_file_can_be_read_and_saved() {
        let root = PathBuf::from(std::env::var_os("SAFESQL_TEST_NETWORK_DIR").unwrap());
        let path = root.join(format!("safesql-worker-test-{}.sql", std::process::id()));
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        file.write_all(b"SELECT 1;\r\n").unwrap();
        drop(file);
        let access = FileAccess::default();
        let selected = access.grant(path.clone()).unwrap();
        let worker = access.clone();
        let loaded = read_selected(&worker, selected.id, None).unwrap();
        write_selected(
            &worker,
            selected.id,
            "SELECT 2;\n".into(),
            loaded.file.encoding,
            loaded.file.bom,
            loaded.file.eol,
            Some(ExpectedFileVersion {
                mtime_ms: loaded.file.mtime_ms,
                revision: loaded.revision,
            }),
        )
        .unwrap();
        let contents = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(contents, b"SELECT 2;\r\n");
    }

    #[test]
    fn recent_files_are_unique_and_limited_to_ten() {
        let access = FileAccess::default();
        for index in 0..12 {
            access.remember(&PathBuf::from(format!("file-{index}.sql")));
        }
        access.remember(&PathBuf::from("file-4.sql"));
        let state = access.inner.lock().unwrap();
        assert_eq!(state.recent.len(), 10);
        assert_eq!(state.recent[0], PathBuf::from("file-4.sql"));
        assert_eq!(
            state
                .recent
                .iter()
                .filter(|p| p.as_path() == std::path::Path::new("file-4.sql"))
                .count(),
            1
        );
    }

    #[test]
    fn history_write_failure_is_reported_without_losing_memory_history() {
        let access = FileAccess::default();
        let missing = std::env::temp_dir()
            .join(format!("safesql-missing-history-{}", std::process::id()))
            .join("missing")
            .join("recent.json");
        access.configure(missing).unwrap();
        let path = PathBuf::from("selected.sql");
        assert!(access.remember(&path));
        assert_eq!(access.inner.lock().unwrap().recent, vec![path]);
    }

    #[test]
    fn stale_or_forged_recent_selection_is_rejected() {
        let access = FileAccess::default();
        access.remember(std::path::Path::new("first.sql"));
        access.remember(std::path::Path::new("second.sql"));
        assert!(access.recent_path(0, "first.sql").is_err());
        assert!(access.recent_path(0, "not-selected.sql").is_err());
        assert_eq!(
            access.recent_path(0, "second.sql").unwrap(),
            PathBuf::from("second.sql")
        );
    }

    #[test]
    fn detects_external_change_within_same_millisecond() {
        use std::io::Write;
        use std::time::{Duration, UNIX_EPOCH};
        let path =
            std::env::temp_dir().join(format!("safesql-file-version-{}.sql", std::process::id()));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        file.write_all(b"before").unwrap();
        let initial = UNIX_EPOCH + Duration::from_secs(1_700_000_000) + Duration::from_micros(100);
        file.set_times(std::fs::FileTimes::new().set_modified(initial))
            .unwrap();
        drop(file);
        let access = FileAccess::default();
        let selected = access.grant(path.clone()).unwrap();
        let actual = std::fs::metadata(&path).unwrap().modified().unwrap();
        let loaded = fileio::read_text_file(&path, Some(TextEncoding::Utf8)).unwrap();
        let revision = access
            .remember_version(
                selected.id,
                FileVersion {
                    modified_time: actual,
                    fingerprint: loaded.fingerprint,
                },
            )
            .unwrap();
        std::fs::write(&path, b"after").unwrap();
        let changed = UNIX_EPOCH + Duration::from_secs(1_700_000_000) + Duration::from_micros(200);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(changed))
            .unwrap();
        let actual_changed = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(
            actual.duration_since(UNIX_EPOCH).unwrap().as_millis(),
            actual_changed
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        );
        // exFAT can round both times to the same instant. The metadata check
        // may pass, but the full save must still reject changed file contents.
        let result = write_selected(
            &access,
            selected.id,
            "ours".into(),
            TextEncoding::Utf8,
            false,
            LineEnding::Lf,
            Some(ExpectedFileVersion { mtime_ms: loaded.mtime_ms, revision }),
        );
        assert!(matches!(result, Err(error) if error.code == "changed"));
        assert_eq!(std::fs::read(&path).unwrap(), b"after");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn shift_jis_unmappable_error_preserves_selected_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("encoding-test.sql");
        std::fs::write(&path, b"original").unwrap();
        let access = FileAccess::default();
        let selected = access.grant(path.clone()).unwrap();
        let result = write_selected(
            &access,
            selected.id,
            "SELECT 😀".into(),
            TextEncoding::ShiftJis,
            false,
            LineEnding::Lf,
            None,
        );
        let error = result.err().expect("unsupported character must be rejected");
        let serialized = serde_json::to_value(error).unwrap();
        assert_eq!(serialized["code"], "unmappable");
        assert_eq!(serialized["message"], "1行8列の文字を指定の文字コードで保存できません");
        assert_eq!(std::fs::read(path).unwrap(), b"original");
    }
}
