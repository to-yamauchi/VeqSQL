const test=require('node:test'), assert=require('node:assert/strict'), fs=require('node:fs'), path=require('node:path'), vm=require('node:vm');
const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
const section=(start,end)=>source.slice(source.indexOf(start),source.indexOf(end,source.indexOf(start)));
function runFixture(confirm){
  const calls=[], tab={conn:'a',outcomes:[]}, S={tabs:[tab],open:new Set(['a','b']),tx:new Set(),txUncertain:new Set(),conns:[{id:'a',name:'Target'},{id:'b',name:'Source'}]};
  const preview={token:'server-only-token',target_id:'a',target_name:'Target',table:'t',operation:'insert',rows:2,before:null,after:{columns:['id'],rows:[[{t:'Int',v:1}],[{t:'Int',v:2}]]}};
  const context=vm.createContext({S,curTab:()=>tab,editor:{value:'INSERT INTO Target.t(id) SELECT id FROM Source.t',selectionStart:0,selectionEnd:0},runningTabs:new WeakSet(),runningTransactions:new Set(),isPostgresTab:()=>false,isMssqlTab:()=>false,isMysqlTab:()=>false,maskSql:s=>s,findParams:()=>[],setMsg(){},renderChrome(){},renderResults(){},$:(s)=>s==='#federatedMode'?{checked:true}:{},guard:fn=>fn(),confirmFederatedUpdate:async (p,valid,id)=>confirm(p,tab,id),invoke:async(cmd,args)=>{
    calls.push({cmd,args});
    if(cmd==='resolve_federated_sources')return['a','b'];
    if(cmd==='prepare_federated_sql')return{preview,connections:[{id:'a',in_transaction:false},{id:'b',in_transaction:false}],outcomes:[]};
    if(cmd==='apply_federated_plan')return{connections:[{id:'a',in_transaction:true},{id:'b',in_transaction:false}],outcomes:[{status:'ok',result:{columns:[],rows:[],affected:2}}]};
    if(cmd==='discard_federated_plan')return;
    throw Error(cmd);
  }});
  vm.runInContext(source.match(/^const SAVED_RESULTS_.*$/gm).join("\n") + "\n" + section('function inlineParameters(', 'function statementAt(') + "\n" + section('async function run(mode)','\nfunction fmtNum'),context);
  return{context,calls,S,tab,preview};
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
  const element=()=>({children:[],value:'',textContent:'',dataset:{},disabled:false,appendChild(child){this.children.push(child);},replaceChildren(...children){this.children=children;},focus(){},showModal(){this.open=true;},close(){this.open=false;}});
  const $=selector=>{if(!elements.has(selector))elements.set(selector,element());return elements.get(selector);};
  const copied=[];
  const context=vm.createContext({$,document:{createElement:element},clip:value=>{copied.push(value);return Promise.resolve(true);}});
  vm.runInContext(section('let reviewDialogQueue','\nconst numericWarningCache'),context);
  const preview={target_name:'Target',table:'t',operation:'update',rows:2,before:null,after:{columns:['label'],rows:[[{t:'Text',v:'<img src=x onerror=alert(1)>'}]]}};
  return{context,$,preview,copied};
}
test('the preview requires the exact count and renders database text without HTML interpretation',async()=>{
  const {context,$,preview}=dialogFixture(), pending=context.confirmFederatedUpdate(preview);
  await Promise.resolve();
  const input=$('#federatedExpectedRows'),submit=$('#federatedConfirmApply');
  for(const value of ['', '1','02','2e0','-2']){input.value=value;input.oninput();assert.equal(submit.disabled,true);}
  input.value='2';input.oninput();assert.equal(submit.disabled,false);
  const table=$('#federatedAfter').children[0];assert.equal(table.children[1].children[0].children[0].textContent,'<img src=x onerror=alert(1)>');
  assert.equal(table.children[0].children[0].children[0].dir,'auto');
  assert.equal(table.children[1].children[0].children[0].dir,'auto');
  $('#federatedConfirmForm').onsubmit({preventDefault(){}});assert.equal(await pending,true);
});
test('Escape cancels the update confirmation',async()=>{
  const {context,$,preview}=dialogFixture(), pending=context.confirmFederatedUpdate(preview);
  await Promise.resolve();
  $('#federatedConfirmDlg').oncancel({preventDefault(){}});assert.equal(await pending,false);
});
test('unlimited native review still requires the full exact count',async()=>{
  const {context,$,preview}=dialogFixture();
  context.SafeSqlI18n=require('../i18n.js');
  context.SafeSqlI18n.setLanguage('en');
  const pending=context.confirmFederatedUpdate({...preview,native:true,unlimited:true,token:'large',rows:100000,
    before:{columns:['label'],rows:[[{t:'Text',v:'a'}]]}});
  await Promise.resolve();
  assert.match($('#federatedConfirmSummary').textContent,/100000/);
  const input=$('#federatedExpectedRows'),submit=$('#federatedConfirmApply');
  input.value='50';input.oninput();assert.equal(submit.disabled,true);
  input.value='100000';input.oninput();assert.equal(submit.disabled,false);
  $('#federatedConfirmForm').onsubmit({preventDefault(){}});
  assert.equal(await pending,'100000');
  context.SafeSqlI18n.setLanguage('ja');
});
test('normal review omits long attention banners while keeping target and count',async()=>{
  const {context,$,preview}=dialogFixture();
  const pending=context.confirmFederatedUpdate({...preview,operation:'update',native:true,token:'t'});
  await Promise.resolve();
  assert.match($('#federatedConfirmSummary').textContent,/Target/);
  assert.match($('#federatedConfirmSummary').textContent,/2/);
  assert.equal($('#reviewComparisonReason').hidden,true);
  const html=fs.readFileSync(path.join(__dirname,'..','index.html'),'utf8');
  assert.doesNotMatch(html,/id="reviewPreviewNotice"|id="reviewExpiryNote"/);
  $('#federatedConfirmCancel').onclick();await pending;
});
test('federated update review title follows all supported languages',async()=>{
  const {context,$,preview}=dialogFixture();
  context.SafeSqlI18n=require('../i18n.js');
  try {
    for(const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']){
      context.SafeSqlI18n.setLanguage(lang);
      const pending=context.confirmFederatedUpdate({...preview,native:false});
      await Promise.resolve();
      assert.equal($('#federatedConfirmTitle').textContent,context.SafeSqlI18n.translate('execution_review_title'),lang);
      $('#federatedConfirmCancel').onclick();
      assert.equal(await pending,false);
    }
  } finally {context.SafeSqlI18n.setLanguage('ja');}
});
test('native reviews share one dialog and skip an execution that ended while queued',async()=>{
  const {context,$,preview}=dialogFixture();
  const first=context.confirmFederatedUpdate({...preview,native:true,token:'first',statement_index:2});
  const expired=context.confirmFederatedUpdate({...preview,native:true,token:'expired'},()=>false);
  await Promise.resolve();
  assert.equal($('#federatedConfirmDlg').dataset.nativeToken,'first');
  $('#federatedConfirmCancel').onclick();
  assert.equal(await first,false);
  assert.equal(await expired,false);
  assert.equal($('#federatedConfirmDlg').open,false);
});
test('each statement in a batch shows its position and requires its own approval',async()=>{
  const {context,$,preview}=dialogFixture();
  const input=$('#federatedExpectedRows'), submit=$('#federatedConfirmApply');
  const first=context.confirmFederatedUpdate({...preview,native:true,token:'first',statement_index:2,statement_count:4});
  await Promise.resolve();
  assert.equal($('#federatedConfirmTitle').textContent,'実行前確認画面');
  assert.equal($('#federatedStatementProgress').textContent,'SQL 2 / 4');
  input.value='2';input.oninput();
  $('#federatedConfirmForm').onsubmit({preventDefault(){}});
  assert.equal(await first,'2');
  const second=context.confirmFederatedUpdate({...preview,native:true,token:'second',statement_index:4,statement_count:4});
  await Promise.resolve();
  assert.equal($('#federatedConfirmTitle').textContent,'実行前確認画面');
  assert.equal($('#federatedStatementProgress').textContent,'SQL 4 / 4');
  assert.equal(input.value,'');
  assert.equal(submit.disabled,true);
  const dialog=$('#federatedConfirmDlg');
  dialog.onclose();
  assert.equal(dialog.open,true);
  dialog.close();
  dialog.onclose();
  assert.equal(await second,false);
});
test('destructive confirmation copies the exact target and ignores surrounding whitespace',async()=>{
  const {context,$,preview,copied}=dialogFixture();
  const pending=context.confirmFederatedUpdate({...preview,native:true,token:'ddl',statement_index:2,
    operation:'drop',rows:null,object_names:'main."<text>"',table:'DROP TABLE main."<text>";'});
  await Promise.resolve();
  const input=$('#federatedExpectedRows'),submit=$('#federatedConfirmApply');
  input.value='1';input.oninput();assert.equal(submit.disabled,true);
  input.value='DROP';input.oninput();assert.equal(submit.disabled,true);
  input.value='"<text>"';input.oninput();assert.equal(submit.disabled,true);
  const copy=$('#federatedCopyTarget');
  assert.equal(copy.hidden,false);await copy.onclick();
  assert.deepEqual(copied,['main."<text>"']);
  assert.equal(input.value,'"<text>"');
  input.value='  main."<text>"  ';input.oninput();assert.equal(submit.disabled,false);
  assert.equal($('#federatedBefore').children[0].textContent,'DROP TABLE main."<text>";');
  $('#federatedConfirmForm').onsubmit({preventDefault(){}});
  assert.equal(await pending,'main."<text>"');
});

