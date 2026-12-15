//! Resolve and authenticate the exact inputs for a macro execution.
use crate::{config::ConnConfig, macro_queries::RegisteredQuery, macro_registry};
use std::{io::Read, path::Path};

/// Resolve each query to exactly one connection from the same immutable list.
/// Return credential-free copies; credentials are loaded only at session open.
fn resolve_query_connections(
    queries: &[RegisteredQuery], default: &ConnConfig, connections: &[ConnConfig],
) -> Result<Vec<ConnConfig>, String> {
    queries.iter().map(|query| {
        let selected = match query.connection_id.as_deref() {
            None => default,
            Some(id) => {
                let mut matches = connections.iter().filter(|config| config.id == id);
                let result = matches.next().ok_or("Query connection was not found")?;
                if matches.next().is_some() { return Err("Query connection ID is ambiguous".into()); }
                result
            }
        };
        let mut sanitized = selected.clone();
        sanitized.password = None;
        Ok(sanitized)
    }).collect()
}

pub struct VerifiedInputs {
    pub registration_path: String,
    pub approval_tag: Vec<u8>,
    pub macro_bytes: Vec<u8>,
    pub definition: crate::macro_language::MacroDefinition,
    pub connection: ConnConfig,
    pub query_connections: Vec<ConnConfig>,
    pub queries: Vec<RegisteredQuery>,
    pub time_zone: String,
}

/// The material shown to the user before approval. Credentials are excluded.
#[derive(Clone, serde::Serialize)]
pub struct ApprovalPreview {
    pub name: String,
    pub macro_path: String,
    pub connection: String,
    pub connection_id: String,
    pub connection_kind: crate::DbKind,
    pub connection_host: String,
    pub connection_port: Option<u16>,
    pub connection_database: String,
    pub connection_user: String,
    pub macro_source: String,
    pub queries: Vec<RegisteredQuery>,
    pub query_connection_names: Vec<String>,
    pub query_connection_kinds: Vec<crate::DbKind>,
    pub destinations: Vec<Option<String>>,
    pub saved_arrays: Vec<String>,
    pub imports: Vec<ImportPreview>,
    pub exports: Vec<String>,
    pub error_log_path: Option<String>,
    pub time_zone: String,
    pub time_zone_rules: Option<String>,
}

#[derive(Clone, PartialEq, serde::Serialize)]
pub struct ImportPreview {
    pub path: String,
    pub destination: String,
    pub columns: Vec<String>,
    pub types: Vec<String>,
    pub rows: Vec<Vec<crate::Value>>,
    pub total_rows: usize,
    pub total_columns: usize,
}

pub struct PreparedApproval {
    id: String,
    path: String,
    bytes: Vec<u8>,
    connection_id: String,
    connection_config: Vec<u8>,
    query_connection_configs: Vec<Vec<u8>>,
    clock_zone: Option<String>,
    generation: Option<i64>,
    generation_registry: Option<std::path::PathBuf>,
    pub preview: ApprovalPreview,
}

#[cfg(test)]
pub async fn prepare_approval(
    path: &Path,
    id: &str,
    query_store: &Path,
    connections: &[ConnConfig],
) -> Result<PreparedApproval, String> {
    prepare_approval_inner(path, id, query_store, connections, None).await
}

#[cfg(test)]
pub async fn prepare_approval_for_zone(
    path: &Path,
    id: &str,
    query_store: &Path,
    connections: &[ConnConfig],
    zone: &str,
) -> Result<PreparedApproval, String> {
    prepare_approval_inner(path, id, query_store, connections, Some(zone)).await
}

/// Capture the registry generation before any review material is prepared.
pub async fn prepare_guarded_approval_for_zone(
    path: &Path,
    id: &str,
    registry: &Path,
    query_store: &Path,
    connections: &[ConnConfig],
    zone: &str,
) -> Result<PreparedApproval, String> {
    let generation = macro_registry::approval_generation(registry, id).await?;
    let mut prepared =
        prepare_approval_inner(path, id, query_store, connections, Some(zone)).await?;
    prepared.generation = Some(generation);
    prepared.generation_registry = Some(registry.to_owned());
    Ok(prepared)
}

