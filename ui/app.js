"use strict";
// VeqSQL UI。Tauri 上では window.__TAURI__ 経由でコアを呼び、
// ブラウザ単体で開いた場合は下の mock で動かして外観を確認できる。
const T = window.__TAURI__;
const $ = (s) => document.querySelector(s);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
function errorMessageHtml(message) {
  const text = typeof VeqSqlI18n === "undefined" ? message : VeqSqlI18n.translateText(message);
  const prefixes = ["SQLエラー: SQLの実行に失敗しました: ", "SQLエラー: SQL Serverの操作に失敗しました: ",
    "SQLエラー: 数値の読み取りに失敗しました: ", "SQLエラー: バイナリの読み取りに失敗しました: ", "SQLエラー: 値の読み取りに失敗しました: ",
    "SQLエラー: 保存した結果のSQLite操作に失敗しました: "];
  const prefix = typeof message === "string" ? prefixes.find(value => message.startsWith(value)) : undefined;
  if (typeof VeqSqlI18n !== "undefined" && VeqSqlI18n.getLanguage() === "ar" && prefix) {
    const detail = message.slice(prefix.length);
    const index = detail ? text.lastIndexOf(detail) : -1;
    if (index >= 0) return `${esc(text.slice(0, index))}<bdi dir="auto">${esc(detail)}</bdi>${esc(text.slice(index + detail.length))}`;
  }
  return esc(text);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------------- アイコン ----------------
const sv = (p, sz = 15) => `<svg viewBox="0 0 16 16" width="${sz}" height="${sz}" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">${p}</svg>`;
const ICON = {
  chev: sv('<path d="m6 3 5 5-5 5"/>', 10),
  refresh: sv('<path d="M13 3v4H9M3 13V9h4M4 5a4.7 4.7 0 0 1 7.4-1L13 7M3 9l1.6 3a4.7 4.7 0 0 0 7.4-1"/>', 13),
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
    case "run_sql": {
      const outcomes = mockRun(a.id, a.sql);
      const wrote = outcomes.some((outcome) => outcome.status === "ok" && /^\s*(?:--[^\n]*\n\s*)*(?:insert|update|delete|merge|replace)\b/i.test(outcome.statement));
      return { outcomes, in_transaction: S.tx.has(a.id) || wrote };
    }
    case "explain_sql": return { outcomes: mockRun(a.id, a.sql), in_transaction: S.tx.has(a.id) };
    case "resolve_federated_sources": return [];
    case "run_federated_sql": throw new Error("複数DB結合はアプリ版で利用できます");
    case "run_comparison_selects": return { outcomes: mockRun(a.id, a.statements.join(";")), in_transaction: S.tx.has(a.id) };
    case "compare_evidence": {
      const index = (r) => { const m = new Map(); r.rows.forEach((row, i) => { const k = JSON.stringify(a.keys.map((j) => row[j])); if (m.has(k)) throw new Error("比較キーが重複しています"); m.set(k, i); }); return m; };
      const before = index(a.before), after = index(a.after);
      const rows = (r, other, idx) => r.rows.map((row) => { const i = idx.get(JSON.stringify(a.keys.map((j) => row[j]))); return { counterpart: i ?? null, changed: i == null ? row.map(() => true) : row.map((v, j) => JSON.stringify(v) !== JSON.stringify(other.rows[i][j])) }; });
      return { before: rows(a.before, a.after, after), after: rows(a.after, a.before, before) };
    }
    case "export_xlsx": case "export_evidence": case "export_evidence_document": return;
  }
}
const pendingBackgroundMetadata = new Map();
const rawInvoke = T ? T.core.invoke : mockInvoke;
const invoke = (command, args) => {
  const request = rawInvoke(command, args);
  if (!["get_schema", "list_children"].includes(command) || !args?.id) return request;
  let pending = pendingBackgroundMetadata.get(args.id);
  if (!pending) pendingBackgroundMetadata.set(args.id, pending = new Set());
  pending.add(request);
  const cleanup = () => { pending.delete(request); if (!pending.size && pendingBackgroundMetadata.get(args.id) === pending) pendingBackgroundMetadata.delete(args.id); };
  request.then(cleanup, cleanup);
  return request;
};
const pickSavePath = async () => (T ? T.dialog.save({ filters: [{ name: "Excel", extensions: ["xlsx"] }], defaultPath: "result.xlsx" }) : "result.xlsx");

// ---------------- 状態 ----------------
const S = { conns: [], open: new Set(), busy: new Set(), tx: new Set(), txUncertain: new Set(), exp: new Set(), kids: new Map(), treeLimits: new Map(), sel: "", activeConn: null, schemas: {}, tabs: [], cur: 0, seq: 0 };
let connectionFolders = [], connectionFolderAssignments = Object.create(null), connectionOrder = [];
const MACRO_HISTORY_ID = "__veqsql_macro_history";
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
const SAVED_RESULTS_ID = "__veqsql_saved_results";
const SAVED_RESULTS_TABLES = ["db:main", "folder:tables"];
const pk = (cid, path) => cid + "/" + path.map(encodeURIComponent).join("/");
let msgTimer, statusMessage = "準備完了", statusFromApp = true, statusKey = null;
function renderStatusMessage() {
  $("#stMsg").textContent = typeof VeqSqlI18n === "undefined" ? statusMessage :
    statusKey ? VeqSqlI18n.translate(statusKey.key, statusKey.values) + (statusKey.raw === undefined ? "" : `: ${statusKey.raw}`) + (statusKey.detail === undefined ? "" : ` ${VeqSqlI18n.translateText(statusKey.detail)}`) : statusFromApp ? VeqSqlI18n.translateStatus(statusMessage) : VeqSqlI18n.translateText(statusMessage);
}
function setMsg(t, err, fromApp = !err, key = null) {
  statusMessage = t; statusFromApp = fromApp; statusKey = key; renderStatusMessage();
  $("#stMsg").classList.toggle("err", !!err);
  clearTimeout(msgTimer);
  if (!err) msgTimer = setTimeout(() => { statusMessage = ""; statusKey = null; renderStatusMessage(); }, 6000);
}
const guard = async (fn) => { try { return await fn(); } catch (e) { setMsg(String(e), true); } };

// ---------------- ツリー ----------------
const connectionTreeRefreshes = new Map();
function connectionMetadataIdle(cid) {
  return S.open.has(cid) && !S.busy.has(cid) && !S.txUncertain?.has(cid) && !S.federatedBusy?.has(cid)
    && !runningTransactions.has(cid) && !S.tabs.some(tab => tab.conn === cid && runningTabs.has(tab));
}
async function refreshConnectionTree(cid) {
  if (connectionTreeRefreshes.has(cid) || !connectionMetadataIdle(cid)) return;
  const root = pk(cid, []);
  const revision = schemaRevision.get(cid) || 0;
  const current = () => connectionMetadataIdle(cid) && (schemaRevision.get(cid) || 0) === revision;
  const reload = async () => {
    await Promise.allSettled([...(pendingBackgroundMetadata.get(cid) || [])]);
    const refreshed = new Map(), paths = [[]];
    for (const path of paths) {
      if (!current()) return;
      const key = pk(cid, path);
      const nodes = await invoke("list_children", {id:cid, path});
      refreshed.set(key, nodes);
      if (!S.exp.has(key)) continue;
      for (const node of nodes) {
        const child = [...path, node.key];
        if (node.expandable && S.exp.has(pk(cid, child))) paths.push(child);
      }
    }
    if (!current()) return;
    for (const key of S.kids.keys()) if (key.startsWith(root)) S.kids.delete(key);
    for (const key of S.treeLimits.keys()) if (key.startsWith(root) && !refreshed.has(key)) S.treeLimits.delete(key);
    for (const [key, nodes] of refreshed) S.kids.set(key, nodes);
    invalidateSchema(cid);
    setMsg(identifierDialect(cid) === "access" ? "更新しました。別の接続での変更は反映まで時間がかかる場合があります。" : "更新しました");
  };
  const promise = reload();
  connectionTreeRefreshes.set(cid, promise);
  renderTree();
  try { await promise; } finally { connectionTreeRefreshes.delete(cid); renderTree(); }
}
async function loadKids(cid, path, force) {
  const refresh = connectionTreeRefreshes.get(cid);
  if (refresh) await refresh.catch(() => {});
  const k = pk(cid, path);
  if (!force && S.kids.has(k)) return S.kids.get(k);
  if (force) S.treeLimits.delete(k);
  S.kids.set(k, "loading"); renderTree();
  try { const r = await invoke("list_children", { id: cid, path }); S.kids.set(k, r); return r; }
  catch (e) { S.kids.delete(k); throw e; } finally { renderTree(); }
}
async function connectConn(cid, announce = true) {
  if (S.open.has(cid)) return;
  S.busy.add(cid); renderTree();
  if (announce) setMsg("接続中…");
  try {
    const tlsState = await invoke("connect", { id: cid });
    if (typeof VeqSqlTls !== "undefined") VeqSqlTls.connected(cid, tlsState);
    S.open.add(cid);
    if (announce) {
      const config = conn(cid);
      const warning = isBestEffortReadOnly(config) ? readOnlyProtectionNotice(config) : "";
      const connected = `${config.name} に接続しました`;
      setMsg(warning && typeof VeqSqlI18n !== "undefined"
        ? `${VeqSqlI18n.translateStatus(connected)} ${warning}`
        : warning ? `${connected}。 ${warning}` : connected);
    }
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
  if ((unknown || S.tx.has(cid)) && !await confirmConnectionAction(typeof VeqSqlI18n === "undefined" ? (unknown ? "SQLの結果と接続状態が不明です。切断すると未コミットの変更が失われる可能性があります。切断しますか？" : "未コミットの変更があります。切断すると破棄されます。切断しますか？") : VeqSqlI18n.translate(unknown ? "confirm_disconnect_unknown" : "confirm_disconnect_tx"))) return;
  if (S.federatedBusy?.has(cid)) return setMsg("SQL実行中の接続は切断できません", true);
  if (S.tabs.some((t) => t.conn === cid && runningTabs.has(t))) return setMsg("SQL実行中の接続は切断できません", true);
  try { await invoke("disconnect", { id: cid }); }
  catch (error) { S.txUncertain?.add(cid); setMsg(`${typeof VeqSqlI18n === "undefined" ? "接続の切断を確認できません。状態を確認してください" : VeqSqlI18n.translate("disconnect_unknown_error")}: ${error}`, true, false, {key:"disconnect_unknown_error",raw:String(error)}); return; }
  clearDisconnectedConnection(cid);
  setMsg("切断しました");
}
function clearDisconnectedConnection(cid) {
  invalidateSchema(cid);
  S.open.delete(cid); S.tx.delete(cid); S.txUncertain?.delete(cid); S.exp.delete(pk(cid, [])); delete S.schemas[cid];
  if (typeof VeqSqlTls !== "undefined") VeqSqlTls.disconnected(cid);
  for (const k of [...S.kids.keys()]) if (k.startsWith(cid + "/")) S.kids.delete(k);
  for (const k of [...S.treeLimits.keys()]) if (k.startsWith(cid + "/")) S.treeLimits.delete(k);
  for (const k of [...S.exp]) if (k.startsWith(cid + "/")) S.exp.delete(k);
  renderTree(); renderChrome();
}
function leafMatch(n, f) { return !f || n.label.toLowerCase().includes(f); }
const isTreeBranch = (node) => node.expandable && ["db", "schema", "folder"].includes(node.kind);
let treeSearchTimer, activeTreeSearch;
let treeSearchQueue = Promise.resolve();

function updateTreeSearch() {
  clearTimeout(treeSearchTimer);
  const query = $("#treeFilter").value.trim().toLowerCase();
  const request = query ? {query, pending:true, incomplete:false} : null;
  activeTreeSearch = request;
  renderTree();
  if (request) {
    treeSearchTimer = setTimeout(() => {
      const run = () => loadTreeSearchBranches(request);
      treeSearchQueue = treeSearchQueue.then(run, run);
    }, 220);
  }
}

async function loadTreeSearchBranches(request) {
  const current = () => activeTreeSearch === request;
  try {
    for (const cid of S.open) {
      if (!current()) return;
      if (cid === SAVED_RESULTS_ID) continue;
      const connection = conn(cid);
      if (connection && leafMatch({label:connection.name}, request.query)) continue;
      const paths = [[]];
      for (let i = 0; i < paths.length; i++) {
        if (!current()) return;
        if (!S.open.has(cid)) break;
        const path = paths[i], cached = S.kids.get(pk(cid, path));
        let nodes = cached;
        if (!cached) {
          if (runningTransactions.has(cid) || S.federatedBusy?.has(cid) || S.txUncertain?.has(cid) ||
              S.tabs.some(tab => tab.conn === cid && runningTabs.has(tab))) {
            request.incomplete = true;
            continue;
          }
          try { nodes = await loadKids(cid, path); }
          catch { request.incomplete = true; continue; }
        }
        if (!Array.isArray(nodes)) { request.incomplete = true; continue; }
        for (const node of nodes) if (isTreeBranch(node)) paths.push([...path, node.key]);
      }
    }
  } finally {
    if (current()) { request.pending = false; renderTree(); }
  }
}

function treeHtml(cid, path, depth, f, showWarnings = true) {
  const tr = typeof VeqSqlI18n === "undefined" ? (s) => s : VeqSqlI18n.translateText;
  const kids = S.kids.get(pk(cid, path));
  if (kids === "loading" || !kids) return !f && kids === "loading" ? `<div class="treemsg" style="padding-left:${depth * 14 + 30}px">${esc(tr("読み込み中…"))}</div>` : "";
  let html = "";
  const limit = S.treeLimits.get(pk(cid, path)) || 1000;
  const visible = [];
  let matchesCount = 0;
  for (const n of f ? kids : kids.slice(0, limit)) {
    const p = [...path,n.key], key = pk(cid,p);
    const matches = !f || leafMatch(n,f) || (showWarnings && n.kind === "folder" && !n.expandable);
    const expanded = S.exp.has(key);
    const matchedChildren = !matches && n.expandable ? treeHtml(cid,p,depth+1,f,false) : "";
    if (matches || matchedChildren) {
      if (matchesCount < limit) visible.push({n,p,key,open:expanded || !!matchedChildren,matchedChildren});
      matchesCount++;
    }
  }
  for (const {n,p,key,open,matchedChildren} of visible) {
    const inner = matchedChildren || (n.expandable && open ? treeHtml(cid,p,depth+1,"") : "");
    const ico = n.kind === "column" && n.pk ? `<span class="ico k-pk">${ICON.pk}</span>` : `<span class="ico k-${esc(n.kind)}">${ICON[n.kind] || ""}</span>`;
    const label = n.kind === "folder" ? tr(n.label) : n.label;
    const pkUnavailable = "主キー情報は取得できません";
    const ownPkWarning = n.kind === "column" && n.pk_info_unavailable && (n.comment === pkUnavailable || (n.sub && n.comment === `${n.sub}（${pkUnavailable}）`));
    const tooltip = ownPkWarning ? (n.comment === pkUnavailable ? tr(pkUnavailable) : `${n.sub}（${tr(pkUnavailable)}）`) : n.kind === "folder" && n.comment ? tr(n.comment) : n.comment || label;
    html += `<div class="node ${esc(n.kind)} ${open ? "open" : ""} ${S.sel === key ? "sel" : ""}" style="padding-left:${depth * 14 + 6}px" data-c="${esc(cid)}" data-p="${esc(JSON.stringify(p))}" data-k="${esc(n.kind)}" title="${esc(tooltip)}">
      <span class="chev ${n.expandable ? "" : "none"}">${ICON.chev}</span>${ico}<span class="lbl">${esc(label)}</span>${n.count != null ? `<span class="cnt">${esc(n.count)}</span>` : ""}${n.sub ? `<span class="sub">${esc(n.sub)}</span>` : ""}${n.kind === "column" && n.pk_info_unavailable ? `<span class="tag ro">${esc(tr("主キー不明"))}</span>` : ""}</div>${inner}`;
  }
  const count = (f ? matchesCount : kids.length) - limit;
  if (count > 0) {
    const more = typeof VeqSqlI18n === "undefined" ? `さらに ${count} 件…` : VeqSqlI18n.translate("tree_more", {count});
    html += `<button class="tree-more" style="padding-left:${depth * 14 + 30}px" data-c="${esc(cid)}" data-p="${esc(JSON.stringify(path))}">${esc(more)}</button>`;
  }
  return html || (f || kids.length ? "" : `<div class="treemsg" style="padding-left:${depth * 14 + 30}px">${esc(tr("（なし）"))}</div>`);
}
function renderTree() {
  const tr = typeof VeqSqlI18n === "undefined" ? (s) => s : VeqSqlI18n.translateText;
  const folders=typeof connectionFolders === "undefined" ? [] : connectionFolders;
  const macroHistoryId = typeof MACRO_HISTORY_ID === "undefined" ? "__veqsql_macro_history" : MACRO_HISTORY_ID;
  const order = typeof connectionOrder === "undefined" ? [] : connectionOrder;
  const assignments=typeof connectionFolderAssignments === "undefined" ? {} : connectionFolderAssignments;
  const f = $("#treeFilter").value.trim().toLowerCase(), root = $("#tree"), keep = root.scrollTop;
  const normalScroll = root.querySelector?.(".normal-tree-scroll")?.scrollTop || 0;
  const savedScroll = root.querySelector?.(".saved-tree-scroll")?.scrollTop || 0;
  const renderConnection = (c, depth = 0, groupMatch = false) => {
    if (c.id === SAVED_RESULTS_ID) return "";
    const key = pk(c.id, []), expanded = S.exp.has(key), on = S.open.has(c.id);
    const matches = !f || groupMatch || leafMatch({label:c.name},f);
    const children = on && (expanded || !matches) ? treeHtml(c.id,[],1+depth,matches ? "" : f,false) : "";
    if (!matches && !children) return "";
    const open = expanded || !!children;
    const environment = typeof VeqSqlConnectionColors === "undefined" ? null : VeqSqlConnectionColors.get(c.id);
    const colorLabel = environment && typeof VeqSqlI18n !== "undefined" ? VeqSqlI18n.translate(`connection_color_${environment.category}`) : "";
    const swatch = environment ? `<span class="connection-color-swatch" style="--connection-color:${environment.color}" title="${esc(colorLabel)}" aria-label="${esc(colorLabel)}"></span>` : "";
    const refreshLabel = (typeof VeqSqlI18n === "undefined" ? "更新" : VeqSqlI18n.translate("refresh_result")) + " — " + c.name;
    const refresh = on && c.id !== macroHistoryId ? `<button type="button" class="connection-tree-refresh" draggable="false" aria-label="${esc(refreshLabel)}" title="${esc(refreshLabel)}" ${connectionTreeRefreshes.has(c.id) || !connectionMetadataIdle(c.id) ? 'disabled' : ''}>${ICON.refresh}</button>` : "";
    let result = `<div class="node conn ${open ? "open" : ""} ${S.sel === key ? "sel" : ""}" style="padding-left:${6+depth*14}px" data-c="${esc(c.id)}" data-p="[]" data-k="conn" ${c.id === macroHistoryId ? "" : 'draggable="true"'}>
      <span class="chev">${ICON.chev}</span>${swatch}<span class="dotc ${S.busy.has(c.id) ? "busy" : on ? "on" : ""}"></span><span class="lbl">${esc(c.name)}</span>
      ${c.read_only ? `<span class="tag ro">${esc(tr("読取専用"))}</span>` : ""}<span class="tag conn-kind">${esc((/VeqSQL Access Direct/i.test(c.odbc_conn_str||"") ? "Access" : /VeqSQL Oracle Direct/i.test(c.odbc_conn_str||"") ? "Oracle" : KIND_LABEL[c.kind] ?? c.kind))}</span>${refresh}</div>`;
    return result + children;
  };
  const orderedConnections = S.conns.slice().sort((a,b) => { const ai=order.indexOf(a.id), bi=order.indexOf(b.id); return (ai<0 ? Number.MAX_SAFE_INTEGER : ai) - (bi<0 ? Number.MAX_SAFE_INTEGER : bi); });
  const macroRoot = $("#macroLogTree");
  if (macroRoot) { const macro = conn(macroHistoryId); macroRoot.innerHTML = macro ? renderConnection(macro) : ""; macroRoot.hidden = !macro; }
  let html = "";
  for (const folder of folders) {
    const matchFolder = !!f && folder.name.toLowerCase().includes(f);
    const children = orderedConnections.filter(c => c.id !== SAVED_RESULTS_ID && c.id !== macroHistoryId && assignments[c.id] === folder.id).map(c => renderConnection(c, 1, matchFolder)).join("");
    if (f && !matchFolder && !children) continue;
    const open = folder.open || !!f;
    html += `<button type="button" class="connection-folder" draggable="true" data-folder-id="${esc(folder.id)}" aria-expanded="${open}"><span>${open ? "▾" : "▸"}</span>${ICON.folder || ""} ${esc(folder.name)}</button>`;
    if (open) html += children;
  }
  const ids = new Set(folders.map(folder => folder.id));
  html += orderedConnections.filter(c => c.id !== macroHistoryId && !ids.has(assignments[c.id])).map(c => renderConnection(c)).join("");
  if (!html || (f && activeTreeSearch?.query === f && activeTreeSearch.incomplete && !activeTreeSearch.pending)) {
    const message = !f ? tr("接続がありません。右上の＋から追加してください。")
      : activeTreeSearch?.query === f && activeTreeSearch.pending ? VeqSqlI18n.translate("tree_search_loading")
      : activeTreeSearch?.query === f && activeTreeSearch.incomplete ? VeqSqlI18n.translate("tree_search_partial")
      : VeqSqlI18n.translate("tree_search_empty");
    html += `<div class="treemsg">${esc(message)}</div>`;
  }
  if (conn(SAVED_RESULTS_ID)) {
    const key = pk(SAVED_RESULTS_ID, []), expanded = S.exp.has(key);
    const saved = (expanded || f) && S.open.has(SAVED_RESULTS_ID) ? treeHtml(SAVED_RESULTS_ID, SAVED_RESULTS_TABLES, 1, f) : "";
    const open = expanded || !!saved;
    root.classList.add("tree-split");
    root.innerHTML = `<div class="normal-tree-scroll">${html}</div><section class="saved-tree-section">
      <div class="node conn saved-results-root ${open ? "open" : ""} ${S.sel === key ? "sel" : ""}" data-c="${SAVED_RESULTS_ID}" data-p="[]" data-k="conn">
      <span class="chev">${ICON.chev}</span><span class="lbl">${esc(typeof VeqSqlI18n === "undefined" ? "保存した結果" : VeqSqlI18n.translate("saved_results"))}</span><span class="tag conn-kind">VEQSQL</span></div>
      <div class="saved-tree-scroll">${saved}</div></section>`;
    root.querySelector(".normal-tree-scroll").scrollTop = normalScroll;
    root.querySelector(".saved-tree-scroll").scrollTop = savedScroll;
    return;
  }
  root.classList?.remove("tree-split");
  root.innerHTML = html;
  root.scrollTop = keep;
}
async function toggleNode(el, forceOpen) {
  const cid = el.dataset.c, path = JSON.parse(el.dataset.p), kind = el.dataset.k, key = pk(cid, path);
  S.sel = key; S.activeConn = cid;
  if (!curTab().conn) { curTab().conn = cid; if (typeof paintEditor === "function") paintEditor(); renderChrome(); }
  if (cid === SAVED_RESULTS_ID && kind === "conn") return refreshSavedResultTree();
  const expandable = kind === "conn" || el.querySelector(".chev:not(.none)");
  if (!expandable) return renderTree();
  if (S.exp.has(key) && !forceOpen) { S.exp.delete(key); return renderTree(); }
  if (kind === "conn") {
    if (S.busy.has(cid)) return;
    await connectConn(cid);
  }
  S.exp.add(key); renderTree();
  await loadKids(cid, path);
}
// ダブルクリックは再描画で dblclick が届かなくなるため、click の detail で判定する。
for (const treeRoot of [$("#tree"), $("#macroLogTree")].filter(root => typeof root?.addEventListener === "function")) treeRoot.addEventListener("click", (e) => {
  if (typeof suppressConnectionClick !== "undefined" && suppressConnectionClick) { e.preventDefault(); return; }
  const folder = e.target.closest(".connection-folder");
  if (folder) { const item=connectionFolders.find(x=>x.id===folder.dataset.folderId); if(item) { item.open=!item.open; queueWorkspaceSave(); renderTree(); } return; }
  const more = e.target.closest(".tree-more");
  if (more) { const key = pk(more.dataset.c, JSON.parse(more.dataset.p)); S.treeLimits.set(key, (S.treeLimits.get(key) || 1000) + 1000); renderTree(); return; }
  const el = e.target.closest(".node"); if (!el) return;
  if (e.target.closest(".connection-tree-refresh")) return void guard(() => refreshConnectionTree(el.dataset.c));
  if (el.dataset.k === "conn" && el.dataset.c !== SAVED_RESULTS_ID) {
    if (e.detail >= 2) return void guard(() => toggleNode(el, true));
    if (S.open.has(el.dataset.c) && e.target.closest(".chev")) return void guard(() => toggleNode(el));
    S.sel = pk(el.dataset.c, []);
    S.activeConn = el.dataset.c;
    $("#tree").querySelector(".node.sel")?.classList.remove("sel");
    el.classList.add("sel");
    return;
  }
  if (e.detail >= 2 && ["table", "view"].includes(el.dataset.k)) return void guard(() => openSelect(el.dataset.c, JSON.parse(el.dataset.p)));
  if (e.detail >= 2 && el.dataset.k !== "conn") return;
  guard(() => toggleNode(el));
});
$("#treeFilter").oninput = () => updateTreeSearch();

// Connection ordering is UI metadata; database connection records are never rewritten.
let connectionDrag = null;
let suppressConnectionClick = false;
const connectionTree = $("#tree");
connectionTree.addEventListener("dragstart", event => {
  if (T) { event.preventDefault(); return; } // Native file drops must not intercept internal moves.
  if ((T && !workspaceAvailable) || $("#treeFilter").value.trim()) { event.preventDefault(); return; }
  const node=event.target.closest('.node.conn[draggable="true"]'), folder=event.target.closest('.connection-folder');
  if (node) connectionDrag={type:"connection",id:node.dataset.c};
  else if (folder) connectionDrag={type:"folder",id:folder.dataset.folderId};
  else return;
  event.dataTransfer.effectAllowed="move"; event.dataTransfer.setData("text/plain", connectionDrag.id);
});
connectionTree.addEventListener("dragover", event => { if (connectionDrag) { event.preventDefault(); event.dataTransfer.dropEffect="move"; } });
connectionTree.addEventListener("dragend", () => { connectionDrag=null; });
connectionTree.addEventListener("drop", event => {
  if (!connectionDrag || (T && !workspaceAvailable)) return;
  event.preventDefault();
  const dragged=connectionDrag; connectionDrag=null;
  moveConnectionTreeItem(dragged, event.target, event.clientY);
});
function moveConnectionTreeItem(dragged, target, clientY) {
  if (!target || !connectionTree.contains(target)) return;
  const folder=target.closest('.connection-folder'), node=target.closest('.node.conn[draggable="true"]');
  if (!folder && !node && target.closest(".node")) return;
  if (dragged.type === "folder") {
    if (!folder || folder.dataset.folderId === dragged.id) return;
    const from=connectionFolders.findIndex(f=>f.id===dragged.id), to=connectionFolders.findIndex(f=>f.id===folder.dataset.folderId);
    if (from<0 || to<0) return;
    const [item]=connectionFolders.splice(from,1); connectionFolders.splice(connectionFolders.findIndex(f=>f.id===folder.dataset.folderId)+(clientY>folder.getBoundingClientRect().top+folder.offsetHeight/2?1:0),0,item);
  } else {
    if (!S.conns.some(c=>c.id===dragged.id) || dragged.id===MACRO_HISTORY_ID || dragged.id===SAVED_RESULTS_ID) return;
    if (node && node.dataset.c === dragged.id) return;
    const targetFolder=folder?.dataset.folderId || (node ? connectionFolderAssignments[node.dataset.c] : "");
    if (targetFolder && connectionFolders.some(f=>f.id===targetFolder)) { connectionFolderAssignments[dragged.id]=targetFolder; const f=connectionFolders.find(f=>f.id===targetFolder); f.open=true; }
    else delete connectionFolderAssignments[dragged.id];
    const all=S.conns.filter(c=>c.id!==SAVED_RESULTS_ID && c.id!==MACRO_HISTORY_ID).map(c=>c.id);
    connectionOrder=[...connectionOrder.filter(id=>all.includes(id) && id!==dragged.id),...all.filter(id=>!connectionOrder.includes(id) && id!==dragged.id)];
    if (node) { const pos=connectionOrder.indexOf(node.dataset.c); connectionOrder.splice(pos<0?connectionOrder.length:pos+(clientY>node.getBoundingClientRect().top+node.offsetHeight/2?1:0),0,dragged.id); }
    else connectionOrder.push(dragged.id);
  }
  folderChanged();
}
// Pointer-based dragging keeps internal moves independent of Tauri's OS file-drop handler.
let connectionPointer = null;
function clearConnectionDropHighlight() { connectionTree.querySelector?.('.connection-drop-target')?.classList.remove('connection-drop-target'); }
connectionTree.addEventListener('pointerdown', event => {
  if (event.button !== 0 || (T && !workspaceAvailable) || $("#treeFilter").value.trim()) return;
  const node=event.target.closest('.node.conn[draggable="true"]'), folder=event.target.closest('.connection-folder');
  if (!node && !folder) return;
  connectionPointer={pointerId:event.pointerId,x:event.clientX,y:event.clientY,dragged:node?{type:'connection',id:node.dataset.c}:{type:'folder',id:folder.dataset.folderId},moving:false};
});
connectionTree.addEventListener('pointermove', event => {
  const state=connectionPointer; if (!state || state.pointerId!==event.pointerId) return;
  if (!state.moving && Math.hypot(event.clientX-state.x,event.clientY-state.y)<6) return;
  if (!state.moving) { state.moving=true; connectionTree.setPointerCapture(event.pointerId); }
  event.preventDefault(); clearConnectionDropHighlight();
  const target=document.elementFromPoint(event.clientX,event.clientY);
  const hit=target?.closest('.connection-folder, .node.conn[draggable="true"]');
  if (hit && connectionTree.contains(hit)) hit.classList.add('connection-drop-target');
});
connectionTree.addEventListener('pointerup', event => {
  const state=connectionPointer; if (!state || state.pointerId!==event.pointerId) return;
  connectionPointer=null; clearConnectionDropHighlight();
  if (!state.moving) return;
  event.preventDefault(); suppressConnectionClick=true;
  try { moveConnectionTreeItem(state.dragged,document.elementFromPoint(event.clientX,event.clientY),event.clientY); }
  finally { setTimeout(()=>{ suppressConnectionClick=false; },0); }
});
connectionTree.addEventListener('pointercancel',()=>{ connectionPointer=null; clearConnectionDropHighlight(); });

const folderText = key => VeqSqlI18n.translate(key);
function folderChanged() { queueWorkspaceSave(); renderTree(); }
function createConnectionFolder() {
  if (T && !workspaceAvailable) { setMsg(folderText("connection_folder_storage_error"),true); return; }
  if (connectionFolders.length >= 1000) { setMsg(folderText("connection_folder_invalid"),true); return; }
  const base=folderText("connection_folder_new");
  let name=base, number=2;
  while (connectionFolders.some(f=>f.name.toLocaleLowerCase()===name.toLocaleLowerCase())) name=`${base} (${number++})`;
  connectionFolders.push({id:crypto.randomUUID(),name,open:true});
  folderChanged();
}
function renameConnectionFolder(id) {
  if (T && !workspaceAvailable) { setMsg(folderText("connection_folder_storage_error"),true); return; }
  const folder=connectionFolders.find(f=>f.id===id); if (!folder) return;
  const dlg=$("#connectionFoldersDlg"), input=$("#connectionFolderName");
  dlg.dataset.folderId=id; input.value=folder.name; $("#connectionFolderStatus").textContent="";
  dlg.showModal(); input.focus(); input.select();
}
$("#btnConnectionFolders")?.addEventListener?.("click",createConnectionFolder);
$("#connectionFolderAdd")?.addEventListener?.("click",()=>{
  const dlg=$("#connectionFoldersDlg"), folder=connectionFolders.find(f=>f.id===dlg.dataset.folderId), name=$("#connectionFolderName").value.trim();
  if (!folder) { dlg.close(); return; }
  if (!name || name.length>80 || connectionFolders.some(f=>f!==folder && f.name.toLocaleLowerCase()===name.toLocaleLowerCase())) { $("#connectionFolderStatus").textContent=folderText("connection_folder_invalid"); return; }
  folder.name=name; dlg.close(); folderChanged();
});
async function deleteConnectionFolder(id) {
  if (T && !workspaceAvailable) { setMsg(folderText("connection_folder_storage_error"),true); return; }
  const folder=connectionFolders.find(f=>f.id===id); if (!folder) return;
  if (!await confirmConnectionAction(`${folder.name}\n${folderText("connection_folders_help")}`)) return;
  connectionFolders=connectionFolders.filter(f=>f.id!==id);
  for (const key of Object.keys(connectionFolderAssignments)) if (connectionFolderAssignments[key]===id) delete connectionFolderAssignments[key];
  folderChanged();
}

function quoteIdent(kind, name) {
  if (kind === "access" && name.includes("]")) throw new Error("Accessの識別子に閉じ角括弧が含まれるためSQLを生成できません。");
  return kind === "mysql" ? "`" + name.replaceAll("`", "``") + "`" : kind === "mssql" || kind === "access" ? "[" + name.replaceAll("]", "]]") + "]" : '"' + name.replaceAll('"', '""') + '"';
}
function identifierDialect(cid) {
  const c = conn(cid);
  return c?.kind === "odbc" && /(?:^|;)\s*driver\s*=\s*\{?\s*(?:microsoft access driver\b|veqsql access direct\b)/i.test(c.odbc_conn_str || "") ? "access" : c?.kind;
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
  const objectKey = pk(cid, path);
  const existing = S.tabs.findIndex((tab) => tab.conn === cid && tab.previewKey === objectKey);
  if (existing >= 0) {
    if (existing !== S.cur) selectTab(existing);
    document.querySelector("#editorTabs .etab.active")?.scrollIntoView({ block: "nearest", inline: "nearest" });
    return;
  }
  const k = conn(cid)?.kind, q = qualified(cid, path);
  const sql = k === "mssql" ? `SELECT TOP 100 *\nFROM ${q};` : k === "odbc" ? `SELECT *\nFROM ${q};` : `SELECT *\nFROM ${q}\nLIMIT 100;`;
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
  const shortcut = globalThis.VeqSqlPlatform?.shortcut ?? ((text) => text);
  ctx.innerHTML = "";
  for (const it of items) {
    if (it === "-") { ctx.appendChild(document.createElement("hr")); continue; }
    if (it.headingKey || it.headingText) {
      ctx.insertAdjacentHTML("beforeend", `<div class="hd">${esc(it.headingText || VeqSqlI18n.translate(it.headingKey))}</div>`);
      continue;
    }
    const label = Object.hasOwn(it, "dataText") ? it.dataText : VeqSqlI18n.translate(it.menuKey, it.params);
    const b = document.createElement("button"); b.innerHTML = `<span>${esc(label)}</span>${it.kbd ? `<kbd>${esc(shortcut(it.kbd))}</kbd>` : ""}`; if (it.danger) b.className = "danger"; if (it.disabled) b.disabled = true;
    b.onmousedown = (e) => e.preventDefault(); // エディタの選択・フォーカスを保つ
    b.onclick = () => { hideMenu(); guard(it.fn); }; ctx.appendChild(b);
  }
  ctx.classList.remove("hidden");
  const r = ctx.getBoundingClientRect(); ctx.style.left = Math.min(x, innerWidth - r.width - 8) + "px"; ctx.style.top = Math.min(y, innerHeight - r.height - 8) + "px";
}
const hideMenu = () => ctx.classList.add("hidden");
addEventListener("mousedown", (e) => { if (!ctx.contains(e.target)) hideMenu(); });
for (const treeRoot of [$("#tree"), $("#macroLogTree")].filter(root => typeof root?.addEventListener === "function")) treeRoot.addEventListener("contextmenu", (e) => {
  const folder = e.target.closest(".connection-folder");
  if (folder && treeRoot.id === "tree") {
    e.preventDefault();
    const id=folder.dataset.folderId;
    showMenu(e.clientX,e.clientY,[{menuKey:"connection_folder_rename",fn:()=>renameConnectionFolder(id)},{menuKey:"connection_folder_delete",danger:true,fn:()=>deleteConnectionFolder(id)}]);
    return;
  }
  const el = e.target.closest(".node");
  if (!el) {
    if (treeRoot.id !== "tree") return;
    e.preventDefault();
    showMenu(e.clientX,e.clientY,[{menuKey:"add_connection",fn:()=>openDialog(null)},{menuKey:"connection_folder_new",fn:()=>createConnectionFolder()}]);
    return;
  }
  e.preventDefault();
  const cid = el.dataset.c, path = JSON.parse(el.dataset.p), kind = el.dataset.k, c = conn(cid), on = S.open.has(cid);
  S.sel = pk(cid, path); S.activeConn = cid; renderTree();
  if (cid === SAVED_RESULTS_ID && kind === "conn") {
    showMenu(e.clientX, e.clientY, [
      {menuKey:"menu_new_query", fn: () => newTab("", "", cid)},
      {menuKey:"refresh_result", fn: refreshSavedResultTree},
    ]);
    return;
  }
  const refreshPath = kind === "folder" && !el.querySelector(".chev:not(.none)") ? path.slice(0, -1) : path;
  const refresh = { menuKey: "refresh_result", fn: async () => { const base = pk(cid, refreshPath), prefix = base.endsWith("/") ? base : base + "/"; for (const k of [...S.kids.keys()]) if (k === base || k.startsWith(prefix)) S.kids.delete(k); invalidateSchema(cid); await loadKids(cid, refreshPath, true); setMsg(identifierDialect(cid) === "access" ? "更新しました。別の接続での変更は反映まで時間がかかる場合があります。" : "更新しました"); } };
  let items = [];
  if (kind === "conn" && cid === "__veqsql_macro_history") items = [on ? {menuKey:"disconnect",fn:()=>disconnectConn(cid)} : {menuKey:"connect",fn:()=>toggleNode(el,true)}, {menuKey:"menu_new_query",fn:()=>newTab("","",cid)}];
  else if (kind === "conn") items = [on ? { menuKey: "disconnect", fn: () => disconnectConn(cid) } : { menuKey: "connect", fn: () => toggleNode(el, true) }, { menuKey: "menu_new_query", fn: () => newTab("", "", cid) }, ...(on ? [{menuKey:"refresh_result", disabled:connectionTreeRefreshes.has(cid) || !connectionMetadataIdle(cid), fn:()=>refreshConnectionTree(cid)}] : []), "-", { menuKey: "menu_edit_connection", fn: () => openDialog(c) }, { menuKey: "menu_delete_connection", danger: true, fn: () => delConn(c) }];
  else if (kind === "table" || kind === "view") items = [{ menuKey: "menu_select_sample", fn: () => openSelect(cid, path) }, { menuKey: "menu_insert_name", fn: () => insertAtCursor(qualified(cid, path)) }, { menuKey: "menu_insert_qualified_connection", fn: () => insertAtCursor(qualified(cid, path, true)) }, { menuKey: "menu_copy_column_names", fn: async () => { const cols = await loadKids(cid, path); await copyWithMessage(cols.map((x) => x.label).join(", "), "列名をコピーしました"); } }, { menuKey: "menu_show_ddl", fn: async () => newTab("DDL", await ddlText(cid, path), cid) }, "-", refresh];
  else if (kind === "column") items = [{ menuKey: "menu_copy_column_names", fn: () => copyWithMessage(path.at(-1).slice(path.at(-1).indexOf(":") + 1), "コピーしました") }, { menuKey: "menu_insert_column_name", fn: () => insertAtCursor(path.at(-1).slice(path.at(-1).indexOf(":") + 1)) }];
  else if (kind === "proc" || kind === "func" || kind === "index") items = [{ menuKey: "menu_insert_name", fn: () => insertAtCursor(kind === "index" ? el.querySelector(".lbl").textContent : path.at(-1).slice(path.at(-1).indexOf(":") + 1)) }];
  else items = [refresh];
  if (kind === "conn" && cid !== SAVED_RESULTS_ID && cid !== "__veqsql_macro_history" && typeof connectionFolders !== "undefined" && connectionFolders.length && (!T || workspaceAvailable)) {
    items.push("-",{headingKey:"connection_folder_move"},{dataText:folderText("connection_folder_unfiled"),fn:()=>{delete connectionFolderAssignments[cid];folderChanged();}},...connectionFolders.map(folder=>({dataText:folder.name,fn:()=>{connectionFolderAssignments[cid]=folder.id;folder.open=true;folderChanged();}})));
  }
  if (cid === SAVED_RESULTS_ID && kind === "table") items.push("-", {
    menuKey:"saved_result_show_sql", fn: () => showSavedResultInfo(path),
  }, {
    menuKey:"saved_result_delete", danger:true, fn: () => removeSavedResult(path),
  });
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
function fileErrorMessage(error) {
  return typeof VeqSqlI18n === "undefined" || !VeqSqlI18n.translateFileError
    ? error?.message || String(error) : VeqSqlI18n.translateFileError(error);
}
function fileChoice(title, message, choices, view = null) {
  const tr = typeof VeqSqlI18n === "undefined" ? (s) => s : VeqSqlI18n.translateText;
  const result = fileChoiceTail.then(() => new Promise((resolve) => {
    const dialog = $("#fileChoiceDlg"), actions = $("#fileChoiceActions");
    $("#fileChoiceTitle").textContent = tr(title); $("#fileChoiceMessage").textContent = tr(message);
    const viewBox = $("#fileChoiceView");
    if (viewBox) { viewBox.replaceChildren(); viewBox.hidden = !view; if (view) view(viewBox); }
    $("#fileChoiceMessage").hidden = !!view;
    actions.innerHTML = "";
    let done = false;
    const finish = (choice) => { if (done) return; done = true; dialog.close(); resolve(choice); };
    for (const [value, label] of choices) {
      const button = document.createElement("button"); button.type = "button"; button.className = view && value !== null && choices[choices.length - 1][0] === value ? "primary" : "soft"; button.textContent = tr(label);
      button.onclick = () => finish(value); actions.appendChild(button);
    }
    dialog.oncancel = (event) => { event.preventDefault(); finish(null); };
    dialog.showModal();
    $("#fileChoiceMessage").scrollTop = 0; if (viewBox) viewBox.scrollTop = 0;
  }));
  fileChoiceTail = result.then(() => undefined, () => undefined);
  return result;
}

async function openSelectedFiles(files, kindHint = null) {
  let historyWarning = false;
  for (const selected of files) {
    const kind = kindHint === "macro" || /\.vqm$/i.test(selected.path) ? "macro" : "sql";
    if (kind === "macro" && globalThis.VeqSqlMacroTabs?.enabled !== true) { setMsg(typeof VeqSqlI18n === "undefined" ? "マクロ機能を利用できません" : VeqSqlI18n.translate("macro_unavailable"), true, false, {key:"macro_unavailable"}); continue; }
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
        if (error?.code !== "encoding") { setMsg(fileErrorMessage(error), true); break; }
        const message = typeof VeqSqlI18n === "undefined" ? `${selected.path} の文字コードを選んでください。` : VeqSqlI18n.translate("encoding_prompt", {path: selected.path});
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
    newTab(title, text, S.activeConn, kind);
    const tab = curTab();
    Object.assign(tab, { savedText: text, encoding: loaded.encoding, bom: loaded.bom, eol: loaded.eol, file: { ...selected, ...loaded } });
    if (kind === "macro") void globalThis.VeqSqlMacroQuerySidebar?.remember(selected);
    loadEditor(); renderChrome();
    const message = loaded.readonly ? `${title} を開きました。元のファイルは読み取り専用のため、編集内容は別名で保存してください` : `${title} を開きました`;
    setMsg(historyWarning ? `${message}（履歴を保存できませんでした）` : message, historyWarning, true);
    } finally {
      openingPaths.delete(selected.id);
      finishOpening();
    }
  }
}

async function chooseAndOpenFiles(forceMacro = false) {
  if (!T) return setMsg("ファイル操作はアプリ版で利用できます", true);
  const macroFile=forceMacro === true || curTab()?.kind === "macro";
  try { await openSelectedFiles(await invoke("choose_text_files", {english:typeof VeqSqlI18n !== "undefined" && VeqSqlI18n.getLanguage() === "en", labels:typeof VeqSqlI18n === "undefined" ? undefined : VeqSqlI18n.fileDialogLabels?.(), ...(macroFile ? {macroFile:true} : {})}), macroFile ? "macro" : null); }
  catch (error) { setMsg(fileErrorMessage(error), true); }
}

async function saveTabFile(tab, saveAs = false) {
  if (tab.macroBusy) { setMsg(VeqSqlI18n.translate("macro_busy"), true, false, {key:"macro_busy"}); return false; }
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
    try { target = await invoke("choose_text_save_path", {english:typeof VeqSqlI18n !== "undefined" && VeqSqlI18n.getLanguage() === "en", labels:typeof VeqSqlI18n === "undefined" ? undefined : VeqSqlI18n.fileDialogLabels?.(), ...(tab.kind === "macro" ? {macroFile:true} : {})}); }
    catch (error) { setMsg(fileErrorMessage(error), true); return false; }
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
      tab.savedText = snapshot; tab.filePath=target.path; tab.title = target.path.split(/[\\/]/).pop() || target.path; tab.queryNumber=null;
      if (tab.kind === "macro") void globalThis.VeqSqlMacroQuerySidebar?.remember(target);
      renderChrome(); setMsg(`${tab.title} を保存しました${result.history_warning ? "（履歴を保存できませんでした）" : ""}`, result.history_warning, true); return true;
    } catch (error) {
      if (error?.code === "readonly") return saveTabFileInner(tab, true);
      if (error?.code === "changed") {
        const choice = await fileChoice("ファイルが変更されました", "外部で更新されたファイルをどうしますか？", [["overwrite", "上書き"], ["saveas", "別名で保存"], [null, "キャンセル"]]);
        if (choice === "saveas") return saveTabFileInner(tab, true);
        if (choice === "overwrite") { expected = null; expectedRevision = null; continue; }
        return false;
      }
      setMsg(fileErrorMessage(error), true); return false;
    }
  }
  } finally { savingPaths.delete(target.id); }
}

