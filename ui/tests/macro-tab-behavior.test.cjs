const test=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm');
const fs=require('node:fs');
const path=require('node:path');

async function fixture(handler, choice=async()=> 'approve', enabled=true) {
  const elements=new Map(), calls=[];
  const $=key=>{if(!elements.has(key)) elements.set(key,{hidden:true,disabled:false,textContent:'',open:false,classList:{values:new Set(),toggle(name,on){if(on)this.values.add(name);else this.values.delete(name);},contains(name){return this.values.has(name);}},replaceChildren(...items){this.options=items;}});return elements.get(key);};
  const tab={kind:'macro',file:{id:1,path:'C:/m.vqm'},savedText:'saved',sql:'saved',encoding:'utf8'};
  const editor={value:'saved',focus(){}};
  let active=tab;
  const ctx={$,T:true,S:{tabs:[tab]},editor,curTab:()=>active,workspaceReady:Promise.resolve(),document:{createElement:()=>({})},
    SafeSqlI18n:{translate:(key,values)=>key+(values?JSON.stringify(values):'')},
    invoke:async(command,args)=>{calls.push([command,args]); if(command==='macro_feature_enabled') return enabled; return handler(command,args);},
    fileChoice:choice,paintEditor(){},setMsg(){},newTab(){},queueWorkspaceSave(){}};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../macro-tab.js'),'utf8'),ctx);
  await new Promise(resolve=>setImmediate(resolve));
  return {$,tab,editor,calls,ctx,setActive:value=>{active=value;}};
}
const preview=(source='saved')=>({macro_source:source,macro_path:'C:/m.vqm',connection:'db',connection_kind:'sqlite',connection_host:'',connection_database:'db.sqlite',connection_user:'',time_zone:'UTC',time_zone_rules:'2026f',queries:[{name:'q',sql:'SELECT 1'}]});

test('log search opens the dedicated connection with a read-only query',async()=>{
  const f=await fixture(async()=>{}), opened=[];
  f.ctx.S.conns=[{id:'__veqsql_macro_history'}];
  f.ctx.connectConn=async id=>opened.push(['connect',id]);
  f.ctx.newTab=(title,sql,id)=>opened.push(['tab',title,sql,id]);
  await f.$('#macroTabLogSql').onclick();
  assert.equal(opened[0][1],'__veqsql_macro_history');
  assert.match(opened[1][2],/^SELECT /);
  assert.match(opened[1][2],/macro_event/);
  assert.equal(opened[1][3],'__veqsql_macro_history');
});

test('approval explicitly identifies OS commands and their authority',async()=>{
  let reviewed='';
  const f=await fixture(async command=>{
    if(command==='validate_macro_syntax')return {name:'m',connection:'db',queries:[],os_commands:['echo hello']};
    if(command==='prepare_macro_approval')return {token:'t',preview:{...preview(),queries:[]}};
    if(command==='confirm_macro_approval')return;
    throw Error(command);
  },async(_title,details)=>{reviewed=details;return 'approve';});
  await f.$('#macroTabApprove').onclick();
  assert.match(reviewed,/macro_command_notice/);assert.match(reviewed,/echo hello/);
  assert.ok(f.calls.some(([name])=>name==='confirm_macro_approval'));
});

test('manual macro stop targets the running macro and shows stopped state',async()=>{
  let rejectRun;
  const f=await fixture(async command=>{
    if(command==='validate_macro_syntax')return {name:'active-macro'};
    if(command==='run_registered_macro')return new Promise((_,reject)=>{rejectRun=reject;});
    if(command==='cancel_registered_macro'){rejectRun('Macro execution stopped (CANCELLED)');return;}
    throw Error('unexpected '+command);
  });
  const run=f.$('#macroTabRun').onclick();
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(f.$('#macroTabStop').disabled,false);
  await f.$('#macroTabStop').onclick();await run;
  assert.equal(f.calls.find(([command])=>command==='cancel_registered_macro')[1].name,'active-macro');
  assert.equal(f.tab.macroOutput,'macro_stage_STOPPED');
  assert.equal(f.$('#macroTabStop').disabled,true);
});

test('debug console inspects scalar and table values and continues',async()=>{
  let finish;
  const f=await fixture(async(command,args)=>{
    if(command==='validate_macro_syntax')return {name:'m',v2:{}};
    if(command==='run_registered_macro')return new Promise(resolve=>{finish=resolve;});
    if(command==='macro_debug_status')return {state:'paused',line:4};
    if(command==='macro_debug_inspect')return args.variable==='rows'
      ? {kind:'table',columns:['name'],rows:[[{t:'Text',v:'<Alice>'}]],total_rows:1,total_columns:1,truncated:false}
      : {kind:'scalar',value:'42'};
    if(command==='macro_debug_resume'){finish({results:[],exports:[],comparisons:[],total_results:0,time_zone:'UTC',run_id:'r'});return;}
    throw Error('unexpected '+command);
  });
  f.ctx.setTimeout=setTimeout;
  f.ctx.document.createElement=()=>({children:[],textContent:'',appendChild(child){this.children.push(child);}});
  f.$('#macroDebugGrid').appendChild=function(child){this.child=child;};
  const run=f.$('#macroDebugStart').onclick();await new Promise(resolve=>setImmediate(resolve));
  assert.equal(f.tab.macroDebugPaused,true);
  f.$('#macroDebugInput').value='amount';await f.$('#macroDebugInspect').onclick();
  assert.equal(f.$('#macroDebugScalar').textContent,'42');
  f.$('#macroDebugInput').value='rows';await f.$('#macroDebugInspect').onclick();
  const table=f.$('#macroDebugGrid').child;assert.equal(table.children[1].children[0].children[0].textContent,'"<Alice>"');
  await f.$('#macroDebugContinue').onclick();await run;
  assert.equal(f.tab.macroDebugRunning,false);
});

