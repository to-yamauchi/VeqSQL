// Windowsではデバッグ版も含めて起動時にコンソール窓を出さない。
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Tauri 側は「UIとコアの橋渡し」だけを担当する。DB処理のロジックは veqsql-core に置く。

mod demo_profile;
mod file_commands;
mod profile_commands;
mod query_history;
#[cfg(all(windows, feature = "pro-macros"))]
mod macro_cli;
#[cfg(feature = "pro-macros")]
mod scheduler;
#[cfg(feature = "pro-macros")]
mod holiday_fetch;
#[cfg(feature = "pro-macros")]
mod tray;

#[tauri::command]
async fn set_tray_language(app: tauri::AppHandle, state: tauri::State<'_, AppState>, language: String) -> Result<(), String> {
    #[cfg(feature = "pro-macros")]
    { tray::set_language(&app, &language).map_err(|error| error.to_string())?; }
    #[cfg(not(feature = "pro-macros"))]
    { let _ = app; }
    let path = state.config_path.lock().await;
    let dir = path.parent().ok_or("アプリの保存先が見つかりません")?;
    profile_commands::save_startup_language(dir, &language).map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
fn macro_feature_enabled() -> bool {
    cfg!(feature = "pro-macros")
}

#[tauri::command]
fn app_edition() -> &'static str {
    if option_env!("VEQSQL_EDITION") == Some("Free") { "Free" } else { "Standard" }
}

