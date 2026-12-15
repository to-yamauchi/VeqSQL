//! ODBCカタログAPIを使うツリーとスキーマ。
use crate::{
    error::{Error, Result},
    types::{Node, NodeKind, Schema},
};
use odbc_api::{
    buffers::{BufferDesc, ColumnarBuffer},
    Connection, Cursor, IntoParameter,
};

fn metadata_error(_: odbc_api::Error) -> Error {
    Error::Sql("ODBCのカタログ情報を取得できません".into())
}

// 必要な列だけをUTF-16でバッチ取得し、長すぎる名前を黙って切り詰めない。
fn metadata(
    mut cursor: impl Cursor,
    columns: &[u16],
    limit: usize,
) -> Result<Vec<Vec<Option<String>>>> {
    let total = u16::try_from(cursor.num_result_cols().map_err(metadata_error)?)
        .map_err(|_| Error::Sql("ODBCのカタログ列数が不正です".into()))?;
    if columns.iter().any(|c| *c == 0 || *c > total) {
        return Err(Error::Sql("ODBCのカタログ列が不足しています".into()));
    }
    let mut bound = Vec::new();
    for &column in columns {
        let buffer = BufferDesc::WText { max_str_len: 2048 }
            .try_column_buffer(32)
            .map_err(|_| Error::Sql("ODBCカタログ用メモリを確保できません".into()))?;
        bound.push((column, buffer));
    }
    let mut buffer = ColumnarBuffer::new(bound);
    let mut block_cursor = cursor.bind_buffer(&mut buffer).map_err(metadata_error)?;
    let mut result = Vec::new();
    while let Some(block) = block_cursor.fetch().map_err(metadata_error)? {
        for row in 0..block.num_rows() {
            if result.len() >= limit {
                return Ok(result);
            }
            let mut values = Vec::with_capacity(columns.len());
            for i in 0..columns.len() {
                let Some(view) = block.column(i).as_wide_text() else {
                    return Err(Error::Sql("ODBCカタログバッファが不正です".into()));
                };
                if view.has_truncated_values().is_some() {
                    return Err(Error::Sql("ODBCカタログの値が長すぎます".into()));
                }
                values.push(
                    view.get(row)
                        .map(|v| {
                            String::from_utf16(v).map_err(|_| {
                                Error::Sql("ODBCカタログの文字を変換できません".into())
                            })
                        })
                        .transpose()?,
                );
            }
            result.push(values);
        }
    }
    Ok(result)
}

fn field(row: &[Option<String>], index: usize) -> &str {
    row.get(index).and_then(Option::as_deref).unwrap_or("")
}
fn tables(conn: &Connection<'_>) -> Result<Vec<(String, String)>> {
    let cursor = conn
        .preallocate()
        .map_err(metadata_error)?
        .into_tables_cursor("", "", "%", "TABLE,VIEW")
        .map_err(metadata_error)?;
    let records = metadata(cursor, &[3, 4], 100_000)?;
    let mut result: Vec<_> = records
        .iter()
        .filter_map(|row| {
            let name = field(row, 0);
            let kind = field(row, 1);
            if name.is_empty()
                || name.to_ascii_lowercase().starts_with("msys")
                || !(kind.eq_ignore_ascii_case("TABLE") || kind.eq_ignore_ascii_case("VIEW"))
            {
                None
            } else {
                Some((name.to_owned(), kind.to_owned()))
            }
        })
        .collect();
    result.sort_by_cached_key(|(name, _)| name.to_lowercase());
    result.dedup();
    Ok(result)
}
fn columns(conn: &Connection<'_>) -> Result<Vec<Vec<Option<String>>>> {
    let cursor = conn
        .preallocate()
        .map_err(metadata_error)?
        .into_columns_cursor("", "", "%", "%")
        .map_err(metadata_error)?;
    metadata(cursor, &[3, 4, 6, 17], 100_001)
}

/// 現行のODBCツリーはスキーマを識別できないため、同名があれば混ぜずに中止する。
fn oracle_columns(conn: &Connection<'_>, target: Option<&str>, owner: Option<&str>) -> Result<Vec<Vec<Option<String>>>> {
    let cursor = conn
        .preallocate()
        .map_err(metadata_error)?
        .into_columns_cursor("", "", "%", "%")
        .map_err(metadata_error)?;
    let records = metadata(cursor, &[2, 3, 4, 6, 17], 100_001)?;
    if records.len() > 100_000 {
        return Err(Error::Sql("Oracleの列情報が上限を超えました".into()));
    }
    let mut owners = std::collections::HashMap::new();
    let mut result = Vec::new();
    for row in records {
        let schema = field(&row, 0);
        if owner.is_some_and(|expected| expected != schema) { continue; }
        let table = field(&row, 1);
        if table.is_empty() || target.is_some_and(|value| value != table) {
            continue;
        }
        if schema.is_empty() {
            return Err(Error::Sql("Oracleの表のスキーマを確認できません".into()));
        }
        if owners
            .insert(table.to_owned(), schema.to_owned())
            .is_some_and(|old| old != schema)
        {
            return Err(Error::Sql(
                "異なるスキーマに同名の表があるため、列情報を区別できません".into(),
            ));
        }
        result.push(row.into_iter().skip(1).collect());
    }
    Ok(result)
}

