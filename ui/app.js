"use strict";
// VeqSQL UI。Tauri 上では window.__TAURI__ 経由でコアを呼び、
// ブラウザ単体で開いた場合は下の mock で動かして外観を確認できる。
const T = window.__TAURI__;
const $ = (s) => document.querySelector(s);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------------- アイコン ----------------
const sv = (p, sz = 15) => `<svg viewBox="0 0 16 16" width="${sz}" height="${sz}" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">${p}</svg>`;
const ICON = {
  chev: sv('<path d="m6 3 5 5-5 5"/>', 10),
  conn: sv('<ellipse cx="8" cy="4" rx="5" ry="2"/><path d="M3 4v8c0 1.1 2.2 2 5 2s5-.9 5-2V4M3 8c0 1.1 2.2 2 5 2s5-.9 5-2"/>'),
  db: sv('<ellipse cx="8" cy="4" rx="5" ry="2"/><path d="M3 4v8c0 1.1 2.2 2 5 2s5-.9 5-2V4M3 8c0 1.1 2.2 2 5 2s5-.9 5-2"/>'),
  schema: sv('<path d="M8 2 2 5l6 3 6-3-6-3ZM2 8l6 3 6-3M2 11l6 3 6-3"/>'),
  folder: sv('<path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h2.8l1.4 1.5h4.8A1.5 1.5 0 0 1 14 6v5.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5v-7Z"/>'),
  table: sv('<rect x="2" y="3" width="12" height="10" rx="1.5"/><path d="M2 6.5h12M6 6.5V13"/>'),
  view: sv('<path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8Z"/><circle cx="8" cy="8" r="2"/>'),
  proc: sv('<path d="M5.5 3C4 3 4 4 4 5v1.5C4 7.3 3.3 8 2.5 8 3.3 8 4 8.7 4 9.5V11c0 1 0 2 1.5 2M10.5 3C12 3 12 4 12 5v1.5c0 .8.7 1.5 1.5 1.5-.8 0-1.5.7-1.5 1.5V11c0 1 0 2-1.5 2"/>'),
  index: sv('<path d="M3 4h10M3 8h7M3 12h4"/>'),
  column: sv('<circle cx="8" cy="8" r="1.6" fill="currentColor"/>', 12),
  pk: sv('<circle cx="5" cy="8" r="2.5"/><path d="M7.5 8H14M12 8v2.5"/>', 13),
  sun: sv('<circle cx="8" cy="8" r="3"/><path d="M8 1.5v1.5M8 13v1.5M1.5 8H3M13 8h1.5M3.4 3.4l1 1M11.6 11.6l1 1M12.6 3.4l-1 1M4.4 11.6l-1 1"/>', 16),
  moon: sv('<path d="M13.5 9.5A5.5 5.5 0 0 1 6.5 2.5a5.5 5.5 0 1 0 7 7Z"/>', 16),
};
ICON.func = ICON.proc;
const KIND_LABEL = { mysql: "MySQL", postgres: "PG", sqlite: "SQLite", mssql: "MSSQL", odbc: "ODBC" };

