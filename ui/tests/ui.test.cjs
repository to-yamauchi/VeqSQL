// 画面描画の境界条件をDOMの最小スタブで検証する。実機確認の代わりではない。
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

test('32-bit parameters reject out-of-range values without narrowing 64-bit inputs', () => {
  const context=vm.createContext({});
  vm.runInContext(section('function invalidParam(', 'const PTYPES'), context);
  for (const value of ['-2147483648','2147483647',' 42 ']) assert.equal(context.invalidParam('int32',value),false,value);
  for (const value of ['-2147483649','2147483648','1.5','']) assert.equal(context.invalidParam('int32',value),true,value);
  assert.equal(context.invalidParam('int','2147483648'),false);
});

test('リリース制限は未検証ODBCを無効にする', () => {
  const options={oracle:{dataset:{},disabled:false},odbc:{dataset:{},disabled:false}};
  const context=vm.createContext({form:{kind:{querySelector:s=>options[s.includes('oracle')?'oracle':'odbc']}}});
  vm.runInContext(section('function applyReleaseRestrictions(', '\nif (T) invoke("release_restrictions_enabled")'),context);
  context.applyReleaseRestrictions(false); assert.equal(options.odbc.disabled,false);
  context.applyReleaseRestrictions(true);
  assert.equal(options.oracle.disabled,false); assert.equal(options.odbc.disabled,true);
});

test('実行中は旧結果の可能性を表示し、コピーとExcel出力を止める', () => {
  const result={columns:['id'],rows:[]}, old={status:'ok',result,connectionId:'db1',metadata:{connection:'元DB'}};
  const a={conn:'db1',outcomes:[old],rtab:0,logActive:false,evidenceIndex:null}, b={conn:'db1',outcomes:[old],rtab:0,logActive:false,evidenceIndex:null};
  const notice=()=>({classList:{toggle(_name,hidden){this.hidden=hidden;}},textContent:''});
  const elements={'#resultRunNotice':notice(),'#resultSourceNotice':notice(),'#btnExcel':{},'#btnRefreshResult':{}};
  const running=new WeakMap(), context=vm.createContext({$:s=>elements[s],runActivity:running,S:{tabs:[a,b]},evidence:{pairs:[]},canRefreshResult:()=>true});
  vm.runInContext(section('function hasForeignResults(', 'function renderChrome('), context);
  context.updateResultSafety(a);
  assert.equal(elements['#resultRunNotice'].classList.hidden,true);
  assert.equal(elements['#btnExcel'].disabled,false);
  running.set(a,{}); context.updateResultSafety(a);
  assert.equal(elements['#resultRunNotice'].classList.hidden,false);
  assert.equal(elements['#btnExcel'].disabled,true);
  context.updateResultSafety(b);
  assert.equal(elements['#resultRunNotice'].classList.hidden,true); assert.equal(elements['#btnExcel'].disabled,false);
  running.delete(a); context.updateResultSafety(a);
  assert.equal(elements['#resultRunNotice'].classList.hidden,true);
  a.conn='db2'; context.updateResultSafety(a);
  assert.equal(elements['#resultSourceNotice'].classList.hidden,false); assert.match(elements['#resultSourceNotice'].textContent,/元DB/);
  assert.equal(elements['#btnExcel'].disabled,true);
  a.outcomes=[{...old,federated:true,sourceConnectionIds:['db1','db2']}];
  context.updateResultSafety(a);
  assert.equal(elements['#resultSourceNotice'].classList.hidden,true);
  assert.equal(elements['#btnExcel'].disabled,true);
  a.conn='unrelated'; context.updateResultSafety(a);
  assert.equal(elements['#resultSourceNotice'].classList.hidden,false);
  a.conn='db1'; context.updateResultSafety(a);
  assert.equal(elements['#resultSourceNotice'].classList.hidden,true); assert.equal(elements['#btnExcel'].disabled,false);
});

test('Oracleの結果警告はコピーとExcel出力の完了通知にも残る', async () => {
  const buttons={'#btnExcel':{}}, messages=[], copies=[], exports=[];
  const result={columns:['label'],rows:[[{t:'Text',v:'?'}]],warnings:['Oracleの文字置換'],truncated:false};
  const tab={rtab:0,conn:'db',outcomes:[{status:'ok',result}]};
  const context=vm.createContext({$:s=>buttons[s],curTab:()=>tab,S:{tabs:[tab]},guard:fn=>fn(),
    numericWarnings:async()=>[],clip:async text=>{copies.push(text);return true;},setMsg:(message,error)=>messages.push({message,error}),
    pickSavePath:async()=> 'test.xlsx',connectionMetadata:()=>({connection:'db',database:'test',kind:'odbc'}),
    invoke:async(command,args)=>exports.push({command,args})});
  vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'),context);
  vm.runInContext(section('$("#btnExcel").onclick', '\n// ---------------- エディタ'),context);
  await context.copyResult();
  assert.equal(copies[0],'label\n?'); assert.match(messages.at(-1).message,/結果の警告/); assert.equal(messages.at(-1).error,true);
  await buttons['#btnExcel'].onclick();
  assert.equal(exports[0].args.sheets[0][1],result); assert.match(messages.at(-1).message,/結果の警告/); assert.equal(messages.at(-1).error,true);
  await context.exportAllTabResults();
  assert.equal(exports[1].args.sheets[0][1],result); assert.match(messages.at(-1).message,/結果の警告/); assert.equal(messages.at(-1).error,true);
});

test('ExcelはUTF-16上限を超える値と列名の切り詰めを通知する', async () => {
  const buttons={'#btnExcel':{}}, messages=[];
  const boundary='😀'.repeat(16383)+'a';
  const result={columns:['label'],rows:[[{t:'Text',v:boundary}]],warnings:[],truncated:false};
  const tab={rtab:0,conn:'db',outcomes:[{status:'ok',result}]};
  const context=vm.createContext({$:s=>buttons[s],curTab:()=>tab,S:{tabs:[tab]},guard:fn=>fn(),
    numericWarnings:async()=>[],setMsg:(message,error)=>messages.push({message,error}),
    pickSavePath:async()=> 'test.xlsx',connectionMetadata:()=>({}),invoke:async()=>{}});
  vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'),context);
  vm.runInContext(section('$("#btnExcel").onclick', '\n// ---------------- エディタ'),context);
  await buttons['#btnExcel'].onclick();
  assert.equal(messages.at(-1).error,false);
  result.rows[0][0].v=boundary+'a';
  await buttons['#btnExcel'].onclick();
  assert.match(messages.at(-1).message,/切り詰め/); assert.equal(messages.at(-1).error,true);
  result.rows=[]; result.columns=[boundary+'a'];
  result.warnings=['結果の警告'];
  await context.exportAllTabResults();
  assert.match(messages.at(-1).message,/切り詰め/); assert.equal(messages.at(-1).error,true);
  assert.match(messages.at(-1).message,/結果・数値の警告/);
});

test('クリップボード失敗後にコピー成功を通知しない', async () => {
  const button={},messages=[];
  const tab={rtab:0,outcomes:[{status:'ok',result:{columns:['id'],rows:[[{t:'Int',v:1}]]}}]};
  const context=vm.createContext({$:()=>button,curTab:()=>tab,numericWarnings:async()=>[],
    navigator:{clipboard:{writeText:async()=>{throw new Error('denied');}}},setMsg:(message,error)=>messages.push({message,error})});
  vm.runInContext(section('async function clip(', '// ---------------- エディタタブ'),context);
  vm.runInContext(section('async function copyResult(', '// ---------------- エディタ'),context);
  await context.copyResult();
  assert.equal(messages.length,1); assert.match(messages[0].message,/コピーできません/); assert.equal(messages[0].error,true);
});

const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
function section(start, end) {
  const first = source.indexOf(start);
  const last = source.indexOf(end, first);
  assert.ok(first >= 0 && last > first, `対象範囲が見つかりません: ${start}`);
  let body = source.slice(first, last);
  if (start === 'async function run(mode)') body = section('function inlineParameters(', 'function statementAt(') + '\n' + body;
  if (start === 'function exceedsExcelRowLimit') body = section('function resultComment(', 'function updateCellOverflow(') + '\n' + body;
  if (!body.includes("SAVED_RESULTS_ID")) return body;
  return source.match(/^const SAVED_RESULTS_.*$/gm).join("\n") + "\n" + body;
}

test('結果更新はエディタの更新文を実行せず、元のSELECTとバインド値で比較を続ける', async () => {
  const db = {id:'db', kind:'sqlite', database:'sample.db'};
  const params = [{name:'id', value:'42'}];
  const previous = {statement:'SELECT value FROM t WHERE id=:id', connectionId:'db', result:{columns:['value'], rows:[['old']]}};
  const updateLog = {statement:'UPDATE t SET value = 1', status:'ok', result:{columns:[]}};
  const tab = {conn:'db', outcomes:[updateLog], rtab:0, logActive:true, lastSelect:previous};
  const calls = [];
  const context = vm.createContext({
    S:{tabs:[tab], open:new Set(['db']), tx:new Set(['db']), txUncertain:new Set()},
    evidence:{pairs:[]}, curTab:()=>tab, conn:()=>db, $:()=>({checked:true}),
    T:{core:{Channel:class {}}},
    runningTabs:new WeakSet(), runningTransactions:new Set(), maskSql:s=>s,
    setRunPhase(){}, finishRunPhase(){}, renderChrome(){}, renderResults(){}, setMsg(){},
    guard:fn=>fn(), invoke:async (command, args) => {
      calls.push({command,args});
      return {in_transaction:true, outcomes:[{status:'ok', result:{columns:['value'], rows:[['new']]}}]};
    },
    captureComparison:async (_tab, _id, _params, _metadata, _pg, _ms, _my, results) => {
      assert.equal(results.length,1);
      assert.equal(results[0].result.rows[0][0],'new');
    },
  });
  vm.runInContext(section('function comparisonSelectCandidate(', 'function checkComparisonWarning('), context);
  vm.runInContext(section('function resultConnectionKey(', 'function fmtNum('), context);
  previous.refresh = {params, source:context.resultConnectionKey(db)};
  await context.refreshResult();
  assert.equal(calls.length,1);
  assert.equal(calls[0].command,'run_sql');
  assert.equal(calls[0].args.sql,previous.statement);
  assert.equal(calls[0].args.params,params);
  assert.equal(tab.outcomes[0],updateLog);
  assert.equal(tab.outcomes[tab.rtab].result.rows[0][0],'new');
  assert.equal(context.S.tx.has('db'),true);
  db.database = 'other.db';
  assert.equal(context.canRefreshResult(tab),false);
});

test('cached WHERE supports result sets without a re-query or connection', () => {
  const context=vm.createContext({});
  vm.runInContext(section('function canFilterResult(', 'function applyResultWhere('),context);
  assert.equal(context.canFilterResult({status:'ok',result:{columns:['id'],rows:[],truncated:true},federated:true}),true);
  assert.equal(context.canFilterResult({status:'ok',executionPlan:true,result:{columns:['plan'],rows:[]}}),false);
  assert.equal(context.canFilterResult({status:'err'}),false);
  const render=source.slice(source.indexOf('function renderResults()'),source.indexOf('function renderResults()')+1500);
  assert.match(render,/whereBar\.hidden = !canFilterResult\(whereOutcome\)/);
});

test('cached WHERE reuses original rows without database calls', () => {
  const rows=[[{t:'Int',v:1}],[{t:'Int',v:2}]], outcome={status:'ok',result:{columns:['id'],rows},whereDraft:'"id" = 2'};
  const tab={outcomes:[outcome],rtab:0,logActive:false,evidenceIndex:null};
  const context=vm.createContext({curTab:()=>tab,VeqSqlResultFilter:require('../result-filter.js'),VeqSqlI18n:{translate:key=>key},setMsg(){},renderResults(){}});
  vm.runInContext(section('function canFilterResult(', 'async function refreshResult('),context);
  context.applyResultWhere(); assert.equal(outcome.result.rows[0][0].v,2);
  outcome.whereDraft='"id" = 1'; context.applyResultWhere(); assert.equal(outcome.result.rows[0][0].v,1);
  outcome.whereDraft=''; context.applyResultWhere(); assert.equal(outcome.result.rows,rows);
});

test('切り取りはコピー失敗時や待機中の変更時に編集内容を削除しない', async () => {
  for (const change of ['failure', 'text', 'selection', 'tab', 'none']) {
    const editor = {value:'SELECT abc', selectionStart:7, selectionEnd:10};
    let activeTab = {}, resolveCopy, copied;
    const replacements = [], messages = [];
    const context = vm.createContext({editor, curTab:()=>activeTab,
      clip:text=>{ copied=text; return new Promise(resolve=>{resolveCopy=resolve;}); },
      replaceRange:(...args)=>replacements.push(args), setMsg:(...args)=>messages.push(args)});
    vm.runInContext(section('async function cutSelectionSafely()', 'editor.addEventListener("contextmenu"'), context);
    const pending = vm.runInContext('cutSelectionSafely()', context);
    if (change === 'text') editor.value += 'x';
    if (change === 'selection') editor.selectionStart = 0;
    if (change === 'tab') activeTab = {};
    resolveCopy(change !== 'failure');
    await pending;
    assert.equal(copied, 'abc');
    assert.equal(replacements.length, change === 'none' ? 1 : 0, change);
    if (change === 'none') assert.deepEqual(replacements[0], [7,10,'']);
    if (['text','selection','tab'].includes(change)) assert.equal(messages[0][1], true);
  }
});

test('ツリーのコピーは失敗通知を成功通知で上書きしない', async () => {
  for (const fail of [true, false]) {
    const messages = [], writes = [];
    const context = vm.createContext({navigator:{clipboard:{writeText:async text=>{writes.push(text); if (fail) throw new Error('denied');}}},
      setMsg:(...args)=>messages.push(args)});
    vm.runInContext(section('async function clip(', '// ---------------- エディタタブ'), context);
    await vm.runInContext('copyWithMessage("id, name", "列名をコピーしました")', context);
    assert.deepEqual(writes, ['id, name']);
    assert.equal(messages.length, 1);
    assert.equal(messages[0][1], fail ? true : undefined);
    assert.match(messages[0][0], fail ? /コピーできません/ : /コピーしました/);
  }
});

test('PostgreSQLのドル引用内は文とパラメータを分割しない', () => {
  const context = vm.createContext({});
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'), context);
  const sql = "CREATE FUNCTION f() RETURNS text AS $本体$ BEGIN RETURN ':ignored;'''; END $本体$ LANGUAGE plpgsql; SELECT :actual, $$:hidden;$$;";
  context.sql = sql;
  assert.deepEqual(Array.from(vm.runInContext('findParams(sql, true)', context)), ['actual']);
  const range = Array.from(vm.runInContext('statementAt(sql, sql.indexOf(\"ignored\"), true)', context));
  assert.equal(sql.slice(...range), sql.slice(0, sql.indexOf('; SELECT') + 1));
  assert.deepEqual(Array.from(vm.runInContext("findParams('select $$:x$$', false)", context)), ['x']);
  assert.deepEqual(Array.from(vm.runInContext("findParams('select foo$tag$, :x', true)", context)), ['x']);
});

test('PostgreSQLのE文字列内は文・パラメータ・ORDER BYとして扱わない', () => {
  const context = vm.createContext({});
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'), context);
  vm.runInContext(section('function hasTopLevelOrderBy(', 'function compareEvidenceValues('), context);
  vm.runInContext('globalThis.maskSql = maskSql', context);
  const sql = "SELECT E'escaped\\'; :hidden; ORDER BY id', :actual; SELECT :next";
  const masked = context.maskSql(sql, true);
  assert.deepEqual(Array.from(context.findParams(sql, true)), ['actual', 'next']);
  assert.equal(context.hasTopLevelOrderBy(masked), false);
  assert.equal(sql.slice(...context.statementAt(sql, sql.indexOf(':hidden'), true)), sql.slice(0, sql.indexOf('; SELECT') + 1));
  assert.equal(context.hasTopLevelOrderBy(context.maskSql("SELECT e'\\\' order by ignored' ORDER BY id", true)), true);
});

