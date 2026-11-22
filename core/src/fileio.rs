//! SQLファイルの文字コードと改行を保持する、UI非依存の読み書き。
use encoding_rs::SHIFT_JIS;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// 読み込みを許可する最大バイト数。
pub const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// 保存する文字コード。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextEncoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    ShiftJis,
}

/// ファイルに使う改行。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnding {
    Lf,
    CrLf,
}

/// 読み込んだテキストと保存用の属性。
#[derive(Debug, Clone, Serialize)]
pub struct TextFile {
    pub text: String,
    pub encoding: TextEncoding,
    pub bom: bool,
    pub eol: LineEnding,
    pub mtime_ms: u64,
    pub readonly: bool,
    /// 外部変更をより高精度に検出するための、読み込み時の更新日時。
    #[serde(skip)]
    pub modified_time: SystemTime,
    #[serde(skip)]
    pub fingerprint: [u8; 32],
}

/// 読み込み時または保存時の内容と更新日時。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileVersion {
    pub modified_time: SystemTime,
    pub fingerprint: [u8; 32],
}

/// 保存した内容を表す状態。
pub struct SavedFile {
    pub mtime_ms: u64,
    pub version: FileVersion,
}

/// ファイル処理に失敗した理由。
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("ファイルは50MBまで開けます")]
    TooLarge,
    #[error("文字コードを判定できません。文字コードを選択してください")]
    Encoding,
    #[error("{line}行{column}列の文字を指定の文字コードで保存できません")]
    Unmappable { line: usize, column: usize },
    #[error("ファイルが外部で変更されました")]
    Changed,
    #[error("保存処理は完了しましたが、保存後のファイルを確認できません。再保存する前に内容を確認してください")]
    SavedButUnverified,
    #[error("読み取り専用ファイルです。別名で保存してください")]
    ReadOnly,
    #[error("ファイル操作に失敗しました: {0}")]
    Io(#[from] std::io::Error),
}

fn modified_ms(metadata: &fs::Metadata) -> Result<u64, FileError> {
    Ok(metadata
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64)
}

fn verify_read_metadata(before: &fs::Metadata, after: &fs::Metadata) -> Result<(), FileError> {
    if before.len() != after.len() || before.modified()? != after.modified()? {
        return Err(FileError::Changed);
    }
    Ok(())
}

fn decode_utf16(bytes: &[u8], little: bool) -> Result<String, FileError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(FileError::Encoding);
    }
    let words = bytes.chunks_exact(2).map(|b| {
        if little {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        }
    });
    char::decode_utf16(words)
        .collect::<Result<String, _>>()
        .map_err(|_| FileError::Encoding)
}

/// ファイルを上限内で読み込み、文字コードと改行を判定する。
pub fn read_text_file(path: &Path, selected: Option<TextEncoding>) -> Result<TextFile, FileError> {
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    if metadata.len() > MAX_FILE_BYTES {
        return Err(FileError::TooLarge);
    }
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(FileError::TooLarge);
    }
    // 読み込み中の更新・置換を、保存時に正常な基準値として採用しない。
    verify_read_metadata(&metadata, &file.metadata()?)?;
    verify_read_metadata(
        &metadata,
        &fs::metadata(path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                FileError::Changed
            } else {
                FileError::Io(error)
            }
        })?,
    )?;
    let detected = if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        Some((TextEncoding::Utf8, 3))
    } else if bytes.starts_with(&[0xff, 0xfe]) {
        Some((TextEncoding::Utf16Le, 2))
    } else if bytes.starts_with(&[0xfe, 0xff]) {
        Some((TextEncoding::Utf16Be, 2))
    } else {
        None
    };
    let encoding = if let Some(encoding) = selected.or(detected.map(|x| x.0)) {
        encoding
    } else if let Ok(utf8) = std::str::from_utf8(&bytes) {
        if let Some(sjis) = SHIFT_JIS.decode_without_bom_handling_and_without_replacement(&bytes) {
            if sjis != utf8 {
                return Err(FileError::Encoding);
            }
        }
        TextEncoding::Utf8
    } else {
        TextEncoding::ShiftJis
    };
    let prefix = detected
        .filter(|x| x.0 == encoding)
        .map(|x| x.1)
        .unwrap_or(0);
    let body = &bytes[prefix..];
    let text = match encoding {
        TextEncoding::Utf8 => std::str::from_utf8(body)
            .map_err(|_| FileError::Encoding)?
            .to_owned(),
        TextEncoding::Utf16Le => decode_utf16(body, true)?,
        TextEncoding::Utf16Be => decode_utf16(body, false)?,
        TextEncoding::ShiftJis => SHIFT_JIS
            .decode_without_bom_handling_and_without_replacement(body)
            .ok_or(FileError::Encoding)?
            .into_owned(),
    };
    let eol = if text.contains("\r\n") {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    };
    let modified_time = metadata.modified()?;
    Ok(TextFile {
        text,
        encoding,
        bom: prefix != 0,
        eol,
        mtime_ms: modified_ms(&metadata)?,
        readonly: metadata.permissions().readonly(),
        modified_time,
        fingerprint: Sha256::digest(&bytes).into(),
    })
}

