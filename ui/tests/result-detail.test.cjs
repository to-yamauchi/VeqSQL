const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const source=fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
test('Arabic DB diagnostic is isolated and escaped without changing its text',()=>{
 const esc=s=>String(s).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;').replaceAll("'",'&#39;');
 const i18n=require('../i18n.js'),ctx=vm.createContext({esc,SafeSqlI18n:i18n});
 vm.runInContext(source.slice(source.indexOf('function errorMessageHtml('),source.indexOf('const sleep =')),ctx);
 const detail='database error: <img src=x> مرحبا & raw',message='SQLエラー: SQLの実行に失敗しました: '+detail;
 try {
  i18n.setLanguage('ar');const html=ctx.errorMessageHtml(message);
  assert.ok(html.includes('<bdi dir="auto">'+esc(detail)+'</bdi>'));assert.ok(!html.includes('<img'));
  for(const prefix of ['SQLエラー: SQL Serverの操作に失敗しました: ', 'SQLエラー: 数値の読み取りに失敗しました: ', 'SQLエラー: バイナリの読み取りに失敗しました: ', 'SQLエラー: 値の読み取りに失敗しました: ', 'SQLエラー: 保存した結果のSQLite操作に失敗しました: ']) {
   assert.ok(ctx.errorMessageHtml(prefix+detail).includes('<bdi dir="auto">'+esc(detail)+'</bdi>'),prefix);
  }
  const rtlDetail='خطأ <raw> 123';assert.ok(ctx.errorMessageHtml('SQLエラー: SQLの実行に失敗しました: '+rtlDetail).includes('<bdi dir="auto">'+esc(rtlDetail)+'</bdi>'));
  const unknown='DB raw <img> رسالة';assert.equal(ctx.errorMessageHtml(unknown),esc(unknown));
  i18n.setLanguage('en');assert.equal(ctx.errorMessageHtml(message),esc(i18n.translateText(message)));
 } finally {i18n.setLanguage('ja');}
});
function helpers(extra={}) { const ctx=vm.createContext(extra);vm.runInContext(source.slice(source.indexOf('function updateCellOverflow('),source.indexOf('function renderResults()')),ctx);return ctx; }
test('long text previews are bounded and escaped without changing source data',()=>{
 const esc=s=>String(s).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;').replaceAll("'",'&#39;');
 const ctx=vm.createContext({esc});vm.runInContext(source.slice(source.indexOf('function cell('),source.indexOf('const GRID_ROW_HEIGHT')),ctx);
 const text="<img src=x onerror=alert('x')>\n"+'長文😀'.repeat(1000),v={t:'Text',v:text};
 const html=ctx.cell(v,3);assert.ok(html.length<650);assert.ok(html.includes('data-long-cell'));assert.ok(html.includes('…'));assert.ok(html.includes('&lt;img'));assert.ok(!html.includes('<img'));assert.equal(v.v,text);
 assert.match(ctx.cell({t:'Text',v:'short'},0),/hidden/);
 assert.match(ctx.cell({t:'Text',v:'日本語 <raw>'},0),/<span class="cell-preview" dir="auto">日本語 &lt;raw&gt;<\/span>/);
 assert.match(ctx.cell({t:'Text',v:'مرحبا (123)'},0),/<span class="cell-preview" dir="auto">مرحبا \(123\)<\/span>/);
});
test('full text popup uses textContent and warns about incomplete source results',()=>{
 const elements={},$=s=>elements[s]??={showModal(){this.open=true;}};const ctx=helpers({$});
 const text="<script>alert('x')</script>"+'全文'.repeat(20000);
 ctx.showCellText({t:'Text',v:text},'body · #1',{truncated:true,warnings:[]});
 assert.equal($('#cellTextValue').textContent,text);assert.equal($('#cellTextValue').innerHTML,undefined);assert.equal($('#cellTextDlg').open,true);assert.ok($('#cellTextNotice').textContent.length);
 ctx.showCellText({v:'-- تعليق\nSELECT 1'},'SQL',{},'ltr');assert.equal($('#cellTextValue').dir,'ltr');
 ctx.showCellText({t:'Text',v:'next'},'next',{warnings:[]});assert.equal($('#cellTextNotice').textContent,'');
 assert.equal($('#cellTextValue').dir,'auto');
});
test('execution plans use a dedicated text view and paginate without querying the database',()=>{
 const elements={};const panel={querySelector:s=>elements[s]??={}};
 const wrap={classList:{add:s=>assert.equal(s,'plan-view')},appendChild:p=>assert.equal(p,panel)};
 const ctx=helpers({document:{createElement:()=>panel}}),info={};
 const rows=Array.from({length:101},(_,i)=>[{t:'Text',v:i===0?'{"Plan":{"Node":"scan","text":"<script>literal</script>"}}':`plan ${i}`}]);
 ctx.renderExecutionPlan({result:{columns:['QUERY PLAN'],rows,elapsed_ms:12}},wrap,info);
 assert.match(elements.pre.textContent,/"Plan": \{/);assert.match(elements.pre.textContent,/<script>literal/);assert.doesNotMatch(elements.pre.textContent,/plan 100/);assert.equal(elements.pre.innerHTML,undefined);assert.equal(elements['.plan-prev'].disabled,true);
 elements['.plan-next'].onclick();assert.equal(elements.pre.textContent,'plan 100');assert.equal(elements['.plan-next'].disabled,true);elements['.plan-prev'].onclick();assert.match(elements.pre.textContent,/"Plan"/);assert.equal(rows.length,101);
});
test('a short value clipped by actual column width also exposes the full text button',()=>{
 const button={hidden:true};helpers().updateCellOverflow({querySelectorAll:()=>[{querySelector:s=>s==='.cell-preview'?{scrollWidth:150,clientWidth:80}:button}]});assert.equal(button.hidden,false);
});
test('saved result timestamp uses the selected application language',async()=>{
 const notice={},saved='2025-04-05T12:34:56Z';let shown;
 const ctx=vm.createContext({invoke:async()=>({sql:'-- تعليق\nSELECT 1',saved_at:saved,elapsed_ms:null}),
  SafeSqlI18n:{getLanguage:()=> 'de',translate:(key,values)=>key==='saved_result_saved_time'?values.date:key},
  showCellText(...args){shown=args;},$:()=>notice});
 vm.runInContext(source.slice(source.indexOf('async function showSavedResultInfo('),source.indexOf('function setupSavedResults()')),ctx);
 await ctx.showSavedResultInfo(['table:sample']);
 assert.equal(notice.textContent,new Date(saved).toLocaleString('de'));
 assert.equal(shown[0].v,'-- تعليق\nSELECT 1');assert.equal(shown[3],'ltr');
});

test('result time follows the selected result and clears for logs, failures and unknown durations',()=>{
 const elapsed={},total={},tab={id:7,logActive:false,rtab:0,evidenceIndex:null,outcomes:[{status:'ok',result:{columns:[],rows:[],affected:1,elapsed_ms:1250,warnings:[]}},{status:'err',message:'denied'}]};
 const tabs={innerHTML:'',appendChild(){}},wrap={innerHTML:'',classList:{remove(){}},insertAdjacentHTML(){}};
 const ctx=vm.createContext({curTab:()=>tab,$:s=>({'#resElapsed':elapsed,'#resTotalElapsed':total,'#resTabs':tabs,'#gridWrap':wrap,'#resInfo':{}}[s]),document:{createElement:()=>({})},evidence:{pairs:[]},esc:String,errorMessageHtml:String,renderChrome(){}});
 vm.runInContext('let gridFrame=0,gridActive=null;'+source.slice(source.indexOf('function renderResults()'),source.indexOf('function renderEvidence(')),ctx);
 ctx.renderResults();assert.equal(total.textContent,'合計: 不明');assert.equal(elapsed.hidden,false);assert.match(elapsed.textContent,/1[,\s]?250 ms$/);
 tab.rtab=1;ctx.renderResults();assert.equal(elapsed.hidden,true);assert.equal(elapsed.textContent,'');
 tab.rtab=0;tab.logActive=true;ctx.renderResults();assert.equal(elapsed.hidden,true);
 tab.logActive=false;tab.outcomes[0].result.elapsed_ms=0;ctx.renderResults();assert.equal(elapsed.textContent,'実行時間: 0 ms');
 tab.outcomes[0].executionPlan=true;ctx.renderResults();assert.equal(elapsed.textContent,'計画取得時間: 0 ms');
 delete tab.outcomes[0].result.elapsed_ms;ctx.renderResults();assert.equal(elapsed.hidden,true);
 tab.outcomes=[{status:'ok',result:{columns:[],rows:[],affected:1,elapsed_ms:25}},{status:'ok',result:{columns:[],rows:[],affected:1,elapsed_ms:75}}];
 ctx.renderResults();assert.equal(elapsed.textContent,'実行時間: 25 ms');assert.equal(total.textContent,'合計: 100 ms');
 tab.rtab=1;ctx.renderResults();assert.equal(elapsed.textContent,'実行時間: 75 ms');assert.equal(total.textContent,'合計: 100 ms');
 ctx.SafeSqlI18n={getLanguage:()=> 'de',translate:key=>key};
 tab.rtab=0;tab.outcomes=[{status:'ok',result:{columns:[],rows:[],affected:1,elapsed_ms:1250}}];ctx.renderResults();
 assert.equal(elapsed.textContent,`elapsed_time: ${(1250).toLocaleString('de')} ms`);
 assert.equal(total.textContent,`total_elapsed_time: ${(1250).toLocaleString('de')} ms`);
 tab.outcomes=[];ctx.renderResults();assert.equal(elapsed.textContent,'');assert.equal(total.hidden,true);
});

test('query tab colors distinguish running, warnings and errors while untouched tabs keep their state',()=>{
 const running=new WeakSet(),ctx=vm.createContext({runningTabs:running});
 vm.runInContext(source.slice(source.indexOf('function queryTabStatus('),source.indexOf('function renderChrome(')),ctx);
 const idle={outcomes:[]},good={outcomes:[{status:'ok',result:{warnings:[]}}]},warn={outcomes:[{status:'ok',result:{warnings:['notice']}}]},err={outcomes:[{status:'err'}]};
 assert.equal(ctx.queryTabStatus(idle),'');assert.equal(ctx.queryTabStatus(good),'');assert.equal(ctx.queryTabStatus(warn),'warning');assert.equal(ctx.queryTabStatus(err),'error');
 running.add(err);assert.equal(ctx.queryTabStatus(err),'running');running.delete(err);assert.equal(ctx.queryTabStatus(err),'error');
 assert.equal(ctx.queryTabStatus({outcomes:[{status:'ok',result:{truncated:true}}]}),'warning');
});
