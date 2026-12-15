#![forbid(unsafe_code)]
use safesql_core::fileio::{read_text_file, write_text_file_checked, FileError, FileVersion, LineEnding, TextEncoding};
use std::{fs, time::{Duration, UNIX_EPOCH}};

#[test]
fn checked_save_rejects_external_content_change_with_same_filesystem_timestamp() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("external-change.sql");
    fs::write(&path, b"before").unwrap();
    let fixed = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    fs::File::options().write(true).open(&path).unwrap().set_times(fs::FileTimes::new().set_modified(fixed)).unwrap();
    let original = read_text_file(&path, Some(TextEncoding::Utf8)).unwrap();
    let expected = FileVersion { modified_time: original.modified_time, fingerprint: original.fingerprint };
    fs::write(&path, b"changed").unwrap();
    fs::File::options().write(true).open(&path).unwrap().set_times(fs::FileTimes::new().set_modified(fixed)).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), original.modified_time);
    let result = write_text_file_checked(&path, "ours", TextEncoding::Utf8, false, LineEnding::Lf, Some(original.mtime_ms), Some(expected));
    assert!(matches!(result, Err(FileError::Changed)));
    assert_eq!(fs::read(&path).unwrap(), b"changed");
}
