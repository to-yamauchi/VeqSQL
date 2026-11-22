//! 実行結果のExcel出力。
use crate::error::{Error, Result};
use crate::types::{QueryResult, Value};
use rust_xlsxwriter::{Color, Format, FormatBorder, Workbook};
use std::collections::HashSet;
use unicode_width::UnicodeWidthStr;

/// 1件のSELECTについて、記録した前後の結果とキー列。
#[derive(Debug, serde::Deserialize)]
pub struct EvidencePair {
    pub title: String,
    pub before: QueryResult,
    pub after: QueryResult,
    pub keys: Vec<usize>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ExportMetadata {
    pub connection: String,
    pub database: String,
    pub kind: String,
}

#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportLanguage {
    #[default]
    Ja,
    En,
}

impl ExportLanguage {
    fn label(self, ja: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::Ja => ja,
            Self::En => en,
        }
    }
}

fn metadata_lines(meta: &ExportMetadata, timestamp: &str, language: ExportLanguage) -> [String; 2] {
    [
        format!("{}: {timestamp}", language.label("出力日時", "Exported at")),
        format!(
            "{}: {} / {}: {} / DB: {}",
            language.label("接続先", "Connection"),
            meta.connection,
            language.label("種類", "Type"),
            meta.kind,
            meta.database
        ),
    ]
}

/// 比較結果を前後の表として縦に配置する。
pub fn evidence_to_xlsx_bytes(pairs: &[EvidencePair], separate_sheets: bool) -> Result<Vec<u8>> {
    evidence_to_xlsx_bytes_with_metadata(pairs, separate_sheets, None)
}

pub fn evidence_to_xlsx_bytes_with_metadata(
    pairs: &[EvidencePair],
    separate_sheets: bool,
    metadata: Option<&[ExportMetadata]>,
) -> Result<Vec<u8>> {
    evidence_to_xlsx_bytes_localized(pairs, separate_sheets, metadata, ExportLanguage::Ja)
}

