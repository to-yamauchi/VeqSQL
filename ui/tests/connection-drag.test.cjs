const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const source = fs.readFileSync(require('node:path').join(__dirname, '../app.js'), 'utf8');
function setup() {
  const events = {}, saves = [];
  const tree = {addEventListener:(name,fn)=>events[name]=fn,contains:()=>true,querySelector:()=>null,setPointerCapture(){}};
  const document = {elementFromPoint:()=>null};
  const ctx = vm.createContext({
    $: s => s === '#tree' ? tree : {value:''}, T:false, workspaceAvailable:true, document, setTimeout:fn=>fn(),
    S:{conns:[{id:'a'},{id:'b'},{id:'c'},{id:'saved'},{id:'log'}]},
    SAVED_RESULTS_ID:'saved', MACRO_HISTORY_ID:'log', folderChanged:()=>saves.push(true)
  });
  const block=source.slice(source.indexOf('// Connection ordering is UI metadata'),source.indexOf('const folderText ='));
  vm.runInContext('let connectionFolders=[{id:"f1",open:true},{id:"f2",open:true}], connectionFolderAssignments=Object.create(null), connectionOrder=[];\n'+block,ctx);
  const node = id => ({dataset:{c:id}, getBoundingClientRect:()=>({top:0}),offsetHeight:20});
  const folder = id => ({dataset:{folderId:id},getBoundingClientRect:()=>({top:0}),offsetHeight:20});
  const target = (n,f) => ({closest: selector => selector === '.node.conn[draggable="true"]' ? n : selector === '.connection-folder' ? f : null});
  const transfer = {setData(){},effectAllowed:'',dropEffect:''};
  function move(from,to) { events.dragstart({target:from,dataTransfer:transfer,preventDefault(){}}); events.drop({target:to,preventDefault(){},clientY:1}); }
  return {ctx,events,node,folder,target,move,saves,transfer,document};
}
test('dragging connections to a folder and reordering persists workspace metadata',()=>{
  const t=setup(); t.move(t.target(t.node('a')),t.target(null,t.folder('f1')));
  assert.equal(vm.runInContext('connectionFolderAssignments.a',t.ctx),'f1');
  t.move(t.target(t.node('b')),t.target(t.node('a')));
  assert.equal(vm.runInContext('connectionFolderAssignments.b',t.ctx),'f1');
  assert.deepEqual(Array.from(vm.runInContext('connectionOrder',t.ctx)),['c','b','a']);
  t.move(t.target(t.node('a')),t.target());
  assert.equal(vm.runInContext('connectionFolderAssignments.a',t.ctx),undefined);
  assert.equal(t.saves.length,3);
});
test('folder reordering never deletes connections; unavailable storage prevents dragging',()=>{
  const t=setup(); t.move(t.target(null,t.folder('f2')),t.target(null,t.folder('f1')));
  assert.deepEqual(Array.from(vm.runInContext('connectionFolders.map(f=>f.id)',t.ctx)),['f2','f1']);
  assert.equal(t.ctx.S.conns.length,5);
  vm.runInContext('T=true; workspaceAvailable=false',t.ctx); let prevented=false;
  t.events.dragstart({target:t.target(t.node('a')),dataTransfer:t.transfer,preventDefault(){prevented=true;}});
  assert.equal(prevented,true); assert.equal(t.saves.length,1);
});


test('pointer drag moves a connection into a folder when Tauri handles file drops',()=>{
 const t=setup(), source=t.target(t.node('a')), dest=t.target(null,t.folder('f1'));
 t.ctx.T=true; t.document.elementFromPoint=()=>dest;
 t.events.pointerdown({button:0,pointerId:7,clientX:5,clientY:5,target:source});
 t.events.pointermove({pointerId:7,clientX:25,clientY:25,preventDefault(){}});
 t.events.pointerup({pointerId:7,clientX:25,clientY:25,preventDefault(){}});
 assert.equal(vm.runInContext('connectionFolderAssignments.a',t.ctx),'f1'); assert.equal(t.saves.length,1);
});
test('pointer cancellation and ordinary clicks do not move connections',()=>{
 const t=setup();t.ctx.T=true;const source=t.target(t.node('a'));
 t.events.pointerdown({button:0,pointerId:1,clientX:5,clientY:5,target:source});
 t.events.pointerup({pointerId:1,clientX:5,clientY:5});
 t.events.pointerdown({button:0,pointerId:2,clientX:5,clientY:5,target:source});t.events.pointercancel();
 assert.equal(t.saves.length,0);
});
