const test=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const vm=require('node:vm');
const path=require('node:path');
const source=fs.readFileSync(path.join(__dirname,'../about.js'),'utf8');
test('support dialog shows and copies information only when requested',async()=>{
  const nodes=Object.fromEntries(['btnAbout','aboutDlg','supportInformation','copySupportInformation','supportInformationStatus'].map(id=>[id,{textContent:'',disabled:false,showModal(){this.open=true}}]));
  const info={id:'VS1-00112233445566778899AABBCCDDEEFF',first_created_utc:'2026-11-30T00:00:00Z',os:'windows',os_version:'test',app_version:'1.1.0',edition:'Free'};
  let copied=null;
  const c=vm.createContext({$:id=>nodes[id],menu:{open:true},version:{dataset:{}},tr:key=>key,setMessage:(el,key)=>{el.textContent=key},
    app:{core:{invoke:async command=>command==='app_version'?'1.1.0':info}},navigator:{clipboard:{writeText:async text=>{copied=text}}}});
  const start=source.indexOf('  $("btnAbout").onclick'),end=source.indexOf('  $("btnLicenses").onclick',start);
  vm.runInContext(source.slice(start,end),c);
  await nodes.btnAbout.onclick();
  assert.equal(nodes.aboutDlg.open,true);assert.deepEqual(JSON.parse(nodes.supportInformation.textContent),info);
  assert.equal(nodes.copySupportInformation.disabled,false);assert.equal(copied,null);
  await nodes.copySupportInformation.onclick();assert.deepEqual(JSON.parse(copied),info);
});
