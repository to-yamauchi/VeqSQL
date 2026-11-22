//! SQL Serverのツリーと補完用スキーマ。
use super::sql_error;
use crate::{
    error::Result,
    types::{Node, NodeKind, Schema},
};
use futures_util::TryStreamExt;
use tiberius::{Client, Query, Row};
use tokio::net::TcpStream;
use tokio_util::compat::Compat;

fn quote_identifier(name: &str) -> String {
    format!("[{}]", name.replace(']', "]]"))
}

async fn rows(
    client: &mut Client<Compat<TcpStream>>,
    sql: &str,
    args: &[&str],
) -> Result<Vec<Row>> {
    let mut query = Query::new(sql);
    for arg in args {
        query.bind((*arg).to_owned());
    }
    let mut stream = query
        .query(client)
        .await
        .map_err(sql_error)?
        .into_row_stream();
    let mut result = Vec::new();
    while let Some(row) = stream.try_next().await.map_err(sql_error)? {
        result.push(row);
    }
    Ok(result)
}
fn string(row: &Row, i: usize) -> Result<String> {
    Ok(row
        .try_get::<&str, _>(i)
        .map_err(sql_error)?
        .unwrap_or_default()
        .to_owned())
}

pub(super) async fn list_children(
    client: &mut Client<Compat<TcpStream>>,
    path: &[String],
) -> Result<Vec<Node>> {
    if path.is_empty() {
        let result = rows(client, "SELECT name FROM sys.databases WHERE state=0 AND HAS_DBACCESS(name)=1 AND name NOT IN ('master','tempdb','model','msdb') ORDER BY LOWER(name),name", &[]).await?;
        return result
            .iter()
            .map(|r| Ok(Node::new(NodeKind::Db, &string(r, 0)?, true)))
            .collect();
    }
    let Some(db) = path.first().and_then(|p| p.strip_prefix("db:")) else {
        return Ok(vec![]);
    };
    if ["master", "tempdb", "model", "msdb"]
        .iter()
        .any(|s| s.eq_ignore_ascii_case(db))
    {
        return Ok(vec![]);
    }
    let db = quote_identifier(db);
    if path.len() == 1 {
        let sql = format!("SELECT name FROM {db}.sys.schemas WHERE name NOT IN ('sys','INFORMATION_SCHEMA','guest') AND name NOT LIKE 'db[_]%' ORDER BY LOWER(name),name");
        return rows(client, &sql, &[])
            .await?
            .iter()
            .map(|r| Ok(Node::new(NodeKind::Schema, &string(r, 0)?, true)))
            .collect();
    }
    let Some(schema) = path.get(1).and_then(|p| p.strip_prefix("schema:")) else {
        return Ok(vec![]);
    };
    if path.len() == 2 {
        let sql = format!("SELECT CAST(CASE WHEN EXISTS(SELECT 1 FROM {db}.sys.views v JOIN {db}.sys.schemas s ON s.schema_id=v.schema_id WHERE s.name=@P1) THEN 1 ELSE 0 END AS bit), CAST(CASE WHEN EXISTS(SELECT 1 FROM {db}.sys.procedures p JOIN {db}.sys.schemas s ON s.schema_id=p.schema_id WHERE s.name=@P1) THEN 1 ELSE 0 END AS bit), CAST(CASE WHEN EXISTS(SELECT 1 FROM {db}.sys.objects o JOIN {db}.sys.schemas s ON s.schema_id=o.schema_id WHERE s.name=@P1 AND o.type IN ('FN','IF','TF')) THEN 1 ELSE 0 END AS bit), CAST(CASE WHEN EXISTS(SELECT 1 FROM {db}.sys.indexes i JOIN {db}.sys.objects o ON o.object_id=i.object_id JOIN {db}.sys.schemas s ON s.schema_id=o.schema_id WHERE s.name=@P1 AND i.name IS NOT NULL) THEN 1 ELSE 0 END AS bit)");
        let records = rows(client, &sql, &[schema]).await?;
        let Some(row) = records.first() else {
            return Ok(vec![]);
        };
        let mut result = Vec::new();
        for (i, key, label) in [
            (None, "tables", "テーブル"),
            (Some(0), "views", "ビュー"),
            (Some(1), "procs", "プロシージャ"),
            (Some(2), "funcs", "関数"),
            (Some(3), "indexes", "インデックス"),
        ] {
            if i.map(|idx| row.try_get::<bool, _>(idx))
                .transpose()
                .map_err(sql_error)?
                .flatten()
                .unwrap_or(true)
            {
                let mut n = Node::new(NodeKind::Folder, key, true);
                n.label = label.into();
                result.push(n);
            }
        }
        return Ok(result);
    }
    if path.len() == 3 {
        let (sql,kind,expandable) = match path.get(2).map(String::as_str) {
            Some("folder:tables") => (format!("SELECT o.name, COALESCE(CONVERT(nvarchar(max),ep.value),'') FROM {db}.sys.tables o JOIN {db}.sys.schemas s ON s.schema_id=o.schema_id LEFT JOIN {db}.sys.extended_properties ep ON ep.class=1 AND ep.major_id=o.object_id AND ep.minor_id=0 AND ep.name='MS_Description' WHERE s.name=@P1 ORDER BY LOWER(o.name),o.name"),NodeKind::Table,true),
            Some("folder:views") => (format!("SELECT o.name, COALESCE(CONVERT(nvarchar(max),ep.value),'') FROM {db}.sys.views o JOIN {db}.sys.schemas s ON s.schema_id=o.schema_id LEFT JOIN {db}.sys.extended_properties ep ON ep.class=1 AND ep.major_id=o.object_id AND ep.minor_id=0 AND ep.name='MS_Description' WHERE s.name=@P1 ORDER BY LOWER(o.name),o.name"),NodeKind::View,true),
            Some("folder:procs") => (format!("SELECT o.name, '' FROM {db}.sys.procedures o JOIN {db}.sys.schemas s ON s.schema_id=o.schema_id WHERE s.name=@P1 ORDER BY LOWER(o.name),o.name"),NodeKind::Proc,false),
            Some("folder:funcs") => (format!("SELECT o.name, '' FROM {db}.sys.objects o JOIN {db}.sys.schemas s ON s.schema_id=o.schema_id WHERE s.name=@P1 AND o.type IN ('FN','IF','TF') ORDER BY LOWER(o.name),o.name"),NodeKind::Func,false),
            Some("folder:indexes") => (format!("SELECT DISTINCT i.name, '' FROM {db}.sys.indexes i JOIN {db}.sys.objects o ON o.object_id=i.object_id JOIN {db}.sys.schemas s ON s.schema_id=o.schema_id WHERE s.name=@P1 AND i.name IS NOT NULL ORDER BY i.name"),NodeKind::Index,false),
            _ => return Ok(vec![]),
        };
        return rows(client, &sql, &[schema])
            .await?
            .iter()
            .map(|r| {
                let mut n = Node::new(kind, &string(r, 0)?, expandable);
                let comment = string(r, 1)?;
                if !comment.is_empty() {
                    n.sub = Some(comment.clone());
                    n.comment = Some(comment);
                }
                Ok(n)
            })
            .collect();
    }
    if path.len() == 4 {
        let Some(table) = path
            .get(3)
            .and_then(|p| p.strip_prefix("table:").or_else(|| p.strip_prefix("view:")))
        else {
            return Ok(vec![]);
        };
        let sql = format!("SELECT c.name, CASE WHEN ty.name IN ('varchar','char','varbinary','binary','nvarchar','nchar') THEN ty.name+'('+CASE WHEN c.max_length=-1 THEN 'max' ELSE CONVERT(varchar(10),CASE WHEN ty.name IN ('nvarchar','nchar') THEN c.max_length/2 ELSE c.max_length END) END+')' WHEN ty.name IN ('decimal','numeric') THEN ty.name+'('+CONVERT(varchar(10),c.precision)+','+CONVERT(varchar(10),c.scale)+')' ELSE ty.name END, COALESCE(CONVERT(nvarchar(max),ep.value),''), CAST(CASE WHEN EXISTS(SELECT 1 FROM {db}.sys.indexes i JOIN {db}.sys.index_columns ic ON i.object_id=ic.object_id AND i.index_id=ic.index_id WHERE i.object_id=c.object_id AND i.is_primary_key=1 AND ic.column_id=c.column_id) THEN 1 ELSE 0 END AS bit), (SELECT CAST(ic.key_ordinal AS int) FROM {db}.sys.indexes i JOIN {db}.sys.index_columns ic ON i.object_id=ic.object_id AND i.index_id=ic.index_id WHERE i.object_id=c.object_id AND i.is_primary_key=1 AND ic.column_id=c.column_id AND ic.key_ordinal>0) FROM {db}.sys.columns c JOIN {db}.sys.objects o ON o.object_id=c.object_id JOIN {db}.sys.schemas s ON s.schema_id=o.schema_id JOIN {db}.sys.types ty ON ty.user_type_id=c.user_type_id LEFT JOIN {db}.sys.extended_properties ep ON ep.class=1 AND ep.major_id=c.object_id AND ep.minor_id=c.column_id AND ep.name='MS_Description' WHERE s.name=@P1 AND o.name=@P2 AND o.type IN ('U','V') ORDER BY c.column_id");
        return rows(client, &sql, &[schema, table])
            .await?
            .iter()
            .map(|r| {
                let mut n = Node::new(NodeKind::Column, &string(r, 0)?, false);
                let ty = string(r, 1)?;
                let comment = string(r, 2)?;
                n.sub = Some(ty.clone());
                n.comment = Some(if comment.is_empty() {
                    ty
                } else {
                    format!("{comment}（{ty}）")
                });
                n.pk = r.try_get::<bool, _>(3).map_err(sql_error)?.unwrap_or(false);
                n.pk_position = r
                    .try_get::<i32, _>(4)
                    .map_err(sql_error)?
                    .and_then(|p| u32::try_from(p).ok())
                    .filter(|p| *p > 0);
                Ok(n)
            })
            .collect();
    }
    Ok(vec![])
}

