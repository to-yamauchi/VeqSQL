use safesql_core::fileio::{
    read_text_file, write_text_file, FileError, LineEnding, TextEncoding, MAX_FILE_BYTES,
};
use std::fs;

#[test]
fn encodings_bom_and_newlines_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes, encoding, bom) in [
        (
            "utf8.sql",
            b"hello\r\nworld\r\n".to_vec(),
            TextEncoding::Utf8,
            false,
        ),
        (
            "utf8bom.sql",
            b"\xef\xbb\xbfhello\r\nworld\r\n".to_vec(),
            TextEncoding::Utf8,
            true,
        ),
        (
            "utf16le.sql",
            vec![0xff, 0xfe, 0x41, 0, 13, 0, 10, 0],
            TextEncoding::Utf16Le,
            true,
        ),
        (
            "utf16be.sql",
            vec![0xfe, 0xff, 0, 0x41, 0, 10],
            TextEncoding::Utf16Be,
            true,
        ),
        (
            "sjis.sql",
            vec![0x82, 0xa0, 13, 10],
            TextEncoding::ShiftJis,
            false,
        ),
        (
            "sjis_duplicate.sql",
            vec![0xfa, 0x40, 13, 10],
            TextEncoding::ShiftJis,
            false,
        ),
        (
            "sjis_duplicate2.sql",
            vec![0xee, 0xef, 13, 10],
            TextEncoding::ShiftJis,
            false,
        ),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, &bytes).unwrap();
        let file = read_text_file(&path, None).unwrap();
        assert_eq!((file.encoding, file.bom), (encoding, bom));
        write_text_file(
            &path,
            &file.text,
            file.encoding,
            file.bom,
            file.eol,
            Some(file.mtime_ms),
        )
        .unwrap();
        assert_eq!(fs::read(path).unwrap(), bytes, "{name}");
    }
}

#[test]
fn unrepresentable_character_does_not_change_original() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("元.sql");
    fs::write(&path, b"original").unwrap();
    let result = write_text_file(
        &path,
        "abc\nあ😀",
        TextEncoding::ShiftJis,
        false,
        LineEnding::CrLf,
        None,
    );
    assert!(matches!(
        result,
        Err(FileError::Unmappable { line: 2, column: 2 })
    ));
    assert_eq!(fs::read(&path).unwrap(), b"original");
}

#[test]
fn shift_jis_does_not_silently_change_yen_sign() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("yen.sql");
    fs::write(&path, b"original").unwrap();
    let result = write_text_file(
        &path,
        "a\u{a5}",
        TextEncoding::ShiftJis,
        false,
        LineEnding::Lf,
        None,
    );
    assert!(matches!(
        result,
        Err(FileError::Unmappable { line: 1, column: 2 })
    ));
    assert_eq!(fs::read(path).unwrap(), b"original");
}

#[test]
fn external_change_and_oversize_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("日本語.sql");
    fs::write(&path, "SELECT 1").unwrap();
    let file = read_text_file(&path, None).unwrap();
    assert!(matches!(
        write_text_file(
            &path,
            "other",
            file.encoding,
            file.bom,
            file.eol,
            Some(file.mtime_ms.wrapping_add(1))
        ),
        Err(FileError::Changed)
    ));
    assert_eq!(fs::read(&path).unwrap(), b"SELECT 1");
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_FILE_BYTES + 1)
        .unwrap();
    assert!(matches!(
        read_text_file(&path, None),
        Err(FileError::TooLarge)
    ));
}

#[test]
fn exact_file_size_limit_is_accepted_but_one_byte_more_is_rejected() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("上限.sql");
    let mut file = fs::File::create(&path).unwrap();
    let block = vec![b'A'; 1024 * 1024];
    for _ in 0..(MAX_FILE_BYTES / block.len() as u64) {
        file.write_all(&block).unwrap();
    }
    file.sync_all().unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), MAX_FILE_BYTES);
    let loaded = read_text_file(&path, None).unwrap();
    assert_eq!(loaded.text.len() as u64, MAX_FILE_BYTES);
    drop(loaded);
    file.write_all(b"A").unwrap();
    file.sync_all().unwrap();
    assert!(matches!(
        read_text_file(&path, None),
        Err(FileError::TooLarge)
    ));
}