fn oracle_tables(conn: &Connection<'_>, owner: Option<&str>) -> Result<Vec<(String, String)>> {
    let cursor = conn
        .preallocate()
        .map_err(metadata_error)?
        .into_tables_cursor("", "", "%", "TABLE,VIEW")
        .map_err(metadata_error)?;
    let records = metadata(cursor, &[2, 3, 4], 100_001)?;
    if records.len() > 100_000 {
        return Err(Error::Sql("Oracleの表情報が上限を超えました".into()));
    }
    let mut owners = std::collections::HashMap::new();
    let mut result = Vec::new();
    for row in records {
        let schema = field(&row, 0);
        if owner.is_some_and(|expected| expected != schema) { continue; }
        let table = field(&row, 1);
        let kind = field(&row, 2);
        if table.is_empty()
            || !(kind.eq_ignore_ascii_case("TABLE") || kind.eq_ignore_ascii_case("VIEW"))
        {
            continue;
        }
        if schema.is_empty() {
            return Err(Error::Sql("Oracleの表のスキーマを確認できません".into()));
        }
        if owners
            .insert(table.to_owned(), schema.to_owned())
            .is_some_and(|old| old != schema)
        {
            return Err(Error::Sql(
                "異なるスキーマに同名の表があるため、表一覧を区別できません".into(),
            ));
        }
        result.push((table.to_owned(), kind.to_owned()));
    }
    result.sort_by_cached_key(|(name, _)| name.to_lowercase());
    result.dedup();
    Ok(result)
}

fn oracle_indexes(conn: &Connection<'_>) -> Result<Vec<(String, String)>> {
    let cursor = conn
        .execute(
            "SELECT INDEX_NAME, TABLE_NAME FROM ALL_INDEXES WHERE TABLE_OWNER=SYS_CONTEXT('USERENV','CURRENT_SCHEMA') ORDER BY INDEX_NAME, TABLE_NAME",
            (),
            None,
        )
        .map_err(|_| Error::Sql("Oracleのインデックス情報を取得できません".into()))?
        .ok_or_else(|| Error::Sql("Oracleのインデックス情報を取得できません".into()))?;
    let records = metadata(cursor, &[1, 2], 100_001)?;
    if records.len() > 100_000 {
        return Err(Error::Sql(
            "Oracleのインデックス情報が上限を超えました".into(),
        ));
    }
    Ok(records
        .into_iter()
        .filter_map(|row| {
            let name = field(&row, 0);
            let table = field(&row, 1);
            (!name.is_empty() && !table.is_empty()).then(|| (name.to_owned(), table.to_owned()))
        })
        .collect())
}

