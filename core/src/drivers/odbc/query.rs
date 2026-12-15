//! パラメータ付き実行と上限付きバッチ取得。
use crate::{
    error::{Error, Result},
    types::{
        clip, mark_text_truncated, BindValue, QueryResult, ResultBudget, Value, MAX_CELL_CHARS,
        MAX_RESULT_BYTES,
    },
};
#[cfg(feature = "sqlite")]
use odbc_api::ResultSetMetadata;
use odbc_api::{
    buffers::{BufferDesc, ColumnarDynBuffer, Indicator},
    parameter::{InputParameter, WithDataType},
    Bit, Connection, Cursor, DataType, IntoParameter,
};

fn sql_error(error: odbc_api::Error) -> Error {
    // 診断本文には接続文字列等が混入する可能性があるため、SQLSTATEのみ表示する。
    let state = match &error {
        odbc_api::Error::Diagnostics { record, .. } => safe_sqlstate(record.state.as_str()),
        _ => None,
    };
    let suffix = state
        .map(|state| format!(" (SQLSTATE: {state})"))
        .unwrap_or_default();
    Error::Sql(format!("ODBCのSQL実行または結果取得に失敗しました{suffix}"))
}

fn safe_sqlstate(state: &str) -> Option<&str> {
    (state.len() == 5
        && state
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()))
    .then_some(state)
}
fn binary_type(ty: DataType) -> bool {
    matches!(
        ty,
        DataType::Binary { .. } | DataType::Varbinary { .. } | DataType::LongVarbinary { .. }
    )
}

#[cfg(feature = "sqlite")]
pub(super) enum StageMessage {
    Columns(Vec<String>, Vec<crate::federated::SqliteAffinity>),
    Row(Vec<crate::federated::StagedValue>),
}