test('unverified review presents unknown impact and requires RUN', async () => {
  const {context, $, preview} = dialogFixture();
  const sql = 'CALL maintain()';
  const pending = context.confirmFederatedUpdate({
    ...preview, native:true, unverified:true, token:'opaque', operation:'unverified',
    statement_index:2, rows:null, table:sql, confirmation:'RUN',
  });
  await Promise.resolve();
  const input = $('#federatedExpectedRows'), submit = $('#federatedConfirmApply');
  assert.match($('#federatedConfirmSummary').textContent, /影響件数は確認できません/);
  assert.equal($('#federatedCopyTarget').hidden, true);
  assert.equal($('#federatedBefore').children[0].textContent, sql);
  input.value = '1'; input.oninput();
  assert.equal(submit.disabled, true);
  input.value = 'RUN'; input.oninput();
  assert.equal(submit.disabled, false);
  $('#federatedConfirmForm').onsubmit({preventDefault() {}});
  assert.equal(await pending, 'RUN');
});
test('native update preview aligns all columns and synchronizes horizontal scrolling',async()=>{
  const {context,$}=dialogFixture();
  const preview={native:true,token:'align',statement_index:1,target_name:'Target',table:'t',operation:'update',rows:1,
    before:{columns:['id','status'],rows:[[{t:'Int',v:7},{t:'Text',v:'Open'}]]},
    after:{columns:['status'],rows:[[{t:'Text',v:'Shipped'}]]}};
  const pending=context.confirmFederatedUpdate(preview);await Promise.resolve();
  const before=$('#federatedBefore'),after=$('#federatedAfter');
  const headers=grid=>grid.children[0].children[0].children[0].children.map(c=>c.textContent);
  assert.deepEqual(headers(before),['id','status']);assert.deepEqual(headers(after),['id','status']);
  const cells=after.children[0].children[1].children[0].children;
  assert.equal(cells[0].textContent,'7');assert.equal(cells[1].className,'changed');
  before.scrollLeft=140;before.onscroll();assert.equal(after.scrollLeft,140);
  after.scrollLeft=40;after.onscroll();assert.equal(before.scrollLeft,40);
  $('#federatedConfirmCancel').onclick();assert.equal(await pending,false);
});