// ---------------- モック（ブラウザ確認用） ----------------
const col = (n, t, pk, c) => ({ n, t, pk, c });
const TCOMMENT = { customers: "顧客マスタ", orders: "受注", order_items: "受注明細", products: "商品マスタ", v_monthly_sales: "月別売上", v_active_customers: "有効顧客", events: "イベントログ", sessions: "セッション", log: "監査ログ", staff: "社員" };
const TBL = {
  customers: [col("id", "bigint", 1, "顧客ID"), col("name", "varchar(100)", 0, "顧客名"), col("email", "varchar(255)", 0, "メールアドレス"), col("created_at", "datetime", 0, "登録日時")],
  orders: [col("id", "bigint", 1, "受注ID"), col("customer_id", "bigint", 0, "顧客ID"), col("total", "decimal(10,2)", 0, "合計金額"), col("status", "varchar(20)", 0, "状態 paid/shipped/pending"), col("ordered_at", "datetime", 0, "受注日時")],
  order_items: [col("id", "bigint", 1), col("order_id", "bigint"), col("product_id", "int"), col("qty", "int"), col("price", "decimal(10,2)")],
  products: [col("id", "int", 1), col("name", "varchar(200)"), col("price", "decimal(10,2)"), col("active", "tinyint(1)")],
};
const VW = { v_monthly_sales: [col("month", "varchar(7)"), col("orders", "int"), col("total", "decimal(12,2)")], v_active_customers: [col("id", "bigint"), col("name", "varchar(100)")] };
const mk = (t, v, p, f, x) => ({ tables: t, views: v, procs: p, funcs: f, indexes: x });
const CAT = {
  m1: { dbs: { shop: mk(TBL, VW, ["sp_close_month", "sp_refresh_stock"], ["fn_tax"]), analytics: mk({ events: [col("id", "bigint", 1), col("name", "varchar(80)"), col("at", "datetime")], sessions: [col("id", "char(36)", 1), col("user_id", "bigint"), col("started_at", "datetime")] }, {}, [], []) } },
  m2: { dbs: { main: mk({ customers: TBL.customers, orders: TBL.orders, products: TBL.products }, { v_active_customers: VW.v_active_customers }, [], [], ["idx_orders_customer", "idx_customers_email"]) } },
  m3: { dbs: { appdb: { schemas: { public: mk(TBL, VW, [], ["calc_tax"]), audit: mk({ log: [col("id", "bigint", 1), col("actor", "text"), col("action", "text"), col("at", "timestamp")] }, {}, [], []) } } } },
  m4: { dbs: { Sales: { schemas: { dbo: mk(TBL, VW, ["usp_close_month"], ["ufn_tax"]), hr: mk({ staff: [col("id", "int", 1), col("name", "nvarchar(100)"), col("hired", "date")] }, {}, [], []) } } } },
};
const mockConns = [
  { id: "m1", name: "本番 shop", kind: "mysql", host: "db.example.com", port: 3306, database: "shop", user: "ro", odbc_conn_str: "", read_only: true },
  { id: "m2", name: "ローカル SQLite", kind: "sqlite", host: "", port: null, database: "C:\\data\\sample.db", user: "", odbc_conn_str: "", read_only: false },
  { id: "m3", name: "分析 PostgreSQL", kind: "postgres", host: "10.0.0.12", port: 5432, database: "appdb", user: "analyst", odbc_conn_str: "", read_only: false },
  { id: "m4", name: "基幹 SQL Server", kind: "mssql", host: "sql01", port: 1433, database: "Sales", user: "sa", odbc_conn_str: "", read_only: false },
];
const FOLDERS = [["tables", "テーブル", "table"], ["views", "ビュー", "view"], ["procs", "プロシージャ", "proc"], ["funcs", "関数", "func"], ["indexes", "インデックス", "index"]];
function mockChildren(id, path) {
  const c = CAT[id] || CAT.m2, seg = path.map((p) => p.split(/:(.*)/s));
  if (!seg.length) return Object.keys(c.dbs).map((n) => ({ key: "db:" + n, label: n, kind: "db", expandable: true }));
  const db = c.dbs[seg[0][1]]; let node = db, i = 1;
  if (db.schemas) {
    if (seg.length === 1) return Object.keys(db.schemas).map((n) => ({ key: "schema:" + n, label: n, kind: "schema", expandable: true }));
    node = db.schemas[seg[1][1]]; i = 2;
  }
  if (seg.length === i) return FOLDERS.filter(([k]) => node[k] && (k !== "indexes" || node.indexes.length)).map(([k, l]) => ({ key: "folder:" + k, label: l, kind: "folder", expandable: true, count: Object.keys(node[k]).length }));
  const f = seg[i][1];
  if (seg.length === i + 1) {
    const kind = FOLDERS.find(([k]) => k === f)[2], list = Array.isArray(node[f]) ? node[f] : Object.keys(node[f]);
    return list.map((n) => ({ key: kind + ":" + n, label: n, kind, expandable: kind === "table" || kind === "view", sub: TCOMMENT[n], comment: TCOMMENT[n] }));
  }
  if (seg.length === i + 2) return (node[f][seg[i + 1][1]] || []).map((x) => ({ key: "column:" + x.n, label: x.n, kind: "column", sub: x.t, pk: !!x.pk, comment: x.c ? `${x.c}（${x.t}）` : x.t }));
  return [];
}
function mockAllTables(id) {
  const c = CAT[id] || CAT.m2, out = {};
  for (const db of Object.values(c.dbs)) for (const s of db.schemas ? Object.values(db.schemas) : [db]) { Object.assign(out, s.tables, s.views); }
  return out;
}
function mockRun(cid, sql) {
  const conn = mockConns.find((c) => c.id === cid);
  return sql.split(";").map((x) => x.trim()).filter(Boolean).map((stmt) => {
    const w = (stmt.replace(/^(\s*(--[^\n]*\n|\/\*[\s\S]*?\*\/)\s*)*/, "").match(/^\(?(\w+)/) || [, ""])[1].toLowerCase();
    if (/\bFORM\b/i.test(stmt)) return { status: "err", statement: stmt, message: "SQLエラー: 構文エラー near 'FORM' (1行目)" };
    const isQ = ["select", "with", "show", "explain", "pragma"].includes(w);
    if (conn?.read_only && !isQ) return { status: "err", statement: stmt, message: "読み取り専用接続のため、更新系SQLは実行できません。" };
    if (!isQ) {
      const warn = (w === "update" || w === "delete") && !/\bwhere\b/i.test(stmt) ? [`WHERE句のない${w.toUpperCase()}です。全行が${w === "update" ? "更新" : "削除"}されます。`] : [];
      return { status: "ok", statement: stmt, result: { columns: [], rows: [], affected: 3, truncated: false, elapsed_ms: 4, warnings: warn } };
    }
    const all = mockAllTables(cid), m = stmt.match(/\bfrom\s+([\w."`\[\]]+)/i);
    const name = m ? m[1].split(".").pop().replace(/["`\[\]]/g, "") : "", cols = all[name] || [col("id", "int", 1), col("name", "varchar(50)"), col("value", "decimal(10,2)")];
    const lim = +((stmt.match(/\blimit\s+(\d+)/i) || stmt.match(/\btop\s+(\d+)/i) || [])[1] || 60), n = Math.min(lim, 120);
    const rows = Array.from({ length: n }, (_, i) => cols.map((c, k) => {
      if (!c.pk && (i * 7 + k * 3) % 11 === 0 && k > 1) return { t: "Null" };
      if (/tinyint\(1\)|bool/.test(c.t)) return { t: "Bool", v: (i + k) % 3 !== 0 };
      if (/int/.test(c.t)) return { t: "Int", v: c.pk ? i + 1 : ((i * 37 + k * 11) % 90) + 1 };
      if (/decimal|float|double|numeric/.test(c.t)) return { t: "Float", v: Math.round(((i * 913 + k * 101) % 98000) + 500) / 100 };
      if (/datetime|timestamp|date/.test(c.t)) return { t: "Text", v: `2026-${String((i % 12) + 1).padStart(2, "0")}-${String((i % 27) + 1).padStart(2, "0")} 10:${String((i * 7) % 60).padStart(2, "0")}:00` };
      return { t: "Text", v: `${c.n === "email" ? "user" + (i + 1) + "@example.com" : c.n === "status" ? ["paid", "shipped", "pending"][i % 3] : c.n + "_" + (i + 1)}` };
    }));
    return { status: "ok", statement: stmt, result: { columns: cols.map((c) => c.n), rows, affected: n, truncated: false, elapsed_ms: 8 + (n % 17), warnings: [] } };
  });
}
async function mockInvoke(cmd, a) {
  await sleep(cmd === "connect" ? 450 : 120);
  switch (cmd) {
    case "list_connections": return mockConns;
    case "save_connection": { const i = mockConns.findIndex((c) => c.id === a.config.id); i >= 0 ? (mockConns[i] = a.config) : mockConns.push(a.config); return; }
    case "delete_connection": { const i = mockConns.findIndex((c) => c.id === a.id); if (i >= 0) mockConns.splice(i, 1); return; }
    case "connect": case "disconnect": return;
    case "test_connection": return;
    case "tx_begin": return true;
    case "tx_commit": case "tx_rollback": return false;
    case "list_children": return mockChildren(a.id, a.path);
    case "get_schema": return { tables: Object.entries(mockAllTables(a.id)).map(([t, c]) => [t, c.map((x) => x.n)]) };
    case "complete_sql": {
      const before = Array.from(a.sql).slice(0, a.cursor).join("");
      const w = (/[A-Za-z0-9_$\u0080-\uFFFF]*$/.exec(before) || [""])[0].toLowerCase();
      const all = [...["SELECT", "FROM", "WHERE", "JOIN", "GROUP BY", "ORDER BY", "LIMIT"].map((k) => ({ label: k, kind: "keyword" })),
        ...a.schema.tables.map(([t]) => ({ label: t, kind: "table" })), ...[...new Set(a.schema.tables.flatMap(([, c]) => c))].map((c) => ({ label: c, kind: "column" }))];
      return all.filter((c) => c.label.toLowerCase().startsWith(w) && c.label.toLowerCase() !== w).slice(0, 30);
    }
    case "run_sql": case "explain_sql": return { outcomes: mockRun(a.id, a.sql), in_transaction: S.tx.has(a.id) };
    case "resolve_federated_sources": case "run_federated_sql": throw new Error("複数DB結合はアプリ版で利用できます");
    case "run_comparison_selects": return { outcomes: mockRun(a.id, a.statements.join(";")), in_transaction: S.tx.has(a.id) };
    case "compare_evidence": {
      const index = (r) => { const m = new Map(); r.rows.forEach((row, i) => { const k = JSON.stringify(a.keys.map((j) => row[j])); if (m.has(k)) throw new Error("比較キーが重複しています"); m.set(k, i); }); return m; };
      const before = index(a.before), after = index(a.after);
      const rows = (r, other, idx) => r.rows.map((row) => { const i = idx.get(JSON.stringify(a.keys.map((j) => row[j]))); return { counterpart: i ?? null, changed: i == null ? row.map(() => true) : row.map((v, j) => JSON.stringify(v) !== JSON.stringify(other.rows[i][j])) }; });
      return { before: rows(a.before, a.after, after), after: rows(a.after, a.before, before) };
    }
    case "export_xlsx": case "export_evidence": return;
  }
}
const invoke = T ? T.core.invoke : mockInvoke;
const pickSavePath = async () => (T ? T.dialog.save({ filters: [{ name: "Excel", extensions: ["xlsx"] }], defaultPath: "result.xlsx" }) : "result.xlsx");

// ---------------- 状態 ----------------
const S = { conns: [], open: new Set(), busy: new Set(), tx: new Set(), txUncertain: new Set(), exp: new Set(), kids: new Map(), treeLimits: new Map(), sel: "", activeConn: null, schemas: {}, tabs: [], cur: 0, seq: 0 };
const schemaRevision = new Map(), schemaLoadedRevision = new Map(), schemaLoads = new Map();
const editor = $("#editor");
const curTab = () => S.tabs[S.cur];
function invalidateSchema(cid) {
  schemaRevision.set(cid, (schemaRevision.get(cid) || 0) + 1);
  if (curTab()?.conn === cid) hideSuggest();
}
async function schemaForCompletion(cid) {
  const revision = schemaRevision.get(cid) || 0;
  if (S.schemas[cid] && (schemaLoadedRevision.get(cid) || 0) === revision) return S.schemas[cid];
  let load = schemaLoads.get(cid);
  if (!load || load.revision !== revision) {
    load = { revision, promise: invoke("get_schema", { id: cid }) };
    schemaLoads.set(cid, load);
  }
  try {
    const schema = await load.promise;
    if (!S.open.has(cid) || (schemaRevision.get(cid) || 0) !== revision) return null;
    S.schemas[cid] = schema;
    schemaLoadedRevision.set(cid, revision);
    return schema;
  } finally {
    if (schemaLoads.get(cid) === load) schemaLoads.delete(cid);
  }
}
const runningTabs = new WeakSet();
const runningTransactions = new Set();
const savingTabs = new WeakSet(), savingPaths = new Set();
const conn = (id) => S.conns.find((c) => c.id === id);
const pk = (cid, path) => cid + "/" + path.map(encodeURIComponent).join("/");
let msgTimer, statusMessage = "準備完了", statusFromApp = true;
function renderStatusMessage() {
  $("#stMsg").textContent = typeof SafeSqlI18n === "undefined" ? statusMessage :
    statusFromApp ? SafeSqlI18n.translateStatus(statusMessage) : SafeSqlI18n.translateText(statusMessage);
}
function setMsg(t, err, fromApp = !err) {
  statusMessage = t; statusFromApp = fromApp; renderStatusMessage();
  $("#stMsg").classList.toggle("err", !!err);
  clearTimeout(msgTimer);
  if (!err) msgTimer = setTimeout(() => { statusMessage = ""; renderStatusMessage(); }, 6000);
}
const guard = async (fn) => { try { return await fn(); } catch (e) { setMsg(String(e), true); } };

// ---------------- ツリー ----------------
async function loadKids(cid, path, force) {
  const k = pk(cid, path);
  if (!force && S.kids.has(k)) return S.kids.get(k);
  if (force) S.treeLimits.delete(k);
  S.kids.set(k, "loading"); renderTree();
  try { const r = await invoke("list_children", { id: cid, path }); S.kids.set(k, r); return r; }
  catch (e) { S.kids.delete(k); throw e; } finally { renderTree(); }
}
async function connectConn(cid) {
  if (S.open.has(cid)) return;
  S.busy.add(cid); renderTree(); setMsg("接続中…");
  try {
    const tlsState = await invoke("connect", { id: cid });
    if (typeof VeqSqlTls !== "undefined") VeqSqlTls.connected(cid, tlsState);
    S.open.add(cid); setMsg(`${conn(cid).name} に接続しました`);
  }
  finally { S.busy.delete(cid); renderTree(); renderChrome(); }
}
async function confirmConnectionAction(message) {
  const dlg = $("#connectionConfirmDlg");
  if (dlg.open) return false;
  $("#connectionConfirmMessage").textContent = message;
  return new Promise((resolve) => {
    let settled = false;
    const finish = (answer) => { if (settled) return; settled = true; dlg.close(); resolve(answer); };
    $("#connectionConfirmCancel").onclick = () => finish(false);
    $("#connectionConfirmAccept").onclick = () => finish(true);
    dlg.oncancel = (event) => { event.preventDefault(); finish(false); };
    dlg.showModal();
  });
}
async function disconnectConn(cid) {
  if (S.federatedBusy?.has(cid)) return setMsg("SQL実行中の接続は切断できません", true);
  if (S.tabs.some((t) => t.conn === cid && runningTabs.has(t))) return setMsg("SQL実行中の接続は切断できません", true);
  const unknown = S.txUncertain?.has(cid);
  if ((unknown || S.tx.has(cid)) && !await confirmConnectionAction(typeof SafeSqlI18n === "undefined" ? (unknown ? "SQLの結果と接続状態が不明です。切断すると未コミットの変更が失われる可能性があります。切断しますか？" : "未コミットの変更があります。切断すると破棄されます。切断しますか？") : SafeSqlI18n.translate(unknown ? "confirm_disconnect_unknown" : "confirm_disconnect_tx"))) return;
  if (S.federatedBusy?.has(cid)) return setMsg("SQL実行中の接続は切断できません", true);
  if (S.tabs.some((t) => t.conn === cid && runningTabs.has(t))) return setMsg("SQL実行中の接続は切断できません", true);
  try { await invoke("disconnect", { id: cid }); }
  catch (error) { S.txUncertain?.add(cid); setMsg(`${typeof SafeSqlI18n === "undefined" ? "接続の切断を確認できません。状態を確認してください" : SafeSqlI18n.translate("disconnect_unknown_error")}: ${error}`, true); return; }
  invalidateSchema(cid);
  S.open.delete(cid); S.tx.delete(cid); S.txUncertain?.delete(cid); S.exp.delete(pk(cid, [])); delete S.schemas[cid];
  if (typeof VeqSqlTls !== "undefined") VeqSqlTls.disconnected(cid);
  for (const k of [...S.kids.keys()]) if (k.startsWith(cid + "/")) S.kids.delete(k);
  for (const k of [...S.treeLimits.keys()]) if (k.startsWith(cid + "/")) S.treeLimits.delete(k);
  for (const k of [...S.exp]) if (k.startsWith(cid + "/")) S.exp.delete(k);
  renderTree(); renderChrome(); setMsg("切断しました");
}
function leafMatch(n, f) { return !f || n.label.toLowerCase().includes(f); }
function treeHtml(cid, path, depth, f) {
  const tr = typeof SafeSqlI18n === "undefined" ? (s) => s : SafeSqlI18n.translateText;
  const kids = S.kids.get(pk(cid, path));
  if (kids === "loading" || !kids) return kids === "loading" ? `<div class="treemsg" style="padding-left:${depth * 14 + 30}px">${esc(tr("読み込み中…"))}</div>` : "";
  let html = "";
  const visible = kids.filter((n) => !(f && ["table", "view", "proc", "func", "index"].includes(n.kind) && !leafMatch(n, f)));
  const limit = S.treeLimits.get(pk(cid, path)) || 1000;
  for (const n of visible.slice(0, limit)) {
    const p = [...path, n.key], key = pk(cid, p), open = S.exp.has(key) || (f && n.kind === "folder");
    let inner = "";
    if (n.expandable && open) inner = treeHtml(cid, p, depth + 1, f);
    if (f && n.kind === "folder" && n.expandable && !inner.includes('class="node')) continue;
    const ico = n.kind === "column" && n.pk ? `<span class="ico k-pk">${ICON.pk}</span>` : `<span class="ico k-${esc(n.kind)}">${ICON[n.kind] || ""}</span>`;
    const label = n.kind === "folder" ? tr(n.label) : n.label;
    html += `<div class="node ${esc(n.kind)} ${open ? "open" : ""} ${S.sel === key ? "sel" : ""}" style="padding-left:${depth * 14 + 6}px" data-c="${esc(cid)}" data-p="${esc(JSON.stringify(p))}" data-k="${esc(n.kind)}" title="${esc(n.comment || label)}">
      <span class="chev ${n.expandable ? "" : "none"}">${ICON.chev}</span>${ico}<span class="lbl">${esc(label)}</span>${n.count != null ? `<span class="cnt">${esc(n.count)}</span>` : ""}${n.sub ? `<span class="sub">${esc(n.sub)}</span>` : ""}${n.kind === "column" && n.comment?.includes("主キー情報は取得できません") ? `<span class="tag ro">${esc(tr("主キー不明"))}</span>` : ""}</div>${inner}`;
  }
  if (visible.length > limit) {
    const count = visible.length - limit;
    const more = typeof SafeSqlI18n === "undefined" ? `さらに ${count} 件…` : SafeSqlI18n.translate("tree_more", {count});
    html += `<button class="tree-more" style="padding-left:${depth * 14 + 30}px" data-c="${esc(cid)}" data-p="${esc(JSON.stringify(path))}">${esc(more)}</button>`;
  }
  return html || (kids.length ? "" : `<div class="treemsg" style="padding-left:${depth * 14 + 30}px">${esc(tr("（なし）"))}</div>`);
}
function renderTree() {
  const tr = typeof SafeSqlI18n === "undefined" ? (s) => s : SafeSqlI18n.translateText;
  const f = $("#treeFilter").value.trim().toLowerCase(), root = $("#tree"), keep = root.scrollTop;
  let html = "";
  for (const c of S.conns) {
    const key = pk(c.id, []), open = S.exp.has(key), on = S.open.has(c.id);
    html += `<div class="node conn ${open ? "open" : ""} ${S.sel === key ? "sel" : ""}" style="padding-left:6px" data-c="${esc(c.id)}" data-p="[]" data-k="conn">
      <span class="chev">${ICON.chev}</span><span class="dotc ${S.busy.has(c.id) ? "busy" : on ? "on" : ""}"></span><span class="lbl">${esc(c.name)}</span>
      ${c.read_only ? `<span class="tag ro">${esc(tr("読取専用"))}</span>` : ""}<span class="tag" style="margin-left:${c.read_only ? 0 : "auto"}">${esc(KIND_LABEL[c.kind] ?? c.kind)}</span></div>`;
    if (open && on) html += treeHtml(c.id, [], 1, f);
  }
  root.innerHTML = html || `<div class="treemsg">${esc(tr("接続がありません。右上の＋から追加してください。"))}</div>`;
  root.scrollTop = keep;
}
async function toggleNode(el, forceOpen) {
  const cid = el.dataset.c, path = JSON.parse(el.dataset.p), kind = el.dataset.k, key = pk(cid, path);
  S.sel = key; S.activeConn = cid;
  if (!curTab().conn) { curTab().conn = cid; if (typeof paintEditor === "function") paintEditor(); renderChrome(); }
  const expandable = kind === "conn" || el.querySelector(".chev:not(.none)");
  if (!expandable) return renderTree();
  if (S.exp.has(key) && !forceOpen) { S.exp.delete(key); return renderTree(); }
  if (kind === "conn") await connectConn(cid);
  S.exp.add(key); renderTree();
  await loadKids(cid, path);
}
// ダブルクリックは再描画で dblclick が届かなくなるため、click の detail で判定する。
$("#tree").addEventListener("click", (e) => {
  const more = e.target.closest(".tree-more");
  if (more) { const key = pk(more.dataset.c, JSON.parse(more.dataset.p)); S.treeLimits.set(key, (S.treeLimits.get(key) || 1000) + 1000); renderTree(); return; }
  const el = e.target.closest(".node"); if (!el) return;
  if (e.detail >= 2 && ["table", "view"].includes(el.dataset.k)) return void guard(() => openSelect(el.dataset.c, JSON.parse(el.dataset.p)));
  if (e.detail >= 2 && el.dataset.k !== "conn") return;
  guard(() => toggleNode(el));
});
$("#treeFilter").oninput = renderTree;

function quoteIdent(kind, name) {
  if (kind === "access" && name.includes("]")) throw new Error("Accessの識別子に閉じ角括弧が含まれるためSQLを生成できません。");
  return kind === "mysql" ? "`" + name.replaceAll("`", "``") + "`" : kind === "mssql" || kind === "access" ? "[" + name.replaceAll("]", "]]") + "]" : '"' + name.replaceAll('"', '""') + '"';
}
function identifierDialect(cid) {
  const c = conn(cid);
  return c?.kind === "odbc" && /(?:^|;)\s*driver\s*=\s*\{?\s*microsoft access driver\b/i.test(c.odbc_conn_str || "") ? "access" : c?.kind;
}
function qualified(cid, path, federated = false) {
  const k = conn(cid)?.kind, seg = path.map((p) => p.split(/:(.*)/s)), name = seg.at(-1)[1], schema = seg.find((s) => s[0] === "schema")?.[1], db = seg[0]?.[1];
  if (federated) {
    const c = conn(cid), q = x => quoteIdent("sqlite", x);
    const parts = k === "postgres" ? [c.name, schema || "public", name] : k === "mysql" ? [c.name, db || c.database, name] : k === "mssql" ? [c.name, db || c.database, schema || "dbo", name] : [c.name, name];
    return parts.map(q).join(".");
  }
  const q = (x) => quoteIdent(identifierDialect(cid), x);
  if (k === "mysql") return `${q(db)}.${q(name)}`;
  if (k === "mssql") return `${q(db)}.${q(schema || "dbo")}.${q(name)}`;
  if (k === "postgres") return `${q(schema || "public")}.${q(name)}`;
  if (k === "sqlite" && db) return `${q(db)}.${q(name)}`;
  return q(name);
}
async function openSelect(cid, path) {
  const federated = typeof $ === "function" && !!$("#federatedMode")?.checked;
  const objectKey = pk(cid, path) + (federated ? ":federated" : "");
  const existing = S.tabs.findIndex((tab) => tab.conn === cid && tab.previewKey === objectKey);
  if (existing >= 0) {
    if (existing !== S.cur) selectTab(existing);
    document.querySelector("#editorTabs .etab.active")?.scrollIntoView({ block: "nearest", inline: "nearest" });
    return;
  }
  const k = conn(cid)?.kind, q = qualified(cid, path, federated);
  const sql = federated ? `SELECT *\nFROM ${q}\nLIMIT 100;` : k === "mssql" ? `SELECT TOP 100 *\nFROM ${q};` : k === "odbc" ? `SELECT *\nFROM ${q};` : `SELECT *\nFROM ${q}\nLIMIT 100;`;
  newTab(path.at(-1).slice(path.at(-1).indexOf(":") + 1), sql, cid);
  curTab().previewKey = objectKey;
  await run(false);
}
async function ddlText(cid, path) {
  const cols = await loadKids(cid, path);
  if (cols.some((c) => c.comment?.includes("主キー情報は取得できません"))) throw new Error("主キー情報を取得できないためDDLを表示できません。接続とドライバーを確認し、テーブルを更新してください。");
  const name = qualified(cid, path), dialect = identifierDialect(cid), q = (label) => quoteIdent(dialect, label), pks = cols.filter((c) => c.pk);
  if (pks.length > 1) {
    const positions = pks.map((c) => c.pk_position).sort((a, b) => a - b);
    if (!positions.every((position, i) => Number.isInteger(position) && position === i + 1)) throw new Error("複合主キーの列順を取得できないためDDLを表示できません。テーブルを更新してください。");
    pks.sort((a, b) => a.pk_position - b.pk_position);
  }
  const separateAccessPk = dialect === "access" && pks.length > 1 && pks.some((c) => c.label.includes('"'));
  const lines = cols.map((c) => `    ${q(c.label)} ${c.sub}${dialect === "access" && pks.length === 1 && c.pk ? " PRIMARY KEY" : ""}`);
  if (pks.length && !(dialect === "access" && pks.length === 1) && !separateAccessPk) lines.push(`    ${dialect === "access" ? "CONSTRAINT [PrimaryKey] " : ""}PRIMARY KEY (${pks.map((c) => q(c.label)).join(", ")})`);
  const table = `CREATE TABLE ${name} (\n${lines.join(",\n")}\n);`;
  return separateAccessPk ? `${table}\nCREATE UNIQUE INDEX [PrimaryKey] ON ${name} (${pks.map((c) => q(c.label)).join(", ")}) WITH PRIMARY;` : table;
}

// ---------------- コンテキストメニュー ----------------
const ctx = $("#ctx");
function showMenu(x, y, items) {
  const tr = typeof SafeSqlI18n === "undefined" ? (s) => s : SafeSqlI18n.translateText;
  const shortcut = globalThis.VeqSqlPlatform?.shortcut ?? ((text) => text);
  ctx.innerHTML = "";
  for (const it of items) {
    if (it === "-") { ctx.appendChild(document.createElement("hr")); continue; }
    if (it.hd) { ctx.insertAdjacentHTML("beforeend", `<div class="hd">${esc(tr(it.hd))}</div>`); continue; }
    const b = document.createElement("button"); b.innerHTML = `<span>${esc(it.raw ? it.label : tr(it.label))}</span>${it.kbd ? `<kbd>${esc(shortcut(it.kbd))}</kbd>` : ""}`; if (it.danger) b.className = "danger"; if (it.disabled) b.disabled = true;
    b.onmousedown = (e) => e.preventDefault(); // エディタの選択・フォーカスを保つ
    b.onclick = () => { hideMenu(); guard(it.fn); }; ctx.appendChild(b);
  }
  ctx.classList.remove("hidden");
  const r = ctx.getBoundingClientRect(); ctx.style.left = Math.min(x, innerWidth - r.width - 8) + "px"; ctx.style.top = Math.min(y, innerHeight - r.height - 8) + "px";
}
const hideMenu = () => ctx.classList.add("hidden");
addEventListener("mousedown", (e) => { if (!ctx.contains(e.target)) hideMenu(); });
$("#tree").addEventListener("contextmenu", (e) => {
  const el = e.target.closest(".node"); if (!el) return; e.preventDefault();
  const cid = el.dataset.c, path = JSON.parse(el.dataset.p), kind = el.dataset.k, c = conn(cid), on = S.open.has(cid);
  S.sel = pk(cid, path); S.activeConn = cid; renderTree();
  const refreshPath = kind === "folder" && !el.querySelector(".chev:not(.none)") ? path.slice(0, -1) : path;
  const refresh = { label: "更新", fn: async () => { const base = pk(cid, refreshPath), prefix = base.endsWith("/") ? base : base + "/"; for (const k of [...S.kids.keys()]) if (k === base || k.startsWith(prefix)) S.kids.delete(k); invalidateSchema(cid); await loadKids(cid, refreshPath, true); setMsg(identifierDialect(cid) === "access" ? "更新しました。別の接続での変更は反映まで時間がかかる場合があります。" : "更新しました"); } };
  let items = [];
  if (kind === "conn") items = [on ? { label: "切断", fn: () => disconnectConn(cid) } : { label: "接続", fn: () => toggleNode(el, true) }, { label: "新しいクエリ", fn: () => newTab("", "", cid) }, "-", { label: "接続設定を編集…", fn: () => openDialog(c) }, { label: "接続を削除", danger: true, fn: () => delConn(c) }];
  else if (kind === "table" || kind === "view") items = [{ label: "SELECT 100件を開く", fn: () => openSelect(cid, path) }, { label: "名前をエディタに挿入", fn: () => insertAtCursor(qualified(cid, path, !!$("#federatedMode")?.checked)) }, { label: "列名をコピー", fn: async () => { const cols = await loadKids(cid, path); await copyWithMessage(cols.map((x) => x.label).join(", "), "列名をコピーしました"); } }, { label: "DDLを新しいタブで表示", fn: async () => newTab("DDL", await ddlText(cid, path), cid) }, "-", refresh];
  else if (kind === "column") items = [{ label: "列名をコピー", fn: () => copyWithMessage(path.at(-1).slice(path.at(-1).indexOf(":") + 1), "コピーしました") }, { label: "列名をエディタに挿入", fn: () => insertAtCursor(path.at(-1).slice(path.at(-1).indexOf(":") + 1)) }];
  else if (kind === "proc" || kind === "func" || kind === "index") items = [{ label: "名前をエディタに挿入", fn: () => insertAtCursor(kind === "index" ? el.querySelector(".lbl").textContent : path.at(-1).slice(path.at(-1).indexOf(":") + 1)) }];
  else items = [refresh];
  showMenu(e.clientX, e.clientY, items);
});
async function clip(t) { try { await navigator.clipboard.writeText(t); return true; } catch { setMsg("クリップボードにコピーできませんでした", true); return false; } }
async function copyWithMessage(value, message) { if ((await clip(value)) !== false) setMsg(message); }

// ---------------- エディタタブ ----------------
function isTabDirty(tab) {
  const text = tab === curTab() ? editor.value : tab.sql;
  return text !== (tab.savedText ?? tab.sql) || !!tab.file && (tab.encoding !== tab.file.encoding || tab.bom !== tab.file.bom || tab.eol !== tab.file.eol);
}
function snapshotTab(tab) {
  return { text: tab === curTab() ? editor.value : tab.sql, encoding: tab.encoding, bom: tab.bom, eol: tab.eol, fileId: tab.file?.id };
}
function sameSnapshot(a, b) {
  return !!a && a.text === b.text && a.encoding === b.encoding && a.bom === b.bom && a.eol === b.eol && a.fileId === b.fileId;
}

let fileChoiceTail = Promise.resolve();
const openingPaths = new Map();
function fileChoice(title, message, choices) {
  const tr = typeof SafeSqlI18n === "undefined" ? (s) => s : SafeSqlI18n.translateText;
  const result = fileChoiceTail.then(() => new Promise((resolve) => {
    const dialog = $("#fileChoiceDlg"), actions = $("#fileChoiceActions");
    $("#fileChoiceTitle").textContent = tr(title); $("#fileChoiceMessage").textContent = tr(message);
    actions.innerHTML = "";
    let done = false;
    const finish = (choice) => { if (done) return; done = true; dialog.close(); resolve(choice); };
    for (const [value, label] of choices) {
      const button = document.createElement("button"); button.type = "button"; button.className = "soft"; button.textContent = tr(label);
      button.onclick = () => finish(value); actions.appendChild(button);
    }
    dialog.oncancel = (event) => { event.preventDefault(); finish(null); };
    dialog.showModal();
  }));
  fileChoiceTail = result.then(() => undefined, () => undefined);
  return result;
}

async function openSelectedFiles(files) {
  let historyWarning = false;
  for (const selected of files) {
    while (openingPaths.has(selected.id)) await openingPaths.get(selected.id);
    if (savingPaths.has(selected.id)) { setMsg("保存中のファイルは開けません", true); continue; }
    const existing = S.tabs.findIndex((tab) => tab.file?.id === selected.id);
    if (existing >= 0) { selectTab(existing); continue; }
    let finishOpening;
    openingPaths.set(selected.id, new Promise((resolve) => { finishOpening = resolve; }));
    try {
    let encoding = null, loaded;
    for (;;) {
      try { loaded = await invoke("read_text_file", { id: selected.id, encoding }); break; }
      catch (error) {
        if (error?.code !== "encoding") { setMsg(error?.message || String(error), true); break; }
        const message = typeof SafeSqlI18n === "undefined" ? `${selected.path} の文字コードを選んでください。` : SafeSqlI18n.translate("encoding_prompt", {path: selected.path});
        encoding = await fileChoice("文字コードを選択", message, [["utf8", "UTF-8"], ["utf16_le", "UTF-16 LE"], ["utf16_be", "UTF-16 BE"], ["shift_jis", "Shift_JIS"], [null, "キャンセル"]]);
        if (!encoding) break;
      }
    }
    if (!loaded) continue;
    historyWarning ||= !!loaded.history_warning;
    if (savingPaths.has(selected.id)) { setMsg("保存中のファイルは開けません", true); continue; }
    const openedWhileLoading = S.tabs.findIndex((tab) => tab.file?.id === selected.id);
    if (openedWhileLoading >= 0) { selectTab(openedWhileLoading); continue; }
    const text = loaded.text.replace(/\r\n/g, "\n");
    const title = selected.path.split(/[\\/]/).pop() || selected.path;
    newTab(title, text, S.activeConn);
    const tab = curTab();
    Object.assign(tab, { savedText: text, encoding: loaded.encoding, bom: loaded.bom, eol: loaded.eol, file: { ...selected, ...loaded } });
    loadEditor(); renderChrome();
    const message = loaded.readonly ? `${title} を開きました。元のファイルは読み取り専用のため、編集内容は別名で保存してください` : `${title} を開きました`;
    setMsg(historyWarning ? `${message}（履歴を保存できませんでした）` : message, historyWarning, true);
    } finally {
      openingPaths.delete(selected.id);
      finishOpening();
    }
  }
}

async function chooseAndOpenFiles() {
  if (!T) return setMsg("ファイル操作はアプリ版で利用できます", true);
  try { await openSelectedFiles(await invoke("choose_text_files", {english:typeof SafeSqlI18n !== "undefined" && SafeSqlI18n.getLanguage() === "en"})); }
  catch (error) { setMsg(error?.message || String(error), true); }
}

async function saveTabFile(tab, saveAs = false) {
  if (savingTabs.has(tab)) { setMsg("このタブは保存中です", true); return false; }
  savingTabs.add(tab);
  renderChrome();
  try { return await saveTabFileInner(tab, saveAs); }
  finally { savingTabs.delete(tab); renderChrome(); }
}

async function saveTabFileInner(tab, saveAs = false) {
  if (!T) { setMsg("ファイル操作はアプリ版で利用できます", true); return false; }
  if (tab === curTab()) saveEditor();
  let target = !saveAs && !tab.file?.readonly ? tab.file : null;
  if (!target) {
    try { target = await invoke("choose_text_save_path", {english:typeof SafeSqlI18n !== "undefined" && SafeSqlI18n.getLanguage() === "en"}); }
    catch (error) { setMsg(error?.message || String(error), true); return false; }
    if (!target) return false;
  }
  const other = S.tabs.find((item) => item !== tab && item.file?.id === target.id);
  if (other) { setMsg("保存先は別のタブですでに開かれています", true); return false; }
  if (openingPaths.has(target.id)) { setMsg("読み込み中のファイルには保存できません", true); return false; }
  if (savingPaths.has(target.id)) { setMsg("保存先のファイルは別のタブで保存中です", true); return false; }
  savingPaths.add(target.id);
  try {
  if (tab === curTab()) saveEditor();
  const snapshot = tab.sql;
  const encoding = tab.encoding || "utf8", bom = !!tab.bom, eol = tab.eol || "cr_lf";
  let expected = tab.file?.id === target.id ? tab.file.mtime_ms : null;
  let expectedRevision = tab.file?.id === target.id ? tab.file.revision : null;
  for (;;) {
    try {
      const result = await invoke("write_text_file", { id: target.id, text: snapshot, encoding, bom, eol, expected: expected == null ? null : { mtime_ms: expected, revision: expectedRevision } });
      tab.file = { ...target, mtime_ms: result.mtime_ms, revision: result.revision, readonly: false, encoding, bom, eol };
      tab.savedText = snapshot; tab.title = target.path.split(/[\\/]/).pop() || target.path;
      renderChrome(); setMsg(`${tab.title} を保存しました${result.history_warning ? "（履歴を保存できませんでした）" : ""}`, result.history_warning, true); return true;
    } catch (error) {
      if (error?.code === "readonly") return saveTabFileInner(tab, true);
      if (error?.code === "changed") {
        const choice = await fileChoice("ファイルが変更されました", "外部で更新されたファイルをどうしますか？", [["overwrite", "上書き"], ["saveas", "別名で保存"], [null, "キャンセル"]]);
        if (choice === "saveas") return saveTabFileInner(tab, true);
        if (choice === "overwrite") { expected = null; expectedRevision = null; continue; }
        return false;
      }
      setMsg(error?.message || String(error), true); return false;
    }
  }
  } finally { savingPaths.delete(target.id); }
}

// Workspace snapshots contain editor state only; SQL results and connection secrets are excluded.
let closedWorkspaceTabs = [], workspaceTimer = null, workspaceQueue = Promise.resolve(), workspaceAvailable = false;
function workspaceTab(tab) {
  return { id: tab.id, title: tab.title, sql: tab.sql, savedText: tab.savedText, encoding: tab.encoding, bom: !!tab.bom, eol: tab.eol, conn: tab.conn, previewKey: tab.previewKey };
}
function queueWorkspaceSave() {
  if (!T || !workspaceAvailable) return;
  clearTimeout(workspaceTimer);
  workspaceTimer = setTimeout(() => { void flushWorkspace().catch(() => {}); }, 350);
}
async function flushWorkspace() {
  if (!T) return;
  if (!workspaceAvailable) throw Error("タブ保存先を利用できません");
  clearTimeout(workspaceTimer);
  saveEditor();
  const snapshot = JSON.stringify({ version: 1, seq: S.seq, cur: S.cur, open: S.tabs.map(workspaceTab), closed: closedWorkspaceTabs });
  const operation = workspaceQueue.catch(() => {}).then(() => invoke("save_workspace", { snapshot }));
  workspaceQueue = operation;
  try { await operation; } catch (error) { setMsg(`タブの自動保存に失敗しました: ${error}`, true, true); throw error; }
}
async function requestCloseTab(i) {
  const tab = S.tabs[i]; if (!tab || runningTabs.has(tab)) return setMsg("SQL実行中のタブは閉じられません", true);
  if (savingTabs.has(tab)) return setMsg("保存中のタブは閉じられません", true);
  if (tab === curTab()) saveEditor();
  const mainApp = document.querySelector(".app"); if (mainApp) mainApp.inert = true;
  closedWorkspaceTabs.push(workspaceTab(tab));
  const wasCurrent = tab === curTab(); if (wasCurrent) editor.readOnly = true;
  try { await flushWorkspace(); } catch (_) { closedWorkspaceTabs.pop(); if (wasCurrent) syncEditorReadOnly(tab); if (mainApp) mainApp.inert = false; return; }
  if (mainApp) mainApp.inert = false;
  if (wasCurrent) syncEditorReadOnly(curTab());
  const index = S.tabs.indexOf(tab); if (index >= 0) closeTab(index);
  queueWorkspaceSave();
}

function newTab(title, sql, cid) {
  saveEditor();
  const id = ++S.seq;
  const name = title || (typeof SafeSqlI18n === "undefined" ? `クエリ${id}` : SafeSqlI18n.translate("query_tab", {number: id}));
  S.tabs.push({ id, title: name, sql: sql ?? "", savedText: sql ?? "", encoding: "utf8", bom: false, eol: "cr_lf", conn: cid ?? S.activeConn, outcomes: [], rtab: 0 });
  S.cur = S.tabs.length - 1; loadEditor(); renderChrome(); renderResults();
}
function saveEditor() { const t = curTab(); if (t) t.sql = editor.value; }
function syncEditorReadOnly() { editor.readOnly = false; }
function loadEditor() { const t = curTab(); editor.value = t.sql; $("#fileEncoding").value = t.encoding || "utf8"; $("#fileEol").value = t.eol || "cr_lf"; paintEditor(); }
function selectTab(i) { saveEditor(); S.cur = i; loadEditor(); renderChrome(); renderResults(); }
function closeTab(i) {
  if (runningTabs.has(S.tabs[i])) return setMsg("SQL実行中のタブは閉じられません", true);
  if (savingTabs.has(S.tabs[i])) return setMsg("保存中のタブは閉じられません", true);
  if (S.tabs.length === 1) { const id = ++S.seq; Object.assign(S.tabs[0], { id, title: typeof SafeSqlI18n === "undefined" ? `クエリ${id}` : SafeSqlI18n.translate("query_tab", {number:id}), sql: "", savedText: "", file: null, previewKey: undefined, encoding: "utf8", bom: false, eol: "cr_lf", outcomes: [] }); loadEditor(); renderChrome(); return renderResults(); }
  saveEditor(); S.tabs.splice(i, 1); S.cur = Math.min(S.cur > i ? S.cur - 1 : S.cur, S.tabs.length - 1); loadEditor(); renderChrome(); renderResults();
}
function hasForeignResults(t) {
  return t.outcomes.some((outcome) => !outcome.connectionId || outcome.connectionId !== t.conn);
}
function updateResultSafety(t) {
  const sqlRunning = runActivity.has(t);
  $("#resultRunNotice").classList.toggle("hidden", !sqlRunning || !t.outcomes.length);
  const foreign = hasForeignResults(t), notice = $("#resultSourceNotice");
  notice.classList.toggle("hidden", !foreign);
  if (foreign) {
    const unknown = typeof SafeSqlI18n === "undefined" ? "不明" : SafeSqlI18n.translate("result_source_unknown");
    const source = t.outcomes.find((outcome) => !outcome.connectionId || outcome.connectionId !== t.conn)?.metadata?.connection || unknown;
    notice.textContent = typeof SafeSqlI18n === "undefined" ? `表示中の結果の取得元は「${source}」です。現在の接続先とは異なるか、取得元を確認できません。` : SafeSqlI18n.translate("result_other_connection", {source});
  }
  const o = t.outcomes[t.rtab]; $("#btnCopy").disabled = sqlRunning || foreign || t.logActive || t.evidenceIndex != null || !(o?.status === "ok" && o.result.columns.length);
  $("#btnExcel").disabled = sqlRunning || foreign || (t.evidenceIndex != null ? !evidence.pairs[t.evidenceIndex] : t.logActive || !(o?.status === "ok" && o.result.columns.length));
  const applyButton = $("#btnApplyResult");
  if (applyButton) applyButton.disabled = sqlRunning || foreign || t.logActive || t.evidenceIndex != null || !(o?.status === "ok" && o.result.columns.length && o.result.rows.length && !o.result.truncated);
  $("#btnExcelAll").disabled = S.tabs.some((tab) => runActivity.has(tab) || tab.outcomes.some((outcome) => outcome.status === "ok" && outcome.result.columns.length && (!outcome.connectionId || outcome.connectionId !== tab.conn))) || !S.tabs.some((tab) => tab.outcomes.some((outcome) => outcome.status === "ok" && outcome.result.columns.length));
}
function renderChrome() {
  const tr = typeof SafeSqlI18n === "undefined" ? (s) => s : SafeSqlI18n.translateText;
  queueWorkspaceSave();
  if (typeof VeqSqlTls !== "undefined") {
    const id = curTab()?.conn;
    VeqSqlTls.show(conn(id), S.open.has(id), S.txUncertain?.has(id));
  }
  updateParamBadge();
  const t = curTab(), el = $("#editorTabs"); el.innerHTML = "";
  syncEditorReadOnly(t);
  S.tabs.forEach((x, i) => {
    const d = document.createElement("div"); d.className = "etab" + (i === S.cur ? " active" : "");
    d.innerHTML = `<span class="cdot ${S.open.has(x.conn) ? "on" : ""}"></span><span>${esc(x.title)}${isTabDirty(x) ? " ●" : ""}</span><span class="x" title="${esc(tr("閉じる"))}">×</span>`;
    d.onclick = (e) => (e.target.classList.contains("x") ? requestCloseTab(i) : selectTab(i)); el.appendChild(d);
  });
  const c = conn(t.conn), on = S.open.has(t.conn), inTx = S.tx.has(t.conn), unknown = S.txUncertain.has(t.conn);
  $("#connChip").innerHTML = c ? `<span class="dotc ${on ? "on" : ""}"></span>${esc(c.name)}<span class="tag">${esc(KIND_LABEL[c.kind] ?? c.kind)}</span>${ICON.chev.replace('width="10" height="10"', 'width="10" height="10" style="transform:rotate(90deg)"')}` : `${esc(tr("接続先を選択"))}${ICON.chev.replace('width="10" height="10"', 'width="10" height="10" style="transform:rotate(90deg)"')}`;
  $("#connChip").disabled = runningTabs.has(t);
  $("#btnSaveFile").disabled = savingTabs.has(t);
  const federatedBusy = S.federatedBusy?.has(t.conn);
  $("#btnRun").disabled = $("#btnRunCurrent").disabled = !c || runningTabs.has(t) || unknown || federatedBusy;
  $("#btnBegin").disabled = !on || inTx || unknown || federatedBusy; $("#btnCommit").disabled = !on || !inTx || unknown || federatedBusy; $("#btnRollback").disabled = !on || (!inTx && !unknown) || federatedBusy;
  $("#toolbar").classList.toggle("tx", inTx || unknown); $("#txBadge").classList.toggle("hidden", !inTx && !unknown); $("#stTx").classList.toggle("hidden", !inTx && !unknown);
  $("#txBadge .lbl").textContent = typeof SafeSqlI18n === "undefined" ? (unknown ? "接続状態不明" : "未コミット") : SafeSqlI18n.translate(unknown ? "transaction_unknown" : "uncommitted");
  $("#stTx").textContent = unknown ? (typeof SafeSqlI18n === "undefined" ? "● 接続状態不明" : `● ${SafeSqlI18n.translate("transaction_unknown")}`) : "● TRANSACTION";
  $("#stConn").innerHTML = `<i class="dot ${on ? "on" : ""}"></i>${c ? esc(c.name) + (on ? "" : esc(tr("（未接続）"))) : esc(tr("未接続"))}`;
  updateResultSafety(t);
  if (typeof updateRunProgress === "function") updateRunProgress();
}
$("#btnNewTab").onclick = () => newTab("", "", S.activeConn);
$("#btnOpenFile").onclick = () => chooseAndOpenFiles();
$("#btnSaveFile").onclick = () => saveTabFile(curTab());
for (const id of ["#btnOpenFile", "#btnSaveFile"]) $(id).addEventListener("click", () => { $("#fileMenu").open = false; });
document.addEventListener("pointerdown", (event) => { const menu = $("#fileMenu"); if (menu.open && !menu.contains(event.target)) menu.open = false; });
document.addEventListener("keydown", (event) => { if (event.key === "Escape") $("#fileMenu").open = false; });
$("#btnRestoreTab").onclick = (event) => {
  const rect = event.currentTarget.getBoundingClientRect(); $("#fileMenu").open = false;
  const tabs = closedWorkspaceTabs.slice().reverse();
  showMenu(rect.left, rect.bottom + 6, tabs.length ? tabs.map((tab, i) => ({ label: tab.title, raw: true, fn: () => {
    const index = closedWorkspaceTabs.length - 1 - i; const restored = closedWorkspaceTabs.splice(index, 1)[0];
    saveEditor(); S.tabs.push({ ...restored, id: ++S.seq, file: null, outcomes: [], rtab: 0 }); S.cur = S.tabs.length - 1;
    loadEditor(); renderChrome(); renderResults();
  } })) : [{ hd: "閉じたタブはありません" }]);
};
$("#btnRecentFiles").onclick = async (event) => {
  if (!T) return setMsg("ファイル操作はアプリ版で利用できます", true);
  try {
    const rect = event.currentTarget.getBoundingClientRect(); $("#fileMenu").open = false; const paths = await invoke("recent_files");
    showMenu(rect.left, rect.bottom + 6, paths.length ? paths.map((path, index) => ({ label: path, raw: true, fn: async () => { try { await openSelectedFiles([await invoke("choose_recent_file", { index, expectedPath: path })]); } catch (error) { setMsg(error?.message || String(error), true); } } })) : [{ hd: "履歴はありません" }]);
  } catch (error) { setMsg(error?.message || String(error), true); }
};
$("#fileEncoding").onchange = (event) => { const tab = curTab(); tab.encoding = event.target.value; tab.bom = tab.encoding.startsWith("utf16") ? true : tab.encoding === "shift_jis" ? false : !!tab.bom; renderChrome(); };
$("#fileEol").onchange = (event) => { curTab().eol = event.target.value; renderChrome(); };
$("#connChip").onclick = (e) => {
  const tab = curTab();
  if (runningTabs.has(tab)) return;
  const r = e.currentTarget.getBoundingClientRect();
  showMenu(r.left, r.bottom + 6, [{ hd: "このクエリの接続先" }, ...S.conns.map((c) => ({ label: `${S.open.has(c.id) ? "● " : "○ "}${c.name}　${KIND_LABEL[c.kind]}`, fn: async () => { if (runningTabs.has(tab) || !S.tabs.includes(tab)) return; tab.conn = c.id; S.activeConn = c.id; if (tab === curTab() && typeof paintEditor === "function") paintEditor(); renderChrome(); await connectConn(c.id); S.exp.add(pk(c.id, [])); await loadKids(c.id, []); } }))]);
};

// ---------------- SQL解析（文の範囲・パラメータ） ----------------
// 文字列・コメントを空白に置換（文字数は保つ）。
const maskSql = (src, postgres = false, mssql = false, mysql = false) => {
  if (mysql) return src.replace(/#[^\n]*|--[^\n]*|\/\*[\s\S]*?(?:\*\/|$)|'(?:\\[\s\S]|''|[^'\\])*'?|"(?:\\[\s\S]|""|[^"\\])*"?|`(?:``|[^`])*`?/g, (m) => m.replace(/[^\n]/g, " "));
  if (!postgres && !mssql) return src.replace(/--[^\n]*|\/\*[\s\S]*?(?:\*\/|$)|'(?:[^']|'')*'?|"(?:[^"]|"")*"?|`[^`]*`?/g, (m) => m.replace(/[^\n]/g, " "));
  const out = src.split("");
  const tokens = postgres
    ? /(?<![\p{L}\p{N}_$])(\$(?:[\p{L}_][\p{L}\p{N}_]*)?\$)[\s\S]*?(?:\1|$)|--[^\n]*|\/\*|(?<![\p{L}\p{N}_$])[eE]'(?:\\[\s\S]|''|[^'\\])*'?|'(?:[^']|'')*'?|"(?:[^"]|"")*"?/gu
    : /\[(?:[^\]]|\]\])*(?:\]|$)|--[^\n]*|\/\*|'(?:[^']|'')*'?|"(?:[^"]|"")*"?/g;
  let match;
  while ((match = tokens.exec(src))) {
    let end = tokens.lastIndex;
    if (match[0] === "/*") {
      let depth = 1;
      while (end < src.length && depth) {
        if (src.startsWith("/*", end)) { depth++; end += 2; }
        else if (src.startsWith("*/", end)) { depth--; end += 2; }
        else end++;
      }
      tokens.lastIndex = end;
    }
    for (let i = match.index; i < end; i++) if (out[i] !== "\n") out[i] = " ";
  }
  return out.join("");
};
// :name 形式のパラメータ名（出現順・重複なし）。`::` キャスト、文字列・コメント内は除く。
function findParams(sql, postgres = false, mssql = false, mysql = false) {
  const m = maskSql(sql, postgres, mssql, mysql), re = /(?<![:\w]):([A-Za-z_\u0080-￿][\w\u0080-￿]*)/g, seen = []; let x;
  while ((x = re.exec(m))) if (!seen.includes(x[1])) seen.push(x[1]);
  return seen;
}
// カーソル位置の1文の範囲 [開始, 終了)。`;` は文字列・コメント外のものだけで区切る。
function statementAt(src, pos, postgres = false, mssql = false, mysql = false) {
  const m = maskSql(src, postgres, mssql, mysql), segs = []; let st = 0;
  for (let i = 0; i < m.length; i++) if (m[i] === ";") { segs.push([st, i + 1]); st = i + 1; }
  segs.push([st, m.length]);
  const ok = segs.filter(([a, b]) => m.slice(a, b).replace(/;/g, "").trim());
  const hit = ok.find(([a, b]) => pos >= a && pos < b) || (pos === m.length ? ok.find(([, b]) => b === pos) : undefined);
  if (!hit) return [0, 0];
  let [a, b] = hit;
  const firstCode = a + m.slice(a, b).search(/[^\s;]/);
  if (pos < firstCode && src.slice(pos, firstCode).includes("\n")) return [0, 0];
  while (a < b && /\s/.test(src[a])) a++; while (b > a && /\s/.test(src[b - 1])) b--;
  return [a, b];
}

