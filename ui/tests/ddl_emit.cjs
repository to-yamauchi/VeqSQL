// 実DB結合試験で、画面と同じDDL生成処理を使用する。
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');
const [kind, database, schema, table, column, odbcConn = '', extraColumn = ''] = process.argv.slice(2);
if (![kind, database, schema, table, column].every((x) => typeof x === 'string' && x.length)) throw new Error('試験用引数が必要です');
const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
const start = source.indexOf('function quoteIdent(');
const end = source.indexOf('// ---------------- コンテキストメニュー', start);
if (start < 0 || end < 0) throw new Error('DDL生成処理が見つかりません');
const columns = extraColumn === '--stdin' ? JSON.parse(fs.readFileSync(0, 'utf8')) : [{label: column, sub: 'INT', pk: true, pk_position: 1}];
if (extraColumn && extraColumn !== '--stdin') columns.push({label: extraColumn, sub: 'INT', pk: true, pk_position: 2});
const context = vm.createContext({conn: () => ({kind, odbc_conn_str: odbcConn}), loadKids: async () => columns});
vm.runInContext(source.slice(start, end), context);
context.ddlText('test', ['db:' + database, 'schema:' + schema, 'folder:tables', 'table:' + table])
  .then((ddl) => process.stdout.write(ddl))
  .catch((error) => { process.stderr.write(error.message); process.exitCode = 1; });