test('PostgreSQLのE文字列を引用符・コメント記号・キーワードを含めて一つに色分けする', () => {
  const context = vm.createContext({esc: (s) => s.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')});
  vm.runInContext(section('const KW = ', 'function paintEditor()'), context);
  const sql = "SELECT E'escaped\\'; -- ORDER BY <tag>' AS sample";
  const rendered = context.highlight(sql, true);
  assert.match(rendered, /<span class="t-str">E'escaped\\'; -- ORDER BY &lt;tag&gt;'<\/span>/);
  assert.match(rendered, /<span class="t-kw">AS<\/span>/);
  assert.doesNotMatch(rendered, /class="t-com"/);
  assert.match(context.highlight(sql, false), /class="t-com"/);
});

test('PostgreSQLの演算子とネストしたコメントを区別する', () => {
  const context = vm.createContext({});
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'), context);
  context.sql = 'SELECT 7 # 2, ARRAY[:index] /* outer /* :hidden; */ still :hidden; */; SELECT :next';
  assert.deepEqual(Array.from(vm.runInContext('findParams(sql, true)', context)), ['index', 'next']);
  const range = Array.from(vm.runInContext('statementAt(sql, sql.indexOf(":hidden"), true)', context));
  assert.equal(context.sql.slice(...range), context.sql.slice(0, context.sql.indexOf('; SELECT') + 1));
});

test('MySQLのコメントとエスケープ文字列の中は文やパラメータを分割しない', () => {
  const context = vm.createContext({});
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'), context);
  context.sql = "UPDATE t SET n=1; # :ignored; DELETE FROM t\nSELECT 'a\\'; :hidden', :actual;";
  assert.deepEqual(Array.from(vm.runInContext('findParams(sql, false, false, true)', context)), ['actual']);
  const range = Array.from(vm.runInContext('statementAt(sql, sql.indexOf(\":actual\"), false, false, true)', context));
  assert.equal(context.sql.slice(...range), "# :ignored; DELETE FROM t\nSELECT 'a\\'; :hidden', :actual;");
  assert.deepEqual(Array.from(vm.runInContext("findParams('SELECT #x; :real', false, true)", context)), ['real']);
});

test('SQL Serverの一時テーブルと角括弧内を正しく解析する', () => {
  const context = vm.createContext({});
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'), context);
  context.sql = 'SELECT [列]];:ignored] FROM #temp WHERE x=:value; SELECT 2';
  assert.deepEqual(Array.from(vm.runInContext('findParams(sql, false, true)', context)), ['value']);
  const range = Array.from(vm.runInContext('statementAt(sql, sql.indexOf(":ignored"), false, true)', context));
  assert.equal(context.sql.slice(...range), context.sql.slice(0, context.sql.lastIndexOf(';') + 1));
});

test('SQL後の空行やコメントだけの位置で直前の更新を実行しない', async () => {
  const sql = 'UPDATE t SET n=n+1;\n-- 確認メモ';
  const messages = [], tab = { conn: 'db' };
  const context = vm.createContext({
    sql, editor: { value: sql, selectionStart: sql.length, selectionEnd: sql.length },
    curTab: () => tab, runningTabs: new WeakSet(), runningTransactions: new Set(), S: { conns: [] },
    isPostgresTab: () => false, isMssqlTab: () => false, isMysqlTab: () => false,
    renderChrome() {}, setMsg: (text) => messages.push(text), $: () => ({ checked: false }),
    guard: () => { throw new Error('空文を実行してはいけません'); },
  });
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'), context);
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  assert.deepEqual(Array.from(context.statementAt(sql, sql.length)), [0, 0]);
  assert.deepEqual(Array.from(context.statementAt('; SELECT 1', 0)), [0, 0]);
  assert.equal('SELECT 1;'.slice(...context.statementAt('SELECT 1;', 9)), 'SELECT 1;');
  assert.equal('SELECT 1'.slice(...context.statementAt('SELECT 1', 8)), 'SELECT 1');
  const between = 'SELECT 1;\n\n-- 更新の説明\n  UPDATE t SET n=n+1;';
  assert.deepEqual(Array.from(context.statementAt(between, between.indexOf('\n') + 1)), [0, 0]);
  assert.deepEqual(Array.from(context.statementAt(between, between.indexOf('--'))), [0, 0]);
  const indent = between.indexOf('  UPDATE');
  assert.match(between.slice(...context.statementAt(between, indent)), /UPDATE t SET n=n\+1/);
  await context.run('sel');
  assert.match(messages.at(-1), /実行するSQLがありません/);
  context.editor = { value: between, selectionStart: between.indexOf('\n') + 1, selectionEnd: between.indexOf('\n') + 1 };
  await context.run('sel');
  assert.match(messages.at(-1), /実行するSQLがありません/);
});

test('ブラウザの整形もSELECT項目数に応じて改行する', () => {
  const context = vm.createContext({});
  vm.runInContext(section('const KW = ', 'function paintEditor()').split('\n')[0] + '\n' + section('const MAJOR = ', 'async function formatAction()'), context);
  assert.equal(vm.runInContext('formatSql("select coalesce(a,b) from t")', context), 'SELECT coalesce(a, b)\nFROM t');
  assert.equal(vm.runInContext('formatSql("select a,b from t")', context), 'SELECT\n    a,\n    b\nFROM t');
});

test('結果の小数を小数点以下6桁で丸めずに表示する', () => {
  const context = vm.createContext({esc: String});
  vm.runInContext(section('function fmtNum(', 'const GRID_ROW_HEIGHT'), context);
  assert.match(vm.runInContext('cell({t:"Float",v:0.0000001})', context), />1e-7<\/td>/);
  assert.match(vm.runInContext('cell({t:"Float",v:1.23456789})', context), />1\.23456789<\/td>/);
  assert.match(vm.runInContext('cell({t:"Float",v:-0.00000123})', context), />-0\.00000123<\/td>/);
  assert.match(vm.runInContext('cell({t:"Float",v:null})', context), />取得不可<\/td>/);
  assert.match(vm.runInContext('cell({t:"Null"})', context), />NULL<\/td>/);
});

test('安全整数範囲外の整数文字列は表示・コピーでも桁を保持する', async () => {
  const value = '9007199254740993', copies = [], button = {};
  const result = {columns:['n'], rows:[[{t:'Int',v:value}]]};
  const context = vm.createContext({ $:() => button, curTab:() => ({rtab:0,outcomes:[{status:'ok',result}]}), clip:async (text) => copies.push(text), setMsg(){}, esc:String });
  vm.runInContext(section('function fmtNum(', 'const GRID_ROW_HEIGHT'), context);
  vm.runInContext(section('async function copyResult(', '\n// ---------------- エディタ'), context);
  assert.match(context.cell({t:'Int',v:value}), new RegExp(value));
  await context.copyResult();
  assert.equal(copies[0], `n\n${value}`);
});

test('copy localizes unavailable float marker but preserves identical user text', async () => {
  const i18n = require('../i18n.js'), copies = [];
  const result = {columns:['value','text'],rows:[[{t:'Float',v:null},{t:'Text',v:'取得不可'}]]};
  const context = vm.createContext({VeqSqlI18n:i18n,$:()=>({}),curTab:()=>({rtab:0,outcomes:[{status:'ok',result}]}),
    clip:async text=>copies.push(text),setMsg(){},numericWarnings:async()=>[]});
  vm.runInContext(section('async function copyResult(', '\n// ---------------- エディタ'),context);
  try {
    for (const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(lang);
      await context.copyResult();
      assert.equal(copies.at(-1),`value\ttext\n${i18n.translate('legacy_bd9f3fddb71b')}\t取得不可`,lang);
    }
  } finally { i18n.setLanguage('ja'); }
});

test('大量行のコピーは分割して画面へ制御を返し、行順と値を保つ', async () => {
  const button = {}, copies = [], messages = [], yields = [];
  const rows = Array.from({length:600}, (_, i) => [{t:'Int',v:String(i)}, {t:'Text',v:`行${i}`}]);
  const result = {columns:['id','name'], rows};
  const context = vm.createContext({
    $:() => button, curTab:() => ({rtab:0,outcomes:[{status:'ok',result}]}),
    clip:async (text) => copies.push(text), setMsg:(message) => messages.push(message),
    setTimeout:(callback) => { yields.push(true); callback(); }, numericWarnings:() => [],
  });
  vm.runInContext(section('async function copyResult(', '// ---------------- エディタ'), context);
  await context.copyResult();
  assert.equal(yields.length, 2);
  assert.equal(copies[0], ['id\tname', ...rows.map((row) => `${row[0].v}\t${row[1].v}`)].join('\n'));
  assert.match(messages[0], /作成中/);
});

test('結果表は列の内容に合わせ、余白を最後の列に追加しない', () => {
  const result = { columns: ['id', 'name', 'age'], rows: [[{t:'Int', v:1}, {t:'Text', v:'日本語の長い名前'}, {t:'Int', v:31}]], affected: 0, elapsed_ms: 0 };
  const table = { tBodies: [{}] };
  const wrap = { clientWidth: 2000, innerHTML: '', classList: { remove() {} }, insertAdjacentHTML(_position, html) { this.innerHTML += html; }, querySelector() { return table; } };
  const elements = { '#resTabs': { innerHTML: '', appendChild() {} }, '#gridWrap': wrap, '#resInfo': { innerHTML: '' } };
  const context = vm.createContext({
    document: { body: {}, createElement: (tag) => tag === 'canvas' ? { getContext: () => ({ measureText: (s) => ({ width: [...s].length * 12 }) }) } : {classList:{toggle(){}}} },
    getComputedStyle: () => ({ getPropertyValue: () => 'monospace' }),
    curTab: () => ({ outcomes: [{ status: 'ok', result }], rtab: 0 }),
    $: (id) => elements[id], numericWarnings: () => [], esc: (s) => String(s),
    paintGridRows() {}, cancelAnimationFrame() {}, evidence: { pairs: [] }, resultTabLabel: () => ({label:'結果 1', title:'結果 1'}),
  });
  vm.runInContext(section('const GRID_ROW_HEIGHT', 'function paintGridRows()'), context);
  vm.runInContext(section('function renderResults()', '\n$("#gridWrap").addEventListener'), context);
  context.renderResults();
  const widths = Array.from(wrap.innerHTML.matchAll(/<col style="width:(\d+)px">/g), (m) => Number(m[1]));
  assert.deepEqual(widths, [60, 80, 124, 80]);
  assert.match(wrap.innerHTML, /<table class="grid" style="width:344px">/);
  assert.doesNotMatch(fs.readFileSync(path.join(__dirname, '..', 'style.css'), 'utf8').match(/table\.grid \{[^}]+\}/)[0], /min-width:\s*100%/);
});

test('別画面に切り替えた後は古い結果の精度警告を表示しない', async () => {
  let finish;
  const result = {columns:['id'], rows:[[{t:'Int',v:1}]], affected:0, elapsed_ms:1};
  const tab = {outcomes:[{status:'ok',result}], rtab:0, logActive:false};
  const table = {tBodies:[{}]};
  const wrap = {innerHTML:'', classList:{remove(){}}, insertAdjacentHTML(_where, html){this.innerHTML += html;}, querySelector(){return table;}};
  const elements = {'#resTabs':{innerHTML:'',appendChild(){}}, '#gridWrap':wrap, '#resInfo':{innerHTML:''}};
  const context = vm.createContext({
    document:{createElement:() => ({})}, curTab:() => tab, $:(id) => elements[id], esc:String,
    numericWarnings:() => new Promise((resolve) => {finish=resolve;}),
    evidence:{pairs:[]}, resultTabLabel:() => ({label:'結果',title:'結果'}),
    gridWidths:() => [80], paintGridRows(){}, cancelAnimationFrame(){},
  });
  vm.runInContext('let gridFrame=0, gridActive=null;\n' + section('function renderResults()', '\nfunction renderEvidence('), context);
  context.renderResults();
  tab.logActive = true;
  context.renderResults();
  finish(['古い結果の警告']);
  await Promise.resolve();
  await Promise.resolve();
  assert.doesNotMatch(wrap.innerHTML, /古い結果の警告/);
});

test('10万行の末尾付近でも表示範囲を限定し選択を保持する', () => {
  const body = { innerHTML: '' };
  const rows = Array.from({ length: 100000 }, (_, i) => [{ t: 'Int', v: i + 1 }]);
  const wrap = { scrollTop: 100000 * 26 - 260, clientHeight: 260, getBoundingClientRect: () => ({ top: 0 }) };
  const table = { isConnected: true, tHead: { offsetHeight: 26 }, getBoundingClientRect: () => ({ top: -wrap.scrollTop }) };
  const context = vm.createContext({ body, rows, wrap, table });
  const grid = section('function fmtNum(', 'function renderResults()');
  vm.runInContext(`const esc = (s) => String(s).replace(/[&<>\"]/g, (c) => ({'&':'&amp;','<':'&lt;','>':'&gt;','\"':'&quot;'}[c]));\n${grid}\ngridActive = {wrap, table, body, result: {columns:['x'], rows}, tab: {gridSelection:{result:0,rows:{anchor:99999,ranges:[{first:99999,end:100000}]}}}, resultIndex:0}; paintGridRows();`, context);
  assert.match(body.innerHTML, /data-row="99999"/);
  assert.match(body.innerHTML, /data-row="99999" class="grid-row-selected".*class="num" dir="ltr">100000/);
  assert.ok((body.innerHTML.match(/data-row=/g) || []).length <= 34);
  assert.match(body.innerHTML, /virtual-spacer/);
});

function closeFixture({ tx = false, unknown = false, running = false, flush = async () => {} } = {}) {
  const tab = {}, runningTabs = new WeakSet(running ? [tab] : []);
  const title = {}, help = {};
  const elements = { '#closeDlg': { open: false, querySelector(s) { return s === 'h2' ? title : help; }, showModal() { this.open = true; }, close() { this.open = false; } }, '#closeCancel': {}, '#closeConfirm': {} };
  let callback, destroyed = 0, message = '', messageArgs = [];
  const appWindow = { onCloseRequested(fn) { callback = fn; return Promise.resolve(); }, destroy() { destroyed++; return Promise.resolve(); } };
  const context = vm.createContext({ T: { window: { getCurrentWindow: () => appWindow } }, S: { tx: new Set(tx ? ['db'] : []), txUncertain: new Set(unknown ? ['db'] : []), tabs: [tab] }, VeqSqlI18n: require('../i18n.js'), runningTabs, savingTabs: new WeakSet(), editor: {}, curTab: () => tab, syncEditorReadOnly() {}, flushWorkspace: flush, $: id => elements[id], setMsg: (...args) => { messageArgs = args; message = args[0]; } });
  vm.runInContext(section('if (T?.window?.getCurrentWindow)', '\nS.tabs.push('), context);
  return { tab, runningTabs, elements, title, help, close: () => callback({ preventDefault() {} }), destroyed: () => destroyed, message: () => message, messageArgs: () => messageArgs };
}
const nextTurn = () => new Promise(resolve => setImmediate(resolve));
test('tray close hides the window and a running scheduled task prevents exit', async () => {
  const tab={}, callbacks={}, calls=[];
  const elements={ '#closeDlg': {open:false,querySelector(){return {};},showModal(){this.open=true;},close(){this.open=false;}}, '#closeCancel':{}, '#closeConfirm':{} };
  let close, destroyed=0, message='';
  const appWindow={onCloseRequested(fn){close=fn;return Promise.resolve();},destroy(){destroyed++;return Promise.resolve();}};
  const context=vm.createContext({
    T:{window:{getCurrentWindow:()=>appWindow},event:{listen(name,fn){callbacks[name]=fn;return Promise.resolve();}}},
    S:{tx:new Set(),txUncertain:new Set(),tabs:[tab]},VeqSqlI18n:require('../i18n.js'),
    runningTabs:new WeakSet(),savingTabs:new WeakSet(),editor:{},curTab:()=>tab,syncEditorReadOnly(){},flushWorkspace:async()=>{},
    $:id=>elements[id],setMsg:text=>{message=text;},invoke:async name=>{calls.push(name);if(name==='tray_available')return true;if(name==='prepare_scheduler_exit')return false;return null;},
  });
  vm.runInContext(section('if (T?.window?.getCurrentWindow)', '\nS.tabs.push('),context);
  await nextTurn();close({preventDefault(){}});await nextTurn();
  assert.ok(calls.includes('hide_main_to_tray'));assert.equal(destroyed,0);
  callbacks['tray-exit-request']();await nextTurn();
  assert.ok(calls.includes('prepare_scheduler_exit'));assert.equal(destroyed,0);assert.match(message,/自動タスク実行中/);
});
test('when the tray is unavailable an existing task requires exit confirmation', async () => {
  const tab={}, elements={ '#closeDlg': {open:false,querySelector(){return {};},showModal(){this.open=true;},close(){this.open=false;}}, '#closeCancel':{}, '#closeConfirm':{} };
  let close, destroyed=0, choice=null, prompts=0;
  const appWindow={onCloseRequested(fn){close=fn;return Promise.resolve();},destroy(){destroyed++;return Promise.resolve();}};
  const context=vm.createContext({T:{window:{getCurrentWindow:()=>appWindow},event:{listen(){return Promise.resolve();}}},
    S:{tx:new Set(),txUncertain:new Set(),tabs:[tab]},VeqSqlI18n:require('../i18n.js'),
    runningTabs:new WeakSet(),savingTabs:new WeakSet(),editor:{},curTab:()=>tab,syncEditorReadOnly(){},flushWorkspace:async()=>{},
    $:id=>elements[id],setMsg(){},fileChoice:async()=>{prompts++;return choice;},
    invoke:async name=>name==='tray_available'?false:name==='macro_feature_enabled'?true:name==='list_macro_tasks'?[{id:'daily'}]:true});
  vm.runInContext(section('if (T?.window?.getCurrentWindow)', '\nS.tabs.push('),context);
  await nextTurn();close({preventDefault(){}});await nextTurn();
  assert.equal(prompts,1);assert.equal(destroyed,0);
  choice='exit';close({preventDefault(){}});await nextTurn();
  assert.equal(prompts,2);assert.equal(destroyed,1);
});
test('explicit tray exit waits for a manual macro operation', async () => {
  const tab={kind:'macro',macroBusy:true}, events={}, elements={ '#closeDlg':{open:false,querySelector(){return {};},showModal(){this.open=true;},close(){this.open=false;}}, '#closeCancel':{}, '#closeConfirm':{} };
  let destroyed=0,message='',close;const calls=[];
  const appWindow={onCloseRequested(fn){close=fn;return Promise.resolve();},destroy(){destroyed++;return Promise.resolve();}};
  const context=vm.createContext({T:{window:{getCurrentWindow:()=>appWindow},event:{listen(name,fn){events[name]=fn;return Promise.resolve();}}},
    S:{tx:new Set(),txUncertain:new Set(),tabs:[tab]},VeqSqlI18n:require('../i18n.js'),runningTabs:new WeakSet(),savingTabs:new WeakSet(),
    editor:{},curTab:()=>tab,syncEditorReadOnly(){},flushWorkspace:async()=>{},$:id=>elements[id],setMsg:text=>{message=text;},invoke:async name=>{calls.push(name);return name==='tray_available';}});
  vm.runInContext(section('if (T?.window?.getCurrentWindow)', '\nS.tabs.push('),context);
  await nextTurn();close({preventDefault(){}});await nextTurn();
  assert.ok(calls.includes('hide_main_to_tray'));assert.equal(destroyed,0);
  events['tray-exit-request']();await nextTurn();
  assert.equal(destroyed,0);assert.match(message,/マクロの処理中/);
});
test('未コミット時はタブを保存してから終了を止め、キャンセルと終了を選べる', async () => {
  let saves = 0; const f = closeFixture({ tx: true, flush: async () => { saves++; } });
  f.close(); await nextTurn(); assert.equal(saves, 1); assert.equal(f.elements['#closeDlg'].open, true);
  f.elements['#closeCancel'].onclick(); assert.equal(f.destroyed(), 0);
  f.close(); await nextTurn(); f.elements['#closeConfirm'].onclick(); await nextTurn();
  assert.equal(saves, 3); assert.equal(f.destroyed(), 1);
});
test('SQL実行中は終了を保留し終了後は未コミットを確認する', async () => {
  const f = closeFixture({ tx: true, running: true }); f.close(); await nextTurn();
  assert.match(f.message(), /実行中/); assert.equal(f.elements['#closeDlg'].open, false);
  f.runningTabs.delete(f.tab); f.close(); await nextTurn(); assert.equal(f.elements['#closeDlg'].open, true);
});
test('終了前の保存完了を待ってからウィンドウを閉じる', async () => {
  let release; const f = closeFixture({ flush: () => new Promise(resolve => { release = resolve; }) });
  f.close(); await nextTurn(); assert.equal(f.destroyed(), 0); release(); await nextTurn(); assert.equal(f.destroyed(), 1);
});

test('接続状態不明では未コミットと断定せず終了を確認する', async () => {
  const f = closeFixture({ unknown: true }); f.close(); await nextTurn();
  assert.equal(f.elements['#closeDlg'].open, true);
  assert.match(f.title.textContent, /状態が不明/);
  assert.match(f.help.textContent, /可能性/);
  f.elements['#closeCancel'].onclick(); assert.equal(f.destroyed(), 0);
});

test('コミット処理中は重複操作と終了を防ぐ', async () => {
  const first = { conn: 'db' }, second = { conn: 'db' }, tabs = [first, second], runningTabs = new WeakSet();
  const elements = { '#closeDlg': { open: false, querySelector() { return {}; }, showModal() { this.open = true; }, close() { this.open = false; } }, '#closeCancel': {}, '#closeConfirm': {} };
  let current = first, release, callback, calls = 0, prevented = 0;
  const appWindow = { onCloseRequested(fn) { callback = fn; return Promise.resolve(); }, destroy() { throw Error('終了してはいけません'); } };
  const context = vm.createContext({
    T: { window: { getCurrentWindow: () => appWindow } }, S: { tabs, tx: new Set(['db']), txUncertain: new Set(), open: new Set(['db']) }, VeqSqlI18n: require('../i18n.js'),
    curTab: () => current, runningTabs, runningTransactions: new Set(), savingTabs: new WeakSet(), editor: {}, syncEditorReadOnly() {}, flushWorkspace: async () => {},
    guard: (fn) => fn(), invoke: () => { calls++; return new Promise((resolve) => { release = resolve; }); },
    renderChrome() {}, setMsg() {}, invalidateSchema() {}, $: (id) => elements[id],
  });
  vm.runInContext(section('async function tx(cmd, label)', '\n$("#btnCommit")'), context);
  vm.runInContext(section('if (T?.window?.getCurrentWindow)', '\nS.tabs.push('), context);
  const pending = context.tx('tx_commit', 'コミット'); current = second; await context.tx('tx_commit', 'コミット'); assert.equal(calls, 1);
  callback({ preventDefault() { prevented++; } }); assert.equal(prevented, 1);
  release(true); await pending; assert.equal(context.S.tx.has('db'), true);
  callback({ preventDefault() { prevented++; } }); await nextTurn(); assert.equal(elements['#closeDlg'].open, true);
});

test('トランザクション操作と状態照会が失敗したら終了確認を維持する', async () => {
  const tab = { conn: 'db' };
  const context = vm.createContext({
    curTab: () => tab, S: { tabs: [tab], tx: new Set(), open: new Set(['db']) },
    runningTabs: new WeakSet(), runningTransactions: new Set(), renderChrome() {}, setMsg() {}, invalidateSchema() {},
    guard: async (fn) => { try { await fn(); } catch {} }, invoke: async () => { throw Error('失敗'); },
  });
  vm.runInContext(section('async function tx(cmd, label)', '\n$("#btnCommit")'), context);
  await context.tx('tx_commit', 'コミット');
  assert.equal(context.S.tx.has('db'), true);
  assert.equal(context.runningTabs.has(tab), false);
});

test('未コミット接続の削除時は変更が破棄されると説明しキャンセルできる', async () => {
  const tab = { conn: 'db' }, state = { tabs: [tab], tx: new Set(['db']), open: new Set(['db']) };
  let message = '', calls = 0;
  const context = vm.createContext({
    S: state, runningTabs: new WeakSet(), setMsg() {},
    confirmConnectionAction: async (text) => { message = text; return false; }, invoke: async () => { calls++; },
  });
  vm.runInContext(section('async function delConn(c)', '\n$("#btnNewConn")'), context);
  await context.delConn({ id: 'db', name: '本番' });
  assert.match(message, /未コミット.*破棄/);
  assert.equal(calls, 0);
  assert.equal(state.open.has('db'), true);
  assert.equal(state.tx.has('db'), true);
  assert.equal(tab.conn, 'db');
});

test('接続テストは二重実行せず、設定変更後に古い成功結果を表示しない', async () => {
  const button = { disabled: false }, result = { textContent: '', classList: { add() {}, remove() {} } };
  const elements = { '#connTest': button, '#connTestResult': result };
  let resolve, calls = 0;
  const context = vm.createContext({
    $: (id) => elements[id], T: {}, dlg: { open: true }, form: { password: { value: 'secret' }, reportValidity: () => true },
    connectionFormConfig: () => ({ id: 'db' }),
    invoke: () => { calls++; return new Promise((done) => { resolve = done; }); },
  });
  vm.runInContext('let connDialogEpoch = 1, connFormRevision = 0, savingConnection = false;\n' + section('$("#connTest").onclick = async', '\nform.onsubmit'), context);
  const pending = button.onclick();
  await button.onclick();
  assert.equal(calls, 1);
  vm.runInContext('connFormRevision++', context);
  result.textContent = '';
  resolve();
  await pending;
  assert.equal(result.textContent, '');
  assert.equal(button.disabled, false);
});

test('接続テストの成功と失敗を設定画面に表示する', async () => {
  const button = { disabled: false }, result = { textContent: '', classList: { add() {}, remove() {} } };
  const elements = { '#connTest': button, '#connTestResult': result };
  let fail = false;
  const context = vm.createContext({
    $: (id) => elements[id], T: {}, dlg: { open: true }, form: { password: { value: '' }, reportValidity: () => true },
    connectionFormConfig: () => ({ id: 'db' }), invoke: async () => { if (fail) throw Error('failed'); },
  });
  vm.runInContext('let connDialogEpoch = 1, connFormRevision = 0, savingConnection = false;\n' + section('$("#connTest").onclick = async', '\nform.onsubmit'), context);
  await button.onclick();
  assert.equal(result.textContent, '接続できました');
  fail = true;
  await button.onclick();
  assert.match(result.textContent, /接続できませんでした/);
});

test('入れ子のコミット後もTxが残る場合は継続中と表示する', async () => {
  const tab = { conn: 'db' }, messages = [];
  let inTx = true;
  const context = vm.createContext({
    curTab: () => tab, S: { tabs: [tab], tx: new Set(['db']), open: new Set(['db']) },
    runningTabs: new WeakSet(), runningTransactions: new Set(), renderChrome() {},
    invalidateSchema() {},
    setMsg: (message) => messages.push(message), guard: (fn) => fn(), invoke: async () => inTx,
  });
  vm.runInContext(section('async function tx(cmd, label)', '\n$("#btnCommit")'), context);
  await context.tx('tx_commit', 'コミットしました');
  assert.equal(context.S.tx.has('db'), true);
  assert.match(messages.at(-1), /継続中/);
  inTx = false;
  await context.tx('tx_commit', 'コミットしました');
  assert.equal(context.S.tx.has('db'), false);
  assert.equal(messages.at(-1), 'コミットしました');
});

test('タブ保存失敗時は終了せずエラーを表示する', async () => {
  const f = closeFixture({ flush: async () => { throw Error('disk error'); } });
  f.close(); await nextTurn(); assert.equal(f.destroyed(), 0); assert.match(f.message(), /終了できません/);
  assert.deepEqual(f.messageArgs().slice(1), [true, true]);
  const i18n = require('../i18n.js');
  try { i18n.setLanguage('en'); assert.equal(i18n.translateStatus(f.message()), 'Could not exit: Error: disk error'); }
  finally { i18n.setLanguage('ja'); }
});
test('未コミット確認中の編集は終了確定時に再度保存する', async () => {
  let saves = 0; const f = closeFixture({ tx: true, flush: async () => { saves++; } });
  f.close(); await nextTurn(); assert.equal(f.elements['#closeDlg'].open, true);
  f.elements['#closeConfirm'].onclick(); await nextTurn(); assert.equal(saves, 2); assert.equal(f.destroyed(), 1);
});
test('未コミット終了のキャンセル後はウィンドウを閉じない', async () => {
  const f = closeFixture({ tx: true }); f.close(); await nextTurn(); f.elements['#closeCancel'].onclick();
  assert.equal(f.elements['#closeDlg'].open, false); assert.equal(f.destroyed(), 0);
});

test('ツリーは1000件ずつ表示し、区切り文字を含むパスを区別する', () => {
  const context = vm.createContext({});
  const tree = section('function leafMatch(', 'function renderTree()');
  vm.runInContext(`const esc = (s) => String(s).replace(/[&<>\"]/g, (c) => ({'&':'&amp;','<':'&lt;','>':'&gt;','\"':'&quot;'}[c]));
    const pk = (cid, path) => cid + '/' + path.map(encodeURIComponent).join('/');
    const S = {kids:new Map(),treeLimits:new Map(),exp:new Set(),sel:''}, ICON = {};
    ${tree}
    const path = ['db:main','folder:tables'];
    S.kids.set(pk('c',path), Array.from({length:1001}, (_,i) => ({kind:'table',key:'table:'+i,label:'table'+i,expandable:false})));
    globalThis.first = treeHtml('c',path,1,'');
    S.treeLimits.set(pk('c',path),2000); globalThis.more = treeHtml('c',path,1,'');
    globalThis.keys = [pk('c',['a/b']),pk('c',['a','b'])];`, context);
  assert.equal((context.first.match(/class="node /g) || []).length, 1000);
  assert.match(context.first, /さらに 1 件/);
  assert.equal((context.more.match(/class="node /g) || []).length, 1001);
  assert.doesNotMatch(context.more, /tree-more/);
  assert.notEqual(context.keys[0], context.keys[1]);
});

test('tree search filters connections, fetches collapsed branches and avoids disconnected databases', async () => {
  const root = {innerHTML:'', classList:{remove(){}}, scrollTop:0};
  const filter = {value:'labaccess'};
  const connections = [{id:'a',name:'LabAccess',kind:'odbc'},{id:'s',name:'LabSQLite',kind:'sqlite'}];
  const db = {label:'main',kind:'db',key:'db:main',expandable:true};
  const folder = {label:'tables',kind:'folder',key:'folder:tables',expandable:true};
  const customers = {label:'customers',kind:'table',key:'table:customers',expandable:true};
  const invocations = [];
  const S = {conns:connections,open:new Set(['a']),busy:new Set(),kids:new Map(),treeLimits:new Map(),exp:new Set(),tabs:[]};
  const pk = (id,parts) => id + '/' + parts.join('/');
  const ctx = vm.createContext({
    S, pk, ICON:{}, KIND_LABEL:{}, $:selector => selector==='#tree' ? root : filter,
    conn:id => connections.find(c=>c.id===id), esc:String, SAVED_RESULTS_ID:'saved',
    runningTransactions:new Set(), VeqSqlI18n:require('../i18n.js'), connectionTreeRefreshes:new Map(), connectionMetadataIdle:()=>true,
    async loadKids(id,path) {
      invocations.push(pk(id,path));
      const found = [db,folder,customers].slice(path.length,path.length+1);
      S.kids.set(pk(id,path),found);
      return found;
    },
  });
  vm.runInContext(section('function leafMatch(', '\nasync function toggleNode'),ctx);
  ctx.renderTree();
  assert.match(root.innerHTML,/LabAccess/);
  assert.doesNotMatch(root.innerHTML,/LabSQLite/);
  filter.value='customers';
  await vm.runInContext('activeTreeSearch={query:"customers",pending:true}; loadTreeSearchBranches(activeTreeSearch)',ctx);
  assert.deepEqual(invocations,['a/','a/db:main','a/db:main/folder:tables']);
  assert.match(root.innerHTML,/LabAccess[\s\S]*customers/);
  assert.doesNotMatch(root.innerHTML,/LabSQLite/);
  assert.equal(S.exp.size,0);
  filter.value='';
  ctx.renderTree();
  assert.match(root.innerHTML,/LabSQLite/);
  assert.doesNotMatch(root.innerHTML,/customers/);
});

test('同名Accessインデックスのメニューは内部キーではなく表示名を挿入する', () => {
  let handler, menu, inserted;
  const index = { dataset: { c: 'db', p: JSON.stringify(['db:test', 'folder:indexes', 'index:["表:一","名前:一"]']), k: 'index' }, querySelector: () => ({ textContent: '名前:一' }) };
  const context = vm.createContext({
    $: () => ({ addEventListener: (event, fn) => { handler = fn; } }),
    S: { open: new Set(), kids: new Map() }, conn: () => ({}), pk: () => 'key', renderTree() {},
    showMenu: (x, y, items) => { menu = items; }, insertAtCursor: (text) => { inserted = text; },
  });
  vm.runInContext(section('for (const treeRoot of [$("#tree"), $("#macroLogTree")].filter(root => typeof root?.addEventListener === "function")) treeRoot.addEventListener("contextmenu"', '\nasync function clip('), context);
  handler({ target: { closest: () => index }, preventDefault() {}, clientX: 0, clientY: 0 });
  menu[0].fn();
  assert.equal(inserted, '名前:一');
});

test('Accessインデックスの取得不能案内は検索中も残り、更新で親を再取得する', async () => {
  const warning = { kind: 'folder', key: 'folder:indexes', label: 'インデックス（取得できません）', expandable: false };
  const context = vm.createContext({});
  const tree = section('function leafMatch(', 'function renderTree()');
  vm.runInContext(`const esc = (s) => String(s); const pk = (cid, path) => cid + '/' + path.join('/');
    const S = {kids:new Map(),treeLimits:new Map(),exp:new Set(),sel:''}, ICON = {};
    ${tree}
    S.kids.set(pk('c',['db:test']), [warning]);
    globalThis.html = treeHtml('c',['db:test'],1,'customers');`, Object.assign(context, { warning }));
  assert.match(context.html, /インデックス（取得できません）/);

  let handler, menu, loaded;
  const parent = ['db:test'];
  const element = { dataset: { c: 'db', p: JSON.stringify([...parent, 'folder:indexes']), k: 'folder' }, querySelector: () => null };
  const eventContext = vm.createContext({
    $: () => ({ addEventListener: (event, fn) => { handler = fn; } }),
    S: { open: new Set(), kids: new Map([['db/db:test', []]]) }, conn: () => ({}),
    pk: (cid, path) => cid + '/' + path.join('/'), renderTree() {}, invalidateSchema() {}, setMsg() {}, identifierDialect: () => 'access',
    showMenu: (x, y, items) => { menu = items; }, loadKids: async (cid, path) => { loaded = Array.from(path); },
  });
  vm.runInContext(section('for (const treeRoot of [$("#tree"), $("#macroLogTree")].filter(root => typeof root?.addEventListener === "function")) treeRoot.addEventListener("contextmenu"', '\nasync function clip('), eventContext);
  handler({ target: { closest: () => element }, preventDefault() {}, clientX: 0, clientY: 0 });
  await menu[0].fn();
  assert.deepEqual(loaded, parent);
  assert.equal(eventContext.S.kids.has('db/db:test'), false);
});

test('folder warnings translate while database object comments remain unchanged', () => {
  const i18n = require('../i18n.js');
  const warning = 'ACE OLE DBを利用できないか、ファイルがロックされている可能性があります';
  const context = vm.createContext({VeqSqlI18n:i18n, warning});
  const tree = section('function leafMatch(', 'function renderTree()');
  vm.runInContext(`const esc = (s) => String(s); const pk = (cid, path) => cid + '/' + path.join('/');
    const S = {kids:new Map(),treeLimits:new Map(),exp:new Set(),sel:''}, ICON = {};
    ${tree}
    S.kids.set(pk('c',[]), [
      {kind:'folder',key:'folder:indexes',label:'インデックス（取得できません）',comment:warning,expandable:false},
      {kind:'table',key:'table:t',label:'t',comment:warning,expandable:false}
    ]);`, context);
  try {
    for (const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(lang);
      const html = vm.runInContext("treeHtml('c',[],1,'')", context);
      assert.ok(html.includes(i18n.translate('legacy_8000000000f3')), lang);
      assert.ok(html.includes(i18n.translate('legacy_8000000000f4')), lang);
      assert.ok(html.includes(`title="${warning}"`), lang + ': database comment');
    }
  } finally { i18n.setLanguage('ja'); }
});

test('Accessのツリー更新は再接続せず反映遅延の可能性を案内する', async () => {
  let handler, menu, message; const loaded = [];
  const context = vm.createContext({
    $: () => ({addEventListener: (_, fn) => {handler = fn;}}),
    S: {open: new Set(['db']), kids: new Map(), tx: new Set(['db'])}, conn: () => ({}),
    pk: (cid, path) => cid + '/' + path.join('/'), renderTree() {}, invalidateSchema() {},
    identifierDialect: () => 'access', setMsg: (text) => {message = text;},
    loadKids: async (cid, path, force) => {loaded.push({cid, path: Array.from(path), force});},
    showMenu: (x, y, items) => {menu = items;},
    disconnectConn: () => {throw new Error('再接続してはいけません');},
  });
  vm.runInContext(section('for (const treeRoot of [$("#tree"), $("#macroLogTree")].filter(root => typeof root?.addEventListener === "function")) treeRoot.addEventListener("contextmenu"', '\nasync function clip('), context);
  const element = {dataset:{c:'db',p:JSON.stringify(['db:test']),k:'db'}};
  handler({target:{closest:()=>element},preventDefault(){},clientX:0,clientY:0});
  await menu[0].fn();
  assert.equal(context.S.tx.has('db'), true);
  assert.equal(loaded.length, 1);
  assert.deepEqual(loaded[0].path, ['db:test']);
  assert.match(message, /別の接続での変更は反映まで時間がかかる場合/);
});

test('主キー情報が取れない列に状態を表示する', () => {
  const context = vm.createContext({});
  const tree = section('function leafMatch(', 'function renderTree()');
  vm.runInContext(`const esc = (s) => String(s); const pk = (cid, path) => cid + '/' + path.join('/');
    const S = {kids:new Map(),treeLimits:new Map(),exp:new Set(),sel:''}, ICON = {};
    ${tree}
    S.kids.set(pk('c',['table:t']), [
      {kind:'column', key:'column:id', label:'id', sub:'INTEGER', comment:'INTEGER（主キー情報は取得できません）', pk_info_unavailable:true},
      {kind:'column', key:'column:name', label:'name', sub:'TEXT', comment:'主キー情報は取得できません', pk_info_unavailable:false},
    ]);
    globalThis.html = treeHtml('c',['table:t'],1,'');`, context);
  assert.equal((context.html.match(/主キー不明/g) || []).length, 1);
});

test('主キー未取得時は不完全なDDLを生成せず、取得後に生成できる', async () => {
  let cols = [{label: 'id', sub: 'INTEGER', pk: false, comment: '主キー情報は取得できません'}];
  const context = vm.createContext({ loadKids: async () => cols, qualified: () => '"table"', identifierDialect: () => 'sqlite', quoteIdent: (kind, name) => '"' + name + '"' });
  vm.runInContext(section('async function ddlText(', '\n// ---------------- コンテキストメニュー'), context);
  await assert.rejects(context.ddlText('db', ['table:t']), /主キー情報を取得できないためDDLを表示できません/);
  cols = [{label: 'id', sub: 'INTEGER', pk: true, comment: 'INTEGER'}];
  assert.match(await context.ddlText('db', ['table:t']), /PRIMARY KEY \("id"\)/);
});

test('複合主キーは定義順ではなく主キー順に出力し、順序未取得は拒否する', async () => {
  let cols = [{label:'a',sub:'INT',pk:true,pk_position:2},{label:'b',sub:'INT',pk:true,pk_position:1}];
  const context = vm.createContext({loadKids:async()=>cols,qualified:()=> '"t"',identifierDialect:()=> 'sqlite',quoteIdent:(kind,name)=>'"'+name+'"'});
  vm.runInContext(section('async function ddlText(', '\n// ---------------- コンテキストメニュー'), context);
  assert.match(await context.ddlText('db', ['table:t']), /PRIMARY KEY \("b", "a"\)/);
  cols = [{label:'a',sub:'INT',pk:true},{label:'b',sub:'INT',pk:true}];
  await assert.rejects(context.ddlText('db', ['table:t']), /複合主キーの列順を取得できない/);
});

test('DDLの列名と主キーはDB別に引用し、記号をエスケープする', async () => {
  let kind = 'sqlite';
  const context = vm.createContext({ conn: () => ({ kind }), loadKids: async () => [{label:'x"`]; DROP TABLE t;--',sub:'INTEGER',pk:true}] });
  vm.runInContext(section('function quoteIdent(', '\n// ---------------- コンテキストメニュー'), context);
  const path = ['db:main', 'table:t'];
  assert.match(await context.ddlText('db', path), /"x""`\]; DROP TABLE t;--" INTEGER/);
  kind = 'mysql';
  assert.match(await context.ddlText('db', path), /`x"``\]; DROP TABLE t;--` INTEGER/);
  kind = 'mssql';
  assert.match(await context.ddlText('db', path), /\[x"`\]\]; DROP TABLE t;--\] INTEGER/);
});

test('Accessとそれ以外のODBCは適切なDDLと引用方法を使う', async () => {
  let connection = {kind:'odbc', odbc_conn_str:'Driver={Microsoft Access Driver (*.mdb, *.accdb)};'};
  let cols = [{label:'x"y', sub:'INT', pk:true}];
  const context = vm.createContext({conn: () => connection, loadKids: async () => cols});
  vm.runInContext(section('function quoteIdent(', '\n// ---------------- コンテキストメニュー'), context);
  const path = ['db:test','table:select'];
  assert.match(await context.ddlText('db', path), /CREATE TABLE \[select\] \(\n    \[x"y\] INT PRIMARY KEY\n\);/);
  cols = [{label:'a',sub:'INT',pk:true,pk_position:1},{label:'b',sub:'INT',pk:true,pk_position:2}];
  assert.match(await context.ddlText('db', path), /CONSTRAINT \[PrimaryKey\] PRIMARY KEY \(\[a\], \[b\]\)/);
  cols = [{label:'a"b',sub:'INT',pk:true,pk_position:1},{label:'b',sub:'INT',pk:true,pk_position:2}];
  assert.match(await context.ddlText('db', path), /CREATE UNIQUE INDEX \[PrimaryKey\] ON \[select\] \(\[a"b\], \[b\]\) WITH PRIMARY;/);
  assert.throws(() => context.quoteIdent('access', 'a]b'), /閉じ角括弧/);
  connection = {kind:'odbc', odbc_conn_str:'Driver={Oracle ODBC Driver};'};
  assert.equal(context.qualified('db', path), '"select"');
});

test('Accessの角括弧内の区切り文字やパラメータをSQLと誤認しない', () => {
  const context = vm.createContext({ conn: () => ({kind: 'odbc', odbc_conn_str: 'Driver={Microsoft Access Driver (*.mdb, *.accdb)};'}), curTab: () => ({conn: 'access'}) });
  vm.runInContext(section('function quoteIdent(', '\nfunction qualified('), context);
  vm.runInContext(section('const isPostgresTab =', '\nfunction openParamSettings('), context);
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'), context);
  const sql = 'SELECT [x"; :not_a_param] FROM [表]; SELECT :actual';
  const bracketMode = vm.runInContext('isMssqlTab()', context);
  assert.equal(bracketMode, true);
  assert.deepEqual(Array.from(context.findParams(sql, false, bracketMode)), ['actual']);
  const range = Array.from(context.statementAt(sql, sql.indexOf(':not_a_param'), false, bracketMode));
  assert.equal(sql.slice(...range), 'SELECT [x"; :not_a_param] FROM [表];');
});

test('全タブExcelは成功した結果を集めエラーを除く', async () => {
  const button = {}, calls = [];
  const result = (value) => ({ columns: ['x'], rows: [[{ t: 'Int', v: value }]] });
  const context = vm.createContext({
    $: () => button,
    S: { tabs: [
      { outcomes: [{ status: 'ok', result: result(1) }, { status: 'err', message: 'error' }] },
      { outcomes: [{ status: 'ok', result: result(2) }] },
    ] },
    fileChoice: async () => "separate", guard: (fn) => fn(), pickSavePath: async () => 'test.xlsx', connectionMetadata: () => ({connection:'db',database:'test',kind:'sqlite'}),
    invoke: async (command, args) => calls.push({ command, args }), setMsg: () => {},
  });
  vm.runInContext(section('const numericWarningCache', 'function cell('), context);
  vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'), context);
  vm.runInContext(section('async function exportAllTabResults(', '\nasync function copyResult('), context);
  await context.exportAllTabResults();
  assert.equal(calls.length, 1);
  assert.equal(calls[0].command, 'export_xlsx');
  assert.equal(calls[0].args.path, 'test.xlsx');
  assert.equal(calls[0].args.sheets.length, 2);
  assert.equal(calls[0].args.sheets[0][1].rows[0][0].v, 1);
  assert.equal(calls[0].args.sheets[1][1].rows[0][0].v, 2);
});

test('additional UI locales use a supported export language and retain result data', async () => {
  const button = {}, calls = [];
  const result = {columns:['value'], rows:[[{t:'Text',v:'原文 SQL'}]], warnings:[]};
  const context = vm.createContext({
    $:() => button, S:{tabs:[{outcomes:[{status:'ok', result}]}]},
    VeqSqlI18n:{getLanguage:()=>'es', translateText:text=>text, translate:key=>key},
    guard:fn=>fn(), pickSavePath:async()=>'test.xlsx', connectionMetadata:()=>({}),
    invoke:async(command,args)=>calls.push({command,args}), setMsg() {},
  });
  vm.runInContext(section('const numericWarningCache', 'function cell('), context);
  vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'), context);
  vm.runInContext(section('async function exportAllTabResults(', '\nasync function copyResult('), context);
  await context.exportAllTabResults();
  assert.equal(calls[0].args.language, 'es');
  assert.equal(calls[0].args.sheets[0][1].rows[0][0].v, '原文 SQL');
});

test('ODBCのExcelヘッダーにはDB識別子だけを抽出し、資格情報を含めない', () => {
  const context = vm.createContext({});
  vm.runInContext(section('function odbcDatabaseName(', 'function exceedsExcelRowLimit('), context);
  const config = {name:'Access', kind:'odbc', database:'', odbc_conn_str:'Driver={example;DBQ=fake};PWD={secret;DBQ=hidden};DBQ={C:\\data;copy.accdb};UID=sample;'};
  const metadata = context.metadataForConfig(config);
  assert.equal(metadata.database, 'C:\\data;copy.accdb');
  assert.doesNotMatch(JSON.stringify(metadata), /secret|hidden|fake/);
  assert.equal(context.odbcDatabaseName('Driver={x};DSN=local;DBQ=//host/service;PWD=secret;'), '//host/service');
  assert.equal(context.odbcDatabaseName('Driver={x};DBQ={unterminated;PWD=secret'), '');
});

test('Excel保存先の選択中に結果を切り替えても選択時の名前と内容を出力する', async () => {
  const button = {}, calls = [];
  const first = { columns: ['x'], rows: [[{ t: 'Int', v: 1 }]] };
  const second = { columns: ['x'], rows: [[{ t: 'Int', v: 2 }]] };
  const tab = { rtab: 0, outcomes: [{ status: 'ok', result: first }, { status: 'ok', result: second }] };
  let resolvePath;
  const context = vm.createContext({
    fileChoice: async () => "separate", $: () => button, curTab: () => tab, guard: (fn) => fn(), setMsg() {}, connectionMetadata: () => ({connection:'db',database:'test',kind:'sqlite'}),
    pickSavePath: () => new Promise((resolve) => { resolvePath = resolve; }),
    invoke: async (command, args) => calls.push({ command, args }),
  });
  vm.runInContext(section('const numericWarningCache', 'function cell('), context);
  vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'), context);
  vm.runInContext(section('$("#btnExcel").onclick', 'async function exportAllTabResults('), context);
  const pending = button.onclick();
  await new Promise(setImmediate);
  tab.rtab = 1;
  resolvePath('test.xlsx');
  await pending;
  assert.equal(calls[0].args.sheets[0][0], '結果 1');
  assert.equal(calls[0].args.sheets[0][1], first);
  assert.equal(calls[0].args.sheets.length, 2);
});

test('Excel保存先の選択中に接続や結果が変われば出力を中止する', async () => {
  for (const kind of ['connection', 'result', 'running', 'closed', 'settings', 'all', 'all-added']) {
    const buttons = {}, calls = [], messages = [], running = new WeakMap();
    const tab = {conn:'db', rtab:0, outcomes:[{status:'ok', connectionId:'db', result:{columns:['x'], rows:[]}}]};
    let resolvePath;
    const context = vm.createContext({$:id => buttons[id] ||= {}, S:{tabs:[tab]}, curTab:()=>tab, runActivity:running,
      guard:fn=>fn(), pickSavePath:()=>new Promise(resolve=>{resolvePath=resolve;}), connectionMetadata:()=>({}),
      invoke:async (...args)=>calls.push(args), setMsg:message=>messages.push(message)});
    vm.runInContext(section('function hasForeignResults(', 'function updateResultSafety('), context);
    vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'), context);
    vm.runInContext(section('$("#btnExcel").onclick', '\nasync function copyResult('), context);
    const pending = kind.startsWith('all') ? context.exportAllTabResults() : buttons['#btnExcel'].onclick();
    if (kind === 'connection') tab.conn='other';
    if (kind === 'result' || kind === 'all') tab.outcomes=[];
    if (kind === 'running') running.set(tab,{});
    if (kind === 'closed') context.S.tabs=[];
    if (kind === 'settings') tab.outcomes[0].connectionId=null;
    if (kind === 'all-added') context.S.tabs.push({conn:'db', outcomes:[]});
    resolvePath('test.xlsx'); await pending;
    assert.equal(calls.length,0,kind); assert.match(messages.at(-1),/中止/,kind);
  }
});

test('大きな結果のコピー準備中に結果が変わればコピーを中止する', async () => {
  const button={}, copies=[], messages=[];
  const tab={conn:'db',rtab:0,outcomes:[{status:'ok',connectionId:'db',result:{columns:['x'],rows:Array.from({length:257},()=>[{t:'Int',v:1}])}}]};
  let resume;
  const context=vm.createContext({$:()=>button, S:{tabs:[tab]}, curTab:()=>tab, runActivity:new WeakMap(),
    setTimeout:fn=>{resume=fn;}, setMsg:m=>messages.push(m), clip:async v=>copies.push(v)});
  vm.runInContext(section('function hasForeignResults(', 'function updateResultSafety('), context);
  vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'), context);
  vm.runInContext(section('async function copyResult(', '\n// ---------------- エディタ'), context);
  const pending=context.copyResult(); tab.outcomes=[]; resume(); await pending;
  assert.equal(copies.length,0); assert.match(messages.at(-1),/コピーを中止/);
});

test('大きな整数と欠落したFloatを警告し、全タブExcelでも注意を示す', async () => {
  const button = {}, messages = [];
  const safe = { columns: ['x'], rows: [[{ t: 'Int', v: Number.MAX_SAFE_INTEGER }, { t: 'Float', v: 0.25 }]] };
  const risky = { columns: ['x'], rows: [[{ t: 'Int', v: 9007199254740992 }, { t: 'Float', v: null }]] };
  const context = vm.createContext({
    safe, risky, fileChoice: async () => "separate", $: () => button,
    S: { tabs: [{ outcomes: [{ status: 'ok', result: safe }, { status: 'ok', result: risky }] }] },
    guard: (fn) => fn(), pickSavePath: async () => 'test.xlsx', connectionMetadata: () => ({connection:'db',database:'test',kind:'sqlite'}),
    invoke: async () => {}, setMsg: (message, error) => messages.push({ message, error }),
  });
  vm.runInContext(section('const numericWarningCache', 'function cell('), context);
  vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'), context);
  assert.equal((await vm.runInContext('numericWarnings(safe)', context)).length, 0);
  assert.equal((await vm.runInContext('numericWarnings(risky)', context)).length, 2);
  vm.runInContext(section('async function exportAllTabResults(', '\nasync function copyResult('), context);
  await context.exportAllTabResults();
  assert.match(messages.at(-1).message, /数値の精度を確認/);
  assert.equal(messages.at(-1).error, true);
});

test('大量セルの精度チェックは分割し、末尾の警告も検出する', async () => {
  let yields = 0;
  const rows = Array.from({length:9000}, (_, i) => [{t:'Int',v:i === 8999 ? 9007199254740992 : i}]);
  const context = vm.createContext({result:{rows}, setTimeout:(fn) => { yields++; fn(); }});
  vm.runInContext(section('const numericWarningCache', 'function cell('), context);
  const first = vm.runInContext('numericWarnings(result)', context);
  assert.equal(first, vm.runInContext('numericWarnings(result)', context));
  const warnings = await first;
  assert.equal(yields, 2);
  assert.equal(warnings.length, 1);
  assert.match(warnings[0], /大きな整数/);
});

test('Excelの合計が100万行を超えると保存画面とデータ転送の前に拒否する', async () => {
  const button = {}, messages = [], calls = [];
  const result = (count, columns = ['x']) => ({ columns, rows: { length: count } });
  const context = vm.createContext({
    $: () => button,
    S: { tabs: [{ outcomes: [
      { status: 'ok', result: result(600_000) },
      { status: 'ok', result: result(400_001) },
      { status: 'ok', result: result(100, []) },
    ] }] },
    guard: (fn) => fn(), pickSavePath: async () => { calls.push('dialog'); return 'test.xlsx'; }, connectionMetadata: () => ({connection:'db',database:'test',kind:'sqlite'}),
    invoke: async () => calls.push('invoke'), setMsg: (message, error) => messages.push({ message, error }),
  });
  vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'), context);
  assert.equal(context.exceedsExcelRowLimit([['a', result(1_000_000)], ['ignored', result(10, [])]]), false);
  assert.equal(context.exceedsExcelRowLimit([['a', result(1_000_000)], ['b', result(1)]]), true);
  vm.runInContext(section('async function exportAllTabResults(', '\nasync function copyResult('), context);
  await context.exportAllTabResults();
  assert.deepEqual(calls, []);
  assert.match(messages.at(-1).message, /100万行まで/);
  assert.equal(messages.at(-1).error, true);
});

test('結果コピーで欠落したFloatとNULLを区別し数値の精度を警告する', async () => {
  const button = {}, copies = [], messages = [];
  const tab = { rtab: 0, outcomes: [{ status: 'ok', result: {
    columns: ['large', 'float', 'null'],
    rows: [[{ t: 'Int', v: 9007199254740992 }, { t: 'Float', v: null }, { t: 'Null' }]],
  } }] };
  const context = vm.createContext({
    $: () => button, curTab: () => tab,
    clip: async (text) => copies.push(text), setMsg: (message, error) => messages.push({ message, error }),
  });
  vm.runInContext(section('const numericWarningCache', 'function cell('), context);
  vm.runInContext(section('async function copyResult(', '// ---------------- エディタ'), context);
  await context.copyResult();
  assert.equal(copies[0], 'large\tfloat\tnull\n9007199254740992\t取得不可\t');
  assert.match(messages[0].message, /数値の精度を確認/);
  assert.equal(messages[0].error, true);
});

test('絵文字後のカーソルを文字単位に変換し日本語の途中語を置換する', () => {
  const editor = { value: "SELECT '😀', 顧客.氏", selectionStart: "SELECT '😀', 顧客.氏".length, selectionEnd: 0 };
  const context = vm.createContext({ editor });
  const helpers = section('const wordBefore = ', 'async function showSuggest(');
  const accept = section('function accept(i)', '\neditor.addEventListener("input"');
  vm.runInContext(`${helpers}\nlet cands = [{label:'氏名'}]; const hideSuggest = () => {}; const paintEditor = () => {};\n${accept}\nglobalThis.cursor = completionCursor(); globalThis.before = wordBefore(); accept(0);`, context);
  assert.equal(context.cursor, Array.from("SELECT '😀', 顧客.氏").length);
  assert.equal(context.before, '顧客.氏');
  assert.equal(editor.value, "SELECT '😀', 顧客.氏名");
  assert.equal(editor.selectionStart, editor.value.length);
});

test('古い補完応答は新しい候補を閉じない', async () => {
  const pending = [];
  const tab = { conn: 'c' };
  const sug = {
    children: [], style: {},
    classList: { hidden: true, add() { this.hidden = true; }, remove() { this.hidden = false; } },
    set innerHTML(value) { if (!value) this.children = []; },
    appendChild(child) { this.children.push(child); },
  };
  const editor = { value: 'select 顧', selectionStart: 8, scrollTop: 0, scrollLeft: 0 };
  const context = vm.createContext({
    sug, editor,
    S: { open: new Set(['c']), schemas: { c: { tables: [] } } }, curTab: () => tab,
    schemaForCompletion: async () => ({ tables: [] }), setMsg() {},
    invoke: (_name, args) => new Promise((resolve) => pending.push({ resolve, args })),
    document: { createElement: () => ({ classList: { toggle() {} }, scrollIntoView() {} }) },
    meas: { getBoundingClientRect: () => ({ width: 800 }) },
    $: () => ({ clientHeight: 400, clientWidth: 800 }), esc: String,
  });
  const helpers = section('const wordBefore = ', 'async function showSuggest(');
  const functions = section('async function showSuggest(', '\neditor.addEventListener("input"');
  vm.runInContext(`let cands = [], sel = 0, busyN = 0; ${helpers}\n${functions}\nglobalThis.show = showSuggest;`, context);
  const old = context.show(true);
  await new Promise((resolve) => setImmediate(resolve));
  const latest = context.show(true);
  await new Promise((resolve) => setImmediate(resolve));
  pending[1].resolve([{ label: '顧客', kind: 'table' }]); await latest;
  pending[0].resolve([]); await old;
  assert.equal(sug.classList.hidden, false);
  assert.equal(sug.children.length, 1);
});

test('エディタへ戻った後は遅延したblurで補完を閉じない', () => {
  let blur, timeout, hidden = 0;
  const editor = { addEventListener(name, callback) { if (name === 'blur') blur = callback; } };
  const document = { activeElement: null };
  const context = vm.createContext({ editor, document, hideSuggest: () => { hidden++; }, setTimeout: (fn) => { timeout = fn; } });
  const match = source.match(/editor\.addEventListener\("blur",[^\n]+/);
  assert.ok(match, 'blur handler missing');
  vm.runInContext(match[0], context);
  blur(); document.activeElement = editor; timeout();
  assert.equal(hidden, 0);
  blur(); document.activeElement = {}; timeout();
  assert.equal(hidden, 1);
});

test('補完エラーは最新の要求だけ通知し古い候補を壊さない', async () => {
  const pending = [], messages = [], tab = { conn: 'c' };
  const sug = { children: [], style: {}, classList: { hidden: true, add() { this.hidden = true; }, remove() { this.hidden = false; } }, set innerHTML(value) { if (!value) this.children = []; }, appendChild(child) { this.children.push(child); } };
  const editor = { value: 'sel', selectionStart: 3, scrollTop: 0, scrollLeft: 0 };
  const context = vm.createContext({ sug, editor, S: { open: new Set(['c']) }, curTab: () => tab,
    schemaForCompletion: async () => ({ tables: [] }), setMsg: (...args) => messages.push(args),
    invoke: () => new Promise((resolve, reject) => pending.push({ resolve, reject })),
    document: { createElement: () => ({ classList: { toggle() {} }, scrollIntoView() {} }) },
    meas: { getBoundingClientRect: () => ({ width: 800 }) }, $: () => ({ clientHeight: 400, clientWidth: 800 }), esc: String });
  vm.runInContext(`let cands = [], sel = 0, busyN = 0; ${section('const wordBefore = ', 'async function showSuggest(')}\n${section('async function showSuggest(', '\neditor.addEventListener("input"')}\nglobalThis.show = showSuggest;`, context);
  const old = context.show(true); await new Promise((resolve) => setImmediate(resolve));
  const current = context.show(true); await new Promise((resolve) => setImmediate(resolve));
  pending[1].resolve([{ label: 'SELECT', kind: 'keyword' }]); await current;
  pending[0].reject(new Error('sensitive backend detail')); await old;
  assert.equal(sug.classList.hidden, false); assert.deepEqual(messages, []);
  const latest = context.show(true); await new Promise((resolve) => setImmediate(resolve));
  pending[2].reject(new Error('sensitive backend detail')); await latest;
  assert.equal(sug.classList.hidden, true);
  assert.deepEqual(messages, [['補完候補を取得できませんでした', true]]);
  const edited = context.show(true); await new Promise((resolve) => setImmediate(resolve));
  editor.value = 'select'; editor.selectionStart = 6;
  pending[3].reject(new Error('stale failure')); await edited;
  assert.equal(messages.length, 1);
});

test('補完応答待ちにタブを切り替えた場合は古い候補を表示しない', async () => {
  let current = { conn: 'c' }, resolveCompletion;
  const sug = { children: [], style: {}, classList: { hidden: true, add() { this.hidden = true; }, remove() { this.hidden = false; } }, set innerHTML(value) { if (!value) this.children = []; }, appendChild(child) { this.children.push(child); } };
  const editor = { value: 'sel', selectionStart: 3, scrollTop: 0, scrollLeft: 0 };
  const context = vm.createContext({
    sug, editor, S: { open: new Set(['c']), schemas: { c: { tables: [] } } }, curTab: () => current,
    schemaForCompletion: async () => ({ tables: [] }), setMsg() {},
    invoke: () => new Promise((resolve) => { resolveCompletion = resolve; }),
    document: { createElement: () => ({ classList: { toggle() {} }, scrollIntoView() {} }) },
    meas: { getBoundingClientRect: () => ({ width: 800 }) }, $: () => ({ clientHeight: 400, clientWidth: 800 }), esc: String,
  });
  vm.runInContext(`let cands = [], sel = 0, busyN = 0; ${section('const wordBefore = ', 'async function showSuggest(')}\n${section('async function showSuggest(', '\neditor.addEventListener("input"')}\nglobalThis.show = showSuggest;`, context);
  const pending = context.show(true);
  await new Promise((resolve) => setImmediate(resolve));
  current = { conn: 'c' };
  resolveCompletion([{ label: 'SELECT', kind: 'keyword' }]);
  await pending;
  assert.equal(sug.classList.hidden, true);
  assert.equal(sug.children.length, 0);
});

test('スキーマ変更中は古い読込結果を使わず最新の候補を取得する', async () => {
  const pending = [], oldSchema = { tables: [] }, state = { schemas: { c: oldSchema }, open: new Set(['c']) };
  let hidden = 0;
  const context = vm.createContext({
    S: state, curTab: () => ({ conn: 'c' }), hideSuggest: () => { hidden++; },
    invoke: (_cmd, args) => new Promise((resolve, reject) => pending.push({ resolve, reject, args })),
  });
  vm.runInContext('const schemaRevision = new Map(), schemaLoadedRevision = new Map(), schemaLoads = new Map();\n' + section('function invalidateSchema(', '\nconst runningTabs'), context);
  assert.equal(await context.schemaForCompletion('c'), oldSchema);
  context.invalidateSchema('c');
  const first = context.schemaForCompletion('c'), same = context.schemaForCompletion('c');
  assert.equal(pending.length, 1);
  context.invalidateSchema('c');
  pending[0].resolve({ tables: [['old', []]] });
  assert.equal(await first, null);
  assert.equal(await same, null);
  const next = context.schemaForCompletion('c');
  assert.equal(pending.length, 2);
  const fresh = { tables: [['demo', ['id']]] };
  pending[1].resolve(fresh);
  assert.equal(await next, fresh);
  assert.equal(state.schemas.c, fresh);
  assert.equal(hidden, 2);
  context.invalidateSchema('c');
  const failed = context.schemaForCompletion('c');
  pending[2].reject(new Error('schema unavailable'));
  await assert.rejects(failed);
  const retry = context.schemaForCompletion('c');
  assert.equal(pending.length, 4);
  pending[3].resolve({ tables: [] });
  assert.deepEqual((await retry).tables, []);
});

test('未取得のスキーマは最初の補完要求で取得して共有する', async () => {
  const pending = [], state = {schemas:{}, open:new Set(['c'])};
  const context = vm.createContext({S:state, curTab:() => ({conn:'c'}), hideSuggest(){},
    invoke:(command) => new Promise((resolve) => pending.push({command,resolve}))});
  vm.runInContext('const schemaRevision = new Map(), schemaLoadedRevision = new Map(), schemaLoads = new Map();\n' + section('function invalidateSchema(', '\nconst runningTabs'), context);
  const first = context.schemaForCompletion('c'), second = context.schemaForCompletion('c');
  assert.equal(pending.length, 1);
  assert.equal(pending[0].command, 'get_schema');
  const schema = {tables:[['demo',['id']]]};
  pending[0].resolve(schema);
  assert.equal(await first, schema);
  assert.equal(await second, schema);
  assert.equal(state.schemas.c, schema);
});

test('接続完了は補完スキーマ取得を待たない', async () => {
  const calls = [], notices = [], state = {open:new Set(), busy:new Set(), schemas:{}};
  const context = vm.createContext({S:state, invoke:async (command) => {calls.push(command);},
    renderTree(){}, renderChrome(){}, setMsg(message){notices.push(message);},
    conn:() => ({name:'test',kind:'mssql',read_only:true})});
  vm.runInContext(section('function isBestEffortReadOnly(', '\nfunction updateReadOnlyProtectionNotice') +
    section('async function connectConn(', '\nasync function disconnectConn'), context);
  await context.connectConn('db');
  assert.deepEqual(calls, ['connect']);
  assert.equal(state.open.has('db'), true);
  assert.equal(state.schemas.db, undefined);
  assert.match(notices.at(-1), /test.*ベストエフォート/);
});

test('SQLからの自動接続後はツリー取得より先にSQLを実行する', async () => {
  const calls = [], tab = {conn:'db', outcomes:[], rtab:0};
  const state = {tabs:[tab], open:new Set(), exp:new Set(), tx:new Set()};
  const context = vm.createContext({
    S:state, curTab:() => tab, editor:{value:'SELECT 1',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(), runningTransactions:new Set(), isPostgresTab:() => false,
    isMssqlTab:() => false, isMysqlTab:() => false, maskSql:(s) => s, findParams:() => [],
    setMsg(){}, renderChrome(){}, renderResults(){}, $:() => ({}), guard:(fn) => fn(), pk:() => 'db/',
    connectConn:async (id) => {calls.push('connect'); state.open.add(id);},
    loadKids:async () => {calls.push('tree');},
    invoke:async (command) => {calls.push(command); return {outcomes:[{status:'ok',result:{columns:['x'],rows:[]}}],in_transaction:false};},
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  await Promise.resolve();
  assert.deepEqual(calls, ['connect','run_sql','tree']);
});

test('複数DB結合は全接続を保護し結果と各トランザクション状態を反映する', async () => {
  const calls = [], messages = [], tab = {conn:'a', outcomes:[]};
  const state = {tabs:[tab], open:new Set(['a','b']), tx:new Set(), txUncertain:new Set(), conns:[{id:'a',name:'営業DB'},{id:'b',name:'人事DB'}]};
  let finish;
  const pending = new Promise((resolve) => { finish = resolve; });
  const context = vm.createContext({
    S:state, curTab:() => tab, editor:{value:'SELECT * FROM "営業DB".users a JOIN "人事DB".staff b ON a.id=b.id',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(), runningTransactions:new Set(), isPostgresTab:() => false, isMssqlTab:() => false, isMysqlTab:() => false,
    maskSql:(s) => s, findParams:() => [], setMsg:(m) => messages.push(m), renderChrome(){}, renderResults(){},
    $:(selector) => selector === '#federatedMode' ? {checked:true} : {}, guard:(fn) => fn(),
    invoke:async (cmd,args) => { calls.push({cmd,args}); if (cmd === 'resolve_federated_sources') return ['a','b']; if (cmd === 'prepare_federated_sql') return pending; throw Error(cmd); },
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  const executing = context.run('all');
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual([...state.federatedBusy], ['a','b']);
  assert.equal(calls[1].cmd, 'prepare_federated_sql');
  assert.deepEqual(Array.from(calls[1].args.sourceIds), ['a','b']);
  finish({connections:[{id:'a',in_transaction:true,transaction_state_uncertain:false},{id:'b',in_transaction:false,transaction_state_uncertain:true}],outcomes:[{status:'ok',result:{columns:['id'],rows:[]}}]});
  await executing;
  assert.equal(state.federatedBusy.size, 0);
  assert.ok(state.tx.has('a'));
  assert.ok(state.txUncertain.has('b'));
  assert.equal(tab.outcomes[0].metadata.connection, '営業DB, 人事DB');
  assert.ok(messages.some((message) => /状態を確認できず/.test(message)));
});

test('複数DB結合は必要な接続だけを開き、接続できない場合はSQLを送らずログに接続名を表示する', async () => {
  for (const fail of [false,true]) {
    const calls = [], tab = {conn:'a',outcomes:[]};
    const state = {tabs:[tab], open:new Set(), tx:new Set(), txUncertain:new Set(),
      conns:[{id:'a',name:'LabSQLite'},{id:'b',name:'LabPostgreSQL'},{id:'c',name:'Unused'}]};
    const context = vm.createContext({
      S:state, curTab:()=>tab, editor:{value:'SELECT * FROM LabSQLite.x JOIN LabPostgreSQL.y',selectionStart:0,selectionEnd:0},
      runningTabs:new WeakSet(), runningTransactions:new Set(), isPostgresTab:()=>false, isMssqlTab:()=>false, isMysqlTab:()=>false,
      maskSql:s=>s, findParams:()=>[], setMsg(){}, renderChrome(){}, renderResults(){},
      $:selector => selector==='#federatedMode' ? {checked:true} : {}, guard:fn=>fn(),
      async connectConn(id) {
        calls.push('connect '+id);
        assert.equal(state.federatedBusy.size,2);
        if (fail && id==='b') throw Error('private diagnostic');
        state.open.add(id);
      },
      async invoke(command) {
        calls.push(command);
        if (command==='resolve_federated_sources') return ['a','b'];
        assert.equal(command,'prepare_federated_sql');
        assert.deepEqual([...state.open],['a','b']);
        return {connections:[],outcomes:[{status:'ok',result:{columns:['id'],rows:[]}}]};
      },
    });
    vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'),context);
    await context.run('all');
    assert.deepEqual(calls,['resolve_federated_sources','connect a','connect b',...(fail ? [] : ['prepare_federated_sql'])]);
    assert.equal(state.federatedBusy.size,0);
    assert.equal(tab.outcomes[0].status,fail ? 'err' : 'ok');
    if (fail) {
      assert.equal(tab.logActive,true);
      assert.match(tab.outcomes[0].message,/LabPostgreSQL.*SQLを実行しませんでした/);
      assert.doesNotMatch(tab.outcomes[0].message,/private diagnostic/);
    }
  }
});

test('複数DB結合でPostgreSQLを停止したら対象だけ不明にし再接続を案内する', async () => {
  const messages = [], tab = {conn:'a', outcomes:[]};
  const state = {tabs:[tab], open:new Set(['a','b']), tx:new Set(), txUncertain:new Set(), conns:[{id:'a',name:'SQLite',kind:'sqlite'},{id:'b',name:'PostgreSQL',kind:'postgres'}]};
  const context = vm.createContext({S:state, curTab:() => tab, editor:{value:'SELECT * FROM SQLite.x JOIN PostgreSQL.y',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(), runningTransactions:new Set(), isPostgresTab:() => false, isMssqlTab:() => false, isMysqlTab:() => false,
    maskSql:s => s, findParams:() => [], setMsg:m => messages.push(m), renderChrome(){}, renderResults(){},
    $:selector => selector === '#federatedMode' ? {checked:true} : {}, guard:fn => fn(),
    invoke:async cmd => cmd === 'resolve_federated_sources' ? ['a','b'] : {connections:[{id:'a',in_transaction:false,transaction_state_uncertain:false},{id:'b',in_transaction:true,transaction_state_uncertain:true}],outcomes:[{status:'err',message:'cancelled'}],cancel_requested:true,cancel_after_statement:false}});
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.equal(state.txUncertain.has('a'), false);
  assert.equal(state.txUncertain.has('b'), true);
  assert.match(messages.at(-1), /切断して再接続/);
});

test('複数DB結合が使用中の接続を拒否しても他の実行の保護を解除しない', async () => {
  const calls = [], tab = {conn:'a',outcomes:[]};
  const state = {tabs:[tab],conns:[{id:'a',name:'a'},{id:'b',name:'b'}],open:new Set(['a','b']),tx:new Set(),txUncertain:new Set(),federatedBusy:new Set(['b'])};
  const context = vm.createContext({S:state,curTab:() => tab,editor:{value:'SELECT * FROM a.x JOIN b.y',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(),runningTransactions:new Set(),isPostgresTab:() => false,isMssqlTab:() => false,isMysqlTab:() => false,
    maskSql:(s) => s,findParams:() => [],setMsg(){},renderChrome(){},renderResults(){},$:(selector) => selector === '#federatedMode' ? {checked:true} : {},guard:(fn) => fn(),
    invoke:async (cmd) => {calls.push(cmd); return ['a','b'];}});
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.deepEqual(calls, ['resolve_federated_sources']);
  assert.ok(state.federatedBusy.has('b'));
});

test('接続使用中のSQL拒否を通知し、自動再実行しない', async () => {
  const calls = [], messages = [], tab = {conn:'db', outcomes:[]}, runningTabs = new WeakSet();
  const context = vm.createContext({S:{tabs:[tab],open:new Set(['db']),tx:new Set()}, curTab:() => tab,
    editor:{value:'UPDATE t SET n=2',selectionStart:0,selectionEnd:0}, runningTabs, runningTransactions:new Set(),
    isPostgresTab:() => false, isMssqlTab:() => false, isMysqlTab:() => false, maskSql:(s) => s, findParams:() => [],
    setMsg:(message) => messages.push(String(message)), renderChrome(){}, renderResults(){}, $:() => ({}),
    guard:async (fn) => {try {await fn();} catch (error) {messages.push(String(error));}},
    invoke:async (command) => {calls.push(command); throw new Error('接続が使用中のためSQLを実行できません。処理の完了後に再試行してください');},
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.deepEqual(calls, ['run_sql']);
  assert.ok(messages.some((message) => /接続が使用中/.test(message)));
  assert.equal(runningTabs.has(tab), false);
});

test('キー情報取得の待機が上限を超えた更新は送信せず、後からも実行しない', async () => {
  const calls = [], tab = {conn:'db', outcomes:[]}, messages = [];
  let finish;
  const pending = new Promise(resolve => { finish = resolve; });
  const context = vm.createContext({S:{tabs:[tab],open:new Set(['db']),tx:new Set()}, curTab:() => tab,
    editor:{value:'UPDATE t SET n=2',selectionStart:0,selectionEnd:0}, runningTabs:new WeakSet(), runningTransactions:new Set(),
    isPostgresTab:() => false, isMssqlTab:() => false, isMysqlTab:() => false, maskSql:s => s, findParams:() => [],
    waitForResultKeyLookup:async () => { pending.then(() => {}); return false; },
    setMsg:message => messages.push(String(message)), renderChrome(){}, renderResults(){}, $:() => ({}),
    guard:async fn => { await fn(); }, invoke:async command => { calls.push(command); },
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  finish(); await pending; await Promise.resolve();
  assert.deepEqual(calls, []);
  assert.match(messages.at(-1), /使用中/);
});

test('キー情報の待機は完了を待ち、上限を超えたら中止する', async () => {
  const context = vm.createContext({setTimeout, clearTimeout});
  vm.runInContext(section('const resultKeyLookups =', '\nfunction loadResultKeys('), context);
  let finish;
  const pending = new Promise(resolve => { finish = resolve; });
  context.pending = pending;
  vm.runInContext('pendingResultKeyLookups.set("db", new Set([pending]))', context);
  assert.equal(await context.waitForResultKeyLookup('db', 10), false);
  const next = context.waitForResultKeyLookup('db', 1000);
  vm.runInContext('pendingResultKeyLookups.delete("db")', context);
  finish();
  assert.equal(await next, true);
  assert.equal(await context.waitForResultKeyLookup('other', 10), true);
  context.slow = new Promise(() => {});
  vm.runInContext('pendingResultKeyLookups.set("db", new Set([Promise.resolve(), slow]))', context);
  assert.equal(await context.waitForResultKeyLookup('db', 10), false);
  vm.runInContext('pendingResultKeyLookups.clear(); globalThis.pendingBackgroundMetadata = new Map([["db", new Set([slow])]])', context);
  assert.equal(await context.waitForResultKeyLookup('db', 10), false);
});

test('同じ接続でSQLの準備中はキー情報取得を開始せず、終了後に取得する', async () => {
  const runningTabs = new WeakSet(), tab = {conn:'db'}, calls = [];
  const context = vm.createContext({setTimeout, clearTimeout, T:{}, S:{tabs:[tab]}, runningTabs, gridActive:null,
    hasForeignResults:() => false, invoke:async command => { calls.push(command); return null; }});
  vm.runInContext(section('const resultKeyLookups =', '\nfunction activeGridSelection('), context);
  const grid = {tab,result:{columns:['id']}}, outcome = {connectionId:'db',statement:'SELECT id FROM t'};
  runningTabs.add(tab);
  context.loadResultKeys(grid, outcome);
  assert.deepEqual(calls, []);
  runningTabs.delete(tab);
  context.loadResultKeys(grid, outcome);
  await Promise.resolve();
  assert.deepEqual(calls, ['result_key_metadata']);
});

test('スキーマ取得は接続単位で完了・失敗まで追跡し、SQL自体は追跡しない', async () => {
  let finish, reject;
  const context = vm.createContext({T:null, mockInvoke:(command) => command === 'get_schema'
    ? new Promise(resolve => { finish = resolve; }) : command === 'list_children'
      ? new Promise((_, fail) => { reject = fail; }) : Promise.resolve('ok')});
  vm.runInContext(section('const pendingBackgroundMetadata =', '\nconst pickSavePath'), context);
  const schema = vm.runInContext('invoke("get_schema", {id:"a"})', context);
  const tree = vm.runInContext('invoke("list_children", {id:"b"})', context);
  const sql = vm.runInContext('invoke("run_sql", {id:"c"})', context);
  assert.equal(vm.runInContext('pendingBackgroundMetadata.get("a").size', context), 1);
  assert.equal(vm.runInContext('pendingBackgroundMetadata.get("b").size', context), 1);
  assert.equal(vm.runInContext('pendingBackgroundMetadata.has("c")', context), false);
  finish('schema'); reject(new Error('offline'));
  assert.equal(await schema, 'schema'); await assert.rejects(tree, /offline/); await sql;
  assert.equal(vm.runInContext('pendingBackgroundMetadata.size', context), 0);
});

test('キー情報待機中にタブが閉じられたSQLは実行しない', async () => {
  const calls = [], tab = {conn:'db', outcomes:[]}, state = {tabs:[tab],open:new Set(['db']),tx:new Set()};
  let finish;
  const pending = new Promise(resolve => { finish = resolve; });
  const context = vm.createContext({S:state, curTab:() => tab,
    editor:{value:'UPDATE t SET n=2',selectionStart:0,selectionEnd:0}, runningTabs:new WeakSet(), runningTransactions:new Set(),
    isPostgresTab:() => false, isMssqlTab:() => false, isMysqlTab:() => false, maskSql:s => s, findParams:() => [],
    waitForResultKeyLookup:() => pending, setMsg(){}, renderChrome(){}, renderResults(){}, $:() => ({}),
    guard:async fn => { await fn(); }, invoke:async command => { calls.push(command); },
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  const run = context.run('all');
  await Promise.resolve();
  state.tabs = [];
  finish(true);
  await run;
  assert.deepEqual(calls, []);
});

test('情報取得待ちを停止した更新は、取得完了後も実行しない', async () => {
  const calls=[], tab={conn:'db',outcomes:[]}, state={stopping:false}, activities=new WeakMap([[tab,state]]);
  const context=vm.createContext({S:{tabs:[tab],open:new Set(['db']),tx:new Set()},curTab:()=>tab,
    editor:{value:'UPDATE t SET n=2',selectionStart:0,selectionEnd:0},runningTabs:new WeakSet(),runningTransactions:new Set(),runActivity:activities,
    isPostgresTab:()=>false,isMssqlTab:()=>false,isMysqlTab:()=>false,maskSql:s=>s,findParams:()=>[],
    waitForResultKeyLookup:async (_id,_ms,cancelled)=>{await cancelled;return false;},setRunPhase(){},setMsg(){},renderChrome(){},renderResults(){},$:()=>({}),
    guard:async fn=>{await fn();},invoke:async command=>{calls.push(command);}});
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'),context);
  const execution=context.run('all');
  await Promise.resolve();
  assert.equal(typeof state.cancelMetadataWait,'function');
  state.stopping=true; state.cancelMetadataWait();
  await execution;
  assert.deepEqual(calls,[]);
});

test('DDL送信時は失敗しても補完用スキーマを無効化する', async () => {
  const tab = { conn: 'db', outcomes: [], rtab: 0 }, invalidated = [];
  const editor = { value: 'CREATE TABLE demo(id INTEGER)', selectionStart: 0, selectionEnd: 0 };
  const context = vm.createContext({
    curTab: () => tab, editor, runningTabs: new WeakSet(), runningTransactions: new Set(),
    isPostgresTab: () => false, isMssqlTab: () => false, isMysqlTab: () => false, maskSql: (sql) => sql,
    findParams: () => [], invalidateSchema: (id) => invalidated.push(id),
    S: { open: new Set(['db']), tx: new Set() }, setMsg() {}, renderChrome() {}, renderResults() {}, $: () => ({}),
    guard: async (fn) => { try { await fn(); } catch {} }, invoke: async () => { throw new Error('通信失敗'); },
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.deepEqual(invalidated, ['db']);
});

test('文の切れ目での停止はDB側の停止完了と表示しない', async () => {
  const tab = {conn:'db', outcomes:[], rtab:0}, messages = [];
  const context = vm.createContext({
    curTab:() => tab, editor:{value:'SELECT 1; UPDATE t SET x=1', selectionStart:0, selectionEnd:0},
    runningTabs:new WeakSet(), runningTransactions:new Set(),
    isPostgresTab:() => false, isMssqlTab:() => false, isMysqlTab:() => false,
    maskSql:(sql) => sql, findParams:() => [], invalidateSchema() {},
    S:{tabs:[tab], open:new Set(['db']), tx:new Set()}, setMsg:(message) => messages.push(message),
    renderChrome() {}, renderResults() {}, $:() => ({}), guard:(fn) => fn(),
    invoke:async () => ({in_transaction:false, transaction_state_uncertain:false, cancel_requested:true, cancel_after_statement:true,
      outcomes:[{status:'ok',result:{columns:['x'],rows:[]}},{status:'err',cancelled:true,message:'後続SQLを中止'}]}),
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.match(messages.at(-1), /DB側の停止には非対応/);
  assert.doesNotMatch(messages.at(-1), /停止が完了/);
  assert.equal(tab.logActive, true);
});

test('分割結果を文ごとに順序を保って復元し、転送を破棄する', async () => {
  const calls = [], yields = [], result = {transfer_id:'id', outcomes:[
    {status:'ok',result:{rows:[]}}, {status:'err',message:'error'}, {status:'ok',result:{rows:[]}},
  ]};
  const chunks = [
    {outcome_index:0,rows:[[{t:'Int',v:'9007199254740993'}]],done:false},
    {outcome_index:0,rows:[[{t:'Text',v:'日本語'}]],done:false},
    {outcome_index:2,rows:[[{t:'Null'}]],done:true},
  ];
  const context = vm.createContext({result, setTimeout:(fn) => {yields.push(true); fn();},
    invoke:async (cmd, args) => {calls.push({cmd,args}); return cmd === 'take_result_chunk' ? chunks.shift() : undefined;}});
  vm.runInContext(section('async function receiveResultChunks(', '\n// mode:'), context);
  await context.receiveResultChunks(result);
  assert.equal(result.outcomes[0].result.rows[0][0].v, '9007199254740993');
  assert.equal(result.outcomes[0].result.rows[1][0].v, '日本語');
  assert.equal(result.outcomes[2].result.rows[0][0].t, 'Null');
  assert.equal(yields.length, 2);
  assert.equal(calls.at(-1).cmd, 'discard_result_transfer');
});

test('分割受信失敗はSQLを再実行せず、転送を破棄する', async () => {
  const calls = [], result = {transfer_id:'id', outcomes:[{status:'ok',result:{rows:[]}}]};
  const context = vm.createContext({result, invoke:async (cmd) => {calls.push(cmd); if (cmd === 'take_result_chunk') throw new Error('disconnected');}});
  vm.runInContext(section('async function receiveResultChunks(', '\n// mode:'), context);
  await assert.rejects(context.receiveResultChunks(result), /SQLは実行されましたが結果を受信できませんでした/);
  assert.deepEqual(calls, ['take_result_chunk','discard_result_transfer']);
});

test('分割受信失敗時はTx状態を保持し古い結果を実行ログに残さない', async () => {
  const calls = [], messages = [], tab = {conn:'db',rtab:0,outcomes:[{status:'ok',result:{columns:['old'],rows:[]}}]};
  const state = {tabs:[tab],open:new Set(['db']),tx:new Set()};
  const context = vm.createContext({S:state, curTab:() => tab, editor:{value:'UPDATE t SET n=2',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(), runningTransactions:new Set(), isPostgresTab:() => false, isMssqlTab:() => false, isMysqlTab:() => false,
    maskSql:(s) => s, findParams:() => [], invalidateSchema(){}, setMsg:(message) => messages.push(String(message)),
    renderChrome(){}, renderResults(){}, $:() => ({}), guard:async (fn) => {try {return await fn();} catch (e) {messages.push(String(e));}},
    invoke:async (cmd) => {calls.push(cmd); return {transfer_id:'id',outcomes:[],in_transaction:true,transaction_state_uncertain:true};},
    receiveResultChunks:async () => {throw new Error('SQLは実行されましたが結果を受信できませんでした');},
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.deepEqual(calls, ['run_sql']);
  assert.equal(state.tx.has('db'), true);
  assert.equal(tab.logActive, true);
  assert.equal(tab.outcomes[0].status, 'err');
  assert.match(tab.outcomes[0].message, /SQLは実行されましたが結果を受信できません/);
  assert.ok(messages.some((message) => /受信できません/.test(message)));
});

test('SQL実行後に分割結果を受け取ってから結果を表示する', async () => {
  const calls = [], phases = [], tab = {conn:'db',rtab:0,outcomes:[]};
  const state = {tabs:[tab],open:new Set(['db']),tx:new Set()};
  const context = vm.createContext({S:state, curTab:() => tab, editor:{value:'SELECT 1',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(), runningTransactions:new Set(), isPostgresTab:() => false, isMssqlTab:() => false, isMysqlTab:() => false,
    maskSql:(s) => s, findParams:() => [], setMsg(){}, renderChrome(){}, renderResults(){}, $:() => ({}), guard:(fn) => fn(),
    setRunPhase:(_tab,phase) => phases.push(phase), finishRunPhase(){}, setTimeout:(fn) => fn(),
    invoke:async (cmd) => {calls.push(cmd); if (cmd === 'run_sql') return {transfer_id:'id',outcomes:[{status:'ok',result:{columns:['x'],rows:[]}}],in_transaction:false}; if (cmd === 'take_result_chunk') return {outcome_index:0,rows:[[{t:'Int',v:42}]],done:true};},
  });
  vm.runInContext(section('async function receiveResultChunks(', '\n// mode:'), context);
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.deepEqual(calls, ['run_sql','take_result_chunk','discard_result_transfer']);
  assert.equal(tab.outcomes[0].result.rows[0][0].v, 42);
  assert.ok(phases.indexOf('結果を分割受信中') < phases.indexOf('結果を表示中'));
});

test('分割受信中は古い結果を最新結果として表示しない', async () => {
  let finishTransfer;
  const tab = {conn:'db',rtab:0,outcomes:[{status:'ok',result:{columns:['old'],rows:[]}}]};
  const state = {tabs:[tab],open:new Set(['db']),tx:new Set()};
  const context = vm.createContext({S:state, curTab:() => tab, editor:{value:'SELECT 1',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(), runningTransactions:new Set(), isPostgresTab:() => false, isMssqlTab:() => false, isMysqlTab:() => false,
    maskSql:(s) => s, findParams:() => [], setMsg(){}, renderChrome(){}, renderResults(){}, $:() => ({}), guard:(fn) => fn(),
    invoke:async () => ({transfer_id:'id',outcomes:[{status:'ok',result:{columns:['new'],rows:[]}}],in_transaction:false}),
    receiveResultChunks:() => new Promise((resolve) => {finishTransfer=resolve;}),
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  const pending = context.run('all');
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(tab.outcomes.length, 0);
  finishTransfer();
  await pending;
  assert.equal(tab.outcomes[0].result.columns[0], 'new');
});

test('トランザクション終了時は補完用スキーマを無効化する', async () => {
  const tab = { conn: 'db' }, invalidated = [];
  const context = vm.createContext({
    curTab: () => tab, S: { tabs: [tab], tx: new Set(['db']), open: new Set(['db']) },
    runningTabs: new WeakSet(), runningTransactions: new Set(), renderChrome() {}, setMsg() {},
    invalidateSchema: (id) => invalidated.push(id), guard: (fn) => fn(), invoke: async () => false,
  });
  vm.runInContext(section('async function tx(cmd, label)', '\n$("#btnCommit")'), context);
  await context.tx('tx_rollback', 'ロールバック');
  assert.deepEqual(invalidated, ['db']);
});

test('F5は画面を再読み込みせず、ダイアログ中や修飾キー付きではSQLを実行しない', () => {
  let handler, modal = false;
  const runs = [];
  const context = vm.createContext({
    addEventListener: (_type, callback) => { handler = callback; },
    document: { querySelector: () => modal ? {} : null },
    run: (mode) => runs.push(mode),
  });
  vm.runInContext(section('\naddEventListener("keydown", (e) => {', '\n// ---------------- 接続ダイアログ'), context);
  const press = (extra = {}) => {
    const event = { key: 'F5', defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, ...extra };
    handler(event);
    return event.defaultPrevented;
  };
  assert.equal(press(), true);
  assert.deepEqual(runs, ['all']);
  modal = true;
  assert.equal(press(), true);
  modal = false;
  assert.equal(press({ ctrlKey: true }), true);
  assert.equal(press({ defaultPrevented: true }), true);
  assert.deepEqual(runs, ['all']);
});

test('マクロ停止中のみ F10 でステップ、F8 で続行する', () => {
  let handler, modal=false, tab={kind:'macro',macroDebugPaused:true}; const actions=[];
  const context=vm.createContext({addEventListener:(_type,cb)=>{handler=cb;},
    document:{querySelector:()=>modal?{}:null},curTab:()=>tab,
    $:selector=>({click:()=>actions.push(selector)})});
  vm.runInContext(section('\naddEventListener("keydown", (e) => {', '\n// ---------------- 接続ダイアログ'),context);
  const press=(key,extra={})=>{const e={key,defaultPrevented:false,preventDefault(){this.defaultPrevented=true;},...extra};handler(e);return e.defaultPrevented;};
  assert.equal(press('F10'),true);assert.equal(press('F8'),true);
  assert.deepEqual(actions,['#macroDebugStep','#macroDebugContinue']);
  assert.equal(press('F8',{ctrlKey:true}),false);
  modal=true;assert.equal(press('F10'),false);modal=false;
  tab={kind:'macro',macroDebugPaused:false};assert.equal(press('F8'),false);
  tab={kind:'sql',macroDebugPaused:true};assert.equal(press('F10'),false);
  assert.equal(actions.length,2);
});

test('実行行の背景はスクロールと同期し、停止解除で消える', () => {
  const overlay={hidden:true,style:{}}, gutter={style:{}}, hl={};
  const editor={scrollTop:40,scrollLeft:15}; let tab={kind:'macro',macroDebugPaused:true,macroDebugLine:5};
  const elements={'#hl':hl,'#gutter':gutter,'#macroDebugLineHighlight':overlay};
  const context=vm.createContext({$:selector=>elements[selector],editor,curTab:()=>tab});
  vm.runInContext(section('function syncScroll()', '\nfunction updatePos()'),context);
  context.syncScroll();assert.equal(overlay.hidden,false);assert.equal(overlay.style.top,'52px');
  assert.equal(gutter.scrollTop,40);assert.equal(hl.scrollLeft,15);assert.match(gutter.style.backgroundImage,/52px/);
  tab.macroDebugPaused=false;context.syncScroll();assert.equal(overlay.hidden,true);assert.equal(gutter.style.backgroundImage,'');
});

test('同じタブのSQLは処理中に重複実行せず、失敗やキャンセル後に再実行できる', async () => {
  let current = { conn: 'db', outcomes: [], rtab: 0 }, pending = [], calls = 0, confirm = false;
  const editor = { value: 'UPDATE t SET n = 1', selectionStart: 0, selectionEnd: 0 };
  const context = vm.createContext({
    curTab: () => current, runningTabs: new WeakSet(), runningTransactions: new Set(), editor,
    isPostgresTab: () => false, isMssqlTab: () => false, isMysqlTab: () => false, maskSql: (s) => s,
    findParams: () => confirm ? ['p'] : [], askParams: async () => null,
    setMsg() {}, renderChrome() {}, renderResults() {}, $: () => ({}),
    S: { open: new Set(['db']), tx: new Set() },
    guard: async (fn) => { try { return await fn(); } catch (_) {} },
    invoke: () => { calls++; return new Promise((resolve, reject) => pending.push({ resolve, reject })); },
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  const first = context.run('all');
  await context.run('all');
  assert.equal(calls, 1);
  const secondTab = { conn: 'db', outcomes: [], rtab: 0 };
  current = secondTab;
  const second = context.run('all');
  assert.equal(calls, 2);
  pending[0].resolve({ outcomes: [{ status: 'ok', result: { columns: [], rows: [] } }], in_transaction: false });
  pending[1].reject(new Error('test failure'));
  await Promise.all([first, second]);
  confirm = true;
  await context.run('all');
  assert.equal(calls, 2);
  confirm = false;
  const retry = context.run('all');
  assert.equal(calls, 3);
  pending[2].resolve({ outcomes: [{ status: 'ok', result: { columns: [], rows: [] } }], in_transaction: false });
  await retry;
});

test('複数SQLからSELECTのみを再実行し表示中の結果をExcelに渡す', async () => {
  const sql = 'UPDATE t SET n = n + 1;SELECT n FROM t;';
  const start = sql.indexOf('SELECT');
  let rightClick, menu;
  const editor = { value: sql, selectionStart: start, selectionEnd: sql.length, addEventListener: (_, handler) => { rightClick = handler; } };
  const tab = { conn: 'db', outcomes: [], rtab: 0 }, buttons = {}, calls = [];
  const context = vm.createContext({
    curTab: () => tab, editor, runningTabs: new WeakSet(), runningTransactions: new Set(),
    isPostgresTab: () => false, isMssqlTab: () => false, isMysqlTab: () => false,
    S: { tabs:[tab], open: new Set(['db']), tx: new Set(), conns:[{id:'db', name:'Access', kind:'odbc', database:'', odbc_conn_str:'Driver={x};DBQ={C:\\test;one.accdb};PWD=secret;'}] },
    setMsg() {}, renderChrome() {}, renderResults() {}, guard: async (fn) => fn(),
    showMenu: (_x, _y, items) => { menu = items; }, formatAction() {}, toggleLineComment() {}, toggleBlockComment() {}, cutSelectionSafely() {},
    $: (id) => buttons[id] ||= {}, pickSavePath: async () => 'result.xlsx',
    invoke: async (command, args) => {
      calls.push({ command, args });
      if (command === 'run_sql') return { outcomes: [{ status: 'ok', result: { columns: ['n'], rows: [[{ t: 'Int', v: 42 }]] } }], in_transaction: false };
    },
  });
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'), context);
  vm.runInContext(section('const numericWarningCache', 'function cell('), context);
  vm.runInContext(section('function odbcDatabaseName(', 'function exceedsExcelRowLimit('), context);
  vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'), context);
  vm.runInContext(section('function hasForeignResults(', 'function updateResultSafety('), context);
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  vm.runInContext(section('editor.addEventListener("contextmenu"', '$("#btnRun").onclick'), context);
  vm.runInContext(section('$("#btnExcel").onclick', 'async function exportAllTabResults('), context);
  rightClick({ preventDefault() {} });
  await menu[0].fn();
  assert.equal(calls[0].command, 'run_sql');
  assert.equal(calls[0].args.sql, 'SELECT n FROM t;');
  assert.equal(tab.outcomes[0].result.rows[0][0].v, 42);
  tab.conn = 'another';
  await buttons['#btnExcel'].onclick();
  assert.equal(calls.length, 1);
  tab.conn = 'db';
  await buttons['#btnExcel'].onclick();
  assert.equal(calls[1].command, 'export_xlsx');
  assert.equal(calls[1].args.sheets[0][1].rows[0][0].v, 42);
  assert.equal(calls[1].args.metadata[0].database, 'C:\\test;one.accdb');
  assert.doesNotMatch(JSON.stringify(calls[1].args.metadata), /secret/);
  assert.equal(calls[1].args.path, 'result.xlsx');
});

test('MySQLのコメント内の更新文を除いてSELECTを再実行する', async () => {
  const sql = 'UPDATE safesql_selected SET n=42;# :ignored; UPDATE safesql_selected SET n=99\nSELECT n FROM safesql_selected;';
  const start = sql.indexOf('SELECT n');
  const tab = { conn: 'db', outcomes: [], rtab: 0 }, calls = [];
  const context = vm.createContext({
    curTab: () => tab, editor: { value: sql, selectionStart: start, selectionEnd: start },
    runningTabs: new WeakSet(), runningTransactions: new Set(),
    isPostgresTab: () => false, isMssqlTab: () => false, isMysqlTab: () => true,
    S: { open: new Set(['db']), tx: new Set() },
    setMsg() {}, renderChrome() {}, renderResults() {}, guard: async (fn) => fn(),
    $: () => ({}),
    invoke: async (command, args) => { calls.push({ command, args }); return { outcomes: [], in_transaction: false }; },
  });
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'), context);
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('sel');
  assert.equal(calls.length, 1);
  assert.equal(calls[0].args.sql, '# :ignored; UPDATE safesql_selected SET n=99\nSELECT n FROM safesql_selected;');
  assert.equal(calls[0].args.params.length, 0);
});

test('接続待ち中や実行中に接続先が変わっても別DBで実行・結果を表示しない', async () => {
  const tab = { conn: 'first', outcomes: [], rtab: 0 };
  const editor = { value: 'UPDATE t SET n = 1', selectionStart: 0, selectionEnd: 0 };
  const opened = new Set();
  let resolveConnect, resolveSql, invocations = [];
  const context = vm.createContext({
    curTab: () => tab, runningTabs: new WeakSet(), runningTransactions: new Set(), editor,
    isPostgresTab: () => false, isMssqlTab: () => false, isMysqlTab: () => false, maskSql: (s) => s,
    findParams: () => [], setMsg() {}, renderChrome() {}, renderResults() {}, $: () => ({}),
    S: { open: opened, exp: new Set(), tx: new Set() }, pk: () => 'path', loadKids() {},
    connectConn: (id) => new Promise((resolve) => { resolveConnect = () => { opened.add(id); resolve(); }; }),
    guard: async (fn) => fn(),
    invoke: (cmd, args) => { invocations.push({ cmd, args }); return new Promise((resolve) => { resolveSql = resolve; }); },
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  const waiting = context.run('all');
  tab.conn = 'second';
  resolveConnect();
  await new Promise((resolve) => setImmediate(resolve));
  if (resolveSql) resolveSql([{ status: 'ok', result: { columns: [], rows: [], affected: 1 } }]);
  await waiting;
  assert.equal(invocations.length, 0);
  tab.conn = 'first';
  const executing = context.run('all');
  assert.equal(invocations[0].args.id, 'first');
  tab.conn = 'second';
  resolveSql({ outcomes: [{ status: 'ok', result: { columns: [], rows: [], affected: 1 } }], in_transaction: false });
  await executing;
  assert.equal(tab.outcomes.length, 0);
});

test('別タブのトランザクション操作中は同じ接続でSQLを実行しない', async () => {
  let current = { conn: 'db', outcomes: [] }, calls = 0;
  const runningTransactions = new Set(['db']);
  const context = vm.createContext({
    curTab: () => current, runningTabs: new WeakSet(), runningTransactions,
    editor: { value: 'SELECT 1', selectionStart: 0, selectionEnd: 0 },
    isPostgresTab: () => false, isMssqlTab: () => false, isMysqlTab: () => false, maskSql: (s) => s,
    findParams: () => [], setMsg() {}, renderChrome() {}, renderResults() {}, $: () => ({}),
    S: { open: new Set(['db', 'other']), tx: new Set() }, guard: (fn) => fn(),
    invoke: async () => { calls++; return { outcomes: [{ status: 'ok', result: { columns: [], rows: [] } }], in_transaction: false }; },
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.equal(calls, 0);
  current = { conn: 'other', outcomes: [] };
  await context.run('all');
  assert.equal(calls, 1);
  current = { conn: 'db', outcomes: [] };
  runningTransactions.delete('db');
  await context.run('all');
  assert.equal(calls, 2);
});

test('SQL実行結果のトランザクション状態を接続ごとに反映する', async () => {
  const tab = { conn: 'db', outcomes: [] };
  let inTransaction = true;
  const context = vm.createContext({
    curTab: () => tab, runningTabs: new WeakSet(), runningTransactions: new Set(),
    editor: { value: 'BEGIN TRANSACTION', selectionStart: 0, selectionEnd: 0 },
    isPostgresTab: () => false, isMssqlTab: () => true, isMysqlTab: () => false, maskSql: (s) => s, findParams: () => [],
    setMsg() {}, renderChrome() {}, renderResults() {}, $: () => ({}),
    S: { open: new Set(['db']), tx: new Set() }, guard: (fn) => fn(),
    invoke: async () => ({ outcomes: [{ status: 'ok', result: { columns: [], rows: [] } }], in_transaction: inTransaction }),
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.equal(context.S.tx.has('db'), true);
  inTransaction = false;
  await context.run('all');
  assert.equal(context.S.tx.has('db'), false);
});

test('状態照会に失敗したSQLの警告を選択し後続中止を通知する', async () => {
  const tab = { conn: 'db', outcomes: [], rtab: 0 };
  let message = '', isError = false;
  const context = vm.createContext({
    curTab: () => tab, runningTabs: new WeakSet(), runningTransactions: new Set(),
    editor: { value: 'SELECT 1; SELECT 2; SELECT 3', selectionStart: 0, selectionEnd: 0 },
    isPostgresTab: () => false, isMssqlTab: () => true, isMysqlTab: () => false, maskSql: (s) => s, findParams: () => [],
    setMsg: (text, error) => { message = text; isError = !!error; }, renderChrome() {}, renderResults() {}, $: () => ({}),
    S: { open: new Set(['db']), tx: new Set() }, guard: (fn) => fn(),
    invoke: async () => ({ outcomes: [{ status: 'ok', result: {columns:[]} }, { status: 'ok', result: { columns:[], warnings: ['状態不明'] } }], in_transaction: true, transaction_state_uncertain: true }),
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.equal(tab.logActive, true);
  assert.equal(context.S.tx.has('db'), true);
  assert.match(message, /後続のSQL/);
  assert.equal(isError, true);
});

test('PostgreSQL停止後の状態不明では再接続を案内する', async () => {
  const tab = { conn: 'db', outcomes: [] }, messages = [];
  const context = vm.createContext({
    curTab: () => tab, runningTabs: new WeakSet(), runningTransactions: new Set(),
    editor: { value: 'SELECT pg_sleep(30)', selectionStart: 0, selectionEnd: 0 },
    isPostgresTab: () => true, isMssqlTab: () => false, isMysqlTab: () => false, maskSql: s => s, findParams: () => [],
    setMsg: text => messages.push(text), renderChrome() {}, renderResults() {}, $: () => ({}),
    S: { open: new Set(['db']), tx: new Set(), txUncertain: new Set() }, guard: fn => fn(),
    invoke: async () => ({ outcomes: [{status:'err', message:'cancelled'}], in_transaction:true, transaction_state_uncertain:true, cancel_requested:true }),
  });
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'), context);
  await context.run('all');
  assert.match(messages.at(-1), /切断して再接続/);
  assert.equal(context.S.txUncertain.has('db'), true);
});

test('実行中のタブは閉じず別タブは閉じられる', () => {
  const running = { sql: 'UPDATE t SET n=1', outcomes: [] };
  const other = { sql: 'SELECT 1', outcomes: [] };
  const runningTabs = new WeakSet([running]);
  const messages = [];
  const context = vm.createContext({
    S: { tabs: [running, other], cur: 0 }, runningTabs, savingTabs: new WeakSet(),
    setMsg: (message) => messages.push(message), saveEditor() {}, loadEditor() {}, renderChrome() {}, renderResults() {},
  });
  vm.runInContext(section('function closeTab(i)', '\nfunction renderChrome'), context);
  context.closeTab(0);
  assert.equal(context.S.tabs.length, 2);
  assert.equal(context.S.tabs[0], running);
  assert.equal(messages.length, 1);
  context.closeTab(1);
  assert.equal(context.S.tabs.length, 1);
  context.closeTab(0);
  assert.equal(running.sql, 'UPDATE t SET n=1');
});

test('実行中の接続は切断・削除しない', async () => {
  const tab = { conn: 'db' }, runningTabs = new WeakSet([tab]);
  let invoked = 0;
  const context = vm.createContext({
    S: { tabs: [tab], tx: new Set(), open: new Set(['db']) }, runningTabs,
    setMsg() {}, confirm: () => true, invoke: async () => { invoked++; },
  });
  vm.runInContext(section('async function disconnectConn(cid)', '\nfunction leafMatch'), context);
  vm.runInContext(section('async function delConn(c)', '\n$("#btnNewConn")'), context);
  await context.disconnectConn('db');
  await context.delConn({ id: 'db', name: 'test' });
  assert.equal(invoked, 0);
  assert.equal(context.S.open.has('db'), true);
});

test('開いた接続先メニューもSQL実行中やタブ終了後は変更できない', async () => {
  const tab = { conn: 'first' }, runningTabs = new WeakSet();
  const chip = {}, connections = [{ id: 'second', name: 'second', kind: 'sqlite' }];
  let items, connected = 0;
  const context = vm.createContext({
    S: { tabs: [tab], conns: connections, open: new Set(), exp: new Set() }, runningTabs,
    curTab: () => tab, $: () => chip, KIND_LABEL: { sqlite: 'SQLite' },
    showMenu: (x, y, menu) => { items = menu; }, renderChrome() {},
    connectConn: async () => { connected++; }, pk: () => 'path', loadKids: async () => {},
  });
  vm.runInContext(section('$("#connChip").onclick =', '\n// ---------------- SQL解析'), context);
  chip.onclick({ currentTarget: { getBoundingClientRect: () => ({ left: 0, bottom: 0 }) } });
  runningTabs.add(tab);
  await items[1].fn();
  assert.equal(tab.conn, 'first');
  runningTabs.delete(tab);
  context.S.tabs.length = 0;
  await items[1].fn();
  assert.equal(tab.conn, 'first');
  context.S.tabs.push(tab);
  await items[1].fn();
  assert.equal(tab.conn, 'second');
  assert.equal(connected, 1);
});

test('ファイルの変更表示はSQLと改行形式の変化を検出する', () => {
  const tab = { title: 'test.sql', sql: 'before', savedText: 'before', encoding: 'utf8', bom: false, eol: 'lf', file: { encoding: 'utf8', bom: false, eol: 'lf' } };
  const context = vm.createContext({ curTab: () => tab, editor: { value: 'changed' }, runningTabs: new WeakSet(), S: { tabs: [tab] }, setMsg() {} });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  assert.equal(context.isTabDirty(tab), true); context.editor.value = 'before'; assert.equal(context.isTabDirty(tab), false);
  tab.eol = 'cr_lf'; assert.equal(context.isTabDirty(tab), true);
});

test('外部変更をキャンセルするとファイルに再書き込みしない', async () => {
  const tab = { title: 'test.sql', sql: 'changed', savedText: 'before', encoding: 'utf8', bom: false, eol: 'lf', file: { id: 7, path: 'test.sql', mtime_ms: 10, revision: '1', encoding: 'utf8', bom: false, eol: 'lf', readonly: false } };
  const calls = [];
  const context = vm.createContext({
    curTab: () => tab, editor: { value: 'changed' }, T: {}, S: { tabs: [tab] }, savingTabs: new WeakSet(), savingPaths: new Set(),
    invoke: async (cmd, args) => { calls.push({ cmd, args }); throw { code: 'changed', message: 'changed' }; },
    renderChrome() {}, setMsg() {}, saveEditor() {},
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  context.fileChoice = async () => null;
  assert.equal(await context.saveTabFile(tab), false);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].args.expected.mtime_ms, 10);
  assert.equal(calls[0].args.expected.revision, '1');
  assert.equal(tab.savedText, 'before');
});

test('連続保存では直前に返された保存基準を使う', async () => {
  const tab = { title: 'test.sql', sql: 'first', savedText: '', encoding: 'utf8', bom: false, eol: 'lf', file: { id: 7, path: 'test.sql', mtime_ms: 10, revision: 'read-1', encoding: 'utf8', bom: false, eol: 'lf' } };
  const editor = { value: 'first' }, calls = [];
  const context = vm.createContext({
    curTab: () => tab, editor, T: {}, S: { tabs: [tab] }, savingTabs: new WeakSet(), savingPaths: new Set(),
    invoke: async (_cmd, args) => { calls.push(args); return { mtime_ms: 10 + calls.length, revision: `save-${calls.length}`, history_warning: false }; },
    renderChrome() {}, setMsg() {}, saveEditor() { tab.sql = editor.value; },
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  assert.equal(await context.saveTabFile(tab), true);
  editor.value = 'second';
  assert.equal(await context.saveTabFile(tab), true);
  assert.equal(calls[0].expected.revision, 'read-1');
  assert.equal(calls[1].expected.revision, 'save-1');
  assert.equal(calls[1].expected.mtime_ms, 11);
  assert.equal(tab.file.revision, 'save-2');
});

test('保存中の同じタブから二重保存やタブ終了をしない', async () => {
  const tab = { title: 'test.sql', sql: 'changed', savedText: 'before', encoding: 'utf8', bom: false, eol: 'lf', file: { id: 7, path: 'test.sql', mtime_ms: 10, encoding: 'utf8', bom: false, eol: 'lf' } };
  let resolveWrite, calls = 0, closed = 0;
  const context = vm.createContext({
    curTab: () => tab, editor: { value: 'changed' }, T: {}, S: { tabs: [tab] }, runningTabs: new WeakSet(), savingTabs: new WeakSet(), savingPaths: new Set(),
    invoke: () => { calls++; return new Promise((resolve) => { resolveWrite = resolve; }); },
    renderChrome() {}, setMsg() {}, saveEditor() {}, closeTab() { closed++; },
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  context.fileChoice = async () => null;
  const first = context.saveTabFile(tab);
  const second = context.saveTabFile(tab);
  await context.requestCloseTab(0);
  assert.equal(calls, 1);
  assert.equal(await second, false);
  assert.equal(closed, 0);
  resolveWrite({ mtime_ms: 11, history_warning: false });
  assert.equal(await first, true);
});

test('保存先選択中の最新内容を保存し、書き込み中の変更は未保存にする', async () => {
  const tab = { title: 'new', sql: 'before', savedText: 'before', encoding: 'utf8', bom: false, eol: 'lf' };
  const editor = { value: 'before' }, calls = [];
  let choose, finish;
  const context = vm.createContext({
    curTab: () => tab, editor, T: {}, S: { tabs: [tab] }, savingTabs: new WeakSet(), savingPaths: new Set(),
    saveEditor: () => { tab.sql = editor.value; }, renderChrome() {}, setMsg() {},
    invoke: (cmd, args) => { calls.push({ cmd, args }); return new Promise((resolve) => { if (cmd === 'choose_text_save_path') choose = resolve; else finish = resolve; }); },
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  const pending = context.saveTabFile(tab);
  editor.value = 'during dialog';
  choose({ id: 1, path: 'test.sql' });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(calls[1].args.text, 'during dialog');
  editor.value = 'during write';
  finish({ mtime_ms: 20, history_warning: false });
  assert.equal(await pending, true);
  assert.equal(tab.savedText, 'during dialog');
  assert.equal(context.isTabDirty(tab), true);
});

test('別タブで同一ファイルへ同時に保存しない', async () => {
  const first = { title: 'a', sql: 'first', encoding: 'utf8', bom: false, eol: 'lf' };
  const second = { title: 'b', sql: 'second', encoding: 'utf8', bom: false, eol: 'lf' };
  let resolveWrite, writes = 0;
  const context = vm.createContext({
    curTab: () => first, editor: { value: 'first' }, T: {}, S: { tabs: [first, second] }, savingTabs: new WeakSet(), savingPaths: new Set(),
    invoke: (cmd) => cmd === 'choose_text_save_path' ? Promise.resolve({ id: 8, path: 'test.sql' }) : (writes++, new Promise((resolve) => { resolveWrite = resolve; })),
    renderChrome() {}, setMsg() {}, saveEditor() {},
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  const pending = context.saveTabFile(first);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(await context.saveTabFile(second), false);
  assert.equal(writes, 1);
  resolveWrite({ mtime_ms: 42, history_warning: false });
  assert.equal(await pending, true);
});

test('保存中はウィンドウの終了を保留する', () => {
  const tab = {}, savingTabs = new WeakSet([tab]);
  let callback, prevented = false, message = '';
  const appWindow = { onCloseRequested(fn) { callback = fn; return Promise.resolve(); } };
  const elements = { '#closeDlg': { open: false }, '#closeCancel': {}, '#closeConfirm': {} };
  const context = vm.createContext({ T: { window: { getCurrentWindow: () => appWindow } }, S: { tx: new Set(), tabs: [tab] }, runningTabs: new WeakSet(), savingTabs, isTabDirty: () => true, $: (id) => elements[id], setMsg: (m) => { message = m; } });
  vm.runInContext(section('if (T?.window?.getCurrentWindow)', '\nS.tabs.push('), context);
  callback({ preventDefault() { prevented = true; } });
  assert.equal(prevented, true);
  assert.match(message, /保存中/);
});

test('同じテーブルを再度開くと編集内容を維持し、別接続や別スキーマとは区別する', async () => {
  const state = { tabs: [], cur: 0 };
  let executions = 0;
  const context = vm.createContext({
    S: state, document: { querySelector: () => null },
    pk: (cid, path) => JSON.stringify([cid, path]),
    conn: () => ({ kind: 'postgres' }), qualified: (_cid, path) => path.join('.'),
    newTab: (title, sql, conn) => { state.tabs.push({ title, sql, conn }); state.cur = state.tabs.length - 1; },
    curTab: () => state.tabs[state.cur],
    selectTab: (i) => { state.cur = i; },
    run: async () => { executions++; },
  });
  vm.runInContext(section('async function openSelect(', 'async function ddlText('), context);
  const path = ['schema:public', 'table:test_state'];
  await context.openSelect('one', path);
  state.tabs[0].sql = 'SELECT 42;';
  await context.openSelect('two', path);
  await context.openSelect('one', ['schema:other', 'table:test_state']);
  await context.openSelect('one', path);
  assert.equal(state.tabs.length, 3);
  assert.equal(state.cur, 0);
  assert.equal(state.tabs[0].sql, 'SELECT 42;');
  assert.equal(executions, 3);
});

test('複数DBの名前挿入は接続名とDB別のスキーマ・DB名を生成する', () => {
  const configs={pg:{kind:'postgres',name:'PG接続'},my:{kind:'mysql',name:'My接続'},ms:{kind:'mssql',name:'MS接続'},access:{kind:'odbc',name:'Access接続',odbc_conn_str:'Driver={Microsoft Access Driver (*.mdb, *.accdb)};'}};
  const context=vm.createContext({conn:id=>configs[id]});
  vm.runInContext(section('function quoteIdent(', '\nasync function openSelect('),context);
  assert.equal(context.qualified('pg',['db:sales','schema:public','table:orders'],true),'"PG接続"."public"."orders"');
  assert.equal(context.qualified('my',['db:sales','table:orders'],true),'"My接続"."sales"."orders"');
  assert.equal(context.qualified('ms',['db:sales','schema:dbo','table:orders'],true),'"MS接続"."sales"."dbo"."orders"');
  assert.equal(context.qualified('access',['db:Access接続','table:Customers'],true),'"Access接続"."Customers"');
  assert.equal(context.qualified('pg',['db:sales','schema:public','table:orders']),'"public"."orders"');
});

test('テーブルプレビューは接続先のSQLを使い、開いているタブを再利用する', async () => {
  const S={tabs:[],cur:0};let runs=0;
  const context=vm.createContext({S,document:{querySelector:()=>null},pk:(id,path)=>JSON.stringify([id,path]),conn:()=>({kind:'mssql'}),
    qualified:(_id,_path,federated)=>federated?'"MS"."sales"."dbo"."t"':'[sales].[dbo].[t]',
    newTab:(title,sql,conn)=>{S.tabs.push({title,sql,conn});S.cur=S.tabs.length-1;},curTab:()=>S.tabs[S.cur],selectTab:i=>S.cur=i,run:async()=>runs++});
  vm.runInContext(section('async function openSelect(', 'async function ddlText('),context);
  const path=['db:sales','schema:dbo','table:t'];
  await context.openSelect('ms',path);assert.match(S.tabs[0].sql,/TOP 100/);S.tabs[0].sql='SELECT 42;';
  await context.openSelect('ms',path);assert.equal(S.tabs.length,1);assert.equal(S.cur,0);assert.equal(S.tabs[0].sql,'SELECT 42;');assert.equal(runs,1);
});

test('読み取り専用ファイルもエディターで編集できる', () => {
  const editor = { readOnly: true };
  const context = vm.createContext({ editor });
  vm.runInContext(section('function syncEditorReadOnly(', 'function loadEditor('), context);
  context.syncEditorReadOnly({ file: { readonly: true } });
  assert.equal(editor.readOnly, false);
});

test('SQLiteとAccessのファイル選択はそれぞれの入力欄を更新し、キャンセル時は値を維持する', async () => {
  const elements = { '#chooseSqliteFile': {}, '#chooseAccessFile': {}, '#chooseOracleFile': {}, '#connTestResult': {} };
  const form = { database_file: { value: 'old.db' }, access_file: { value: 'old.accdb' } };
  const responses = ['chosen.sqlite3', 'chosen.accdb', null];
  const kinds = [];
  const context = vm.createContext({
    T: {}, form, dlg: { open: true }, connDialogEpoch: 1, connFormRevision: 0,
    $: (id) => elements[id], guard: (fn) => fn(),
    invoke: async (_command, { kind }) => { kinds.push(kind); return responses.shift(); },
  });
  vm.runInContext(section('async function chooseConnectionFile(', 'function openDialog('), context);
  await elements['#chooseSqliteFile'].onclick();
  await elements['#chooseAccessFile'].onclick();
  await elements['#chooseSqliteFile'].onclick();
  assert.deepEqual(kinds, ['sqlite', 'access', 'sqlite']);
  assert.equal(form.database_file.value, 'chosen.sqlite3');
  assert.equal(form.access_file.value, 'chosen.accdb');
});

test('同じファイルを同時に開いてもタブは重複せずSQLを実行しない', async () => {
  const selected = { id: 1, path: 'C:\\data\\same.sql' }, pending = [], calls = [];
  const state = { tabs: [], activeConn: null, cur: 0 };
  const context = vm.createContext({
    S: state, savingPaths: new Set(), curTab: () => state.tabs[state.cur], editor: { value: '' },
    invoke: (cmd) => { calls.push(cmd); return new Promise((resolve) => pending.push(resolve)); },
    newTab: (title, sql) => { state.tabs.push({ title, sql }); state.cur = state.tabs.length - 1; },
    selectTab: (i) => { state.cur = i; }, loadEditor() {}, renderChrome() {}, setMsg() {},
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  const first = context.openSelectedFiles([selected]);
  const second = context.openSelectedFiles([selected]);
  const loaded = { text: 'SELECT 1;', encoding: 'utf8', bom: false, eol: 'lf', mtime_ms: 1, readonly: false };
  assert.equal(pending.length, 1);
  pending[0](loaded);
  await Promise.all([first, second]);
  assert.equal(state.tabs.length, 1);
  assert.deepEqual(calls, ['read_text_file']);
});

test('同じファイルの読み込み失敗後は待機中の操作で再試行できる', async () => {
  const selected = { id: 1, path: 'same.sql' }, pending = [];
  const state = { tabs: [], activeConn: null, cur: 0 };
  const context = vm.createContext({
    S: state, savingPaths: new Set(), curTab: () => state.tabs[state.cur], editor: { value: '' },
    invoke: () => new Promise((resolve, reject) => pending.push({ resolve, reject })),
    newTab: (title, sql) => { state.tabs.push({ title, sql }); state.cur = state.tabs.length - 1; },
    selectTab: (i) => { state.cur = i; }, loadEditor() {}, renderChrome() {}, setMsg() {},
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  const first = context.openSelectedFiles([selected]);
  const second = context.openSelectedFiles([selected]);
  pending[0].reject({ code: 'io', message: '読み込み失敗' });
  await first;
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(pending.length, 2);
  pending[1].resolve({ text: 'SELECT 1;', encoding: 'utf8', bom: false, eol: 'lf', mtime_ms: 1, readonly: false });
  await second;
  assert.equal(state.tabs.length, 1);
});

test('別々のファイルは読み込み完了を待たずに並行して開ける', async () => {
  const state = { tabs: [], activeConn: null, cur: 0 }, pending = new Map();
  const context = vm.createContext({
    S: state, savingPaths: new Set(), curTab: () => state.tabs[state.cur], editor: { value: '' },
    invoke: (_cmd, args) => new Promise((resolve) => pending.set(args.id, resolve)),
    newTab: (title, sql) => { state.tabs.push({ title, sql }); state.cur = state.tabs.length - 1; },
    selectTab: (i) => { state.cur = i; }, loadEditor() {}, renderChrome() {}, setMsg() {},
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  const first = context.openSelectedFiles([{ id: 1, path: 'first.sql' }]);
  const second = context.openSelectedFiles([{ id: 2, path: 'second.sql' }]);
  assert.deepEqual([...pending.keys()], [1, 2]);
  const loaded = { text: 'SELECT 1;', encoding: 'utf8', bom: false, eol: 'lf', mtime_ms: 1, readonly: false };
  pending.get(2)(loaded);
  await second;
  assert.equal(state.tabs[0].file.id, 2);
  pending.get(1)(loaded);
  await first;
  assert.equal(state.tabs.length, 2);
  assert.equal(state.tabs[1].file.id, 1);
});

test('読み込み中のファイルには別タブから保存しない', async () => {
  const selected = { id: 8, path: 'same.sql' }, tab = { sql: 'edited', encoding: 'utf8', eol: 'lf' };
  const state = { tabs: [tab], activeConn: null, cur: 0 }, calls = [];
  let finishRead;
  const context = vm.createContext({
    T: {}, S: state, savingTabs: new WeakSet(), savingPaths: new Set(), curTab: () => state.tabs[state.cur], editor: { value: 'edited' },
    invoke: (cmd) => { calls.push(cmd); if (cmd === 'read_text_file') return new Promise((resolve) => { finishRead = resolve; }); return Promise.resolve(selected); },
    newTab: (title, sql) => { state.tabs.push({ title, sql }); state.cur = state.tabs.length - 1; },
    selectTab: (i) => { state.cur = i; }, saveEditor() {}, loadEditor() {}, renderChrome() {}, setMsg() {},
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  const opening = context.openSelectedFiles([selected]);
  assert.equal(await context.saveTabFile(tab, true), false);
  assert.deepEqual(calls, ['read_text_file', 'choose_text_save_path']);
  finishRead({ text: 'SELECT 1;', encoding: 'utf8', bom: false, eol: 'lf', mtime_ms: 1, readonly: false });
  await opening;
});

test('複数ファイルを開く途中の履歴保存失敗も通知する', async () => {
  const state = { tabs: [], activeConn: null, cur: 0 }, messages = [];
  const context = vm.createContext({
    S: state, savingPaths: new Set(), curTab: () => state.tabs[state.cur], editor: { value: '' },
    invoke: async (_cmd, args) => ({ text: 'select 1', encoding: 'utf8', bom: false, eol: 'lf', mtime_ms: 1, readonly: false, history_warning: args.id === 1 }),
    newTab: (title, sql) => { state.tabs.push({ title, sql }); state.cur = state.tabs.length - 1; },
    selectTab: (i) => { state.cur = i; }, loadEditor() {}, renderChrome() {}, setMsg: (text, error) => messages.push({ text, error }),
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  await context.openSelectedFiles([{ id: 1, path: 'a.sql' }, { id: 2, path: 'b.sql' }]);
  assert.equal(state.tabs.length, 2);
  assert.match(messages.at(-1).text, /履歴を保存できません/);
  assert.equal(messages.at(-1).error, true);
});

test('作業状態の保存中は編集操作を防ぎ、完了後は入力できる', async () => {
  const editor = { value: 'select 1', selectionStart: 0, selectionEnd: 6, readOnly: true };
  const messages = [];
  const context = vm.createContext({ editor, setMsg: (message) => messages.push(message) });
  vm.runInContext(section('function syncEditorReadOnly(', '\nfunction loadEditor('), context);
  vm.runInContext(section('function replaceRange(', '\nconst sug = '), context);
  await context.formatAction();
  context.toggleLineComment();
  context.toggleBlockComment();
  context.insertAtCursor('changed');
  context.replaceRange(0, 6, 'changed');
  assert.equal(editor.readOnly, true);
  assert.equal(editor.value, 'select 1');
  assert.equal(messages.length, 5);
  context.syncEditorReadOnly({ file: { readonly: false } });
  assert.equal(editor.readOnly, false);
});

test('読み取り専用ファイルは別名保存へ誘導する', async () => {
  const tab = { title: 'readonly.sql', sql: 'changed', encoding: 'utf8', bom: false, eol: 'lf', file: { id: 1, path: 'readonly.sql', mtime_ms: 1, readonly: true } };
  const calls = [];
  const context = vm.createContext({
    curTab: () => tab, editor: { value: tab.sql }, T: {}, S: { tabs: [tab] }, savingTabs: new WeakSet(), savingPaths: new Set(),
    invoke: async (cmd, args) => { calls.push({ cmd, args }); return cmd === 'choose_text_save_path' ? { id: 2, path: 'copy.sql' } : { mtime_ms: 42, history_warning: false }; },
    renderChrome() {}, setMsg() {}, saveEditor() {},
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  assert.equal(await context.saveTabFile(tab), true);
  assert.deepEqual(calls.map((call) => call.cmd), ['choose_text_save_path', 'write_text_file']);
  assert.equal(calls[1].args.id, 2);
  assert.equal(tab.file.path, 'copy.sql');
});

test('encoding save failure uses each UI language without changing the file state', async () => {
  const i18n=require('../i18n.js');
  const tab={title:'input.sql',sql:'SELECT 😀',savedText:'old',encoding:'shift_jis',bom:false,eol:'lf',file:{id:1,path:'input.sql',mtime_ms:10}};
  const messages=[];
  const context=vm.createContext({VeqSqlI18n:i18n,curTab:()=>tab,editor:{value:tab.sql},T:{},S:{tabs:[tab]},savingTabs:new WeakSet(),savingPaths:new Set(),
    invoke:async()=>{throw {code:'unmappable',message:'1行8列の文字を指定の文字コードで保存できません'};},
    renderChrome(){},saveEditor(){},setMsg:message=>messages.push(message)});
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('),context);
  try {
    for(const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(lang);
      assert.equal(await context.saveTabFile(tab),false,lang);
      assert.equal(messages.at(-1),i18n.translate('file_unmappable_position',{line:'1',column:'8'}),lang);
      assert.equal(tab.savedText,'old',lang);
      assert.equal(tab.file.mtime_ms,10,lang);
    }
  } finally {i18n.setLanguage('ja');}
});

test('外部変更を上書きすると明示した場合だけ確認条件を外して再保存する', async () => {
  const tab = { title: 'test.sql', sql: 'local', encoding: 'utf8', bom: false, eol: 'lf', file: { id: 1, path: 'test.sql', mtime_ms: 10 } };
  const calls = [];
  const context = vm.createContext({
    curTab: () => tab, editor: { value: tab.sql }, T: {}, S: { tabs: [tab] }, savingTabs: new WeakSet(), savingPaths: new Set(),
    invoke: async (_cmd, args) => { calls.push(args); if (calls.length === 1) throw { code: 'changed' }; return { mtime_ms: 20, history_warning: false }; },
    renderChrome() {}, setMsg() {}, saveEditor() {},
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  context.fileChoice = async () => 'overwrite';
  assert.equal(await context.saveTabFile(tab), true);
  assert.deepEqual(calls.map((args) => args.expected?.mtime_ms ?? null), [10, null]);
  assert.equal(tab.file.mtime_ms, 20);
});

test('履歴保存に失敗してもSQLファイルの保存は成功として通知する', async () => {
  const tab = { title: 'test.sql', sql: 'local', encoding: 'utf8', bom: false, eol: 'lf', file: { id: 1, path: 'test.sql', mtime_ms: 10 } };
  let message, error;
  const context = vm.createContext({
    curTab: () => tab, editor: { value: tab.sql }, T: {}, S: { tabs: [tab] }, savingTabs: new WeakSet(), savingPaths: new Set(),
    invoke: async () => ({ mtime_ms: 20, history_warning: true }), renderChrome() {}, saveEditor() {},
    setMsg: (text, isError) => { message = text; error = isError; },
  });
  vm.runInContext(section('function isTabDirty(', '\nfunction newTab('), context);
  assert.equal(await context.saveTabFile(tab), true);
  assert.equal(tab.file.mtime_ms, 20);
  assert.equal(tab.savedText, 'local');
  assert.match(message, /保存しました.*履歴を保存できません/);
  assert.equal(error, true);
});

test('a disconnected database is selected on single click and connected on double click or via its menu', async () => {
  const events = {};
  const node = {
    dataset: { c: 'db', p: '[]', k: 'conn' },
    classList: { add() {} },
    querySelector: () => null,
  };
  const tree = {
    addEventListener: (type, listener) => { events[type] = listener; },
    querySelector: () => node,
  };
  node.classList.remove = () => {};
  const open = new Set();
  const connect = [];
  const tab = { conn: 'db' };
  let menu;
  const context = vm.createContext({
    S: { open, busy: new Set(), exp: new Set() },
    SAVED_RESULTS_ID: 'internal',
    $: selector => selector === '#tree' ? tree : {},
    curTab: () => tab,
    pk: (id, path) => JSON.stringify([id, path]),
    renderTree() {},
    connectConn: async id => { if (!open.has(id)) connect.push(id); open.add(id); },
    loadKids: async () => [],
    guard: task => task(),
    conn: () => ({ name: 'Database' }),
    showMenu: (_x, _y, items) => { menu = items; },
  });
  vm.runInContext(section('async function toggleNode(', 'function quoteIdent('), context);
  const menuStart = source.indexOf('for (const treeRoot of [$("#tree"), $("#macroLogTree")].filter(root => typeof root?.addEventListener === "function")) treeRoot.addEventListener("contextmenu"');
  vm.runInContext(source.slice(menuStart, source.indexOf('async function clip(', menuStart)), context);
  const target = { closest: selector => selector === '.node' ? node : null };
  await events.click({ target, detail: 1 });
  assert.equal(context.S.activeConn, 'db');
  assert.deepEqual(connect, []);
  await events.click({ target, detail: 2 });
  assert.deepEqual(connect, ['db']);
  open.clear();
  context.S.exp.clear();
  events.contextmenu({ target, preventDefault() {} });
  assert.equal(menu[0].menuKey, 'connect');
  await menu[0].fn();
  assert.deepEqual(connect, ['db', 'db']);
});

test('SQL declarations bind SELECT and UPDATE, while only undeclared parameters open the dialog', async () => {
  const script = '-- @param id = 9007199254740993\n-- @param value = "更新済"\n-- 明細\nSELECT id FROM t WHERE id = :id;\nUPDATE t SET label = :value WHERE id = :id;';
  const calls = [], prompts = [], messages = [], history = [], tab = {conn:'db',outcomes:[]};
  const editor = {value:script,selectionStart:0,selectionEnd:0};
  const context = vm.createContext({
    $, editor, curTab:() => tab, S:{tabs:[tab],open:new Set(['db']),tx:new Set(), conns:[{id:'db',name:'History DB'}]},
    VeqSqlQueryHistory:{ record:entry=>history.push(entry) },
    runningTabs:new WeakSet(),runningTransactions:new Set(),
    isPostgresTab:()=>false,isMssqlTab:()=>false,isMysqlTab:()=>false,
    guard:fn=>fn(), renderChrome(){}, renderResults(){}, setMsg:msg=>messages.push(msg),
    askParams:async (_tab, names) => { prompts.push([...names]); return [{name:'missing',type:'int',value:'5'}]; },
    invoke:async (cmd,args) => { calls.push({cmd,args}); return {outcomes:[], in_transaction:true}; },
  });
  function $() { return {}; }
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'),context);
  vm.runInContext(section('async function run(mode)', '\nfunction fmtNum'),context);
  await context.run('all');
  assert.equal(calls.length, 1);
  assert.deepEqual(prompts, []);
  assert.equal(calls[0].cmd, 'run_sql');
  assert.deepEqual(JSON.parse(JSON.stringify(calls[0].args.params)), [
    {name:'id',type:'int',value:'9007199254740993'}, {name:'value',type:'text',value:'更新済'},
  ]);
  assert.match(calls[0].args.sql, /SELECT[\s\S]+UPDATE/);
  assert.doesNotMatch(calls[0].args.sql, /@param|9007199254740993|更新済/);
  editor.value = script + '\nSELECT :missing;';
  editor.selectionStart = editor.value.indexOf('UPDATE');
  editor.selectionEnd = editor.value.length;
  await context.run('sel');
  assert.deepEqual(prompts, [['missing']]);
  assert.deepEqual(Array.from(calls[1].args.params, p => p.name), ['value','id','missing']);
  assert.deepEqual(history.map(({connectionId, connection, kind}) => [connectionId, connection, kind]), [
    ['db', 'History DB', 'all'], ['db', 'History DB', 'selection'],
  ]);
  assert.equal(history[0].sql, calls[0].args.sql);
  assert.equal(history[1].sql, calls[1].args.sql);
  for (const entry of history) {
    assert.equal(Object.hasOwn(entry, 'params'), false);
    assert.doesNotMatch(entry.sql, /@param|9007199254740993|更新済|SELECT 5/);
  }
  editor.value = '-- @param id = 1\n-- @param id = 2\nSELECT :id;';
  await context.run('all');
  assert.equal(calls.length,2);
  assert.equal(history.length,2);
  assert.match(messages.at(-1), /宣言が正しくありません/);
});

test('directive-like text inside a quoted literal or nested comment does not bind anything', () => {
  const context=vm.createContext({});
  vm.runInContext(section('const maskSql = ', '// ---------------- パラメータ入力'),context);
  for (const input of [
    "SELECT 'before\n-- @param value = 1\nafter' AS name, :value;",
    "/* outer /* inner */\n-- @param value = 1\n */ SELECT :value;",
    "SELECT $$before\n-- @param value = 1\nafter$$, :value;",
  ]) {
    const binding = context.inlineParameters(input,input,0,true,false,false);
    assert.equal(binding.values.size,0);
    assert.equal(binding.sql,input);
  }
});

test('複数結果のExcel出力はシート形式を選べキャンセルできる', async () => {
  for (const choice of ['combined', 'separate', null]) {
    const buttons = {}, calls = [];
    const result = value => ({columns:['x'], rows:[[{t:'Int',v:value}]], warnings:[]});
    const tab = {rtab:0, outcomes:[{status:'ok',result:result(1)},{status:'ok',result:result(2)}]};
    const context = vm.createContext({$:id=>buttons[id] ||= {}, curTab:()=>tab, S:{tabs:[tab]},
      guard:fn=>fn(), fileChoice:async()=>choice, pickSavePath:async()=> 'test.xlsx',
      connectionMetadata:()=>({}), invoke:async(command,args)=>calls.push({command,args}), setMsg() {}});
    vm.runInContext(section('const numericWarningCache', 'function cell('), context);
    vm.runInContext(section('function exceedsExcelRowLimit', '$("#btnExcel").onclick'), context);
    vm.runInContext(section('$("#btnExcel").onclick', 'async function exportAllTabResults('), context);
    await buttons['#btnExcel'].onclick();
    assert.equal(calls.length, choice === null ? 0 : 1);
    if (choice !== null) { assert.equal(calls[0].args.sheets.length, 2); assert.equal(calls[0].args.separateSheets, choice === 'separate'); }
  }
});
test('single Excel action offers and exports all query tabs without the removed toolbar button',async()=>{
  const button={},calls=[],choices=[],result=n=>({columns:['id'],rows:[[{t:'Int',v:n}]],warnings:[]});
  const a={conn:'a',rtab:0,outcomes:[{status:'ok',connectionId:'a',result:result(1)}]};
  const b={conn:'b',rtab:0,outcomes:[{status:'ok',connectionId:'b',result:result(2)}]};
  const context=vm.createContext({$:()=>button,S:{tabs:[a,b]},curTab:()=>a,guard:fn=>fn(),
    fileChoice:async(_title,_message,options)=>{choices.push(options.map(x=>x[0]));return choices.length===1?'all':'separate';},
    pickSavePath:async()=> 'result.xlsx',connectionMetadata:()=>({}),numericWarnings:async()=>[],
    invoke:async(command,args)=>calls.push({command,args}),setMsg(){}});
  vm.runInContext(section('function exceedsExcelRowLimit','$("#btnExcel").onclick'),context);
  vm.runInContext(section('$("#btnExcel").onclick','\nasync function copyResult('),context);
  await button.onclick();assert.deepEqual(Array.from(choices[0]),['current','all',null]);
  assert.equal(calls.length,1);assert.equal(calls[0].command,'export_xlsx');
  assert.equal(calls[0].args.sheets.length,2);assert.equal(calls[0].args.sheets[0][1].rows[0][0].v,1);assert.equal(calls[0].args.sheets[1][1].rows[0][0].v,2);
  const html=fs.readFileSync(path.join(__dirname,'..','index.html'),'utf8');assert.doesNotMatch(html,/id="btnExcelAll"/);
});
test('scope selection rejects stale all-tab results but allows the current tab when another is busy',async()=>{
  const button={},calls=[],messages=[],running=new WeakMap(),result=n=>({columns:['id'],rows:[[{t:'Int',v:n}]],warnings:[]});
  const a={conn:'a',rtab:0,outcomes:[{status:'ok',connectionId:'a',result:result(1)}]},b={conn:'b',rtab:0,outcomes:[{status:'ok',connectionId:'b',result:result(2)}]};
  let choose,scope='current';const context=vm.createContext({$:()=>button,S:{tabs:[a,b]},curTab:()=>a,guard:fn=>fn(),runActivity:running,hasForeignResults:()=>false,
    fileChoice:()=>scope==='current'?Promise.resolve('current'):new Promise(resolve=>{choose=resolve;}),pickSavePath:async()=> 'result.xlsx',connectionMetadata:()=>({}),numericWarnings:async()=>[],
    invoke:async(command,args)=>calls.push({command,args}),setMsg:message=>messages.push(message)});
  vm.runInContext(section('function exceedsExcelRowLimit','$("#btnExcel").onclick'),context);
  vm.runInContext(section('$("#btnExcel").onclick','\nasync function copyResult('),context);
  running.set(b,{});await button.onclick();assert.equal(calls.length,1);assert.equal(calls[0].args.sheets.length,1);
  calls.length=0;running.delete(b);scope='all';const pending=button.onclick();b.outcomes[0].result=result(3);choose('all');await pending;
  assert.equal(calls.length,0);assert.ok(messages.length>0);
});
