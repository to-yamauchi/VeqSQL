const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

test('execution progress uses the selected locale without altering its SQL state', () => {
  const {ja, en} = require('../locales/catalogs.js');
  const i18nContext = vm.createContext({module:{exports:{}}, VeqSqlLocaleCatalogs:{ja, en}});
  vm.runInContext(fs.readFileSync(path.join(__dirname, '../i18n.js'), 'utf8'), i18nContext);
  const i18n = i18nContext.module.exports;
  i18n.setLanguage('en');
  const base = Object.fromEntries(i18n.listKeys().map(key => [key, i18n.translate(key)]));
  i18n.registerLocale('es', {...base, ...require('../locales/es.json')});
  i18n.setLanguage('es');
  const source = fs.readFileSync(path.join(__dirname, '../app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function receiveResultChunks(', start);
  const els = {}, tab = {conn:'db'};
  const ctx = vm.createContext({$:id => els[id] ||= {}, curTab:() => tab, setInterval:() => 1, clearInterval(){}, SafeSqlI18n:i18n});
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'one');
  vm.runInContext('runActivity.get(curTab()).federatedStage = "loading"; updateRunProgress()', ctx);
  assert.match(els['#runProgress'].textContent, /Copiando datos de origen/);
  assert.equal(els['#btnStop'].disabled, false);
  ctx.finishRunPhase(tab);
});

test('DBへの停止要求失敗は停止要求中と区別し、完了まで待つ', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function receiveResultChunks(', start);
  const els = {}, tab = {conn:'db'}, messages = [];
  const ctx = vm.createContext({$:id => els[id] ||= {}, curTab:() => tab, setInterval:() => 1, clearInterval(){}, setMsg:m => messages.push(m), invoke:async () => 'database_failed'});
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'one');
  await els['#btnStop'].onclick();
  assert.match(els['#runProgress'].textContent, /停止要求に失敗/);
  assert.match(messages.at(-1), /SQLの終了を待っています/);
  assert.equal(els['#btnStop'].disabled, true);
  ctx.finishRunPhase(tab);
});

test('複数DBの強制終了は確認した取込先と世代だけに送る', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function receiveResultChunks(', start);
  const els = {'#forceStopDlg':{open:false, showModal(){this.open=true;}, close(){this.open=false;}}};
  const tab = {conn:'a'}, calls = [], messages = [];
  const ctx = vm.createContext({$:id => els[id] ||= {}, S:{conns:[{id:'b',name:'人事DB'}]}, curTab:() => tab, setInterval:() => 1, clearInterval(){}, setMsg:m => messages.push(m), invoke:async (cmd,args) => {
    calls.push({cmd,args});
    if (cmd === 'cancel_sql') return 'database';
    if (cmd === 'federated_force_target') return {source_id:'b',generation:'42'};
    if (cmd === 'force_federated_sql') throw new Error('取込先が変わりました');
  }});
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'run1'); ctx.setFederatedRun(tab);
  await els['#btnStop'].onclick();
  assert.equal(els['#btnForceStop'].hidden, false);
  els['#btnForceStop'].onclick();
  assert.match(els['#forceStopTarget'].textContent, /人事DB/);
  await els['#forceStopConfirm'].onclick();
  const sent = calls.find(call => call.cmd === 'force_federated_sql');
  assert.equal(sent.args.sourceId, 'b'); assert.equal(sent.args.generation, '42'); assert.equal(sent.args.executionId, 'run1');
  assert.match(messages.at(-1), /取込先が変わりました/);
  assert.equal(calls.filter(call => call.cmd === 'force_federated_sql').length, 1);
  ctx.finishRunPhase(tab);
});

