//! Explicit, non-overwriting Excel output for approved macros.
use crate::{QueryResult, Value};
use std::{
    io::Write,
    path::{Component, Path, PathBuf},
};

/// Only the final filename may contain supported substitutions.
pub fn validate_template(template: &str) -> Result<(), &'static str> {
    let path = Path::new(template);
    if !path.is_absolute()
        || template.chars().any(char::is_control)
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx"))
    {
        return Err("Invalid Excel output path");
    }
    let file = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid Excel output path")?;
    let parent = path
        .parent()
        .and_then(|s| s.to_str())
        .ok_or("Invalid Excel output path")?;
    if parent.contains(['{', '}'])
        || file
            .replace("{datetime}", "")
            .replace("{run_id}", "")
            .contains(['{', '}'])
    {
        return Err("Invalid Excel output path");
    }
    Ok(())
}

pub fn resolved_path(
    template: &str,
    instant: chrono::DateTime<chrono::Utc>,
    run_id: &str,
) -> Result<PathBuf, &'static str> {
    validate_template(template)?;
    if run_id.is_empty()
        || run_id.len() > 128
        || !run_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("Invalid run ID");
    }
    let path = Path::new(template);
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid Excel output path")?
        .replace("{datetime}", &instant.format("%Y%m%dT%H%M%SZ").to_string())
        .replace("{run_id}", run_id);
    Ok(path.parent().ok_or("Invalid Excel output path")?.join(name))
}

pub fn encode(result: QueryResult) -> Result<Vec<u8>, &'static str> {
    if result.truncated
        || !result.warnings.is_empty()
        || result.columns.is_empty()
        || result
            .columns
            .iter()
            .any(|s| s.encode_utf16().count() > 32767)
        || result.rows.iter().any(|row| {
            row.len() != result.columns.len()
                || row.iter().any(|v| match v {
                    Value::Text(s) => s.encode_utf16().count() > 32767,
                    Value::Float(v) => !v.is_finite(),
                    Value::Bytes(_) => true,
                    _ => false,
                })
        })
    {
        return Err("Result cannot be exported exactly");
    }
    let bytes = crate::excel::to_xlsx_bytes(&[("Macro result".into(), result)])
        .map_err(|_| "Cannot encode Excel output")?;
    if bytes.len() > crate::types::MAX_SCRIPT_RESULT_BYTES {
        return Err("Excel output exceeds size limit");
    }
    Ok(bytes)
}

/// Do not truncate existing output, even if another process wins the race.
/// On a write failure the incomplete new file is intentionally retained.
pub fn create_new(path: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "Cannot create new Excel output")?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "Cannot complete Excel output")
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::{Data, Reader};
    #[test]
    fn preserves_strings_and_never_overwrites_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let template = dir.path().join("report_{datetime}_{run_id}.xlsx");
        let template = template.to_str().unwrap();
        let path = resolved_path(
            template,
            chrono::DateTime::parse_from_rfc3339("2026-11-25T12:34:56Z")
                .unwrap()
                .to_utc(),
            "abc",
        )
        .unwrap();
        let result = QueryResult {
            columns: vec!["id".into(), "text".into()],
            rows: vec![vec![
                Value::Int(9_007_199_254_740_993),
                Value::Text("=1+1".into()),
            ]],
            ..Default::default()
        };
        let bytes = encode(result).unwrap();
        create_new(&path, &bytes).unwrap();
        assert!(create_new(&path, b"do not overwrite").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let mut book: calamine::Xlsx<_> = calamine::open_workbook(&path).unwrap();
        let values = book.worksheet_range("Macro result").unwrap();
        assert_eq!(
            values.get_value((1, 0)),
            Some(&Data::String("9007199254740993".into()))
        );
        assert_eq!(values.get_value((1, 1)), Some(&Data::String("=1+1".into())));
        assert!(book.worksheet_formula("Macro result").unwrap().is_empty());
        assert!(validate_template(dir.path().join("x_{unknown}.xlsx").to_str().unwrap()).is_err());
        assert!(
            validate_template(dir.path().join("folder_{run_id}/x.xlsx").to_str().unwrap()).is_err()
        );
        assert!(encode(QueryResult {
            columns: vec!["x".into()],
            rows: vec![vec![Value::Bytes(1)]],
            ..Default::default()
        })
        .is_err());
    }
}
