const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

test('comparison pager uses query-local results and stops at both ends', () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const first = source.indexOf('function renderEvidencePager(');
  const last = source.indexOf('function renderEvidence(', first);
  const document = {createElement: () => ({setAttribute(){}, append(...children){ this.children = children; }})};
  const comparisons = [0, 2, 4, 7], selected = [];
  const wrap = {appendChild(pager){ this.pager = pager; }, querySelector(){ return null; }};
  const ctx = vm.createContext({document});
  vm.runInContext(source.slice(first, last), ctx);
  const page = (position) => {
    wrap.pager = null;
    ctx.renderEvidencePager({title:'Orders'}, wrap, {indices:comparisons, position, select:index=>selected.push(index)});
    return wrap.pager.children;
  };
  const [firstPrevious, firstLabel, firstNext] = page(0);
  assert.equal(firstLabel.textContent, '比較 1 / 4 · Orders');
  assert.equal(firstPrevious.disabled, true);
  firstPrevious.onclick();
  firstNext.onclick();
  const [middlePrevious, , middleNext] = page(2);
  middlePrevious.onclick();
  middleNext.onclick();
  const [, , lastNext] = page(3);
  assert.equal(lastNext.disabled, true);
  lastNext.onclick();
  assert.deepEqual(selected, [2, 2, 7]);
});

test('Oracle文字置換警告のある結果は再実行・キー選択・比較保存をしない', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const warning = 'Oracleの結果は文字が置換または欠落している可能性があります。比較エビデンスには使用できません';
  const base = {columns:['id'], rows:[[{t:'Int',v:1}]], truncated:false, warnings:[]};
  const tab = {id:1, conn:'db', outcomes:[{status:'ok',statement:'SELECT id FROM t',result:{...base,warnings:[warning]}}]};
  const calls=[]; let keySelections=0;
  const ctx = vm.createContext({numericWarnings:async()=>[], maskSql:s=>s, S:{tabs:[tab],tx:new Set()}, setMsg(){}, renderResults(){},renderChrome(){},
    invoke:async(cmd) => { calls.push(cmd); return {outcomes:[{status:'ok',result:{...base,warnings:[warning]}}],in_transaction:false}; }});
  vm.runInContext(source.slice(source.indexOf('const evidence = '), source.indexOf('async function tx(')), ctx);
  ctx.chooseAutomaticComparisonKeys=async()=>{ keySelections++; return {keys:[0],comparison:{}}; };
  await assert.rejects(ctx.automaticCompare(tab,'db',[],{},false,false,false), /文字が置換/);
  assert.equal(calls.length, 0);
  tab.outcomes=[{status:'ok',statement:'SELECT id FROM t',result:base}];
  await assert.rejects(ctx.automaticCompare(tab,'db',[],{},false,false,false), /文字が置換/);
  assert.deepEqual(calls,['run_comparison_selects']);
  assert.equal(keySelections,0);
  assert.equal(vm.runInContext('evidence.pairs.length',ctx),0);
});

test('複数SELECTの後続結果にOracle警告があれば前の結果もキー選択しない', async () => {
  const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
  const warning='Oracleの結果は文字が置換または欠落している可能性があります。比較エビデンスには使用できません';
  const result={columns:['id'],rows:[[{t:'Int',v:1}]],truncated:false,warnings:[]};
  const tab={id:1,conn:'db',outcomes:[{status:'ok',statement:'SELECT 1',result},{status:'ok',statement:'SELECT 2',result}]};
  let selections=0;
  const ctx=vm.createContext({numericWarnings:async()=>[],maskSql:s=>s,S:{tabs:[tab],tx:new Set()},setMsg(){},renderResults(){},renderChrome(){},
    invoke:async()=>({outcomes:[{status:'ok',result},{status:'ok',result:{...result,warnings:[warning]}}],in_transaction:false})});
  vm.runInContext(source.slice(source.indexOf('const evidence = '),source.indexOf('async function tx(')),ctx);
  ctx.chooseAutomaticComparisonKeys=async()=>{ selections++; return {keys:[0],comparison:{}}; };
  await assert.rejects(ctx.automaticCompare(tab,'db',[],{},false,false,false),/文字が置換/);
  assert.equal(selections,0);
  assert.equal(vm.runInContext('evidence.pairs.length',ctx),0);
});

