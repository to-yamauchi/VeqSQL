const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const root=path.join(__dirname,'..','..','src-tauri');
test('shared and Windows windows retain the requested minimum dimensions',()=>{
 for(const name of ['tauri.conf.json','tauri.windows.conf.json']){
  const w=JSON.parse(fs.readFileSync(path.join(root,name),'utf8')).app.windows[0];
  assert.equal(w.minWidth,1280,name);assert.equal(w.minHeight,720,name);
  assert.ok(w.width>=w.minWidth&&w.height>=w.minHeight,name);
 }
 const mac=JSON.parse(fs.readFileSync(path.join(root,'tauri.macos.conf.json'),'utf8'));
 assert.equal(mac.app?.windows,undefined,'macOS must inherit the shared minimum');
});
