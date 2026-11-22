const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../app.js"), "utf8");
const escSource = source.split(/\r?\n/).find(line => line.startsWith("const esc = "));
const value = '<>"\'&</script>';
const escaped = "&lt;&gt;&quot;&#39;&amp;&lt;/script&gt;";

function section(start, end) {
  const from = source.indexOf(start);
  const to = source.indexOf(end, from + start.length);
  assert.ok(from >= 0 && to > from);
  return source.slice(from, to);
}

function assertText(html) {
  assert.ok(html.includes(escaped));
  assert.ok(!html.includes(value));
  assert.doesNotMatch(html, /<\/script>/i);
  const chars = {"&lt;":"<", "&gt;":">", "&quot;":'"', "&#39;":"'", "&amp;":"&"};
  assert.equal(escaped.replace(/&(?:lt|gt|quot|#39|amp);/g, entity => chars[entity]), value);
}

test("result cells escape string, integer, float and binary values as text", () => {
  const ctx = vm.createContext({fmtNum: String});
  vm.runInContext(escSource + "\n" + section("function cell(", "const GRID_ROW_HEIGHT"), ctx);
  for (const t of ["Text", "Int", "Float", "Bytes"]) assertText(ctx.cell({t, v:value}, value));
  assert.equal(ctx.cell({t:"Bool", v:true}, 0), '<td data-col="0">true</td>');
  assert.equal(ctx.cell({t:"Bool", v:false}, 0), '<td data-col="0">false</td>');
});

test("column headings, warnings and query errors render as text", () => {
  const result = {columns:[value], rows:[], warnings:[value], elapsed_ms:0};
  const tab = {outcomes:[{status:"ok", result}], rtab:0};
  const wrap = {
    innerHTML:"", classList:{remove(){}},
    insertAdjacentHTML(_where, html) { this.innerHTML += html; },
    querySelector() { return {tBodies:[{}]}; },
  };
  const elements = {"#resTabs":{appendChild(){}}, "#gridWrap":wrap, "#resInfo":{}};
  const ctx = vm.createContext({
    document:{createElement:() => ({})}, $: id => elements[id], curTab:() => tab,
    evidence:{pairs:[]}, resultTabLabel:() => ({}), gridWidths:() => [80],
    paintGridRows(){}, numericWarnings:async () => [],
  });
  vm.runInContext(escSource + "\nlet gridFrame = 0, gridActive = null;\n"
    + section("function renderResults()", "function renderEvidence("), ctx);
  ctx.renderResults();
  assert.ok(wrap.innerHTML.includes(`<th>${escaped}</th>`));
  assert.ok(wrap.innerHTML.includes(escaped + "</div>"));
  assertText(wrap.innerHTML);
  tab.outcomes = [{status:"err", message:value}];
  ctx.renderResults();
  assertText(wrap.innerHTML);
});

test("tree connection and database object names remain text", () => {
  const S = {
    kids:new Map(), treeLimits:new Map(), exp:new Set(), open:new Set(), busy:new Set(),
    conns:[{id:"fixture", kind:"sqlite", name:value}],
  };
  const root = {innerHTML:"", querySelectorAll:() => []};
  const ctx = vm.createContext({
    S, $, ICON:{chev:"", sqlite:""}, pk:(id, parts) => JSON.stringify([id, parts]),
    KIND_LABEL:{sqlite:"SQLite"},
  });
  function $(id) { return id === "#tree" ? root : {value:""}; }
  vm.runInContext(escSource + "\n" + section("function treeHtml(", "\nasync function toggleNode"), ctx);
  S.kids.set(ctx.pk("fixture", []), [{key:value, kind:"table", label:value, comment:value}]);
  assertText(ctx.treeHtml("fixture", [], 0, ""));
  ctx.renderTree();
  assertText(root.innerHTML);
});