test('SELECTだけを再実行し比較結果をシート構成を選んで出力する', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const first = source.indexOf('const evidence = '), last = source.indexOf('async function tx(', first);
  assert.ok(first >= 0 && last > first);
  const elements = {};
  const $ = (id) => elements[id] ||= { showModal() { this.open = true; }, close() { this.open = false; } };
  const tab = { id: 1, conn: 'db', title: 'ユーザー', rtab: 0, outcomes: [] };
  const calls = [], messages = [];
  const result = (name) => ({ columns: ['id', 'name'], rows: [[{t:'Int',v:1},{t:'Text',v:name}]], truncated: false });
  const ctx = vm.createContext({ $, curTab: () => tab, numericWarnings: () => [], esc: String, maskSql:(s) => s.replace(/^--[^\n]*\n/, ''), resultTabLabel:() => ({label:'users'}),
    guard: (fn) => fn(), setMsg: (msg) => messages.push(msg), pickSavePath: async () => 'evidence.xlsx', S: { tabs: [tab], tx:new Set() }, renderResults() {}, renderChrome() {},
    invoke: async (cmd, args) => { calls.push({cmd, args}); if (cmd === 'run_comparison_selects') return {outcomes:[{status:'ok',result:result('new')}],in_transaction:false}; },
  });
  vm.runInContext(source.slice(first, last), ctx);
  ctx.chooseAutomaticComparisonKeys = async () => ({keys:[0], comparison:{before:[{counterpart:0,changed:[false,true]}],after:[{counterpart:0,changed:[false,true]}]},sort:{column:0,descending:false}});
  tab.outcomes = [{status:'ok',statement:'-- users\nSELECT * FROM users',result:result('old')}, {status:'ok',statement:'UPDATE users SET name=\'new\'',result:{columns:[],rows:[]}}];
  await ctx.automaticCompare(tab,'db',[],{connection:'db'},false,false,false);
  assert.deepEqual(Array.from(calls[0].args.statements), ['-- users\nSELECT * FROM users']);
  assert.equal(tab.evidenceIndex, 0);
  await ctx.openEvidenceExport();
  $('#evidenceExportForm').querySelector = () => ({value:'together'});
  $('#evidenceExportForm').onsubmit({preventDefault(){}});
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(calls[1].cmd, 'export_evidence_document');
  assert.equal(calls[1].args.format, 'xlsx');
  assert.equal(calls[1].args.options[0].order[0].before, 0);
  assert.equal(calls[1].args.separateSheets, false);
  assert.equal(calls[1].args.pairs[0].before.rows[0][1].v, 'old');
  assert.equal(calls[1].args.pairs[0].after.rows[0][1].v, 'new');
  assert.deepEqual(Array.from(calls[1].args.pairs[0].keys), [0]);
});

test('WITHの最上位SELECTだけを自動比較に含める', async () => {
  const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
  const result={columns:['id'],rows:[[{t:'Int',v:1}]],warnings:[],truncated:false};
  const select='WITH c AS (SELECT id FROM t) SELECT id FROM c';
  const update='WITH c AS (SELECT id FROM t) UPDATE t SET id=2 RETURNING id';
  const tab={conn:'db',outcomes:[{status:'ok',statement:select,result},{status:'ok',statement:update,result}]};
  const calls=[];
  const ctx=vm.createContext({numericWarnings:async()=>[],maskSql:s=>s,S:{tabs:[tab],tx:new Set()},setMsg(){},renderResults(){},renderChrome(){},
    resultTabLabel:()=>({label:'CTE'}),invoke:async(cmd,args)=>{calls.push({cmd,args});return {outcomes:[{status:'ok',result}],in_transaction:false};}});
  vm.runInContext(source.slice(source.indexOf('const evidence = '),source.indexOf('async function tx(')),ctx);
  ctx.chooseAutomaticComparisonKeys=async()=>({keys:[0],comparison:{before:[{counterpart:0,changed:[false]}],after:[{counterpart:0,changed:[false]}]},sort:{column:0,descending:false}});
  await ctx.automaticCompare(tab,'db',[],{},false,false,false);
  assert.deepEqual(Array.from(calls[0].args.statements),[select]);
  assert.equal(ctx.comparisonSelectCandidate('WITH c AS (SELECT 1) UPDATE t SET x=1 RETURNING x'),false);
  assert.equal(ctx.comparisonSelectCandidate('WITH c AS (SELECT 1) SELECT * FROM c'),true);
});

