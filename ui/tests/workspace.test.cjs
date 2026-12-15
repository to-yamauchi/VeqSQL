const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const source = fs.readFileSync(require('node:path').join(__dirname, '../app.js'), 'utf8');
const code = source.slice(source.indexOf('// Workspace snapshots contain'), source.indexOf('\nfunction newTab(', source.indexOf('// Workspace snapshots contain')));
function fixture(fail = false) {
  const tab = { id: 1, title: 'SQL', sql: 'before', savedText: '', encoding: 'utf8', eol: 'lf', conn: 'db', outcomes: [] };
  const writes = [], editor = { value: 'SELECT 42', readOnly: false }, app = {};
  const c = vm.createContext({ T: {}, S: { seq: 1, cur: 0, tabs: [tab] }, editor, document: { querySelector: () => app }, runningTabs: new WeakSet(), savingTabs: new WeakSet(), setTimeout, clearTimeout,
    curTab: () => tab, saveEditor: () => { tab.sql = editor.value; }, syncEditorReadOnly: () => { editor.readOnly = false; },
    loadEditor() {}, renderChrome() {}, renderResults() {},
    setMsg: () => {}, closeTab: () => { c.closed = true; c.S.tabs.pop(); }, invoke: async (_command, args) => { if (fail) throw Error('disk error'); writes.push(JSON.parse(args.snapshot)); } });
  vm.runInContext(code + '\nworkspaceAvailable = true;', c); return { c, tab, editor, writes };
}
test('タブを閉じる前にSQLと閉じたタブを保存する', async () => {
  const { c, writes } = fixture(); await c.requestCloseTab(0);
  assert.equal(c.closed, true); assert.equal(writes[0].closed[0].sql, 'SELECT 42');
  assert.equal(writes[0].open[0].sql, 'SELECT 42');
});
test('workspace snapshot preserves connection folder grouping', async () => {
  const {c,writes}=fixture();
  c.connectionFolders=[{id:'folder-1',name:'Production',open:false}];
  c.connectionFolderAssignments={'db':'folder-1'};
  await vm.runInContext('flushWorkspace()',c);
  assert.deepEqual(writes[0].connectionFolders,[{id:'folder-1',name:'Production',open:false}]);
  assert.deepEqual(writes[0].connectionFolderAssignments,{'db':'folder-1'});
});
test('SQLiteへの保存が失敗したらタブを閉じず編集を戻す', async () => {
  const { c, editor } = fixture(true); await c.requestCloseTab(0);
  assert.equal(c.closed, undefined); assert.equal(editor.readOnly, false);
});
test('閉じたタブを復元すると同じセッション内の比較結果も戻り、DB結果はファイル保存しない', async () => {
  const {c, tab, writes} = fixture();
  tab.outcomes = [{status:'ok', result:{columns:['value'], rows:[['original']]}}];
  tab.rtab = 0;
  tab.evidenceIndex = 2;
  await c.requestCloseTab(0);
  assert.equal(writes[0].closed[0].outcomes, undefined);
  vm.runInContext('restoreClosedTab(closedWorkspaceTabs[0]); clearTimeout(workspaceTimer);', c);
  assert.equal(c.S.tabs[0].id,tab.id);
  assert.equal(c.S.tabs[0].outcomes,tab.outcomes);
  assert.equal(c.S.tabs[0].evidenceIndex,2);
});

test('pinning groups tabs, preserves the active editor, and serializes the new order', async () => {
  const { c, tab, writes } = fixture();
  const first = { id: 2, title: 'First' }, second = { id: 3, title: 'Second' }, normal = { id: 4, title: 'Normal' };
  c.S.tabs.push(first, second, normal);
  c.toggleQueryPin(first);
  c.toggleQueryPin(second);
  const order = () => Array.from(c.S.tabs, item => item.id);
  assert.deepEqual(order(), [2, 3, 1, 4]);
  c.moveQueryTab(second, first, false);
  c.moveQueryTab(first, normal, true);
  c.moveQueryTab(normal, tab, false);
  assert.deepEqual(order(), [3, 2, 4, 1]);
  assert.equal(c.S.tabs[c.S.cur], tab);
  await vm.runInContext('flushWorkspace()', c);
  assert.deepEqual(writes.at(-1).open.map(({ id, pinned }) => [id, pinned]), [[3, true], [2, true], [4, false], [1, false]]);
  assert.equal(writes.at(-1).open.at(-1).sql, 'SELECT 42');
});

