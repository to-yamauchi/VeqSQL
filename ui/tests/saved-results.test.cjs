const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../app.js"), "utf8");
const code = source.slice(source.indexOf("function resultForSaving("), source.indexOf("function accessComparisonBefore("));

function fixture() {
  const result = {columns:["id", "label"], rows:[[{t:"Int", v:1}, {t:"Text", v:"first"}]]};
  const tab = {rtab:0, outcomes:[{status:"ok", result}]};
  const elements = new Map(), calls = [], activity = new WeakMap();
  const $ = (id) => {
    if (!elements.has(id)) elements.set(id, {
      value:"", textContent:"", disabled:false, open:false,
      children:[], replaceChildren() { this.children=[]; }, appendChild(child) { this.children.push(child); },
      querySelectorAll() { return this.children.flatMap(label => label.children || []).filter(child => child.checked); },
      getBoundingClientRect:() => ({right:200, bottom:50}),
      focus() {}, showModal() { this.open = true; }, close() { this.open = false; },
    });
    return elements.get(id);
  };
  let menu, choice, fail = false, refreshed = 0;
  const ctx = vm.createContext({
    $, document:{createElement:() => ({children:[], append(...items) {this.children.push(...items);}}), createTextNode:text=>({textContent:text})}, curTab:() => tab, runActivity:activity, hasForeignResults:() => false,
    showMenu(_x, _y, items) { menu = items; }, numericWarnings:async () => [],
    ORACLE_COMPARISON_WARNING:"Oracle data warning", SafeSqlI18n:require("../i18n.js"),
    guard:fn => fn(), setMsg() {}, invoke:async (command, args) => {
      calls.push({command, args});
      if (fail) throw new Error("duplicate");
    },
    fileChoice:async () => choice,
    pk:(_id, parts) => parts.join("/"),
    SAVED_RESULTS_ID:"internal",
    S:{exp:new Set(), tabs:[tab]},
  });
  vm.runInContext(code + "\nsetupSavedResults();", ctx);
  ctx.refreshSavedResultTree = async () => { refreshed += 1; };
  return {$, tab, result, activity, calls, ctx,
    menu:() => menu,
    async open() { await ctx.VeqSqlOpenSavedResult(tab,tab.rtab); },
    setFailure() { fail = true; },
    confirmDeletion() { choice = "delete"; },
    refreshCount:() => refreshed,
  };
}

test("the result menu saves the current table snapshot once, with a supplied name", async () => {
  const f = fixture();
  await f.open();
  assert.equal(f.$("#saveResultDlg").open, true);
  f.$("#saveResultName").value = "  snapshot  ";
  const form = f.$("#saveResultForm"), event = {preventDefault() {}};
  await Promise.all([form.onsubmit(event), form.onsubmit(event)]);
  assert.equal(f.calls.length, 1);
  assert.equal(f.calls[0].command, "save_query_result");
  assert.equal(f.calls[0].args.name, "snapshot");
  assert.equal(f.calls[0].args.result, f.result);
  assert.equal(f.refreshCount(), 1);
  assert.equal(f.$("#saveResultDlg").open, false);
});

test("the grid context action saves the selected result and rejects a stale or incomplete result", async () => {
  const f = fixture(), eventHandlers = {};
  f.ctx.gridActive = {tab:f.tab, result:f.result, resultIndex:0, table:{contains:() => true}};
  f.ctx.$ = id => id === "#gridWrap"
    ? {addEventListener(type, fn) { eventHandlers[type] = fn; }}
    : f.$(id);
  const start = source.indexOf('$("#gridWrap").addEventListener("contextmenu"');
  vm.runInContext(source.slice(start, source.indexOf("// ---------------- トランザクション", start)), f.ctx);
  const event = {target:{closest:() => null}, preventDefault() {}};
  const register = () => f.menu().find(item => item.menuKey === "result_register_veqsql");
  eventHandlers.contextmenu(event);
  assert.equal(register().disabled, false);
  await register().fn();
  assert.equal(f.$("#saveResultDlg").open, true);
  f.$("#saveResultCancel").onclick();
  const openedMenu = register();
  f.tab.outcomes[0].result = {...f.result};
  await openedMenu.fn();
  assert.equal(f.$("#saveResultDlg").open, false);
  f.tab.outcomes[0].result = f.result;
  f.result.truncated = true;
  eventHandlers.contextmenu(event);
  assert.equal(register().disabled, true);
});

