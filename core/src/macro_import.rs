//! Strict conversion of imported textual fields to database values.
//! File readers supply complete, decoded records; no conversion is implicit.
use crate::types::{QueryResult, ResultBudget, Value, DEFAULT_MAX_ROWS, MAX_RESULT_BYTES};
use std::path::Path;

/// Imported column names appear in approval previews and become SQLite
/// identifiers. Bound their UTF-8 representation before cloning or display.
const MAX_COLUMN_NAME_BYTES: usize = 1024;

fn a1_cell(value: &str) -> Option<(u32, u32)> {
    let split = value.find(|c: char| c.is_ascii_digit())?;
    let (letters, numbers) = value.split_at(split);
    if letters.is_empty()
        || letters.len() > 3
        || !letters.bytes().all(|c| c.is_ascii_uppercase())
        || numbers.is_empty()
        || numbers.starts_with('0')
        || !numbers.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let col = letters.bytes().try_fold(0u32, |n, c| {
        n.checked_mul(26)?.checked_add(u32::from(c - b'A' + 1))
    })?;
    let row = numbers.parse::<u32>().ok()?;
    if row == 0 || row > 1_048_576 || col == 0 || col > 16_384 {
        return None;
    }
    Some((row - 1, col - 1))
}

/// Read a bounded XLSX snapshot. No formulas are evaluated; cached values are
/// used only when present. External relationships and VBA are rejected.
pub fn read_xlsx(
    path: &Path,
    sheet: &str,
    range: &str,
    header: bool,
    types: &[ColumnType],
) -> Result<QueryResult, ImportError> {
    use calamine::{Data, Reader};
    use quick_xml::{events::Event, Reader as XmlReader};
    use std::io::Read;
    let err = || ImportError {
        row: 0,
        column: 0,
        reason: "invalid or unsafe Excel file",
    };
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("xlsx"))
        || sheet.is_empty()
    {
        return Err(err());
    }
    let (start, end) = range.split_once(':').ok_or_else(err)?;
    let (r0, c0) = a1_cell(start).ok_or_else(err)?;
    let (r1, c1) = a1_cell(end).ok_or_else(err)?;
    if r1 < r0
        || c1 < c0
        || (c1 - c0 + 1) as usize != types.len()
        || u64::from(r1 - r0 + 1) * u64::from(c1 - c0 + 1) > 250_000
        || (r1 - r0 + 1) as usize > DEFAULT_MAX_ROWS + usize::from(header)
    {
        return Err(err());
    }
    let file = std::fs::File::open(path).map_err(|_| err())?;
    if !file.metadata().map_err(|_| err())?.is_file() {
        return Err(err());
    }
    let mut bytes = Vec::new();
    file.take(MAX_RESULT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| err())?;
    if bytes.len() > MAX_RESULT_BYTES {
        return Err(err());
    }
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|_| err())?;
    if archive.len() > 4096 {
        return Err(err());
    }
    let mut expanded = 0u64;
    let mut seen = std::collections::HashSet::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|_| err())?;
        let name = entry.name().to_ascii_lowercase();
        if !seen.insert(name.clone())
            || name.contains("vbaproject")
            || name.starts_with("xl/externallinks/")
        {
            return Err(err());
        }
        expanded = expanded.checked_add(entry.size()).ok_or_else(err)?;
        if expanded > 64 * 1024 * 1024 {
            return Err(err());
        }
        if name == "[content_types].xml"
            || name.ends_with(".rels")
            || (name.starts_with("xl/worksheets/")
                && name.ends_with(".xml")
                && !name.contains("/_rels/"))
        {
            let mut xml = Vec::new();
            entry.read_to_end(&mut xml).map_err(|_| err())?;
            let mut reader = XmlReader::from_reader(xml.as_slice());
            let mut minr = u32::MAX;
            let mut minc = u32::MAX;
            let mut maxr = 0;
            let mut maxc = 0;
            loop {
                match reader.read_event().map_err(|_| err())? {
                    Event::Start(e) | Event::Empty(e) => {
                        let tag = e.local_name();
                        if name == "[content_types].xml" {
                            for attr in e.attributes() {
                                let attr = attr.map_err(|_| err())?;
                                if attr.key.as_ref() == b"ContentType" {
                                    let value = attr
                                        .decode_and_unescape_value(reader.decoder())
                                        .map_err(|_| err())?
                                        .to_ascii_lowercase();
                                    if value.contains("macroenabled")
                                        || value.contains("vbaproject")
                                    {
                                        return Err(err());
                                    }
                                }
                            }
                        }
                        if name.ends_with(".rels") && tag.as_ref() == b"Relationship" {
                            for attr in e.attributes() {
                                let attr = attr.map_err(|_| err())?;
                                if attr.key.as_ref() == b"TargetMode"
                                    && attr
                                        .decode_and_unescape_value(reader.decoder())
                                        .map_err(|_| err())?
                                        .eq_ignore_ascii_case("external")
                                {
                                    return Err(err());
                                }
                                if attr.key.as_ref() == b"Type"
                                    && attr
                                        .decode_and_unescape_value(reader.decoder())
                                        .map_err(|_| err())?
                                        .to_ascii_lowercase()
                                        .contains("vbaproject")
                                {
                                    return Err(err());
                                }
                            }
                        }
                        if name.starts_with("xl/worksheets/") && tag.as_ref() == b"c" {
                            let mut pos = None;
                            for attr in e.attributes() {
                                let attr = attr.map_err(|_| err())?;
                                if attr.key.as_ref() == b"r" {
                                    pos = a1_cell(
                                        &attr
                                            .decode_and_unescape_value(reader.decoder())
                                            .map_err(|_| err())?,
                                    );
                                }
                            }
                            let (r, c) = pos.ok_or_else(err)?;
                            minr = minr.min(r);
                            minc = minc.min(c);
                            maxr = maxr.max(r);
                            maxc = maxc.max(c);
                            if u64::from(maxr - minr + 1) * u64::from(maxc - minc + 1) > 250_000 {
                                return Err(err());
                            }
                        }
                    }
                    Event::Eof => break,
                    Event::DocType(_) => return Err(err()),
                    _ => {}
                }
            }
        }
    }
    drop(archive);
    let mut book: calamine::Xlsx<_> =
        calamine::open_workbook_from_rs(std::io::Cursor::new(bytes)).map_err(|_| err())?;
    if book.vba_project().is_some() {
        return Err(err());
    }
    // Reject workbook-external formula references, including malformed files
    // that omit their external relationship metadata.
    for name in book.sheet_names().to_vec() {
        let formulas = book.worksheet_formula(&name).map_err(|_| err())?;
        if formulas
            .rows()
            .flatten()
            .any(|f| f.contains('[') && f.contains(']'))
        {
            return Err(err());
        }
    }
    let values = book.worksheet_range(sheet).map_err(|_| err())?;
    let formulas = book.worksheet_formula(sheet).map_err(|_| err())?;
    let mut records = Vec::new();
    for r in r0..=r1 {
        let mut row = Vec::new();
        for c in c0..=c1 {
            let value = values.get_value((r, c)).unwrap_or(&Data::Empty);
            if formulas.get_value((r, c)).is_some_and(|f| !f.is_empty())
                && matches!(value, Data::Empty)
            {
                return Err(err());
            }
            let kind = if header && r == r0 {
                ColumnType::Text
            } else {
                types[(c - c0) as usize]
            };
            let text = match (kind, value) {
                (_, Data::Empty) if kind == ColumnType::Text => String::new(),
                (_, Data::String(v)) => v.clone(),
                (ColumnType::Integer, Data::Int(v))
                    if v.unsigned_abs() <= 9_007_199_254_740_991 =>
                {
                    v.to_string()
                }
                (ColumnType::Integer, Data::Float(v))
                    if v.is_finite() && v.fract() == 0.0 && v.abs() <= 9_007_199_254_740_991.0 =>
                {
                    format!("{v:.0}")
                }
                (ColumnType::Date, Data::DateTime(v)) => {
                    let dt = v.as_datetime().ok_or_else(err)?;
                    if dt.time() != chrono::NaiveTime::MIN {
                        return Err(err());
                    }
                    dt.date().to_string()
                }
                _ => {
                    return Err(ImportError {
                        row: r as usize + 1,
                        column: c as usize + 1,
                        reason: "invalid value for column type",
                    })
                }
            };
            row.push(text);
        }
        records.push(row);
    }
    let columns = if header {
        records.remove(0)
    } else {
        (1..=types.len()).map(|i| format!("column_{i}")).collect()
    };
    convert(columns, types, &records, header)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnType {
    Text,
    Integer,
    Decimal,
    Date,
}

