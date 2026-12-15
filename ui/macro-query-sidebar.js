"use strict";

var VeqSqlMacroQuerySidebar = (() => {
  const section=$("#macroQuerySection"), list=$("#macroQuerySidebarList"), status=$("#macroQuerySidebarStatus");
  const filesSection=$("#macroFileSection"), filesList=$("#macroFileSidebarList"), filesStatus=$("#macroFileSidebarStatus");
  const nameDlg=$("#macroQueryNameDlg"), nameInput=$("#macroQueryNewName"), nameStatus=$("#macroQueryNameStatus");
  let enabled=false, revision=0, fileRevision=0, pending=null, saving=false, nameStatusKey=null;
  const tr=(key,values)=>SafeSqlI18n.translate(key,values);
  const newQuery=()=>{if(enabled) newTab(tr("macro_query_new"),"",S.activeConn);};
  const newMacro=()=>{if(enabled) $("#btnMacroEditor").click();};
  function menu(event,items){event.preventDefault();event.stopPropagation();showMenu(event.clientX,event.clientY,items);}
  async function refresh() {
    if(!enabled||!T)return;const request=++revision;
    try {
      await workspaceReady;const queries=await invoke("list_macro_queries");
      if(!enabled||request!==revision)return;
      list.replaceChildren(...queries.map(query=>{
        const b=document.createElement("button");b.type="button";
        const matches=(S.conns||[]).filter(c=>c.id===query.connection_id);
        const linked=matches.length===1 ? matches[0].name : query.connection_id;
        b.textContent=query.name+(query.connection_id ? ` / ${linked}` : "");b.title=b.textContent;
        b.onclick=async()=>{try {const latest=await invoke("list_macro_queries");const current=latest.find(q=>q.name===query.name);if(!enabled)return;if(!current){await refresh();return;}newTab(current.name,current.sql,current.connection_id || curTab()?.conn);}catch{status.textContent=tr("macro_query_sidebar_error");}};
        b.oncontextmenu=e=>{const x=e.clientX,y=e.clientY;menu(e,[{menuKey:"macro_query_open",fn:()=>b.onclick()},
          {menuKey:"macro_validation_connection",fn:()=>chooseConnection(query,x,y)},
          {menuKey:"macro_query_rename",fn:()=>rename("query",query)}, {menuKey:"macro_query_update",fn:()=>update(query)}, {menuKey:"macro_query_delete",danger:true,fn:()=>remove(query)}]);};
        return b;
      }));status.textContent=queries.length?"":tr("macro_query_empty");
    }catch{if(enabled&&request===revision){list.replaceChildren();status.textContent=tr("macro_query_sidebar_error");}}
  }
  function chooseConnection(query,x,y){
    const assign=async connectionId=>{try{
      await invoke("set_macro_query_connection",{name:query.name,expectedSql:query.sql,
        expectedConnection:query.connection_id??null,connectionId});await refresh();
    }catch{status.textContent=tr("macro_query_changed");}};
    const choices=[{dataText:tr("business_default"),fn:()=>assign(null)},...(S.conns||[])
      .filter(c=>c.id!=="__veqsql_macro_history"&&c.id!==SAVED_RESULTS_ID)
      .map(c=>({dataText:`${c.name} (${c.kind})`,fn:()=>assign(c.id)}))];
    showMenu(x,y,choices);
  }
  async function update(query){
    const tab=curTab(),sql=editor.value;if(!enabled||tab?.kind==="macro"||!sql.trim()){status.textContent=tr("macro_query_sql_tab_required");return;}
    const choice=await fileChoice(tr("macro_query_update_title"),tr("macro_query_update_confirm",{name:query.name}),[[null,tr("cancel")],["update",tr("macro_query_update")]]);
    if(choice!=="update")return;
    if(curTab()!==tab||editor.value!==sql){status.textContent=tr("macro_query_changed");return;}
    try{await invoke("update_macro_query",{name:query.name,expected:query.sql,expectedConnection:query.connection_id ?? null,sql});await refresh();}
    catch{status.textContent=tr("macro_query_changed");}
  }
  async function remove(query){
    const choice=await fileChoice(tr("macro_query_delete_title"),tr("macro_query_delete_confirm",{name:query.name}),[[null,tr("cancel")],["delete",tr("macro_query_delete")]]);
    if(choice!=="delete")return;
    try{await invoke("delete_macro_query",{name:query.name,expected:query.sql,expectedConnection:query.connection_id ?? null});await refresh();}catch{status.textContent=tr("macro_query_changed");}
  }
  async function register(tab){
    if(!enabled||!T||!tab||tab.kind==="macro"||nameDlg.open||saving)return;
    const index=S.tabs.indexOf(tab);if(index<0)return;if(curTab()!==tab)selectTab(index);
    const sql=editor.value,name=tab.title;
    if(!sql.trim()||typeof name!=="string"||!name.trim()){setMsg(tr("macro_query_error"),true,false,{key:"macro_query_error"});return;}
    saving=true;
    try{await invoke("create_macro_query",{name,sql,connectionId:tab.conn || null});await refresh();setMsg(tr("macro_query_registered",{name}),false,true,{key:"macro_query_registered",values:{name}});}
    catch(error){const key=String(error).includes("already exists")?"macro_query_duplicate":"macro_query_error";setMsg(tr(key),true,false,{key});}
    finally{saving=false;}
  }
  function renderNameDialog(){
    if(!pending)return;const kind=pending.kind;
    $("#macroQueryNameTitle").textContent=tr(kind==="query"?"macro_query_rename":"macro_file_rename");
    $("#macroQueryNameSave").textContent=tr("save");
    $("#macroQueryNameLabel").textContent=tr(kind==="query"?"macro_query_name":"macro_display_name");
    $("#macroQueryNameHelp").textContent=tr(kind==="query"?"macro_query_rename_help":"macro_file_rename_help");
    nameStatus.textContent=nameStatusKey?tr(nameStatusKey):"";
  }
  function rename(kind,item){
    if(!enabled||!T||nameDlg.open||saving)return;
    pending={kind,item};nameInput.value=kind==="query"?item.name:(item.label??item.path.split(/[\\/]/).pop()??item.path);
    nameStatusKey=null;renderNameDialog();nameDlg.showModal();nameInput.focus();
  }
  $("#macroQueryNameCancel").onclick=()=>{if(saving)return;pending=null;nameDlg.close();};
  nameDlg.oncancel=e=>{if(saving){e.preventDefault();return;}pending=null;};
  $("#macroQueryNameSave").onclick=async()=>{
    if(!enabled||!pending||saving)return;const current=pending,name=nameInput.value;
    if(!name.trim()||name!==name.trim()){nameStatusKey="macro_query_error";renderNameDialog();return;}
    saving=true;nameInput.disabled=$("#macroQueryNameSave").disabled=$("#macroQueryNameCancel").disabled=true;
    try{
      if(current.kind==="query"){
        if(name!==current.item.name)await invoke("rename_macro_query",{name:current.item.name,expected:current.item.sql,expectedConnection:current.item.connection_id ?? null,newName:name});
      }else await invoke("rename_macro_file_link",{path:current.item.path,expected:current.item.label??null,label:name});
      pending=null;nameDlg.close();await(current.kind==="query"?refresh():refreshFiles());
    }catch{ nameStatusKey=current.kind==="query"?"macro_query_rename_error":"macro_file_rename_error";renderNameDialog(); }
    finally{saving=false;nameInput.disabled=$("#macroQueryNameSave").disabled=$("#macroQueryNameCancel").disabled=false;}
  };
  async function refreshFiles(){
    if(!enabled||!T)return;const request=++fileRevision;
    try{await workspaceReady;const files=await invoke("list_macro_file_links");if(!enabled||request!==fileRevision)return;
      filesList.replaceChildren(...files.map(file=>{const b=document.createElement("button");b.type="button";
        const label=file.label??(file.path.split(/[\\/]/).pop()||file.path);b.textContent=(file.available?"📄 ":"⚠ ")+label;
        b.title=file.path+(file.available?"":" — "+tr("macro_file_missing"));
        b.onclick=async()=>{try{const selected=await invoke("open_macro_file_link",{path:file.path});await openSelectedFiles([selected],"macro");}catch(error){await refreshFiles();filesStatus.textContent=tr(String(error).includes("Macro file link unavailable")?"macro_file_missing":"macro_file_link_error");}};b.oncontextmenu=e=>menu(e,[{menuKey:"macro_query_open",fn:()=>b.onclick()},{menuKey:"macro_file_rename",fn:()=>rename("file",file)}]);return b;}));
      filesStatus.textContent=files.length?"":tr("macro_file_empty");
    }catch{if(enabled&&request===fileRevision){filesList.replaceChildren();filesStatus.textContent=tr("macro_file_link_error");}}
  }
  async function remember(file){if(!enabled||!file?.id)return;try{await invoke("remember_macro_file",{fileId:file.id});await refreshFiles();}catch{filesStatus.textContent=tr("macro_file_link_error");}}
  $("#macroQueryNew").onclick=e=>{e.preventDefault();e.stopPropagation();newQuery();};
  $("#macroFileNew").onclick=e=>{e.preventDefault();e.stopPropagation();newMacro();};
  section.oncontextmenu=e=>menu(e,[{menuKey:"macro_query_new",fn:newQuery}]);
  filesSection.oncontextmenu=e=>menu(e,[{menuKey:"macro_file_new",fn:newMacro}]);
  $("#macroFileAdd").onclick=()=>chooseAndOpenFiles(true);
  $("#macroQueryRefresh").onclick=()=>void refresh();$("#macroFileRefresh").onclick=()=>void refreshFiles();
  $("#languageSelect").addEventListener("change",()=>{if(enabled){status.textContent=filesStatus.textContent=tr("legacy_6dc96d99ab72");if(nameDlg.open)renderNameDialog();void refresh();void refreshFiles();}});
  return {refresh,refreshFiles,remember,register,setEnabled(value){enabled=value===true;section.hidden=filesSection.hidden=!enabled;
    if(enabled){void refresh();void refreshFiles();}else{revision++;fileRevision++;list.replaceChildren();filesList.replaceChildren();status.textContent=filesStatus.textContent="";}}};
})();
