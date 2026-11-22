const test=require('node:test'), assert=require('node:assert/strict'), fs=require('node:fs'), path=require('node:path'), vm=require('node:vm');
const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
const section=(start,end)=>source.slice(source.indexOf(start),source.indexOf(end,source.indexOf(start)));
function runFixture(confirm){
  const calls=[], tab={conn:'a',outcomes:[]}, S={tabs:[tab],open:new Set(['a','b']),tx:new Set(),txUncertain:new Set(),conns:[{id:'a',name:'Target'},{id:'b',name:'Source'}]};
  const preview={token:'server-only-token',target_id:'a',target_name:'Target',table:'t',operation:'insert',rows:2,before:null,after:{columns:['id'],rows:[[{t:'Int',v:1}],[{t:'Int',v:2}]]}};
  const context=vm.createContext({S,curTab:()=>tab,editor:{value:'INSERT INTO Target.t(id) SELECT id FROM Source.t',selectionStart:0,selectionEnd:0},runningTabs:new WeakSet(),runningTransactions:new Set(),isPostgresTab:()=>false,isMssqlTab:()=>false,isMysqlTab:()=>false,maskSql:s=>s,findParams:()=>[],setMsg(){},renderChrome(){},renderResults(){},$:(s)=>s==='#federatedMode'?{checked:true}:{},guard:fn=>fn(),confirmFederatedUpdate:async p=>confirm(p,tab),invoke:async(cmd,args)=>{
    calls.push({cmd,args});
    if(cmd==='resolve_federated_sources')return['a','b'];
    if(cmd==='prepare_federated_sql')return{preview,connections:[{id:'a',in_transaction:false},{id:'b',in_transaction:false}],outcomes:[]};
    if(cmd==='apply_federated_plan')return{connections:[{id:'a',in_transaction:true},{id:'b',in_transaction:false}],outcomes:[{status:'ok',result:{columns:[],rows:[],affected:2}}]};
    if(cmd==='discard_federated_plan')return;
    throw Error(cmd);
  }});
  vm.runInContext(section('async function run(mode)','\nfunction fmtNum'),context);
  return{context,calls,S,tab};
}
test('declining the update preview sends no write and releases its connections',async()=>{
  const f=runFixture(()=>false);await f.context.run('all');
  assert.deepEqual(f.calls.map(c=>c.cmd),['resolve_federated_sources','prepare_federated_sql','discard_federated_plan']);
  assert.equal(f.S.tx.size,0);assert.equal(f.S.federatedBusy.size,0);
});
test('approval sends only the immutable token and exact count, then waits for commit',async()=>{
  const f=runFixture(()=>true);await f.context.run('all');
  const call=f.calls.find(c=>c.cmd==='apply_federated_plan');assert.ok(call);
  assert.deepEqual(Object.keys(call.args).sort(),['executionId','expectedRows','id','token']);
  assert.equal(call.args.expectedRows,2);assert.equal(call.args.token,'server-only-token');assert.ok(call.args.executionId.endsWith('-apply'));
  assert.equal(f.S.tx.has('a'),true);assert.equal(f.calls.some(c=>c.cmd==='commit'),false);
});
test('switching the selected connection while confirming cannot send an update',async()=>{
  const f=runFixture((_preview,tab)=>{tab.conn='b';return true;});await f.context.run('all');
  assert.equal(f.calls.some(c=>c.cmd==='apply_federated_plan'),false);
  assert.equal(f.calls.at(-1).cmd,'discard_federated_plan');
});
test('editing SQL after preview prevents applying the old plan',async()=>{
  let f;f=runFixture(()=>{f.context.editor.value='DELETE FROM Target.t WHERE id=1';return true;});await f.context.run('all');
  assert.equal(f.calls.some(c=>c.cmd==='apply_federated_plan'),false);assert.equal(f.calls.at(-1).cmd,'discard_federated_plan');
});
test('changing a used parameter while confirming requires a new preview',async()=>{
  const f=runFixture((_preview,tab)=>{tab.params.x.value='2';return true;});
  f.context.editor.value='INSERT INTO Target.t(id) SELECT id FROM Source.t WHERE id=:x';
  f.context.findParams=()=>['x'];f.context.askParams=async tab=>{tab.params={x:{type:'int',value:'1'}};return[{name:'x',type:'int',value:'1'}];};
  await f.context.run('all');assert.equal(f.calls.some(c=>c.cmd==='apply_federated_plan'),false);
});
test('approved writes keep the cancellable run phase and use the new execution id',async()=>{
  const f=runFixture(()=>true), phases=[];let federated=0;
  f.context.setRunPhase=(_tab,phase,id)=>phases.push({phase,id});f.context.setFederatedRun=()=>federated++;
  await f.context.run('all');
  assert.ok(phases.some(p=>p.phase==='SQL実行・結果待ち'&&p.id?.endsWith('-apply')));assert.equal(federated,2);
});
function dialogFixture(){
  const elements=new Map();
  const element=()=>({children:[],value:'',textContent:'',disabled:false,appendChild(child){this.children.push(child);},replaceChildren(){this.children=[];},focus(){},showModal(){this.open=true;},close(){this.open=false;}});
  const $=selector=>{if(!elements.has(selector))elements.set(selector,element());return elements.get(selector);};
  const context=vm.createContext({$,document:{createElement:element}});
  vm.runInContext(section('function confirmFederatedUpdate(','\nconst numericWarningCache'),context);
  const preview={target_name:'Target',table:'t',operation:'update',rows:2,before:null,after:{columns:['label'],rows:[[{t:'Text',v:'<img src=x onerror=alert(1)>'}]]}};
  return{context,$,preview};
}
test('the preview requires the exact count and renders database text without HTML interpretation',async()=>{
  const {context,$,preview}=dialogFixture(), pending=context.confirmFederatedUpdate(preview);
  const input=$('#federatedExpectedRows'),submit=$('#federatedConfirmApply');
  for(const value of ['', '1','02','2e0','-2']){input.value=value;input.oninput();assert.equal(submit.disabled,true);}
  input.value='2';input.oninput();assert.equal(submit.disabled,false);
  const table=$('#federatedAfter').children[0];assert.equal(table.children[1].children[0].children[0].textContent,'<img src=x onerror=alert(1)>');
  $('#federatedConfirmForm').onsubmit({preventDefault(){}});assert.equal(await pending,true);
});
test('Escape cancels the update confirmation',async()=>{
  const {context,$,preview}=dialogFixture(), pending=context.confirmFederatedUpdate(preview);
  $('#federatedConfirmDlg').oncancel({preventDefault(){}});assert.equal(await pending,false);
});