test('精度検査中に表示結果が変わったら比較に取り込まない', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const first = source.indexOf('const evidence = '), last = source.indexOf('async function tx(', first);
  const elements = {}, $ = (id) => elements[id] ||= {};
  const oldResult = {columns:['id'], rows:[], truncated:false};
  const tab = {id:1, conn:'db', title:'test', rtab:0, outcomes:[{status:'ok', statement:'SELECT id FROM t', result:oldResult}]};
  let finish;
  const ctx = vm.createContext({$, curTab:() => tab, numericWarnings:() => new Promise((resolve) => {finish = resolve;}),
    guard:(fn) => fn(), setMsg() {}, maskSql:(s)=>s, S:{tabs:[tab],tx:new Set()}});
  vm.runInContext(source.slice(first, last), ctx);
  const pending = ctx.automaticCompare(tab,'db',[],{},false,false,false);
  tab.outcomes = [{status:'ok', result:{columns:['id'], rows:[], truncated:false}}];
  finish([]);
  await assert.rejects(pending, /結果または接続先が変更/);
  assert.equal(vm.runInContext('evidence.before', ctx), null);
});

test('複数SELECTのキー選択を途中でキャンセルしても一部だけ残さない', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const result = {columns:['id'], rows:[[{t:'Int',v:1}]], truncated:false};
  const tab = {id:1, conn:'db', outcomes:[
    {status:'ok', statement:'SELECT 1', result},
    {status:'ok', statement:'SELECT 2', result},
  ]};
  const ctx = vm.createContext({numericWarnings: async () => [], maskSql:s=>s, S:{tabs:[tab],tx:new Set()}, setMsg() {}, resultTabLabel:()=>({label:'result'}),
    invoke:async () => ({outcomes:[{status:'ok',result},{status:'ok',result}],in_transaction:false}), renderResults(){}, renderChrome(){} });
  vm.runInContext(source.slice(source.indexOf('const evidence = '), source.indexOf('async function tx(')), ctx);
  let count = 0; ctx.chooseAutomaticComparisonKeys = async () => ++count === 1 ? {keys:[0],comparison:{before:[{counterpart:0,changed:[false]}],after:[{counterpart:0,changed:[false]}]},sort:{column:0,descending:false}} : null;
  await ctx.automaticCompare(tab,'db',[],{},false,false,false);
  assert.equal(vm.runInContext('evidence.pairs.length', ctx), 0);
  assert.equal(tab.evidenceIndex, undefined);
});

test('キー選択中に結果が変わったら比較を保存しない', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const result = {columns:['id'], rows:[[{t:'Int',v:1}]], truncated:false};
  const tab = {id:1, conn:'db', outcomes:[{status:'ok',statement:'SELECT 1',result}]};
  const ctx = vm.createContext({numericWarnings:async()=>[], maskSql:s=>s, S:{tabs:[tab],tx:new Set()}, setMsg(){},
    invoke:async()=>({outcomes:[{status:'ok',result}],in_transaction:false}), renderResults(){},renderChrome(){} });
  vm.runInContext(source.slice(source.indexOf('const evidence = '), source.indexOf('async function tx(')), ctx);
  ctx.chooseAutomaticComparisonKeys = async () => { tab.outcomes = []; return {keys:[0],comparison:{}}; };
  await assert.rejects(ctx.automaticCompare(tab,'db',[],{},false,false,false), /結果または接続先が変更/);
  assert.equal(vm.runInContext('evidence.pairs.length', ctx), 0);
});