// Workspace snapshots contain editor state only; SQL results and connection secrets are excluded.
let closedWorkspaceTabs = [], workspaceTimer = null, workspaceQueue = Promise.resolve(), workspaceAvailable = false;
const closedTabResults = new Map();
function workspaceTab(tab) {
  return { id: tab.id, kind: tab.kind === "macro" ? "macro" : "sql", title: tab.title, queryNumber:tab.queryNumber, sql: tab.sql, savedText: tab.savedText, encoding: tab.encoding, bom: !!tab.bom, eol: tab.eol, conn: tab.conn, previewKey: tab.previewKey, pinned: tab.pinned === true, editorState:tab.editorState, filePath:tab.kind === "macro" ? (tab.file?.path || tab.filePath || null) : undefined };
}
function queryTitle(number) {
  return typeof VeqSqlI18n === "undefined" ? "クエリ" + number : VeqSqlI18n.translate("query_tab", {number});
}
function queryTitleNumber(title) {
  const match = /^(?:クエリ|Query )([1-9]\d*)$/.exec(title);
  return match ? Number(match[1]) : null;
}
function tabQueryNumber(tab) {
  if (tab.kind === "macro" || tab.file || tab.filePath) return null;
  if (tab.queryNumber === null) return null;
  if (Number.isSafeInteger(tab.queryNumber) && tab.queryNumber > 0) return tab.queryNumber;
  return tab.queryNumber === undefined ? queryTitleNumber(tab.title) : null;
}
function nextQueryNumber() {
  const used = new Set(S.tabs.map(tabQueryNumber));
  for (const tab of S.tabs) {
    const legacyNumber = queryTitleNumber(tab.title);
    if (legacyNumber !== null) used.add(legacyNumber);
  }
  let number = 1;
  while (used.has(number) || S.tabs.some(tab => tab.title === queryTitle(number))) number++;
  return number;
}
function nextQueryTitle() { return queryTitle(nextQueryNumber()); }
function orderQueryTabs(active) {
  S.tabs = [...S.tabs.filter(tab => tab.pinned === true), ...S.tabs.filter(tab => tab.pinned !== true)];
  S.cur = Math.max(0, S.tabs.indexOf(active));
}
function toggleQueryPin(tab) {
  const index = S.tabs.indexOf(tab);
  if (index < 0) return;
  const active = curTab();
  saveEditor();
  S.tabs.splice(index, 1);
  tab.pinned = tab.pinned !== true;
  S.tabs.push(tab);
  orderQueryTabs(active);
  renderChrome();
}
function moveQueryTab(tab, target, after) {
  const index = S.tabs.indexOf(tab);
  if (index < 0 || !S.tabs.includes(target) || tab === target ||
      (tab.pinned === true) !== (target.pinned === true)) return;
  const active = curTab();
  saveEditor();
  S.tabs.splice(index, 1);
  S.tabs.splice(S.tabs.indexOf(target) + Number(after), 0, tab);
  S.cur = S.tabs.indexOf(active);
  renderChrome();
}
function bindQueryTab(element, tab) {
  element.dataset.queryTab = String(tab.id);
  const openTabMenu = (event) => {
    event.preventDefault();
    event.stopPropagation();
    const rect=event.currentTarget.getBoundingClientRect();
    const items = [
      { menuKey:tab.pinned === true ? "query_unpin" : "query_pin", fn:() => toggleQueryPin(tab) },
    ];
    if(tab.kind!=="macro" && globalThis.VeqSqlMacroTabs?.enabled) items.push(
      {menuKey:"macro_query_create",fn:()=>globalThis.VeqSqlMacroQuerySidebar?.register(tab)});
    showMenu(event.clientX || rect.left, event.clientY || rect.bottom, items);
  };
  element.oncontextmenu = openTabMenu;
  element.querySelector(".tab-menu")?.addEventListener("click", openTabMenu);
  const lookup = (target) => S.tabs.find(item => String(item.id) === target.dataset.queryTab);
  globalThis.VeqSqlResultColumns?.bindReorder(element, (hit) => {
    const target = hit?.closest("[data-query-tab]");
    const other = target && target.parentElement === element.parentElement && lookup(target);
    return other && (other.pinned === true) === (tab.pinned === true) ? target : null;
  }, (target, after) => moveQueryTab(tab, lookup(target), after), hit => hit.closest(".x, .tab-menu"));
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
  const snapshot = JSON.stringify({ version: 1, seq: S.seq, cur: S.cur, open: S.tabs.map(workspaceTab), closed: closedWorkspaceTabs, connectionFolders: typeof connectionFolders === "undefined" ? [] : connectionFolders, connectionFolderAssignments: typeof connectionFolderAssignments === "undefined" ? {} : connectionFolderAssignments, connectionOrder: typeof connectionOrder === "undefined" ? [] : connectionOrder, connectionColors: typeof VeqSqlConnectionColors === "undefined" ? undefined : VeqSqlConnectionColors.snapshot() });
  const operation = workspaceQueue.catch(() => {}).then(() => invoke("save_workspace", { snapshot }));
  workspaceQueue = operation;
  try { await operation; } catch (error) { setMsg(`タブの自動保存に失敗しました: ${error}`, true, true); throw error; }
}
async function requestCloseTab(i) {
  const tab = S.tabs[i]; if (!tab || runningTabs.has(tab)) return setMsg("SQL実行中のタブは閉じられません", true);
  if (tab.macroBusy) return setMsg(VeqSqlI18n.translate("macro_busy"), true, false, {key:"macro_busy"});
  if (savingTabs.has(tab)) return setMsg("保存中のタブは閉じられません", true);
  if (tab === curTab()) saveEditor();
  if (tab.kind === "macro" && isTabDirty(tab)) {
    const tr=VeqSqlI18n.translate;
    const choice = await fileChoice(tr("macro_discard_title"), tr("macro_close_prompt"), [[null,tr("cancel")],["discard",tr("macro_discard")],["save",tr("macro_save")]]);
    if (choice === "save") { if (!await saveTabFile(tab)) return; }
    else if (choice !== "discard") return;
    if (!S.tabs.includes(tab) || tab.macroBusy) return;
  }
  const mainApp = document.querySelector(".app"); if (mainApp) mainApp.inert = true;
  const closed = workspaceTab(tab);
  closedWorkspaceTabs.push(closed);
  const wasCurrent = tab === curTab(); if (wasCurrent) editor.readOnly = true;
  try { await flushWorkspace(); } catch (_) { closedWorkspaceTabs.pop(); if (wasCurrent) syncEditorReadOnly(tab); if (mainApp) mainApp.inert = false; return; }
  if (mainApp) mainApp.inert = false;
  if (wasCurrent) syncEditorReadOnly(curTab());
  if (tab.outcomes.length) {
    closedTabResults.set(closed, { outcomes: tab.outcomes, rtab: tab.rtab, logActive: tab.logActive, evidenceIndex: tab.evidenceIndex, comparisonBaselines: tab.comparisonBaselines, lastSelect: tab.lastSelect });
    if (closedTabResults.size > 3) closedTabResults.delete(closedTabResults.keys().next().value);
  }
  const index = S.tabs.indexOf(tab); if (index >= 0) closeTab(index);
  queueWorkspaceSave();
}
function restoreClosedTab(closed) {
  const index = closedWorkspaceTabs.indexOf(closed);
  if (index < 0) return;
  closedWorkspaceTabs.splice(index, 1);
  const cached = closedTabResults.get(closed);
  closedTabResults.delete(closed);
  saveEditor();
  const restored = { ...closed, kind: closed.kind || "sql", id: cached ? closed.id : ++S.seq, file: null, outcomes: [], rtab: 0, ...cached };
  const number = tabQueryNumber(restored);
  if (number !== null && S.tabs.some(tab => tabQueryNumber(tab) === number)) { restored.queryNumber = nextQueryNumber(); restored.title = queryTitle(restored.queryNumber); }
  S.tabs.push(restored);
  orderQueryTabs(restored);
  loadEditor(); renderChrome(); renderResults();
  queueWorkspaceSave();
}

