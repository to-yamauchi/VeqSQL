'use strict';
const test=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const vm=require('node:vm');
const source=fs.readFileSync(path.join(__dirname,'../../scripts/macos-visual-test.js'),'utf8');

async function runVisualCheck({damageSql=false,brokenRtl=false,damageDiagnostic=false,brokenPlaceholderFont=false,brokenPlaceholderAlign=false}={}) {
  const languages=['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
  const events=[], root={lang:'ja',dir:'ltr'}, editor={value:'original SQL',dispatchEvent(){}};
  const label={textContent:'settings:ja'};
  const select={value:'ja',options:languages.map(value=>({value})),style:{},dispatchEvent(){
    root.lang=this.value;root.dir=this.value==='ar' && !brokenRtl?'rtl':'ltr';label.textContent='settings:'+this.value;
    if(damageSql && this.value==='fr') editor.value='damaged';
  }};
  const elements={'#languageSelect':select,'#editor':editor,'#btnSettings':label};
  const i18n={translate:key=>key+':'+select.value,translateText:text=>damageDiagnostic && select.value==='ar'?'altered':text};
  const ctx={
    window:{__TAURI__:{core:{invoke:async (command,args)=>{
      if(command==='visual_test_config') return {numbers:[5],delay:0};
      if(command==='visual_test_event') {events.push(args.message);return;}
      throw new Error('Unexpected command: '+command);
    }}}},
    document:{documentElement:root,body:{},querySelector:selector=>elements[selector]},
    SafeSqlI18n:i18n,getComputedStyle:(element,pseudo)=>({direction:'ltr',fontFamily:pseudo && brokenPlaceholderFont?'wrong-font':'ui-font',textAlign:pseudo && select.value==='ar' && !brokenPlaceholderAlign?'right':'left'}),
    Event:class {constructor(type){this.type=type;}},setTimeout:callback=>callback(),
  };
  await vm.runInNewContext(source,ctx);
  return {events,editor,select,root};
}

test('Mac visual language check exercises ten languages and restores test state',async()=>{
  const result=await runVisualCheck();
  assert.equal(result.events.filter(message=>message.startsWith('確認済み: ')).length,10);
  assert.ok(result.events.includes('PASS 5'));
  assert.ok(result.events.includes('VEQSQL_VISUAL_PASS'));
  assert.equal(result.editor.value,'original SQL');assert.equal(result.select.value,'ja');
});

test('Mac visual language check reports failure and restores state after SQL mutation',async()=>{
  const result=await runVisualCheck({damageSql:true});
  assert.ok(result.events.some(message=>message.startsWith('VEQSQL_VISUAL_FAIL fr:')));
  assert.ok(!result.events.includes('VEQSQL_VISUAL_PASS'));
  assert.equal(result.editor.value,'original SQL');assert.equal(result.select.value,'ja');
});

test('Mac visual language check rejects incorrect RTL and altered unknown diagnostics',async()=>{
  for(const options of [{brokenRtl:true},{damageDiagnostic:true}]) {
    const result=await runVisualCheck(options);
    assert.ok(result.events.some(message=>message.startsWith('VEQSQL_VISUAL_FAIL ar:')));
    assert.ok(!result.events.includes('VEQSQL_VISUAL_PASS'));
    assert.equal(result.editor.value,'original SQL');assert.equal(result.select.value,'ja');
  }
});

test('Mac visual language check rejects broken placeholder styling and restores state',async()=>{
  for(const options of [{brokenPlaceholderFont:true},{brokenPlaceholderAlign:true}]) {
    const result=await runVisualCheck(options);
    assert.ok(result.events.some(message=>message.startsWith('VEQSQL_VISUAL_FAIL ar:')));
    assert.ok(!result.events.includes('VEQSQL_VISUAL_PASS'));
    assert.equal(result.editor.value,'original SQL');assert.equal(result.select.value,'ja');
  }
});

test('Mac plan check detects direction changes and restores the language',async()=>{
  for(const broken of [false,true]) {
    const events=[], root={lang:'ja',dir:'ltr'}, nodes={
      '.plan-tree-row strong':{textContent:'Seq Scan',direction:broken?'rtl':'ltr'},
      '.plan-tree-object':{textContent:'عملاء',direction:'rtl'},
      '.plan-tree-detail':{textContent:'Filter: name = <img src=x>',direction:'ltr'},
      '.plan-tree-estimates':{textContent:'(cost=2 rows=3)',direction:'ltr'},
    };
    const wrap={style:{},querySelector:s=>nodes[s],querySelectorAll:()=>[],remove(){this.removed=true;}};
    const select={value:'ja',dispatchEvent(){root.lang=this.value;root.dir=this.value==='ar'?'rtl':'ltr';}};
    const ctx={window:{__TAURI__:{core:{invoke:async (command,args)=>command==='visual_test_config'?{numbers:[6],delay:0}:events.push(args.message)}}},
      document:{documentElement:root,querySelector:()=>select,createElement:tag=>tag==='div'?(wrap.used?( {} ):(wrap.used=true,wrap)):{},body:{append(){}}},
      VeqSqlExecutionPlan:{render(){}},getComputedStyle:e=>({direction:e.direction}),Event:class{},setTimeout:f=>f()};
    await vm.runInNewContext(source,ctx);
    assert.equal(events.includes('VEQSQL_VISUAL_PASS'),!broken);
    assert.equal(events.some(e=>e.startsWith('VEQSQL_VISUAL_FAIL')),broken);
    assert.equal(select.value,'ja');assert.equal(wrap.removed,true);
  }
});

test('Mac result check detects incorrect negative values and directions',async()=>{
  for(const broken of [false,true]) {
    const events=[],select={value:'ja',dispatchEvent(){}},cells=[{textContent:'-1234',direction:broken?'rtl':'ltr'},{textContent:'-12.5',direction:'ltr'}];
    const table={innerHTML:'',querySelectorAll:()=>cells,remove(){this.removed=true;}};
    const ctx={window:{__TAURI__:{core:{invoke:async (command,args)=>command==='visual_test_config'?{numbers:[7],delay:0}:events.push(args.message)}}},
      document:{querySelector:()=>select,createElement:()=>table,body:{append(){}}},cell:value=>String(value.v),
      getComputedStyle:e=>({direction:e.direction}),Event:class{},setTimeout:f=>f()};
    await vm.runInNewContext(source,ctx);
    assert.equal(events.includes('VEQSQL_VISUAL_PASS'),!broken);
    assert.equal(events.some(e=>e.startsWith('VEQSQL_VISUAL_FAIL')),broken);
    assert.equal(select.value,'ja');assert.equal(table.removed,true);
  }
});

test('Mac binary check covers ten languages and detects incorrect labels',async()=>{
  for(const broken of [false,true]) {
    const events=[], seen=[],select={value:'ja',dispatchEvent(){seen.push(this.value);}};
    const item={get textContent(){return broken && select.value==='ar'?'wrong':'binary:'+select.value;},dir:'auto'};
    const table={innerHTML:'',querySelector:()=>item,querySelectorAll:()=>[],remove(){this.removed=true;}};
    const ctx={window:{__TAURI__:{core:{invoke:async (command,args)=>command==='visual_test_config'?{numbers:[8],delay:0}:events.push(args.message)}}},
      document:{querySelector:()=>select,createElement:()=>table,body:{append(){}}},cell:()=>'',
      SafeSqlI18n:{translate:()=> 'binary:'+select.value},Event:class{},setTimeout:f=>f()};
    await vm.runInNewContext(source,ctx);
    assert.equal(events.includes('VEQSQL_VISUAL_PASS'),!broken);
    assert.equal(events.some(e=>e.startsWith('VEQSQL_VISUAL_FAIL')),broken);
    if(!broken) assert.equal(new Set(seen).size,10);
    assert.equal(select.value,'ja');assert.equal(table.removed,true);
  }
});