#[test]
fn real_external_edit_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("外部変更.sql");
    fs::write(&path, b"original").unwrap();
    let file = read_text_file(&path, None).unwrap();
    let original_time = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, b"external edit").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(
            fs::FileTimes::new().set_modified(original_time + std::time::Duration::from_secs(2)),
        )
        .unwrap();
    let result = write_text_file(
        &path,
        "local edit",
        file.encoding,
        file.bom,
        file.eol,
        Some(file.mtime_ms),
    );
    assert!(matches!(result, Err(FileError::Changed)));
    assert_eq!(fs::read(path).unwrap(), b"external edit");
}

#[cfg(windows)]
#[test]
fn windows_denied_replacement_preserves_original_and_allows_retry() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    if let Some(expected_root) = std::env::var_os("SAFESQL_TEST_EXPECT_TEMP_PREFIX") {
        assert!(
            dir.path().starts_with(expected_root),
            "一時ファイルが指定先にありません"
        );
    }
    let path = dir.path().join("置換失敗.sql");
    fs::write(&path, b"original\r\n").unwrap();
    // 別プロセスが読み書き共有は許可しつつ、削除・置換を拒否している状態。
    const SHARE_READ: u32 = 1;
    const SHARE_WRITE: u32 = 2;
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ | SHARE_WRITE)
        .open(&path)
        .unwrap();
    let result = write_text_file(
        &path,
        "changed\n",
        TextEncoding::Utf8,
        false,
        LineEnding::CrLf,
        None,
    );
    assert!(matches!(result, Err(FileError::Io(_))));
    assert_eq!(fs::read(&path).unwrap(), b"original\r\n");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    drop(lock);
    write_text_file(
        &path,
        "changed\n",
        TextEncoding::Utf8,
        false,
        LineEnding::CrLf,
        None,
    )
    .unwrap();
    assert_eq!(fs::read(path).unwrap(), b"changed\r\n");
}

#[test]
fn file_metadata_json_uses_the_ui_encoding_and_line_ending_names() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("metadata.sql");
    fs::write(&path, b"select 1;\r\n").unwrap();
    let file = read_text_file(&path, None).unwrap();
    let value = serde_json::to_value(file).unwrap();
    assert_eq!(value["encoding"], "utf8");
    assert_eq!(value["eol"], "cr_lf");
    assert!(value.get("modified_time").is_none());
}

#[test]
fn invalid_encoding_is_not_silently_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.sql");
    fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
    assert!(matches!(
        read_text_file(&path, None),
        Err(FileError::Encoding)
    ));
}

#[test]
fn changing_encoding_saves_even_if_original_is_not_valid_in_new_encoding() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("変換.sql");
    fs::write(&path, [0xff, 0xfe, b'A', 0]).unwrap();
    let file = read_text_file(&path, None).unwrap();
    write_text_file(
        &path,
        &file.text,
        TextEncoding::Utf8,
        false,
        LineEnding::Lf,
        Some(file.mtime_ms),
    )
    .unwrap();
    assert_eq!(fs::read(path).unwrap(), b"A");
}

#[test]
fn ambiguous_utf8_and_sjis_requires_explicit_selection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ambiguous.sql");
    fs::write(&path, [0xc2, 0xa2]).unwrap();
    assert!(matches!(
        read_text_file(&path, None),
        Err(FileError::Encoding)
    ));
    assert_eq!(
        read_text_file(&path, Some(TextEncoding::Utf8))
            .unwrap()
            .text,
        "¢"
    );
    assert_ne!(
        read_text_file(&path, Some(TextEncoding::ShiftJis))
            .unwrap()
            .text,
        "¢"
    );
}

#[test]
fn readonly_file_refuses_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("読み取り専用.sql");
    fs::write(&path, b"original").unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    #[cfg(windows)]
    let original_permissions = permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();
    let file = read_text_file(&path, None).unwrap();
    assert!(file.readonly);
    assert!(matches!(
        write_text_file(
            &path,
            "change",
            file.encoding,
            file.bom,
            file.eol,
            Some(file.mtime_ms)
        ),
        Err(FileError::ReadOnly)
    ));
    assert_eq!(fs::read(&path).unwrap(), b"original");
    #[cfg(windows)]
    {
        fs::set_permissions(&path, original_permissions).unwrap();
    }
}