fn encode_text(
    text: &str,
    encoding: TextEncoding,
    bom: bool,
    eol: LineEnding,
) -> Result<Vec<u8>, FileError> {
    let normalized = text.replace("\r\n", "\n");
    let text = match eol {
        LineEnding::Lf => normalized,
        LineEnding::CrLf => normalized.replace('\n', "\r\n"),
    };
    let mut bytes = Vec::new();
    match encoding {
        TextEncoding::Utf8 => {
            if bom {
                bytes.extend_from_slice(&[0xef, 0xbb, 0xbf]);
            }
            bytes.extend_from_slice(text.as_bytes());
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            let little = encoding == TextEncoding::Utf16Le;
            if bom {
                bytes.extend_from_slice(if little { &[0xff, 0xfe] } else { &[0xfe, 0xff] });
            }
            for word in text.encode_utf16() {
                bytes.extend_from_slice(&if little {
                    word.to_le_bytes()
                } else {
                    word.to_be_bytes()
                });
            }
        }
        TextEncoding::ShiftJis => {
            let (encoded, _, errors) = SHIFT_JIS.encode(&text);
            let roundtrip = SHIFT_JIS.decode_without_bom_handling_and_without_replacement(&encoded);
            if errors || roundtrip.as_deref() != Some(text.as_str()) {
                let mut line = 1;
                let mut column = 1;
                for ch in text.chars() {
                    let mut buf = [0u8; 4];
                    let original = ch.encode_utf8(&mut buf);
                    let (part, _, failed) = SHIFT_JIS.encode(original);
                    if failed
                        || SHIFT_JIS
                            .decode_without_bom_handling_and_without_replacement(&part)
                            .as_deref()
                            != Some(original)
                    {
                        return Err(FileError::Unmappable { line, column });
                    }
                    if ch == '\n' {
                        line += 1;
                        column = 1;
                    } else if ch != '\r' {
                        column += 1;
                    }
                }
                return Err(FileError::Encoding);
            }
            bytes.extend_from_slice(&encoded);
        }
    }
    Ok(bytes)
}

fn stage_file(
    parent: &Path,
    write: impl FnOnce(&mut tempfile::NamedTempFile) -> std::io::Result<()>,
) -> Result<tempfile::NamedTempFile, FileError> {
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    write(&mut temp)?;
    temp.flush()?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

fn read_version(path: &Path) -> Result<SavedFile, FileError> {
    let mut file = File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            FileError::Changed
        } else {
            FileError::Io(error)
        }
    })?;
    let before = file.metadata()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    verify_read_metadata(&before, &file.metadata()?)?;
    let after = fs::metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            FileError::Changed
        } else {
            FileError::Io(error)
        }
    })?;
    verify_read_metadata(&before, &after)?;
    Ok(SavedFile {
        mtime_ms: modified_ms(&after)?,
        version: FileVersion {
            modified_time: after.modified()?,
            fingerprint: hasher.finalize().into(),
        },
    })
}

fn verify_version(path: &Path, expected: FileVersion) -> Result<(), FileError> {
    if read_version(path)?.version != expected {
        return Err(FileError::Changed);
    }
    Ok(())
}

fn verify_saved_file(path: &Path, expected: [u8; 32]) -> Result<SavedFile, FileError> {
    let saved = read_version(path).map_err(|_| FileError::SavedButUnverified)?;
    if saved.version.fingerprint != expected {
        return Err(FileError::SavedButUnverified);
    }
    Ok(saved)
}