#[tauri::command]
fn tray_available(st: State<'_, AppState>) -> bool { st.tray_ready.load(Ordering::Acquire) }

#[tauri::command]
fn hide_main_to_tray(window: tauri::WebviewWindow, st: State<'_, AppState>) -> Result<(), String> {
    if !st.tray_ready.load(Ordering::Acquire) { return Err("Tray is unavailable".into()); }
    window.hide().map_err(|_| "Cannot hide window".into())
}

#[cfg(feature = "pro-macros")]
#[derive(Serialize)]
struct MacroTimezoneSettings { timezone:Option<String>, needs_recovery:bool, rules_version:String, zones:Vec<String> }

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn get_macro_timezone_settings(st:State<'_,AppState>)->Result<MacroTimezoneSettings,String> {
    let path=st.workspace_path.lock().await.clone();
    if !path.is_absolute() { return Err("Workspace path is unavailable".into()); }
    let timezone=match veqsql_core::workspace::macro_timezone(&path).await {
        Ok(zone)=>Some(zone),
        Err(error) if error=="Invalid macro time zone" || error=="Invalid macro time-zone data" => None,
        Err(error)=>return Err(error),
    };
    let needs_recovery=timezone.is_none();
    Ok(MacroTimezoneSettings {timezone,needs_recovery,rules_version:veqsql_core::macro_clock::rules_version().into(),zones:veqsql_core::macro_clock::available_zones().into_iter().map(str::to_owned).collect()})
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn set_macro_timezone(st:State<'_,AppState>,timezone:String)->Result<(),String> {
    let path=st.workspace_path.lock().await.clone();
    if !path.is_absolute() { return Err("Workspace path is unavailable".into()); }
    veqsql_core::workspace::set_macro_timezone(&path,&timezone).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
fn validate_macro_syntax(source: String) -> Result<veqsql_core::macro_language::MacroDefinition, veqsql_core::macro_language::ParseError> {
    veqsql_core::macro_language::parse(&source)
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn create_macro_query(st: State<'_, AppState>, name: String, sql: String, connection_id: Option<String>) -> Result<(), String> {
    if let Some(id) = connection_id.as_deref() {
        let connections = configured_connections(&st).await?;
        if connections.iter().filter(|c| c.id == id).count() != 1 {
            return Err("Query connection was not found or is ambiguous".into());
        }
    }
    let workspace = st.workspace_path.lock().await.clone();
    if !workspace.is_absolute() { return Err("Workspace path is unavailable".into()); }
    let path = workspace.parent().ok_or("Workspace path is unavailable")?.join("macro-queries.sqlite3");
    veqsql_core::macro_queries::create_with_connection(&path, &name, &sql, connection_id.as_deref()).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn set_macro_query_connection(st: State<'_, AppState>, name: String, expected_sql: String,
    expected_connection: Option<String>, connection_id: Option<String>) -> Result<(), String> {
    if let Some(id) = connection_id.as_deref() {
        let connections = configured_connections(&st).await?;
        if connections.iter().filter(|c| c.id == id).count() != 1 {
            return Err("Query connection was not found or is ambiguous".into());
        }
    }
    let (_, store) = macro_paths(&st).await?;
    veqsql_core::macro_queries::set_connection_if_unchanged(&store, &name, &expected_sql,
        expected_connection.as_deref(), connection_id.as_deref()).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn list_macro_queries(st: State<'_, AppState>) -> Result<Vec<veqsql_core::macro_queries::RegisteredQuery>, String> {
    let workspace = st.workspace_path.lock().await.clone();
    if !workspace.is_absolute() { return Err("Workspace path is unavailable".into()); }
    let path = workspace.parent().ok_or("Workspace path is unavailable")?.join("macro-queries.sqlite3");
    veqsql_core::macro_queries::list(&path).await
}

#[cfg(feature = "pro-macros")]
#[derive(Serialize)]
struct MacroFileLink { path:String, available:bool, label:Option<String> }

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn remember_macro_file(st:State<'_,AppState>,access:State<'_,file_commands::FileAccess>,file_id:u64)->Result<(),String> {
    let file=access.path(file_id).map_err(|_|"Macro file was not selected")?;
    let (_,store)=macro_paths(&st).await?;
    veqsql_core::macro_links::remember(&store,&file).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn list_macro_file_links(st:State<'_,AppState>)->Result<Vec<MacroFileLink>,String> {
    let (registry,store)=macro_paths(&st).await?;
    let mut paths=veqsql_core::macro_links::list(&store).await?;
    paths.extend(veqsql_core::macro_registry::registered_paths(&registry).await?);
    paths.sort();paths.dedup();
    let labels:std::collections::HashMap<_,_>=veqsql_core::macro_links::labels(&store).await?.into_iter().collect();
    Ok(paths.into_iter().map(|path| {let available=std::path::Path::new(&path).is_file();let label=labels.get(&path).cloned(); MacroFileLink{path,available,label}}).collect())
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn rename_macro_file_link(st:State<'_,AppState>,path:String,expected:Option<String>,label:String)->Result<(),String> {
    let file=std::path::Path::new(&path);let (registry,store)=macro_paths(&st).await?;
    let known=veqsql_core::macro_links::contains(&store,file).await? || veqsql_core::macro_registry::registered_paths(&registry).await?.iter().any(|p|p==&path);
    if !file.is_absolute() || !known {return Err("Macro file link unavailable".into());}
    veqsql_core::macro_links::rename(&store,file,expected.as_deref(),&label).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn rename_macro_query(st:State<'_,AppState>,name:String,expected:String,expected_connection:Option<String>,new_name:String)->Result<(),String> {
    let (_,store)=macro_paths(&st).await?;
    veqsql_core::macro_queries::rename_if_unchanged_and_connection(&store,&name,&expected,expected_connection.as_deref(),&new_name).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn open_macro_file_link(st:State<'_,AppState>,access:State<'_,file_commands::FileAccess>,path:String)->Result<file_commands::SelectedFile,String> {
    let file=std::path::Path::new(&path);
    let (registry,store)=macro_paths(&st).await?;
    let known=veqsql_core::macro_links::contains(&store,file).await? || veqsql_core::macro_registry::registered_paths(&registry).await?.iter().any(|p|p==&path);
    if !file.is_absolute() || !known || !file.is_file() {return Err("Macro file link unavailable".into());}
    access.grant(file.to_owned())
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn update_macro_query(st: State<'_, AppState>, name: String, expected: String, expected_connection:Option<String>, sql: String) -> Result<(), String> {
    let workspace = st.workspace_path.lock().await.clone();
    if !workspace.is_absolute() { return Err("Workspace path is unavailable".into()); }
    let path = workspace.parent().ok_or("Workspace path is unavailable")?.join("macro-queries.sqlite3");
    veqsql_core::macro_queries::update_if_unchanged_and_connection(&path, &name, &expected, expected_connection.as_deref(), &sql).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn delete_macro_query(st: State<'_, AppState>, name: String, expected: String, expected_connection:Option<String>) -> Result<(), String> {
    let workspace=st.workspace_path.lock().await.clone();
    if !workspace.is_absolute() { return Err("Workspace path is unavailable".into()); }
    let path=workspace.parent().ok_or("Workspace path is unavailable")?.join("macro-queries.sqlite3");
    veqsql_core::macro_queries::delete_if_unchanged_and_connection(&path,&name,&expected,expected_connection.as_deref()).await
}

#[cfg(feature = "pro-macros")]
#[derive(Serialize)]
struct MacroReferenceCheck {
    connection_matches: usize,
    connection_supported: Option<bool>,
    missing_queries: Vec<String>,
    missing_query_connections: Vec<String>,
    ambiguous_query_connections: Vec<String>,
    unsupported_query_connections: Vec<String>,
    time_zone: String,
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn check_macro_references(st: State<'_, AppState>, source: String) -> Result<MacroReferenceCheck, String> {
    let definition = veqsql_core::macro_language::parse(&source).map_err(|_| "Invalid macro syntax")?;
    let connections = configured_connections(&st).await?;
    let workspace = st.workspace_path.lock().await.clone();
    check_macro_references_inner(&definition, &connections, &workspace).await
}

#[cfg(feature = "pro-macros")]
async fn check_macro_references_inner(definition: &veqsql_core::macro_language::MacroDefinition, connections: &[ConnConfig], workspace: &std::path::Path) -> Result<MacroReferenceCheck, String> {
    let matched: Vec<_> = connections.iter().filter(|config| config.name == definition.connection).collect();
    let connection_matches = matched.len();
    let connection_supported = if matched.len() == 1 { Some(veqsql_core::macro_runner::supports_connection(matched[0])) } else { None };
    if !workspace.is_absolute() { return Err("Workspace path is unavailable".into()); }
    let path = workspace.parent().ok_or("Workspace path is unavailable")?.join("macro-queries.sqlite3");
    let (missing_queries, bindings) = veqsql_core::macro_queries::inspect_references(&path,&definition.queries).await?;
    let mut missing_query_connections = Vec::new();
    let mut ambiguous_query_connections = Vec::new();
    let mut unsupported_query_connections = Vec::new();
    for (query_name, id) in bindings {
        let mut found = connections.iter().filter(|c| c.id == id);
        match (found.next(), found.next()) {
            (None, _) => missing_query_connections.push(query_name),
            (Some(_), Some(_)) => ambiguous_query_connections.push(query_name),
            (Some(config), None) if !veqsql_core::macro_runner::supports_connection(config) => unsupported_query_connections.push(query_name),
            _ => {}
        }
    }
    let time_zone=veqsql_core::workspace::macro_timezone(&workspace).await?;
    Ok(MacroReferenceCheck { connection_matches, connection_supported, missing_queries,
        missing_query_connections, ambiguous_query_connections, unsupported_query_connections, time_zone })
}

#[cfg(feature = "pro-macros")]
struct PendingMacroApproval {
    prepared: veqsql_core::macro_execution::PreparedApproval,
    created: Instant,
}

#[cfg(feature = "pro-macros")]
struct PendingMacroRevocation {
    snapshot:veqsql_core::macro_registry::RevocationSnapshot,
    registry:PathBuf,
    created:Instant,
}

#[cfg(feature = "pro-macros")]
#[derive(Serialize)]
struct MacroRevocationResponse {token:String,name:String}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn list_macro_revocations_for_file(st:State<'_,AppState>,access:State<'_,file_commands::FileAccess>,file_id:u64,after:Option<String>)->Result<veqsql_core::macro_registry::ApprovalPage,String> {
    let path=access.path(file_id).map_err(|_|"Macro file was not selected")?;
    let (registry,_)=macro_paths(&st).await?;
    veqsql_core::macro_registry::approvals_for_file(&registry,&path,after.as_deref()).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn prepare_macro_revocation(st:State<'_,AppState>,access:State<'_,file_commands::FileAccess>,file_id:u64,name:String)->Result<MacroRevocationResponse,String> {
    let path=access.path(file_id).map_err(|_|"Macro file was not selected")?;
    let (registry,_)=macro_paths(&st).await?;
    let snapshot=veqsql_core::macro_registry::prepare_revocation(&registry,&name,&path).await?;
    let name=snapshot.name().to_owned();
    let mut pending=st.pending_macro_revocations.lock().await;
    pending.retain(|_,p|p.created.elapsed()<Duration::from_secs(120));
    if pending.len()>=16 { return Err("Too many pending macro reviews".into()); }
    let token=st.next_macro_approval.fetch_add(1,Ordering::Relaxed).to_string();
    pending.insert(token.clone(),PendingMacroRevocation{snapshot,registry,created:Instant::now()});
    Ok(MacroRevocationResponse{token,name})
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn confirm_macro_revocation(st:State<'_,AppState>,token:String)->Result<(),String> {
    confirm_macro_revocation_inner(&st,&token).await
}

#[cfg(feature = "pro-macros")]
async fn confirm_macro_revocation_inner(st:&AppState,token:&str)->Result<(),String> {
    let pending=st.pending_macro_revocations.lock().await.remove(token).ok_or("Macro review expired")?;
    if pending.created.elapsed()>=Duration::from_secs(120) { return Err("Macro review expired".into()); }
    let (registry,_)=macro_paths(&st).await?;
    if registry!=pending.registry { return Err("Macro approval changed; review it again".into()); }
    veqsql_core::macro_registry::confirm_revocation(&registry,pending.snapshot).await
}

#[cfg(feature = "pro-macros")]
#[derive(Serialize)]
struct MacroApprovalResponse {
    token: String,
    preview: veqsql_core::macro_execution::ApprovalPreview,
}

#[cfg(feature = "pro-macros")]
async fn macro_paths(st: &AppState) -> Result<(PathBuf, PathBuf), String> {
    let workspace = st.workspace_path.lock().await.clone();
    if !workspace.is_absolute() { return Err("Workspace path is unavailable".into()); }
    let dir = workspace.parent().ok_or("Workspace path is unavailable")?;
    Ok((dir.join("macro-registry.sqlite3"), dir.join("macro-queries.sqlite3")))
}

#[cfg(feature = "pro-macros")]
async fn macro_schedule_path(st: &AppState) -> Result<PathBuf, String> {
    let (registry, _) = macro_paths(st).await?;
    Ok(registry.parent().ok_or("Workspace path is unavailable")?.join("macro-schedule.sqlite3"))
}

#[cfg(feature = "pro-macros")]
async fn business_calendar_path(st:&AppState)->Result<PathBuf,String> {
    let (registry,_)=macro_paths(st).await?;
    Ok(registry.parent().ok_or("Workspace path is unavailable")?.join("business-calendar.sqlite3"))
}

#[cfg(feature = "pro-macros")]
async fn initialized_business_calendar(st:&AppState)->Result<veqsql_core::business_calendar::Snapshot,String> {
    let path=business_calendar_path(st).await?;
    veqsql_core::business_calendar::select_country(&path,veqsql_core::business_calendar::system_country().unwrap_or(""),true).await?;
    veqsql_core::business_calendar::load(&path).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn load_business_calendar(st:State<'_,AppState>)->Result<veqsql_core::business_calendar::Snapshot,String> {
    initialized_business_calendar(&st).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn set_business_country(st:State<'_,AppState>,country:String)->Result<(),String> {
    if !country.is_empty() && !holiday_fetch::supported(&country) {return Err("Unsupported holiday country".into());}
    veqsql_core::business_calendar::select_country(&business_calendar_path(&st).await?,&country,false).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn save_business_rules(st:State<'_,AppState>,weekdays:[bool;7],overrides:std::collections::BTreeMap<u8,bool>)->Result<(),String> {
    veqsql_core::business_calendar::save_rules(&business_calendar_path(&st).await?,weekdays,&overrides).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn save_business_manual(st:State<'_,AppState>,date:String,business:bool,owner:Option<String>)->Result<(),String> {
    veqsql_core::business_calendar::save_manual_iso(&business_calendar_path(&st).await?,&date,business,owner.as_deref()).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn remove_business_manual(st:State<'_,AppState>,date:String)->Result<(),String> {
    veqsql_core::business_calendar::remove_manual_iso(&business_calendar_path(&st).await?,&date).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn refresh_business_holidays(st:State<'_,AppState>)->Result<(),String> {
    let path=business_calendar_path(&st).await?;
    let country=veqsql_core::business_calendar::load(&path).await?.selected_country.ok_or("Holiday country is not selected")?;
    holiday_fetch::refresh(&path,&country).await
}

#[cfg(feature = "pro-macros")]
fn macro_task_limit() -> veqsql_core::macro_schedule::TaskLimit {
    veqsql_core::macro_schedule::TaskLimit::Unlimited
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn list_macro_tasks(st: State<'_, AppState>) -> Result<Vec<veqsql_core::macro_schedule::Task>, String> {
    veqsql_core::macro_schedule::list(&macro_schedule_path(&st).await?).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn list_macro_calendars(st: State<'_, AppState>) -> Result<std::collections::BTreeMap<String,veqsql_core::macro_calendar::CalendarSchedule>, String> {
    veqsql_core::macro_schedule::calendars(&macro_schedule_path(&st).await?).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn list_macro_business_plans(st: State<'_, AppState>) -> Result<std::collections::BTreeMap<String,veqsql_core::macro_schedule::BusinessPlan>, String> {
    let business=initialized_business_calendar(&st).await.ok().map(|value|value.calendar);
    veqsql_core::macro_schedule::business_plans(&macro_schedule_path(&st).await?,business.as_ref()).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn create_macro_task(st: State<'_, AppState>, access: State<'_, file_commands::FileAccess>,
    file_id: u64, macro_name: String, task_name: String, interval_seconds: i64,
    calendar: Option<veqsql_core::macro_calendar::CalendarSchedule>, next_business_day:Option<bool>) -> Result<(), String> {
    let path = access.path(file_id).map_err(|_| "Macro file was not selected")?;
    let (registry, queries) = macro_paths(&st).await?;
    let key = veqsql_core::macro_key::load(&registry).map_err(|_| "Macro approval key is unavailable")?;
    let connections = configured_connections(&st).await?;
    let workspace=st.workspace_path.lock().await.clone();
    let zone=veqsql_core::workspace::macro_timezone(&workspace).await?;
    let verified=veqsql_core::macro_execution::resolve_verified_for_zone(&registry,&queries,&macro_name,&key,&connections,&zone).await?;
    if Path::new(&verified.registration_path) != path { return Err("The selected file is not the registered macro".into()); }
    if !veqsql_core::macro_runner::supports_connection(&verified.connection) || verified.query_connections.iter().any(|c| !veqsql_core::macro_runner::supports_connection(c)) { return Err("This macro connection is not supported yet".into()); }
    let task=veqsql_core::macro_schedule::Task { id:task_name, macro_id:macro_name, interval_seconds };
    if calendar.as_ref().is_some_and(|value| value.zone != zone) { return Err("Schedule time zone does not match macro time zone".into()); }
    let business=if next_business_day.unwrap_or(false) {
        Some(initialized_business_calendar(&st).await?.calendar)
    } else {None};
    veqsql_core::macro_schedule::add_with_business(&macro_schedule_path(&st).await?,&task,macro_task_limit(),&verified.approval_tag,calendar.as_ref(),business.as_ref(),Some(&zone)).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn remove_macro_task(st: State<'_, AppState>, id: String) -> Result<bool, String> {
    scheduler::remove(&st,&id).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn select_free_macro_task(st: State<'_, AppState>, id: String) -> Result<(), String> {
    veqsql_core::macro_schedule::select_free(&macro_schedule_path(&st).await?,&id).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn selected_free_macro_task(st: State<'_, AppState>) -> Result<Option<String>, String> {
    veqsql_core::macro_schedule::selected_free(&macro_schedule_path(&st).await?).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn list_macro_history(st: State<'_, AppState>) -> Result<Vec<veqsql_core::macro_history::RunSummary>, String> {
    let (registry, _) = macro_paths(&st).await?;
    let dir = registry.parent().ok_or("Workspace path is unavailable")?;
    veqsql_core::macro_history::recent(&dir.join("macro-history.sqlite3")).await
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn macro_emergency_summary(st: State<'_, AppState>) -> Result<veqsql_core::macro_history::EmergencySummary, String> {
    let (registry, _) = macro_paths(&st).await?;
    let dir = registry.parent().ok_or("Workspace path is unavailable")?.join("macro-emergency");
    tokio::task::spawn_blocking(move || veqsql_core::macro_history::emergency_summary(&dir)).await
        .map_err(|_| "Cannot read emergency macro records")?
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn prepare_macro_approval(st: State<'_, AppState>, access: State<'_, file_commands::FileAccess>,
    file_id: u64, name: String) -> Result<MacroApprovalResponse, String> {
    let path = access.path(file_id).map_err(|_| "Macro file was not selected")?;
    let (registry, queries) = macro_paths(&st).await?;
    let connections = configured_connections(&st).await?;
    let workspace=st.workspace_path.lock().await.clone();
    let zone=veqsql_core::workspace::macro_timezone(&workspace).await?;
    let prepared = veqsql_core::macro_execution::prepare_guarded_approval_for_zone(&path, &name, &registry, &queries, &connections,&zone).await?;
    if prepared.preview.name != name { return Err("Macro name changed; review it again".into()); }
    let preview = prepared.preview.clone();
    let mut pending = st.pending_macro_approvals.lock().await;
    pending.retain(|_, p| p.created.elapsed() < Duration::from_secs(120));
    if pending.len() >= 16 { return Err("Too many pending macro approvals".into()); }
    let token = st.next_macro_approval.fetch_add(1, Ordering::Relaxed).to_string();
    pending.insert(token.clone(), PendingMacroApproval { prepared, created:Instant::now() });
    Ok(MacroApprovalResponse {token, preview})
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn confirm_macro_approval(st: State<'_, AppState>, token: String) -> Result<(), String> {
    confirm_macro_approval_inner(&st, &token).await
}

#[cfg(feature = "pro-macros")]
async fn take_macro_approval(st: &AppState, token: &str) -> Result<PendingMacroApproval, String> {
    // Consume before any fallible or asynchronous work: retries require a new review.
    let pending = st.pending_macro_approvals.lock().await.remove(token).ok_or("Macro review expired")?;
    if pending.created.elapsed() >= Duration::from_secs(120) { return Err("Macro review expired".into()); }
    Ok(pending)
}

#[cfg(feature = "pro-macros")]
async fn confirm_macro_approval_inner(st: &AppState, token: &str) -> Result<(), String> {
    let pending = take_macro_approval(st, token).await?;
    let (registry, queries) = macro_paths(&st).await?;
    let connections = configured_connections(&st).await?;
    let key = veqsql_core::macro_key::load_or_initialize(&registry).await?;
    let workspace=st.workspace_path.lock().await.clone();
    let zone=veqsql_core::workspace::macro_timezone(&workspace).await?;
    veqsql_core::macro_execution::confirm_approval_for_zone(pending.prepared, &registry, &queries, &key, &connections,&zone).await
}

#[cfg(feature = "pro-macros")]
#[derive(Serialize)]
struct MacroResultPreview { columns: Vec<String>, rows: Vec<Vec<Value>>, total_rows: usize, total_columns: usize }
#[cfg(feature = "pro-macros")]
#[derive(Serialize)]
struct MacroRunPreview { run_id: String, results: Vec<MacroResultPreview>, total_results: usize, comparisons: Vec<veqsql_core::macro_comparison::MacroComparison>, baseline_stopped: bool, exports: Vec<String>, time_zone:String }

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn run_registered_macro(st: State<'_, AppState>, access: State<'_, file_commands::FileAccess>,
    file_id: u64, name: String, debug_breakpoints: Option<Vec<usize>>) -> Result<MacroRunPreview, String> {
    if name.is_empty() || name.len() > 256 { return Err("Invalid macro name".into()); }
    let stop = Arc::new(AtomicBool::new(false));
    let _active = register_active_macro(&st, &name, stop.clone(), None)?;
    let mut debug_endpoint = if let Some(points) = debug_breakpoints {
        let (handle, endpoint)=veqsql_core::macro_debug::channel(points).map_err(str::to_owned)?;
        let mut active=st.active_macros.lock().map_err(|_| "Macro state is unavailable")?;
        active.get_mut(&name).ok_or("Macro is not running")?.debug=Some(handle);
        Some(endpoint)
    } else { None };
    let (registry, queries) = macro_paths(&st).await?;
    let parent = registry.parent().ok_or("Workspace path is unavailable")?;
    let history=parent.join("macro-history.sqlite3"); let emergency=parent.join("macro-emergency");
    let workspace=st.workspace_path.lock().await.clone();
    let zone=match veqsql_core::workspace::macro_timezone(&workspace).await {
        Ok(zone)=>zone,
        Err(_)=>{
            veqsql_core::macro_runner::record_preflight_unknown_zone(&history,&emergency,&name).await?;
            return Err("Macro time zone is unavailable".into());
        }
    };
    let path = match access.path(file_id) {
        Ok(path)=>path,
        Err(_)=>{
            veqsql_core::macro_runner::record_preflight_for_zone(&history,&emergency,&name,"PATH_MISMATCH",false,&zone).await?;
            return Err("Macro file was not selected".into());
        }
    };
    match veqsql_core::macro_registry::load(&registry, &name).await {
        Ok(Some(_))=>{},
        Ok(None)=>{
            veqsql_core::macro_runner::record_preflight_for_zone(&history,&emergency,&name,"NOT_APPROVED",false,&zone).await?;
            return Err("Macro is not approved".into());
        },
        Err(_)=>{
            veqsql_core::macro_runner::record_preflight_for_zone(&history,&emergency,&name,"APPROVAL_UNAVAILABLE",false,&zone).await?;
            return Err("Macro approval is unavailable".into());
        }
    }
    let connections = match configured_connections(&st).await {
        Ok(connections)=>connections,
        Err(_)=>{
            veqsql_core::macro_runner::record_preflight_for_zone(&history,&emergency,&name,"APPROVAL_UNAVAILABLE",false,&zone).await?;
            return Err("Macro approval is unavailable".into());
        }
    };
    let key = match veqsql_core::macro_key::load(&registry) {
        Ok(key)=>key,
        Err(_)=>{
            veqsql_core::macro_runner::record_preflight_for_zone(&history,&emergency,&name,"KEY_UNAVAILABLE",false,&zone).await?;
            return Err("Macro approval key is unavailable".into());
        }
    };
    let saved_path = saved_results_path(&st).await?;
    let result = if let Some(endpoint)=debug_endpoint.as_mut() {
        veqsql_core::macro_runner::run_for_zone_debug(&registry,&queries,&history,&emergency,&saved_path,
            &name,&path,&key,&connections,&zone,&stop,endpoint).await
    } else {
        veqsql_core::macro_runner::run_for_zone_with_cancel(&registry, &queries, &history,
            &emergency, &saved_path, &name, &path, &key, &connections,&zone,&stop).await
    };
    let output = result?;
    let total_results = output.results.len();
    let results = output.results.into_iter().take(20).map(|result| MacroResultPreview {
        total_rows:result.rows.len(), total_columns:result.columns.len(),
        columns:result.columns.into_iter().take(20).collect(),
        rows:result.rows.into_iter().take(20).map(|r| r.into_iter().take(20).map(|value| match value {
            Value::Text(text) if text.chars().count() > 200 => Value::Text(format!("{}…", text.chars().take(200).collect::<String>())),
            other => other,
        }).collect()).collect(),
    }).collect();
    Ok(MacroRunPreview {run_id:output.run_id, results, total_results, comparisons:output.comparisons, baseline_stopped:output.baseline_stopped, exports:output.exports,time_zone:zone})
}

#[cfg(feature = "pro-macros")]
fn active_debug(st:&AppState,name:&str)->Result<veqsql_core::macro_debug::DebugHandle,String> {
    let running=st.active_macros.lock().map_err(|_| "Macro state is unavailable")?;
    running.get(name).and_then(|entry|entry.debug.clone()).ok_or_else(||"Debugger is not running".into())
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
fn macro_debug_status(st:State<'_,AppState>,name:String)->Result<veqsql_core::macro_debug::DebugStatus,String> {
    active_debug(&st,&name)?.status().map_err(str::to_owned)
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn macro_debug_inspect(st:State<'_,AppState>,name:String,variable:String)->Result<veqsql_core::macro_debug::DebugValue,String> {
    let handle=active_debug(&st,&name)?;
    handle.inspect(variable).await.map_err(str::to_owned)
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
fn macro_debug_resume(st:State<'_,AppState>,name:String,step:bool)->Result<(),String> {
    active_debug(&st,&name)?.resume(step).map_err(str::to_owned)
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn cancel_registered_macro(st: State<'_, AppState>, name: String) -> Result<(), String> {
    let running = st.active_macros.lock().map_err(|_| "Macro state is unavailable")?;
    let entry = running.get(&name).filter(|entry| entry.task_id.is_none()).ok_or("Macro is not running")?;
    entry.stop.store(true, Ordering::Release);
    Ok(())
}

#[cfg(feature = "pro-macros")]
#[tauri::command]
async fn cancel_scheduled_macro(st: State<'_, AppState>, id: String) -> Result<(), String> {
    let running = st.active_macros.lock().map_err(|_| "Macro state is unavailable")?;
    let entry = running.values().find(|entry| entry.task_id.as_deref() == Some(id.as_str()))
        .ok_or("Task is not running")?;
    entry.stop.store(true, Ordering::Release);
    Ok(())
}

use veqsql_core::{
    complete::{self, Candidate},
    config::{load_configs, save_configs},
    excel, format, ConnConfig, Node, Param, QueryResult, Schema, Session, Value,
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc, Condvar, Mutex as StdMutex,
    },
    time::{Duration, Instant},
};
use tauri::{async_runtime::Mutex, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
fn ddl_compatibility() -> &'static str {
    include_str!("../../core/tests/fixtures/ddl-compatibility.json")
}

#[tauri::command]
fn app_version(app: tauri::AppHandle) -> String {
    let version = &app.package_info().version;
    match option_env!("VEQSQL_RELEASE_CANDIDATE").filter(|label| !label.is_empty()) {
        Some(label) => format!("{version} {label}"),
        None => version.to_string(),
    }
}

#[derive(serde::Serialize)]
struct SupportInformation {
    id: String,
    first_created_utc: String,
    os: String,
    os_version: String,
    app_version: String,
    edition: String,
}

fn support_os_version() -> String {
    #[cfg(target_os = "windows")]
    let output = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd.exe").args(["/d", "/c", "ver"]).creation_flags(0x08000000).output()
    };
    #[cfg(target_os = "macos")]
    let output = std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion").output();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let output = std::process::Command::new("uname").arg("-r").output();
    output.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().chars().take(160).collect()).filter(|s: &String| !s.is_empty()).unwrap_or_else(|| "unknown".into())
}

#[tauri::command]
async fn support_information(app: tauri::AppHandle, st: State<'_, AppState>) -> CmdResult<SupportInformation> {
    if st.demo.is_some() { return Err("Unavailable in the isolated demo profile".into()); }
    let version=app_version(app);
    tauri::async_runtime::spawn_blocking(move || {
        let identity=veqsql_core::support_identity::load_or_create()?;
        Ok(SupportInformation { id:identity.id, first_created_utc:identity.first_created_utc, os:std::env::consts::OS.into(), os_version:support_os_version(), app_version:version, edition:app_edition().into() })
    }).await.map_err(|_| "Cannot obtain support information".to_string())?
}

#[tauri::command]
async fn third_party_licenses(app: tauri::AppHandle) -> Result<String, String> {
    let path = app
        .path()
        .resolve("licenses/third-party.json", tauri::path::BaseDirectory::Resource)
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::read_to_string(path).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[derive(Default)]
struct AppState {
    tray_ready: AtomicBool,
    scheduler_exit: Mutex<SchedulerExit>,
    demo: Option<demo_profile::DemoProfile>,
    /// 接続ID -> セッション
    sessions: Mutex<HashMap<String, Arc<Mutex<Option<Session>>>>>,
    config_path: Mutex<PathBuf>,
    workspace_path: Mutex<PathBuf>,
    workspace_lock: Mutex<()>,
    active_sql: Mutex<HashMap<String, ActiveSql>>,
    transfers: Mutex<HashMap<String, PendingTransfer>>,
    next_transfer: AtomicU64,
    pending_applies: Mutex<HashMap<String, PendingApply>>,
    next_apply: AtomicU64,
    pending_federated: Mutex<HashMap<String, PendingFederated>>,
    next_federated: AtomicU64,
    native_reviews: Arc<Mutex<HashMap<String, NativeReview>>>,
    next_native_review: AtomicU64,
    #[cfg(feature = "pro-macros")]
    pending_macro_approvals: Mutex<HashMap<String, PendingMacroApproval>>,
    #[cfg(feature = "pro-macros")]
    active_macros: StdMutex<HashMap<String, ActiveMacro>>,
    #[cfg(feature = "pro-macros")]
    pending_macro_revocations: Mutex<HashMap<String, PendingMacroRevocation>>,
    #[cfg(feature = "pro-macros")]
    next_macro_approval: AtomicU64,
}

#[cfg(feature = "pro-macros")]
struct ActiveMacro { stop: Arc<AtomicBool>, task_id: Option<String>, debug: Option<veqsql_core::macro_debug::DebugHandle> }

#[cfg(feature = "pro-macros")]
struct ActiveMacroGuard<'a> { state: &'a AppState, name: String, stop: Arc<AtomicBool> }

#[cfg(feature = "pro-macros")]
impl Drop for ActiveMacroGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut running) = self.state.active_macros.lock() {
            if running.get(&self.name).is_some_and(|entry| Arc::ptr_eq(&entry.stop, &self.stop)) {
                running.remove(&self.name);
            }
        }
    }
}

#[cfg(feature = "pro-macros")]
fn register_active_macro<'a>(state: &'a AppState, name: &str, stop: Arc<AtomicBool>, task_id: Option<String>) -> Result<ActiveMacroGuard<'a>, String> {
    let mut running = state.active_macros.lock().map_err(|_| "Macro state is unavailable")?;
    if running.contains_key(name) { return Err("Macro is already running".into()); }
    running.insert(name.to_owned(), ActiveMacro { stop: stop.clone(), task_id, debug:None });
    Ok(ActiveMacroGuard { state, name: name.to_owned(), stop })
}

#[derive(Default)]
struct SchedulerExit { running: usize, quitting: bool }

impl SchedulerExit {
    fn begin(&mut self) -> bool {
        if self.quitting || self.running >= 4 { return false; }
        self.running+=1;
        true
    }
    fn finish(&mut self) { self.running=self.running.saturating_sub(1); }
    fn prepare(&mut self) -> bool {
        if self.running != 0 { return false; }
        self.quitting=true;
        true
    }
}

#[cfg(test)]
mod scheduler_exit_tests {
    use super::SchedulerExit;
    #[test]
    fn task_and_exit_cannot_begin_at_the_same_time() {
        let mut state=SchedulerExit::default();
        assert!(state.begin());
        assert!(state.begin());assert!(state.begin());assert!(state.begin());
        assert!(!state.begin());
        assert!(!state.prepare());
        state.finish();assert!(state.begin());assert!(!state.prepare());
        state.finish();state.finish();state.finish();state.finish();
        assert!(state.prepare());
        assert!(!state.begin());
        state.quitting=false;
        assert!(state.begin());
    }
}

#[tauri::command]
async fn prepare_scheduler_exit(st: State<'_, AppState>) -> Result<bool, String> {
    let mut state=st.scheduler_exit.lock().await;
    Ok(state.prepare())
}

#[tauri::command]
async fn cancel_scheduler_exit(st: State<'_, AppState>) -> Result<(), String> {
    st.scheduler_exit.lock().await.quitting=false;
    Ok(())
}

struct NativeReview {
    id: String,
    execution_id: String,
    confirmation: String,
    answer: tauri::async_runtime::Sender<bool>,
}

#[tauri::command]
async fn answer_write_review(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
    token: String,
    confirmation: Option<String>,
) -> CmdResult<()> {
    answer_write_review_inner(&st, &id, &execution_id, &token, confirmation).await
}

async fn answer_write_review_inner(
    st: &AppState,
    id: &str,
    execution_id: &str,
    token: &str,
    confirmation: Option<String>,
) -> CmdResult<()> {
    let answer = {
        let mut reviews = st.native_reviews.lock().await;
        let review = reviews.get(token).ok_or("更新確認の期限が切れました")?;
        if review.id != id || review.execution_id != execution_id
            || confirmation.as_ref().is_some_and(|input| input != &review.confirmation) {
            return Err("実行前確認の接続または入力内容が一致しません".into());
        }
        reviews.remove(token).expect("review still present").answer
    };
    answer.send(confirmation.is_some()).await.map_err(|_| "更新の実行はすでに終了しました".into())
}

struct PendingFederated {
    prepared: veqsql_core::federated_dml::Prepared,
    id: String,
    source_ids: Vec<String>,
    configs: Vec<String>,
    sql: String,
    created: Instant,
}
enum FederatedAction {
    Execute,
    Preview,
    Apply(veqsql_core::federated_dml::Prepared, Vec<String>),
}
#[derive(Debug, Serialize)]
struct FederatedPreview {
    token: String,
    target_id: String,
    target_name: String,
    table: String,
    operation: veqsql_core::result_apply::Operation,
    rows: usize,
    before: Option<QueryResult>,
    after: QueryResult,
}
fn session_fingerprint(session: &Session) -> CmdResult<String> {
    Ok(format!(
        "{}:{}",
        session.instance_id(),
        serde_json::to_string(&session.config).map_err(s)?
    ))
}
fn preview_sample(result: &QueryResult, preferred: &[String]) -> QueryResult {
    let mut indices = Vec::new();
    for name in preferred {
        if let Some(index) = result
            .columns
            .iter()
            .position(|column| column.eq_ignore_ascii_case(name))
        {
            if !indices.contains(&index) {
                indices.push(index);
            }
        }
    }
    for index in 0..result.columns.len() {
        if !indices.contains(&index) {
            indices.push(index);
        }
    }
    indices.truncate(50);
    QueryResult {
        columns: indices
            .iter()
            .map(|index| result.columns[*index].clone())
            .collect(),
        rows: result
            .rows
            .iter()
            .take(50)
            .map(|row| {
                indices
                    .iter()
                    .map(|index| match &row[*index] {
                        Value::Text(text) if text.chars().count() > 200 => {
                            Value::Text(text.chars().take(200).collect::<String>() + "…")
                        }
                        value => value.clone(),
                    })
                    .collect()
            })
            .collect(),
        truncated: result.truncated || result.rows.len() > 50 || result.columns.len() > 50,
        ..Default::default()
    }
}
fn rejected_federated_preview(
    message: &str,
    statement: String,
    connections: Vec<FederatedConnectionState>,
) -> FederatedOutcome {
    FederatedOutcome {
        preview: None,
        outcomes: vec![StmtOutcome::Err {
            message: message.into(),
            statement,
            cancelled: false,
        }],
        connections,
        cancel_requested: false,
        cancel_after_statement: false,
        transfer_id: None,
    }
}

struct PendingApply {
    request: veqsql_core::result_apply::Request,
    sql: String,
    config: String,
    created: Instant,
}

struct ActiveSql {
    execution_id: String,
    progress: Arc<AtomicUsize>,
    kinds: Vec<&'static str>,
    federated_stage: Option<Arc<AtomicUsize>>,
    driver: Option<Arc<AtomicBool>>,
    script: Arc<AtomicBool>,
    force_attempted: bool,
    postgres_cancel: Option<Arc<veqsql_core::drivers::PgCancellation>>,
    mysql_cancel: Option<Arc<veqsql_core::drivers::MysqlCancellation>>,
    postgres_cancel_attempted: bool,
    postgres_cancel_failed: bool,
    postgres_cancel_pending: Option<Arc<CancelRequestWait>>,
    federated_postgres: Option<FederatedPostgres>,
    #[cfg(feature = "experimental-odbc-worker")]
    terminator: Option<veqsql_core::experimental_odbc_worker::WorkerTerminator>,
    #[cfg(feature = "experimental-odbc-worker")]
    federated_force: Option<FederatedForce>,
}

#[derive(Default)]
struct CancelRequestWait {
    result: StdMutex<Option<bool>>,
    ready: Condvar,
}
impl CancelRequestWait {
    fn complete(&self, result: bool) {
        let mut state = self.result.lock().unwrap_or_else(|e| e.into_inner());
        if state.is_none() {
            *state = Some(result);
            self.ready.notify_all();
        }
    }
    fn finished(&self) -> bool {
        self.result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }
    fn wait(&self) -> bool {
        let mut state = self.result.lock().unwrap_or_else(|e| e.into_inner());
        while state.is_none() {
            state = self.ready.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        state.unwrap_or(false)
    }
}
struct CancelRequestCompletion(Arc<CancelRequestWait>);
impl Drop for CancelRequestCompletion {
    fn drop(&mut self) {
        self.0.complete(false);
    }
}
async fn wait_cancel_request(wait: Arc<CancelRequestWait>) -> bool {
    tauri::async_runtime::spawn_blocking(move || wait.wait())
        .await
        .unwrap_or(false)
}

struct FederatedPostgres {
    activity: Arc<veqsql_core::federated::FederatedActivity>,
    sources: Vec<Option<Arc<veqsql_core::drivers::PgCancellation>>>,
    requested_index: Arc<AtomicUsize>,
}

#[cfg(feature = "experimental-odbc-worker")]
struct FederatedForce {
    activity: Arc<veqsql_core::federated::FederatedActivity>,
    workers: Vec<(
        String,
        Option<veqsql_core::experimental_odbc_worker::WorkerTerminator>,
    )>,
    forced_index: Arc<AtomicUsize>,
}

#[derive(Serialize)]
struct FederatedForceTarget {
    source_id: String,
    generation: String,
}

#[tauri::command]
async fn load_workspace(st: State<'_, AppState>) -> Result<Option<String>, String> {
    let _guard = st.workspace_lock.lock().await;
    veqsql_core::workspace::load(&st.workspace_path.lock().await).await
}

#[tauri::command]
async fn save_workspace(st: State<'_, AppState>, snapshot: String) -> Result<(), String> {
    let _guard = st.workspace_lock.lock().await;
    veqsql_core::workspace::save(&st.workspace_path.lock().await, &snapshot).await
}

const TRANSFER_THRESHOLD: usize = 1024 * 1024;
const TRANSFER_CHUNK_BYTES: usize = 256 * 1024;
const TRANSFER_CHUNK_ROWS: usize = 256;
const TRANSFER_IDLE_SECONDS: u64 = 120;
const MAX_PENDING_TRANSFERS: usize = 4;

struct PendingTransfer {
    groups: VecDeque<(usize, VecDeque<Vec<Value>>)>,
    touched: Instant,
}

#[derive(Serialize)]
struct ResultChunk {
    outcome_index: usize,
    rows: Vec<Vec<Value>>,
    done: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
struct SqlProgress {
    statement_index: usize,
    kind: &'static str,
    federated_stage: Option<&'static str>,
}

fn row_transfer_estimate(row: &[Value]) -> usize {
    row.iter().fold(32usize, |total, value| {
        total.saturating_add(48).saturating_add(match value {
            Value::Text(text) => text.len().saturating_mul(6),
            _ => 0,
        })
    })
}

impl AppState {
    async fn stage_transfer(&self, outcomes: &mut [StmtOutcome]) -> Option<String> {
        let bytes = outcomes
            .iter()
            .fold(0usize, |total, outcome| match outcome {
                StmtOutcome::Ok { result, .. } => total.saturating_add(result.estimated_bytes()),
                StmtOutcome::Err { .. } => total,
            });
        if bytes < TRANSFER_THRESHOLD {
            return None;
        }
        let mut transfers = self.transfers.lock().await;
        transfers.retain(|_, transfer| {
            transfer.touched.elapsed() < Duration::from_secs(TRANSFER_IDLE_SECONDS)
        });
        if transfers.len() >= MAX_PENDING_TRANSFERS {
            for outcome in outcomes.iter_mut() {
                if let StmtOutcome::Ok { result, .. } = outcome {
                    result
                        .warnings
                        .push("結果の分割転送が混雑しているため一括転送します".into());
                    break;
                }
            }
            return None;
        }
        let mut groups = VecDeque::new();
        for (index, outcome) in outcomes.iter_mut().enumerate() {
            if let StmtOutcome::Ok { result, .. } = outcome {
                if !result.rows.is_empty() {
                    groups.push_back((index, std::mem::take(&mut result.rows).into()));
                }
            }
        }
        if groups.is_empty() {
            return None;
        }
        let id = format!(
            "result-{}",
            self.next_transfer.fetch_add(1, Ordering::Relaxed)
        );
        transfers.insert(
            id.clone(),
            PendingTransfer {
                groups,
                touched: Instant::now(),
            },
        );
        Some(id)
    }

    async fn take_chunk(&self, id: &str) -> CmdResult<ResultChunk> {
        let mut transfers = self.transfers.lock().await;
        transfers.retain(|_, transfer| {
            transfer.touched.elapsed() < Duration::from_secs(TRANSFER_IDLE_SECONDS)
        });
        let transfer = transfers
            .get_mut(id)
            .ok_or("結果の転送期限が切れたか、結果が見つかりません")?;
        transfer.touched = Instant::now();
        let (index, pending) = transfer
            .groups
            .front_mut()
            .ok_or("結果の転送状態が不正です")?;
        let outcome_index = *index;
        let mut rows = Vec::new();
        let mut bytes = 0usize;
        while let Some(row) = pending.front() {
            let cost = row_transfer_estimate(row);
            if !rows.is_empty()
                && (rows.len() >= TRANSFER_CHUNK_ROWS
                    || bytes.saturating_add(cost) > TRANSFER_CHUNK_BYTES)
            {
                break;
            }
            bytes = bytes.saturating_add(cost);
            rows.push(pending.pop_front().expect("front checked"));
        }
        if pending.is_empty() {
            transfer.groups.pop_front();
        }
        let done = transfer.groups.is_empty();
        if done {
            transfers.remove(id);
        }
        Ok(ResultChunk {
            outcome_index,
            rows,
            done,
        })
    }

    async fn session_slot(&self, id: &str) -> Arc<Mutex<Option<Session>>> {
        self.sessions
            .lock()
            .await
            .entry(id.to_owned())
            .or_default()
            .clone()
    }
    async fn request_cancel(&self, id: &str, execution_id: &str) -> CmdResult<&'static str> {
        enum Action {
            Return(&'static str),
            Wait(Arc<CancelRequestWait>),
            Send(
                Arc<veqsql_core::drivers::PgCancellation>,
                Arc<CancelRequestWait>,
            ),
            SendMysql(Arc<veqsql_core::drivers::MysqlCancellation>, Arc<CancelRequestWait>),
        }
        let action = {
            let mut active = self.active_sql.lock().await;
            let running = active
                .get_mut(id)
                .ok_or("停止できるSQLは実行されていません")?;
            if running.execution_id != execution_id {
                return Err("別のSQLが実行中のため、この停止要求は送りません".into());
            }
            running.script.store(true, Ordering::Release);
            if let Some(flag) = &running.driver {
                flag.store(true, Ordering::Release);
            }
            if running.postgres_cancel_attempted {
                if let Some(wait) = &running.postgres_cancel_pending {
                    Action::Wait(wait.clone())
                } else {
                    Action::Return(if running.postgres_cancel_failed {
                        "database_failed"
                    } else {
                        "database"
                    })
                }
            } else {
                let federated_cancel = running.federated_postgres.as_ref().and_then(|federated| {
                    let (index, _) = federated.activity.current()?;
                    let cancel = federated.sources.get(index)?.as_ref()?.clone();
                    federated
                        .requested_index
                        .store(index + 1, Ordering::Release);
                    Some(cancel)
                });
                if let Some(cancel) = federated_cancel.or_else(|| running.postgres_cancel.clone()) {
                    let wait = Arc::new(CancelRequestWait::default());
                    running.postgres_cancel_attempted = true;
                    running.postgres_cancel_pending = Some(wait.clone());
                    Action::Send(cancel, wait)
                } else if let Some(cancel) = running.mysql_cancel.clone() {
                    let wait = Arc::new(CancelRequestWait::default());
                    running.postgres_cancel_attempted = true;
                    running.postgres_cancel_pending = Some(wait.clone());
                    Action::SendMysql(cancel, wait)
                } else {
                    Action::Return(if running.driver.is_some() {
                        "database"
                    } else {
                        "after_statement"
                    })
                }
            }
        };
        match action {
            Action::Return(scope) => Ok(scope),
            Action::Wait(wait) => Ok(if wait_cancel_request(wait).await {
                "database"
            } else {
                "database_failed"
            }),
            Action::Send(cancel, wait) => {
                // Completion waits only on this execution, not the global registry.
                let completion = CancelRequestCompletion(wait.clone());
                let success = cancel.request().await;
                if let Some(running) = self.active_sql.lock().await.get_mut(id) {
                    if running.execution_id == execution_id {
                        running.postgres_cancel_failed = !success;
                    }
                }
                wait.complete(success);
                drop(completion);
                Ok(if success {
                    "database"
                } else {
                    "database_failed"
                })
            }
            Action::SendMysql(cancel, wait) => {
                let completion = CancelRequestCompletion(wait.clone());
                let success = cancel.request().await;
                if let Some(running) = self.active_sql.lock().await.get_mut(id) {
                    if running.execution_id == execution_id {
                        running.postgres_cancel_failed = !success;
                    }
                }
                wait.complete(success);
                drop(completion);
                Ok(if success { "database" } else { "database_failed" })
            }
        }
    }

    async fn register_execution(
        &self,
        id: &str,
        execution_id: String,
        flag: Option<Arc<AtomicBool>>,
        script: Arc<AtomicBool>,
    ) -> Arc<AtomicUsize> {
        if let Some(flag) = &flag {
            flag.store(false, Ordering::Release);
        }
        script.store(false, Ordering::Release);
        let progress = Arc::new(AtomicUsize::new(0));
        self.active_sql.lock().await.insert(
            id.to_owned(),
            ActiveSql {
                execution_id,
                progress: progress.clone(),
                kinds: Vec::new(),
                federated_stage: None,
                driver: flag,
                script,
                force_attempted: false,
                postgres_cancel: None,
                mysql_cancel: None,
                postgres_cancel_attempted: false,
                postgres_cancel_failed: false,
                postgres_cancel_pending: None,
                federated_postgres: None,
                #[cfg(feature = "experimental-odbc-worker")]
                terminator: None,
                #[cfg(feature = "experimental-odbc-worker")]
                federated_force: None,
            },
        );
        progress
    }

    async fn attach_execution_kinds(&self, id: &str, execution_id: &str, kinds: Vec<&'static str>) {
        if let Some(run) = self.active_sql.lock().await.get_mut(id) {
            if run.execution_id == execution_id {
                run.kinds = kinds;
            }
        }
    }
    async fn attach_postgres_cancellation(
        &self,
        id: &str,
        execution_id: &str,
        cancel: Option<veqsql_core::drivers::PgCancellation>,
    ) {
        if let Some(run) = self.active_sql.lock().await.get_mut(id) {
            if run.execution_id == execution_id {
                run.postgres_cancel = cancel.map(Arc::new);
            }
        }
    }
    async fn attach_mysql_cancellation(
        &self, id: &str, execution_id: &str,
        cancel: Option<veqsql_core::drivers::MysqlCancellation>,
    ) {
        if let Some(run) = self.active_sql.lock().await.get_mut(id) {
            if run.execution_id == execution_id {
                run.mysql_cancel = cancel.map(Arc::new);
            }
        }
    }
    async fn attach_federated_postgres(
        &self,
        id: &str,
        execution_id: &str,
        cancel: FederatedPostgres,
    ) {
        if let Some(run) = self.active_sql.lock().await.get_mut(id) {
            if run.execution_id == execution_id {
                run.federated_postgres = Some(cancel);
            }
        }
    }
    async fn attach_federated_stage(&self, id: &str, execution_id: &str, stage: Arc<AtomicUsize>) {
        if let Some(run) = self.active_sql.lock().await.get_mut(id) {
            if run.execution_id == execution_id {
                run.federated_stage = Some(stage);
            }
        }
    }
    async fn execution_progress(&self, id: &str, execution_id: &str) -> Option<SqlProgress> {
        let active = self.active_sql.lock().await;
        active
            .get(id)
            .filter(|run| run.execution_id == execution_id)
            .map(|run| {
                let statement_index = run.progress.load(Ordering::Acquire);
                let kind = statement_index
                    .checked_sub(1)
                    .and_then(|i| run.kinds.get(i))
                    .copied()
                    .unwrap_or("SQL");
                let federated_stage = run.federated_stage.as_ref().and_then(|stage| {
                    match stage.load(Ordering::Acquire) {
                        1 => Some("loading"),
                        2 => Some("indexing"),
                        3 => Some("querying"),
                        4 => Some("applying"),
                        _ => None,
                    }
                });
                SqlProgress {
                    statement_index,
                    kind,
                    federated_stage,
                }
            })
    }

    #[cfg(feature = "experimental-odbc-worker")]
    async fn attach_terminator(
        &self,
        id: &str,
        execution_id: &str,
        terminator: Option<veqsql_core::experimental_odbc_worker::WorkerTerminator>,
    ) {
        if let Some(active) = self.active_sql.lock().await.get_mut(id) {
            if active.execution_id == execution_id {
                active.terminator = terminator;
            }
        }
    }

    #[cfg(feature = "experimental-odbc-worker")]
    async fn attach_federated_force(&self, id: &str, execution_id: &str, force: FederatedForce) {
        if let Some(active) = self.active_sql.lock().await.get_mut(id) {
            if active.execution_id == execution_id {
                active.federated_force = Some(force);
            }
        }
    }

    #[cfg(feature = "experimental-odbc-worker")]
    async fn federated_force_target(
        &self,
        id: &str,
        execution_id: &str,
    ) -> Option<FederatedForceTarget> {
        let active = self.active_sql.lock().await;
        let running = active.get(id)?;
        if running.execution_id != execution_id
            || !running.script.load(Ordering::Acquire)
            || running.force_attempted
        {
            return None;
        }
        let force = running.federated_force.as_ref()?;
        let (index, generation) = force.activity.current()?;
        let (source_id, worker) = force.workers.get(index)?;
        worker.as_ref()?;
        Some(FederatedForceTarget {
            source_id: source_id.clone(),
            generation: generation.to_string(),
        })
    }

    #[cfg(feature = "experimental-odbc-worker")]
    async fn request_federated_termination(
        &self,
        id: &str,
        execution_id: &str,
        source_id: &str,
        generation: &str,
    ) -> CmdResult<&'static str> {
        let generation = generation
            .parse::<u64>()
            .map_err(|_| "終了対象が不正です".to_string())?;
        let mut active = self.active_sql.lock().await;
        let running = active.get_mut(id).ok_or("実行中のSQLが見つかりません")?;
        if running.execution_id != execution_id {
            return Err("別のSQLが実行中のため終了要求を送りません".into());
        }
        if !running.script.load(Ordering::Acquire) {
            return Err("先にSQLの停止を要求してください".into());
        }
        if running.force_attempted {
            return Err("強制終了は既に要求されています".into());
        }
        let force = running
            .federated_force
            .as_ref()
            .ok_or("この接続では緊急終了を利用できません")?;
        let (index, _) = force
            .activity
            .current()
            .filter(|(index, token)| {
                *token == generation
                    && force
                        .workers
                        .get(*index)
                        .is_some_and(|(id, worker)| id == source_id && worker.is_some())
            })
            .ok_or("取込先が変わりました。再度停止対象を確認してください")?;
        let terminator = force.workers[index]
            .1
            .clone()
            .ok_or("この接続では緊急終了を利用できません")?;
        let activity = force.activity.clone();
        let forced_index = force.forced_index.clone();
        running.force_attempted = true;
        let result = tauri::async_runtime::spawn_blocking(move || {
            activity.with_source(index, generation, || {
                forced_index.store(index + 1, Ordering::Release);
                terminator.terminate()
            })
        })
        .await
        .map_err(|_| "緊急終了の要求に失敗しました。SQLと接続の状態は不明です".to_string())?;
        match result {
            None => {
                running.force_attempted = false;
                Err("取込先が変わりました。再度停止対象を確認してください".into())
            }
            Some(Err(_)) => Err("緊急終了の要求に失敗しました。SQLと接続の状態は不明です".into()),
            Some(Ok(requested)) => Ok(if requested {
                "requested"
            } else {
                "already_requested_or_exited"
            }),
        }
    }

    #[cfg(feature = "experimental-odbc-worker")]
    async fn request_force_termination(
        &self,
        id: &str,
        execution_id: &str,
    ) -> CmdResult<&'static str> {
        // Keep the registration locked until termination is requested. Otherwise a
        // stale confirmation could kill a later SQL on the same worker connection.
        let mut active = self.active_sql.lock().await;
        let running = active.get_mut(id).ok_or("実行中のSQLが見つかりません")?;
        if running.execution_id != execution_id {
            return Err("別のSQLが実行中のため終了要求を送りません".into());
        }
        if !running.script.load(Ordering::Acquire) {
            return Err("先にSQLの停止を要求してください".into());
        }
        let terminator = running
            .terminator
            .clone()
            .ok_or("この接続では緊急終了を利用できません")?;
        running.force_attempted = true;
        let requested = tauri::async_runtime::spawn_blocking(move || terminator.terminate())
            .await
            .map_err(|_| "緊急終了の要求に失敗しました。SQLと接続の状態は不明です".to_string())?
            .map_err(|_| "緊急終了の要求に失敗しました。SQLと接続の状態は不明です".to_string())?;
        drop(active);
        Ok(if requested {
            "requested"
        } else {
            "already_requested_or_exited"
        })
    }

    async fn finish_execution(
        &self,
        id: &str,
        flag: &Option<Arc<AtomicBool>>,
        script: &AtomicBool,
    ) -> (bool, bool) {
        loop {
            let mut active = self.active_sql.lock().await;
            let pending = active
                .get(id)
                .and_then(|running| running.postgres_cancel_pending.as_ref())
                .filter(|wait| !wait.finished())
                .cloned();
            if let Some(wait) = pending {
                drop(active);
                let _ = wait_cancel_request(wait).await;
                continue;
            }
            let driver_requested = flag
                .as_ref()
                .is_some_and(|flag| flag.swap(false, Ordering::AcqRel));
            let requested = script.swap(false, Ordering::AcqRel) || driver_requested;
            let forced = active
                .remove(id)
                .is_some_and(|running| running.force_attempted);
            return (requested, forced);
        }
    }
}

type CmdResult<T> = Result<T, String>;

fn try_sql_session(
    slot: &Mutex<Option<Session>>,
) -> CmdResult<impl std::ops::DerefMut<Target = Option<Session>> + '_> {
    slot.try_lock().map_err(|_| {
        "接続が使用中のためSQLを実行できません。処理の完了後に再試行してください".to_string()
    })
}

async fn drop_blocking<T: Send + 'static>(value: T) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || drop(value))
        .await
        .map_err(|_| "接続を閉じる処理が失敗しました".into())
}

async fn close_session(session: &mut Session) -> CmdResult<()> {
    #[cfg(not(feature = "experimental-odbc-worker"))]
    let _ = &session;
    #[cfg(feature = "experimental-odbc-worker")]
    if session.experimental_terminator().is_some() {
        let result = if session.in_transaction() || session.transaction_state_uncertain() {
            session.experimental_discard().await
        } else {
            session.experimental_shutdown().await
        };
        if let Err(error) = result {
            session.mark_experimental_termination_uncertain();
            return Err(s(error));
        }
    }
    Ok(())
}

fn s<E: ToString>(e: E) -> String {
    e.to_string()
}

/// スクリプト内の1文の結果。UIは配列で受け取り、成功/失敗をタブに並べる。
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum StmtOutcome {
    Ok {
        result: QueryResult,
        statement: String,
    },
    Err {
        message: String,
        statement: String,
        cancelled: bool,
    },
}

/// Expand result sets only after cancellation and error handling, so an uncertain
/// execution cannot leave some of its sets displayed as successful.
fn expand_result_sets(outcomes: Vec<StmtOutcome>) -> Vec<StmtOutcome> {
    let mut expanded = Vec::new();
    for outcome in outcomes {
        match outcome {
            StmtOutcome::Ok { mut result, statement } => {
                let additional = std::mem::take(&mut result.additional_results);
                let elapsed = result.elapsed_ms;
                expanded.push(StmtOutcome::Ok { result, statement: statement.clone() });
                expanded.extend(additional.into_iter().map(|mut result| {
                    result.elapsed_ms = elapsed;
                    StmtOutcome::Ok { result, statement: statement.clone() }
                }));
            }
            other => expanded.push(other),
        }
    }
    expanded
}

fn mark_postgres_cancel_outcome(session: &mut Session, outcomes: &mut Vec<StmtOutcome>) {
    session.mark_postgres_cancellation_uncertain();
    mark_cancel_outcome_unknown(outcomes);
}

fn mark_mysql_cancel_outcome(session: &mut Session, outcomes: &mut Vec<StmtOutcome>) {
    session.mark_mysql_cancellation_uncertain();
    mark_cancel_outcome_unknown(outcomes);
}

fn mark_cancel_outcome_unknown(outcomes: &mut Vec<StmtOutcome>) {
    match outcomes.last_mut() {
        Some(last @ StmtOutcome::Ok { .. }) => {
            let statement = match last {
                StmtOutcome::Ok { statement, .. } => std::mem::take(statement),
                _ => String::new(),
            };
            *last = StmtOutcome::Err {
                message: veqsql_core::Error::CancellationOutcomeUnknown.to_string(),
                statement,
                cancelled: false,
            };
        }
        None => outcomes.push(StmtOutcome::Err {
            message: veqsql_core::Error::CancellationOutcomeUnknown.to_string(),
            statement: String::new(),
            cancelled: false,
        }),
        Some(StmtOutcome::Err { .. }) => {}
    }
}

#[cfg(feature = "experimental-odbc-worker")]
fn mark_forced_outcome(session: &mut Session, outcomes: &mut Vec<StmtOutcome>) {
    session.mark_experimental_termination_uncertain();
    let statement = outcomes
        .last()
        .map(|outcome| match outcome {
            StmtOutcome::Ok { statement, .. } | StmtOutcome::Err { statement, .. } => {
                statement.clone()
            }
        })
        .unwrap_or_default();
    let uncertain = StmtOutcome::Err {
        cancelled: false,
        message: "接続の強制終了を要求しました。SQLや更新の結果は不明です。DB側を確認し、接続を切断してから必要に応じて再接続してください".into(),
        statement,
    };
    if let Some(last) = outcomes.last_mut() {
        *last = uncertain;
    } else {
        outcomes.push(uncertain);
    }
}

#[derive(Serialize)]
struct ScriptOutcome {
    outcomes: Vec<StmtOutcome>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    automatic_comparisons: Vec<AutomaticComparisonRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    comparison_session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    comparison_token: Option<String>,
    in_transaction: bool,
    transaction_state_uncertain: bool,
    cancel_requested: bool,
    cancel_after_statement: bool,
    transfer_id: Option<String>,
}

/// Before/after rows live in the same bounded transfer as ordinary results.
/// Their indices refer to appended outcomes and must be consumed before the UI
/// constructs the normal result tabs.
#[derive(Serialize)]
struct AutomaticComparisonRef {
    statement: String,
    before_index: usize,
    after_index: usize,
    keys: Vec<usize>,
    comparison: veqsql_core::comparison::Comparison,
}

fn append_automatic_comparisons(
    outcomes: &mut Vec<StmtOutcome>,
    comparisons: Vec<(String, veqsql_core::write_review::ComparedWrite)>,
) -> Vec<AutomaticComparisonRef> {
    comparisons.into_iter().map(|(statement, compared)| {
        let before_index=outcomes.len();
        outcomes.push(StmtOutcome::Ok { result:compared.before, statement:statement.clone() });
        let after_index=outcomes.len();
        outcomes.push(StmtOutcome::Ok { result:compared.after, statement:statement.clone() });
        AutomaticComparisonRef { statement, before_index, after_index, keys:compared.keys, comparison:compared.comparison }
    }).collect()
}

#[derive(Serialize)]
struct FederatedConnectionState {
    id: String,
    in_transaction: bool,
    transaction_state_uncertain: bool,
}

#[derive(Serialize)]
struct FederatedOutcome {
    #[serde(skip_serializing_if = "Option::is_none")]
    preview: Option<FederatedPreview>,
    outcomes: Vec<StmtOutcome>,
    connections: Vec<FederatedConnectionState>,
    cancel_requested: bool,
    cancel_after_statement: bool,
    transfer_id: Option<String>,
}

// ---------- 接続設定 ----------

const SAVED_RESULTS_ID: &str = "__veqsql_saved_results";
const SAVED_RESULTS_NAME: &str = "VEQSQL";
#[cfg(feature = "pro-macros")]
const MACRO_HISTORY_ID: &str = "__veqsql_macro_history";
#[cfg(feature = "pro-macros")]
const MACRO_HISTORY_NAME: &str = "VEQSQL_LOG";

#[cfg(feature = "pro-macros")]
async fn macro_history_config(st: &AppState) -> CmdResult<ConnConfig> {
    let workspace = st.workspace_path.lock().await.clone();
    let dir = workspace.parent().filter(|p| !p.as_os_str().is_empty()).ok_or("Macro history path is unavailable")?;
    let path = dir.join("macro-history.sqlite3");
    let database = path.to_str().ok_or("Macro history path is unavailable")?;
    Ok(ConnConfig { id: MACRO_HISTORY_ID.into(), name: MACRO_HISTORY_NAME.into(),
        kind: veqsql_core::DbKind::Sqlite, host: String::new(), port: None,
        database: database.into(), user: String::new(), odbc_conn_str: String::new(),
        read_only: true, ssl_mode: None, ssl_root_cert: None, default_schema: None, password: None })
}

async fn saved_results_path(st: &AppState) -> CmdResult<PathBuf> {
    st.config_path
        .lock()
        .await
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join("saved-results.sqlite3"))
        .ok_or_else(|| "アプリの保存先が見つかりません".into())
}

async fn saved_results_config(st: &AppState) -> CmdResult<ConnConfig> {
    let path = saved_results_path(st).await?;
    let database = path
        .to_str()
        .ok_or("保存した結果のSQLiteパスを使用できません")?;
    Ok(ConnConfig {
        id: SAVED_RESULTS_ID.into(),
        name: SAVED_RESULTS_NAME.into(),
        kind: veqsql_core::DbKind::Sqlite,
        host: String::new(),
        port: None,
        database: database.into(),
        user: String::new(),
        odbc_conn_str: String::new(),
        read_only: true,
        ssl_mode: None,
        ssl_root_cert: None, default_schema: None,
        password: None,
    })
}

#[tauri::command]
async fn save_query_result(
    st: State<'_, AppState>,
    name: String,
    result: QueryResult,
    statement: Option<String>,
    indexes: Option<Vec<usize>>,
) -> CmdResult<()> {
    veqsql_core::saved_results::save_with_indexes(&saved_results_path(&st).await?, &name, &result, statement.as_deref(), indexes.as_deref().unwrap_or_default())
        .await
        .map_err(s)
}

#[tauri::command]
async fn saved_result_info(st: State<'_, AppState>, name: String) -> CmdResult<Option<veqsql_core::saved_results::SavedResultInfo>> {
    veqsql_core::saved_results::info(&saved_results_path(&st).await?, &name).await.map_err(s)
}

#[tauri::command]
async fn delete_saved_result(st: State<'_, AppState>, name: String) -> CmdResult<()> {
    veqsql_core::saved_results::delete(&saved_results_path(&st).await?, &name)
        .await
        .map_err(s)
}

#[tauri::command]
async fn format_result_sql(name: String, result: QueryResult) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || veqsql_core::saved_results::export_sql(&name, &result))
        .await
        .map_err(s)?
        .map_err(s)
}

#[tauri::command]
async fn format_result_dml(
    st: State<'_, AppState>,
    id: String,
    statement: String,
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
    selected: Vec<usize>,
    operation: veqsql_core::result_keys::dml::Operation,
) -> CmdResult<String> {
    let slot = st.session_slot(&id).await;
    let mut guard = slot.try_lock().map_err(|_| "同じ接続で別のSQLが実行中です".to_owned())?;
    let session = guard.as_mut().ok_or("未接続です")?;
    veqsql_core::result_keys::dml::format_selection(session, &statement, &columns, &rows, &selected, operation)
        .await
        .map_err(s)
}

#[tauri::command]
async fn list_connections(st: State<'_, AppState>) -> CmdResult<Vec<ConnConfig>> {
    let mut configs = configured_connections(&st).await?;
    configs.push(saved_results_config(&st).await?);
    #[cfg(feature = "pro-macros")]
    {
        if configs.iter().any(|c| c.id == MACRO_HISTORY_ID || c.name.eq_ignore_ascii_case(MACRO_HISTORY_NAME)) {
            return Err("Macro history connection name is reserved".into());
        }
        configs.push(macro_history_config(&st).await?);
    }
    Ok(configs)
}

async fn configured_connections(st: &AppState) -> CmdResult<Vec<ConnConfig>> {
    let p = st.config_path.lock().await.clone();
    let mut configs = load_configs(&p).map_err(s)?;
    if let Some(demo) = &st.demo {
        configs.extend(demo.connections.iter().cloned().map(|mut config| {
            config.password = None;
            config
        }));
    }
    Ok(configs)
}

#[tauri::command]
fn demo_autoconnect_ids(st: State<'_, AppState>) -> Vec<String> {
    st.demo
        .iter()
        .flat_map(|demo| demo.connections.iter().map(|config| config.id.clone()))
        .collect()
}

#[tauri::command]
fn demo_connection_completed(st: State<'_, AppState>, connected: usize) {
    if let Some(demo) = &st.demo {
        let total = demo.connections.len();
        if connected <= total {
            demo_profile::signal(&format!("VEQSQL_DEMO_CONNECTED {connected} {total}"));
        }
    }
}

#[tauri::command]
async fn oracle_odbc_drivers() -> CmdResult<Vec<String>> {
    #[cfg(all(windows, feature = "packaged-odbc-worker"))]
    {
        Ok(vec!["Oracle Managed Provider".into()])
    }
    #[cfg(all(windows, not(feature = "packaged-odbc-worker")))]
    {
        veqsql_core::drivers::oracle_odbc_drivers().map_err(s)
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

#[tauri::command]
async fn choose_connection_file(
    app: tauri::AppHandle,
    kind: String,
    all_files: Option<String>,
) -> CmdResult<Option<String>> {
    if cfg!(target_os = "macos") && matches!(kind.as_str(), "oracle-tns") {
        return Err(MACOS_ODBC_UNAVAILABLE.into());
    }
    let dialog = app.dialog().file();
    let dialog = match kind.as_str() {
        "sqlite" => dialog
            .add_filter("SQLite", &["db", "sqlite", "sqlite3", "db3"])
            .add_filter(file_commands::safe_dialog_label(all_files.as_deref(), "All files"), &["*"]),
        "access" => dialog.add_filter("Access", &["accdb", "mdb"]),
        "oracle-tns" => dialog.add_filter("Oracle Net", &["ora"]),
        _ => return Err("ファイルの種類が不正です".into()),
    };
    dialog
        .blocking_pick_file()
        .map(|file| {
            file.into_path()
                .map(|path| path.to_string_lossy().into_owned())
                .map_err(|_| "ファイルパスを取得できません".to_string())
        })
        .transpose()
}

#[tauri::command]
async fn test_connection(config: ConnConfig, password: Option<String>) -> CmdResult<()> {
    probe_connection(config, password).await
}

#[tauri::command]
fn release_restrictions_enabled() -> bool {
    cfg!(feature = "release-safe")
}

const MACOS_ODBC_UNAVAILABLE: &str = "この版のAccess・Oracle・ODBC接続にはWindows版が必要です";
const MACOS_SQL_SERVER_USER_REQUIRED: &str =
    "macOSでSQL Serverに接続するにはSQL Server認証のユーザー名を入力してください";

fn validate_desktop_connection(config: &ConnConfig) -> veqsql_core::Result<()> {
    if cfg!(target_os = "macos")
        && config.kind == veqsql_core::DbKind::Odbc
        && veqsql_core::direct_db_kind(config).is_none()
    {
        return Err(veqsql_core::Error::Unsupported(
            MACOS_ODBC_UNAVAILABLE.into(),
        ));
    }
    if cfg!(target_os = "macos")
        && config.kind == veqsql_core::DbKind::Mssql
        && config.user.trim().is_empty()
    {
        return Err(veqsql_core::Error::Connect(
            MACOS_SQL_SERVER_USER_REQUIRED.into(),
        ));
    }
    Ok(())
}

#[cfg(all(windows, feature = "release-safe"))]
const RELEASE_ODBC_RESTRICTION: &str =
    "このリリースではAccessとOracleの接続設定に対応しています。汎用ODBC、DSN、未対応の接続属性は利用できません";

#[cfg(all(windows, feature = "release-safe"))]
fn validate_release_connection(config: &ConnConfig) -> veqsql_core::Result<()> {
    #[cfg(feature = "direct-worker")]
    if veqsql_core::direct_db_kind(config).is_some() {
        return Ok(());
    }
    if config.kind == veqsql_core::DbKind::Odbc
        && !veqsql_core::drivers::release_is_supported_access(config)
        && !veqsql_core::drivers::release_is_supported_oracle(config)
    {
        return Err(veqsql_core::Error::Connect(
            RELEASE_ODBC_RESTRICTION.into(),
        ));
    }
    Ok(())
}

async fn open_application_session(config: ConnConfig) -> veqsql_core::Result<Session> {
    validate_desktop_connection(&config)?;
    #[cfg(feature = "direct-worker")]
    if veqsql_core::direct_db_kind(&config).is_some() {
        return Session::open(config).await;
    }
    #[cfg(all(windows, feature = "release-safe"))]
    validate_release_connection(&config)?;
    #[cfg(all(windows, feature = "experimental-odbc-worker"))]
    if veqsql_core::drivers::experimental_is_access(&config)
        || veqsql_core::drivers::experimental_is_oracle(&config)
    {
        #[cfg(feature = "packaged-odbc-worker")]
        {
            let exe = std::env::current_exe().map_err(|_| {
                veqsql_core::Error::Connect("ODBCワーカーの場所を確認できません".into())
            })?;
            return open_packaged_odbc_session(config, &exe).await;
        }
        #[cfg(not(feature = "packaged-odbc-worker"))]
        if let Some(path) = std::env::var_os("SAFESQL_EXPERIMENTAL_ODBC_WORKER").or_else(|| {
            option_env!("SAFESQL_EXPERIMENTAL_ODBC_WORKER_BUILD").map(std::ffi::OsString::from)
        }) {
            return open_experimental_supported_session(config, std::path::Path::new(&path)).await;
        }
    }
    Session::open(config).await
}

#[cfg(all(windows, feature = "packaged-odbc-worker"))]
async fn open_packaged_odbc_session(
    config: ConnConfig,
    exe: &std::path::Path,
) -> veqsql_core::Result<Session> {
    let path = packaged_worker_path(exe)?;
    open_experimental_supported_session(config, &path).await
}

#[cfg(all(windows, feature = "packaged-odbc-worker"))]
fn packaged_worker_path(exe: &std::path::Path) -> veqsql_core::Result<PathBuf> {
    let path = exe
        .parent()
        .ok_or_else(|| veqsql_core::Error::Connect("ODBCワーカーの場所を確認できません".into()))?
        .join("VeqSqlOdbcWorker.exe");
    if !path.is_file() {
        return Err(veqsql_core::Error::Connect(
            "ODBCワーカーが見つかりません。アプリを再インストールしてください".into(),
        ));
    }
    Ok(path)
}

#[cfg(all(windows, feature = "experimental-odbc-worker"))]
async fn open_experimental_supported_session(
    config: ConnConfig,
    path: &std::path::Path,
) -> veqsql_core::Result<Session> {
    if !veqsql_core::drivers::experimental_is_access(&config)
        && !veqsql_core::drivers::experimental_is_oracle(&config)
    {
        return Err(veqsql_core::Error::Config(
            "試作ワーカーはAccessまたはOracle専用です".into(),
        ));
    }
    Session::open_experimental_odbc(config, path).await
}

#[cfg(all(test, windows, feature = "experimental-odbc-worker"))]
async fn open_experimental_access_session(
    config: ConnConfig,
    path: &std::path::Path,
) -> veqsql_core::Result<Session> {
    if !veqsql_core::drivers::experimental_is_access(&config) {
        return Err(veqsql_core::Error::Config(
            "試作ワーカーはAccess専用です".into(),
        ));
    }
    Session::open_experimental_odbc(config, path).await
}

async fn probe_connection(mut config: ConnConfig, password: Option<String>) -> CmdResult<()> {
    validate_desktop_connection(&config).map_err(s)?;
    config.password = password.filter(|value| !value.is_empty());
    // ドライバーの診断には接続情報が含まれる場合があるため、詳細は返さない。
    let mut session = open_application_session(config)
        .await
        .map_err(|error| match error {
            veqsql_core::Error::Connect(message) if matches!(message.as_str(), veqsql_core::config::TLS_CA_ERROR | veqsql_core::config::TLS_VERIFY_ERROR) => message,
            #[cfg(all(windows, feature = "release-safe"))]
            veqsql_core::Error::Connect(message) if message == RELEASE_ODBC_RESTRICTION => message,
            veqsql_core::Error::Connect(message) if message.starts_with("tnsnames.ora:") || message == "ODBCワーカーが見つかりません。アプリを再インストールしてください" || message == "ODBCワーカーの場所を確認できません" || message == "このAccessドライバーではファイルパスにセミコロン、波括弧、前後の空白を使用できません" || message == "このOracleドライバーではパスワードにセミコロン、波括弧、前後の空白を使用できません" || message == "Oracleユーザー名に使用できない文字があります" || message == "Oracle接続先に使用できない文字があります" || message == "パスワードに使用できない文字があります" => message,
            _ => "接続できませんでした。接続先と認証情報を確認してください".to_string(),
        })?;
    let result = session
        .ping()
        .await
        .map_err(|_| "接続後の確認に失敗しました。接続先を確認してください".to_string());
    close_session(&mut session).await?;
    drop_blocking(session).await?;
    result
}

/// パスワードは設定ファイルへ書かず、OSの資格情報ストアに保存する。
#[tauri::command]
async fn save_connection(
    st: State<'_, AppState>,
    config: ConnConfig,
    password: Option<String>,
) -> CmdResult<()> {
    validate_desktop_connection(&config).map_err(s)?;
    save_connection_inner(&st, config, password).await
}

async fn save_connection_inner(
    st: &AppState,
    mut config: ConnConfig,
    password: Option<String>,
) -> CmdResult<()> {
    if config.id == SAVED_RESULTS_ID || config.name.eq_ignore_ascii_case(SAVED_RESULTS_NAME) {
        return Err("VEQSQLは保存した結果に予約された接続名です".into());
    }
    #[cfg(feature = "pro-macros")]
    if config.id == MACRO_HISTORY_ID || config.name.eq_ignore_ascii_case(MACRO_HISTORY_NAME) {
        return Err("Macro history connection name is reserved".into());
    }
    if st.demo.as_ref().is_some_and(|demo| {
        demo.connections.iter().any(|entry| {
            entry.id == config.id || entry.name.eq_ignore_ascii_case(&config.name)
        })
    }) {
        return Err("デモの接続設定はセットアップで管理されます".into());
    }
    // 接続中に設定だけ変わると、画面の接続先や読取専用設定と実際のSessionが食い違う。
    // 処理中の接続は待たずに拒否し、未コミットの変更を捨てる自動切断はしない。
    let slot = st.session_slot(&config.id).await;
    let _session = slot.try_lock().map_err(|_| {
        "接続が使用中です。処理の終了後に切断してから設定を変更してください".to_string()
    })?;
    if _session.is_some() {
        return Err("接続中は設定を変更できません。トランザクションを処理して切断してから再試行してください".into());
    }
    config.password = password.filter(|p| !p.is_empty());
    // 他の接続IDの保存・削除も同じファイルに書き込むため、読み込みから保存まで直列化する。
    let p = st.config_path.lock().await;
    let mut list = load_configs(&p).map_err(s)?;
    match list.iter_mut().find(|c| c.id == config.id) {
        Some(c) => *c = config.clone(),
        None => list.push(config.clone()),
    }
    if config.password.is_none() {
        return save_configs(&p, &list).map_err(s);
    }
    let previous = config.saved_password().map_err(s)?;
    persist_with_credential_rollback(
        || config.save_password().map_err(s),
        || save_configs(&p, &list).map_err(s),
        || {
            config
                .restore_saved_password(previous.as_deref())
                .map_err(s)
        },
    )
}

fn persist_with_credential_rollback(
    update: impl FnOnce() -> CmdResult<()>,
    persist: impl FnOnce() -> CmdResult<()>,
    restore: impl FnOnce() -> CmdResult<()>,
) -> CmdResult<()> {
    update()?;
    match persist() {
        Ok(()) => Ok(()),
        Err(error) => match restore() {
            Ok(()) => Err(error),
            Err(_) => Err("接続設定の保存と資格情報の復元に失敗しました。接続設定と資格情報を確認してください".into()),
        },
    }
}

#[tauri::command]
async fn delete_connection(st: State<'_, AppState>, id: String) -> CmdResult<()> {
    #[cfg(feature = "pro-macros")]
    if id == MACRO_HISTORY_ID { return Err("Macro history connection is managed by VeqSQL".into()); }
    if id == SAVED_RESULTS_ID {
        return Err("VEQSQLはアプリ専用の接続です".into());
    }
    if st.demo.as_ref().is_some_and(|demo| demo.connections.iter().any(|entry| entry.id == id)) {
        return Err("デモの接続設定はセットアップで管理されます".into());
    }
    let slot = st.session_slot(&id).await;
    let mut session = slot.lock().await;
    if let Some(connection) = session.as_mut() {
        close_session(connection).await?;
    }
    if let Some(connection) = session.take() {
        drop_blocking(connection).await?;
    }
    let p = st.config_path.lock().await;
    let mut list = load_configs(&p).map_err(s)?;
    let removed = list.iter().find(|c| c.id == id).cloned();
    list.retain(|c| c.id != id);
    let result = if let Some(c) = removed {
        let previous = c.saved_password().map_err(s)?;
        persist_with_credential_rollback(
            || c.restore_saved_password(None).map_err(s),
            || save_configs(&p, &list).map_err(s),
            || c.restore_saved_password(previous.as_deref()).map_err(s),
        )
    } else {
        save_configs(&p, &list).map_err(s)
    };
    drop(session);
    result
}

// ---------- 接続 ----------

#[tauri::command]
async fn connect(st: State<'_, AppState>, id: String) -> CmdResult<veqsql_core::config::TlsState> {
    let slot = st.session_slot(&id).await;
    let mut session = slot.lock().await;
    if let Some(session) = session.as_ref() {
        return Ok(session.tls_state());
    }
    let cfg = if id == SAVED_RESULTS_ID {
        let cfg = saved_results_config(&st).await?;
        let path = Path::new(&cfg.database);
        if !path.is_file() {
            veqsql_core::saved_results::initialize(path).await.map_err(s)?;
        }
        cfg
    } else if cfg!(feature = "pro-macros") && id == "__veqsql_macro_history" {
        #[cfg(feature = "pro-macros")]
        {
            let cfg = macro_history_config(&st).await?;
            veqsql_core::macro_history::initialize(Path::new(&cfg.database)).await?;
            cfg
        }
        #[cfg(not(feature = "pro-macros"))]
        { return Err("Macro history is unavailable".into()); }
    } else if let Some(config) = st.demo.as_ref().and_then(|demo| demo.connections.iter().find(|entry| entry.id == id)) {
        config.clone()
    } else {
        let p = st.config_path.lock().await.clone();
        load_configs(&p)
            .map_err(s)?
            .into_iter()
            .find(|c| c.id == id)
            .ok_or("接続設定が見つかりません")?
    };
    let sess = open_application_session(cfg).await.map_err(s)?;
    let tls_state = sess.tls_state();
    *session = Some(sess);
    Ok(tls_state)
}

#[tauri::command]
async fn disconnect(st: State<'_, AppState>, id: String, only_if_idle: Option<bool>) -> CmdResult<()> {
    disconnect_inner(&st, &id, only_if_idle.unwrap_or(false)).await
}

async fn disconnect_inner(st: &AppState, id: &str, only_if_idle: bool) -> CmdResult<()> {
    // Session を drop すると接続が閉じる。未コミットの変更は破棄される（UI側で事前確認する）。
    let slot = st.session_slot(id).await;
    let mut session = if only_if_idle {
        slot.try_lock().map_err(|_| {
            "接続が使用中です。処理の終了後に切断してから設定を変更してください".to_string()
        })?
    } else {
        slot.lock().await
    };
    if let Some(connection) = session.as_mut() {
        if only_if_idle && (connection.in_transaction() || connection.transaction_state_uncertain()) {
            return Err("接続中は設定を変更できません。トランザクションを処理して切断してから再試行してください".into());
        }
        close_session(connection).await?;
    }
    if let Some(connection) = session.take() {
        drop_blocking(connection).await?;
    }
    drop(session);
    Ok(())
}

// ---------- SQL ----------

/// SQL中の接続名を保存済み設定に照合する。資格情報や接続文字列は返さない。
fn ensure_federation_available() -> CmdResult<()> {
    Ok(())
}

#[tauri::command]
async fn resolve_federated_sources(st: State<'_, AppState>, id: String, sql: String) -> CmdResult<Vec<String>> {
    ensure_federation_available()?;
    let mut configs = configured_connections(&st).await?;
    configs.retain(|c| !c.name.eq_ignore_ascii_case(SAVED_RESULTS_NAME));
    configs.push(saved_results_config(&st).await?);
    #[cfg(feature = "pro-macros")]
    configs.push(macro_history_config(&st).await?);
    let selected = configs.iter().find(|config| config.id == id).ok_or("接続設定が見つかりません")?;
    if !veqsql_core::federated_names::uses_registered_connection(&sql, selected, &configs) {
        return Ok(Vec::new());
    }
    resolve_federated_source_ids(&sql, &configs)
}

fn resolve_federated_source_ids(sql: &str, configs: &[ConnConfig]) -> CmdResult<Vec<String>> {
    let sources = veqsql_core::federated_dml::discover_sources(sql).map_err(s)?;
    let mut ids = Vec::new();
    let mut identities = HashMap::new();
    for source in sources {
        let mut matches = configs
            .iter()
            .filter(|config| config.name.eq_ignore_ascii_case(&source.connection));
        let config = matches
            .next()
            .ok_or_else(|| format!("接続が見つかりません: {}", source.connection))?;
        if matches.next().is_some() {
            return Err(format!(
                "同じ名前の接続が複数あります: {}",
                source.connection
            ));
        }
        if config.id.is_empty() {
            return Err("接続の識別情報が不正です".into());
        }
        if let Some(previous) = identities.insert(&config.id, &config.name) {
            if !previous.eq_ignore_ascii_case(&config.name) {
                return Err("異なる接続に同じ識別情報が使われています".into());
            }
        }
        if !ids.contains(&config.id) {
            ids.push(config.id.clone());
        }
    }
    if ids.len() > 10 {
        return Err("複数DB結合で指定できる接続は10件までです".into());
    }
    Ok(ids)
}

/// 画面統合前の結合実行境界。呼出元はSQL中の接続名に対応する接続IDを指定する。
#[tauri::command]
async fn run_federated_sql(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
    source_ids: Vec<String>,
    sql: String,
    params: Vec<Param>,
) -> CmdResult<FederatedOutcome> {
    ensure_federation_available()?;
    if veqsql_core::federated_dml::plan(&sql)
        .map_err(s)?
        .is_some()
    {
        return Err("更新SQLはプレビューで対象と件数を確認してから実行してください".into());
    }
    run_federated_inner(st.inner(), id, execution_id, source_ids, sql, params).await
}

#[tauri::command]
async fn prepare_federated_sql(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
    source_ids: Vec<String>,
    sql: String,
    params: Vec<Param>,
) -> CmdResult<FederatedOutcome> {
    run_federated_inner_mode(
        st.inner(),
        id,
        execution_id,
        source_ids,
        sql,
        params,
        FederatedAction::Preview,
    )
    .await
}
#[tauri::command]
async fn discard_federated_plan(st: State<'_, AppState>, token: String) -> CmdResult<()> {
    st.pending_federated.lock().await.remove(&token);
    Ok(())
}
#[tauri::command]
async fn apply_federated_plan(
    st: State<'_, AppState>,
    id: String,
    token: String,
    expected_rows: usize,
    execution_id: String,
) -> CmdResult<FederatedOutcome> {
    apply_federated_plan_inner(st.inner(), id, token, expected_rows, execution_id)
        .await
        .map_err(|error| format!("反映前に中止: {error}"))
}
async fn apply_federated_plan_inner(
    st: &AppState,
    id: String,
    token: String,
    expected_rows: usize,
    execution_id: String,
) -> CmdResult<FederatedOutcome> {
    let pending = st
        .pending_federated
        .lock()
        .await
        .remove(&token)
        .ok_or("プレビューが無効です。再確認してください")?;
    if pending.created.elapsed() >= Duration::from_secs(300)
        || pending.id != id
        || pending.prepared.request.result.rows.len() != expected_rows
    {
        return Err(
            "反映先・確認件数が一致しないかプレビューの有効期限が切れました。再確認してください"
                .into(),
        );
    }
    run_federated_inner_mode(
        st,
        id,
        execution_id,
        pending.source_ids,
        pending.sql,
        vec![],
        FederatedAction::Apply(pending.prepared, pending.configs),
    )
    .await
}

async fn run_federated_inner(
    st: &AppState,
    id: String,
    execution_id: String,
    source_ids: Vec<String>,
    sql: String,
    params: Vec<Param>,
) -> CmdResult<FederatedOutcome> {
    run_federated_inner_mode(
        st,
        id,
        execution_id,
        source_ids,
        sql,
        params,
        FederatedAction::Execute,
    )
    .await
}
async fn run_federated_inner_mode(
    st: &AppState,
    id: String,
    execution_id: String,
    source_ids: Vec<String>,
    sql: String,
    params: Vec<Param>,
    action: FederatedAction,
) -> CmdResult<FederatedOutcome> {
    let sources = veqsql_core::federated_dml::discover_sources(&sql).map_err(s)?;
    if source_ids.is_empty() || source_ids.len() > 10 || !source_ids.contains(&id) {
        return Err("結合する接続の指定が不正です".into());
    }
    let mut unique = HashSet::new();
    if source_ids
        .iter()
        .any(|source| source.is_empty() || !unique.insert(source))
    {
        return Err("結合する接続が重複しています".into());
    }
    let mut slots = Vec::with_capacity(source_ids.len());
    for source in &source_ids {
        slots.push(st.session_slot(source).await);
    }
    let mut guards = Vec::with_capacity(slots.len());
    for slot in &slots {
        guards.push(try_sql_session(slot)?);
    }
    let mut sessions = Vec::with_capacity(guards.len());
    for (source_id, guard) in source_ids.iter().zip(guards.iter_mut()) {
        let session = guard.as_mut().ok_or("結合する接続が未接続です")?;
        if session.config.id != *source_id {
            return Err("接続の識別情報が一致しません".into());
        }
        if session.transaction_state_uncertain() {
            return Err("接続状態が不明のため結合できません".into());
        }
        sessions.push(session);
    }
    let mut names = HashSet::new();
    if sessions
        .iter()
        .any(|session| !names.insert(session.config.name.to_ascii_lowercase()))
    {
        return Err("同じ名前の接続が複数あるため結合できません".into());
    }
    if sources
        .iter()
        .any(|source| !names.contains(&source.connection.to_ascii_lowercase()))
    {
        return Err("SQLで参照する接続が指定されていません".into());
    }
    if sessions.iter().any(|session| {
        !sources
            .iter()
            .any(|source| source.connection.eq_ignore_ascii_case(&session.config.name))
    }) {
        return Err("SQLで参照しない接続が指定されています".into());
    }
    #[cfg(feature = "experimental-odbc-worker")]
    let cancellable = sessions.iter().all(|session| {
        session.config.kind == veqsql_core::DbKind::Sqlite
            || session.experimental_terminator().is_some()
    });
    #[cfg(not(feature = "experimental-odbc-worker"))]
    let cancellable = sessions
        .iter()
        .all(|session| session.config.kind == veqsql_core::DbKind::Sqlite);
    let mutation = veqsql_core::federated_dml::plan(&sql).map_err(s)?;
    let target_index = mutation
        .as_ref()
        .map(|plan| {
            sessions
                .iter()
                .position(|session| {
                    session
                        .config
                        .name
                        .eq_ignore_ascii_case(&plan.target.connection)
                })
                .ok_or("Mutation target is not connected")
        })
        .transpose()?;
    if let Some(target) = target_index {
        if sessions[target].config.id != id {
            return Err(format!("更新先の接続「{}」を選択して実行してください。コミット・ロールバックは更新先の接続で行います。",sessions[target].config.name));
        }
    }
    let configs = sessions
        .iter()
        .map(|session| session_fingerprint(session))
        .collect::<CmdResult<Vec<_>>>()?;
    if let FederatedAction::Apply(_, expected) = &action {
        if *expected != configs {
            return Err(
                "プレビュー後に接続が変更または再接続されました。再確認してください".into(),
            );
        }
    }
    let cancellation = Arc::new(AtomicBool::new(false));
    let driver_cancel = if let Some(target) = target_index {
        if sessions[target].config.kind == veqsql_core::DbKind::Mssql { None }
        else { sessions[target].cancellation_flag() }
    } else {
        cancellable.then(|| cancellation.clone())
    };
    let progress = st
        .register_execution(
            &id,
            execution_id.clone(),
            driver_cancel.clone(),
            cancellation.clone(),
        )
        .await;
    st.attach_execution_kinds(
        &id,
        &execution_id,
        vec![match mutation.as_ref().map(|p| p.operation) {
            Some(veqsql_core::result_apply::Operation::Insert) => "INSERT",
            Some(veqsql_core::result_apply::Operation::Update) => "UPDATE",
            Some(veqsql_core::result_apply::Operation::Delete) => "DELETE",
            None => "SELECT",
        }],
    )
    .await;
    let stage = Arc::new(AtomicUsize::new(0));
    st.attach_federated_stage(&id, &execution_id, stage.clone())
        .await;
    let activity = Arc::new(veqsql_core::federated::FederatedActivity::default());
    let postgres_requested_index = Arc::new(AtomicUsize::new(0));
    st.attach_federated_postgres(
        &id,
        &execution_id,
        FederatedPostgres {
            activity: activity.clone(),
            sources: sessions
                .iter()
                .map(|session| session.postgres_cancellation().map(Arc::new))
                .collect(),
            requested_index: postgres_requested_index.clone(),
        },
    )
    .await;
    #[cfg(feature = "experimental-odbc-worker")]
    let forced_index = Arc::new(AtomicUsize::new(0));
    #[cfg(feature = "experimental-odbc-worker")]
    st.attach_federated_force(
        &id,
        &execution_id,
        FederatedForce {
            activity: activity.clone(),
            workers: source_ids
                .iter()
                .zip(sessions.iter())
                .map(|(id, session)| (id.clone(), session.experimental_terminator()))
                .collect(),
            forced_index: forced_index.clone(),
        },
    )
    .await;
    progress.store(1, Ordering::Release);
    let mut prepared_preview = None;
    let result = match action {
        FederatedAction::Preview if mutation.is_some() => veqsql_core::federated_dml::prepare(
            &sql,
            &params,
            &mut sessions,
            cancellation.clone(),
            100_000,
            64 * 1024 * 1024,
            veqsql_core::types::DEFAULT_MAX_ROWS,
            Some(stage),
            Some(activity),
        )
        .await
        .map(|prepared| {
            prepared_preview = Some(prepared);
            QueryResult::default()
        }),
        FederatedAction::Apply(prepared, _) => {
            let index = target_index.ok_or("更新先を確認できません")?;
            stage.store(4, Ordering::Release);
            veqsql_core::federated_dml::apply_prepared_with_activity(
                sessions[index],
                prepared,
                cancellation.clone(),
                activity,
                index,
            )
            .await
        }
        _ => {
            veqsql_core::federated_dml::execute(
                &sql,
                &params,
                &mut sessions,
                cancellation.clone(),
                100_000,
                64 * 1024 * 1024,
                veqsql_core::types::DEFAULT_MAX_ROWS,
                Some(stage),
                Some(activity),
            )
            .await
        }
    };
    let (requested, _) = st
        .finish_execution(&id, &driver_cancel, &cancellation)
        .await;
    let postgres_index = postgres_requested_index.load(Ordering::Acquire);
    if let Some(index) = postgres_index.checked_sub(1) {
        if let Some(session) = sessions.get_mut(index) {
            session.mark_postgres_cancellation_uncertain();
        }
    }
    #[cfg(feature = "experimental-odbc-worker")]
    if let Some(index) = forced_index.load(Ordering::Acquire).checked_sub(1) {
        if let Some(session) = sessions.get_mut(index) {
            session.mark_experimental_termination_uncertain();
        }
    }
    let connections = source_ids
        .iter()
        .zip(sessions.iter())
        .map(|(id, session)| FederatedConnectionState {
            id: id.clone(),
            in_transaction: session.in_transaction(),
            transaction_state_uncertain: session.transaction_state_uncertain(),
        })
        .collect();
    if let Some(prepared) = prepared_preview.filter(|_| !requested) {
        let bytes = prepared.request.result.estimated_bytes().saturating_add(
            prepared
                .before
                .as_ref()
                .map_or(0, |before| before.estimated_bytes()),
        );
        if bytes > 32 * 1024 * 1024 {
            return Ok(rejected_federated_preview(
                "プレビューの保持容量を超えました。対象を絞り込んでください",
                sql,
                connections,
            ));
        }
        let token = format!(
            "federated-{}",
            st.next_federated
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| "プレビューIDを作成できません")?
        );
        let preview = FederatedPreview {
            token: token.clone(),
            target_id: prepared.request.target_id.clone(),
            target_name: prepared.target_connection.clone(),
            table: prepared
                .request
                .namespace
                .iter()
                .chain(std::iter::once(&prepared.request.table))
                .cloned()
                .collect::<Vec<_>>()
                .join("."),
            operation: prepared.request.operation,
            rows: prepared.request.result.rows.len(),
            before: prepared
                .before
                .as_ref()
                .map(|before| preview_sample(before, &prepared.request.result.columns)),
            after: preview_sample(&prepared.request.result, &[]),
        };
        let mut pending = st.pending_federated.lock().await;
        pending.retain(|_, p| p.created.elapsed() < Duration::from_secs(300));
        if pending.len() >= 2 {
            return Ok(rejected_federated_preview(
                "更新確認画面が多すぎます。不要な画面を閉じてください",
                sql,
                connections,
            ));
        }
        pending.insert(
            token,
            PendingFederated {
                prepared,
                id,
                source_ids,
                configs,
                sql,
                created: Instant::now(),
            },
        );
        return Ok(FederatedOutcome {
            preview: Some(preview),
            outcomes: vec![],
            connections,
            cancel_requested: false,
            cancel_after_statement: false,
            transfer_id: None,
        });
    }
    let mut outcomes = vec![match result {
        Ok(result) if !requested => StmtOutcome::Ok {
            result,
            statement: sql,
        },
        Ok(_) => StmtOutcome::Err {
            message: "停止要求により結合結果を破棄しました".into(),
            statement: sql,
            cancelled: true,
        },
        Err(error) => StmtOutcome::Err {
            cancelled: matches!(error, veqsql_core::Error::Cancelled),
            message: error.to_string(),
            statement: sql,
        },
    }];
    let transfer_id = st.stage_transfer(&mut outcomes).await;
    Ok(FederatedOutcome {
        preview: None,
        outcomes,
        connections,
        cancel_requested: requested,
        cancel_after_statement: requested && !cancellable && postgres_index == 0,
        transfer_id,
    })
}

#[derive(Serialize)]
struct ApplyPreview {
    token: String,
    target_name: String,
    rows: usize,
    sql: String,
}

#[tauri::command]
async fn prepare_result_apply(
    st: State<'_, AppState>,
    request: veqsql_core::result_apply::Request,
) -> CmdResult<ApplyPreview> {
    prepare_result_apply_inner(st.inner(), request).await
}
async fn prepare_result_apply_inner(
    st: &AppState,
    request: veqsql_core::result_apply::Request,
) -> CmdResult<ApplyPreview> {
    veqsql_core::result_apply::validate(&request).map_err(s)?;
    let slot = st.session_slot(&request.target_id).await;
    let mut guard = try_sql_session(&slot)?;
    let session = guard.as_mut().ok_or("接続されていません")?;
    if session.config.read_only {
        return Err("読み取り専用接続には反映できません".into());
    }
    if session.in_transaction() || session.transaction_state_uncertain() {
        return Err("反映先の状態が変わりました。接続とトランザクションを確認してください".into());
    }
    let sql = veqsql_core::result_apply::prepared_statement(session, &request)
        .await
        .map_err(s)?;
    let config = session_fingerprint(session)?;
    let name = session.config.name.clone();
    drop(guard);
    let number = st
        .next_apply
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| "反映IDを作成できません")?;
    let token = format!("apply-{number}");
    let rows = request.result.rows.len();
    let mut plans = st.pending_applies.lock().await;
    plans.retain(|_, p| p.created.elapsed() < Duration::from_secs(300));
    if plans.len() >= 4 {
        return Err("反映プレビューが多すぎます。不要な確認画面を閉じてください".into());
    }
    plans.insert(
        token.clone(),
        PendingApply {
            request,
            sql: sql.clone(),
            config,
            created: Instant::now(),
        },
    );
    Ok(ApplyPreview {
        token,
        target_name: name,
        rows,
        sql,
    })
}

#[tauri::command]
async fn discard_result_apply(st: State<'_, AppState>, token: String) -> CmdResult<()> {
    st.pending_applies.lock().await.remove(&token);
    Ok(())
}

#[tauri::command]
async fn apply_result_plan(
    st: State<'_, AppState>,
    token: String,
    expected_rows: usize,
    execution_id: String,
) -> CmdResult<ScriptOutcome> {
    apply_result_plan_approved_inner(st.inner(), token, expected_rows, execution_id)
        .await
        .map_err(|error| format!("反映前に中止: {error}"))
}
async fn apply_result_plan_approved_inner(
    st: &AppState,
    token: String,
    expected_rows: usize,
    execution_id: String,
) -> CmdResult<ScriptOutcome> {
    {
        let mut pending = st.pending_applies.lock().await;
        if pending.get(&token).map(|p| p.request.result.rows.len()) != Some(expected_rows) {
            pending.remove(&token);
            return Err("確認した入力件数が一致しません。プレビューをやり直してください".into());
        }
    }
    apply_result_plan_inner(st, token, execution_id).await
}
async fn apply_result_plan_inner(
    st: &AppState,
    token: String,
    execution_id: String,
) -> CmdResult<ScriptOutcome> {
    let plan = st
        .pending_applies
        .lock()
        .await
        .remove(&token)
        .ok_or("反映プランが見つかりません。再度プレビューしてください")?;
    if plan.created.elapsed() >= Duration::from_secs(300) {
        return Err("反映プランの期限が切れたか、結果を確認できません".into());
    }
    let id = plan.request.target_id.clone();
    let slot = st.session_slot(&id).await;
    let mut guard = try_sql_session(&slot)?;
    let session = guard.as_mut().ok_or("接続されていません")?;
    if session_fingerprint(session)? != plan.config {
        return Err("反映先の状態が変わりました。接続とトランザクションを確認してください".into());
    }
    let cancellation = session.script_stop_flag();
    let driver = session.cancellation_flag();
    st.register_execution(
        &id,
        execution_id.clone(),
        driver.clone(),
        cancellation.clone(),
    )
    .await;
    let kind = match plan.request.operation {
        veqsql_core::result_apply::Operation::Insert => "INSERT",
        veqsql_core::result_apply::Operation::Update => "UPDATE",
        veqsql_core::result_apply::Operation::Delete => "DELETE",
    };
    st.attach_execution_kinds(&id, &execution_id, vec![kind])
        .await;
    st.attach_postgres_cancellation(&id, &execution_id, session.postgres_cancellation())
        .await;
    #[cfg(feature = "experimental-odbc-worker")]
    st.attach_terminator(&id, &execution_id, session.experimental_terminator())
        .await;
    let started = Instant::now();
    let mut result = veqsql_core::result_apply::apply_checked(
        session,
        &plan.request,
        Some(&plan.sql),
        cancellation.clone(),
    )
    .await;
    let (requested, forced) = st.finish_execution(&id, &driver, &cancellation).await;
    if requested && result.is_ok() {
        result = match session.rollback().await {
            Ok(()) => Err(veqsql_core::Error::Sql(
                "停止要求のためロールバックしました".into(),
            )),
            Err(_) => Err(veqsql_core::Error::Transaction(
                "停止後のロールバックを確認できません。接続とDBの内容を確認してください".into(),
            )),
        };
    }
    let sql = plan.sql;
    let outcome = match result {
        Ok(mut result) => {
            result.elapsed_ms = started.elapsed().as_millis();
            StmtOutcome::Ok {
                result,
                statement: sql,
            }
        }
        Err(error) => StmtOutcome::Err {
            message: error.to_string(),
            statement: sql,
            cancelled: requested,
        },
    };
    let mut outcomes = vec![outcome];
    if requested && session.config.kind == veqsql_core::DbKind::Postgres {
        mark_postgres_cancel_outcome(session, &mut outcomes);
    }
    #[cfg(feature = "experimental-odbc-worker")]
    if forced {
        mark_forced_outcome(session, &mut outcomes);
    }
    #[cfg(not(feature = "experimental-odbc-worker"))]
    let _ = forced;
    Ok(ScriptOutcome {
        outcomes,
        automatic_comparisons: Vec::new(),
        comparison_session: None,
        comparison_token: None,
        in_transaction: session.in_transaction(),
        transaction_state_uncertain: session.transaction_state_uncertain(),
        cancel_requested: requested,
        cancel_after_statement: requested && driver.is_none(),
        transfer_id: None,
    })
}

#[tauri::command]
async fn run_sql(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
    sql: String,
    params: Vec<Param>,
    review_channel: tauri::ipc::Channel<serde_json::Value>,
    review_limit: Option<serde_json::Value>,
    reject_unverified: Option<bool>,
    automatic_writes: Option<bool>,
    production_review: Option<bool>,
    tab_kind: Option<String>,
) -> CmdResult<ScriptOutcome> {
    check_sql_tab_kind(tab_kind.as_deref())?;
    run_sql_inner_with_review(st.inner(), id, execution_id, sql, params, None,
        Some((review_channel, veqsql_core::write_review::ReviewLimit::from_saved(review_limit.as_ref()), reject_unverified.unwrap_or(false), production_review.unwrap_or(false))), automatic_writes.unwrap_or(false)).await
}

fn check_sql_tab_kind(kind: Option<&str>) -> CmdResult<()> {
    match kind {
        Some("sql") => Ok(()),
        _ => Err("マクロタブからSQLを実行できません".into()),
    }
}

#[tauri::command]
async fn run_comparison_selects(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
    statements: Vec<String>,
    params: Vec<Param>,
) -> CmdResult<ScriptOutcome> {
    if statements.is_empty() {
        return Err("比較できるSELECTがありません".into());
    }
    let comparison = if cfg!(feature = "release-safe") {
        ComparisonReplay::LocalAccess(statements)
    } else {
        ComparisonReplay::Legacy(statements)
    };
    run_sql_inner_mode(
        st.inner(),
        id,
        execution_id,
        String::new(),
        params,
        Some(comparison),
    )
    .await
}

#[cfg(test)]
async fn run_sql_inner(
    st: &AppState,
    id: String,
    execution_id: String,
    sql: String,
    params: Vec<Param>,
) -> CmdResult<ScriptOutcome> {
    run_sql_inner_mode(st, id, execution_id, sql, params, None).await
}

enum ComparisonReplay {
    LocalAccess(Vec<String>),
    Legacy(Vec<String>),
}

async fn run_sql_inner_mode(
    st: &AppState,
    id: String,
    execution_id: String,
    sql: String,
    params: Vec<Param>,
    comparison: Option<ComparisonReplay>,
) -> CmdResult<ScriptOutcome> {
    run_sql_inner_with_review(st, id, execution_id, sql, params, comparison, None, false).await
}

async fn run_sql_inner_with_review(
    st: &AppState,
    id: String,
    execution_id: String,
    mut sql: String,
    params: Vec<Param>,
    comparison: Option<ComparisonReplay>,
    review_channel: Option<(tauri::ipc::Channel<serde_json::Value>, veqsql_core::write_review::ReviewLimit, bool, bool)>,
    automatic_writes: bool,
) -> CmdResult<ScriptOutcome> {
    if automatic_writes && (review_channel.is_none() || comparison.is_some()) {
        return Err("自動比較には更新前の確認が必要です".into());
    }
    let slot = st.session_slot(&id).await;
    let mut guard = try_sql_session(&slot)?;
    let sess = guard.as_mut().ok_or("未接続です")?;
    sess.settle_acknowledged_comparison().await.map_err(s)?;
    if let Some(comparison) = comparison {
        let mut validated = Vec::new();
        match comparison {
            ComparisonReplay::LocalAccess(input) => {
                for statement in input {
                    validated.push(veqsql_core::result_keys::dml::comparison_access_select(sess, &statement).await.map_err(s)?);
                }
            }
            ComparisonReplay::Legacy(input) => {
                for statement in input {
                    validated.push(sess.comparison_select(&statement).map_err(s)?);
                }
            }
        }
        sql = validated.join("\n;\n");
        if sess.split_script(&sql).len() != validated.len() {
            return Err("SELECTの区切りを確認できません".into());
        }
    }
    let statements = sess.split_script(&sql);
    let statement_count = statements.len();
    let kinds:Vec<_>=statements.iter().map(|statement|sess.progress_statement_kind(statement)).collect();
    let checkpoint_eligible=automatic_writes && matches!(sess.config.kind,veqsql_core::DbKind::Sqlite|veqsql_core::DbKind::Postgres) && !sess.config.read_only
        && kinds.iter().any(|kind|matches!(*kind,"INSERT"|"UPDATE"|"DELETE"))
        && kinds.iter().all(|kind|matches!(*kind,"SELECT"|"INSERT"|"UPDATE"|"DELETE"));
    if checkpoint_eligible { sess.prepare_delivery_checkpoint().await.map_err(s)?; }
    let cancel = sess.cancellation_flag();
    let postgres_cancel = sess.postgres_cancellation();
    let postgres_can_cancel = postgres_cancel.is_some();
    let mysql_cancel = sess.mysql_cancellation();
    let mysql_can_cancel = mysql_cancel.is_some();
    let script_stop = sess.script_stop_flag();
    let progress = st
        .register_execution(
            &id,
            execution_id.clone(),
            cancel.clone(),
            script_stop.clone(),
        )
        .await;
    st.attach_execution_kinds(
        &id,
        &execution_id,
        statements
            .iter()
            .map(|statement| sess.progress_statement_kind(statement))
            .collect(),
    )
    .await;
    st.attach_postgres_cancellation(&id, &execution_id, postgres_cancel)
        .await;
    st.attach_mysql_cancellation(&id, &execution_id, mysql_cancel).await;
    #[cfg(feature = "experimental-odbc-worker")]
    st.attach_terminator(&id, &execution_id, sess.experimental_terminator())
        .await;
    let review_expired = Arc::new(AtomicBool::new(false));
    let mut pending_comparisons = Vec::new();
    let results = if let Some((channel, limit, reject_unverified, production_review)) = review_channel {
        let mut review = |preview: veqsql_core::write_review::Preview| {
            let channel = channel.clone();
            let id = id.clone();
            let execution_id = execution_id.clone();
            let script_stop = script_stop.clone();
            let progress = progress.clone();
            let reviews = st.native_reviews.clone();
            let expired = review_expired.clone();
            let token = st.next_native_review.fetch_add(1, Ordering::Relaxed).to_string();
            let task = async move {
                let (answer, mut receiver) = tauri::async_runtime::channel(1);
                let Some(confirmation) = preview.rows.map(|rows| rows.to_string())
                    .or_else(|| preview.unverified.then(|| "RUN".to_owned()))
                    .or_else(|| preview.object_names.clone()) else { return false; };
                reviews.lock().await.insert(token.clone(), NativeReview {
                    id, execution_id, confirmation: confirmation.clone(), answer,
                });
                let sent = channel.send(serde_json::json!({
                    "token": token, "target_name": preview.target_name,
                    "table": preview.table, "operation": preview.operation,
                    "rows": preview.rows, "before": preview_sample(&preview.before, &preview.after.columns),
                    "object_names": preview.object_names,
                    "unverified": preview.unverified,
                    "comparison_reason": preview.comparison_reason,
                    "confirmation": confirmation,
                    "after": preview_sample(&preview.after, &[]),
                    "native": true, "unlimited": limit.unlimited() && preview.rows.is_some(),
                    "statement_index": progress.load(Ordering::Acquire),
                    "statement_count": statement_count,
                })).is_ok();
                let mut confirmed = false;
                if sent {
                    let deadline = Instant::now() + Duration::from_secs(120);
                    while !script_stop.load(Ordering::Acquire) {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if remaining.is_zero() {
                            expired.store(true, Ordering::Release);
                            break;
                        }
                        if let Ok(answer) = tokio::time::timeout(remaining.min(Duration::from_millis(200)), receiver.recv()).await {
                            if Instant::now() >= deadline {
                                expired.store(true, Ordering::Release);
                                break;
                            }
                            confirmed = answer.unwrap_or(false);
                            break;
                        }
                    }
                }
                reviews.lock().await.remove(&token);
                confirmed
            };
            Box::pin(task) as std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send>>
        };
        if automatic_writes {
            use veqsql_core::write_review::AutomaticWriteResult;
            sess.run_script_with_automatic_write_comparison(&sql, &params, Some(progress.clone()), limit, reject_unverified, &mut review).await
                .into_iter().map(|outcome| match outcome.result {
                    Ok(AutomaticWriteResult::Normal(result) | AutomaticWriteResult::Uncompared(result)) => Ok(result),
                    Ok(AutomaticWriteResult::Compared(mut compared)) => {
                        let result=std::mem::take(&mut compared.result);
                        pending_comparisons.push((outcome.statement, compared));
                        Ok(result)
                    },
                    Err(error) => Err(error),
                }).collect()
        } else {
            sess.run_script_with_production_review(&sql, &params, Some(progress.clone()), limit, reject_unverified, production_review, &mut review).await
        }
    } else {
        sess.run_script_with_auto_transaction(&sql, &params, Some(progress)).await
    };
    let mut outcomes: Vec<StmtOutcome> = results
        .into_iter()
        .enumerate()
        .map(|(i, r)| match r {
            Ok(result) => StmtOutcome::Ok {
                result,
                statement: statements.get(i).cloned().unwrap_or_default(),
            },
            Err(e) => StmtOutcome::Err {
                cancelled: matches!(e, veqsql_core::Error::Cancelled),
                message: if matches!(e, veqsql_core::Error::Cancelled) && review_expired.load(Ordering::Acquire) {
                    "更新前確認の待ち時間が120秒を超えたため、このSQLと後続SQLを中止しました。".into()
                } else if cancel.is_none() && matches!(e, veqsql_core::Error::Cancelled) {
                    "停止要求により、このSQLと後続SQLは実行されませんでした".into()
                } else {
                    e.to_string()
                },
                statement: statements.get(i).cloned().unwrap_or_default(),
            },
        })
        .collect();
    let (requested, forced) = st.finish_execution(&id, &cancel, &script_stop).await;
    if requested && postgres_can_cancel {
        mark_postgres_cancel_outcome(sess, &mut outcomes);
    }
    if requested && mysql_can_cancel {
        mark_mysql_cancel_outcome(sess, &mut outcomes);
    }
    if requested && sess.config.kind == veqsql_core::DbKind::Mssql
        && matches!(outcomes.last(), Some(StmtOutcome::Ok { .. })) {
        sess.mark_inflight_cancellation_uncertain().await;
        if let Some(StmtOutcome::Ok { statement, .. }) = outcomes.pop() {
            outcomes.push(StmtOutcome::Err { message: veqsql_core::Error::CancellationOutcomeUnknown.to_string(), statement, cancelled: false });
        }
    }
    #[cfg(feature = "experimental-odbc-worker")]
    if forced {
        mark_forced_outcome(sess, &mut outcomes);
    }
    #[cfg(not(feature = "experimental-odbc-worker"))]
    let _ = forced;
    let mut outcomes = expand_result_sets(outcomes);
    let failed=requested || sess.transaction_state_uncertain() || outcomes.iter().any(|outcome| matches!(outcome, StmtOutcome::Err { .. }));
    if checkpoint_eligible && (failed || pending_comparisons.is_empty()) {
        sess.finish_delivery_checkpoint(failed).await.map_err(s)?;
    }
    // A later error, cancellation or uncertain transaction may invalidate an
    // earlier snapshot. Never present it as a confirmed pending comparison.
    if requested || sess.transaction_state_uncertain() || !sess.in_transaction()
        || outcomes.iter().any(|outcome| matches!(outcome, StmtOutcome::Err { .. })) {
        if !checkpoint_eligible && !pending_comparisons.is_empty() && sess.in_transaction() {
            sess.require_rollback_after_failed_comparison().map_err(s)?;
        }
        pending_comparisons.clear();
    }
    let automatic_comparisons = append_automatic_comparisons(&mut outcomes, pending_comparisons);
    let comparison_session=(!automatic_comparisons.is_empty()).then(||sess.instance_id().to_string());
    let comparison_token=if automatic_comparisons.is_empty() {None} else {Some(sess.hold_for_comparison_delivery().map_err(s)?.to_string())};
    let transfer_id = st.stage_transfer(&mut outcomes).await;
    Ok(ScriptOutcome {
        outcomes,
        automatic_comparisons,
        comparison_session,
        comparison_token,
        in_transaction: sess.in_transaction(),
        transaction_state_uncertain: sess.transaction_state_uncertain(),
        cancel_requested: requested,
        cancel_after_statement: requested && cancel.is_none() && !postgres_can_cancel && !mysql_can_cancel,
        transfer_id,
    })
}

#[tauri::command]
async fn cancel_sql(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
) -> CmdResult<&'static str> {
    st.request_cancel(&id, &execution_id).await
}

#[tauri::command]
async fn sql_execution_progress(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
) -> CmdResult<Option<SqlProgress>> {
    Ok(st.execution_progress(&id, &execution_id).await)
}

/// 試作ワーカー限定。呼び出し元は未コミット変更の喪失と結果不明を明示して確認する。
#[tauri::command]
async fn can_force_experimental_sql(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
) -> CmdResult<bool> {
    #[cfg(feature = "experimental-odbc-worker")]
    {
        let available = st.active_sql.lock().await.get(&id).is_some_and(|running| {
            running.execution_id == execution_id
                && running.script.load(Ordering::Acquire)
                && running.terminator.is_some()
                && !running.force_attempted
        });
        Ok(available)
    }
    #[cfg(not(feature = "experimental-odbc-worker"))]
    {
        let _ = (st, id, execution_id);
        Ok(false)
    }
}

#[tauri::command]
async fn force_experimental_sql(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
) -> CmdResult<&'static str> {
    #[cfg(feature = "experimental-odbc-worker")]
    {
        st.request_force_termination(&id, &execution_id).await
    }
    #[cfg(not(feature = "experimental-odbc-worker"))]
    {
        let _ = (st, id, execution_id);
        Err("この接続では緊急終了を利用できません".into())
    }
}

#[tauri::command]
async fn federated_force_target(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
) -> CmdResult<Option<FederatedForceTarget>> {
    #[cfg(feature = "experimental-odbc-worker")]
    {
        Ok(st.federated_force_target(&id, &execution_id).await)
    }
    #[cfg(not(feature = "experimental-odbc-worker"))]
    {
        let _ = (st, id, execution_id);
        Ok(None)
    }
}

#[tauri::command]
async fn force_federated_sql(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
    source_id: String,
    generation: String,
) -> CmdResult<&'static str> {
    #[cfg(feature = "experimental-odbc-worker")]
    {
        st.request_federated_termination(&id, &execution_id, &source_id, &generation)
            .await
    }
    #[cfg(not(feature = "experimental-odbc-worker"))]
    {
        let _ = (st, id, execution_id, source_id, generation);
        Err("この接続では緊急終了を利用できません".into())
    }
}

#[tauri::command]
async fn take_result_chunk(st: State<'_, AppState>, transfer_id: String) -> CmdResult<ResultChunk> {
    st.take_chunk(&transfer_id).await
}

#[tauri::command]
async fn discard_result_transfer(st: State<'_, AppState>, transfer_id: String) -> CmdResult<()> {
    st.transfers.lock().await.remove(&transfer_id);
    Ok(())
}

#[tauri::command]
async fn explain_sql(
    st: State<'_, AppState>,
    id: String,
    execution_id: String,
    sql: String,
    params: Vec<Param>,
) -> CmdResult<ScriptOutcome> {
    let slot = st.session_slot(&id).await;
    let mut guard = try_sql_session(&slot)?;
    let sess = guard.as_mut().ok_or("未接続です")?;
    let plan = sess.explain_statement(&sql).map_err(s)?;
    let cancel = if sess.config.kind == veqsql_core::DbKind::Mssql { None } else { sess.cancellation_flag() };
    let postgres_cancel = sess.postgres_cancellation();
    let postgres_can_cancel = postgres_cancel.is_some();
    let mysql_cancel = sess.mysql_cancellation();
    let mysql_can_cancel = mysql_cancel.is_some();
    let script_stop = sess.script_stop_flag();
    let progress = st
        .register_execution(
            &id,
            execution_id.clone(),
            cancel.clone(),
            script_stop.clone(),
        )
        .await;
    st.attach_execution_kinds(
        &id,
        &execution_id,
        sess.split_script(&plan)
            .iter()
            .map(|statement| sess.progress_statement_kind(statement))
            .collect(),
    )
    .await;
    st.attach_postgres_cancellation(&id, &execution_id, postgres_cancel)
        .await;
    st.attach_mysql_cancellation(&id, &execution_id, mysql_cancel).await;
    #[cfg(feature = "experimental-odbc-worker")]
    if !sess.explain_uses_isolated_connection() {
        st.attach_terminator(&id, &execution_id, sess.experimental_terminator()).await;
    }
    let mut outcomes: Vec<StmtOutcome> = sess
        .run_explain_with_progress(&sql, &params, Some(progress))
        .await
        .into_iter()
        .map(|r| match r {
            Ok(result) => StmtOutcome::Ok {
                result,
                statement: format!("-- 実行計画\n{sql}"),
            },
            Err(e) => StmtOutcome::Err {
                cancelled: matches!(e, veqsql_core::Error::Cancelled),
                message: if cancel.is_none() && matches!(e, veqsql_core::Error::Cancelled) {
                    "停止要求により、このSQLと後続SQLは実行されませんでした".into()
                } else {
                    e.to_string()
                },
                statement: String::new(),
            },
        })
        .collect();
    let (requested, forced) = st.finish_execution(&id, &cancel, &script_stop).await;
    if requested && postgres_can_cancel {
        mark_postgres_cancel_outcome(sess, &mut outcomes);
    }
    if requested && mysql_can_cancel {
        mark_mysql_cancel_outcome(sess, &mut outcomes);
    }
    #[cfg(feature = "experimental-odbc-worker")]
    if forced {
        mark_forced_outcome(sess, &mut outcomes);
    }
    #[cfg(not(feature = "experimental-odbc-worker"))]
    let _ = forced;
    let transfer_id = st.stage_transfer(&mut outcomes).await;
    Ok(ScriptOutcome {
        outcomes,
        automatic_comparisons: Vec::new(),
        comparison_session: None,
        comparison_token: None,
        in_transaction: sess.in_transaction(),
        transaction_state_uncertain: sess.transaction_state_uncertain(),
        cancel_requested: requested,
        cancel_after_statement: requested && cancel.is_none() && !postgres_can_cancel && !mysql_can_cancel,
        transfer_id,
    })
}

#[tauri::command]
async fn tx_commit(st: State<'_, AppState>, id: String) -> CmdResult<bool> {
    with(&st, &id, |x| Box::pin(async move { x.commit().await })).await
}
#[tauri::command]
async fn failed_comparison_requires_rollback(st: State<'_, AppState>, id: String, session_instance: String, token: String) -> CmdResult<Option<bool>> {
    failed_comparison_requires_rollback_inner(st.inner(), &id, &session_instance, &token).await
}
#[tauri::command]
async fn acknowledge_comparison_delivery(st: State<'_, AppState>, id: String, session_instance: String, token: String) -> CmdResult<()> {
    acknowledge_comparison_delivery_inner(st.inner(), &id, &session_instance, &token).await
}
async fn acknowledge_comparison_delivery_inner(st: &AppState, id: &str, session_instance: &str, token: &str) -> CmdResult<()> {
    let token:u64=token.parse().map_err(|_| "接続先が変更されたため実行を中止しました".to_owned())?;
    let slot=st.session_slot(id).await;
    let mut guard=slot.try_lock().map_err(|_| "接続が使用中のためトランザクションを操作できません。処理の完了後に再試行してください".to_owned())?;
    let session=guard.as_mut().ok_or("未接続です")?;
    if session.instance_id().to_string()!=session_instance {return Err("接続先が変更されたため実行を中止しました".into());}
    session.acknowledge_comparison_delivery(token).map_err(s)
}
async fn failed_comparison_requires_rollback_inner(st: &AppState, id: &str, session_instance: &str, token: &str) -> CmdResult<Option<bool>> {
    let token:u64=token.parse().map_err(|_| "接続先が変更されたため実行を中止しました".to_owned())?;
    let slot=st.session_slot(id).await;
    let mut guard=slot.try_lock().map_err(|_| "接続が使用中のためトランザクションを操作できません。処理の完了後に再試行してください".to_owned())?;
    let session=guard.as_mut().ok_or("未接続です")?;
    if session.instance_id().to_string()!=session_instance {return Err("接続先が変更されたため実行を中止しました".into());}
    session.reject_comparison_delivery(token).await.map_err(s)
}
#[tauri::command]
async fn tx_rollback(st: State<'_, AppState>, id: String) -> CmdResult<bool> {
    with(&st, &id, |x| Box::pin(async move { x.rollback().await })).await
}

#[tauri::command]
async fn in_transaction(st: State<'_, AppState>, id: String) -> CmdResult<bool> {
    let slot = st.session_slot(&id).await;
    let guard = slot.lock().await;
    Ok(guard.as_ref().map(|x| x.in_transaction()).unwrap_or(false))
}

async fn with<F>(st: &State<'_, AppState>, id: &str, f: F) -> CmdResult<bool>
where
    F: for<'a> FnOnce(
        &'a mut Session,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = veqsql_core::Result<()>> + Send + 'a>,
    >,
{
    with_session(st.inner(), id, f).await
}

async fn with_session<F>(st: &AppState, id: &str, f: F) -> CmdResult<bool>
where
    F: for<'a> FnOnce(
        &'a mut Session,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = veqsql_core::Result<()>> + Send + 'a>,
    >,
{
    let slot = st.session_slot(id).await;
    let mut guard = slot.try_lock().map_err(|_| {
        "接続が使用中のためトランザクションを操作できません。処理の完了後に再試行してください"
            .to_string()
    })?;
    let sess = guard.as_mut().ok_or("未接続です")?;
    f(sess).await.map_err(s)?;
    Ok(sess.in_transaction())
}

// ---------- ツリー・補完・整形 ----------

/// オブジェクトツリーの子ノードを返す。`path` は祖先ノードの key の並び（空 = DB一覧）。
#[tauri::command]
async fn list_children(
    st: State<'_, AppState>,
    id: String,
    path: Vec<String>,
) -> CmdResult<Vec<Node>> {
    let slot = st.session_slot(&id).await;
    let mut guard = slot.lock().await;
    let mut nodes = guard
        .as_mut()
        .ok_or("未接続です")?
        .list_children(&path)
        .await
        .map_err(s)?;
    if id == SAVED_RESULTS_ID {
        nodes.retain(|node| !veqsql_core::saved_results::is_internal_table(&node.label));
    }
    Ok(nodes)
}

#[tauri::command]
fn format_sql(sql: String) -> String {
    format::format_sql(&sql)
}

#[tauri::command]
async fn result_key_metadata(
    st: State<'_, AppState>,
    id: String,
    statement: String,
    columns: Vec<String>,
) -> CmdResult<Option<Vec<Vec<veqsql_core::result_keys::KeyMark>>>> {
    let slot = st.session_slot(&id).await;
    let Ok(mut guard) = slot.try_lock() else { return Ok(None) };
    let Some(session) = guard.as_mut() else { return Ok(None) };
    Ok(veqsql_core::result_keys::lookup(session, &statement, &columns).await)
}

#[tauri::command]
async fn comparison_order_metadata(
    st: State<'_, AppState>,
    id: String,
    statement: String,
    columns: Vec<String>,
) -> CmdResult<veqsql_core::result_keys::ComparisonOrder> {
    let slot = st.session_slot(&id).await;
    let Ok(mut guard) = slot.try_lock() else { return Ok(Default::default()) };
    let Some(session) = guard.as_mut() else { return Ok(Default::default()) };
    Ok(veqsql_core::result_keys::comparison_order(session, &statement, &columns).await)
}

#[tauri::command]
async fn get_schema(st: State<'_, AppState>, id: String) -> CmdResult<Schema> {
    let slot = st.session_slot(&id).await;
    let mut guard = slot.lock().await;
    let mut schema = guard
        .as_mut()
        .ok_or("未接続です")?
        .schema()
        .await
        .map_err(s)?;
    if id == SAVED_RESULTS_ID {
        schema.tables.retain(|(name, _)| !veqsql_core::saved_results::is_internal_table(name));
    }
    Ok(schema)
}

/// 補完は毎キー入力で呼ばれうるので、スキーマはUI側でキャッシュして渡す。
#[tauri::command]
fn complete_sql(sql: String, cursor: usize, schema: Schema) -> Vec<Candidate> {
    complete::complete(&sql, cursor, &schema)
}

// ---------- Excel ----------

#[tauri::command]
fn export_xlsx(
    sheets: Vec<(String, QueryResult)>,
    metadata: Vec<excel::ExportMetadata>,
    path: String,
    language: Option<excel::ExportLanguage>,
    format: Option<String>,
    execution_log: Option<Vec<excel::ExecutionLogEntry>>,
    separate_sheets: Option<bool>,
) -> CmdResult<()> {
    let language = language.unwrap_or_default();
    let log = execution_log.as_deref().unwrap_or_default();
    let bytes = match format.as_deref().unwrap_or("xlsx") {
        "xlsx" => excel::results_to_xlsx_layout(&sheets, &metadata, log, language, separate_sheets.unwrap_or(true)),
        "html" => excel::results_to_html(&sheets, &metadata, log, language),
        _ => return Err("未対応の結果出力形式です".into()),
    }.map_err(s)?;
    std::fs::write(path, bytes).map_err(s)
}

#[tauri::command]
fn export_evidence(
    pairs: Vec<excel::EvidencePair>,
    separate_sheets: bool,
    metadata: Vec<excel::ExportMetadata>,
    path: String,
    language: Option<excel::ExportLanguage>,
) -> CmdResult<()> {
    let bytes = excel::evidence_to_xlsx_bytes_localized(
        &pairs,
        separate_sheets,
        Some(&metadata),
        language.unwrap_or_default(),
    )
    .map_err(s)?;
    std::fs::write(path, bytes).map_err(s)
}

#[tauri::command]
async fn export_evidence_document(
    pairs: Vec<excel::EvidencePair>,
    separate_sheets: bool,
    metadata: Vec<excel::ExportMetadata>,
    options: Vec<veqsql_core::comparison::DisplayOptions>,
    format: String,
    path: String,
    language: Option<excel::ExportLanguage>,
    execution_log: Option<Vec<excel::ExecutionLogEntry>>,
) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let language = language.unwrap_or_default();
        let log = execution_log.as_deref().unwrap_or_default();
        let bytes = match format.as_str() {
            "xlsx" => excel::evidence_to_xlsx_with_log(
                &pairs,
                separate_sheets,
                Some(&metadata),
                language,
                &options,
                log,
            ),
            "html" => excel::evidence_to_html_with_log(&pairs, Some(&metadata), language, &options, log),
            _ => return Err("未対応の比較出力形式です".to_string()),
        }
        .map_err(s)?;
        std::fs::write(path, bytes).map_err(s)
    })
    .await
    .map_err(s)?
}

#[tauri::command]
fn compare_evidence(
    before: QueryResult,
    after: QueryResult,
    keys: Vec<usize>,
) -> CmdResult<veqsql_core::comparison::Comparison> {
    veqsql_core::comparison::compare(&before, &after, &keys).map_err(s)
}

#[cfg(windows)]
fn remove_install_credentials(dir: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let remove_for_profile = |profile: &std::path::Path| -> veqsql_core::Result<()> {
        for config in load_configs(&profile.join("connections.json"))? {
            config.restore_saved_password(None)?;
        }
        Ok(())
    };
    remove_for_profile(dir)?;
    match std::fs::read_dir(dir.join("demo")) {
        Ok(profiles) => {
            for profile in profiles {
                let profile = profile?;
                if profile.file_type()?.is_dir() {
                    remove_for_profile(&profile.path())?;
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn main() {
    let mut context = tauri::generate_context!();
    #[cfg(windows)]
    {
        let mut args = std::env::args_os().skip(1);
        if args.next().is_some_and(|arg| arg == "--run-macro") {
            #[cfg(not(feature = "pro-macros"))]
            std::process::exit(1);
            #[cfg(feature = "pro-macros")]
            {
            let name = args.next().and_then(|value| value.into_string().ok());
            if args.next().is_some() || name.as_deref().is_none_or(str::is_empty) {
                std::process::exit(2);
            }
            let profile = std::env::var_os("APPDATA").map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|path| path.join(&context.config().identifier));
            let success = match profile {
                Some(profile) => tauri::async_runtime::block_on(macro_cli::run(&profile, name.as_deref().unwrap())).is_ok(),
                None => false,
            };
            std::process::exit(if success { 0 } else { 1 });
            }
        }
    }
    #[cfg(windows)]
    {
        let mut args = std::env::args_os().skip(1);
        if args.next().is_some_and(|arg| arg == "--veqsql-remove-install-credentials") {
            let success = args.next().is_some_and(|appdata| {
                let appdata = PathBuf::from(appdata);
                args.next().is_none()
                    && appdata.is_absolute()
                    && remove_install_credentials(&appdata.join(&context.config().identifier)).is_ok()
            });
            std::process::exit(if success { 0 } else { 2 });
        }
    }
    let demo_requested = cfg!(windows) && std::env::args_os().any(|argument| argument == demo_profile::FLAG);
    let demo = if demo_requested {
        let Some(profile) = demo_profile::DemoProfile::read(std::io::stdin().lock()) else {
            demo_profile::signal("VEQSQL_DEMO_INVALID");
            return;
        };
        let Some(window) = context.config_mut().app.windows.first_mut() else {
            demo_profile::signal("VEQSQL_DEMO_INVALID");
            return;
        };
        window.create = false;
        Some(profile)
    } else {
        None
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState { demo, ..AppState::default() })
        .manage(file_commands::FileAccess::default())
        .on_window_event(|window, event| {
            use tauri::{DragDropEvent, WindowEvent};
            match event {
                WindowEvent::DragDrop(DragDropEvent::Enter { paths, .. }) => {
                    let supported = paths.iter().any(|path| {
                        file_commands::is_dropped_sql_file(path)
                            || file_commands::is_dropped_access_file(path)
                            || file_commands::is_dropped_sqlite_file(path)
                    });
                    let _ = window.emit("sql-file-drag", supported);
                }
                WindowEvent::DragDrop(DragDropEvent::Leave) => {
                    let _ = window.emit("sql-file-drag", false);
                }
                WindowEvent::DragDrop(DragDropEvent::Drop { .. }) => {
                    if let Some(files) = window
                        .state::<file_commands::FileAccess>()
                        .window_drop(event)
                    {
                        let databases: Vec<_> =
                            files
                                .access_files
                                .into_iter()
                                .map(|path| serde_json::json!({"kind": "access", "path": path}))
                                .chain(files.sqlite_files.into_iter().map(
                                    |path| serde_json::json!({"kind": "sqlite", "path": path}),
                                ))
                                .collect();
                        if !files.text_files.is_empty() || databases.is_empty() {
                            let _ = window.emit("selected-text-files", files.text_files);
                        }
                        if !databases.is_empty() {
                            let _ = window.emit("selected-database-files", databases);
                        }
                    }
                }
                _ => {}
            }
        })
        .setup(|app| {
            let st = app.state::<AppState>();
            let mut dir = app.path().app_config_dir()?;
            if let Some(demo) = &st.demo {
                let override_root = std::env::var_os("VEQSQL_DEMO_PROFILE_ROOT").map(PathBuf::from);
                dir = demo_profile::profile_path(&dir, override_root.as_deref(), &demo.project)
                    .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid demo profile path"))?;
                std::fs::create_dir_all(&dir)?;
                let lock = std::fs::OpenOptions::new()
                    .create(true)
                    .read(true)
                    .write(true)
                    .truncate(false)
                    .open(dir.join("session.lock"))?;
                if lock.try_lock().is_err() {
                    demo_profile::signal("VEQSQL_DEMO_ALREADY_OPEN");
                    app.handle().exit(0);
                    return Ok(());
                }
                app.manage(lock);
            }
            std::fs::create_dir_all(&dir)?;
            if !profile_commands::open_profile(app.handle(), &dir)? {
                return Ok(());
            }
            *st.config_path.blocking_lock() = dir.join("connections.json");
            *st.workspace_path.blocking_lock() = dir.join("workspace.db");
            if st.demo.is_none() {
                tauri::async_runtime::spawn_blocking(|| { let _ = veqsql_core::support_identity::load_or_create(); });
            }
            app.state::<file_commands::FileAccess>()
                .configure(dir.join("recent_files.json"))
                .map_err(std::io::Error::other)?;
            #[cfg(feature = "pro-macros")]
            tauri::async_runtime::spawn(scheduler::run(app.handle().clone()));
            #[cfg(feature = "pro-macros")]
            if st.demo.is_none() { tauri::async_runtime::spawn(holiday_fetch::run_auto(app.handle().clone())); }
            if st.demo.is_some() {
                tauri::WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?
                    .title("VeqSQL - DB Demo")
                    .data_directory(dir.join("webview"))
                    .build()?;
                demo_profile::signal(demo_profile::READY);
            }
            if app_edition()=="Free" && st.demo.is_none() {
                if let Some(window)=app.get_webview_window("main") { window.set_title("VeqSQL Free")?; }
            }
            #[cfg(feature = "pro-macros")]
            if st.demo.as_ref().is_none_or(|demo| demo.tray) && tray::install(app.handle(), &profile_commands::startup_language(&dir)).is_ok() {
                st.tray_ready.store(true, Ordering::Release);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_tray_language,
            macro_feature_enabled,
            app_edition,
            support_information,
            tray_available,
            hide_main_to_tray,
            prepare_scheduler_exit,
            cancel_scheduler_exit,
            #[cfg(feature = "pro-macros")]
            list_macro_tasks,
            #[cfg(feature = "pro-macros")]
            load_business_calendar,
            #[cfg(feature = "pro-macros")]
            set_business_country,
            #[cfg(feature = "pro-macros")]
            save_business_rules,
            #[cfg(feature = "pro-macros")]
            save_business_manual,
            #[cfg(feature = "pro-macros")]
            remove_business_manual,
            #[cfg(feature = "pro-macros")]
            refresh_business_holidays,
            #[cfg(feature = "pro-macros")]
            create_macro_task,
            #[cfg(feature = "pro-macros")]
            remove_macro_task,
            #[cfg(feature = "pro-macros")]
            select_free_macro_task,
            #[cfg(feature = "pro-macros")]
            selected_free_macro_task,
            #[cfg(feature = "pro-macros")]
            get_macro_timezone_settings,
            #[cfg(feature = "pro-macros")]
            set_macro_timezone,
            #[cfg(feature = "pro-macros")]
            validate_macro_syntax,
            #[cfg(feature = "pro-macros")]
            check_macro_references,
            #[cfg(feature = "pro-macros")]
            prepare_macro_approval,
            #[cfg(feature = "pro-macros")]
            confirm_macro_approval,
            #[cfg(feature = "pro-macros")]
            prepare_macro_revocation,
            #[cfg(feature = "pro-macros")]
            list_macro_revocations_for_file,
            #[cfg(feature = "pro-macros")]
            confirm_macro_revocation,
            #[cfg(feature = "pro-macros")]
            run_registered_macro,
            #[cfg(feature = "pro-macros")]
            macro_debug_status,
            #[cfg(feature = "pro-macros")]
            macro_debug_inspect,
            #[cfg(feature = "pro-macros")]
            macro_debug_resume,
            #[cfg(feature = "pro-macros")]
            cancel_registered_macro,
            #[cfg(feature = "pro-macros")]
            cancel_scheduled_macro,
            #[cfg(feature = "pro-macros")]
            list_macro_history,
            #[cfg(feature = "pro-macros")]
            macro_emergency_summary,
            #[cfg(feature = "pro-macros")]
            create_macro_query,
            #[cfg(feature = "pro-macros")]
            set_macro_query_connection,
            #[cfg(feature = "pro-macros")]
            list_macro_queries,
            #[cfg(feature = "pro-macros")]
            remember_macro_file,
            #[cfg(feature = "pro-macros")]
            list_macro_file_links,
            #[cfg(feature = "pro-macros")]
            open_macro_file_link,
            #[cfg(feature = "pro-macros")]
            rename_macro_file_link,
            #[cfg(feature = "pro-macros")]
            rename_macro_query,
            #[cfg(feature = "pro-macros")]
            update_macro_query,
            #[cfg(feature = "pro-macros")]
            list_macro_calendars,
            #[cfg(feature = "pro-macros")]
            list_macro_business_plans,
            #[cfg(feature = "pro-macros")]
            delete_macro_query,
            app_version,
            ddl_compatibility,
            third_party_licenses,
            load_workspace,
            save_workspace,
            profile_commands::export_profile_backup,
            profile_commands::stage_profile_restore,
            query_history::list_sql_history,
            query_history::record_sql_history,
            list_connections,
            demo_autoconnect_ids,
            demo_connection_completed,
            save_query_result,
            saved_result_info,
            delete_saved_result,
            format_result_sql,
            format_result_dml,
            oracle_odbc_drivers,
            release_restrictions_enabled,
            choose_connection_file,
            test_connection,
            save_connection,
            delete_connection,
            connect,
            disconnect,
            run_sql,
            answer_write_review,
            prepare_federated_sql,
            discard_federated_plan,
            apply_federated_plan,
            prepare_result_apply,
            discard_result_apply,
            apply_result_plan,
            run_federated_sql,
            resolve_federated_sources,
            run_comparison_selects,
            cancel_sql,
            sql_execution_progress,
            can_force_experimental_sql,
            force_experimental_sql,
            federated_force_target,
            force_federated_sql,
            take_result_chunk,
            discard_result_transfer,
            explain_sql,
            tx_commit,
            failed_comparison_requires_rollback,
            acknowledge_comparison_delivery,
            tx_rollback,
            in_transaction,
            list_children,
            result_key_metadata,
            comparison_order_metadata,
            format_sql,
            get_schema,
            complete_sql,
            export_xlsx,
            export_evidence,
            export_evidence_document,
            compare_evidence,
            file_commands::choose_text_files,
            file_commands::choose_text_save_path,
            file_commands::read_text_file,
            file_commands::write_text_file,
            file_commands::recent_files,
            file_commands::choose_recent_file,
        ])
        .run(context)
        .expect("アプリの起動に失敗しました");
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "pro-macros")]
    #[test]
    fn scheduled_tasks_are_unlimited_in_every_edition() {
        assert!(matches!(super::macro_task_limit(), veqsql_core::macro_schedule::TaskLimit::Unlimited));
    }

    async fn procedure_lab_app_state() -> (std::sync::Arc<super::AppState>, String) {
        let engine = std::env::var("VEQSQL_PROC_ENGINE").unwrap();
        let port: u16 = std::env::var("VEQSQL_PROC_PORT").unwrap().parse().unwrap();
        assert!((27430..=27434).contains(&port));
        let (kind, user) = match engine.as_str() {
            "mysql" | "mariadb" => ("mysql", "veqsql_lab"),
            "sqlserver" => ("mssql", "sa"),
            _ => panic!("dedicated lab engine required"),
        };
        let mut config: veqsql_core::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"procedure-app-lab", "name":"procedure-app-lab", "kind":kind,
            "host":"127.0.0.1", "port":port, "database":"veqsql_lab", "user":user, "ssl_mode":"require"
        })).unwrap();
        config.password = Some(std::env::var("VEQSQL_PROC_PASSWORD").unwrap());
        let session = veqsql_core::Session::open(config).await.expect("isolated lab connection");
        let state = std::sync::Arc::new(super::AppState::default());
        *state.session_slot("procedure-app-lab").await.lock().await = Some(session);
        (state, engine)
    }

    #[test]
    #[ignore = "dedicated disposable procedure lab required"]
    fn procedure_lab_tauri_multiple_results_keep_statement_mapping() {
        tauri::async_runtime::block_on(async {
            let (state, engine) = procedure_lab_app_state().await;
            let call = if engine == "sqlserver" { "EXEC vqs_proc_result 7" } else { "CALL vqs_proc_result(7)" };
            let sql = format!("{call}; SELECT 42 AS later_value");
            let out = super::run_sql_inner(&state, "procedure-app-lab".into(), "multi".into(), sql, vec![]).await.unwrap();
            assert_eq!(out.outcomes.len(), 3);
            for (i, expected) in [7,8,42].iter().enumerate() {
                let super::StmtOutcome::Ok { result, statement } = &out.outcomes[i] else { panic!("missing result {i}") };
                assert_eq!(result.rows[0][0], veqsql_core::Value::Int(*expected));
                if i < 2 { assert_eq!(statement, call); } else { assert!(statement.contains("SELECT 42")); }
            }
        });
    }

    #[test]
    #[ignore = "dedicated disposable procedure lab required"]
    fn procedure_lab_tauri_cancel_stops_script_and_forces_reconnect() {
        tauri::async_runtime::block_on(async {
            let (state, engine) = procedure_lab_app_state().await;
            let call = if engine == "sqlserver" { "EXEC vqs_proc_slow" } else { "CALL vqs_proc_slow()" };
            let sql = format!("{call}; SELECT 42 AS must_not_run");
            let worker = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                super::run_sql_inner(&worker, "procedure-app-lab".into(), "slow".into(), sql, vec![]).await
            });
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !state.active_sql.lock().await.contains_key("procedure-app-lab") {
                assert!(std::time::Instant::now() < deadline);
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            assert!(state.request_cancel("procedure-app-lab", "stale").await.is_err());
            assert_eq!(state.request_cancel("procedure-app-lab", "slow").await.unwrap(), "database");
            let out = tokio::time::timeout(std::time::Duration::from_secs(12), task).await.expect("stop timed out").unwrap().unwrap();
            assert!(out.cancel_requested && out.transaction_state_uncertain);
            assert!(!out.cancel_after_statement);
            assert_eq!(out.outcomes.len(), 1, "a later statement must not execute");
            assert!(matches!(&out.outcomes[0], super::StmtOutcome::Err { .. }));
            let slot = state.session_slot("procedure-app-lab").await;
            let mut guard = slot.lock().await;
            let session = guard.as_mut().unwrap();
            assert!(session.run_script("SELECT 1", &[]).await[0].is_err());
            assert!(session.commit().await.is_err());
        });
    }
    #[test]
    fn procedure_result_sets_expand_in_order_with_the_same_statement() {
        let result = veqsql_core::QueryResult {
            columns: vec!["first".into()],
            rows: vec![vec![veqsql_core::Value::Int(7)]],
            elapsed_ms: 42,
            additional_results: vec![veqsql_core::QueryResult {
                columns: vec!["empty".into()],
                ..Default::default()
            }, veqsql_core::QueryResult {
                columns: vec!["second".into()],
                rows: vec![vec![veqsql_core::Value::Int(8)]],
                ..Default::default()
            }],
            ..Default::default()
        };
        let outcomes = super::expand_result_sets(vec![super::StmtOutcome::Ok { result, statement: "CALL p()".into() }]);
        assert_eq!(outcomes.len(), 3);
        for (index, outcome) in outcomes.iter().enumerate() {
            let super::StmtOutcome::Ok { result, statement } = outcome else { panic!("unexpected error") };
            assert_eq!(statement, "CALL p()");
            assert_eq!(result.elapsed_ms, 42);
            assert_eq!(result.columns[0], ["first", "empty", "second"][index]);
            assert!(result.additional_results.is_empty());
        }
    }
    #[cfg(feature = "pro-macros")]
    #[test]
    fn macro_reference_check_recognizes_windows_integrated_readonly_connection() {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let workspace = dir.path().join("workspace.sqlite");
            let store = dir.path().join("macro-queries.sqlite3");
            let definition = veqsql_core::macro_language::parse("veqsql-macro 2\nmacro \"m\"\nuse connection \"local\"\nrows = query \"q\"\n").unwrap();
            veqsql_core::macro_queries::create(&store, "q", "SELECT 1").await.unwrap();
            veqsql_core::macro_queries::set_connection_if_unchanged(&store, "q", "SELECT 1", None, Some("sql-server")).await.unwrap();
            let local:ConnConfig=serde_json::from_value(serde_json::json!({"id":"local", "name":"local", "kind":"sqlite", "database":"local.sqlite"})).unwrap();
            let mut server:ConnConfig=serde_json::from_value(serde_json::json!({"id":"sql-server", "name":"server", "kind":"mssql", "host":"", "user":"", "read_only":true})).unwrap();
            let result=super::check_macro_references_inner(&definition,&[local.clone(),server.clone()],&workspace).await.unwrap();
            assert_eq!(result.connection_supported,Some(true));
            assert_eq!(result.unsupported_query_connections.is_empty(),cfg!(windows));
            server.read_only=false;
            let result=super::check_macro_references_inner(&definition,&[local,server],&workspace).await.unwrap();
            assert_eq!(result.unsupported_query_connections,vec!["q"]);
        });
    }

    #[cfg(feature = "pro-macros")]
    #[test]
    fn macro_history_connection_queries_live_history_but_cannot_write() {
        tauri::async_runtime::block_on(async {
            let dir=tempfile::tempdir().unwrap(); let state=super::AppState::default();
            *state.workspace_path.lock().await=dir.path().join("workspace.db");
            let cfg=super::macro_history_config(&state).await.unwrap();
            assert!(cfg.read_only); assert_eq!(cfg.id,super::MACRO_HISTORY_ID);
            let path=std::path::Path::new(&cfg.database);
            veqsql_core::macro_history::initialize(path).await.unwrap();
            let record=veqsql_core::macro_history::RunRecord { run_id:"r1".into(),macro_id:"m".into(),macro_hash:vec![1;32],started_at:"2026-11-28T00:00:00Z".into(),timezone:"UTC".into() };
            veqsql_core::macro_history::start(path,&record).await.unwrap();
            let mut session=super::open_application_session(cfg.clone()).await.unwrap();
            veqsql_core::macro_history::append_event_guarded(path,dir.path(),"r1","hello").await.unwrap();
            let rows=session.run_script("SELECT message FROM macro_event",&[]).await;
            assert_eq!(rows[0].as_ref().unwrap().rows[0][0],veqsql_core::Value::Text("hello".into()));
            assert!(session.run_script("DELETE FROM macro_event",&[]).await[0].is_err());
            veqsql_core::macro_history::append_event_guarded(path,dir.path(),"r1","after").await.unwrap();
            let rows=session.run_script("SELECT count(*) FROM macro_event",&[]).await;
            assert_eq!(rows[0].as_ref().unwrap().rows[0][0],veqsql_core::Value::Int(2));
        });
    }
    #[cfg(feature = "pro-macros")]
    #[test]
    fn active_macro_guard_prevents_duplicates_and_cleans_up_on_drop() {
        let state = super::AppState::default();
        let first = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let guard = super::register_active_macro(&state, "m", first.clone(), Some("task-1".into())).unwrap();
        assert!(super::register_active_macro(&state, "m", first.clone(), None).is_err());
        {
            let active = state.active_macros.lock().unwrap();
            assert_eq!(active.get("m").unwrap().task_id.as_deref(), Some("task-1"));
        }
        drop(guard);
        assert!(state.active_macros.lock().unwrap().is_empty());
        assert!(super::register_active_macro(&state, "m", first, None).is_ok());
    }
    #[test]
    fn sql_command_rejects_macro_and_unknown_tab_kinds() {
        assert!(super::check_sql_tab_kind(Some("sql")).is_ok());
        assert!(super::check_sql_tab_kind(None).is_err());
        assert!(super::check_sql_tab_kind(Some("macro")).is_err());
        assert!(super::check_sql_tab_kind(Some("unknown")).is_err());
    }
    use super::*;

    #[test]
    #[cfg(feature = "pro-macros")]
    fn macro_revocation_token_is_one_use_and_expires() {
        tauri::async_runtime::block_on(async {
            let dir=tempfile::tempdir().unwrap(); let registry=dir.path().join("macro-registry.sqlite3"); let file=dir.path().join("macro.vqm");
            let state=AppState::default(); *state.workspace_path.lock().await=dir.path().join("workspace.db");
            let queries=dir.path().join("queries.sqlite");
            std::fs::write(&file,"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n").unwrap();
            veqsql_core::macro_queries::create(&queries,"q","SELECT 1").await.unwrap();
            let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"db-id","name":"db","kind":"sqlite","database":":memory:"})).unwrap();
            let prepared=veqsql_core::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&[config.clone()],"UTC").await.unwrap();
            veqsql_core::macro_execution::confirm_approval_for_zone(prepared,&registry,&queries,&[1;32],&[config.clone()],"UTC").await.unwrap();
            let snapshot=veqsql_core::macro_registry::prepare_revocation(&registry,"m",&file).await.unwrap();
            state.pending_macro_revocations.lock().await.insert("one".into(),PendingMacroRevocation{snapshot,registry:registry.clone(),created:Instant::now()});
            confirm_macro_revocation_inner(&state,"one").await.unwrap();
            assert!(confirm_macro_revocation_inner(&state,"one").await.is_err());
            let prepared=veqsql_core::macro_execution::prepare_guarded_approval_for_zone(&file,"m",&registry,&queries,&[config.clone()],"UTC").await.unwrap();
            veqsql_core::macro_execution::confirm_approval_for_zone(prepared,&registry,&queries,&[1;32],&[config],"UTC").await.unwrap();
            let snapshot=veqsql_core::macro_registry::prepare_revocation(&registry,"m",&file).await.unwrap();
            state.pending_macro_revocations.lock().await.insert("expired".into(),PendingMacroRevocation{snapshot,registry:registry.clone(),created:Instant::now()-Duration::from_secs(121)});
            assert!(confirm_macro_revocation_inner(&state,"expired").await.is_err());
            assert!(confirm_macro_revocation_inner(&state,"expired").await.is_err());
            assert!(veqsql_core::macro_registry::load(&registry,"m").await.unwrap().is_some());
        });
    }

    #[test]
    #[cfg(feature = "pro-macros")]
    fn macro_approval_token_is_one_use_and_expires() {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("macro.vqm");
            let queries = dir.path().join("queries.sqlite");
            let registry = dir.path().join("registry.sqlite");
            std::fs::write(&file, "veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n").unwrap();
            veqsql_core::macro_queries::create(&queries, "q", "SELECT 1").await.unwrap();
            let config: ConnConfig = serde_json::from_value(serde_json::json!({
                "id":"db-id", "name":"db", "kind":"sqlite", "database":":memory:"
            })).unwrap();
            let state = AppState::default();
            let prepared = veqsql_core::macro_execution::prepare_guarded_approval_for_zone(&file, "m", &registry, &queries, &[config.clone()],"UTC").await.unwrap();
            state.pending_macro_approvals.lock().await.insert("one".into(), PendingMacroApproval {prepared, created:Instant::now()});
            assert!(take_macro_approval(&state, "one").await.is_ok());
            assert!(take_macro_approval(&state, "one").await.is_err());
            let prepared = veqsql_core::macro_execution::prepare_guarded_approval_for_zone(&file, "m", &registry, &queries, &[config],"UTC").await.unwrap();
            state.pending_macro_approvals.lock().await.insert("expired".into(), PendingMacroApproval {prepared, created:Instant::now() - Duration::from_secs(121)});
            assert!(take_macro_approval(&state, "expired").await.is_err());
            assert!(take_macro_approval(&state, "expired").await.is_err());
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    fn failed_comparison_blocks_commit_for_matching_session_until_rollback() {
        tauri::async_runtime::block_on(async {
            let state=AppState::default();
            let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"guard-db","name":"fixture","kind":"sqlite","database":":memory:"})).unwrap();
            let mut session=Session::open(config).await.unwrap();
            session.run_script("CREATE TABLE item(id INTEGER PRIMARY KEY)",&[]).await.remove(0).unwrap();
            session.begin().await.unwrap(); session.run_script("INSERT INTO item VALUES(1)",&[]).await.remove(0).unwrap();
            let instance=session.instance_id().to_string();
            let token=session.hold_for_comparison_delivery().unwrap().to_string();
            let slot=state.session_slot("guard-db").await;*slot.lock().await=Some(session);
            assert!(failed_comparison_requires_rollback_inner(&state,"guard-db","wrong",&token).await.is_err());
            assert!(failed_comparison_requires_rollback_inner(&state,"guard-db",&instance,"0").await.is_err());
            failed_comparison_requires_rollback_inner(&state,"guard-db",&instance,&token).await.unwrap();
            assert!(acknowledge_comparison_delivery_inner(&state,"guard-db",&instance,&token).await.is_err());
            let mut guard=slot.lock().await;let session=guard.as_mut().unwrap();
            assert!(session.commit().await.is_err());
            assert!(session.run_script("COMMIT",&[]).await.remove(0).is_err());
            session.rollback().await.unwrap();
            assert!(session.run_script("SELECT * FROM item",&[]).await.remove(0).unwrap().rows.is_empty());
            session.begin().await.unwrap();drop(guard);
            assert!(failed_comparison_requires_rollback_inner(&state,"guard-db",&instance,&token).await.is_err());
            slot.lock().await.as_mut().unwrap().commit().await.unwrap();
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    fn lost_comparison_ack_can_restore_guard_without_affecting_later_work() {
        tauri::async_runtime::block_on(async {
            let state=AppState::default();
            let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"guard-db","name":"fixture","kind":"sqlite","database":":memory:"})).unwrap();
            let mut session=Session::open(config).await.unwrap();session.begin().await.unwrap();
            let instance=session.instance_id().to_string();let token=session.hold_for_comparison_delivery().unwrap().to_string();
            let slot=state.session_slot("guard-db").await;*slot.lock().await=Some(session);
            acknowledge_comparison_delivery_inner(&state,"guard-db",&instance,&token).await.unwrap();
            // The caller did not receive the response and reports failure.
            failed_comparison_requires_rollback_inner(&state,"guard-db",&instance,&token).await.unwrap();
            assert!(slot.lock().await.as_mut().unwrap().commit().await.is_err());
            slot.lock().await.as_mut().unwrap().rollback().await.unwrap();
            let new_token={let mut guard=slot.lock().await;let session=guard.as_mut().unwrap();session.begin().await.unwrap();session.hold_for_comparison_delivery().unwrap().to_string()};
            acknowledge_comparison_delivery_inner(&state,"guard-db",&instance,&new_token).await.unwrap();
            assert!(slot.lock().await.as_mut().unwrap().run_script("SELECT 1",&[]).await.remove(0).is_ok());
            assert!(failed_comparison_requires_rollback_inner(&state,"guard-db",&instance,&new_token).await.is_err());
            slot.lock().await.as_mut().unwrap().commit().await.unwrap();
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    fn production_insert_without_automatic_comparison_requires_approval() {
        tauri::async_runtime::block_on(async {
            let state=Arc::new(AppState::default());
            let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"production-db","name":"fixture","kind":"sqlite","database":":memory:"})).unwrap();
            let mut session=Session::open(config).await.unwrap();
            session.run_script("CREATE TABLE item(id INTEGER PRIMARY KEY)",&[]).await.remove(0).unwrap();
            let slot=state.session_slot("production-db").await;*slot.lock().await=Some(session);
            let (events,mut receiver)=tauri::async_runtime::channel(1);
            let channel=tauri::ipc::Channel::new(move |body| {
                if let tauri::ipc::InvokeResponseBody::Json(json)=body {events.try_send(json).unwrap();} Ok(())
            });
            let executing=state.clone();
            let task=tauri::async_runtime::spawn(async move {
                run_sql_inner_with_review(&executing,"production-db".into(),"production-insert".into(),
                    "INSERT INTO item VALUES(1)".into(),vec![],None,
                    Some((channel,Default::default(),false,true)),false).await
            });
            let body=tokio::time::timeout(Duration::from_secs(3),receiver.recv()).await.unwrap().unwrap();
            let body:serde_json::Value=serde_json::from_str(&body).unwrap();
            assert_eq!(body["unverified"],true);assert_eq!(body["confirmation"],"RUN");
            answer_write_review_inner(&state,"production-db","production-insert",body["token"].as_str().unwrap(),None).await.unwrap();
            let outcome=task.await.unwrap().unwrap();assert!(matches!(&outcome.outcomes[0],StmtOutcome::Err{..}));
            let rows=slot.lock().await.as_mut().unwrap().run_script("SELECT * FROM item",&[]).await.remove(0).unwrap();
            assert!(rows.rows.is_empty());
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    fn automatic_insert_comparison_shows_preview_and_returns_actual_rows() {
        tauri::async_runtime::block_on(async {
            let state=Arc::new(AppState::default());
            let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"insert-db","name":"fixture","kind":"sqlite","database":":memory:"})).unwrap();
            let mut session=Session::open(config).await.unwrap();
            session.run_script("CREATE TABLE item(id INTEGER PRIMARY KEY,status TEXT DEFAULT 'new')",&[]).await.remove(0).unwrap();
            let slot=state.session_slot("insert-db").await;*slot.lock().await=Some(session);
            let (events,mut receiver)=tauri::async_runtime::channel(1);
            let channel=tauri::ipc::Channel::new(move |body| {
                if let tauri::ipc::InvokeResponseBody::Json(json)=body {events.try_send(json).unwrap();} Ok(())
            });
            let executing=state.clone();
            let task=tauri::async_runtime::spawn(async move {
                run_sql_inner_with_review(&executing,"insert-db".into(),"insert-write".into(),
                    "INSERT INTO item(id) VALUES(1),(2)".into(),vec![],None,
                    Some((channel,Default::default(),false,false)),true).await
            });
            let body=tokio::time::timeout(Duration::from_secs(3),receiver.recv()).await.unwrap().unwrap();
            let body:serde_json::Value=serde_json::from_str(&body).unwrap();
            assert_eq!(body["operation"],"insert");assert_eq!(body["rows"],2);
            assert_eq!(body["after"]["rows"].as_array().unwrap().len(),2);
            assert!(answer_write_review_inner(&state,"insert-db","insert-write",body["token"].as_str().unwrap(),Some("1".into())).await.is_err());
            answer_write_review_inner(&state,"insert-db","insert-write",body["token"].as_str().unwrap(),Some("2".into())).await.unwrap();
            let outcome=task.await.unwrap().unwrap();assert!(outcome.in_transaction && !outcome.transaction_state_uncertain);
            assert_eq!(outcome.automatic_comparisons.len(),1);
            let pair=&outcome.automatic_comparisons[0];
            let StmtOutcome::Ok {result:before,..}=&outcome.outcomes[pair.before_index] else {panic!("before")};
            let StmtOutcome::Ok {result:after,..}=&outcome.outcomes[pair.after_index] else {panic!("after")};
            assert!(before.rows.is_empty());assert_eq!(after.rows.len(),2);
            assert!(after.rows.iter().all(|row|row[1]==veqsql_core::Value::Text("new".into())));
            let instance=outcome.comparison_session.as_ref().unwrap();let token=outcome.comparison_token.as_ref().unwrap();
            assert!(slot.lock().await.as_mut().unwrap().commit().await.is_err());
            assert!(acknowledge_comparison_delivery_inner(&state,"insert-db",instance,"0").await.is_err());
            assert!(slot.lock().await.as_mut().unwrap().commit().await.is_err());
            acknowledge_comparison_delivery_inner(&state,"insert-db",instance,token).await.unwrap();
            assert!(acknowledge_comparison_delivery_inner(&state,"insert-db",instance,token).await.is_err());
            assert!(slot.lock().await.as_mut().unwrap().run_script("SELECT count(*) FROM item",&[]).await.remove(0).is_ok());
            assert!(failed_comparison_requires_rollback_inner(&state,"insert-db",instance,token).await.is_err());
            slot.lock().await.as_mut().unwrap().rollback().await.unwrap();
            let mut slot=slot.lock().await;
            let rows=slot.as_mut().unwrap().run_script("SELECT * FROM item",&[]).await.remove(0).unwrap();
            assert!(rows.rows.is_empty());
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    fn automatic_write_comparison_is_returned_as_separate_transfer_results() {
        tauri::async_runtime::block_on(async {
            let state=Arc::new(AppState::default());
            let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"auto-db","name":"fixture","kind":"sqlite","database":":memory:"})).unwrap();
            let mut session=Session::open(config).await.unwrap();
            for result in session.run_script("CREATE TABLE item(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO item VALUES(1,'old')",&[]).await {result.unwrap();}
            let slot=state.session_slot("auto-db").await;*slot.lock().await=Some(session);
            let (events,mut receiver)=tauri::async_runtime::channel(1);
            let channel=tauri::ipc::Channel::new(move |body| {
                if let tauri::ipc::InvokeResponseBody::Json(json)=body {events.try_send(json).unwrap();}
                Ok(())
            });
            let executing=state.clone();
            let task=tauri::async_runtime::spawn(async move {
                run_sql_inner_with_review(&executing,"auto-db".into(),"auto-write".into(),
                    "UPDATE item SET status='new' WHERE id=1".into(),vec![],None,
                    Some((channel,Default::default(),false,false)),true).await
            });
            let body=tokio::time::timeout(Duration::from_secs(3),receiver.recv()).await.unwrap().unwrap();
            let body:serde_json::Value=serde_json::from_str(&body).unwrap();
            assert_eq!(body["rows"],1);
            answer_write_review_inner(&state,"auto-db","auto-write",body["token"].as_str().unwrap(),Some("1".into())).await.unwrap();
            let outcome=task.await.unwrap().unwrap();
            assert!(outcome.in_transaction && !outcome.transaction_state_uncertain);
            assert_eq!(outcome.automatic_comparisons.len(),1);
            let pair=&outcome.automatic_comparisons[0];
            assert_eq!((pair.before_index,pair.after_index),(1,2));assert_eq!(pair.keys,vec![0]);
            let StmtOutcome::Ok {result:before,..}=&outcome.outcomes[pair.before_index] else {panic!("before")};
            let StmtOutcome::Ok {result:after,..}=&outcome.outcomes[pair.after_index] else {panic!("after")};
            assert_eq!(before.rows[0][1],Value::Text("old".into()));assert_eq!(after.rows[0][1],Value::Text("new".into()));
            // If the UI never acknowledges delivery, commit remains blocked.
            assert!(slot.lock().await.as_mut().unwrap().commit().await.is_err());
            let remaining=failed_comparison_requires_rollback_inner(&state,"auto-db",outcome.comparison_session.as_ref().unwrap(),outcome.comparison_token.as_ref().unwrap()).await.unwrap();
            assert_eq!(remaining,Some(false));
            assert!(acknowledge_comparison_delivery_inner(&state,"auto-db",outcome.comparison_session.as_ref().unwrap(),outcome.comparison_token.as_ref().unwrap()).await.is_err());
            let rows=slot.lock().await.as_mut().unwrap().run_script("SELECT status FROM item",&[]).await.remove(0).unwrap();
            assert_eq!(rows.rows[0][0],Value::Text("old".into()));
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    fn failed_comparison_delivery_preserves_earlier_pending_changes() {
        tauri::async_runtime::block_on(async {
            let state=Arc::new(AppState::default());
            let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"auto-db","name":"fixture","kind":"sqlite","database":":memory:"})).unwrap();
            let mut session=Session::open(config).await.unwrap();
            for result in session.run_script("CREATE TABLE item(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO item VALUES(1,'old')",&[]).await {result.unwrap();}
            session.begin().await.unwrap();session.run_script("INSERT INTO item VALUES(2,'prior')",&[]).await.remove(0).unwrap();
            let slot=state.session_slot("auto-db").await;*slot.lock().await=Some(session);
            let (events,mut receiver)=tauri::async_runtime::channel(1);
            let channel=tauri::ipc::Channel::new(move |body| {if let tauri::ipc::InvokeResponseBody::Json(json)=body {events.try_send(json).unwrap();} Ok(())});
            let executing=state.clone();
            let task=tauri::async_runtime::spawn(async move {run_sql_inner_with_review(&executing,"auto-db".into(),"prior-test".into(),"UPDATE item SET status='new' WHERE id=1".into(),vec![],None,Some((channel,Default::default(),false,false)),true).await});
            let body=tokio::time::timeout(Duration::from_secs(3),receiver.recv()).await.unwrap().unwrap();
            let body:serde_json::Value=serde_json::from_str(&body).unwrap();
            answer_write_review_inner(&state,"auto-db","prior-test",body["token"].as_str().unwrap(),Some("1".into())).await.unwrap();
            let outcome=task.await.unwrap().unwrap();
            // Simulate delivery acknowledgment reaching Core while its response is lost.
            acknowledge_comparison_delivery_inner(&state,"auto-db",outcome.comparison_session.as_ref().unwrap(),outcome.comparison_token.as_ref().unwrap()).await.unwrap();
            assert_eq!(failed_comparison_requires_rollback_inner(&state,"auto-db",outcome.comparison_session.as_ref().unwrap(),outcome.comparison_token.as_ref().unwrap()).await.unwrap(),Some(true));
            let mut guard=slot.lock().await;let session=guard.as_mut().unwrap();assert!(session.in_transaction());
            let rows=session.run_script("SELECT id,status FROM item ORDER BY id",&[]).await.remove(0).unwrap();
            assert_eq!(rows.rows,vec![vec![Value::Int(1),Value::Text("old".into())],vec![Value::Int(2),Value::Text("prior".into())]]);
            session.rollback().await.unwrap();
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    #[ignore = "requires dedicated localhost PostgreSQL on port 25496"]
    fn postgres_later_error_rolls_back_batch_but_keeps_earlier_work() {
        tauri::async_runtime::block_on(async {
            let state=Arc::new(AppState::default());
            let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"auto-db","name":"fixture","kind":"postgres","host":"127.0.0.1","port":25496,"database":"postgres","user":"postgres","ssl_mode":"disable"})).unwrap();
            let mut session=Session::open(config).await.unwrap();
            for result in session.run_script("CREATE TEMP TABLE veq_delivery_test(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO veq_delivery_test VALUES(1,'old')",&[]).await {result.unwrap();}
            session.begin().await.unwrap();session.run_script("INSERT INTO veq_delivery_test VALUES(2,'prior')",&[]).await.remove(0).unwrap();
            let slot=state.session_slot("auto-db").await;*slot.lock().await=Some(session);
            let (events,mut receiver)=tauri::async_runtime::channel(1);
            let channel=tauri::ipc::Channel::new(move |body| {if let tauri::ipc::InvokeResponseBody::Json(json)=body {events.try_send(json).unwrap();} Ok(())});
            let executing=state.clone();
            let task=tauri::async_runtime::spawn(async move {run_sql_inner_with_review(&executing,"auto-db".into(),"pg-error".into(),"UPDATE veq_delivery_test SET status='new' WHERE id=1; SELECT * FROM veq_missing_table".into(),vec![],None,Some((channel,Default::default(),false,false)),true).await});
            let body=tokio::time::timeout(Duration::from_secs(5),receiver.recv()).await.unwrap().unwrap();
            let body:serde_json::Value=serde_json::from_str(&body).unwrap();
            answer_write_review_inner(&state,"auto-db","pg-error",body["token"].as_str().unwrap(),Some("1".into())).await.unwrap();
            let outcome=task.await.unwrap().unwrap();assert!(outcome.automatic_comparisons.is_empty());assert!(outcome.in_transaction);
            assert!(matches!(outcome.outcomes.last(),Some(StmtOutcome::Err{..})));
            let mut guard=slot.lock().await;let session=guard.as_mut().unwrap();
            let rows=session.run_script("SELECT id,status FROM veq_delivery_test ORDER BY id",&[]).await.remove(0).unwrap();
            assert_eq!(rows.rows,vec![vec![Value::Int(1),Value::Text("old".into())],vec![Value::Int(2),Value::Text("prior".into())]]);
            session.rollback().await.unwrap();
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    #[ignore = "requires dedicated localhost PostgreSQL on port 25496"]
    fn postgres_failed_comparison_delivery_preserves_earlier_pending_changes() {
        tauri::async_runtime::block_on(async {
            let state=Arc::new(AppState::default());
            let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"auto-db","name":"fixture","kind":"postgres","host":"127.0.0.1","port":25496,"database":"postgres","user":"postgres","ssl_mode":"disable"})).unwrap();
            let mut session=Session::open(config).await.unwrap();
            for result in session.run_script("CREATE TEMP TABLE veq_delivery_test(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO veq_delivery_test VALUES(1,'old')",&[]).await {result.unwrap();}
            session.begin().await.unwrap();session.run_script("INSERT INTO veq_delivery_test VALUES(2,'prior')",&[]).await.remove(0).unwrap();
            let slot=state.session_slot("auto-db").await;*slot.lock().await=Some(session);
            let (events,mut receiver)=tauri::async_runtime::channel(1);
            let channel=tauri::ipc::Channel::new(move |body| {if let tauri::ipc::InvokeResponseBody::Json(json)=body {events.try_send(json).unwrap();} Ok(())});
            let executing=state.clone();
            let task=tauri::async_runtime::spawn(async move {run_sql_inner_with_review(&executing,"auto-db".into(),"pg-prior".into(),"UPDATE veq_delivery_test SET status='new' WHERE id=1".into(),vec![],None,Some((channel,Default::default(),false,false)),true).await});
            let body=tokio::time::timeout(Duration::from_secs(5),receiver.recv()).await.unwrap().unwrap();
            let body:serde_json::Value=serde_json::from_str(&body).unwrap();
            answer_write_review_inner(&state,"auto-db","pg-prior",body["token"].as_str().unwrap(),Some("1".into())).await.unwrap();
            let outcome=task.await.unwrap().unwrap();assert_eq!(outcome.automatic_comparisons.len(),1);
            acknowledge_comparison_delivery_inner(&state,"auto-db",outcome.comparison_session.as_ref().unwrap(),outcome.comparison_token.as_ref().unwrap()).await.unwrap();
            assert_eq!(failed_comparison_requires_rollback_inner(&state,"auto-db",outcome.comparison_session.as_ref().unwrap(),outcome.comparison_token.as_ref().unwrap()).await.unwrap(),Some(true));
            let mut guard=slot.lock().await;let session=guard.as_mut().unwrap();assert!(session.in_transaction());
            let rows=session.run_script("SELECT id,status FROM veq_delivery_test ORDER BY id",&[]).await.remove(0).unwrap();
            assert_eq!(rows.rows,vec![vec![Value::Int(1),Value::Text("old".into())],vec![Value::Int(2),Value::Text("prior".into())]]);
            session.rollback().await.unwrap();
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    fn automatic_comparison_rows_follow_bounded_result_transfer() {
        tauri::async_runtime::block_on(async {
            let state=AppState::default();
            let before=QueryResult { columns:vec!["id".into(),"value".into()],
                rows:vec![vec![Value::Int(1),Value::Text("a".repeat(600_000))]],..Default::default() };
            let after=QueryResult { columns:before.columns.clone(),
                rows:vec![vec![Value::Int(1),Value::Text("b".repeat(600_000))]],..Default::default() };
            let comparison=veqsql_core::comparison::compare(&before,&after,&[0]).unwrap();
            let compared=veqsql_core::write_review::ComparedWrite {result:QueryResult::default(),before,after,keys:vec![0],comparison};
            let mut outcomes=vec![StmtOutcome::Ok {result:QueryResult::default(),statement:"UPDATE item".into()}];
            let refs=append_automatic_comparisons(&mut outcomes,vec![("UPDATE item".into(),compared)]);
            let transfer=state.stage_transfer(&mut outcomes).await.expect("large snapshots require chunking");
            loop {
                let chunk=state.take_chunk(&transfer).await.unwrap();
                let StmtOutcome::Ok {result,..}=&mut outcomes[chunk.outcome_index] else {panic!("chunk target")};
                result.rows.extend(chunk.rows);
                if chunk.done {break;}
            }
            let StmtOutcome::Ok {result:before,..}=&outcomes[refs[0].before_index] else {panic!("before")};
            let StmtOutcome::Ok {result:after,..}=&outcomes[refs[0].after_index] else {panic!("after")};
            assert_eq!(before.rows[0][1],Value::Text("a".repeat(600_000)));
            assert_eq!(after.rows[0][1],Value::Text("b".repeat(600_000)));
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    fn automatic_comparison_is_not_returned_after_later_statement_fails() {
        tauri::async_runtime::block_on(async {
            let state=Arc::new(AppState::default());
            let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":"auto-db","name":"fixture","kind":"sqlite","database":":memory:"})).unwrap();
            let mut session=Session::open(config).await.unwrap();
            for result in session.run_script("CREATE TABLE item(id INTEGER PRIMARY KEY,status TEXT); INSERT INTO item VALUES(1,'old')",&[]).await {result.unwrap();}
            let slot=state.session_slot("auto-db").await;*slot.lock().await=Some(session);
            let (events,mut receiver)=tauri::async_runtime::channel(1);
            let channel=tauri::ipc::Channel::new(move |body| {
                if let tauri::ipc::InvokeResponseBody::Json(json)=body {events.try_send(json).unwrap();} Ok(())
            });
            let executing=state.clone();
            let task=tauri::async_runtime::spawn(async move {
                run_sql_inner_with_review(&executing,"auto-db".into(),"auto-failure".into(),
                    "UPDATE item SET status='new' WHERE id=1; SELECT * FROM missing_table".into(),vec![],None,
                    Some((channel,Default::default(),false,false)),true).await
            });
            let body=tokio::time::timeout(Duration::from_secs(3),receiver.recv()).await.unwrap().unwrap();
            let body:serde_json::Value=serde_json::from_str(&body).unwrap();
            answer_write_review_inner(&state,"auto-db","auto-failure",body["token"].as_str().unwrap(),Some("1".into())).await.unwrap();
            let outcome=task.await.unwrap().unwrap();
            assert!(outcome.automatic_comparisons.is_empty());
            assert_eq!(outcome.outcomes.len(),2);
            assert!(matches!(outcome.outcomes[1],StmtOutcome::Err {..}));
            assert!(!outcome.in_transaction);
            let rows=slot.lock().await.as_mut().unwrap().run_script("SELECT status FROM item",&[]).await.remove(0).unwrap();
            assert_eq!(rows.rows[0][0],Value::Text("old".into()));
        });
    }

    #[cfg(feature = "release-safe")]
    #[test]
    fn release_sql_requires_the_ddl_target_before_writing() {
        tauri::async_runtime::block_on(async {
            let state = Arc::new(AppState::default());
            let config: ConnConfig = serde_json::from_value(serde_json::json!({
                "id": "release-db", "name": "Release fixture", "kind": "sqlite", "database": ":memory:",
            })).unwrap();
            let mut session = Session::open(config).await.unwrap();
            assert!(session.run_script("CREATE TABLE keep(id INTEGER)", &[]).await[0].is_ok());
            let slot = state.session_slot("release-db").await;
            *slot.lock().await = Some(session);
            let (events, mut receiver) = tauri::async_runtime::channel(1);
            let channel = tauri::ipc::Channel::new(move |body| {
                if let tauri::ipc::InvokeResponseBody::Json(json) = body {
                    events.try_send(json).unwrap();
                }
                Ok(())
            });
            let execution_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_sql_inner_with_review(&execution_state, "release-db".into(), "write".into(),
                    "DROP TABLE keep".into(), vec![], None, Some((channel, Default::default(), false, false)), false).await
            });
            let body = tokio::time::timeout(Duration::from_secs(3), receiver.recv()).await.unwrap().unwrap();
            let body: serde_json::Value = serde_json::from_str(&body).unwrap();
            let token = body["token"].as_str().unwrap();
            assert_eq!(body["object_names"], "keep");
            assert!(answer_write_review_inner(&state, "release-db", "write", token, Some("DROP".into())).await.is_err());
            assert!(answer_write_review_inner(&state, "release-db", "write", token, Some("other_table".into())).await.is_err());
            answer_write_review_inner(&state, "release-db", "write", token, Some("keep".into())).await.unwrap();
            assert!(matches!(task.await.unwrap().unwrap().outcomes.as_slice(), [StmtOutcome::Ok { .. }]));
            assert!(answer_write_review_inner(&state, "release-db", "write", token, Some("keep".into())).await.is_err());
            let mut locked = slot.lock().await;
            assert!(locked.as_mut().unwrap().run_script("SELECT * FROM keep", &[]).await[0].is_err());
        });
    }

    #[test]
    fn saved_results_connection_works_without_a_registered_connection() {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let state = AppState::default();
            let config_path = dir.path().join("connections.json");
            *state.config_path.lock().await = config_path.clone();
            let config = saved_results_config(&state).await.unwrap();
            assert!(config.read_only);
            assert_eq!(
                resolve_federated_source_ids(r#"SELECT * FROM VEQSQL."sample""#, &[config.clone()])
                    .unwrap(),
                [SAVED_RESULTS_ID]
            );
            veqsql_core::saved_results::initialize(Path::new(&config.database))
                .await
                .unwrap();
            let mut session = open_application_session(config).await.unwrap();
            assert!(session.run_script("SELECT * FROM main.sqlite_schema", &[]).await[0].is_ok());
            assert!(session.run_script("CREATE TABLE blocked (id INT)", &[]).await[0].is_err());
            assert!(!config_path.exists());
        });
    }

    #[test]
    fn failed_config_save_restores_previous_credential_and_reports_restore_failure() {
        use std::cell::RefCell;
        let stored = RefCell::new(Some("元の値".to_string()));
        let previous = stored.borrow().clone();
        let result = persist_with_credential_rollback(
            || {
                *stored.borrow_mut() = Some("新しい値".into());
                Ok(())
            },
            || Err("保存失敗".into()),
            || {
                *stored.borrow_mut() = previous;
                Ok(())
            },
        );
        assert_eq!(result.unwrap_err(), "保存失敗");
        assert_eq!(stored.borrow().as_deref(), Some("元の値"));
        let result = persist_with_credential_rollback(
            || Ok(()),
            || Err("保存失敗".into()),
            || Err("復元失敗".into()),
        );
        assert!(result.unwrap_err().contains("資格情報の復元に失敗"));
        let restored = std::cell::Cell::new(false);
        let result = persist_with_credential_rollback(
            || Err("資格情報の更新失敗".into()),
            || panic!("更新失敗後に設定を保存しない"),
            || {
                restored.set(true);
                Ok(())
            },
        );
        assert_eq!(result.unwrap_err(), "資格情報の更新失敗");
        assert!(!restored.get());
    }

    #[test]
    fn connection_deletion_keeps_or_restores_credential_on_failure() {
        use std::cell::{Cell, RefCell};
        let stored = RefCell::new(Some("test-value".to_string()));
        let persisted = Cell::new(false);
        let previous = stored.borrow().clone();
        let result = persist_with_credential_rollback(
            || {
                *stored.borrow_mut() = None;
                Ok(())
            },
            || Err("設定の削除失敗".into()),
            || {
                *stored.borrow_mut() = previous;
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(stored.borrow().as_deref(), Some("test-value"));

        let result = persist_with_credential_rollback(
            || Err("資格情報の削除失敗".into()),
            || {
                persisted.set(true);
                Ok(())
            },
            || panic!("資格情報の削除失敗後には復元しない"),
        );
        assert!(result.is_err());
        assert!(!persisted.get());
        assert_eq!(stored.borrow().as_deref(), Some("test-value"));
    }

    #[test]
    fn concurrent_connection_saves_preserve_all_settings() {
        tauri::async_runtime::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("connections.json");
            let state = Arc::new(AppState::default());
            *state.config_path.lock().await = path.clone();
            let mut tasks = Vec::new();
            for i in 0..20 {
                let state = state.clone();
                tasks.push(tauri::async_runtime::spawn(async move {
                    let config = ConnConfig {
                        id: format!("concurrent-{i}"),
                        name: format!("接続{i}"),
                        kind: veqsql_core::DbKind::Sqlite,
                        host: String::new(),
                        port: None,
                        database: ":memory:".into(),
                        user: String::new(),
                        odbc_conn_str: String::new(),
                        read_only: false,
                        ssl_mode: None,
                        ssl_root_cert: None, default_schema: None,
                        password: None,
                    };
                    save_connection_inner(&state, config, None).await
                }));
            }
            for task in tasks {
                task.await.unwrap().unwrap();
            }
            let saved = load_configs(&path).unwrap();
            assert_eq!(saved.len(), 20);
            for i in 0..20 {
                assert!(saved
                    .iter()
                    .any(|config| config.id == format!("concurrent-{i}")));
            }
        });
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "検証用のWindows資格情報ストアが必要"]
    fn failed_connection_file_save_restores_real_credential() {
        struct Cleanup(ConnConfig);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                self.0.delete_password();
            }
        }
        tauri::async_runtime::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let state = AppState::default();
            *state.config_path.lock().await =
                directory.path().join("missing").join("connections.json");
            let id = format!(
                "safesql-save-test-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let mut config = ConnConfig {
                id,
                name: "資格情報試験".into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database: ":memory:".into(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: Some("test-value-one".into()),
            };
            let _cleanup = Cleanup(config.clone());
            assert!(config.saved_password().unwrap().is_none());
            config.save_password().unwrap();
            let before = config.saved_password().unwrap();
            config.password = None;
            assert!(
                save_connection_inner(&state, config.clone(), Some("test-value-two".into()))
                    .await
                    .is_err()
            );
            assert!(config.saved_password().unwrap() == before);
        });
    }

    #[test]
    fn connection_settings_cannot_change_while_connected_or_busy() {
        tauri::async_runtime::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("connections.json");
            let state = AppState::default();
            *state.config_path.lock().await = path.clone();
            let original = ConnConfig {
                id: "settings-test".into(),
                name: "元の接続".into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database: ":memory:".into(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            save_configs(&path, std::slice::from_ref(&original)).unwrap();
            let slot = state.session_slot(&original.id).await;
            let mut session = Session::open(original.clone()).await.unwrap();
            session.begin().await.unwrap();
            *slot.lock().await = Some(session);
            let mut changed = original.clone();
            changed.name = "変更後".into();
            changed.read_only = true;
            let error = save_connection_inner(&state, changed.clone(), None)
                .await
                .unwrap_err();
            assert!(error.contains("接続中"));
            assert!(!load_configs(&path).unwrap()[0].read_only);
            assert!(slot.lock().await.as_ref().unwrap().in_transaction());
            assert!(disconnect_inner(&state, &original.id, true).await.unwrap_err().contains("接続中"));
            assert!(slot.lock().await.as_ref().unwrap().in_transaction());
            let held = slot.lock().await;
            let error = save_connection_inner(&state, changed.clone(), None)
                .await
                .unwrap_err();
            assert!(error.contains("使用中"));
            assert!(disconnect_inner(&state, &original.id, true).await.unwrap_err().contains("使用中"));
            drop(held);
            let mut guard = slot.lock().await;
            guard.as_mut().unwrap().rollback().await.unwrap();
            drop(guard);
            disconnect_inner(&state, &original.id, true).await.unwrap();
            assert!(slot.lock().await.is_none());
            save_connection_inner(&state, changed, None).await.unwrap();
            let saved = load_configs(&path).unwrap().remove(0);
            assert_eq!(saved.name, "変更後");
            assert!(saved.read_only);
            let mut reopened = Session::open(saved).await.unwrap();
            assert!(reopened
                .run_script("CREATE TABLE forbidden(id INTEGER)", &[])
                .await[0]
                .is_err());
        });
    }

    #[test]
    fn federation_release_policy_matches_build() {
        assert!(ensure_federation_available().is_ok());
    }

    #[test]
    fn federated_direct_sql_updates_only_selected_target_and_returns_transaction_state() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            for (id,name,sql) in [("dml-target","Target","CREATE TABLE t(id integer PRIMARY KEY,label text)"),("dml-source","Source","CREATE TABLE input(id integer PRIMARY KEY,label text);INSERT INTO input VALUES(1,'one'),(2,'日本語')")] {
                let config:ConnConfig=serde_json::from_value(serde_json::json!({"id":id,"name":name,"kind":"sqlite","database":":memory:"})).unwrap();
                let mut session=Session::open(config).await.unwrap();for result in session.run_script(sql,&[]).await {result.unwrap();}
                *state.session_slot(id).await.lock().await=Some(session);
            }
            let sql="INSERT INTO \"Target\".main.t(id,label) SELECT id,label FROM \"Source\".main.input";
            let ids = vec!["dml-target".into(), "dml-source".into()];
            assert!(run_federated_inner(
                &state,
                "dml-source".into(),
                "wrong-target".into(),
                ids.clone(),
                sql.into(),
                vec![]
            )
            .await
            .is_err());
            let result = run_federated_inner(
                &state,
                "dml-target".into(),
                "direct-insert".into(),
                ids.clone(),
                sql.into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(
                matches!(&result.outcomes[0],StmtOutcome::Ok {result,..} if result.affected==2)
            );
            assert!(
                result
                    .connections
                    .iter()
                    .find(|c| c.id == "dml-target")
                    .unwrap()
                    .in_transaction
            );
            assert!(
                !result
                    .connections
                    .iter()
                    .find(|c| c.id == "dml-source")
                    .unwrap()
                    .in_transaction
            );
            let slot = state.session_slot("dml-target").await;
            let mut guard = slot.lock().await;
            let target = guard.as_mut().unwrap();
            assert_eq!(
                target
                    .run_script("SELECT COUNT(*) FROM t", &[])
                    .await
                    .remove(0)
                    .unwrap()
                    .rows[0][0],
                veqsql_core::Value::Int(2)
            );
            target.rollback().await.unwrap();
            assert_eq!(
                target
                    .run_script("SELECT COUNT(*) FROM t", &[])
                    .await
                    .remove(0)
                    .unwrap()
                    .rows[0][0],
                veqsql_core::Value::Int(0)
            );
        });
    }

    #[test]
    fn result_apply_preview_is_single_use_and_leaves_transaction_uncommitted() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"apply-test","name":"target","kind":"sqlite","database":":memory:"})).unwrap();
            let mut session = Session::open(config).await.unwrap();
            for result in session.run_script("CREATE TABLE t(id integer primary key,label text);INSERT INTO t VALUES(1,'old')", &[]).await { result.unwrap(); }
            let slot = state.session_slot("apply-test").await;
            *slot.lock().await = Some(session);
            let request = veqsql_core::result_apply::Request {
                namespace: Vec::new(),
                target_id: "apply-test".into(),
                table: "t".into(),
                operation: veqsql_core::result_apply::Operation::Update,
                keys: vec![0],
                result: QueryResult {
                    columns: vec!["id".into(), "label".into()],
                    rows: vec![vec![
                        veqsql_core::Value::Int(1),
                        veqsql_core::Value::Text("new".into()),
                    ]],
                    ..Default::default()
                },
            };
            let preview = prepare_result_apply_inner(&state, request.clone())
                .await
                .unwrap();
            assert_eq!(preview.rows, 1);
            assert!(apply_result_plan_approved_inner(
                &state,
                preview.token.clone(),
                2,
                "wrong-count".into()
            )
            .await
            .is_err());
            assert!(
                apply_result_plan_approved_inner(&state, preview.token, 1, "used".into())
                    .await
                    .is_err()
            );
            let preview = prepare_result_apply_inner(&state, request.clone())
                .await
                .unwrap();
            let result = apply_result_plan_approved_inner(
                &state,
                preview.token.clone(),
                1,
                "apply-execution".into(),
            )
            .await
            .unwrap();
            assert!(result.in_transaction);
            assert!(
                matches!(&result.outcomes[0],StmtOutcome::Ok {result,..} if result.affected == 1)
            );
            assert!(
                apply_result_plan_inner(&state, preview.token, "repeat".into())
                    .await
                    .is_err()
            );
            assert!(prepare_result_apply_inner(&state, request.clone())
                .await
                .is_err());
            slot.lock()
                .await
                .as_mut()
                .unwrap()
                .rollback()
                .await
                .unwrap();
            let mut guard = slot.lock().await;
            let check = guard
                .as_mut()
                .unwrap()
                .run_script("SELECT label FROM t", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(check.rows[0][0], veqsql_core::Value::Text("old".into()));
            assert!(prepare_result_apply_inner(&state, request.clone())
                .await
                .is_err()); // busy
            guard.as_mut().unwrap().config.read_only = true;
            drop(guard);
            assert!(prepare_result_apply_inner(&state, request).await.is_err());
        });
    }

    #[test]
    fn result_apply_rejects_expired_preview_and_changed_connection() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let config: ConnConfig = serde_json::from_value(serde_json::json!({"id":"apply-expiry","name":"target","kind":"sqlite","database":":memory:"})).unwrap();
            let slot = state.session_slot("apply-expiry").await;
            *slot.lock().await = Some(Session::open(config).await.unwrap());
            let request = veqsql_core::result_apply::Request {
                namespace: Vec::new(),
                target_id: "apply-expiry".into(),
                table: "t".into(),
                operation: veqsql_core::result_apply::Operation::Insert,
                keys: vec![],
                result: QueryResult {
                    columns: vec!["id".into()],
                    rows: vec![vec![veqsql_core::Value::Int(1)]],
                    ..Default::default()
                },
            };
            let preview = prepare_result_apply_inner(&state, request.clone())
                .await
                .unwrap();
            state
                .pending_applies
                .lock()
                .await
                .get_mut(&preview.token)
                .unwrap()
                .created = Instant::now() - Duration::from_secs(301);
            assert!(
                apply_result_plan_inner(&state, preview.token, "expired".into())
                    .await
                    .is_err()
            );
            let preview = prepare_result_apply_inner(&state, request).await.unwrap();
            slot.lock().await.as_mut().unwrap().config.name = "changed".into();
            assert!(
                apply_result_plan_inner(&state, preview.token, "changed".into())
                    .await
                    .is_err()
            );
            assert!(!slot.lock().await.as_ref().unwrap().in_transaction());
        });
    }

    #[cfg(all(windows, feature = "release-safe"))]
    #[test]
    fn release_limits_odbc_to_unambiguous_access_driver() {
        let mut config = ConnConfig {
            id: "release-test".into(),
            name: "test".into(),
            kind: veqsql_core::DbKind::Odbc,
            host: String::new(),
            port: None,
            database: String::new(),
            user: String::new(),
            odbc_conn_str: "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=C:\\test.accdb;"
                .into(),
            read_only: false,
            ssl_mode: None,
            ssl_root_cert: None, default_schema: None,
            password: None,
        };
        assert!(validate_release_connection(&config).is_ok());
        for text in [
            "DSN=oracle;",
            "Driver={Microsoft Access Driver (*.mdb, *.accdb)};DSN=oracle;",
            "Driver={Microsoft Access Driver (*.mdb, *.accdb)};Driver={Oracle};",
            "Driver={Other Microsoft Access Driver (*.mdb, *.accdb)};DBQ=x;",
        ] {
            config.odbc_conn_str = text.into();
            assert!(validate_release_connection(&config).is_err(), "{text}");
        }
        for text in ["Driver={Oracle Managed Provider};DBQ=//localhost:1521/FREEPDB1;SAFESQL_MODE={oracle-direct};", "Driver={Oracle in instantclient_23_26};DBQ=example;"] {
            config.odbc_conn_str=text.into();
            assert!(validate_release_connection(&config).is_ok());
        }
        config.odbc_conn_str = "Driver={Unsupported};DBQ=example;".into();
        let error =
            tauri::async_runtime::block_on(probe_connection(config.clone(), None)).unwrap_err();
        assert_eq!(error, RELEASE_ODBC_RESTRICTION);
        config.kind = veqsql_core::DbKind::Sqlite;
        assert!(validate_release_connection(&config).is_ok());
    }

    #[test]
    fn pending_postgres_cancel_does_not_block_other_executions() {
        tauri::async_runtime::block_on(async {
            let state = Arc::new(AppState::default());
            let flag = Arc::new(AtomicBool::new(false));
            let script = Arc::new(AtomicBool::new(false));
            state
                .register_execution("a", "one".into(), Some(flag.clone()), script.clone())
                .await;
            state
                .register_execution("b", "two".into(), None, Arc::new(AtomicBool::new(false)))
                .await;
            let pending = Arc::new(CancelRequestWait::default());
            {
                let mut active = state.active_sql.lock().await;
                let run = active.get_mut("a").unwrap();
                run.postgres_cancel_attempted = true;
                run.postgres_cancel_pending = Some(pending.clone());
                run.script.store(true, Ordering::Release);
            }
            let finished_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                finished_state
                    .finish_execution("a", &Some(flag), &script)
                    .await
            });
            std::thread::sleep(Duration::from_millis(30));
            assert!(state.execution_progress("a", "one").await.is_some());
            assert!(state.execution_progress("b", "two").await.is_some());
            assert_eq!(
                state.request_cancel("b", "two").await.unwrap(),
                "after_statement"
            );
            pending.complete(false);
            assert_eq!(task.await.unwrap(), (true, false));
            assert!(state.execution_progress("a", "one").await.is_none());
        });
    }

    #[test]
    fn abandoned_cancel_request_releases_waiters_as_failure() {
        let pending = Arc::new(CancelRequestWait::default());
        {
            let _completion = CancelRequestCompletion(pending.clone());
        }
        assert!(pending.finished());
        assert!(!pending.wait());
    }

    #[test]
    #[ignore = "専用PostgreSQLテストDBが必要"]
    fn postgres_cancel_timeout_does_not_block_other_connection() {
        tauri::async_runtime::block_on(async {
            use std::net::{TcpListener, TcpStream};
            use std::sync::mpsc;
            let port: u16 = std::env::var("SAFESQL_TEST_PG_PORT")
                .unwrap()
                .parse()
                .unwrap();
            let password = std::env::var("SAFESQL_TEST_PG_PASSWORD").unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let proxy_port = listener.local_addr().unwrap().port();
            let (accepted_tx, accepted_rx) = mpsc::channel();
            let proxy = std::thread::spawn(move || {
                let (client, _) = listener.accept().unwrap();
                let server = TcpStream::connect(("127.0.0.1", port)).unwrap();
                let mut client_read = client.try_clone().unwrap();
                let mut server_write = server.try_clone().unwrap();
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut client_read, &mut server_write);
                });
                std::thread::spawn(move || {
                    let mut server_read = server;
                    let mut client_write = client;
                    let _ = std::io::copy(&mut server_read, &mut client_write);
                });
                let (cancel_socket, _) = listener.accept().unwrap();
                accepted_tx.send(()).unwrap();
                std::thread::sleep(Duration::from_secs(7));
                drop(cancel_socket);
            });
            let config = ConnConfig {
                id: "pg-delay".into(),
                name: "pg-delay".into(),
                kind: veqsql_core::DbKind::Postgres,
                host: "127.0.0.1".into(),
                port: Some(proxy_port),
                database: "safesql_test".into(),
                user: "postgres".into(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: Some(password),
            };
            let mut monitor_config = config.clone();
            monitor_config.port = Some(port);
            let mut monitor = Session::open(monitor_config).await.unwrap();
            let state = Arc::new(AppState::default());
            *state.session_slot("pg-delay").await.lock().await =
                Some(Session::open(config).await.unwrap());
            federated_test_session(
                &state,
                "other",
                "Other",
                "CREATE TABLE t(id INTEGER); INSERT INTO t VALUES(42)",
            )
            .await;
            let sql_state = state.clone();
            let sql_task = tauri::async_runtime::spawn(async move {
                run_sql_inner(
                    &sql_state,
                    "pg-delay".into(),
                    "slow-sql".into(),
                    "SELECT pg_sleep(30); CREATE TABLE safesql_after_timeout(id INTEGER)".into(),
                    vec![],
                )
                .await
            });
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let check = monitor.run_script("SELECT count(*) FROM pg_stat_activity WHERE query='SELECT pg_sleep(30)' AND wait_event='PgSleep'", &[]).await.remove(0).unwrap();
                if check.rows == vec![vec![Value::Int(1)]] {
                    break;
                }
                assert!(Instant::now() < deadline, "長時間SQLの開始を確認できません");
                std::thread::sleep(Duration::from_millis(20));
            }
            let cancel_state = state.clone();
            let cancel_task = tauri::async_runtime::spawn(async move {
                cancel_state.request_cancel("pg-delay", "slow-sql").await
            });
            accepted_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let repeated_state = state.clone();
            let repeated = tauri::async_runtime::spawn(async move {
                repeated_state.request_cancel("pg-delay", "slow-sql").await
            });
            let started = Instant::now();
            let other = run_sql_inner(
                &state,
                "other".into(),
                "other-run".into(),
                "SELECT id FROM t".into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "停止通信待ちで別接続が停止しました"
            );
            assert!(
                matches!(&other.outcomes[0], StmtOutcome::Ok { result, .. } if result.rows == vec![vec![Value::Int(42)]])
            );
            assert!(state
                .execution_progress("pg-delay", "slow-sql")
                .await
                .is_some());
            assert_eq!(cancel_task.await.unwrap().unwrap(), "database_failed");
            assert_eq!(repeated.await.unwrap().unwrap(), "database_failed");
            let terminated = monitor.run_script("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE query='SELECT pg_sleep(30)' AND wait_event='PgSleep'", &[]).await.remove(0).unwrap();
            assert_eq!(terminated.rows, vec![vec![Value::Bool(true)]]);
            let outcome = sql_task.await.unwrap().unwrap();
            assert!(outcome.cancel_requested && outcome.transaction_state_uncertain);
            assert!(matches!(&outcome.outcomes[0], StmtOutcome::Err { .. }));
            assert_eq!(outcome.outcomes.len(), 1);
            let check = monitor
                .run_script("SELECT to_regclass('safesql_after_timeout') IS NULL", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(check.rows, vec![vec![Value::Bool(true)]]);
            let old = state
                .session_slot("pg-delay")
                .await
                .lock()
                .await
                .take()
                .unwrap();
            drop_blocking(old).await.unwrap();
            proxy.join().unwrap();
        });
    }

    #[test]
    fn postgres_cancel_racing_success_does_not_report_update_as_success() {
        tauri::async_runtime::block_on(async {
            let config = ConnConfig {
                id: "race".into(),
                name: "race".into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database: ":memory:".into(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut session = Session::open(config).await.unwrap();
            let mut outcomes = vec![StmtOutcome::Ok {
                result: QueryResult::default(),
                statement: "UPDATE t SET x=1".into(),
            }];
            mark_postgres_cancel_outcome(&mut session, &mut outcomes);
            assert!(session.transaction_state_uncertain());
            assert!(
                matches!(&outcomes[0], StmtOutcome::Err { statement, cancelled:false, .. } if statement == "UPDATE t SET x=1")
            );
        });
    }

    #[test]
    fn repeated_failed_postgres_stop_remains_failed() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let flag = Arc::new(AtomicBool::new(false));
            state
                .register_execution(
                    "db",
                    "run".into(),
                    Some(flag),
                    Arc::new(AtomicBool::new(false)),
                )
                .await;
            {
                let mut active = state.active_sql.lock().await;
                let running = active.get_mut("db").unwrap();
                running.postgres_cancel_attempted = true;
                running.postgres_cancel_failed = true;
            }
            assert_eq!(
                state.request_cancel("db", "run").await.unwrap(),
                "database_failed"
            );
            assert_eq!(
                state.request_cancel("db", "run").await.unwrap(),
                "database_failed"
            );
        });
    }

    #[test]
    #[ignore = "専用PostgreSQLテストDBが必要"]
    fn federated_postgres_lock_stop_targets_only_source() {
        tauri::async_runtime::block_on(async {
            let port: u16 = std::env::var("SAFESQL_TEST_PG_PORT")
                .unwrap()
                .parse()
                .unwrap();
            let password = std::env::var("SAFESQL_TEST_PG_PASSWORD").unwrap();
            let config = ConnConfig {
                id: "a".into(),
                name: "A".into(),
                kind: veqsql_core::DbKind::Postgres,
                host: "127.0.0.1".into(),
                port: Some(port),
                database: "safesql_test".into(),
                user: "postgres".into(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: Some(password),
            };
            let mut owner = Session::open(config.clone()).await.unwrap();
            for result in owner.run_script("CREATE TABLE safesql_join_lock(id integer); INSERT INTO safesql_join_lock VALUES(1)", &[]).await { result.unwrap(); }
            owner.begin().await.unwrap();
            owner
                .run_script("LOCK TABLE safesql_join_lock IN ACCESS EXCLUSIVE MODE", &[])
                .await
                .remove(0)
                .unwrap();
            let state = Arc::new(AppState::default());
            *state.session_slot("a").await.lock().await =
                Some(Session::open(config.clone()).await.unwrap());
            federated_test_session(
                &state,
                "b",
                "B",
                "CREATE TABLE t(id INTEGER); INSERT INTO t VALUES(1)",
            )
            .await;
            let task_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_federated_inner(
                    &task_state,
                    "b".into(),
                    "federated-pg-stop".into(),
                    vec!["b".into(), "a".into()],
                    "SELECT a.id FROM A.safesql_join_lock a JOIN B.t b ON a.id=b.id".into(),
                    vec![],
                )
                .await
            });
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let check = owner.run_script("SELECT count(*) FROM pg_locks WHERE relation='safesql_join_lock'::regclass AND NOT granted", &[]).await.remove(0).unwrap();
                if check.rows == vec![vec![Value::Int(1)]] {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "PostgreSQL取込のロック待ちを確認できません"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(state.request_cancel("b", "stale").await.is_err());
            let started = Instant::now();
            assert_eq!(
                state
                    .request_cancel("b", "federated-pg-stop")
                    .await
                    .unwrap(),
                "database"
            );
            let result = task.await.unwrap().unwrap();
            assert!(started.elapsed() < Duration::from_secs(10));
            assert!(result.cancel_requested && !result.cancel_after_statement);
            assert!(matches!(&result.outcomes[0], StmtOutcome::Err { .. }));
            assert!(
                result
                    .connections
                    .iter()
                    .find(|c| c.id == "a")
                    .unwrap()
                    .transaction_state_uncertain
            );
            assert!(
                !result
                    .connections
                    .iter()
                    .find(|c| c.id == "b")
                    .unwrap()
                    .transaction_state_uncertain
            );
            let sqlite = run_sql_inner(
                &state,
                "b".into(),
                "sqlite-after".into(),
                "SELECT id FROM t".into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(
                matches!(&sqlite.outcomes[0], StmtOutcome::Ok { result, .. } if result.rows == vec![vec![Value::Int(1)]])
            );
            let pg = run_sql_inner(
                &state,
                "a".into(),
                "pg-after".into(),
                "SELECT 1".into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(matches!(&pg.outcomes[0], StmtOutcome::Err { .. }));
            let old = state.session_slot("a").await.lock().await.take().unwrap();
            drop_blocking(old).await.unwrap();
            owner.rollback().await.unwrap();
            let mut fresh = Session::open(config).await.unwrap();
            let check = fresh
                .run_script("SELECT id FROM safesql_join_lock", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(check.rows, vec![vec![Value::Int(1)]]);
            fresh
                .run_script("DROP TABLE safesql_join_lock", &[])
                .await
                .remove(0)
                .unwrap();
        });
    }

    #[test]
    #[ignore = "専用PostgreSQLテストDBが必要"]
    fn postgres_cancel_locked_update_keeps_outcome_unknown() {
        tauri::async_runtime::block_on(async {
            let port: u16 = std::env::var("SAFESQL_TEST_PG_PORT")
                .unwrap()
                .parse()
                .unwrap();
            let password = std::env::var("SAFESQL_TEST_PG_PASSWORD").unwrap();
            let config = ConnConfig {
                id: "pg-locked".into(),
                name: "pg-locked".into(),
                kind: veqsql_core::DbKind::Postgres,
                host: "127.0.0.1".into(),
                port: Some(port),
                database: "safesql_test".into(),
                user: "postgres".into(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: Some(password),
            };
            let mut owner = Session::open(config.clone()).await.unwrap();
            for result in owner.run_script("CREATE TABLE safesql_stop_lock(id integer primary key, value integer); INSERT INTO safesql_stop_lock VALUES(1, 1),(2, 1)", &[]).await { result.unwrap(); }
            owner.begin().await.unwrap();
            owner
                .run_script("UPDATE safesql_stop_lock SET value=2 WHERE id=1", &[])
                .await
                .remove(0)
                .unwrap();
            let mut source = Session::open(config.clone()).await.unwrap();
            source.begin().await.unwrap();
            source
                .run_script("UPDATE safesql_stop_lock SET value=8 WHERE id=2", &[])
                .await
                .remove(0)
                .unwrap();
            let state = Arc::new(AppState::default());
            *state.session_slot("pg-locked").await.lock().await = Some(source);
            let task_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_sql_inner(&task_state, "pg-locked".into(), "locked-update".into(), "UPDATE safesql_stop_lock SET value=3 WHERE id=1; CREATE TABLE safesql_after_stop(id integer)".into(), vec![]).await
            });
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let check = owner.run_script("SELECT count(*) FROM pg_stat_activity WHERE query='UPDATE safesql_stop_lock SET value=3 WHERE id=1' AND wait_event_type='Lock'", &[]).await.remove(0).unwrap();
                if check.rows == vec![vec![Value::Int(1)]] {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "更新のロック待ちを確認できません"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            let started = Instant::now();
            assert_eq!(
                state
                    .request_cancel("pg-locked", "locked-update")
                    .await
                    .unwrap(),
                "database"
            );
            let outcome = task.await.unwrap().unwrap();
            assert!(started.elapsed() < Duration::from_secs(10));
            assert!(outcome.cancel_requested && outcome.transaction_state_uncertain);
            assert_eq!(outcome.outcomes.len(), 1);
            assert!(matches!(&outcome.outcomes[0], StmtOutcome::Err { .. }));
            let slot = state.session_slot("pg-locked").await;
            let mut old = slot.lock().await.take().unwrap();
            assert!(old.rollback().await.is_err());
            drop_blocking(old).await.unwrap();
            owner.rollback().await.unwrap();
            let mut fresh = Session::open(config).await.unwrap();
            let check = fresh.run_script("SELECT id, value, to_regclass('safesql_after_stop') IS NULL FROM safesql_stop_lock ORDER BY id", &[]).await.remove(0).unwrap();
            assert_eq!(
                check.rows,
                vec![
                    vec![Value::Int(1), Value::Int(1), Value::Bool(true)],
                    vec![Value::Int(2), Value::Int(1), Value::Bool(true)]
                ]
            );
            fresh
                .run_script("DROP TABLE safesql_stop_lock", &[])
                .await
                .remove(0)
                .unwrap();
        });
    }

    #[test]
    #[ignore = "専用PostgreSQLテストDBが必要"]
    fn postgres_cancel_through_tauri_stops_script_and_requires_reconnect() {
        tauri::async_runtime::block_on(async {
            let port: u16 = std::env::var("SAFESQL_TEST_PG_PORT")
                .unwrap()
                .parse()
                .unwrap();
            let password = std::env::var("SAFESQL_TEST_PG_PASSWORD").unwrap();
            let config = ConnConfig {
                id: "pg-stop".into(),
                name: "pg-stop".into(),
                kind: veqsql_core::DbKind::Postgres,
                host: "127.0.0.1".into(),
                port: Some(port),
                database: "safesql_test".into(),
                user: "postgres".into(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: Some(password),
            };
            let state = Arc::new(AppState::default());
            let source = Session::open(config.clone()).await.unwrap();
            *state.session_slot("pg-stop").await.lock().await = Some(source);
            let worker_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_sql_inner(
                    &worker_state,
                    "pg-stop".into(),
                    "pg-run".into(),
                    "SELECT pg_sleep(30); CREATE TABLE must_not_run (id integer)".into(),
                    vec![],
                )
                .await
            });
            let mut monitor = Session::open(config.clone()).await.unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let result = monitor.run_script("SELECT count(*) FROM pg_stat_activity WHERE query='SELECT pg_sleep(30)' AND state='active' AND wait_event='PgSleep'", &[]).await.remove(0).unwrap();
                if result.rows == vec![vec![Value::Int(1)]] {
                    break;
                }
                assert!(Instant::now() < deadline, "長時間SQLの開始を確認できません");
                std::thread::sleep(Duration::from_millis(20));
            }
            if std::env::var_os("SAFESQL_TEST_REQUIRE_TLS").is_some() {
                let encrypted = monitor.run_script("SELECT ssl FROM pg_stat_ssl JOIN pg_stat_activity USING (pid) WHERE query='SELECT pg_sleep(30)' AND wait_event='PgSleep'", &[]).await.remove(0).unwrap();
                assert_eq!(encrypted.rows, vec![vec![Value::Bool(true)]]);
            }
            assert!(state.request_cancel("pg-stop", "stale").await.is_err());
            assert_eq!(
                state.request_cancel("pg-stop", "pg-run").await.unwrap(),
                "database"
            );
            let outcome = task.await.unwrap().unwrap();
            assert!(outcome.cancel_requested && outcome.transaction_state_uncertain);
            assert_eq!(outcome.outcomes.len(), 1);
            assert!(matches!(&outcome.outcomes[0], StmtOutcome::Err { .. }));
            let refused = run_sql_inner(
                &state,
                "pg-stop".into(),
                "next".into(),
                "SELECT 1".into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(matches!(&refused.outcomes[0], StmtOutcome::Err { .. }));
            let check = monitor
                .run_script("SELECT to_regclass('must_not_run') IS NULL", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(check.rows, vec![vec![Value::Bool(true)]]);
            let slot = state.session_slot("pg-stop").await;
            let old = slot.lock().await.take().unwrap();
            drop_blocking(old).await.unwrap();
            let mut fresh = Session::open(config).await.unwrap();
            let check = fresh.run_script("SELECT 42", &[]).await.remove(0).unwrap();
            assert_eq!(check.rows, vec![vec![Value::Int(42)]]);
        });
    }

    #[cfg(all(windows, feature = "packaged-odbc-worker"))]
    #[test]
    fn packaged_worker_must_exist_next_to_application() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("VeqSQL.exe");
        assert!(packaged_worker_path(&app).is_err());
        let worker = dir.path().join("VeqSqlOdbcWorker.exe");
        std::fs::write(&worker, b"test").unwrap();
        assert_eq!(packaged_worker_path(&app).unwrap(), worker);
    }

    #[cfg(all(windows, feature = "packaged-odbc-worker"))]
    #[test]
    #[ignore = "専用Oracle DBと製品用ワーカーが必要"]
    fn packaged_oracle_stop_through_tauri_boundary() {
        tauri::async_runtime::block_on(async {
            let worker = std::env::var_os("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap();
            let directory = tempfile::tempdir().unwrap();
            std::fs::copy(worker, directory.path().join("VeqSqlOdbcWorker.exe")).unwrap();
            let app = directory.path().join("VeqSQL.exe");
            let config = ConnConfig {
                id: "oracle-package".into(),
                name: "oracle-package".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: "safesql_test".into(),
                odbc_conn_str:
                    "Driver={Oracle in instantclient_23_26};DBQ=//127.0.0.1:11521/FREEPDB1;".into(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: Some(password),
            };
            let mut session = open_packaged_odbc_session(config.clone(), &app)
                .await
                .unwrap();
            session
                .run_script(
                    "CREATE TABLE safesql_pack_stop (id NUMBER PRIMARY KEY)",
                    &[],
                )
                .await
                .remove(0)
                .unwrap();
            session.begin().await.unwrap();
            session
                .run_script("INSERT INTO safesql_pack_stop VALUES (1)", &[])
                .await
                .remove(0)
                .unwrap();
            let terminator = session.experimental_terminator().unwrap();
            let state = Arc::new(AppState::default());
            let slot = state.session_slot("oracle-package").await;
            *slot.lock().await = Some(session);
            let task_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_sql_inner(&task_state, "oracle-package".into(), "package-run".into(), "SELECT SUM(a.n*b.n) FROM (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) a CROSS JOIN (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) b; INSERT INTO safesql_pack_stop VALUES (2)".into(), vec![]).await
            });
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                if state
                    .execution_progress("oracle-package", "package-run")
                    .await
                    .is_some_and(|p| p.statement_index == 1)
                {
                    break;
                }
                assert!(Instant::now() < deadline, "実行中のSQLを確認できません");
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_secs(1));
            assert_eq!(
                state
                    .request_cancel("oracle-package", "package-run")
                    .await
                    .unwrap(),
                "database"
            );
            let finished = Arc::new(AtomicBool::new(false));
            let watcher = finished.clone();
            let watchdog = std::thread::spawn(move || {
                for _ in 0..150 {
                    if watcher.load(Ordering::Acquire) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = terminator.terminate();
            });
            let result = task.await.unwrap().unwrap();
            finished.store(true, Ordering::Release);
            watchdog.join().unwrap();
            assert!(result.cancel_requested && result.transaction_state_uncertain);
            assert_eq!(result.outcomes.len(), 1);
            assert!(matches!(&result.outcomes[0], StmtOutcome::Err { .. }));
            let mut old = slot.lock().await.take().unwrap();
            close_session(&mut old).await.unwrap();
            drop_blocking(old).await.unwrap();
            let mut fresh = open_packaged_odbc_session(config, &app).await.unwrap();
            let check = fresh
                .run_script("SELECT id FROM safesql_pack_stop", &[])
                .await
                .remove(0)
                .unwrap();
            assert!(check.rows.is_empty());
            assert!(check
                .warnings
                .iter()
                .any(|warning| warning == veqsql_core::types::ORACLE_WORKER_TEXT_WARNING));
            fresh
                .run_script("DROP TABLE safesql_pack_stop PURGE", &[])
                .await
                .remove(0)
                .unwrap();
            close_session(&mut fresh).await.unwrap();
        });
    }

    #[cfg(all(windows, feature = "packaged-odbc-worker"))]
    #[test]
    #[ignore = "専用Oracle DBと製品用ワーカーが必要"]
    fn packaged_oracle_unicode_input_integrity() {
        tauri::async_runtime::block_on(async {
            let worker = std::env::var_os("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap();
            let directory = tempfile::tempdir().unwrap();
            std::fs::copy(worker, directory.path().join("VeqSqlOdbcWorker.exe")).unwrap();
            let app = directory.path().join("VeqSQL.exe");
            let config = ConnConfig {
                id: "oracle-input".into(),
                name: "oracle-input".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: "safesql_test".into(),
                odbc_conn_str:
                    "Driver={Oracle in instantclient_23_26};DBQ=//127.0.0.1:11521/FREEPDB1;".into(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: Some(password),
            };
            let mut session = open_packaged_odbc_session(config, &app).await.unwrap();
            session
                .run_script(
                    "CREATE TABLE safesql_input_test (id NUMBER(9), label VARCHAR2(100 BYTE))",
                    &[],
                )
                .await
                .remove(0)
                .unwrap();
            session.begin().await.unwrap();
            session
                .run_script("INSERT INTO safesql_input_test VALUES (1,'日本語😀')", &[])
                .await
                .remove(0)
                .unwrap();
            let parameter = Param {
                name: "text".into(),
                ty: veqsql_core::types::ParamType::Text,
                value: Some("日本語😀".into()),
            };
            session
                .run_script(
                    "INSERT INTO safesql_input_test VALUES (2,:text)",
                    &[parameter],
                )
                .await
                .remove(0)
                .unwrap();
            let result = session.run_script("SELECT id, CASE WHEN label=UNISTR('\\65E5\\672C\\8A9E\\D83D\\DE00') THEN 1 ELSE 0 END FROM safesql_input_test ORDER BY id", &[]).await.remove(0).unwrap();
            assert_eq!(result.rows.len(), 2);
            eprintln!(
                "oracle_input_literal_exact={}; parameter_exact={}",
                result.rows[0][1].display() == "1",
                result.rows[1][1].display() == "1"
            );
            assert_eq!(
                result.rows[0][1].display(),
                "1",
                "SQL literal was not stored exactly"
            );
            assert_eq!(
                result.rows[1][1].display(),
                "1",
                "bound text was not stored exactly"
            );
            session.rollback().await.unwrap();
            assert!(session
                .run_script("SELECT id FROM safesql_input_test", &[])
                .await
                .remove(0)
                .unwrap()
                .rows
                .is_empty());
            session
                .run_script("DROP TABLE safesql_input_test PURGE", &[])
                .await
                .remove(0)
                .unwrap();
            close_session(&mut session).await.unwrap();
        });
    }

    #[cfg(all(windows, feature = "packaged-odbc-worker"))]
    #[test]
    #[ignore = "専用Oracle DBと製品用ワーカーが必要"]
    fn packaged_oracle_precision_through_excel() {
        use calamine::{Data, Reader, Xlsx};
        tauri::async_runtime::block_on(async {
            let worker = std::env::var_os("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap();
            let directory = tempfile::tempdir().unwrap();
            std::fs::copy(worker, directory.path().join("VeqSqlOdbcWorker.exe")).unwrap();
            let app = directory.path().join("VeqSQL.exe");
            let config = ConnConfig {
                id: "oracle-numeric".into(),
                name: "oracle-numeric".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: "safesql_test".into(),
                odbc_conn_str:
                    "Driver={Oracle in instantclient_23_26};DBQ=//127.0.0.1:11521/FREEPDB1;".into(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: Some(password),
            };
            let mut session = open_packaged_odbc_session(config.clone(), &app)
                .await
                .unwrap();
            for result in session.run_script("CREATE TABLE safesql_pack_num (id NUMBER(19), amount NUMBER(38,10), missing NUMBER(38,10), label VARCHAR2(40)); INSERT INTO safesql_pack_num VALUES (9007199254740993, 1234567890123456789012345678.1234567891, NULL, '日本語'); INSERT INTO safesql_pack_num (id) VALUES (-9223372036854775808); INSERT INTO safesql_pack_num (id) VALUES (9223372036854775807); INSERT INTO safesql_pack_num (id,label) VALUES (3,UNISTR('\\65E5\\672C\\8A9E'))", &[]).await { result.unwrap(); }
            let text = Param {
                name: "text".into(),
                ty: veqsql_core::types::ParamType::Text,
                value: Some("日本語".into()),
            };
            session
                .run_script(
                    "INSERT INTO safesql_pack_num (id,label) VALUES (4,:text)",
                    &[text],
                )
                .await
                .remove(0)
                .unwrap();
            for (label, sql, params) in [
                ("id", "SELECT id FROM safesql_pack_num", vec![]),
                ("amount", "SELECT amount FROM safesql_pack_num", vec![]),
                ("null", "SELECT missing FROM safesql_pack_num", vec![]),
                (
                    "bound",
                    "SELECT id FROM safesql_pack_num WHERE id=:wanted",
                    vec![Param {
                        name: "wanted".into(),
                        ty: veqsql_core::types::ParamType::Int,
                        value: Some("9007199254740993".into()),
                    }],
                ),
            ] {
                let mut probe = open_packaged_odbc_session(config.clone(), &app)
                    .await
                    .unwrap();
                let result = probe.run_script(sql, &params).await.remove(0);
                eprintln!("oracle_numeric_probe={label}; success={}", result.is_ok());
                close_session(&mut probe).await.unwrap();
            }
            for id in [3, 4, 9007199254740993i64] {
                let parameter = Param {
                    name: "wanted".into(),
                    ty: veqsql_core::types::ParamType::Int,
                    value: Some(id.to_string()),
                };
                let diagnostic = session
                    .run_script(
                        "SELECT DUMP(label,1016),label FROM safesql_pack_num WHERE id=:wanted",
                        &[parameter],
                    )
                    .await
                    .remove(0)
                    .unwrap();
                eprintln!(
                    "oracle_text_probe={id}; dump={}; text={}",
                    diagnostic.rows[0][0].display(),
                    diagnostic.rows[0][1].display()
                );
                assert_eq!(diagnostic.rows[0][1], Value::Text("日本語".into()));
            }
            session
                .run_script(
                    "INSERT INTO safesql_pack_num (id,label) VALUES (5,UNISTR('\\D83D\\DE00'))",
                    &[],
                )
                .await
                .remove(0)
                .unwrap();
            let supplementary = session
                .run_script("SELECT label FROM safesql_pack_num WHERE id=5", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(supplementary.rows[0][0], Value::Text("😀".into()));
            let state = AppState::default();
            *state.session_slot("oracle-numeric").await.lock().await = Some(session);
            let parameter = Param {
                name: "wanted".into(),
                ty: veqsql_core::types::ParamType::Int,
                value: Some("9007199254740993".into()),
            };
            let outcome = run_sql_inner(
                &state,
                "oracle-numeric".into(),
                "number-run".into(),
                "SELECT id,amount,missing,label FROM safesql_pack_num WHERE id=:wanted".into(),
                vec![parameter],
            )
            .await
            .unwrap();
            let result = match outcome.outcomes.into_iter().next().unwrap() {
                StmtOutcome::Ok { result, .. } => result,
                StmtOutcome::Err { message, .. } => panic!("Oracle数値取得失敗: {message}"),
            };
            let restored: QueryResult =
                serde_json::from_value(serde_json::to_value(&result).unwrap()).unwrap();
            assert_eq!(restored.rows.len(), 1);
            assert_eq!(restored.rows[0][0].display(), "9007199254740993");
            assert_eq!(
                restored.rows[0][1].display(),
                "1234567890123456789012345678.1234567891"
            );
            assert_eq!(restored.rows[0][2], Value::Null);
            assert_eq!(restored.rows[0][3], Value::Text("日本語".into()));
            for expected in ["-9223372036854775808", "9223372036854775807"] {
                let parameter = Param {
                    name: "wanted".into(),
                    ty: veqsql_core::types::ParamType::Int,
                    value: Some(expected.into()),
                };
                let boundary = run_sql_inner(
                    &state,
                    "oracle-numeric".into(),
                    "boundary-run".into(),
                    "SELECT id FROM safesql_pack_num WHERE id=:wanted".into(),
                    vec![parameter],
                )
                .await
                .unwrap();
                assert!(
                    matches!(&boundary.outcomes[0], StmtOutcome::Ok { result, .. } if result.rows.len() == 1 && result.rows[0][0].display() == expected)
                );
            }
            let bytes = excel::to_xlsx_bytes(&[("Oracle".into(), restored)]).unwrap();
            let mut book: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes)).unwrap();
            let sheet = book.worksheet_range("Oracle").unwrap();
            for expected in [
                "9007199254740993",
                "1234567890123456789012345678.1234567891",
                "日本語",
            ] {
                assert!(
                    sheet
                        .rows()
                        .flatten()
                        .any(|cell| cell == &Data::String(expected.into())),
                    "Excelに値がありません"
                );
            }
            let slot = state.session_slot("oracle-numeric").await;
            let mut guard = slot.lock().await;
            let session = guard.as_mut().unwrap();
            session
                .run_script("DROP TABLE safesql_pack_num PURGE", &[])
                .await
                .remove(0)
                .unwrap();
            close_session(session).await.unwrap();
        });
    }

    #[cfg(all(windows, feature = "packaged-odbc-worker"))]
    #[test]
    #[ignore = "専用Accessファイルと製品用ワーカーが必要"]
    fn packaged_access_comparison_evidence_preserves_transaction() {
        use calamine::{Data, Reader, Xlsx};
        use std::io::BufReader;
        tauri::async_runtime::block_on(async {
            let worker = std::env::var_os("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let access = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
            let directory = tempfile::tempdir().unwrap();
            std::fs::copy(worker, directory.path().join("VeqSqlOdbcWorker.exe")).unwrap();
            let app = directory.path().join("VeqSQL.exe");
            let config = ConnConfig {
                id: "access-compare".into(),
                name: "専用Access".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={access};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut session = open_packaged_odbc_session(config, &app).await.unwrap();
            for result in session.run_script("CREATE TABLE safesql_comp (id LONG, label TEXT(40)); INSERT INTO safesql_comp VALUES (1,'変更前')", &[]).await { result.unwrap(); }
            session.begin().await.unwrap();
            let state = AppState::default();
            *state.session_slot("access-compare").await.lock().await = Some(session);
            let select = "SELECT id,label FROM safesql_comp WHERE id=1";
            let first = run_sql_inner(
                &state,
                "access-compare".into(),
                "before".into(),
                format!("{select}; UPDATE safesql_comp SET label='変更後' WHERE id=1"),
                vec![],
            )
            .await
            .unwrap();
            assert!(first.in_transaction && !first.transaction_state_uncertain);
            let before = match &first.outcomes[0] {
                StmtOutcome::Ok { result, .. } => result.clone(),
                _ => panic!("before SELECT failed"),
            };
            assert!(
                matches!(&first.outcomes[1], StmtOutcome::Ok { result, .. } if result.affected == 1)
            );
            let rerun = run_sql_inner_mode(
                &state,
                "access-compare".into(),
                "after".into(),
                String::new(),
                vec![],
                Some(ComparisonReplay::Legacy(vec![select.into()])),
            )
            .await
            .unwrap();
            assert!(rerun.in_transaction && !rerun.transaction_state_uncertain);
            let after = match &rerun.outcomes[0] {
                StmtOutcome::Ok { result, .. } => result.clone(),
                _ => panic!("after SELECT failed"),
            };
            assert_eq!(before.rows[0][1], Value::Text("変更前".into()));
            assert_eq!(after.rows[0][1], Value::Text("変更後".into()));
            assert_eq!(
                compare_evidence(before.clone(), after.clone(), vec![0])
                    .unwrap()
                    .before[0]
                    .changed,
                [false, true]
            );
            let path = directory.path().join("evidence.xlsx");
            export_evidence(
                vec![excel::EvidencePair {
                    title: "access".into(),
                    before,
                    after,
                    keys: vec![0],
                }],
                true,
                vec![excel::ExportMetadata {
                    connection: "専用Access".into(),
                    database: "test".into(),
                    kind: "Access".into(),
                    sql: None,
                }],
                path.to_string_lossy().into_owned(),
                None,
            )
            .unwrap();
            if let Some(target) = std::env::var_os("SAFESQL_TEST_EVIDENCE_XLSX") {
                let mut output = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(target)
                    .unwrap();
                std::io::copy(&mut std::fs::File::open(&path).unwrap(), &mut output).unwrap();
            }
            let mut book: Xlsx<_> =
                Xlsx::new(BufReader::new(std::fs::File::open(&path).unwrap())).unwrap();
            let sheet = book.worksheet_range("access").unwrap();
            assert_eq!(
                sheet.get_value((4, 2)),
                Some(&Data::String("変更前".into()))
            );
            assert_eq!(
                sheet.get_value((5, 2)),
                Some(&Data::String("変更後".into()))
            );
            let slot = state.session_slot("access-compare").await;
            let mut guard = slot.lock().await;
            let session = guard.as_mut().unwrap();
            session.rollback().await.unwrap();
            let restored = session.run_script(select, &[]).await.remove(0).unwrap();
            assert_eq!(restored.rows[0][1], Value::Text("変更前".into()));
            session.experimental_shutdown().await.unwrap();
        });
    }

    #[cfg(all(windows, feature = "packaged-odbc-worker"))]
    #[test]
    #[ignore = "専用Accessファイルと製品用ワーカーが必要"]
    fn packaged_access_session_uses_adjacent_worker() {
        tauri::async_runtime::block_on(async {
            let worker = std::env::var_os("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let access = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
            let directory = tempfile::tempdir().unwrap();
            std::fs::copy(worker, directory.path().join("VeqSqlOdbcWorker.exe")).unwrap();
            let app = directory.path().join("VeqSQL.exe");
            let config = ConnConfig {
                id: "package-test".into(),
                name: "package-test".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={access};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut session = open_packaged_odbc_session(config, &app).await.unwrap();
            assert!(session.experimental_terminator().is_some());
            session.begin().await.unwrap();
            session
                .run_script("UPDATE items SET id=99 WHERE id=0", &[])
                .await
                .remove(0)
                .unwrap();
            session.rollback().await.unwrap();
            let result = session
                .run_script("SELECT id FROM items WHERE id=0", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(result.rows, vec![vec![Value::Int(0)]]);
            assert!(!result
                .warnings
                .iter()
                .any(|warning| warning == veqsql_core::types::ORACLE_WORKER_TEXT_WARNING));
            session.experimental_shutdown().await.unwrap();
        });
    }

    #[cfg(all(windows, feature = "packaged-odbc-worker"))]
    #[test]
    #[ignore = "専用Accessファイルと製品用ワーカーが必要"]
    fn packaged_access_federation_uses_same_transaction() {
        tauri::async_runtime::block_on(async {
            let worker = std::env::var_os("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let access_path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
            let directory = tempfile::tempdir().unwrap();
            std::fs::copy(worker, directory.path().join("VeqSqlOdbcWorker.exe")).unwrap();
            let app = directory.path().join("VeqSQL.exe");
            let config = ConnConfig {
                id: "a".into(),
                name: "A".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={access_path};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut access = open_packaged_odbc_session(config, &app).await.unwrap();
            access.begin().await.unwrap();
            access
                .run_script("UPDATE items SET id=99 WHERE id=0", &[])
                .await
                .remove(0)
                .unwrap();
            let state = AppState::default();
            *state.session_slot("a").await.lock().await = Some(access);
            federated_test_session(
                &state,
                "b",
                "B",
                "CREATE TABLE t(id INTEGER, label TEXT); INSERT INTO t VALUES(99,'一致')",
            )
            .await;
            let result = run_federated_inner(
                &state,
                "a".into(),
                "packaged-join".into(),
                vec!["a".into(), "b".into()],
                "SELECT a.id,b.label FROM A.items a JOIN B.t b ON a.id=b.id".into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(
                result
                    .connections
                    .iter()
                    .find(|c| c.id == "a")
                    .unwrap()
                    .in_transaction
            );
            assert!(
                matches!(&result.outcomes[0], StmtOutcome::Ok { result, .. } if result.rows == vec![vec![Value::Int(99), Value::Text("一致".into())]])
            );
            let slot = state.session_slot("a").await;
            let mut guard = slot.lock().await;
            let access = guard.as_mut().unwrap();
            access.rollback().await.unwrap();
            let after = access
                .run_script("SELECT id FROM items WHERE id=0", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(after.rows, vec![vec![Value::Int(0)]]);
            access.experimental_shutdown().await.unwrap();
        });
    }

    #[cfg(all(windows, feature = "packaged-odbc-worker"))]
    #[test]
    #[ignore = "専用Accessファイルと製品用ワーカーが必要"]
    fn packaged_access_federation_stop_marks_state_unknown() {
        tauri::async_runtime::block_on(async {
            let worker = std::env::var_os("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let access_path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
            let directory = tempfile::tempdir().unwrap();
            std::fs::copy(worker, directory.path().join("VeqSqlOdbcWorker.exe")).unwrap();
            let config = ConnConfig {
                id: "a".into(),
                name: "A".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={access_path};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let access = open_packaged_odbc_session(config, &directory.path().join("VeqSQL.exe"))
                .await
                .unwrap();
            let state = Arc::new(AppState::default());
            *state.session_slot("a").await.lock().await = Some(access);
            let worker_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_federated_inner(
                    &worker_state,
                    "a".into(),
                    "access-stage-stop".into(),
                    vec!["a".into()],
                    "SELECT COUNT(*) FROM A.stage_many".into(),
                    vec![],
                )
                .await
            });
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                if state
                    .execution_progress("a", "access-stage-stop")
                    .await
                    .is_some_and(|p| p.federated_stage == Some("loading"))
                {
                    break;
                }
                assert!(Instant::now() < deadline, "取込開始を確認できません");
                std::thread::sleep(Duration::from_millis(2));
            }
            assert_eq!(
                state
                    .request_cancel("a", "access-stage-stop")
                    .await
                    .unwrap(),
                "database"
            );
            let result = task.await.unwrap().unwrap();
            assert!(result.cancel_requested && !result.cancel_after_statement);
            assert!(matches!(&result.outcomes[0], StmtOutcome::Err { .. }));
            assert!(result.connections[0].transaction_state_uncertain);
            let slot = state.session_slot("a").await;
            let mut guard = slot.lock().await;
            guard
                .as_mut()
                .unwrap()
                .experimental_discard()
                .await
                .unwrap();
        });
    }

    async fn prepared_federated_fixture() -> (AppState, FederatedPreview) {
        let state = AppState::default();
        federated_test_session(
            &state,
            "a",
            "Target",
            "CREATE TABLE t(id INTEGER PRIMARY KEY,label TEXT)",
        )
        .await;
        federated_test_session(&state,"b","Source","CREATE TABLE t(id INTEGER PRIMARY KEY,label TEXT); INSERT INTO t VALUES(1,'日本語'),(2,'二行目')").await;
        let result = run_federated_inner_mode(
            &state,
            "a".into(),
            "preview".into(),
            vec!["a".into(), "b".into()],
            "INSERT INTO Target.t(id,label) SELECT id,label FROM Source.t".into(),
            vec![],
            FederatedAction::Preview,
        )
        .await
        .unwrap();
        assert!(result.outcomes.is_empty());
        assert!(result.connections.iter().all(|state| !state.in_transaction));
        (state, result.preview.unwrap())
    }
    async fn assert_federated_target_unchanged(state: &AppState) {
        let slot = state.session_slot("a").await;
        let mut guard = slot.lock().await;
        let session = guard.as_mut().unwrap();
        assert!(!session.in_transaction());
        let result = session
            .run_script("SELECT id FROM t", &[])
            .await
            .remove(0)
            .unwrap();
        assert!(result.rows.is_empty());
    }
    #[test]
    fn federated_approval_checks_count_and_consumes_invalid_tokens() {
        tauri::async_runtime::block_on(async {
            let (state, preview) = prepared_federated_fixture().await;
            assert_eq!(preview.rows, 2);
            assert_federated_target_unchanged(&state).await;
            assert!(apply_federated_plan_inner(
                &state,
                "a".into(),
                preview.token.clone(),
                1,
                "apply".into()
            )
            .await
            .is_err());
            assert!(apply_federated_plan_inner(
                &state,
                "a".into(),
                preview.token,
                2,
                "retry".into()
            )
            .await
            .is_err());
            assert_federated_target_unchanged(&state).await;
        });
    }
    #[test]
    fn federated_approved_plan_runs_once_and_waits_for_commit() {
        tauri::async_runtime::block_on(async {
            let (state, preview) = prepared_federated_fixture().await;
            let result = apply_federated_plan_inner(
                &state,
                "a".into(),
                preview.token.clone(),
                2,
                "apply".into(),
            )
            .await
            .unwrap();
            assert!(matches!(&result.outcomes[0],StmtOutcome::Ok{result,..}if result.affected==2));
            assert!(result
                .connections
                .iter()
                .any(|state| state.id == "a" && state.in_transaction));
            assert!(apply_federated_plan_inner(
                &state,
                "a".into(),
                preview.token,
                2,
                "retry".into()
            )
            .await
            .is_err());
            let slot = state.session_slot("a").await;
            slot.lock()
                .await
                .as_mut()
                .unwrap()
                .rollback()
                .await
                .unwrap();
            assert_federated_target_unchanged(&state).await;
        });
    }
    #[test]
    fn federated_approval_rejects_wrong_target() {
        tauri::async_runtime::block_on(async {
            let (state, preview) = prepared_federated_fixture().await;
            assert!(apply_federated_plan_inner(
                &state,
                "b".into(),
                preview.token,
                2,
                "wrong".into()
            )
            .await
            .is_err());
            assert_federated_target_unchanged(&state).await;
        });
    }
    #[test]
    fn federated_approval_expires_without_modifying_the_database() {
        tauri::async_runtime::block_on(async {
            let (state, preview) = prepared_federated_fixture().await;
            state
                .pending_federated
                .lock()
                .await
                .get_mut(&preview.token)
                .unwrap()
                .created = Instant::now() - Duration::from_secs(301);
            assert!(apply_federated_plan_inner(
                &state,
                "a".into(),
                preview.token,
                2,
                "expired".into()
            )
            .await
            .is_err());
            assert_federated_target_unchanged(&state).await;
        });
    }
    #[test]
    fn federated_approval_rejects_reconnected_sources_and_changed_permissions() {
        tauri::async_runtime::block_on(async {
            let (state, preview) = prepared_federated_fixture().await;
            federated_test_session(
                &state,
                "b",
                "Source",
                "CREATE TABLE t(id INTEGER PRIMARY KEY,label TEXT)",
            )
            .await;
            assert!(apply_federated_plan_inner(
                &state,
                "a".into(),
                preview.token,
                2,
                "reconnect".into()
            )
            .await
            .is_err());
            assert_federated_target_unchanged(&state).await;
            let (state, preview) = prepared_federated_fixture().await;
            let slot = state.session_slot("a").await;
            slot.lock().await.as_mut().unwrap().config.read_only = true;
            assert!(apply_federated_plan_inner(
                &state,
                "a".into(),
                preview.token,
                2,
                "readonly".into()
            )
            .await
            .is_err());
            assert_federated_target_unchanged(&state).await;
        });
    }
    async fn federated_test_session(state: &AppState, id: &str, name: &str, setup: &str) {
        let config = ConnConfig {
            id: id.into(),
            name: name.into(),
            kind: veqsql_core::DbKind::Sqlite,
            host: String::new(),
            port: None,
            database: ":memory:".into(),
            user: String::new(),
            odbc_conn_str: String::new(),
            read_only: false,
            ssl_mode: None,
            ssl_root_cert: None, default_schema: None,
            password: None,
        };
        let mut session = Session::open(config).await.unwrap();
        for result in session.run_script(setup, &[]).await {
            result.unwrap();
        }
        *state.session_slot(id).await.lock().await = Some(session);
    }

    #[cfg(all(windows, feature = "experimental-odbc-worker"))]
    #[test]
    #[ignore = "専用Accessファイルと停止遅延を有効にした試作ワーカーが必要"]
    fn experimental_federated_force_checks_target_and_marks_unknown() {
        tauri::async_runtime::block_on(async {
            let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
            let config = ConnConfig {
                id: "a".into(),
                name: "A".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut access = open_experimental_access_session(config, std::path::Path::new(&exe))
                .await
                .unwrap();
            access.begin().await.unwrap();
            access
                .run_script("UPDATE items SET id=99 WHERE id=0", &[])
                .await
                .remove(0)
                .unwrap();
            let state = Arc::new(AppState::default());
            *state.session_slot("a").await.lock().await = Some(access);
            federated_test_session(
                &state,
                "b",
                "B",
                "CREATE TABLE t(id INTEGER); INSERT INTO t VALUES(1)",
            )
            .await;
            let worker_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_federated_inner(
                    &worker_state,
                    "a".into(),
                    "force-stage".into(),
                    vec!["a".into(), "b".into()],
                    "SELECT COUNT(*) FROM A.stage_many a JOIN B.t b ON a.id=b.id".into(),
                    vec![],
                )
                .await
            });
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                if state
                    .active_sql
                    .lock()
                    .await
                    .get("a")
                    .and_then(|run| run.federated_force.as_ref())
                    .and_then(|force| force.activity.current())
                    .is_some()
                {
                    break;
                }
                assert!(Instant::now() < deadline, "取込開始を確認できません");
                std::thread::sleep(Duration::from_millis(2));
            }
            assert_eq!(
                state.request_cancel("a", "force-stage").await.unwrap(),
                "database"
            );
            let target = loop {
                if let Some(target) = state.federated_force_target("a", "force-stage").await {
                    break target;
                }
                assert!(Instant::now() < deadline, "停止対象を確認できません");
                std::thread::sleep(Duration::from_millis(2));
            };
            assert_eq!(target.source_id, "a");
            assert!(state
                .request_federated_termination("a", "force-stage", "b", &target.generation)
                .await
                .is_err());
            assert!(state
                .request_federated_termination("a", "force-stage", "a", "999999")
                .await
                .is_err());
            assert_eq!(
                state
                    .request_federated_termination("a", "force-stage", "a", &target.generation)
                    .await
                    .unwrap(),
                "requested"
            );
            let result = task.await.unwrap().unwrap();
            assert!(result.cancel_requested);
            assert!(matches!(&result.outcomes[0], StmtOutcome::Err { .. }));
            assert!(
                result
                    .connections
                    .iter()
                    .find(|c| c.id == "a")
                    .unwrap()
                    .transaction_state_uncertain
            );
            assert!(
                !result
                    .connections
                    .iter()
                    .find(|c| c.id == "b")
                    .unwrap()
                    .transaction_state_uncertain
            );
            let session = state.session_slot("a").await.lock().await.take().unwrap();
            drop_blocking(session).await.unwrap();
        });
    }

    #[test]
    fn federated_names_resolve_without_exposing_credentials() {
        let make = |id: &str, name: &str| ConnConfig {
            id: id.into(),
            name: name.into(),
            kind: veqsql_core::DbKind::Sqlite,
            host: String::new(),
            port: None,
            database: ":memory:".into(),
            user: String::new(),
            odbc_conn_str: String::new(),
            read_only: false,
            ssl_mode: None,
            ssl_root_cert: None, default_schema: None,
            password: None,
        };
        let configs = vec![make("a", "営業DB"), make("b", "Staff")];
        let sql = "SELECT * FROM \"営業DB\".users a JOIN staff.people b ON a.id=b.id JOIN staff.other c ON b.id=c.id";
        assert_eq!(
            resolve_federated_source_ids(sql, &configs).unwrap(),
            vec!["a", "b"]
        );
        assert!(resolve_federated_source_ids(sql, &configs[..1]).is_err());
        let mut ambiguous = configs.clone();
        ambiguous.push(make("c", "STAFF"));
        assert!(resolve_federated_source_ids(sql, &ambiguous).is_err());
        let mut conflicting = configs.clone();
        conflicting[1].id = "a".into();
        assert!(resolve_federated_source_ids(sql, &conflicting).is_err());
        assert_eq!(
            resolve_federated_source_ids("DELETE FROM staff.people WHERE id=1", &configs).unwrap(),
            vec!["b"]
        );
    }

    #[test]
    fn federated_boundary_joins_and_rejects_busy_and_invalid_sources() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            federated_test_session(&state, "a", "営業DB", "CREATE TABLE users(id INTEGER, name TEXT); INSERT INTO users VALUES(1,'日本語'),(2,'未一致')").await;
            federated_test_session(
                &state,
                "b",
                "人事DB",
                "CREATE TABLE staff(id INTEGER, role TEXT); INSERT INTO staff VALUES(1,'担当')",
            )
            .await;
            let sql =
                "SELECT a.name,b.role FROM \"営業DB\".users a JOIN \"人事DB\".staff b ON a.id=b.id";
            let ids = vec!["a".into(), "b".into()];
            let result = run_federated_inner(
                &state,
                "a".into(),
                "join-1".into(),
                ids.clone(),
                sql.into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(
                matches!(&result.outcomes[0], StmtOutcome::Ok { result, .. } if result.rows == vec![vec![Value::Text("日本語".into()), Value::Text("担当".into())]])
            );
            assert_eq!(result.connections.len(), 2);
            assert!(result
                .connections
                .iter()
                .all(|c| !c.in_transaction && !c.transaction_state_uncertain));
            let busy = state.session_slot("b").await;
            let held = busy.lock().await;
            assert!(run_federated_inner(
                &state,
                "a".into(),
                "busy".into(),
                ids.clone(),
                sql.into(),
                vec![]
            )
            .await
            .is_err());
            assert!(state.request_cancel("a", "busy").await.is_err());
            drop(held);
            assert!(run_federated_inner(
                &state,
                "a".into(),
                "missing".into(),
                vec!["a".into()],
                sql.into(),
                vec![]
            )
            .await
            .is_err());
            assert!(run_federated_inner(
                &state,
                "a".into(),
                "duplicate".into(),
                vec!["a".into(), "a".into()],
                sql.into(),
                vec![]
            )
            .await
            .is_err());
            let again = run_sql_inner(
                &state,
                "a".into(),
                "after".into(),
                "SELECT COUNT(*) FROM users".into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(
                matches!(&again.outcomes[0], StmtOutcome::Ok { result, .. } if result.rows[0][0] == Value::Int(2))
            );
        });
    }

    #[test]
    fn federated_boundary_stop_preserves_source_transaction() {
        tauri::async_runtime::block_on(async {
            let state = Arc::new(AppState::default());
            let setup = "CREATE TABLE items(id INTEGER); WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<30000) INSERT INTO items SELECT x FROM n";
            federated_test_session(&state, "a", "A", setup).await;
            federated_test_session(&state, "b", "B", setup).await;
            state
                .session_slot("a")
                .await
                .lock()
                .await
                .as_mut()
                .unwrap()
                .begin()
                .await
                .unwrap();
            let worker_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_federated_inner(
                    &worker_state,
                    "a".into(),
                    "stop-join".into(),
                    vec!["a".into(), "b".into()],
                    "SELECT COUNT(*) FROM A.items a JOIN B.items b ON a.id=b.id".into(),
                    vec![],
                )
                .await
            });
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                if state.execution_progress("a", "stop-join").await.is_some() {
                    break;
                }
                assert!(Instant::now() < deadline, "結合実行を確認できません");
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(state.request_cancel("a", "old").await.is_err());
            assert_eq!(
                state.request_cancel("a", "stop-join").await.unwrap(),
                "database"
            );
            let result = task.await.unwrap().unwrap();
            assert!(result.cancel_requested);
            assert!(matches!(&result.outcomes[0], StmtOutcome::Err { .. }));
            assert!(
                result
                    .connections
                    .iter()
                    .find(|c| c.id == "a")
                    .unwrap()
                    .in_transaction
            );
            assert!(state.execution_progress("a", "stop-join").await.is_none());
            let slot = state.session_slot("a").await;
            let mut guard = slot.lock().await;
            let session = guard.as_mut().unwrap();
            let result = session
                .run_script("SELECT COUNT(*) FROM items", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(result.rows[0][0], Value::Int(30000));
            session.rollback().await.unwrap();
        });
    }

    #[cfg(feature = "experimental-odbc-worker")]
    #[test]
    #[ignore = "Requires a dedicated Oracle database and experimental worker"]
    fn experimental_oracle_stop_through_tauri_boundary() {
        tauri::async_runtime::block_on(async {
            let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let password = std::env::var("SAFESQL_TEST_ORACLE_PASSWORD").unwrap();
            let config = ConnConfig {
                id: "oracle-tauri".into(),
                name: "oracle-tauri".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: "safesql_test".into(),
                odbc_conn_str:
                    "Driver={Oracle in instantclient_23_26};DBQ=//127.0.0.1:11521/FREEPDB1;".into(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: Some(password),
            };
            assert_eq!(
                std::env::var("SAFESQL_EXPERIMENTAL_ODBC_WORKER").unwrap(),
                exe
            );
            let mut session = open_application_session(config).await.unwrap();
            session
                .run_script(
                    "CREATE TABLE safesql_tauri_stop (id NUMBER PRIMARY KEY)",
                    &[],
                )
                .await
                .remove(0)
                .unwrap();
            session.begin().await.unwrap();
            session
                .run_script("INSERT INTO safesql_tauri_stop VALUES (1)", &[])
                .await
                .remove(0)
                .unwrap();
            let terminator = session.experimental_terminator().unwrap();
            let state = Arc::new(AppState::default());
            let slot = state.session_slot("oracle-tauri").await;
            *slot.lock().await = Some(session);
            let task_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_sql_inner(&task_state, "oracle-tauri".into(), "oracle-run".into(), "SELECT SUM(a.n*b.n) FROM (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) a CROSS JOIN (SELECT LEVEL n FROM dual CONNECT BY LEVEL<=100000) b; INSERT INTO safesql_tauri_stop VALUES (2)".into(), vec![]).await
            });
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                if state
                    .execution_progress("oracle-tauri", "oracle-run")
                    .await
                    .is_some_and(|p| p.statement_index == 1)
                {
                    break;
                }
                assert!(Instant::now() < deadline, "実行中のSQLを確認できません");
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_secs(1));
            assert!(state
                .request_cancel("oracle-tauri", "old-run")
                .await
                .is_err());
            assert_eq!(
                state
                    .request_cancel("oracle-tauri", "oracle-run")
                    .await
                    .unwrap(),
                "database"
            );
            let finished = Arc::new(AtomicBool::new(false));
            let watcher = finished.clone();
            let watchdog = std::thread::spawn(move || {
                for _ in 0..150 {
                    if watcher.load(Ordering::Acquire) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = terminator.terminate();
            });
            let outcome = task.await.unwrap().unwrap();
            finished.store(true, Ordering::Release);
            watchdog.join().unwrap();
            assert!(outcome.cancel_requested && outcome.transaction_state_uncertain);
            assert_eq!(outcome.outcomes.len(), 1);
            assert!(matches!(&outcome.outcomes[0], StmtOutcome::Err { .. }));
            assert!(state
                .execution_progress("oracle-tauri", "oracle-run")
                .await
                .is_none());
            let mut guard = slot.lock().await;
            let session = guard.as_mut().unwrap();
            session.rollback().await.expect("停止後ロールバック失敗");
            let check = session
                .run_script("SELECT id FROM safesql_tauri_stop", &[])
                .await
                .remove(0)
                .unwrap();
            assert!(check.rows.is_empty());
            session
                .run_script("DROP TABLE safesql_tauri_stop PURGE", &[])
                .await
                .remove(0)
                .unwrap();
            close_session(session).await.unwrap();
            let session = guard.take().unwrap();
            drop(guard);
            drop_blocking(session).await.unwrap();
        });
    }

    #[test]
    fn progress_is_isolated_by_execution_and_does_not_wait_for_session() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let slot = state.session_slot("db").await;
            let _guard = slot.lock().await;
            let progress = state
                .register_execution("db", "first".into(), None, Arc::new(AtomicBool::new(false)))
                .await;
            state
                .attach_execution_kinds("db", "first", vec!["UPDATE", "SELECT"])
                .await;
            progress.store(2, Ordering::Release);
            assert_eq!(
                state.execution_progress("db", "first").await,
                Some(SqlProgress {
                    statement_index: 2,
                    kind: "SELECT",
                    federated_stage: None
                })
            );
            let stage = Arc::new(AtomicUsize::new(1));
            state
                .attach_federated_stage("db", "first", stage.clone())
                .await;
            assert_eq!(
                state
                    .execution_progress("db", "first")
                    .await
                    .unwrap()
                    .federated_stage,
                Some("loading")
            );
            stage.store(2, Ordering::Release);
            assert_eq!(
                state
                    .execution_progress("db", "first")
                    .await
                    .unwrap()
                    .federated_stage,
                Some("indexing")
            );
            stage.store(3, Ordering::Release);
            assert_eq!(
                state
                    .execution_progress("db", "first")
                    .await
                    .unwrap()
                    .federated_stage,
                Some("querying")
            );
            assert_eq!(state.execution_progress("db", "old").await, None);
            state
                .register_execution("db", "next".into(), None, Arc::new(AtomicBool::new(false)))
                .await;
            assert_eq!(state.execution_progress("db", "first").await, None);
            assert_eq!(
                state.execution_progress("db", "next").await,
                Some(SqlProgress {
                    statement_index: 0,
                    kind: "SQL",
                    federated_stage: None
                })
            );
        });
    }

    #[cfg(all(windows, feature = "experimental-odbc-worker"))]
    #[test]
    #[ignore = "Requires a dedicated Access database and experimental worker"]
    fn experimental_access_discard_on_disconnect() {
        tauri::async_runtime::block_on(async {
            let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
            let config = ConnConfig {
                id: "discard-test".into(),
                name: "discard-test".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut session =
                open_experimental_access_session(config.clone(), std::path::Path::new(&exe))
                    .await
                    .unwrap();
            session.begin().await.unwrap();
            assert_eq!(
                session
                    .run_script("UPDATE items SET id=100 WHERE id=0", &[])
                    .await
                    .remove(0)
                    .unwrap()
                    .affected,
                1
            );
            let terminator = session.experimental_terminator().unwrap();
            close_session(&mut session).await.unwrap();
            assert!(!terminator.terminate().unwrap());
            drop_blocking(session).await.unwrap();
            let mut fresh = open_experimental_access_session(config, std::path::Path::new(&exe))
                .await
                .unwrap();
            let result = fresh
                .run_script("SELECT id FROM items WHERE id=0 OR id=100", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(result.rows, vec![vec![Value::Int(0)]]);
            close_session(&mut fresh).await.unwrap();
            drop_blocking(fresh).await.unwrap();
        });
    }

    #[cfg(all(windows, feature = "experimental-odbc-worker"))]
    #[test]
    #[ignore = "Requires a dedicated Access database locked by the accompanying probe"]
    fn experimental_access_lock_force_tauri() {
        tauri::async_runtime::block_on(async {
            let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
            let config = ConnConfig {
                id: "lock-tauri".into(),
                name: "lock-tauri".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let state = Arc::new(AppState::default());
            let slot = state.session_slot("lock-tauri").await;
            let mut session = open_experimental_access_session(config, std::path::Path::new(&exe))
                .await
                .unwrap();
            if std::env::var("SAFESQL_TEST_TRANSACTIONAL").unwrap() == "1" {
                session.begin().await.unwrap();
            }
            *slot.lock().await = Some(session);
            let task_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_sql_inner(&task_state, "lock-tauri".into(), "lock-run".into(), "UPDATE items SET value_col=3 WHERE id=1; UPDATE items SET value_col=4 WHERE id=1".into(), vec![]).await
            });
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                if state
                    .active_sql
                    .lock()
                    .await
                    .get("lock-tauri")
                    .is_some_and(|run| run.terminator.is_some())
                {
                    break;
                }
                assert!(Instant::now() < deadline, "execution did not register");
                std::thread::sleep(Duration::from_millis(10));
            }
            let before_stop_ms = std::env::var("SAFESQL_TEST_BEFORE_STOP_MS")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(1200);
            std::thread::sleep(Duration::from_millis(before_stop_ms));
            assert!(
                slot.try_lock().is_err(),
                "execution finished before cancellation"
            );
            assert_eq!(
                state
                    .request_cancel("lock-tauri", "lock-run")
                    .await
                    .unwrap(),
                "database"
            );
            let require_force = std::env::var("SAFESQL_TEST_REQUIRE_TAURI_FORCE")
                .ok()
                .as_deref()
                == Some("1");
            if !require_force {
                std::thread::sleep(Duration::from_millis(1200));
            }
            let still_running = slot.try_lock().is_err();
            eprintln!("lock probe: running after cancellation: {still_running}; require_force={require_force}");
            assert!(
                !require_force || still_running,
                "execution completed before forced termination could be tested"
            );
            if still_running {
                assert_eq!(
                    state
                        .request_force_termination("lock-tauri", "lock-run")
                        .await
                        .unwrap(),
                    "requested"
                );
            }
            let outcome = task.await.unwrap().unwrap();
            assert!(outcome.cancel_requested && outcome.transaction_state_uncertain);
            assert_eq!(outcome.outcomes.len(), 1);
            if let StmtOutcome::Err {
                message, cancelled, ..
            } = &outcome.outcomes[0]
            {
                eprintln!("lock probe: cancelled={cancelled}, error={message}");
            }
            assert!(matches!(&outcome.outcomes[0], StmtOutcome::Err { .. }));
            assert!(state
                .request_force_termination("lock-tauri", "lock-run")
                .await
                .is_err());
            let mut session = slot.lock().await.take().unwrap();
            assert!(session.transaction_state_uncertain());
            close_session(&mut session).await.unwrap();
            drop_blocking(session).await.unwrap();
        });
    }

    #[cfg(feature = "experimental-odbc-worker")]
    #[test]
    fn forced_completion_race_never_reports_last_statement_as_success() {
        tauri::async_runtime::block_on(async {
            let config = ConnConfig {
                id: "race".into(),
                name: "race".into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database: ":memory:".into(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut session = Session::open(config).await.unwrap();
            let mut outcomes = vec![StmtOutcome::Ok {
                result: QueryResult::default(),
                statement: "UPDATE items SET x=1".into(),
            }];
            mark_forced_outcome(&mut session, &mut outcomes);
            assert!(session.in_transaction() && session.transaction_state_uncertain());
            assert!(
                matches!(&outcomes[0], StmtOutcome::Err { cancelled:false, message, statement } if message.contains("結果は不明") && message.contains("再接続") && statement == "UPDATE items SET x=1")
            );
        });
    }

    #[cfg(all(windows, feature = "experimental-odbc-worker"))]
    #[test]
    #[ignore = "専用Accessファイルと試作ワーカーが必要"]
    fn experimental_force_termination_requires_matching_stopped_execution() {
        tauri::async_runtime::block_on(async {
            let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
            let config = ConnConfig {
                id: "force-tauri".into(),
                name: "force-tauri".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let state = Arc::new(AppState::default());
            let slot = state.session_slot("force-tauri").await;
            let mut session =
                open_experimental_access_session(config.clone(), std::path::Path::new(&exe))
                    .await
                    .unwrap();
            session.begin().await.unwrap();
            assert_eq!(
                session
                    .run_script("UPDATE items SET id=100 WHERE id=1", &[])
                    .await
                    .remove(0)
                    .unwrap()
                    .affected,
                1
            );
            *slot.lock().await = Some(session);
            let task_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_sql_inner(&task_state, "force-tauri".into(), "run-1".into(), "SELECT COUNT(*) FROM items a, items b, items c, items d, items e; UPDATE items SET id=200 WHERE id=2".into(), vec![]).await
            });
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let ready = state
                    .active_sql
                    .lock()
                    .await
                    .get("force-tauri")
                    .is_some_and(|run| run.terminator.is_some());
                if ready {
                    break;
                }
                assert!(Instant::now() < deadline, "試作ワーカーが登録されません");
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(state
                .request_force_termination("force-tauri", "run-1")
                .await
                .is_err());
            assert!(state
                .request_force_termination("force-tauri", "old-run")
                .await
                .is_err());
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(
                state.request_cancel("force-tauri", "run-1").await.unwrap(),
                "database"
            );
            assert!(state
                .request_force_termination("force-tauri", "old-run")
                .await
                .is_err());
            assert_eq!(
                state
                    .request_force_termination("force-tauri", "run-1")
                    .await
                    .unwrap(),
                "requested"
            );
            let outcome = task.await.unwrap().unwrap();
            assert!(outcome.cancel_requested && outcome.transaction_state_uncertain);
            assert_eq!(outcome.outcomes.len(), 1);
            assert!(matches!(&outcome.outcomes[0], StmtOutcome::Err { .. }));
            assert!(state
                .request_force_termination("force-tauri", "run-1")
                .await
                .is_err());
            let mut session = slot.lock().await.take().unwrap();
            close_session(&mut session).await.unwrap();
            drop_blocking(session).await.unwrap();
            let mut fresh = open_experimental_access_session(config, std::path::Path::new(&exe))
                .await
                .unwrap();
            let checked = fresh
                .run_script("SELECT id FROM items WHERE id=1 OR id=200", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(checked.rows, vec![vec![Value::Int(1)]]);
            fresh.experimental_shutdown().await.unwrap();
        });
    }

    #[cfg(all(windows, feature = "experimental-odbc-worker"))]
    #[test]
    #[ignore = "専用Accessファイルと試作ワーカーが必要"]
    fn experimental_access_stop_through_tauri_boundary() {
        tauri::async_runtime::block_on(async {
            let exe = std::env::var("SAFESQL_TEST_ODBC_WORKER").unwrap();
            let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").unwrap();
            let config = ConnConfig {
                id: "worker-tauri".into(),
                name: "worker-tauri".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let state = Arc::new(AppState::default());
            let slot = state.session_slot("worker-tauri").await;
            let mut session = open_experimental_access_session(config, std::path::Path::new(&exe))
                .await
                .unwrap();
            session.begin().await.unwrap();
            session
                .run_script("UPDATE items SET id=100 WHERE id=0", &[])
                .await
                .remove(0)
                .unwrap();
            *slot.lock().await = Some(session);
            let task_state = state.clone();
            let task = tauri::async_runtime::spawn(async move {
                run_sql_inner(&task_state, "worker-tauri".into(), "attempt-1".into(), "SELECT COUNT(*) FROM items a, items b, items c, items d, items e; UPDATE items SET id=200 WHERE id=1".into(), vec![]).await
            });
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                if state.active_sql.lock().await.contains_key("worker-tauri") {
                    break;
                }
                assert!(Instant::now() < deadline, "SQL実行が開始されません");
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(
                state
                    .request_cancel("worker-tauri", "attempt-1")
                    .await
                    .unwrap(),
                "database"
            );
            let outcome = task.await.unwrap().unwrap();
            assert!(outcome.cancel_requested);
            assert!(outcome.transaction_state_uncertain);
            assert_eq!(outcome.outcomes.len(), 1);
            assert!(matches!(&outcome.outcomes[0], StmtOutcome::Err { .. }));
            let mut guard = slot.lock().await;
            let session = guard.as_mut().unwrap();
            session.rollback().await.unwrap();
            let result = session
                .run_script("SELECT COUNT(*) FROM items WHERE id=0 OR id=200", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(result.rows[0][0], Value::Int(1));
            drop(guard);
            let mut session = slot.lock().await.take().unwrap();
            close_session(&mut session).await.unwrap();
            drop_blocking(session).await.unwrap();
        });
    }

    #[test]
    fn comparison_reruns_selects_only_without_repeating_updates() {
        tauri::async_runtime::block_on(async {
            let config = ConnConfig {
                id: "compare".into(),
                name: "compare".into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database: ":memory:".into(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let state = AppState::default();
            let mut session = Session::open(config).await.unwrap();
            for result in session
                .run_script(
                    "CREATE TABLE users(id INTEGER, name TEXT); INSERT INTO users VALUES(1,'old')",
                    &[],
                )
                .await
            {
                result.unwrap();
            }
            *state.session_slot("compare").await.lock().await = Some(session);
            let first = run_sql_inner(
                &state,
                "compare".into(),
                "first".into(),
                "SELECT id,name FROM users; UPDATE users SET name='new' WHERE id=1".into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(
                matches!(&first.outcomes[0], StmtOutcome::Ok { result, .. } if result.rows[0][1] == Value::Text("old".into()))
            );
            let second = run_sql_inner_mode(
                &state,
                "compare".into(),
                "second".into(),
                String::new(),
                vec![],
                Some(ComparisonReplay::Legacy(vec!["SELECT id,name FROM users".into()])),
            )
            .await
            .unwrap();
            assert!(
                matches!(&second.outcomes[0], StmtOutcome::Ok { result, .. } if result.rows[0][1] == Value::Text("new".into()))
            );
            let cte = run_sql_inner_mode(
                &state,
                "compare".into(),
                "cte".into(),
                String::new(),
                vec![],
                Some(ComparisonReplay::Legacy(vec![
                    "WITH c AS (SELECT id,name FROM users) SELECT id,name FROM c".into(),
                ])),
            )
            .await
            .unwrap();
            assert!(
                matches!(&cte.outcomes[0], StmtOutcome::Ok { result, .. } if result.rows[0][1] == Value::Text("new".into()))
            );
            assert!(run_sql_inner_mode(
                &state,
                "compare".into(),
                "badcte".into(),
                String::new(),
                vec![],
                Some(ComparisonReplay::Legacy(vec![
                    "WITH c AS (SELECT id FROM users) UPDATE users SET name='bad' RETURNING name"
                        .into()
                ]))
            )
            .await
            .is_err());
            assert!(run_sql_inner_mode(
                &state,
                "compare".into(),
                "bad".into(),
                String::new(),
                vec![],
                Some(ComparisonReplay::Legacy(vec!["SELECT 1; UPDATE users SET name='bad'".into()]))
            )
            .await
            .is_err());
            let verify = run_sql_inner(
                &state,
                "compare".into(),
                "verify".into(),
                "SELECT name FROM users".into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(
                matches!(&verify.outcomes[0], StmtOutcome::Ok { result, .. } if result.rows[0][0] == Value::Text("new".into()))
            );
        });
    }

    #[test]
    fn export_command_writes_ui_json_as_typed_excel_cells() {
        use calamine::{Data, Reader, Xlsx};

        let sheets: Vec<(String, QueryResult)> = serde_json::from_value(serde_json::json!([
            ["結果1", { "columns": ["金額", "名前"], "rows": [[{"t":"Int", "v": 42}, {"t":"Text", "v": "=1+1"}]], "affected": 1, "truncated": false, "elapsed_ms": 0, "warnings": [] }]
        ])).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("結果.xlsx");
        export_xlsx(
            sheets,
            vec![excel::ExportMetadata {
                connection: "試験".into(),
                database: "test.db".into(),
                kind: "sqlite".into(),
                sql: None,
            }],
            path.to_string_lossy().into_owned(),
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let mut workbook: Xlsx<_> = Xlsx::new(std::fs::File::open(path).unwrap()).unwrap();
        let values = workbook.worksheet_range("結果1").unwrap();
        assert!(
            matches!(values.get_value((0, 0)), Some(Data::String(s)) if s.starts_with("出力日時:"))
        );
        assert!(matches!(values.get_value((1, 0)), Some(Data::String(s)) if s.contains("test.db")));
        assert_eq!(values.get_value((3, 0)), Some(&Data::Float(42.0)));
        assert_eq!(values.get_value((3, 1)), Some(&Data::String("=1+1".into())));
        assert!(workbook
            .worksheet_formula("結果1")
            .unwrap()
            .get_value((1, 1))
            .is_none_or(String::is_empty));
    }

    #[test]
    fn connection_probe_works_without_saving_and_rejects_missing_sqlite_file() {
        tauri::async_runtime::block_on(async {
            let make = |database: String| ConnConfig {
                id: "probe-test".into(),
                name: "probe".into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database,
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            assert!(probe_connection(make(":memory:".into()), None)
                .await
                .is_ok());
            let missing = std::env::temp_dir()
                .join(format!("safesql-probe-missing-{}.db", std::process::id()));
            assert!(!missing.exists());
            let result = probe_connection(make(missing.to_string_lossy().into_owned()), None).await;
            assert!(result.is_err());
            assert!(!missing.exists());
        });
    }

    #[test]
    fn connection_probe_does_not_replace_existing_session() {
        tauri::async_runtime::block_on(async {
            let config = ConnConfig {
                id: "existing".into(),
                name: "existing".into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database: ":memory:".into(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let state = AppState::default();
            let slot = state.session_slot(&config.id).await;
            let mut current = Session::open(config.clone()).await.unwrap();
            current
                .run_script(
                    "CREATE TABLE marker (id INTEGER); INSERT INTO marker VALUES (1)",
                    &[],
                )
                .await
                .into_iter()
                .for_each(|r| {
                    r.unwrap();
                });
            *slot.lock().await = Some(current);
            probe_connection(config, None).await.unwrap();
            let mut guard = slot.lock().await;
            let result = guard
                .as_mut()
                .unwrap()
                .run_script("SELECT id FROM marker", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(result.rows, vec![vec![veqsql_core::Value::Int(1)]]);
        });
    }

    #[test]
    #[ignore = "専用のAccessテストファイルが必要"]
    fn connection_probe_opens_and_closes_access_database() {
        tauri::async_runtime::block_on(async {
            let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").expect("専用Accessファイルが必要");
            let config = ConnConfig {
                id: "safesql-access-probe-test".into(),
                name: "probe".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            assert!(probe_connection(config, None).await.is_ok());
        });
    }

    #[test]
    #[ignore = "専用のネットワークDBテスト環境が必要"]
    fn connection_probe_opens_and_closes_network_database() {
        tauri::async_runtime::block_on(async {
            let kind = match std::env::var("SAFESQL_PROBE_KIND").unwrap().as_str() {
                "mysql" => veqsql_core::DbKind::Mysql,
                "postgres" => veqsql_core::DbKind::Postgres,
                "mssql" => veqsql_core::DbKind::Mssql,
                _ => panic!("テスト対象が不正です"),
            };
            let config = ConnConfig {
                id: "safesql-network-probe-test".into(),
                name: "probe".into(),
                kind,
                host: "127.0.0.1".into(),
                port: Some(
                    std::env::var("SAFESQL_PROBE_PORT")
                        .unwrap()
                        .parse()
                        .unwrap(),
                ),
                database: std::env::var("SAFESQL_PROBE_DATABASE").unwrap(),
                user: std::env::var("SAFESQL_PROBE_USER").unwrap(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let password = std::env::var("SAFESQL_PROBE_PASSWORD").ok();
            assert!(probe_connection(config.clone(), password.clone())
                .await
                .is_ok());
            let mut invalid_config = config;
            invalid_config.user = "safesql_nonexistent_probe_user".into();
            let error = probe_connection(invalid_config, password)
                .await
                .unwrap_err();
            assert_eq!(
                error,
                "接続できませんでした。接続先と認証情報を確認してください"
            );
        });
    }

    #[test]
    fn connection_cleanup_runs_on_blocking_worker() {
        struct DropProbe(std::sync::mpsc::Sender<std::thread::ThreadId>);
        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.0.send(std::thread::current().id()).unwrap();
            }
        }
        tauri::async_runtime::block_on(async {
            let current = std::thread::current().id();
            let (send, receive) = std::sync::mpsc::channel();
            drop_blocking(DropProbe(send)).await.unwrap();
            assert_ne!(receive.try_recv().unwrap(), current);
        });
    }

    #[test]
    fn session_locks_are_per_connection_and_stable() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let first = state.session_slot("first").await;
            let guard = first.lock().await;
            let first_again = state.session_slot("first").await;
            let second = state.session_slot("second").await;
            assert!(Arc::ptr_eq(&first, &first_again));
            assert!(first_again.try_lock().is_err());
            assert!(second.try_lock().is_ok());
            drop(guard);
            assert!(first_again.try_lock().is_ok());
        });
    }

    #[test]
    fn sqlite_query_runs_on_second_connection_while_first_is_busy() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let config = |id: &str| ConnConfig {
                id: id.into(),
                name: id.into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database: ":memory:".into(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let first = state.session_slot("first").await;
            let second = state.session_slot("second").await;
            *first.lock().await = Some(Session::open(config("first")).await.unwrap());
            *second.lock().await = Some(Session::open(config("second")).await.unwrap());
            let first_guard = first.lock().await;
            let mut second_guard = second.try_lock().expect("別接続は処理できること");
            let outcome = second_guard
                .as_mut()
                .unwrap()
                .run_script("SELECT 42", &[])
                .await;
            assert!(outcome.into_iter().all(|result| result.is_ok()));
            drop(first_guard);
        });
    }

    #[test]
    fn cancellation_request_does_not_wait_for_session_lock() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let slot = state.session_slot("busy").await;
            let _held = slot.lock().await;
            let flag = Arc::new(AtomicBool::new(false));
            let script = Arc::new(AtomicBool::new(false));
            state
                .register_execution("busy", "first".into(), Some(flag.clone()), script)
                .await;
            assert!(state.request_cancel("busy", "other").await.is_err());
            assert!(!flag.load(Ordering::Acquire));
            state.request_cancel("busy", "first").await.unwrap();
            assert!(flag.load(Ordering::Acquire));
            state.request_cancel("busy", "first").await.unwrap();
            state.active_sql.lock().await.remove("busy");
            assert!(state.request_cancel("busy", "first").await.is_err());
            let deferred = Arc::new(AtomicBool::new(false));
            state
                .register_execution("unsupported", "first".into(), None, deferred.clone())
                .await;
            assert_eq!(
                state.request_cancel("unsupported", "first").await.unwrap(),
                "after_statement"
            );
            assert!(deferred.load(Ordering::Acquire));
        });
    }

    #[test]
    fn execution_registration_clears_stale_flags_and_records_stop_requests() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let flag = Arc::new(AtomicBool::new(true));
            let script = Arc::new(AtomicBool::new(true));
            state
                .register_execution("db", "plan-1".into(), Some(flag.clone()), script.clone())
                .await;
            assert!(!flag.load(Ordering::Acquire));
            assert!(state.request_cancel("db", "other").await.is_err());
            state.request_cancel("db", "plan-1").await.unwrap();
            assert_eq!(
                state
                    .finish_execution("db", &Some(flag.clone()), &script)
                    .await,
                (true, false)
            );
            assert!(!flag.load(Ordering::Acquire));
            assert!(state.request_cancel("db", "plan-1").await.is_err());
            state
                .register_execution("db", "plan-2".into(), Some(flag.clone()), script.clone())
                .await;
            assert_eq!(
                state.finish_execution("db", &Some(flag), &script).await,
                (false, false)
            );
        });
    }

    #[test]
    fn large_results_transfer_in_order_without_losing_outcome_metadata() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let rows = |start: usize| -> Vec<Vec<Value>> {
                (start..start + 6)
                    .map(|i| vec![Value::Int(i as i64), Value::Text("x".repeat(90_000))])
                    .collect()
            };
            let expected_first = rows(0);
            let expected_second = rows(6);
            let mut outcomes = vec![
                StmtOutcome::Ok {
                    result: QueryResult {
                        columns: vec!["id".into(), "text".into()],
                        rows: expected_first.clone(),
                        truncated: true,
                        warnings: vec!["warning".into()],
                        ..Default::default()
                    },
                    statement: "SELECT first".into(),
                },
                StmtOutcome::Err {
                    message: "error".into(),
                    statement: "bad".into(),
                    cancelled: false,
                },
                StmtOutcome::Ok {
                    result: QueryResult {
                        columns: vec!["id".into(), "text".into()],
                        rows: expected_second.clone(),
                        ..Default::default()
                    },
                    statement: "SELECT second".into(),
                },
            ];
            let id = state
                .stage_transfer(&mut outcomes)
                .await
                .expect("large result is staged");
            match &outcomes[0] {
                StmtOutcome::Ok { result, statement } => {
                    assert!(result.rows.is_empty());
                    assert!(result.truncated);
                    assert_eq!(result.warnings, ["warning"]);
                    assert_eq!(statement, "SELECT first");
                }
                _ => panic!("wrong outcome"),
            }
            let mut first = Vec::new();
            let mut second = Vec::new();
            loop {
                let chunk = state.take_chunk(&id).await.unwrap();
                assert!(!chunk.rows.is_empty());
                assert!(chunk.rows.len() <= TRANSFER_CHUNK_ROWS);
                match chunk.outcome_index {
                    0 => first.extend(chunk.rows),
                    2 => second.extend(chunk.rows),
                    _ => panic!("wrong outcome index"),
                }
                if chunk.done {
                    break;
                }
            }
            assert_eq!(first, expected_first);
            assert_eq!(second, expected_second);
            assert!(state.take_chunk(&id).await.is_err());
        });
    }

    #[test]
    fn expired_transfer_is_not_returned() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            state.transfers.lock().await.insert(
                "old".into(),
                PendingTransfer {
                    groups: VecDeque::new(),
                    touched: Instant::now() - Duration::from_secs(TRANSFER_IDLE_SECONDS + 1),
                },
            );
            assert!(state.take_chunk("old").await.is_err());
            assert!(!state.transfers.lock().await.contains_key("old"));
        });
    }

    #[test]
    fn saturated_transfer_store_preserves_results_with_warning() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            {
                let mut transfers = state.transfers.lock().await;
                for index in 0..MAX_PENDING_TRANSFERS {
                    transfers.insert(
                        format!("busy-{index}"),
                        PendingTransfer {
                            groups: VecDeque::new(),
                            touched: Instant::now(),
                        },
                    );
                }
            }
            let mut outcomes = vec![StmtOutcome::Ok {
                result: QueryResult {
                    columns: vec!["value".into()],
                    rows: vec![vec![Value::Text("x".repeat(TRANSFER_THRESHOLD))]],
                    ..Default::default()
                },
                statement: String::new(),
            }];
            assert!(state.stage_transfer(&mut outcomes).await.is_none());
            match &outcomes[0] {
                StmtOutcome::Ok { result, .. } => {
                    assert_eq!(result.rows.len(), 1);
                    assert!(result
                        .warnings
                        .iter()
                        .any(|warning| warning.contains("一括転送")));
                }
                _ => panic!("wrong outcome"),
            }
        });
    }

    #[test]
    fn sqlite_results_survive_chunk_transfer_and_excel_export() {
        tauri::async_runtime::block_on(async {
            use calamine::{Data, Reader, Xlsx};
            let config = ConnConfig {
                id: "transfer".into(),
                name: "transfer".into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database: ":memory:".into(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut session = Session::open(config).await.unwrap();
            for result in session
                .run_script("CREATE TABLE t(n INTEGER); INSERT INTO t VALUES (1)", &[])
                .await
            {
                result.unwrap();
            }
            let results = session.run_script("WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<1200) SELECT n, hex(zeroblob(500)) AS payload FROM seq; UPDATE t SET n=2; SELECT n FROM t", &[]).await;
            assert_eq!(results.len(), 3);
            let mut outcomes: Vec<_> = results
                .into_iter()
                .map(|result| StmtOutcome::Ok {
                    result: result.unwrap(),
                    statement: String::new(),
                })
                .collect();
            let state = AppState::default();
            let id = state
                .stage_transfer(&mut outcomes)
                .await
                .expect("large result should be staged");
            loop {
                let chunk = state.take_chunk(&id).await.unwrap();
                if let StmtOutcome::Ok { result, .. } = &mut outcomes[chunk.outcome_index] {
                    result.rows.extend(chunk.rows);
                } else {
                    panic!("wrong outcome");
                }
                if chunk.done {
                    break;
                }
            }
            let first = match &outcomes[0] {
                StmtOutcome::Ok { result, .. } => result,
                _ => panic!("wrong outcome"),
            };
            assert_eq!(first.rows.len(), 1200);
            assert_eq!(first.rows[1199][0], Value::Int(1200));
            let last = match &outcomes[2] {
                StmtOutcome::Ok { result, .. } => result,
                _ => panic!("wrong outcome"),
            };
            assert_eq!(last.rows[0][0], Value::Int(2));
            let bytes = excel::to_xlsx_bytes(&[("result".into(), first.clone())]).unwrap();
            let mut workbook: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes)).unwrap();
            let range = workbook.worksheet_range("result").unwrap();
            assert_eq!(range.get_value((1200, 0)), Some(&Data::Float(1200.0)));
            assert_eq!(
                range.get_value((1200, 1)),
                Some(&Data::String("00".repeat(500)))
            );
        });
    }

    #[test]
    #[ignore = "専用Accessファイルと64bit Access ODBCドライバーが必要"]
    fn access_results_survive_chunk_transfer_and_excel_export() {
        tauri::async_runtime::block_on(async {
            use calamine::{Data, Reader, Xlsx};
            let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").expect("専用Accessファイルが必要");
            let config = ConnConfig {
                id: "access-transfer".into(),
                name: "access-transfer".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut session = Session::open(config).await.unwrap();
            let table = format!("safesql_transfer_{}", std::process::id());
            session
                .run_script(
                    &format!("CREATE TABLE [{table}] ([id] LONG, [payload] LONGTEXT)"),
                    &[],
                )
                .await
                .remove(0)
                .unwrap();
            let param = Param {
                name: "text".into(),
                ty: veqsql_core::ParamType::Text,
                value: Some("日".repeat(30_000)),
            };
            for id in 1..=16 {
                session
                    .run_script(
                        &format!("INSERT INTO [{table}] ([id], [payload]) VALUES ({id}, :text)"),
                        std::slice::from_ref(&param),
                    )
                    .await
                    .remove(0)
                    .unwrap();
            }
            let query = session
                .run_script(
                    &format!("SELECT [id], [payload] FROM [{table}] ORDER BY [id]"),
                    &[],
                )
                .await
                .remove(0)
                .unwrap();
            let mut outcomes = vec![StmtOutcome::Ok {
                result: query,
                statement: String::new(),
            }];
            let state = AppState::default();
            let id = state
                .stage_transfer(&mut outcomes)
                .await
                .expect("large result should be staged");
            loop {
                let chunk = state.take_chunk(&id).await.unwrap();
                if let StmtOutcome::Ok { result, .. } = &mut outcomes[chunk.outcome_index] {
                    result.rows.extend(chunk.rows);
                } else {
                    panic!("wrong outcome");
                }
                if chunk.done {
                    break;
                }
            }
            let result = match &outcomes[0] {
                StmtOutcome::Ok { result, .. } => result,
                _ => panic!("wrong outcome"),
            };
            assert_eq!(result.rows.len(), 16);
            assert_eq!(result.rows[15][0], Value::Int(16));
            assert_eq!(result.rows[15][1], Value::Text("日".repeat(30_000)));
            let bytes = excel::to_xlsx_bytes(&[("result".into(), result.clone())]).unwrap();
            let mut workbook: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes)).unwrap();
            let range = workbook.worksheet_range("result").unwrap();
            assert_eq!(range.get_value((16, 0)), Some(&Data::Float(16.0)));
            assert_eq!(
                range.get_value((16, 1)),
                Some(&Data::String("日".repeat(30_000)))
            );
            session
                .run_script(&format!("DROP TABLE [{table}]"), &[])
                .await
                .remove(0)
                .unwrap();
        });
    }

    #[test]
    fn transaction_command_is_rejected_instead_of_queued_when_connection_is_busy() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let config = ConnConfig {
                id: "busy".into(),
                name: "busy".into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database: ":memory:".into(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let slot = state.session_slot("busy").await;
            let mut session = Session::open(config).await.unwrap();
            session.begin().await.unwrap();
            *slot.lock().await = Some(session);
            let guard = slot.lock().await;
            let error = with_session(&state, "busy", |s| {
                Box::pin(async move { s.commit().await })
            })
            .await
            .unwrap_err();
            assert!(error.contains("使用中"));
            assert!(guard.as_ref().unwrap().in_transaction());
            drop(guard);
            assert!(slot.lock().await.as_ref().unwrap().in_transaction());
            assert!(!with_session(&state, "busy", |s| Box::pin(
                async move { s.rollback().await }
            ))
            .await
            .unwrap());
        });
    }

    #[test]
    fn busy_connection_rejects_sql_without_queuing_a_later_update() {
        tauri::async_runtime::block_on(async {
            let state = AppState::default();
            let config = ConnConfig {
                id: "busy-sql".into(),
                name: "busy-sql".into(),
                kind: veqsql_core::DbKind::Sqlite,
                host: String::new(),
                port: None,
                database: ":memory:".into(),
                user: String::new(),
                odbc_conn_str: String::new(),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut session = Session::open(config).await.unwrap();
            for result in session
                .run_script("CREATE TABLE t(n INTEGER); INSERT INTO t VALUES (1)", &[])
                .await
            {
                result.unwrap();
            }
            let slot = state.session_slot("busy-sql").await;
            *slot.lock().await = Some(session);
            let held = slot.lock().await;
            let result = run_sql_inner(
                &state,
                "busy-sql".into(),
                "attempt-1".into(),
                "UPDATE t SET n=2".into(),
                vec![],
            )
            .await;
            assert!(matches!(result, Err(message) if message.contains("接続が使用中")));
            assert!(state.request_cancel("busy-sql", "attempt-1").await.is_err());
            drop(held);
            let mut guard = slot.lock().await;
            let result = guard
                .as_mut()
                .unwrap()
                .run_script("SELECT n FROM t", &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(result.rows[0][0], Value::Int(1));
            drop(guard);
            let result = run_sql_inner(
                &state,
                "busy-sql".into(),
                "attempt-2".into(),
                "WITH value(n) AS (SELECT 2) UPDATE t SET n=(SELECT n FROM value); SELECT n FROM t"
                    .into(),
                vec![],
            )
            .await;
            let result = result.unwrap();
            assert!(result.in_transaction);
            assert!(matches!(&result.outcomes[1], StmtOutcome::Ok { result, .. }
                if result.rows[0][0] == Value::Int(2)));
            assert!(!with_session(&state, "busy-sql", |s| Box::pin(async move {
                s.rollback().await
            }))
            .await
            .unwrap());
            let result = run_sql_inner(
                &state,
                "busy-sql".into(),
                "after-rollback".into(),
                "SELECT n FROM t".into(),
                vec![],
            )
            .await
            .unwrap();
            assert!(!result.in_transaction);
            assert!(matches!(&result.outcomes[0], StmtOutcome::Ok { result, .. }
                if result.rows[0][0] == Value::Int(1)));
        });
    }

    #[test]
    #[ignore = "専用Accessファイルと64bit Access ODBCドライバーが必要"]
    fn access_busy_connection_does_not_queue_update() {
        tauri::async_runtime::block_on(async {
            let path = std::env::var("SAFESQL_TEST_ACCESS_PATH").expect("専用Accessファイルが必要");
            let config = ConnConfig {
                id: "access-busy".into(),
                name: "access-busy".into(),
                kind: veqsql_core::DbKind::Odbc,
                host: String::new(),
                port: None,
                database: String::new(),
                user: String::new(),
                odbc_conn_str: format!(
                    "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path};"
                ),
                read_only: false,
                ssl_mode: None,
                ssl_root_cert: None, default_schema: None,
                password: None,
            };
            let mut session = Session::open(config).await.unwrap();
            let table = format!("safesql_busy_{}", std::process::id());
            for result in session
                .run_script(
                    &format!(
                        "CREATE TABLE [{table}] ([n] LONG); INSERT INTO [{table}] ([n]) VALUES (1)"
                    ),
                    &[],
                )
                .await
            {
                result.unwrap();
            }
            let state = AppState::default();
            let slot = state.session_slot("access-busy").await;
            *slot.lock().await = Some(session);
            let held = slot.lock().await;
            let outcome = run_sql_inner(
                &state,
                "access-busy".into(),
                "first".into(),
                format!("UPDATE [{table}] SET [n]=2"),
                vec![],
            )
            .await;
            assert!(matches!(outcome, Err(message) if message.contains("接続が使用中")));
            drop(held);
            let mut guard = slot.lock().await;
            let session = guard.as_mut().unwrap();
            let result = session
                .run_script(&format!("SELECT [n] FROM [{table}]"), &[])
                .await
                .remove(0)
                .unwrap();
            assert_eq!(result.rows[0][0], Value::Int(1));
            session
                .run_script(&format!("DROP TABLE [{table}]"), &[])
                .await
                .remove(0)
                .unwrap();
        });
    }
}