test('late debug inspection cannot display a value from a previous pause',async()=>{
  let finish,resolveInspect;
  const f=await fixture(async(command)=>{
    if(command==='validate_macro_syntax')return {name:'m',v2:{}};
    if(command==='run_registered_macro')return new Promise(resolve=>{finish=resolve;});
    if(command==='macro_debug_status')return {state:'paused',line:4,pause_id:1};
    if(command==='macro_debug_inspect')return new Promise(resolve=>{resolveInspect=resolve;});
    if(command==='macro_debug_resume'){finish({results:[],exports:[],comparisons:[],total_results:0,time_zone:'UTC',run_id:'r'});return;}
    throw Error('unexpected '+command);
  });
  f.ctx.setTimeout=setTimeout;
  const run=f.$('#macroDebugStart').onclick();await new Promise(resolve=>setImmediate(resolve));
  f.$('#macroDebugInput').value='x';const inspection=f.$('#macroDebugInspect').onclick();
  await f.$('#macroDebugContinue').onclick();await run;
  resolveInspect({kind:'scalar',value:'stale'});await inspection;
  assert.notEqual(f.tab.macroDebugValue?.value,'stale');
});

test('validation reports ambiguous connections and missing queries',async()=>{
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m',connection:'db',queries:['q']}:{connection_matches:2,missing_queries:['q']});
  await f.$('#macroTabValidate').onclick();
  assert.match(f.tab.macroOutput,/macro_refs_connection_ambiguous/);
  assert.match(f.tab.macroOutput,/macro_refs_missing: q/);
});

test('validation and help rerender in the selected language without changing user values',async()=>{
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'名前 <raw>',connection:'接続 مرحبا',queries:['query']}:{connection_matches:2,missing_queries:['query <raw>']});
  let language='ja';f.ctx.SafeSqlI18n.translate=(key,values)=>language+':'+key+(values?JSON.stringify(values):'');
  await f.$('#macroTabValidate').onclick();
  assert.match(f.tab.macroOutput,/ja:macro_refs_connection_ambiguous/);
  language='en';f.ctx.VeqSqlMacroTabs.render(f.tab);
  assert.match(f.tab.macroOutput,/en:macro_refs_connection_ambiguous/);
  assert.match(f.tab.macroOutput,/名前 <raw>/);assert.match(f.tab.macroOutput,/接続 مرحبا/);assert.match(f.tab.macroOutput,/query <raw>/);
  assert.equal(f.editor.value,'saved');
  f.$('#macroTabHelp').onclick();assert.match(f.tab.macroOutput,/en:macro_help_text/);
  language='ar';f.ctx.VeqSqlMacroTabs.render(f.tab);assert.match(f.tab.macroOutput,/ar:macro_help_text/);
});

test('changing language during reference lookup keeps pending and completed output current',async()=>{
  let resolveReferences;
  const f=await fixture(command=>command==='validate_macro_syntax'
    ? Promise.resolve({name:'顧客 <raw>',connection:'接続',queries:['q']})
    : new Promise(resolve=>{resolveReferences=resolve;}));
  let language='ja';f.ctx.SafeSqlI18n.translate=(key,values)=>language+':'+key+(values?JSON.stringify(values):'');
  const pending=f.$('#macroTabValidate').onclick();
  await new Promise(resolve=>setImmediate(resolve));
  assert.match(f.tab.macroOutput,/ja:macro_valid/);
  language='en';f.ctx.VeqSqlMacroTabs.render(f.tab);
  assert.match(f.tab.macroOutput,/en:macro_valid/);assert.match(f.tab.macroOutput,/顧客 <raw>/);
  resolveReferences({connection_matches:1,connection_supported:true,missing_queries:[]});
  await pending;
  assert.match(f.tab.macroOutput,/en:macro_refs_ok/);assert.match(f.tab.macroOutput,/顧客 <raw>/);
  assert.equal(f.calls.filter(([command])=>command==='validate_macro_syntax').length,1);
  assert.equal(f.calls.filter(([command])=>command==='check_macro_references').length,1);
  assert.equal(f.editor.value,'saved');
});

