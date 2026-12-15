const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
const start=source.indexOf('// Remove only the untouched example inserted by older releases;'),end=source.indexOf('async function initializeWorkspace()',start);
assert.ok(start>=0&&end>start);
const context=vm.createContext({});vm.runInContext(source.slice(start,end)+'\nglobalThis.example=legacyDefaultExample; globalThis.restore=restoreWorkspaceTab;',context);
test('only the old untouched automatically inserted example is cleared',()=>{
  const tab=context.restore({kind:'sql',sql:context.example,title:'Query 1'});
  assert.equal(tab.sql,'');assert.equal(tab.savedText,'');assert.equal(tab.title,'Query 1');
});
test('modified SQL, explicitly saved SQL, file-backed and macro content are preserved',()=>{
  for(const tab of [
    {kind:'sql',sql:context.example+'\n-- edited'},
    {kind:'sql',sql:context.example,savedText:context.example},
    {kind:'sql',sql:context.example,filePath:'saved.sql'},
    {kind:'macro',sql:context.example},
    {kind:'sql',sql:'SELECT 1'}
  ]) assert.equal(context.restore(tab).sql,tab.sql);
});
