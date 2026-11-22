//! PostgreSQLのツリーと補完用スキーマ。
use crate::{
    error::Result,
    types::{Node, NodeKind, Schema},
};
use futures_util::TryStreamExt;
use sqlx::{postgres::PgConnection, Row};

pub(super) async fn list_children(conn: &mut PgConnection, path: &[String]) -> Result<Vec<Node>> {
    let db: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&mut *conn)
        .await?;
    if path.is_empty() {
        return Ok(vec![Node::new(NodeKind::Db, &db, true)]);
    }
    if path.first().and_then(|p| p.strip_prefix("db:")) != Some(db.as_str()) {
        return Ok(vec![]);
    }
    if path.len() == 1 {
        let rows = sqlx::query("SELECT nspname FROM pg_namespace WHERE nspname NOT IN ('pg_catalog','information_schema','pg_toast') AND nspname NOT LIKE 'pg_temp_%' AND nspname NOT LIKE 'pg_toast_temp_%' ORDER BY lower(nspname), nspname").fetch_all(&mut *conn).await?;
        return rows
            .iter()
            .map(|r| {
                Ok(Node::new(
                    NodeKind::Schema,
                    &r.try_get::<String, _>(0)?,
                    true,
                ))
            })
            .collect();
    }
    let Some(schema) = path.get(1).and_then(|p| p.strip_prefix("schema:")) else {
        return Ok(vec![]);
    };
    if matches!(schema, "pg_catalog" | "information_schema" | "pg_toast")
        || schema.starts_with("pg_temp_")
        || schema.starts_with("pg_toast_temp_")
    {
        return Ok(vec![]);
    }
    if path.len() == 2 {
        let row = sqlx::query("SELECT EXISTS(SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=$1 AND c.relkind IN ('v','m')), EXISTS(SELECT 1 FROM pg_proc p JOIN pg_namespace n ON n.oid=p.pronamespace WHERE n.nspname=$1 AND p.prokind='p'), EXISTS(SELECT 1 FROM pg_proc p JOIN pg_namespace n ON n.oid=p.pronamespace WHERE n.nspname=$1 AND p.prokind='f'), EXISTS(SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=$1 AND c.relkind IN ('i','I'))").bind(schema).fetch_one(&mut *conn).await?;
        let mut result = Vec::new();
        for (i, key, label) in [
            (None, "tables", "テーブル"),
            (Some(0), "views", "ビュー"),
            (Some(1), "procs", "プロシージャ"),
            (Some(2), "funcs", "関数"),
            (Some(3), "indexes", "インデックス"),
        ] {
            if i.map(|idx| row.try_get::<bool, _>(idx))
                .transpose()?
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
        let (sql, kind, expandable) = match path.get(2).map(String::as_str) {
            Some("folder:tables") => ("SELECT c.relname, COALESCE(obj_description(c.oid,'pg_class'),'') FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=$1 AND c.relkind IN ('r','p') ORDER BY lower(c.relname), c.relname", NodeKind::Table, true),
            Some("folder:views") => ("SELECT c.relname, COALESCE(obj_description(c.oid,'pg_class'),'') FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=$1 AND c.relkind IN ('v','m') ORDER BY lower(c.relname), c.relname", NodeKind::View, true),
            Some("folder:procs") => ("SELECT DISTINCT p.proname, '' FROM pg_proc p JOIN pg_namespace n ON n.oid=p.pronamespace WHERE n.nspname=$1 AND p.prokind='p' ORDER BY p.proname", NodeKind::Proc, false),
            Some("folder:funcs") => ("SELECT DISTINCT p.proname, '' FROM pg_proc p JOIN pg_namespace n ON n.oid=p.pronamespace WHERE n.nspname=$1 AND p.prokind='f' ORDER BY p.proname", NodeKind::Func, false),
            Some("folder:indexes") => ("SELECT c.relname, '' FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=$1 AND c.relkind IN ('i','I') ORDER BY lower(c.relname), c.relname", NodeKind::Index, false),
            _ => return Ok(vec![]),
        };
        let rows = sqlx::query(sql).bind(schema).fetch_all(&mut *conn).await?;
        return rows
            .iter()
            .map(|r| {
                let mut n = Node::new(kind, &r.try_get::<String, _>(0)?, expandable);
                let comment: String = r.try_get(1)?;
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
        let rows = sqlx::query("SELECT a.attname, format_type(a.atttypid,a.atttypmod), COALESCE(col_description(c.oid,a.attnum),''), EXISTS(SELECT 1 FROM pg_index i WHERE i.indrelid=c.oid AND i.indisprimary AND a.attnum=ANY(i.indkey)), (SELECT k.pos::int FROM pg_index i CROSS JOIN LATERAL unnest(i.indkey) WITH ORDINALITY AS k(attnum,pos) WHERE i.indrelid=c.oid AND i.indisprimary AND k.attnum=a.attnum LIMIT 1) FROM pg_attribute a JOIN pg_class c ON c.oid=a.attrelid JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=$1 AND c.relname=$2 AND c.relkind IN ('r','p','v','m') AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum").bind(schema).bind(table).fetch_all(&mut *conn).await?;
        return rows
            .iter()
            .map(|r| {
                let mut n = Node::new(NodeKind::Column, &r.try_get::<String, _>(0)?, false);
                let ty: String = r.try_get(1)?;
                let comment: String = r.try_get(2)?;
                n.sub = Some(ty.clone());
                n.comment = Some(if comment.is_empty() {
                    ty
                } else {
                    format!("{comment}（{ty}）")
                });
                n.pk = r.try_get(3)?;
                n.pk_position = r
                    .try_get::<Option<i32>, _>(4)?
                    .and_then(|p| u32::try_from(p).ok())
                    .filter(|p| *p > 0);
                Ok(n)
            })
            .collect();
    }
    Ok(vec![])
}

pub(super) async fn schema(conn: &mut PgConnection) -> Result<Schema> {
    let mut rows = sqlx::query("SELECT CASE WHEN n.nspname=current_schema() THEN c.relname ELSE n.nspname||'.'||c.relname END, a.attname FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace LEFT JOIN pg_attribute a ON a.attrelid=c.oid AND a.attnum>0 AND NOT a.attisdropped WHERE c.relkind IN ('r','p','v','m') AND n.nspname NOT IN ('pg_catalog','information_schema','pg_toast') AND n.nspname NOT LIKE 'pg_temp_%' AND n.nspname NOT LIKE 'pg_toast_temp_%' ORDER BY 1, a.attnum").fetch(conn);
    let mut schema = Schema::default();
    let mut columns = 0usize;
    while let Some(row) = rows.try_next().await? {
        let table: String = row.try_get(0)?;
        if schema.tables.last().map(|t| t.0.as_str()) != Some(table.as_str()) {
            if schema.tables.len() >= 5000 {
                break;
            }
            schema.tables.push((table, Vec::new()));
        }
        if let Some(column) = row.try_get::<Option<String>, _>(1)? {
            if columns >= 100_000 {
                break;
            }
            if let Some(table) = schema.tables.last_mut() {
                table.1.push(column);
                columns += 1;
            }
        }
    }
    Ok(schema)
}
