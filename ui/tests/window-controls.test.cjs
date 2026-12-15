const test=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const vm=require('node:vm');
const source=fs.readFileSync(require('node:path').join(__dirname,'../window-controls.js'),'utf8');

test('Windows title buttons use the guarded close request',()=>{
  const calls=[];
  const win={minimize:()=>calls.push('minimize'),toggleMaximize:()=>calls.push('maximize'),close:()=>calls.push('close')};
  const elements=Object.fromEntries(['windowControls','windowMinimize','windowMaximize','windowClose'].map(id=>[id,{hidden:true,addEventListener(_event,fn){this.click=fn;}}]));
  vm.runInNewContext(source,{window:{__TAURI__:{window:{getCurrentWindow:()=>win}}},navigator:{userAgent:'Windows'},document:{getElementById:id=>elements[id]},console});
  assert.equal(elements.windowControls.hidden,false);
  elements.windowMinimize.click();elements.windowMaximize.click();elements.windowClose.click();
  assert.deepEqual(calls,['minimize','maximize','close']);
});
test('macOS keeps its native window controls',()=>{
  let requested=false;
  vm.runInNewContext(source,{window:{__TAURI__:{window:{getCurrentWindow:()=>{requested=true;}}}},navigator:{userAgent:'Macintosh'},document:{},console});
  assert.equal(requested,false);
});
