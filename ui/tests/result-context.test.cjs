const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../app.js"), "utf8");
const code = source.slice(source.indexOf("async function copyResult("), source.indexOf("// ---------------- エディタ（"));

function fixture() {
  const result = {
    columns:["id","hidden","text"],
    rows:[
      [{t:"Int",v:"9007199254740993"},{t:"Int",v:42},{t:"Text",v:"a\tb"}],
      [{t:"Int",v:2},{t:"Int",v:43},{t:"Text",v:'c"d'}],
    ],
  };
  const outcome = {status:"ok", result};
  const tab = {conn:"source", rtab:0, outcomes:[outcome]};
  const grid = {tab, result, resultIndex:0, columns:[0,2]};
  const copies = [], calls = [], messages = [];
  const context = vm.createContext({
    T:true, gridActive:grid, curTab:() => tab, clip:async text => copies.push(text), runActivity:new Set(),
    resultSnapshotValid:(t, outcomes, conn) => t.outcomes === outcomes && t.conn === conn,
    numericWarnings:async () => [], setMsg:message => messages.push(message),
    ORACLE_COMPARISON_WARNING:"oracle issue", S:{tabs:[tab]},
    openingPaths:new Map(), savingPaths:new Set(), SafeSqlI18n:require("../i18n.js"),
    async invoke(command, args) {
      calls.push({command, args});
      if (command === "choose_text_save_path") return {id:4, path:"D:/copy.sql"};
      if (command === "format_result_sql") return 'CREATE TABLE "copy" AS SELECT 1;';
      return {};
    },
  });
  vm.runInContext(code, context);
  return {context, grid, outcome, copies, calls, messages};
}

test("cell, row, column and full table use the requested coordinates and visible columns", async () => {
  const {context, grid, outcome, copies} = fixture();
  const copy = (scope) => context.copyResult(grid.tab, scope, 0, 2, grid.columns, outcome);
  for (const scope of ["cell","row","column","all"]) await copy(scope);
  assert.deepEqual(copies, [
    "a\tb",
    '9007199254740993\t"a\tb"',
    '"a\tb"\n"c""d"',
    'id\ttext\n9007199254740993\t"a\tb"\n2\t"c""d"',
  ]);
});

test("SQL save writes a separate file with the visible columns and preserves the query tab", async () => {
  const {context, grid, outcome, calls} = fixture();
  await context.saveResultSql(grid, outcome);
  assert.deepEqual(calls.map(x => x.command), ["choose_text_save_path","format_result_sql","write_text_file"]);
  assert.equal(calls[0].args.resultSql, true);
  assert.equal(calls[1].args.name, "copy");
  assert.equal(Array.from(calls[1].args.result.columns).join(","), "id,text");
  assert.equal(calls[2].args.encoding, "utf8");
  assert.equal(grid.tab.file, undefined);
});

test("SQL save never writes a truncated or replaced result", async () => {
  const {context, grid, outcome, calls} = fixture();
  grid.result.truncated = true;
  await context.saveResultSql(grid, outcome);
  grid.result.truncated = false;
  context.invoke = async () => {
    grid.tab.outcomes = [];
    return {id:1, path:"D:/copy.sql"};
  };
  await context.saveResultSql(grid, outcome);
  assert.equal(calls.length, 0);
});

test("INSERT copy uses the selected rows and columns and asks for the target of an aggregate", async () => {
  const {context, grid, outcome, copies, messages} = fixture();
  grid.result.rows.push([{t:"Int",v:3},{t:"Int",v:44},{t:"Text",v:"last"}]);
  const template = 'INSERT INTO {{target_table}} ("text") VALUES (\'example\');';
  context.invoke = async (command, args) => {
    assert.equal(command,"format_result_dml");
    assert.deepEqual(Array.from(args.rows, row => row[0].v), ["9007199254740993",3]);
    assert.deepEqual(Array.from(args.selected),[2]);
    assert.equal(args.operation,"insert");
    return template;
  };
  await context.copyGridSql(grid,outcome,{ranges:[{first:0,end:1},{first:2,end:3}],columns:[2]},"INSERT");
  assert.deepEqual(copies,[template]);
  assert.match(messages[0],/\{\{target_table\}\}/);
});