test("right-clicking a result cell adds its value to the WHERE draft and applies it", async () => {
  const f=fixture(), handlers={}, refreshed=[];
  f.tab.conn='db'; f.tab.outcomes[0].statement='SELECT id, label FROM t';
  f.ctx.gridActive={tab:f.tab,result:f.result,resultIndex:0,columns:[0,1],table:{contains:()=>true}};
  f.ctx.$=id=>id==='#gridWrap'?{addEventListener(type,fn){handlers[type]=fn;}}:f.$(id);
  f.ctx.activeGridSelection=()=>({rows:{ranges:[]}}); f.ctx.gridRangeContains=()=>false;
  f.ctx.selectGridAxis=()=>{}; f.ctx.selectGridCell=()=>{}; f.ctx.canRefreshResult=()=>true; f.ctx.identifierDialect=()=> 'sqlite';
  f.ctx.VeqSqlResultFilter=require('../result-filter.js'); f.ctx.renderResults=()=>{};
  f.ctx.canFilterResult=o=>o?.status==="ok" && !!o.result?.columns?.length && !o.executionPlan;
  f.ctx.applyResultWhere=()=>refreshed.push(true); f.ctx.setResultWhereOpen=open=>assert.equal(open,true);
  const start=source.indexOf('$("#gridWrap").addEventListener("contextmenu"');
  vm.runInContext(source.slice(start,source.indexOf('// ---------------- トランザクション',start)),f.ctx);
  const cell={dataset:{col:'1'}}, row={dataset:{row:'0'}};
  handlers.contextmenu({target:{closest:selector=>selector==='[data-col]'?cell:selector==='tr[data-row]'?row:null},preventDefault(){}});
  const action=f.menu().find(item=>item.menuKey==='result_where_add');
  assert.equal(action.disabled,false);
  await action.fn();
  assert.equal(f.tab.outcomes[0].whereDraft,'"label" = \'first\'');
  assert.equal(refreshed.length,1);
});

test("cancel and stale result selection prevent saving", async () => {
  const f = fixture(), event = {preventDefault() {}};
  await f.open();
  f.$("#saveResultCancel").onclick();
  f.$("#saveResultName").value = "snapshot";
  await f.$("#saveResultForm").onsubmit(event);
  await f.open();
  f.$("#saveResultName").value = "snapshot";
  f.tab.outcomes[0].result = {...f.result};
  await f.$("#saveResultForm").onsubmit(event);
  assert.equal(f.calls.length, 0);
});

test("failed save leaves the table name available for correction", async () => {
  const f = fixture();
  await f.open();
  f.setFailure();
  f.$("#saveResultName").value = "snapshot";
  await f.$("#saveResultForm").onsubmit({preventDefault() {}});
  assert.equal(f.$("#saveResultDlg").open, true);
  assert.equal(f.$("#saveResultName").value, "snapshot");
  assert.equal(f.$("#saveResultError").textContent, "duplicate");
  assert.equal(f.refreshCount(), 0);
});

test("deletion requires confirmation and refreshes the list", async () => {
  const f = fixture();
  await f.ctx.removeSavedResult(["db:main", "folder:tables", "table:snapshot"]);
  assert.equal(f.calls.length, 0);
  f.confirmDeletion();
  await f.ctx.removeSavedResult(["db:main", "folder:tables", "table:snapshot"]);
  assert.equal(f.calls[0].command, "delete_saved_result");
  assert.equal(f.calls[0].args.name, "snapshot");
  assert.equal(f.refreshCount(), 1);
});
