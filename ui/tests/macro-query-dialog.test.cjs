const test=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const vm=require('node:vm');

async function setup(kind, choice=async()=> 'update', override) {
  const elements=new Map(),calls=[];
  const $=key=>{if(!elements.has(key)) elements.set(key,{value:'0',selectedIndex:0,textContent:'',open:false,
    showModal(){this.open=true;},close(){this.open=false;},replaceChildren(...children){this.children=children;}});return elements.get(key);};
  let tab={kind};
  const ctx={$,T:true,editor:{value:'SELECT 1'},workspaceReady:Promise.resolve(),curTab:()=>tab,
    SafeSqlI18n:{translate:key=>key},document:{createElement:()=>({})},newTab(){},fileChoice:choice,
    invoke:async(command,args)=>{calls.push([command,args]);if(override) return override(command,args);if(command==='list_macro_queries') return [{name:'q',sql:'SELECT 1'}];}};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../macro-editor.js'),'utf8'),ctx);
  await $('#btnMacroQueries').onclick();
  return {$,calls,setTab:value=>{tab=value;}};
}
test('registered query management refuses macro text',async()=>{
  const f=await setup('macro');f.$('#macroQueryName').value='q';
  await f.$('#macroQueryCreate').onclick();await f.$('#macroQueryUpdate').onclick();
  assert.equal(f.$('#macroQueryStatus').textContent,'macro_query_sql_tab_required');
  assert.ok(!f.calls.some(([command])=>['create_macro_query','update_macro_query'].includes(command)));
});
test('registered query management retains SQL create and update',async()=>{
  const f=await setup('sql');f.$('#macroQueryName').value='q';
  await f.$('#macroQueryCreate').onclick();await f.$('#macroQueryUpdate').onclick();
  assert.ok(f.calls.some(([command])=>command==='create_macro_query'));
  assert.ok(f.calls.some(([command])=>command==='update_macro_query'));
});
test('editing and deleting send the reviewed connection binding',async()=>{
  for(const [button,choice,command] of [['#macroQueryUpdate','update','update_macro_query'],['#macroQueryDelete','delete','delete_macro_query']]) {
    const f=await setup('sql',async()=>choice,async c=>c==='list_macro_queries'?[{name:'q',sql:'SELECT 1',connection_id:'db-b'}]:undefined);
    await f.$(button).onclick();
    const entry=f.calls.find(([name])=>name===command);
    assert.equal(entry[1].expectedConnection,'db-b');
  }
});
test('switching tabs while approving a query update prevents registration',async()=>{
  let finish;
  const f=await setup('sql',()=>new Promise(resolve=>{finish=resolve;}));
  const pending=f.$('#macroQueryUpdate').onclick();
  await new Promise(resolve=>setImmediate(resolve));
  f.setTab({kind:'sql'});finish('update');await pending;
  assert.equal(f.$('#macroQueryStatus').textContent,'macro_query_changed');
  assert.ok(!f.calls.some(([command])=>command==='update_macro_query'));
});
test('deleting a registered query requires confirmation and sends the reviewed definition',async()=>{
  const f=await setup('sql',async()=> 'delete');
  await f.$('#macroQueryDelete').onclick();
  const entry=f.calls.find(([command])=>command==='delete_macro_query');
  assert.equal(entry[1].name,'q');assert.equal(entry[1].expected,'SELECT 1');
  assert.equal(f.$('#macroQueryStatus').textContent,'macro_query_deleted');
  const cancelled=await setup('sql',async()=>null);
  await cancelled.$('#macroQueryDelete').onclick();
  assert.ok(!cancelled.calls.some(([command])=>command==='delete_macro_query'));
});
test('changing selection while deletion is being confirmed prevents deletion',async()=>{
  let finish;const f=await setup('sql',()=>new Promise(resolve=>{finish=resolve;}));
  const pending=f.$('#macroQueryDelete').onclick();await new Promise(resolve=>setImmediate(resolve));
  f.$('#macroQueryList').value='1';finish('delete');await pending;
  assert.equal(f.$('#macroQueryStatus').textContent,'macro_query_changed');
  assert.ok(!f.calls.some(([command])=>command==='delete_macro_query'));
});
test('completed changes remain successful when refreshing the list fails',async()=>{
  for(const [button,choice,command] of [['#macroQueryCreate','update','create_macro_query'],['#macroQueryUpdate','update','update_macro_query'],['#macroQueryDelete','delete','delete_macro_query']]) {
    let reads=0;const f=await setup('sql',async()=>choice,async c=>{if(c==='list_macro_queries') {if(++reads>1) throw new Error('read failed'); return [{name:'q',sql:'SELECT 1'}];}});
    f.$('#macroQueryName').value='q';await f.$(button).onclick();
    assert.ok(f.calls.some(([name])=>name===command));
    assert.equal(f.$('#macroQueryStatus').textContent,'macro_query_refresh_failed_after_change');
    assert.deepEqual(f.$('#macroQueryList').children,[]);
  }
});