test('比較結果を対応行ごとに交互表示し、差分と表示行数を制限する', () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const first = source.indexOf('function renderEvidence('), last = source.indexOf('$("#gridWrap").addEventListener', first);
  assert.ok(first >= 0 && last > first);
  const panes = [], info = {}, wrap = {classList:{add(name){assert.equal(name, 'evidence-view');}}, appendChild(pane){panes.push(pane);}};
  const document = {createElement() {
    const body = {innerHTML:''}, scroll = {scrollTop:0, clientHeight:260, addEventListener(_name, fn){this.onscroll=fn;}}, table = {tBodies:[body],tHead:{offsetHeight:26}};
    return { body, scroll, querySelector(selector){return selector === '.evidence-scroll' ? scroll : table;} };
  }};
  const ctx = vm.createContext({ document, wrap, info, GRID_ROW_HEIGHT:26, GRID_OVERSCAN:12, gridWidths: () => [80], esc: String, cell: (v) => `<td>${v.v}</td>`, requestAnimationFrame: (f) => {f(); return 1;} });
  vm.runInContext(source.slice(first,last), ctx);
  const result = {columns:['id'], rows:Array.from({length:100000}, (_, i) => [{t:'Int',v:i}])};
  const marks = Array.from({length:100000}, (_, i) => ({counterpart:i, changed:[i === 0]}));
  ctx.renderEvidence({before:result, after:result, comparison:{before:marks, after:marks}}, wrap, info);
  assert.equal(panes.length, 1);
  assert.match(panes[0].body.innerHTML, /変更前/);
  assert.match(panes[0].body.innerHTML, /変更後/);
  assert.ok(panes[0].body.innerHTML.indexOf('変更前') < panes[0].body.innerHTML.indexOf('変更後'));
  assert.match(panes[0].body.innerHTML, /class="diff-changed"/);
  assert.ok((panes[0].body.innerHTML.match(/<tr class="evidence-/g) || []).length <= 34);
  assert.match(panes[0].body.innerHTML, /virtual-spacer/);
});

test('並び替わった比較行を対応付け、同一行を一度だけ表示し追加・削除を区別する', () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const first = source.indexOf('function renderEvidence('), last = source.indexOf('$("#gridWrap").addEventListener', first);
  const panes = [], wrap = {classList:{add(){}}, appendChild(pane){panes.push(pane);}}, info = {};
  const document = {createElement() {
    const body = {innerHTML:''}, scroll = {scrollTop:0, clientHeight:1000, addEventListener(){}}, table = {tBodies:[body],tHead:{offsetHeight:26}};
    return {body, querySelector(selector){return selector === '.evidence-scroll' ? scroll : table;}};
  }};
  const ctx = vm.createContext({document, GRID_ROW_HEIGHT:26, GRID_OVERSCAN:12, gridWidths:() => [80,80], esc:String, cell:v=>`<td>${v.v}</td>`, requestAnimationFrame:f=>{f();return 1;}});
  vm.runInContext(source.slice(first,last),ctx);
  const row=(id,name)=>[{t:'Int',v:id},{t:'Text',v:name}];
  const before={columns:['id','label'],rows:[row(1,'old'),row(2,'same'),row(3,'removed')]};
  const after={columns:['id','label'],rows:[row(2,'same'),row(1,'new'),row(4,'added')]};
  const comparison={before:[{counterpart:1,changed:[false,true]},{counterpart:0,changed:[false,false]},{counterpart:null,changed:[true,true]}],after:[{counterpart:1,changed:[false,false]},{counterpart:0,changed:[false,true]},{counterpart:null,changed:[true,true]}]};
  ctx.renderEvidence({before,after,comparison},wrap,info);
  const html=panes[0].body.innerHTML;
  assert.match(html,/変更前[\s\S]*old[\s\S]*変更後[\s\S]*new[\s\S]*同一[\s\S]*same/);
  assert.match(html,/diff-deleted[\s\S]*removed[\s\S]*diff-added[\s\S]*added/);
  assert.equal((html.match(/same/g)||[]).length, 2);
  assert.doesNotMatch(html,/evidence-missing/);
});

test('比較行の変更前後ラベルを英語で表示する', () => {
  const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
  const first=source.indexOf('function renderEvidence('), last=source.indexOf('$("#gridWrap").addEventListener',first);
  const panes=[],wrap={classList:{add(){}},appendChild(p){panes.push(p);}},info={};
  const document={createElement(){const body={innerHTML:''},scroll={scrollTop:0,clientHeight:100,addEventListener(){}},table={tBodies:[body],tHead:{offsetHeight:26}};return {body,querySelector:s=>s==='.evidence-scroll'?scroll:table};}};
  const SafeSqlI18n={translate:key=>({before:'Before',after:'After'})[key]};
  const ctx=vm.createContext({document,SafeSqlI18n,GRID_ROW_HEIGHT:26,GRID_OVERSCAN:12,gridWidths:()=>[80],esc:String,cell:v=>`<td>${v.v}</td>`,requestAnimationFrame:f=>{f();return 1;}});
  vm.runInContext(source.slice(first,last),ctx);
  const result={columns:['id'],rows:[[{t:'Int',v:1}]]}, mark={counterpart:0,changed:[true]};
  ctx.renderEvidence({before:result,after:result,comparison:{before:[mark],after:[mark]}},wrap,info);
  assert.match(panes[0].body.innerHTML,/Before[\s\S]*After/); assert.equal(info.textContent,'');
});

test('ORDER BYの有無を最上位だけで判定する', () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const ctx = vm.createContext({});
  vm.runInContext(source.slice(source.indexOf('function hasTopLevelOrderBy('), source.indexOf('function compareEvidenceValues(')), ctx);
  assert.equal(ctx.hasTopLevelOrderBy('WITH x AS (SELECT id FROM t ORDER BY id) SELECT * FROM x'), false);
  assert.equal(ctx.hasTopLevelOrderBy('WITH x AS (SELECT id FROM t) SELECT * FROM x ORDER \n BY id DESC'), true);
  assert.equal(ctx.hasTopLevelOrderBy('SELECT order_id FROM t'), false);
});