test('実行中の文番号を表示し、古い応答は次の実行に反映しない', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function receiveResultChunks(', start);
  const els = {}, tab = {conn:'db'}, requests = [];
  const ctx = vm.createContext({$:id => els[id] ||= {}, curTab:() => tab, setInterval:() => 1, clearInterval(){}, setMsg(){}, invoke:(cmd,args) => new Promise(resolve => requests.push({cmd,args,resolve}))});
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'one');
  const pending = vm.runInContext('pollRunProgress(curTab(), runActivity.get(curTab()))', ctx);
  assert.equal(requests[0].cmd, 'sql_execution_progress');
  requests[0].resolve({statement_index:2,kind:'SELECT'}); await pending;
  assert.match(els['#runProgress'].textContent, /2文目: SELECT/);
  const stale = vm.runInContext('pollRunProgress(curTab(), runActivity.get(curTab()))', ctx);
  ctx.finishRunPhase(tab);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'two');
  requests[1].resolve({statement_index:3,kind:'DELETE'}); await stale;
  assert.doesNotMatch(els['#runProgress'].textContent, /3文目/);
  ctx.finishRunPhase(tab);
});

test('複数DB結合の取込・インデックス・検索段階を実行中に表示する', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function receiveResultChunks(', start);
  const els = {}, tab = {conn:'db'}; let stage = 'loading';
  const ctx = vm.createContext({$:id => els[id] ||= {}, curTab:() => tab, setInterval:() => 1, clearInterval(){}, setMsg(){}, invoke:async () => ({statement_index:1,kind:'SELECT',federated_stage:stage})});
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'one');
  for (const [value, expected] of [['loading',/データを取込中/],['indexing',/インデックスを作成中/],['querying',/SQLiteで検索中/]]) {
    stage = value; await vm.runInContext('pollRunProgress(curTab(), runActivity.get(curTab()))', ctx);
    assert.match(els['#runProgress'].textContent, expected);
  }
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'two');
  assert.doesNotMatch(els['#runProgress'].textContent, /SQLiteで検索中/);
  ctx.finishRunPhase(tab);
});

test('複数DB結合の停止では現在の呼び出しの終了待ちを表示する', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function receiveResultChunks(', start);
  const els = {}, tab = {conn:'db'}, messages = [];
  const ctx = vm.createContext({$:id => els[id] ||= {}, curTab:() => tab, setInterval:() => 1, clearInterval(){}, setMsg:m => messages.push(m), invoke:async () => 'after_statement'});
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'one'); ctx.setFederatedRun(tab);
  await els['#btnStop'].onclick();
  assert.match(els['#runProgress'].textContent, /呼び出しが終了するまで待っています/);
  assert.match(messages.at(-1), /停止を要求しました/);
  assert.equal(els['#btnStop'].disabled, true);
  ctx.finishRunPhase(tab);
});

test('切断失敗時は接続を残して状態不明を表示する', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('async function disconnectConn('), end = source.indexOf('\nfunction leafMatch(', start);
  const messages = [], state = {tabs:[], tx:new Set(), txUncertain:new Set(), open:new Set(['db'])};
  const ctx = vm.createContext({S:state, runningTabs:new Set(), invoke:async () => { throw new Error('close failed'); }, setMsg:message => messages.push(message)});
  vm.runInContext(source.slice(start, end), ctx);
  await ctx.disconnectConn('db');
  assert.equal(state.open.has('db'), true);
  assert.equal(state.txUncertain.has('db'), true);
  assert.match(messages[0], /切断を確認できません/);
});

