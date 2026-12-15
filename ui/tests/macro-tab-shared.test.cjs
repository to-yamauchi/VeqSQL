const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const path = require('node:path');

test('switching tabs during validation never starts the registered macro', async () => {
  const elements = new Map();
  const $ = key => {
    if (!elements.has(key)) elements.set(key, {hidden:false, disabled:false, textContent:'', open:false});
    return elements.get(key);
  };
  const tab = {kind:'macro', file:{id:'file'}, savedText:'macro text', encoding:'utf8'};
  let active = tab;
  let resolveValidation;
  const calls = [];
  const context = {
    $, T:true, S:{tabs:[tab]}, workspaceReady:Promise.resolve(), editor:{value:'macro text', focus(){}}, curTab:()=>active,
    SafeSqlI18n:{translate:key=>key}, setMsg(){}, newTab(){}, paintEditor(){},
    invoke(command) {
      calls.push(command);
      if (command === 'macro_feature_enabled') return Promise.resolve(true);
      if (command === 'validate_macro_syntax') return new Promise(resolve => {resolveValidation=resolve;});
      throw Error(`unexpected command ${command}`);
    },
  };
  vm.runInNewContext(fs.readFileSync(path.join(__dirname, '../macro-tab.js'),'utf8'), context);
  await Promise.resolve();
  const running = $('#macroTabRun').onclick();
  active = {kind:'sql'};
  resolveValidation({name:'example'});
  await running;
  assert.equal(calls.includes('run_registered_macro'), false);
  assert.equal(tab.macroBusy, false);
});

for (const changed of [false,true]) test(`restored macro ${changed ? 'rejects changed file' : 'reattaches matching recent file'}`, async () => {
  const elements=new Map();
  const $=key=>{if(!elements.has(key)) elements.set(key,{hidden:false,disabled:false,textContent:'',open:false});return elements.get(key);};
  const tab={kind:'macro',filePath:'C:/example.vqm',savedText:'saved',encoding:'utf8'};
  const invoke=async command=>{
    if(command==='macro_feature_enabled') return true;
    if(command==='recent_files') return [tab.filePath];
    if(command==='choose_recent_file') return {id:'trusted',path:tab.filePath};
    if(command==='read_text_file') return {text:changed?'changed':'saved',revision:'r1'};
    throw Error(command);
  };
  const context={$,T:true,S:{tabs:[tab]},workspaceReady:Promise.resolve(),editor:{value:'saved'},curTab:()=>tab,
    SafeSqlI18n:{translate:key=>key},invoke,setMsg(){},newTab(){},paintEditor(){}};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../macro-tab.js'),'utf8'),context);
  await new Promise(resolve=>setImmediate(resolve));
  if(changed) { assert.equal(tab.file,undefined); assert.equal(tab.macroOutput,'macro_file_changed'); }
  else assert.equal(tab.file.id,'trusted');
});

test('macro highlighting is independent from SQL keywords and escapes markup', () => {
  const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const start=source.indexOf('const MACRO_KW =');
  const end=source.indexOf('function paintEditor()',start);
  const context={esc:s=>s.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;')};
  vm.runInNewContext(source.slice(start,end),context);
  const html=context.highlightMacro('veqsql-macro 2\nrows = query "<example>"\nSELECT');
  assert.match(html,/<span class="t-kw">query<\/span>/);
  assert.match(html,/<span class="t-str">"&lt;example&gt;"<\/span>/);
  assert.doesNotMatch(html,/<span class="t-kw">SELECT<\/span>/);
  const comments=context.highlightMacro('log "https://example/--x" // note\n-- line\n/* multi\nline */');
  assert.match(comments,/<span class="t-str">"https:\/\/example\/--x"<\/span>/);
  assert.equal((comments.match(/class="t-com"/g)||[]).length,3);
});

test('validation error exposes its line and the jump selects that line', async () => {
  const elements=new Map();
  const $=key=>{if(!elements.has(key)) elements.set(key,{hidden:false,disabled:false,textContent:'',open:false});return elements.get(key);};
  const tab={kind:'macro'};
  const editor={value:'first\nsecond\nthird',focus(){},setSelectionRange(start,end){this.start=start;this.end=end;},dispatchEvent(){}};
  const context={$,T:true,S:{tabs:[tab]},workspaceReady:Promise.resolve(),editor,curTab:()=>tab,
    SafeSqlI18n:{translate:(key,values)=>key+(values ? JSON.stringify(values):'')},
    invoke:async command=>{if(command==='macro_feature_enabled') return true; throw {line:3,message:'unsupported instruction'};},
    setMsg(){},newTab(){},paintEditor(){},updatePos(){},getComputedStyle:()=>({lineHeight:'20px'}),Event:class{}};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../macro-tab.js'),'utf8'),context);
  await Promise.resolve();
  await $('#macroTabValidate').onclick();
  assert.equal(tab.macroErrorLine,3);
  assert.equal($('#macroErrorJump').hidden,false);
  $('#macroErrorJump').onclick();
  assert.equal(editor.start,13);
  assert.equal(editor.end,13);
});

test('programmatic macro insertion fires input to persist edits',()=>{
  const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const start=source.indexOf('function insertAtCursor('),end=source.indexOf('\nconst sug =',start);
  let events=0;
  const editor={value:'ab',selectionStart:1,selectionEnd:1,focus(){},dispatchEvent(event){assert.equal(event.type,'input');events++;}};
  const context={editor,curTab:()=>({kind:'macro'}),paintEditor(){},Event:class{constructor(type){this.type=type;}}};
  vm.runInNewContext(source.slice(start,end),context);
  context.insertAtCursor('    ');
  assert.equal(editor.value,'a    b');assert.equal(events,1);
});

for(const changed of [false,true]) test(`manual reattachment ${changed?'rejects changed contents':'preserves unsaved edits'}`,async()=>{
  const elements=new Map();
  const $=key=>{if(!elements.has(key)) elements.set(key,{hidden:false,disabled:false,textContent:'',open:false});return elements.get(key);};
  const tab={kind:'macro',filePath:'C:/old.vqm',savedText:'saved',encoding:'utf8'};
  const editor={value:'unsaved'};
  const ctx={$,T:true,S:{tabs:[tab]},workspaceReady:Promise.resolve(),editor,curTab:()=>tab,
    SafeSqlI18n:{translate:key=>key,getLanguage:()=> 'en'},paintEditor(){},setMsg(){},newTab(){},queueWorkspaceSave(){},
    invoke:async command=>{if(command==='macro_feature_enabled') return true;if(command==='recent_files') return [];
      if(command==='choose_text_files') return [{id:42,path:'C:/selected.vqm'}];
      if(command==='read_text_file') return {text:changed?'changed':'saved',revision:'r'};throw Error(command);}};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../macro-tab.js'),'utf8'),ctx);
  await new Promise(resolve=>setImmediate(resolve));
  await $('#macroReattach').onclick();
  assert.equal(editor.value,'unsaved');
  if(changed) {assert.equal(tab.file,undefined);assert.equal(tab.macroOutput,'macro_file_changed');}
  else {assert.equal(tab.file.id,42);assert.equal(tab.filePath,'C:/selected.vqm');assert.equal(tab.macroOutput,'macro_reattached');}
});
