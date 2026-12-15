const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

function setup(invoke) {
  const elements = new Map(), opened = [], messages=[];
  const $ = key => {
    if (!elements.has(key)) elements.set(key, {hidden:true,textContent:'',children:[],value:'',open:false,
      replaceChildren(...children){this.children=children;},addEventListener(name,fn){this['on_'+name]=fn;},click(){this.clicked=true;},
      showModal(){this.open=true;},close(){this.open=false;},focus(){}});
    return elements.get(key);
  };
  let menu=[]; const tab={kind:'sql',conn:'db',title:'Inventory'}, context = {$,T:true,workspaceReady:Promise.resolve(),invoke:async(c,a)=>c==='list_macro_file_links'?[]:invoke(c,a),curTab:()=>tab,
    S:{tabs:[tab],activeConn:'db'},editor:{value:'SELECT 1'},setMsg(...args){messages.push(args);},selectTab(){},
    SafeSqlI18n:{translate:key=>key},document:{createElement:()=>({})},
    showMenu:(_x,_y,items)=>{menu=items;},newTab:(...args)=>opened.push(args)};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../macro-query-sidebar.js'),'utf8'),context);
  return {$,opened,messages,tab,context,menu:()=>menu,api:context.VeqSqlMacroQuerySidebar};
}
const tick=()=>new Promise(resolve=>setImmediate(resolve));

test('language change immediately replaces stale sidebar statuses while refresh is pending',async()=>{
  const pending=[];const f=setup(()=>new Promise(resolve=>pending.push(resolve)));
  f.api.setEnabled(true);await tick();
  f.$('#macroQuerySidebarStatus').textContent='old language';f.$('#macroFileSidebarStatus').textContent='old language';
  f.$('#languageSelect').on_change();
  assert.equal(f.$('#macroQuerySidebarStatus').textContent,'legacy_6dc96d99ab72');
  assert.equal(f.$('#macroFileSidebarStatus').textContent,'legacy_6dc96d99ab72');
  await tick();pending.at(-1)([]);await tick();
  assert.equal(f.$('#macroQuerySidebarStatus').textContent,'macro_query_empty');
});

test('Pro sidebar lists names safely and opens the latest SQL',async()=>{
  let sql='SELECT 1';
  const f=setup(async()=>[{name:'<query>',sql}]);
  f.api.setEnabled(true);await tick();
  assert.equal(f.$('#macroQuerySection').hidden,false);
  const button=f.$('#macroQuerySidebarList').children[0];
  assert.equal(button.textContent,'<query>');
  sql='SELECT 2';await button.onclick();
  assert.deepEqual(f.opened[0],['<query>','SELECT 2','db']);
});

test('stale responses and disabled edition never restore the list',async()=>{
  const pending=[];const f=setup(()=>new Promise(resolve=>pending.push(resolve)));
  f.api.setEnabled(true);await tick();
  const later=f.api.refresh();await tick();
  pending[1]([{name:'new',sql:'SELECT 2'}]);await later;
  pending[0]([{name:'old',sql:'SELECT 1'}]);await tick();
  assert.equal(f.$('#macroQuerySidebarList').children[0].textContent,'new');
  f.api.setEnabled(false);
  assert.equal(f.$('#macroQuerySection').hidden,true);
  assert.equal(f.$('#macroQuerySidebarList').children.length,0);
});

test('load failure clears old list and reports a retry',async()=>{
  let fail=false;const f=setup(async()=>{if(fail) throw Error('secret');return [{name:'q',sql:'SELECT 1'}];});
  f.api.setEnabled(true);await tick();fail=true;await f.api.refresh();
  assert.equal(f.$('#macroQuerySidebarList').children.length,0);
  assert.equal(f.$('#macroQuerySidebarStatus').textContent,'macro_query_sidebar_error');
});

test('macro links display missing files and are not opened when unavailable',async()=>{
  const elements=new Map(),calls=[];
  const $=key=>{if(!elements.has(key))elements.set(key,{hidden:true,textContent:'',children:[],
    replaceChildren(...c){this.children=c;},addEventListener(){}});return elements.get(key);};
  const ctx={$ ,T:true,workspaceReady:Promise.resolve(),SafeSqlI18n:{translate:key=>key},
    document:{createElement:()=>({})},invoke:async(c,a)=>{calls.push([c,a]);if(c==='list_macro_queries')return [];
      if(c==='list_macro_file_links')return [{path:'C:\\work\\gone.vqm',available:false}];throw Error('Macro file link unavailable');}};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../macro-query-sidebar.js'),'utf8'),ctx);
  ctx.VeqSqlMacroQuerySidebar.setEnabled(true);await tick();
  const button=$('#macroFileSidebarList').children[0];
  assert.match(button.textContent,/⚠/);assert.match(button.title,/macro_file_missing/);
  await button.onclick();
  assert.ok(calls.some(([command])=>command==='open_macro_file_link'));
  assert.equal($('#macroFileSidebarList').children[0].title.includes('macro_file_missing'),true);
  assert.equal($('#macroFileSidebarStatus').textContent,'macro_file_missing');
});

