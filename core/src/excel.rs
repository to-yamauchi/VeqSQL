//! 実行結果のExcel出力。
use crate::error::{Error, Result};
use crate::types::{QueryResult, Value};
use rust_xlsxwriter::{Color, Format, FormatBorder, Note, Workbook, Worksheet};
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
    #[serde(default)]
    pub sql: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct ExecutionLogEntry {
    pub title: String,
    pub message: String,
    pub sql: String,
}

fn require_complete_sql_and_log(
    metadata: Option<&[ExportMetadata]>,
    log: &[ExecutionLogEntry],
) -> Result<()> {
    let sql_too_long = metadata
        .unwrap_or_default()
        .iter()
        .any(|item| item.sql.as_deref().is_some_and(exceeds_text_limit));
    let log_too_long = log.iter().any(|entry| {
        exceeds_text_limit(&entry.title)
            || exceeds_text_limit(&entry.message)
            || exceeds_text_limit(&entry.sql)
    });
    if sql_too_long || log_too_long {
        return Err(Error::Export(
            "SQLまたは実行ログがExcelの文字数上限を超えるため出力できません。HTMLで出力してください".into(),
        ));
    }
    Ok(())
}

fn write_sql_note(
    sheet: &mut Worksheet,
    row: u32,
    col: u16,
    sql: &str,
    format: &Format,
) -> Result<()> {
    if !sql.trim().is_empty() {
        sheet
            .write_string_with_format(row, col, "SQL", format)
            .map_err(export_error)?;
        let note = Note::new(text(sql))
            .set_author("VeqSQL")
            .add_author_prefix(false)
            .set_width(520)
            .set_height((sql.lines().take(16).count().max(2) as u32 * 18 + 20).min(320));
        sheet.insert_note(row, col, &note).map_err(export_error)?;
    }
    Ok(())
}

fn table_base() -> Format {
    Format::new()
        .set_font_name("Yu Gothic")
        .set_font_size(11)
        .set_font_color(Color::RGB(0x25334A))
        .set_border(FormatBorder::Thin)
        .set_border_color(Color::RGB(0xDCE3ED))
}

fn table_header() -> Format {
    table_base()
        .set_bold()
        .set_background_color(Color::RGB(0xEEF2FA))
        .set_border_bottom(FormatBorder::Medium)
        .set_border_bottom_color(Color::RGB(0x6174C9))
}

fn table_body() -> Format {
    table_base().set_background_color(Color::RGB(0xFFFFFF))
}

fn export_title() -> Format {
    Format::new()
        .set_font_name("Yu Gothic")
        .set_font_size(15)
        .set_bold()
        .set_font_color(Color::RGB(0x334777))
}

fn export_metadata() -> Format {
    Format::new()
        .set_font_name("Yu Gothic")
        .set_font_size(9)
        .set_font_color(Color::RGB(0x6B778C))
}