pub fn evidence_to_xlsx_bytes_localized(
    pairs: &[EvidencePair],
    separate_sheets: bool,
    metadata: Option<&[ExportMetadata]>,
    language: ExportLanguage,
) -> Result<Vec<u8>> {
    use rust_xlsxwriter::Worksheet;

    fn value(sheet: &mut Worksheet, row: u32, col: u16, v: &Value, format: &Format) -> Result<()> {
        match v {
            Value::Null => {
                sheet.write_blank(row, col, format).map_err(export_error)?;
            }
            Value::Bool(v) => {
                sheet
                    .write_boolean_with_format(row, col, *v, format)
                    .map_err(export_error)?;
            }
            Value::Int(v) if v.unsigned_abs() > 999_999_999_999_999 => {
                sheet
                    .write_string_with_format(row, col, v.to_string(), format)
                    .map_err(export_error)?;
            }
            Value::Int(v) => {
                sheet
                    .write_number_with_format(row, col, *v as f64, format)
                    .map_err(export_error)?;
            }
            Value::Float(v) => {
                sheet
                    .write_number_with_format(row, col, *v, format)
                    .map_err(export_error)?;
            }
            Value::Text(v) => {
                sheet
                    .write_string_with_format(row, col, text(v), format)
                    .map_err(export_error)?;
            }
            Value::Bytes(_) => {
                return Err(Error::Export("バイナリ値は内容を比較できません".into()))
            }
        }
        Ok(())
    }

    if pairs.is_empty() {
        return Err(Error::Export("比較する結果がありません".into()));
    }
    let mut workbook = Workbook::new();
    let mut used = HashSet::new();
    let mut sheet_index = 0usize;
    let mut row = 0usize;
    let mut total = 0usize;
    let header = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xE8E8E8));
    let normal = Format::new();
    let changed = Format::new().set_background_color(Color::RGB(0xFFF2CC));
    let deleted = Format::new().set_background_color(Color::RGB(0xFCE8E6));
    let added = Format::new().set_background_color(Color::RGB(0xD9EAD3));
    let timestamp = chrono::Local::now()
        .format("%Y-%m-%d %H:%M:%S %:z")
        .to_string();
    if metadata.is_some_and(|m| m.len() != pairs.len()) {
        return Err(Error::Export("接続情報の件数が結果と一致しません".into()));
    }
    for (i, pair) in pairs.iter().enumerate() {
        if [&pair.before, &pair.after].iter().any(|result| {
            result
                .columns
                .iter()
                .any(|column| exceeds_text_limit(column))
                || result
                    .rows
                    .iter()
                    .flatten()
                    .any(|value| matches!(value, Value::Text(text) if exceeds_text_limit(text)))
        }) {
            return Err(Error::Export(
                "Excelのセル文字数上限を超える値があるため、比較エビデンスを正確に出力できません"
                    .into(),
            ));
        }
        let comparison = crate::comparison::compare(&pair.before, &pair.after, &pair.keys)?;
        if pair.before.columns.len() > MAX_COLS {
            return Err(Error::Export("列数がExcelの上限を超えています".into()));
        }
        total = total
            .checked_add(pair.before.rows.len())
            .and_then(|n| n.checked_add(pair.after.rows.len()))
            .ok_or_else(|| Error::Export("出力行数が多すぎます".into()))?;
        if total > MAX_TOTAL_ROWS {
            return Err(Error::Export(
                "出力できる行数の合計は100万行までです".into(),
            ));
        }
        if separate_sheets || i == 0 {
            workbook
                .add_worksheet()
                .set_name(unique_name(
                    if separate_sheets {
                        &pair.title
                    } else {
                        language.label("比較結果", "Comparison")
                    },
                    &mut used,
                ))
                .map_err(export_error)?;
            sheet_index = i * usize::from(separate_sheets);
            row = 0;
        }
        let needed = pair
            .before
            .rows
            .len()
            .checked_add(pair.after.rows.len())
            .and_then(|n| n.checked_add(if metadata.is_some() { 9 } else { 7 }))
            .ok_or_else(|| Error::Export("出力行数が多すぎます".into()))?;
        if row.checked_add(needed).is_none_or(|end| end > 1_048_576) {
            return Err(Error::Export(
                "比較結果が1シートの行数上限を超えています。シートを分けるか対象を減らしてください"
                    .into(),
            ));
        }
        let sheet = workbook
            .worksheet_from_index(sheet_index)
            .map_err(export_error)?;
        if let Some(meta) = metadata {
            for line in metadata_lines(&meta[i], &timestamp, language) {
                sheet
                    .write_string_with_format(row as u32, 0, text(&line), &header)
                    .map_err(export_error)?;
                row += 1;
            }
        }
        sheet
            .write_string_with_format(row as u32, 0, text(&pair.title), &header)
            .map_err(export_error)?;
        row += 1;
        for (label, data, marks, unmatched) in [
            (
                language.label("変更前", "Before"),
                &pair.before,
                &comparison.before,
                &deleted,
            ),
            (
                language.label("変更後", "After"),
                &pair.after,
                &comparison.after,
                &added,
            ),
        ] {
            sheet
                .write_string_with_format(row as u32, 0, label, &header)
                .map_err(export_error)?;
            row += 1;
            for (col, name) in data.columns.iter().enumerate() {
                sheet
                    .write_string_with_format(row as u32, col as u16, text(name), &header)
                    .map_err(export_error)?;
                let width = UnicodeWidthStr::width(name.as_str()).clamp(8, 60) as f64;
                sheet
                    .set_column_width(col as u16, width)
                    .map_err(export_error)?;
            }
            row += 1;
            for (values, mark) in data.rows.iter().zip(marks) {
                for (col, v) in values.iter().enumerate() {
                    let format = if mark.counterpart.is_none() {
                        unmatched
                    } else if mark.changed[col] {
                        &changed
                    } else {
                        &normal
                    };
                    value(sheet, row as u32, col as u16, v, format)?;
                }
                row += 1;
            }
            row += 1;
        }
    }
    workbook.save_to_buffer().map_err(export_error)
}

const MAX_ROWS: usize = 1_048_575;
const MAX_TOTAL_ROWS: usize = 1_000_000;
const MAX_COLS: usize = 16_384;
const MAX_TEXT: usize = 32_767;
const SUFFIX: &str = "…(切り詰め)";