async fn prepare_approval_inner(
    path: &Path,
    id: &str,
    query_store: &Path,
    connections: &[ConnConfig],
    zone: Option<&str>,
) -> Result<PreparedApproval, String> {
    let clock = crate::macro_clock::at(zone.unwrap_or("UTC"), chrono::DateTime::UNIX_EPOCH)
        .map_err(str::to_owned)?;
    if !path.is_absolute() || id.is_empty() || id.len() > 256 {
        return Err("Invalid macro registration".into());
    }
    let file = std::fs::File::open(path).map_err(|_| "Cannot read macro file")?;
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read macro file")?;
    if bytes.len() > 1024 * 1024 {
        return Err("Macro file is too large".into());
    }
    let source = crate::macro_language::decode_source(&bytes)?;
    let definition = crate::macro_language::parse(&source)
        .map_err(|e| format!("Invalid macro syntax on line {}: {}", e.line, e.message))?;
    let mut matches = connections
        .iter()
        .filter(|config| config.name == definition.connection);
    let connection = matches.next().ok_or("Macro connection was not found")?;
    if matches.next().is_some() {
        return Err("Macro connection name is ambiguous".into());
    }
    let queries = crate::macro_queries::resolve(query_store, &definition.queries).await?;
    let query_connections = resolve_query_connections(&queries, connection, connections)?;
    let query_connection_configs = query_connections.iter()
        .map(|c| serde_json::to_vec(c).map_err(|_| "Cannot inspect macro connection".to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut imports = Vec::new();
    let exports = definition
        .steps
        .iter()
        .filter_map(|step| match step {
            crate::macro_language::MacroStep::ExportExcel { path } => Some(path.clone()),
            _ => None,
        })
        .collect();
    for step in &definition.steps {
        let (path, destination, types) = match step {
            crate::macro_language::MacroStep::ImportCsv {
                path,
                destination,
                types,
                ..
            }
            | crate::macro_language::MacroStep::ImportExcel {
                path,
                destination,
                types,
                ..
            } => (path, destination, types),
            _ => continue,
        };
        {
            let step = step.clone();
            let task = tokio::task::spawn_blocking(move || match step {
                crate::macro_language::MacroStep::ImportCsv {
                    path,
                    encoding,
                    delimiter,
                    headers,
                    types,
                    ..
                } => crate::macro_import::read_csv_spec(
                    Path::new(&path),
                    &encoding,
                    delimiter,
                    headers,
                    &types,
                ),
                crate::macro_language::MacroStep::ImportExcel {
                    path,
                    sheet,
                    range,
                    headers,
                    types,
                    ..
                } => crate::macro_import::read_xlsx_spec(
                    Path::new(&path),
                    &sheet,
                    &range,
                    headers,
                    &types,
                ),
                _ => unreachable!(),
            });
            let result = tokio::time::timeout(std::time::Duration::from_secs(120), task)
                .await
                .map_err(|_| "Import preview timed out")?
                .map_err(|_| "Cannot preview import")?
                .map_err(|error| {
                    if error.reason == "column name too long" {
                        "IMPORT_PREVIEW_COLUMN_NAME_TOO_LONG".to_owned()
                    } else if error.row > 0 {
                        format!("IMPORT_PREVIEW_INVALID:{}:{}", error.row, error.column)
                    } else {
                        "Cannot preview import".to_owned()
                    }
                })?;
            let total_rows = result.rows.len();
            let total_columns = result.columns.len();
            let rows = result
                .rows
                .into_iter()
                .take(5)
                .map(|r| {
                    r.into_iter()
                        .take(20)
                        .map(|v| match v {
                            crate::Value::Text(s) if s.chars().count() > 200 => crate::Value::Text(
                                format!("{}…", s.chars().take(200).collect::<String>()),
                            ),
                            other => other,
                        })
                        .collect()
                })
                .collect();
            imports.push(ImportPreview {
                path: path.clone(),
                destination: destination.clone(),
                columns: result.columns.into_iter().take(20).collect(),
                types: types.iter().take(20).cloned().collect(),
                rows,
                total_rows,
                total_columns,
            });
        }
    }
    let connection_config =
        serde_json::to_vec(connection).map_err(|_| "Cannot inspect macro connection")?;
    let macro_source = source;
    let path = path
        .to_str()
        .ok_or("Invalid macro registration")?
        .to_owned();
    Ok(PreparedApproval {
        id: id.into(),
        path: path.clone(),
        bytes,
        connection_id: connection.id.clone(),
        connection_config,
        query_connection_configs,
        clock_zone: zone.map(str::to_owned),
        generation: None,
        generation_registry: None,
        preview: ApprovalPreview {
            name: definition.name,
            macro_path: path.clone(),
            connection: definition.connection,
            connection_id: connection.id.clone(),
            connection_kind: connection.kind,
            connection_host: connection.host.clone(),
            connection_port: connection.port,
            connection_database: connection.database.clone(),
            connection_user: connection.user.clone(),
            macro_source,
            queries,
            query_connection_names: query_connections.iter().map(|c| c.name.clone()).collect(),
            query_connection_kinds: query_connections.iter().map(|c| c.kind).collect(),
            saved_arrays: definition.v2.as_ref().map_or_else(Vec::new, |p| p.saves()),
            destinations: definition.destinations,
            imports,
            exports,
            error_log_path: definition.error_log_path,
            time_zone: clock.zone,
            time_zone_rules: zone.map(|_| clock.rules_version.to_owned()),
        },
    })
}

/// Save only the exact material previewed. The runner still verifies all
/// material again when it loads the macro, including after this function returns.
#[cfg(test)]
pub async fn confirm_approval(
    prepared: PreparedApproval,
    registry: &Path,
    query_store: &Path,
    key: &[u8],
    connections: &[ConnConfig],
) -> Result<(), String> {
    if prepared.clock_zone.is_some() {
        return Err("Macro time zone must be rechecked".into());
    }
    confirm_approval_inner(prepared, registry, query_store, key, connections).await
}

pub async fn confirm_approval_for_zone(
    prepared: PreparedApproval,
    registry: &Path,
    query_store: &Path,
    key: &[u8],
    connections: &[ConnConfig],
    current_zone: &str,
) -> Result<(), String> {
    if prepared.clock_zone.as_deref() != Some(current_zone) {
        return Err("Macro time zone changed; review it again".into());
    }
    confirm_approval_inner(prepared, registry, query_store, key, connections).await
}

async fn confirm_approval_inner(
    prepared: PreparedApproval,
    registry: &Path,
    query_store: &Path,
    key: &[u8],
    connections: &[ConnConfig],
) -> Result<(), String> {
    if prepared
        .generation_registry
        .as_deref()
        .is_some_and(|path| path != registry)
    {
        return Err("Macro approval changed; review it again".into());
    }
    let current = prepare_approval_inner(
        Path::new(&prepared.path),
        &prepared.id,
        query_store,
        connections,
        prepared.clock_zone.as_deref(),
    )
    .await?;
    if current.bytes != prepared.bytes
        || current.connection_id != prepared.connection_id
        || current.connection_config != prepared.connection_config
        || current.query_connection_configs != prepared.query_connection_configs
        || current.preview.queries != prepared.preview.queries
        || current.preview.imports != prepared.preview.imports
    {
        return Err("Macro or its dependencies changed; review it again".into());
    }
    let queries: Vec<_> = prepared
        .preview
        .queries
        .iter()
        .map(|q| (q.name.as_str(), q.sql.as_bytes()))
        .collect();
    let input = crate::macro_approval::ApprovalInput {
        registration_id: &prepared.id,
        macro_path: &prepared.path,
        macro_bytes: &prepared.bytes,
        connection_id: &prepared.connection_id,
        connection_config: &prepared.connection_config,
        queries: &queries,
    };
    let has_bindings = prepared.preview.queries.iter().any(|q| q.connection_id.is_some());
    let binding_refs: Vec<_> = prepared.preview.queries.iter()
        .zip(&prepared.query_connection_configs)
        .map(|(q, bytes)| {
            // An unbound query uses the macro default connection.
            let id = q.connection_id.as_deref().unwrap_or(&prepared.connection_id);
            crate::macro_approval::QueryConnectionBinding {
                query_name: &q.name, connection_id: id, connection_config: bytes,
            }
        }).collect();
    let tag = if has_bindings {
        let zone = prepared.clock_zone.as_deref().ok_or("Bound queries require time-zone approval")?;
        let generation = prepared.generation.ok_or("Bound queries require guarded approval")?
            .checked_add(1).ok_or("Macro approval generation is unavailable")?;
        crate::macro_approval::create_bound_generation_tag(key, &input, zone,
            prepared.preview.time_zone_rules.as_deref().ok_or("Missing macro time-zone rules")?,
            generation, &binding_refs)
    } else { match (prepared.clock_zone.as_deref(), prepared.generation) {
        (Some(zone), Some(generation)) => crate::macro_approval::create_generation_tag(
            key,
            &input,
            zone,
            prepared
                .preview
                .time_zone_rules
                .as_deref()
                .ok_or("Missing macro time-zone rules")?,
            generation
                .checked_add(1)
                .ok_or("Macro approval generation is unavailable")?,
        ),
        (Some(zone), None) => crate::macro_approval::create_clock_tag(
            key,
            &input,
            zone,
            prepared
                .preview
                .time_zone_rules
                .as_deref()
                .ok_or("Missing macro time-zone rules")?,
        ),
        (None, _) => crate::macro_approval::create_tag(key, &input),
    }}
    .map_err(str::to_owned)?;
    let entry = macro_registry::Registration {
        id: prepared.id,
        path: prepared.path,
        tag: tag.to_vec(),
    };
    match prepared.generation {
        Some(generation) => macro_registry::save_if_generation(registry, &entry, generation).await,
        None => {
            #[cfg(test)]
            {
                macro_registry::save(registry, &entry).await
            }
            #[cfg(not(test))]
            {
                Err("Macro approval generation is unavailable".into())
            }
        }
    }
}

/// Resolve the names from one macro snapshot and authenticate those exact SQL
/// and connection values. Callers must use the returned values, not reload them.
pub async fn resolve_verified(
    registry: &Path,
    query_store: &Path,
    id: &str,
    key: &[u8],
    connections: &[ConnConfig],
) -> Result<VerifiedInputs, String> {
    resolve_verified_for_zone(registry, query_store, id, key, connections, "UTC").await
}

pub async fn resolve_verified_for_zone(
    registry: &Path,
    query_store: &Path,
    id: &str,
    key: &[u8],
    connections: &[ConnConfig],
    zone: &str,
) -> Result<VerifiedInputs, String> {
    let snapshot = macro_registry::read_snapshot(registry, id).await?;
    let registration_path = snapshot.path().to_owned();
    let approval_tag = snapshot.approval_tag().to_vec();
    let definition = snapshot.definition();
    let mut matches = connections
        .iter()
        .filter(|config| config.name == definition.connection);
    let connection = matches.next().ok_or("Macro connection was not found")?;
    if matches.next().is_some() {
        return Err("Macro connection name is ambiguous".into());
    }
    let queries = crate::macro_queries::resolve(query_store, &definition.queries).await?;
    let query_connections = resolve_query_connections(&queries, connection, connections)?;
    let serialized =
        serde_json::to_vec(connection).map_err(|_| "Cannot inspect macro connection")?;
    let query_bytes: Vec<_> = queries
        .iter()
        .map(|query| (query.name.as_str(), query.sql.as_bytes()))
        .collect();
    let verified = if queries.iter().any(|q| q.connection_id.is_some()) {
        let configs = query_connections.iter().map(|c| serde_json::to_vec(c)
            .map_err(|_| "Cannot inspect macro connection".to_owned()))
            .collect::<Result<Vec<_>, _>>()?;
        let bindings: Vec<_> = queries.iter().zip(&query_connections).zip(&configs)
            .map(|((q,c),bytes)| crate::macro_approval::QueryConnectionBinding {
                query_name: &q.name, connection_id: &c.id, connection_config: bytes,
            }).collect();
        snapshot.verify_bound_for_zone(key, &connection.id, &serialized, &query_bytes, zone, &bindings)?
    } else {
        snapshot.verify_for_zone(key, &connection.id, &serialized, &query_bytes, zone)?
    };
    let mut connection = connection.clone();
    connection.password = None;
    Ok(VerifiedInputs {
        registration_path,
        approval_tag,
        macro_bytes: verified.bytes,
        definition: verified.definition,
        connection,
        query_connections,
        queries,
        time_zone: zone.into(),
    })
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn invalid_import_preview_reports_position_without_data_or_path() {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("private.csv");
        let file = dir.path().join("macro.vqm");
        let store = dir.path().join("queries.sqlite");
        std::fs::write(&csv, "code,qty\n001,secret-value\n").unwrap();
        std::fs::write(&file,format!("veqsql-macro 2\nmacro \"m\"\nuse connection \"営業\"\nload csv {}\nencoding \"utf8\"\ndelimiter \",\"\nheaders true\ntypes text, integer\nreplace \"result\"\n",serde_json::to_string(csv.to_str().unwrap()).unwrap())).unwrap();
        let error = match prepare_approval(&file, "m", &store, &[config()]).await {
            Ok(_) => panic!("invalid input was accepted"),
            Err(error) => error,
        };
        assert_eq!(error, "IMPORT_PREVIEW_INVALID:2:2");
        assert!(!error.contains("secret-value") && !error.contains("private.csv"));
        std::fs::write(&csv, format!("{},qty\n001,7\n", "a".repeat(1025))).unwrap();
        let error = match prepare_approval(&file, "m", &store, &[config()]).await {
            Ok(_) => panic!("oversized header was accepted"),
            Err(error) => error,
        };
        assert_eq!(error, "IMPORT_PREVIEW_COLUMN_NAME_TOO_LONG");
    }
    use super::*;
    use crate::{
        macro_approval::{create_tag, ApprovalInput},
        macro_registry::{save, Registration},
        DbKind,
    };
    fn config() -> ConnConfig {
        ConnConfig {
            id: "db-id".into(),
            name: "営業".into(),
            kind: DbKind::Sqlite,
            host: String::new(),
            port: None,
            database: "sample.sqlite".into(),
            user: String::new(),
            odbc_conn_str: String::new(),
            read_only: true,
            ssl_mode: None,
            ssl_root_cert: None, default_schema: None,
            password: Some("private".into()),
        }
    }

    #[test]
    fn query_connections_resolve_by_unique_id_and_strip_passwords() {
        let default = config();
        let mut second = config(); second.id = "second".into(); second.name = "Other".into();
        let queries = vec![RegisteredQuery { name: "one".into(), sql: "SELECT 1".into(), connection_id: None },
            RegisteredQuery { name: "two".into(), sql: "SELECT 2".into(), connection_id: Some("second".into()) }];
        let resolved = resolve_query_connections(&queries, &default, &[default.clone(), second.clone()]).unwrap();
        assert_eq!(resolved.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["db-id", "second"]);
        assert!(resolved.iter().all(|c| c.password.is_none()));
        assert!(resolve_query_connections(&queries, &default, &[default.clone()]).is_err());
        assert!(resolve_query_connections(&queries, &default, &[default.clone(), second.clone(), second]).is_err());
    }

    #[tokio::test]
    async fn guarded_bound_approval_binds_query_connection() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let store = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [9;32];
        std::fs::write(&file, "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n").unwrap();
        crate::macro_queries::create(&store,"q","SELECT 1").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&store,"q","SELECT 1",None,Some("db2")).await.unwrap();
        let mut default = config(); default.name = "db".into();
        let mut other = default.clone(); other.id = "db2".into(); other.name = "other".into();
        let connections = [default.clone(), other.clone()];
        let preview = prepare_guarded_approval_for_zone(&file,"m",&registry,&store,&connections,"UTC").await.unwrap();
        assert_eq!(preview.preview.query_connection_names, vec!["other"]);
        assert!(!serde_json::to_string(&preview.preview).unwrap().contains("private"));
        assert!(preview.query_connection_configs.iter().all(|bytes| !bytes.windows(b"private".len()).any(|window| window == b"private")));
        confirm_approval_for_zone(preview,&registry,&store,&key,&connections,"UTC").await.unwrap();
        let snap = macro_registry::read_snapshot(&registry,"m").await.unwrap();
        let serialized_default = serde_json::to_vec(&default).unwrap();
        let serialized_other = serde_json::to_vec(&other).unwrap();
        let queries = [("q", b"SELECT 1".as_slice())];
        let bindings = [crate::macro_approval::QueryConnectionBinding { query_name:"q", connection_id:"db2", connection_config:&serialized_other }];
        assert!(snap.verify_bound_for_zone(&key,&default.id,&serialized_default,&queries,"UTC",&bindings).is_ok());
        let verified = resolve_verified_for_zone(&registry,&store,"m",&key,&connections,"UTC").await.unwrap();
        assert_eq!(verified.query_connections[0].id,"db2");
        assert!(verified.connection.password.is_none());
        assert!(verified.query_connections.iter().all(|c| c.password.is_none()));
        let mut tampered = other.clone(); tampered.database = "other.sqlite".into();
        assert!(resolve_verified_for_zone(&registry,&store,"m",&key,&[default.clone(),tampered],"UTC").await.is_err());
        // Connection routing, permissions and TLS settings are all part of
        // the approval, even when a query keeps the same registered ID.
        for mutate in [
            |c: &mut ConnConfig| c.host = "different.example".into(),
            |c: &mut ConnConfig| c.port = Some(5432),
            |c: &mut ConnConfig| c.user = "different-user".into(),
            |c: &mut ConnConfig| c.kind = crate::DbKind::Postgres,
            |c: &mut ConnConfig| c.read_only = false,
            |c: &mut ConnConfig| c.default_schema = Some("other".into()),
            |c: &mut ConnConfig| c.ssl_mode = Some(crate::config::SslMode::Disable),
            |c: &mut ConnConfig| c.odbc_conn_str = "DSN=other".into(),
        ] as [fn(&mut ConnConfig); 8] {
            let mut changed = other.clone();
            mutate(&mut changed);
            assert!(resolve_verified_for_zone(&registry,&store,"m",&key,&[default.clone(),changed],"UTC").await.is_err());
        }
        let snap = macro_registry::read_snapshot(&registry,"m").await.unwrap();
        let changed = [crate::macro_approval::QueryConnectionBinding { query_name:"q", connection_id:"db2", connection_config:b"changed" }];
        assert!(snap.verify_bound_for_zone(&key,&default.id,&serialized_default,&queries,"UTC",&changed).is_err());
    }

    #[tokio::test]
    async fn stale_bound_approval_preview_cannot_approve_changed_connection() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let store = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [9; 32];
        std::fs::write(&file, "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n").unwrap();
        crate::macro_queries::create(&store, "q", "SELECT 1").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&store, "q", "SELECT 1", None, Some("db2")).await.unwrap();
        let mut default = config(); default.name = "db".into();
        let mut other = default.clone(); other.id = "db2".into(); other.name = "other".into();
        let connections = [default.clone(), other.clone()];

        let preview = prepare_guarded_approval_for_zone(&file, "m", &registry, &store, &connections, "UTC").await.unwrap();
        let mut altered = other.clone(); altered.database = "changed.sqlite".into();
        let error = confirm_approval_for_zone(preview, &registry, &store, &key, &[default.clone(), altered], "UTC").await.unwrap_err();
        assert_eq!(error, "Macro or its dependencies changed; review it again");
        assert!(macro_registry::load(&registry, "m").await.unwrap().is_none());

        let preview = prepare_guarded_approval_for_zone(&file, "m", &registry, &store, &connections, "UTC").await.unwrap();
        crate::macro_queries::set_connection_if_unchanged(&store, "q", "SELECT 1", Some("db2"), Some("db-id")).await.unwrap();
        let error = confirm_approval_for_zone(preview, &registry, &store, &key, &connections, "UTC").await.unwrap_err();
        assert_eq!(error, "Macro or its dependencies changed; review it again");
        assert!(macro_registry::load(&registry, "m").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn bound_query_cannot_silently_use_default_connection() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let store = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [9; 32];
        std::fs::write(&file, "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n").unwrap();
        crate::macro_queries::create(&store, "q", "SELECT 1").await.unwrap();
        let mut c = config();
        c.name = "db".into();
        let prepared = prepare_approval(&file, "m", &store, &[c.clone()]).await.unwrap();
        confirm_approval(prepared, &registry, &store, &key, &[c.clone()]).await.unwrap();
        assert!(resolve_verified(&registry, &store, "m", &key, &[c.clone()]).await.is_ok());
        crate::macro_queries::set_connection_if_unchanged(&store, "q", "SELECT 1", None, Some("another"))
            .await.unwrap();
        assert!(resolve_verified(&registry, &store, "m", &key, &[c.clone()]).await.is_err());
        let review = prepare_approval(&file, "m", &store, &[c.clone(), {
            let mut other = c.clone(); other.id = "another".into(); other.name = "other".into(); other
        }]).await.unwrap();
        assert!(confirm_approval(review, &registry, &store, &key, &[c]).await.is_err());
    }

    #[tokio::test]
    async fn guarded_review_cannot_restore_revoked_approval() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let store = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [9; 32];
        std::fs::write(
            &file,
            "veqsql-macro 2\nmacro \"m\"\nuse connection \"営業\"\nrows = query \"q\"\n",
        )
        .unwrap();
        crate::macro_queries::create(&store, "q", "SELECT 1")
            .await
            .unwrap();
        let connections = [config()];
        let initial =
            prepare_guarded_approval_for_zone(&file, "m", &registry, &store, &connections, "UTC")
                .await
                .unwrap();
        confirm_approval_for_zone(initial, &registry, &store, &key, &connections, "UTC")
            .await
            .unwrap();
        let stale =
            prepare_guarded_approval_for_zone(&file, "m", &registry, &store, &connections, "UTC")
                .await
                .unwrap();
        let approved = macro_registry::load(&registry, "m").await.unwrap().unwrap();
        macro_registry::revoke_if_unchanged(&registry, &approved, 1)
            .await
            .unwrap();
        assert!(
            confirm_approval_for_zone(stale, &registry, &store, &key, &connections, "UTC")
                .await
                .is_err()
        );
        assert!(macro_registry::load(&registry, "m")
            .await
            .unwrap()
            .is_none());
        let fresh =
            prepare_guarded_approval_for_zone(&file, "m", &registry, &store, &connections, "UTC")
                .await
                .unwrap();
        confirm_approval_for_zone(fresh, &registry, &store, &key, &connections, "UTC")
            .await
            .unwrap();
        assert!(resolve_verified(&registry, &store, "m", &key, &connections)
            .await
            .is_ok());
    }

    // Simulate an older process writing back an approval after revocation.
    #[tokio::test]
    async fn legacy_write_after_revocation_is_not_verifiable() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let store = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [9; 32];
        std::fs::write(
            &file,
            "veqsql-macro 2\nmacro \"m\"\nuse connection \"営業\"\nrows = query \"q\"\n",
        )
        .unwrap();
        crate::macro_queries::create(&store, "q", "SELECT 1")
            .await
            .unwrap();
        let connections = [config()];
        let initial =
            prepare_guarded_approval_for_zone(&file, "m", &registry, &store, &connections, "UTC")
                .await
                .unwrap();
        confirm_approval_for_zone(initial, &registry, &store, &key, &connections, "UTC")
            .await
            .unwrap();
        let old = macro_registry::load(&registry, "m").await.unwrap().unwrap();
        macro_registry::revoke_if_unchanged(&registry, &old, 1)
            .await
            .unwrap();
        assert!(resolve_verified(&registry, &store, "m", &key, &connections)
            .await
            .is_err());
        // Simulate a pre-generation process completing a previously open review.
        save(&registry, &old).await.unwrap();
        assert!(resolve_verified(&registry, &store, "m", &key, &connections)
            .await
            .is_err());
        let fresh =
            prepare_guarded_approval_for_zone(&file, "m", &registry, &store, &connections, "UTC")
                .await
                .unwrap();
        confirm_approval_for_zone(fresh, &registry, &store, &key, &connections, "UTC")
            .await
            .unwrap();
        assert!(resolve_verified(&registry, &store, "m", &key, &connections)
            .await
            .is_ok());
    }

    #[tokio::test]
    async fn legacy_clock_approval_survives_upgrade_but_not_revocation() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let store = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.vqm");
        let key = [9; 32];
        let source = "veqsql-macro 2\nmacro \"m\"\nuse connection \"営業\"\nrows = query \"q\"\n";
        std::fs::write(&file, source).unwrap();
        crate::macro_queries::create(&store, "q", "SELECT 1")
            .await
            .unwrap();
        let connections = [config()];
        let serialized = serde_json::to_vec(&connections[0]).unwrap();
        let query_bytes: &[(&str, &[u8])] = &[("q", b"SELECT 1")];
        let input = ApprovalInput {
            registration_id: "m",
            macro_path: file.to_str().unwrap(),
            macro_bytes: source.as_bytes(),
            connection_id: &connections[0].id,
            connection_config: &serialized,
            queries: query_bytes,
        };
        let tag = crate::macro_approval::create_clock_tag(
            &key,
            &input,
            "UTC",
            crate::macro_clock::rules_version(),
        )
        .unwrap();
        let old = Registration {
            id: "m".into(),
            path: file.to_str().unwrap().into(),
            tag: tag.to_vec(),
        };
        save(&registry, &old).await.unwrap();
        assert!(resolve_verified(&registry, &store, "m", &key, &connections)
            .await
            .is_ok());
        let upgraded =
            prepare_guarded_approval_for_zone(&file, "m", &registry, &store, &connections, "UTC")
                .await
                .unwrap();
        confirm_approval_for_zone(upgraded, &registry, &store, &key, &connections, "UTC")
            .await
            .unwrap();
        assert!(resolve_verified(&registry, &store, "m", &key, &connections)
            .await
            .is_ok());
        save(&registry, &old).await.unwrap();
        assert!(resolve_verified(&registry, &store, "m", &key, &connections)
            .await
            .is_err());
        macro_registry::revoke_if_unchanged(&registry, &old, 1)
            .await
            .unwrap();
        save(&registry, &old).await.unwrap();
        assert!(resolve_verified(&registry, &store, "m", &key, &connections)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn resolves_current_inputs_and_rejects_changed_queries_and_ambiguous_connections() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let store = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.txt");
        let bytes = "veqsql-macro 2\nmacro \"確認\"\nuse connection \"営業\"\nrows = query \"一覧\"\n"
            .as_bytes();
        std::fs::write(&file, bytes).unwrap();
        crate::macro_queries::create(&store, "一覧", "SELECT 1")
            .await
            .unwrap();
        let connection = config();
        let serialized = serde_json::to_vec(&connection).unwrap();
        assert!(!String::from_utf8_lossy(&serialized).contains("private"));
        let key = [5; 32];
        let query_bytes: &[(&str, &[u8])] = &[("一覧", b"SELECT 1")];
        let input = ApprovalInput {
            registration_id: "id",
            macro_path: file.to_str().unwrap(),
            macro_bytes: bytes,
            connection_id: &connection.id,
            connection_config: &serialized,
            queries: query_bytes,
        };
        let tag = create_tag(&key, &input).unwrap();
        save(
            &registry,
            &Registration {
                id: "id".into(),
                path: file.to_str().unwrap().into(),
                tag: tag.to_vec(),
            },
        )
        .await
        .unwrap();
        let result = resolve_verified(&registry, &store, "id", &key, &[connection.clone()])
            .await
            .unwrap();
        assert_eq!(result.queries[0].sql, "SELECT 1");
        assert!(result.connection.password.is_none());
        assert!(resolve_verified(
            &registry,
            &store,
            "id",
            &key,
            &[connection.clone(), connection.clone()]
        )
        .await
        .is_err());
        crate::macro_queries::delete_if_unchanged(&store, "一覧", "SELECT 1")
            .await
            .unwrap();
        assert!(
            resolve_verified(&registry, &store, "id", &key, &[connection.clone()])
                .await
                .is_err()
        );
        crate::macro_queries::create(&store, "一覧", "SELECT 1")
            .await
            .unwrap();
        assert!(
            resolve_verified(&registry, &store, "id", &key, &[connection.clone()])
                .await
                .is_ok()
        );
        crate::macro_queries::update_if_unchanged(&store, "一覧", "SELECT 1", "SELECT 2")
            .await
            .unwrap();
        assert!(
            resolve_verified(&registry, &store, "id", &key, &[connection])
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn approval_rechecks_the_exact_preview_before_saving() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let store = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.txt");
        let source =
            "veqsql-macro 2\nmacro \"確認\"\nuse connection \"営業\"\nrows = query \"一覧\"\n";
        std::fs::write(&file, source).unwrap();
        crate::macro_queries::create(&store, "一覧", "SELECT 1")
            .await
            .unwrap();
        let connection = config();
        let key = [4; 32];
        let prepared = prepare_approval(&file, "id", &store, &[connection.clone()])
            .await
            .unwrap();
        assert_eq!(prepared.preview.queries[0].sql, "SELECT 1");
        let visible = serde_json::to_string(&prepared.preview).unwrap();
        assert!(visible.contains("sample.sqlite"));
        assert!(!visible.contains("private"));
        assert_eq!(prepared.preview.macro_source, source);
        crate::macro_queries::update_if_unchanged(&store, "一覧", "SELECT 1", "SELECT 2")
            .await
            .unwrap();
        assert!(
            confirm_approval(prepared, &registry, &store, &key, &[connection.clone()])
                .await
                .is_err()
        );
        assert!(macro_registry::load(&registry, "id")
            .await
            .unwrap()
            .is_none());
        let prepared = prepare_approval(&file, "id", &store, &[connection.clone()])
            .await
            .unwrap();
        confirm_approval(prepared, &registry, &store, &key, &[connection.clone()])
            .await
            .unwrap();
        assert!(
            resolve_verified(&registry, &store, "id", &key, &[connection])
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn changes_to_the_file_or_connection_invalidate_the_review() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let store = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.txt");
        let source = "veqsql-macro 2\nmacro \"m\"\nuse connection \"営業\"\nrows = query \"q\"\n";
        std::fs::write(&file, source).unwrap();
        crate::macro_queries::create(&store, "q", "SELECT 1")
            .await
            .unwrap();
        let connection = config();
        let prepared = prepare_approval(&file, "id", &store, &[connection.clone()])
            .await
            .unwrap();
        let mut changed = connection.clone();
        changed.database = "another.sqlite".into();
        assert!(
            confirm_approval(prepared, &registry, &store, &[7; 32], &[changed])
                .await
                .is_err()
        );
        let prepared = prepare_approval(&file, "id", &store, &[connection.clone()])
            .await
            .unwrap();
        std::fs::write(&file, format!("{source}\n")).unwrap();
        assert!(
            confirm_approval(prepared, &registry, &store, &[7; 32], &[connection])
                .await
                .is_err()
        );
        assert!(macro_registry::load(&registry, "id")
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn utf8_bom_preview_and_execution_authenticate_identical_file_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let store = dir.path().join("queries.sqlite");
        let file = dir.path().join("macro.vqm");
        let connection = config();
        let key = [4; 32];
        let source = "veqsql-macro 2\nmacro \"m\"\nuse connection \"営業\"\nrows = query \"q\"\n";
        std::fs::write(&file, format!("\u{feff}{source}")).unwrap();
        crate::macro_queries::create(&store, "q", "SELECT 1")
            .await
            .unwrap();
        let prepared = prepare_approval(&file, "id", &store, &[connection.clone()])
            .await
            .unwrap();
        assert_eq!(prepared.preview.macro_source, source);
        confirm_approval(prepared, &registry, &store, &key, &[connection.clone()])
            .await
            .unwrap();
        assert!(
            resolve_verified(&registry, &store, "id", &key, &[connection.clone()])
                .await
                .is_ok()
        );
        std::fs::write(&file, source).unwrap();
        assert!(
            resolve_verified(&registry, &store, "id", &key, &[connection])
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn supported_text_encodings_preview_and_authenticate_the_same_bytes() {
        let text = "veqsql-macro 2\nmacro \"確認\"\nuse connection \"営業\"\nrows = query \"一覧\"\n";
        let (sjis, _, errors) = encoding_rs::SHIFT_JIS.encode(text);
        assert!(!errors);
        let utf16 = |little: bool, bom: bool| {
            let mut bytes = if bom {
                if little {
                    vec![0xff, 0xfe]
                } else {
                    vec![0xfe, 0xff]
                }
            } else {
                vec![]
            };
            for c in text.encode_utf16() {
                bytes.extend_from_slice(&if little {
                    c.to_le_bytes()
                } else {
                    c.to_be_bytes()
                });
            }
            bytes
        };
        let cases = vec![
            text.as_bytes().to_vec(),
            sjis.into_owned(),
            utf16(true, true),
            utf16(false, true),
            utf16(true, false),
            utf16(false, false),
        ];
        for (i, bytes) in cases.into_iter().enumerate() {
            let dir = tempfile::tempdir().unwrap();
            let registry = dir.path().join("registry.sqlite");
            let store = dir.path().join("queries.sqlite");
            let file = dir.path().join("macro.vqm");
            let connection = config();
            let key = [5; 32];
            std::fs::write(&file, &bytes).unwrap();
            crate::macro_queries::create(&store, "一覧", "SELECT 1")
                .await
                .unwrap();
            let prepared = prepare_approval(&file, "id", &store, &[connection.clone()])
                .await
                .unwrap();
            assert_eq!(prepared.preview.macro_source, text, "case {i}");
            confirm_approval(prepared, &registry, &store, &key, &[connection.clone()])
                .await
                .unwrap();
            let verified = resolve_verified(&registry, &store, "id", &key, &[connection.clone()])
                .await
                .unwrap();
            assert_eq!(verified.macro_bytes, bytes, "case {i}");
            let mut altered = bytes.clone();
            altered.push(0x20);
            std::fs::write(&file, altered).unwrap();
            assert!(
                resolve_verified(&registry, &store, "id", &key, &[connection])
                    .await
                    .is_err(),
                "case {i}"
            );
        }
    }
}