test('比較行はDBの順序を保持し、指定列では大きな整数も正確に並べる', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  let yields=0;
  const ctx=vm.createContext({sleep:async()=>{yields++;}});
  vm.runInContext(source.slice(source.indexOf('function compareEvidenceValues('),source.indexOf('function comparisonSelectCandidate(')),ctx);
  const cell=(v)=>({t:'Int',v}), result=(values)=>({rows:values.map(v=>[cell(v)])});
  const before=result([1,3,5]), after=result([2,3,4,5]);
  const marks={before:[{counterpart:null},{counterpart:1},{counterpart:3}],after:[{counterpart:null},{counterpart:1},{counterpart:null},{counterpart:2}]};
  const ordered=await ctx.makeEvidenceOrder(before,after,marks,null);
  assert.deepEqual(Array.from(ordered, p=>[p.before,p.after]),[[null,0],[0,null],[1,1],[null,2],[2,3]]);
  const largeBefore=result(['9007199254740993','9007199254740992',2]);
  const largeAfter=result(['9007199254740993','9007199254740992',2]);
  const same={before:[{counterpart:0},{counterpart:1},{counterpart:2}],after:[{counterpart:0},{counterpart:1},{counterpart:2}]};
  const sorted=await ctx.makeEvidenceOrder(largeBefore,largeAfter,same,{column:0,descending:false});
  assert.deepEqual(Array.from(sorted,p=>p.before),[2,1,0]);
  const reversed=await ctx.makeEvidenceOrder(largeBefore,largeAfter,same,{column:0,descending:true});
  assert.deepEqual(Array.from(reversed,p=>p.before),[0,1,2]);
  const n=10000, many=result(Array.from({length:n},(_,i)=>n-i));
  const sameMany={before:Array.from({length:n},(_,i)=>({counterpart:i})),after:Array.from({length:n},(_,i)=>({counterpart:i}))};
  const big=await ctx.makeEvidenceOrder(many,many,sameMany,{column:0,descending:false});
  assert.equal(big[0].before,n-1); assert.equal(big.at(-1).before,0); assert.ok(yields>0);
});

