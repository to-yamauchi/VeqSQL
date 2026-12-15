const test=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const vm=require('node:vm');
const source=fs.readFileSync(require('node:path').join(__dirname,'../macro-tasks.js'),'utf8');

function fixture(options={}) {
  const els=new Map();
  function element(id) {
    if (!els.has(id)) els.set(id,{id,hidden:false,value:'',_text:'',disabled:false,children:[],open:false,
      get textContent(){return this.children.length ? this.children.map(child=>child.textContent).join('') : this._text;},
      set textContent(value){this._text=String(value);this.children=[];},
      classList:{add(){}},addEventListener(name,fn){this['on_'+name]=fn;},replaceChildren(...children){this._text='';this.children=children;},focus(){},
      showModal(){this.open=true;},close(){this.open=false;}});
    return els.get(id);
  }
  const tab={kind:'macro',file:{id:7},savedText:'script'};
  const calls=[];
  const events={};
  let selected=options.selected ?? null, menu=[];
  const invoke=async (name,args)=>{
    calls.push([name,args]);
    if(name==='macro_feature_enabled')return true;
    if(name==='list_macro_tasks')return options.tasks ?? [];
    if(name==='list_macro_calendars')return {};
    if(name==='list_macro_business_plans')return options.plans ?? {};
    if(name==='app_edition')return 'Free';
    if(name==='selected_free_macro_task')return selected;
    if(name==='select_free_macro_task'){selected=args.id;return;}
    if(name==='cancel_scheduled_macro')return;
    if(name==='validate_macro_syntax')return {name:'Daily'};
    if(name==='get_macro_timezone_settings')return {timezone:'Asia/Tokyo'};
    if(name==='create_macro_task'){if(options.allowCreate)return;throw Error('task registration failed');}
    throw Error('unexpected command');
  };
  const ctx=vm.createContext({$:element,document:{documentElement:{lang:options.language || 'ja'},createElement:()=>element(Symbol()),createTextNode:text=>({textContent:text})},
    T:{event:{listen:(name,fn)=>{events[name]=fn;return Promise.resolve();}}},invoke,workspaceReady:Promise.resolve(),curTab:()=>tab,editor:{value:'script'},
    SafeSqlI18n:options.i18n || {translate:(key,values)=>key+(values?.count===undefined?'':':'+values.count)},VeqSqlLocaleFormat:require('../locale-format.js'),showMenu(_x,_y,items){menu=items;},fileChoice:async()=>null,console});
  ctx.refreshSavedResultTree=async()=>{calls.push(['refreshSavedResultTree']);};
  vm.runInContext(source,ctx);
  return {element,calls,tab,events,menu:()=>menu};
}
const tick=()=>new Promise(resolve=>setImmediate(resolve));
test('task stop requests only the selected task id',async()=>{
  const f=fixture({tasks:[{id:'task-a',macro_id:'shared',interval_seconds:900},{id:'task-b',macro_id:'shared',interval_seconds:900}]});
  await tick();await tick();
  f.element('#macroTaskList').children[1].oncontextmenu({preventDefault(){},stopPropagation(){},clientX:0,clientY:0});
  const stop=f.menu().find(item=>item.menuKey==='stop');assert.ok(stop);await stop.fn();
  const call=f.calls.find(([name])=>name==='cancel_scheduled_macro');
  assert.equal(call[1].id,'task-b');
  assert.equal(f.element('#macroTaskStatus').textContent,'pending_stop');
});
test('language change immediately replaces the previous task status',async()=>{
  const f=fixture();await tick();await tick();
  f.element('#macroTaskStatus').textContent='old language';
  f.element('#languageSelect').on_change();
  assert.equal(f.element('#macroTaskStatus').textContent,'legacy_6dc96d99ab72');
  await tick();await tick();assert.ok(f.element('#macroTaskStatus').textContent.includes('macro_task_empty'));
});
test('interval task title uses translation and preserves macro name and duration',async()=>{
  const f=fixture({tasks:[{id:'A',macro_id:'日本語 <raw>',interval_seconds:900}]});await tick();await tick();
  assert.equal(f.element('#macroTaskList').children[0].title,'日本語 <raw> / macro_task_interval_display:15');
});
test('task names and failure status use all ten languages without changing user data',async()=>{
  const i18n=require('../i18n.js'),name='業務 <raw> مرحبا';
  try {
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      const f=fixture({language,i18n,tasks:[{id:name,macro_id:name,interval_seconds:900}]});await tick();await tick();
      const item=f.element('#macroTaskList').children[0];
      assert.equal(item.textContent,name,language);
      assert.ok(item.title.startsWith(name+' / '),language);
      await f.events['macro-task-finished']({payload:{id:name,ok:false}});
      assert.equal(f.element('#macroTaskStatus').textContent,i18n.translate('macro_task_failed',{name}),language);
      assert.ok(f.element('#macroTaskStatus').textContent.includes(name),language);
      assert.equal(f.element('#macroTaskStatus').children[1].textContent,name,language);
      assert.equal(f.element('#macroTaskStatus').children[1].dir,'auto',language);
    }
  } finally {i18n.setLanguage('ja');}
});
test('task registration errors do not remove existing tasks',async()=>{
  const f=fixture();await tick();await tick();
  f.element('#macroTaskNew').onclick({preventDefault(){},stopPropagation(){}});await tick();
  assert.equal(f.element('#macroTaskDlg').open,true);
  await f.element('#macroTaskForm').onsubmit({preventDefault(){}});
  assert.equal(f.element('#macroTaskFormStatus').textContent,'macro_task_error');
  assert.equal(f.element('#macroTaskDlg').open,true);
  assert.equal(f.calls.filter(([name])=>name==='create_macro_task').length,1);
  assert.equal(f.calls.some(([name])=>name==='remove_macro_task'),false);
});
test('an open task form retranslates its validation error without changing the input or resubmitting',async()=>{
  const i18n=require('../i18n.js');
  try {
    i18n.setLanguage('ja');const f=fixture({i18n});await tick();await tick();
    f.element('#macroTaskNew').onclick({preventDefault(){},stopPropagation(){}});await tick();
    f.element('#macroTaskName').value='業務 <raw>';
    f.element('#macroScheduleType').value='weekly';
    await f.element('#macroTaskForm').onsubmit({preventDefault(){}});
    assert.equal(f.element('#macroTaskFormStatus').textContent,i18n.translate('macro_schedule_required'));
    for(const lang of ['en','zh-CN','ko','es','de','fr','ar','pt-BR','hi','ja']) {
      i18n.setLanguage(lang);f.element('#languageSelect').on_change();
      assert.equal(f.element('#macroTaskFormStatus').textContent,i18n.translate('macro_schedule_required'),lang);
      assert.equal(f.element('#macroTaskName').value,'業務 <raw>',lang);
      assert.equal(f.element('#macroScheduleType').value,'weekly',lang);
    }
    assert.equal(f.calls.filter(([name])=>name==='create_macro_task').length,0);
  } finally {i18n.setLanguage('ja');}
});
test('scheduled task failures remain visible and refresh partially saved results',async()=>{
  const f=fixture();await tick();await tick();
  await f.events['macro-task-finished']({payload:{id:'Daily',ok:false}});
  assert.equal(f.element('#macroTaskStatus').textContent,'macro_task_failed');
  assert.ok(f.calls.some(([name])=>name==='refreshSavedResultTree'));
  f.events['macro-scheduler-error']();
  assert.equal(f.element('#macroTaskStatus').textContent,'macro_task_scheduler_error');
  await f.events['macro-task-finished']({payload:{id:'Daily',ok:true,skipped:true}});
  assert.equal(f.element('#macroTaskStatus').textContent,'macro_task_skipped');
  await f.events['macro-task-finished']({payload:{id:'Daily',ok:false,unknown:true}});
  assert.equal(f.element('#macroTaskStatus').textContent,'macro_task_unknown');
});
test('all existing tasks remain available without an edition selection',async()=>{
  const f=fixture({tasks:[{id:'A',macro_id:'macro',interval_seconds:60},{id:'B',macro_id:'macro',interval_seconds:60}]});
  await tick();await tick();
  const list=f.element('#macroTaskList');
  assert.deepEqual(list.children.map(x=>x.textContent),['A','B']);
  list.children[1].oncontextmenu({preventDefault(){},stopPropagation(){},clientX:1,clientY:2});
  assert.equal(f.menu().some(x=>x.menuKey==='macro_task_select'),false);
  assert.equal(f.calls.some(([name])=>name==='selected_free_macro_task'),false);
  assert.equal(f.calls.some(([name])=>name==='remove_macro_task'),false);
});
test('calendar registration passes the anchor date, time and macro time zone',async()=>{
  const f=fixture({allowCreate:true});await tick();await tick();
  f.element('#macroTaskNew').onclick({preventDefault(){},stopPropagation(){}});await tick();
  f.element('#macroScheduleType').value='biweekly';
  f.element('#macroScheduleDate').value='2026-12-01';
  f.element('#macroScheduleTime').value='09:30';
  await f.element('#macroTaskForm').onsubmit({preventDefault(){}});
  const call=f.calls.find(([name])=>name==='create_macro_task');
  assert.equal(call[1].calendar.frequency,'biweekly');
  assert.equal(call[1].calendar.start_date,'2026-12-01');
  assert.equal(call[1].calendar.time,'09:30');
  assert.equal(call[1].calendar.zone,'Asia/Tokyo');
  assert.equal(call[1].nextBusinessDay,false);
});
test('next business day is opt-in and passed to the scheduler',async()=>{
  const f=fixture({allowCreate:true});await tick();await tick();
  f.element('#macroTaskNew').onclick({preventDefault(){},stopPropagation(){}});await tick();
  assert.equal(f.element('#macroNextBusinessDay').checked,false);
  f.element('#macroNextBusinessDay').checked=true;
  await f.element('#macroTaskForm').onsubmit({preventDefault(){}});
  assert.equal(f.calls.find(([name])=>name==='create_macro_task')[1].nextBusinessDay,true);
});
test('business schedules distinguish shifted, unavailable and completed plans',async()=>{
  const tasks=['shifted','unavailable','completed'].map(id=>({id,macro_id:'macro',interval_seconds:60}));
  const plans={shifted:{base_at:1795816800,next_at:1795989600,zone:'Asia/Tokyo',available:true,completed:false},
    unavailable:{zone:'Asia/Tokyo',available:false,completed:false},completed:{zone:'Asia/Tokyo',available:true,completed:true}};
  const f=fixture({tasks,plans});await tick();await tick();
  const rows=f.element('#macroTaskList').children;
  assert.match(rows[0].textContent,/macro_business_next/);
  assert.match(rows[0].textContent,/macro_business_shifted/);
  assert.match(rows[1].textContent,/macro_business_unavailable/);
  assert.match(rows[2].textContent,/macro_business_completed/);
});