test('validation, approval and execution failures rerender without repeating the operation',async()=>{
  const languages=['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
  for(const mode of ['validation','approval','execution']) {
    const f=await fixture(async command=>{
      if(command==='validate_macro_syntax') {
        if(mode==='validation') throw {message:'invalid macro name',line:7};
        return {name:'m'};
      }
      if(command==='prepare_macro_approval' && mode==='approval') throw 'IMPORT_PREVIEW_INVALID:2:3';
      if(command==='run_registered_macro' && mode==='execution') throw 'Macro execution stopped (QUERY_FAILED)';
      throw Error('unexpected '+command);
    });
    let language='ja';f.ctx.SafeSqlI18n.translate=(key,values)=>language+':'+key+(values?JSON.stringify(values):'');
    await f.$(mode==='validation'?'#macroTabValidate':mode==='approval'?'#macroTabApprove':'#macroTabRun').onclick();
    const calls=f.calls.length;
    for(language of languages) {
      f.ctx.VeqSqlMacroTabs.render(f.tab);
      const expected=mode==='validation'?'macro_invalid':mode==='approval'?'macro_import_preview_position':'macro_error_QUERY_FAILED';
      assert.ok(f.tab.macroOutput.includes(language+':'+expected),`${mode}: ${language}`);
      if(mode==='validation') assert.equal(f.tab.macroErrorLine,7,language);
      if(mode==='approval') {assert.match(f.tab.macroOutput,/"row":"2"/);assert.match(f.tab.macroOutput,/"column":"3"/);}
    }
    assert.equal(f.calls.length,calls,mode+': language switch must not repeat the operation');
    assert.equal(f.editor.value,'saved');
  }
});

test('validation identifies unsupported connections before approval',async()=>{
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m',connection:'db',queries:['q']}:{connection_matches:1,connection_supported:false,missing_queries:[]});
  await f.$('#macroTabValidate').onclick();
  assert.match(f.tab.macroOutput,/macro_refs_connection_unsupported/);
  assert.doesNotMatch(f.tab.macroOutput,/macro_refs_ok/);
});

test('validation lists the macro operations, sources and destinations',async()=>{
  const parsed={name:'m',connection:'db',queries:['q'],destinations:['History'],added_now_columns:[[]],error_log_path:'C:/errors.log',steps:[
    {kind:'import_csv',path:'C:/data.csv',encoding:'utf8',delimiter:'\t',headers:true,types:['text','decimal'],destination:'CsvResult'},
    {kind:'import_excel',path:'C:/data.xlsx',sheet:'Items',range:'A1:B5',headers:false,types:['text','integer'],destination:'ExcelResult'},
    {kind:'query',index:0},{kind:'compare',table:'History',keys:['id']},
    {kind:'export_excel',path:'C:/report.xlsx'}]};
  const f=await fixture(async command=>command==='validate_macro_syntax'?parsed:{connection_matches:1,missing_queries:[]});
  await f.$('#macroTabValidate').onclick();
  for(const value of ['macro_validation_scope','C:/data.csv','CsvResult','C:/data.xlsx','Items','A1:B5','ExcelResult','macro_validation_query: q','History','id','C:/report.xlsx','C:/errors.log','macro_output_location_unknown']) assert.ok(f.tab.macroOutput.includes(value),value);
  for(const value of ['macro_validation_encoding: utf8','macro_validation_delimiter: "\\t"','macro_validation_headers: macro_validation_yes','macro_validation_headers: macro_validation_no','macro_validation_types: text, decimal','macro_validation_types: text, integer']) assert.ok(f.tab.macroOutput.includes(value),value);
});

test('validation discloses UTC whenever today, now or a timestamp column is used',async()=>{
  for(const fields of [{parameters:[[{name:'d',value:{type:'today'}}]]},{parameters:[[{name:'t',value:{type:'now'}}]]},{added_now_columns:[['executed_at']]}]) {
    const parsed={name:'m',connection:'db',queries:['q'],...fields};
    const f=await fixture(async command=>command==='validate_macro_syntax'?parsed:{connection_matches:1,missing_queries:[],time_zone:'Asia/Tokyo'});
    await f.$('#macroTabValidate').onclick(); assert.match(f.tab.macroOutput,/macro_timezone_validation.*Asia\/Tokyo/);
  }
  const parsed={name:'m',connection:'db',queries:['q'],parameters:[[{name:'n',value:{type:'integer',value:1}}]]};
  const f=await fixture(async command=>command==='validate_macro_syntax'?parsed:{connection_matches:1,missing_queries:[]});
  await f.$('#macroTabValidate').onclick(); assert.doesNotMatch(f.tab.macroOutput,/macro_timezone_validation/);
});

test('standard edition hides the macro controls',async()=>{
  const f=await fixture(async()=>null,undefined,false);
  assert.equal(f.$('#btnMacroEditor').hidden,true);
  assert.equal(f.$('#btnMacroQueries').hidden,true);
  assert.equal(f.$('#macroTabRun').disabled,true);
  assert.equal(f.$('#macroTabRevoke').disabled,true);
  assert.equal(f.$('#macroTabHelp').disabled,true);
});

test('revocation uses the registered file and requires explicit confirmation',async()=>{
  for(const choice of [null,'revoke']) {
    const f=await fixture(async command=>command==='list_macro_revocations_for_file'?{names:['m'],next:null}:command==='prepare_macro_revocation'?{token:'token',name:'m'}:null,async()=>choice);
    await f.$('#macroTabRevoke').onclick();
    assert.equal(f.calls.some(([command])=>command==='confirm_macro_revocation'),choice==='revoke');
    if(choice==='revoke') assert.equal(f.tab.macroOutput,'macro_revoke_done');
  }
  const f=await fixture(async()=>{throw Error('must not invoke')});
  f.tab.file=null; await f.$('#macroTabRevoke').onclick();
  assert.equal(f.tab.macroOutput,'macro_approve_saved_required');
  assert.ok(!f.calls.some(([command])=>command==='prepare_macro_revocation'));
});

test('revocation is available for invalid or unsaved macro contents',async()=>{
  const f=await fixture(async command=>{if(command==='list_macro_revocations_for_file') return {names:['registered name'],next:null};if(command==='prepare_macro_revocation') return {token:'token',name:'registered name'};if(command==='confirm_macro_revocation') return;throw Error('syntax must not be parsed');},async()=> 'revoke');
  f.editor.value='invalid unsaved content';
  await f.$('#macroTabRevoke').onclick();
  assert.equal(f.tab.macroOutput,'macro_revoke_done');
  assert.ok(!f.calls.some(([command])=>command==='validate_macro_syntax'));
});

test('revocation stops when the macro changes during review or runs elsewhere',async()=>{
  let f;
  f=await fixture(async command=>command==='list_macro_revocations_for_file'?{names:['m'],next:null}:command==='prepare_macro_revocation'?{token:'token',name:'m'}:null,async()=>{f.editor.value='changed';return 'revoke';});
  await f.$('#macroTabRevoke').onclick();
  assert.ok(!f.calls.some(([command])=>command==='confirm_macro_revocation'));
  f=await fixture(async command=>{if(command==='list_macro_revocations_for_file') return {names:['m'],next:null};if(command==='prepare_macro_revocation') return {token:'token',name:'m'}; throw 'Macro is already running';},async()=> 'revoke');
  await f.$('#macroTabRevoke').onclick();
  assert.equal(f.tab.macroOutput,'macro_revoke_running');
});

test('multiple approvals require selecting a name before revocation confirmation',async()=>{
  const choices=['second','revoke'];
  const f=await fixture(async(command,args)=>{
    if(command==='list_macro_revocations_for_file') return {names:['first','second'],next:null};
    if(command==='prepare_macro_revocation') {assert.equal(args.name,'second');return {name:'second',token:'t'};}
    if(command==='confirm_macro_revocation') return;
    throw Error(command);
  },async()=>choices.shift());
  await f.$('#macroTabRevoke').onclick();
  assert.equal(f.tab.macroOutput,'macro_revoke_done');
  assert.equal(choices.length,0);
});

test('approval selection can move forward and back across pages',async()=>{
  let step=0;
  const f=await fixture(async(command,args)=>{
    if(command==='list_macro_revocations_for_file') return args.after===null?{names:['a','b'],next:'b'}:{names:['c'],next:null};
    if(command==='prepare_macro_revocation') {assert.equal(args.name,'c');return {name:'c',token:'t'};}
    if(command==='confirm_macro_revocation') return;
    throw Error(command);
  },async(_title,_message,choices)=>{
    step++;
    if(step===1 || step===3) return choices.find(([,label])=>label==='macro_revoke_next')[0];
    if(step===2) return choices.find(([,label])=>label==='macro_revoke_previous')[0];
    return step===4?'c':'revoke';
  });
  await f.$('#macroTabRevoke').onclick();
  assert.equal(f.tab.macroOutput,'macro_revoke_done'); assert.equal(step,5);
});

test('macro help does not execute or alter the editor',async()=>{
  const f=await fixture(async()=>null);
  f.$('#macroTabHelp').onclick();
  assert.match(f.tab.macroOutput,/macro_help_text[\s\S]*macro_help_v2[\s\S]*macro_command_notice[\s\S]*command "echo hello"[\s\S]*macro_help_import_examples/);
  assert.equal(f.editor.value,'saved');
  assert.ok(!f.calls.some(([command])=>command==='run_registered_macro' || command==='prepare_macro_approval'));
});

test('time-zone settings load, save changes and fail closed on errors',async()=>{
  let failSave=false;
  const f=await fixture(async(command,args)=>{
    if(command==='get_macro_timezone_settings') return {timezone:'UTC',rules_version:'2026f',zones:['UTC','Asia/Tokyo']};
    if(command==='set_macro_timezone') { assert.equal(args.timezone,'Asia/Tokyo');if(failSave) throw Error('private');return; }
    throw Error(command);
  });
  f.$('#settingsDlg').open=true; await f.ctx.VeqSqlMacroTabs.openSettings();
  assert.equal(f.$('#macroTimezoneSection').hidden,false); assert.equal(f.$('#macroTimezone').value,'UTC');
  f.$('#macroTimezone').value='Asia/Tokyo'; failSave=true;
  assert.equal(await f.ctx.VeqSqlMacroTabs.saveSettings(),false);
  assert.equal(f.$('#macroTimezoneStatus').textContent,'macro_timezone_save_failed');
  failSave=false; assert.equal(await f.ctx.VeqSqlMacroTabs.saveSettings(),true);
});

test('time-zone settings cannot save before the list loads',async()=>{
  let finish; const f=await fixture(command=>command==='get_macro_timezone_settings'?new Promise(resolve=>{finish=resolve;}):null);
  f.$('#settingsDlg').open=true; const pending=f.ctx.VeqSqlMacroTabs.openSettings();
  assert.equal(await f.ctx.VeqSqlMacroTabs.saveSettings(),false);
  finish({timezone:'UTC',zones:['UTC']}); await pending;
  assert.equal(await f.ctx.VeqSqlMacroTabs.saveSettings(),true);
});

test('invalid saved time zone requires an explicit recovery choice',async()=>{
  let saved;
  const f=await fixture(async(command,args)=>{
    if(command==='get_macro_timezone_settings') return {timezone:null,needs_recovery:true,zones:['UTC','Asia/Tokyo']};
    if(command==='set_macro_timezone') {saved=args.timezone;return;}
    throw Error(command);
  });
  f.$('#settingsDlg').open=true; await f.ctx.VeqSqlMacroTabs.openSettings();
  assert.equal(f.$('#macroTimezone').value,''); assert.equal(f.$('#settingsSave').disabled,true);
  assert.equal(f.$('#macroTimezoneStatus').textContent,'macro_timezone_recovery');
  assert.equal(await f.ctx.VeqSqlMacroTabs.saveSettings(),false); assert.equal(saved,undefined);
  f.$('#macroTimezone').value='UTC';f.$('#macroTimezone').onchange();
  assert.equal(f.$('#settingsSave').disabled,false);
  assert.equal(await f.ctx.VeqSqlMacroTabs.saveSettings(),true); assert.equal(saved,'UTC');
});

test('editor hint follows the active tab kind',async()=>{
  const f=await fixture(async()=>null);
  assert.equal(f.editor.placeholder,'macro_editor_hint');
  f.ctx.VeqSqlMacroTabs.render({kind:'sql'});
  assert.equal(f.editor.placeholder,'editor_hint');
});

test('an edit during reference lookup cannot publish a stale result',async()=>{
  let finish;
  const f=await fixture(command=>command==='validate_macro_syntax'?Promise.resolve({name:'m',connection:'db',queries:['q']}):new Promise(resolve=>{finish=resolve;}));
  const pending=f.$('#macroTabValidate').onclick();
  await new Promise(resolve=>setImmediate(resolve));
  f.editor.value='changed';
  finish({connection_matches:1,missing_queries:[]});
  await pending;
  assert.doesNotMatch(f.tab.macroOutput,/macro_refs_ok/);
});

test('approval rejects changed files and shows the reviewed source and SQL before confirmation',async()=>{
  for(const changed of [true,false]) {
    let shown='';
    const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m'}:command==='prepare_macro_approval'?{token:'review',preview:preview(changed?'other':'saved')}:null,
      async(_title,message)=>{shown=message;return 'approve';});
    await f.$('#macroTabApprove').onclick();
    const confirmed=f.calls.find(([command])=>command==='confirm_macro_approval');
    if(changed) {assert.equal(confirmed,undefined);assert.equal(f.tab.macroOutput,'macro_preview_mismatch');}
    else {assert.match(shown,/saved/);assert.match(shown,/SELECT 1/);assert.match(shown,/db\.sqlite/);assert.match(shown,/macro_timezone_detail.*UTC/);assert.equal(confirmed[1].token,'review');}
  }
});

