const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
const code = source.slice(source.indexOf('async function recordAutomaticWriteComparisons('), source.indexOf('// Compare results that have already been captured.'));
const makePair = () => ({statement:'UPDATE item SET value=2 WHERE id=1',before:{rows:[[1,1]]},after:{rows:[[1,2]]},keys:[0],comparison:{}});
function fixture(makeOrder=async()=>[]) {
  const tab={id:1,conn:'db',outcomes:[{status:'ok'}],logActive:true};
  const evidence={pairs:[]}, S={tabs:[tab],tx:new Set(['db']),txUncertain:new Set()};
  const ctx=vm.createContext({S,evidence,makeEvidenceOrder:makeOrder,resultComment:()=>'',resultLogEntries:()=>[]});
  vm.runInContext(code,ctx);
  return {ctx,tab,evidence,S};
}
test('write evidence is created from captured results without another SQL execution',async()=>{
  const {ctx,tab,evidence}=fixture(); const pair=makePair();
  await ctx.recordAutomaticWriteComparisons(tab,'db',[pair],{connection:'Demo'});
  assert.equal(evidence.pairs.length,1); assert.equal(evidence.pairs[0].before,pair.before);
  assert.equal(evidence.pairs[0].after,pair.after); assert.equal(evidence.pairs[0].refreshOutcome,null);
  assert.equal(tab.evidenceIndex,0); assert.equal(tab.logActive,false);
});
test('changing connection during ordering leaves no partial comparison evidence',async()=>{
  let resume; const wait=new Promise(resolve=>{resume=resolve});
  const {ctx,tab,evidence}=fixture(()=>wait);
  const run=ctx.recordAutomaticWriteComparisons(tab,'db',[makePair()],{}); tab.conn='other'; resume([]);
  await assert.rejects(run); assert.equal(evidence.pairs.length,0); assert.equal(tab.logActive,true);
});
test('no evidence is added after the transaction is no longer pending',async()=>{
  const {ctx,tab,evidence,S}=fixture(); S.tx.delete('db');
  await assert.rejects(ctx.recordAutomaticWriteComparisons(tab,'db',[makePair()],{})); assert.equal(evidence.pairs.length,0);
});
test('failed delivery removes only its evidence and preserves other tabs',async()=>{
  const {ctx,tab,evidence,S}=fixture();
  const old={title:'old',before:{rows:[]},after:{rows:[]}},other={title:'other',before:{rows:[]},after:{rows:[]}};evidence.pairs.push(old);
  const added=await ctx.recordAutomaticWriteComparisons(tab,'db',[makePair()],{});
  evidence.pairs.push(other);const another={id:2,evidenceIndex:2};S.tabs.push(another);
  ctx.removeFailedAutomaticEvidence(added);
  assert.equal(evidence.pairs.length,2);assert.equal(evidence.pairs[0],old);assert.equal(evidence.pairs[1],other);
  assert.equal(tab.evidenceIndex,null);assert.equal(another.evidenceIndex,1);
});
test('SQL execution sends automatic comparison request and shows returned write evidence',async()=>{
  const tab={id:1,conn:'db',outcomes:[],rtab:0};
  const S={tabs:[tab],open:new Set(['db']),tx:new Set(),txUncertain:new Set(),conns:[{id:'db',name:'Demo',kind:'sqlite'}]};
  const pair=makePair(), evidence={pairs:[]}, calls=[], notices=[];
  const context=vm.createContext({S,evidence,T:{core:{Channel:class {}}},curTab:()=>tab,
    editor:{value:pair.statement,selectionStart:0,selectionEnd:0}, runningTabs:new WeakSet(),runningTransactions:new Set(),
    isPostgresTab:()=>false,isMssqlTab:()=>false,isMysqlTab:()=>false,maskSql:s=>s,findParams:()=>[],inlineParameters:(_v,sql)=>({sql,values:new Map()}),
    setMsg:m=>notices.push(m),renderChrome(){},renderResults(){},$:()=>({}),guard:fn=>fn(),
    storedUnverifiedWritePolicy:()=>false,storedAutomaticWriteComparison:()=>true,
    VeqSqlAutomaticWriteResults:{split:result=>({outcomes:result.outcomes.slice(0,1),pairs:[pair]})},
    recordAutomaticWriteComparisons:async (current,id,pairs)=>{assert.equal(current,tab);assert.equal(id,'db');assert.equal(pairs[0],pair); current.evidenceIndex=0;current.logActive=false;},
    invoke:async (cmd,args)=>{calls.push({cmd,args});return {outcomes:[{status:'ok',statement:pair.statement,result:{columns:[],rows:[]}}, {status:'ok',result:pair.before},{status:'ok',result:pair.after}],automatic_comparisons:[{}],comparison_session:'42',comparison_token:'78',in_transaction:true};},
  });
  const runCode=source.slice(source.indexOf('async function run(mode)'),source.indexOf('\nfunction fmtNum'));
  vm.runInContext(runCode,context);
  await context.run('all');
  assert.equal(calls.length,2,notices.join(' | ')); assert.equal(calls[0].args.automaticWrites,true);
  assert.equal(calls[1].cmd,'acknowledge_comparison_delivery');assert.equal(calls[1].args.token,'78');
  assert.equal(tab.outcomes.length,1); assert.equal(tab.evidenceIndex,0); assert.equal(tab.logActive,false);
  assert.ok(S.tx.has('db')); assert.ok(!notices.some(m=>String(m).includes('is not defined')));
});
test('manual comparison is available from the editor menu without a toolbar checkbox',async()=>{
  const html=fs.readFileSync(path.join(__dirname,'..','index.html'),'utf8');
  assert.doesNotMatch(html,/id="autoCompare"/);
  const contextMenu=source.slice(source.indexOf('editor.addEventListener("contextmenu"'),source.indexOf('$("#btnRun").onclick'));
  assert.match(contextMenu,/menuKey:\s*"auto_compare"[^\n]*run\("compare"\)/);
  const tab={id:1,conn:'db',outcomes:[],rtab:0}, S={tabs:[tab],open:new Set(['db']),tx:new Set(),txUncertain:new Set(),conns:[]};
  let captureCount=0, invokeCount=0; const notices=[];
  const ctx=vm.createContext({S,curTab:()=>tab,editor:{value:'SELECT 1',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(),runningTransactions:new Set(),isPostgresTab:()=>false,isMssqlTab:()=>false,isMysqlTab:()=>false,
    maskSql:s=>s,findParams:()=>[],inlineParameters:(_v,sql)=>({sql,values:new Map()}),setMsg:m=>notices.push(m),renderChrome(){},renderResults(){},$:()=>({}),guard:fn=>fn(),
    comparisonSelectCandidate:()=>true,captureComparison:async()=>{captureCount++},accessComparisonBefore:()=>[],invoke:async()=>{invokeCount++;return {outcomes:[{status:'ok',statement:'SELECT 1',result:{columns:['n'],rows:[]}}],in_transaction:false};}});
  vm.runInContext(source.slice(source.indexOf('async function run(mode)'),source.indexOf('\nfunction fmtNum')),ctx);
  await ctx.run('compare'); await ctx.run('compare');
  assert.equal(invokeCount,2,notices.join(' | ')); assert.equal(captureCount,2,notices.join(' | '));
});
test('invalid received comparison clears old results and retains transaction status',async()=>{
  const tab={id:1,conn:'db',outcomes:[{status:'ok',result:{columns:['old'],rows:[]}}],rtab:0,logActive:false,evidenceIndex:0};
  const S={tabs:[tab],open:new Set(['db']),tx:new Set(),txUncertain:new Set(),conns:[]}, notices=[],calls=[];
  const ctx=vm.createContext({S,T:{core:{Channel:class{}}},curTab:()=>tab,editor:{value:'UPDATE t SET n=2',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(),runningTransactions:new Set(),isPostgresTab:()=>false,isMssqlTab:()=>false,isMysqlTab:()=>false,
    maskSql:s=>s,findParams:()=>[],inlineParameters:(_v,sql)=>({sql,values:new Map()}),setMsg:m=>notices.push(m),renderChrome(){},renderResults(){},$:()=>({}),guard:fn=>fn(),
    storedUnverifiedWritePolicy:()=>false,storedAutomaticWriteComparison:()=>true,
    VeqSqlAutomaticWriteResults:{split:()=>{throw Error('invalid comparison')}},
    invoke:async(cmd,args)=>{calls.push({cmd,args});return cmd==='run_sql' ? {outcomes:[],automatic_comparisons:[{}],comparison_session:'42',comparison_token:'56',in_transaction:true} : undefined;}});
  vm.runInContext(source.slice(source.indexOf('async function run(mode)'),source.indexOf('\nfunction fmtNum')),ctx);
  await ctx.run('all');
  assert.equal(tab.outcomes[0].status,'err'); assert.equal(tab.evidenceIndex,null); assert.equal(tab.logActive,true);
  assert.ok(S.tx.has('db')); assert.ok(notices.includes('invalid comparison'));
  assert.ok(S.txUncertain.has('db'));assert.equal(calls[1].cmd,'failed_comparison_requires_rollback');
  assert.equal(calls[1].args.sessionInstance,'42');assert.equal(calls[1].args.token,'56');
});
for (const protectionFails of [false,true]) test(`interrupted comparison transfer keeps UI guarded (protection fails: ${protectionFails})`,async()=>{
  const tab={id:1,conn:'db',outcomes:[{status:'ok',result:{columns:['old'],rows:[]}}],rtab:0,logActive:false,evidenceIndex:0};
  const S={tabs:[tab],open:new Set(['db']),tx:new Set(),txUncertain:new Set(),conns:[]}, calls=[],notices=[];
  const ctx=vm.createContext({S,T:{core:{Channel:class{}}},curTab:()=>tab,editor:{value:'UPDATE t SET n=2',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(),runningTransactions:new Set(),isPostgresTab:()=>false,isMssqlTab:()=>false,isMysqlTab:()=>false,
    maskSql:s=>s,findParams:()=>[],inlineParameters:(_v,sql)=>({sql,values:new Map()}),setMsg:m=>notices.push(m),renderChrome(){},renderResults(){},$:()=>({}),guard:fn=>fn(),
    storedUnverifiedWritePolicy:()=>false,storedAutomaticWriteComparison:()=>true,
    receiveResultChunks:async()=>{throw Error('transfer failed')},
    console:{error(){}},invoke:async(cmd,args)=>{calls.push({cmd,args});if(cmd==='failed_comparison_requires_rollback' && protectionFails)throw Error('guard unavailable');return cmd==='run_sql' ? {outcomes:[],automatic_comparisons:[{}],comparison_session:'91',comparison_token:'92',transfer_id:'transfer',in_transaction:true} : undefined;}});
  vm.runInContext(source.slice(source.indexOf('async function run(mode)'),source.indexOf('\nfunction fmtNum')),ctx);
  await ctx.run('all');
  assert.equal(tab.outcomes[0].status,'err');assert.equal(tab.evidenceIndex,null);assert.equal(tab.logActive,true);
  assert.ok(S.tx.has('db'));assert.ok(S.txUncertain.has('db'));assert.ok(notices.includes('transfer failed'));
  assert.equal(calls[1].cmd,'failed_comparison_requires_rollback');assert.equal(calls[1].args.sessionInstance,'91');
});
for (const remaining of [false,true]) test(`successful automatic rollback preserves reported transaction state: ${remaining}`,async()=>{
  const tab={id:1,conn:'db',outcomes:[],rtab:0},S={tabs:[tab],open:new Set(['db']),tx:new Set(),txUncertain:new Set(),conns:[]};
  const ctx=vm.createContext({S,T:{core:{Channel:class{}}},curTab:()=>tab,editor:{value:'UPDATE t SET n=2',selectionStart:0,selectionEnd:0},
    runningTabs:new WeakSet(),runningTransactions:new Set(),isPostgresTab:()=>false,isMssqlTab:()=>false,isMysqlTab:()=>false,
    maskSql:s=>s,findParams:()=>[],inlineParameters:(_v,sql)=>({sql,values:new Map()}),setMsg(){},renderChrome(){},renderResults(){},$:()=>({}),guard:fn=>fn(),
    storedUnverifiedWritePolicy:()=>false,storedAutomaticWriteComparison:()=>true,receiveResultChunks:async()=>{throw Error('transfer failed')},
    invoke:async(cmd)=>cmd==='run_sql' ? {outcomes:[],automatic_comparisons:[{}],comparison_session:'91',comparison_token:'92',transfer_id:'transfer',in_transaction:true} : remaining});
  vm.runInContext(source.slice(source.indexOf('async function run(mode)'),source.indexOf('\nfunction fmtNum')),ctx);
  await ctx.run('all');
  assert.equal(S.tx.has('db'),remaining);assert.equal(S.txUncertain.has('db'),false);
  assert.match(tab.outcomes[0].message,/ロールバックしました/);
});
