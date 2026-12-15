'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
function section(start, end) {
  const a = source.indexOf(start), b = source.indexOf(end, a);
  assert.ok(a >= 0 && b > a);
  return source.slice(a, b);
}
function fixture() {
  const names = ['name','kind','host','port','database','database_file','user','odbc_conn_str','access_file','oracle_driver','oracle_method','oracle_host','oracle_port','oracle_service','oracle_tns_file','oracle_alias','password'];
  let focused = false;
  const form = { dataset:{}, read_only:{checked:false}, reset(){ for (const key of names) this[key].value=''; this.oracle_method.value='direct'; } };
  for (const name of names) form[name] = {value:'',focus(){focused=true;}};
  const dlg = {open:false,showModal(){this.open=true;},close(){this.open=false;}};
  const save = {dataset:{},disabled:false};
  const result = {textContent:'', dataset:{}, classList:{remove(){}, add(){}}};
  const elements={'#connSave':save,'#connTest':{},'#connTestResult':result};
  const calls=[], messages=[], tabs=[], state={tabs,exp:new Set()};
  const ctx=vm.createContext({form,dlg,T:false,$:id=>elements[id],crypto:{randomUUID:()=> 'new-id'},S:state,
    document:{querySelector:()=>dlg.open ? dlg : null},syncKind(){},setMsg:(...args)=>messages.push(args),
    guard:fn=>fn(),invoke:async(cmd,args)=>{calls.push([cmd,args]);},refreshConns:async()=>calls.push(['refresh']),
    connectConn:async(id)=>calls.push(['connect',id]),newTab:(_title,sql,id)=>tabs.push({sql,conn:id}),
    pk:(id)=>id,loadKids:async(id)=>calls.push(['children',id])});
  vm.runInContext('let connDialogEpoch=0, connFormRevision=0, savingConnection=false;\n'+
    section('function connectionAttributes(', 'function syncKind()')+
    section('function openDialog(c)', '\nasync function delConn(c)')+
    section('function connectionFormConfig()', '\nform.addEventListener')+
    section('\nform.onsubmit = (e) => {','\nasync function refreshConns()'),ctx);
  return {ctx,form,dlg,save,result,calls,messages,tabs,state,focused:()=>focused};
}
const dropAccess=(ctx, paths)=>ctx.openDroppedDatabase(paths.map(path=>({kind:"access",path})));
const submit=()=>({preventDefault(){}});
test('Access drop prepares registration and does not connect until name is saved', async()=>{
  const f=fixture();
  dropAccess(f.ctx, ['C:\\data\\Customers.accdb']);
  assert.equal(f.dlg.open,true); assert.equal(f.form.kind.value,'access');
  assert.equal(f.form.access_file.value,'C:\\data\\Customers.accdb');
  assert.equal(f.form.name.value,''); assert.equal(f.focused(),true); assert.equal(f.calls.length,0);
  f.form.name.value='Customers';
  await f.form.onsubmit(submit());
  assert.deepEqual(f.calls.map(x=>x[0]),['save_connection','refresh','connect','children']);
  assert.match(f.calls[0][1].config.odbc_conn_str,/DBQ=\{C:\\data\\Customers.accdb\}/);
  assert.equal(f.calls[0][1].config.kind,'odbc'); assert.equal(f.calls[0][1].config.name,'Customers');
  assert.equal(f.dlg.open,false); assert.equal(f.tabs[0].conn,'new-id'); assert.equal(f.tabs[0].sql,'');
  assert.equal(f.save.disabled,false);
});
test('drop does not overwrite an existing dialog and rejects multiple Access files',()=>{
  const f=fixture(); f.dlg.open=true; f.form.name.value='Unsaved';
  dropAccess(f.ctx, ['C:\\data\\a.accdb']);
  assert.equal(f.form.name.value,'Unsaved'); assert.equal(f.calls.length,0); assert.equal(f.messages.length,1);
  f.dlg.open=false; dropAccess(f.ctx, ['a.accdb','b.mdb']);
  assert.equal(f.dlg.open,false); assert.equal(f.messages.length,2);
});
test('normal registration after cancelling drop saves without connecting',async()=>{
  const f=fixture(); dropAccess(f.ctx, ['C:\\data\\a.accdb']); f.dlg.close(); f.ctx.openDialog(null);
  assert.equal(f.form.dataset.connectAfterSave,undefined); assert.equal(f.save.dataset.i18n,'save');
  f.form.kind.value='sqlite'; f.form.database_file.value='C:\\data\\a.db'; f.form.name.value='SQLite';
  await f.form.onsubmit(submit()); assert.deepEqual(f.calls.map(x=>x[0]),['save_connection','refresh']);
});
test('failed save keeps dialog open and duplicate submit does not save twice',async()=>{
  const f=fixture(); dropAccess(f.ctx, ['C:\\data\\a.accdb']); f.form.name.value='Access';
  let rejectSave; f.ctx.invoke=(cmd)=>{f.calls.push([cmd]); return new Promise((_resolve,reject)=>{rejectSave=reject;});};
  const first=f.form.onsubmit(submit()); assert.equal(f.save.disabled,true);
  await f.form.onsubmit(submit()); assert.equal(f.calls.length,1);
  rejectSave(new Error('save failed')); await first;
  assert.equal(f.result.textContent,'save failed');
  assert.equal(f.dlg.open,true); assert.equal(f.save.disabled,false); assert.equal(f.tabs.length,0);
});
test('editing an idle MySQL connection saves without a default database and closes the dialog', async () => {
  const f = fixture();
  f.state.open = new Set(['mysql-id']);
  f.ctx.clearDisconnectedConnection = (id) => f.state.open.delete(id);
  f.ctx.openDialog({id:'mysql-id', name:'MySQL', kind:'mysql', host:'localhost', database:''});
  f.form.port.value = '3307';
  await f.form.onsubmit(submit());
  assert.deepEqual(f.calls.map(([command]) => command), ['disconnect', 'save_connection', 'refresh']);
  assert.equal(f.calls[0][1].onlyIfIdle, true);
  assert.equal(f.calls[1][1].config.database, '');
  assert.equal(f.calls[1][1].config.port, 3307);
  assert.equal(f.calls[1][1].password, null);
  assert.equal(f.dlg.open, false);
});
test('editing a connection with an open transaction explains why it cannot save', async () => {
  const f = fixture();
  f.state.open = new Set(['mysql-id']);
  f.state.tx = new Set(['mysql-id']);
  f.ctx.openDialog({id:'mysql-id', name:'MySQL', kind:'mysql', host:'localhost', database:''});
  await f.form.onsubmit(submit());
  assert.equal(f.calls.length, 0);
  assert.match(f.result.textContent, /トランザクション/);
  assert.equal(f.dlg.open, true);
});
test('native file events wait for workspace readiness and route SQL separately from Access',async()=>{
  const listeners={},jobs=[],opened=[],databases=[]; let ready;
  const ctx=vm.createContext({T:{event:{listen:(name,fn)=>{listeners[name]=fn;return Promise.resolve();}}},
    document:{body:{classList:{remove(){},toggle(){}}}},workspaceReady:new Promise(resolve=>{ready=resolve;}),
    guard:fn=>{const job=fn();jobs.push(job);return job;},openSelectedFiles:async(files)=>opened.push(files),
    openDroppedDatabase:files=>databases.push(files),setMsg(){}});
  vm.runInContext(source.slice(source.indexOf('if (T?.event?.listen) {')),ctx);
  const sql=[{id:1,path:'a.sql'}],access=[{kind:'access',path:'a.accdb'}];
  listeners['selected-text-files']({payload:sql}); listeners['selected-database-files']({payload:access});
  assert.equal(opened.length,0); assert.equal(databases.length,0); ready(); await Promise.all(jobs);
  assert.equal(opened[0],sql); assert.equal(databases[0],access);
});

test('SQLite drop registers the file path and connects only after saving the name',async()=>{
  const f=fixture();
  f.ctx.openDroppedDatabase([{kind:'sqlite',path:'C:\\data\\sample.sqlite3'}]);
  assert.equal(f.form.kind.value,'sqlite'); assert.equal(f.form.database_file.value,'C:\\data\\sample.sqlite3');
  assert.equal(f.form.access_file.value,''); assert.equal(f.calls.length,0);
  f.form.name.value='SQLite sample'; await f.form.onsubmit(submit());
  assert.equal(f.calls[0][1].config.kind,'sqlite'); assert.equal(f.calls[0][1].config.database,'C:\\data\\sample.sqlite3');
  assert.deepEqual(f.calls.map(x=>x[0]),['save_connection','refresh','connect','children']);
  assert.equal(f.tabs[0].conn,'new-id');
});
test('mixed Access and SQLite drops are rejected without silently choosing one',()=>{
  const f=fixture();
  f.ctx.openDroppedDatabase([{kind:'access',path:'a.accdb'},{kind:'sqlite',path:'b.db'}]);
  assert.equal(f.dlg.open,false); assert.equal(f.calls.length,0); assert.equal(f.messages.length,1);
});