/// 同期ODBC側。受信側が破棄された場合も逐次終了する。
#[cfg(feature = "sqlite")]
pub(super) fn stage_access(
    conn: &Connection<'_>,
    table: &str,
    send: tokio::sync::mpsc::Sender<StageMessage>,
    cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<()> {
    use crate::federated::{SqliteAffinity as A, StagedValue as V};
    use std::sync::atomic::Ordering;
    if table.is_empty() || table.contains(['[', ']', '\0']) {
        return Err(Error::Sql("Accessの表名を安全に引用できません".into()));
    }
    let sql = format!("SELECT * FROM [{table}]");
    let mut cursor = conn
        .execute(&sql, (), None)
        .map_err(sql_error)?
        .ok_or_else(|| Error::Sql("Accessから表を取得できません".into()))?;
    let count = usize::try_from(cursor.num_result_cols().map_err(sql_error)?)
        .map_err(|_| Error::Sql("ODBCの列数が不正です".into()))?;
    if count == 0 || count > 1024 {
        return Err(Error::Sql("ODBCの列数が不正です".into()));
    }
    let cap = (4 * 1024 * 1024 / count / 2).clamp(1, 1_000_000);
    let mut names = Vec::with_capacity(count);
    let mut types = Vec::with_capacity(count);
    let mut descs = Vec::with_capacity(count);
    let mut affinities = Vec::with_capacity(count);
    for i in 1..=count {
        let col = u16::try_from(i).map_err(|_| Error::Sql("ODBCの列数が不正です".into()))?;
        names.push(cursor.col_name(col).map_err(sql_error)?);
        let ty = cursor.col_data_type(col).map_err(sql_error)?;
        let affinity = match ty {
            DataType::Bit
            | DataType::TinyInt
            | DataType::SmallInt
            | DataType::Integer
            | DataType::BigInt => A::Integer,
            DataType::Real | DataType::Float { .. } | DataType::Double => A::Real,
            DataType::Char { .. }
            | DataType::WChar { .. }
            | DataType::Varchar { .. }
            | DataType::WVarchar { .. }
            | DataType::LongVarchar { .. }
            | DataType::WLongVarchar { .. }
            | DataType::Date
            | DataType::Time { .. }
            | DataType::Timestamp { .. } => A::Text,
            DataType::Binary { .. }
            | DataType::Varbinary { .. }
            | DataType::LongVarbinary { .. } => A::Blob,
            _ => {
                return Err(Error::Unsupported(
                    "Accessのこの列型は精度を保って結合できません".into(),
                ))
            }
        };
        descs.push(if binary_type(ty) {
            BufferDesc::Binary { max_bytes: cap }
        } else {
            BufferDesc::WText { max_str_len: cap }
        });
        types.push(ty);
        affinities.push(affinity);
    }
    // Access ODBC can silently drop fractional seconds when fetching a DATETIME.
    // Evaluate exactness inside Access on the same row as the data being copied.
    let date_columns: Vec<usize> = types
        .iter()
        .enumerate()
        .filter_map(|(i, ty)| {
            matches!(
                ty,
                DataType::Date | DataType::Time { .. } | DataType::Timestamp { .. }
            )
            .then_some(i)
        })
        .collect();
    if !date_columns.is_empty() {
        let mut projected = Vec::with_capacity(names.len());
        for name in &names {
            if name.is_empty() || name.contains(['[', ']', '\0']) {
                return Err(Error::Unsupported(
                    "Accessの列名を安全に検証できません".into(),
                ));
            }
            projected.push(format!("[{name}]"));
        }
        let mut checks = Vec::with_capacity(date_columns.len());
        for &i in &date_columns {
            let name = &names[i];
            if name.is_empty() || name.contains(['[', ']', '\0']) {
                return Err(Error::Unsupported(
                    "Accessの日時列名を安全に検証できません".into(),
                ));
            }
            let col = format!("IIF([{name}] IS NULL, #1899-12-30#, [{name}])");
            checks.push(format!("(CDbl({col}) = CDbl(DateSerial(Year({col}),Month({col}),Day({col})) + TimeSerial(Hour({col}),Minute({col}),Second({col}))))"));
            descs.push(BufferDesc::WText { max_str_len: 16 });
        }
        let checked_sql = format!(
            "SELECT {}, {} FROM [{table}]",
            projected.join(", "),
            checks.join(", ")
        );
        drop(cursor);
        cursor = conn
            .execute(&checked_sql, (), None)
            .map_err(sql_error)?
            .ok_or_else(|| Error::Sql("Accessから表を取得できません".into()))?;
        if usize::try_from(cursor.num_result_cols().map_err(sql_error)?).ok()
            != Some(count + date_columns.len())
        {
            return Err(Error::Sql("Accessの日時精度を検証できません".into()));
        }
    }
    send.blocking_send(StageMessage::Columns(names, affinities))
        .map_err(|_| Error::Cancelled)?;
    let mut buffer = ColumnarDynBuffer::try_from_descs(1, descs).map_err(sql_error)?;
    let mut cursor = cursor.bind_buffer(&mut buffer).map_err(sql_error)?;
    loop {
        if cancellation.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let Some(block) = cursor.fetch().map_err(sql_error)? else {
            break;
        };
        let mut values = Vec::with_capacity(count);
        for (i, ty) in types.iter().enumerate() {
            let slice = block.column(i);
            let value = if let Some(view) = slice.as_binary() {
                if view.has_truncated_values().is_some() {
                    return Err(Error::Sql("ODBCのバイナリが取込上限を超えました".into()));
                }
                view.get(0).map_or(V::Null, |b| V::Binary(b.to_vec()))
            } else if let Some(view) = slice.as_wide_text() {
                if view.has_truncated_values().is_some() {
                    return Err(Error::Sql("ODBCの文字列が取込上限を超えました".into()));
                }
                match view.get(0) {
                    None => V::Null,
                    Some(units) => {
                        let text = String::from_utf16(units)
                            .map_err(|_| Error::Sql("ODBC文字列を変換できません".into()))?;
                        match ty {
                            DataType::Bit => match text.trim().to_ascii_lowercase().as_str() {
                                // Access YES/NO uses -1 for true in numeric expressions.
                                // SQLite binds Rust bool as 1, which changes equality and JOINs.
                                "1" | "-1" | "true" => V::Int(-1),
                                "0" | "false" => V::Int(0),
                                _ => return Err(Error::Sql("ODBCの真偽値を変換できません".into())),
                            },
                            DataType::TinyInt
                            | DataType::SmallInt
                            | DataType::Integer
                            | DataType::BigInt => V::Int(
                                text.trim()
                                    .parse()
                                    .map_err(|_| Error::Sql("ODBCの整数を変換できません".into()))?,
                            ),
                            DataType::Real | DataType::Float { .. } | DataType::Double => V::Float(
                                text.trim()
                                    .parse()
                                    .map_err(|_| Error::Sql("ODBCの数値を変換できません".into()))?,
                            ),
                            _ => V::Text(text),
                        }
                    }
                }
            } else {
                return Err(Error::Sql("ODBCの結果バッファが不正です".into()));
            };
            values.push(value);
        }
        for (offset, &source_index) in date_columns.iter().enumerate() {
            let col = block.column(count + offset);
            let view = col
                .as_wide_text()
                .ok_or_else(|| Error::Sql("Accessの日時精度を検証できません".into()))?;
            if view.has_truncated_values().is_some() {
                return Err(Error::Sql("Accessの日時精度を検証できません".into()));
            }
            match (view.get(0), &values[source_index]) {
                (Some(units), V::Text(_) | V::Null) => {
                    let text = String::from_utf16(units)
                        .map_err(|_| Error::Sql("Accessの日時精度を検証できません".into()))?;
                    if !matches!(
                        text.trim().to_ascii_lowercase().as_str(),
                        "1" | "-1" | "true"
                    ) {
                        return Err(Error::Unsupported(
                            "Access日時の秒未満を正確に取得できないため結合できません".into(),
                        ));
                    }
                }
                _ => return Err(Error::Sql("Accessの日時精度を検証できません".into())),
            }
        }
        send.blocking_send(StageMessage::Row(values))
            .map_err(|_| Error::Cancelled)?;
    }
    Ok(())
}
fn convert(ty: DataType, s: String) -> Result<Value> {
    let trimmed = s.trim();
    match ty {
        DataType::Bit => match trimmed.to_ascii_lowercase().as_str() {
            "1" | "-1" | "true" => Ok(Value::Bool(true)),
            "0" | "false" => Ok(Value::Bool(false)),
            _ => Err(Error::Sql("ODBCの真偽値を変換できません".into())),
        },
        DataType::TinyInt | DataType::SmallInt | DataType::Integer | DataType::BigInt => trimmed
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| Error::Sql("ODBCの整数を変換できません".into())),
        DataType::Real | DataType::Float { .. } | DataType::Double => trimmed
            .parse::<f64>()
            .map(Value::Float)
            .map_err(|_| Error::Sql("ODBCの数値を変換できません".into())),
        _ => Ok(Value::Text(clip(s))),
    }
}
fn parameters(args: &[BindValue], access_driver: bool) -> Result<Vec<Box<dyn InputParameter>>> {
    args.iter()
        .map(|v| -> Result<Box<dyn InputParameter>> {
            Ok(match v {
                BindValue::Null => Box::new(Option::<String>::None.into_parameter()),
                BindValue::Bool(v) => Box::new(Bit::from_bool(*v)),
                BindValue::Int32(v) => Box::new(*v),
                BindValue::Int(v) if access_driver => {
                    Box::new(i32::try_from(*v).map_err(|_| {
                        Error::Sql(
                            "Accessドライバーでは32bit範囲外の整数パラメータを扱えません".into(),
                        )
                    })?)
                }
                BindValue::Int(v) => Box::new(*v),
                BindValue::Float(v) => Box::new(*v),
                BindValue::Text(v) if access_driver && v.encode_utf16().count() > 4000 => {
                    Box::new(WithDataType {
                        value: v.clone().into_parameter(),
                        data_type: DataType::Other {
                            data_type: odbc_api::sys::SqlDataType::EXT_W_LONG_VARCHAR,
                            column_size: std::num::NonZeroUsize::new(v.encode_utf16().count()),
                            decimal_digits: 0,
                        },
                    })
                }
                BindValue::Text(v) => Box::new(v.clone().into_parameter()),
                BindValue::Date(v) => Box::new(v.format("%Y-%m-%d").to_string().into_parameter()),
                BindValue::Datetime(v) => {
                    Box::new(v.format("%Y-%m-%d %H:%M:%S").to_string().into_parameter())
                }
            })
        })
        .collect()
}