test('approval displays import details and output-location warnings',async()=>{
  let shown=''; const p=preview();
  p.exports=['Z:/report.xlsx'];p.error_log_path='\\\\server\\share\\errors.log';
  p.imports=[{path:'C:/test.csv',destination:'inventory',total_rows:1,total_columns:1,columns:['code'],types:['text'],rows:[[{t:'Text',v:'001'}]]}];
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m'}:{token:'review',preview:p},async(_title,message)=>{shown=message;return null;});
  await f.$('#macroTabApprove').onclick();
  for(const text of ['C:/test.csv','inventory','code (text)','001','macro_csv_preview_notice','Z:/report.xlsx','macro_output_location_unknown','macro_output_unc_warning']) assert.ok(shown.includes(text),text);
  assert.ok(shown.indexOf('macro_csv_preview_notice') < shown.indexOf('saved'), 'Import warning must precede the macro source');
  assert.ok(!f.calls.some(([command])=>command==='confirm_macro_approval'));
});

test('import preview quotes text and escapes structural control characters',async()=>{
  let shown=''; const p=preview();
  p.imports=[{path:'C:/test.csv',destination:'x',total_rows:1,total_columns:3,
    columns:['name\tother','second','third'],types:['text','text','text'],
    rows:[[{t:'Text',v:'one\ntwo\tthree'},{t:'Text',v:'NULL'},{t:'Null'}]]}];
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m'}:{token:'review',preview:p},async(_title,message)=>{shown=message;return null;});
  await f.$('#macroTabApprove').onclick();
  assert.ok(shown.includes('name\\tother (text)\tsecond (text)\tthird (text)'));
  assert.ok(shown.includes('"one\\ntwo\\tthree"\t"NULL"\tNULL'));
});