fn export_error(e: impl std::fmt::Display) -> Error {
    Error::Export(format!("Excel出力に失敗しました: {e}"))
}
fn unique_name(input: &str, used: &mut HashSet<String>) -> String {
    let cleaned: String = input
        .chars()
        .map(|c| if "[]:*?/\\".contains(c) { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim_matches('\'');
    let base = if cleaned.is_empty() {
        "Sheet1"
    } else {
        cleaned
    };
    let mut n = 1usize;
    loop {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let stem = utf16_prefix(base, 31usize.saturating_sub(suffix.encode_utf16().count()));
        // 切り詰めによってアポストロフィが末尾に現れる場合も除去する。
        let stem = stem.trim_matches('\'');
        let name = format!(
            "{}{}",
            if stem.is_empty() { "Sheet1" } else { stem },
            suffix
        );
        if used.insert(name.to_lowercase()) {
            return name;
        }
        n += 1;
    }
}
fn text(s: &str) -> String {
    if !exceeds_text_limit(s) {
        s.to_owned()
    } else {
        format!(
            "{}{SUFFIX}",
            utf16_prefix(s, MAX_TEXT - SUFFIX.encode_utf16().count())
        )
    }
}
fn exceeds_text_limit(s: &str) -> bool {
    s.encode_utf16().nth(MAX_TEXT).is_some()
}

// A supplementary character uses two UTF-16 units; never split its surrogate pair.
fn utf16_prefix(s: &str, limit: usize) -> &str {
    let mut units = 0;
    for (offset, c) in s.char_indices() {
        units += c.len_utf16();
        if units > limit {
            return &s[..offset];
        }
    }
    s
}
/// 複数の結果を1ブックにしてバイト列で返す。
pub fn to_xlsx_bytes(sheets: &[(String, QueryResult)]) -> Result<Vec<u8>> {
    build(sheets, MAX_ROWS)
}
fn build(sheets: &[(String, QueryResult)], limit: usize) -> Result<Vec<u8>> {
    build_with_metadata(sheets, limit, None, ExportLanguage::Ja)
}

pub fn to_xlsx_bytes_with_metadata(
    sheets: &[(String, QueryResult)],
    metadata: &[ExportMetadata],
) -> Result<Vec<u8>> {
    to_xlsx_bytes_localized(sheets, metadata, ExportLanguage::Ja)
}

pub fn to_xlsx_bytes_localized(
    sheets: &[(String, QueryResult)],
    metadata: &[ExportMetadata],
    language: ExportLanguage,
) -> Result<Vec<u8>> {
    build_with_metadata(sheets, MAX_ROWS, Some(metadata), language)
}

fn build_with_metadata(
    sheets: &[(String, QueryResult)],
    limit: usize,
    metadata: Option<&[ExportMetadata]>,
    language: ExportLanguage,
) -> Result<Vec<u8>> {
    validate_total_rows(sheets, MAX_TOTAL_ROWS)?;
    if metadata.is_some_and(|m| m.len() != sheets.len()) {
        return Err(Error::Export("接続情報の件数が結果と一致しません".into()));
    }
    let timestamp = chrono::Local::now()
        .format("%Y-%m-%d %H:%M:%S %:z")
        .to_string();
    let mut workbook = Workbook::new();
    let mut used = HashSet::new();
    let header = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xE8E8E8))
        .set_border_bottom(FormatBorder::Thin);
    let mut count = 0;
    for (sheet_index, (name, result)) in sheets.iter().enumerate() {
        if result.columns.is_empty() {
            continue;
        }
        if result.columns.len() > MAX_COLS {
            return Err(Error::Export("列数がExcelの上限を超えています".into()));
        }
        let mut notices = result.warnings.clone();
        if result.truncated {
            notices.insert(
                0,
                language
                    .label(
                        "結果が上限で打ち切られています。",
                        "Results were truncated at the limit.",
                    )
                    .into(),
            );
        }
        if result
            .columns
            .iter()
            .any(|column| exceeds_text_limit(column))
            || result
                .rows
                .iter()
                .flatten()
                .any(|value| matches!(value, Value::Text(text) if exceeds_text_limit(text)))
        {
            notices.push(
                language
                    .label(
                        "Excelのセル文字数上限により長い値を切り詰めています。",
                        "Long values were truncated at Excel's cell text limit.",
                    )
                    .into(),
            );
        }
        let offset = if metadata.is_some() { 2 } else { 0 } + usize::from(!notices.is_empty());
        let limit = limit.min(MAX_ROWS - offset);
        let chunks = result.rows.len().max(1).div_ceil(limit);
        for part in 0..chunks {
            let title = if part == 0 {
                name.clone()
            } else {
                format!("{name} ({})", part + 1)
            };
            let title = unique_name(&title, &mut used);
            let sheet = workbook.add_worksheet();
            sheet.set_name(&title).map_err(export_error)?;
            if let Some(meta) = metadata {
                for (i, line) in metadata_lines(&meta[sheet_index], &timestamp, language)
                    .iter()
                    .enumerate()
                {
                    sheet
                        .write_string_with_format(i as u32, 0, text(line), &header)
                        .map_err(export_error)?;
                }
            }
            if !notices.is_empty() {
                let row = if metadata.is_some() { 2 } else { 0 };
                sheet
                    .write_string_with_format(
                        row,
                        0,
                        text(&format!(
                            "{}: {}",
                            language.label("注意", "Warning"),
                            notices.join("\n")
                        )),
                        &header,
                    )
                    .map_err(export_error)?;
            }
            sheet
                .set_freeze_panes((offset + 1) as u32, 0)
                .map_err(export_error)?;
            let start = part * limit;
            let end = (start + limit).min(result.rows.len());
            let rows = result.rows.get(start..end).unwrap_or(&[]);
            sheet
                .autofilter(
                    offset as u32,
                    0,
                    (rows.len() + offset) as u32,
                    (result.columns.len() - 1) as u16,
                )
                .map_err(export_error)?;
            for (i, column) in result.columns.iter().enumerate() {
                let col = i as u16;
                sheet
                    .write_string_with_format(offset as u32, col, text(column), &header)
                    .map_err(export_error)?;
                let mut width = UnicodeWidthStr::width(column.as_str());
                for row in rows.iter().take(1000) {
                    if let Some(value) = row.get(i) {
                        width = width.max(UnicodeWidthStr::width(value.display().as_str()));
                    }
                }
                sheet
                    .set_column_width(col, width.clamp(8, 60) as f64)
                    .map_err(export_error)?;
            }
            for (i, row) in rows.iter().enumerate() {
                for (j, value) in row.iter().take(result.columns.len()).enumerate() {
                    let r = (i + 1 + offset) as u32;
                    let c = j as u16;
                    match value {
                        Value::Null => (),
                        Value::Bool(v) => {
                            sheet.write_boolean(r, c, *v).map_err(export_error)?;
                        }
                        Value::Int(v) if v.unsigned_abs() <= 999_999_999_999_999 => {
                            sheet.write_number(r, c, *v as f64).map_err(export_error)?;
                        }
                        Value::Float(v) if v.is_finite() => {
                            sheet.write_number(r, c, *v).map_err(export_error)?;
                        }
                        _ => {
                            let value = match value {
                                Value::Text(v) => text(v),
                                Value::Float(v) if v.is_nan() => "NaN".into(),
                                Value::Float(v) if v.is_sign_negative() => "-Inf".into(),
                                Value::Float(_) => "Inf".into(),
                                _ => value.display(),
                            };
                            sheet.write_string(r, c, value).map_err(export_error)?;
                        }
                    }
                }
            }
            count += 1;
        }
    }
    if count == 0 {
        return Err(Error::Export("出力できる結果がありません".into()));
    }
    workbook.save_to_buffer().map_err(export_error)
}

