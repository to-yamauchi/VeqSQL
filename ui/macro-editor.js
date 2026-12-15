"use strict";

(() => {
  const tr = (key, values) => SafeSqlI18n.translate(key, values);
  const queryDialog = $("#macroQueriesDlg"), queryList = $("#macroQueryList"), queryStatus = $("#macroQueryStatus");
  let queries = [], loading = false;
  async function refreshQueries() {
    queries = await invoke("list_macro_queries");
    queryList.replaceChildren(...queries.map((query, index) => {
      const option = document.createElement("option");
      option.value = String(index);
      option.textContent = query.name;
      return option;
    }));
    $("#macroQuerySql").textContent = "";
  }
  async function refreshAfterChange(successKey) {
    try { await refreshQueries(); queryStatus.textContent=tr(successKey); }
    catch {
      // The mutation already succeeded. Do not leave stale entries available
      // or imply that retrying the mutation is necessary.
      queries=[]; queryList.replaceChildren(); $("#macroQuerySql").textContent="";
      queryStatus.textContent=tr("macro_query_refresh_failed_after_change");
    }
    if (typeof VeqSqlMacroQuerySidebar !== "undefined") void VeqSqlMacroQuerySidebar.refresh();
  }
  $("#btnMacroQueries").onclick = async () => {
    $("#fileMenu").open = false;
    queryStatus.textContent = "";
    queries=[]; queryList.replaceChildren(); $("#macroQuerySql").textContent="";
    queryDialog.showModal();
    if (!T) { queryStatus.textContent = tr("macro_no_preview"); return; }
    try { await workspaceReady; await refreshQueries(); }
    catch { queryStatus.textContent = tr("macro_query_error"); }
  };
  $("#macroQueriesClose").onclick = () => queryDialog.close();
  queryList.onchange = () => { $("#macroQuerySql").textContent = queries[Number(queryList.value)]?.sql || ""; };
  $("#macroQueryOpen").onclick = () => {
    if (queryList.selectedIndex < 0) return;
    const query = queries[Number(queryList.value)];
    if (!query) return;
    queryDialog.close();
    newTab(query.name, query.sql, query.connection_id || curTab().conn);
  };
  $("#macroQueryDelete").onclick = async () => {
    if (!T || loading || queryList.selectedIndex < 0) return;
    const selection=queryList.value, query=queries[Number(selection)];
    if (!query) return;
    loading=true; $("#macroQueryDelete").disabled=true;
    try {
      const selected=await fileChoice(tr("macro_query_delete_title"),tr("macro_query_delete_confirm",{name:query.name}),
        [[null,tr("cancel")],["delete",tr("macro_query_delete")]]);
      if (selected!=="delete") return;
      if (!queryDialog.open || queryList.value!==selection || queries[Number(selection)]!==query) { queryStatus.textContent=tr("macro_query_changed"); return; }
      await invoke("delete_macro_query",{name:query.name,expected:query.sql,expectedConnection:query.connection_id ?? null});
      await refreshAfterChange("macro_query_deleted");
    } catch(error) {
      queryStatus.textContent=tr(String(error).includes("changed") ? "macro_query_changed" : "macro_query_error");
    } finally { loading=false; $("#macroQueryDelete").disabled=false; }
  };
  $("#macroQueryUpdate").onclick = async () => {
    if (!T || loading || queryList.selectedIndex < 0) return;
    const tab = curTab(), query = queries[Number(queryList.value)], sql = editor.value;
    if (tab?.kind === "macro" || (tab?.kind && tab.kind !== "sql")) { queryStatus.textContent = tr("macro_query_sql_tab_required"); return; }
    if (!query || !sql.trim()) { queryStatus.textContent = tr("macro_query_error"); return; }
    loading = true; $("#macroQueryUpdate").disabled = true;
    try {
      const selected = await fileChoice(tr("macro_query_update_title"), tr("macro_query_update_confirm", {name:query.name}),
        [[null, tr("cancel")], ["update", tr("macro_query_update")]]);
      if (selected !== "update") return;
      if (!queryDialog.open || curTab() !== tab || editor.value !== sql) { queryStatus.textContent = tr("macro_query_changed"); return; }
      await invoke("update_macro_query", {name:query.name, expected:query.sql, expectedConnection:query.connection_id ?? null, sql});
      await refreshAfterChange("macro_query_updated");
    } catch (error) {
      queryStatus.textContent = tr(String(error).includes("changed") ? "macro_query_changed" : "macro_query_error");
    } finally { loading = false; $("#macroQueryUpdate").disabled = false; }
  };
  $("#macroQueryCreate").onclick = async () => {
    if (!T || loading) return;
    const tab=curTab();
    if (tab?.kind === "macro" || (tab?.kind && tab.kind !== "sql")) { queryStatus.textContent = tr("macro_query_sql_tab_required"); return; }
    const name = $("#macroQueryName").value.trim(), sql = editor.value;
    if (!name || !sql.trim()) { queryStatus.textContent = tr("macro_query_error"); return; }
    loading = true; $("#macroQueryCreate").disabled = true;
    try {
      await invoke("create_macro_query", {name, sql, connectionId:tab?.conn || null});
      await refreshAfterChange("macro_query_saved");
    } catch (error) {
      queryStatus.textContent = tr(String(error).includes("already exists") ? "macro_query_duplicate" : "macro_query_error");
    } finally { loading = false; $("#macroQueryCreate").disabled = false; }
  };
})();