#[test]
fn detects_external_edit_even_if_size_and_timestamp_are_restored() {
    use safesql_core::fileio::{write_text_file_checked, FileVersion};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("外部変更.sql");
    fs::write(&path, b"before").unwrap();
    let original = read_text_file(&path, None).unwrap();
    let expected = FileVersion {
        modified_time: original.modified_time,
        fingerprint: original.fingerprint,
    };
    fs::write(&path, b"edited").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(original.modified_time))
        .unwrap();
    assert!(matches!(
        write_text_file_checked(
            &path,
            "local",
            original.encoding,
            original.bom,
            original.eol,
            Some(original.mtime_ms),
            Some(expected)
        ),
        Err(FileError::Changed)
    ));
    assert_eq!(fs::read(&path).unwrap(), b"edited");
    write_text_file_checked(
        &path,
        "local",
        original.encoding,
        original.bom,
        original.eol,
        None,
        None,
    )
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"local");
}

#[test]
fn saved_version_can_be_used_for_a_subsequent_save() {
    use safesql_core::fileio::{write_text_file_checked, FileVersion};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("連続保存.sql");
    fs::write(&path, b"before").unwrap();
    let original = read_text_file(&path, None).unwrap();
    let original_version = FileVersion {
        modified_time: original.modified_time,
        fingerprint: original.fingerprint,
    };
    let first = write_text_file_checked(
        &path,
        "first",
        original.encoding,
        original.bom,
        original.eol,
        Some(original.mtime_ms),
        Some(original_version),
    )
    .unwrap();
    let second = write_text_file_checked(
        &path,
        "second",
        original.encoding,
        original.bom,
        original.eol,
        Some(first.mtime_ms),
        Some(first.version),
    )
    .unwrap();
    let loaded = read_text_file(&path, None).unwrap();
    assert_eq!(loaded.text, "second");
    assert_eq!(second.version.fingerprint, loaded.fingerprint);
    assert_eq!(second.version.modified_time, loaded.modified_time);
}

#[test]
#[ignore = "検証用の共有ドライブ上ディレクトリが必要"]
fn network_japanese_path_preserves_and_detects_external_changes() {
    use safesql_core::fileio::{write_text_file_checked, FileVersion};
    let root = std::env::var_os("SAFESQL_TEST_NETWORK_DIR").expect("専用の検証先が必要");
    let dir = tempfile::Builder::new()
        .prefix("safesql-network-")
        .tempdir_in(root)
        .unwrap();
    let path = dir.path().join("日本語の検証.sql");
    fs::write(&path, b"\xef\xbb\xbfSELECT 1;\r\n").unwrap();
    let original = read_text_file(&path, None).unwrap();
    let expected = FileVersion {
        modified_time: original.modified_time,
        fingerprint: original.fingerprint,
    };
    let saved = write_text_file_checked(
        &path,
        "SELECT 2;\n",
        original.encoding,
        original.bom,
        original.eol,
        Some(original.mtime_ms),
        Some(expected),
    )
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"\xef\xbb\xbfSELECT 2;\r\n");
    let saved = write_text_file_checked(
        &path,
        "SELECT 4;\n",
        original.encoding,
        original.bom,
        original.eol,
        Some(saved.mtime_ms),
        Some(saved.version),
    )
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"\xef\xbb\xbfSELECT 4;\r\n");
    fs::write(&path, b"\xef\xbb\xbfSELECT 3;\r\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(saved.version.modified_time))
        .unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().modified().unwrap(),
        saved.version.modified_time
    );
    let result = write_text_file_checked(
        &path,
        "SELECT 5;\n",
        original.encoding,
        original.bom,
        original.eol,
        Some(saved.mtime_ms),
        Some(saved.version),
    );
    assert!(matches!(result, Err(FileError::Changed)));
    assert_eq!(fs::read(&path).unwrap(), b"\xef\xbb\xbfSELECT 3;\r\n");
}