test('registration uses the exact tab name without a naming dialog',async()=>{
 const calls=[];const f=setup(async(c,a)=>{calls.push([c,a]);return c==='list_macro_queries'?[]:undefined;});
 f.api.setEnabled(true);await tick();await f.api.register({kind:'sql',title:'Foreign'});
 assert.ok(!calls.some(([c])=>c==='create_macro_query'));
 await f.api.register(f.tab);assert.equal(f.$('#macroQueryNameDlg').open,false);
 assert.equal(calls.filter(([c])=>c==='create_macro_query').length,1);
 assert.equal(calls.find(([c])=>c==='create_macro_query')[1].name,'Inventory');
 assert.equal(calls.find(([c])=>c==='create_macro_query')[1].sql,'SELECT 1');
 assert.equal(calls.find(([c])=>c==='create_macro_query')[1].connectionId,'db');
 assert.equal(f.messages.at(-1)[3].key,'macro_query_registered');
 assert.equal(f.messages.at(-1)[3].values.name,'Inventory');
});
test('double registration and name collisions never overwrite an existing query',async()=>{
 let release;const calls=[],f=setup(async(c,a)=>{calls.push([c,a]);if(c==='create_macro_query'){await new Promise(r=>release=r);throw Error('Registered query already exists');}return [];});
 f.api.setEnabled(true);await tick();const first=f.api.register(f.tab);await f.api.register(f.tab);release();await first;
 assert.equal(calls.filter(([c])=>c==='create_macro_query').length,1);assert.ok(!calls.some(([c])=>c==='update_macro_query'));
 assert.equal(f.messages.at(-1)[3].key,'macro_query_duplicate');
});
test('sidebar rename submits the reviewed query and keeps errors editable',async()=>{
 const calls=[],f=setup(async(c,a)=>{calls.push([c,a]);if(c==='list_macro_queries')return [{name:'Inventory',sql:'SELECT 1',connection_id:'db1'}];if(c==='rename_macro_query')throw Error('changed');});
 f.api.setEnabled(true);await tick();f.$('#macroQuerySidebarList').children[0].oncontextmenu({preventDefault(){},stopPropagation(){}});
 f.menu().find(m=>m.menuKey==='macro_query_rename').fn();assert.equal(f.$('#macroQueryNewName').value,'Inventory');
 f.$('#macroQueryNewName').value='New Inventory';await f.$('#macroQueryNameSave').onclick();
 const args=calls.find(([c])=>c==='rename_macro_query')[1];assert.deepEqual(JSON.parse(JSON.stringify(args)),{name:'Inventory',expected:'SELECT 1',expectedConnection:'db1',newName:'New Inventory'});
 assert.equal(f.$('#macroQueryNameDlg').open,true);assert.equal(f.$('#macroQueryNameStatus').textContent,'macro_query_rename_error');assert.equal(f.$('#macroQueryNameSave').disabled,false);
});
test('open query and file rename dialogs follow all languages without resubmitting or changing names',async()=>{
 const i18n=require('../i18n.js');
 try {
  for(const kind of ['query','file']) {
   i18n.setLanguage('ja');const calls=[],f=setup(async(c,a)=>{calls.push([c,a]);return c==='list_macro_queries'?[{name:'Original',sql:'SELECT 1'}]:[];});
   f.context.SafeSqlI18n=i18n;
   f.context.invoke=async(c,a)=>{calls.push([c,a]);if(c==='list_macro_queries')return [{name:'Original',sql:'SELECT 1'}];if(c==='list_macro_file_links')return [{path:'C:/macro.vqm',available:true,label:'Original'}];return [];};
   f.api.setEnabled(true);await tick();
   const list=kind==='query'?'#macroQuerySidebarList':'#macroFileSidebarList';
   f.$(list).children[0].oncontextmenu({preventDefault(){},stopPropagation(){}});
   f.menu().find(m=>m.menuKey===(kind==='query'?'macro_query_rename':'macro_file_rename')).fn();
   f.$('#macroQueryNewName').value=' ';await f.$('#macroQueryNameSave').onclick();
   f.$('#macroQueryNewName').value='新しい名前 <raw>';
   for(const language of ['en','zh-CN','ko','es','de','fr','ar','pt-BR','hi','ja']) {
    i18n.setLanguage(language);f.$('#languageSelect').on_change();
    assert.equal(f.$('#macroQueryNameTitle').textContent,i18n.translate(kind==='query'?'macro_query_rename':'macro_file_rename'),language);
    assert.equal(f.$('#macroQueryNameHelp').textContent,i18n.translate(kind==='query'?'macro_query_rename_help':'macro_file_rename_help'),language);
    assert.equal(f.$('#macroQueryNameStatus').textContent,i18n.translate('macro_query_error'),language);
    assert.equal(f.$('#macroQueryNewName').value,'新しい名前 <raw>',language);
    assert.equal(f.$('#macroQueryNameDlg').open,true);
   }
   assert.ok(!calls.some(([name])=>name==='rename_macro_query'||name==='rename_macro_file_link'));
  }
 } finally {i18n.setLanguage('ja');}
});
test('macro display rename keeps the original file path and is cancelled without writes',async()=>{
 const f=setup(async()=>[]),calls=[];f.context.invoke=async(c,a)=>{calls.push([c,a]);return c==='list_macro_file_links'?[{path:'C:/macros/a.vqm',available:true,label:'Display'}]:[];};
 f.api.setEnabled(true);await tick();const button=f.$('#macroFileSidebarList').children[0];assert.equal(button.textContent,'📄 Display');
 button.oncontextmenu({preventDefault(){},stopPropagation(){}});f.menu().find(m=>m.menuKey==='macro_file_rename').fn();
 f.$('#macroQueryNameCancel').onclick();assert.ok(!calls.some(([c])=>c==='rename_macro_file_link'));
 button.oncontextmenu({preventDefault(){},stopPropagation(){}});f.menu().find(m=>m.menuKey==='macro_file_rename').fn();f.$('#macroQueryNewName').value='Other display';await f.$('#macroQueryNameSave').onclick();
 const args=calls.find(([c])=>c==='rename_macro_file_link')[1];assert.equal(args.path,'C:/macros/a.vqm');assert.equal(args.expected,'Display');assert.equal(args.label,'Other display');
 assert.ok(!calls.some(([c])=>/approve|run_|write_text/.test(c)));
});