fn add_execution_log(
    workbook: &mut Workbook,
    log: &[ExecutionLogEntry],
    language: ExportLanguage,
) -> Result<()> {
    if log.is_empty() {
        return Ok(());
    }
    if log.len() >= MAX_ROWS {
        return Err(Error::Export(
            "実行結果ログがExcelの上限を超えています".into(),
        ));
    }
    let name = language.label("実行結果ログ", "Execution log");
    let sheet = workbook.add_worksheet();
    sheet.set_name(name).map_err(export_error)?;
    let header = table_header();
    let body = table_body();
    sheet.set_screen_gridlines(false).set_print_gridlines(false);
    sheet.set_row_height(0, 28).map_err(export_error)?;
    sheet
        .write_string_with_format(0, 0, language.label("結果タブ", "Result tab"), &header)
        .map_err(export_error)?;
    sheet
        .write_string_with_format(0, 1, "SQL", &header)
        .map_err(export_error)?;
    sheet
        .write_string_with_format(0, 2, language.label("実行結果", "Outcome"), &header)
        .map_err(export_error)?;
    sheet.set_column_width(0, 32).map_err(export_error)?;
    sheet.set_column_width(1, 10).map_err(export_error)?;
    sheet.set_column_width(2, 65).map_err(export_error)?;
    for (index, entry) in log.iter().enumerate() {
        let row = (index + 1) as u32;
        sheet
            .write_string_with_format(row, 0, text(&entry.title), &body)
            .map_err(export_error)?;
        sheet.set_row_height(row, 25).map_err(export_error)?;
        sheet.write_blank(row, 1, &body).map_err(export_error)?;
        write_sql_note(sheet, row, 1, &entry.sql, &body)?;
        sheet
            .write_string_with_format(row, 2, text(&entry.message), &body)
            .map_err(export_error)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportLanguage {
    #[default]
    Ja,
    En,
    #[serde(rename = "zh-CN")]
    ZhCn,
    Ko,
    Es,
    De,
    Fr,
    Ar,
    #[serde(rename = "pt-BR")]
    PtBr,
    Hi,
}

#[path = "export_locales.rs"]
mod export_locales;

impl ExportLanguage {
    fn label(self, ja: &'static str, en: &'static str) -> &'static str {
        export_locales::label(self, ja, en)
    }
}

fn export_value_display(value: &Value, language: ExportLanguage) -> String {
    match value {
        Value::Bytes(count) => language
            .label("<バイナリ {count} バイト>", "<BINARY {count} bytes>")
            .replace("{count}", &count.to_string()),
        _ => value.display(),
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

/// 比較結果を状態付きの一つの表にまとめ、変更行の前後を隣接して配置する。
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
    evidence_to_xlsx_document(pairs, separate_sheets, metadata, language, &[])
}
fn row_label(state: crate::comparison::RowState, language: ExportLanguage) -> &'static str {
    use crate::comparison::RowState::*;
    match state {
        Same => language.label("同一", "Unchanged"),
        Before => language.label("* 更新前", "* Before"),
        After => language.label("* 更新後", "* After"),
        Deleted => language.label("− 削除", "− Deleted"),
        Added => language.label("+ 追加", "+ Added"),
    }
}
fn validate_evidence(
    pairs: &[EvidencePair],
    metadata: Option<&[ExportMetadata]>,
    options: &[crate::comparison::DisplayOptions],
) -> Result<()> {
    if pairs.is_empty() {
        return Err(Error::Export("比較する結果がありません".into()));
    }
    if metadata.is_some_and(|m| m.len() != pairs.len())
        || (!options.is_empty() && options.len() != pairs.len())
    {
        return Err(Error::Export("比較の出力設定の件数が一致しません".into()));
    }
    let total: usize = pairs
        .iter()
        .map(|p| p.before.rows.len().saturating_add(p.after.rows.len()))
        .fold(0usize, usize::saturating_add);
    if total > MAX_TOTAL_ROWS {
        return Err(Error::Export(
            "出力できる行数の合計は100万行までです".into(),
        ));
    }
    Ok(())
}
pub fn evidence_to_xlsx_document(
    pairs: &[EvidencePair],
    separate_sheets: bool,
    metadata: Option<&[ExportMetadata]>,
    language: ExportLanguage,
    options: &[crate::comparison::DisplayOptions],
) -> Result<Vec<u8>> {
    evidence_to_xlsx_with_log(pairs, separate_sheets, metadata, language, options, &[])
}

pub fn evidence_to_xlsx_with_log(
    pairs: &[EvidencePair],
    separate_sheets: bool,
    metadata: Option<&[ExportMetadata]>,
    language: ExportLanguage,
    options: &[crate::comparison::DisplayOptions],
    log: &[ExecutionLogEntry],
) -> Result<Vec<u8>> {
    use crate::comparison::RowState;
    validate_evidence(pairs, metadata, options)?;
    require_complete_sql_and_log(metadata, log)?;
    let mut workbook = Workbook::new();
    let mut used = HashSet::new();
    if !log.is_empty() {
        used.insert(
            language
                .label("実行結果ログ", "Execution log")
                .to_lowercase(),
        );
    }
    let mut sheet_index = 0;
    let mut row = 0usize;
    let base = table_base();
    let header = table_header();
    let title = export_title();
    let metadata_format = export_metadata();
    let same = table_body();
    let before = base.clone().set_background_color(Color::RGB(0xFFF7D6));
    let after = base.clone().set_background_color(Color::RGB(0xE2F5EC));
    let changed = base
        .clone()
        .set_bold()
        .set_background_color(Color::RGB(0xFFC9CB));
    let added = base.clone().set_background_color(Color::RGB(0xD9EFFB));
    let deleted = base.set_background_color(Color::RGB(0xE0E2E6));
    let timestamp = chrono::Local::now()
        .format("%Y-%m-%d %H:%M:%S %:z")
        .to_string();
    for (i, pair) in pairs.iter().enumerate() {
        if pair.before.columns.len() >= MAX_COLS {
            return Err(Error::Export("列数がExcelの上限を超えています".into()));
        }
        if [&pair.before, &pair.after].iter().any(|r| {
            r.columns.iter().any(|c| exceeds_text_limit(c))
                || r.rows
                    .iter()
                    .flatten()
                    .any(|v| matches!(v,Value::Text(s)if exceeds_text_limit(s)))
        }) {
            return Err(Error::Export(
                "Excelのセル文字数上限を超える値があるため、比較エビデンスを正確に出力できません"
                    .into(),
            ));
        }
        let default = crate::comparison::DisplayOptions::default();
        let option = options.get(i).unwrap_or(&default);
        let (comparison, rows) =
            crate::comparison::display_rows(&pair.before, &pair.after, &pair.keys, option)?;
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
        let needed = rows.len() + 2 + if metadata.is_some() { 2 } else { 0 };
        if row.saturating_add(needed) > MAX_ROWS {
            return Err(Error::Export(
                "比較結果が1シートの行数上限を超えています".into(),
            ));
        }
        let sheet = workbook
            .worksheet_from_index(sheet_index)
            .map_err(export_error)?;
        sheet.set_screen_gridlines(false).set_print_gridlines(false);
        if let Some(metadata) = metadata {
            for line in metadata_lines(&metadata[i], &timestamp, language) {
                sheet
                    .write_string_with_format(row as u32, 0, line, &metadata_format)
                    .map_err(export_error)?;
                sheet.set_row_height(row as u32, 18).map_err(export_error)?;
                row += 1;
            }
        }
        let sql = metadata.and_then(|items| items[i].sql.as_deref());
        let title_end = pair.before.columns.len() as u16 - u16::from(sql.is_some());
        if title_end == 0 {
            sheet
                .write_string_with_format(row as u32, 0, text(&pair.title), &title)
                .map_err(export_error)?;
        } else {
            sheet
                .merge_range(
                    row as u32,
                    0,
                    row as u32,
                    title_end,
                    &text(&pair.title),
                    &title,
                )
                .map_err(export_error)?;
        }
        if let Some(sql) = sql {
            write_sql_note(sheet, row as u32, title_end + 1, sql, &metadata_format)?;
        }
        sheet.set_row_height(row as u32, 34).map_err(export_error)?;
        row += 1;
        sheet.set_row_height(row as u32, 28).map_err(export_error)?;
        sheet
            .write_string_with_format(row as u32, 0, language.label("状態", "Status"), &header)
            .map_err(export_error)?;
        sheet.set_column_width(0, 18).map_err(export_error)?;
        for (col, name) in pair.before.columns.iter().enumerate() {
            sheet
                .write_string_with_format(row as u32, (col + 1) as u16, name, &header)
                .map_err(export_error)?;
            // Bound the width sample; values themselves remain complete and unchanged.
            let width = pair
                .before
                .rows
                .iter()
                .chain(&pair.after.rows)
                .take(1000)
                .filter_map(|r| r.get(col))
                .map(|v| match v {
                    Value::Text(t) => {
                        UnicodeWidthStr::width(t.chars().take(120).collect::<String>().as_str())
                    }
                    _ => 12,
                })
                .fold(UnicodeWidthStr::width(name.as_str()), usize::max);
            sheet
                .set_column_width((col + 1) as u16, (width + 3).clamp(14, 60) as f64)
                .map_err(export_error)?;
        }
        row += 1;
        for shown in rows {
            sheet.set_row_height(row as u32, 25).map_err(export_error)?;
            let base = match shown.state {
                RowState::Same => &same,
                RowState::Before => &before,
                RowState::After => &after,
                RowState::Added => &added,
                RowState::Deleted => &deleted,
            };
            sheet
                .write_string_with_format(row as u32, 0, row_label(shown.state, language), base)
                .map_err(export_error)?;
            let (result, marks) = if shown.before {
                (&pair.before, &comparison.before)
            } else {
                (&pair.after, &comparison.after)
            };
            for (col, v) in result.rows[shown.index].iter().enumerate() {
                let f = if matches!(shown.state, RowState::Before | RowState::After)
                    && marks[shown.index].changed[col]
                {
                    &changed
                } else {
                    base
                };
                let c = (col + 1) as u16;
                let r = row as u32;
                match v {
                    Value::Null => {
                        sheet
                            .write_string_with_format(r, c, "NULL", f)
                            .map_err(export_error)?;
                    }
                    Value::Bool(v) => {
                        sheet
                            .write_boolean_with_format(r, c, *v, f)
                            .map_err(export_error)?;
                    }
                    Value::Int(v) if v.unsigned_abs() > 999_999_999_999_999 => {
                        sheet
                            .write_string_with_format(r, c, v.to_string(), f)
                            .map_err(export_error)?;
                    }
                    Value::Int(v) => {
                        sheet
                            .write_number_with_format(r, c, *v as f64, f)
                            .map_err(export_error)?;
                    }
                    Value::Float(v) => {
                        sheet
                            .write_number_with_format(r, c, *v, f)
                            .map_err(export_error)?;
                    }
                    Value::Text(v) => {
                        sheet
                            .write_string_with_format(r, c, v, f)
                            .map_err(export_error)?;
                    }
                    Value::Bytes(_) => {
                        return Err(Error::Export("バイナリ値は内容を比較できません".into()))
                    }
                }
            }
            row += 1;
        }
        row += 1;
    }
    add_execution_log(&mut workbook, log, language)?;
    workbook.save_to_buffer().map_err(export_error)
}
fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn html_document(language: ExportLanguage) -> String {
    let document = String::from(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'"><meta name="viewport" content="width=device-width,initial-scale=1"><title>VeqSQL</title><style>body{font:14px system-ui,sans-serif;background:#f3f5fa;color:#1b2030;margin:24px}section{background:white;padding:20px;border:1px solid #d3d8e4;border-radius:12px;margin-bottom:24px;overflow:auto}table{border-collapse:collapse;white-space:pre-wrap}th,td{border:1px solid #d3d8e4;padding:7px 12px;text-align:start}th{background:#eceff6}.before{background:#fff7d6}.after{background:#e2f5ec}.added{background:#d9effb}.deleted{background:#e0e2e6}td.changed{background:#ffc9cb;font-weight:600}td.status{white-space:nowrap;font-weight:600}p{color:#667089}h1{color:#4f5df5}details.sql{display:inline-block;margin-left:12px;font-size:14px}details.sql summary{cursor:pointer;color:#405ac0}details.sql pre{white-space:pre-wrap;overflow-wrap:anywhere;max-width:75ch;background:#f3f5fa;padding:8px}h2{display:inline-block}</style></head><body><h1>VeqSQL</h1>"#,
    );
    let (code, direction) = match language {
        ExportLanguage::Ja => ("ja", "ltr"),
        ExportLanguage::En => ("en", "ltr"),
        ExportLanguage::ZhCn => ("zh-CN", "ltr"),
        ExportLanguage::Ko => ("ko", "ltr"),
        ExportLanguage::Es => ("es", "ltr"),
        ExportLanguage::De => ("de", "ltr"),
        ExportLanguage::Fr => ("fr", "ltr"),
        ExportLanguage::Ar => ("ar", "rtl"),
        ExportLanguage::PtBr => ("pt-BR", "ltr"),
        ExportLanguage::Hi => ("hi", "ltr"),
    };
    document.replacen(
        "<html>",
        &format!(r#"<html lang="{code}" dir="{direction}">"#),
        1,
    )
}

fn html_sql(out: &mut String, sql: &str) {
    if sql.trim().is_empty() {
        return;
    }
    let sql = html_escape(sql);
    out.push_str(&format!(
        r#"<details class="sql"><summary title="{sql}">SQL</summary><pre dir="ltr">{sql}</pre></details>"#
    ));
}

fn html_section_title(out: &mut String, title: &str, sql: Option<&str>) {
    out.push_str(&format!(
        "<section><h2 dir=\"auto\">{}</h2>",
        html_escape(title)
    ));
    if let Some(sql) = sql {
        html_sql(out, sql);
    }
}

fn html_metadata(
    out: &mut String,
    meta: &ExportMetadata,
    timestamp: &str,
    language: ExportLanguage,
) {
    out.push_str(&format!(
        "<p>{}: <bdi dir=\"ltr\">{}</bdi></p><p>{}: <bdi dir=\"auto\">{}</bdi> / {}: <bdi dir=\"auto\">{}</bdi> / <bdi dir=\"ltr\">DB</bdi>: <bdi dir=\"auto\">{}</bdi></p>",
        html_escape(language.label("出力日時", "Exported at")),
        html_escape(timestamp),
        html_escape(language.label("接続先", "Connection")),
        html_escape(&meta.connection),
        html_escape(language.label("種類", "Type")),
        html_escape(&meta.kind),
        html_escape(&meta.database),
    ));
}

const MAX_HTML_BYTES: usize = 128 * 1024 * 1024;

fn check_html_size(out: &str) -> Result<()> {
    if out.len() > MAX_HTML_BYTES {
        return Err(Error::Export("HTML出力の容量上限を超えました".into()));
    }
    Ok(())
}

fn html_execution_log(
    out: &mut String,
    log: &[ExecutionLogEntry],
    language: ExportLanguage,
) -> Result<()> {
    if log.is_empty() {
        return Ok(());
    }
    html_section_title(out, language.label("実行結果ログ", "Execution log"), None);
    out.push_str("<table><tbody>");
    for entry in log {
        out.push_str(&format!(
            "<tr><td dir=\"auto\">{}</td><td>",
            html_escape(&entry.title)
        ));
        html_sql(out, &entry.sql);
        out.push_str(&format!(
            "</td><td dir=\"auto\">{}</td></tr>",
            html_escape(&entry.message)
        ));
        check_html_size(out)?;
    }
    out.push_str("</tbody></table></section>");
    Ok(())
}

pub fn results_to_html(
    sheets: &[(String, QueryResult)],
    metadata: &[ExportMetadata],
    log: &[ExecutionLogEntry],
    language: ExportLanguage,
) -> Result<Vec<u8>> {
    validate_total_rows(sheets, MAX_TOTAL_ROWS)?;
    if metadata.len() != sheets.len() {
        return Err(Error::Export("接続情報の件数が結果と一致しません".into()));
    }
    let mut out = html_document(language);
    let timestamp = chrono::Local::now()
        .format("%Y-%m-%d %H:%M:%S %:z")
        .to_string();
    for ((title, result), meta) in sheets.iter().zip(metadata) {
        if result.columns.is_empty() {
            continue;
        }
        html_section_title(&mut out, title, meta.sql.as_deref());
        html_metadata(&mut out, meta, &timestamp, language);
        if result.truncated {
            out.push_str(&format!(
                "<p>{}</p>",
                html_escape(language.label(
                    "結果が上限で打ち切られています。",
                    "Results were truncated at the limit.",
                ))
            ));
        }
        for warning in &result.warnings {
            out.push_str(&format!("<p>{}</p>", html_escape(warning)));
        }
        out.push_str("<table><thead><tr>");
        for column in &result.columns {
            out.push_str(&format!("<th dir=\"auto\">{}</th>", html_escape(column)));
        }
        out.push_str("</tr></thead><tbody>");
        for row in &result.rows {
            out.push_str("<tr>");
            for value in row {
                let direction = if matches!(value, Value::Int(_) | Value::Float(_)) {
                    "ltr"
                } else {
                    "auto"
                };
                out.push_str(&format!(
                    "<td dir=\"{direction}\">{}</td>",
                    html_escape(&export_value_display(value, language))
                ));
                check_html_size(&out)?;
            }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table></section>");
    }
    html_execution_log(&mut out, log, language)?;
    out.push_str("</body></html>");
    check_html_size(&out)?;
    Ok(out.into_bytes())
}

pub fn evidence_to_html_document(
    pairs: &[EvidencePair],
    metadata: Option<&[ExportMetadata]>,
    language: ExportLanguage,
    options: &[crate::comparison::DisplayOptions],
) -> Result<Vec<u8>> {
    evidence_to_html_with_log(pairs, metadata, language, options, &[])
}

pub fn evidence_to_html_with_log(
    pairs: &[EvidencePair],
    metadata: Option<&[ExportMetadata]>,
    language: ExportLanguage,
    options: &[crate::comparison::DisplayOptions],
    log: &[ExecutionLogEntry],
) -> Result<Vec<u8>> {
    use crate::comparison::RowState;
    validate_evidence(pairs, metadata, options)?;
    let mut out = html_document(language);
    let timestamp = chrono::Local::now()
        .format("%Y-%m-%d %H:%M:%S %:z")
        .to_string();
    for (i, pair) in pairs.iter().enumerate() {
        let default = crate::comparison::DisplayOptions::default();
        let option = options.get(i).unwrap_or(&default);
        let (cmp, rows) =
            crate::comparison::display_rows(&pair.before, &pair.after, &pair.keys, option)?;
        html_section_title(
            &mut out,
            &pair.title,
            metadata.and_then(|items| items[i].sql.as_deref()),
        );
        if let Some(meta) = metadata {
            html_metadata(&mut out, &meta[i], &timestamp, language);
        }
        out.push_str(&format!(
            "<table><thead><tr><th>{}</th>",
            html_escape(language.label("状態", "Status"))
        ));
        for c in &pair.before.columns {
            out.push_str(&format!("<th dir=\"auto\">{}</th>", html_escape(c)));
        }
        out.push_str("</tr></thead><tbody>");
        for shown in rows {
            let class = match shown.state {
                RowState::Same => "same",
                RowState::Before => "before",
                RowState::After => "after",
                RowState::Deleted => "deleted",
                RowState::Added => "added",
            };
            out.push_str(&format!(
                "<tr class=\"{class}\"><td class=\"status\">{}</td>",
                html_escape(row_label(shown.state, language))
            ));
            let (r, m) = if shown.before {
                (&pair.before, &cmp.before)
            } else {
                (&pair.after, &cmp.after)
            };
            for (col, v) in r.rows[shown.index].iter().enumerate() {
                let changed = matches!(shown.state, RowState::Before | RowState::After)
                    && m[shown.index].changed[col];
                let direction = if matches!(v, Value::Int(_) | Value::Float(_)) {
                    "ltr"
                } else {
                    "auto"
                };
                if changed {
                    out.push_str(&format!("<td class=\"changed\" dir=\"{direction}\">"));
                } else {
                    out.push_str(&format!("<td dir=\"{direction}\">"));
                }
                out.push_str(&html_escape(&v.display()));
                out.push_str("</td>");
                check_html_size(&out)?;
            }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table></section>");
    }
    html_execution_log(&mut out, log, language)?;
    out.push_str("</body></html>");
    check_html_size(&out)?;
    Ok(out.into_bytes())
}

const MAX_ROWS: usize = 1_048_575;
const MAX_TOTAL_ROWS: usize = 1_000_000;
const MAX_COLS: usize = 16_384;
const MAX_TEXT: usize = 32_767;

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
        utf16_prefix(s, MAX_TEXT).to_owned()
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
    build_results(sheets, limit, metadata, language, &[], true)
}

pub fn results_to_xlsx(
    sheets: &[(String, QueryResult)],
    metadata: &[ExportMetadata],
    log: &[ExecutionLogEntry],
    language: ExportLanguage,
) -> Result<Vec<u8>> {
    build_results(sheets, MAX_ROWS, Some(metadata), language, log, true)
}

pub fn results_to_xlsx_layout(
    sheets: &[(String, QueryResult)],
    metadata: &[ExportMetadata],
    log: &[ExecutionLogEntry],
    language: ExportLanguage,
    separate_sheets: bool,
) -> Result<Vec<u8>> {
    build_results(sheets, MAX_ROWS, Some(metadata), language, log, separate_sheets)
}

fn build_results(
    sheets: &[(String, QueryResult)],
    limit: usize,
    metadata: Option<&[ExportMetadata]>,
    language: ExportLanguage,
    log: &[ExecutionLogEntry],
    separate_sheets: bool,
) -> Result<Vec<u8>> {
    validate_total_rows(sheets, MAX_TOTAL_ROWS)?;
    if metadata.is_some_and(|m| m.len() != sheets.len()) {
        return Err(Error::Export("接続情報の件数が結果と一致しません".into()));
    }
    require_complete_sql_and_log(metadata, log)?;
    let timestamp = chrono::Local::now()
        .format("%Y-%m-%d %H:%M:%S %:z")
        .to_string();
    let mut workbook = Workbook::new();
    let mut used = HashSet::new();
    if !log.is_empty() {
        used.insert(
            language
                .label("実行結果ログ", "Execution log")
                .to_lowercase(),
        );
    }
    let header = table_header();
    let body = table_body();
    let title_format = export_title();
    let metadata_format = export_metadata();
    let mut count = 0;
    let mut combined_row = 0usize;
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
        let sql = metadata.and_then(|items| items[sheet_index].sql.as_deref());
        let first_notice = if metadata.is_some() { 2 } else { 0 } + usize::from(sql.is_some());
        let offset = first_notice + usize::from(!notices.is_empty());
        let limit = limit.min(MAX_ROWS - offset);
        let chunks = result.rows.len().max(1).div_ceil(limit);
        for part in 0..chunks {
            let title = if part == 0 {
                name.clone()
            } else {
                format!("{name} ({})", part + 1)
            };
            if separate_sheets || count == 0 {
                let title = if separate_sheets { title } else { language.label("検索結果", "Results").into() };
                workbook.add_worksheet().set_name(unique_name(&title, &mut used)).map_err(export_error)?;
            }
            let base = if separate_sheets { 0 } else { combined_row };
            let start = part * limit;
            let end = (start + limit).min(result.rows.len());
            let rows = result.rows.get(start..end).unwrap_or(&[]);
            if base.saturating_add(offset).saturating_add(1).saturating_add(rows.len()) > MAX_ROWS {
                return Err(Error::Export("出力できる行数の合計は100万行までです".into()));
            }
            let sheet = workbook.worksheet_from_index(if separate_sheets { count } else { 0 }).map_err(export_error)?;
            sheet.set_screen_gridlines(false).set_print_gridlines(false);
            if let Some(meta) = metadata {
                for (i, line) in metadata_lines(&meta[sheet_index], &timestamp, language)
                    .iter()
                    .enumerate()
                {
                    sheet
                        .write_string_with_format((base + i) as u32, 0, text(line), &metadata_format)
                        .map_err(export_error)?;
                }
            }
            if let Some(sql) = sql {
                sheet
                    .write_string_with_format((base + 2) as u32, 0, text(name), &title_format)
                    .map_err(export_error)?;
                write_sql_note(sheet, (base + 2) as u32, 1, sql, &metadata_format)?;
                sheet.set_row_height((base + 2) as u32, 34).map_err(export_error)?;
            }
            if !notices.is_empty() {
                let row = (base + first_notice) as u32;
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
            if separate_sheets {
                sheet.set_freeze_panes((offset + 1) as u32, 0).map_err(export_error)?;
                sheet.autofilter(offset as u32, 0, (rows.len() + offset) as u32, (result.columns.len() - 1) as u16).map_err(export_error)?;
            }
            sheet
                .set_row_height((base + offset) as u32, 28)
                .map_err(export_error)?;
            for (i, column) in result.columns.iter().enumerate() {
                let col = i as u16;
                sheet
                    .write_string_with_format((base + offset) as u32, col, text(column), &header)
                    .map_err(export_error)?;
                let mut width = UnicodeWidthStr::width(column.as_str());
                for row in rows.iter().take(1000) {
                    if let Some(value) = row.get(i) {
                        width = width.max(UnicodeWidthStr::width(
                            export_value_display(value, language).as_str(),
                        ));
                    }
                }
                sheet
                    .set_column_width(col, (width + 3).clamp(14, 60) as f64)
                    .map_err(export_error)?;
            }
            for (i, row) in rows.iter().enumerate() {
                sheet
                    .set_row_height((base + i + 1 + offset) as u32, 25)
                    .map_err(export_error)?;
                for (j, value) in row.iter().take(result.columns.len()).enumerate() {
                    let r = (base + i + 1 + offset) as u32;
                    let c = j as u16;
                    match value {
                        Value::Null => {
                            sheet.write_blank(r, c, &body).map_err(export_error)?;
                        }
                        Value::Bool(v) => {
                            sheet
                                .write_boolean_with_format(r, c, *v, &body)
                                .map_err(export_error)?;
                        }
                        Value::Int(v) if v.unsigned_abs() <= 999_999_999_999_999 => {
                            sheet
                                .write_number_with_format(r, c, *v as f64, &body)
                                .map_err(export_error)?;
                        }
                        Value::Float(v) if v.is_finite() => {
                            sheet
                                .write_number_with_format(r, c, *v, &body)
                                .map_err(export_error)?;
                        }
                        _ => {
                            let value = match value {
                                Value::Text(v) => text(v),
                                Value::Float(v) if v.is_nan() => "NaN".into(),
                                Value::Float(v) if v.is_sign_negative() => "-Inf".into(),
                                Value::Float(_) => "Inf".into(),
                                _ => export_value_display(value, language),
                            };
                            sheet
                                .write_string_with_format(r, c, value, &body)
                                .map_err(export_error)?;
                        }
                    }
                }
            }
            if !separate_sheets { combined_row = base + offset + 1 + rows.len() + 2; }
            count += 1;
        }
    }
    if count == 0 && log.is_empty() {
        return Err(Error::Export("出力できる結果がありません".into()));
    }
    add_execution_log(&mut workbook, log, language)?;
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
    fn html_metadata_isolates_and_escapes_mixed_direction_values() {
        let meta = ExportMetadata {
            connection: "接続 <raw> & مرحبا".into(),
            database: "قاعدة <db> 'quoted'".into(),
            kind: "driver <script>".into(),
            sql: None,
        };
        let timestamp = "2026-11-28 12:34:56 +09:00";
        let mut html = String::new();
        html_metadata(&mut html, &meta, timestamp, ExportLanguage::Ar);
        assert!(html.contains(r#"<bdi dir="ltr">2026-11-28 12:34:56 +09:00</bdi>"#));
        for value in [&meta.connection, &meta.database, &meta.kind] {
            assert!(html.contains(&format!(r#"<bdi dir="auto">{}</bdi>"#, html_escape(value))));
        }
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;"));
    }
    #[test]
    fn all_export_languages_deserialize_and_keep_database_data_unchanged() {
        let locales = [
            ("ja", "出力日時"),
            ("en", "Exported at"),
            ("zh-CN", "导出时间"),
            ("ko", "내보낸 시간"),
            ("es", "Exportado el"),
            ("de", "Exportiert am"),
            ("fr", "Exporté le"),
            ("ar", "وقت التصدير"),
            ("pt-BR", "Exportado em"),
            ("hi", "निर्यात समय"),
        ];
        let result = result(&["元の列"], vec![vec![Value::Text("<顧客>".into())]]);
        let sheets = [("元の結果".into(), result)];
        let metadata = [ExportMetadata {
            connection: "顧客DB".into(),
            database: "db".into(),
            kind: "sqlite".into(),
            sql: Some("SELECT '<script>'".into()),
        }];
        for (code, expected) in locales {
            let language: ExportLanguage = serde_json::from_str(&format!("\"{code}\"")).unwrap();
            let html =
                String::from_utf8(results_to_html(&sheets, &metadata, &[], language).unwrap())
                    .unwrap();
            assert!(html.contains(expected), "{code}");
            assert!(
                html.contains("元の列") && html.contains("&lt;顧客&gt;"),
                "{code}"
            );
            assert!(html.contains(r#"<th dir="auto">元の列</th>"#), "{code}");
            assert!(html.contains(r#"<bdi dir="auto">顧客DB</bdi>"#), "{code}");
            assert!(html.contains(r#"<bdi dir="auto">sqlite</bdi>"#), "{code}");
            assert!(html.contains(r#"<bdi dir="auto">db</bdi>"#), "{code}");
            assert!(
                html.contains(r#"<td dir="auto">&lt;顧客&gt;</td>"#),
                "{code}"
            );
            assert!(
                html.contains(r#"<pre dir="ltr">SELECT &#39;&lt;script&gt;&#39;</pre>"#),
                "{code}"
            );
            assert!(!html.contains("<script>"), "{code}");
            if code == "ar" {
                assert!(html.contains(r#"<html lang="ar" dir="rtl">"#));
            }
            let mut workbook = read(results_to_xlsx(&sheets, &metadata, &[], language).unwrap());
            let sheet = workbook.worksheet_range("元の結果").unwrap();
            assert!(
                sheet
                    .rows()
                    .flatten()
                    .any(|cell| cell.to_string().contains(expected)),
                "{code}"
            );
            assert!(
                sheet
                    .rows()
                    .flatten()
                    .any(|cell| cell.to_string() == "<顧客>"),
                "{code}"
            );
        }
    }
    #[test]
    fn binary_size_is_localized_in_normal_exports() {
        let sheets = [(
            "test".into(),
            result(&["binary"], vec![vec![Value::Bytes(42)]]),
        )];
        let metadata = [ExportMetadata {
            connection: "test".into(),
            database: "test".into(),
            kind: "sqlite".into(),
            sql: None,
        }];
        for code in [
            "ja", "en", "zh-CN", "ko", "es", "de", "fr", "ar", "pt-BR", "hi",
        ] {
            let language: ExportLanguage = serde_json::from_str(&format!("\"{code}\"")).unwrap();
            let expected = export_value_display(&Value::Bytes(42), language);
            let html =
                String::from_utf8(results_to_html(&sheets, &metadata, &[], language).unwrap())
                    .unwrap();
            assert!(html.contains(&html_escape(&expected)), "{code}");
            let mut workbook = read(results_to_xlsx(&sheets, &metadata, &[], language).unwrap());
            let sheet = workbook.worksheet_range("test").unwrap();
            assert!(
                sheet
                    .rows()
                    .flatten()
                    .any(|cell| cell.to_string() == expected),
                "{code}"
            );
        }
    }

    #[test]
    fn arabic_html_keeps_numeric_values_left_to_right() {
        let before = result(
            &["id", "amount", "name"],
            vec![vec![
                Value::Int(1),
                Value::Float(-12.5),
                Value::Text("مرحبا".into()),
            ]],
        );
        let after = result(
            &["id", "amount", "name"],
            vec![vec![
                Value::Int(1),
                Value::Float(-13.5),
                Value::Text("مرحبا".into()),
            ]],
        );
        let pair = EvidencePair {
            title: "test".into(),
            before: before.clone(),
            after,
            keys: vec![0],
        };
        let language: ExportLanguage = serde_json::from_str("\"ar\"").unwrap();
        let meta = [ExportMetadata {
            connection: "test".into(),
            database: "test".into(),
            kind: "sqlite".into(),
            sql: None,
        }];
        let ordinary = String::from_utf8(
            results_to_html(&[("test".into(), before)], &meta, &[], language).unwrap(),
        )
        .unwrap();
        let comparison =
            String::from_utf8(evidence_to_html_document(&[pair], None, language, &[]).unwrap())
                .unwrap();
        assert!(ordinary.contains("<td dir=\"ltr\">-12.5</td>"));
        assert!(comparison.contains("<td class=\"changed\" dir=\"ltr\">-12.5</td>"));
        assert!(comparison.contains("<td class=\"changed\" dir=\"ltr\">-13.5</td>"));
        for html in [ordinary, comparison] {
            assert!(html.contains("<td dir=\"auto\">مرحبا</td>"));
        }
    }

    #[test]
    fn comparison_labels_are_localized_in_html_and_excel() {
        let before = result(
            &["id", "名前"],
            vec![vec![Value::Int(1), Value::Text("変更前".into())]],
        );
        let after = result(
            &["id", "名前"],
            vec![vec![Value::Int(1), Value::Text("変更後".into())]],
        );
        for code in [
            "ja", "en", "zh-CN", "ko", "es", "de", "fr", "ar", "pt-BR", "hi",
        ] {
            let language: ExportLanguage = serde_json::from_str(&format!("\"{code}\"")).unwrap();
            let pair = EvidencePair {
                title: "差分".into(),
                before: before.clone(),
                after: after.clone(),
                keys: vec![0],
            };
            let html = String::from_utf8(
                evidence_to_html_document(std::slice::from_ref(&pair), None, language, &[])
                    .unwrap(),
            )
            .unwrap();
            assert!(html.contains(language.label("状態", "Status")), "{code}");
            assert!(
                html.contains(language.label("* 更新前", "* Before")),
                "{code}"
            );
            assert!(html.contains("変更前") && html.contains("変更後"), "{code}");
            assert!(html.contains(r#"<th dir="auto">名前</th>"#), "{code}");
            assert!(
                html.contains(r#"<td class="changed" dir="auto">変更前</td>"#),
                "{code}"
            );
            let mut workbook =
                read(evidence_to_xlsx_bytes_localized(&[pair], false, None, language).unwrap());
            let sheet = workbook.worksheet_range_at(0).unwrap().unwrap();
            assert!(
                sheet
                    .rows()
                    .flatten()
                    .any(|cell| cell.to_string() == language.label("* 更新前", "* Before")),
                "{code}"
            );
        }
    }
    #[test]
    fn result_document_preserves_tab_titles_and_update_sql() {
        let result = QueryResult {
            columns: vec!["amount".into()],
            rows: vec![vec![Value::Int(13_500)]],
            ..Default::default()
        };
        let sheets = [("更新後 <明細>".into(), result)];
        let metadata = [ExportMetadata {
            connection: "SQLite test".into(),
            database: "sample.sqlite3".into(),
            kind: "SQLite".into(),
            sql: Some("SELECT '<script>' AS amount WHERE id = :id".into()),
        }];
        let log = [ExecutionLogEntry {
            title: "受注を更新".into(),
            message: "1行に影響".into(),
            sql: "UPDATE orders SET amount = :amount WHERE id = :id".into(),
        }];
        let out = results_to_xlsx(&sheets, &metadata, &log, ExportLanguage::Ja).unwrap();
        let mut workbook = Xlsx::new(Cursor::new(out)).unwrap();
        assert_eq!(workbook.sheet_names(), ["更新後 <明細>", "実行結果ログ"]);
        let result = workbook.worksheet_range("更新後 <明細>").unwrap();
        assert_eq!(
            result.get_value((2, 0)),
            Some(&Data::String("更新後 <明細>".into()))
        );
        assert_eq!(result.get_value((2, 1)), Some(&Data::String("SQL".into())));
        let log_sheet = workbook.worksheet_range("実行結果ログ").unwrap();
        assert_eq!(
            log_sheet.get_value((1, 0)),
            Some(&Data::String("受注を更新".into()))
        );
        assert_eq!(
            log_sheet.get_value((1, 1)),
            Some(&Data::String("SQL".into()))
        );
        let html = String::from_utf8(
            results_to_html(&sheets, &metadata, &log, ExportLanguage::Ja).unwrap(),
        )
        .unwrap();
        assert!(html.contains("<h2 dir=\"auto\">更新後 &lt;明細&gt;</h2>"));
        assert!(
            html.contains(r#"title="SELECT &#39;&lt;script&gt;&#39; AS amount WHERE id = :id""#)
        );
        assert!(html.contains("UPDATE orders SET amount = :amount WHERE id = :id"));
        assert!(!html.contains("<script>"));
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
            sql: None,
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
            sheet.get_value((4, 0)),
            Some(&Data::String("* Before".into()))
        );
        assert_eq!(
            sheet.get_value((4, 2)),
            Some(&Data::String("変更前".into()))
        );
        assert!(sheet
            .rows()
            .flatten()
            .any(|v| v == &Data::String("* After".into())));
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
            sql: None,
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
            range.get_value((2, 0)),
            Some(&Data::String("* 更新前".into()))
        );
        assert_eq!(range.get_value((2, 2)), Some(&Data::String("旧".into())));
        assert_eq!(
            range.get_value((3, 0)),
            Some(&Data::String("* 更新後".into()))
        );
        assert_eq!(range.get_value((3, 2)), Some(&Data::String("=1+1".into())));
        let mut combined = read(evidence_to_xlsx_bytes(&pairs, false).unwrap());
        assert_eq!(combined.sheet_names().len(), 1);
        let range = combined.worksheet_range_at(0).unwrap().unwrap();
        assert_eq!(
            range.get_value((5, 0)),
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
                sql: None,
            },
            ExportMetadata {
                connection: "検証".into(),
                database: "sample.db".into(),
                kind: "sqlite".into(),
                sql: None,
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
            matches!(sheet.get_value((6,0)), Some(Data::String(s)) if s.starts_with("出力日時: "))
        );
        assert!(matches!(sheet.get_value((7,0)), Some(Data::String(s)) if s.contains("sample.db")));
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
            evidence.worksheet_range("比較").unwrap().get_value((2, 1)),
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
assert color('C3') == 'FFFFC9CB' and color('C4') == 'FFFFC9CB'
assert color('B3') == 'FFFFF7D6' and color('B4') == 'FFE2F5EC'
assert color('A6') == 'FFE0E2E6' and color('C6') == 'FFE0E2E6'
assert color('A7') == 'FFD9EFFB' and color('C7') == 'FFD9EFFB'
assert color('C5') == 'FFFFFFFF'
assert sheet.find('x:sheetViews/x:sheetView', n).attrib['showGridLines'] == '0'
borders = styles.find('x:borders', n)
def border(addr):
    return borders[int(xfs[int(cells[addr].attrib.get('s', '0'))].attrib.get('borderId','0'))]
assert border('A2').find('x:bottom', n).attrib['style'] == 'medium'
for addr in ['A3','B3','C3','A5','C5','A6','C7']:
    assert all(border(addr).find('x:'+side,n).attrib.get('style') == 'thin' for side in ['left','right','top','bottom'])
assert not any(c.attrib['r'].startswith('D') for c in cells.values())
assert all(not e.attrib.get('style') for e in border('A1') if e.tag.split('}')[-1] in ['left','right','top','bottom'])
"#;
        let mut child =
            std::process::Command::new(if cfg!(windows) { "python" } else { "python3" })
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
    #[ignore = "xlsx XML inspection requires the Python standard library"]
    fn normal_export_uses_comparison_table_style() {
        use std::io::Write;
        use std::process::Stdio;
        let data = result(&["id", "value"], vec![vec![Value::Int(42), Value::Null]]);
        let bytes = to_xlsx_bytes(&[("Result".into(), data)]).unwrap();
        let script = r#"
import io, sys, zipfile, xml.etree.ElementTree as E
z = zipfile.ZipFile(io.BytesIO(sys.stdin.buffer.read()))
n = {'x': 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'}
styles = E.fromstring(z.read('xl/styles.xml'))
fills, xfs, borders = (styles.find('x:'+name, n) for name in ('fills','cellXfs','borders'))
sheet = E.fromstring(z.read('xl/worksheets/sheet1.xml'))
cells = {c.attrib['r']: c for c in sheet.findall('.//x:c', n)}
def style(addr): return xfs[int(cells[addr].attrib.get('s','0'))]
def color(addr):
    fg = fills[int(style(addr).attrib['fillId'])].find('x:patternFill/x:fgColor',n)
    return fg.attrib.get('rgb') if fg is not None else None
assert color('A1') == 'FFEEF2FA'
assert color('A2') == color('B2') == 'FFFFFFFF'
assert borders[int(style('A1').attrib['borderId'])].find('x:bottom',n).attrib['style'] == 'medium'
assert sheet.find('x:sheetViews/x:sheetView',n).attrib['showGridLines'] == '0'
assert sheet.find('x:autoFilter',n) is not None
assert cells['A2'].find('x:v',n).text == '42'
"#;
        let mut child =
            std::process::Command::new(if cfg!(windows) { "python" } else { "python3" })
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
    fn comparison_documents_preserve_sorted_order_filter_and_literal_values() {
        use crate::comparison::{DisplayOptions, RowGroup};
        let item = |id, text: &str| vec![Value::Int(id), Value::Text(text.into())];
        let pair = EvidencePair {
            title: "<script>alert('title')</script>".into(),
            before: result(
                &["id", "<name>"],
                vec![item(2, "unchanged"), item(1, "old"), item(3, "deleted")],
            ),
            after: result(
                &["id", "<name>"],
                vec![
                    item(4, "=1+1"),
                    item(1, "<img src=x onerror=alert('x')>"),
                    item(2, "unchanged"),
                ],
            ),
            keys: vec![0],
        };
        let options = [DisplayOptions {
            order: Some(vec![
                RowGroup {
                    before: Some(1),
                    after: Some(1),
                },
                RowGroup {
                    before: Some(0),
                    after: Some(2),
                },
                RowGroup {
                    before: Some(2),
                    after: None,
                },
                RowGroup {
                    before: None,
                    after: Some(0),
                },
            ]),
            differences_only: true,
        }];
        let mut book = read(
            evidence_to_xlsx_document(
                std::slice::from_ref(&pair),
                false,
                None,
                ExportLanguage::En,
                &options,
            )
            .unwrap(),
        );
        let sheet = book.worksheet_range("Comparison").unwrap();
        assert_eq!(
            sheet.get_value((2, 0)),
            Some(&Data::String("* Before".into()))
        );
        assert_eq!(
            sheet.get_value((3, 0)),
            Some(&Data::String("* After".into()))
        );
        assert_eq!(
            sheet.get_value((4, 0)),
            Some(&Data::String("− Deleted".into()))
        );
        assert_eq!(
            sheet.get_value((5, 0)),
            Some(&Data::String("+ Added".into()))
        );
        assert_eq!(sheet.get_value((5, 2)), Some(&Data::String("=1+1".into())));
        assert!(!sheet
            .rows()
            .flatten()
            .any(|v| v == &Data::String("unchanged".into())));
        let html = String::from_utf8(
            evidence_to_html_document(
                std::slice::from_ref(&pair),
                None,
                ExportLanguage::En,
                &options,
            )
            .unwrap(),
        )
        .unwrap();
        assert!(!html.contains("<script>"));
        assert!(!html.contains("<img "));
        assert!(html.contains("&lt;img src=x onerror=alert(&#39;x&#39;)&gt;"));
        assert!(html.contains("&lt;name&gt;"));
        assert!(!html.contains("unchanged"));
        assert_eq!(html.matches("class=\"changed\"").count(), 2);
        assert!(html.find("class=\"before\"").unwrap() < html.find("class=\"after\"").unwrap());
        assert!(html.find("class=\"deleted\"").unwrap() < html.find("class=\"added\"").unwrap());
        let invalid = [DisplayOptions {
            order: Some(vec![]),
            differences_only: false,
        }];
        assert!(evidence_to_html_document(
            std::slice::from_ref(&pair),
            None,
            ExportLanguage::En,
            &invalid
        )
        .is_err());
        assert!(
            evidence_to_xlsx_document(&[pair], false, None, ExportLanguage::En, &invalid).is_err()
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
            Some(&Data::String("<バイナリ 3 バイト>".into()))
        );
        assert!(book
            .worksheet_formula("結果")
            .unwrap()
            .get_value((1, 2))
            .is_none_or(String::is_empty));
    }
    #[test]
    fn multiple_results_can_share_or_split_sheets() {
        let sheets = vec![
            ("First".into(), result(&["A"], vec![vec![Value::Int(11)]])),
            ("Second".into(), result(&["B"], vec![vec![Value::Int(22)]])),
        ];
        let meta = vec![ExportMetadata { connection: "db".into(), database: "db".into(), kind: "sqlite".into(), sql: Some("select 1".into()) }; 2];
        let mut combined = read(results_to_xlsx_layout(&sheets, &meta, &[], ExportLanguage::En, false).unwrap());
        assert_eq!(combined.sheet_names(), ["Results"]);
        let range = combined.worksheet_range("Results").unwrap();
        let cells: Vec<_> = range.rows().flatten().collect();
        assert!(cells.contains(&&Data::String("First".into())));
        assert!(cells.contains(&&Data::String("Second".into())));
        assert!(cells.contains(&&Data::Float(11.0)));
        assert!(cells.contains(&&Data::Float(22.0)));
        let split = read(results_to_xlsx_layout(&sheets, &meta, &[], ExportLanguage::En, true).unwrap());
        assert_eq!(split.sheet_names(), ["First", "Second"]);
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
    fn oversized_sql_or_log_is_rejected_in_excel_and_preserved_in_html() {
        let sql = format!("SELECT '{}'", "a".repeat(MAX_TEXT));
        let sheets = [(
            "sample".into(),
            result(&["value"], vec![vec![Value::Text("ok".into())]]),
        )];
        let metadata = [ExportMetadata {
            connection: "QA".into(),
            database: "QA".into(),
            kind: "sqlite".into(),
            sql: Some(sql.clone()),
        }];
        let log = [ExecutionLogEntry {
            title: "result".into(),
            message: "ok".into(),
            sql: sql.clone(),
        }];
        let error = results_to_xlsx(&sheets, &metadata, &log, ExportLanguage::En).unwrap_err();
        assert!(matches!(error, Error::Export(message) if message.contains("HTML")));
        let html = String::from_utf8(
            results_to_html(&sheets, &metadata, &log, ExportLanguage::En).unwrap(),
        )
        .unwrap();
        assert!(html.contains(&"a".repeat(MAX_TEXT)));
        let short_metadata = [ExportMetadata {
            sql: None,
            ..metadata[0].clone()
        }];
        let long_log = [ExecutionLogEntry {
            title: "result".into(),
            message: "x".repeat(MAX_TEXT + 1),
            sql: "SELECT 1".into(),
        }];
        assert!(matches!(
            results_to_xlsx(&sheets, &short_metadata, &long_log, ExportLanguage::Ja),
            Err(Error::Export(_))
        ));
        let boundary_log = [ExecutionLogEntry {
            title: "result".into(),
            message: "x".repeat(MAX_TEXT),
            sql: "SELECT 1".into(),
        }];
        assert!(
            results_to_xlsx(&sheets, &short_metadata, &boundary_log, ExportLanguage::Ja).is_ok()
        );
        let pair = EvidencePair {
            title: "sample".into(),
            before: sheets[0].1.clone(),
            after: sheets[0].1.clone(),
            keys: vec![0],
        };
        assert!(
            matches!(evidence_to_xlsx_with_log(&[pair], true, Some(&metadata), ExportLanguage::Ja, &[], &[]), Err(Error::Export(message)) if message.contains("HTML"))
        );
    }
    #[test]
    fn clipped_export_keeps_data_prefix_and_localizes_warning() {
        let original = format!("{}終", "あ".repeat(MAX_TEXT));
        let sheets = [(
            "sample".into(),
            result(&["value"], vec![vec![Value::Text(original.clone())]]),
        )];
        let metadata = [ExportMetadata {
            connection: "QA".into(),
            database: "QA".into(),
            kind: "sqlite".into(),
            sql: None,
        }];
        for code in [
            "ja", "en", "zh-CN", "ko", "es", "de", "fr", "ar", "pt-BR", "hi",
        ] {
            let language: ExportLanguage = serde_json::from_str(&format!("\"{code}\"")).unwrap();
            let mut workbook =
                read(build_with_metadata(&sheets, MAX_ROWS, None, language).unwrap());
            let sheet = workbook.worksheet_range("sample").unwrap();
            let warning = language.label(
                "Excelのセル文字数上限により長い値を切り詰めています。",
                "Long values were truncated at Excel's cell text limit.",
            );
            assert!(
                matches!(sheet.get_value((0, 0)), Some(Data::String(value)) if value.contains(warning)),
                "{code}"
            );
            assert_eq!(
                sheet.get_value((2, 0)),
                Some(&Data::String("あ".repeat(MAX_TEXT))),
                "{code}"
            );
            let html =
                String::from_utf8(results_to_html(&sheets, &metadata, &[], language).unwrap())
                    .unwrap();
            assert!(html.contains(&original), "{code}");
        }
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
        assert_eq!(clipped.as_str(), utf16_prefix(&over, MAX_TEXT));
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
        assert_eq!(value, &"あ".repeat(MAX_TEXT));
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

    #[test]
    fn exported_precision_and_unicode_round_trip_without_active_content() {
        let decimal = "12345678901234567890.123456789012345678";
        let timestamp = "2026-11-24T09:15:00+09:00";
        let payload = "=<script>日本語🧪 & \"引用\"</script>";
        let sheets = [(
            "precision".into(),
            result(
                &["id", "decimal", "timestamp", "payload"],
                vec![vec![
                    Value::Int(9_007_199_254_740_993),
                    Value::Text(decimal.into()),
                    Value::Text(timestamp.into()),
                    Value::Text(payload.into()),
                ]],
            ),
        )];
        let mut book = read(to_xlsx_bytes(&sheets).unwrap());
        let values = book.worksheet_range("precision").unwrap();
        let formulas = book.worksheet_formula("precision").unwrap();
        for (column, expected) in ["9007199254740993", decimal, timestamp, payload]
            .iter()
            .enumerate()
        {
            let position = (1, column as u32);
            assert_eq!(
                values.get_value(position),
                Some(&Data::String((*expected).into()))
            );
            assert!(formulas.get_value(position).is_none_or(String::is_empty));
        }
        let metadata = [ExportMetadata {
            connection: "test".into(),
            database: "test".into(),
            kind: "test".into(),
            sql: None,
        }];
        let html = String::from_utf8(
            results_to_html(&sheets, &metadata, &[], ExportLanguage::Ja).unwrap(),
        )
        .unwrap();
        assert!(html.contains("<td dir=\"ltr\">9007199254740993</td>"));
        for expected in [
            decimal,
            timestamp,
            "=&lt;script&gt;日本語🧪 &amp; &quot;引用&quot;&lt;/script&gt;",
        ] {
            assert!(html.contains(&format!("<td dir=\"auto\">{expected}</td>")));
        }
        assert!(!html.contains("<script>"));
    }
}