test('import preview errors show safe position and never display backend text',async()=>{
  for(const [message,expected] of [['IMPORT_PREVIEW_INVALID:2:3','macro_import_preview_position'],['IMPORT_PREVIEW_INVALID:5:0','macro_import_preview_row'],['IMPORT_PREVIEW_COLUMN_NAME_TOO_LONG','macro_import_column_name_too_long'],['Cannot preview import','macro_import_preview_failed'],['Import preview timed out','macro_import_preview_timeout'],['private path and data','macro_approve_failed']]) {
    const f=await fixture(async command=>{if(command==='validate_macro_syntax') return {name:'m'};throw message;});
    await f.$('#macroTabApprove').onclick();
    assert.match(f.tab.macroOutput,new RegExp(expected));
    assert.ok(!f.tab.macroOutput.includes('private path and data'));
    if(message==='IMPORT_PREVIEW_INVALID:2:3') { assert.match(f.tab.macroOutput,/"row":"2"/);assert.match(f.tab.macroOutput,/"column":"3"/); }
  }
});

test('timestamp columns in a comparison are disclosed during validation and approval',async()=>{
  let shown='';
  const parsed={name:'m',connection:'db',queries:['q'],destinations:['History'],added_now_columns:[['executed_at']],steps:[{kind:'compare',table:'history'}]};
  const f=await fixture(async command=>command==='validate_macro_syntax'?parsed:command==='check_macro_references'?{connection_matches:1,missing_queries:[]}: {token:'review',preview:preview()},async(_title,message)=>{shown=message;return null;});
  await f.$('#macroTabValidate').onclick();
  assert.match(f.tab.macroOutput,/macro_timestamp_compare_warning/);
  await f.$('#macroTabApprove').onclick();
  assert.match(shown,/macro_timestamp_compare_warning/);
});

test('v2 nested timestamp and comparison display the warning',async()=>{
  let shown='';
  const parsed={name:'m',connection:'db',queries:['q'],steps:[],v2:{statements:[
    {kind:{If:{yes:[{kind:{AddTimestamp:{array:'rows',column:'at'}}}],no:[]}}},
    {kind:{Compare:{table:'history',keys:['id']}}}
  ]}};
  const f=await fixture(async command=>command==='validate_macro_syntax'?parsed:command==='check_macro_references'?{connection_matches:1,missing_queries:[]}: {token:'review',preview:preview()},async(_title,message)=>{shown=message;return null;});
  await f.$('#macroTabValidate').onclick();
  assert.match(f.tab.macroOutput,/macro_timestamp_compare_warning/);
  await f.$('#macroTabApprove').onclick();
  assert.match(shown,/macro_timestamp_compare_warning/);
});

test('timestamp warning is absent when a different result is compared',async()=>{
  const parsed={name:'m',connection:'db',queries:['q'],destinations:['History'],added_now_columns:[['executed_at']],steps:[{kind:'compare',table:'other'}]};
  const f=await fixture(async command=>command==='validate_macro_syntax'?parsed:{connection_matches:1,missing_queries:[]});
  await f.$('#macroTabValidate').onclick();
  assert.doesNotMatch(f.tab.macroOutput,/macro_timestamp_compare_warning/);
});