test('接続確認は明示操作を待ち、キャンセルとEscapeで拒否する', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('async function confirmConnectionAction('), end = source.indexOf('\nasync function disconnectConn(', start);
  const els = {'#connectionConfirmDlg': {open:false, showModal(){this.open=true;}, close(){this.open=false;}},
    '#connectionConfirmMessage':{}, '#connectionConfirmCancel':{}, '#connectionConfirmAccept':{}};
  const ctx = vm.createContext({$:id => els[id]}); vm.runInContext(source.slice(start, end), ctx);
  let pending = ctx.confirmConnectionAction('状態不明');
  assert.equal(els['#connectionConfirmDlg'].open, true); assert.equal(els['#connectionConfirmMessage'].textContent, '状態不明');
  assert.equal(await ctx.confirmConnectionAction('重複'), false);
  els['#connectionConfirmCancel'].onclick(); assert.equal(await pending, false);
  pending = ctx.confirmConnectionAction('再確認'); els['#connectionConfirmDlg'].oncancel({preventDefault(){}}); assert.equal(await pending, false);
  pending = ctx.confirmConnectionAction('続行'); els['#connectionConfirmAccept'].onclick(); assert.equal(await pending, true);
});

test('状態不明の接続ではショートカットからもSQLを再実行しない', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('async function run(mode)'), end = source.indexOf('\nfunction ', start);
  const messages = [], calls = [], tab = {conn:'db'};
  const ctx = vm.createContext({curTab:() => tab, $:() => ({checked:false}),
    S:{txUncertain:new Set(['db'])}, setMsg:(message) => messages.push(message),
    invoke:async (...args) => calls.push(args)});
  vm.runInContext(source.slice(start, end), ctx);
  await ctx.run('all');
  assert.match(messages[0], /接続状態が不明/); assert.equal(calls.length, 0);
});

test('緊急終了は停止後の対応接続だけで表示し、確認と実行IDを守る', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function receiveResultChunks(', start);
  const els = {}, $ = (id) => els[id] ||= id === '#forceStopDlg' ? {open:false, showModal(){this.open=true;}, close(){this.open=false;}} : {};
  const tab = {conn:'db'}, calls = [], messages = [];
  const ctx = vm.createContext({$, curTab:() => tab, setInterval:() => 1, clearInterval(){}, setMsg:(m) => messages.push(m),
    invoke:async (cmd,args) => {calls.push({cmd,args}); if(cmd === 'cancel_sql') return 'database'; if(cmd === 'can_force_experimental_sql') return true; return 'requested';}});
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'run-1'); assert.equal($('#btnForceStop').hidden, true);
  await $('#btnStop').onclick(); assert.equal($('#btnForceStop').hidden, false);
  $('#btnForceStop').onclick(); assert.equal($('#forceStopDlg').open, true);
  $('#forceStopCancel').onclick(); assert.equal(calls.filter(x => x.cmd === 'force_experimental_sql').length, 0);
  $('#btnForceStop').onclick(); await $('#forceStopConfirm').onclick();
  assert.deepEqual(JSON.parse(JSON.stringify(calls.at(-1))), {cmd:'force_experimental_sql',args:{id:'db',executionId:'run-1'}});
  assert.match(messages.at(-1), /結果は不明/); assert.equal($('#btnForceStop').hidden, true);
  ctx.finishRunPhase(tab);
});

test('確認画面中にSQLが終了したら強制終了を送らない', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function receiveResultChunks(', start);
  const els = {}, $ = (id) => els[id] ||= id === '#forceStopDlg' ? {open:false, showModal(){this.open=true;}, close(){this.open=false;}} : {};
  const tab = {conn:'db'}, calls = [];
  const ctx = vm.createContext({$, curTab:() => tab, setInterval:() => 1, clearInterval(){}, setMsg(){},
    invoke:async (cmd,args) => {calls.push({cmd,args}); return cmd === 'can_force_experimental_sql' ? true : 'database';}});
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'old'); await $('#btnStop').onclick(); $('#btnForceStop').onclick();
  const oldConfirm = $('#forceStopConfirm').onclick; ctx.finishRunPhase(tab);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'new'); await oldConfirm();
  assert.equal(calls.filter(x => x.cmd === 'force_experimental_sql').length, 0);
  ctx.finishRunPhase(tab);
});

