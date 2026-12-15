const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),vm=require('node:vm');
const source=fs.readFileSync(require('node:path').join(__dirname,'../execution-plan.js'),'utf8');
test('literal plan labels are registered in the shared translation catalog',()=>{
 const ja=require('../locales/ja.json');
 const en=require('../locales/en.json');
 const known=new Set(Object.entries(ja).filter(([key])=>/^legacy_[0-9a-f]{12}$/.test(key)).map(([,value])=>value));
 const pairs=[...source.matchAll(/tr\(\s*["']([^"']+)["']\s*,\s*["']([^"']+)["']\s*\)/g)];
 assert.ok(pairs.length>20);
 for(const [,japanese] of pairs)assert.ok(known.has(japanese),japanese);
 // Operation descriptions are stored in a rules array rather than in literal
 // tr(...) calls; check those too so a new rule cannot silently fall back to English.
 const rules=source.slice(source.indexOf('const rules=['),source.indexOf('// An index-backed'));
 const labels=rules.split('\n').map(line=>line.match(/"([^"]+)"\s*,\s*"([^"]+)"\s*\],?\s*$/)).filter(Boolean);
 assert.ok(labels.length>=10);
 for(const [,japanese,english] of labels){
   const key=Object.keys(ja).find(k=>/^legacy_[0-9a-f]{12}$/.test(k)&&ja[k]===japanese);
   assert.ok(key,japanese);
   assert.equal(en[key],english,key);
 }
});
function el(tag){return {tag,children:[],style:{},textContent:'',append(c){this.children.push(c)},replaceChildren(){this.children=[]},text(){return this.textContent+' '+this.children.map(c=>c.text()).join(' ')},find(tag){return this.tag===tag?this:this.children.map(c=>c.find(tag)).find(Boolean)}};}
function setup(){const c=vm.createContext({document:{documentElement:{lang:'ja'},createElement:el}});vm.runInContext(source,c);return c.VeqSqlExecutionPlan;}
test('plan labels keep a valid translation identical to Japanese and fall back only for unknown text',()=>{
 const context=vm.createContext({document:{documentElement:{lang:'zh-CN'},createElement:el},
   SafeSqlI18n:{translateText:text=>text,hasLegacyText:text=>text==='DB（形式不明）'}});
 vm.runInContext(source,context);
 const plan=context.VeqSqlExecutionPlan.parse({columns:[],rows:[]},'unknown');
 assert.equal(plan.db,'DB（形式不明）');
 context.SafeSqlI18n.hasLegacyText=()=>false;
 assert.equal(context.VeqSqlExecutionPlan.parse({columns:[],rows:[]},'unknown').db,'DB (unknown format)');
});
const value=v=>({t:typeof v==='number'?'Int':'Text',v}),result=(columns,rows,extra={})=>({columns,rows:rows.map(r=>r.map(value)),elapsed_ms:3,...extra});
test('PostgreSQL JSON yields a hierarchy, estimates, evidence and a conditional index draft',()=>{
 const api=setup(),r=result(['QUERY PLAN'],[[JSON.stringify([{Plan:{'Node Type':'Sort','Total Cost':88,'Plan Rows':20,Plans:[{'Node Type':'Seq Scan','Relation Name':'orders','Schema':'public','Plan Rows':20,'Total Cost':60,Filter:'(customer_id = 7)'}]}}])]]);
 const original=JSON.stringify(r),m=api.parse(r,'postgres');assert.equal(m.nodes.length,2);assert.equal(m.nodes[1].depth,1);assert.equal(m.nodes[1].rows,20);assert.equal(m.nodes[0].cost,88);assert.equal(m.findings.length,2);assert.equal(m.actual,false);
 assert.match(api.indexDraft(m,'SELECT id FROM orders WHERE customer_id = :id;'),/ON "orders" \("customer_id"\)/);assert.equal(api.indexDraft(m,'SELECT a.id FROM orders a JOIN x ON a.id=x.id'),null);assert.equal(JSON.stringify(r),original);
});
test('MySQL table and MariaDB JSON identify scans and filesort without asserting a disk spill',()=>{
 const api=setup();let m=api.parse(result(['table','type','rows','key','Extra'],[['orders','ALL',200,'','Using filesort; Using temporary']]),'mysql');assert.equal(m.nodes[0].rows,200);assert.ok(m.findings.some(x=>x.key==='sort'));assert.match(api.indexDraft(m,'SELECT id FROM orders WHERE n=3'),/`orders` \(`n`\)/);
 m=api.parse(result(['EXPLAIN'],[[JSON.stringify({query_block:{ordering_operation:{using_filesort:true,table:{table_name:'orders',access_type:'ALL',rows_examined_per_scan:250}}}})]]),'mysql');assert.ok(m.nodes.some(n=>n.object==='orders'));assert.ok(m.findings.some(x=>x.key==='scan'));
});
test('Oracle DBMS_XPLAN text preserves operations, objects, row and cost estimates',()=>{
 const api=setup(),m=api.parse(result(['PLAN_TABLE_OUTPUT'],[['| Id | Operation | Name | Rows | Bytes | Cost (%CPU) | Time |'],['| 0 | SELECT STATEMENT | | 1 | 20 | 8 (0) | 00:00:01 |'],['|* 1 |  TABLE ACCESS FULL | ORDERS | 1 | 20 | 8 (0) | 00:00:01 |']]),'oracle');assert.equal(m.nodes.length,2);assert.equal(m.nodes[1].object,'ORDERS');assert.equal(m.nodes[1].cost,8);assert.ok(m.findings.some(f=>f.key==='scan'));assert.match(api.indexDraft(m,'SELECT id FROM orders WHERE n=:n'),/ON "ORDERS" \("N"\)/);
});
test('SQL Server Showplan XML is data only and relates nested operators to objects',()=>{
 const xml='<ShowPlanXML><RelOp NodeId="0" PhysicalOp="Nested Loops" EstimateRows="20" EstimatedTotalSubtreeCost="2.2"><RelOp NodeId="1" PhysicalOp="Table Scan" EstimateRows="200" EstimatedTotalSubtreeCost="1.1"><Object Schema="[dbo]" Table="[orders]" /></RelOp></RelOp></ShowPlanXML>';
 const api=setup(),m=api.parse(result(['XML'],[[xml]]),'mssql');assert.equal(m.nodes.length,2);assert.equal(m.nodes[1].depth,1);assert.equal(m.nodes[1].object,'[dbo].[orders]');assert.equal(m.nodes[1].cost,1.1);assert.ok(m.findings.some(f=>f.key==='loop'));assert.match(api.indexDraft(m,'SELECT id FROM dbo.orders WHERE n=@p1'),/ON \[dbo\].\[orders\] \(\[n\]\)/);
 const bad=api.parse(result(['XML'],[['<!DOCTYPE a [<!ENTITY evil SYSTEM="file:///secret">]>'+xml]]),'mssql');assert.equal(bad.nodes.length,0);
});
test('unknown, malformed, truncated and huge plans retain limits and never claim optimality',()=>{
 const api=setup();assert.equal(api.parse(result(['QUERY PLAN'],[['{ broken']]),'postgres').nodes.length,0);
 const many=result(['detail'],Array.from({length:501},(_,i)=>['SCAN t'+i]));assert.equal(api.parse(many,'sqlite').limited,true);
 const r=result(['QUERY PLAN'],[['Seq Scan on orders (cost=0.00..1.00 rows=2 width=4) (actual time=0.1..0.2 rows=2 loops=1)']]);assert.equal(api.parse(r,'postgres').actual,true);
 assert.equal(api.indexDraft({...api.parse(result(['table','type','rows'],[['orders','ALL',200]]),'mysql'),limited:true},'SELECT id FROM orders WHERE n=2'),null);
});
test('rendering uses textContent for plan values and opens proposals without executing SQL',()=>{
 const api=setup(),wrap=el('div');wrap.classList={add(){}};const info={},calls=[];
 const r=result(['QUERY PLAN'],[[JSON.stringify([{Plan:{'Node Type':'Seq Scan','Relation Name':'orders','Plan Rows':2,'Total Cost':2,Filter:'<img src=x onerror=alert(1)>'}}])]]);
 api.render({result:r},wrap,info,'postgres','SELECT id FROM orders WHERE n=2',(title,sql)=>calls.push(sql));assert.match(wrap.find('strong').title,/表全体を読む/);assert.match(wrap.text(),/ミリ秒ではありません/);assert.match(wrap.text(),/<img src=x onerror=alert\(1\)>/);assert.equal(calls.length,0);const button=wrap.children[0].children.find(c=>c.className==='plan-findings').find('button');button.onclick();assert.equal(calls.length,1);assert.match(calls[0],/CREATE INDEX/);assert.equal(wrap.innerHTML,undefined);
 const findClass=(node,name)=>node.className===name?node:node.children.map(child=>findClass(child,name)).find(Boolean);
 assert.equal(wrap.find('strong').dir,'auto');assert.equal(findClass(wrap,'plan-tree-object').dir,'auto');assert.equal(findClass(wrap,'plan-tree-detail').dir,'auto');assert.equal(findClass(wrap,'plan-tree-estimates').dir,'ltr');assert.equal(wrap.find('code').dir,'auto');
});
test('native tree can fold individual branches, and follows explicit SQLite parent ids', () => {
 const api=setup(),wrap=el('div');wrap.classList={add(){}};
 const r=result(['id','parent','detail'],[[1,0,'ROOT A'],[2,0,'ROOT B'],[3,1,'SCAN a'],[4,2,'SCAN b']]);
 api.render({result:r},wrap,{},'sqlite','');
 const flow=wrap.children[0].children.find(c=>c.className==='plan-flow');
 const tree=flow.children.find(c=>c.className==='plan-tree-scroller').find('ul');
 assert.equal(tree.children.length,2);
 const a=tree.children[0].find('details'), b=tree.children[1].find('details');
 assert.match(a.text(),/ROOT A.*SCAN a/);
 assert.doesNotMatch(a.text(),/SCAN b/);
 assert.match(b.text(),/ROOT B.*SCAN b/);
 assert.equal(a.open,true);
 const actions=flow.children.find(c=>c.className==='plan-tree-actions');
 actions.children[1].onclick();
 assert.ok(!a.open && !b.open);
 actions.children[0].onclick();
 assert.ok(a.open && b.open);
 a.open=false;
 a.ontoggle();
 const redrawn=el('div');redrawn.classList={add(){}};
 api.render({result:r},redrawn,{},'sqlite','');
 assert.equal(redrawn.find('details').open,false);
});
test('database recognition does not infer Oracle from a database path',()=>{
 const api=setup();assert.equal(api.kindOf({kind:'odbc',odbc_conn_str:'Driver={VeqSQL Oracle Direct};DBQ={//host/service}'}),'oracle');assert.notEqual(api.kindOf({kind:'odbc',odbc_conn_str:'Driver={something};DBQ={oracle.db}'}),'oracle');assert.equal(api.isPlan({result:result(['PLAN_TABLE_OUTPUT'],[['x']])}),true);
});
test('plan headings use each locale and unknown plan text stays unchanged',()=>{
 const i18n=require('../i18n.js');
 try {
  for(const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']){
   i18n.setLanguage(lang);
   const c=vm.createContext({document:{documentElement:{lang},createElement:el},__i18n:i18n});
   vm.runInContext('const SafeSqlI18n = __i18n;',c);
   vm.runInContext(source,c);
   for(const [operation,key] of [['Table Scan','025'],['Index Only Scan','026'],['Index Seek','027'],['Hash Join','028'],['Nested Loop','029'],['Merge Join','02a'],['Sort','02b'],['Aggregate','02c'],['Limit','02d'],['Filter','02e'],['Result','02f'],['SCAN t USING INDEX i','030']])
    assert.equal(c.VeqSqlExecutionPlan.operationTitle(operation), i18n.translate('legacy_800000000'+key), lang+': '+operation);
   assert.equal(c.VeqSqlExecutionPlan.operationTitle('CUSTOM RAW 漢字'), 'CUSTOM RAW 漢字', lang);
   const wrap=el('div');wrap.classList={add(){}};
   const raw='SCAN customer_日本語';
   c.VeqSqlExecutionPlan.render({result:result(['detail'],[[raw]])},wrap,{},'sqlite','');
   assert.ok(wrap.text().includes(i18n.translate('legacy_80000000001e')),lang);
   assert.ok(wrap.text().includes(i18n.translate('legacy_80000000001f')),lang);
   assert.ok(wrap.text().includes(raw),lang);
   assert.equal(wrap.children[0].children.find(node=>node.className==='plan-original').find('pre').dir,'ltr',lang);
   assert.ok(wrap.text().includes(i18n.translate('legacy_800000000036')),lang);
   assert.ok(wrap.text().includes(i18n.translate('legacy_800000000037')),lang);
   const limited=el('div');limited.classList={add(){}};
   c.VeqSqlExecutionPlan.render({result:result(['detail'],[[raw]],{truncated:true})},limited,{},'sqlite','');
   assert.ok(limited.text().includes(i18n.translate('legacy_800000000033')),lang);
  }
 } finally {i18n.setLanguage('ja');}
});