// ---------------- パラメータ入力 ----------------
const PTYPES = [["text", "文字列"], ["int", "整数"], ["float", "小数"], ["date", "日付"], ["datetime", "日時"], ["bool", "真偽"], ["null", "NULL"]];
const pdlg = $("#paramDlg"), pform = $("#paramForm");
const asParams = (t, names) => names.map((n) => ({ name: n, type: t.params[n].type, value: t.params[n].type === "null" ? null : t.params[n].value }));
// forRun=true: 実行前の確認。false: ツールバーから値だけ保存。キャンセル時は null。
function askParams(t, names, forRun) {
  const tr = typeof SafeSqlI18n === "undefined" ? (s) => s : SafeSqlI18n.translateText;
  t.params = t.params || {};
  if (forRun && t.autoParams && names.every((n) => t.params[n])) return Promise.resolve(asParams(t, names));
  return new Promise((resolve) => {
    $("#paramRows").innerHTML = names.map((n) => {
      const p = t.params[n] || { type: "text", value: "" };
      return `<div class="prow"><code title=":${esc(n)}">:${esc(n)}</code><select data-n="${esc(n)}">${PTYPES.map(([k, l]) => `<option value="${k}" ${k === p.type ? "selected" : ""}>${esc(tr(l))}</option>`).join("")}</select><input data-n="${esc(n)}" value="${esc(p.value ?? "")}" ${p.type === "null" ? "disabled" : ""} autocomplete="off" placeholder="${p.type === "date" ? "2026-11-19" : p.type === "datetime" ? "2026-11-19 10:00:00" : ""}"></div>`;
    }).join("");
    $("#paramRows").querySelectorAll("select").forEach((sel) => (sel.onchange = () => { const i = sel.nextElementSibling; i.disabled = sel.value === "null"; if (sel.value === "null") i.value = ""; }));
    $("#paramAuto").checked = !!t.autoParams; $("#paramOk").textContent = tr(forRun ? "実行" : "保存"); $("#paramErr").textContent = "";
    let done = false; const fin = (v) => { if (done) return; done = true; if (pdlg.open) pdlg.close(); resolve(v); };
    pform.onsubmit = (e) => {
      e.preventDefault(); const next = {};
      for (const n of names) {
        const type = pform.querySelector(`select[data-n="${CSS.escape(n)}"]`).value, value = pform.querySelector(`input[data-n="${CSS.escape(n)}"]`).value;
        const bad = type === "int" ? !/^-?\d+$/.test(value.trim()) : type === "float" ? value.trim() === "" || isNaN(Number(value)) : type === "bool" ? !/^(true|false|1|0)$/i.test(value.trim()) : false;
        if (bad) {
          const label = tr(PTYPES.find((x) => x[0] === type)[1]);
          $("#paramErr").textContent = typeof SafeSqlI18n === "undefined" ? `:${n} の値が「${label}」として正しくありません` : SafeSqlI18n.translate("param_invalid", {name:n, type:label});
          return;
        }
        next[n] = { type, value };
      }
      Object.assign(t.params, next); t.autoParams = $("#paramAuto").checked; fin(asParams(t, names)); renderChrome();
    };
    $("#paramCancel").onclick = () => fin(null); pdlg.oncancel = () => fin(null);
    pdlg.showModal(); pdlg.querySelector("input:not([disabled]), select")?.focus();
  });
}
const isPostgresTab = () => conn(curTab()?.conn)?.kind === "postgres";
// AccessもSQL Serverと同じく角括弧で囲まれた識別子を使用する。
const isMssqlTab = () => conn(curTab()?.conn)?.kind === "mssql" || identifierDialect(curTab()?.conn) === "access";
const isMysqlTab = () => conn(curTab()?.conn)?.kind === "mysql";
$("#btnParams").onclick = () => { const names = findParams(editor.value, isPostgresTab(), isMssqlTab(), isMysqlTab()); if (names.length) guard(() => askParams(curTab(), names, false)); };
function updateParamBadge() { const n = findParams(editor.value, isPostgresTab(), isMssqlTab(), isMysqlTab()).length, b = $("#pCnt"); b.textContent = n; b.classList.toggle("hidden", !n); $("#btnParams").disabled = !n; }