test('実行段階と停止要求中を表示し、独立した停止コマンドを送る', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function run(mode)', start);
  const els = {}, $ = (id) => els[id] ||= {};
  const tab = {conn:'sqlite'}, calls = [], messages = [];
  const ctx = vm.createContext({ $, curTab:() => tab, setInterval:() => 1, clearInterval(){}, setMsg:(message) => messages.push(message), invoke:async (command, args) => { calls.push({command, args}); } });
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, '接続中', 'run-1');
  ctx.setRunKind(tab, '  SELECT * FROM users');
  assert.match($('#runProgress').textContent, /接続中/);
  assert.match($('#runProgress').textContent, /先頭: SELECT/);
  assert.equal($('#btnStop').disabled, true);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち');
  assert.equal($('#btnStop').disabled, false);
  await $('#btnStop').onclick();
  assert.equal(calls[0].command, 'cancel_sql');
  assert.equal(calls[0].args.id, 'sqlite');
  assert.equal(calls[0].args.executionId, 'run-1');
  assert.match($('#runProgress').textContent, /停止要求中/);
  assert.equal($('#btnStop').disabled, true);
  assert.match(messages.at(-1), /終了と接続状態の確認を待って/);
  ctx.finishRunPhase(tab);
  assert.equal($('#runProgress').textContent, '');
});

test('英語表示でも停止状態は内部状態と分離される', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function run(mode)', start);
  const els = {}, $ = (id) => els[id] ||= {}, tab = {conn:'sqlite'};
  const i18n = require('../i18n.js'); i18n.setLanguage('en');
  const ctx = vm.createContext({ $, SafeSqlI18n:i18n, curTab:() => tab, setInterval:() => 1, clearInterval(){}, setMsg(){}, invoke:async () => {} });
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'run-1');
  assert.match($('#runProgress').textContent, /Executing or waiting/);
  assert.equal($('#btnStop').disabled, false);
  await $('#btnStop').onclick();
  assert.match($('#runProgress').textContent, /Stop requested/);
  assert.equal($('#btnStop').disabled, true);
  ctx.finishRunPhase(tab);
  i18n.setLanguage('ja');
});

test('DB側停止が未対応の場合は現在のSQLが続くことを明示する', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function run(mode)', start);
  const els = {}, $ = (id) => els[id] ||= {}, tab = {conn:'odbc'}, messages = [];
  const ctx = vm.createContext({ $, curTab:() => tab, setInterval:() => 1, clearInterval(){}, setMsg:(message) => messages.push(message), invoke:async () => 'after_statement' });
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'run-1');
  await $('#btnStop').onclick();
  assert.match($('#runProgress').textContent, /現在のSQLは停止できません/);
  assert.match(messages.at(-1), /終了後に後続SQLを中止/);
  assert.equal($('#btnStop').disabled, true);
  assert.equal($('#btnForceStop').hidden, true);
  ctx.finishRunPhase(tab);
});

test('停止要求の応答が遅れても結果受信から実行待ちへ戻らない', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('const runActivity ='), end = source.indexOf('async function receiveResultChunks(', start);
  const els = {}, $ = (id) => els[id] ||= {}, tab = {conn:'db'}, messages = [];
  let rejectCancel;
  const ctx = vm.createContext({ $, curTab:() => tab, setInterval:() => 1, clearInterval(){},
    setMsg:(message) => messages.push(message), invoke:() => new Promise((_resolve,reject) => {rejectCancel=reject;}) });
  vm.runInContext(source.slice(start, end), ctx);
  ctx.setRunPhase(tab, 'SQL実行・結果待ち', 'run-1');
  const pending = $('#btnStop').onclick();
  ctx.setRunPhase(tab, '結果を分割受信中');
  rejectCancel(new Error('SQLは既に終了'));
  await pending;
  assert.match($('#runProgress').textContent, /結果を分割受信中/);
  assert.equal($('#btnStop').disabled, true);
  assert.equal(messages.length, 0);
  ctx.finishRunPhase(tab);
});