fn oracle_primary_keys(
    conn: &Connection<'_>,
    table: &str,
) -> Result<(Vec<Vec<Option<String>>>, bool)> {
    let param = table.to_owned().into_parameter();
    let cursor = conn.execute(
        "SELECT c.COLUMN_NAME, c.POSITION FROM ALL_TABLES t LEFT JOIN ALL_CONSTRAINTS k ON k.OWNER=t.OWNER AND k.TABLE_NAME=t.TABLE_NAME AND k.CONSTRAINT_TYPE='P' LEFT JOIN ALL_CONS_COLUMNS c ON c.OWNER=k.OWNER AND c.CONSTRAINT_NAME=k.CONSTRAINT_NAME AND c.TABLE_NAME=t.TABLE_NAME WHERE t.OWNER=SYS_CONTEXT('USERENV','CURRENT_SCHEMA') AND t.TABLE_NAME=? ORDER BY c.POSITION",
        (&param,), None,
    ).map_err(|_| Error::Sql("Oracleの主キー情報を取得できません".into()))?
        .ok_or_else(|| Error::Sql("Oracleの主キー情報を取得できません".into()))?;
    let rows = metadata(cursor, &[1, 2], 100_001)?;
    if rows.len() > 100_000 {
        return Err(Error::Sql("Oracleの主キー情報が上限を超えました".into()));
    }
    let unavailable = rows.is_empty();
    Ok((rows, unavailable))
}
pub(super) fn list_children(
    conn: &Connection<'_>,
    name: &str,
    path: &[String],
    access: Option<&super::access_metadata::AccessMetadata>,
    oracle: bool,
    owner: Option<&str>,
) -> Result<Vec<Node>> {
    if path.is_empty() {
        return Ok(vec![Node::new(NodeKind::Db, name, true)]);
    }
    if path.first().and_then(|p| p.strip_prefix("db:")) != Some(name) {
        return Ok(vec![]);
    }
    if path.len() == 1 {
        let records = if oracle {
            oracle_tables(conn, owner)?
        } else {
            tables(conn)?
        };
        let views = records
            .iter()
            .filter(|(_, k)| k.eq_ignore_ascii_case("VIEW"))
            .count();
        let mut table = Node::new(NodeKind::Folder, "tables", true);
        table.label = "テーブル".into();
        table.count = Some((records.len() - views) as u64);
        let mut result = vec![table];
        if views > 0 {
            let mut view = Node::new(NodeKind::Folder, "views", true);
            view.label = "ビュー".into();
            view.count = Some(views as u64);
            result.push(view);
        }
        if let Some(access) = access {
            match access_indexes(access) {
                Some(indexes) if !indexes.is_empty() => {
                    let mut folder = Node::new(NodeKind::Folder, "indexes", true);
                    folder.label = "インデックス".into();
                    folder.count = Some(indexes.len() as u64);
                    result.push(folder);
                }
                None => {
                    let mut folder = Node::new(NodeKind::Folder, "indexes", false);
                    folder.label = "インデックス（取得できません）".into();
                    folder.comment = Some(
                        "ACE OLE DBを利用できないか、ファイルがロックされている可能性があります"
                            .into(),
                    );
                    result.push(folder);
                }
                _ => {}
            }
        }
        if oracle {
            match oracle_indexes(conn) {
                Ok(indexes) => {
                    let mut folder = Node::new(NodeKind::Folder, "indexes", true);
                    folder.label = "インデックス".into();
                    folder.count = Some(indexes.len() as u64);
                    result.push(folder);
                }
                Err(_) => {
                    let mut folder = Node::new(NodeKind::Folder, "indexes", false);
                    folder.label = "インデックス（取得できません）".into();
                    folder.comment = Some("Oracleのインデックス情報を取得できません".into());
                    result.push(folder);
                }
            }
        }
        return Ok(result);
    }
    if path.len() == 2 {
        if path.get(1).is_some_and(|p| p == "folder:indexes") {
            if oracle {
                return Ok(oracle_indexes(conn)?
                    .into_iter()
                    .map(|(name, table)| {
                        let mut node = Node::new(NodeKind::Index, &name, false);
                        node.key = format!(
                            "index:{}",
                            serde_json::to_string(&[&table, &name]).unwrap_or_default()
                        );
                        node.sub = Some(table);
                        node
                    })
                    .collect());
            }
            let Some(access) = access else {
                return Ok(vec![]);
            };
            return Ok(access_indexes(access).ok_or_else(|| Error::Sql("Accessのインデックス情報を取得できません。ACE OLE DBとファイルのロック状態を確認してください".into()))?.into_iter().map(|index| {
                let mut node = Node::new(NodeKind::Index, &index.name, false);
                // Accessのインデックス名は表内でのみ一意。双方を符号化して衝突を防ぐ。
                node.key = format!("index:{}", serde_json::to_string(&[&index.table, &index.name]).unwrap_or_default());
                node.sub = Some(index.table);
                node
            }).collect());
        }
        let (kind, label) = match path.get(1).map(String::as_str) {
            Some("folder:tables") => (NodeKind::Table, "TABLE"),
            Some("folder:views") => (NodeKind::View, "VIEW"),
            _ => return Ok(vec![]),
        };
        return Ok((if oracle {
            oracle_tables(conn, owner)?
        } else {
            tables(conn)?
        })
        .into_iter()
        .filter(|(_, k)| k.eq_ignore_ascii_case(label))
        .map(|(n, _)| Node::new(kind, &n, true))
        .collect());
    }
    if path.len() == 3 {
        let Some(table) = path
            .get(2)
            .and_then(|p| p.strip_prefix("table:").or_else(|| p.strip_prefix("view:")))
        else {
            return Ok(vec![]);
        };
        let mut records: Vec<_> = (if oracle {
            oracle_columns(conn, Some(table), owner)?
        } else {
            columns(conn)?
        })
        .into_iter()
        .filter(|r| field(r, 0) == table)
        .collect();
        records.sort_by_key(|r| field(r, 3).parse::<u32>().unwrap_or(u32::MAX));
        let (primary_keys, unavailable) =
            if oracle && path.get(2).is_some_and(|p| p.starts_with("table:")) {
                oracle_primary_keys(conn, table)?
            } else if path.get(2).is_some_and(|p| p.starts_with("table:")) {
                let statement = conn.preallocate().map_err(metadata_error)?;
                match statement.into_primary_keys_cursor(None, None, table) {
                    Ok(cursor) => (metadata(cursor, &[4, 5], 100_000)?, false),
                    Err(odbc_api::Error::Diagnostics { record, .. })
                        if record.state.0 == *b"IM001" || record.state.0 == *b"HYC00" =>
                    {
                        match access.and_then(|config| config.primary_keys(table)) {
                            Some(keys) => (
                                keys.into_iter()
                                    .map(|key| {
                                        vec![Some(key.name), key.position.map(|p| p.to_string())]
                                    })
                                    .collect(),
                                false,
                            ),
                            None => (Vec::new(), true),
                        }
                    }
                    Err(e) => return Err(metadata_error(e)),
                }
            } else {
                (Vec::new(), false)
            };
        return Ok(records
            .iter()
            .map(|r| {
                let mut n = Node::new(NodeKind::Column, field(r, 1), false);
                n.pk_info_unavailable = unavailable;
                let ty = field(r, 2);
                if !ty.is_empty() {
                    n.sub = Some(ty.into());
                    n.comment = Some(if unavailable {
                        format!("{ty}（主キー情報は取得できません）")
                    } else {
                        ty.into()
                    });
                } else if unavailable {
                    n.comment = Some("主キー情報は取得できません".into());
                }
                let matches_column = |p: &&Vec<Option<String>>| {
                    if oracle {
                        field(p, 0) == field(r, 1)
                    } else {
                        field(p, 0).eq_ignore_ascii_case(field(r, 1))
                    }
                };
                n.pk = primary_keys.iter().any(|p| matches_column(&p));
                n.pk_position = primary_keys
                    .iter()
                    .find(matches_column)
                    .and_then(|p| field(p, 1).parse::<u32>().ok())
                    .filter(|p| *p > 0);
                n
            })
            .collect());
    }
    Ok(vec![])
}

