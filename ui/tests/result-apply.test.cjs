const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
const code=source.slice(source.indexOf('function setupResultApply()'),source.indexOf('// Compare only captured results.'))+'\nsetupResultApply();';
function fixture(){
  const result={columns:['id','label'],rows:[[{t:'Int',v:1},{t:'Text',v:'before'}]],truncated:false};
  let current={conn:'source',rtab:0,outcomes:[{status:'ok',connectionId:'source',result}]};
  const S={conns:[{id:'source',name:'Source',kind:'sqlite'},{id:'target',name:'Target',kind:'sqlite'}],open:new Set(['source','target']),tx:new Set(),txUncertain:new Set(),tabs:[current]};
  const elements=new Map(),calls=[];
  const $=id=>{if(!elements.has(id))elements.set(id,{value:'',hidden:false,disabled:false,open:false,querySelectorAll:()=>[],focus(){},showModal(){this.open=true;},close(){this.open=false;}});return elements.get(id);};
  $('#applyTarget').value='target';$('#applyOperation').value='update';
  $('#applyKeys').querySelectorAll=()=>[{value:'0'}];
  const ctx=vm.createContext({$,S,guard:fn=>fn(),curTab:()=>current,runningTabs:new WeakSet(),runningTransactions:new Set(),hasForeignResults:()=>false,
    numericWarnings:async()=>[],checkComparisonWarning(){},esc:s=>s,setMsg(){},renderChrome(){},renderResults(){},setRunPhase(){},setRunKind(){},finishRunPhase(){},metadataForConfig:()=>({}),
    newTab(){current={conn:'target',outcomes:[]};S.tabs.push(current);},invoke:async(command,args)=>{calls.push({command,args});
      if(command==='prepare_result_apply')return{token:'token1',target_name:'Target',rows:1,sql:'UPDATE t SET label=:veq_1 WHERE id=:veq_0'};
      if(command==='apply_result_plan')return{outcomes:[{status:'ok',result:{affected:1}}],in_transaction:true,transaction_state_uncertain:false};}});
  vm.runInContext(code,ctx);return{$,S,result,calls,ctx};
}
test('preview captures rows and invalidating input discards its server token',async()=>{
  const {$,result,calls}=fixture();await $('#btnApplyResult').onclick();result.rows[0][1].v='changed';$('#applyTable').value='t';
  await $('#applyResultForm').onsubmit({preventDefault(){}});
  const preview=calls.find(c=>c.command==='prepare_result_apply');assert.equal(preview.args.request.result.rows[0][1].v,'before');
  assert.equal($('#applyConfirm').hidden,false);$('#applyResultForm').oninput();await Promise.resolve();
  assert.equal($('#applyConfirm').hidden,true);assert.equal(calls.at(-1).command,'discard_result_apply');
  await $('#applyConfirm').onclick();assert.equal(calls.filter(c=>c.command==='apply_result_plan').length,0);
});
test('confirm uses the immutable token once and leaves target transaction open',async()=>{
  const {$,S,calls}=fixture();await $('#btnApplyResult').onclick();$('#applyTable').value='t';
  await $('#applyResultForm').onsubmit({preventDefault(){}});
  await $('#applyConfirm').onclick();assert.equal(calls.filter(c=>c.command==='apply_result_plan').length,0);
  $('#applyExpectedRows').value='1';$('#applyExpectedRows').oninput();
  await Promise.all([$('#applyConfirm').onclick(),$('#applyConfirm').onclick()]);
  assert.equal(calls.filter(c=>c.command==='apply_result_plan').length,1);assert.equal(S.tx.has('target'),true);
  assert.equal(calls.some(c=>/commit/.test(c.command)),false);
  assert.equal(calls.find(c=>c.command==='apply_result_plan').args.expectedRows,1);
});
test('cancel discards the plan without sending any write',async()=>{
  const {$,calls}=fixture();await $('#btnApplyResult').onclick();$('#applyTable').value='t';
  await $('#applyResultForm').onsubmit({preventDefault(){}});await $('#applyCancel').onclick();
  assert.equal(calls.at(-1).command,'discard_result_apply');assert.equal(calls.some(c=>c.command==='apply_result_plan'),false);
});