test('ordering follows the chosen comparison key when no primary key was found', async () => {
  const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
  const elements={}, $=id=>elements[id] ||= {innerHTML:'',textContent:'',showModal(){},close(){}};
  $('#evidenceForm').querySelectorAll=()=>[{value:'0'}];
  const ctx=vm.createContext({$,esc:String,evidenceOrderAmbiguous:()=>false,invoke:async()=>({before:[],after:[]})});
  vm.runInContext(source.slice(source.indexOf('async function chooseAutomaticComparisonKeys('),source.indexOf('function openEvidenceExport(')),ctx);
  const result={columns:['id','label'],rows:[]};
  const waiting=ctx.chooseAutomaticComparisonKeys(result,result,false);
  await $('#evidenceForm').onsubmit({preventDefault(){}});
  assert.deepEqual(Array.from((await waiting).sort, rule=>({...rule})),[{column:0,descending:false}]);
  const ordered=ctx.chooseAutomaticComparisonKeys(result,result,true);
  await $('#evidenceForm').onsubmit({preventDefault(){}});
  assert.equal((await ordered).sort,null);
  assert.equal(elements['#evidenceSortOptions'],undefined);
});

test('a complete primary key bypasses the dialog and orders by SQL terms before key tie-breakers', async () => {
  const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
  const comparison={before:[{counterpart:null}],after:[{counterpart:null}]};
  const columns=['value','id','seq'];
  const result={columns,rows:[[{t:'Null'},{t:'Int',v:2},{t:'Int',v:3}]]};
  const ctx=vm.createContext({
    $(){throw Error('Unexpected dialog');},
    evidenceOrderAmbiguous:()=>true,
    async invoke(command,args) {
      if (command==='comparison_order_metadata') return {primary_key:[2,1],order_by:[{column:0,descending:true,nulls_first:false}]};
      assert.equal(command,'compare_evidence');
      assert.deepEqual(Array.from(args.keys),[2,1]);
      return comparison;
    },
  });
  vm.runInContext(source.slice(source.indexOf('async function chooseAutomaticComparisonKeys('),source.indexOf('function openEvidenceExport(')),ctx);
  const selected=await ctx.chooseAutomaticComparisonKeys(result,result,true,{connectionId:'c',statement:'SELECT * FROM t ORDER BY value DESC'});
  assert.deepEqual(Array.from(selected.sort, rule=>({...rule})),[
    {column:0,descending:true,nulls_first:false},{column:2,descending:false},{column:1,descending:false},
  ]);
});

test('更新とエラーは一つのログに集め、SELECTタブに直前コメントを表示する', () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const first = source.indexOf('function resultComment('), last = source.indexOf('function renderEvidence(', first);
  const buttons = [], tabs = {innerHTML:'', appendChild: (b) => buttons.push(b)}, wrap = {innerHTML:'', classList:{remove(){}}, scrollTop:0, scrollLeft:0}, info = {innerHTML:''};
  const tab = {logActive:true, rtab:0, outcomes:[
    {status:'ok', statement:'-- ユーザーテーブル参照\nSELECT * FROM users', result:{columns:['id'], rows:[[1]], affected:1, elapsed_ms:2, warnings:[]}},
    {status:'ok', statement:'UPDATE users SET id=2', result:{columns:[], rows:[], affected:1, elapsed_ms:3, warnings:[]}},
    {status:'ok', statement:'UPDATE users SET id=3', result:{columns:[], rows:[], affected:0, affected_unknown:true, elapsed_ms:3, warnings:[]}},
    {status:'err', statement:'broken', message:'エラー'},
    {status:'ok', statement:'/* 補足; コメント */\nSELECT 1', result:{columns:['x'], rows:[], affected:0, elapsed_ms:1, warnings:[]}},
  ]};
  const ctx = vm.createContext({document:{createElement: () => ({})}, curTab:() => tab, $:(s) => ({'#resTabs':tabs,'#gridWrap':wrap,'#resInfo':info}[s]), evidence:{pairs:[]}, esc:String, errorMessageHtml:String, cancelAnimationFrame(){}, renderChrome(){}});
  vm.runInContext(`let gridFrame=0, gridActive=null;\n${source.slice(first,last)}`, ctx);
  ctx.renderResults();
  assert.deepEqual(buttons.map((b) => b.textContent), ['実行結果ログ', 'ユーザーテーブル参照', '補足; コメント']);
  assert.match(wrap.innerHTML, /2件目: 1行に影響/);
  assert.match(wrap.innerHTML, /3件目: 影響行数を取得できません/);
  assert.doesNotMatch(wrap.innerHTML, /3件目: 0行に影響/);
  assert.match(wrap.innerHTML, /4件目: エラー/);
  assert.equal(ctx.resultTabLabel({statement:'-- ' + 'あ'.repeat(25) + '\nSELECT 1'}, 1).label, 'あ'.repeat(24) + '…');
});

