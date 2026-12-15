"use strict";

// Macro tabs share the SQL editor and file access, but never the SQL runner.
(() => {
  const tr=(key,values)=>SafeSqlI18n.translate(key,values);
  const api={enabled:false, render, validate, openSettings, saveSettings, isSavingSettings:()=>settingsSaving};
  globalThis.VeqSqlMacroTabs=api;
  const active=()=>curTab()?.kind === "macro";
  const current=(tab,text)=>S.tabs.includes(tab) && curTab()===tab && editor.value===text;
  const executionErrors=new Set(["CONNECT_FAILED","CONNECT_TIMEOUT","CONNECT_CANCEL_FAILED","QUERY_FAILED","QUERY_TIMEOUT","QUERY_CANCEL_FAILED","COMMAND_STOP_UNCONFIRMED","UNSAFE_QUERY","RESULT_INCOMPLETE","RESULT_LIMIT","SAVE_FAILED","INVALID_MACRO","PARAMETER_MISMATCH","IMPORT_FAILED","IMPORT_TIMEOUT","COMPARE_FAILED","COMPARE_TIMEOUT","EXPORT_FAILED","EXPORT_TIMEOUT","EXTERNAL_LOG_FAILED"]);
  const warning=path=>/^(?:\\\\|\/\/)/.test(path) ? tr("macro_output_unc_warning") : tr("macro_output_location_unknown");
  // Quoting text distinguishes the literal "NULL" from NULL and keeps tabs,
  // line breaks and backslashes inside a cell from mimicking table structure.
  const previewValue=value=>value.t === "Null" ? "NULL" : value.t === "Text" ? JSON.stringify(String(value.v)) : String(value.v);
  const previewColumn=value=>JSON.stringify(String(value)).slice(1,-1);
  const timestampCompareWarning=parsed=>{
    if (parsed.v2) {
      let hasTimestamp=false, hasComparison=false;
      const visit=statements=>{
        for (const statement of statements || []) {
          const kind=statement.kind || {};
          if (kind.AddTimestamp) hasTimestamp=true;
          if (kind.Compare) hasComparison=true;
          if (kind.If) { visit(kind.If.yes); visit(kind.If.no); }
          if (kind.For) visit(kind.For.body);
          if (kind.Try) { visit(kind.Try.body); visit(kind.Try.handler); }
        }
      };
      visit(parsed.v2.statements);
      return hasTimestamp && hasComparison ? tr("macro_timestamp_compare_warning") : "";
    }
    const compared=new Set((parsed.steps || []).filter(step=>step.kind==="compare").map(step=>step.table.toLowerCase()));
    return (parsed.destinations || []).some((name,index)=>name && compared.has(name.toLowerCase()) && parsed.added_now_columns?.[index]?.length)
      ? tr("macro_timestamp_compare_warning") : "";
  };
  const usesClock=parsed=>!!parsed.v2 || (parsed.added_now_columns || []).some(columns=>columns.length) || (parsed.parameters || []).some(params=>params.some(p=>p.value?.type==="today" || p.value?.type==="now"));
  const validationDetails=(parsed,zone)=>{
    const lines=[`${tr("macro_validation_name")}: ${parsed.name}`,`${tr("macro_validation_connection")}: ${parsed.connection}`,...(parsed.os_commands?.length ? [tr("macro_command_notice"), ...parsed.os_commands] : [tr("macro_validation_scope")])];
    for (const step of parsed.steps || []) {
      if (step.kind==="query") {
        const name=parsed.queries?.[step.index], destination=parsed.destinations?.[step.index];
        if (name) lines.push(`${tr("macro_validation_query")}: ${name}`);
        if (destination) lines.push(`  ${tr("macro_validation_saved_result")}: ${destination}`);
      } else if (step.kind==="import_csv" || step.kind==="import_excel") {
        lines.push(`${tr(step.kind==="import_csv" ? "macro_validation_csv" : "macro_validation_excel")}: ${step.path}`);
        if (step.kind==="import_excel") lines.push(`  ${step.sheet} · ${step.range}`);
        if (step.kind==="import_csv" && typeof step.encoding==="string" && typeof step.delimiter==="string")
          lines.push(`  ${tr("macro_validation_encoding")}: ${step.encoding} · ${tr("macro_validation_delimiter")}: ${JSON.stringify(step.delimiter)}`);
        if (typeof step.headers==="boolean") lines.push(`  ${tr("macro_validation_headers")}: ${tr(step.headers ? "macro_validation_yes" : "macro_validation_no")}`);
        if (Array.isArray(step.types)) lines.push(`  ${tr("macro_validation_types")}: ${step.types.join(", ")}`);
        lines.push(`  ${tr("macro_validation_replace")}: ${step.destination}`);
      } else if (step.kind==="compare") lines.push(`${tr("macro_validation_compare")}: ${step.table} (${(step.keys || []).join(", ")})`);
      else if (step.kind==="save_array") lines.push(`${tr("macro_validation_saved_result")}: ${step.table}`);
      else if (step.kind==="export_excel") lines.push(`${tr("macro_validation_export")}: ${step.path}`,warning(step.path));
    }
    // Older mocked results may contain query names without steps.
    if (!parsed.steps) for (const name of parsed.queries || []) lines.push(`${tr("macro_validation_query")}: ${name}`);
    if (parsed.error_log_path) lines.push(`${tr("macro_validation_error_log")}: ${parsed.error_log_path}`,warning(parsed.error_log_path));
    if (usesClock(parsed)) lines.push(zone ? tr("macro_timezone_validation",{zone}) : tr("macro_timezone_unchecked"));
    const timestampWarning=timestampCompareWarning(parsed);
    if (timestampWarning) lines.push(timestampWarning);
    return lines;
  };
  let settingsVersion=0, settingsReady=false, settingsSaving=false, initialZone="";
  async function openSettings() {
    const section=$("#macroTimezoneSection"); section.hidden=!api.enabled || !T;
    if (section.hidden) { $("#settingsSave").disabled=false; return; }
    const version=++settingsVersion, select=$("#macroTimezone"), status=$("#macroTimezoneStatus");
    settingsReady=false; select.disabled=true; $("#settingsSave").disabled=true; status.textContent=tr("macro_timezone_loading");
    try {
      const data=await invoke("get_macro_timezone_settings");
      if (version!==settingsVersion || !$("#settingsDlg").open) return;
      if (!Array.isArray(data.zones) || data.zones.length>2000 || (data.needs_recovery ? data.timezone!==null : !data.zones.includes(data.timezone))) throw Error("Invalid time zones");
      const options=data.zones.map(zone=>{const option=document.createElement("option");option.value=zone;option.textContent=zone;return option;});
      if (data.needs_recovery) { const placeholder=document.createElement("option");placeholder.value="";placeholder.textContent=tr("macro_timezone_choose");options.unshift(placeholder); }
      select.replaceChildren(...options); select.value=data.timezone ?? ""; initialZone=data.timezone;
      settingsReady=!data.needs_recovery; select.disabled=false;
      status.textContent=data.needs_recovery ? tr("macro_timezone_recovery") : "";
      $("#settingsSave").disabled=!settingsReady;
      select.onchange=()=>{if (data.needs_recovery) {settingsReady=data.zones.includes(select.value);$("#settingsSave").disabled=!settingsReady;}};
    } catch {
      if (version===settingsVersion && $("#settingsDlg").open) status.textContent=tr("macro_timezone_failed");
    }
  }
  async function saveSettings() {
    if (!api.enabled || !T) return true;
    if (!settingsReady) return false;
    const select=$("#macroTimezone"), status=$("#macroTimezoneStatus");
    if (select.value===initialZone) return true;
    settingsSaving=true; $("#settingsSave").disabled=true; $("#settingsCancel").disabled=true; select.disabled=true;
    try { await invoke("set_macro_timezone",{timezone:select.value}); initialZone=select.value; return true; }
    catch { status.textContent=tr("macro_timezone_save_failed"); return false; }
    finally { settingsSaving=false; $("#settingsSave").disabled=false; $("#settingsCancel").disabled=false; select.disabled=false; }
  }
  function output(tab,text,line=null,kind="default") {
    tab.macroOutputRenderer=typeof text==='function' ? text : null;
    tab.macroOutput=tab.macroOutputRenderer ? tab.macroOutputRenderer() : text; tab.macroErrorLine=line; tab.macroOutputKind=kind;
    if (curTab()===tab) { paintEditor(); render(tab); }
  }
  function render(tab) {
    const isMacro=tab?.kind === "macro";
    const hint=isMacro ? "macro_editor_hint" : "editor_hint";
    if (editor.dataset) editor.dataset.i18nPlaceholder=hint;
    editor.placeholder=tr(hint);
    $("#toolbar").hidden=isMacro; $("#macroToolbar").hidden=!isMacro;
    $("#sqlResults").hidden=isMacro; $("#macroResults").hidden=!isMacro;
    if (!isMacro) return;
    if (tab.macroOutputRenderer) tab.macroOutput=tab.macroOutputRenderer();
    $("#macroTabOutput").classList?.toggle("macro-history-output",tab.macroOutputKind==="history");
    $("#macroTabOutput").textContent=tab.macroOutput || "";
    const jump=$("#macroErrorJump");
    jump.hidden=!Number.isInteger(tab.macroErrorLine);
    if (!jump.hidden) jump.textContent=tr("macro_jump_error",{line:tab.macroErrorLine});
    $("#macroReattach").hidden=!(tab.filePath && !tab.file);
    $("#macroReattach").disabled=!api.enabled || !!tab.macroBusy;
    for (const selector of ["#macroTabValidate","#macroTabApprove","#macroTabRevoke","#macroTabRun","#macroTabHistory","#macroTabHelp","#macroDebugStart"]) $(selector).disabled=!api.enabled || !!tab.macroBusy;
    $("#macroTabLogSql").disabled=!api.enabled || !!tab.macroBusy;
    $("#macroTabStop").disabled=!api.enabled || !tab.macroRunName || !!tab.macroCancelPending;
    const debugTab=tab.macroResultTab==="debug",paused=!!tab.macroDebugPaused;
    $("#macroResultPanel").hidden=debugTab;$("#macroDebugPanel").hidden=!debugTab;
    $("#macroResultTab").setAttribute?.("aria-selected",String(!debugTab));$("#macroDebugTab").setAttribute?.("aria-selected",String(debugTab));
    $("#macroDebugStep").disabled=!paused;$("#macroDebugContinue").disabled=!paused;$("#macroDebugInspect").disabled=!paused;
    $("#macroDebugStatus").textContent=paused?tr("macro_debug_paused",{line:tab.macroDebugLine}):tab.macroDebugRunning?tr("macro_debug_running"):"";
    const scalar=$("#macroDebugScalar"),grid=$("#macroDebugGrid"),value=tab.macroDebugValue;
    scalar.textContent=value?.kind==="scalar"?value.value:tab.macroDebugError||"";
    grid.replaceChildren?.();
    if(value?.kind==="table") {
      const table=document.createElement("table"),head=document.createElement("thead"),body=document.createElement("tbody"),row=document.createElement("tr");
      for(const column of value.columns){const th=document.createElement("th");th.textContent=column;row.appendChild(th);}head.appendChild(row);
      for(const data of value.rows){const tr=document.createElement("tr");for(const cell of data){const td=document.createElement("td");td.textContent=previewValue(cell);tr.appendChild(td);}body.appendChild(tr);}
      table.appendChild(head);table.appendChild(body);grid.appendChild(table);
      if(value.truncated){const notice=document.createElement("div");notice.textContent=`${value.rows.length}/${value.total_rows} · ${value.columns.length}/${value.total_columns}`;grid.appendChild(notice);}
    }
  }
  function jumpToError() {
    const tab=curTab(), line=tab?.macroErrorLine;
    if (!active() || !Number.isInteger(line)) return;
    const lines=editor.value.split("\n"); let offset=0;
    for (let i=0;i<Math.min(line-1,lines.length);i++) offset+=lines[i].length+1;
    offset=Math.min(offset,editor.value.length); editor.focus(); editor.setSelectionRange(offset,offset);
    const lineHeight=parseFloat(getComputedStyle(editor).lineHeight);
    if (Number.isFinite(lineHeight)) editor.scrollTop=Math.max(0,(line-2)*lineHeight);
    editor.dispatchEvent(new Event("scroll")); updatePos();
  }
  async function validate() {
    const tab=curTab(); if (!active() || !api.enabled || !T) return setMsg(tr("macro_unavailable"),true,false,{key:"macro_unavailable"});
    if (tab.macroBusy) return;
    const text=editor.value, request=tab.macroRequest=(tab.macroRequest || 0)+1;
    try {
      const parsed=await invoke("validate_macro_syntax",{source:text});
      if (!current(tab,text) || request!==tab.macroRequest) return;
      output(tab,()=>[tr("macro_valid"),...validationDetails(parsed,null)].join("\n"));
      try {
        const refs=await invoke("check_macro_references",{source:text});
        if (!current(tab,text) || request!==tab.macroRequest) return;
        output(tab,()=>{
          const issues=[];
          if (refs.connection_matches===0) issues.push(tr("macro_refs_connection_missing"));
          if (refs.connection_matches>1) issues.push(tr("macro_refs_connection_ambiguous"));
          if (refs.connection_matches===1 && refs.connection_supported===false) issues.push(tr("macro_refs_connection_unsupported"));
          if (refs.missing_queries.length) issues.push(tr("macro_refs_missing")+": "+refs.missing_queries.join(", "));
          if (refs.missing_query_connections?.length) issues.push(tr("macro_refs_connection_missing")+": "+refs.missing_query_connections.join(", "));
          if (refs.ambiguous_query_connections?.length) issues.push(tr("macro_refs_connection_ambiguous")+": "+refs.ambiguous_query_connections.join(", "));
          if (refs.unsupported_query_connections?.length) issues.push(tr("macro_refs_connection_unsupported")+": "+refs.unsupported_query_connections.join(", "));
          return [issues.length ? issues.join("\n") : tr("macro_refs_ok"),...validationDetails(parsed,refs.time_zone)].join("\n");
        });
      } catch { if (current(tab,text) && request===tab.macroRequest) output(tab,()=>[tr("macro_refs_error"),...validationDetails(parsed,null)].join("\n")); }
    } catch (error) {
      if (!current(tab,text) || request!==tab.macroRequest) return;
      const reasons={"missing version":"macro_reason_version","unsupported version":"macro_reason_version","unsupported version; migrate legacy macros to version 2":"macro_reason_version","missing macro name":"macro_reason_name","invalid macro name":"macro_reason_name","missing connection":"macro_reason_connection","invalid connection":"macro_reason_connection","missing query":"macro_reason_query","unsupported instruction":"macro_reason_instruction","macro too large":"macro_reason_size","invalid parameter":"macro_reason_parameter","invalid added column":"macro_reason_added_column","invalid CSV import":"macro_reason_csv","invalid Excel import":"macro_reason_excel","invalid Excel export":"macro_reason_export","invalid comparison":"macro_reason_compare","invalid condition":"macro_reason_condition","invalid log":"macro_reason_log","invalid error handler":"macro_reason_error_handler"};
      const line=Number.isInteger(error?.line) && error.line>0 ? error.line : 1;
      const reason=reasons[error?.message] || "macro_reason_other";
      output(tab,()=>tr("macro_invalid",{line,reason:tr(reason)}),line);
    }
  }
  async function approve() {
    const tab=curTab(); if (!active() || !api.enabled || !T || tab.macroBusy) return;
    const text=editor.value, file=tab.file;
    if (!file || text!==tab.savedText) return output(tab,()=>tr("macro_approve_saved_required"));
    tab.macroBusy=true; tab.macroRequest=(tab.macroRequest || 0)+1; render(tab);
    let confirmationSent=false;
    try {
      const parsed=await invoke("validate_macro_syntax",{source:text});
      if (!current(tab,text) || tab.file!==file || tab.savedText!==text) return;
      const review=await invoke("prepare_macro_approval",{fileId:file.id,name:parsed.name});
      if (!current(tab,text) || tab.file!==file || tab.savedText!==text) return;
      const p=review.preview;
      if (p.macro_source.replace(/\r\n/g,"\n")!==text) return output(tab,()=>tr("macro_preview_mismatch"));
      if (!p.time_zone || !p.time_zone_rules) return output(tab,()=>tr("macro_approve_failed"));
      const dbNotice=p.connection_kind!=="sqlite" || (p.query_connection_kinds||[]).some(kind=>kind!=="sqlite");
      const details=[...(dbNotice ? [tr("macro_db_readonly_notice")] : []),...(parsed.os_commands?.length ? [tr("macro_command_notice"), ...parsed.os_commands] : [tr("macro_approve_notice")]),tr("macro_timezone_detail",{zone:p.time_zone,rules:p.time_zone_rules}),
        ...((p.imports || []).length ? ["",tr("macro_csv_preview_notice")] : []),"",p.macro_path,"",p.macro_source,"",p.connection,
        ...(timestampCompareWarning(parsed) ? [timestampCompareWarning(parsed)] : []),
        `${p.connection_kind} ${p.connection_host}:${p.connection_port ?? ""} ${p.connection_database} ${p.connection_user}`,
        ...(p.exports || []).flatMap(path=>["",tr("macro_export_review"),path,warning(path)]),
        ...(p.saved_arrays || []).map(table=>`\nINSERT INTO VEQSQL.${table}`),
        ...(p.error_log_path ? ["",tr("macro_error_log_review"),p.error_log_path,warning(p.error_log_path)] : []),
        ...(p.imports || []).flatMap(item=>["",tr("macro_csv_preview_notice"),item.path,`REPLACE VEQSQL.${item.destination}`,
          tr("macro_result_shape",{rows:item.total_rows,columns:item.total_columns}),item.columns.map((c,i)=>`${previewColumn(c)} (${item.types[i]})`).join("\t"),
          ...item.rows.map(row=>row.map(previewValue).join("\t"))]),
        ...p.queries.map((q,i)=>`\n${q.name} (${p.query_connection_names?.[i] || p.connection})\n${q.sql}${p.destinations?.[i] ? `\nINSERT INTO VEQSQL.${p.destinations[i]}` : ""}`)].join("\n");
      const view=(box)=>{
        const add=(cls,tag="div",text="")=>{const el=document.createElement(tag); el.className=cls; if (text) el.textContent=text; box.appendChild(el); return el;};
        const notice=parsed.os_commands?.length ? [tr("macro_command_notice"), ...parsed.os_commands].join("\n") : tr("macro_approve_notice");
        add("choice-notice","p",notice);
        if (dbNotice) add("choice-notice","p",tr("macro_db_readonly_notice"));
        if (p.imports?.length) add("choice-notice","p",tr("macro_csv_preview_notice"));
        const readable=String(p.macro_path||"").replace(/^\\\\\?\\/,"");
        const name=readable.split(/[\\/]/).pop();
        add("choice-heading","h3",tr("macro_file_list"));
        add("choice-strong","div",name||readable); add("choice-path","div",readable);
        add("choice-meta","div",tr("macro_timezone_detail",{zone:p.time_zone,rules:p.time_zone_rules}));
        const src=add("choice-code","pre"); src.innerHTML=typeof highlightMacro==="function" ? highlightMacro(p.macro_source) : ""; if (!src.innerHTML) src.textContent=p.macro_source;
        add("choice-heading","h3",p.connection);
        add("choice-meta","div",`${p.connection_kind} ${p.connection_host}:${p.connection_port ?? ""} ${p.connection_database} ${p.connection_user}`);
        if (p.queries?.length) add("choice-heading","h3",tr("macro_queries"));
        for (const [i,q] of p.queries.entries()) {
          add("choice-strong","div",q.name);
          if (p.query_connection_names?.[i]) add("choice-meta","div",p.query_connection_names[i]);
          const sql=add("choice-code","pre"); sql.innerHTML=typeof highlight==="function" ? highlight(q.sql) : ""; if (!sql.innerHTML) sql.textContent=q.sql;
          if (p.destinations?.[i]) add("choice-meta","div",`INSERT INTO VEQSQL.${p.destinations[i]}`);
        }
        const more=[...(p.exports||[]).flatMap(path=>[tr("macro_export_review"),path,warning(path)]),
          ...(p.error_log_path ? [tr("macro_error_log_review"),p.error_log_path,warning(p.error_log_path)] : []),
          ...(p.saved_arrays||[]).map(table=>`INSERT INTO VEQSQL.${table}`),
          ...(p.imports||[]).flatMap(item=>[tr("macro_csv_preview_notice"),item.path,`REPLACE VEQSQL.${item.destination}`,tr("macro_result_shape",{rows:item.total_rows,columns:item.total_columns}),item.columns.map((c,i)=>`${previewColumn(c)} (${item.types[i]})`).join("\t"),...item.rows.map(row=>row.map(previewValue).join("\t"))]),
          ...(timestampCompareWarning(parsed) ? [timestampCompareWarning(parsed)] : [])].filter(Boolean);
        if (more.length) add("choice-notice","p",more.join("\n"));
      };
      const choice=await fileChoice(tr("macro_approve_title"),details,[[null,tr("cancel")],["approve",tr("macro_approve")]],view);
      if (choice!=="approve" || !current(tab,text) || tab.file!==file || tab.savedText!==text) return;
      confirmationSent=true;
      await invoke("confirm_macro_approval",{token:review.token});
      const changed=(curTab()===tab ? editor.value : tab.sql) !== text;
      if (S.tabs.includes(tab)) output(tab,()=>(changed ? tr("macro_approval_editor_changed")+"\n" : "")+tr("macro_approved"));
    } catch (error) {
      if (S.tabs.includes(tab) && (confirmationSent || current(tab,text))) {
        const message=String(error), position=/^IMPORT_PREVIEW_INVALID:([1-9][0-9]{0,6}):([0-9]{1,4})$/.exec(message);
        output(tab,()=>position ? tr(position[2]==="0" ? "macro_import_preview_row" : "macro_import_preview_position",{row:position[1],column:position[2]})
          : message==="IMPORT_PREVIEW_COLUMN_NAME_TOO_LONG" ? tr("macro_import_column_name_too_long")
          : message==="Cannot preview import" ? tr("macro_import_preview_failed")
          : message==="Import preview timed out" ? tr("macro_import_preview_timeout")
          : message==="Registered queries exceed the macro size limit" ? tr("macro_query_snapshot_limit") : tr("macro_approve_failed"));
      }
    }
    finally { tab.macroBusy=false; if (curTab()===tab) render(tab); }
  }
  async function revoke() {
    const tab=curTab(); if (!active() || !api.enabled || !T || tab.macroBusy) return;
    const text=editor.value, file=tab.file;
    if (!file) return output(tab,()=>tr("macro_approve_saved_required"));
    tab.macroBusy=true; tab.macroRequest=(tab.macroRequest || 0)+1; render(tab);
    try {
      const previous=[], nextChoice={}, previousChoice={}; let after=null,name=null;
      while (true) {
        const page=await invoke("list_macro_revocations_for_file",{fileId:file.id,after});
        if (!current(tab,text) || tab.file!==file || !Array.isArray(page?.names) || page.names.length>16) return;
        const names=page.names;
        if (!names.length && previous.length) { after=previous.pop(); continue; }
        if (!names.length) return;
        if (names.length===1 && !page.next && !previous.length) { name=names[0]; break; }
        const choices=[[null,tr("cancel")],...names.map(n=>[n,`“${n}”`])];
        if (previous.length) choices.push([previousChoice,tr("macro_revoke_previous")]);
        if (page.next && page.next===names[names.length-1]) choices.push([nextChoice,tr("macro_revoke_next")]);
        const selected=await fileChoice(tr("macro_revoke_choose"),tr("macro_revoke_choose_detail"),choices);
        if (!current(tab,text) || tab.file!==file || selected===null) return;
        if (selected===nextChoice) {previous.push(after);after=page.next;continue;}
        if (selected===previousChoice) {after=previous.pop();continue;}
        if (!names.includes(selected)) return;
        name=selected;break;
      }
      const review=await invoke("prepare_macro_revocation",{fileId:file.id,name});
      if (!current(tab,text) || tab.file!==file) return;
      const choice=await fileChoice(tr("macro_revoke_title"),tr("macro_revoke_details",{name:review.name,path:file.path}),[[null,tr("cancel")],["revoke",tr("macro_revoke")]]);
      if (choice!=="revoke" || !current(tab,text) || tab.file!==file) return;
      await invoke("confirm_macro_revocation",{token:review.token});
      if (S.tabs.includes(tab)) output(tab,()=>tr("macro_revoke_done"));
    } catch(error) {
      const key=String(error)==="Macro is already running" ? "macro_revoke_running" : String(error)==="Too many approvals use this file" ? "macro_revoke_too_many" : "macro_revoke_failed";
      if (S.tabs.includes(tab)) output(tab,()=>tr(key));
    } finally {tab.macroBusy=false; if (curTab()===tab) render(tab);}
  }
  async function pollDebug(tab, request) {
    if(!tab.macroDebugRunning || tab.macroRequest!==request || !S.tabs.includes(tab))return;
    const revision=tab.macroDebugRevision||0;
    try {
      const state=await invoke("macro_debug_status",{name:tab.macroRunName});
      if(!tab.macroDebugRunning || tab.macroRequest!==request)return;
      if(revision===(tab.macroDebugRevision||0)) {
        if(state.state==="paused" && state.pause_id!==tab.macroDebugPauseId){tab.macroDebugValue=null;tab.macroDebugError="";}
        tab.macroDebugPaused=state.state==="paused";tab.macroDebugLine=tab.macroDebugPaused?state.line:null;
        tab.macroDebugPauseId=tab.macroDebugPaused?state.pause_id:null;
        if(curTab()===tab){paintEditor();render(tab);}
      }
    } catch { /* The backend may still be starting or may already have finished. */ }
    if(tab.macroDebugRunning && tab.macroRequest===request)setTimeout(()=>void pollDebug(tab,request),150);
  }
  async function runMacro(debug=false) {
    const tab=curTab(); if (!active() || !api.enabled || !T || tab.macroBusy) return;
    const text=editor.value, file=tab.file;
    if (!file || text!==tab.savedText) return output(tab,()=>tr("macro_approve_saved_required"));
    tab.macroBusy=true; tab.macroRequest=(tab.macroRequest || 0)+1; output(tab,()=>tr("macro_running")); render(tab);
    let started=false, mayHaveSaved=false, treeWarning=false;
    const refreshResults=async()=>{
      if (!mayHaveSaved) return;
      try { await refreshSavedResultTree(); }
      catch { treeWarning=true; }
    };
    try {
      const parsed=await invoke("validate_macro_syntax",{source:text});
      if (!current(tab,text) || tab.file!==file || tab.savedText!==text) return;
      mayHaveSaved=!!(parsed.destinations?.some(Boolean) || parsed.steps?.some(s=>s.kind === "import_csv" || s.kind === "import_excel" || s.kind === "save_array"));
      started=true;
      tab.macroRunName=parsed.name; render(tab);
      if(debug){tab.macroDebugRunning=true;tab.macroDebugPaused=false;tab.macroDebugValue=null;tab.macroDebugError="";tab.macroResultTab="debug";if(typeof syncEditorReadOnly==='function')syncEditorReadOnly();render(tab);}
      const args={fileId:file.id,name:parsed.name};if(debug)args.debugBreakpoints=tab.macroBreakpoints||[];
      const pending=invoke("run_registered_macro",args);
      if(debug)void pollDebug(tab,tab.macroRequest);
      const run=await pending;
      await refreshResults();
      if (!S.tabs.includes(tab)) return;
      const changed=(curTab()===tab ? editor.value : tab.sql) !== text;
      output(tab,()=>(changed ? tr("macro_run_editor_changed")+"\n" : "")+[tr("macro_run_preview"),tr("macro_timezone_validation",{zone:run.time_zone}),tr("macro_run_id",{id:run.run_id}),tr("macro_result_count",{count:run.total_results}),
        ...(run.baseline_stopped ? [tr("macro_baseline_stopped")] : []),...(run.exports || []).map(path=>`${tr("macro_export_created")}: ${path}`),
        ...(run.comparisons || []).map(c=>c.previous_run_id==null ? `\n${c.table}: ${tr("macro_compare_baseline")}` : `\n${c.table}: ${tr("macro_compare_counts",{added:c.added,deleted:c.deleted,modified:c.modified})}\n${tr("macro_compare_previous")}: ${c.previous_run_id}`),
        ...run.results.flatMap((result,i)=>[`\n${i+1}: ${tr("macro_result_shape",{rows:result.total_rows,columns:result.total_columns})}`,result.columns.map(previewColumn).join("\t"),...result.rows.map(row=>row.map(previewValue).join("\t"))])].join("\n")+(treeWarning ? "\n"+tr("macro_tree_refresh_failed") : ""));
    } catch (error) {
      if (started) await refreshResults();
      if (!S.tabs.includes(tab) || (!started && !current(tab,text))) return;
      const message=String(error);
      const code=/^Macro execution stopped \(([A-Z_]+)\)$/.exec(message)?.[1];
      if (code==="CANCELLED") return output(tab,()=>tr("macro_stage_STOPPED"));
      const changed=started && (curTab()===tab ? editor.value : tab.sql) !== text;
      output(tab,()=>{
        const reason=executionErrors.has(code) ? "\n"+tr("macro_run_reason",{reason:tr("macro_error_"+code)}) : code?.startsWith("COMMAND_") ? "\n"+tr("macro_run_reason",{reason:tr("macro_error_command")+` (${code})`}) : "";
        return (changed ? tr("macro_run_editor_changed")+"\n" : "")+(/history (?:and external error log )?could not be recorded/i.test(message) ? tr("macro_recording_failed") : /Macro is already running/.test(message) ? tr("macro_run_already_running") : /Macro or its dependencies changed; approve it again/.test(message) ? tr("macro_run_changed") : /Macro is not approved/.test(message) ? tr("macro_run_not_approved") : /Macro approval key is unavailable/.test(message) ? tr("macro_run_key_unavailable") : /Macro time zone is unavailable/.test(message) ? tr("macro_run_timezone_unavailable") : message === "This macro connection is not supported yet" ? tr("macro_run_unsupported_connection") : message === "Registered query was not found" ? tr("macro_run_missing_query") : message === "Registered queries exceed the macro size limit" ? tr("macro_query_snapshot_limit") : ["Macro connection was not found","Macro connection name is ambiguous"].includes(message) ? tr("macro_run_missing_connection") : tr("macro_run_failed"))+reason+(treeWarning ? "\n"+tr("macro_tree_refresh_failed") : "");
      });
    } finally { tab.macroDebugRunning=false;tab.macroDebugPaused=false;tab.macroDebugLine=null;tab.macroRunName=null; tab.macroCancelPending=false; tab.macroBusy=false; if (curTab()===tab){if(typeof syncEditorReadOnly==='function')syncEditorReadOnly();paintEditor();render(tab);} }
  }
  async function debugResume(step) {
    const tab=curTab();if(!tab?.macroDebugPaused||!tab.macroRunName)return;
    tab.macroDebugRevision=(tab.macroDebugRevision||0)+1;tab.macroDebugPaused=false;tab.macroDebugLine=null;tab.macroDebugPauseId=null;tab.macroDebugValue=null;render(tab);
    try {await invoke("macro_debug_resume",{name:tab.macroRunName,step});}
    catch {tab.macroDebugError=tr("macro_debug_inspect_failed");render(tab);}
  }
  async function debugInspect() {
    const tab=curTab(),variable=$("#macroDebugInput").value.trim();if(!tab?.macroDebugPaused||!tab.macroRunName||!variable)return;
    const name=tab.macroRunName,pauseId=tab.macroDebugPauseId,revision=tab.macroDebugRevision||0;
    try {const value=await invoke("macro_debug_inspect",{name,variable});if(tab.macroDebugPaused&&tab.macroDebugPauseId===pauseId&&(tab.macroDebugRevision||0)===revision&&tab.macroRunName===name){tab.macroDebugValue=value;tab.macroDebugError="";render(tab);}}
    catch {if(tab.macroDebugPaused&&tab.macroDebugPauseId===pauseId&&(tab.macroDebugRevision||0)===revision){tab.macroDebugValue=null;tab.macroDebugError=tr("macro_debug_inspect_failed");render(tab);}}
  }
  async function stopMacro() {
    const tab=curTab();
    if (!active() || !tab?.macroRunName || tab.macroCancelPending) return;
    tab.macroCancelPending=true; render(tab);
    try { await invoke("cancel_registered_macro",{name:tab.macroRunName}); }
    catch { tab.macroCancelPending=false; if (curTab()===tab) render(tab); }
  }
  async function history() {
    const tab=curTab(); if (!active() || !api.enabled || !T || tab.macroBusy) return;
    tab.macroBusy=true; tab.macroRequest=(tab.macroRequest || 0)+1; render(tab);
    try {
      const [historyResult,emergencyResult]=await Promise.allSettled([invoke("list_macro_history"),invoke("macro_emergency_summary")]);
      if (!S.tabs.includes(tab)) return;
      const emergency=emergencyResult.status==="fulfilled" ? emergencyResult.value : null;
      const emergencyNotice=()=>{
        let notice=emergency && Number.isSafeInteger(emergency.count) && emergency.count>=0 && typeof emergency.truncated==="boolean"
          ? (emergency.count || emergency.truncated ? tr(emergency.truncated ? "macro_emergency_count_partial" : "macro_emergency_count",{count:emergency.count}) : "")
          : tr("macro_emergency_unavailable");
        if (notice && emergency && typeof emergency.latest_modified_utc==="string" && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?\+00:00$/.test(emergency.latest_modified_utc))
          notice+="\n"+tr("macro_emergency_modified",{time:emergency.latest_modified_utc});
        return notice;
      };
      if (historyResult.status!=="fulfilled" || !Array.isArray(historyResult.value)) return output(tab,()=>[tr("macro_history_failed"),emergencyNotice()].filter(Boolean).join("\n"),null,"history");
      const entries=historyResult.value;
      const statuses=new Set(["running","succeeded","failed","skipped","approval_pending","recording_failed"]);
      const stages=new Set(["starting","REJECTED","EXPORT","LOG","COMPARE","IMPORT","SAVE","QUERY","STOPPED","BASELINE","DONE"]);
      const errors=new Set(["CONNECT_FAILED","CONNECT_TIMEOUT","CONNECT_CANCEL_FAILED","QUERY_FAILED","QUERY_TIMEOUT","QUERY_CANCEL_FAILED","COMMAND_STOP_UNCONFIRMED","UNSAFE_QUERY","RESULT_INCOMPLETE","RESULT_LIMIT","SAVE_FAILED","INVALID_MACRO","PARAMETER_MISMATCH","IMPORT_FAILED","IMPORT_TIMEOUT","COMPARE_FAILED","COMPARE_TIMEOUT","EXPORT_FAILED","EXPORT_TIMEOUT","EXTERNAL_LOG_FAILED","NOT_APPROVED","CHANGED_SINCE_APPROVAL","KEY_UNAVAILABLE","APPROVAL_UNAVAILABLE","PATH_MISMATCH","ALREADY_RUNNING","LOCK_UNAVAILABLE","UNSUPPORTED_CONNECTION","MISSED_SCHEDULE"]);
      output(tab,()=>{
        const historyText=entries.length ? [tr("macro_history_notice"),...entries.map(e=>`\n${e.macro_id} · ${statuses.has(e.status) ? tr("macro_status_"+e.status) : e.status}\n${e.started_at} — ${e.finished_at || "—"} · ${stages.has(e.stage) ? tr("macro_stage_"+e.stage) : e.stage} · ${e.rows ?? "—"}\n${tr("macro_timezone_label")}: ${e.timezone==="UNKNOWN" ? tr("macro_timezone_unknown") : e.timezone}\n${e.run_id}${e.error_code ? ` · ${errors.has(e.error_code) ? tr("macro_error_"+e.error_code) : e.error_code}` : ""}${(e.events || []).map(m=>`\n  ${m}`).join("")}`)].join("\n") : tr("macro_history_empty");
        return [emergencyNotice(),historyText].filter(Boolean).join("\n");
      },null,"history");
    } catch { if (S.tabs.includes(tab)) output(tab,()=>tr("macro_history_failed"),null,"history"); }
    finally { tab.macroBusy=false; if (curTab()===tab) render(tab); }
  }
  async function reattach() {
    const tab=curTab(); if (!active() || !api.enabled || !T || tab.macroBusy || tab.file || !tab.filePath) return;
    const path=tab.filePath, saved=tab.savedText;
    tab.macroBusy=true; tab.macroRequest=(tab.macroRequest || 0)+1; render(tab);
    try {
      const selected=await invoke("choose_text_files",{english:SafeSqlI18n.getLanguage()==="en",labels:SafeSqlI18n.fileDialogLabels?.(),macroFile:true});
      if (!selected.length || curTab()!==tab || tab.file || tab.filePath!==path || tab.savedText!==saved) return;
      const loaded=await invoke("read_text_file",{id:selected[0].id,encoding:tab.encoding || "utf8"});
      if (curTab()!==tab || tab.file || tab.filePath!==path || tab.savedText!==saved) return;
      if (loaded.text.replace(/\r\n/g,"\n")!==saved) return output(tab,()=>tr("macro_file_changed"));
      tab.file={...selected[0],...loaded}; tab.filePath=selected[0].path;
      output(tab,()=>tr("macro_reattached")); queueWorkspaceSave();
    } catch { if (curTab()===tab) output(tab,()=>tr("macro_file_error")); }
    finally { tab.macroBusy=false; if (curTab()===tab) render(tab); }
  }
  $("#macroErrorJump").onclick=jumpToError;
  $("#macroReattach").onclick=reattach;
  $("#macroTabValidate").onclick=validate; $("#macroTabApprove").onclick=approve; $("#macroTabRun").onclick=()=>runMacro(false); $("#macroTabHistory").onclick=history;
  $("#macroDebugStart").onclick=()=>runMacro(true);$("#macroDebugStep").onclick=()=>debugResume(true);$("#macroDebugContinue").onclick=()=>debugResume(false);
  $("#macroResultTab").onclick=()=>{const tab=curTab();if(active()){tab.macroResultTab="result";render(tab);}};
  $("#macroDebugTab").onclick=()=>{const tab=curTab();if(active()){tab.macroResultTab="debug";render(tab);}};
  $("#macroDebugInspect").onclick=debugInspect;$("#macroDebugInput").onkeydown=e=>{if(e.key==="Enter"){e.preventDefault();void debugInspect();}};
  $("#macroTabStop").onclick=stopMacro;
  $("#macroTabLogSql").onclick=async()=>{
    const id="__veqsql_macro_history";
    if(!api.enabled || !T || !S.conns?.some(connection=>connection.id===id)) return;
    try {
      await connectConn(id);
      newTab(tr("macro_log_sql"),"SELECT r.started_at, r.macro_id, r.status, e.message\nFROM macro_run AS r\nLEFT JOIN macro_event AS e ON e.run_id = r.run_id\nORDER BY r.rowid DESC, e.rowid",id);
    } catch { setMsg(tr("macro_history_failed"),true); }
  };
  $("#macroTabRevoke").onclick=revoke;
  $("#macroTabHelp").onclick=()=>{const tab=curTab(); if(active() && api.enabled && !tab.macroBusy) output(tab,()=>tr("macro_help_text")+"\n\n"+tr("macro_help_v2")+"\n\n"+tr("macro_command_notice")+'\n\ntry\n    code = command "echo hello"\n    log code\ncatch error\n    log error\nend\n\ncommand_stdout / command_stderr'+"\n\n"+tr("macro_help_import_examples"));};
  $("#btnMacroEditor").onclick=()=>{
    if (!api.enabled) return;
    $("#fileMenu").open=false;
    newTab(tr("macro_new_tab"),"",null,"macro");
    queueWorkspaceSave();
    editor.focus();
  };
  async function restoreRecentMacroFiles() {
    await workspaceReady;
    for (const tab of S.tabs.filter(t=>t.kind === "macro" && t.filePath && !t.file)) {
      const path=tab.filePath, saved=tab.savedText;
      try {
        const recent=await invoke("recent_files");
        const index=recent.indexOf(path);
        if (index<0) { output(tab,()=>tr("macro_reopen_file")); continue; }
        const selected=await invoke("choose_recent_file",{index,expectedPath:path});
        const loaded=await invoke("read_text_file",{id:selected.id,encoding:tab.encoding || "utf8"});
        if (!S.tabs.includes(tab) || tab.file || tab.filePath!==path || tab.savedText!==saved) continue;
        if (loaded.text.replace(/\r\n/g,"\n")!==saved) { output(tab,()=>tr("macro_file_changed")); continue; }
        tab.file={...selected,...loaded};
        void globalThis.VeqSqlMacroQuerySidebar?.remember(selected);
      } catch { output(tab,()=>tr("macro_reopen_file")); }
    }
    render(curTab());
  }
  if (T) invoke("macro_feature_enabled").then(enabled=>{
    api.enabled=enabled===true;
    $("#btnMacroEditor").hidden=!api.enabled;
    if (typeof VeqSqlMacroQuerySidebar !== "undefined") VeqSqlMacroQuerySidebar.setEnabled(api.enabled);
    render(curTab());
    if (api.enabled) void restoreRecentMacroFiles();
  }).catch(()=>{api.enabled=false; render(curTab());});
})();