test('insert preview shows matching headers and an empty-row message before the insertion',async()=>{
  const {context,$}=dialogFixture();
  const preview={native:true,token:'insert',statement_index:1,target_name:'Target',table:'orders',operation:'insert',rows:1,
    before:{columns:[],rows:[]},after:{columns:['id','amount','note'],rows:[[{t:'Int',v:9},{t:'Int',v:4500},{t:'Text',v:'<value>'}]]}};
  const pending=context.confirmFederatedUpdate(preview);await Promise.resolve();
  const before=$('#federatedBefore'),after=$('#federatedAfter');
  const headers=grid=>grid.children[0].children[0].children[0].children.map(c=>c.textContent);
  assert.deepEqual(headers(before),['id','amount','note']);assert.deepEqual(headers(after),['id','amount','note']);
  const empty=before.children[0].children[1].children[0];
  assert.equal(empty.className,'review-empty-row');assert.equal(empty.children[0].colSpan,3);
  assert.equal(empty.children[0].textContent,'対象行はありません');
  assert.equal(after.children[0].children[1].children[0].children[2].textContent,'<value>');
  $('#federatedConfirmCancel').onclick();assert.equal(await pending,false);
});

test('native delete preview keeps matching columns and strikes deleted values',async()=>{
  const {context,$}=dialogFixture();
  const preview={native:true,token:'delete',statement_index:1,target_name:'Target',table:'orders',operation:'delete',rows:1,
    before:{columns:['id','name'],rows:[[{t:'Int',v:7},{t:'Text',v:'<deleted>'}]]},after:null};
  const pending=context.confirmFederatedUpdate(preview);await Promise.resolve();
  const before=$('#federatedBefore'),after=$('#federatedAfter');
  const headers=grid=>grid.children[0].children[0].children[0].children.map(c=>c.textContent);
  assert.deepEqual(headers(before),['id','name']);assert.deepEqual(headers(after),['id','name']);
  const cells=after.children[0].children[1].children[0].children;
  assert.equal(cells[0].textContent,'7');assert.equal(cells[1].textContent,'<deleted>');
  assert.ok(cells.every(cell=>cell.className==='deleted-after'));
  before.scrollLeft=90;before.onscroll();assert.equal(after.scrollLeft,90);
  $('#federatedConfirmCancel').onclick();assert.equal(await pending,false);
});

