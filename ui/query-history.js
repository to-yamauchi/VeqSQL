"use strict";

globalThis.VeqSqlQueryHistory = (() => {
  const dialog = $("#sqlHistoryDlg"), search = $("#sqlHistorySearch"), list = $("#sqlHistoryList");
  const sql = $("#sqlHistorySql"), openTab = $("#sqlHistoryOpenTab"), status = $("#sqlHistoryStatus");
  const warning = $("#sqlHistoryWarning"), tr = SafeSqlI18n.translate;
  const demoEntries = [];
  let entries = [], selected = null, writes = Promise.resolve(), saveWarning = "";
  let openRequest = 0, phase = "idle";

  function record({ connectionId, connection, kind, sql }) {
    const entry = { timestamp: Date.now(), connectionId, connection, kind, sql: sql.trim() };
    if (!entry.sql) return;
    writes = writes.then(async () => {
      if (T) await invoke("record_sql_history", { entry });
      else {
        demoEntries.unshift(entry);
        demoEntries.length = Math.min(demoEntries.length, 1_000);
      }
    }).catch((error) => {
      saveWarning = error?.message || String(error);
    });
  }

  function showStatus(message, target = status) {
    target.textContent = message;
    target.hidden = !message;
  }

  function select(entry) {
    selected = entry;
    sql.textContent = entry?.sql || "";
    openTab.disabled = !entry;
    Array.from(list.children).forEach((button) => {
      button.setAttribute("aria-pressed", String(button.historyEntry === entry));
    });
  }

  function render() {
    const term = search.value.trim().toLowerCase();
    const filtered = term ? entries.filter((entry) => entry.sql.toLowerCase().includes(term)
        || entry.connection.toLowerCase().includes(term)) : entries;
    const date = new Intl.DateTimeFormat(SafeSqlI18n.getLanguage(), { dateStyle: "short", timeStyle: "medium" });
    list.replaceChildren(...filtered.map((entry) => {
      const button = document.createElement("button");
      button.type = "button";
      button.historyEntry = entry;
      const meta = document.createElement("span"), summary = document.createElement("span");
      meta.className = "sql-history-meta";
      meta.textContent = [date.format(entry.timestamp), entry.connection, tr("sql_history_" + entry.kind)].filter(Boolean).join(" · ");
      meta.title = meta.textContent;
      summary.className = "sql-history-summary";
      summary.dir = "ltr";
      summary.textContent = entry.sql.slice(0, 200).replace(/\s+/g, " ");
      button.append(meta, summary);
      button.onclick = () => select(entry);
      return button;
    }));
    showStatus(filtered.length ? "" : tr(entries.length ? "sql_history_no_match" : "sql_history_empty"));
    select(filtered.includes(selected) ? selected : filtered[0]);
  }

  $("#btnSqlHistory").onclick = async () => {
    $("#fileMenu").open = false;
    const request = ++openRequest;
    search.value = "";
    search.disabled = true;
    entries = [];
    phase = "loading";
    list.replaceChildren();
    select(null);
    showStatus(tr("sql_history_loading"));
    showStatus("", warning);
    dialog.showModal();
    try {
      await writes;
      const loaded = T ? await invoke("list_sql_history") : demoEntries.slice();
      if (!dialog.open || request !== openRequest) return;
      entries = loaded;
      phase = "ready";
      search.disabled = false;
      search.focus();
      render();
    } catch {
      if (dialog.open && request === openRequest) { phase = "error"; showStatus(tr("legacy_8534f5813c5f")); }
    } finally {
      if (dialog.open && request === openRequest && saveWarning) {
        showStatus(SafeSqlI18n.translateText(saveWarning), warning);
      }
    }
  };

  search.oninput = render;
  $("#languageSelect").addEventListener("change", () => {
    if (!dialog.open) return;
    if (phase === "ready") render();
    else if (phase === "loading") showStatus(tr("sql_history_loading"));
    else if (phase === "error") showStatus(tr("legacy_8534f5813c5f"));
    if (saveWarning) showStatus(SafeSqlI18n.translateText(saveWarning), warning);
  });
  openTab.onclick = () => {
    if (!selected) return;
    const entry = selected;
    dialog.close();
    newTab(null, entry.sql, S.conns.some(c => c.id === entry.connectionId) ? entry.connectionId : "");
    editor.focus();
  };

  return { record, flush: () => writes };
})();