test('query connection selection displays connection and sends guarded update',async()=>{
  const calls=[];
  let query={name:'orders',sql:'SELECT 1',connection_id:null};
  const f=setup((cmd,args)=>{
    if(cmd==='list_macro_queries')return [query];
    if(cmd==='set_macro_query_connection'){calls.push(args);query={...query,connection_id:args.connectionId};return;}
    return [];
  });
  f.context.S.conns=[{id:'db1',name:'Sales',kind:'sqlite'}];
  f.context.SAVED_RESULTS_ID='saved';
  f.api.setEnabled(true);await tick();
  const item=f.$('#macroQuerySidebarList').children[0];
  item.oncontextmenu({preventDefault(){},stopPropagation(){},clientX:1,clientY:2});
  f.menu().find(x=>x.menuKey==='macro_validation_connection').fn();
  f.menu().find(x=>x.dataText==='Sales (sqlite)').fn();
  await tick();await tick();
  assert.equal(calls.length,1);assert.equal(calls[0].connectionId,'db1');
  assert.equal(calls[0].expectedSql,'SELECT 1');assert.equal(calls[0].expectedConnection,null);
  assert.match(f.$('#macroQuerySidebarList').children[0].textContent,/Sales/);
});

test('query list does not assign a misleading name to an ambiguous connection ID',async()=>{
  const f=setup(async cmd=>cmd==='list_macro_queries'?[{name:'orders',sql:'SELECT 1',connection_id:'duplicate'}]:[]);
  f.context.S.conns=[{id:'duplicate',name:'First'},{id:'duplicate',name:'Second'}];
  f.api.setEnabled(true);await tick();
  const text=f.$('#macroQuerySidebarList').children[0].textContent;
  assert.match(text,/duplicate/);
  assert.doesNotMatch(text,/First|Second/);
});

test('connection refresh updates bound query names and missing IDs',async()=>{
  const f=setup(async cmd=>cmd==='list_macro_queries'?[{name:'orders',sql:'SELECT 1',connection_id:'db1'}]:[]);
  f.context.S.conns=[{id:'db1',name:'Before'}];f.api.setEnabled(true);await tick();
  assert.match(f.$('#macroQuerySidebarList').children[0].textContent,/Before/);
  f.context.S.conns=[{id:'db1',name:'After'}];await f.api.refresh();
  assert.match(f.$('#macroQuerySidebarList').children[0].textContent,/After/);
  f.context.S.conns=[];await f.api.refresh();
  assert.match(f.$('#macroQuerySidebarList').children[0].textContent,/db1/);
});

test('application connection refresh requests a query-list refresh after updating connections',async()=>{
  const app=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const fn=app.slice(app.indexOf('async function refreshConns()'),app.indexOf('// ---------------- テーマ・分割バー・初期化'));
  let observed;const S={conns:[]};
  const ctx=vm.createContext({S,invoke:async()=>[{id:'db1',name:'After'}],renderTree(){},renderChrome(){},
    VeqSqlMacroQuerySidebar:{refresh(){observed=S.conns[0].name;}}});
  vm.runInContext(fn+'\nglobalThis.runRefresh=refreshConns;',ctx);
  await ctx.runRefresh();assert.equal(observed,'After');
});
