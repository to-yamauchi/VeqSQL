//! Append only fixed, non-sensitive error metadata to an explicitly approved log.
use std::{
    io::Write,
    path::{Component, Path},
};

pub fn validate_path(value: &str) -> Result<(), &'static str> {
    let path = Path::new(value);
    if !path.is_absolute()
        || value.chars().any(char::is_control)
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("log"))
    {
        return Err("Invalid external log path");
    }
    Ok(())
}

pub fn append(
    path: &str,
    run_id: &str,
    code: &str,
    finished: chrono::DateTime<chrono::Utc>,
) -> Result<(), &'static str> {
    validate_path(path)?;
    if run_id.is_empty()
        || run_id.len() > 128
        || !run_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        || code.is_empty()
        || code.len() > 80
        || !code
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
    {
        return Err("Invalid log record");
    }
    let record = format!("{} run={} error={}\n", finished.to_rfc3339(), run_id, code);
    match std::fs::symlink_metadata(path) {
        Ok(info)
            if !info.is_file()
                || info.file_type().is_symlink()
                || info.len().saturating_add(record.len() as u64) > 16 * 1024 * 1024 =>
        {
            return Err("Invalid external log file")
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("Cannot inspect external log"),
    }
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)
        .map_err(|_| "Cannot open external log")?;
    file.try_lock().map_err(|_| "External log is in use")?;
    let info = file.metadata().map_err(|_| "Cannot inspect external log")?;
    if !info.is_file() || info.len().saturating_add(record.len() as u64) > 16 * 1024 * 1024 {
        return Err("Invalid external log file");
    }
    file.write_all(record.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "Cannot write external log")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn appends_only_fixed_metadata_and_never_truncates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("errors.log");
        let name = path.to_str().unwrap();
        std::fs::write(&path, b"existing\n").unwrap();
        append(name, "run-1", "QUERY_FAILED", chrono::Utc::now()).unwrap();
        let contents = std::fs::read_to_string(&path).unwrap();
        assert!(contents.starts_with("existing\n"));
        assert!(contents.contains("run=run-1 error=QUERY_FAILED"));
        assert!(append(name, "run-2", "SENSITIVE\nDATA", chrono::Utc::now()).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), contents);
        let locked = std::fs::OpenOptions::new()
            .read(true)
            .append(true)
            .open(&path)
            .unwrap();
        locked.try_lock().unwrap();
        assert!(append(name, "run-3", "QUERY_FAILED", chrono::Utc::now()).is_err());
        drop(locked);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), contents);
        assert!(validate_path(dir.path().join("x.txt").to_str().unwrap()).is_err());
    }
}