test('unavailable comparison reason is shown as text before approval',async()=>{
  const {context,$,preview}=dialogFixture();
  const pending=context.confirmFederatedUpdate({...preview,native:true,unverified:true,operation:'unverified',rows:null,comparison_reason:'<no key>'});
  await Promise.resolve();
  assert.match($('#reviewComparisonReason').textContent,/<no key>/);
  $('#federatedConfirmCancel').onclick();assert.equal(await pending,false);
});

test('comparison unavailable reason follows the selected language',async()=>{
  const {context,$,preview}=dialogFixture();context.SafeSqlI18n=require('../i18n.js');
  context.SafeSqlI18n.setLanguage('en');
  try {
    const pending=context.confirmFederatedUpdate({...preview,native:true,unverified:true,operation:'unverified',rows:null,comparison_reason:'このSQLは自動比較の対象にできません。'});
    await Promise.resolve();assert.match($('#reviewComparisonReason').textContent,/cannot be compared automatically/);
    $('#federatedConfirmCancel').onclick();assert.equal(await pending,false);
  } finally {context.SafeSqlI18n.setLanguage('ja');}
});
test('production confirmation is required for each reviewed write and targets the supplied connection',async()=>{
  const {context,$,preview}=dialogFixture();
  context.VeqSqlConnectionColors={get:id=>id==='production-db'?{category:'production'}:{category:'test'}};
  const pending=context.confirmFederatedUpdate(preview,()=>true,'production-db'); await Promise.resolve();
  const input=$('#federatedExpectedRows'),submit=$('#federatedConfirmApply'),check=$('#productionWriteConfirmation');
  assert.equal($('#productionWriteConfirmationRow').hidden,false); assert.equal(check.checked,false);
  input.value='2';input.oninput();assert.equal(submit.disabled,true);
  check.checked=true;check.onchange();assert.equal(submit.disabled,false);
  check.checked=false;check.onchange();assert.equal(submit.disabled,true);
  check.checked=true;check.onchange();$('#federatedConfirmForm').onsubmit({preventDefault(){}});assert.equal(await pending,true);
  const next=context.confirmFederatedUpdate(preview,()=>true,'production-db');await Promise.resolve();
  assert.equal(check.checked,false);assert.equal(submit.disabled,true);$('#federatedConfirmCancel').onclick();assert.equal(await next,false);
  const testConnection=context.confirmFederatedUpdate(preview,()=>true,'test-db');await Promise.resolve();
  assert.equal($('#productionWriteConfirmationRow').hidden,true); input.value='2';input.oninput();assert.equal(submit.disabled,false);
  $('#federatedConfirmCancel').onclick();assert.equal(await testConnection,false);
});
test('production review remains required if the connection color changes while SQL is running',async()=>{
  const {context,$,preview}=dialogFixture();
  context.VeqSqlConnectionColors={get:()=>({category:'test'})};
  const pending=context.confirmFederatedUpdate(preview,()=>true,'db',true);await Promise.resolve();
  assert.equal($('#productionWriteConfirmationRow').hidden,false);
  const input=$('#federatedExpectedRows'),submit=$('#federatedConfirmApply');input.value='2';input.oninput();assert.equal(submit.disabled,true);
  $('#federatedConfirmCancel').onclick();assert.equal(await pending,false);
});

