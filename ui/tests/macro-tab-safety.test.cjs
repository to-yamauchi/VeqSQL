const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const source = fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');

test('macro and unknown tabs cannot enter any SQL execution path',async()=>{
  const start=source.indexOf('async function run(mode)');
  const end=source.indexOf('\nfunction fmtNum',start);
  const calls=[], messages=[];
  const tab={kind:'macro',conn:'db'};
  const c=vm.createContext({curTab:()=>tab,setMsg:message=>messages.push(message),invoke:(...args)=>calls.push(args)});
  vm.runInContext(source.slice(start,end),c);
  for(const mode of ['all','sel','stmt','explain']) await c.run(mode);
  tab.kind='unexpected'; await c.run('all');
  assert.equal(calls.length,0);
  assert.equal(messages.length,5);
});

test('macro and legacy SQL kinds are persisted explicitly',()=>{
  const start=source.indexOf('function workspaceTab('), end=source.indexOf('\nfunction queryTitle(',start);
  const c=vm.createContext({}); vm.runInContext(source.slice(start,end),c);
  assert.equal(c.workspaceTab({kind:'macro'}).kind,'macro');
  assert.equal(c.workspaceTab({}).kind,'sql');
});
