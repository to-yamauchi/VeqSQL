const test=require('node:test');
const assert=require('node:assert/strict');
const {context,candidates,defaultConnection}=require('../macro-completion.js');
const fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');

test('completes keywords and variables while ignoring strings and comments',()=>{
  const source='veqsql-macro 2\nmacro "m"\nuse connection "db"\n売上 = query "q"\n-- 偽 = 1\nfor 行 in 売上\n  if 売';
  const result=candidates(source,source.length);
  assert.ok(result.some(c=>c.label==='売上'));
  assert.ok(!result.some(c=>c.label==='偽'));
  assert.ok(candidates('veqsql-macro 2\nfo',18).some(c=>c.label==='for'));
  const comment='veqsql-macro 2\n-- fo';assert.deepEqual(candidates(comment,comment.length,{force:true}),[]);
});

test('registered names are safely quoted and existing quote is preserved',()=>{
  const source='veqsql-macro 2\nresults = query "売';
  const c=candidates(source,source.length,{queries:['売上 "東"','別']});
  assert.equal(c.length,1);assert.equal(c[0].insertText,'売上 \\"東\\""'.replaceAll('\\\\','\\'));
  const withQuote=source+'"';
  const d=candidates(withQuote,source.length,{queries:['売上']});
  assert.equal(d[0].insertText,'売上');
  const conn='veqsql-macro 1\nuse connection "営';
  assert.equal(context(conn,conn.length).type,'connection');
  assert.equal(candidates(conn,conn.length,{connections:['営業DB']})[0].insertText,'営業DB"');
});

test('limits candidates and never suggests inside comments or unknown property',()=>{
  const source='veqsql-macro 2\n/* hidden';
  assert.deepEqual(candidates(source,source.length,{force:true}),[]);
  const property='veqsql-macro 2\nitem.';
  assert.deepEqual(candidates(property,property.length,{force:true}),[]);
  const q='veqsql-macro 2\nrows = query "';
  assert.equal(candidates(q,q.length,{force:true,queries:Array.from({length:80},(_,i)=>`q${i}`)}).length,50);
});

test('delayed query suggestions cannot overwrite a newer macro tab state',async()=>{
  const app=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const helpers=app.slice(app.indexOf('const wordBefore = '),app.indexOf('async function showSuggest('));
  const funcs=app.slice(app.indexOf('async function showSuggest('),app.indexOf('\neditor.addEventListener("input"'));
  const pending=[], tab={kind:'macro'};
  const editor={value:'veqsql-macro 2\nx = query "a',selectionStart:27,scrollTop:0,scrollLeft:0};editor.selectionStart=editor.value.length;
  const sug={children:[],style:{},classList:{hidden:true,add(){this.hidden=true;},remove(){this.hidden=false;}},set innerHTML(v){if(!v)this.children=[];},appendChild(c){this.children.push(c);}};
  const ctx=vm.createContext({editor,sug,T:true,S:{conns:[]},curTab:()=>tab,VeqSqlMacroTabs:{enabled:true},VeqSqlMacroCompletion:require('../macro-completion.js'),
    invoke:()=>new Promise(resolve=>pending.push(resolve)),document:{createElement:()=>({classList:{toggle(){}},scrollIntoView(){}})},
    meas:{getBoundingClientRect:()=>({width:800})},$:()=>({clientHeight:400,clientWidth:800}),esc:String});
  vm.runInContext(`let cands=[],sel=0,busyN=0;${helpers}\n${funcs}\nglobalThis.show=showSuggest;`,ctx);
  const old=ctx.show(true);await new Promise(resolve=>setImmediate(resolve));
  editor.value+='b';editor.selectionStart=editor.value.length;
  const latest=ctx.show(true);await new Promise(resolve=>setImmediate(resolve));
  pending[1]([{name:'abc'}]);await latest;
  pending[0]([{name:'old'}]);await old;
  assert.equal(sug.children.length,1);assert.match(sug.children[0].innerHTML,/abc/);
});


test('query completion preserves query insertion and displays connection detail',()=>{
  const source='rows = query "ord';
  const result=candidates(source,source.length,{queries:[{name:'orders',detail:'Sales DB'}],force:true});
  assert.equal(result.length,1);assert.equal(result[0].label,'orders');
  assert.equal(result[0].detail,'Sales DB');assert.equal(result[0].insertText,'orders"');
});

test('default connection is shown only for one valid uncommented declaration',()=>{
  assert.equal(defaultConnection('veqsql-macro 2\n-- use connection "fake"\nuse connection "Sales DB" // note\n'), 'Sales DB');
  assert.equal(defaultConnection('/*\nuse connection "fake"\n*/\nuse connection "A\\"B"\n'), 'A"B');
  assert.equal(defaultConnection('use connection "A"\nuse connection "B"\n'), '');
  assert.equal(defaultConnection('use connection "A" unexpected\n'), '');
  assert.equal(defaultConnection('use connection "unfinished'), '');
});

test('query suggestions show bound and macro default connection names',async()=>{
  const app=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const helpers=app.slice(app.indexOf('const wordBefore = '),app.indexOf('async function showSuggest('));
  const funcs=app.slice(app.indexOf('async function showSuggest('),app.indexOf('\neditor.addEventListener("input"'));
  const tab={kind:'macro'}, editor={value:'use connection "Default DB"\nrows = query "',scrollTop:0,scrollLeft:0};
  editor.selectionStart=editor.value.length;
  const sug={children:[],style:{},classList:{add(){},remove(){}},set innerHTML(v){if(!v)this.children=[];},appendChild(c){this.children.push(c);}};
  const ctx=vm.createContext({editor,sug,T:true,S:{conns:[{id:'other',name:'Other DB'},{id:'duplicate',name:'Wrong A'},{id:'duplicate',name:'Wrong B'}]},curTab:()=>tab,
    VeqSqlMacroTabs:{enabled:true},VeqSqlMacroCompletion:require('../macro-completion.js'),
    invoke:async()=>[{name:'default-query',connection_id:null},{name:'bound-query',connection_id:'other'},
      {name:'ambiguous-query',connection_id:'duplicate'},{name:'missing-query',connection_id:'missing-id'}],
    document:{createElement:()=>({classList:{toggle(){}},scrollIntoView(){}})},
    meas:{getBoundingClientRect:()=>({width:800})},$:()=>({clientHeight:400,clientWidth:800}),esc:String});
  vm.runInContext(`let cands=[],sel=0,busyN=0;${helpers}\n${funcs}\nglobalThis.show=showSuggest;`,ctx);
  await ctx.show(true);
  assert.equal(sug.children.length,4);
  assert.match(sug.children[0].innerHTML,/Default DB/);
  assert.match(sug.children[1].innerHTML,/Other DB/);
  assert.match(sug.children[2].innerHTML,/duplicate/);
  assert.doesNotMatch(sug.children[2].innerHTML,/Wrong A|Wrong B/);
  assert.match(sug.children[3].innerHTML,/missing-id/);
});