test('run requires saved contents and displays results and errors',async()=>{
  for(const failure of [null,'Macro history could not be recorded; execution stopped','Macro is already running','Macro time zone is unavailable']) {
    const f=await fixture(async command=>{if(command==='validate_macro_syntax') return {name:'m'}; if(failure) throw failure;return {run_id:'r1',total_results:1,baseline_stopped:true,exports:[],comparisons:[],results:[{total_rows:1,total_columns:1,columns:['id'],rows:[[{t:'Int',v:42}]]}]};});
    f.editor.value='unsaved';await f.$('#macroTabRun').onclick();assert.equal(f.tab.macroOutput,'macro_approve_saved_required');
    f.editor.value='saved';await f.$('#macroTabRun').onclick();
    if(failure) assert.equal(f.tab.macroOutput,failure.startsWith('Macro history')?'macro_recording_failed':failure.startsWith('Macro time zone')?'macro_run_timezone_unavailable':'macro_run_already_running');
    else {assert.match(f.tab.macroOutput,/42/);assert.match(f.tab.macroOutput,/macro_baseline_stopped/);assert.match(f.tab.macroOutput,/macro_timezone_validation/);}
  }
});

test('run preview preserves the distinction between text, null, and row separators',async()=>{
  const result={run_id:'r1',time_zone:'UTC',total_results:1,baseline_stopped:false,exports:[],comparisons:[],results:[{total_rows:1,total_columns:3,columns:['a\tb','c','d'],rows:[[{t:'Text',v:'one\ntwo'},{t:'Text',v:'NULL'},{t:'Null'}]]}]};
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m'}:result);
  await f.$('#macroTabRun').onclick();
  assert.match(f.tab.macroOutput,/macro_run_id/);
  assert.match(f.tab.macroOutput,/macro_result_count/);
  assert.ok(f.tab.macroOutput.includes('a\\tb\tc\td'));
  assert.ok(f.tab.macroOutput.includes('"one\\ntwo"\t"NULL"\tNULL'));
});

test('unavailable macro dependencies display actionable messages without exposing backend text',async()=>{
  for(const [message,expected] of [['This macro connection is not supported yet','macro_run_unsupported_connection'],['Registered query was not found','macro_run_missing_query'],['Registered queries exceed the macro size limit','macro_query_snapshot_limit'],['Macro connection was not found','macro_run_missing_connection'],['Macro connection name is ambiguous','macro_run_missing_connection']]) {
    const f=await fixture(async command=>{if(command==='validate_macro_syntax') return {name:'m'}; throw message;});
    await f.$('#macroTabRun').onclick();
    assert.equal(f.tab.macroOutput,expected);
  }
});

test('approval explains when referenced queries exceed the snapshot limit',async()=>{
  const f=await fixture(async command=>{if(command==='validate_macro_syntax') return {name:'m'}; throw 'Registered queries exceed the macro size limit';});
  await f.$('#macroTabApprove').onclick();
  assert.equal(f.tab.macroOutput,'macro_query_snapshot_limit');
  assert.ok(!f.calls.some(([command])=>command==='confirm_macro_approval'));
});

test('execution shows only recognized fixed error reasons',async()=>{
  for(const [message,reason] of [['Macro execution stopped (CONNECT_CANCEL_FAILED)','macro_error_CONNECT_CANCEL_FAILED'],['Macro execution stopped (QUERY_TIMEOUT)','macro_error_QUERY_TIMEOUT'],['Macro execution stopped (QUERY_CANCEL_FAILED)','macro_error_QUERY_CANCEL_FAILED'],['Macro execution stopped (COMMAND_STOP_UNCONFIRMED)','macro_error_COMMAND_STOP_UNCONFIRMED'],['Macro execution stopped (IMPORT_FAILED)','macro_error_IMPORT_FAILED'],['Macro execution stopped (SAVE_FAILED)','macro_error_SAVE_FAILED'],['Macro execution stopped (SECRET_VALUE)',null],['Macro execution stopped (QUERY_TIMEOUT) secret',null]]) {
    const f=await fixture(async command=>{if(command==='validate_macro_syntax') return {name:'m'}; throw message;});
    await f.$('#macroTabRun').onclick();
    assert.match(f.tab.macroOutput,/macro_run_failed/);
    if(reason) assert.match(f.tab.macroOutput,new RegExp(reason));
    else { assert.doesNotMatch(f.tab.macroOutput,/SECRET_VALUE|secret|macro_run_reason/); }
  }
});

test('history exposes recorded failures and interrupted status',async()=>{
  const f=await fixture(async command=>command==='macro_emergency_summary'?{count:0,truncated:false}:[{macro_id:'m',status:'running',started_at:'start',stage:'QUERY',run_id:'one'},
    {macro_id:'m',status:'failed',started_at:'start',finished_at:'end',stage:'STOPPED',rows:0,run_id:'two',error_code:'QUERY_FAILED',events:['Sample event']}]);
  await f.$('#macroTabHistory').onclick();
  for(const text of ['macro_status_running','macro_error_QUERY_FAILED','Sample event']) assert.ok(f.tab.macroOutput.includes(text));
});