fn access_indexes(
    access: &super::access_metadata::AccessMetadata,
) -> Option<Vec<super::access_metadata::AccessIndex>> {
    let mut indexes = access.indexes()?;
    indexes.retain(|i| !i.table.is_empty() && !i.name.is_empty());
    indexes.sort_by_cached_key(|i| (i.name.to_lowercase(), i.table.to_lowercase()));
    indexes.dedup_by(|a, b| {
        a.name.eq_ignore_ascii_case(&b.name) && a.table.eq_ignore_ascii_case(&b.table)
    });
    Some(indexes)
}
pub(super) fn schema(conn: &Connection<'_>, oracle: bool, owner: Option<&str>) -> Result<Schema> {
    Ok(schema_from_columns(if oracle {
        oracle_columns(conn, None, owner)?
    } else {
        columns(conn)?
    }))
}

fn schema_from_columns(mut records: Vec<Vec<Option<String>>>) -> Schema {
    records.retain(|r| {
        !field(r, 0).to_ascii_lowercase().starts_with("msys") && !field(r, 0).is_empty()
    });
    records.sort_by_cached_key(|r| {
        (
            field(r, 0).to_lowercase(),
            field(r, 0).to_owned(),
            field(r, 3).parse::<u32>().unwrap_or(u32::MAX),
        )
    });
    let mut result = Schema::default();
    let mut count = 0usize;
    for row in records {
        let table = field(&row, 0);
        if result.tables.last().map(|t| t.0.as_str()) != Some(table) {
            if result.tables.len() >= 5000 {
                break;
            }
            result.tables.push((table.to_owned(), Vec::new()));
        }
        if count >= 100_000 {
            break;
        }
        if let Some(last) = result.tables.last_mut() {
            last.1.push(field(&row, 1).to_owned());
            count += 1;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_keeps_case_distinct_tables_and_column_order() {
        let row = |table: &str, column: &str, ordinal: &str| {
            vec![
                Some(table.into()),
                Some(column.into()),
                None,
                Some(ordinal.into()),
            ]
        };
        let schema = schema_from_columns(vec![
            row("items", "second", "2"),
            row("Items", "second_upper", "2"),
            row("items", "first", "1"),
            row("Items", "first_upper", "1"),
        ]);
        assert_eq!(schema.tables.len(), 2);
        assert_eq!(
            schema.tables[0],
            (
                "Items".into(),
                vec!["first_upper".into(), "second_upper".into()]
            )
        );
        assert_eq!(
            schema.tables[1],
            ("items".into(), vec!["first".into(), "second".into()])
        );
    }
}
