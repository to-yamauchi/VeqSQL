const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');
const source = fs.readFileSync(path.join(__dirname,'..','app.js'),'utf8');
const code = source.slice(source.indexOf('function accessComparisonBefore('),source.indexOf('async function automaticCompare('));
const result = value => ({columns:['id','label'],rows:[[{t:'Int',v:1},{t:'Text',v:value}]],warnings:[],truncated:false});
const outcome = value => ({status:'ok',statement:'SELECT id,label FROM "Access".t ORDER BY id',result:result(value)});
function fixture() {
  const tab = {id:1,conn:'access',outcomes:[outcome('before')]};
  const evidence = {pairs:[]}, messages=[];
  const ctx=vm.createContext({S:{tabs:[tab],conns:[{id:'access',kind:'odbc',database:'sample'}]},evidence,
    checkComparisonWarning(r){if(r.warnings.length)throw Error('warning');},numericWarnings:async()=>[],maskSql:s=>s,hasTopLevelOrderBy:()=>true,
    comparisonSelectCandidate:s=>/^select\b/i.test(s),
    chooseAutomaticComparisonKeys:async()=>({keys:[0],comparison:{},sort:[]}),makeEvidenceOrder:async()=>[],resultTabLabel:()=>({label:'Result'}),resultComment:()=>'',
    renderResults(){},renderChrome(){},setMsg:m=>messages.push(m),invoke(){throw Error('SQL must never run implicitly');}});
  vm.runInContext(code + "\n" + source.slice(source.indexOf("function resultLogEntries("),source.indexOf("async function exportCurrentResult(")),ctx); return {ctx,tab,evidence,messages};
}
test('captured results compare explicit executions without rerunning SELECT',async()=>{
  const {ctx,tab,evidence,messages}=fixture();
  await ctx.captureComparison(tab,'access',[],{},false,false,false);
  assert.equal(evidence.pairs.length,0);assert.match(messages.at(-1),/比較前を記録/);
  const first=tab.outcomes[0].result;tab.outcomes=[outcome('after')];
  await ctx.captureComparison(tab,'access',[],{},false,false,false);
  assert.equal(evidence.pairs.length,1);assert.equal(evidence.pairs[0].before,first);assert.equal(evidence.pairs[0].after,tab.outcomes[0].result);
});
test('two explicit SELECT pairs in one script produce separate comparison pages in SQL order',async()=>{
  const {ctx,tab,evidence}=fixture();
  const orders = value => ({...outcome(value),statement:'SELECT id,label FROM orders ORDER BY id'});
  const products = value => ({...outcome(value),statement:'SELECT id,label FROM products ORDER BY id'});
  const write = statement => ({status:'ok',statement,result:{columns:[],rows:[],affected:1}});
  tab.outcomes = [
    orders('old order'), products('old product'),
    write("UPDATE orders SET label='new order' WHERE id=1"),
    write("UPDATE products SET label='new product' WHERE id=1"),
    orders('new order'), products('new product'),
  ];
  await ctx.captureComparison(tab,'access',[],{},false,false,false);
  assert.equal(evidence.pairs.length,2);
  assert.equal(tab.evidenceIndex,0);
  assert.equal(evidence.pairs[0].before,tab.outcomes[0].result);
  assert.equal(evidence.pairs[0].after,tab.outcomes[4].result);
  assert.equal(evidence.pairs[1].before,tab.outcomes[1].result);
  assert.equal(evidence.pairs[1].after,tab.outcomes[5].result);
});
test('changed source configuration starts a new baseline',async()=>{
  const {ctx,tab,evidence}=fixture();await ctx.captureComparison(tab,'access',[],{},false,false,false);
  ctx.S.conns[0].database='different-file';tab.outcomes=[outcome('new')];
  await ctx.captureComparison(tab,'access',[],{},false,false,false);assert.equal(evidence.pairs.length,0);
});
test('cancelling key selection preserves the previous baseline',async()=>{
  const {ctx,tab,evidence}=fixture();await ctx.captureComparison(tab,'access',[],{},false,false,false);
  const baseline=tab.comparisonBaselines;tab.outcomes=[outcome('after')];ctx.chooseAutomaticComparisonKeys=async()=>null;
  await ctx.captureComparison(tab,'access',[],{},false,false,false);
  assert.equal(evidence.pairs.length,0);assert.equal(tab.comparisonBaselines,baseline);
});
test('replaced results during key selection cannot publish stale comparison',async()=>{
  const {ctx,tab,evidence}=fixture();await ctx.captureComparison(tab,'access',[],{},false,false,false);
  tab.outcomes=[outcome('after')];ctx.chooseAutomaticComparisonKeys=async()=>{tab.outcomes=[];return {keys:[0],comparison:{}};};
  await assert.rejects(ctx.captureComparison(tab,'access',[],{},false,false,false),/変更された/);assert.equal(evidence.pairs.length,0);
});
test('truncated results cannot become a baseline',async()=>{
  const {ctx,tab}=fixture();tab.outcomes[0].result.truncated=true;
  await assert.rejects(ctx.captureComparison(tab,'access',[],{},false,false,false),/切り詰め/);assert.equal(tab.comparisonBaselines,undefined);
});

test('DML outcomes leave the execution message and comparison baseline unchanged',async()=>{
  const {ctx,tab,evidence,messages}=fixture();
  tab.outcomes=[{status:'ok',statement:'INSERT INTO "Target".t SELECT * FROM "Source".t',result:{columns:[],rows:[],affected:1,warnings:[]}}];
  await ctx.captureComparison(tab,'access',[],{},false,false,false);
  assert.equal(evidence.pairs.length,0);assert.equal(messages.length,0);assert.equal(tab.comparisonBaselines,undefined);
});

test('bundled Access only replays results before a write that were not explicitly selected again',()=>{
  const {ctx}=fixture();
  const cfg={kind:'odbc',odbc_conn_str:'Driver={VeqSQL Access Direct};DBQ={C:/fixture.accdb};'};
  const before={...outcome('before'),statement:'SELECT * FROM [vqs_change]'};
  const other={...outcome('before'),statement:'SELECT id FROM other'};
  const write={status:'ok',statement:'INSERT INTO [vqs_change] VALUES (104, 1200)',result:{columns:[],rows:[]}};
  assert.deepEqual(Array.from(ctx.accessComparisonBefore([before,other,write,other],cfg)),[before]);
  assert.equal(ctx.accessComparisonBefore([before,write,before],cfg).length,0);
  assert.equal(ctx.accessComparisonBefore([write,before],cfg).length,0);
  assert.equal(ctx.accessComparisonBefore([before,write],{kind:'sqlite'}).length,0);
});
