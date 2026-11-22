// SQLiteに接続して特殊な列名のDDLが実行できることを検証する。
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
const start = source.indexOf('function quoteIdent(');
const end = source.indexOf('// ---------------- コンテキストメニュー', start);
if (start < 0 || end < 0) throw new Error('DDL処理が見つかりません');
const column = 'id"; DROP TABLE sentinel;--';
const context = vm.createContext({
  conn: () => ({kind: 'sqlite'}),
  loadKids: async () => [{label: column, sub: 'INTEGER', pk: true}],
});
vm.runInContext(source.slice(start, end), context);
(async () => {
  const ddl = await context.ddlText('test', ['db:main', 'table:example']);
  const script = 'import sqlite3,sys\nc=sqlite3.connect(":memory:")\nc.execute("CREATE TABLE sentinel(id INTEGER)")\nc.executescript(sys.stdin.read())\nrows=c.execute("PRAGMA table_info(example)").fetchall()\nassert rows[0][1]==\'id"; DROP TABLE sentinel;--\' and rows[0][5]==1\nassert c.execute("SELECT name FROM sqlite_master WHERE name=\'sentinel\'").fetchone()\nprint("SQLite DDL: special identifier, primary key and sentinel verified")';
  const result = spawnSync('python', ['-c', script], {input: ddl, encoding: 'utf8'});
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(result.stderr || `SQLite probe failed: ${result.status}`);
  process.stdout.write(result.stdout);
})().catch((error) => { process.stderr.write(`${error.message}\n`); process.exitCode = 1; });