test('query tabs reuse available display numbers independently of their unique IDs', () => {
  const { c, tab } = fixture();
  c.SafeSqlI18n = { translate: (key, { number }) => 'Query ' + number };
  tab.title = 'Query 1';
  c.S.seq = 35;
  c.S.tabs.push({ id: 31, title: 'クエリ3' }, { id: 32, title: 'orders.sql' });
  const startNew = source.indexOf('function newTab(');
  const startClose = source.indexOf('function closeTab(');
  vm.runInContext(source.slice(startNew, source.indexOf('function saveEditor(', startNew)) +
    source.slice(startClose, source.indexOf('function hasForeignResults(', startClose)), c);
  c.newTab('', '', 'db');
  assert.equal(c.S.tabs.at(-1).title, 'Query 2');
  assert.equal(c.S.tabs.at(-1).id, 36);
  assert.equal(c.S.tabs[2].title, 'orders.sql');
  c.closeTab(3);
  c.newTab('', '', 'db');
  assert.equal(c.S.tabs.at(-1).title, 'Query 2');
  assert.equal(c.S.tabs.at(-1).id, 37);
  while (c.S.tabs.length > 1) c.closeTab(c.S.tabs.length - 1);
  c.closeTab(0);
  assert.equal(c.S.tabs[0].title, 'Query 1');
  assert.equal(c.S.tabs[0].id, 38);
  c.closeTab(0);
  assert.equal(c.S.tabs[0].title, 'Query 1');
  assert.equal(c.S.tabs[0].id, 39);
});

test('restoring a query uses another display number if its name was reused', () => {
  const { c, tab } = fixture();
  tab.title = 'クエリ1';
  vm.runInContext("closedWorkspaceTabs = [{ id: 5, title: 'Query 1', sql: 'SELECT 1' }]; restoreClosedTab(closedWorkspaceTabs[0]); clearTimeout(workspaceTimer);", c);
  assert.equal(c.S.tabs[0].title, 'クエリ1');
  assert.equal(c.S.tabs[1].title, 'クエリ2');
  assert.equal(c.S.tabs[1].sql, 'SELECT 1');
});

test('default tab numbering survives language changes while explicit user names stay unchanged', () => {
  const {c,tab}=fixture();let lang='ar';
  c.SafeSqlI18n={translate:(_key,{number})=>lang==='ar'?'استعلام '+number:'Query '+number};
  tab.title='Query 1';tab.queryNumber=1;
  const start=source.indexOf('function newTab(');
  vm.runInContext(source.slice(start,source.indexOf('function saveEditor(',start)),c);
  c.newTab('', '', 'db');c.newTab('', '', 'db');c.newTab('Query 4','SELECT 1','db');
  const tabs=c.S.tabs;
  assert.deepEqual(Array.from(tabs.slice(1,3),t=>t.queryNumber),[2,3]);
  assert.equal(tabs[3].queryNumber,null);assert.equal(tabs[3].title,'Query 4');
  assert.equal(c.workspaceTab(tabs[1]).queryNumber,2);
  lang='en';assert.equal(c.queryTitle(c.tabQueryNumber(tabs[1])),'Query 2');
  assert.equal(c.tabQueryNumber(tabs[3]),null);
  c.newTab('', '', 'db');assert.equal(tabs.at(-1).title,'Query 5');
  assert.equal(tabs[3].title,'Query 4');
});

test('automatic names avoid a user name in the current language without changing it', () => {
  const {c,tab}=fixture();
  c.SafeSqlI18n={translate:(_key,{number})=>'استعلام '+number};
  tab.title='استعلام 1';tab.queryNumber=null;
  const start=source.indexOf('function newTab(');
  vm.runInContext(source.slice(start,source.indexOf('function saveEditor(',start)),c);
  c.newTab('', '', 'db');
  assert.equal(tab.title,'استعلام 1');assert.equal(tab.queryNumber,null);
  assert.equal(c.S.tabs.at(-1).title,'استعلام 2');assert.equal(c.S.tabs.at(-1).queryNumber,2);
});