test('run and history output follows language changes without rerunning or changing recorded values',async()=>{
  const f=await fixture(async command=>{
    if(command==='validate_macro_syntax') return {name:'m'};
    if(command==='run_registered_macro') return {run_id:'run <raw>',time_zone:'Asia/Tokyo',total_results:1,exports:['C:/文書.txt'],comparisons:[],results:[{total_rows:1,total_columns:1,columns:['名前'],rows:[[{t:'Text',v:'値 مرحبا'}]]}]};
    if(command==='list_macro_history') return [{macro_id:'マクロ <raw>',status:'failed',started_at:'start',stage:'QUERY',run_id:'run <raw>',error_code:'QUERY_FAILED',events:['vendor 日本語']},{macro_id:'unknown',status:'failed',started_at:'start',stage:'FUTURE_RAW_STAGE',run_id:'unknown'}];
    if(command==='macro_emergency_summary') return {count:1,truncated:false};
    throw Error('unexpected '+command);
  });
  let language='ja';f.ctx.SafeSqlI18n.translate=(key,values)=>language+':'+key+(values?JSON.stringify(values):'');
  await f.$('#macroTabRun').onclick();assert.match(f.tab.macroOutput,/ja:macro_run_preview/);
  assert.equal(f.$('#macroTabOutput').classList.contains('macro-history-output'),false);
  for (language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    f.ctx.VeqSqlMacroTabs.render(f.tab);
    assert.ok(f.tab.macroOutput.includes(language+':macro_run_preview'),language);
    assert.match(f.tab.macroOutput,/値 مرحبا/);assert.match(f.tab.macroOutput,/C:\/文書.txt/);
  }
  assert.equal(f.calls.filter(([command])=>command==='run_registered_macro').length,1);
  await f.$('#macroTabHistory').onclick();assert.match(f.tab.macroOutput,/hi:macro_status_failed/);
  assert.equal(f.$('#macroTabOutput').classList.contains('macro-history-output'),true);
  for (language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    f.ctx.VeqSqlMacroTabs.render(f.tab);
    assert.ok(f.tab.macroOutput.includes(language+':macro_status_failed'),language);
    assert.ok(f.tab.macroOutput.includes(language+':macro_error_QUERY_FAILED'),language);
    assert.ok(f.tab.macroOutput.includes(language+':macro_stage_QUERY'),language);
    assert.ok(f.tab.macroOutput.includes('FUTURE_RAW_STAGE'),language);
    assert.match(f.tab.macroOutput,/マクロ <raw>/);assert.match(f.tab.macroOutput,/vendor 日本語/);
  }
  assert.equal(f.calls.filter(([command])=>command==='list_macro_history').length,1);
  await f.$('#macroTabValidate').onclick();
  assert.equal(f.$('#macroTabOutput').classList.contains('macro-history-output'),false);
});

for(const failure of [false,true]) test(`pending history blocks execution and keeps ${failure?'failure':'results'} in its tab`,async()=>{
  let finish;
  const f=await fixture(command=>{
    if(command==='list_macro_history') return new Promise((resolve,reject)=>{finish=failure?reject:resolve;});
    if(command==='macro_emergency_summary') return {count:0,truncated:false};
    throw Error(`unexpected ${command}`);
  });
  const pending=f.$('#macroTabHistory').onclick();
  assert.equal(f.tab.macroBusy,true);
  await f.$('#macroTabRun').onclick();
  await f.$('#macroTabValidate').onclick();
  assert.ok(!f.calls.some(([command])=>command==='run_registered_macro' || command==='validate_macro_syntax'));
  f.setActive({kind:'sql'});
  finish(failure?Error('history failed'):[]);
  await pending;
  assert.equal(f.tab.macroOutput,failure?'macro_history_failed':'macro_history_empty');
  assert.equal(f.tab.macroBusy,false);
});

test('emergency recording failures remain visible even if history is unavailable',async()=>{
  for (const [summary,expected] of [[{count:2,truncated:false},'macro_emergency_count'],[{count:1,truncated:true},'macro_emergency_count_partial'],[null,'macro_emergency_unavailable']]) {
    const f=await fixture(async command=>{if(command==='list_macro_history') throw Error('database unavailable'); if(summary) return summary; throw Error('directory unavailable');});
    await f.$('#macroTabHistory').onclick();
    assert.match(f.tab.macroOutput,/macro_history_failed/);
    assert.ok(f.tab.macroOutput.includes(expected));
    assert.doesNotMatch(f.tab.macroOutput,/database unavailable|directory unavailable/);
  }
});

test('emergency file timestamp is shown only in the expected UTC format',async()=>{
  for(const [value,expected] of [['2026-11-25T12:34:56+00:00',true],['private path',false]]) {
    const f=await fixture(async command=>command==='macro_emergency_summary'?{count:1,truncated:false,latest_modified_utc:value}:[]);
    await f.$('#macroTabHistory').onclick();
    assert.equal(f.tab.macroOutput.includes('macro_emergency_modified'),expected);
    assert.doesNotMatch(f.tab.macroOutput,/private path/);
  }
});

test('a delayed validation cannot overwrite a subsequent run failure',async()=>{
  let finish, validations=0;
  const f=await fixture(command=>{
    if(command==='validate_macro_syntax') return ++validations===1 ? new Promise(resolve=>{finish=resolve;}) : Promise.resolve({name:'m'});
    if(command==='run_registered_macro') throw Error('run failed');
    throw Error(`unexpected ${command}`);
  });
  const pending=f.$('#macroTabValidate').onclick();
  await f.$('#macroTabRun').onclick();
  assert.equal(f.tab.macroOutput,'macro_run_failed');
  finish({name:'m',connection:'db',queries:['q']});
  await pending;
  assert.equal(f.tab.macroOutput,'macro_run_failed');
  assert.ok(!f.calls.some(([command])=>command==='check_macro_references'));
});

test('saved files in supported encodings reach review',async()=>{
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m'}:{token:'review',preview:preview()});
  f.tab.bom=true;
  await f.$('#macroTabApprove').onclick();
  assert.ok(f.calls.some(([command])=>command==='prepare_macro_approval'));
  f.calls.length=0;f.tab.encoding='shift_jis';
  await f.$('#macroTabApprove').onclick();
  assert.ok(f.calls.some(([command])=>command==='prepare_macro_approval'));
});

test('ambiguous Shift_JIS and UTF-8 interpretation cannot be approved',async()=>{
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m'}:{token:'review',preview:preview('¢')});
  f.tab.encoding='shift_jis';f.tab.savedText='ﾂ｢';f.editor.value='ﾂ｢';
  await f.$('#macroTabApprove').onclick();
  assert.equal(f.tab.macroOutput,'macro_preview_mismatch');
  assert.ok(!f.calls.some(([command])=>command==='confirm_macro_approval'));
});