test('federated production confirmation uses the actual update target instead of selected connection',async()=>{
  let target;const f=runFixture((_preview,_tab,id)=>{target=id;return false;});
  f.preview.target_id='b';await f.context.run('all');
  assert.equal(f.tab.conn,'a');assert.equal(target,'b');assert.equal(f.calls.some(c=>c.cmd==='apply_federated_plan'),false);
});
test('review separates destination, operation, and count and does not use collapsible sections',async()=>{
  const {context,$,preview}=dialogFixture();
  const pending=context.confirmFederatedUpdate({...preview,target_name:'<DB>',table:'<orders>',operation:'insert',rows:2});await Promise.resolve();
  assert.equal($('#reviewDestination').textContent,'<DB> / <orders>');
  assert.equal($('#reviewOperation').textContent,'INSERT');
  assert.equal($('#reviewCount').textContent,'2\u4ef6');
  const html=fs.readFileSync(path.join(__dirname,'..','index.html'),'utf8');
  const start=html.indexOf('<dialog id="federatedConfirmDlg"'),end=html.indexOf('</dialog>',start);
  assert.doesNotMatch(html.slice(start,end),/<details|<summary/);
  $('#federatedConfirmCancel').onclick();assert.equal(await pending,false);
});
test('unverified operations show unknown count instead of a fabricated table name',async()=>{
  const {context,$,preview}=dialogFixture();
  const pending=context.confirmFederatedUpdate({...preview,native:true,unverified:true,rows:null,operation:'unverified',table:'CALL p()',confirmation:'RUN'});await Promise.resolve();
  assert.equal($('#reviewDestination').textContent,'Target');assert.equal($('#reviewOperation').textContent,'SQL');assert.equal($('#reviewCount').textContent,'\u4e0d\u660e');
  $('#federatedConfirmCancel').onclick();assert.equal(await pending,false);
});
test('large native previews keep all sampled rows, align both scroll directions and retain long values',async()=>{
  const {context,$}=dialogFixture();const columns=Array.from({length:50},(_,i)=>'column_'+i);
  const before=Array.from({length:50},(_,r)=>columns.map((_,c)=>({t:'Text',v:'old_'+r+'_'+c+'x'.repeat(250)})));
  const after=before.map(row=>row.map(v=>({...v})));after[0][0]={t:'Text',v:'new_'+ 'y'.repeat(250)};
  const pending=context.confirmFederatedUpdate({native:true,token:'large-grid',target_name:'Target',table:'large',operation:'update',rows:10000,before:{columns,rows:before},after:{columns,rows:after}});
  await Promise.resolve();const left=$('#federatedBefore'),right=$('#federatedAfter');
  assert.equal(left.children[0].children[0].children[0].children.length,50);
  assert.equal(right.children[0].children[1].children.length,50);
  const changed=right.children[0].children[1].children[0].children[0];assert.match(changed.title,/old_0_0.*\u2192.*new_/);
  left.scrollTop=300;left.scrollLeft=240;left.onscroll();assert.equal(right.scrollTop,300);assert.equal(right.scrollLeft,240);
  right.scrollTop=120;right.onscroll();assert.equal(left.scrollTop,120);
  $('#federatedConfirmCancel').onclick();assert.equal(await pending,false);
});
test('insert preview does not synchronize vertical scrolling with its empty before grid',async()=>{
  const {context,$,preview}=dialogFixture();const pending=context.confirmFederatedUpdate({...preview,native:true,token:'i',operation:'insert',before:{columns:[],rows:[]}});await Promise.resolve();
  const left=$('#federatedBefore'),right=$('#federatedAfter');right.scrollTop=120;right.onscroll();assert.equal(left.scrollTop,0);
  $('#federatedConfirmCancel').onclick();assert.equal(await pending,false);
});