pub(super) fn execute(
    conn: &Connection<'_>,
    sql: &str,
    args: &[BindValue],
    max_rows: usize,
    access_driver: bool,
) -> Result<QueryResult> {
    let params = parameters(args, access_driver)?;
    let mut prepared = conn.prepare(sql).map_err(sql_error)?;
    let mut result = QueryResult::default();
    {
        let cursor = prepared.execute(params.as_slice()).map_err(sql_error)?;
        if let Some(cursor) = cursor {
            return read_cursor(cursor, max_rows);
        }
    }
    set_affected_count(&mut result, prepared.row_count().map_err(sql_error)?);
    Ok(result)
}

fn set_affected_count(result: &mut QueryResult, count: Option<usize>) {
    match count {
        Some(count) => result.affected = count as u64,
        None => result.affected_unknown = true,
    }
}

pub(super) fn read_cursor(mut cursor: impl Cursor, max_rows: usize) -> Result<QueryResult> {
    let count = usize::try_from(cursor.num_result_cols().map_err(sql_error)?)
        .map_err(|_| Error::Sql("ODBCの列数が不正です".into()))?;
    let mut result = QueryResult::default();
    let mut types = Vec::with_capacity(count);
    let mut descs = Vec::with_capacity(count);
    let cap = (8 * 1024 * 1024 / count.max(1) / 2).clamp(64, MAX_CELL_CHARS * 2 + 2);
    let mut binary = false;
    let mut bytes_per_row = 0usize;
    for i in 1..=count {
        let col = u16::try_from(i).map_err(|_| Error::Sql("ODBCの列数が多すぎます".into()))?;
        result
            .columns
            .push(cursor.col_name(col).map_err(sql_error)?);
        let ty = cursor.col_data_type(col).map_err(sql_error)?;
        let desc = if binary_type(ty) {
            binary = true;
            bytes_per_row = bytes_per_row.saturating_add(16);
            BufferDesc::Binary { max_bytes: 1 }
        } else {
            let size = cursor
                .col_display_size(col)
                .map_err(sql_error)?
                .map(|s| s.get().saturating_mul(2))
                .unwrap_or(cap)
                .clamp(1, cap);
            bytes_per_row = bytes_per_row
                .saturating_add(size.saturating_add(1).saturating_mul(2).saturating_add(8));
            BufferDesc::WText { max_str_len: size }
        };
        types.push(ty);
        descs.push(desc);
    }
    if count == 0 {
        return Ok(result);
    }
    // バイナリ値は個別の長さを取り違えないよう1行ずつ取得する。
    let batch = if binary {
        1
    } else {
        (8 * 1024 * 1024 / bytes_per_row.max(1)).clamp(1, 64)
    };
    let mut buffers = ColumnarDynBuffer::try_from_descs(batch, descs).map_err(sql_error)?;
    let mut cursor = cursor.bind_buffer(&mut buffers).map_err(sql_error)?;
    let mut budget = ResultBudget::for_clipped_cells(MAX_RESULT_BYTES);
    while let Some(block) = cursor.fetch().map_err(sql_error)? {
        for row in 0..block.num_rows() {
            if result.rows.len() >= max_rows {
                result.truncated = true;
                result.affected = result.rows.len() as u64;
                return Ok(result);
            }
            let mut values = Vec::with_capacity(count);
            for (i, ty) in types.iter().enumerate() {
                let slice = block.column(i);
                let value = if let Some(view) = slice.as_binary() {
                    match view.get(row) {
                        None => Value::Null,
                        Some(bytes) => match view.has_truncated_values() {
                            Some(Indicator::Length(n)) => Value::Bytes(n),
                            Some(Indicator::NoTotal) => {
                                return Err(Error::Sql("ODBCのバイナリ長を取得できません".into()))
                            }
                            _ => Value::Bytes(bytes.len()),
                        },
                    }
                } else if let Some(view) = slice.as_wide_text() {
                    match view.get(row) {
                        None => Value::Null,
                        Some(units) => {
                            let truncated = view.has_truncated_values().is_some()
                                && units.len() == view.max_len();
                            if truncated && view.max_len() < MAX_CELL_CHARS * 2 {
                                return Err(Error::Sql(
                                    "ODBCの文字列が取得バッファを超えました".into(),
                                ));
                            }
                            let units = if truncated
                                && units.last().is_some_and(|c| (0xD800..=0xDBFF).contains(c))
                            {
                                units.get(..units.len().saturating_sub(1)).unwrap_or(units)
                            } else {
                                units
                            };
                            let text = String::from_utf16(units).map_err(|_| {
                                Error::Sql("ODBCの文字列をUTF-16から変換できません".into())
                            })?;
                            let value = convert(*ty, text)?;
                            if truncated {
                                if let Value::Text(text) = value {
                                    mark_text_truncated(&mut result);
                                    Value::Text(text)
                                } else {
                                    return Err(Error::Sql("ODBCの値が切り詰められました".into()));
                                }
                            } else {
                                value
                            }
                        }
                    }
                } else {
                    return Err(Error::Sql("ODBCの結果バッファが不正です".into()));
                };
                values.push(value);
            }
            if !budget.push(&mut result, values) {
                result.affected = result.rows.len() as u64;
                return Ok(result);
            }
        }
    }
    result.affected = result.rows.len() as u64;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_affected_count_is_distinct_from_zero() {
        let mut unknown = QueryResult::default();
        set_affected_count(&mut unknown, None);
        assert!(unknown.affected_unknown);
        let mut zero = QueryResult::default();
        set_affected_count(&mut zero, Some(0));
        assert!(!zero.affected_unknown);
        assert_eq!(zero.affected, 0);
    }
    #[test]
    fn diagnostic_state_excludes_arbitrary_driver_text() {
        assert_eq!(safe_sqlstate("HYT00"), Some("HYT00"));
        assert_eq!(safe_sqlstate("42S02"), Some("42S02"));
        assert_eq!(safe_sqlstate("a1234"), None);
        assert_eq!(safe_sqlstate("PWD=x"), None);
        assert_eq!(safe_sqlstate("HYT00;PWD=secret"), None);
        assert_eq!(safe_sqlstate("認証"), None);
    }
    #[test]
    fn textual_types_keep_numeric_precision() {
        assert_eq!(
            convert(DataType::Bit, "-1".into()).unwrap(),
            Value::Bool(true)
        );
        assert_eq!(
            convert(DataType::Integer, "42".into()).unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            convert(
                DataType::Decimal {
                    precision: 20,
                    scale: 2
                },
                "123456789012345678.50".into()
            )
            .unwrap(),
            Value::Text("123456789012345678.50".into())
        );
    }
}