test('英語の結果ログでもDBエラー原文やコメントを改変しない', () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const first = source.indexOf('function resultComment('), last = source.indexOf('function renderEvidence(', first);
  const buttons = [], tabs = {innerHTML:'', appendChild:(b) => buttons.push(b)}, wrap = {innerHTML:'', classList:{remove(){}}}, info = {innerHTML:''};
  const tab = {logActive:true, rtab:0, outcomes:[
    {status:'ok', statement:'-- 利用者確認\nSELECT 1', result:{columns:['x'], rows:[[1]], affected:1, elapsed_ms:2, warnings:[]}},
    {status:'ok', statement:'UPDATE users SET id=3', result:{columns:[], rows:[], affected:0, affected_unknown:true, elapsed_ms:3, warnings:[]}},
    {status:'err', message:'DB固有の診断'},
  ]};
  const i18n = require('../i18n.js'); i18n.setLanguage('en');
  const ctx = vm.createContext({SafeSqlI18n:i18n, document:{createElement:() => ({})}, curTab:() => tab, $:(s) => ({'#resTabs':tabs,'#gridWrap':wrap,'#resInfo':info}[s]), evidence:{pairs:[]}, esc:String, errorMessageHtml:message=>i18n.translateText(message), cancelAnimationFrame(){}, renderChrome(){}});
  vm.runInContext(`let gridFrame=0, gridActive=null;\n${source.slice(first,last)}`, ctx);
  ctx.renderResults();
  assert.deepEqual(buttons.map((b) => b.textContent), ['Execution log', '利用者確認']);
  assert.match(wrap.innerHTML, /Statement 1: 1 row retrieved/);
  assert.match(wrap.innerHTML, /Statement 2: Affected row count unavailable/);
  assert.match(wrap.innerHTML, /DB固有の診断/);
  i18n.setLanguage('ja');
});

test('HTML export sends the screen order and differences filter without rerunning SQL', async()=>{
 const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8'),elements={},calls=[],pending=[];
 const only={checked:false};const $=id=>elements[id]??={showModal(){},close(){}};
 $('#evidenceExportForm').querySelector=s=>s.includes('layout')?{value:'separate'}:s.includes('format')?{value:'html'}:only;
 const pair={title:'test',before:{rows:[]},after:{rows:[]},keys:[0],order:[{before:0,after:1}],metadata:{connection:'db'},differencesOnly:true};
 const ctx=vm.createContext({$,evidence:{pairs:[pair]},curTab:()=>({evidenceIndex:0}),S:{tabs:[]},T:null,guard:fn=>{const p=fn();pending.push(p);return p;},setMsg(){},invoke:async(cmd,args)=>calls.push({cmd,args})});
 vm.runInContext(source.slice(source.indexOf('function openEvidenceExport('),source.indexOf('async function tx(')),ctx);
 await ctx.openEvidenceExport();assert.equal(only.checked,true);
 $('#evidenceExportForm').onsubmit({preventDefault(){}});await Promise.all(pending);
 assert.equal(calls.length,1);assert.equal(calls[0].cmd,'export_evidence_document');assert.equal(calls[0].args.format,'html');assert.equal(calls[0].args.path,'comparison.html');assert.equal(calls[0].args.options[0].differences_only,true);assert.equal(calls[0].args.options[0].order,pair.order);
});
