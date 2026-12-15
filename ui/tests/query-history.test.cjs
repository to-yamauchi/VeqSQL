'use strict';
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const source=fs.readFileSync(path.join(__dirname,'../query-history.js'),'utf8');

function fixture(invoke) {
  const elements=new Map();let language='ja';
  function element(id) {
    if(!elements.has(id)) elements.set(id,{value:'',textContent:'',hidden:false,disabled:false,open:false,children:[],
      addEventListener(event,fn){this['on_'+event]=fn;},replaceChildren(...children){this.children=children;},
      setAttribute(){},focus(){},showModal(){this.open=true;},close(){this.open=false;}});
    return elements.get(id);
  }
  const context=vm.createContext({$:element,T:true,invoke,document:{createElement:()=>element(Symbol())},S:{conns:[]},editor:{focus(){}},
    SafeSqlI18n:{getLanguage:()=>language,translate:key=>`${language}:${key}`,translateText:text=>text==='SQL実行履歴を読み込めませんでした'?`${language}:${text}`:text},
    Intl,Date,Promise});
  vm.runInContext(source,context);
  return {element,api:context.VeqSqlQueryHistory,setLanguage(value){language=value;element('#languageSelect').on_change();}};
}
const tick=()=>new Promise(resolve=>setImmediate(resolve));

test('history loading and failure follow language changes without starting another read',async()=>{
  let rejectRead;let reads=0;
  const f=fixture(command=>{if(command==='list_sql_history'){reads++;return new Promise((_,reject)=>{rejectRead=reject;});}throw Error('unexpected');});
  const opening=f.element('#btnSqlHistory').onclick();await tick();
  assert.equal(f.element('#sqlHistoryStatus').textContent,'ja:sql_history_loading');
  f.setLanguage('en');assert.equal(f.element('#sqlHistoryStatus').textContent,'en:sql_history_loading');
  rejectRead(Error('raw database diagnostic'));await opening;
  assert.equal(f.element('#sqlHistoryStatus').textContent,'en:legacy_8534f5813c5f');
  f.setLanguage('ar');assert.equal(f.element('#sqlHistoryStatus').textContent,'ar:legacy_8534f5813c5f');
  assert.equal(reads,1);
});

test('history save warning is refreshed without repeating the failed write',async()=>{
  let writes=0;
  const f=fixture(async command=>{if(command==='record_sql_history'){writes++;throw Error('raw <診断>');}if(command==='list_sql_history')return [];throw Error('unexpected');});
  f.api.record({connectionId:'x',connection:'名前',kind:'statement',sql:'SELECT 1'});await f.api.flush();
  await f.element('#btnSqlHistory').onclick();
  assert.equal(f.element('#sqlHistoryWarning').textContent,'raw <診断>');
  f.setLanguage('en');assert.equal(f.element('#sqlHistoryWarning').textContent,'raw <診断>');
  assert.equal(writes,1);
});

test('history load failure has a direct translation in every supported language',()=>{
  const i18n=require('../i18n.js');
  try {
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      const translated=i18n.translate('legacy_8534f5813c5f');
      assert.ok(translated && translated!=='legacy_8534f5813c5f',language);
      if(language!=='ja') assert.notEqual(translated,'SQL実行履歴を読み込めませんでした',language);
    }
  } finally {i18n.setLanguage('ja');}
});
