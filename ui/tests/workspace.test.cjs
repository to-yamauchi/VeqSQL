const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const source = fs.readFileSync(require('node:path').join(__dirname, '../app.js'), 'utf8');
const code = source.slice(source.indexOf('// Workspace snapshots contain'), source.indexOf('\nfunction newTab(', source.indexOf('// Workspace snapshots contain')));
function fixture(fail = false) {
  const tab = { id: 1, title: 'SQL', sql: 'before', savedText: '', encoding: 'utf8', eol: 'lf', conn: 'db' };
  const writes = [], editor = { value: 'SELECT 42', readOnly: false }, app = {};
  const c = vm.createContext({ T: {}, S: { seq: 1, cur: 0, tabs: [tab] }, editor, document: { querySelector: () => app }, runningTabs: new WeakSet(), savingTabs: new WeakSet(), setTimeout, clearTimeout,
    curTab: () => tab, saveEditor: () => { tab.sql = editor.value; }, syncEditorReadOnly: () => { editor.readOnly = false; },
    setMsg: () => {}, closeTab: () => { c.closed = true; }, invoke: async (_command, args) => { if (fail) throw Error('disk error'); writes.push(JSON.parse(args.snapshot)); } });
  vm.runInContext(code + '\nworkspaceAvailable = true;', c); return { c, tab, editor, writes };
}
test('タブを閉じる前にSQLと閉じたタブを保存する', async () => {
  const { c, writes } = fixture(); await c.requestCloseTab(0);
  assert.equal(c.closed, true); assert.equal(writes[0].closed[0].sql, 'SELECT 42');
  assert.equal(writes[0].open[0].sql, 'SELECT 42');
});
test('SQLiteへの保存が失敗したらタブを閉じず編集を戻す', async () => {
  const { c, editor } = fixture(true); await c.requestCloseTab(0);
  assert.equal(c.closed, undefined); assert.equal(editor.readOnly, false);
});