pub(super) async fn schema(client: &mut Client<Compat<TcpStream>>) -> Result<Schema> {
    let sql = "SELECT CASE WHEN s.name=SCHEMA_NAME() THEN o.name ELSE s.name+'.'+o.name END,c.name FROM sys.objects o JOIN sys.schemas s ON s.schema_id=o.schema_id LEFT JOIN sys.columns c ON c.object_id=o.object_id WHERE o.type IN ('U','V') AND s.name NOT IN ('sys','INFORMATION_SCHEMA','guest') AND s.name NOT LIKE 'db[_]%' ORDER BY 1,c.column_id";
    let mut stream = client
        .query(sql, &[])
        .await
        .map_err(sql_error)?
        .into_row_stream();
    let mut result = Schema::default();
    let mut count = 0usize;
    while let Some(row) = stream.try_next().await.map_err(sql_error)? {
        let name = string(&row, 0)?;
        if result.tables.last().map(|t| t.0.as_str()) != Some(name.as_str()) {
            if result.tables.len() >= 5000 {
                break;
            }
            result.tables.push((name, Vec::new()));
        }
        if let Some(col) = row.try_get::<&str, _>(1).map_err(sql_error)? {
            if count >= 100_000 {
                break;
            }
            if let Some(table) = result.tables.last_mut() {
                table.1.push(col.to_owned());
                count += 1;
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifiers_are_quoted() {
        assert_eq!(
            quote_identifier("db]; DROP TABLE x;--"),
            "[db]]; DROP TABLE x;--]"
        );
    }
}