// ---------------- 実行・結果 ----------------
const runActivity = new WeakMap();
function setRunPhase(tab, phase, executionId) {
  let state = runActivity.get(tab);
  if (!state) { state = { started: Date.now(), phase, timer: 0, stopping: false }; runActivity.set(tab, state); state.timer = setInterval(() => { updateRunProgress(); pollRunProgress(tab, state); }, 1000); }
  if (executionId && state.executionId !== executionId) { state.executionId = executionId; state.statementIndex = 0; state.federatedStage = null; state.federated = false; }
  state.phase = phase; updateRunProgress();
}
function updateRunProgress() {
  const state = runActivity.get(curTab());
  const english = typeof SafeSqlI18n !== "undefined" && SafeSqlI18n.getLanguage() === "en";
  const phase = state && typeof SafeSqlI18n !== "undefined" ? SafeSqlI18n.translateText(state.phase) : state?.phase;
  const statement = state?.statementIndex ? `${english ? `Statement ${state.statementIndex}` : `${state.statementIndex}文目`}: ${state.statementKind || "SQL"}` : state?.kind ? `${english ? "First" : "先頭"}: ${state.kind}` : "";
  const stages = english ? {loading:"Copying source data", indexing:"Building temporary indexes", querying:"Querying temporary SQLite", applying:"Applying to target database"} : {loading:"接続先からデータを取込中", indexing:"一時インデックスを作成中", querying:"一時SQLiteで検索中", applying:"更新先DBへ反映中"};
  const stage = stages[state?.federatedStage] || "";
  $("#runProgress").textContent = state ? `${statement ? `${statement} / ` : ""}${stage ? `${stage} / ` : ""}${phase}（${Math.floor((Date.now() - state.started) / 1000)}${english ? "s" : "秒"}）` : "";
  $("#btnStop").disabled = !state || state.phase !== "SQL実行・結果待ち" || state.stopping;
  $("#btnForceStop").hidden = !(state?.canForce && state.phase === "停止要求中");
  $("#btnForceStop").disabled = !state?.canForce || !!state.forcePending;
}
async function pollRunProgress(tab, state) {
  if (!state.executionId || state.progressPending || !["SQL実行・結果待ち", "停止要求中", "停止要求に失敗しました。SQLの終了を待っています", "現在のSQLは停止できません。終了後に後続SQLを中止します", "停止を要求しました。処理中の呼び出しが終了するまで待っています"].includes(state.phase)) return;
  if (state.federated && state.phase === "停止要求中" && !state.forceDialog && !state.forcePending) refreshFederatedForce(tab, state);
  const executionId = state.executionId, cid = tab.conn;
  state.progressPending = true;
  try {
    const progress = await invoke("sql_execution_progress", {id:cid, executionId});
    const index = progress?.statement_index;
    if (runActivity.get(tab) === state && tab.conn === cid && state.executionId === executionId && ["SQL実行・結果待ち", "停止要求中", "停止要求に失敗しました。SQLの終了を待っています", "現在のSQLは停止できません。終了後に後続SQLを中止します", "停止を要求しました。処理中の呼び出しが終了するまで待っています"].includes(state.phase) && Number.isSafeInteger(index) && index > 0 && index >= (state.statementIndex || 0)) {
      state.statementIndex = index; state.statementKind = ["SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "ALTER", "DROP", "MERGE", "TRUNCATE", "EXPLAIN"].includes(progress.kind) ? progress.kind : "SQL";
      state.federatedStage = ["loading", "indexing", "querying", "applying"].includes(progress.federated_stage) ? progress.federated_stage : null; updateRunProgress();
    }
  } catch (_) { /* 表示更新が失敗してもSQLの実行には影響させない。 */ }
  finally { state.progressPending = false; }
}
async function refreshFederatedForce(tab, state) {
  if (state.forceProbePending) return;
  const cid = tab.conn, executionId = state.executionId;
  state.forceProbePending = true;
  try {
    const target = await invoke("federated_force_target", {id:cid, executionId});
    if (runActivity.get(tab) !== state || tab.conn !== cid || state.executionId !== executionId || state.phase !== "停止要求中" || state.forceDialog || state.forcePending) return;
    state.forceTarget = target && typeof target.source_id === "string" && /^\d+$/.test(target.generation) ? target : null;
    state.canForce = !!state.forceTarget; updateRunProgress();
  } catch (_) { /* 状態の再取得は次回の表示更新で試す。 */ }
  finally { state.forceProbePending = false; }
}
function setRunKind(tab, maskedSql) {
  const state = runActivity.get(tab); if (!state) return;
  const word = /^\s*([a-z]+)/i.exec(maskedSql)?.[1]?.toUpperCase();
  state.kind = word || "SQL"; updateRunProgress();
}
function setFederatedRun(tab) { const state = runActivity.get(tab); if (state) state.federated = true; }
function finishRunPhase(tab) {
  const state = runActivity.get(tab); if (state) clearInterval(state.timer);
  if (state?.forceDialog && $("#forceStopDlg").open) { $("#forceStopDlg").close(); state.forceDialog = false; }
  runActivity.delete(tab); updateRunProgress();
}
$("#btnStop").onclick = async () => {
  const tab = curTab(), state = runActivity.get(tab); if (!state || state.stopping) return;
  state.stopping = true; setRunPhase(tab, "停止要求中");
  try { const scope = await invoke("cancel_sql", { id: tab.conn, executionId: state.executionId }); if (runActivity.get(tab) === state && state.phase === "停止要求中") { if (scope === "database_failed") { const message = "停止要求に失敗しました。SQLの終了を待っています"; setRunPhase(tab, message); setMsg(message, true); } else if (scope === "after_statement") { const message = state.federated ? "停止を要求しました。処理中の呼び出しが終了するまで待っています" : "現在のSQLは停止できません。終了後に後続SQLを中止します"; setRunPhase(tab, message); setMsg(message, true); } else { setMsg("停止を要求しました。SQLの終了と接続状態の確認を待っています"); if (scope === "database") { if (state.federated) await refreshFederatedForce(tab, state); else { const available = await invoke("can_force_experimental_sql", {id:tab.conn, executionId:state.executionId}).catch(() => false); if (runActivity.get(tab) === state && state.phase === "停止要求中") { state.canForce = available === true; updateRunProgress(); } } } } } }
  catch (error) { if (runActivity.get(tab) !== state || state.phase !== "停止要求中") return; state.stopping = false; setRunPhase(tab, "SQL実行・結果待ち"); setMsg(error?.message || String(error), true); }
};
$("#btnForceStop").onclick = () => {
  const tab = curTab(), state = runActivity.get(tab);
  if (!state?.canForce || state.forcePending || state.phase !== "停止要求中") return;
  const dlg = $("#forceStopDlg"), cid = tab.conn, executionId = state.executionId;
  const target = state.federated ? state.forceTarget : null;
  if (state.federated && !target) return;
  if (dlg.open) return;
  const targetLabel = $("#forceStopTarget");
  if (targetLabel) { targetLabel.hidden = !target; if (target) { const name = typeof S !== "undefined" ? S.conns.find(c => c.id === target.source_id)?.name : null; const english = typeof SafeSqlI18n !== "undefined" && SafeSqlI18n.getLanguage() === "en"; targetLabel.textContent = `${english ? "Connection" : "対象接続"}: ${name || target.source_id}`; } }
  state.forceDialog = true;
  const close = () => { state.forceDialog = false; if (dlg.open) dlg.close(); };
  $("#forceStopCancel").onclick = close;
  dlg.oncancel = (event) => { event.preventDefault(); close(); };
  $("#forceStopConfirm").onclick = async () => {
    close();
    if (runActivity.get(tab) !== state || tab.conn !== cid || state.executionId !== executionId || state.phase !== "停止要求中") return setMsg("強制終了の確認中にSQLが終了しました。結果を確認してください", true);
    state.forcePending = true; updateRunProgress();
    try {
      if (target) await invoke("force_federated_sql", { id:cid, executionId, sourceId:target.source_id, generation:target.generation });
      else await invoke("force_experimental_sql", { id:cid, executionId });
      if (runActivity.get(tab) === state) { state.canForce = false; setMsg("接続の強制終了を要求しました。SQLと接続の結果は不明です", true); }
    } catch (error) {
      if (runActivity.get(tab) === state) { state.canForce = false; setMsg(error?.message || String(error), true); }
    } finally { state.forcePending = false; if (runActivity.get(tab) === state) updateRunProgress(); }
  };
  dlg.showModal();
};
async function receiveResultChunks(result) {
  const transferId = result.transfer_id;
  if (!transferId) return;
  try {
    let done = false;
    while (!done) {
      const chunk = await invoke("take_result_chunk", { transferId });
      const outcome = result.outcomes[chunk?.outcome_index];
      if (!Number.isInteger(chunk?.outcome_index) || outcome?.status !== "ok" || !Array.isArray(outcome.result?.rows) || !Array.isArray(chunk.rows) || !chunk.rows.length || chunk.rows.length > 256 || typeof chunk.done !== "boolean") throw new Error("結果の転送形式が不正です");
      outcome.result.rows.push(...chunk.rows);
      done = chunk.done;
      if (!done) await new Promise((resolve) => setTimeout(resolve, 0));
    }
  } catch {
    throw new Error("SQLは実行されましたが結果を受信できませんでした。更新やトランザクションの状態を確認してから操作してください");
  } finally {
    await invoke("discard_result_transfer", { transferId }).catch(() => {});
  }
}
// mode: "all" = すべて（▶ / F5） / "sel" = 選択範囲だけ（選択が無ければカーソル位置の1文） / "stmt" = カーソル位置の1文
async function run(mode) {
  const t = curTab(); if (!t.conn) return setMsg("接続先を選択してください", true);
  const federated = !!$("#federatedMode")?.checked;
  if (federated && mode === "explain") return setMsg("複数DB結合の実行計画には対応していません", true);
  const compareAfterRun = mode !== "explain" && !!$("#autoCompare")?.checked;
  const cid = t.conn;
  if (S.federatedBusy?.has(cid)) return setMsg("同じ接続で別のSQLが実行中です", true);
  if (S.txUncertain?.has(cid)) return setMsg("接続状態が不明です。SQLの結果を確認し、ロールバックまたは手動で切断してください", true);
  const executionId = `${Date.now()}-${Math.random()}`;
  const source = S.conns?.find((c) => c.id === cid), sourceMetadata = typeof metadataForConfig === "function" ? metadataForConfig(source) : { connection: source?.name || "不明", database: source?.database || "不明", kind: source?.kind || "不明" };
  if (runningTransactions.has(cid)) return setMsg("トランザクション操作中はSQLを実行できません", true);
  if (S.tabs?.some((item) => item !== t && item.conn === cid && runningTabs.has(item))) return setMsg("同じ接続で別のSQLが実行中です", true);
  if (runningTabs.has(t)) return;
  runningTabs.add(t);
  let loadTreeAfterRun = false;
  let federatedSources = [], federatedReserved = false;
  if (typeof setRunPhase === "function") setRunPhase(t, "実行準備中", executionId);
  if (federated && typeof setFederatedRun === "function") setFederatedRun(t);
  renderChrome();
  try {
  const v = editor.value, postgres = !federated && isPostgresTab(), mssql = !federated && isMssqlTab(), mysql = !federated && isMysqlTab(); let sql = v, what = "すべて";
  if ((mode === "sel" || mode === "explain") && editor.selectionStart !== editor.selectionEnd) { sql = v.slice(editor.selectionStart, editor.selectionEnd); what = "選択範囲"; }
  else if (mode === "sel" || mode === "stmt" || mode === "explain") { const [a, b] = statementAt(v, editor.selectionStart, postgres, mssql, mysql); sql = v.slice(a, b); what = "カーソル位置の1文"; }
  if (!maskSql(sql, postgres, mssql, mysql).trim()) return setMsg("実行するSQLがありません", true);
  if (typeof setRunKind === "function") setRunKind(t, maskSql(sql, postgres, mssql, mysql));
  t.sql = v;
  let params = []; const names = findParams(sql, postgres, mssql, mysql);
  if (names.length) { params = await askParams(t, names, true); if (!params) return setMsg("実行をキャンセルしました"); }
  const approvalParameters = JSON.stringify(names.map((name) => t.params?.[name] ?? null));
  await guard(async () => {
    if (t.conn !== cid) return setMsg("接続先が変更されたため実行を中止しました", true);
    if (federated) {
      federatedSources = await invoke("resolve_federated_sources", {sql});
      if (t.conn !== cid) return setMsg("接続先が変更されたため実行を中止しました", true);
      if (!federatedSources.includes(cid)) return setMsg("選択中の接続をSQLに含めてください", true);
      if (federatedSources.some((id) => !S.open.has(id))) return setMsg("複数DB結合の接続先をすべて接続してください", true);
      if (federatedSources.some((id) => S.txUncertain?.has(id))) return setMsg("接続状態が不明の接続を含むため結合できません", true);
      if (federatedSources.some((id) => S.federatedBusy?.has(id) || runningTransactions.has(id) || S.tabs?.some((item) => item !== t && item.conn === id && runningTabs.has(item)))) return setMsg("同じ接続で別のSQLが実行中です", true);
      S.federatedBusy ||= new Set();
      federatedSources.forEach((id) => S.federatedBusy.add(id));
      federatedReserved = true;
      renderChrome();
    } else if (!S.open.has(cid)) { if (typeof setRunPhase === "function") setRunPhase(t, "接続中"); await connectConn(cid); S.exp.add(pk(cid, [])); loadTreeAfterRun = true; }
    if (t.conn !== cid) return setMsg("接続先が変更されたため実行を中止しました", true);
    setMsg("実行中…"); $("#btnRun").disabled = true;
    if (typeof setRunPhase === "function") setRunPhase(t, "SQL実行・結果待ち");
    try {
      if (!federated && /\b(?:create|alter|drop|rename|truncate|attach|detach|reindex|vacuum|commit|rollback)\b/i.test(maskSql(sql, postgres, mssql, mysql))) invalidateSchema(cid);
      let result = await invoke(federated ? "prepare_federated_sql" : mode === "explain" ? "explain_sql" : "run_sql", { id: cid, sql, params, executionId, ...(federated ? {sourceIds:federatedSources} : {}) });
      if (federated && result.preview) {
        for (const state of result.connections) {
          state.in_transaction ? S.tx.add(state.id) : S.tx.delete(state.id);
          state.transaction_state_uncertain ? S.txUncertain?.add(state.id) : S.txUncertain?.delete(state.id);
        }
        const preview = result.preview;
        try {
          const unchanged = () => editor.value === v && JSON.stringify(names.map((name) => t.params?.[name] ?? null)) === approvalParameters && t.conn === cid && S.tabs.includes(t);
          if (!unchanged()) return setMsg("SQL・パラメーター・接続先が変わったため反映を中止しました。もう一度実行して確認してください", true);
          if (typeof setRunPhase === "function") setRunPhase(t, "更新内容の確認待ち");
          const confirmed = await confirmFederatedUpdate(preview);
          if (!confirmed) return setMsg(preview.rows ? "更新を取り消しました。DBへの反映は行っていません" : "対象は0件です。DBへの反映は行っていません");
          if (!unchanged()) return setMsg("SQL・パラメーター・接続先が変わったため反映を中止しました。もう一度実行して確認してください", true);
          const applyExecutionId = `${executionId}-apply`;
          if (typeof setRunPhase === "function") setRunPhase(t, "SQL実行・結果待ち", applyExecutionId);
          if (typeof setFederatedRun === "function") setFederatedRun(t);
          setMsg("確認した内容を反映中…");
          try { result = await invoke("apply_federated_plan", {id:cid, token:preview.token, expectedRows:preview.rows, executionId:applyExecutionId}); }
          catch (error) { if (!(error?.message || String(error)).startsWith("反映前に中止: ")) S.txUncertain?.add(cid); throw error; }
        } finally { await invoke("discard_federated_plan", {token:preview.token}).catch(() => {}); }
      }
      if (federated) {
        for (const state of result.connections) {
          state.in_transaction ? S.tx.add(state.id) : S.tx.delete(state.id);
          state.transaction_state_uncertain ? S.txUncertain?.add(state.id) : S.txUncertain?.delete(state.id);
        }
        result.transaction_state_uncertain = result.connections.some((state) => state.transaction_state_uncertain);
      } else {
        result.in_transaction ? S.tx.add(cid) : S.tx.delete(cid);
        result.transaction_state_uncertain ? S.txUncertain?.add(cid) : S.txUncertain?.delete(cid);
      }
      if (result.transfer_id) {
        if (typeof setRunPhase === "function") setRunPhase(t, "結果を分割受信中");
        if (t.conn === cid) { t.outcomes = []; t.rtab = 0; t.logActive = false; t.evidenceIndex = null; t.gridSelection = null; renderChrome(); renderResults(); }
        try { await receiveResultChunks(result); }
        catch (error) {
          if (t.conn === cid) { t.outcomes = [{status:"err", message:error?.message || String(error), statement:""}]; t.rtab = 0; t.logActive = true; t.evidenceIndex = null; }
          throw error;
        }
      }
      if (typeof setRunPhase === "function") setRunPhase(t, "結果を表示中");
      if (t.conn !== cid) return setMsg("元の接続先でSQLを実行しましたが、接続先が変更されたため結果を表示しません", true);
      const resultMetadata = federated ? {connection:federatedSources.map((id) => S.conns?.find((c) => c.id === id)?.name || id).join(", "), database:"SQLite", kind:"複数DB結合"} : sourceMetadata;
      t.outcomes = result.outcomes.map((outcome) => ({ ...outcome, ...(mode === "explain" ? {executionPlan: true} : {}), metadata: resultMetadata, connectionId: cid }));
      t.evidenceIndex = null;
      t.gridSelection = null;
      const bad = t.outcomes.findIndex((o) => o.status === "err"), firstResult = t.outcomes.findIndex((o) => o.status === "ok" && o.result.columns.length); t.rtab = firstResult >= 0 ? firstResult : 0; t.logActive = bad >= 0 || result.transaction_state_uncertain || result.cancel_requested || firstResult < 0;
      if (mode === "explain" && !t.logActive) globalThis.VeqSqlPlanAdvisor?.remember(t.outcomes[firstResult].result, sql, conn(cid)?.kind);
      const postgresStop = result.transaction_state_uncertain && result.cancel_requested && (postgres || (federated && result.connections.some((state) => state.transaction_state_uncertain && S.conns?.some((c) => c.id === state.id && c.kind === "postgres"))));
      setMsg(postgresStop ? "PostgreSQLの停止後はSQLの結果を確認し、接続を切断して再接続してください" : result.transaction_state_uncertain ? "接続またはトランザクション状態を確認できず、後続のSQLを中止しました" : result.cancel_after_statement ? "DB側の停止には非対応です。各SQLの結果とトランザクション状態をログで確認してください" : result.cancel_requested && t.outcomes.some((o) => o.cancelled) ? "停止が完了しました。実行結果ログとトランザクション状態を確認してください" : result.cancel_requested ? "停止要求後にSQLが終了しました。実行結果ログとトランザクション状態を確認してください" : bad >= 0 ? "エラーが発生しました" : `${what}を実行しました（${t.outcomes.length}件${params.length ? `・パラメータ${params.length}個をバインド` : ""}）`, bad >= 0 || result.transaction_state_uncertain || result.cancel_requested);
      if (compareAfterRun && bad < 0 && !result.transaction_state_uncertain && !result.cancel_requested) await captureComparison(t, cid, params, resultMetadata, postgres, mssql, mysql);
    } finally { renderChrome(); renderResults(); }
  });
  } finally {
    if (federatedReserved) federatedSources.forEach((id) => S.federatedBusy?.delete(id));
    runningTabs.delete(t);
    if (typeof finishRunPhase === "function") finishRunPhase(t);
    renderChrome();
    if (loadTreeAfterRun && S.open.has(cid)) Promise.resolve().then(() => loadKids(cid, [])).catch((error) => setMsg(error?.message || String(error), true));
  }
}
function fmtNum(n) { return String(n); }

function confirmFederatedUpdate(preview) {
  const dialog = $("#federatedConfirmDlg"), input = $("#federatedExpectedRows"), submit = $("#federatedConfirmApply");
  const tr = typeof SafeSqlI18n === "undefined" ? (s) => s : SafeSqlI18n.translateText;
  const operation = preview.operation.toUpperCase();
  $("#federatedConfirmSummary").textContent = typeof SafeSqlI18n === "undefined" ? `反映先：${preview.target_name} / ${preview.table}　${operation}　対象：${preview.rows}件` : SafeSqlI18n.translate("preview_summary", {target:preview.target_name, table:preview.table, operation, rows:preview.rows});
  $("#federatedAfterTitle").textContent = tr(preview.operation === "delete" ? "削除対象のキー（先頭50行・50列まで）" : "反映する内容（先頭50行・50列まで）");
  const render = (element, result, after) => {
    element.replaceChildren();
    if (!result || !result.rows.length) { element.textContent = tr(preview.operation === "insert" && !result ? "新規追加" : "対象行はありません"); return; }
    const table = document.createElement("table"), head = document.createElement("thead"), header = document.createElement("tr"), body = document.createElement("tbody");
    for (const name of result.columns) { const cell = document.createElement("th"); cell.textContent = name; header.appendChild(cell); }
    head.appendChild(header); table.appendChild(head);
    for (const [rowIndex, row] of result.rows.entries()) {
      const tr = document.createElement("tr");
      for (const [columnIndex, value] of row.entries()) {
        const cell = document.createElement("td"); cell.textContent = value.t === "Null" ? "NULL" : String(value.v ?? "");
        if (after && preview.operation === "insert") cell.className = "inserted";
        else if (!after && preview.operation === "delete") cell.className = "deleted";
        else if (after && preview.operation === "update" && preview.before) {
          const originalIndex = preview.before.columns.findIndex((column) => column.toLowerCase() === result.columns[columnIndex].toLowerCase());
          if (originalIndex >= 0 && JSON.stringify(preview.before.rows[rowIndex]?.[originalIndex]) !== JSON.stringify(value)) cell.className = "changed";
        }
        tr.appendChild(cell);
      }
      body.appendChild(tr);
    }
    table.appendChild(body); element.appendChild(table);
  };
  render($("#federatedBefore"), preview.before, false); render($("#federatedAfter"), preview.after, true);
  input.value = ""; input.disabled = preview.rows < 1; submit.disabled = true;
  $("#federatedConfirmCancel").textContent = tr(preview.rows ? "キャンセル" : "閉じる");
  input.oninput = () => { submit.disabled = preview.rows < 1 || input.value.trim() !== String(preview.rows); };
  return new Promise((resolve) => {
    let done = false;
    const finish = (confirmed) => { if (done) return; done = true; dialog.onclose = null; dialog.close(); resolve(confirmed); };
    $("#federatedConfirmCancel").onclick = () => finish(false);
    $("#federatedConfirmForm").onsubmit = (event) => { event.preventDefault(); if (!submit.disabled) finish(true); };
    dialog.oncancel = (event) => { event.preventDefault(); finish(false); };
    dialog.onclose = () => finish(false);
    dialog.showModal(); input.focus();
  });
}
const numericWarningCache = new WeakMap();
function numericWarnings(result) {
  if (numericWarningCache.has(result)) return numericWarningCache.get(result);
  const scan = (async () => {
    let unsafeInteger = false, missingFloat = false, processed = 0;
    for (const row of result.rows) {
      for (const value of row) {
        if (value.t === "Int" && typeof value.v === "number" && !Number.isSafeInteger(value.v)) unsafeInteger = true;
        if (value.t === "Float" && value.v === null) missingFloat = true;
        if (unsafeInteger && missingFloat) break;
        if (++processed % 4096 === 0) await new Promise((resolve) => setTimeout(resolve, 0));
      }
      if (unsafeInteger && missingFloat) break;
    }
    const warnings = [];
    if (unsafeInteger) warnings.push("大きな整数は精度が失われた可能性があります。SQLで文字列に変換して再実行してください。");
    if (missingFloat) warnings.push("NaN・無限大などの数値を正しく取得できませんでした。SQLで文字列に変換して再実行してください。");
    return warnings;
  })();
  numericWarningCache.set(result, scan);
  return scan;
}
function cell(v, col) {
  const attr = col == null ? "" : ` data-col="${esc(col)}"`;
  switch (v.t) {
    case "Null": return `<td${attr} class="null">NULL</td>`;
    case "Int": return `<td${attr} class="num">${esc(v.v)}</td>`;
    case "Float": return v.v === null ? `<td${attr} class="null">${esc(typeof SafeSqlI18n === "undefined" ? "取得不可" : SafeSqlI18n.translateText("取得不可"))}</td>` : `<td${attr} class="num">${esc(fmtNum(v.v))}</td>`;
    case "Bool": return `<td${attr}>${esc(v.v ? "true" : "false")}</td>`;
    case "Bytes": return `<td${attr} class="bin">${esc(`<BINARY ${v.v} bytes>`)}</td>`;
    default: { const text = String(v.v ?? ""); return `<td${attr} title="${esc(text.slice(0, 1024))}">${esc(text.slice(0, 512))}</td>`; }
  }
}
const GRID_ROW_HEIGHT = 26, GRID_OVERSCAN = 12;
let gridFrame = 0, gridActive = null;
function gridWidths(result) {
  const canvas = document.createElement("canvas"), ctx = canvas.getContext("2d");
  if (ctx) ctx.font = `12.5px ${getComputedStyle(document.body).getPropertyValue("--mono")}`;
  const widths = result.columns.map((name) => Math.min(460, Math.max(80, (ctx ? ctx.measureText(String(name).slice(0, 120)).width : String(name).length * 8) + 28)));
  const samples = Math.min(result.rows.length, 1000, Math.max(1, Math.floor(50000 / Math.max(1, result.columns.length))));
  for (let i = 0; i < samples; i++) for (let j = 0; j < result.columns.length; j++) {
    const value = result.rows[i]?.[j]; if (!value) continue;
    const text = value.t === "Null" ? "NULL" : value.t === "Bytes" ? `<BINARY ${value.v} bytes>` : String(value.v ?? "");
    widths[j] = Math.min(460, Math.max(widths[j], (ctx ? ctx.measureText(text.slice(0, 120)).width : text.length * 8) + 28));
  }
  return widths.map(Math.ceil);
}
function paintGridRows() {
  gridFrame = 0;
  if (!gridActive) return;
  const { wrap, table, body, result, tab, resultIndex } = gridActive;
  if (!table.isConnected) return;
  const headerHeight = table.tHead?.offsetHeight || 0;
  const tableTop = table.getBoundingClientRect().top - wrap.getBoundingClientRect().top + wrap.scrollTop;
  const offset = Math.max(0, wrap.scrollTop - tableTop - headerHeight);
  const start = Math.max(0, Math.floor(offset / GRID_ROW_HEIGHT) - GRID_OVERSCAN);
  const count = Math.ceil(wrap.clientHeight / GRID_ROW_HEIGHT) + 2 * GRID_OVERSCAN;
  const end = Math.min(result.rows.length, start + count);
  const spacer = (height) => height ? `<tr class="virtual-spacer" aria-hidden="true"><td colspan="${result.columns.length + 1}" style="height:${height}px"></td></tr>` : "";
  const selected = tab.gridSelection;
  body.innerHTML = spacer(start * GRID_ROW_HEIGHT) + result.rows.slice(start, end).map((row, i) => {
    const index = start + i;
    const cells = row.map((v, j) => {
      let html = cell(v, j);
      if (selected?.result === resultIndex && selected.row === index && selected.col === j) html = html.includes(' class="') ? html.replace(' class="', ' class="sel ') : html.replace("<td", '<td class="sel"');
      return html;
    }).join("");
    return `<tr data-row="${index}"><td class="rn">${index + 1}</td>${cells}</tr>`;
  }).join("") + spacer((result.rows.length - end) * GRID_ROW_HEIGHT);
}
function resultComment(statement) {
  let rest = String(statement || "").trimStart(), last = "";
  while (rest) {
    let m = /^--([^\r\n]*)(?:\r?\n|$)/.exec(rest);
    if (m) { if (m[1].trim()) last = m[1].trim(); rest = rest.slice(m[0].length).trimStart(); continue; }
    m = /^\/\*([\s\S]*?)\*\//.exec(rest);
    if (m) { const text = m[1].replace(/\s+/g, " ").trim(); if (text) last = text; rest = rest.slice(m[0].length).trimStart(); continue; }
    break;
  }
  return last;
}
function resultTabLabel(outcome, number) {
  if (outcome.executionPlan) {
    const label = typeof SafeSqlI18n === "undefined" ? "実行計画" : SafeSqlI18n.translateText("実行計画");
    return {label, title:label};
  }
  const comment = resultComment(outcome.statement), chars = Array.from(comment), short = chars.length > 24 ? chars.slice(0, 24).join("") + "…" : comment;
  const fallback = typeof SafeSqlI18n === "undefined" ? `結果 ${number}` : SafeSqlI18n.translate("result", {number});
  return { label: short || fallback, title: comment || fallback };
}
function renderResults() {
  const t = curTab(), tabs = $("#resTabs"), wrap = $("#gridWrap"), info = $("#resInfo"); tabs.innerHTML = ""; info.innerHTML = ""; wrap.innerHTML = "";
  wrap.classList.remove("evidence-view");
  if (gridFrame) cancelAnimationFrame(gridFrame); gridFrame = 0; gridActive = null; wrap.scrollTop = 0; wrap.scrollLeft = 0;
  if (!t.outcomes.length) { const title = typeof SafeSqlI18n === "undefined" ? "結果はまだありません" : SafeSqlI18n.translate("no_results_title"), help = typeof SafeSqlI18n === "undefined" ? "F5 で実行 / ツリーのテーブルをダブルクリック" : SafeSqlI18n.translate("no_results_help"); wrap.innerHTML = `<div class="empty"><div><b>${esc(title)}</b>${esc(help)}</div></div>`; return; }
  const log = document.createElement("button"); log.className = `rtab ${t.logActive && t.evidenceIndex == null ? "active" : ""}`; log.textContent = typeof SafeSqlI18n === "undefined" ? "実行結果ログ" : SafeSqlI18n.translate("result_log"); log.onclick = () => { t.logActive = true; t.evidenceIndex = null; renderResults(); renderChrome(); }; tabs.appendChild(log);
  let resultNumber = 0;
  t.outcomes.forEach((o, i) => {
    if (o.status !== "ok" || !o.result.columns.length) return;
    const b = document.createElement("button"), name = resultTabLabel(o, ++resultNumber); b.className = `rtab ${!t.logActive && t.evidenceIndex == null && i === t.rtab ? "active" : ""}`;
    b.textContent = name.label; b.title = name.title; b.onclick = () => { t.logActive = false; t.evidenceIndex = null; t.rtab = i; renderResults(); renderChrome(); }; tabs.appendChild(b);
  });
  evidence.pairs.forEach((pair, i) => { if (pair.tabId !== t.id) return; const b = document.createElement("button"); b.className = `rtab ${t.evidenceIndex === i ? "active" : ""}`; b.textContent = typeof SafeSqlI18n === "undefined" ? `比較 ${i + 1}` : SafeSqlI18n.translate("comparison", {number:i + 1}); b.onclick = () => { t.evidenceIndex = i; renderResults(); renderChrome(); }; tabs.appendChild(b); });
  if (t.evidenceIndex != null && evidence.pairs[t.evidenceIndex]?.tabId === t.id) return renderEvidence(evidence.pairs[t.evidenceIndex], wrap, info);
  if (t.logActive) {
    wrap.innerHTML = t.outcomes.map((o, i) => {
      const item = typeof SafeSqlI18n === "undefined" ? `${i + 1}件目` : SafeSqlI18n.translate("log_item", {number:i + 1});
      if (o.status === "err") return `<div class="banner err">${esc(item)}: ${esc(typeof SafeSqlI18n === "undefined" ? o.message : SafeSqlI18n.translateText(o.message))}</div>`;
      const count = o.result.columns.length ? o.result.rows.length : o.result.affected;
      const summary = !o.result.columns.length && o.result.affected_unknown ? (typeof SafeSqlI18n === "undefined" ? "影響行数を取得できません" : SafeSqlI18n.translate("affected_unknown")) : typeof SafeSqlI18n === "undefined" ? (o.result.columns.length ? `${count}行を取得` : `${count}行に影響`) : SafeSqlI18n.translate(o.result.columns.length ? "retrieved_rows" : "affected_rows", {count, suffix:count === 1 ? "" : "s"});
      return `<div class="banner ${o.result.warnings?.length ? "warn" : "ok"}">${esc(item)}: ${esc(summary)}（${esc(o.result.elapsed_ms)} ms）${o.result.warnings?.length ? `<br>${o.result.warnings.map((warning) => esc(typeof SafeSqlI18n === "undefined" ? warning : SafeSqlI18n.translateText(warning))).join("<br>")}` : ""}</div>`;
    }).join("");
    return;
  }
  const o = t.outcomes[t.rtab];
  if (o.status === "err") { wrap.innerHTML = `<div class="banner err">${esc(typeof SafeSqlI18n === "undefined" ? o.message : SafeSqlI18n.translateText(o.message))}</div>`; return; }
  const r = o.result;
  if (o.connectionId === t.conn) globalThis.VeqSqlPlanAdvisor?.render(wrap, t, o, S.tabs, (title, sql) => {
    newTab(title, sql, t.conn);
    return curTab();
  });
  const count = r.columns.length ? r.rows.length : r.affected;
  const summary = !r.columns.length && r.affected_unknown ? (typeof SafeSqlI18n === "undefined" ? "影響行数を取得できません" : SafeSqlI18n.translate("affected_unknown")) : typeof SafeSqlI18n === "undefined" ? (r.columns.length ? `${count} 行` : `${count} 行に影響`) : SafeSqlI18n.translate(r.columns.length ? "result_rows" : "affected_rows", {count, suffix:count === 1 ? "" : "s"});
  const truncated = typeof SafeSqlI18n === "undefined" ? "上限で打ち切り" : SafeSqlI18n.translate("truncated");
  info.innerHTML = `<span class="pill">${esc(summary)}</span>${r.truncated ? `<span class="pill warn">${esc(truncated)}</span>` : ""}<span class="pill">${esc(r.elapsed_ms)} ms</span>`;
  const warnings = r.warnings || [];
  if (warnings.length) wrap.insertAdjacentHTML("beforeend", `<div class="banner warn">⚠ ${warnings.map((warning) => esc(typeof SafeSqlI18n === "undefined" ? warning : SafeSqlI18n.translateText(warning))).join("<br>")}</div>`);
  if (!r.columns.length) return wrap.insertAdjacentHTML("beforeend", `<div class="banner ok">${esc(summary)}</div>`);
  const widths = gridWidths(r), tableWidth = 60 + widths.reduce((sum, width) => sum + width, 0);
  wrap.insertAdjacentHTML("beforeend", `<table class="grid" style="width:${tableWidth}px"><colgroup><col style="width:60px">${widths.map((width) => `<col style="width:${width}px">`).join("")}</colgroup><thead><tr><th class="rn">#</th>${r.columns.map((c) => `<th>${esc(c)}</th>`).join("")}</tr></thead><tbody></tbody></table>`);
  const table = wrap.querySelector("table.grid");
  gridActive = { wrap, table, body: table.tBodies[0], result: r, tab: t, resultIndex: t.rtab };
  const shownGrid = gridActive;
  Promise.resolve(numericWarnings(r)).then((numbers) => {
    if (gridActive === shownGrid && numbers.length) wrap.insertAdjacentHTML("afterbegin", `<div class="banner warn">⚠ ${numbers.map(esc).join("<br>")}</div>`);
  });
  paintGridRows();
}
function renderEvidence(pair, wrap, info) {
  wrap.classList.add("evidence-view");
  info.textContent = typeof SafeSqlI18n === "undefined" ? "黄色: 変更　赤: 削除　緑: 追加" : SafeSqlI18n.translate("diff_legend");
  const beforeLabel = typeof SafeSqlI18n === "undefined" ? "変更前" : SafeSqlI18n.translate("before"), afterLabel = typeof SafeSqlI18n === "undefined" ? "変更後" : SafeSqlI18n.translate("after");
  const pairs = pair.order || pair.before.rows.map((_, before) => ({ before, after: pair.comparison.before[before].counterpart }));
  if (!pair.order) pair.comparison.after.forEach((mark, after) => { if (mark.counterpart == null) pairs.push({ before: null, after }); });
  const pane = document.createElement("section"); pane.className = "evidence-pane";
  const beforeWidths = gridWidths(pair.before), afterWidths = gridWidths(pair.after);
  const widths = beforeWidths.map((width, i) => Math.max(width, afterWidths[i]));
  const tableWidth = 160 + widths.reduce((sum, width) => sum + width, 0);
  pane.innerHTML = `<div class="evidence-scroll"><table class="grid" style="width:${tableWidth}px"><colgroup><col style="width:100px"><col style="width:60px">${widths.map((width) => `<col style="width:${width}px">`).join("")}</colgroup><thead><tr><th></th><th class="rn">#</th>${pair.before.columns.map((c) => `<th>${esc(c)}</th>`).join("")}</tr></thead><tbody></tbody></table></div>`;
  wrap.appendChild(pane);
  const scroll = pane.querySelector(".evidence-scroll"), table = pane.querySelector("table"), body = table.tBodies[0];
  const rowCount = pairs.length * 2;
  const paint = () => {
    const header = table.tHead?.offsetHeight || 0, start = Math.max(0, Math.floor(Math.max(0, scroll.scrollTop - header) / GRID_ROW_HEIGHT) - GRID_OVERSCAN);
    const end = Math.min(rowCount, start + Math.ceil(scroll.clientHeight / GRID_ROW_HEIGHT) + 2 * GRID_OVERSCAN);
    const spacer = (height) => height ? `<tr class="virtual-spacer" aria-hidden="true"><td colspan="${pair.before.columns.length + 2}" style="height:${height}px"></td></tr>` : "";
    const rows = [];
    for (let i = start; i < end; i++) {
      const group = pairs[Math.floor(i / 2)], before = i % 2 === 0, index = before ? group.before : group.after;
      const result = before ? pair.before : pair.after, label = before ? beforeLabel : afterLabel;
      const mark = index == null ? null : (before ? pair.comparison.before[index] : pair.comparison.after[index]);
      const cells = index == null ? result.columns.map(() => '<td class="evidence-missing">—</td>').join("") : result.rows[index].map((value, col) => {
        const cls = mark.counterpart == null ? (before ? "diff-deleted" : "diff-added") : mark.changed[col] ? "diff-changed" : "";
        const html = cell(value, col); return !cls ? html : html.includes(' class="') ? html.replace(' class="', ` class="${cls} `) : html.replace("<td", `<td class="${cls}"`);
      }).join("");
      rows.push(`<tr><td class="evidence-side">${esc(label)}</td><td class="rn">${Math.floor(i / 2) + 1}</td>${cells}</tr>`);
    }
    body.innerHTML = spacer(start * GRID_ROW_HEIGHT) + rows.join("") + spacer((rowCount - end) * GRID_ROW_HEIGHT);
  };
  let frame = 0; scroll.addEventListener("scroll", () => { if (!frame) frame = requestAnimationFrame(() => { frame = 0; paint(); }); }); paint();
}
$("#gridWrap").addEventListener("scroll", () => { if (gridActive && !gridFrame) gridFrame = requestAnimationFrame(paintGridRows); });
$("#gridWrap").addEventListener("click", (e) => {
  const td = e.target.closest("td[data-col]"), tr = td?.closest("tr[data-row]"); if (!td || !tr || !gridActive) return;
  gridActive.tab.gridSelection = { result: gridActive.resultIndex, row: Number(tr.dataset.row), col: Number(td.dataset.col) };
  $("#gridWrap td.sel")?.classList.remove("sel"); td.classList.add("sel");
});

// ---------------- トランザクション・Excel ----------------
const evidence = { before: null, pairs: [] };
const ORACLE_COMPARISON_WARNING = "Oracleの結果は文字が置換または欠落している可能性があります。比較エビデンスには使用できません";
function hasTopLevelOrderBy(masked) {
  let depth = 0, previous = "";
  for (let i = 0; i < masked.length;) {
    const c = masked[i];
    if (c === "(") { depth++; i++; continue; }
    if (c === ")") { depth = Math.max(0, depth - 1); i++; continue; }
    if (/[a-z0-9_$]/i.test(c)) {
      const start = i++; while (i < masked.length && /[a-z0-9_$]/i.test(masked[i])) i++;
      if (!depth) { const word = masked.slice(start, i).toLowerCase(); if (previous === "order" && word === "by") return true; previous = word; }
      continue;
    }
    if (!depth && !/\s/.test(c)) previous = "";
    i++;
  }
  return false;
}
function compareEvidenceValues(a, b) {
  const rank = (v) => v.t === "Null" ? 0 : v.t === "Bool" ? 1 : v.t === "Int" || v.t === "Float" ? 2 : 3;
  const ar = rank(a), br = rank(b); if (ar !== br) return ar - br;
  if (ar === 0) return 0;
  const value = (v) => v.t === "Int" ? BigInt(v.v) : v.t === "Float" ? v.v : v.t === "Bool" ? (v.v ? 1 : 0) : String(v.v ?? "");
  const av = value(a), bv = value(b); return av < bv ? -1 : av > bv ? 1 : 0;
}
function evidenceOrderAmbiguous(comparison) {
  if (!comparison.before.some((mark) => mark.counterpart == null)) return false;
  if (comparison.after.some((mark) => mark.counterpart == null)) return true;
  let previous = -1;
  for (const mark of comparison.after) {
    if (mark.counterpart < previous) return true;
    previous = mark.counterpart;
  }
  return false;
}
async function makeEvidenceOrder(before, after, comparison, sort) {
  const groups = [];
  if (sort == null) {
    // Preserve the DB's after-order; place deleted rows before the next shared
    // row from the before-order, or at the end when no later anchor exists.
    const deleted = new Map(); let pending = [];
    for (let i = 0; i < before.rows.length; i++) {
      const next = comparison.before[i].counterpart;
      if (next == null) pending.push({ before:i, after:null });
      else if (pending.length) { deleted.set(next, pending); pending = []; }
      if (i && i % 8192 === 0) await sleep(0);
    }
    for (let i = 0; i < after.rows.length; i++) {
      if (deleted.has(i)) for (const group of deleted.get(i)) groups.push(group);
      groups.push({ before:comparison.after[i].counterpart, after:i });
      if (i && i % 8192 === 0) await sleep(0);
    }
    for (const group of pending) groups.push(group);
    return groups;
  }
  for (let i = 0; i < before.rows.length; i++) {
    groups.push({ before:i, after:comparison.before[i].counterpart });
    if (i && i % 8192 === 0) await sleep(0);
  }
  for (let i = 0; i < after.rows.length; i++) {
    if (comparison.after[i].counterpart == null) groups.push({ before:null, after:i });
    if (i && i % 8192 === 0) await sleep(0);
  }
  const getValue = (group) => (group.after == null ? before.rows[group.before] : after.rows[group.after])[sort.column];
  const compare = (a, b) => compareEvidenceValues(getValue(a), getValue(b)) * (sort.descending ? -1 : 1);
  // Small sorted runs and yielding merges keep large comparisons responsive.
  const run = 4096;
  for (let start = 0; start < groups.length; start += run) {
    const sorted = groups.slice(start, start + run).sort(compare);
    for (let i = 0; i < sorted.length; i++) groups[start + i] = sorted[i];
    if (start) await sleep(0);
  }
  let from = groups, to = new Array(groups.length);
  for (let width = run; width < groups.length; width *= 2) {
    let ticks = 0;
    for (let start = 0; start < groups.length; start += width * 2) {
      const middle = Math.min(start + width, groups.length), end = Math.min(start + width * 2, groups.length);
      let a = start, b = middle;
      for (let k = start; k < end; k++) {
        to[k] = b >= end || (a < middle && compare(from[a], from[b]) <= 0) ? from[a++] : from[b++];
        if (++ticks % 8192 === 0) await sleep(0);
      }
    }
    [from, to] = [to, from];
  }
  return from;
}
function comparisonSelectCandidate(masked) {
  if (/^\s*\(*\s*select\b/i.test(masked)) return true;
  if (!/^\s*with\b/i.test(masked)) return false;
  let depth = 0, closed = false;
  for (let i = 0; i < masked.length;) {
    const c = masked[i];
    if (c === "(") { depth++; i++; continue; }
    if (c === ")") { if (!depth) return false; if (--depth === 0) closed = true; i++; continue; }
    if (/[a-z0-9_$]/i.test(c)) {
      const start = i++;
      while (i < masked.length && /[a-z0-9_$]/i.test(masked[i])) i++;
      if (!depth && closed && masked.slice(start, i).toLowerCase() === "select") return true;
      continue;
    }
    i++;
  }
  return false;
}
function checkComparisonWarning(result) {
  if (result.warnings?.includes(ORACLE_COMPARISON_WARNING)) throw new Error(ORACLE_COMPARISON_WARNING);
}
// Result application: immutable server preview, one target, explicit transaction completion.
function setupResultApply() {
let applyPlan = null, applySource = null, applyBusy = false;
async function clearApplyPlan() {
  const plan = applyPlan; applyPlan = null;
  $("#applyConfirm").hidden = true; $("#applyPreview").hidden = false;
  $("#applyPreviewText").textContent = ""; $("#applyPreviewSql").textContent = "";
  $("#applyExpectedRowsLabel").hidden = true; $("#applyExpectedRows").value = "";
  if (plan) await invoke("discard_result_apply", {token:plan.token}).catch(() => {});
}
$("#btnClearComparison").onclick = () => {
  const tab = curTab();
  if (runningTabs.has(tab)) return setMsg("実行中は比較前をクリアできません", true);
  tab.comparisonBaselines = []; setMsg("このタブの比較前をクリアしました");
};
$("#btnApplyResult").onclick = () => guard(async () => {
  const tab = curTab(), outcome = tab.outcomes[tab.rtab];
  if (applyBusy || runningTabs.has(tab) || hasForeignResults(tab) || tab.logActive || tab.evidenceIndex != null || outcome?.status !== "ok" || !outcome.result.columns.length) return;
  if (outcome.result.truncated || !outcome.result.rows.length || outcome.result.rows.length > 5000 || (await numericWarnings(outcome.result)).length) return setMsg("反映には切り詰め・精度不明のない1～5,000行の結果を使用してください", true);
  checkComparisonWarning(outcome.result);
  if (curTab() !== tab || tab.outcomes[tab.rtab] !== outcome || hasForeignResults(tab) || runningTabs.has(tab)) return setMsg("結果が変更されたため反映を中止しました", true);
  await clearApplyPlan();
  applySource = JSON.parse(JSON.stringify(outcome.result));
  const targets = S.conns.filter(c => S.open.has(c.id) && !c.read_only && !S.tx.has(c.id) && !S.txUncertain?.has(c.id) && (c.kind !== "odbc" || /microsoft access driver|driver\s*=\s*\{?oracle/i.test(c.odbc_conn_str)));
  if (!targets.length) return setMsg("書き込み可能でトランザクション未開始の接続を開いてください", true);
  $("#applyTarget").innerHTML = targets.map(c => `<option value="${esc(c.id)}">${esc(c.name)}</option>`).join("");
  $("#applyTable").value = "";
  $("#applyKeys").innerHTML = applySource.columns.map((c,i) => `<label><input type="checkbox" value="${i}">${esc(c)}</label>`).join("");
  $("#applyResultDlg").showModal();
});
$("#applyExpectedRows").oninput = () => { $("#applyConfirm").disabled = !applyPlan || $("#applyExpectedRows").value.trim() !== String(applyPlan.rows); };
$("#applyResultForm").oninput = (event) => { if (event?.target?.id !== "applyExpectedRows" && !applyBusy) clearApplyPlan(); };
async function closeApplyDialog() { if (applyBusy) return; await clearApplyPlan(); applySource = null; $("#applyResultDlg").close(); }
$("#applyCancel").onclick = closeApplyDialog;
$("#applyResultDlg").oncancel = e => { e.preventDefault(); closeApplyDialog(); };
$("#applyResultForm").onsubmit = async e => {
  e.preventDefault(); if (applyBusy || !applySource) return;
  applyBusy = true;
  const controls = [...$("#applyResultForm").querySelectorAll("input, select, button")];
  controls.forEach(c => c.disabled = true);
  try {
    await clearApplyPlan();
    const request = {target_id:$("#applyTarget").value, table:$("#applyTable").value.trim(), operation:$("#applyOperation").value,
      keys:[...$("#applyKeys").querySelectorAll("input:checked")].map(e => Number(e.value)), result:applySource};
    const preview = await invoke("prepare_result_apply", {request});
    applyPlan = {...preview, targetId:request.target_id};
    $("#applyPreviewText").textContent = typeof SafeSqlI18n === "undefined" ? `${preview.target_name} / ${request.table} / ${request.operation.toUpperCase()} / 入力${preview.rows}行。キー一致のないUPDATE・DELETEは0件になります。実行後は未コミットです。` :
      SafeSqlI18n.translate("apply_preview_summary", {target:preview.target_name, table:request.table, operation:request.operation.toUpperCase(), rows:preview.rows});
    $("#applyPreviewSql").textContent = preview.sql;
    $("#applyConfirm").hidden = false; $("#applyPreview").hidden = true;
    $("#applyExpectedRowsLabel").hidden = false; $("#applyExpectedRows").focus();
  } catch (error) { setMsg(error?.message || String(error), true); }
  finally { applyBusy = false; controls.forEach(c => c.disabled = false); if (applyPlan) $("#applyConfirm").disabled = $("#applyExpectedRows").value.trim() !== String(applyPlan.rows); }
};
$("#applyConfirm").onclick = async () => {
  if (applyBusy || !applyPlan || $("#applyExpectedRows").value.trim() !== String(applyPlan.rows)) return;
  const plan = applyPlan, cid = plan.targetId;
  if (S.federatedBusy?.has(cid) || runningTransactions.has(cid) || S.tabs.some(t => t.conn === cid && runningTabs.has(t))) return setMsg("反映先で別の処理が実行中です", true);
  applyBusy = true; applyPlan = null;
  $("#applyResultDlg").close();
  const english = typeof SafeSqlI18n !== "undefined" && SafeSqlI18n.getLanguage() === "en";
  newTab(english ? "Database change results" : "DB反映結果", english ? "-- Review the applied changes, then commit or roll back." : "-- 結果反映。内容を確認し、コミットまたはロールバックしてください。", cid);
  const tab = curTab(), executionId = `${Date.now()}-${Math.random()}`;
  runningTabs.add(tab); setRunPhase(tab, "SQL実行・結果待ち", executionId); setRunKind(tab, "UPDATE"); renderChrome();
  try {
    const result = await invoke("apply_result_plan", {token:plan.token, expectedRows:plan.rows, executionId});
    result.in_transaction ? S.tx.add(cid) : S.tx.delete(cid);
    result.transaction_state_uncertain ? S.txUncertain.add(cid) : S.txUncertain.delete(cid);
    tab.outcomes = result.outcomes.map(o => ({...o, connectionId:cid, metadata:metadataForConfig(S.conns.find(c => c.id === cid))}));
    tab.logActive = true; tab.evidenceIndex = null;
    const failed = result.outcomes.some(o => o.status === "err");
    setMsg(failed ? "反映を中止しました。実行ログとトランザクション状態を確認してください" : "反映は未コミットです。確認後、コミットまたはロールバックしてください", failed || result.transaction_state_uncertain);
  } catch (error) {
    // A lost response may follow a completed write. Prevent further SQL until state is checked.
    if (!(error?.message || String(error)).startsWith("反映前に中止: ")) S.txUncertain.add(cid);
    tab.outcomes = [{status:"err", message:error?.message || String(error), statement:plan.sql, connectionId:cid}]; tab.logActive = true;
    setMsg("反映結果を確認できません。接続とDBの内容を確認してください", true);
  } finally {
    applyBusy = false; applySource = null; runningTabs.delete(tab); finishRunPhase(tab); renderChrome(); renderResults();
  }
};
}
// Compare only captured results. Never execute SQL implicitly.
async function captureComparison(tab, cid, params, metadata, postgres, mssql, mysql) {
  const original = tab.outcomes;
  if (!original.some(o => o.status === "ok" && o.result.columns.length)) return;
  const baseline = new Map(tab.comparisonBaselines || []);
  const pendingPairs = [];
  const signature = JSON.stringify((S.conns || []).map((c) => [c.id,c.name,c.kind,c.host,c.port,c.database,c.odbc_conn_str,c.read_only,c.ssl_mode,c.ssl_root_cert]));
  const ensureOriginal = () => { if (tab.outcomes !== original || tab.conn !== cid || !S.tabs.includes(tab)) throw new Error("結果または接続先が変更されたため比較を中止しました"); };
  for (const outcome of original) {
    if (outcome.status !== "ok" || !outcome.result.columns.length) continue;
    const after = outcome.result;
    checkComparisonWarning(after);
    if (after.truncated || (await numericWarnings(after)).length) throw new Error("切り詰めまたは精度不明の結果は比較できません");
    const key = JSON.stringify([cid, (outcome.statement || "").trim(), params, metadata, signature]);
    const before = baseline.get(key);
    if (before) {
      if (JSON.stringify(before.columns) !== JSON.stringify(after.columns)) throw new Error("比較前後の列が異なります。比較前をクリアしてください");
      const ordered = hasTopLevelOrderBy(maskSql(outcome.statement || "", postgres, mssql, mysql));
      const selected = await chooseAutomaticComparisonKeys(before, after, ordered);
      if (!selected) { setMsg("比較キーの選択をキャンセルしました", true); return; }
      ensureOriginal();
      const total = [...evidence.pairs,...pendingPairs].reduce((n,p)=>n+p.before.rows.length+p.after.rows.length,0)+before.rows.length+after.rows.length;
      if (total > 1_000_000) throw new Error("比較結果は合計100万行までです");
      const order = await makeEvidenceOrder(before, after, selected.comparison, selected.sort);
      ensureOriginal();
      pendingPairs.push({title: resultTabLabel(outcome,pendingPairs.length+1).label, before, after, keys:selected.keys, comparison:selected.comparison, order, tabId:tab.id, metadata});
    }
    baseline.set(key, after);
    if (baseline.size > 10 || [...baseline.values()].reduce((n,r)=>n+r.rows.length,0)>100_000) throw new Error("比較前の記録が上限を超えました。比較前をクリアしてください");
  }
  ensureOriginal();
  tab.comparisonBaselines = [...baseline];
  if (!pendingPairs.length) { setMsg("比較前を記録しました。同じSQLを次回実行したときに比較します"); return; }
  evidence.pairs.push(...pendingPairs);
  tab.evidenceIndex = evidence.pairs.length-1;
  tab.logActive = false;
  renderResults(); renderChrome(); setMsg("実行した結果の前回値と今回値を比較しました");
}
async function automaticCompare(tab, cid, params, metadata, postgres, mssql, mysql) {
  const original = tab.outcomes;
  const before = original.filter((o) => o.status === "ok" && o.result.columns.length && comparisonSelectCandidate(maskSql(o.statement || "", postgres, mssql, mysql)));
  if (!before.length) return setMsg("比較できるSELECT結果がありません", true);
  for (const outcome of before) {
    checkComparisonWarning(outcome.result);
    if (outcome.result.truncated || (await numericWarnings(outcome.result)).length) throw new Error("切り詰めまたは精度不明の結果は比較できません");
  }
  if (tab.outcomes !== original || tab.conn !== cid) throw new Error("結果または接続先が変更されたため比較を中止しました");
  const executionId = `${Date.now()}-${Math.random()}`;
  if (typeof setRunPhase === "function") setRunPhase(tab, "SQL実行・結果待ち", executionId);
  const rerun = await invoke("run_comparison_selects", { id: cid, executionId, statements: before.map((o) => o.statement), params });
  rerun.in_transaction ? S.tx.add(cid) : S.tx.delete(cid);
  rerun.transaction_state_uncertain ? S.txUncertain?.add(cid) : S.txUncertain?.delete(cid);
  if (rerun.transfer_id) await receiveResultChunks(rerun);
  if (rerun.transaction_state_uncertain || rerun.cancel_requested || rerun.outcomes.length !== before.length || rerun.outcomes.some((o) => o.status !== "ok")) throw new Error("SELECTの再実行が完了しなかったため比較を中止しました。実行結果と接続状態を確認してください");
  const ensureOriginal = () => { if (tab.outcomes !== original || tab.conn !== cid || !S.tabs.includes(tab)) throw new Error("結果または接続先が変更されたため比較を中止しました"); };
  ensureOriginal();
  for (const outcome of rerun.outcomes) checkComparisonWarning(outcome.result);
  const pendingPairs = [];
  for (let i = 0; i < before.length; i++) {
    const first = before[i].result, second = rerun.outcomes[i].result;
    if (second.truncated || (await numericWarnings(second)).length || JSON.stringify(first.columns) !== JSON.stringify(second.columns)) throw new Error("比較前後の列または結果を確認できません");
    ensureOriginal();
    const ordered = hasTopLevelOrderBy(maskSql(before[i].statement || "", postgres, mssql, mysql));
    const selected = await chooseAutomaticComparisonKeys(first, second, ordered);
    if (!selected) { setMsg("比較キーの選択をキャンセルしました", true); return; }
    ensureOriginal();
    const total = [...evidence.pairs, ...pendingPairs].reduce((n, pair) => n + pair.before.rows.length + pair.after.rows.length, 0) + first.rows.length + second.rows.length;
    if (total > 1_000_000) throw new Error("比較結果の合計は100万行までです");
    setMsg("比較結果を並べ替え中…");
    const order = await makeEvidenceOrder(first, second, selected.comparison, selected.sort);
    ensureOriginal();
    pendingPairs.push({ title: resultTabLabel(before[i], i + 1).label, before: first, after: second, keys: selected.keys, comparison: selected.comparison, order, tabId: tab.id, metadata });
  }
  ensureOriginal();
  for (const pair of pendingPairs) evidence.pairs.push(pair);
  tab.evidenceIndex = evidence.pairs.length - 1;
  tab.logActive = false; renderResults(); renderChrome(); setMsg("比較結果を作成しました");
}
function chooseAutomaticComparisonKeys(before, after, ordered) {
  const dlg = $("#evidenceDlg"), form = $("#evidenceForm");
  $("#evidenceKeys").innerHTML = before.columns.map((name, i) => `<label class="check"><input type="checkbox" value="${i}"> ${esc(name)}${esc(typeof SafeSqlI18n === "undefined" ? `（${i + 1}列目）` : SafeSqlI18n.translate("compare_column_number", {number:i + 1}))}</label>`).join("");
  const tr = (key, fallback) => typeof SafeSqlI18n === "undefined" ? fallback : SafeSqlI18n.translate(key);
  let needsSort = !ordered;
  const showSort = () => { $("#evidenceSortOptions").innerHTML = needsSort ? `<label>${esc(tr("sort_column", "並べ替え列"))}<select id="evidenceSort"><option value="">${esc(tr("sort_choose", "選択してください"))}</option>${before.columns.map((name, i) => `<option value="${i}">${esc(name)}（${i + 1}）</option>`).join("")}</select></label><label><select id="evidenceSortDirection"><option value="asc">${esc(tr("sort_ascending", "昇順"))}</option><option value="desc">${esc(tr("sort_descending", "降順"))}</option></select></label><p class="hint">${esc(tr("sort_local_help", "画面上で並べ替えます。文字列は文字コード順で、DBの照合順序とは異なる場合があります。"))}</p>` : ""; };
  showSort();
  $("#evidenceErr").textContent = "";
  return new Promise((resolve) => {
    let done = false;
    const finish = (value) => { if (done) return; done = true; dlg.close(); resolve(value); };
    $("#evidenceCancel").onclick = () => finish(null);
    dlg.oncancel = (event) => { event.preventDefault(); finish(null); };
    form.onsubmit = async (event) => {
      event.preventDefault();
      const keys = Array.from(form.querySelectorAll('#evidenceKeys input:checked'), (input) => Number(input.value));
      if (!keys.length) { $("#evidenceErr").textContent = typeof SafeSqlI18n === "undefined" ? "比較キーを1列以上選択してください" : SafeSqlI18n.translateText("比較キーを1列以上選択してください"); return; }
      const sortColumn = needsSort ? form.querySelector('#evidenceSort')?.value : null;
      if (needsSort && (sortColumn == null || sortColumn === "")) { $("#evidenceErr").textContent = tr("sort_choose", "選択してください"); return; }
      const sort = needsSort ? { column: Number(sortColumn), descending: form.querySelector('#evidenceSortDirection')?.value === "desc" } : null;
      try {
        const comparison = await invoke("compare_evidence", { before, after, keys });
        if (!needsSort && evidenceOrderAmbiguous(comparison)) {
          needsSort = true; showSort(); $("#evidenceErr").textContent = tr("sort_ambiguous", "追加・削除などで前後の順序を一意に決められません。並べ替え列を選択してください。"); return;
        }
        finish({ keys, comparison, sort });
      }
      catch (error) { const message = error?.message || String(error); $("#evidenceErr").textContent = typeof SafeSqlI18n === "undefined" ? message : SafeSqlI18n.translateText(message); }
    };
    dlg.showModal();
  });
}
function openEvidenceExport() { return guard(async () => {
  if (!evidence.pairs.length) throw new Error("先に比較前と比較後の結果を記録してください");
  const dlg = $("#evidenceExportDlg"), form = $("#evidenceExportForm");
  $("#evidenceCount").textContent = typeof SafeSqlI18n === "undefined" ? `${evidence.pairs.length}件の比較結果を出力します。黄色: 変更、赤: 削除、緑: 追加` : SafeSqlI18n.translate("evidence_count", {count:evidence.pairs.length});
  $("#evidenceExportCancel").onclick = () => dlg.close();
  $("#evidenceClear").onclick = () => { evidence.pairs = []; evidence.before = null; S.tabs.forEach((tab) => { tab.evidenceIndex = null; }); dlg.close(); renderResults(); renderChrome(); setMsg("比較結果の記録を消去しました"); };
  form.onsubmit = (event) => { event.preventDefault(); guard(async () => {
    const separateSheets = form.querySelector('input[name="layout"]:checked').value === "separate";
    const path = await pickSavePath(); if (!path) return;
    const language = typeof SafeSqlI18n === "undefined" ? undefined : SafeSqlI18n.getLanguage();
    await invoke("export_evidence", { pairs: evidence.pairs.map(({ title, before, after, keys }) => ({ title, before, after, keys })), metadata: evidence.pairs.map((pair) => pair.metadata), separateSheets, path, ...(language ? {language} : {}) });
    dlg.close(); setMsg(`比較エビデンスをExcelに出力しました: ${path}`);
  }); };
  dlg.showModal();
}); }
async function tx(cmd, label) {
  const tab = curTab(), cid = tab.conn; if (!cid || !S.open.has(cid)) return;
  if (S.federatedBusy?.has(cid)) return setMsg("SQL実行中の接続ではトランザクションを操作できません", true);
  if (runningTransactions.has(cid) || S.tabs.some((item) => item.conn === cid && runningTabs.has(item))) return setMsg("SQL実行中の接続ではトランザクションを操作できません", true);
  runningTransactions.add(cid);
  runningTabs.add(tab);
  renderChrome();
  try { await guard(async () => {
    try { const inTx = await invoke(cmd, { id: cid }); inTx ? S.tx.add(cid) : S.tx.delete(cid); S.txUncertain?.delete(cid); setMsg(cmd === "tx_commit" && inTx ? `${label}（トランザクションは継続中です）` : label); }
    catch (e) { try { (await invoke("in_transaction", { id: cid })) ? S.tx.add(cid) : S.tx.delete(cid); } catch { S.tx.add(cid); } S.txUncertain?.add(cid); throw e; }
    finally { if (cmd === "tx_commit" || cmd === "tx_rollback") invalidateSchema(cid); renderChrome(); }
  }); } finally { runningTransactions.delete(cid); runningTabs.delete(tab); renderChrome(); }
}
$("#btnBegin").onclick = () => tx("tx_begin", "トランザクションを開始しました");
$("#btnCommit").onclick = () => tx("tx_commit", "コミットしました");
$("#btnRollback").onclick = () => tx("tx_rollback", "ロールバックしました");
function odbcDatabaseName(input) {
  const attrs = new Map(); let i = 0;
  while (i < input.length) {
    while (i < input.length && /[;\s]/.test(input[i])) i++;
    const start = i; while (i < input.length && input[i] !== "=" && input[i] !== ";") i++;
    if (input[i] !== "=") { while (i < input.length && input[i] !== ";") i++; continue; }
    const key = input.slice(start, i).trim().toLowerCase(); i++;
    while (i < input.length && /\s/.test(input[i])) i++;
    let value = "", valid = true;
    if (input[i] === "{") {
      i++; let closed = false;
      while (i < input.length) {
        if (input[i] === "}") { if (input[i + 1] === "}") { value += "}"; i += 2; continue; } i++; closed = true; break; }
        value += input[i++];
      }
      valid = closed;
      while (i < input.length && input[i] !== ";") { if (!/\s/.test(input[i])) valid = false; i++; }
    } else { const begin = i; while (i < input.length && input[i] !== ";") i++; value = input.slice(begin, i).trim(); }
    if (valid && ["dbq", "database", "dsn"].includes(key) && !attrs.has(key)) attrs.set(key, value);
  }
  return attrs.get("dbq") || attrs.get("database") || attrs.get("dsn") || "";
}
function metadataForConfig(c) {
  const database = c?.database || (c?.kind === "odbc" ? odbcDatabaseName(c.odbc_conn_str || "") : "");
  return { connection: c?.name || "不明", database: database || "不明", kind: c?.kind || "不明" };
}
function connectionMetadata(cid) {
  return metadataForConfig(conn(cid));
}
function exceedsExcelRowLimit(sheets) {
  let rows = 0;
  for (const [, result] of sheets) {
    if (!result.columns.length) continue;
    rows += result.rows.length;
    if (rows > 1_000_000) return true;
  }
  return false;
}
async function excelTextWillBeClipped(sheets) {
  let processed = 0;
  for (const [, result] of sheets) {
    if (!result.columns.length) continue;
    if (result.columns.some((name) => name.length > 32767)) return true;
    for (const row of result.rows) {
      for (const value of row) {
        if (value.t === "Text" && typeof value.v === "string" && value.v.length > 32767) return true;
        if (++processed % 4096 === 0) await new Promise((resolve) => setTimeout(resolve, 0));
      }
    }
  }
  return false;
}
function excelClippedMessage(path, otherWarnings) {
  if (typeof SafeSqlI18n !== "undefined") return SafeSqlI18n.translate(otherWarnings ? "export_text_clipped_with_warnings" : "export_text_clipped", {path});
  return `Excelに出力しましたが、長い値または列名を切り詰めました${otherWarnings ? "。結果・数値の警告も確認してください" : ""}: ${path}`;
}
function resultSnapshotValid(tab, outcomes, connection) {
  return tab.outcomes === outcomes && tab.conn === connection &&
    (typeof S === "undefined" || S.tabs.includes(tab)) &&
    (typeof runActivity === "undefined" || !runActivity.has(tab)) &&
    (typeof hasForeignResults !== "function" || !hasForeignResults(tab));
}
$("#btnExcel").onclick = () => guard(async () => {
  const t = curTab(); if (t.evidenceIndex != null) return openEvidenceExport();
  const outcomes = t.outcomes, connection = t.conn;
  const resultIndex = t.rtab, o = t.outcomes[resultIndex]; if (o?.status !== "ok") return;
  const metadata = [o.metadata || connectionMetadata(t.conn)];
  if (exceedsExcelRowLimit([["", o.result]])) return setMsg("Excelに出力できる行数の合計は100万行までです", true);
  const path = await pickSavePath(); if (!path) return;
  if (!resultSnapshotValid(t, outcomes, connection) || t.outcomes[resultIndex] !== o) return setMsg(typeof SafeSqlI18n === "undefined" ? "結果または接続先が変わったためExcel出力を中止しました" : SafeSqlI18n.translate("export_changed"), true);
  const language = typeof SafeSqlI18n === "undefined" ? null : SafeSqlI18n.getLanguage();
  const title = language ? SafeSqlI18n.translate("sheet_result", {number:resultIndex + 1}) : `結果${resultIndex + 1}`;
  const result = language === "en" && o.result.warnings?.length ? {...o.result, warnings:o.result.warnings.map(SafeSqlI18n.translateText)} : o.result;
  await invoke("export_xlsx", { sheets: [[title, result]], metadata, path, ...(language ? {language} : {}) });
  const warnings = await numericWarnings(o.result);
  const clipped = await excelTextWillBeClipped([["", o.result]]);
  const resultWarning = !!o.result.truncated || !!o.result.warnings?.length;
  setMsg(clipped ? excelClippedMessage(path, resultWarning || warnings.length > 0) : resultWarning ? (typeof SafeSqlI18n === "undefined" ? `Excelに出力しましたが、結果の警告を確認してください: ${path}` : SafeSqlI18n.translate("export_result_warning", {path})) : warnings.length ? `Excelに出力しましたが、数値の精度を確認してください: ${path}` : `Excelに出力しました: ${path}`, clipped || resultWarning || warnings.length > 0, true);
});
$("#btnExcelAll").onclick = () => guard(async () => {
  const language = typeof SafeSqlI18n === "undefined" ? null : SafeSqlI18n.getLanguage();
  const snapshots = S.tabs.map((tab) => ({tab, outcomes:tab.outcomes, connection:tab.conn}));
  const sheets = [], metadata = [];
  S.tabs.forEach((tab, tabIndex) => tab.outcomes.forEach((outcome, resultIndex) => {
    if (outcome.status === "ok") {
      const title = typeof SafeSqlI18n === "undefined" ? `タブ${tabIndex + 1}_結果${resultIndex + 1}` : SafeSqlI18n.translate("sheet_tab_result", {tab:tabIndex + 1, number:resultIndex + 1});
      sheets.push([title, outcome.result]); metadata.push(outcome.metadata || connectionMetadata(tab.conn));
    }
  }));
  if (!sheets.length) return;
  if (exceedsExcelRowLimit(sheets)) return setMsg("Excelに出力できる行数の合計は100万行までです", true);
  const path = await pickSavePath(); if (!path) return;
  if (S.tabs.length !== snapshots.length || snapshots.some(({tab, outcomes, connection}, i) => S.tabs[i] !== tab || !resultSnapshotValid(tab, outcomes, connection))) return setMsg(typeof SafeSqlI18n === "undefined" ? "結果または接続先が変わったためExcel出力を中止しました" : SafeSqlI18n.translate("export_changed"), true);
  const exportSheets = language === "en" ? sheets.map(([title, result]) => [title, result.warnings?.length ?
    {...result, warnings:result.warnings.map(SafeSqlI18n.translateText)} : result]) : sheets;
  await invoke("export_xlsx", { sheets:exportSheets, metadata, path, ...(language ? {language} : {}) });
  const hasWarnings = (await Promise.all(sheets.map(([, result]) => numericWarnings(result)))).some((warnings) => warnings.length);
  const clipped = await excelTextWillBeClipped(sheets);
  const resultWarning = sheets.some(([, result]) => result.truncated || result.warnings?.length);
  setMsg(clipped ? excelClippedMessage(path, resultWarning || hasWarnings) : resultWarning ? (typeof SafeSqlI18n === "undefined" ? `Excelに出力しましたが、結果の警告を確認してください: ${path}` : SafeSqlI18n.translate("export_result_warning", {path})) : hasWarnings ? `Excelに出力しましたが、数値の精度を確認してください: ${path}` : `全タブの結果をExcelに出力しました: ${path}`, clipped || !!resultWarning || hasWarnings, true);
});
$("#btnCopy").onclick = async () => {
  const t = curTab(), o = t.outcomes[t.rtab]; if (o?.status !== "ok") return;
  const outcomes = t.outcomes, connection = t.conn, resultIndex = t.rtab;
  const lines = [o.result.columns.join("\t")], rows = o.result.rows, chunkSize = 256;
  if (rows.length > chunkSize) setMsg("コピー用データを作成中…");
  for (let start = 0; start < rows.length; start += chunkSize) {
    const end = Math.min(start + chunkSize, rows.length);
    for (let i = start; i < end; i++) lines.push(rows[i].map((v) => (v.t === "Null" ? "" : v.t === "Bytes" ? `<BINARY ${v.v}>` : v.t === "Float" && v.v === null ? "取得不可" : v.v)).join("\t"));
    if (end < rows.length) await new Promise((resolve) => setTimeout(resolve, 0));
  }
  const tsv = lines.join("\n");
  if (typeof resultSnapshotValid === "function" && (!resultSnapshotValid(t, outcomes, connection) || t.outcomes[resultIndex] !== o)) return setMsg(typeof SafeSqlI18n === "undefined" ? "結果または接続先が変わったためコピーを中止しました" : SafeSqlI18n.translate("copy_changed"), true);
  if ((await clip(tsv)) === false) return;
  const warnings = await numericWarnings(o.result);
  const resultWarning = !!o.result.truncated || !!o.result.warnings?.length;
  setMsg(resultWarning ? (typeof SafeSqlI18n === "undefined" ? "結果をコピーしましたが、結果の警告を確認してください" : SafeSqlI18n.translate("copy_result_warning")) : warnings.length ? "結果をコピーしましたが、数値の精度を確認してください" : "結果をコピーしました（TSV）", resultWarning || warnings.length > 0);
};

// ---------------- エディタ（ハイライト・行番号・補完） ----------------
const KW = new Set("select from where and or not in is null like between join left right inner outer full cross on as group by order having limit offset top distinct union all insert into values update set delete create alter drop table view index begin commit rollback case when then else end exists asc desc with primary key using returning over partition natural true false default unique references constraint truncate any some cast".split(" "));
const TOK = /(--[^\n]*|\/\*[\s\S]*?(?:\*\/|$))|('(?:[^']|'')*'?)|(\b\d+(?:\.\d+)?\b)|([A-Za-z_][\w$]*)/g;
const TOK_POSTGRES = /(--[^\n]*|\/\*[\s\S]*?(?:\*\/|$))|((?<![\p{L}\p{N}_$])[Ee]'(?:\\[\s\S]|''|[^'\\])*'?|'(?:[^']|'')*'?)|(\b\d+(?:\.\d+)?\b)|([A-Za-z_][\w$]*)/gu;
function highlight(src, postgres = false) {
  const tokens = postgres ? TOK_POSTGRES : TOK;
  let out = "", last = 0, m; tokens.lastIndex = 0;
  while ((m = tokens.exec(src))) {
    out += esc(src.slice(last, m.index));
    out += m[1] ? `<span class="t-com">${esc(m[0])}</span>` : m[2] ? `<span class="t-str">${esc(m[0])}</span>` : m[3] ? `<span class="t-num">${esc(m[0])}</span>` : KW.has(m[4].toLowerCase()) ? `<span class="t-kw">${esc(m[0])}</span>` : esc(m[0]);
    last = tokens.lastIndex;
  }
  return out + esc(src.slice(last)) + "\n";
}
function paintEditor() {
  $("#hl").innerHTML = highlight(editor.value, isPostgresTab());
  const n = editor.value.split("\n").length; $("#gutter").textContent = Array.from({ length: n }, (_, i) => i + 1).join("\n");
  syncScroll(); updatePos(); updateParamBadge(); if (S.tabs.length) renderChrome();
}
function syncScroll() { const h = $("#hl"); h.scrollTop = editor.scrollTop; h.scrollLeft = editor.scrollLeft; $("#gutter").scrollTop = editor.scrollTop; }
function updatePos() { const b = editor.value.slice(0, editor.selectionStart).split("\n"); $("#stPos").textContent = `Ln ${b.length}, Col ${b.at(-1).length + 1}`; }
editor.addEventListener("scroll", syncScroll);
["keyup", "click"].forEach((ev) => editor.addEventListener(ev, updatePos));
// ---- SQL整形（簡易版。本実装は Rust 側で行う想定。HANDOFF参照） ----
const MAJOR = new Set(["select", "from", "where", "having", "limit", "offset", "values", "set", "returning", "update", "with", "group by", "order by", "union", "union all", "insert into", "delete from"]);
const SP_PAREN = new Set(["in", "and", "or", "on", "values", "as", "from", "join", "where", "select", "not", "exists", "using", "over", "by", "then", "else", "when", "case", "set", "having", "limit", "into", "union", "all", "any", "some", "like", "between", "is", "distinct", "returning", "update", "table", "end", "group by", "order by", "union all", "insert into", "delete from"]);
function formatSql(src) {
  const re = /(\s+)|(--[^\n]*|\/\*[\s\S]*?(?:\*\/|$))|('(?:[^']|'')*'?)|("(?:[^"]|"")*"?|`[^`]*`?|\[[^\]\n]*\]?)|(::|<>|<=|>=|!=|\|\||:[A-Za-z_]\w*)|(\d+(?:\.\d+)?)|([A-Za-z_\u0080-￿][\w$\u0080-￿]*)|([\s\S])/g;
  const toks = []; let m, nlb = false;
  while ((m = re.exec(src))) {
    if (m[1]) { if (m[1].includes("\n")) nlb = true; continue; }
    const t = m[2] ? "com" : m[7] ? "word" : m[8] ? "p" : "lit";
    toks.push({ t, v: m[0], l: m[0].toLowerCase(), nl: nlb }); nlb = false;
  }
  const P2 = { group: "by", order: "by", partition: "by", insert: "into", delete: "from" }, JM = new Set(["natural", "left", "right", "inner", "outer", "full", "cross"]), mg = [];
  for (let i = 0; i < toks.length; i++) {
    const k = toks[i];
    if (k.t === "word") {
      if (P2[k.l] && toks[i + 1]?.l === P2[k.l]) { mg.push({ ...k, v: k.v + " " + toks[i + 1].v, l: k.l + " " + P2[k.l], phrase: true }); i++; continue; }
      if (k.l === "union") { if (toks[i + 1]?.l === "all") { mg.push({ ...k, v: k.v + " " + toks[i + 1].v, l: "union all", phrase: true }); i++; } else mg.push(k); continue; }
      if (JM.has(k.l) || k.l === "join") {
        let j = i; const parts = []; while (JM.has(toks[j]?.l)) { parts.push(toks[j].v); j++; }
        if (toks[j]?.l === "join") { parts.push(toks[j].v); mg.push({ ...k, v: parts.join(" "), l: "join", phrase: true }); i = j; continue; }
      }
    }
    mg.push(k);
  }
  const multiline = new Set(), selects = []; let depth = 0, cases = 0;
  for (let i = 0; i < mg.length; i++) {
    const k = mg[i]; if (k.t === "com") continue;
    if (k.t === "word") {
      if (k.l === "case") cases++;
      else if (k.l === "end") cases = Math.max(0, cases - 1);
      else if (k.l === "select") selects.push({ i, depth, cases });
      else if (["from", "where", "group by", "having", "order by", "limit", "offset", "union", "union all", "into"].includes(k.l) && selects.at(-1)?.depth === depth && selects.at(-1)?.cases === cases) selects.pop();
    }
    if (k.v === "(") depth++;
    else if (k.v === ")") { depth = Math.max(0, depth - 1); while (selects.at(-1)?.depth > depth) selects.pop(); }
    else if (k.v === ";") selects.length = 0;
    else if (k.v === "," && selects.at(-1)?.depth === depth && selects.at(-1)?.cases === cases) multiline.add(selects.at(-1).i);
  }
  let out = "", atStart = true, base = 0, clause = "", inl = 0, caseN = 0, listStart = false, expectNum = false, between = false, pendNl = false, stmtEnd = false, prev = null;
  let lvl = 0; const stack = [], pad = (n) => "    ".repeat(n);
  const brk = (n) => { lvl = n; out = out.replace(/[ \t]+$/, ""); if (!atStart && out) out += "\n"; out += pad(n); atStart = true; };
  const put = (x, noSp) => { if (!atStart && !noSp) out += " "; out += x; atStart = false; };
  for (let i = 0; i < mg.length; i++) {
    const k = mg[i], l = k.l, w = k.t === "word";
    if (stmtEnd) { out += "\n"; atStart = false; brk(0); stmtEnd = false; }
    if (k.t === "com") {
      if (k.nl && !atStart) brk(base + (clause ? 1 : 0)); put(k.v);
      if (k.v.startsWith("--")) pendNl = true; prev = k; continue;
    }
    if (pendNl) { brk(base + (clause ? 1 : 0)); pendNl = false; }
    const text = w && (KW.has(l) || k.phrase) ? k.v.toUpperCase() : k.v;
    if (listStart && inl === 0) {
      if (w && (l === "distinct" || l === "all")) { put(text); prev = k; continue; }
      if (w && l === "top") { put(text); expectNum = true; prev = k; continue; }
      if (expectNum && k.t === "lit") { expectNum = false; put(text); prev = k; continue; }
      expectNum = false; brk(base + 1); listStart = false;
    }
    const noSp = k.v === "," || k.v === ")" || k.v === ";" || k.v === "." || k.v === "::" || prev?.v === "(" || prev?.v === "." || prev?.v === "::" ||
      (k.v === "(" && prev && prev.t === "word" && !SP_PAREN.has(prev.l) && !(clause === "insert into" && inl === 0)) || (k.v === "(" && prev?.t === "lit" && /^["`\[]/.test(prev.v));
    if (inl === 0 && w && MAJOR.has(l)) { brk(base); put(text, true); clause = l; if (l === "select") listStart = multiline.has(i); if (l === "set") listStart = true; prev = k; continue; }
    if (inl === 0 && w && l === "join") { brk(base); put(text, true); clause = "from"; prev = k; continue; }
    if (w && l === "between") between = true;
    if (inl === 0 && w && (l === "and" || l === "or") && ["where", "having", "from"].includes(clause)) { if (l === "and" && between) between = false; else brk(base + 1); }
    if (w && l === "case") { caseN++; inl++; }
    if (w && l === "end" && caseN > 0) { caseN--; inl = Math.max(0, inl - 1); }
    if (k.v === ";") { put(";", true); stmtEnd = true; base = 0; clause = ""; inl = 0; caseN = 0; listStart = false; stack.length = 0; prev = k; continue; }
    if (k.v === ",") { put(",", true); if (inl === 0 && (clause === "select" || clause === "set")) brk(base + 1); prev = k; continue; }
    if (k.v === "(") {
      const nx = mg[i + 1];
      if (inl === 0 && nx && nx.t === "word" && (nx.l === "select" || nx.l === "with")) { put("(", noSp); stack.push({ sub: true, base, clause, lvl }); base = lvl + 1; clause = ""; }
      else { put("(", noSp); stack.push({ sub: false }); inl++; }
      prev = k; continue;
    }
    if (k.v === ")") {
      const c = stack.pop();
      if (c?.sub) { base = c.base; clause = c.clause; brk(c.lvl); put(")", true); } else { inl = Math.max(0, inl - 1); put(")", true); }
      prev = k; continue;
    }
    put(text, noSp); prev = k;
  }
  return out.replace(/[ \t]+$/gm, "").trim();
}
// textarea の置換（Undo履歴を保つため execCommand を使う）
function replaceRange(a, b, text, selA, selB) {
  if (editor.readOnly) { setMsg("読み取り専用です。編集するには別名で保存してください", true); return; }
  editor.focus(); editor.setSelectionRange(a, b);
  if (!document.execCommand("insertText", false, text)) editor.setRangeText(text, a, b, "end");
  editor.setSelectionRange(selA ?? a + text.length, selB ?? selA ?? a + text.length); paintEditor(); hideSuggest();
}
async function formatAction() {
  if (editor.readOnly) return setMsg("読み取り専用です。編集するには別名で保存してください", true);
  const a = editor.selectionStart, b = editor.selectionEnd;
  const original = editor.value, tab = curTab();
  const sql = a !== b ? original.slice(a, b) : original;
  await guard(async () => {
    const result = T ? await invoke("format_sql", { sql }) : formatSql(sql);
    if (editor.value !== original || curTab() !== tab) { setMsg("編集中のため整形結果を適用しませんでした", true); return; }
    if (a !== b) { replaceRange(a, b, result, a, a + result.length); setMsg("選択範囲を整形しました"); }
    else { replaceRange(0, original.length, result, 0, 0); setMsg("SQLを整形しました"); }
  });
}
// 行コメント（-- ）の切替。選択行すべてがコメントなら解除、そうでなければ付与。
function toggleLineComment() {
  if (editor.readOnly) return setMsg("読み取り専用です。編集するには別名で保存してください", true);
  const v = editor.value, s0 = editor.selectionStart, e0 = editor.selectionEnd;
  const ls = s0 === 0 ? 0 : v.lastIndexOf("\n", s0 - 1) + 1, eEff = e0 > s0 && v[e0 - 1] === "\n" ? e0 - 1 : e0;
  let le = v.indexOf("\n", eEff); if (le < 0) le = v.length;
  const lines = v.slice(ls, le).split("\n"), target = lines.filter((l) => l.trim()), all = target.length && target.every((l) => /^\s*--/.test(l));
  const ind = Math.min(...target.map((l) => l.match(/^\s*/)[0].length), 1e9);
  const outL = lines.map((l) => (!l.trim() ? l : all ? l.replace(/^(\s*)-- ?/, "$1") : l.slice(0, ind) + "-- " + l.slice(ind))).join("\n");
  replaceRange(ls, le, outL, ls, ls + outL.length); setMsg(all ? "コメントを解除しました" : "コメントにしました");
}
// ブロックコメント（/* */）の切替。範囲選択が必要。
function toggleBlockComment() {
  if (editor.readOnly) return setMsg("読み取り専用です。編集するには別名で保存してください", true);
  const a = editor.selectionStart, b = editor.selectionEnd; if (a === b) return setMsg("ブロックコメントにする範囲を選択してください", true);
  const t = editor.value.slice(a, b), wrapped = /^\s*\/\*[\s\S]*\*\/\s*$/.test(t);
  const r = wrapped ? t.replace(/^(\s*)\/\* ?/, "$1").replace(/ ?\*\/(\s*)$/, "$1") : `/* ${t} */`; replaceRange(a, b, r, a, a + r.length);
}
function insertAtCursor(text) {
  if (editor.readOnly) return setMsg("読み取り専用です。編集するには別名で保存してください", true);
  const { selectionStart: s, selectionEnd: e, value: v } = editor;
  editor.value = v.slice(0, s) + text + v.slice(e); editor.focus(); editor.selectionStart = editor.selectionEnd = s + text.length; paintEditor();
}

const sug = $("#suggest"); let cands = [], sel = 0, busyN = 0;
const meas = Object.assign(document.createElement("span"), { textContent: "0".repeat(100) });
meas.style.cssText = "position:absolute;visibility:hidden;white-space:pre;font:13px/20px var(--mono)"; document.body.appendChild(meas);
const wordBefore = () => (/[A-Za-z0-9_$\u0080-\uFFFF.]*$/.exec(editor.value.slice(0, editor.selectionStart)) || [""])[0];
const completionCursor = () => Array.from(editor.value.slice(0, editor.selectionStart)).length;
async function showSuggest(force) {
  if (editor.readOnly) return hideSuggest();
  const tab = curTab(), cid = tab.conn; if (!cid || !S.open.has(cid)) return hideSuggest();
  if (!force && wordBefore().length < 1) return hideSuggest();
  const my = ++busyN, sql = editor.value, cursor = completionCursor();
  let sch;
  try { sch = await schemaForCompletion(cid); }
  catch { if (my === busyN) { hideSuggest(); setMsg("補完用のスキーマを更新できませんでした", true); } return; }
  if (my !== busyN || !sch || curTab() !== tab || editor.value !== sql || completionCursor() !== cursor) return;
  let r;
  try { r = await invoke("complete_sql", { sql, cursor, schema: sch }); }
  catch {
    if (my === busyN && curTab() === tab && editor.value === sql && completionCursor() === cursor) {
      hideSuggest(); setMsg("補完候補を取得できませんでした", true);
    }
    return;
  }
  if (my !== busyN || curTab() !== tab || editor.value !== sql || completionCursor() !== cursor) return;
  if (!r.length) return hideSuggest();
  cands = r; sel = 0; sug.innerHTML = "";
  r.forEach((c, i) => { const li = document.createElement("li"); const type = { keyword: "キーワード", table: "テーブル", column: "列" }[c.kind] || ""; li.innerHTML = `<span>${esc(c.label)}</span><small>${esc(typeof SafeSqlI18n === "undefined" ? type : SafeSqlI18n.translateText(type))}</small>`; li.onmousedown = (e) => { e.preventDefault(); accept(i); }; sug.appendChild(li); });
  paintSel();
  const cw = meas.getBoundingClientRect().width / 100, ln = editor.value.slice(0, editor.selectionStart).split("\n"), code = $(".code");
  sug.style.top = Math.min(12 + ln.length * 20 - editor.scrollTop + 2, code.clientHeight - 30) + "px";
  sug.style.left = Math.min(14 + ln.at(-1).length * cw - editor.scrollLeft, code.clientWidth - 250) + "px"; sug.classList.remove("hidden");
}
function hideSuggest() { busyN++; sug.classList.add("hidden"); cands = []; }
function paintSel() { [...sug.children].forEach((li, i) => li.classList.toggle("sel", i === sel)); sug.children[sel]?.scrollIntoView({ block: "nearest" }); }
function accept(i) {
  if (editor.readOnly) return hideSuggest();
  const c = cands[i]; if (!c) return; const w = wordBefore(), len = w.length - (w.lastIndexOf(".") + 1), s = editor.selectionStart;
  editor.value = editor.value.slice(0, s - len) + c.label + editor.value.slice(s); editor.selectionStart = editor.selectionEnd = s - len + c.label.length; hideSuggest(); paintEditor();
}
editor.addEventListener("input", () => { saveEditor(); queueWorkspaceSave(); paintEditor(); showSuggest(false); });
editor.addEventListener("blur", () => setTimeout(() => { if (document.activeElement !== editor) hideSuggest(); }, 120));
editor.addEventListener("keydown", (e) => {
  if (!sug.classList.contains("hidden")) {
    if (e.key === "ArrowDown") { e.preventDefault(); sel = (sel + 1) % cands.length; return paintSel(); }
    if (e.key === "ArrowUp") { e.preventDefault(); sel = (sel - 1 + cands.length) % cands.length; return paintSel(); }
    if (e.key === "Enter" || e.key === "Tab") { e.preventDefault(); return accept(sel); }
    if (e.key === "Escape") return hideSuggest();
  }
  const modifier = globalThis.VeqSqlPlatform?.modifier(e) ?? e.ctrlKey;
  if (globalThis.VeqSqlPlatform?.complete(e) ?? (e.ctrlKey && e.code === "Space")) { e.preventDefault(); return showSuggest(true); }
  if (e.key === "F5") { e.preventDefault(); if (!e.ctrlKey && !e.shiftKey && !e.altKey && !e.metaKey) return run("all"); return; }
  if (modifier && e.key === "Enter") { e.preventDefault(); return run("sel"); }
  if (modifier && e.shiftKey && e.key.toLowerCase() === "f") { e.preventDefault(); return formatAction(); }
  if (modifier && e.code === "Slash") { e.preventDefault(); return e.shiftKey ? toggleBlockComment() : toggleLineComment(); }
  if (e.key === "Tab") { e.preventDefault(); insertAtCursor("    "); }
});
async function cutSelectionSafely() {
  const tab = curTab(), text = editor.value, start = editor.selectionStart, end = editor.selectionEnd;
  if (start === end || (await clip(text.slice(start, end))) === false) return;
  if (curTab() !== tab || editor.value !== text || editor.selectionStart !== start || editor.selectionEnd !== end) {
    setMsg("コピー後に編集内容または選択が変わったため切り取りを中止しました", true); return;
  }
  replaceRange(start, end, "");
}
editor.addEventListener("contextmenu", (e) => {
  e.preventDefault(); const hasSel = editor.selectionStart !== editor.selectionEnd, t = curTab(), cur = () => editor.value.slice(editor.selectionStart, editor.selectionEnd);
  showMenu(e.clientX, e.clientY, [
    ...(hasSel ? [{ label: "選択範囲のSQLだけを実行", kbd: "Ctrl+Enter", disabled: !t.conn, fn: () => run("sel") }] : []),
    { label: "カーソル位置の1文だけを実行", kbd: hasSel ? "" : "Ctrl+Enter", disabled: !t.conn, fn: () => run("stmt") },
    { label: "実行計画を表示", disabled: !t.conn, fn: () => run("explain") },
    { label: "すべて実行", kbd: "F5", disabled: !t.conn, fn: () => run("all") },
    "-",
    { label: hasSel ? "選択範囲を整形" : "SQLを整形", kbd: "Ctrl+Shift+F", fn: formatAction },
    { label: "行コメントの切替  --", kbd: "Ctrl+/", fn: toggleLineComment },
    { label: "ブロックコメントの切替  /* */", kbd: "Ctrl+Shift+/", disabled: !hasSel, fn: toggleBlockComment },
    "-",
    { label: "切り取り", kbd: "Ctrl+X", disabled: !hasSel, fn: cutSelectionSafely },
    { label: "コピー", kbd: "Ctrl+C", disabled: !hasSel, fn: () => clip(cur()) },
    { label: "貼り付け", kbd: "Ctrl+V", fn: async () => { try { insertAtCursor(await navigator.clipboard.readText()); } catch { setMsg(globalThis.VeqSqlPlatform?.mac ? "貼り付けはCmd+Vを使ってください" : "貼り付けはCtrl+Vを使ってください", true); } } },
    { label: "すべて選択", kbd: "Ctrl+A", fn: () => { editor.focus(); editor.select(); } },
  ]);
});
$("#btnRun").onclick = () => run("all");
$("#btnRunCurrent").onclick = () => run("sel");
$("#btnFormat").onclick = formatAction;

addEventListener("keydown", (e) => {
  const modifier = globalThis.VeqSqlPlatform?.modifier(e) ?? (e.ctrlKey && !e.altKey && !e.metaKey);
  if (modifier && e.key.toLowerCase() === "o") { e.preventDefault(); if (!document.querySelector("dialog[open]")) chooseAndOpenFiles(); return; }
  if (modifier && e.key.toLowerCase() === "s") { e.preventDefault(); if (!document.querySelector("dialog[open]")) saveTabFile(curTab(), e.shiftKey); return; }
  if (e.key === "F5" && !e.defaultPrevented) {
    // WebViewの再読み込みで未保存のタブや接続状態を失わない。
    e.preventDefault();
    if (!e.ctrlKey && !e.shiftKey && !e.altKey && !e.metaKey && !document.querySelector("dialog[open]")) run("all");
    return;
  }
  if (modifier && e.key === "t" && !document.querySelector("dialog[open]")) { e.preventDefault(); newTab("", "", S.activeConn); }
});

// ---------------- 接続ダイアログ ----------------
const dlg = $("#connDlg"), form = $("#connForm");
let connDialogEpoch = 0, connFormRevision = 0, savingConnection = false;
function connectionAttributes(input) {
  const attrs = new Map(); let i = 0;
  while (i < input.length) {
    while (i < input.length && /[;\s]/.test(input[i])) i++;
    if (i === input.length) break;
    const start = i; while (i < input.length && input[i] !== "=" && input[i] !== ";") i++;
    if (input[i] !== "=") return null;
    const key = input.slice(start, i).trim().toLowerCase(); i++;
    if (!key || attrs.has(key)) return null;
    while (i < input.length && /\s/.test(input[i])) i++;
    let value = "";
    if (input[i] === "{") {
      i++; let closed = false;
      while (i < input.length) { if (input[i] === "}") { if (input[i + 1] === "}") { value += "}"; i += 2; continue; } i++; closed = true; break; } value += input[i++]; }
      if (!closed) return null;
      while (i < input.length && input[i] !== ";") { if (!/\s/.test(input[i])) return null; i++; }
    } else { const begin = i; while (i < input.length && input[i] !== ";") i++; value = input.slice(begin, i).trim(); }
    attrs.set(key, value);
  }
  return attrs;
}
function odbcValue(value) { return `{${String(value).replace(/}/g, "}}")}}`; }
function connectionValidation(message) { const error = new Error(message); error.validation = true; throw error; }
function syncKind() {
  if (typeof VeqSqlTls !== "undefined") VeqSqlTls.refreshForm(form);
  const k = form.kind.value;
  $(".net").classList.toggle("hidden", ["sqlite", "odbc", "access", "oracle"].includes(k)); $(".f-db").classList.toggle("hidden", ["sqlite", "odbc", "access", "oracle"].includes(k));
  $(".f-file").classList.toggle("hidden", k !== "sqlite"); $(".f-odbc").classList.toggle("hidden", k !== "odbc"); $(".auth").classList.toggle("hidden", k === "sqlite");
  $(".f-access").classList.toggle("hidden", k !== "access"); $(".f-oracle").classList.toggle("hidden", k !== "oracle");
  $(".oracle-direct").classList.toggle("hidden", form.oracle_method.value !== "direct"); $(".oracle-tns").classList.toggle("hidden", form.oracle_method.value !== "tns");
  form.port.placeholder = { mysql: "3306", postgres: "5432", mssql: "1433" }[k] || "";
}
form.kind.onchange = syncKind;
if (form.ssl_mode) form.ssl_mode.onchange = syncKind;
form.oracle_method.onchange = syncKind;
async function chooseConnectionFile(kind, input) {
  if (!T) return setMsg("ファイル選択はアプリ版で利用できます", true);
  const epoch = connDialogEpoch;
  await guard(async () => { const path = await invoke("choose_connection_file", { kind }); if (path && epoch === connDialogEpoch && dlg.open) { input.value = path; connFormRevision++; $("#connTestResult").textContent = ""; } });
}
$("#chooseSqliteFile").onclick = () => chooseConnectionFile("sqlite", form.database_file);
$("#chooseAccessFile").onclick = () => chooseConnectionFile("access", form.access_file);
$("#chooseOracleFile").onclick = () => chooseConnectionFile("oracle-tns", form.oracle_tns_file);
function openDialog(c) {
  if (savingConnection) return setMsg("接続設定の保存中です", true);
  if (globalThis.VeqSqlPlatform?.mac && c?.kind === "odbc") return setMsg("この版のAccess・Oracle・ODBC接続にはWindows版が必要です", true);
  connDialogEpoch++; connFormRevision = 0; $("#connTest").disabled = false; $("#connTestResult").textContent = ""; $("#connTestResult").classList.remove("err");
  form.reset(); form.dataset.id = c?.id || "";
  if (typeof VeqSqlTls !== "undefined") VeqSqlTls.configure(form, c);
  delete form.dataset.connectAfterSave;
  const saveButton = $("#connSave"); saveButton.dataset.i18n = "save";
  saveButton.textContent = typeof SafeSqlI18n === "undefined" ? "保存" : SafeSqlI18n.translate("save");
  if (c) {
    form.name.value = c.name; form.kind.value = c.kind; form.host.value = c.host || ""; form.port.value = c.port || "";
    form.database.value = c.kind === "sqlite" ? "" : c.database; form.database_file.value = c.kind === "sqlite" ? c.database : "";
    form.user.value = c.user || ""; form.odbc_conn_str.value = c.odbc_conn_str || ""; form.read_only.checked = !!c.read_only;
    if (c.kind === "odbc") {
      const a = connectionAttributes(c.odbc_conn_str || ""), mode = a?.get("safesql_mode"), driver = a?.get("driver") || "", dbq = a?.get("dbq") || "";
      const only = (keys) => a && [...a.keys()].every((key) => keys.includes(key));
      if ((mode === "access" || !mode) && /^microsoft access driver\b/i.test(driver) && dbq && only(["driver", "dbq", "safesql_mode"])) { form.kind.value = "access"; form.access_file.value = dbq; }
      else if (mode === "oracle-tns" && only(["driver", "dbq", "safesql_mode", "safesql_tns_file"])) { form.kind.value = "oracle"; form.oracle_method.value = "tns"; form.oracle_driver.value = driver; form.oracle_alias.value = dbq; form.oracle_tns_file.value = a.get("safesql_tns_file") || ""; }
      else if (mode === "oracle-direct" && only(["driver", "dbq", "safesql_mode"])) {
        const match = /^\/\/(\[[0-9a-f:]+\]|[^:/]+):(\d+)\/([a-z0-9_.-]+)$/i.exec(dbq);
        if (match) { form.kind.value = "oracle"; form.oracle_method.value = "direct"; form.oracle_driver.value = driver; form.oracle_host.value = match[1]; form.oracle_port.value = match[2]; form.oracle_service.value = match[3]; }
      }
    }
  }
  syncKind(); dlg.showModal();
  const epoch = connDialogEpoch;
  if (T && !globalThis.VeqSqlPlatform?.mac) invoke("oracle_odbc_drivers").then((drivers) => { if (epoch !== connDialogEpoch || !dlg.open) return; const list = $("#oracleDriverList"); list.replaceChildren(...drivers.map((name) => { const option = document.createElement("option"); option.value = name; return option; })); if (!form.oracle_driver.value && drivers.length) form.oracle_driver.value = drivers[0]; }).catch(() => {});
}
function openDroppedDatabase(files) {
  if (!Array.isArray(files) || files.length !== 1) return setMsg("DBファイルは1つずつドロップしてください", true);
  const file = files[0];
  if (!file || !["access", "sqlite"].includes(file.kind) || typeof file.path !== "string" || !file.path) return;
  if (globalThis.VeqSqlPlatform?.mac && file.kind === "access") return setMsg("この版のAccess・Oracle・ODBC接続にはWindows版が必要です", true);
  if (savingConnection || document.querySelector("dialog[open]")) return setMsg("開いている画面を閉じてからドロップしてください", true);
  openDialog(null);
  form.kind.value = file.kind;
  (file.kind === "sqlite" ? form.database_file : form.access_file).value = file.path;
  form.dataset.connectAfterSave = "true";
  const saveButton = $("#connSave"); saveButton.dataset.i18n = "save_connect";
  saveButton.textContent = typeof SafeSqlI18n === "undefined" ? "保存して接続" : SafeSqlI18n.translate("save_connect");
  syncKind();
  form.name.focus();
}
async function delConn(c) {
  if (S.federatedBusy?.has(c.id)) return setMsg("SQL実行中の接続は削除できません", true);
  if (S.tabs.some((t) => t.conn === c.id && runningTabs.has(t))) return setMsg("SQL実行中の接続は削除できません", true);
  const unknown = S.txUncertain?.has(c.id);
  const message = typeof SafeSqlI18n === "undefined" ? (unknown ? `接続「${c.name}」のSQLの結果と接続状態が不明です。削除すると未コミットの変更が失われる可能性があります。削除しますか？` : S.tx.has(c.id) ? `接続「${c.name}」には未コミットの変更があります。削除すると変更は破棄されます。削除しますか？` : `接続「${c.name}」を削除しますか？`) : SafeSqlI18n.translate(unknown ? "confirm_delete_unknown" : S.tx.has(c.id) ? "confirm_delete_tx" : "confirm_delete_connection", { name: c.name });
  if (!await confirmConnectionAction(message)) return;
  if (S.federatedBusy?.has(c.id)) return setMsg("SQL実行中の接続は削除できません", true);
  if (S.tabs.some((t) => t.conn === c.id && runningTabs.has(t))) return setMsg("SQL実行中の接続は削除できません", true);
  try { await invoke("delete_connection", { id: c.id }); }
  catch (error) { S.txUncertain?.add(c.id); setMsg(`${typeof SafeSqlI18n === "undefined" ? "接続の削除を確認できません。状態を確認してください" : SafeSqlI18n.translate("delete_unknown_error")}: ${error}`, true); return; }
  S.open.delete(c.id); S.tx.delete(c.id); S.txUncertain?.delete(c.id);
  if (typeof VeqSqlTls !== "undefined") VeqSqlTls.disconnected(c.id);
  S.tabs.forEach((t) => { if (t.conn === c.id) t.conn = null; }); if (S.activeConn === c.id) S.activeConn = null;
  await refreshConns(); renderChrome();
}
$("#btnNewConn").onclick = () => openDialog(null);
$("#connCancel").onclick = () => dlg.close();
function connectionFormConfig() {
  const k = form.kind.value;
  const config = {
    id: form.dataset.id || crypto.randomUUID(), name: form.name.value.trim(), kind: ["access", "oracle"].includes(k) ? "odbc" : k, host: form.host.value.trim(), port: form.port.value ? Number(form.port.value) : null,
    database: k === "sqlite" ? form.database_file.value.trim() : form.database.value.trim(), user: form.user.value.trim(), odbc_conn_str: form.odbc_conn_str.value.trim(), read_only: form.read_only.checked,
    ...(typeof VeqSqlTls === "undefined" ? {} : VeqSqlTls.fields(form)),
  };
  if (k === "access") {
    const file = form.access_file.value.trim(); if (!/\.(accdb|mdb)$/i.test(file)) connectionValidation("Accessの .accdb または .mdb ファイルを指定してください");
    if (/[;{}]/.test(file)) connectionValidation("このAccessドライバーではファイルパスにセミコロン、波括弧、前後の空白を使用できません");
    config.host = ""; config.port = null; config.database = ""; config.odbc_conn_str = `Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=${odbcValue(file)};SAFESQL_MODE={access};`;
  } else if (k === "oracle") {
    const driver = form.oracle_driver.value.trim(); if (!/^oracle\b/i.test(driver)) connectionValidation("Oracle ODBCドライバーを指定してください");
    let dbq, extra = "";
    if (form.oracle_method.value === "tns") {
      const file = form.oracle_tns_file.value.trim(), alias = form.oracle_alias.value.trim();
      if (!/(?:^|[\\/])tnsnames\.ora$/i.test(file) || !/^[a-z0-9_.-]+$/i.test(alias)) connectionValidation("tnsnames.oraと接続名を指定してください");
      dbq = alias; extra = `SAFESQL_MODE={oracle-tns};SAFESQL_TNS_FILE=${odbcValue(file)};`;
    } else if (form.oracle_method.value === "direct") {
      const host = form.oracle_host.value.trim(), service = form.oracle_service.value.trim(), port = Number(form.oracle_port.value || 1521);
      if (!/^(?:[a-z0-9_.-]+|\[[0-9a-f:]+\])$/i.test(host) || !/^[a-z0-9_.-]+$/i.test(service) || !Number.isInteger(port) || port < 1 || port > 65535) connectionValidation("Oracleのホスト、ポート、サービス名を確認してください");
      dbq = `//${host}:${port}/${service}`; extra = "SAFESQL_MODE={oracle-direct};";
    } else connectionValidation("Oracleの接続方式を選択してください");
    config.host = ""; config.port = null; config.database = ""; config.odbc_conn_str = `Driver=${odbcValue(driver)};DBQ=${odbcValue(dbq)};${extra}`;
  }
  if (globalThis.VeqSqlPlatform?.mac && config.kind === "mssql" && !config.user.trim()) {
    connectionValidation("macOSでSQL Serverに接続するにはSQL Server認証のユーザー名を入力してください");
  }
  return config;
}
form.addEventListener("input", () => { connFormRevision++; $("#connTestResult").textContent = ""; });
form.addEventListener("change", () => { connFormRevision++; $("#connTestResult").textContent = ""; });
$("#connTest").onclick = async () => {
  const button = $("#connTest"), result = $("#connTestResult"), epoch = connDialogEpoch, revision = connFormRevision;
  if (button.disabled) return;
  if (!form.reportValidity()) return;
  if (!T) { result.textContent = typeof SafeSqlI18n === "undefined" ? "接続テストはアプリ版で利用できます" : SafeSqlI18n.translateText("接続テストはアプリ版で利用できます"); return; }
  button.disabled = true; result.classList.remove("err"); result.textContent = typeof SafeSqlI18n === "undefined" ? "接続を確認しています…" : SafeSqlI18n.translateText("接続を確認しています…");
  try {
    await invoke("test_connection", { config: connectionFormConfig(), password: form.password.value || null });
    if (epoch === connDialogEpoch && revision === connFormRevision && dlg.open) result.textContent = typeof SafeSqlI18n === "undefined" ? "接続できました" : SafeSqlI18n.translateText("接続できました");
  } catch (error) {
    if (typeof VeqSqlTls !== "undefined" && VeqSqlTls.safeDiagnostic(error)) {
      if (epoch === connDialogEpoch && revision === connFormRevision && dlg.open) {
        result.textContent = SafeSqlI18n.translateText(error);
        result.classList.add("err");
      }
      return;
    }
    if (epoch === connDialogEpoch && revision === connFormRevision && dlg.open) { const message = error?.validation ? error.message : typeof error === "string" && (error.startsWith("tnsnames.ora:") || error === "このAccessドライバーではファイルパスにセミコロン、波括弧、前後の空白を使用できません") ? error : "接続できませんでした。接続先と認証情報を確認してください"; result.textContent = typeof SafeSqlI18n === "undefined" ? message : SafeSqlI18n.translateText(message); result.classList.add("err"); }
  } finally { if (epoch === connDialogEpoch) button.disabled = false; }
};
form.onsubmit = (e) => {
  e.preventDefault();
  if (savingConnection) return;
  return guard(async () => {
    savingConnection = true;
    const saveButton = $("#connSave"); saveButton.disabled = true;
    try {
      const config = connectionFormConfig(), editing = !!form.dataset.id;
      const connectAfterSave = !editing && ["access", "sqlite"].includes(form.kind.value) && form.dataset.connectAfterSave === "true";
      await invoke("save_connection", { config, password: form.password.value || null });
      if (editing) S.tabs.forEach((tab) => { tab.outcomes.forEach((outcome) => { if (outcome.connectionId === config.id) outcome.connectionId = null; }); });
      dlg.close();
      await refreshConns();
      if (connectAfterSave) {
        await connectConn(config.id);
        S.activeConn = config.id;
        newTab("", "", config.id);
        S.exp.add(pk(config.id, []));
        await loadKids(config.id, []);
      } else setMsg("接続設定を保存しました");
    } finally { savingConnection = false; saveButton.disabled = false; }
  });
};
async function refreshConns() { S.conns = await invoke("list_connections"); renderTree(); renderChrome(); }

// ---------------- テーマ・分割バー・初期化 ----------------
function setTheme(t) {
  document.documentElement.dataset.theme = t;
  $("#btnTheme").innerHTML = t === "dark" ? ICON.sun : ICON.moon;
  try { localStorage.setItem("theme", t); } catch {}
  if (T) T.window.getCurrentWindow().setTheme(t).catch((error) => console.error("ウィンドウテーマの変更に失敗しました", error));
}
$("#btnTheme").onclick = () => setTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");
// ---- 境界のドラッグ調整（左右＝ツリー幅 / 上下＝エディタと結果）----
const store = { get: (k) => { try { return localStorage.getItem(k); } catch { return null; } }, set: (k, v) => { try { localStorage.setItem(k, v); } catch {} } };
function setLanguage(language) {
  const selected = language === "en" ? "en" : "ja";
  SafeSqlI18n.setLanguage(selected);
  document.documentElement.lang = selected;
  $("#languageSelect").value = selected;
  SafeSqlI18n.apply(document);
  store.set("language", selected);
}
$("#languageSelect").onchange = (event) => { setLanguage(event.target.value); hideMenu(); hideSuggest(); renderStatusMessage(); renderTree(); if (S.tabs.length) { renderChrome(); renderResults(); } };
if (globalThis.VeqSqlPlatform?.mac) {
  for (const option of form.kind.options) {
    if (!["access", "oracle", "odbc"].includes(option.value)) continue;
    option.disabled = true;
    option.dataset.i18n = `${option.value}_macos`;
  }
  $('[data-i18n="password_help"]').dataset.i18n = "password_help_macos";
  for (const hint of document.querySelectorAll("kbd")) hint.textContent = globalThis.VeqSqlPlatform.shortcut(hint.textContent);
}
setLanguage(store.get("language") || "ja");
renderStatusMessage();
globalThis.VeqSqlPlanAdvisor?.install(store, renderResults);
function dragResize(handle, cursor, onMove, onEnd) {
  handle.addEventListener("pointerdown", (e) => {
    e.preventDefault(); handle.setPointerCapture(e.pointerId); handle.classList.add("drag"); document.body.style.cursor = cursor; document.body.style.userSelect = "none";
    const mv = (m) => onMove(m), up = () => { handle.classList.remove("drag"); document.body.style.cursor = ""; document.body.style.userSelect = ""; handle.removeEventListener("pointermove", mv); handle.removeEventListener("pointerup", up); onEnd?.(); };
    handle.addEventListener("pointermove", mv); handle.addEventListener("pointerup", up);
  });
}
const app = $(".app"), ew = $("#editorWrap");
const setSide = (w) => app.style.setProperty("--side-w", Math.max(200, Math.min(w, 640, innerWidth - 420)) + "px");
const setEditorH = (h) => (ew.style.height = Math.max(90, Math.min(h, $(".main").clientHeight - 190)) + "px");
dragResize($("#vsplit"), "col-resize", (m) => setSide(m.clientX), () => store.set("sideW", app.style.getPropertyValue("--side-w")));
$("#vsplit").ondblclick = () => { app.style.removeProperty("--side-w"); store.set("sideW", ""); };
dragResize($("#splitter"), "row-resize", (m) => setEditorH(m.clientY - ew.getBoundingClientRect().top), () => store.set("editorH", ew.style.height));
$("#splitter").ondblclick = () => { ew.style.height = ""; store.set("editorH", ""); };
{ const w = parseInt(store.get("sideW")), h = parseInt(store.get("editorH")); if (w) setSide(w); if (h) setEditorH(h); }
setTheme(store.get("theme") || "dark");
if (T?.window?.getCurrentWindow) {
  const appWindow = T.window.getCurrentWindow(), closeDlg = $("#closeDlg");
  const sqlRunning = () => S.tabs.some((tab) => runningTabs.has(tab));
  const fileSaving = () => S.tabs.some((tab) => savingTabs.has(tab));
  const waitForSql = () => setMsg("SQL実行中は終了できません。実行が終わってから終了してください", true);
  const waitForSave = () => setMsg("ファイル保存中は終了できません。保存が終わってから終了してください", true);
  let closePending = false, closingWithTransaction = false;
  const persistAndClose = async () => {
    if (closePending) return;
    closePending = true;
    editor.readOnly = true;
    try {
      await flushWorkspace();
      if (sqlRunning()) return waitForSql();
      if (fileSaving()) return waitForSave();
      if ((S.tx.size || S.txUncertain.size) && !closingWithTransaction) {
        const unknown = S.txUncertain.size > 0;
        const title = closeDlg.querySelector("h2"), help = closeDlg.querySelector("p");
        title.textContent = SafeSqlI18n.translate(unknown ? "unknown_close_title" : "uncommitted_title");
        help.textContent = SafeSqlI18n.translate(unknown ? "unknown_close_help" : "uncommitted_help");
        if (!closeDlg.open) closeDlg.showModal(); return;
      }
      await appWindow.destroy();
    } catch (error) { setMsg(`終了できません: ${error}`, true); }
    finally { closePending = false; syncEditorReadOnly(curTab()); }
  };
  $("#closeCancel").onclick = () => { closingWithTransaction = false; closeDlg.close(); };
  $("#closeConfirm").onclick = () => { closeDlg.close(); closingWithTransaction = true; void persistAndClose(); };
  appWindow.onCloseRequested((event) => {
    event.preventDefault();
    if (sqlRunning()) return waitForSql();
    if (fileSaving()) return waitForSave();
    closingWithTransaction = false; void persistAndClose();
  }).catch((error) => setMsg(`終了時の確認を設定できません: ${error}`, true));
}
S.tabs.push({ id: ++S.seq, title: "クエリ1", sql: "-- 支払済みの注文（パラメータ :status と :min_total を使用）\nselect c.id, c.name, o.total from customers c join orders o on o.customer_id = c.id where o.status = :status and o.total >= :min_total order by o.total desc limit 50;\n\n/* 商品一覧 */\nselect id, name, price from products where active = 1;", conn: null, outcomes: [], rtab: 0 });
Object.assign(curTab(), { savedText: curTab().sql, encoding: "utf8", bom: false, eol: "cr_lf" });
loadEditor(); renderResults();
async function initializeWorkspace() {
  if (!T) return;
  editor.readOnly = true;
  const mainApp = document.querySelector(".app"); if (mainApp) mainApp.inert = true;
  try {
    const raw = await invoke("load_workspace");
    if (raw) {
      const stored = JSON.parse(raw);
      if (stored.version !== 1 || !Array.isArray(stored.open) || !Array.isArray(stored.closed)) throw Error("タブ保存先を利用できません");
      const valid = (tab) => tab && typeof tab.sql === "string" && typeof tab.title === "string";
      if (!stored.open.every(valid) || !stored.closed.every(valid)) throw Error("タブ保存先を利用できません");
      closedWorkspaceTabs = stored.closed;
      if (stored.open.length) {
        S.tabs = stored.open.map((tab) => ({ ...tab, file: null, outcomes: [], rtab: 0 }));
        S.seq = Math.max(Number(stored.seq) || 0, ...S.tabs.map((tab) => Number(tab.id) || 0));
        S.cur = Math.min(Math.max(Number(stored.cur) || 0, 0), S.tabs.length - 1);
      }
      loadEditor(); renderChrome(); renderResults();
    }
    workspaceAvailable = true;
    await flushWorkspace();
  } catch (error) { workspaceAvailable = false; setMsg(`タブの復元・保存に失敗しました: ${error}`, true); }
  finally { if (mainApp) mainApp.inert = false; syncEditorReadOnly(curTab()); }
}
function applyReleaseRestrictions(enabled) {
  if (!enabled) return;
  const comparison = $("#autoCompare"); comparison.disabled = false;
  const comparisonLabel = $("#autoCompareLabel"); comparisonLabel.dataset.i18n = "auto_compare";
  comparisonLabel.textContent = typeof SafeSqlI18n === "undefined" ? "比較実行" : SafeSqlI18n.translate("auto_compare");
  $("#federatedMode").disabled = false;
  const label = $("#federatedLabel"); label.dataset.i18n = "federated_mode";
  label.textContent = typeof SafeSqlI18n === "undefined" ? "複数DB結合" : SafeSqlI18n.translate("federated_mode");
  for (const [value, key, fallback] of [["odbc", "odbc_unavailable", "ODBC詳細設定（今回の版では利用不可）"]]) {
    const option = form.kind.querySelector(`option[value="${value}"]`); if (!option) continue;
    if (globalThis.VeqSqlPlatform?.mac) continue;
    option.disabled = true; option.dataset.i18n = key; option.textContent = typeof SafeSqlI18n === "undefined" ? fallback : SafeSqlI18n.translate(key);
  }
}
if (T) invoke("release_restrictions_enabled").then(applyReleaseRestrictions).catch(() => {});
setupResultApply();
const workspaceReady = initializeWorkspace();
refreshConns();
if (T?.event?.listen) {
  T.event.listen("selected-text-files", ({ payload }) => {
    document.body.classList.remove("sql-drop-ready");
    if (!payload.length) return setMsg("読み込める .sql または .txt ファイルがありません", true);
    void guard(async () => { await workspaceReady; await openSelectedFiles(payload); });
  }).catch((error) => setMsg(`ファイルのドロップを設定できません: ${error}`, true));
  T.event.listen("selected-database-files", ({ payload }) => {
    document.body.classList.remove("sql-drop-ready");
    void guard(async () => { await workspaceReady; openDroppedDatabase(payload); });
  }).catch((error) => setMsg(`ファイルのドロップを設定できません: ${error}`, true));
  T.event.listen("sql-file-drag", ({ payload }) => {
    document.body.classList.toggle("sql-drop-ready", payload);
  }).catch(() => {});
}
