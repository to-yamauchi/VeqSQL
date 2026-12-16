'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const source = fs.readFileSync(path.join(__dirname, '../app.js'), 'utf8');
const section = source.slice(source.indexOf('const connectionTreeRefreshes'), source.indexOf('async function connectConn'));
const pk = (id, path) => id + '/' + path.map(encodeURIComponent).join('/');
const db = ['db:main'], tables = [...db, 'folder:tables'], table = [...tables, 'table:kept'];
const old = [...tables, 'table:removed'];
const branch = (key) => ({key, expandable:true});
const leaf = (key) => ({key, expandable:false});
const otherRows = [leaf('other-unchanged')];

function setup() {
  const cid = 'a', id = path => pk(cid,path);
  const nodes = new Map([
    [id([]),[branch(db.at(-1))]],
    [id(db),[branch(tables.at(-1))]],
    [id(tables),[branch(table.at(-1)),branch('table:added')]],
    [id(table),[leaf('column:new')]]
  ]);
  const calls = [], invalidated = [];
  const S = {
    open:new Set(['a','b']), busy:new Set(), tx:new Set(['a']), txUncertain:new Set(),
    tabs:[], exp:new Set([id([]),id(db),id(tables),id(table),id(old)]),
    kids:new Map([[id(tables),[branch(old.at(-1))]],[id(old),[leaf('column:removed')]],[pk('b',[]),otherRows]]),
    treeLimits:new Map([[id(old),2000],[pk('b',[]),3000]])
  };
  const context = vm.createContext({
    S, pk, pendingBackgroundMetadata:new Map(), runningTransactions:new Set(), runningTabs:new WeakSet(), schemaRevision:new Map(),
    renderTree(){}, setMsg(){}, identifierDialect:()=> 'mysql', invalidateSchema:id=>invalidated.push(id),
    invoke:async(command,{id,path})=>{
      calls.push([command,id,pk(id,path)]);
      const rows = nodes.get(pk(id,path));
      if(!rows) throw Error('Unexpected branch');
      return rows;
    }
  });
  vm.runInContext(section,context);
  return {S, id, nodes, calls, invalidated, context, refresh:()=>vm.runInContext('refreshConnectionTree("a")',context)};
}

test('refreshes the selected connection and expanded descendants without changing its transaction', async()=>{
  const x=setup();
  await x.refresh();
  assert.deepEqual(x.calls.map(x=>x.slice(0,2)),Array(4).fill(['list_children','a']));
  assert.equal(x.S.kids.get(x.id(tables))[1].key,'table:added');
  assert.equal(x.S.kids.get(x.id(table))[0].key,'column:new');
  assert.equal(x.S.kids.has(x.id(old)),false);
  assert.equal(x.S.treeLimits.has(x.id(old)),false);
  assert.equal(x.S.kids.get(pk('b',[])),otherRows);
  assert.equal(x.S.treeLimits.get(pk('b',[])),3000);
  assert.equal(x.S.tx.has('a'),true);
  assert.deepEqual(x.invalidated,['a']);
});

test('keeps prior metadata when refresh fails or is superseded by a disconnection', async()=>{
  const x=setup(), before=x.S.kids.get(x.id(tables));
  x.nodes.delete(x.id(db));
  await assert.rejects(x.refresh(),/Unexpected branch/);
  assert.equal(x.S.kids.get(x.id(tables)),before);
  assert.deepEqual(x.invalidated,[]);
  let complete;
  x.context.invoke=()=>new Promise(resolve=>{complete=resolve;});
  const pending=x.refresh();
  await Promise.resolve();
  x.S.open.delete('a');
  complete([branch(db.at(-1))]);
  await pending;
  assert.equal(x.S.kids.get(x.id(tables)),before);
  assert.deepEqual(x.invalidated,[]);
});