function newTab(title, sql, cid, kind = "sql") {
  saveEditor();
  const id = ++S.seq;
  const number = !title && kind !== "macro" ? nextQueryNumber() : null;
  const name = title || (number === null ? nextQueryTitle() : queryTitle(number));
  S.tabs.push({ id, kind, title: name, queryNumber:number, sql: sql ?? "", savedText: sql ?? "", encoding: "utf8", bom: false, eol: "cr_lf", conn: kind === "macro" ? null : (cid ?? S.activeConn), outcomes: [], rtab: 0 });
  S.cur = S.tabs.length - 1; loadEditor(); renderChrome(); renderResults();
}
function saveEditor() { const t = curTab(); if (t) { t.sql = editor.value; t.editorState = { start:editor.selectionStart, end:editor.selectionEnd, top:editor.scrollTop, left:editor.scrollLeft }; } }
function syncEditorReadOnly() { editor.readOnly = typeof curTab === "function" && !!curTab()?.macroDebugRunning; }
function loadEditor() { const t = curTab(); editor.value = t.sql; $("#fileEncoding").value = t.encoding || "utf8"; $("#fileEol").value = t.eol || "cr_lf"; const s=t.editorState || {}; if (typeof editor.setSelectionRange === "function") editor.setSelectionRange(s.start ?? 0, s.end ?? s.start ?? 0); editor.scrollTop=s.top ?? 0; editor.scrollLeft=s.left ?? 0; paintEditor(); }
function selectTab(i) { saveEditor(); S.cur = i; loadEditor(); renderChrome(); renderResults(); }
function closeTab(i) {
  if (runningTabs.has(S.tabs[i])) return setMsg("SQL実行中のタブは閉じられません", true);
  if (S.tabs[i]?.macroDebugRunning) return setMsg(VeqSqlI18n.translate("macro_running"),true);
  if (savingTabs.has(S.tabs[i])) return setMsg("保存中のタブは閉じられません", true);
  if (S.tabs.length === 1) { const id = ++S.seq; S.tabs[0] = { id, kind:"sql", title: queryTitle(1), queryNumber:1, sql: "", savedText: "", encoding: "utf8", bom: false, eol: "cr_lf", conn: S.tabs[0].conn, outcomes: [], rtab: 0 }; loadEditor(); renderChrome(); return renderResults(); }
  saveEditor(); S.tabs.splice(i, 1); S.cur = Math.min(S.cur > i ? S.cur - 1 : S.cur, S.tabs.length - 1); loadEditor(); renderChrome(); renderResults();
}
function hasForeignResults(t) {
  return t.outcomes.some((outcome) => !outcome.connectionId || outcome.connectionId !== t.conn);
}
function updateResultSafety(t) {
  const sqlRunning = runActivity.has(t);
  $("#resultRunNotice").classList.toggle("hidden", !sqlRunning || !t.outcomes.length);
  $("#resultRunNotice").title = $("#resultRunNotice").textContent;
  const foreign = hasForeignResults(t), notice = $("#resultSourceNotice");
  const mismatched = foreign && t.outcomes.find(outcome => {
    if (outcome.connectionId === t.conn && outcome.connectionId) return false;
    return !(outcome.status === "ok" && outcome.federated && outcome.connectionId && outcome.sourceConnectionIds?.includes(t.conn));
  });
  notice.classList.toggle("hidden", !mismatched);
  if (mismatched) {
    const unknown = typeof VeqSqlI18n === "undefined" ? "不明" : VeqSqlI18n.translate("result_source_unknown");
    const source = mismatched.metadata?.connection || unknown;
    notice.textContent = typeof VeqSqlI18n === "undefined" ? `表示中の結果の取得元は「${source}」です。現在の接続先とは異なるか、取得元を確認できません。` : VeqSqlI18n.translate("result_other_connection", {source});
    notice.title = notice.textContent;
  }
  const o = t.outcomes[t.rtab];
  $("#btnRefreshResult").disabled = sqlRunning || !canRefreshResult(t);
  $("#btnExcel").disabled = sqlRunning || foreign || (t.evidenceIndex != null ? !evidence.pairs[t.evidenceIndex] : t.logActive || !(o?.status === "ok" && o.result.columns.length));
}
function isBestEffortReadOnly(config) {
  return config?.read_only && ["mssql", "odbc", "access", "oracle"].includes(config.kind);
}
function readOnlyProtectionNotice(config) {
  if (!config?.read_only) return "";
  const bestEffort = isBestEffortReadOnly(config);
  const key = bestEffort ? "read_only_best_effort" : "read_only_db_guard";
  if (typeof VeqSqlI18n !== "undefined") return `${VeqSqlI18n.translate(key)} ${VeqSqlI18n.translate("macro_db_readonly_notice")}`;
  const protection = bestEffort ? "読み取り専用（ベストエフォート）：アプリのSQL判定による抑止です。DB側の書き込み禁止は保証しません。読み取り専用のDB権限を併用してください。" : "読み取り専用：DB側の設定とアプリで更新を抑止します。権限制御には読み取り専用のDBアカウントも使用してください。";
  return `${protection} SELECTから呼ぶ関数が更新や外部操作を行う場合があります。SQLと関数を確認してください。`;
}
function updateReadOnlyProtectionNotice(config, selector = "#readOnlyProtectionNotice") {
  const element = $(selector); if (!element) return;
  const text = readOnlyProtectionNotice(config);
  element.textContent = text;
  element.title = text;
  element.classList.toggle("hidden", !text);
}
function queryTabStatus(tab) {
  if (runningTabs.has(tab)) return "running";
  const outcomes = tab.outcomes || [];
  if (outcomes.some(o => o.status === "err")) return "error";
  if (outcomes.some(o => o.result?.truncated || o.result?.affected_unknown || o.result?.warnings?.length)) return "warning";
  return "";
}
function renderChrome() {
  const tr = typeof VeqSqlI18n === "undefined" ? (s) => s : VeqSqlI18n.translateText;
  queueWorkspaceSave();
  if (typeof VeqSqlTls !== "undefined") {
    const id = curTab()?.conn;
    VeqSqlTls.show(conn(id), S.open.has(id), S.txUncertain?.has(id));
  }
  const t = curTab(), el = $("#editorTabs"); el.innerHTML = "";
  syncEditorReadOnly(t);
  S.tabs.forEach((x, i) => {
    if (i > 0 && S.tabs[i - 1].pinned === true && x.pinned !== true) {
      const divider = document.createElement("span"); divider.className = "tab-pin-divider"; divider.setAttribute("aria-hidden", "true"); el.appendChild(divider);
    }
    const status = queryTabStatus(x);
    const d = document.createElement("div"); d.className = "etab" + (i === S.cur ? " active" : "") + (status ? ` tab-${status}` : "");
    const tabEnvironment = typeof VeqSqlConnectionColors === "undefined" ? null : VeqSqlConnectionColors.get(x.conn);
    if (tabEnvironment) { d.className += " connection-colored"; d.style?.setProperty("--connection-tab-color", tabEnvironment.color); }
    d.title = status ? tr({running:"実行中",warning:"警告あり",error:"エラーあり"}[status]) : "";
    const defaultNumber = tabQueryNumber(x);
    const displayTitle = defaultNumber !== null ? queryTitle(defaultNumber) : x.kind === "macro" && !x.file && !x.filePath && ["マクロ","Macro"].includes(x.title) && typeof VeqSqlI18n !== "undefined" ? VeqSqlI18n.translate("macro_new_tab") : x.title;
    d.innerHTML = `<span class="cdot ${S.open.has(x.conn) ? "on" : ""}"></span>${x.kind === "macro" ? `<span class="macro-tab-mark" aria-label="${esc(VeqSqlI18n.translate("macro_new_tab"))}">M</span>` : ""}${x.pinned === true ? '<svg class="tab-pin" viewBox="0 0 16 16" aria-hidden="true"><path d="M6 2h5l-1 4 2 2v1H4V8l2-2V2Zm2 7v5" fill="none" stroke="currentColor" stroke-linejoin="round" stroke-linecap="round"/></svg>' : ""}<span>${esc(displayTitle)}${isTabDirty(x) ? " ●" : ""}</span><button type="button" class="tab-menu" aria-label="${esc(VeqSqlI18n.translate("query_tab_menu"))}">⋮</button><span class="x" title="${esc(tr("閉じる"))}">×</span>`;
    bindQueryTab(d, x);
    d.onclick = (e) => (e.target.classList.contains("x") ? requestCloseTab(i) : selectTab(i)); el.appendChild(d);
  });
  const c = conn(t.conn), on = S.open.has(t.conn), inTx = S.tx.has(t.conn), unknown = S.txUncertain.has(t.conn);
  if (typeof updateReadOnlyProtectionNotice === "function") updateReadOnlyProtectionNotice(c);
  const selectedEnvironment = c && typeof VeqSqlConnectionColors !== "undefined" ? VeqSqlConnectionColors.get(c.id) : null;
  const frameColor = selectedEnvironment && VeqSqlConnectionColors.color(selectedEnvironment.color);
  if (frameColor) {
    const rgb = [1, 3, 5].map(offset => parseInt(frameColor.slice(offset, offset + 2), 16)).join(", ");
    document.documentElement?.style?.setProperty("--connection-frame-rgb", rgb);
  } else document.documentElement?.style?.removeProperty("--connection-frame-rgb");
  document.body?.classList?.toggle("connection-frame-colored", !!frameColor);
  const selectedColorLabel = selectedEnvironment && typeof VeqSqlI18n !== "undefined" ? VeqSqlI18n.translate(`connection_color_${selectedEnvironment.category}`) : "";
  const selectedSwatch = selectedEnvironment ? `<span class="connection-color-swatch" style="--connection-color:${selectedEnvironment.color}" title="${esc(selectedColorLabel)}" aria-label="${esc(selectedColorLabel)}"></span>` : "";
  $("#connChip").innerHTML = c ? `${selectedSwatch}<span class="dotc ${on ? "on" : ""}"></span>${esc(c.name)}<span class="tag">${esc((/VeqSQL Access Direct/i.test(c.odbc_conn_str||"") ? "Access" : /VeqSQL Oracle Direct/i.test(c.odbc_conn_str||"") ? "Oracle" : KIND_LABEL[c.kind] ?? c.kind))}</span>${ICON.chev.replace('width="10" height="10"', 'width="10" height="10" style="transform:rotate(90deg)"')}` : `${esc(tr("接続先を選択"))}${ICON.chev.replace('width="10" height="10"', 'width="10" height="10" style="transform:rotate(90deg)"')}`;
  $("#connChip").disabled = runningTabs.has(t);
  $("#btnSaveFile").disabled = savingTabs.has(t);
  const federatedBusy = S.federatedBusy?.has(t.conn);
  $("#btnRun").disabled = !c || runningTabs.has(t) || unknown || federatedBusy;
  $("#btnCommit").disabled = !on || !inTx || unknown || federatedBusy; $("#btnRollback").disabled = !on || (!inTx && !unknown) || federatedBusy;
  const disconnectUnknown = $("#btnDisconnectUnknown");
  if (disconnectUnknown) {
    disconnectUnknown.hidden = !on || !unknown;
    disconnectUnknown.disabled = disconnectUnknown.hidden || !!federatedBusy || runningTransactions.has(t.conn) ||
      S.tabs.some((tab) => tab.conn === t.conn && runningTabs.has(tab));
  }
  $("#toolbar").classList.toggle("tx", inTx || unknown); $("#txBadge").classList.toggle("hidden", !inTx && !unknown); $("#stTx").classList.toggle("hidden", !inTx && !unknown);
  $("#txBadge .lbl").textContent = typeof VeqSqlI18n === "undefined" ? (unknown ? "接続状態不明" : "未コミット") : VeqSqlI18n.translate(unknown ? "transaction_unknown" : "uncommitted");
  $("#stTx").textContent = unknown ? (typeof VeqSqlI18n === "undefined" ? "● 接続状態不明" : `● ${VeqSqlI18n.translate("transaction_unknown")}`) : (typeof VeqSqlI18n === "undefined" ? "● トランザクション" : `● ${VeqSqlI18n.translate("transaction")}`);
  $("#stConn").innerHTML = `<i class="dot ${on ? "on" : ""}"></i>${c ? esc(c.name) + (on ? "" : esc(tr("（未接続）"))) : esc(tr("未接続"))}`;
  updateResultSafety(t);
  globalThis.VeqSqlMacroTabs?.render?.(t);
  if (typeof updateRunProgress === "function") updateRunProgress();
}
$("#btnNewTab").onclick = () => newTab("", "", S.activeConn);
$("#btnOpenFile").onclick = () => chooseAndOpenFiles();
$("#btnSaveFile").onclick = () => saveTabFile(curTab());
$("#btnProfileBackup").onclick = () => manageProfileBackup(false);
$("#btnProfileRestore").onclick = () => manageProfileBackup(true);
async function manageProfileBackup(restore) {
  $("#fileMenu").open = false;
  if (!T) return;
  const controls = [$("#btnProfileBackup"), $("#btnProfileRestore")];
  if (controls.some(button => button.disabled)) return;
  controls.forEach(button => { button.disabled = true; });
  try {
    await flushWorkspace();
    const english = VeqSqlI18n.getLanguage() === "en";
    const finished = await invoke(restore ? "stage_profile_restore" : "export_profile_backup", { english, language:VeqSqlI18n.getLanguage() });
    if (finished) { const key=restore ? "profile_restore_pending" : "profile_backup_done"; setMsg(VeqSqlI18n.translate(key), false, true, {key}); }
  } catch (error) {
    const detail = error?.message || String(error);
    setMsg(`${VeqSqlI18n.translate("profile_backup_error")} ${languageAwareError(error)}`, true, true, {key:"profile_backup_error",detail});
  } finally {
    controls.forEach(button => { button.disabled = false; });
  }
}
function languageAwareError(error) {
  return VeqSqlI18n.translateText(error?.message || String(error));
}
for (const id of ["#btnOpenFile", "#btnSaveFile"]) $(id).addEventListener("click", () => { $("#fileMenu").open = false; });
document.addEventListener("pointerdown", (event) => { const menu = $("#fileMenu"); if (menu.open && !menu.contains(event.target)) menu.open = false; });
document.addEventListener("keydown", (event) => { if (event.key === "Escape") $("#fileMenu").open = false; });
$("#btnRestoreTab").onclick = (event) => {
  const rect = event.currentTarget.getBoundingClientRect(); $("#fileMenu").open = false;
  const tabs = closedWorkspaceTabs.slice().reverse();
  showMenu(rect.left, rect.bottom + 6, tabs.length ? tabs.map((tab) => ({ dataText: tab.title, fn: () => restoreClosedTab(tab) })) : [{ headingKey: "menu_no_closed_tabs" }]);
};
$("#btnRecentFiles").onclick = async (event) => {
  if (!T) return setMsg("ファイル操作はアプリ版で利用できます", true);
  try {
    const rect = event.currentTarget.getBoundingClientRect(); $("#fileMenu").open = false; const paths = await invoke("recent_files");
    showMenu(rect.left, rect.bottom + 6, paths.length ? paths.map((path, index) => ({ dataText: path, fn: async () => { try { await openSelectedFiles([await invoke("choose_recent_file", { index, expectedPath: path })]); } catch (error) { setMsg(error?.message || String(error), true); } } })) : [{ headingKey: "menu_no_recent_files" }]);
  } catch (error) { setMsg(error?.message || String(error), true); }
};
$("#fileEncoding").onchange = (event) => { const tab = curTab(); tab.encoding = event.target.value; tab.bom = tab.encoding.startsWith("utf16") ? true : tab.encoding === "shift_jis" ? false : !!tab.bom; renderChrome(); };
$("#fileEol").onchange = (event) => { curTab().eol = event.target.value; renderChrome(); };
$("#connChip").onclick = (e) => {
  const tab = curTab();
  if (runningTabs.has(tab)) return;
  const r = e.currentTarget.getBoundingClientRect();
  const entry = c => ({ dataText: `${S.open.has(c.id) ? "● " : "○ "}${c.name}　${/VeqSQL Access Direct/i.test(c.odbc_conn_str||"") ? "Access" : /VeqSQL Oracle Direct/i.test(c.odbc_conn_str||"") ? "Oracle" : KIND_LABEL[c.kind]}`, fn: async () => { if (runningTabs.has(tab) || !S.tabs.includes(tab)) return; tab.conn = c.id; S.activeConn = c.id; if (tab === curTab() && typeof paintEditor === "function") paintEditor(); renderChrome(); await connectConn(c.id); S.exp.add(pk(c.id, [])); await loadKids(c.id, []); } });
  const folders=typeof connectionFolders === "undefined" ? [] : connectionFolders, assignments=typeof connectionFolderAssignments === "undefined" ? {} : connectionFolderAssignments;
  const groups=folders.flatMap(folder=>{const entries=S.conns.filter(c=>assignments[c.id]===folder.id).map(entry);return entries.length?[{headingText:folder.name},...entries]:[];});
  const ids=new Set(folders.map(f=>f.id));
  const unfiled=S.conns.filter(c=>!ids.has(assignments[c.id])).map(entry);
  showMenu(r.left, r.bottom + 6, [{ headingKey: "query_connection" }, ...groups, ...(groups.length && unfiled.length ? [{headingKey:"connection_folder_unfiled"}] : []), ...unfiled]);
};

