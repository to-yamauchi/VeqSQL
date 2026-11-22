'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
const section = (start, end) => source.slice(source.indexOf(start), source.indexOf(end, source.indexOf(start)));

function fixture() {
  const names = ['name','kind','host','port','database','database_file','user','odbc_conn_str','access_file','oracle_driver','oracle_method','oracle_host','oracle_port','oracle_service','oracle_tns_file','oracle_alias'];
  const form = {dataset:{}, read_only:{checked:false}, reset(){ for (const key of names) this[key].value = ''; this.oracle_method.value='direct'; }};
  for (const key of names) form[key] = {value:''};
  form.name.value='test'; form.oracle_method.value='direct';
  const dlg = {open:false, showModal(){this.open=true;}};
  const elements = {'#connSave':{dataset:{},textContent:''}, '#connTest':{disabled:false}, '#connTestResult':{textContent:'',classList:{remove(){}}}};
  const ctx = vm.createContext({form, dlg, $:(id)=>elements[id], crypto:{randomUUID:()=> 'new-id'}, T:false, syncKind(){}});
  vm.runInContext('let connDialogEpoch=0, connFormRevision=0, savingConnection=false;\n' + section('function connectionAttributes(', 'function syncKind()') + section('function openDialog(c)', '\nasync function delConn(c)') + section('function connectionFormConfig()', '\nform.addEventListener'), ctx);
  return {ctx, form, dlg};
}

test('AccessファイルをODBC設定に変換し、危険なパスを拒否する', () => {
  const {ctx, form} = fixture(); form.kind.value='access'; form.access_file.value='C:\\日本語\\sample.accdb';
  const config = ctx.connectionFormConfig();
  assert.equal(config.kind, 'odbc');
  assert.equal(ctx.connectionAttributes(config.odbc_conn_str).get('dbq'), 'C:\\日本語\\sample.accdb');
  assert.equal(ctx.connectionAttributes(config.odbc_conn_str).get('safesql_mode'), 'access');
  form.access_file.value='C:\\data;unexpected.accdb'; assert.throws(() => ctx.connectionFormConfig());
});

test('Oracle直接指定とtnsnames.oraの両方式を保存・再編集できる', () => {
  const {ctx, form} = fixture(); form.kind.value='oracle'; form.oracle_driver.value='Oracle in instantclient_23_26';
  form.oracle_host.value='db.example.com'; form.oracle_service.value='FREEPDB1';
  const direct = ctx.connectionFormConfig(), attrs = ctx.connectionAttributes(direct.odbc_conn_str);
  assert.equal(attrs.get('dbq'), '//db.example.com:1521/FREEPDB1');
  ctx.openDialog(direct); assert.equal(form.kind.value,'oracle'); assert.equal(form.oracle_host.value,'db.example.com');
  form.oracle_method.value='tns'; form.oracle_tns_file.value='C:\\oracle\\tnsnames.ora'; form.oracle_alias.value='PROD';
  const tns = ctx.connectionFormConfig(); ctx.openDialog(tns);
  assert.equal(form.oracle_method.value,'tns'); assert.equal(form.oracle_tns_file.value,'C:\\oracle\\tnsnames.ora'); assert.equal(form.oracle_alias.value,'PROD');
  form.oracle_alias.value='PROD;PWD=x'; assert.throws(() => ctx.connectionFormConfig());
});

test('従来のAccess接続を再編集でき、追加ODBC属性がある場合は原文を保持する', () => {
  const {ctx, form} = fixture();
  const old = {kind:'odbc', name:'old', database:'', odbc_conn_str:'Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=C:\\data\\a.accdb;'};
  ctx.openDialog(old); assert.equal(form.kind.value,'access'); assert.equal(form.access_file.value,'C:\\data\\a.accdb');
  const advanced = {...old, odbc_conn_str:old.odbc_conn_str + 'ExtendedAnsiSQL=1;'};
  ctx.openDialog(advanced); assert.equal(form.kind.value,'odbc'); assert.equal(ctx.connectionFormConfig().odbc_conn_str, advanced.odbc_conn_str);
});