pub fn read_xlsx_spec(
    path: &Path,
    sheet: &str,
    range: &str,
    header: bool,
    types: &[String],
) -> Result<QueryResult, ImportError> {
    let invalid = || ImportError {
        row: 0,
        column: 0,
        reason: "invalid Excel import options",
    };
    let types = types
        .iter()
        .map(|s| match s.as_str() {
            "text" => Ok(ColumnType::Text),
            "integer" => Ok(ColumnType::Integer),
            "decimal" => Ok(ColumnType::Decimal),
            "date" => Ok(ColumnType::Date),
            _ => Err(invalid()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    read_xlsx(path, sheet, range, header, &types)
}

/// Resolve only explicitly supported import options. Shared by preview and run.
pub fn read_csv_spec(
    path: &Path,
    encoding: &str,
    delimiter: char,
    header: bool,
    types: &[String],
) -> Result<QueryResult, ImportError> {
    let invalid = || ImportError {
        row: 0,
        column: 0,
        reason: "invalid CSV import options",
    };
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
    {
        return Err(invalid());
    }
    let encoding = match encoding {
        "utf8" => crate::fileio::TextEncoding::Utf8,
        "utf16_le" => crate::fileio::TextEncoding::Utf16Le,
        "utf16_be" => crate::fileio::TextEncoding::Utf16Be,
        "shift_jis" => crate::fileio::TextEncoding::ShiftJis,
        _ => return Err(invalid()),
    };
    let types = types
        .iter()
        .map(|s| match s.as_str() {
            "text" => Ok(ColumnType::Text),
            "integer" => Ok(ColumnType::Integer),
            "decimal" => Ok(ColumnType::Decimal),
            "date" => Ok(ColumnType::Date),
            _ => Err(invalid()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    read_csv(path, encoding, delimiter, header, &types)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportError {
    pub row: usize,
    pub column: usize,
    pub reason: &'static str,
}

fn decimal_is_valid(value: &str) -> bool {
    let unsigned = value
        .strip_prefix('-')
        .or_else(|| value.strip_prefix('+'))
        .unwrap_or(value);
    let mut parts = unsigned.split('.');
    let whole = parts.next().unwrap_or("");
    let fraction = parts.next();
    !whole.is_empty()
        && whole.bytes().all(|c| c.is_ascii_digit())
        && fraction.is_none_or(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
        && parts.next().is_none()
}

/// Read a CSV using an explicit encoding. No malformed characters are replaced.
pub fn read_csv(
    path: &Path,
    encoding: crate::fileio::TextEncoding,
    delimiter: char,
    header: bool,
    types: &[ColumnType],
) -> Result<QueryResult, ImportError> {
    let file = crate::fileio::read_text_file(path, Some(encoding)).map_err(|_| ImportError {
        row: 0,
        column: 0,
        reason: "cannot read or decode CSV file",
    })?;
    parse_csv(&file.text, delimiter, header, types)
}

/// Parse RFC-style quoted fields and reject malformed quoting. Delimiters and
/// newlines inside quotes remain part of the value.
pub fn parse_csv(
    text: &str,
    delimiter: char,
    header: bool,
    types: &[ColumnType],
) -> Result<QueryResult, ImportError> {
    if matches!(delimiter, '"' | '\r' | '\n' | '\0') || text.len() > MAX_RESULT_BYTES {
        return Err(ImportError {
            row: 0,
            column: 0,
            reason: "invalid CSV delimiter or file size",
        });
    }
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    // Bound allocation overhead as well as input bytes. A file containing many
    // empty fields can otherwise expand far beyond its size during parsing.
    let mut parsed_bytes = 0usize;
    let mut quoted = false;
    let mut closed = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let error = || ImportError {
            row: records.len() + 1,
            column: record.len() + 1,
            reason: "invalid CSV quoting",
        };
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                    closed = true;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if c == '"' {
            if !field.is_empty() || closed {
                return Err(error());
            }
            quoted = true;
        } else if c == delimiter {
            parsed_bytes =
                parsed_bytes.saturating_add(std::mem::size_of::<String>() + field.capacity());
            if parsed_bytes > MAX_RESULT_BYTES {
                return Err(ImportError {
                    row: records.len() + 1,
                    column: record.len() + 1,
                    reason: "result size limit exceeded",
                });
            }
            record.push(std::mem::take(&mut field));
            closed = false;
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            parsed_bytes = parsed_bytes.saturating_add(
                std::mem::size_of::<String>()
                    + std::mem::size_of::<Vec<String>>()
                    + field.capacity(),
            );
            if parsed_bytes > MAX_RESULT_BYTES {
                return Err(ImportError {
                    row: records.len() + 1,
                    column: record.len() + 1,
                    reason: "result size limit exceeded",
                });
            }
            record.push(std::mem::take(&mut field));
            records.push(std::mem::take(&mut record));
            if records.len() > DEFAULT_MAX_ROWS + usize::from(header) {
                return Err(ImportError {
                    row: records.len(),
                    column: 0,
                    reason: "row limit exceeded",
                });
            }
            closed = false;
        } else {
            if closed {
                return Err(error());
            }
            field.push(c);
        }
        if record.len() > 2000 {
            return Err(ImportError {
                row: records.len() + 1,
                column: 0,
                reason: "column limit exceeded",
            });
        }
    }
    if quoted {
        return Err(ImportError {
            row: records.len() + 1,
            column: record.len() + 1,
            reason: "invalid CSV quoting",
        });
    }
    if !field.is_empty() || closed || !record.is_empty() {
        parsed_bytes = parsed_bytes.saturating_add(
            std::mem::size_of::<String>() + std::mem::size_of::<Vec<String>>() + field.capacity(),
        );
        if parsed_bytes > MAX_RESULT_BYTES {
            return Err(ImportError {
                row: records.len() + 1,
                column: record.len() + 1,
                reason: "result size limit exceeded",
            });
        }
        record.push(field);
        records.push(record);
    }
    if records.is_empty() {
        return Err(ImportError {
            row: 1,
            column: 0,
            reason: "empty CSV",
        });
    }
    let columns = if header {
        records.remove(0)
    } else {
        (1..=types.len()).map(|i| format!("column_{i}")).collect()
    };
    convert(columns, types, &records, header)
}

/// Convert complete records without rounding decimals or losing leading zeros.
/// Row numbers are one-based, including the header when present.
pub fn convert(
    columns: Vec<String>,
    types: &[ColumnType],
    records: &[Vec<String>],
    header: bool,
) -> Result<QueryResult, ImportError> {
    if columns.is_empty() || columns.len() != types.len() || columns.len() > 2000 {
        return Err(ImportError {
            row: 1,
            column: 0,
            reason: "invalid column definitions",
        });
    }
    if records.len() > DEFAULT_MAX_ROWS {
        return Err(ImportError {
            row: DEFAULT_MAX_ROWS + 1 + usize::from(header),
            column: 0,
            reason: "row limit exceeded",
        });
    }
    let mut names = std::collections::HashSet::new();
    if let Some(index) = columns
        .iter()
        .position(|name| name.len() > MAX_COLUMN_NAME_BYTES)
    {
        return Err(ImportError {
            row: 1,
            column: index + 1,
            reason: "column name too long",
        });
    }
    if columns.iter().any(|name| {
        name.trim().is_empty() || name.contains('\0') || !names.insert(name.to_lowercase())
    }) {
        return Err(ImportError {
            row: 1,
            column: 0,
            reason: "invalid or duplicate column name",
        });
    }
    let mut result = QueryResult {
        columns,
        ..QueryResult::default()
    };
    let mut budget = ResultBudget::new(MAX_RESULT_BYTES);
    for (index, record) in records.iter().enumerate() {
        let row_number = index + 1 + usize::from(header);
        if record.len() != types.len() {
            return Err(ImportError {
                row: row_number,
                column: 0,
                reason: "column count mismatch",
            });
        }
        let mut row = Vec::with_capacity(types.len());
        for (column, (value, kind)) in record.iter().zip(types).enumerate() {
            let invalid = || ImportError {
                row: row_number,
                column: column + 1,
                reason: "invalid value for column type",
            };
            let converted = match kind {
                ColumnType::Text => Value::Text(value.clone()),
                ColumnType::Integer => Value::Int(value.parse().map_err(|_| invalid())?),
                ColumnType::Decimal if decimal_is_valid(value) => Value::Text(value.clone()),
                ColumnType::Date
                    if chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok() =>
                {
                    Value::Text(value.clone())
                }
                _ => return Err(invalid()),
            };
            row.push(converted);
        }
        if !budget.push(&mut result, row) || result.truncated {
            return Err(ImportError {
                row: row_number,
                column: 0,
                reason: "result size limit exceeded",
            });
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imported_column_names_are_bounded_in_utf8_bytes() {
        let ok = "界".repeat(341) + "a";
        assert_eq!(ok.len(), MAX_COLUMN_NAME_BYTES);
        assert!(parse_csv(&format!("{ok}\nvalue\n"), ',', true, &[ColumnType::Text]).is_ok());
        let too_long = format!("{ok}a");
        let error = parse_csv(
            &format!("{too_long}\nvalue\n"),
            ',',
            true,
            &[ColumnType::Text],
        )
        .unwrap_err();
        assert_eq!(
            (error.row, error.column, error.reason),
            (1, 1, "column name too long")
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long.xlsx");
        let mut book = rust_xlsxwriter::Workbook::new();
        let sheet = book.add_worksheet();
        sheet.write_string(0, 0, &too_long).unwrap();
        sheet.write_string(1, 0, "value").unwrap();
        book.save(&path).unwrap();
        assert_eq!(
            read_xlsx(&path, "Sheet1", "A1:A2", true, &[ColumnType::Text])
                .unwrap_err()
                .reason,
            "column name too long"
        );
    }
    #[test]
    fn excel_range_uses_cached_formula_and_preserves_explicit_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.xlsx");
        let mut workbook = rust_xlsxwriter::Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.set_name("Products").unwrap();
        sheet.write_string(0, 0, "code").unwrap();
        sheet.write_string(0, 1, "qty").unwrap();
        sheet.write_string(1, 0, "00123").unwrap();
        sheet
            .write_formula(1, 1, rust_xlsxwriter::Formula::new("=3+4").set_result("7"))
            .unwrap();
        workbook.save(&path).unwrap();
        let result = read_xlsx(
            &path,
            "Products",
            "A1:B2",
            true,
            &[ColumnType::Text, ColumnType::Integer],
        )
        .unwrap();
        assert_eq!(
            result.rows[0],
            vec![Value::Text("00123".into()), Value::Int(7)]
        );
        assert!(read_xlsx(&path, "Products", "B2:A1", true, &[ColumnType::Text]).is_err());
        assert!(read_xlsx(
            &path,
            "Products",
            "A1:XFD1048576",
            true,
            &[ColumnType::Text]
        )
        .is_err());
        assert!(read_xlsx(
            &path.with_extension("xlsm"),
            "Products",
            "A1:B2",
            true,
            &[ColumnType::Text, ColumnType::Integer]
        )
        .is_err());
    }

    #[test]
    fn excel_rejects_small_archive_with_oversized_expanded_entry() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("oversized.xlsx");
        let mut book = rust_xlsxwriter::Workbook::new();
        let sheet = book.add_worksheet();
        sheet.write_string(0, 0, "name").unwrap();
        sheet.write_string(1, 0, "valid").unwrap();
        book.save(&path).unwrap();
        assert!(read_xlsx(&path, "Sheet1", "A1:A2", true, &[ColumnType::Text]).is_ok());
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let mut zip = zip::ZipWriter::new_append(file).unwrap();
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("large-unused-data.bin", options).unwrap();
        let block = [b' '; 64 * 1024];
        for _ in 0..1025 {
            zip.write_all(&block).unwrap();
        }
        zip.finish().unwrap();
        assert!(
            std::fs::metadata(&path).unwrap().len() < 1024 * 1024,
            "fixture did not compress"
        );
        let error = read_xlsx(&path, "Sheet1", "A1:A2", true, &[ColumnType::Text]).unwrap_err();
        assert_eq!(error.reason, "invalid or unsafe Excel file");
    }

    #[test]
    fn bundled_excel_sample_is_readable() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/acceptance/macro/sample-inventory.xlsx");
        let result = read_xlsx(
            &path,
            "Inventory",
            "A1:B3",
            true,
            &[ColumnType::Text, ColumnType::Integer],
        )
        .unwrap();
        assert_eq!(
            result.rows,
            vec![
                vec![Value::Text("00123".into()), Value::Int(7)],
                vec![Value::Text("00456".into()), Value::Int(12)]
            ]
        );
    }

    #[test]
    fn bundled_csv_sample_preserves_codes_and_decimal_precision() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/acceptance/macro/sample-inventory.csv");
        let result = read_csv(
            &path,
            crate::fileio::TextEncoding::Utf8,
            ',',
            true,
            &[ColumnType::Text, ColumnType::Integer, ColumnType::Decimal],
        )
        .unwrap();
        assert_eq!(
            result.rows,
            vec![
                vec![
                    Value::Text("00123".into()),
                    Value::Int(10),
                    Value::Text("1234.50".into())
                ],
                vec![
                    Value::Text("00042".into()),
                    Value::Int(3),
                    Value::Text("99.99".into())
                ]
            ]
        );
    }

    #[test]
    fn a1_parser_rejects_bad_ranges() {
        assert_eq!(a1_cell("A1"), Some((0, 0)));
        assert_eq!(a1_cell("XFD1048576"), Some((1048575, 16383)));
        for bad in ["A0", "a1", "XFE1", "A1048577", "A1:B2", "$A$1"] {
            assert!(a1_cell(bad).is_none(), "{bad}");
        }
    }
    #[test]
    fn excel_rejects_external_formula_in_an_unselected_sheet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("external.xlsx");
        let mut workbook = rust_xlsxwriter::Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.set_name("Data").unwrap();
        sheet.write_string(0, 0, "name").unwrap();
        sheet.write_string(1, 0, "safe").unwrap();
        let other = workbook.add_worksheet();
        other.set_name("Other").unwrap();
        other
            .write_formula(
                0,
                0,
                rust_xlsxwriter::Formula::new("='[other.xlsx]Sheet1'!A1").set_result("1"),
            )
            .unwrap();
        workbook.save(&path).unwrap();
        assert!(read_xlsx(&path, "Data", "A1:A2", true, &[ColumnType::Text]).is_err());
    }

    #[test]
    fn excel_rejects_sparse_sheet_with_excessive_cell_span() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sparse.xlsx");
        let mut workbook = rust_xlsxwriter::Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.write_string(0, 0, "name").unwrap();
        sheet.write_string(1_048_575, 16_383, "far").unwrap();
        workbook.save(&path).unwrap();
        assert!(read_xlsx(&path, "Sheet1", "A1:A2", true, &[ColumnType::Text]).is_err());
    }
    #[test]
    fn exact_text_integer_decimal_and_date_are_preserved() {
        let records = vec![vec![
            "00123".into(),
            "9007199254740993".into(),
            "12345678901234567890.123456789".into(),
            "2026-11-25".into(),
        ]];
        let result = convert(
            vec!["code".into(), "id".into(), "amount".into(), "date".into()],
            &[
                ColumnType::Text,
                ColumnType::Integer,
                ColumnType::Decimal,
                ColumnType::Date,
            ],
            &records,
            true,
        )
        .unwrap();
        assert_eq!(result.rows[0][0], Value::Text("00123".into()));
        assert_eq!(result.rows[0][1], Value::Int(9007199254740993));
        assert_eq!(
            result.rows[0][2],
            Value::Text("12345678901234567890.123456789".into())
        );
    }
    #[test]
    fn invalid_values_and_inconsistent_rows_fail_with_position() {
        let columns = vec!["a".into(), "b".into()];
        let error = convert(
            columns.clone(),
            &[ColumnType::Text, ColumnType::Date],
            &[vec!["".into(), "2026-02-30".into()]],
            true,
        )
        .unwrap_err();
        assert_eq!((error.row, error.column), (2, 2));
        assert!(convert(
            columns,
            &[ColumnType::Text, ColumnType::Decimal],
            &[vec!["1".into(), "1e4".into()]],
            false
        )
        .is_err());
    }
    #[test]
    fn csv_reads_quoted_delimiters_quotes_and_embedded_newlines() {
        let result = parse_csv(
            "code,note\r\n001,\"one, \"\"two\"\"\r\nthree\"\r\n",
            ',',
            true,
            &[ColumnType::Text, ColumnType::Text],
        )
        .unwrap();
        assert_eq!(result.rows[0][0], Value::Text("001".into()));
        assert_eq!(
            result.rows[0][1],
            Value::Text("one, \"two\"\r\nthree".into())
        );
    }
    #[test]
    fn csv_rejects_unclosed_or_misplaced_quotes_and_short_rows() {
        for text in [
            "a,b\n1,\"open",
            "a,b\n1,\"quoted\"junk",
            "a,b\n1,mid\"quote",
            "a,b\n1",
        ] {
            assert!(
                parse_csv(text, ',', true, &[ColumnType::Text, ColumnType::Text]).is_err(),
                "{text}"
            );
        }
    }
    #[test]
    fn csv_rejects_many_small_fields_before_memory_expands_unbounded() {
        let line = format!("{}\n", ",".repeat(1999));
        let text = line.repeat(1000);
        let types = vec![ColumnType::Text; 2000];
        let error = parse_csv(&text, ',', false, &types).unwrap_err();
        assert_eq!(error.reason, "result size limit exceeded");
    }
}