fn validate_total_rows(sheets: &[(String, QueryResult)], limit: usize) -> Result<()> {
    let mut total = 0usize;
    for (_, result) in sheets
        .iter()
        .filter(|(_, result)| !result.columns.is_empty())
    {
        total = total
            .checked_add(result.rows.len())
            .ok_or_else(|| Error::Export("出力できる行数の合計は100万行までです".into()))?;
        if total > limit {
            return Err(Error::Export(
                "出力できる行数の合計は100万行までです".into(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;
    fn result(columns: &[&str], rows: Vec<Vec<Value>>) -> QueryResult {
        QueryResult {
            columns: columns.iter().map(|s| s.to_string()).collect(),
            rows,
            ..Default::default()
        }
    }
    fn read(bytes: Vec<u8>) -> Xlsx<Cursor<Vec<u8>>> {
        Xlsx::new(Cursor::new(bytes)).unwrap()
    }
    #[test]
    fn english_export_localizes_headers_and_preserves_data() {
        let before = result(
            &["顧客ID", "名前"],
            vec![vec![Value::Int(1), Value::Text("変更前".into())]],
        );
        let after = result(
            &["顧客ID", "名前"],
            vec![vec![Value::Int(1), Value::Text("変更後".into())]],
        );
        let meta = [ExportMetadata {
            connection: "顧客DB".into(),
            database: "test".into(),
            kind: "sqlite".into(),
        }];
        let pair = EvidencePair {
            title: "顧客参照".into(),
            before: before.clone(),
            after,
            keys: vec![0],
        };
        let mut book = read(
            evidence_to_xlsx_bytes_localized(&[pair], false, Some(&meta), ExportLanguage::En)
                .unwrap(),
        );
        let sheet = book.worksheet_range("Comparison").unwrap();
        assert!(
            matches!(sheet.get_value((0, 0)), Some(Data::String(s)) if s.starts_with("Exported at: "))
        );
        assert_eq!(
            sheet.get_value((1, 0)),
            Some(&Data::String(
                "Connection: 顧客DB / Type: sqlite / DB: test".into()
            ))
        );
        assert_eq!(
            sheet.get_value((3, 0)),
            Some(&Data::String("Before".into()))
        );
        assert_eq!(
            sheet.get_value((5, 1)),
            Some(&Data::String("変更前".into()))
        );
        assert!(sheet
            .rows()
            .flatten()
            .any(|v| v == &Data::String("After".into())));
        let mut book = read(
            to_xlsx_bytes_localized(&[("Result 1".into(), before)], &meta, ExportLanguage::En)
                .unwrap(),
        );
        assert_eq!(
            book.worksheet_range("Result 1").unwrap().get_value((2, 0)),
            Some(&Data::String("顧客ID".into()))
        );
    }
    #[test]
    fn warnings_and_truncation_are_preserved_on_each_exported_sheet() {
        let mut query = result(
            &["id"],
            vec![
                vec![Value::Int(1)],
                vec![Value::Int(2)],
                vec![Value::Int(3)],
            ],
        );
        query.truncated = true;
        query.warnings.push("同一時点とは限りません".into());
        let sheets = vec![("結合結果".into(), query)];
        let meta = vec![ExportMetadata {
            connection: "A, B".into(),
            database: "SQLite".into(),
            kind: "複数DB結合".into(),
        }];
        let mut book =
            read(build_with_metadata(&sheets, 2, Some(&meta), ExportLanguage::Ja).unwrap());
        assert_eq!(book.sheet_names().len(), 2);
        for name in ["結合結果", "結合結果 (2)"] {
            let sheet = book.worksheet_range(name).unwrap();
            assert!(
                matches!(sheet.get_value((2, 0)), Some(Data::String(s)) if s.contains("打ち切られています") && s.contains("同一時点とは限りません"))
            );
            assert_eq!(sheet.get_value((3, 0)), Some(&Data::String("id".into())));
        }
        assert_eq!(
            book.worksheet_range("結合結果 (2)")
                .unwrap()
                .get_value((4, 0)),
            Some(&Data::Float(3.0))
        );
    }
    #[test]
    fn oracle_worker_warning_is_visible_in_excel() {
        let mut query = result(&["label"], vec![vec![Value::Text("?".into())]]);
        query
            .warnings
            .push(crate::types::ORACLE_WORKER_TEXT_WARNING.into());
        let mut book = read(to_xlsx_bytes(&[("Oracle".into(), query)]).unwrap());
        let sheet = book.worksheet_range("Oracle").unwrap();
        assert!(sheet.rows().flatten().any(|cell| matches!(cell, Data::String(text) if text.contains(crate::types::ORACLE_WORKER_TEXT_WARNING))));
    }
    #[test]
    fn evidence_exports_both_layouts_with_safe_values() {
        let pair = || EvidencePair {
            title: "SELECT users".into(),
            before: result(
                &["id", "name"],
                vec![vec![Value::Int(1), Value::Text("旧".into())]],
            ),
            after: result(
                &["id", "name"],
                vec![vec![Value::Int(1), Value::Text("=1+1".into())]],
            ),
            keys: vec![0],
        };
        let pairs = vec![pair(), pair()];
        let mut separate = read(evidence_to_xlsx_bytes(&pairs, true).unwrap());
        assert_eq!(separate.sheet_names().len(), 2);
        let range = separate.worksheet_range_at(0).unwrap().unwrap();
        assert_eq!(
            range.get_value((1, 0)),
            Some(&Data::String("変更前".into()))
        );
        assert_eq!(range.get_value((3, 1)), Some(&Data::String("旧".into())));
        assert_eq!(
            range.get_value((5, 0)),
            Some(&Data::String("変更後".into()))
        );
        assert_eq!(range.get_value((7, 1)), Some(&Data::String("=1+1".into())));
        let mut combined = read(evidence_to_xlsx_bytes(&pairs, false).unwrap());
        assert_eq!(combined.sheet_names().len(), 1);
        let range = combined.worksheet_range_at(0).unwrap().unwrap();
        assert_eq!(
            range.get_value((9, 0)),
            Some(&Data::String("SELECT users".into()))
        );
    }
    #[test]
    fn evidence_headers_show_timestamp_and_each_connection_in_combined_sheet() {
        let pair = || EvidencePair {
            title: "照合".into(),
            before: result(&["id"], vec![vec![Value::Int(1)]]),
            after: result(&["id"], vec![vec![Value::Int(1)]]),
            keys: vec![0],
        };
        let metadata = vec![
            ExportMetadata {
                connection: "本番".into(),
                database: "sales".into(),
                kind: "postgres".into(),
            },
            ExportMetadata {
                connection: "検証".into(),
                database: "sample.db".into(),
                kind: "sqlite".into(),
            },
        ];
        let mut book = read(
            evidence_to_xlsx_bytes_with_metadata(&[pair(), pair()], false, Some(&metadata))
                .unwrap(),
        );
        let sheet = book.worksheet_range("比較結果").unwrap();
        assert!(
            matches!(sheet.get_value((0,0)), Some(Data::String(s)) if s.starts_with("出力日時: "))
        );
        assert!(
            matches!(sheet.get_value((1,0)), Some(Data::String(s)) if s.contains("sales") && s.contains("postgres"))
        );
        assert!(
            matches!(sheet.get_value((11,0)), Some(Data::String(s)) if s.starts_with("出力日時: "))
        );
        assert!(
            matches!(sheet.get_value((12,0)), Some(Data::String(s)) if s.contains("sample.db"))
        );
    }
    #[test]
    fn sixteen_digit_integer_survives_normal_and_evidence_excel() {
        let integer = 9_007_199_254_740_993_i64;
        let source = result(&["id"], vec![vec![Value::Int(integer)]]);
        let json = serde_json::to_string(&source).unwrap();
        let restored: QueryResult = serde_json::from_str(&json).unwrap();
        let mut normal = read(to_xlsx_bytes(&[("test".into(), restored.clone())]).unwrap());
        assert_eq!(
            normal.worksheet_range("test").unwrap().get_value((1, 0)),
            Some(&Data::String(integer.to_string()))
        );
        let pair = EvidencePair {
            title: "比較".into(),
            before: restored.clone(),
            after: restored,
            keys: vec![0],
        };
        let mut evidence = read(evidence_to_xlsx_bytes(&[pair], true).unwrap());
        assert_eq!(
            evidence.worksheet_range("比較").unwrap().get_value((3, 0)),
            Some(&Data::String(integer.to_string()))
        );
    }
    #[test]
    #[ignore = "xlsxのXML書式検査にPython標準ライブラリが必要"]
    fn evidence_file_marks_changed_added_and_deleted_cells() {
        use std::io::Write;
        use std::process::Stdio;
        let item = |id, name: &str| vec![Value::Int(id), Value::Text(name.into())];
        let pair = EvidencePair {
            title: "comparison".into(),
            before: result(
                &["id", "name"],
                vec![item(1, "old"), item(2, "same"), item(3, "deleted")],
            ),
            after: result(
                &["id", "name"],
                vec![item(2, "same"), item(1, "new"), item(4, "added")],
            ),
            keys: vec![0],
        };
        let bytes = evidence_to_xlsx_bytes(&[pair], true).unwrap();
        let script = r#"
import io, sys, zipfile, xml.etree.ElementTree as E
z = zipfile.ZipFile(io.BytesIO(sys.stdin.buffer.read()))
n = {'x': 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'}
styles = E.fromstring(z.read('xl/styles.xml'))
fills = styles.find('x:fills', n)
xfs = styles.find('x:cellXfs', n)
sheet = E.fromstring(z.read('xl/worksheets/sheet1.xml'))
cells = {c.attrib['r']: c for c in sheet.findall('.//x:c', n)}
def color(addr):
    xf = xfs[int(cells[addr].attrib.get('s', '0'))]
    fg = fills[int(xf.attrib.get('fillId', '0'))].find('x:patternFill/x:fgColor', n)
    return None if fg is None else fg.attrib.get('rgb')
assert color('B4') == 'FFFFF2CC' and color('B11') == 'FFFFF2CC'
assert color('A6') == 'FFFCE8E6' and color('B6') == 'FFFCE8E6'
assert color('A12') == 'FFD9EAD3' and color('B12') == 'FFD9EAD3'
assert color('A4') not in ('FFFFF2CC', 'FFFCE8E6', 'FFD9EAD3')
assert color('B5') not in ('FFFFF2CC', 'FFFCE8E6', 'FFD9EAD3')
"#;
        let mut child = std::process::Command::new("python")
            .args(["-c", script])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&bytes).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    #[test]
    fn total_rows_are_limited_across_exported_sheets() {
        let sheets = vec![
            ("first".into(), result(&["n"], vec![vec![]; 2])),
            ("second".into(), result(&["n"], vec![vec![]; 1])),
            ("update".into(), result(&[], vec![vec![]; 10])),
        ];
        assert!(validate_total_rows(&sheets, 3).is_ok());
        assert!(matches!(
            validate_total_rows(&sheets, 2),
            Err(Error::Export(_))
        ));

        let oversized = vec![(
            "large".into(),
            result(&["n"], vec![vec![]; MAX_TOTAL_ROWS + 1]),
        )];
        assert!(matches!(to_xlsx_bytes(&oversized), Err(Error::Export(_))));
    }
    #[test]
    fn types_and_safe_strings_round_trip() {
        let rows = vec![
            vec![Value::Int(5), Value::Float(1.5), Value::Text("=1+1".into())],
            vec![Value::Null, Value::Bool(true), Value::Text("日本語".into())],
            vec![
                Value::Int(9_007_199_254_740_993),
                Value::Float(f64::INFINITY),
                Value::Bytes(3),
            ],
        ];
        let bytes =
            to_xlsx_bytes(&[("結果".into(), result(&["番号", "値", "文字"], rows))]).unwrap();
        let mut book = read(bytes);
        let range = book.worksheet_range("結果").unwrap();
        assert_eq!(range.get_value((0, 0)), Some(&Data::String("番号".into())));
        assert_eq!(range.get_value((1, 0)), Some(&Data::Float(5.0)));
        assert_eq!(range.get_value((1, 1)), Some(&Data::Float(1.5)));
        assert_eq!(range.get_value((1, 2)), Some(&Data::String("=1+1".into())));
        assert_eq!(range.get_value((2, 1)), Some(&Data::Bool(true)));
        assert_eq!(
            range.get_value((2, 2)),
            Some(&Data::String("日本語".into()))
        );
        assert_eq!(
            range.get_value((3, 0)),
            Some(&Data::String("9007199254740993".into()))
        );
        assert_eq!(range.get_value((3, 1)), Some(&Data::String("Inf".into())));
        assert_eq!(
            range.get_value((3, 2)),
            Some(&Data::String("<BINARY 3 bytes>".into()))
        );
        assert!(book
            .worksheet_formula("結果")
            .unwrap()
            .get_value((1, 2))
            .is_none_or(String::is_empty));
    }
    #[test]
    fn names_empty_and_split() {
        let r = result(
            &["x"],
            vec![
                vec![Value::Int(1)],
                vec![Value::Int(2)],
                vec![Value::Int(3)],
            ],
        );
        let sheets = vec![
            ("a/b:c?".into(), r.clone()),
            ("A_B_C_".into(), result(&["x"], vec![])),
            ("あ".repeat(32), r.clone()),
        ];
        let mut book = read(to_xlsx_bytes(&sheets).unwrap());
        assert_eq!(book.sheet_names()[0], "a_b_c_");
        assert_eq!(book.sheet_names()[1], "A_B_C_ (2)");
        assert_eq!(book.sheet_names()[2].chars().count(), 31);
        let headers_only = book.worksheet_range("A_B_C_ (2)").unwrap();
        assert_eq!(
            headers_only.get_value((0, 0)),
            Some(&Data::String("x".into()))
        );
        assert!(headers_only.get_value((1, 0)).is_none());
        let mut split = read(build(&[("分割".into(), r)], 2).unwrap());
        assert_eq!(split.sheet_names(), &["分割", "分割 (2)"]);
        assert_eq!(
            split.worksheet_range("分割 (2)").unwrap().get_value((1, 0)),
            Some(&Data::Float(3.0))
        );
        assert!(matches!(
            to_xlsx_bytes(&[("空".into(), QueryResult::default())]),
            Err(Error::Export(_))
        ));
    }
    #[test]
    fn apostrophe_at_truncated_end_is_removed() {
        let name = format!("{}'tail", "a".repeat(30));
        let bytes = to_xlsx_bytes(&[(name, result(&["x"], vec![]))]).unwrap();
        let book = read(bytes);
        assert_eq!(book.sheet_names()[0], "a".repeat(30));
    }
    #[test]
    fn supplementary_characters_obey_excel_utf16_limits() {
        let boundary = format!("{}a", "😀".repeat(16_383));
        let over = format!("{boundary}b");
        assert_eq!(boundary.encode_utf16().count(), MAX_TEXT);
        let query = result(
            &["value"],
            vec![
                vec![Value::Text(boundary.clone())],
                vec![Value::Text(over.clone())],
            ],
        );
        let name = "😀".repeat(20);
        let mut book =
            read(to_xlsx_bytes(&[(name.clone(), query), (name, result(&["id"], vec![]))]).unwrap());
        let names = book.sheet_names().to_vec();
        assert_eq!(names.len(), 2);
        assert_ne!(names[0], names[1]);
        assert!(names.iter().all(|name| name.encode_utf16().count() <= 31));
        let range = book.worksheet_range(&names[0]).unwrap();
        assert!(
            matches!(range.get_value((0,0)), Some(Data::String(message)) if message.contains("切り詰め"))
        );
        assert_eq!(range.get_value((2, 0)), Some(&Data::String(boundary)));
        let Some(Data::String(clipped)) = range.get_value((3, 0)) else {
            panic!("文字列が必要")
        };
        assert!(clipped.ends_with(SUFFIX));
        assert!(clipped.encode_utf16().count() <= MAX_TEXT);
        let long = result(&["value"], vec![vec![Value::Text(over)]]);
        let pair = EvidencePair {
            title: "long".into(),
            before: long.clone(),
            after: long,
            keys: vec![0],
        };
        assert!(
            matches!(evidence_to_xlsx_bytes(&[pair], true), Err(Error::Export(message)) if message.contains("セル文字数上限"))
        );
    }
    #[test]
    fn long_text_and_column_limit() {
        let mut book = read(
            to_xlsx_bytes(&[(
                "x".into(),
                result(&["x"], vec![vec![Value::Text("あ".repeat(32768))]]),
            )])
            .unwrap(),
        );
        let range = book.worksheet_range("x").unwrap();
        assert!(
            matches!(range.get_value((0, 0)), Some(Data::String(message)) if message.contains("Excelのセル文字数上限"))
        );
        let Some(Data::String(value)) = range.get_value((2, 0)) else {
            panic!("文字列が必要")
        };
        assert_eq!(value.chars().count(), 32767);
        assert!(value.ends_with(SUFFIX));
        let long = result(&["x"], vec![vec![Value::Text("あ".repeat(32768))]]);
        let pair = EvidencePair {
            title: "long".into(),
            before: long.clone(),
            after: long,
            keys: vec![0],
        };
        assert!(
            matches!(evidence_to_xlsx_bytes(&[pair], true), Err(Error::Export(message)) if message.contains("セル文字数上限"))
        );
        let r = QueryResult {
            columns: vec!["x".into(); MAX_COLS + 1],
            ..Default::default()
        };
        assert!(matches!(
            to_xlsx_bytes(&[("x".into(), r)]),
            Err(Error::Export(_))
        ));
    }

    #[test]
    fn formula_prefixes_and_numeric_boundaries_round_trip() {
        let inputs = ["=1+1", "+cmd|x", "-2+3", "@SUM(A1)", "\tvalue", "\rvalue"];
        let mut rows: Vec<Vec<Value>> = inputs
            .iter()
            .map(|s| vec![Value::Text((*s).into())])
            .collect();
        rows.extend([
            vec![Value::Int(9_007_199_254_740_992)],
            vec![Value::Int(-9_007_199_254_740_992)],
            vec![Value::Int(-9_007_199_254_740_993)],
            vec![Value::Float(f64::NAN)],
            vec![Value::Float(f64::NEG_INFINITY)],
            vec![Value::Null],
        ]);
        let mut book = read(to_xlsx_bytes(&[("boundary".into(), result(&["値"], rows))]).unwrap());
        let values = book.worksheet_range("boundary").unwrap();
        let formulas = book.worksheet_formula("boundary").unwrap();
        for (i, input) in inputs.iter().enumerate() {
            assert_eq!(
                values.get_value(((i + 1) as u32, 0)),
                Some(&Data::String((*input).into()))
            );
            assert!(formulas
                .get_value(((i + 1) as u32, 0))
                .is_none_or(String::is_empty));
        }
        assert_eq!(
            values.get_value((7, 0)),
            Some(&Data::String("9007199254740992".into()))
        );
        assert_eq!(
            values.get_value((8, 0)),
            Some(&Data::String("-9007199254740992".into()))
        );
        assert_eq!(
            values.get_value((9, 0)),
            Some(&Data::String("-9007199254740993".into()))
        );
        assert_eq!(values.get_value((10, 0)), Some(&Data::String("NaN".into())));
        assert_eq!(
            values.get_value((11, 0)),
            Some(&Data::String("-Inf".into()))
        );
        assert!(values.get_value((12, 0)).is_none_or(|v| *v == Data::Empty));
    }
}
