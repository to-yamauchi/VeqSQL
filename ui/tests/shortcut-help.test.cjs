const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),vm=require('node:vm'),path=require('node:path');
const ui=path.join(__dirname,'..');
test('new workspace starts empty without changing restoration',()=>{
 const source=fs.readFileSync(path.join(ui,'app.js'),'utf8');
 assert.match(source,/S\.tabs\.push\(\{ id: \+\+S\.seq, kind:"sql", title: queryTitle\(1\), queryNumber:1, sql: "", conn: null/);
 assert.match(source,/async function initializeWorkspace\(/);
});
test('F1 opens and closes help, category tabs switch and Mac shortcuts are displayed',()=>{
 const listeners={},elements={},tabs=[];
 const mk=id=>elements[id]={id,hidden:false,open:false,dataset:{},attrs:{},events:{},addEventListener(type,fn){this.events[type]=fn},setAttribute(k,v){this.attrs[k]=v},getAttribute(k){return this.attrs[k]},focus(){},showModal(){this.open=true},close(){this.open=false}};
 const dialog=mk('shortcutHelpDlg'),button=mk('btnShortcutHelp'),menu=mk('helpMenu'),key=mk('key');key.dataset.shortcut='Ctrl+Shift+F';
 for(const suffix of ['General','Sql','Macro']){const tab=mk('tab'+suffix),panel=mk('panel'+suffix);tab.attrs['aria-controls']=panel.id;tabs.push(tab)}
 dialog.querySelectorAll=s=>s==='[role="tab"]'?tabs:[key];
 const document={getElementById:id=>elements[id],querySelector:s=>s==='dialog[open]'&&dialog.open?dialog:null,addEventListener:(type,fn)=>listeners[type]=fn};
 const context=vm.createContext({document,VeqSqlPlatform:{shortcut:s=>s.replace('Ctrl+','Cmd+')}});
 vm.runInContext(fs.readFileSync(path.join(ui,'shortcut-help.js'),'utf8'),context);
 let prevented=false;listeners.keydown({key:'F1',preventDefault(){prevented=true}});assert.equal(prevented,true);assert.equal(dialog.open,true);assert.equal(key.textContent,'Cmd+Shift+F');
 tabs[1].events.click();assert.equal(elements.panelSql.hidden,false);assert.equal(elements.panelGeneral.hidden,true);assert.equal(tabs[1].attrs['aria-selected'],'true');
 listeners.keydown({key:'F1',preventDefault(){}});assert.equal(dialog.open,false);
});