// ---------------- SQL解析（文の範囲・パラメータ） ----------------
// 文字列・コメントを空白に置換（文字数は保つ）。
const maskSql = (src, postgres = false, mssql = false, mysql = false, lineComment) => {
  const maskToken = (token, offset) => {
    if (token.startsWith("--")) lineComment?.(token, offset);
    return token.replace(/[^\n]/g, " ");
  };
  if (mysql) return src.replace(/#[^\n]*|--[^\n]*|\/\*[\s\S]*?(?:\*\/|$)|'(?:\\[\s\S]|''|[^'\\])*'?|"(?:\\[\s\S]|""|[^"\\])*"?|`(?:``|[^`])*`?/g, maskToken);
  if (!postgres && !mssql) return src.replace(/--[^\n]*|\/\*[\s\S]*?(?:\*\/|$)|'(?:[^']|'')*'?|"(?:[^"]|"")*"?|`[^`]*`?/g, maskToken);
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
    if (match[0].startsWith("--")) lineComment?.(match[0], match.index);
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
// Script-wide declarations are comments. Strip them from the SQL sent to the driver.
function inlineParameters(editorSql, sql, start, postgres, mssql, mysql) {
  const values = new Map(), ranges = [];
  const invalid = (name) => {
    throw new Error(typeof VeqSqlI18n === "undefined" ? "SQL内のパラメーター宣言が正しくありません (" + name + ")"
      : VeqSqlI18n.translate("inline_parameter_invalid", {name}));
  };
  const comments = [];
  const masked = maskSql(editorSql, postgres, mssql, mysql, (comment, offset) => comments.push([comment, offset]));
  const firstCode = masked.search(/\S/);
  for (const [comment, offset] of comments) {
    if (firstCode >= 0 && offset > firstCode) break;
    if (!/^--[ \t]*@param\b/i.test(comment)) continue;
    const match = /^--[ \t]*@param[ \t]+([A-Za-z_\u0080-\uFFFF][\w\u0080-\uFFFF]*)(?:[ \t]+(text|int|float|bool|date|datetime|null))?[ \t]*=[ \t]*(.*)$/iu.exec(comment.trimEnd());
    if (!match) return invalid("@param");
    const [, name, explicit, literal] = match;
    if (values.has(name)) return invalid(name);
    let type = explicit?.toLowerCase(), value;
    if (/^-?\d+(?:\.\d+)?(?:e[+-]?\d+)?$/i.test(literal)) {
      const integer = /^-?\d+$/.test(literal);
      type ||= integer ? "int" : "float";
      if (type !== "float" && !(type === "int" && integer)) return invalid(name);
      value = literal;
    } else {
      let parsed;
      try { parsed = JSON.parse(literal); } catch { return invalid(name); }
      if (parsed === null && (!type || type === "null")) [type, value] = ["null", null];
      else if (typeof parsed === "boolean" && (!type || type === "bool")) [type, value] = ["bool", literal];
      else if (typeof parsed === "string" && (!type || ["text", "date", "datetime"].includes(type))) {
        type ||= "text"; value = parsed;
      } else return invalid(name);
    }
    values.set(name, {name, type, value});
    ranges.push([offset, offset + comment.length]);
  }
  let sanitized = sql;
  for (const [a,b] of ranges.reverse()) {
    const lo = Math.max(0, a - start), hi = Math.min(sql.length, b - start);
    if (lo < hi) sanitized = sanitized.slice(0, lo) + " ".repeat(hi - lo) + sanitized.slice(hi);
  }
  return {sql:sanitized, values};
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
function invalidParam(type, value) {
  const v = value.trim();
  return type === "int32" ? !/^-?\d+$/.test(v) || Number(v) < -2147483648 || Number(v) > 2147483647 : type === "int" ? !/^-?\d+$/.test(v) : type === "float" ? v === "" || isNaN(Number(v)) : type === "bool" ? !/^(true|false|1|0)$/i.test(v) : false;
}
const PTYPES = [["text", "文字列"], ["int", "整数"], ["int32", "整数（32bit）"], ["float", "小数"], ["date", "日付"], ["datetime", "日時"], ["bool", "真偽"], ["null", "NULL"]];
const pdlg = $("#paramDlg"), pform = $("#paramForm");
const asParams = (t, names) => names.map((n) => ({ name: n, type: t.params[n].type, value: t.params[n].type === "null" ? null : t.params[n].value }));
// forRun=true: 実行前の確認。false: ツールバーから値だけ保存。キャンセル時は null。
function askParams(t, names, forRun) {
  const tr = typeof VeqSqlI18n === "undefined" ? (s) => s : VeqSqlI18n.translateText;
  t.params = t.params || {};
  if (forRun && t.autoParams && names.every((n) => t.params[n])) return Promise.resolve(asParams(t, names));
  return new Promise((resolve) => {
    $("#paramRows").innerHTML = names.map((n) => {
      const p = t.params[n] || { type: "text", value: "" };
      return `<div class="prow"><code dir="ltr" title=":${esc(n)}">:${esc(n)}</code><select data-n="${esc(n)}">${PTYPES.map(([k, l]) => `<option value="${k}" ${k === p.type ? "selected" : ""}>${esc(tr(l))}</option>`).join("")}</select><input dir="auto" data-n="${esc(n)}" value="${esc(p.value ?? "")}" ${p.type === "null" ? "disabled" : ""} autocomplete="off" placeholder="${p.type === "date" ? "2026-11-19" : p.type === "datetime" ? "2026-11-19 10:00:00" : ""}"></div>`;
    }).join("");
    $("#paramRows").querySelectorAll("select").forEach((sel) => (sel.onchange = () => { const i = sel.nextElementSibling; i.disabled = sel.value === "null"; if (sel.value === "null") i.value = ""; }));
    $("#paramAuto").checked = !!t.autoParams; $("#paramOk").textContent = tr(forRun ? "実行" : "保存"); $("#paramErr").textContent = "";
    let done = false; const fin = (v) => { if (done) return; done = true; if (pdlg.open) pdlg.close(); resolve(v); };
    pform.onsubmit = (e) => {
      e.preventDefault(); const next = {};
      for (const n of names) {
        const type = pform.querySelector(`select[data-n="${CSS.escape(n)}"]`).value, value = pform.querySelector(`input[data-n="${CSS.escape(n)}"]`).value;
        const bad = invalidParam(type, value);
        if (bad) {
          const label = tr(PTYPES.find((x) => x[0] === type)[1]);
          $("#paramErr").textContent = typeof VeqSqlI18n === "undefined" ? `:${n} の値が「${label}」として正しくありません` : VeqSqlI18n.translate("param_invalid", {name:n, type:label});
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
function openParamSettings() {
  const names = findParams(editor.value, isPostgresTab(), isMssqlTab(), isMysqlTab());
  if (names.length) return guard(() => askParams(curTab(), names, false));
}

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
  const translate = (key, fallback, values) => typeof VeqSqlI18n === "undefined" ? fallback : VeqSqlI18n.translate(key, values);
  const phase = state && typeof VeqSqlI18n !== "undefined" ? VeqSqlI18n.translateText(state.phase) : state?.phase;
  const statement = state?.statementIndex ? translate("run_statement", `${state.statementIndex}文目: ${state.statementKind || "SQL"}`, {index:state.statementIndex, kind:state.statementKind || "SQL"}) : state?.kind ? translate("run_first", `先頭: ${state.kind}`, {kind:state.kind}) : "";
  const stages = {loading:["run_loading","接続先からデータを取込中"], indexing:["run_indexing","一時インデックスを作成中"], querying:["run_querying","一時SQLiteで検索中"], applying:["run_applying","更新先DBへ反映中"]};
  const stageInfo = stages[state?.federatedStage], stage = stageInfo ? translate(stageInfo[0], stageInfo[1]) : "";
  const detail = `${statement ? `${statement} / ` : ""}${stage ? `${stage} / ` : ""}${phase}`;
  const seconds = state ? Math.floor((Date.now() - state.started) / 1000) : 0;
  $("#runProgress").textContent = state ? translate("run_elapsed", `${detail}（${seconds}秒）`, {phase:detail, seconds}) : "";
  $("#btnStop").disabled = !state || (state.phase !== "SQL実行・結果待ち" && !(state.phase === "実行準備中" && state.cancelMetadataWait)) || state.stopping;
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
  if (state.phase === "実行準備中" && state.cancelMetadataWait) {
    state.stopping = true; state.cancelMetadataWait(); updateRunProgress(); return;
  }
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
  if (targetLabel) { targetLabel.hidden = !target; if (target) { const name = (typeof S !== "undefined" ? S.conns.find(c => c.id === target.source_id)?.name : null) || target.source_id; targetLabel.textContent = typeof VeqSqlI18n === "undefined" ? `対象接続: ${name}` : VeqSqlI18n.translate("force_target_connection", {name}); } }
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
  const t = curTab();
  if (t?.kind && t.kind !== "sql") {
    if (t.kind === "macro" && globalThis.VeqSqlMacroTabs?.validate) return globalThis.VeqSqlMacroTabs.validate();
    return setMsg(typeof VeqSqlI18n === "undefined" ? "マクロをSQLとして実行できません" : VeqSqlI18n.translate("macro_sql_blocked"), true, false, {key:"macro_sql_blocked"});
  }
  if (!t.conn) return setMsg("接続先を選択してください", true);
  const compareAfterRun = mode === "compare";
  const cid = t.conn;
  const protectFailedAutomaticComparison = async (result) => {
    if (!result?.automatic_comparisons?.length) return;
    S.txUncertain?.add(cid);
    if (!result.comparison_session || !result.comparison_token) return;
    try {
      const remaining = await invoke("failed_comparison_requires_rollback", {id:cid, sessionInstance:result.comparison_session, token:result.comparison_token});
      if (typeof remaining === "boolean") {
        remaining ? S.tx.add(cid) : S.tx.delete(cid);
        S.txUncertain?.delete(cid);
        const outcome=t.outcomes?.[0];
        if (outcome?.status === "err") outcome.message += ` / ${typeof VeqSqlI18n === "undefined" ? "ロールバックしました" : VeqSqlI18n.translateText("ロールバックしました")}`;
      }
    }
    catch (error) { console.error("comparison protection could not be confirmed", error); }
  };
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
  renderChrome();
  try {
  const v = editor.value;
  let postgres = isPostgresTab(), mssql = isMssqlTab(), mysql = isMysqlTab();
  let sql = v, start = 0, what = "すべて";
  if ((mode === "sel" || mode === "explain") && editor.selectionStart !== editor.selectionEnd) { start = editor.selectionStart; sql = v.slice(start, editor.selectionEnd); what = "選択範囲"; }
  else if (mode === "sel" || mode === "stmt" || mode === "explain") { const [a, b] = statementAt(v, editor.selectionStart, postgres, mssql, mysql); start = a; sql = v.slice(a, b); what = "カーソル位置の1文"; }
  if (!maskSql(sql, postgres, mssql, mysql).trim()) return setMsg("実行するSQLがありません", true);
  const preparationError = (message) => {
    if (t.conn !== cid) return setMsg("接続先が変更されたため実行を中止しました", true);
    t.outcomes = [{status:"err", message, statement:sql, connectionId:cid}];
    t.rtab = 0;
    t.evidenceIndex = null;
    t.gridSelection = null;
    t.logActive = true;
    setMsg(message, true);
    if (curTab() === t && typeof renderResults === "function") renderResults();
  };
  const foldedSql = sql.toLowerCase();
  if (S.conns?.some(c => {
    const name = c.name?.toLowerCase();
    return name && (foldedSql.includes(name) || foldedSql.includes(name.replaceAll('"', '""')));
  })) {
    try { federatedSources = await invoke("resolve_federated_sources", {id:cid, sql}); }
    catch (error) { return preparationError(error?.message || String(error)); }
  }
  const federated = federatedSources.length > 0;
  if (federated && mode === "explain") return preparationError("複数DB結合の実行計画には対応していません");
  if (federated) {
    postgres = mssql = mysql = false;
    if (typeof setFederatedRun === "function") setFederatedRun(t);
  }
  if (typeof setRunKind === "function") setRunKind(t, maskSql(sql, postgres, mssql, mysql));
  t.sql = v;
  const inline = inlineParameters(v, sql, start, postgres, mssql, mysql);
  sql = inline.sql;
  const names = findParams(sql, postgres, mssql, mysql);
  const missing = names.filter(name => !inline.values.has(name));
  const manual = missing.length ? await askParams(t, missing, true) : [];
  if (!manual) return setMsg("実行をキャンセルしました");
  const entered = new Map(manual.map(param => [param.name, param]));
  const params = names.map(name => inline.values.get(name) || entered.get(name));
  const approvalParameters = JSON.stringify(missing.map((name) => t.params?.[name] ?? null));
  const openSource = async (id) => {
    const name = S.conns?.find(c => c.id === id)?.name || id;
    if (typeof setRunPhase === "function") setRunPhase(t, "接続中");
    if (typeof VeqSqlI18n !== "undefined") setMsg(VeqSqlI18n.translate("connecting_query_source", {name}), false, true, {key:"connecting_query_source",values:{name}});
    try { await connectConn(id, false); return true; }
    catch {
      const message = typeof VeqSqlI18n === "undefined" ? `「${name}」に接続できなかったため、SQLを実行しませんでした。接続先の起動状態と設定を確認してください。` : VeqSqlI18n.translate("query_source_connect_failed", {name});
      preparationError(message);
      return false;
    }
  };
  await guard(async () => {
    if (t.conn !== cid) return setMsg("接続先が変更されたため実行を中止しました", true);
    if (federated) {
      if (!federatedSources.includes(cid)) return preparationError("選択中の接続をSQLに含めてください");
      if (federatedSources.some((id) => S.txUncertain?.has(id))) return preparationError("接続状態が不明の接続を含むため結合できません");
      if (federatedSources.some((id) => S.busy?.has(id) || S.federatedBusy?.has(id) || runningTransactions.has(id) || S.tabs?.some((item) => item !== t && item.conn === id && runningTabs.has(item)))) return preparationError("同じ接続で別のSQLが実行中です");
      S.federatedBusy ||= new Set();
      federatedSources.forEach((id) => S.federatedBusy.add(id));
      federatedReserved = true;
      renderChrome();
      for (const id of federatedSources) {
        if (!S.open.has(id) && !await openSource(id)) return;
        if (t.conn !== cid) return setMsg("接続先が変更されたため実行を中止しました", true);
      }
    } else if (!S.open.has(cid)) {
      if (!await openSource(cid)) return;
      S.exp.add(pk(cid, []));
      loadTreeAfterRun = true;
    }
    if (t.conn !== cid) return setMsg("接続先が変更されたため実行を中止しました", true);
    const metadataState = typeof runActivity === "undefined" ? null : runActivity.get(t);
    let cancelMetadataWait;
    const metadataCancelled = new Promise(resolve => { cancelMetadataWait = resolve; });
    if (metadataState) { metadataState.cancelMetadataWait = cancelMetadataWait; setRunPhase(t, "実行準備中"); }
    const metadataReady = typeof waitForResultKeyLookup !== "function" || await waitForResultKeyLookup(cid, 5000, metadataCancelled);
    if (metadataState) metadataState.cancelMetadataWait = null;
    if (metadataState?.stopping) return setMsg("実行をキャンセルしました");
    if (!metadataReady) {
      return preparationError("接続が使用中のためSQLを実行できません。処理の完了後に再試行してください");
    }
    if (t.conn !== cid || (S.tabs && !S.tabs.includes(t))) return setMsg("接続先が変更されたため実行を中止しました", true);
    setMsg("実行中…"); $("#btnRun").disabled = true;
    if (typeof setRunPhase === "function") setRunPhase(t, "SQL実行・結果待ち");
    try {
      if (!federated && /\b(?:create|alter|drop|rename|truncate|attach|detach|reindex|vacuum|commit|rollback)\b/i.test(maskSql(sql, postgres, mssql, mysql))) invalidateSchema(cid);
      const historyKind = federated ? "federated" : mode === "explain" ? "explain"
        : what === "選択範囲" ? "selection" : what === "カーソル位置の1文" ? "statement" : "all";
      globalThis.VeqSqlQueryHistory?.record({
        connectionId: cid, connection: source?.name || "", kind: historyKind, sql,
      });
      const reviewChannel = !federated && mode !== "explain" && typeof T !== "undefined" && T?.core?.Channel ? new T.core.Channel() : null;
      const productionReview = typeof VeqSqlConnectionColors !== "undefined" && VeqSqlConnectionColors.get(cid)?.category === "production";
      let reviewToken = null, requestFinished = false;
      if (reviewChannel) reviewChannel.onmessage = async (preview) => {
        const valid = () => !requestFinished && t.conn === cid && S.tabs.includes(t) &&
          (curTab() === t ? editor.value : t.sql) === v &&
          JSON.stringify(missing.map(name => t.params?.[name] ?? null)) === approvalParameters;
        let confirmed = false;
        try {
          if (valid()) {
            reviewToken = preview.token;
            setRunPhase(t, "更新内容の確認待ち");
            confirmed = await confirmFederatedUpdate(preview, valid, cid, productionReview);
          }
          if (!requestFinished) {
            setRunPhase(t, "SQL実行・結果待ち");
            await invoke("answer_write_review", {
              id: cid, executionId, token: preview.token,
              confirmation: confirmed && valid() ? confirmed : null,
            });
          }
        } catch (error) {
          if (!requestFinished) setMsg(error?.message || String(error), true);
        }
      };
      let result;
      try {
        const reviewLimit = reviewChannel && typeof currentReviewLimit !== "undefined" ? currentReviewLimit : null;
        result = await invoke(federated ? "prepare_federated_sql" : mode === "explain" ? "explain_sql" : "run_sql", {
          id: cid, sql, params, executionId, ...(!federated && mode !== "explain" ? {tabKind:"sql"} : {}), ...(federated ? {sourceIds:federatedSources} : {}),
          ...(reviewChannel ? {reviewChannel} : {}),
          ...(reviewChannel ? {rejectUnverified: storedUnverifiedWritePolicy()} : {}),
          ...(reviewChannel ? {productionReview} : {}),
          ...(!federated && mode !== "explain" && reviewChannel ? {automaticWrites: typeof storedAutomaticWriteComparison === "function" ? storedAutomaticWriteComparison() : true} : {}),
          ...(reviewLimit === null ? {} : {reviewLimit}),
        });
      } finally {
        requestFinished = true;
        if (reviewToken !== null && $("#federatedConfirmDlg").dataset.nativeToken === reviewToken) $("#federatedConfirmDlg").close();
      }
      if (federated && result.preview) {
        for (const state of result.connections) {
          state.in_transaction ? S.tx.add(state.id) : S.tx.delete(state.id);
          state.transaction_state_uncertain ? S.txUncertain?.add(state.id) : S.txUncertain?.delete(state.id);
        }
        const preview = result.preview;
        try {
          const unchanged = () => editor.value === v && JSON.stringify(missing.map((name) => t.params?.[name] ?? null)) === approvalParameters && t.conn === cid && S.tabs.includes(t);
          if (!unchanged()) return setMsg("SQL・パラメーター・接続先が変わったため反映を中止しました。もう一度実行して確認してください", true);
          if (typeof setRunPhase === "function") setRunPhase(t, "更新内容の確認待ち");
          const confirmed = await confirmFederatedUpdate(preview, unchanged, preview.target_id);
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
          await protectFailedAutomaticComparison(result);
          throw error;
        }
      }
      if (typeof setRunPhase === "function") setRunPhase(t, "結果を表示中");
      if (t.conn !== cid) { await protectFailedAutomaticComparison(result); return setMsg("元の接続先でSQLを実行しましたが、接続先が変更されたため結果を表示しません", true); }
      let writeComparisons;
      try {
        writeComparisons = result.automatic_comparisons?.length
          ? globalThis.VeqSqlAutomaticWriteResults.split(result) : {outcomes:result.outcomes, pairs:[]};
      } catch (error) {
        t.outcomes = [{status:"err", message:error?.message || String(error), statement:sql, connectionId:cid}];
        t.rtab = 0; t.logActive = true; t.evidenceIndex = null; t.gridSelection = null;
        await protectFailedAutomaticComparison(result);
        throw error;
      }
      result.outcomes = writeComparisons.outcomes;
      const resultMetadata = federated ? {connection:federatedSources.map((id) => S.conns?.find((c) => c.id === id)?.name || id).join(", "), database:"SQLite", kind:"複数DB結合"} : sourceMetadata;
      t.outcomes = result.outcomes.map((outcome) => ({ ...outcome, ...(mode === "explain" ? {executionPlan: true} : {}), ...(federated ? {federated: true, sourceConnectionIds:federatedSources} : {}), metadata: resultMetadata, connectionId: cid,
        ...(!federated && mode !== "explain" && outcome.status === "ok" && outcome.result.columns.length ? {refresh: {params, source: resultConnectionKey(source)}} : {}) }));
      const lastSelect = t.outcomes.findLast((outcome) => selectableResult(outcome, source));
      if (lastSelect) t.lastSelect = lastSelect;
      t.evidenceIndex = null;
      t.gridSelection = null;
      const bad = t.outcomes.findIndex((o) => o.status === "err"), firstResult = t.outcomes.findIndex((o) => o.status === "ok" && o.result.columns.length); t.rtab = firstResult >= 0 ? firstResult : 0; t.logActive = bad >= 0 || result.transaction_state_uncertain || result.cancel_requested || firstResult < 0;
      if (mode === "explain" && !t.logActive) globalThis.VeqSqlPlanAdvisor?.remember(t.outcomes[firstResult].result, sql, conn(cid)?.kind);
      const postgresStop = result.transaction_state_uncertain && result.cancel_requested && (postgres || (federated && result.connections.some((state) => state.transaction_state_uncertain && S.conns?.some((c) => c.id === state.id && c.kind === "postgres"))));
      setMsg(postgresStop ? "PostgreSQLの停止後はSQLの結果を確認し、接続を切断して再接続してください" : result.transaction_state_uncertain ? "接続またはトランザクション状態を確認できず、後続のSQLを中止しました" : result.cancel_after_statement ? "DB側の停止には非対応です。各SQLの結果とトランザクション状態をログで確認してください" : result.cancel_requested && t.outcomes.some((o) => o.cancelled) ? "停止が完了しました。実行結果ログとトランザクション状態を確認してください" : result.cancel_requested ? "停止要求後にSQLが終了しました。実行結果ログとトランザクション状態を確認してください" : bad >= 0 ? "エラーが発生しました" : `${what}を実行しました（${t.outcomes.length}件${params.length ? `・パラメータ${params.length}個をバインド` : ""}）`, bad >= 0 || result.transaction_state_uncertain || result.cancel_requested);
      if (writeComparisons.pairs.length) {
        let addedPairs = [];
        try {
          addedPairs = await recordAutomaticWriteComparisons(t, cid, writeComparisons.pairs, resultMetadata);
          if (curTab() === t) renderResults();
          if (!result.comparison_session || !result.comparison_token) throw new Error("比較結果を確認できません。更新と接続状態を確認してください");
          await invoke("acknowledge_comparison_delivery", {id:cid, sessionInstance:result.comparison_session, token:result.comparison_token});
        }
        catch (error) {
          removeFailedAutomaticEvidence(addedPairs);
          if (t.conn === cid && S.tabs.includes(t)) {
            t.outcomes = [{status:"err", message:error?.message || String(error), statement:sql, connectionId:cid}];
            t.rtab = 0; t.logActive = true; t.evidenceIndex = null; t.gridSelection = null;
          }
          await protectFailedAutomaticComparison(result);
          throw error;
        }
      }
      if (compareAfterRun && !writeComparisons.pairs.length && bad < 0 && !result.transaction_state_uncertain && !result.cancel_requested) {
        const accessBefore = !federated && result.in_transaction ? accessComparisonBefore(t.outcomes, source) : [];
        if (accessBefore.length) await automaticCompare(t, cid, params, resultMetadata, postgres, mssql, mysql, accessBefore, resultLogEntries(t.outcomes));
        else await captureComparison(t, cid, params, resultMetadata, postgres, mssql, mysql);
      }
    } finally { renderChrome(); renderResults(); }
  });
  } catch (error) {
    setMsg(error?.message || String(error), true);
  } finally {
    if (federatedReserved) federatedSources.forEach((id) => S.federatedBusy?.delete(id));
    runningTabs.delete(t);
    if (typeof finishRunPhase === "function") finishRunPhase(t);
    renderChrome();
    if (curTab() === t && typeof renderResults === "function") renderResults();
    if (loadTreeAfterRun && S.open.has(cid)) Promise.resolve().then(() => loadKids(cid, [])).catch((error) => setMsg(error?.message || String(error), true));
  }
}
function resultConnectionKey(config) {
  return JSON.stringify([config?.id, config?.kind, config?.host, config?.port, config?.database, config?.user, config?.odbc_conn_str, config?.read_only, config?.ssl_mode, config?.ssl_root_cert]);
}
function selectableResult(outcome, config) {
  if (!outcome?.refresh || !outcome.statement || outcome.refresh.source !== resultConnectionKey(config)) return false;
  const kind = config?.kind;
  return comparisonSelectCandidate(maskSql(outcome.statement, kind === "postgres", kind === "mssql" || kind === "odbc", kind === "mysql"));
}
function resultToRefresh(tab) {
  if (tab.evidenceIndex != null) return evidence.pairs[tab.evidenceIndex]?.refreshOutcome;
  return tab.logActive ? tab.lastSelect : tab.outcomes[tab.rtab];
}
function canRefreshResult(tab) {
  const id = tab.conn, outcome = resultToRefresh(tab);
  return S.open.has(id) && !S.txUncertain?.has(id) && !S.federatedBusy?.has(id) && !runningTransactions.has(id)
    && !S.tabs.some((item) => item.conn === id && runningTabs.has(item))
    && outcome?.connectionId === id && selectableResult(outcome, conn(id));
}
function canFilterResult(outcome) {
  return outcome?.status === "ok" && !outcome.executionPlan && Array.isArray(outcome.result?.columns)
    && outcome.result.columns.length > 0 && Array.isArray(outcome.result.rows);
}
function applyResultWhere() {
  const tab = curTab(), outcome = !tab.logActive && tab.evidenceIndex == null ? tab.outcomes[tab.rtab] : null;
  if (!canFilterResult(outcome)) return;
  const original = outcome.whereOriginalResult || outcome.result;
  try {
    const rows = globalThis.VeqSqlResultFilter.filterRows(original.columns, original.rows, outcome.whereDraft || "");
    outcome.whereOriginalResult = original;
    outcome.whereApplied = outcome.whereDraft || "";
    outcome.result = { ...original, rows };
    tab.gridSelection = null;
    renderResults();
  } catch (error) {
    setMsg(`${VeqSqlI18n.translate("result_where_invalid")}: ${error.message}`, true);
  }
}
async function refreshResult(options = {}) {
  const tab = curTab();
  if (!canRefreshResult(tab)) return;
  const cid = tab.conn, previous = resultToRefresh(tab), original = tab.outcomes;
  const where = "";
  const kind = conn(cid)?.kind;
  const baseStatement = previous.whereBaseStatement || previous.statement;
  const masked = maskSql(baseStatement, kind === "postgres", kind === "mssql" || kind === "odbc", kind === "mysql");
  const maskedWhere = maskSql(where, kind === "postgres", kind === "mssql" || kind === "odbc", kind === "mysql");
  if (/[;]/.test(maskedWhere) || /\b(?:insert|update|delete|merge|replace|create|alter|drop|truncate|attach|detach|exec|execute|call|grant|revoke)\b/i.test(maskedWhere)) {
    setMsg(VeqSqlI18n.translate("result_where_select_only"), true); return;
  }
  const statement = where.trim() ? globalThis.VeqSqlResultFilter.build(baseStatement, masked, where) : baseStatement;
  const executionId = `${Date.now()}-${Math.random()}`;
  runningTabs.add(tab);
  setRunPhase(tab, "SQL実行・結果待ち", executionId);
  renderChrome();
  try {
    await guard(async () => {
      globalThis.VeqSqlQueryHistory?.record({
        connectionId: cid, connection: conn(cid)?.name || "", kind: "refresh", sql: statement,
      });
      // Filtering is an explicit new query, not an automatic comparison replay.
      // Any write review is rejected; no update approval can be granted here.
      if (!T?.core?.Channel) throw new Error(VeqSqlI18n.translate("result_where_select_only"));
      const reviewChannel = new T.core.Channel();
      reviewChannel.onmessage = preview => invoke("answer_write_review", {id:cid, executionId, token:preview.token, confirmation:null});
      const result = await invoke("run_sql", {id:cid, executionId, sql:statement, params:previous.refresh.params,
        tabKind:"sql", reviewChannel, rejectUnverified:true});
      result.in_transaction ? S.tx.add(cid) : S.tx.delete(cid);
      result.transaction_state_uncertain ? S.txUncertain.add(cid) : S.txUncertain.delete(cid);
      if (result.transfer_id) await receiveResultChunks(result);
      const outcome = result.outcomes[0];
      if (result.transaction_state_uncertain || result.cancel_requested || outcome?.status !== "ok" || !outcome.result.columns.length) {
        throw new Error(outcome?.message || "SELECTの再実行が完了しませんでした");
      }
      if (tab.conn !== cid || tab.outcomes !== original || !S.tabs.includes(tab) || !selectableResult(previous, conn(cid))) return;
      const refreshed = { ...previous, statement, result: outcome.result, whereBaseStatement:baseStatement, whereApplied:"", whereDraft:"", whereOriginalResult:null };
      const index = original.indexOf(previous);
      tab.outcomes = original.slice();
      tab.rtab = index < 0 ? tab.outcomes.length : index;
      tab.outcomes[tab.rtab] = refreshed;
      tab.lastSelect = refreshed;
      tab.logActive = false;
      tab.evidenceIndex = null;
      tab.gridSelection = null;
      setMsg("SELECT結果を更新しました");
    });
  } finally {
    runningTabs.delete(tab);
    finishRunPhase(tab);
    renderChrome();
    if (curTab() === tab) renderResults();
  }
}
function fmtNum(n) { return String(n); }

let reviewDialogQueue = Promise.resolve();
function confirmFederatedUpdate(preview, valid = () => true, connectionId = null, productionRequired = null) {
  const result = reviewDialogQueue.then(() => valid() && showWriteReview(preview, connectionId, productionRequired));
  reviewDialogQueue = result.catch(() => {});
  return result;
}

function showWriteReview(preview, connectionId = null, productionRequired = null) {
  const dialog = $("#federatedConfirmDlg"), input = $("#federatedExpectedRows"), submit = $("#federatedConfirmApply");
  const tr = typeof VeqSqlI18n === "undefined" ? (s) => s : VeqSqlI18n.translateText;
  const operation = preview.operation.toUpperCase();
  const destructive = preview.native && preview.rows === null;
  const unverified = preview.native && preview.unverified === true;
  dialog.dataset.nativeToken = preview.native ? preview.token : "";
  $("#federatedConfirmTitle").textContent = typeof VeqSqlI18n === "undefined" ? "実行前確認画面" : VeqSqlI18n.translate("execution_review_title");
  const progress = $("#federatedStatementProgress");
  if (progress) {
    progress.hidden = !preview.native || !(preview.statement_count > 1);
    progress.textContent = progress.hidden ? "" : (typeof VeqSqlI18n === "undefined"
      ? "SQL " + preview.statement_index + " / " + preview.statement_count
      : VeqSqlI18n.translate("execution_review_progress", {current:preview.statement_index, total:preview.statement_count}));
  }
  $("#federatedConfirmSummary").textContent = unverified
    ? preview.target_name + " · " + tr("影響件数は確認できません。")
    : destructive
    ? preview.target_name + " / " + operation + " · " + preview.object_names
    : typeof VeqSqlI18n === "undefined" ? "反映先：" + preview.target_name + " / " + preview.table + "　" + operation + "　対象：" + preview.rows + "件" : VeqSqlI18n.translate("preview_summary", {target:preview.target_name, table:preview.table, operation, rows:preview.rows});
  const destination = unverified ? preview.target_name : preview.target_name + " / " + (destructive ? preview.object_names : preview.table);
  $("#reviewDestination").textContent = destination;
  $("#reviewDestination").title = destination;
  $("#reviewOperation").textContent = unverified ? "SQL" : operation;
  $("#reviewCount").textContent = preview.rows === null
    ? (typeof VeqSqlI18n === "undefined" ? "不明" : VeqSqlI18n.translate("execution_review_unknown"))
    : (typeof VeqSqlI18n === "undefined" ? String(preview.rows) + "件" : VeqSqlI18n.translate("execution_review_count_value", {rows:preview.rows}));
  const reason = $("#reviewComparisonReason");
  if (reason) { reason.hidden = !unverified || !preview.comparison_reason; reason.textContent = reason.hidden ? "" : tr(String(preview.comparison_reason)); reason.title = reason.textContent; }
  $("#federatedAfterTitle").textContent = preview.native
    ? (preview.operation === "delete" ? tr("削除後は対象行がなくなります") : tr("変更後の見込み（先頭50行・50列まで）"))
    : tr(preview.operation === "delete" ? "削除対象のキー（先頭50行・50列まで）" : "反映する内容（先頭50行・50列まで）");
  // Native UPDATE previews contain the complete old row but only changed
  // columns in the prediction. Overlay those predictions on the old row so
  // both tables have identical columns and the same order.
  let afterResult = preview.native && preview.operation === "delete" ? preview.before : preview.after;
  if (preview.native && preview.operation === "update" && preview.before && preview.after &&
      preview.before.rows.length === preview.after.rows.length) {
    const names = preview.before.columns.map(name => name.toLocaleLowerCase());
    const positions = preview.after.columns.map(name => names.indexOf(name.toLocaleLowerCase()));
    if (positions.every(index => index >= 0) && new Set(positions).size === positions.length &&
        preview.before.rows.every(row => row.length === names.length) &&
        preview.after.rows.every(row => row.length === positions.length)) {
      afterResult = {...preview.after, columns: [...preview.before.columns], rows: preview.before.rows.map((row, index) => {
        const next = [...row];
        positions.forEach((position, column) => { next[position] = preview.after.rows[index][column]; });
        return next;
      })};
    }
  }
  const render = (element, result, after) => {
    element.replaceChildren();
    if (!result || !Array.isArray(result.columns) || !result.columns.length) { element.textContent = tr(preview.operation === "insert" && !result ? "新規追加" : "対象行はありません"); return; }
    const table = document.createElement("table"), head = document.createElement("thead"), header = document.createElement("tr"), body = document.createElement("tbody");
    if (table.style) table.style.minWidth = `${result.columns.length * 160}px`;
    for (const name of result.columns) { const cell = document.createElement("th"); cell.dir = "auto"; cell.textContent = name; header.appendChild(cell); }
    head.appendChild(header); table.appendChild(head);
    const shown = (value) => value.t === "Null" ? "NULL" : String(value.v ?? "");
    if (!result.rows.length) {
      const row = document.createElement("tr"), cell = document.createElement("td");
      row.className = "review-empty-row"; cell.colSpan = result.columns.length;
      cell.textContent = tr("対象行はありません"); row.appendChild(cell); body.appendChild(row);
    }
    for (const [rowIndex, row] of result.rows.entries()) {
      const tr = document.createElement("tr");
      for (const [columnIndex, value] of row.entries()) {
        const cell = document.createElement("td"); cell.dir = "auto"; cell.textContent = shown(value); cell.title = shown(value);
        if (after && preview.native && preview.operation === "delete") cell.className = "deleted-after";
        else if (after && preview.operation === "insert") cell.className = "inserted";
        else if (!after && preview.operation === "delete") cell.className = "deleted";
        else if (after && preview.operation === "update" && preview.before) {
          const originalIndex = preview.before.columns.findIndex((column) => column.toLowerCase() === result.columns[columnIndex].toLowerCase());
          if (originalIndex >= 0 && JSON.stringify(preview.before.rows[rowIndex]?.[originalIndex]) !== JSON.stringify(value)) {
            cell.className = "changed";
            const previous = preview.before.rows[rowIndex]?.[originalIndex];
            if (previous) {
              cell.title = shown(previous) + " \u2192 " + shown(value);
              const oldValue = document.createElement("del"); oldValue.className = "cell-old"; oldValue.textContent = shown(previous);
              const arrow = document.createElement("span"); arrow.className = "cell-arrow"; arrow.textContent = " \u2192 ";
              const newValue = document.createElement("ins"); newValue.className = "cell-new"; newValue.textContent = shown(value);
              cell.replaceChildren(oldValue, arrow, newValue);
            }
          }
        }
        tr.appendChild(cell);
      }
      body.appendChild(tr);
    }
    table.appendChild(body); element.appendChild(table);
  };
  if (destructive) {
    const sql = document.createElement("pre"); sql.dir = "ltr";
    sql.textContent = preview.table;
    $("#federatedBefore").replaceChildren(sql);
    $("#federatedAfter").replaceChildren();
  } else {
    const beforeResult = preview.operation === "insert" && !preview.before?.rows?.length && afterResult?.columns?.length
      ? {columns:afterResult.columns, rows:[]} : preview.before;
    render($("#federatedBefore"), beforeResult, false);
    render($("#federatedAfter"), afterResult, true);
  }
  const beforeGrid = $("#federatedBefore"), afterGrid = $("#federatedAfter");
  beforeGrid.scrollLeft = afterGrid.scrollLeft = 0;
  beforeGrid.scrollTop = afterGrid.scrollTop = 0;
  const pairedRows = preview.native && ["update", "delete"].includes(preview.operation)
    && preview.before?.rows?.length > 0 && preview.before.rows.length === afterResult?.rows?.length;
  const syncGrid = (source, target) => {
    if (target.scrollLeft !== source.scrollLeft) target.scrollLeft = source.scrollLeft;
    if (pairedRows && target.scrollTop !== source.scrollTop) target.scrollTop = source.scrollTop;
  };
  beforeGrid.onscroll = () => syncGrid(beforeGrid, afterGrid);
  afterGrid.onscroll = () => syncGrid(afterGrid, beforeGrid);
  $("#federatedAfterDetails").hidden = destructive;
  const copyTarget = $("#federatedCopyTarget");
  copyTarget.hidden = !destructive || unverified;
  copyTarget.onclick = destructive && !unverified ? () => clip(preview.object_names) : null;
  $("#federatedCountLabel").textContent = unverified
    ? tr("影響を確認できないことを了承し、RUN と入力して実行")
    : destructive
    ? tr("表示された対象名を入力して確認")
    : tr("対象件数を入力して確認");
  const expected = unverified ? preview.confirmation : destructive ? preview.object_names : String(preview.rows);
  input.inputMode = destructive ? "text" : "numeric";
  input.value = ""; input.disabled = !destructive && preview.rows < 1; submit.disabled = true;
  $("#federatedConfirmCancel").textContent = tr(input.disabled ? "閉じる" : "キャンセル");
  const productionRow = $("#productionWriteConfirmationRow"), productionCheck = $("#productionWriteConfirmation");
  const production = productionRequired ?? (typeof VeqSqlConnectionColors !== "undefined" && VeqSqlConnectionColors.get(connectionId)?.category === "production");
  if (productionRow) productionRow.hidden = !production;
  if (productionCheck) productionCheck.checked = false;
  const updateSubmit = () => { submit.disabled = input.disabled || input.value.trim() !== expected || (production && !productionCheck?.checked); };
  input.oninput = updateSubmit;
  if (productionCheck) productionCheck.onchange = updateSubmit;
  return new Promise((resolve) => {
    let done = false;
    const finish = (confirmed) => { if (done) return; done = true; dialog.onclose = null; dialog.close(); resolve(confirmed && preview.native ? input.value.trim() : confirmed); };
    $("#federatedConfirmCancel").onclick = () => finish(false);
    $("#federatedConfirmForm").onsubmit = (event) => { event.preventDefault(); if (!submit.disabled) finish(true); };
    dialog.oncancel = (event) => { event.preventDefault(); finish(false); };
    // A close event from the previous review can arrive after this review opens.
    dialog.onclose = () => { if (!dialog.open) finish(false); };
    dialog.showModal();
    if (dialog.querySelector) dialog.querySelector(".review-content").scrollTop = 0;
    input.focus();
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
    case "Int": return `<td${attr} class="num" dir="ltr">${esc(v.v)}</td>`;
    case "Float": return v.v === null ? `<td${attr} class="null">${esc(typeof VeqSqlI18n === "undefined" ? "取得不可" : VeqSqlI18n.translate("legacy_bd9f3fddb71b"))}</td>` : `<td${attr} class="num" dir="ltr">${esc(fmtNum(v.v))}</td>`;
    case "Bool": return `<td${attr}>${esc(v.v ? "true" : "false")}</td>`;
    case "Bytes": return `<td${attr} class="bin" dir="auto">${esc(typeof VeqSqlI18n === "undefined" ? `<BINARY ${v.v} bytes>` : VeqSqlI18n.translate("binary_size", {count:v.v}))}</td>`;
    default: {
      const text=String(v.v ?? "");let preview="",count=0;for(const ch of text){if(++count>160)break;preview+=ch;}
      const label=typeof VeqSqlI18n === "undefined" ? "全文を表示" : VeqSqlI18n.translate("cell_full_text");
      return `<td${attr} class="long-value"><span class="cell-preview" dir="auto">${esc(preview.replace(/\r?\n/g," ↵ "))}</span><button type="button" class="cell-more" data-long-cell aria-label="${esc(label)}" ${text.length<=64&&!/[\r\n]/.test(text)?"hidden":""}>…</button></td>`;
    }
  }
}
const GRID_ROW_HEIGHT = 26, GRID_OVERSCAN = 12;
let gridFrame = 0, gridActive = null;
const resultKeyLookups = new WeakMap();
const pendingResultKeyLookups = new Map();
async function waitForResultKeyLookup(cid, timeoutMs = 5000, cancelled = new Promise(() => {})) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const pending = [...(pendingResultKeyLookups.get(cid) || []), ...(typeof pendingBackgroundMetadata === "undefined" ? [] : pendingBackgroundMetadata.get(cid) || [])];
    if (!pending.length) return true;
    const remaining = deadline - Date.now();
    if (remaining <= 0) return false;
    let timer;
    try {
      if (!await Promise.race([
        Promise.allSettled(pending).then(() => true),
        cancelled.then(() => false),
        new Promise(resolve => { timer = setTimeout(() => resolve(false), remaining); }),
      ])) return false;
    } finally { clearTimeout(timer); }
  }
}
function paintResultKeys(grid, keys) {
  for (const th of grid.table.querySelectorAll("th[data-col]")) {
    const marks = keys[Number(th.dataset.col)] || [];
    const titles = [];
    for (const [selector, primary, labelKey] of [
      [".grid-column-key", true, "grid_primary_key"], [".grid-column-index", false, "grid_index_key"],
    ]) {
      const badge = th.querySelector(selector);
      const label = VeqSqlI18n.translate(labelKey);
      const details = marks.filter(mark => mark.primary === primary).map(mark =>
        `${label}: ${mark.table} · ${mark.name}${mark.position == null ? "" : ` (#${mark.position})`}`);
      badge.hidden = details.length === 0;
      badge.title = details.join("\n");
      badge.setAttribute("aria-label", badge.title);
      titles.push(...details);
    }
    if (titles.length) th.title = titles.join("\n");
    else th.removeAttribute("title");
  }
}
function loadResultKeys(grid, outcome) {
  if (typeof T === "undefined" || !T || !outcome.statement || !outcome.connectionId || outcome.federated || hasForeignResults(grid.tab)) return;
  let request = resultKeyLookups.get(outcome);
  if (!request) {
    if (S.tabs?.some(tab => tab.conn === outcome.connectionId && runningTabs.has(tab))) return;
    request = invoke("result_key_metadata", {id:outcome.connectionId, statement:outcome.statement, columns:grid.result.columns}).catch(() => null);
    resultKeyLookups.set(outcome, request);
    let pending = pendingResultKeyLookups.get(outcome.connectionId);
    if (!pending) pendingResultKeyLookups.set(outcome.connectionId, pending = new Set());
    pending.add(request);
    request.finally(() => { pending.delete(request); if (!pending.size && pendingResultKeyLookups.get(outcome.connectionId) === pending) pendingResultKeyLookups.delete(outcome.connectionId); });
  }
  request.then(keys => {
    if (gridActive !== grid || !Array.isArray(keys) || keys.length !== grid.result.columns.length) return;
    paintResultKeys(grid, keys);
  });
}
function activeGridSelection(grid) {
  const selection = grid.tab.gridSelection;
  return selection?.result === grid.resultIndex ? selection : null;
}
function addGridRange(ranges, range) {
  const merged = [];
  for (const current of [...ranges, range].sort((a,b) => a.first - b.first)) {
    const previous = merged.at(-1);
    if (previous && current.first <= previous.end) previous.end = Math.max(previous.end, current.end);
    else merged.push({...current});
  }
  return merged;
}
function gridRangeContains(ranges, index) {
  return ranges?.some(({first, end}) => index >= first && index < end);
}
function selectGridAxis(grid, axis, index, extend, additive = false) {
  const selection = {...activeGridSelection(grid), result:grid.resultIndex};
  selection.cells = [];
  if (axis === "row") {
    const previous = selection.rows;
    const anchor = extend ? previous?.anchor ?? index : index;
    const range = {first:Math.min(anchor,index), end:Math.max(anchor,index)+1};
    let ranges = [range];
    if (additive && previous?.ranges.length) {
      if (!extend && gridRangeContains(previous.ranges, index)) {
        ranges = previous.ranges.flatMap(({first,end}) => index < first || index >= end
          ? [{first,end}] : [{first,end:index}, {first:index+1,end}].filter(r => r.first < r.end));
      } else {
        ranges = addGridRange(previous.ranges, range);
      }
    }
    selection.rows = {anchor, ranges};
  } else {
    const previous = selection.columnRange;
    const anchor = extend && grid.columns.includes(previous?.anchor) ? previous.anchor : index;
    const a = grid.columns.indexOf(anchor), b = grid.columns.indexOf(index);
    const chosen = new Set(additive ? previous?.columns : []);
    const visibleSelection = previous?.columns.filter(column => grid.columns.includes(column));
    const toggle = additive ? chosen.has(index) : visibleSelection?.length === 1 && visibleSelection[0] === index;
    if (!extend && toggle) chosen.delete(index);
    else for (const column of grid.columns.slice(Math.min(a,b), Math.max(a,b)+1)) chosen.add(column);
    selection.columnRange = {anchor, columns:grid.columns.filter(column => chosen.has(column))};
  }
  grid.tab.gridSelection = selection;
  paintGridRows();
}
function selectGridCell(grid, row, column, additive = false) {
  const previous = activeGridSelection(grid);
  const cells = additive ? [...(previous?.cells || [])] : [];
  const found = cells.findIndex(cell => cell.row === row && cell.column === column);
  if (found >= 0) cells.splice(found, 1); else cells.push({row, column});
  grid.tab.gridSelection = {result:grid.resultIndex, cells};
  paintGridRows();
}
function selectedGridBounds(grid, row, headerColumn) {
  const selection = activeGridSelection(grid);
  const ranges = selection?.rows?.ranges;
  const columns = grid.columns.filter(index => selection?.columnRange?.columns.includes(index));
  return {
    ranges:ranges?.length ? ranges : row == null ? [{first:0,end:grid.result.rows.length}] : [{first:row,end:row+1}],
    columns:columns.length ? columns : headerColumn == null ? grid.columns : [headerColumn],
  };
}
function gridWidths(result) {
  const canvas = document.createElement("canvas"), ctx = canvas.getContext("2d");
  if (ctx) ctx.font = `12.5px ${getComputedStyle(document.body).getPropertyValue("--mono")}`;
  const widths = result.columns.map((name) => Math.min(460, Math.max(80, (ctx ? ctx.measureText(String(name).slice(0, 120)).width : String(name).length * 8) + 28)));
  const samples = Math.min(result.rows.length, 1000, Math.max(1, Math.floor(50000 / Math.max(1, result.columns.length))));
  for (let i = 0; i < samples; i++) for (let j = 0; j < result.columns.length; j++) {
    const value = result.rows[i]?.[j]; if (!value) continue;
    const text = value.t === "Null" ? "NULL" : value.t === "Bytes" ? (typeof VeqSqlI18n === "undefined" ? `<BINARY ${value.v} bytes>` : VeqSqlI18n.translate("binary_size", {count:value.v})) : String(value.v ?? "");
    widths[j] = Math.min(460, Math.max(widths[j], (ctx ? ctx.measureText(text.slice(0, 120)).width : text.length * 8) + 28));
  }
  return widths.map(Math.ceil);
}
function paintGridRows() {
  gridFrame = 0;
  if (!gridActive) return;
  const { wrap, table, body, result } = gridActive;
  if (!table.isConnected) return;
  const headerHeight = table.tHead?.offsetHeight || 0;
  const tableTop = table.getBoundingClientRect().top - wrap.getBoundingClientRect().top + wrap.scrollTop;
  const offset = Math.max(0, wrap.scrollTop - tableTop - headerHeight);
  const start = Math.max(0, Math.floor(offset / GRID_ROW_HEIGHT) - GRID_OVERSCAN);
  const count = Math.ceil(wrap.clientHeight / GRID_ROW_HEIGHT) + 2 * GRID_OVERSCAN;
  const end = Math.min(result.rows.length, start + count);
  const spacer = (height) => height ? `<tr class="virtual-spacer" aria-hidden="true"><td colspan="${(gridActive.columns || result.columns).length + 1}" style="height:${height}px"></td></tr>` : "";
  const selected = activeGridSelection(gridActive);
  const rowRanges = selected?.rows?.ranges;
  const selectedColumns = new Set(selected?.columnRange?.columns || []);
  const selectedCells = new Set((selected?.cells || []).map(({row,column}) => `${row}:${column}`));
  const columns = gridActive.columns || result.columns.map((_,i)=>i);
  for (const header of table.tHead?.querySelectorAll?.("th[data-col]") || []) {
    header.classList.toggle("grid-axis-selected", selectedColumns.has(Number(header.dataset.col)));
  }
  body.innerHTML = spacer(start * GRID_ROW_HEIGHT) + result.rows.slice(start, end).map((row, i) => {
    const index = start + i;
    const rowSelected = gridRangeContains(rowRanges, index);
    const cells = columns.map((j) => {
      const html = cell(row[j], j);
      const classes = [selectedColumns.has(j) ? "grid-axis-selected" : "", selectedCells.has(`${index}:${j}`) ? "grid-cell-selected" : ""].filter(Boolean).join(" ");
      if (!classes) return html;
      return html.includes(' class="') ? html.replace(' class="', ` class="${classes} `) : html.replace("<td", `<td class="${classes}"`);
    }).join("");
    return `<tr data-row="${index}"${rowSelected ? ' class="grid-row-selected" aria-selected="true"' : ""}><td class="rn">${index + 1}</td>${cells}</tr>`;
  }).join("") + spacer((result.rows.length - end) * GRID_ROW_HEIGHT);
  if(typeof updateCellOverflow === "function") updateCellOverflow(body);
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
    const label = typeof VeqSqlI18n === "undefined" ? "実行計画" : VeqSqlI18n.translate("plan_view_title");
    return {label, title:label};
  }
  const comment = resultComment(outcome.statement), chars = Array.from(comment), short = chars.length > 24 ? chars.slice(0, 24).join("") + "…" : comment;
  const fallback = typeof VeqSqlI18n === "undefined" ? `結果 ${number}` : VeqSqlI18n.translate("result", {number});
  return { label: short || fallback, title: comment || fallback };
}
function updateCellOverflow(body) {
  body.querySelectorAll?.("td.long-value").forEach(td=>{
    const preview=td.querySelector(".cell-preview"),button=td.querySelector(".cell-more");
    if(button?.hidden && preview && preview.scrollWidth>preview.clientWidth)button.hidden=false;
  });
}
function showCellText(value,title,result,direction="auto") {
  const dlg=$("#cellTextDlg");if(!dlg)return;
  $("#cellTextTitle").textContent=title;
  $("#cellTextValue").dir=direction === "ltr" ? "ltr" : "auto";
  $("#cellTextValue").textContent=String(value.v ?? "");
  $("#cellTextNotice").textContent=result.truncated||result.warnings?.length ? (typeof VeqSqlI18n === "undefined" ? "取得結果に上限・警告があります。ここには取得できた値を表示します。" : VeqSqlI18n.translate("cell_result_warning")) : "";
  if(!dlg.open)dlg.showModal();
}
function renderExecutionPlan(outcome,wrap,info) {
  if(globalThis.VeqSqlExecutionPlan) {
    const cid=outcome.connectionId || curTab()?.conn;
    const config=typeof conn === "function"?conn(cid):null;
    const openDraft=(title,sql)=>{newTab(title,sql,cid);return curTab();};
    const display=VeqSqlExecutionPlan.render(outcome,wrap,info,VeqSqlExecutionPlan.kindOf(config),outcome.statement,openDraft);
    const tab=curTab();if(outcome.connectionId===tab.conn)globalThis.VeqSqlPlanAdvisor?.render(display.advice,tab,outcome,S.tabs,openDraft);
    return display;
  }
  wrap.classList.add("plan-view");
  const r=outcome.result, size=100;let page=0;
  const panel=document.createElement("section");panel.className="execution-plan-panel";
  panel.innerHTML='<div class="plan-toolbar"><strong></strong><span class="plan-page"></span><button type="button" class="plan-prev soft">‹</button><button type="button" class="plan-next soft">›</button></div><pre class="execution-plan-text" tabindex="0"></pre>';
  wrap.appendChild(panel);
  panel.querySelector("strong").textContent=typeof VeqSqlI18n==="undefined"?"実行計画":VeqSqlI18n.translate("plan_view_title");
  const text=panel.querySelector("pre"),prev=panel.querySelector(".plan-prev"),next=panel.querySelector(".plan-next"),label=panel.querySelector(".plan-page");
  const format=value=>{
    if(value.t==="Null")return "NULL";if(value.t==="Bytes")return typeof VeqSqlI18n === "undefined" ? `<BINARY ${value.v} bytes>` : VeqSqlI18n.translate("binary_size", {count:value.v});
    const raw=String(value.v??"");
    if(raw.length<=1000000 && /^[\s]*[\[{]/.test(raw)){try{return JSON.stringify(JSON.parse(raw),null,2);}catch{}}
    return raw.replace(/>\s*</g,">\n<");
  };
  const paint=()=>{
    const start=page*size,end=Math.min(r.rows.length,start+size);
    text.textContent=r.rows.slice(start,end).map((row,n)=>r.columns.length===1?format(row[0]):`# ${start+n+1}\n`+r.columns.map((c,i)=>`${c}: ${format(row[i])}`).join("\n")).join("\n\n");
    label.textContent=`${r.rows.length?start+1:0}–${end} / ${r.rows.length}`;prev.disabled=page===0;next.disabled=end>=r.rows.length;text.scrollTop=0;
  };
  prev.onclick=()=>{if(page>0){page--;paint();}};next.onclick=()=>{if((page+1)*size<r.rows.length){page++;paint();}};
  info.textContent=typeof VeqSqlI18n==="undefined"?`実行計画 · ${r.rows.length} 行 · ${r.elapsed_ms||0} ms`:VeqSqlI18n.translate("plan_view_info",{count:r.rows.length,ms:r.elapsed_ms||0});paint();
}
function renderResults() {
  const t = curTab(), tabs = $("#resTabs"), wrap = $("#gridWrap"), info = $("#resInfo"); tabs.innerHTML = ""; info.innerHTML = ""; wrap.innerHTML = "";
  const whereBar = $("#resultWhereBar"), whereInput = $("#resultWhereInput");
  const whereOutcome = !t.logActive && t.evidenceIndex == null ? t.outcomes[t.rtab] : null;
  if (whereBar && whereInput) {
    whereBar.hidden = !canFilterResult(whereOutcome);
    whereInput.value = whereOutcome?.whereDraft || "";
    whereInput.disabled = false;
    $("#resultWhereApply").disabled = whereInput.disabled;
    $("#resultWhereClear").disabled = !(whereOutcome?.whereDraft || whereOutcome?.whereApplied);
  }
  const locale = typeof VeqSqlI18n === "undefined" ? undefined : VeqSqlI18n.getLanguage();
  const elapsed = $("#resElapsed");
  if (elapsed) {
    const compared = t.evidenceIndex != null ? evidence.pairs[t.evidenceIndex] : null;
    const selected = !t.logActive ? t.outcomes[t.rtab] : null;
    const result = compared?.tabId === t.id ? compared.after : selected?.status === "ok" ? selected.result : null;
    const ms = result?.elapsed_ms;
    const label = selected?.executionPlan && !compared
      ? (typeof VeqSqlI18n === "undefined" ? "計画取得時間" : VeqSqlI18n.translate("plan_elapsed_time"))
      : (typeof VeqSqlI18n === "undefined" ? "実行時間" : VeqSqlI18n.translate("elapsed_time"));
    elapsed.hidden = typeof ms !== "number" || !Number.isFinite(ms) || ms < 0;
    elapsed.textContent = elapsed.hidden ? "" : `${label}: ${ms.toLocaleString(locale)} ms`;
  }
  const totalElapsed = $("#resTotalElapsed");
  if (totalElapsed) {
    const measured = t.outcomes.filter(o => o.status === "ok" && typeof o.result?.elapsed_ms === "number" && Number.isFinite(o.result.elapsed_ms) && o.result.elapsed_ms >= 0);
    const sum = measured.reduce((n,o) => n + o.result.elapsed_ms, 0);
    const label = typeof VeqSqlI18n === "undefined" ? "合計" : VeqSqlI18n.translate("total_elapsed_time");
    const unknown = typeof VeqSqlI18n === "undefined" ? "不明" : VeqSqlI18n.translate("result_source_unknown");
    totalElapsed.hidden = !t.outcomes.length;
    totalElapsed.textContent = !t.outcomes.length ? "" : measured.length === t.outcomes.length ? `${label}: ${sum.toLocaleString(locale)} ms` : `${label}: ${unknown}`;
    totalElapsed.title = typeof VeqSqlI18n === "undefined" ? "今回実行したSQL群の計測時間の合計（更新系も含む）。計測されていない文がある場合は不明と表示します。" : VeqSqlI18n.translate("total_elapsed_tip");
  }
  wrap.classList.remove("evidence-view", "plan-view");
  if (gridFrame) cancelAnimationFrame(gridFrame); gridFrame = 0; gridActive = null; wrap.scrollTop = 0; wrap.scrollLeft = 0;
  if (!t.outcomes.length) { const title = typeof VeqSqlI18n === "undefined" ? "結果はまだありません" : VeqSqlI18n.translate("no_results_title"), help = typeof VeqSqlI18n === "undefined" ? "F5 で実行 / ツリーのテーブルをダブルクリック" : VeqSqlI18n.translate("no_results_help"); wrap.innerHTML = `<div class="empty"><div><b>${esc(title)}</b>${esc(help)}</div></div>`; return; }
  const log = document.createElement("button"); log.className = `rtab rtab-log ${t.logActive && t.evidenceIndex == null ? "active" : ""}`; log.textContent = typeof VeqSqlI18n === "undefined" ? "実行結果ログ" : VeqSqlI18n.translate("result_log"); log.onclick = () => { t.logActive = true; t.evidenceIndex = null; renderResults(); renderChrome(); }; tabs.appendChild(log);
  let resultNumber = 0;
  t.outcomes.forEach((o, i) => {
    if (o.status !== "ok" || !o.result.columns.length) return;
    const b = document.createElement("button"), name = resultTabLabel(o, ++resultNumber); b.className = `rtab ${!t.logActive && t.evidenceIndex == null && i === t.rtab ? "active" : ""}`;
    b.textContent = name.label; b.title = name.title; b.onclick = () => { t.logActive = false; t.evidenceIndex = null; t.rtab = i; renderResults(); renderChrome(); }; tabs.appendChild(b);
    if (!o.executionPlan && !globalThis.VeqSqlExecutionPlan?.isPlan(o)) globalThis.VeqSqlResultColumns?.attachMenu(tabs, b, {
      result:o.result, onSelect:b.onclick, onChange:() => renderResults(),
      canSave:() => resultForSaving(t) === o.result,
      onSave:() => guard(() => globalThis.VeqSqlOpenSavedResult?.(t, i, o.result)),
    });
  });
  const comparisonIndices = [];
  const selectComparison = (index) => {
    t.evidenceIndex = index;
    t.logActive = false;
    renderResults();
    renderChrome();
  };
  evidence.pairs.forEach((pair, index) => {
    if (pair.tabId !== t.id) return;
    const number = comparisonIndices.push(index);
    const button = document.createElement("button");
    button.className = `rtab ${t.evidenceIndex === index ? "active" : ""}`;
    button.textContent = typeof VeqSqlI18n === "undefined" ? `比較 ${number}` : VeqSqlI18n.translate("comparison", {number});
    button.title = pair.title;
    button.onclick = () => selectComparison(index);
    tabs.appendChild(button);
    globalThis.VeqSqlResultColumns?.attachMenu(tabs, button, {result:pair.before, owner:pair, onSelect:button.onclick, onChange:renderResults});
  });
  const comparisonPosition = comparisonIndices.indexOf(t.evidenceIndex);
  if (comparisonPosition >= 0) return renderEvidence(evidence.pairs[t.evidenceIndex], wrap, info,
    {indices:comparisonIndices, position:comparisonPosition, select:selectComparison});
  if (t.logActive) {
    wrap.innerHTML = t.outcomes.map((o, i) => {
      const item = typeof VeqSqlI18n === "undefined" ? `${i + 1}件目` : VeqSqlI18n.translate("log_item", {number:i + 1});
      if (o.status === "err") return `<div class="banner err">${esc(item)}: ${errorMessageHtml(o.message)}</div>`;
      const count = o.result.columns.length ? o.result.rows.length : o.result.affected;
      const summary = !o.result.columns.length && o.result.affected_unknown ? (typeof VeqSqlI18n === "undefined" ? "影響行数を取得できません" : VeqSqlI18n.translate("affected_unknown")) : typeof VeqSqlI18n === "undefined" ? (o.result.columns.length ? `${count}行を取得` : `${count}行に影響`) : VeqSqlI18n.translate(o.result.columns.length ? "retrieved_rows" : "affected_rows", {count, suffix:count === 1 ? "" : "s"});
      return `<div class="banner ${o.result.warnings?.length ? "warn" : "ok"}">${esc(item)}: ${esc(summary)}（${esc(o.result.elapsed_ms)} ms）${o.result.warnings?.length ? `<br>${o.result.warnings.map((warning) => esc(typeof VeqSqlI18n === "undefined" ? warning : VeqSqlI18n.translateText(warning))).join("<br>")}` : ""}</div>`;
    }).join("");
    return;
  }
  const o = t.outcomes[t.rtab];
  if (o.status === "err") { wrap.innerHTML = `<div class="banner err">${errorMessageHtml(o.message)}</div>`; return; }
  const r = o.result;
  const isPlan=globalThis.VeqSqlExecutionPlan?.isPlan(o) || o.executionPlan || /^\s*EXPLAIN\b/i.test(o.statement || "");
  if (!isPlan && o.connectionId === t.conn) globalThis.VeqSqlPlanAdvisor?.render(wrap, t, o, S.tabs, (title, sql) => {
    newTab(title, sql, t.conn);
    return curTab();
  });
  const count = r.columns.length ? r.rows.length : r.affected;
  const summary = !r.columns.length && r.affected_unknown ? (typeof VeqSqlI18n === "undefined" ? "影響行数を取得できません" : VeqSqlI18n.translate("affected_unknown")) : typeof VeqSqlI18n === "undefined" ? (r.columns.length ? `${count} 行` : `${count} 行に影響`) : VeqSqlI18n.translate(r.columns.length ? "result_rows" : "affected_rows", {count, suffix:count === 1 ? "" : "s"});
  const truncated = typeof VeqSqlI18n === "undefined" ? "上限で打ち切り" : VeqSqlI18n.translate("truncated");
  info.innerHTML = `<span class="pill">${esc(summary)}</span>${r.truncated ? `<span class="pill warn">${esc(truncated)}</span>` : ""}`;
  const warnings = r.warnings || [];
  if (warnings.length) wrap.insertAdjacentHTML("beforeend", `<div class="banner warn">⚠ ${warnings.map((warning) => esc(typeof VeqSqlI18n === "undefined" ? warning : VeqSqlI18n.translateText(warning))).join("<br>")}</div>`);
  if (!r.columns.length) return wrap.insertAdjacentHTML("beforeend", `<div class="banner ok">${esc(summary)}</div>`);
  if (isPlan) return renderExecutionPlan(o, wrap, info);
  const visibleColumns = globalThis.VeqSqlResultColumns?.indices(r) || r.columns.map((_,i)=>i);
  const allWidths = gridWidths(r), widths = visibleColumns.map(i=>globalThis.VeqSqlResultColumns?.width?.(r, r, i, allWidths[i]) ?? allWidths[i]), tableWidth = 60 + widths.reduce((sum, width) => sum + width, 0);
  const indexIcon = typeof sv === "function" ? sv('<path d="M5 4h9M5 8h9M5 12h9M2 4h.1M2 8h.1M2 12h.1"/>',11) : "";
  wrap.insertAdjacentHTML("beforeend", `<table class="grid" style="width:${tableWidth}px"><colgroup><col style="width:60px">${widths.map((width) => `<col style="width:${width}px">`).join("")}</colgroup><thead><tr><th class="rn">#</th>${visibleColumns.map((i) => `<th data-col="${i}"><span class="grid-column-name"><span class="grid-column-key" hidden>PK</span><span class="grid-column-index" hidden>${indexIcon}</span>${esc(r.columns[i])}</span></th>`).join("")}</tr></thead><tbody></tbody></table>`);
  const table = wrap.querySelector("table.grid");
  globalThis.VeqSqlResultColumns?.bindHeader?.(table, r, r, renderResults);
  gridActive = { wrap, table, body: table.tBodies[0], result: r, tab: t, resultIndex: t.rtab, columns:visibleColumns };
  const shownGrid = gridActive;
  if (typeof loadResultKeys === "function") loadResultKeys(shownGrid, o);
  Promise.resolve(numericWarnings(r)).then((numbers) => {
    if (gridActive === shownGrid && numbers.length) wrap.insertAdjacentHTML("afterbegin", `<div class="banner warn">⚠ ${numbers.map(warning => esc(typeof VeqSqlI18n === "undefined" ? warning : VeqSqlI18n.translateText(warning))).join("<br>")}</div>`);
  });
  paintGridRows();
}
function renderEvidencePager(pair, wrap, {indices, position, select}) {
  if (indices.length < 2) return;
  const tr = (key, fallback, values) => typeof VeqSqlI18n === "undefined" ? fallback : VeqSqlI18n.translate(key, values);
  const pager = document.createElement("div");
  pager.className = "evidence-pager";
  const positionLabel = document.createElement("span");
  positionLabel.className = "evidence-position";
  positionLabel.setAttribute("aria-live", "polite");
  const current = position + 1, total = indices.length;
  positionLabel.textContent = `${tr("comparison_progress", `比較 ${current} / ${total}`, {current, total})} · ${pair.title}`;
  positionLabel.title = pair.sql || pair.title;
  const arrow = (step, direction, symbol, label) => {
    const button = document.createElement("button");
    const destination = position + step;
    button.type = "button";
    button.className = `soft evidence-page-${direction}`;
    button.textContent = symbol;
    button.title = label;
    button.setAttribute("aria-label", label);
    button.disabled = indices[destination] === undefined;
    button.onclick = () => {
      if (button.disabled) return;
      select(indices[destination]);
      const next = wrap.querySelector(`.evidence-page-${direction}:enabled`) || wrap.querySelector(".evidence-pager button:enabled");
      next?.focus();
    };
    return button;
  };
  pager.append(
    arrow(-1, "previous", "‹", tr("comparison_previous", "前の比較結果")),
    positionLabel,
    arrow(1, "next", "›", tr("comparison_next", "次の比較結果")),
  );
  wrap.appendChild(pager);
}
function renderEvidence(pair, wrap, info, navigation) {
  wrap.classList.add("evidence-view");
  if (navigation) renderEvidencePager(pair, wrap, navigation);
  const tr = (key, fallback) => typeof VeqSqlI18n === "undefined" ? fallback : VeqSqlI18n.translate(key) || fallback;
  info.textContent = "";
  const pairs = pair.order || pair.before.rows.map((_, before) => ({ before, after: pair.comparison.before[before].counterpart }));
  if (!pair.order) pair.comparison.after.forEach((mark, after) => { if (mark.counterpart == null) pairs.push({ before: null, after }); });
  const shown = [];
  for (const group of pairs) {
    if (group.before == null) shown.push({before:false,index:group.after,state:"added"});
    else if (group.after == null) shown.push({before:true,index:group.before,state:"deleted"});
    else if (pair.comparison.before[group.before].changed.some(Boolean)) {
      shown.push({before:true,index:group.before,state:"before"}, {before:false,index:group.after,state:"after"});
    } else if (!pair.differencesOnly) shown.push({before:true,index:group.before,state:"same"});
  }
  const labels = {same:tr("diff_same","同一"),before:`* ${tr("before","変更前")}`,after:`* ${tr("after","変更後")}`,added:`+ ${tr("diff_added","追加")}`,deleted:`− ${tr("diff_deleted","削除")}`};
  const pane = document.createElement("section"); pane.className = "evidence-pane";
  const beforeWidths = gridWidths(pair.before), afterWidths = gridWidths(pair.after);
  const columns = globalThis.VeqSqlResultColumns?.indices(pair.before,pair) || pair.before.columns.map((_,i)=>i);
  const widths = columns.map(i => {
    const auto = Math.max(beforeWidths[i], afterWidths[i]);
    return globalThis.VeqSqlResultColumns?.width?.(pair.before, pair, i, auto) ?? auto;
  });
  const tableWidth = 194 + widths.reduce((sum, width) => sum + width, 0);
  pane.innerHTML = `<div class="evidence-tools"><label class="check"><input class="evidence-only" type="checkbox" ${pair.differencesOnly ? "checked" : ""}> ${esc(tr("diff_only","差分のある行のみ"))}</label><span class="hint">${esc(shown.length)} ${esc(tr("diff_display_rows","表示行"))}</span></div><div class="evidence-scroll"><table class="grid" style="width:${tableWidth}px"><colgroup><col style="width:134px"><col style="width:60px">${widths.map((width) => `<col style="width:${width}px">`).join("")}</colgroup><thead><tr><th>${esc(tr("diff_status","状態"))}</th><th class="rn">#</th>${columns.map((i) => `<th data-col="${i}">${esc(pair.before.columns[i])}</th>`).join("")}</tr></thead><tbody></tbody></table></div>`;
  wrap.appendChild(pane);
  const toggle = pane.querySelector(".evidence-only");
  if (toggle?.addEventListener) toggle.addEventListener("change", () => { pair.differencesOnly = toggle.checked; renderResults(); });
  const scroll = pane.querySelector(".evidence-scroll"), table = pane.querySelector("table"), body = table.tBodies[0];
  globalThis.VeqSqlResultColumns?.bindHeader?.(table, pair.before, pair, renderResults);
  const rowCount = shown.length;
  const paint = () => {
    const header = table.tHead?.offsetHeight || 0, start = Math.max(0, Math.floor(Math.max(0, scroll.scrollTop - header) / GRID_ROW_HEIGHT) - GRID_OVERSCAN);
    const end = Math.min(rowCount, start + Math.ceil(scroll.clientHeight / GRID_ROW_HEIGHT) + 2 * GRID_OVERSCAN);
    const spacer = (height) => height ? `<tr class="virtual-spacer" aria-hidden="true"><td colspan="${columns.length + 2}" style="height:${height}px"></td></tr>` : "";
    const rows = [];
    for (let i = start; i < end; i++) {
      const item=shown[i], result=item.before ? pair.before : pair.after;
      const mark=item.before ? pair.comparison.before[item.index] : pair.comparison.after[item.index];
      const cells=columns.map((col)=>{
        const value=result.rows[item.index][col];
        const cls=(item.state === "before" || item.state === "after") && mark.changed[col] ? "diff-changed" : item.state === "added" ? "diff-added" : item.state === "deleted" ? "diff-deleted" : "";
        const html=cell(value,col);return !cls ? html : html.includes(' class="') ? html.replace(' class="',` class="${cls} `) : html.replace("<td",`<td class="${cls}"`);
      }).join("");
      rows.push(`<tr class="evidence-${item.state}" data-source-row="${item.index}" data-source-side="${item.before ? "before" : "after"}"><td class="evidence-side">${esc(labels[item.state])}</td><td class="rn">${i+1}</td>${cells}</tr>`);
    }
    body.innerHTML=spacer(start*GRID_ROW_HEIGHT)+rows.join("")+spacer((rowCount-end)*GRID_ROW_HEIGHT);
    if(typeof updateCellOverflow === "function")updateCellOverflow(body);
  };
  let frame=0;scroll.addEventListener("scroll",()=>{if(!frame)frame=requestAnimationFrame(()=>{frame=0;paint();});});paint();
}
$("#gridWrap").addEventListener("scroll", () => { if (gridActive && !gridFrame) gridFrame = requestAnimationFrame(paintGridRows); });
$("#gridWrap").addEventListener("click", (e) => {
  if(e.target.closest("[data-long-cell]")) {
    const td=e.target.closest("td[data-col]"),tr=td?.closest("tr"),col=Number(td?.dataset.col);if(!td||!tr||!Number.isInteger(col))return;
    let result,row;
    if(gridActive){result=gridActive.result;row=Number(tr.dataset.row);}
    else {const tab=curTab(),pair=evidence.pairs[tab.evidenceIndex];if(!pair||pair.tabId!==tab.id)return;result=tr.dataset.sourceSide==="before"?pair.before:pair.after;row=Number(tr.dataset.sourceRow);}
    const value=result?.rows[row]?.[col];if(value)showCellText(value,`${result.columns[col]} · #${row+1}`,result);return;
  }
  if (!gridActive || e.target.closest(".grid-column-resize")) return;
  const header = e.target.closest("th[data-col]");
  const additive = e.ctrlKey || e.metaKey;
  if (header) return selectGridAxis(gridActive, "column", Number(header.dataset.col), e.shiftKey, additive);
  const row = e.target.closest("tr[data-row]");
  if (!row) return;
  const rowIndex = Number(row.dataset.row), cell = e.target.closest("td[data-col]");
  if (cell) return selectGridCell(gridActive, rowIndex, Number(cell.dataset.col), additive);
  if (e.target.closest("td.rn")) selectGridAxis(gridActive, "row", rowIndex, e.shiftKey, additive);
});
$("#gridWrap").addEventListener("contextmenu", (event) => {
  const grid = gridActive, tab = curTab();
  if (!grid || grid.tab !== tab || !grid.table.contains(event.target) ||
      runActivity.has(tab) || hasForeignResults(tab)) return;
  const outcome = tab.outcomes[grid.resultIndex];
  if (outcome?.status !== "ok" || outcome.result !== grid.result) return;
  event.preventDefault();
  const cell = event.target.closest("[data-col]");
  const rowNode = event.target.closest("tr[data-row]");
  const row = rowNode ? Number(rowNode.dataset.row) : null, col = cell ? Number(cell.dataset.col) : null;
  const headerColumn = event.target.closest("th[data-col]") ? col : null;
  const rowHeader = event.target.closest("td.rn");
  if (row != null && col != null && !activeGridSelection(grid)?.cells?.some(cell => cell.row === row && cell.column === col)) {
    selectGridCell(grid, row, col, false);
  } else if (row != null && rowHeader && !gridRangeContains(activeGridSelection(grid)?.rows?.ranges, row)) {
    selectGridAxis(grid, "row", row, false);
  } else if (headerColumn != null && !activeGridSelection(grid)?.columnRange?.columns.includes(headerColumn)) {
    selectGridAxis(grid, "column", headerColumn, false);
  }
  const selection = typeof activeGridSelection === "function" ? activeGridSelection(grid) : null;
  const copy = (scope) => () => copyResult(tab, scope, row, col, grid.columns, outcome, selection);
  const bounds = typeof selectedGridBounds === "function"
    ? selectedGridBounds(grid, row, headerColumn) : null;
  const sqlItems = ["INSERT", "UPDATE", "DELETE"].map(operation => ({
    menuKey:"result_copy_dml", params:{operation},
    disabled:!bounds?.ranges.some(({first,end}) => first < end) || grid.result.truncated || !outcome.statement || outcome.federated,
    fn:() => copyGridSql(grid, outcome, bounds, operation),
  }));
  showMenu(event.clientX, event.clientY, [
    {menuKey:"result_where_add", disabled:row == null || col == null || !canFilterResult(outcome) || grid.result.columns.filter(name => name.toLowerCase() === grid.result.columns[col]?.toLowerCase()).length !== 1,
      fn:() => guard(async () => {
        let clause;
        try { clause = globalThis.VeqSqlResultFilter.predicate(grid.result.columns[col], grid.result.rows[row][col], identifierDialect(tab.conn)); }
        catch { throw new Error(VeqSqlI18n.translate("result_where_unsupported")); }
        outcome.whereDraft = globalThis.VeqSqlResultFilter.append(outcome.whereDraft || "", clause);
        setResultWhereOpen(true);
        renderResults();
        applyResultWhere();
      })},
    "-",
    {menuKey:"result_copy_cell", disabled:row == null || col == null, fn:copy("cell")},
    {menuKey:"result_copy_row", disabled:row == null && !selection?.rows?.ranges.length, fn:copy("row")},
    {menuKey:"result_copy_column", disabled:col == null && !selection?.columnRange?.columns.length, fn:copy("column")},
    {menuKey:"result_copy_table", fn:copy("all")},
    "-",
    ...sqlItems,
    "-",
    {menuKey:"result_register_veqsql", disabled:resultForSaving(tab) !== grid.result,
      fn:() => globalThis.VeqSqlOpenSavedResult?.(tab, grid.resultIndex, grid.result)},
    {menuKey:"result_save_sql", disabled:grid.result.truncated, fn:() => saveResultSql(grid, outcome)},
    {menuKey:"result_save_html", fn:() => exportCurrentResult("html", tab, grid.resultIndex, outcome)},
  ]);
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
  const columns = Array.isArray(sort) ? sort : [sort];
  const getRow = (group) => group.after == null ? before.rows[group.before] : after.rows[group.after];
  const compare = (a, b) => {
    const left = getRow(a), right = getRow(b);
    for (const {column, descending, nulls_first} of columns) {
      const a = left[column], b = right[column];
      if (typeof nulls_first === "boolean" && (a.t === "Null") !== (b.t === "Null")) {
        return (a.t === "Null") === nulls_first ? -1 : 1;
      }
      const order = compareEvidenceValues(a, b);
      if (order) return descending ? -order : order;
    }
    return 0;
  };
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
function resultForSaving(tab) {
  const outcome = tab.outcomes[tab.rtab];
  if (runActivity.has(tab) || tab.logActive || tab.evidenceIndex != null || hasForeignResults(tab) ||
      outcome?.status !== "ok" || !outcome.result.columns.length || outcome.result.truncated) return null;
  return outcome.result;
}

async function refreshSavedResultTree() {
  const cid = SAVED_RESULTS_ID, base = pk(cid, SAVED_RESULTS_TABLES);
  for (const key of S.kids.keys()) if (key.startsWith(base + "/")) S.kids.delete(key);
  invalidateSchema(cid);
  await connectConn(cid);
  S.exp.add(pk(cid, []));
  await loadKids(cid, SAVED_RESULTS_TABLES, true);
}

async function removeSavedResult(path) {
  const name = path.at(-1).slice("table:".length);
  const message = VeqSqlI18n.translate("saved_result_delete_detail", {name});
  if (await fileChoice("保存したテーブルを削除…", message, [[null, "キャンセル"], ["delete", "削除"]]) !== "delete") return;
  await invoke("delete_saved_result", {name});
  const key = pk(SAVED_RESULTS_ID, path);
  S.exp.delete(key);
  for (const tab of S.tabs) {
    if ([key, key + ":federated"].includes(tab.previewKey)) tab.previewKey = undefined;
  }
  await refreshSavedResultTree();
  setMsg(VeqSqlI18n.translate("saved_result_deleted", {name}), false, true, {key:"saved_result_deleted",values:{name}});
}

async function showSavedResultInfo(path) {
  const name = path.at(-1).slice("table:".length);
  const stored = await invoke("saved_result_info", {name});
  const tr = VeqSqlI18n.translate;
  const text = stored?.sql || tr("saved_result_sql_unavailable");
  showCellText({v:text}, tr("saved_result_sql_title", {name}), {}, stored?.sql ? "ltr" : "auto");
  if (!stored) return;
  const date = new Date(stored.saved_at).toLocaleString(VeqSqlI18n.getLanguage());
  $("#cellTextNotice").textContent = tr("saved_result_saved_time", {date}) +
    (stored.elapsed_ms == null ? "" : " · " + tr("saved_result_execution_time", {ms:stored.elapsed_ms}));
}

function setupSavedResults() {
  const dialog = $("#saveResultDlg"), form = $("#saveResultForm");
  const input = $("#saveResultName"), cancel = $("#saveResultCancel"), submit = $("#saveResultSubmit");
  const errorText = $("#saveResultError");
  let source = null, busy = false;
  globalThis.VeqSqlOpenSavedResult = async (tab, index, expected) => {
    if (curTab() !== tab || tab.rtab !== index) return;
    const result = resultForSaving(tab);
    if (!result || (expected && result !== expected) || busy || dialog.open) return;
    if ((await numericWarnings(result)).length || result.warnings?.includes(ORACLE_COMPARISON_WARNING))
      throw new Error(VeqSqlI18n.translate("saved_result_incomplete"));
    if (curTab() !== tab || tab.rtab !== index || resultForSaving(tab) !== result || dialog.open) return;
    source = result;
    const indexes = $("#saveResultIndexes");
    indexes.replaceChildren();
    result.columns.forEach((column, index) => {
      const label = document.createElement("label");
      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      checkbox.value = String(index);
      label.append(checkbox, document.createTextNode(" " + column));
      indexes.appendChild(label);
    });
    input.value = ""; errorText.textContent = "";
    dialog.showModal(); input.focus();
  };
  const close = () => {
    if (busy) return;
    source = null;
    dialog.close();
  };
  cancel.onclick = close;
  dialog.oncancel = (event) => { event.preventDefault(); close(); };
  form.onsubmit = async (event) => {
    event.preventDefault();
    const name = input.value.trim();
    if (busy || !name || !source || source !== resultForSaving(curTab())) return;
    busy = true;
    input.disabled = cancel.disabled = submit.disabled = true;
    errorText.textContent = "";
    try {
      const statement = curTab().outcomes[curTab().rtab]?.statement;
      const indexes = Array.from($("#saveResultIndexes").querySelectorAll("input:checked"), item => Number(item.value));
      await invoke("save_query_result", {name, result:source, statement:statement || null, indexes});
    } catch (error) {
      errorText.textContent = VeqSqlI18n.translateText(error?.message || String(error));
      return;
    } finally {
      busy = false;
      input.disabled = cancel.disabled = submit.disabled = false;
    }
    close();
    await guard(async () => {
      await refreshSavedResultTree();
      setMsg(VeqSqlI18n.translate("saved_result_saved", {name}), false, true, {key:"saved_result_saved",values:{name}});
    });
  };
}
function accessComparisonBefore(outcomes, source) {
  if (source?.kind !== "odbc" || !/\bDriver\s*=\s*\{?VeqSQL Access Direct\}?(?:\s*;|\s*$)/i.test(source.odbc_conn_str || "")) return [];
  const lastWrite = outcomes.findLastIndex(outcome =>
    outcome.status === "ok" && /^\s*(?:insert|update|delete)\b/i.test(maskSql(outcome.statement || "", false, true, false)));
  if (lastWrite < 1) return [];
  const after = new Set(outcomes.slice(lastWrite + 1)
    .filter(outcome => outcome.status === "ok" && outcome.result.columns.length)
    .map(outcome => outcome.statement.trim()));
  return outcomes.slice(0, lastWrite).filter(outcome => outcome.status === "ok" && outcome.result.columns.length &&
    !after.has(outcome.statement.trim()) && comparisonSelectCandidate(maskSql(outcome.statement, false, true, false)));
}
// Consume only results already compared by the backend in the write transaction.
// This function never reruns SQL or commits the transaction.
async function recordAutomaticWriteComparisons(tab, cid, pairs, metadata) {
  if (!pairs.length) return [];
  const original = tab.outcomes, pending = [];
  const ensureOriginal = () => {
    if (tab.outcomes !== original || tab.conn !== cid || !S.tabs.includes(tab) || !S.tx.has(cid) || S.txUncertain?.has(cid)) throw new Error("結果または接続先が変更されたため比較を中止しました");
  };
  for (const pair of pairs) {
    ensureOriginal();
    const count = [...evidence.pairs, ...pending].reduce((sum, item) => sum + item.before.rows.length + item.after.rows.length, 0) + pair.before.rows.length + pair.after.rows.length;
    if (count > 1_000_000) throw new Error("比較結果は合計100万行までです");
    const order = await makeEvidenceOrder(pair.before, pair.after, pair.comparison, null);
    ensureOriginal();
    pending.push({title:resultComment(pair.statement) || pair.statement, before:pair.before, after:pair.after,
      keys:pair.keys, comparison:pair.comparison, order, tabId:tab.id, metadata, sql:pair.statement,
      executionLog:resultLogEntries(original), refreshOutcome:null});
  }
  ensureOriginal();
  tab.evidenceIndex = evidence.pairs.length;
  evidence.pairs.push(...pending);
  tab.logActive = false;
  return pending;
}
function removeFailedAutomaticEvidence(pairs) {
  if (!Array.isArray(pairs) || !pairs.length) return;
  for (let index = evidence.pairs.length - 1; index >= 0; index--) {
    if (!pairs.includes(evidence.pairs[index])) continue;
    evidence.pairs.splice(index, 1);
    for (const tab of S.tabs) {
      if (tab.evidenceIndex === index) tab.evidenceIndex = null;
      else if (tab.evidenceIndex > index) tab.evidenceIndex--;
    }
  }
}
// Compare results that have already been captured.
async function captureComparison(tab, cid, params, metadata, postgres, mssql, mysql, candidates = tab.outcomes) {
  const original = tab.outcomes;
  if (!candidates.some(o => o.status === "ok" && o.result.columns.length)) return;
  const executionLog = resultLogEntries(original);
  const baseline = new Map(tab.comparisonBaselines || []);
  const pendingPairs = [];
  const signature = JSON.stringify((S.conns || []).map((c) => [c.id,c.name,c.kind,c.host,c.port,c.database,c.odbc_conn_str,c.read_only,c.ssl_mode,c.ssl_root_cert]));
  const ensureOriginal = () => { if (tab.outcomes !== original || tab.conn !== cid || !S.tabs.includes(tab)) throw new Error("結果または接続先が変更されたため比較を中止しました"); };
  for (const outcome of candidates) {
    if (outcome.status !== "ok" || !outcome.result.columns.length) continue;
    const after = outcome.result;
    checkComparisonWarning(after);
    if (after.truncated || (await numericWarnings(after)).length) throw new Error("切り詰めまたは精度不明の結果は比較できません");
    const key = JSON.stringify([cid, (outcome.statement || "").trim(), params, metadata, signature]);
    const before = baseline.get(key);
    if (before) {
      if (JSON.stringify(before.columns) !== JSON.stringify(after.columns)) throw new Error("比較前後の列が異なります。比較前をクリアしてください");
      const ordered = hasTopLevelOrderBy(maskSql(outcome.statement || "", postgres, mssql, mysql));
      const selected = await chooseAutomaticComparisonKeys(before, after, ordered, outcome);
      if (!selected) { setMsg("比較キーの選択をキャンセルしました", true); return; }
      ensureOriginal();
      const total = [...evidence.pairs,...pendingPairs].reduce((n,p)=>n+p.before.rows.length+p.after.rows.length,0)+before.rows.length+after.rows.length;
      if (total > 1_000_000) throw new Error("比較結果は合計100万行までです");
      const order = await makeEvidenceOrder(before, after, selected.comparison, selected.sort);
      ensureOriginal();
      pendingPairs.push({title: resultTabLabel(outcome,pendingPairs.length+1).label, before, after, keys:selected.keys, comparison:selected.comparison, order, tabId:tab.id, metadata, sql:outcome.statement, executionLog, refreshOutcome: outcome});
    }
    baseline.set(key, after);
    if (baseline.size > 10 || [...baseline.values()].reduce((n,r)=>n+r.rows.length,0)>100_000) throw new Error("比較前の記録が上限を超えました。比較前をクリアしてください");
  }
  ensureOriginal();
  tab.comparisonBaselines = [...baseline];
  if (!pendingPairs.length) { setMsg("比較前を記録しました。同じSQLを次回実行したときに比較します"); return; }
  tab.evidenceIndex = evidence.pairs.length;
  evidence.pairs.push(...pendingPairs);
  tab.logActive = false;
  renderResults(); renderChrome(); setMsg("実行した結果の前回値と今回値を比較しました");
}
async function automaticCompare(tab, cid, params, metadata, postgres, mssql, mysql, candidates = tab.outcomes, executionLog) {
  const original = tab.outcomes;
  const before = candidates.filter((o) => o.status === "ok" && o.result.columns.length && comparisonSelectCandidate(maskSql(o.statement || "", postgres, mssql, mysql)));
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
    const selected = await chooseAutomaticComparisonKeys(first, second, ordered, before[i]);
    if (!selected) { setMsg("比較キーの選択をキャンセルしました", true); return; }
    ensureOriginal();
    const total = [...evidence.pairs, ...pendingPairs].reduce((n, pair) => n + pair.before.rows.length + pair.after.rows.length, 0) + first.rows.length + second.rows.length;
    if (total > 1_000_000) throw new Error("比較結果の合計は100万行までです");
    setMsg("比較結果を並べ替え中…");
    const order = await makeEvidenceOrder(first, second, selected.comparison, selected.sort);
    ensureOriginal();
    pendingPairs.push({ title: resultTabLabel(before[i], i + 1).label, before: first, after: second, keys: selected.keys, comparison: selected.comparison, order, tabId: tab.id, metadata, sql:before[i].statement, executionLog, refreshOutcome:{...before[i], result:second} });
  }
  ensureOriginal();
  tab.evidenceIndex = evidence.pairs.length;
  evidence.pairs.push(...pendingPairs);
  tab.logActive = false; renderResults(); renderChrome(); setMsg("比較結果を作成しました");
}
async function chooseAutomaticComparisonKeys(before, after, ordered, outcome) {
  const metadata = outcome?.statement && outcome.connectionId && !outcome.federated
    ? await invoke("comparison_order_metadata", {id:outcome.connectionId, statement:outcome.statement, columns:before.columns}).catch(() => null)
    : null;
  const select = async (keys) => {
    const comparison = await invoke("compare_evidence", {before, after, keys});
    if (ordered && !evidenceOrderAmbiguous(comparison)) return {keys, comparison, sort:null};
    const sort = [...(metadata?.order_by || [])];
    for (const column of keys) {
      if (!sort.some(item => item.column === column)) sort.push({column, descending:false});
    }
    return {keys, comparison, sort};
  };
  const primary = metadata?.primary_key;
  if (primary?.length && [before,after].every(result => result.rows.every(row => primary.every(column => row[column] && row[column].t !== "Null")))) {
    try { return await select(primary); }
    catch (error) {
      if (!(error?.message || String(error)).includes("比較キーが重複しています")) throw error;
    }
  }
  const dlg = $("#evidenceDlg"), form = $("#evidenceForm");
  $("#evidenceKeys").innerHTML = before.columns.map((name, i) => `<label class="check"><input type="checkbox" value="${i}"> ${esc(name)}${esc(typeof VeqSqlI18n === "undefined" ? `（${i + 1}列目）` : VeqSqlI18n.translate("compare_column_number", {number:i + 1}))}</label>`).join("");
  $("#evidenceErr").textContent = "";
  return new Promise((resolve) => {
    let done = false;
    const finish = (value) => { if (done) return; done = true; dlg.close(); resolve(value); };
    $("#evidenceCancel").onclick = () => finish(null);
    dlg.oncancel = (event) => { event.preventDefault(); finish(null); };
    form.onsubmit = async (event) => {
      event.preventDefault();
      const keys = Array.from(form.querySelectorAll('#evidenceKeys input:checked'), (input) => Number(input.value));
      if (!keys.length) { $("#evidenceErr").textContent = typeof VeqSqlI18n === "undefined" ? "比較キーを1列以上選択してください" : VeqSqlI18n.translate("legacy_9f4d62feeb46"); return; }
      try {
        finish(await select(keys));
      }
      catch (error) { const message = error?.message || String(error); $("#evidenceErr").textContent = typeof VeqSqlI18n === "undefined" ? message : VeqSqlI18n.translateText(message); }
    };
    dlg.showModal();
  });
}
function openEvidenceExport() { return guard(async () => {
  if (!evidence.pairs.length) throw new Error("先に比較前と比較後の結果を記録してください");
  const dlg = $("#evidenceExportDlg"), form = $("#evidenceExportForm");
  $("#evidenceCount").textContent = typeof VeqSqlI18n === "undefined" ? `${evidence.pairs.length}件の比較結果を、画面と同じ行順と差分強調で出力します。` : VeqSqlI18n.translate("evidence_count", {count:evidence.pairs.length});
  const only=form.querySelector?.('input[name="differencesOnly"]');if(only && "checked" in only)only.checked=!!evidence.pairs[curTab()?.evidenceIndex]?.differencesOnly;
  $("#evidenceExportCancel").onclick = () => dlg.close();
  $("#evidenceClear").onclick = () => { evidence.pairs = []; evidence.before = null; S.tabs.forEach((tab) => { tab.evidenceIndex = null; }); dlg.close(); renderResults(); renderChrome(); setMsg("比較結果の記録を消去しました"); };
  form.onsubmit = (event) => { event.preventDefault(); guard(async () => {
    const separateSheets = form.querySelector('input[name="layout"]:checked').value === "separate";
    const format=form.querySelector('select[name="format"]')?.value === "html" ? "html" : "xlsx";
    const differencesOnly=!!form.querySelector('input[name="differencesOnly"]')?.checked;
    const snapshots=evidence.pairs.slice();
    const path = format === "html" ? (T ? await T.dialog.save({filters:[{name:"HTML",extensions:["html"]}],defaultPath:"comparison.html"}) : "comparison.html") : await pickSavePath(); if (!path) return;
    if(evidence.pairs.length!==snapshots.length || snapshots.some((p,i)=>evidence.pairs[i]!==p))throw new Error("比較結果が変わったため出力を中止しました");
    const language = typeof VeqSqlI18n === "undefined" ? undefined : VeqSqlI18n.getLanguage();
    const executionLog = [...new Set(snapshots.map(pair => pair.executionLog).filter(Boolean))].flat();
    await invoke("export_evidence_document", { pairs: snapshots.map(({ title, before, after, keys }, index) => ({
      title: (language ? VeqSqlI18n.translate("comparison", {number:index + 1}) : "比較 " + (index + 1)) + " · " + title, before, after, keys,
    })), metadata: snapshots.map((pair) => ({...pair.metadata, sql:pair.sql})), executionLog, options:snapshots.map(pair=>({order:pair.order || null,differences_only:differencesOnly})), separateSheets, format, path, ...(language ? {language} : {}) });
    dlg.close(); setMsg(typeof VeqSqlI18n === "undefined" ? `比較結果を${format === "html" ? "HTML" : "Excel"}に出力しました: ${path}` : VeqSqlI18n.translate("comparison_exported",{format:format==="html"?"HTML":"Excel",path}), false, true, {key:"comparison_exported",values:{format:format==="html"?"HTML":"Excel",path}});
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
$("#btnCommit").onclick = () => tx("tx_commit", "コミットしました");
$("#btnRollback").onclick = () => tx("tx_rollback", "ロールバックしました");
if ($("#btnDisconnectUnknown")) $("#btnDisconnectUnknown").onclick = () => {
  const id = curTab()?.conn;
  if (id && S.open.has(id) && S.txUncertain.has(id)) return disconnectConn(id);
};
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
function resultLogEntries(outcomes) {
  let resultNumber = 0;
  return outcomes.map((outcome, index) => {
    const result = outcome.result;
    const table = outcome.status === "ok" && result.columns.length > 0;
    const tr = (key, fallback, values) => typeof VeqSqlI18n === "undefined" ? fallback : VeqSqlI18n.translate(key, values);
    const logTitle = tr("log_item", (index + 1) + "件目", {number:index + 1});
    const title = table ? resultTabLabel(outcome, ++resultNumber).label : resultComment(outcome.statement) || logTitle;
    const count = table ? result.rows.length : result?.affected ?? 0;
    let message;
    if (outcome.status === "err") {
      const raw = String(outcome.message ?? "");
      message = typeof VeqSqlI18n === "undefined" ? raw : VeqSqlI18n.translateText(raw);
    }
    else if (result.affected_unknown && !table) message = tr("affected_unknown", "影響行数を取得できません");
    else message = tr(table ? "retrieved_rows" : "affected_rows", table ? count + "行を取得" : count + "行に影響", {count, suffix:count === 1 ? "" : "s"});
    if (result?.elapsed_ms != null) message += " (" + result.elapsed_ms + " ms)";
    const warnings = (result?.warnings || []).map(value => typeof VeqSqlI18n === "undefined" ? value : VeqSqlI18n.translateText(value));
    if (warnings.length) message += "\n" + warnings.join("\n");
    return {title, message, sql:outcome.statement || ""};
  });
}
async function exportCurrentResult(format, tab, resultIndex, expected) {
  const outcomes = tab.outcomes, connection = tab.conn;
  const o = outcomes[resultIndex];
  if (o?.status !== "ok" || (expected && expected !== o)) return;
  const executionLog = resultLogEntries(outcomes);
  const title = executionLog[resultIndex].title;
  const metadata = [{...(o.metadata || connectionMetadata(connection)), sql:o.statement || undefined}];
  if (exceedsExcelRowLimit([[title, o.result]])) return setMsg("出力できる行数の合計は100万行までです", true);
  const path = format === "html" ? (T ? await T.dialog.save({filters:[{name:"HTML",extensions:["html"]}],defaultPath:"result.html"}) : "result.html") : await pickSavePath();
  if (!path) return;
  if (!resultSnapshotValid(tab, outcomes, connection) || outcomes[resultIndex] !== o) return setMsg(typeof VeqSqlI18n === "undefined" ? "結果または接続先が変わったためExcel出力を中止しました" : VeqSqlI18n.translate("export_changed"), true, false, {key:"export_changed"});
  const language = typeof VeqSqlI18n === "undefined" ? null : VeqSqlI18n.getLanguage();
  const result = language && language !== "ja" && o.result.warnings?.length ? {...o.result, warnings:o.result.warnings.map(VeqSqlI18n.translateText)} : o.result;
  await invoke("export_xlsx", {sheets:[[title, result]], metadata, path, format, executionLog, ...(language ? {language} : {})});
  const warnings = await numericWarnings(o.result);
  const resultWarning = !!o.result.truncated || !!o.result.warnings?.length;
  if (format === "html") {
    setMsg(typeof VeqSqlI18n === "undefined" ? "HTMLに出力しました: " + path : VeqSqlI18n.translate("export_html_done", {path}), resultWarning || warnings.length > 0, true, {key:"export_html_done",values:{path}});
    return;
  }
  const clipped = await excelTextWillBeClipped([["", o.result]]);
  setMsg(clipped ? excelClippedMessage(path, resultWarning || warnings.length > 0) : resultWarning ? (typeof VeqSqlI18n === "undefined" ? "Excelに出力しましたが、結果の警告を確認してください: " + path : VeqSqlI18n.translate("export_result_warning", {path})) : warnings.length ? "Excelに出力しましたが、数値の精度を確認してください: " + path : "Excelに出力しました: " + path, clipped || resultWarning || warnings.length > 0, true, clipped ? {key:resultWarning || warnings.length > 0 ? "export_text_clipped_with_warnings" : "export_text_clipped",values:{path}} : resultWarning ? {key:"export_result_warning",values:{path}} : null);
}
function excelClippedMessage(path, otherWarnings) {
  if (typeof VeqSqlI18n !== "undefined") return VeqSqlI18n.translate(otherWarnings ? "export_text_clipped_with_warnings" : "export_text_clipped", {path});
  return `Excelに出力しましたが、長い値または列名を切り詰めました${otherWarnings ? "。結果・数値の警告も確認してください" : ""}: ${path}`;
}
function resultSnapshotValid(tab, outcomes, connection) {
  return tab.outcomes === outcomes && tab.conn === connection &&
    (typeof S === "undefined" || S.tabs.includes(tab)) &&
    (typeof runActivity === "undefined" || !runActivity.has(tab)) &&
    (typeof hasForeignResults !== "function" || !hasForeignResults(tab));
}
async function chooseResultSheetLayout() {
  const tr = (key, fallback) => typeof VeqSqlI18n === "undefined" ? fallback : VeqSqlI18n.translate(key);
  return fileChoice(tr("excel_current", "Excelに出力"), tr("excel_current", "Excelに出力"), [
    ["combined", tr("combined_sheet", "1シートに縦に並べる")],
    ["separate", tr("separate_sheets", "SELECTごとにシートを分ける")],
    [null, tr("cancel", "キャンセル")],
  ]);
}
async function exportTabResults(tab) {
  const outcomes = tab.outcomes, connection = tab.conn;
  const log = resultLogEntries(outcomes), sheets = [], metadata = [];
  outcomes.forEach((outcome, index) => {
    if (outcome.status === "ok" && outcome.result.columns.length) {
      sheets.push([log[index].title, outcome.result]);
      metadata.push({...(outcome.metadata || connectionMetadata(connection)), sql:outcome.statement || undefined});
    }
  });
  if (sheets.length < 2) return exportCurrentResult("xlsx", tab, tab.rtab);
  if (exceedsExcelRowLimit(sheets)) return setMsg("Excelに出力できる行数の合計は100万行までです", true);
  const layout = await chooseResultSheetLayout(); if (!layout) return;
  const path = await pickSavePath(); if (!path) return;
  if (!resultSnapshotValid(tab, outcomes, connection) || sheets.some(([, result]) => !outcomes.some(o => o.result === result)))
    return setMsg(typeof VeqSqlI18n === "undefined" ? "結果または接続先が変わったためExcel出力を中止しました" : VeqSqlI18n.translate("export_changed"), true, false, {key:"export_changed"});
  const language = typeof VeqSqlI18n === "undefined" ? null : VeqSqlI18n.getLanguage();
  const exportSheets = language && language !== "ja" ? sheets.map(([title, result]) => [title, result.warnings?.length ? {...result, warnings:result.warnings.map(VeqSqlI18n.translateText)} : result]) : sheets;
  await invoke("export_xlsx", {sheets:exportSheets, metadata, executionLog:log, path, separateSheets:layout === "separate", ...(language ? {language} : {})});
  const hasWarnings = (await Promise.all(sheets.map(([, result]) => numericWarnings(result)))).some(warnings => warnings.length);
  const clipped = await excelTextWillBeClipped(sheets), resultWarning = sheets.some(([, result]) => result.truncated || result.warnings?.length);
  setMsg(clipped ? excelClippedMessage(path, resultWarning || hasWarnings) : resultWarning ? (typeof VeqSqlI18n === "undefined" ? "Excelに出力しましたが、結果の警告を確認してください: " + path : VeqSqlI18n.translate("export_result_warning", {path})) : hasWarnings ? "Excelに出力しましたが、数値の精度を確認してください: " + path : "Excelに出力しました: " + path, clipped || resultWarning || hasWarnings, true);
}
$("#btnExcel").onclick = () => guard(async () => {
  const tab = curTab();
  if (tab.evidenceIndex != null) return openEvidenceExport();
  const tabs = typeof S !== "undefined" && Array.isArray(S.tabs) ? S.tabs : [tab];
  const withResults = tabs.filter(item => item.outcomes?.some(outcome => outcome.status === "ok" && outcome.result?.columns?.length));
  if (withResults.length > 1) {
    const snapshots = tabs.map(item => ({tab:item, outcomes:item.outcomes, connection:item.conn,
      results:item.outcomes.map(outcome => [outcome, outcome.result])}));
    const evidenceIndex = tab.evidenceIndex;
    const tr = (key, fallback) => typeof VeqSqlI18n === "undefined" ? fallback : VeqSqlI18n.translate(key);
    const scope = await fileChoice(tr("excel_scope_title", "Excelに出力"), tr("excel_scope_prompt", "出力する結果を選択してください"), [
      ["current", tr("excel_scope_current", "このクエリタブ")],
      ["all", tr("excel_scope_all", "すべてのクエリタブ")],
      [null, tr("cancel", "キャンセル")],
    ]);
    if (!scope) return;
    const unchanged = ({tab:item, outcomes, connection, results}) => resultSnapshotValid(item,outcomes,connection)
      && outcomes.length === results.length && results.every(([outcome,result],index) => outcomes[index] === outcome && outcome.result === result);
    const scopeChanged = scope === "all"
      ? S.tabs !== tabs || tabs.length !== snapshots.length || snapshots.some((snapshot,index) => tabs[index] !== snapshot.tab || !unchanged(snapshot))
      : !unchanged(snapshots.find(snapshot => snapshot.tab === tab));
    if (curTab() !== tab || tab.evidenceIndex !== evidenceIndex || scopeChanged)
      return setMsg(typeof VeqSqlI18n === "undefined" ? "結果または接続先が変わったためExcel出力を中止しました" : VeqSqlI18n.translate("export_changed"), true, false, {key:"export_changed"});
    if (scope === "all") return exportAllTabResults();
    if (scope !== "current") return;
  }
  return exportTabResults(tab);
});
async function exportAllTabResults() {
  const language = typeof VeqSqlI18n === "undefined" ? null : VeqSqlI18n.getLanguage();
  const snapshots = S.tabs.map((tab) => ({tab, outcomes:tab.outcomes, connection:tab.conn}));
  const sheets = [], metadata = [], executionLog = [], resultSnapshots = [];
  for (const {tab, outcomes} of snapshots) {
    const log = resultLogEntries(outcomes);
    executionLog.push(...log);
    outcomes.forEach((outcome, index) => {
      if (outcome.status === "ok" && outcome.result.columns.length) {
        sheets.push([log[index].title, outcome.result]);
        resultSnapshots.push([outcome, outcome.result]);
        metadata.push({...(outcome.metadata || connectionMetadata(tab.conn)), sql:outcome.statement || undefined});
      }
    });
  }
  if (!executionLog.length) return;
  if (exceedsExcelRowLimit(sheets)) return setMsg("Excelに出力できる行数の合計は100万行までです", true);
  const layout = sheets.length > 1 ? await chooseResultSheetLayout() : "separate"; if (!layout) return;
  const path = await pickSavePath(); if (!path) return;
  if (S.tabs.length !== snapshots.length || snapshots.some(({tab, outcomes, connection}, i) => S.tabs[i] !== tab || !resultSnapshotValid(tab, outcomes, connection)) || resultSnapshots.some(([outcome, result]) => outcome.result !== result)) return setMsg(typeof VeqSqlI18n === "undefined" ? "結果または接続先が変わったためExcel出力を中止しました" : VeqSqlI18n.translate("export_changed"), true, false, {key:"export_changed"});
  const exportSheets = language && language !== "ja" ? sheets.map(([title, result]) => [title, result.warnings?.length ?
    {...result, warnings:result.warnings.map(VeqSqlI18n.translateText)} : result]) : sheets;
  await invoke("export_xlsx", { sheets:exportSheets, metadata, executionLog, path, separateSheets:layout === "separate", ...(language ? {language} : {}) });
  const hasWarnings = (await Promise.all(sheets.map(([, result]) => numericWarnings(result)))).some((warnings) => warnings.length);
  const clipped = await excelTextWillBeClipped(sheets);
  const resultWarning = sheets.some(([, result]) => result.truncated || result.warnings?.length);
  setMsg(clipped ? excelClippedMessage(path, resultWarning || hasWarnings) : resultWarning ? (typeof VeqSqlI18n === "undefined" ? `Excelに出力しましたが、結果の警告を確認してください: ${path}` : VeqSqlI18n.translate("export_result_warning", {path})) : hasWarnings ? `Excelに出力しましたが、数値の精度を確認してください: ${path}` : `全タブの結果をExcelに出力しました: ${path}`, clipped || !!resultWarning || hasWarnings, true, clipped ? {key:resultWarning || hasWarnings ? "export_text_clipped_with_warnings" : "export_text_clipped",values:{path}} : resultWarning ? {key:"export_result_warning",values:{path}} : null);
}

async function copyResult(t = curTab(), scope = "all", row = null, col = null, columns = null, expected = null, selection = null) {
  const o = t.outcomes[t.rtab]; if (o?.status !== "ok" || (expected && o !== expected)) return;
  const outcomes = t.outcomes, connection = t.conn, resultIndex = t.rtab;
  if (typeof resultSnapshotValid === "function" && !resultSnapshotValid(t, outcomes, connection)) return;
  columns ||= o.result.columns.map((_, index) => index);
  const ranges = scope === "row" ? selection?.rows?.ranges : null;
  const selectedColumns = scope === "column" && selection?.columnRange
    ? columns.filter(i => selection.columnRange.columns.includes(i)) : [];
  if ((scope === "cell" || (scope === "row" && !ranges?.length)) && !o.result.rows[row]) return;
  if ((scope === "cell" || (scope === "column" && !selectedColumns.length)) && !columns.includes(col)) return;
  const valueText = (v) => String(v.t === "Null" ? "" : v.t === "Bytes" ? `<BINARY ${v.v}>` : v.t === "Float" && v.v === null ? (typeof VeqSqlI18n === "undefined" ? "取得不可" : VeqSqlI18n.translate("legacy_bd9f3fddb71b")) : v.v);
  const field = (v) => /[\t\r\n"]/.test(v) ? '"' + v.replaceAll('"', '""') + '"' : v;
  const lines = scope === "all" ? [columns.map(i => field(o.result.columns[i])).join("\t")] : [];
  if (scope === "cell") lines.push(valueText(o.result.rows[row][col]));
  else {
    const indices = scope === "column" ? (selectedColumns.length ? selectedColumns : [col]) : columns;
    const rows = scope === "row" ? (ranges?.length ? ranges.flatMap(({first,end}) => o.result.rows.slice(first,end)) : [o.result.rows[row]]) : o.result.rows, chunkSize = 256;
    if (rows.length > chunkSize) setMsg("コピー用データを作成中…");
    for (let start = 0; start < rows.length; start += chunkSize) {
      const end = Math.min(start + chunkSize, rows.length);
      for (let i = start; i < end; i++) lines.push(indices.map(j => field(valueText(rows[i][j]))).join("\t"));
      if (end < rows.length) await new Promise((resolve) => setTimeout(resolve, 0));
    }
  }
  const tsv = lines.join("\n");
  if (typeof resultSnapshotValid === "function" && (!resultSnapshotValid(t, outcomes, connection) || t.outcomes[resultIndex] !== o)) return setMsg(typeof VeqSqlI18n === "undefined" ? "結果または接続先が変わったためコピーを中止しました" : VeqSqlI18n.translate("copy_changed"), true, false, {key:"copy_changed"});
  if ((await clip(tsv)) === false) return;
  const warnings = await numericWarnings(o.result);
  const resultWarning = !!o.result.truncated || !!o.result.warnings?.length;
  setMsg(resultWarning ? (typeof VeqSqlI18n === "undefined" ? "結果をコピーしましたが、結果の警告を確認してください" : VeqSqlI18n.translate("copy_result_warning")) : warnings.length ? "結果をコピーしましたが、数値の精度を確認してください" : scope === "cell" ? "コピーしました" : "結果をコピーしました（TSV）", resultWarning || warnings.length > 0, undefined, resultWarning ? {key:"copy_result_warning"} : null);
}

async function copyGridSql(grid, outcome, bounds, operation) {
  if (!T || !bounds) return;
  const {tab, result, resultIndex} = grid, outcomes = tab.outcomes, connection = tab.conn;
  const current = () => gridActive === grid && resultSnapshotValid(tab, outcomes, connection) &&
    tab.outcomes[resultIndex] === outcome && !runActivity.has(tab);
  if (!current()) return;
  const count = bounds.ranges.reduce((sum, {first,end}) => sum + end - first, 0);
  const message = (text) => setMsg(text, true, true);
  if (count < 1 || count > 1000 || count * result.columns.length > 100000)
    return message("コピー範囲が大きすぎます。行・列の選択を絞ってください");
  const rows = bounds.ranges.flatMap(({first,end}) => result.rows.slice(first,end));
  if (result.truncated || result.warnings?.length || (await numericWarnings({...result, rows})).length)
    return setMsg(VeqSqlI18n.translate("saved_result_incomplete"), true, false, {key:"saved_result_incomplete"});
  if (!current()) return;
  const payload = {id:outcome.connectionId, statement:outcome.statement, columns:result.columns,
    rows, selected:bounds.columns, operation:operation.toLowerCase()};
  if (JSON.stringify(payload).length > 5 * 1024 * 1024)
    return message("コピー範囲が大きすぎます。行・列の選択を絞ってください");
  const sql = await invoke("format_result_dml", payload);
  if (!current()) return setMsg(VeqSqlI18n.translate("copy_changed"), true, false, {key:"copy_changed"});
  if ((await clip(sql)) !== false) {
    const message = sql.startsWith("INSERT INTO {{target_table}} ") ? "copy_insert_template_done" : "copy_dml_done";
    setMsg(VeqSqlI18n.translate(message, {operation, count}), false, true, {key:message,values:{operation,count}});
  }
}

async function saveResultSql(grid, outcome) {
  if (!T) return setMsg("ファイル操作はアプリ版で利用できます", true);
  const {tab, result, resultIndex, columns} = grid, outcomes = tab.outcomes, connection = tab.conn;
  const current = () => gridActive === grid && resultSnapshotValid(tab, outcomes, connection) && tab.outcomes[resultIndex] === outcome;
  if (!current()) return;
  const selected = columns.length === result.columns.length ? result : {
    ...result,
    columns:columns.map(i => result.columns[i]),
    rows:result.rows.map(row => columns.map(i => row[i])),
  };
  if (result.truncated || (await numericWarnings(selected)).length || result.warnings?.includes(ORACLE_COMPARISON_WARNING))
    return setMsg(VeqSqlI18n.translate("saved_result_incomplete"), true, false, {key:"saved_result_incomplete"});
  if (!current()) return;
  const target = await invoke("choose_text_save_path", {english:VeqSqlI18n.getLanguage() === "en", labels:VeqSqlI18n.fileDialogLabels?.(), resultSql:true});
  if (!target || !current()) return;
  if (S.tabs.some(tab => tab.file?.id === target.id)) return setMsg("保存先は別のタブですでに開かれています", true);
  if (openingPaths.has(target.id)) return setMsg("読み込み中のファイルには保存できません", true);
  if (savingPaths.has(target.id)) return setMsg("保存先のファイルは別のタブで保存中です", true);
  const filename = target.path.split(/[\\/]/).pop();
  if (!/\.sql$/i.test(filename)) return setMsg(VeqSqlI18n.translate("result_sql_extension"), true, false, {key:"result_sql_extension"});
  const name = filename.replace(/\.sql$/i, "") || "result";
  savingPaths.add(target.id);
  try {
    const text = await invoke("format_result_sql", {name, result:selected});
    if (!current()) return setMsg(VeqSqlI18n.translate("export_changed"), true, false, {key:"export_changed"});
    const written = await invoke("write_text_file", {id:target.id, text, encoding:"utf8", bom:false, eol:"lf", expected:null});
    setMsg(`${filename} を保存しました${written.history_warning ? "（履歴を保存できませんでした）" : ""}`, written.history_warning, true);
  } catch (error) {
    setMsg(error?.message || String(error), true);
  } finally { savingPaths.delete(target.id); }
}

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
const MACRO_KW = new Set("veqsql-macro macro use connection run query with insert into add column compare key previous if differences else end try catch command log internal file on error stop import csv excel sheet range headers types replace export today now true false for in and or save from null decimal date datetime".split(" "));
function highlightMacro(src) {
  const re = /("(?:\\.|[^"\\\n])*"?)|(--[^\n]*|\/\/[^\n]*|\/\*[\s\S]*?(?:\*\/|$))|(veqsql-macro|[A-Za-z_][A-Za-z0-9_-]*)|(\b\d+\b)/g;
  let out="", last=0, m;
  while ((m=re.exec(src))) {
    out+=esc(src.slice(last,m.index));
    out+=m[1] ? `<span class="t-str">${esc(m[0])}</span>` : m[2] ? `<span class="t-com">${esc(m[0])}</span>` : m[4] ? `<span class="t-num">${esc(m[0])}</span>` : MACRO_KW.has(m[3].toLowerCase()) ? `<span class="t-kw">${esc(m[0])}</span>` : esc(m[0]);
    last=re.lastIndex;
  }
  return out+esc(src.slice(last))+"\n";
}
function paintEditor() {
  const tab=curTab();
  $("#gutter").title=tab?.kind==="macro" ? VeqSqlI18n.translate("macro_debug_breakpoint_tip") : "";
  $("#hl").innerHTML = tab?.kind === "macro" ? highlightMacro(editor.value) : highlight(editor.value, isPostgresTab());
  const n = editor.value.split("\n").length;
  if (tab?.kind === "macro")
    $("#gutter").innerHTML=Array.from({length:n},(_,i)=>{const line=i+1,classes=[line===tab.macroErrorLine?'macro-error-line':'',tab.macroBreakpoints?.includes(line)?'macro-breakpoint':'',line===tab.macroDebugLine?'macro-debug-line':''].filter(Boolean);return classes.length?`<span class="${classes.join(' ')}">${line}</span>`:String(line);}).join("\n");
  else $("#gutter").textContent = Array.from({ length: n }, (_, i) => i + 1).join("\n");
  syncScroll(); updatePos(); if (S.tabs.length) renderChrome();
}
$("#gutter").addEventListener("click",event=>{
  const tab=curTab(); if(tab?.kind!=="macro" || tab.macroBusy)return;
  const y=event.clientY-$("#gutter").getBoundingClientRect().top+$("#gutter").scrollTop-12;
  const line=Math.floor(y/20)+1,total=editor.value.split("\n").length;
  if(line<1||line>total)return;
  const points=new Set(tab.macroBreakpoints||[]);points.has(line)?points.delete(line):points.add(line);
  tab.macroBreakpoints=[...points].sort((a,b)=>a-b);paintEditor();
});
function syncScroll() {
  const h = $("#hl"), gutter=$("#gutter"), tab=curTab(), line=tab?.kind==="macro" && tab.macroDebugPaused ? tab.macroDebugLine : null;
  h.scrollTop = editor.scrollTop; h.scrollLeft = editor.scrollLeft; gutter.scrollTop = editor.scrollTop;
  const overlay=$("#macroDebugLineHighlight");
  if (overlay) { overlay.hidden=!Number.isInteger(line); if (!overlay.hidden) overlay.style.top=`${12+(line-1)*20-editor.scrollTop}px`; }
  if (gutter.style) gutter.style.backgroundImage=Number.isInteger(line) ? `linear-gradient(to bottom, transparent ${12+(line-1)*20-editor.scrollTop}px, color-mix(in srgb, var(--accent) 35%, var(--panel)) ${12+(line-1)*20-editor.scrollTop}px, color-mix(in srgb, var(--accent) 35%, var(--panel)) ${32+(line-1)*20-editor.scrollTop}px, transparent ${32+(line-1)*20-editor.scrollTop}px)` : "";
}
function updatePos() { const b = editor.value.slice(0, editor.selectionStart).split("\n"); $("#stPos").textContent = VeqSqlI18n.translate("editor_position", {line:b.length, column:b.at(-1).length + 1}); }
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
  editor.setSelectionRange(selA ?? a + text.length, selB ?? selA ?? a + text.length);
  if (curTab()?.kind === "macro") editor.dispatchEvent(new Event("input", {bubbles:true}));
  paintEditor(); hideSuggest();
}
async function formatAction() {
  if (editor.readOnly) return setMsg("読み取り専用です。編集するには別名で保存してください", true);
  if (curTab()?.kind && curTab().kind !== "sql") return setMsg(typeof VeqSqlI18n === "undefined" ? "マクロをSQLとして整形できません" : VeqSqlI18n.translate("macro_format_blocked"), true, false, {key:"macro_format_blocked"});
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
  editor.value = v.slice(0, s) + text + v.slice(e); editor.focus(); editor.selectionStart = editor.selectionEnd = s + text.length;
  if (curTab()?.kind === "macro") editor.dispatchEvent(new Event("input", {bubbles:true}));
  paintEditor();
}

const sug = $("#suggest"); let cands = [], sel = 0, busyN = 0;
const meas = Object.assign(document.createElement("span"), { textContent: "0".repeat(100) });
meas.style.cssText = "position:absolute;visibility:hidden;white-space:pre;font:13px/20px var(--mono)"; document.body.appendChild(meas);
const wordBefore = () => (/[A-Za-z0-9_$\u0080-\uFFFF.]*$/.exec(editor.value.slice(0, editor.selectionStart)) || [""])[0];
const completionCursor = () => Array.from(editor.value.slice(0, editor.selectionStart)).length;
async function showSuggest(force) {
  let r;
  if (editor.readOnly) return hideSuggest();
  const tab = curTab(), sql = editor.value, cursor = completionCursor(), my = ++busyN;
  if (tab?.kind === "macro") {
    if (!globalThis.VeqSqlMacroTabs?.enabled || !globalThis.VeqSqlMacroCompletion) return hideSuggest();
    const offset = editor.selectionStart, context = VeqSqlMacroCompletion.context(sql, offset);
    if (!context || (!force && !context.prefix)) return hideSuggest();
    let queries=[];
    if (context.type === "query" && T) {
      try { queries=(await invoke("list_macro_queries")).map(q=>{
        if (!q.connection_id) return {name:q.name,detail:VeqSqlMacroCompletion.defaultConnection(sql)};
        const matches=S.conns.filter(c=>c.id===q.connection_id);
        return {name:q.name,detail:matches.length===1 ? matches[0].name : q.connection_id};
      }); }
      catch { if (my === busyN) hideSuggest(); return; }
    }
    if (my !== busyN || curTab() !== tab || editor.value !== sql || editor.selectionStart !== offset) return;
    r=VeqSqlMacroCompletion.candidates(sql, offset, {queries,connections:S.conns.map(c=>c.name),force});
  } else {
    if (tab?.kind && tab.kind !== "sql") return hideSuggest();
    const cid = tab.conn; if (!cid || !S.open.has(cid)) return hideSuggest();
    if (!force && wordBefore().length < 1) return hideSuggest();
    let sch;
    try { sch = await schemaForCompletion(cid); }
    catch { if (my === busyN) { hideSuggest(); setMsg("補完用のスキーマを更新できませんでした", true); } return; }
    if (my !== busyN || !sch || curTab() !== tab || editor.value !== sql || completionCursor() !== cursor) return;
    try { r = await invoke("complete_sql", { sql, cursor, schema: sch }); }
    catch {
      if (my === busyN && curTab() === tab && editor.value === sql && completionCursor() === cursor) {
        hideSuggest(); setMsg("補完候補を取得できませんでした", true);
      }
      return;
    }
  }
  if (my !== busyN || curTab() !== tab || editor.value !== sql || completionCursor() !== cursor) return;
  if (!r.length) return hideSuggest();
  cands = r; sel = 0; sug.innerHTML = "";
  r.forEach((c, i) => { const li = document.createElement("li"); const type = c.detail || { keyword: "キーワード", table: "テーブル", column: "列" }[c.kind] || ""; li.innerHTML = `<span>${esc(c.label)}</span><small>${esc(typeof VeqSqlI18n === "undefined" ? type : VeqSqlI18n.translateText(type))}</small>`; li.onmousedown = (e) => { e.preventDefault(); accept(i); }; sug.appendChild(li); });
  paintSel();
  const cw = meas.getBoundingClientRect().width / 100, ln = editor.value.slice(0, editor.selectionStart).split("\n"), code = $(".code");
  sug.style.top = Math.min(12 + ln.length * 20 - editor.scrollTop + 2, code.clientHeight - 30) + "px";
  sug.style.left = Math.min(14 + ln.at(-1).length * cw - editor.scrollLeft, code.clientWidth - 250) + "px"; sug.classList.remove("hidden");
}
function hideSuggest() { busyN++; sug.classList.add("hidden"); cands = []; }
function paintSel() { [...sug.children].forEach((li, i) => li.classList.toggle("sel", i === sel)); sug.children[sel]?.scrollIntoView({ block: "nearest" }); }
function accept(i) {
  if (editor.readOnly) return hideSuggest();
  const c = cands[i]; if (!c) return; const w = wordBefore(), len = c.replaceLength ?? (w.length - (w.lastIndexOf(".") + 1)), s = editor.selectionStart;
  const value=c.insertText ?? c.label;
  if (c.replaceLength != null) { hideSuggest(); replaceRange(s-len,s,value,s-len+value.length); return; }
  editor.value=editor.value.slice(0,s-len)+value+editor.value.slice(s);editor.selectionStart=editor.selectionEnd=s-len+value.length;hideSuggest();paintEditor();
}
editor.addEventListener("input", () => { const tab=curTab(); if (tab?.kind === "macro") { tab.macroErrorLine=null; tab.macroRequest=(tab.macroRequest || 0)+1; globalThis.VeqSqlMacroTabs?.render?.(tab); } saveEditor(); queueWorkspaceSave(); paintEditor(); showSuggest(false); });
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
  if (t.kind === "macro") {
    showMenu(e.clientX, e.clientY, [
      { menuKey:"macro_validate", kbd:"F5", fn:()=>globalThis.VeqSqlMacroTabs?.validate() }, "-",
      { menuKey:"menu_toggle_line_comment", kbd:"Ctrl+/", fn:toggleLineComment },
      { menuKey:"menu_toggle_block_comment", kbd:"Ctrl+Shift+/", disabled:!hasSel, fn:toggleBlockComment }, "-",
      { menuKey:"menu_cut", kbd:"Ctrl+X", disabled:!hasSel, fn:cutSelectionSafely },
      { menuKey:"copy", kbd:"Ctrl+C", disabled:!hasSel, fn:()=>clip(cur()) },
      { menuKey:"menu_paste", kbd:"Ctrl+V", fn:async()=>{ try { insertAtCursor(await navigator.clipboard.readText()); } catch { const values={shortcut:globalThis.VeqSqlPlatform?.shortcut("Ctrl+V") ?? "Ctrl+V"}; setMsg(VeqSqlI18n.translate("paste_shortcut", values), true, false, {key:"paste_shortcut",values}); } } },
      { menuKey:"menu_select_all", kbd:"Ctrl+A", fn:()=>{editor.focus(); editor.select();} },
    ]);
    return;
  }
  showMenu(e.clientX, e.clientY, [
    ...(hasSel ? [{ menuKey: "menu_run_selected", kbd: "Ctrl+Enter", disabled: !t.conn, fn: () => run("sel") }] : []),
    { menuKey: "menu_run_at_cursor", kbd: hasSel ? "" : "Ctrl+Enter", disabled: !t.conn, fn: () => run("stmt") },
    { menuKey: "menu_show_plan", disabled: !t.conn, fn: () => run("explain") },
    { menuKey: "run_all", kbd: "F5", disabled: !t.conn, fn: () => run("all") },
    { menuKey: "auto_compare", disabled: !t.conn, fn: () => run("compare") },
    "-",
    { menuKey: hasSel ? "menu_format_selection" : "menu_format_sql", kbd: "Ctrl+Shift+F", fn: formatAction },
    { menuKey: "menu_set_parameters", disabled: !findParams(editor.value, isPostgresTab(), isMssqlTab(), isMysqlTab()).length, fn: () => openParamSettings() },
    { menuKey: "menu_toggle_line_comment", kbd: "Ctrl+/", fn: toggleLineComment },
    { menuKey: "menu_toggle_block_comment", kbd: "Ctrl+Shift+/", disabled: !hasSel, fn: toggleBlockComment },
    "-",
    { menuKey: "menu_cut", kbd: "Ctrl+X", disabled: !hasSel, fn: cutSelectionSafely },
    { menuKey: "copy", kbd: "Ctrl+C", disabled: !hasSel, fn: () => clip(cur()) },
    { menuKey: "menu_paste", kbd: "Ctrl+V", fn: async () => { try { insertAtCursor(await navigator.clipboard.readText()); } catch { const values={shortcut:globalThis.VeqSqlPlatform?.shortcut("Ctrl+V") ?? "Ctrl+V"}; setMsg(VeqSqlI18n.translate("paste_shortcut", values), true, false, {key:"paste_shortcut",values}); } } },
    { menuKey: "menu_select_all", kbd: "Ctrl+A", fn: () => { editor.focus(); editor.select(); } },
  ]);
});
$("#btnRun").onclick = () => run("all");
$("#btnRefreshResult").onclick = refreshResult;
$("#resultWhereInput").addEventListener("input", (event) => {
  const tab = curTab(), outcome = !tab.logActive && tab.evidenceIndex == null ? tab.outcomes[tab.rtab] : null;
  if (!outcome) return;
  outcome.whereDraft = event.target.value;
  $("#resultWhereClear").disabled = !(outcome.whereDraft || outcome.whereApplied);
});
$("#resultWhereInput").addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); applyResultWhere(); }
});
$("#resultWhereApply").onclick = applyResultWhere;
$("#resultWhereClear").onclick = () => {
  const tab=curTab(), outcome=tab.outcomes[tab.rtab];
  if (!outcome) return;
  outcome.whereDraft="";
  $("#resultWhereInput").value="";
  applyResultWhere();
};
function setResultWhereOpen(open) {
  const editor = $("#resultWhereEditor"), toggle = $("#resultWhereToggle");
  editor.hidden = !open;
  $("#resultWhereBar").classList.toggle("is-open", open);
  toggle.textContent = open ? "\u25b4" : "\u25be";
  toggle.setAttribute("aria-expanded", String(open));
}
$("#resultWhereToggle").onclick = () => setResultWhereOpen($("#resultWhereEditor").hidden);

addEventListener("keydown", (e) => {
  if ((e.key === "F10" || e.key === "F8") && !e.defaultPrevented && !e.ctrlKey && !e.shiftKey && !e.altKey && !e.metaKey && !document.querySelector("dialog[open]") && curTab()?.kind === "macro" && curTab()?.macroDebugPaused) {
    e.preventDefault(); $(e.key === "F10" ? "#macroDebugStep" : "#macroDebugContinue").click(); return;
  }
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
  $(".f-default-schema")?.classList.toggle("hidden", !["postgres", "oracle"].includes(k));
  $(".net").classList.toggle("hidden", ["sqlite", "odbc", "access", "oracle"].includes(k)); $(".f-db").classList.toggle("hidden", ["sqlite", "odbc", "access", "oracle"].includes(k));
  $(".f-file").classList.toggle("hidden", k !== "sqlite"); $(".f-odbc").classList.toggle("hidden", k !== "odbc"); $(".auth").classList.toggle("hidden", k === "sqlite");
  $("#directAdapterHint")?.classList.toggle("hidden", k !== "access" || form.connection_backend?.value !== "direct");
  $(".f-direct-backend")?.classList.toggle("hidden", !["access", "oracle"].includes(k));
  if (form.connection_backend?.value === "direct") { form.oracle_method.value = "direct"; }
  if (form.oracle_driver) form.oracle_driver.closest("label")?.classList.toggle("hidden", form.connection_backend?.value === "direct");
  if (form.oracle_method?.options) for (const option of form.oracle_method.options) if(option.value === "tns") option.disabled = form.connection_backend?.value === "direct";
  $(".f-access").classList.toggle("hidden", k !== "access"); $(".f-oracle").classList.toggle("hidden", k !== "oracle");
  $(".oracle-direct").classList.toggle("hidden", form.oracle_method.value !== "direct"); $(".oracle-tns").classList.toggle("hidden", form.oracle_method.value !== "tns");
  form.port.placeholder = { mysql: "3306", postgres: "5432", mssql: "1433" }[k] || "";
  if (typeof updateReadOnlyProtectionNotice === "function") updateReadOnlyProtectionNotice({kind:k, read_only:!!form.read_only?.checked}, "#readOnlyConnectionHint");
}
form.kind.onchange = syncKind;
if (form.connection_backend) form.connection_backend.onchange = syncKind;
if (form.ssl_mode) form.ssl_mode.onchange = syncKind;
form.oracle_method.onchange = syncKind;
if (form.read_only) form.read_only.onchange = syncKind;
async function chooseConnectionFile(kind, input) {
  if (!T) return setMsg("ファイル選択はアプリ版で利用できます", true);
  const epoch = connDialogEpoch;
  await guard(async () => { const allFiles = typeof VeqSqlI18n === "undefined" ? undefined : VeqSqlI18n.translate("file_filter_all"); const path = await invoke("choose_connection_file", { kind, allFiles }); if (path && epoch === connDialogEpoch && dlg.open) { input.value = path; connFormRevision++; $("#connTestResult").textContent = ""; delete $("#connTestResult").dataset?.i18n; delete $("#connTestResult").dataset?.i18nError; } });
}
$("#chooseSqliteFile").onclick = () => chooseConnectionFile("sqlite", form.database_file);
$("#chooseAccessFile").onclick = () => chooseConnectionFile("access", form.access_file);
$("#chooseOracleFile").onclick = () => chooseConnectionFile("oracle-tns", form.oracle_tns_file);
function openDialog(c) {
  if (savingConnection) return setMsg("接続設定の保存中です", true);

  connDialogEpoch++; connFormRevision = 0; $("#connTest").disabled = false; $("#connTestResult").textContent = ""; delete $("#connTestResult").dataset?.i18n; delete $("#connTestResult").dataset?.i18nError; $("#connTestResult").classList.remove("err");
  form.reset(); form.dataset.id = c?.id || "";
  if (form.color_category && typeof VeqSqlConnectionColors !== "undefined") {
    const selected = c ? VeqSqlConnectionColors.get(c.id) : null;
    form.color_category.value = selected?.category || "";
    form.custom_color.value = selected?.category === "custom" ? selected.color : "#748eea";
    $("#connectionCustomColorRow").hidden = form.color_category.value !== "custom";
  }
  if (form.connection_backend) form.connection_backend.value = globalThis.VeqSqlPlatform?.mac || /driver\s*=\s*\{?VeqSQL (Access|Oracle) Direct/i.test(c?.odbc_conn_str || "") ? "direct" : "native";
  if (typeof VeqSqlTls !== "undefined") VeqSqlTls.configure(form, c);
  delete form.dataset.connectAfterSave;
  const saveButton = $("#connSave"); saveButton.dataset.i18n = "save";
  saveButton.textContent = typeof VeqSqlI18n === "undefined" ? "保存" : VeqSqlI18n.translate("save");
  if (c) {
    if (form.default_schema) form.default_schema.value = c.default_schema || "";
    form.name.value = c.name; form.kind.value = c.kind; form.host.value = c.host || ""; form.port.value = c.port || "";
    form.database.value = c.kind === "sqlite" ? "" : c.database; form.database_file.value = c.kind === "sqlite" ? c.database : "";
    form.user.value = c.user || ""; form.odbc_conn_str.value = c.odbc_conn_str || ""; form.read_only.checked = !!c.read_only;
    if (c.kind === "odbc") {
      const a = connectionAttributes(c.odbc_conn_str || ""), mode = a?.get("safesql_mode"), driver = a?.get("driver") || "", dbq = a?.get("dbq") || "";
      const only = (keys) => a && [...a.keys()].every((key) => keys.includes(key));
      if ((mode === "access" || !mode) && /^(microsoft access driver\b|veqsql access direct$)/i.test(driver) && dbq && only(["driver", "dbq", "safesql_mode"])) { form.kind.value = "access"; form.access_file.value = dbq; }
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

  if (savingConnection || document.querySelector("dialog[open]")) return setMsg("開いている画面を閉じてからドロップしてください", true);
  openDialog(null);
  form.kind.value = file.kind;
  (file.kind === "sqlite" ? form.database_file : form.access_file).value = file.path;
  form.dataset.connectAfterSave = "true";
  const saveButton = $("#connSave"); saveButton.dataset.i18n = "save_connect";
  saveButton.textContent = typeof VeqSqlI18n === "undefined" ? "保存して接続" : VeqSqlI18n.translate("save_connect");
  syncKind();
  form.name.focus();
}
async function delConn(c) {
  if (S.federatedBusy?.has(c.id)) return setMsg("SQL実行中の接続は削除できません", true);
  if (S.tabs.some((t) => t.conn === c.id && runningTabs.has(t))) return setMsg("SQL実行中の接続は削除できません", true);
  const unknown = S.txUncertain?.has(c.id);
  const message = typeof VeqSqlI18n === "undefined" ? (unknown ? `接続「${c.name}」のSQLの結果と接続状態が不明です。削除すると未コミットの変更が失われる可能性があります。削除しますか？` : S.tx.has(c.id) ? `接続「${c.name}」には未コミットの変更があります。削除すると変更は破棄されます。削除しますか？` : `接続「${c.name}」を削除しますか？`) : VeqSqlI18n.translate(unknown ? "confirm_delete_unknown" : S.tx.has(c.id) ? "confirm_delete_tx" : "confirm_delete_connection", { name: c.name });
  if (!await confirmConnectionAction(message)) return;
  if (S.federatedBusy?.has(c.id)) return setMsg("SQL実行中の接続は削除できません", true);
  if (S.tabs.some((t) => t.conn === c.id && runningTabs.has(t))) return setMsg("SQL実行中の接続は削除できません", true);
  try { await invoke("delete_connection", { id: c.id }); }
  catch (error) { S.txUncertain?.add(c.id); setMsg(`${typeof VeqSqlI18n === "undefined" ? "接続の削除を確認できません。状態を確認してください" : VeqSqlI18n.translate("delete_unknown_error")}: ${error}`, true, false, {key:"delete_unknown_error",raw:String(error)}); return; }
  if (typeof VeqSqlConnectionColors !== "undefined") { VeqSqlConnectionColors.set(c.id, ""); void flushWorkspace().catch(() => {}); }
  S.open.delete(c.id); S.tx.delete(c.id); S.txUncertain?.delete(c.id);
  if (typeof VeqSqlTls !== "undefined") VeqSqlTls.disconnected(c.id);
  S.tabs.forEach((t) => { if (t.conn === c.id) t.conn = null; }); if (S.activeConn === c.id) S.activeConn = null;
  await refreshConns(); renderChrome();
}
if (typeof form !== "undefined" && form.color_category) form.color_category.addEventListener("change", () => { $("#connectionCustomColorRow").hidden = form.color_category.value !== "custom"; });
$("#btnNewConn").onclick = () => openDialog(null);
$("#connCancel").onclick = () => dlg.close();
function connectionFormConfig() {
  const k = form.kind.value;
  const direct = form.connection_backend?.value === "direct" || !!globalThis.VeqSqlPlatform?.mac;
  const config = {
    id: form.dataset.id || crypto.randomUUID(), name: form.name.value.trim(), kind: ["access", "oracle"].includes(k) ? "odbc" : k, host: form.host.value.trim(), port: form.port.value ? Number(form.port.value) : null,
    database: k === "sqlite" ? form.database_file.value.trim() : form.database.value.trim(), user: form.user.value.trim(), odbc_conn_str: form.odbc_conn_str.value.trim(), read_only: form.read_only.checked,
    default_schema: ["postgres", "oracle"].includes(k) ? (form.default_schema?.value.trim() || null) : null,
    ...(typeof VeqSqlTls === "undefined" ? {} : VeqSqlTls.fields(form)),
  };
  if (k === "access") {
    const file = form.access_file.value.trim(); if (!/\.(accdb|mdb)$/i.test(file)) connectionValidation("Accessの .accdb または .mdb ファイルを指定してください");
    if (/[;{}]/.test(file)) connectionValidation("このAccessドライバーではファイルパスにセミコロン、波括弧、前後の空白を使用できません");
    config.host = ""; config.port = null; config.database = ""; config.odbc_conn_str = `Driver=${direct ? "{VeqSQL Access Direct}" : "{Microsoft Access Driver (*.mdb, *.accdb)}"};DBQ=${odbcValue(file)};SAFESQL_MODE={access};`;
  } else if (k === "oracle") {
    const driver = direct ? "VeqSQL Oracle Direct" : form.oracle_driver.value.trim(); if (!direct && !/^oracle\b/i.test(driver)) connectionValidation("Oracle ODBCドライバーを指定してください");
    let dbq, extra = "";
    if (!direct && form.oracle_method.value === "tns") {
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
form.addEventListener("input", () => { connFormRevision++; $("#connTestResult").textContent = ""; delete $("#connTestResult").dataset?.i18n; delete $("#connTestResult").dataset?.i18nError; });
form.addEventListener("change", () => { connFormRevision++; $("#connTestResult").textContent = ""; delete $("#connTestResult").dataset?.i18n; delete $("#connTestResult").dataset?.i18nError; });
$("#connTest").onclick = async () => {
  const button = $("#connTest"), result = $("#connTestResult"), epoch = connDialogEpoch, revision = connFormRevision;
  if (button.disabled || savingConnection) return;
  if (!form.reportValidity()) return;
  delete result.dataset?.i18nError;
  if (!T) { if(result.dataset)result.dataset.i18n="legacy_b6f811cf2f8f"; result.textContent = typeof VeqSqlI18n === "undefined" ? "接続テストはアプリ版で利用できます" : VeqSqlI18n.translate("legacy_b6f811cf2f8f"); return; }
  button.disabled = true; result.classList.remove("err"); if(result.dataset)result.dataset.i18n="legacy_c1822046d14a"; result.textContent = typeof VeqSqlI18n === "undefined" ? "接続を確認しています…" : VeqSqlI18n.translate("legacy_c1822046d14a");
  try {
    await invoke("test_connection", { config: connectionFormConfig(), password: form.password.value || null });
    if (epoch === connDialogEpoch && revision === connFormRevision && dlg.open) {if(result.dataset)result.dataset.i18n="legacy_d9c8f568aa47";result.textContent = typeof VeqSqlI18n === "undefined" ? "接続できました" : VeqSqlI18n.translate("legacy_d9c8f568aa47");}
  } catch (error) {
    if (typeof VeqSqlTls !== "undefined" && VeqSqlTls.safeDiagnostic(error)) {
      if (epoch === connDialogEpoch && revision === connFormRevision && dlg.open) {
        delete result.dataset?.i18n;
        if(result.dataset) result.dataset.i18nError=error;
        result.textContent = VeqSqlI18n.translateText(error);
        result.classList.add("err");
      }
      return;
    }
    if (epoch === connDialogEpoch && revision === connFormRevision && dlg.open) { delete result.dataset?.i18n; const message = error?.validation ? error.message : typeof error === "string" && (error.startsWith("tnsnames.ora:") || error === "このAccessドライバーではファイルパスにセミコロン、波括弧、前後の空白を使用できません") ? error : "接続できませんでした。接続先と認証情報を確認してください"; if(result.dataset)result.dataset.i18nError=message; result.textContent = typeof VeqSqlI18n === "undefined" ? message : VeqSqlI18n.translateText(message); result.classList.add("err"); }
  } finally { if (epoch === connDialogEpoch) button.disabled = false; }
};
form.onsubmit = (e) => {
  e.preventDefault();
  if (savingConnection) return;
  return guard(async () => {
    savingConnection = true;
    const saveButton = $("#connSave"); saveButton.disabled = true;
    try {
      connFormRevision++;
      const result = $("#connTestResult");
      result.textContent = "";
      delete result.dataset?.i18n;
      delete result.dataset?.i18nError;
      result.classList.remove("err");
      const config = connectionFormConfig(), editing = !!form.dataset.id;
      const connectAfterSave = !editing && ["access", "sqlite"].includes(form.kind.value) && form.dataset.connectAfterSave === "true";
      const palette = typeof VeqSqlConnectionColors === "undefined" || !form.color_category ? null : VeqSqlConnectionColors;
      const currentColor = palette?.get(config.id);
      const category = form.color_category?.value || "";
      const customColor = form.custom_color?.value;
      const colorChanged = palette && (category !== (currentColor?.category || "") ||
        (category === "custom" && palette.color(customColor) !== currentColor?.color));
      if (colorChanged && T && !workspaceAvailable) throw Error(VeqSqlI18n.translate("connection_color_save_error"));
      if (editing && S.open?.has(config.id)) {
        if (S.busy?.has(config.id) || S.federatedBusy?.has(config.id) ||
          S.tabs.some((tab) => tab.conn === config.id && runningTabs.has(tab))) {
          throw Error("接続が使用中です。処理の終了後に切断してから設定を変更してください");
        }
        if (S.tx?.has(config.id) || S.txUncertain?.has(config.id)) {
          throw Error("接続中は設定を変更できません。トランザクションを処理して切断してから再試行してください");
        }
        await invoke("disconnect", { id: config.id, onlyIfIdle: true });
        clearDisconnectedConnection(config.id);
      }
      await invoke("save_connection", { config, password: form.password.value || null });
      if (colorChanged) {
        palette.set(config.id, category, customColor);
        try {
          await flushWorkspace();
        } catch (error) {
          palette.set(config.id, currentColor?.category || "", currentColor?.color);
          await refreshConns();
          throw Error(`${VeqSqlI18n.translate("connection_color_partial_error")}: ${error}`);
        }
      }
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
    } catch (error) {
      if (!dlg.open) throw error;
      const result = $("#connTestResult");
      const message = typeof error?.message === "string" ? error.message : String(error);
      if (result.dataset) result.dataset.i18nError = message;
      result.textContent = typeof VeqSqlI18n === "undefined" ? message : VeqSqlI18n.translateText(message);
      result.classList.add("err");
    } finally { savingConnection = false; saveButton.disabled = false; }
  });
};
async function refreshConns() {
  S.conns = await invoke("list_connections"); renderTree(); renderChrome();
  // Query bindings display connection names, so a rename or removal must
  // refresh the list as well. Its own revision guard discards stale requests.
  void globalThis.VeqSqlMacroQuerySidebar?.refresh?.();
}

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
function normalizeReviewLimit(value) {
  if (value === "unlimited") return value;
  return Number.isInteger(value) && value >= 1 && value <= 1_000_000 ? value : null;
}
function storedReviewLimit() {
  try { return normalizeReviewLimit(JSON.parse(store.get("writeReviewLimit"))); }
  catch { return null; }
}
function storedUnverifiedWritePolicy() {
  const saved = store.get("rejectUnverifiedWrites");
  return saved !== null && saved !== "false";
}
function storedAutomaticWriteComparison() {
  return store.get("automaticWriteComparison") !== "false";
}
let currentReviewLimit = storedReviewLimit();
if ($("#btnSettings")) {
  const settings = $("#settingsDlg"), limit = $("#reviewLimit"), custom = $("#reviewLimitCustom");
  const rejectUnverified = $("#rejectUnverifiedWrites");
  function showCustomLimit() {
    const visible = limit.value === "custom";
    $("#reviewLimitCustomLabel").hidden = !visible;
    custom.disabled = !visible;
    custom.required = visible;
  }
  $("#btnSettings").onclick = () => {
    if (typeof VeqSqlConnectionColors !== "undefined") {
      const colors = VeqSqlConnectionColors.snapshot().palette;
      $("#connectionColorProduction").value=colors.production; $("#connectionColorTest").value=colors.test; $("#connectionColorDevelopment").value=colors.development;
    }
    const value = currentReviewLimit ?? 5000;
    limit.value = [5000, 10000, 50000, 100000, "unlimited"].includes(value) ? String(value) : "custom";
    custom.value = limit.value === "custom" ? value : "";
    rejectUnverified.checked = storedUnverifiedWritePolicy();
    if ($("#automaticWriteComparison")) $("#automaticWriteComparison").checked = storedAutomaticWriteComparison();
    showCustomLimit();
    settings.showModal();
    globalThis.VeqSqlMacroTabs?.openSettings();
  };
  limit.onchange = showCustomLimit;
  $("#settingsCancel").onclick = () => { if (!globalThis.VeqSqlMacroTabs?.isSavingSettings()) settings.close(); };
  settings.addEventListener?.("cancel",event=>{ if (globalThis.VeqSqlMacroTabs?.isSavingSettings()) event.preventDefault(); });
  $("#settingsForm").onsubmit = async event => {
    event.preventDefault();
    const value = normalizeReviewLimit(limit.value === "custom" ? custom.valueAsNumber : limit.value === "unlimited" ? "unlimited" : Number(limit.value));
    if (value === null) { custom.reportValidity(); return; }
    if (globalThis.VeqSqlMacroTabs?.enabled && !(await globalThis.VeqSqlMacroTabs.saveSettings())) return;
    if (typeof VeqSqlConnectionColors !== "undefined") {
      const previousColors = VeqSqlConnectionColors.snapshot();
      const palette = {production:$("#connectionColorProduction").value, test:$("#connectionColorTest").value, development:$("#connectionColorDevelopment").value};
      if (JSON.stringify(palette) !== JSON.stringify(previousColors.palette)) {
        if (T && !workspaceAvailable) { setMsg(VeqSqlI18n.translate("connection_color_save_error"), true); return; }
        VeqSqlConnectionColors.setPalette(palette);
        try { await flushWorkspace(); } catch (error) { VeqSqlConnectionColors.restore(previousColors); return; }
        renderTree(); renderChrome();
      }
    }
    currentReviewLimit = value;
    store.set("writeReviewLimit", JSON.stringify(value));
    store.set("rejectUnverifiedWrites", String(rejectUnverified.checked));
    if ($("#automaticWriteComparison")) store.set("automaticWriteComparison", String($("#automaticWriteComparison").checked));
    settings.close();
  };
}
function setLanguage(language) {
  const selected = VeqSqlI18n.listLanguages().includes(language) ? language : "ja";
  VeqSqlI18n.setLanguage(selected);
  document.documentElement.lang = selected;
  document.documentElement.dir = VeqSqlI18n.direction(selected);
  $("#languageSelect").value = selected;
  VeqSqlI18n.apply(document);
  const connError = $("#connTestResult");
  if (connError?.dataset?.i18nError) connError.textContent = VeqSqlI18n.translateText(connError.dataset.i18nError);
  if (typeof updatePos === "function") updatePos();
  if (typeof T !== "undefined" && T && typeof invoke === "function") {
    setLanguage.trayUpdate = (setLanguage.trayUpdate || Promise.resolve())
      .catch(() => {}).then(() => invoke("set_tray_language", {language:selected})).catch(() => {});
  }
  renderStatusMessage();
  store.set("language", selected);
}
for (const [code, label] of Object.entries({
  "zh-CN": "简体中文", ko: "한국어", es: "Español", de: "Deutsch",
  fr: "Français", ar: "العربية", "pt-BR": "Português (Brasil)", hi: "हिन्दी",
})) {
  if (!VeqSqlI18n.listLanguages().includes(code)) continue;
  const option = document.createElement("option");
  option.value = code;
  option.textContent = label;
  $("#languageSelect").append(option);
}
$("#languageSelect").onchange = (event) => { setLanguage(event.target.value); hideMenu(); hideSuggest(); renderTree(); if (S.tabs.length) { renderChrome(); renderResults(); } };
if (globalThis.VeqSqlPlatform?.mac) {
  for (const option of form.kind.options) {
    if (option.value !== "odbc") continue;
    option.disabled = true;
    option.dataset.i18n = `${option.value}_macos`;
  }
  if (form.connection_backend) { form.connection_backend.value="direct"; for(const option of form.connection_backend.options) option.disabled=option.value==="native"; }
  $('[data-i18n="password_help"]').dataset.i18n = "password_help_macos";
  for (const hint of document.querySelectorAll("kbd")) hint.textContent = globalThis.VeqSqlPlatform.shortcut(hint.textContent);
}
setLanguage(store.get("language") || "ja");
renderStatusMessage();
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
  const macroRunning = () => S.tabs.some((tab) => tab.kind === "macro" && tab.macroBusy);
  const fileSaving = () => S.tabs.some((tab) => savingTabs.has(tab));
  const waitForSql = () => setMsg("SQL実行中は終了できません。実行が終わってから終了してください", true);
  const waitForSave = () => setMsg("ファイル保存中は終了できません。保存が終わってから終了してください", true);
  let closePending = false, closingWithTransaction = false, trayReady = false, quitRequested = false;
  if (T && T.event && T.event.listen) {
    invoke("tray_available").then(value => { trayReady = value === true; }).catch(() => {});
    T.event.listen("tray-exit-request", () => {
      if (sqlRunning()) return waitForSql();
      if (fileSaving()) return waitForSave();
      quitRequested = true; closingWithTransaction = false; void persistAndClose();
    }).catch(() => {});
  }
  const persistAndClose = async () => {
    if (closePending) return;
    closePending = true;
    editor.readOnly = true;
    try {
      await flushWorkspace();
      await globalThis.VeqSqlQueryHistory?.flush();
      if (sqlRunning()) return waitForSql();
      if (fileSaving()) return waitForSave();
      if (T && T.event && T.event.listen) trayReady=await invoke("tray_available").catch(()=>false);
      if ((!trayReady || quitRequested) && macroRunning()) { quitRequested=false;setMsg(VeqSqlI18n.translate("macro_exit_running"),true,false,{key:"macro_exit_running"});return; }
      if ((!trayReady || quitRequested) && (S.tx.size || S.txUncertain.size) && !closingWithTransaction) {
        const unknown = S.txUncertain.size > 0;
        const title = closeDlg.querySelector("h2"), help = closeDlg.querySelector("p");
        title.textContent = VeqSqlI18n.translate(unknown ? "unknown_close_title" : "uncommitted_title");
        help.textContent = VeqSqlI18n.translate(unknown ? "unknown_close_help" : "uncommitted_help");
        if (!closeDlg.open) closeDlg.showModal(); return;
      }
      if (trayReady && !quitRequested) await invoke("hide_main_to_tray");
      else {
        if (!trayReady && !quitRequested && T && T.event && T.event.listen && await invoke("macro_feature_enabled")) {
          let tasks;
          try { tasks=await invoke("list_macro_tasks"); } catch { tasks=null; }
          if (!Array.isArray(tasks) || tasks.length>0) {
            const choice=await fileChoice(VeqSqlI18n.translate("macro_task_no_tray_title"),VeqSqlI18n.translate("macro_task_no_tray_help"),
              [[null,VeqSqlI18n.translate("cancel")],["exit",VeqSqlI18n.translate("exit")]]);
            if(choice!=="exit")return;
          }
        }
        if (T && T.event && T.event.listen && !(await invoke("prepare_scheduler_exit"))) {
          quitRequested=false;setMsg(VeqSqlI18n.translate("macro_task_exit_running"),true,false,{key:"macro_task_exit_running"});return;
        }
        try { await appWindow.destroy(); }
        catch (error) { if (T && T.event && T.event.listen) await invoke("cancel_scheduler_exit"); throw error; }
      }
    } catch (error) { quitRequested = false; setMsg(`終了できません: ${error}`, true, true); }
    finally { closePending = false; syncEditorReadOnly(curTab()); }
  };
  $("#closeCancel").onclick = () => { closingWithTransaction = false; quitRequested = false; closeDlg.close(); };
  $("#closeConfirm").onclick = () => { closeDlg.close(); closingWithTransaction = true; void persistAndClose(); };
  appWindow.onCloseRequested((event) => {
    event.preventDefault();
    if (sqlRunning()) return waitForSql();
    if (fileSaving()) return waitForSave();
    quitRequested = false; closingWithTransaction = false; void persistAndClose();
  }).catch((error) => setMsg(`終了時の確認を設定できません: ${error}`, true, true));
}
S.tabs.push({ id: ++S.seq, kind:"sql", title: queryTitle(1), queryNumber:1, sql: "", conn: null, outcomes: [], rtab: 0 });
Object.assign(curTab(), { savedText: curTab().sql, encoding: "utf8", bom: false, eol: "cr_lf" });
loadEditor(); renderResults();
// Remove only the untouched example inserted by older releases; user SQL is preserved.
const legacyDefaultExample = "-- \u652f\u6255\u6e08\u307f\u306e\u6ce8\u6587\uff08\u30d1\u30e9\u30e1\u30fc\u30bf :status \u3068 :min_total \u3092\u4f7f\u7528\uff09\nselect c.id, c.name, o.total from customers c join orders o on o.customer_id = c.id where o.status = :status and o.total >= :min_total order by o.total desc limit 50;\n\n/* \u5546\u54c1\u4e00\u89a7 */\nselect id, name, price from products where active = 1;";
function restoreWorkspaceTab(tab) {
  const legacy = (tab.kind === undefined || tab.kind === "sql") && tab.sql === legacyDefaultExample && tab.savedText == null && !tab.filePath;
  return { ...tab, ...(legacy ? {sql:"", savedText:""} : {}), kind: tab.kind || "sql", file: null, outcomes: [], rtab: 0 };
}
async function initializeWorkspace() {
  if (!T) return;
  editor.readOnly = true;
  const mainApp = document.querySelector(".app"); if (mainApp) mainApp.inert = true;
  try {
    const raw = await invoke("load_workspace");
    if (raw) {
      const stored = JSON.parse(raw);
      if (stored.version !== 1 || !Array.isArray(stored.open) || !Array.isArray(stored.closed)) throw Error("タブ保存先を利用できません");
      if (typeof VeqSqlConnectionColors !== "undefined") VeqSqlConnectionColors.restore(stored.connectionColors);
      if (Array.isArray(stored.connectionOrder)) connectionOrder = [...new Set(stored.connectionOrder.filter(id => typeof id === "string" && id.length <= 128))].slice(0,10000);
      if (stored.connectionFolders !== undefined) {
        if (!Array.isArray(stored.connectionFolders) || stored.connectionFolders.length > 1000 || stored.connectionFolders.some(f => !f || typeof f.id !== "string" || f.id.length > 128 || typeof f.name !== "string" || !f.name.trim() || f.name.length > 80) || new Set(stored.connectionFolders.map(f=>f.id)).size !== stored.connectionFolders.length) throw Error("接続フォルダーの保存内容が不正です");
        connectionFolders=stored.connectionFolders.map(f=>({id:f.id,name:f.name,open:f.open !== false}));
      }
      if (stored.connectionFolderAssignments !== undefined) {
        if (!stored.connectionFolderAssignments || typeof stored.connectionFolderAssignments !== "object" || Array.isArray(stored.connectionFolderAssignments)) throw Error("接続フォルダーの分類が不正です");
        const validFolderIds=new Set(connectionFolders.map(f=>f.id));
        connectionFolderAssignments=Object.create(null);
        for (const [id,folder] of Object.entries(stored.connectionFolderAssignments)) if (id.length<=128 && typeof folder === "string" && validFolderIds.has(folder)) connectionFolderAssignments[id]=folder;
      }
      const valid = (tab) => tab && typeof tab.sql === "string" && typeof tab.title === "string" && (tab.kind === undefined || tab.kind === "sql" || tab.kind === "macro");
      if (!stored.open.every(valid) || !stored.closed.every(valid)) throw Error("タブ保存先を利用できません");
      closedWorkspaceTabs = stored.closed;
      if (stored.open.length) {
        S.tabs = stored.open.map(restoreWorkspaceTab);
        S.seq = Math.max(Number(stored.seq) || 0, ...S.tabs.map((tab) => Number(tab.id) || 0));
        S.cur = Math.min(Math.max(Number(stored.cur) || 0, 0), S.tabs.length - 1);
        orderQueryTabs(curTab());
      }
      loadEditor(); renderChrome(); renderResults(); renderTree();
    }
    workspaceAvailable = true;
    await flushWorkspace();
  } catch (error) { workspaceAvailable = false; setMsg(`タブの復元・保存に失敗しました: ${error}`, true, true); }
  finally { if (mainApp) mainApp.inert = false; syncEditorReadOnly(curTab()); }
}
function applyReleaseRestrictions(enabled) {
  if (!enabled) return;
  for (const [value, key, fallback] of [["odbc", "odbc_unavailable", "ODBC詳細設定（今回の版では利用不可）"]]) {
    const option = form.kind.querySelector(`option[value="${value}"]`); if (!option) continue;
    if (globalThis.VeqSqlPlatform?.mac) continue;
    option.disabled = true; option.dataset.i18n = key; option.textContent = typeof VeqSqlI18n === "undefined" ? fallback : VeqSqlI18n.translate(key);
  }
}
if (T) invoke("release_restrictions_enabled").then(applyReleaseRestrictions).catch(() => {});
$("#cellTextClose")?.addEventListener?.("click",()=>$("#cellTextDlg").close());
setupSavedResults();
const workspaceReady = initializeWorkspace();
guard(async () => {
  try {
    await refreshConns();
    const ids = T ? (await invoke("demo_autoconnect_ids") || []) : [];
    if (ids.length) {
      await workspaceReady;
      const attempts = await Promise.allSettled(ids.map(connectConn));
      const connected = ids.filter((_, i) => attempts[i].status === "fulfilled");
      const failed = ids.filter((_, i) => attempts[i].status === "rejected").map(id => conn(id)?.name || id);
      for (const id of connected) {
        S.exp.add(pk(id, []));
        void loadKids(id, []).catch(() => {});
      }
      if (!curTab().conn && connected.length) {
        curTab().conn = S.activeConn = connected[0];
        renderChrome(); paintEditor();
      }
      const message = failed.length
        ? VeqSqlI18n.translate("demo_connection_partial", {names: failed.join(", ")})
        : VeqSqlI18n.translate("demo_connection_ready", {count: connected.length});
      setMsg(message, failed.length > 0);
      await invoke("demo_connection_completed", {connected: connected.length});
    }
  } finally {
    // The local results tree is independent of demo database startup.
    if (conn(SAVED_RESULTS_ID)) await refreshSavedResultTree();
  }
});
if (T?.event?.listen) {
  T.event.listen("selected-text-files", ({ payload }) => {
    document.body.classList.remove("sql-drop-ready");
    if (!payload.length) return setMsg("読み込める .sql または .txt ファイルがありません", true);
    void guard(async () => { await workspaceReady; await openSelectedFiles(payload); });
  }).catch((error) => setMsg(`ファイルのドロップを設定できません: ${error}`, true, true));
  T.event.listen("selected-database-files", ({ payload }) => {
    document.body.classList.remove("sql-drop-ready");
    void guard(async () => { await workspaceReady; openDroppedDatabase(payload); });
  }).catch((error) => setMsg(`ファイルのドロップを設定できません: ${error}`, true, true));
  T.event.listen("sql-file-drag", ({ payload }) => {
    document.body.classList.toggle("sql-drop-ready", payload);
  }).catch(() => {});
}