for(const failure of [false,true]) test(`running macro reports ${failure?'failure':'success'} after edits`,async()=>{
  let finish;
  const f=await fixture(command=>command==='validate_macro_syntax'?Promise.resolve({name:'m'}):new Promise((resolve,reject)=>{finish=failure?reject:resolve;}));
  const pending=f.$('#macroTabRun').onclick();
  await new Promise(resolve=>setImmediate(resolve));
  f.editor.value='new text';f.tab.sql='new text';
  finish(failure?'query failed':{run_id:'r',total_results:0,results:[],comparisons:[],exports:[]});
  await pending;
  assert.match(f.tab.macroOutput,/macro_run_editor_changed/);
  assert.match(f.tab.macroOutput,failure?/macro_run_failed/:/macro_run_preview/);
  assert.equal(f.tab.macroBusy,false);
});

test('running macro keeps its result in the original tab after switching away',async()=>{
  let finish;
  const f=await fixture(command=>command==='validate_macro_syntax'?Promise.resolve({name:'m'}):new Promise(resolve=>{finish=resolve;}));
  const pending=f.$('#macroTabRun').onclick();
  await new Promise(resolve=>setImmediate(resolve));
  f.setActive({kind:'sql'});f.editor.value='SELECT 1';
  finish({run_id:'r',total_results:0,results:[],comparisons:[],exports:[]});
  await pending;
  assert.match(f.tab.macroOutput,/macro_run_preview/);
  assert.doesNotMatch(f.tab.macroOutput,/macro_run_editor_changed/);
});

test('approval completion remains visible after the editor changes',async()=>{
  let finish;
  const f=await fixture(command=>{
    if(command==='validate_macro_syntax') return Promise.resolve({name:'m'});
    if(command==='prepare_macro_approval') return Promise.resolve({token:'review',preview:preview()});
    if(command==='confirm_macro_approval') return new Promise(resolve=>{finish=resolve;});
    throw Error(command);
  });
  const pending=f.$('#macroTabApprove').onclick();
  await new Promise(resolve=>setImmediate(resolve));
  f.editor.value='changed';f.tab.sql='changed';finish();await pending;
  assert.match(f.tab.macroOutput,/macro_approval_editor_changed/);
  assert.match(f.tab.macroOutput,/macro_approved/);
});

for(const refreshFails of [false,true]) test(`failed macro refreshes previously saved results${refreshFails?' and reports refresh failure':''}`,async()=>{
  let refreshes=0;
  const f=await fixture(async command=>{
    if(command==='validate_macro_syntax') return {name:'m',destinations:['Saved']};
    if(command==='run_registered_macro') throw Error('later step failed');
    throw Error(command);
  });
  f.ctx.refreshSavedResultTree=async()=>{refreshes++;if(refreshFails) throw Error('tree unavailable');};
  await f.$('#macroTabRun').onclick();
  assert.equal(refreshes,1);
  assert.match(f.tab.macroOutput,/macro_run_failed/);
  if(refreshFails) assert.match(f.tab.macroOutput,/macro_tree_refresh_failed/);
});


test('structured approval retains import rows, saved destinations, warnings and commands',async()=>{
  const p=preview(); p.saved_arrays=['archive']; p.exports=['Z:/report.xlsx'];
  p.imports=[{path:'C:/test.csv',destination:'inventory',total_rows:1,total_columns:1,columns:['code'],types:['text'],rows:[[{t:'Text',v:'001'}]]}];
  let box;
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m',os_commands:['echo hello']}:{token:'review',preview:p},
    async(_title,_details,_choices,view)=>{box={children:[],appendChild(el){this.children.push(el);}};view(box);return null;});
  f.ctx.document.createElement=tag=>({tagName:tag,className:'',textContent:'',innerHTML:''});
  await f.$('#macroTabApprove').onclick();
  const shown=box.children.map(el=>el.textContent).join('\n');
  for(const expected of ['echo hello','saved','SELECT 1','C:/test.csv','inventory','code (text)','001','VEQSQL.archive','Z:/report.xlsx','macro_output_location_unknown']) assert.ok(shown.includes(expected),expected);
  assert.ok(shown.indexOf('macro_csv_preview_notice') < shown.indexOf('saved'), 'Import warning must be visible before the macro source');
  assert.ok(!f.calls.some(([command])=>command==='confirm_macro_approval'));
});


test('network query approval shows DB permissions notice in both views',async()=>{
  const p=preview();p.connection_kind='sqlite';p.query_connection_kinds=['postgres'];
  let box,details;
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m'}:{token:'review',preview:p},
    async(_title,text,_choices,view)=>{details=text;box={children:[],appendChild(el){this.children.push(el);}};view(box);return null;});
  f.ctx.document.createElement=tag=>({tagName:tag,className:'',textContent:'',innerHTML:''});
  await f.$('#macroTabApprove').onclick();
  assert.ok(details.includes('macro_db_readonly_notice'));
  assert.ok(box.children.some(el=>el.textContent==='macro_db_readonly_notice'));
});


test('validation reports invalid query-specific connections',async()=>{
  const f=await fixture(async command=>command==='validate_macro_syntax'?{name:'m'}:
    {connection_matches:1,connection_supported:true,missing_queries:[],missing_query_connections:['missing-q'],
     ambiguous_query_connections:['duplicate-q'],unsupported_query_connections:['unsupported-q']});
  await f.$('#macroTabValidate').onclick();
  for(const expected of ['macro_refs_connection_missing','missing-q','macro_refs_connection_ambiguous','duplicate-q',
    'macro_refs_connection_unsupported','unsupported-q']) assert.ok(f.tab.macroOutput.includes(expected),expected);
  assert.doesNotMatch(f.tab.macroOutput,/macro_refs_ok/);
});