/// 同じフォルダーの一時ファイルから置き換えてテキストを保存する。
/// `expected_mtime_ms` が指定された場合、既存ファイルの変更を確認する。
pub fn write_text_file(
    path: &Path,
    text: &str,
    encoding: TextEncoding,
    bom: bool,
    eol: LineEnding,
    expected_mtime_ms: Option<u64>,
) -> Result<u64, FileError> {
    Ok(write_text_file_checked(path, text, encoding, bom, eol, expected_mtime_ms, None)?.mtime_ms)
}

/// 指定された内容と更新日時を保存直前に照合する。
pub fn write_text_file_checked(
    path: &Path,
    text: &str,
    encoding: TextEncoding,
    bom: bool,
    eol: LineEnding,
    expected_mtime_ms: Option<u64>,
    expected_version: Option<FileVersion>,
) -> Result<SavedFile, FileError> {
    let bytes = encode_text(text, encoding, bom, eol)?;
    let existing = match fs::metadata(path) {
        Ok(m) => Some(m),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if let Some(metadata) = &existing {
        if metadata.permissions().readonly() {
            return Err(FileError::ReadOnly);
        }
        if expected_mtime_ms
            .is_some_and(|expected| modified_ms(metadata).map_or(true, |actual| actual != expected))
        {
            return Err(FileError::Changed);
        }
    } else if expected_mtime_ms.is_some() {
        return Err(FileError::Changed);
    }
    if let Some(expected) = expected_version {
        verify_version(path, expected)?;
    }
    // CP932には同じ文字に対応する複数のバイト列がある。変更なしの保存では
    // 再エンコードせず、選択時と同じバイト列を維持する。
    if let Some(expected) = expected_mtime_ms {
        match read_text_file(path, Some(encoding)) {
            Ok(original) => {
                if original.mtime_ms != expected {
                    return Err(FileError::Changed);
                }
                if original.bom == bom
                    && original.eol == eol
                    && original.text.replace("\r\n", "\n") == text.replace("\r\n", "\n")
                {
                    if let Some(expected) = expected_version {
                        verify_version(path, expected)?;
                    }
                    return Ok(SavedFile {
                        mtime_ms: original.mtime_ms,
                        version: FileVersion {
                            modified_time: original.modified_time,
                            fingerprint: original.fingerprint,
                        },
                    });
                }
            }
            Err(FileError::Encoding | FileError::TooLarge) => {} // 異なる文字コードや50MB超の保存済みファイル。
            Err(error) => return Err(error),
        }
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = stage_file(parent, |file| file.write_all(&bytes))?;
    if let Some(expected) = expected_mtime_ms {
        if fs::metadata(path).ok().and_then(|m| modified_ms(&m).ok()) != Some(expected) {
            return Err(FileError::Changed);
        }
    }
    if let Some(expected) = expected_version {
        verify_version(path, expected)?;
    }
    let fingerprint: [u8; 32] = Sha256::digest(&bytes).into();
    temp.persist(path).map_err(|e| FileError::Io(e.error))?;
    // ネットワークドライブでは置換後に更新日時が変更されることがある。
    // 保存したバイト列を確認した上で、置換後の実ファイルの日時を使う。
    verify_saved_file(path, fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_or_missing_file_after_save_is_reported_as_unverified() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("確認.sql");
        fs::write(&path, b"external").unwrap();
        let expected = Sha256::digest(b"saved").into();
        assert!(matches!(
            verify_saved_file(&path, expected),
            Err(FileError::SavedButUnverified)
        ));
        assert_eq!(fs::read(&path).unwrap(), b"external");
        fs::remove_file(&path).unwrap();
        assert!(matches!(
            verify_saved_file(&path, expected),
            Err(FileError::SavedButUnverified)
        ));
    }

    #[test]
    fn detects_file_change_during_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("変更.sql");
        fs::write(&path, b"before").unwrap();
        let file = File::open(&path).unwrap();
        let before = file.metadata().unwrap();
        assert!(verify_read_metadata(&before, &file.metadata().unwrap()).is_ok());
        fs::write(&path, b"changed length").unwrap();
        assert!(matches!(
            verify_read_metadata(&before, &file.metadata().unwrap()),
            Err(FileError::Changed)
        ));
    }

    #[test]
    fn failed_partial_staging_does_not_replace_original() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("元.sql");
        fs::write(&path, b"original").unwrap();
        let staged = stage_file(dir.path(), |file| {
            file.write_all(b"partial")?;
            Err(std::io::Error::other("simulated write failure"))
        });
        assert!(staged.is_err());
        assert_eq!(fs::read(path).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
