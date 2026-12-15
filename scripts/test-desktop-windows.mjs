import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { readFile, readdir, rename, stat, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { createServer, connect as netConnect } from 'node:net';
import { fileURLToPath } from 'node:url';

const [, , port, reportDir, labSize, rounds, maxWebviewMib, mode, postgresCommand, childPid, macroProfile] = process.argv;
const cases = [], samples = [];
const engines = ['LabSQLite', 'LabAccess', 'LabPostgreSQL', 'LabMySQL', 'LabMariaDB', 'LabSQLServer', 'LabOracle'];

async function until(probe, label, seconds = 25) {
  const deadline = Date.now() + seconds * 1000;
  while (Date.now() < deadline) {
    const value = await probe();
    if (value) return value;
    await delay(100);
  }
  throw new Error(label);
}

async function openWebView() {
  const target = await until(async () => {
    try {
      const result = await fetch('http://127.0.0.1:' + Number(port) + '/json/list', { signal: AbortSignal.timeout(1000) });
      const pages = (await result.json()).filter(item => item.type === 'page' && item.url === 'http://tauri.localhost/');
      if (pages.length === 1) return pages[0];
    } catch { /* WebView is still starting. */ }
    return null;
  }, 'Isolated VeqSQL WebView did not start', 90);
  const endpoint = new URL(target.webSocketDebuggerUrl);
  assert.equal(endpoint.protocol, 'ws:');
  assert.equal(endpoint.hostname, '127.0.0.1');
  assert.equal(endpoint.port, port);
  const socket = new WebSocket(endpoint);
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('WebView connection timed out')), 10000);
    socket.addEventListener('open', () => { clearTimeout(timer); resolve(); }, { once: true });
    socket.addEventListener('error', () => { clearTimeout(timer); reject(new Error('WebView connection failed')); }, { once: true });
  });
  const pending = new Map();
  let id = 0;
  socket.addEventListener('message', event => {
    const message = JSON.parse(event.data);
    const request = pending.get(message.id);
    if (!request) return;
    clearTimeout(request.timer);
    pending.delete(message.id);
    if (message.error) request.reject(new Error(message.error.message));
    else request.resolve(message.result);
  });
  socket.addEventListener('close', () => {
    for (const request of pending.values()) {
      clearTimeout(request.timer);
      request.reject(new Error('WebView closed before responding'));
    }
    pending.clear();
  });
  function call(method, params = {}) {
    return new Promise((resolve, reject) => {
      const requestId = ++id;
      const timer = setTimeout(() => {
        pending.delete(requestId);
        reject(new Error('WebView timed out: ' + method));
      }, 25000);
      pending.set(requestId, { resolve, reject, timer });
      socket.send(JSON.stringify({ id: requestId, method, params }));
    });
  }
  return {
    call, close: () => socket.close(),
    async eval(expression) {
      const callSite=new Error('UI evaluation call site').stack;
      const response = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
      if (response.exceptionDetails) throw new Error((response.exceptionDetails.exception?.description || 'UI script failed')+'\n'+callSite);
      return response.result.value;
    },
  };
}

async function runCase(name, action) {
  const started = Date.now();
  try {
    await action();
    cases.push({ name, passed: true, milliseconds: Date.now() - started });
    console.log('PASS ' + name);
  } catch (error) {
    cases.push({ name, passed: false, milliseconds: Date.now() - started, error: error.message });
    throw error;
  }
}

async function main({ eval: evaluate, call }) {
  const singleEngines={postgres:'LabPostgreSQL',mysql:'LabMySQL',mariadb:'LabMariaDB',sqlserver:'LabSQLServer',oracle:'LabOracle'};
  const singleEngine=mode.startsWith('i18n-single-') ? singleEngines[mode.slice('i18n-single-'.length)] : null;
  const expected = mode === 'multi-comparison-checks' && process.env.VEQSQL_COMPARISON_ENGINE ? [process.env.VEQSQL_COMPARISON_ENGINE] : mode === 'procedure-checks' ? engines.filter(name=>name!=='LabAccess') : mode === 'i18n-worker-budget' ? ['LabOracle'] : singleEngine ? [singleEngine] : mode === 'i18n-db-type-smoke' ? ['LabPostgreSQL'] : Number(labSize) ? engines : mode === 'i18n-access-smoke' ? ['LabSQLite','LabAccess'] : ['LabSQLite'];
  await until(() => evaluate('typeof S !== "undefined" && !$(".app").inert && !S.busy.size && ' +
    JSON.stringify(expected) + '.every(name=>S.conns.some(c=>c.name===name && S.open.has(c.id)))'),
  'Not all dedicated DB connections were opened', 90);

  const select = name => evaluate('newTab(undefined,"",S.conns.find(c=>c.name===' +
    JSON.stringify(process.env.VEQSQL_ACCESS_NATIVE === '1' && name === 'LabAccess' ? 'LabAccessNative' : name) + ').id); S.exp.clear(); renderTree();');
  const settled = (seconds = 90) => until(() => evaluate('!runActivity.has(curTab()) && curTab().outcomes!==globalThis.qaPrior'), 'SQL did not produce a result', seconds);
  async function submit(sql, expectedState = 'done') {
    if (process.env.VEQSQL_ACCESS_NATIVE === '1') sql=sql.replaceAll('"LabAccess"','"LabAccessNative"');
    for (let attempt = 0; attempt < 60; attempt++) {
      await evaluate('globalThis.qaPrior=curTab().outcomes; setMsg(""); editor.value=' +
        JSON.stringify(sql) + '; saveEditor(); paintEditor(); $("#btnRun").click(); true');
      const state = await until(() => evaluate('$("#federatedConfirmDlg").open ? "review" : !runActivity.has(curTab()) ? "done" : null'),
        'SQL did not finish or open its review', 90);
      if (state === 'done') {
        const info = await evaluate('({changed:curTab().outcomes!==globalThis.qaPrior,message:$("#stMsg").textContent})');
        if (!info.changed && /busy|current operation|接続が使用中|^Connected to VEQSQL$/i.test(info.message)) {
          await delay(250);
          continue;
        }
        assert.ok(info.changed, info.message);
      }
      assert.equal(state, expectedState, await evaluate('curTab().outcomes[0]?.message || $("#stMsg").textContent'));
      return;
    }
    throw new Error('Connection remained busy');
  }
  async function scalar(sql) {
    await submit(sql);
    const result = await evaluate('curTab().outcomes[0]');
    assert.equal(result.status, 'ok', result.message);
    return result.result.rows[0][0].v;
  }
  async function endReview(confirmation) {
    if (confirmation === null) await evaluate('$("#federatedConfirmCancel").click(); true');
    else await evaluate('$("#federatedExpectedRows").value=' + JSON.stringify(confirmation) +
      '; $("#federatedExpectedRows").dispatchEvent(new Event("input")); $("#federatedConfirmForm").requestSubmit(); true');
    await settled();
  }
  async function changeReviewLimit(value) {
    await evaluate('$("#btnSettings").click(); $("#reviewLimit").value=' + JSON.stringify(value) +
      '; $("#reviewLimit").dispatchEvent(new Event("change"));');
    await until(() => evaluate('!$("#settingsSave").disabled'), 'Settings did not become ready');
    await evaluate('$("#settingsForm").requestSubmit();');
    await until(() => evaluate('!$("#settingsDlg").open'), 'Settings save did not finish');
    assert.equal(await evaluate('String(JSON.parse(localStorage.getItem("writeReviewLimit")))'), value);
  }
  async function rollback() {
    for (let attempt = 0; attempt < 20; attempt++) {
      await evaluate('$("#btnRollback").onclick()');
      const state = await evaluate('({active:S.tx.has(curTab().conn),unknown:S.txUncertain.has(curTab().conn),message:$("#stMsg").textContent})');
      if (!state.active && !state.unknown) return;
      if (!/busy|current operation|接続が使用中|SQL実行中の接続|running SQL/i.test(state.message)) {
        throw new Error('Rollback did not finish: ' + state.message);
      }
      await delay(250);
    }
    throw new Error('Connection remained busy during rollback');
  }
  if (process.env.VEQSQL_SHORTCUT_SMOKE === '1' && mode === 'i18n-workspace-seed') {
    await runCase('Fresh editor, F1 help tabs and SQL formatting shortcut',async()=>{
      assert.equal(await evaluate(`editor.value`),'','fresh editor must be empty');
      await call('Input.dispatchKeyEvent',{type:'keyDown',key:'F1',code:'F1',windowsVirtualKeyCode:112});
      await call('Input.dispatchKeyEvent',{type:'keyUp',key:'F1',code:'F1',windowsVirtualKeyCode:112});
      assert.equal(await evaluate(`$('#shortcutHelpDlg').open`),true);
      await evaluate(`$('#shortcutTabSql').click()`);
      assert.equal(await evaluate(`!$('#shortcutPanelSql').hidden && $('#shortcutPanelGeneral').hidden`),true);
      await call('Input.dispatchKeyEvent',{type:'keyDown',key:'F1',code:'F1',windowsVirtualKeyCode:112});
      await call('Input.dispatchKeyEvent',{type:'keyUp',key:'F1',code:'F1',windowsVirtualKeyCode:112});
      assert.equal(await evaluate(`$('#shortcutHelpDlg').open`),false);
      await evaluate(`editor.value='select 1 as value';editor.dispatchEvent(new Event('input',{bubbles:true}));editor.focus()`);
      await call('Input.dispatchKeyEvent',{type:'keyDown',key:'F',code:'KeyF',windowsVirtualKeyCode:70,modifiers:10});
      await call('Input.dispatchKeyEvent',{type:'keyUp',key:'F',code:'KeyF',windowsVirtualKeyCode:70,modifiers:10});
      await until(()=>evaluate(`editor.value !== 'select 1 as value'`),'SQL format shortcut');
      assert.match(await evaluate(`editor.value`),/SELECT/i);
    }); return;
  }
  if (process.env.VEQSQL_SHORTCUT_SMOKE === '1' && mode === 'i18n-workspace-reopen') return;
  if (process.env.VEQSQL_FOLDER_SMOKE === '1' && mode === 'i18n-workspace-seed') {
    await runCase('Create, rename, drag and persist a connection folder',async()=>{
      await evaluate(`$('#btnConnectionFolders').click()`);
      assert.equal(await evaluate(`connectionFolders.length`),1);
      const point=async selector=>evaluate(`(()=>{const e=document.querySelector(${JSON.stringify(selector)});if(!e)return null;const r=e.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};})()`);
      const folderPoint=await point('.connection-folder'); assert.ok(folderPoint);
      await call('Input.dispatchMouseEvent',{type:'mousePressed',button:'right',buttons:2,clickCount:1,...folderPoint});
      await call('Input.dispatchMouseEvent',{type:'mouseReleased',button:'right',buttons:0,clickCount:1,...folderPoint});
      const shown=await evaluate(`!$('#ctx').classList.contains('hidden')`); assert.equal(shown,true,'folder context menu');
      await evaluate(`(()=>{const b=[...document.querySelectorAll('#ctx button')].find(b=>b.textContent.includes(SafeSqlI18n.translate('connection_folder_rename')));if(!b)throw Error('rename missing');b.click();})()`);
      await evaluate(`$('#connectionFolderName').value='QA Folder';$('#connectionFolderAdd').click()`);
      assert.equal(await evaluate(`connectionFolders[0]?.name`),'QA Folder');
      const source=await evaluate(`(()=>{const c=S.conns.find(c=>c.name==='LabSQLite');const e=[...document.querySelectorAll('.node.conn')].find(e=>e.dataset.c===c.id);const r=e.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};})()`);
      const target=await point('.connection-folder');
      await call('Input.dispatchMouseEvent',{type:'mouseMoved',...source});
      await call('Input.dispatchMouseEvent',{type:'mousePressed',button:'left',buttons:1,clickCount:1,...source});
      for(let i=1;i<=8;i++) await call('Input.dispatchMouseEvent',{type:'mouseMoved',button:'left',buttons:1,x:source.x+(target.x-source.x)*i/8,y:source.y+(target.y-source.y)*i/8});
      await call('Input.dispatchMouseEvent',{type:'mouseReleased',button:'left',buttons:0,clickCount:1,...target});
      const assigned=await evaluate(`(()=>{const c=S.conns.find(c=>c.name==='LabSQLite');return {folder:connectionFolders[0].id,assigned:connectionFolderAssignments[c.id]};})()`);
      assert.equal(assigned.assigned,assigned.folder,JSON.stringify(assigned));
      await evaluate(`flushWorkspace()`);
    });
    return;
  }
  if (process.env.VEQSQL_FOLDER_SMOKE === '1' && mode === 'i18n-workspace-reopen') {
    await runCase('Folder and assignment survive application restart; deleting folder preserves connection',async()=>{
      const before=await evaluate(`(()=>{const c=S.conns.find(x=>x.name==='LabSQLite');return {name:connectionFolders[0]?.name,assigned:connectionFolderAssignments[c.id]===connectionFolders[0]?.id,exists:!!c};})()`);
      assert.deepEqual(before,{name:'QA Folder',assigned:true,exists:true});
      await evaluate(`deleteConnectionFolder(connectionFolders[0].id);$('#connectionConfirmAccept').click()`);
      await until(()=>evaluate(`connectionFolders.length===0`),'folder deletion');
      assert.equal(await evaluate(`S.conns.some(c=>c.name==='LabSQLite') && !connectionFolderAssignments[S.conns.find(c=>c.name==='LabSQLite').id]`),true);
      await evaluate(`flushWorkspace()`);
    });
    return;
  }
  if (mode === 'i18n-worker-budget') {
    await select('LabOracle');
    const sql="SELECT RPAD('x',4000,'x') AS payload FROM DUAL CONNECT BY LEVEL <= 9000";
    await submit(sql);
    const summary=await evaluate('(()=>{const o=curTab().outcomes[0];return {status:o.status,message:o.message,truncated:o.result?.truncated,rows:o.result?.rows.length,warnings:o.result?.warnings,sql:editor.value};})()');
    assert.equal(summary.status,'ok',JSON.stringify(summary));
    assert.equal(summary.truncated,true,JSON.stringify(summary));
    assert.ok(summary.rows>0 && summary.rows<9000,JSON.stringify(summary));
    assert.ok(summary.warnings.includes('ワーカーの取得上限で結果が切り詰められました'),JSON.stringify(summary));
    assert.equal(summary.sql,sql);
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) await runCase('Oracle worker result limit warning: '+language,async()=>{
      const view=await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); ({text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("legacy_800000000174"),truncated:curTab().outcomes[0].result.truncated})');
      assert.ok(view.text.includes(view.expected),language+': warning missing');
      assert.equal(view.truncated,true,language);
    });
    return;
  }
  if (mode === 'i18n-budget-smoke') {
    await select('LabSQLite');
    const sql="WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<400) SELECT i, substr(hex(zeroblob(50000)),1,99999) AS payload FROM n";
    await submit(sql);
    const summary=await evaluate('(()=>{const o=curTab().outcomes[0];return {status:o.status,truncated:o.result?.truncated,rows:o.result?.rows.length,warnings:o.result?.warnings,sql:editor.value};})()');
    assert.equal(summary.status,'ok',JSON.stringify(summary));
    assert.equal(summary.truncated,true,JSON.stringify(summary));
    assert.ok(summary.rows>0 && summary.rows<400,JSON.stringify(summary));
    assert.ok(summary.warnings.includes('結果の容量上限に達したため取得を中止しました'),JSON.stringify(summary));
    assert.equal(summary.sql,sql);
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) await runCase('SQLite result budget warning: '+language,async()=>{
      const view=await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); ({text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("legacy_800000000173"),truncated:curTab().outcomes[0].result.truncated})');
      assert.ok(view.text.includes(view.expected),language+': warning missing');
      assert.equal(view.truncated,true,language);
    });
    return;
  }
  if (mode === 'i18n-workspace-seed') {
    await runCase('Save localized default and explicitly named query tabs',async()=>{
      const saved=await evaluate(`(async()=>{$('#languageSelect').value='ar';$('#languageSelect').dispatchEvent(new Event('change'));newTab('','SELECT 101',S.activeConn);const first=curTab();newTab('','SELECT 102',S.activeConn);const second=curTab();newTab('Query 999','SELECT 103',S.activeConn);const custom=curTab();newTab(queryTitle(nextQueryNumber()),'SELECT 104',S.activeConn);const localizedCustom=curTab();newTab('','SELECT 105',S.activeConn);const next=curTab();await flushWorkspace();return [first,second,custom,localizedCustom,next].map(tab=>({id:tab.id,number:tab.queryNumber,title:tab.title,sql:tab.sql}));})()`);
      assert.notEqual(saved[0].number,saved[1].number);assert.equal(saved[2].number,null);
      assert.equal(saved[3].number,null);assert.notEqual(saved[3].title,saved[4].title);
      await writeFile(join(reportDir,'i18n-workspace-seed.json'),JSON.stringify(saved));
    });
    return;
  }
  if (mode === 'i18n-workspace-reopen') {
    await runCase('Restored query tabs retain numbers, SQL and explicit user names',async()=>{
      const saved=JSON.parse(await readFile(join(reportDir,'i18n-workspace-seed.json'),'utf8'));
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const tabs=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return ${JSON.stringify(saved)}.map(item=>{const tab=S.tabs.find(t=>t.id===item.id);return tab&&{id:tab.id,number:tab.queryNumber,title:tab.title,sql:tab.sql,text:document.querySelector('[data-query-tab="'+tab.id+'"]')?.textContent,expected:tab.queryNumber?SafeSqlI18n.translate('query_tab',{number:tab.queryNumber}):tab.title};});})()`);
        assert.equal(tabs.length,saved.length,language);
        for(let i=0;i<saved.length;i++){assert.ok(tabs[i],language+': missing tab');assert.equal(tabs[i].number,saved[i].number,language);assert.equal(tabs[i].sql,saved[i].sql,language);assert.ok(tabs[i].text.includes(tabs[i].expected),language);}
        assert.equal(tabs[2].title,'Query 999',language);
      }
    });
    return;
  }
  if (mode === 'i18n-layout-smoke') {
    await runCase('Query tabs hide vertical scrollbar and retain horizontal navigation',async()=>{
      const info=await evaluate(`(()=>{
        for(let i=0;i<20;i++)newTab('QA Tab '+i,'SELECT '+i);
        const tabs=$('#editorTabs'), style=getComputedStyle(tabs);
        tabs.scrollLeft=0; const start=tabs.scrollLeft;
        tabs.scrollLeft=tabs.scrollWidth; const end=tabs.scrollLeft;
        const before=S.tabs.length; closeTab(S.cur);
        return {overflowX:style.overflowX,overflowY:style.overflowY,scrollWidth:tabs.scrollWidth,clientWidth:tabs.clientWidth,start,end,remaining:S.tabs.length,before};
      })()`);
      assert.equal(info.overflowX,'auto');
      assert.equal(info.overflowY,'hidden');
      assert.ok(info.scrollWidth>info.clientWidth && info.end>info.start,JSON.stringify(info));
      assert.equal(info.remaining,info.before-1);
    });
    await runCase('Default query tabs keep distinct numbers and preserve user names across languages',async()=>{
      await evaluate(`(()=>{$('#languageSelect').value='ar';$('#languageSelect').dispatchEvent(new Event('change'));newTab('','',S.activeConn);const first=curTab();newTab('','',S.activeConn);const second=curTab();newTab('Query 999','SELECT 1',S.activeConn);globalThis.qaLocalizedTabs=[first,second,curTab()];return true;})()`);
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const state=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return qaLocalizedTabs.map(tab=>({number:tab.queryNumber,title:tab.title,text:document.querySelector('[data-query-tab="'+tab.id+'"]')?.textContent,expected:tab.queryNumber?SafeSqlI18n.translate('query_tab',{number:tab.queryNumber}):tab.title,saved:workspaceTab(tab).queryNumber}));})()`);
        assert.notEqual(state[0].number,state[1].number,language);for(const tab of state) {assert.ok(tab.text.includes(tab.expected),language+': '+JSON.stringify(tab));assert.equal(tab.saved,tab.number,language);}
        assert.equal(state[2].title,'Query 999',language);assert.equal(state[2].number,null,language);
      }
    });
    await runCase('Language changes immediately show translated sidebar loading states',async()=>{
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {query:$('#macroQuerySidebarStatus').textContent,file:$('#macroFileSidebarStatus').textContent,task:$('#macroTaskStatus').textContent,expected:SafeSqlI18n.translate('legacy_6dc96d99ab72')};})()`);
        assert.equal(view.query,view.expected,language);assert.equal(view.file,view.expected,language);assert.equal(view.task,view.expected,language);
        await until(()=>evaluate('$("#macroQuerySidebarStatus").textContent===SafeSqlI18n.translate("macro_query_empty") && $("#macroFileSidebarStatus").textContent===SafeSqlI18n.translate("macro_file_empty") && $("#macroTaskStatus").textContent.includes(SafeSqlI18n.translate("macro_task_empty"))'),'Sidebar did not settle: '+language);
      }
    });
    await runCase('Result tabs hide vertical scrollbar and retain horizontal navigation',async()=>{
      await select('LabSQLite');
      await submit(Array.from({length:20},(_,i)=>`SELECT ${i} AS value`).join('; '));
      const info=await evaluate(`(()=>{
        const tabs=$('#resTabs'),actions=$('.result-actions'), style=getComputedStyle(tabs);
        tabs.scrollLeft=0;const start=tabs.scrollLeft;tabs.scrollLeft=tabs.scrollWidth;const end=tabs.scrollLeft;
        const resultTabs=[...tabs.querySelectorAll('button.rtab:not(.rtab-log)')];resultTabs.at(-1).click();
        return {overflowX:style.overflowX,overflowY:style.overflowY,actionY:getComputedStyle(actions).overflowY,scrollWidth:tabs.scrollWidth,clientWidth:tabs.clientWidth,start,end,count:resultTabs.length,selected:curTab().rtab,value:curTab().outcomes[curTab().rtab]?.result?.rows[0][0]?.v};
      })()`);
      assert.equal(info.overflowX,'auto');assert.equal(info.overflowY,'hidden');assert.equal(info.actionY,'hidden');
      assert.ok(info.count===20 && info.scrollWidth>info.clientWidth && info.end>info.start,JSON.stringify(info));
      assert.equal(Number(info.value),19);
    });
    await runCase('Scrollbars follow theme and preserve result scrolling',async()=>{
      await submit('WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<200) SELECT i FROM n');
      const themes=[];
      for(const theme of ['dark','light']) themes.push(await evaluate(`(()=>{
        setTheme(${JSON.stringify(theme)});const e=$('#gridWrap'), bar=getComputedStyle(e,'::-webkit-scrollbar'), thumb=getComputedStyle(e,'::-webkit-scrollbar-thumb'), button=getComputedStyle(e,'::-webkit-scrollbar-button'),track=getComputedStyle(e,'::-webkit-scrollbar-track');
        e.scrollTop=0;const start=e.scrollTop;e.scrollTop=e.scrollHeight;return {width:bar.width,height:bar.height,color:thumb.backgroundColor,button:button.display,track:track.backgroundColor,start,end:e.scrollTop,scrollHeight:e.scrollHeight,clientHeight:e.clientHeight};
      })()`));
      for(const info of themes) {
        assert.equal(info.width,'6px');assert.equal(info.height,'6px');assert.equal(info.button,'none');
        assert.equal(info.track,'rgba(0, 0, 0, 0)');
        assert.ok(info.scrollHeight>info.clientHeight && info.end>info.start,JSON.stringify(info));
      }
      assert.notEqual(themes[0].color,themes[1].color,'Scrollbar color must follow the theme');
      await evaluate('setTheme("dark"); true');
    });
    await runCase('Dialog guidance remains legible in light and dark themes',async()=>{
      for(const theme of ['dark','light']) {
        const view=await evaluate(`(()=>{
          setTheme(${JSON.stringify(theme)}); $('#btnSettings').click();
          const hint=$('#settingsDlg .hint'),dialog=$('#settingsDlg');
          return {color:getComputedStyle(hint).color,background:getComputedStyle(dialog).backgroundColor,text:hint.textContent};
        })()`);
        const rgb=value=>{const values=value.match(/\d+(?:\.\d+)?/g); assert.ok(values && values.length>=3,value); return values.slice(0,3).map(Number)};
        const luminance=value=>rgb(value).map(x=>{x/=255;return x<=.04045?x/12.92:((x+.055)/1.055)**2.4}).reduce((sum,x,i)=>sum+x*[.2126,.7152,.0722][i],0);
        const a=luminance(view.color),b=luminance(view.background),contrast=(Math.max(a,b)+.05)/(Math.min(a,b)+.05);
        assert.ok(contrast>=4.5,theme+': '+contrast+' '+JSON.stringify(view));
        const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'i18n-hint-'+theme+'.png'),Buffer.from(shot.data,'base64'));
        await evaluate('$("#settingsDlg").close(); true');
      }
      await evaluate('setTheme("dark"); true');
    });
    await runCase('Connection dialog remains usable at 1024 by 768 in every language',async()=>{
      await call('Emulation.setDeviceMetricsOverride',{width:1024,height:768,deviceScaleFactor:1,mobile:false});
      try {
        for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view=await evaluate(`(()=>{
            $('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));$('#btnNewConn').click();
            const dialog=$('#connDlg'),rect=dialog.getBoundingClientRect(),name=dialog.querySelector('[name="name"]'),button=$('#connSave');
            button.scrollIntoView({block:'nearest'});const b=button.getBoundingClientRect(), n=name.getBoundingClientRect();
            return {viewport:[innerWidth,innerHeight],dialog:[rect.left,rect.top,rect.right,rect.bottom],button:[b.left,b.top,b.right,b.bottom],nameWidth:n.width,scrollWidth:dialog.scrollWidth,clientWidth:dialog.clientWidth};
          })()`);
          assert.deepEqual(view.viewport,[1024,768],language);
          assert.ok(view.dialog[0]>=0 && view.dialog[1]>=0 && view.dialog[2]<=1024 && view.dialog[3]<=768,language+': '+JSON.stringify(view));
          assert.ok(view.button[0]>=0 && view.button[1]>=0 && view.button[2]<=1024 && view.button[3]<=768,language+': '+JSON.stringify(view));
          assert.ok(view.nameWidth>80 && view.scrollWidth<=view.clientWidth+1,language+': '+JSON.stringify(view));
          if (['ar','hi'].includes(language)) {
            const fonts=await evaluate(`({placeholder:getComputedStyle($('#connDlg [name="password"]'),'::placeholder').fontFamily,input:getComputedStyle($('#connDlg [name="password"]')).fontFamily,body:getComputedStyle(document.body).fontFamily,editor:getComputedStyle($('#editor')).fontFamily,editorPlaceholder:getComputedStyle($('#editor'),'::placeholder').fontFamily,editorDirection:getComputedStyle($('#editor')).direction})`);
            assert.equal(fonts.placeholder,fonts.body,language+' placeholder should use the UI font');
            assert.notEqual(fonts.input,fonts.body,'Connection input should retain the existing font');
            assert.notEqual(fonts.editor,fonts.body,'SQL editor should retain its monospace font');
            assert.equal(fonts.editorPlaceholder,fonts.body,language+' editor placeholder should use the UI font');
            assert.equal(fonts.editorDirection,'ltr','SQL editor must remain left-to-right');
          }
          if(['de','ar','hi'].includes(language)) {
            const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
            await writeFile(join(reportDir,'i18n-connection-small-'+language+'.png'),Buffer.from(shot.data,'base64'));
          }
          await evaluate('$("#connDlg").close(); true');
        }
      } finally { await call('Emulation.clearDeviceMetricsOverride'); }
    });
    await runCase('Common dialog actions remain accessible at 1024 by 768 in every language',async()=>{
      await call('Emulation.setDeviceMetricsOverride',{width:1024,height:768,deviceScaleFactor:1,mobile:false});
      try {
        for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
          for (const [opener,selector] of [['#btnSettings','#settingsDlg'],['#btnSqlHistory','#sqlHistoryDlg'],['#btnAbout','#aboutDlg'],['#btnDdlHelp','#ddlHelpDlg']]) {
            await evaluate(`$(${JSON.stringify(opener)}).click(); true`);
            await until(()=>evaluate(`$(${JSON.stringify(selector)}).open`),selector+' did not open');
            const view=await evaluate(`(()=>{
              const dialog=$(${JSON.stringify(selector)}), action=dialog.querySelector('.actions button:last-child');
              action.scrollIntoView({block:'nearest',inline:'nearest'});
              const d=dialog.getBoundingClientRect(),b=action.getBoundingClientRect();
              return {dialog:[d.left,d.top,d.right,d.bottom],button:[b.left,b.top,b.right,b.bottom],scrollWidth:dialog.scrollWidth,clientWidth:dialog.clientWidth,text:action.textContent,buttonWidth:action.clientWidth,buttonScroll:action.scrollWidth};
            })()`);
            assert.ok(view.dialog[0]>=0 && view.dialog[1]>=0 && view.dialog[2]<=1024 && view.dialog[3]<=768,language+' '+selector+': '+JSON.stringify(view));
            assert.ok(view.button[0]>=0 && view.button[1]>=0 && view.button[2]<=1024 && view.button[3]<=768,language+' '+selector+': '+JSON.stringify(view));
            assert.ok(view.scrollWidth<=view.clientWidth+1 && view.buttonScroll<=view.buttonWidth+1,language+' '+selector+': '+JSON.stringify(view));
            await evaluate(`$(${JSON.stringify(selector)}).close(); true`);
          }
        }
      } finally { await call('Emulation.clearDeviceMetricsOverride'); }
    });
    await runCase('Arabic macro notification preserves mixed-direction task name',async()=>{
      const name='QA-task <raw> مرحبا';
      await evaluate('$("#languageSelect").value="ar"; $("#languageSelect").dispatchEvent(new Event("change")); true');
      await evaluate('T.event.emit("macro-task-finished",{id:'+JSON.stringify(name)+',ok:false})');
      const expected=await evaluate('SafeSqlI18n.translate("macro_task_failed",{name:'+JSON.stringify(name)+'})');
      await until(()=>evaluate('$("#macroTaskStatus").textContent==='+JSON.stringify(expected)),'Arabic task notification did not appear');
      assert.ok((await evaluate('$("#macroTaskStatus").textContent')).includes(name));
      const isolated=await evaluate('({text:$("#macroTaskStatus bdi")?.textContent,direction:getComputedStyle($("#macroTaskStatus bdi")).direction,images:$("#macroTaskStatus").querySelectorAll("img").length})');
      assert.equal(isolated.text,name);assert.equal(isolated.direction,'ltr');assert.equal(isolated.images,0);
      const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'i18n-arabic-task-notification.png'),Buffer.from(shot.data,'base64'));
    });
    await runCase('Arabic SQL history keeps statement text and left-to-right direction',async()=>{
      const sql="SELECT 'مرحبا <raw>' AS message /* QA_history_rtl */";
      await evaluate(`(async()=>{ $('#languageSelect').value='ar'; $('#languageSelect').dispatchEvent(new Event('change')); VeqSqlQueryHistory.record({connectionId:'qa-rtl',connection:'QA',kind:'statement',sql:${JSON.stringify(sql)}}); await VeqSqlQueryHistory.flush(); $('#btnSqlHistory').click(); return true; })()`);
      await until(()=>evaluate(`$('#sqlHistoryDlg').open && [...$('#sqlHistoryList').children].some(e=>e.historyEntry?.sql===${JSON.stringify(sql)})`),'History did not load the test SQL');
      const view=await evaluate(`(()=>{ const entry=[...$('#sqlHistoryList').children].find(e=>e.historyEntry?.sql===${JSON.stringify(sql)});entry.click();const summary=entry.querySelector('.sql-history-summary'),detail=$('#sqlHistorySql');return {summary:summary.textContent,summaryDirection:getComputedStyle(summary).direction,detail:detail.textContent,detailDirection:getComputedStyle(detail).direction,images:detail.querySelectorAll('img').length,dialogDirection:getComputedStyle($('#sqlHistoryDlg')).direction}; })()`);
      assert.equal(view.summary,sql);assert.equal(view.detail,sql);assert.equal(view.summaryDirection,'ltr');assert.equal(view.detailDirection,'ltr');assert.equal(view.dialogDirection,'rtl');assert.equal(view.images,0);
      const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'i18n-arabic-sql-history.png'),Buffer.from(shot.data,'base64'));
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const updated=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const item=[...$('#sqlHistoryList').children].find(b=>b.historyEntry?.sql===${JSON.stringify(sql)});return {sql:$('#sqlHistorySql').textContent,meta:item?.querySelector('.sql-history-meta')?.textContent,expected:SafeSqlI18n.translate('sql_history_statement'),selected:item?.getAttribute('aria-pressed')};})()`);
        assert.equal(updated.sql,sql,language);assert.ok(updated.meta.includes(updated.expected),language);assert.equal(updated.selected,'true',language);
      }
      await evaluate('$("#sqlHistoryDlg").close(); true');
    });
    await runCase('Arabic execution plan isolates mixed-direction database values',async()=>{
      const view=await evaluate(`(()=>{
        $('#languageSelect').value='ar';$('#languageSelect').dispatchEvent(new Event('change'));
        const wrap=document.createElement('div'),info=document.createElement('div');
        wrap.style.cssText='position:fixed;left:-10000px;top:0;width:800px';document.body.append(wrap);
        try {
          const plan=JSON.stringify([{Plan:{'Node Type':'Seq Scan','Relation Name':'عملاء','Plan Rows':3,'Total Cost':2,Filter:'name = <img src=x>'}}]);
          VeqSqlExecutionPlan.render({result:{columns:['QUERY PLAN'],rows:[[{t:'Text',v:plan}]],elapsed_ms:0}},wrap,info,'postgres','');
          const pick=selector=>{const e=wrap.querySelector(selector);return {text:e?.textContent,direction:e && getComputedStyle(e).direction}};
          return {operation:pick('.plan-tree-row strong'),object:pick('.plan-tree-object'),detail:pick('.plan-tree-detail'),estimate:pick('.plan-tree-estimates'),evidence:pick('.plan-finding code'),images:wrap.querySelectorAll('img').length};
        } finally {wrap.remove();}
      })()`);
      assert.equal(view.operation.text,'Seq Scan');assert.equal(view.operation.direction,'ltr');
      assert.equal(view.object.text,'عملاء');assert.equal(view.object.direction,'rtl');
      assert.ok(view.detail.text.includes("<img src=x>"));assert.equal(view.detail.direction,'ltr');assert.equal(view.estimate.direction,'ltr');
      assert.ok(view.evidence.text.includes('عملاء'));assert.equal(view.images,0);
    });
    await runCase('Arabic parameter dialog preserves names and values in their natural directions',async()=>{
      const view=await evaluate(`(()=>{
        $('#languageSelect').value='ar';$('#languageSelect').dispatchEvent(new Event('change'));
        const params={qa_value:{type:'text',value:'مرحبا <raw>'}};askParams({params},['qa_value'],false);
        const name=$('#paramRows code'),value=$('#paramRows input');
        return {dialog:$('#paramDlg').open,dialogDirection:getComputedStyle($('#paramDlg')).direction,name:name.textContent,nameDirection:getComputedStyle(name).direction,value:value.value,valueDirection:getComputedStyle(value).direction};
      })()`);
      assert.equal(view.dialog,true);assert.equal(view.dialogDirection,'rtl');
      assert.equal(view.name,':qa_value');assert.equal(view.nameDirection,'ltr');
      assert.equal(view.value,'مرحبا <raw>');assert.equal(view.valueDirection,'rtl');
      await evaluate('$("#paramCancel").click(); true');
    });
    await runCase('SQLite binds unchanged Arabic text after language changes in the parameter dialog',async()=>{
      const sql='SELECT :qa_value AS value',value='مرحبا <raw> \' &';
      await select('LabSQLite');
      await evaluate(`(()=>{ $('#languageSelect').value='ar';$('#languageSelect').dispatchEvent(new Event('change'));curTab().params={};curTab().autoParams=false;globalThis.qaPrior=curTab().outcomes;editor.value=${JSON.stringify(sql)};saveEditor();$('#btnRun').click();return true;})()`);
      await until(()=>evaluate('$("#paramDlg").open'),'Parameter dialog did not open');
      const state=await evaluate(`(()=>{const input=$('#paramRows input');input.value=${JSON.stringify(value)};for(const language of ['en','ar']){$('#languageSelect').value=language;$('#languageSelect').dispatchEvent(new Event('change'));}return {value:input.value,direction:getComputedStyle(input).direction,sql:editor.value};})()`);
      assert.equal(state.value,value);assert.equal(state.direction,'rtl');assert.equal(state.sql,sql);
      await evaluate('$("#paramForm").requestSubmit(); true');
      await settled();
      const result=await evaluate('curTab().outcomes[0]');
      assert.equal(result.status,'ok',result.message);assert.equal(result.result.rows[0][0].v,value);
    });
    await runCase('Arabic result grid keeps negative numeric values left to right',async()=>{
      await evaluate('$("#languageSelect").value="ar";$("#languageSelect").dispatchEvent(new Event("change"));true');
      await submit('SELECT -1234 AS integer_value, -12.5 AS float_value');
      const view=await evaluate('({cells:[...$("#gridWrap").querySelectorAll("td.num")].map(e=>({text:e.textContent,direction:getComputedStyle(e).direction})),values:curTab().outcomes[0].result.rows[0].map(v=>v.v)})');
      assert.equal(view.cells.length,2);assert.ok(view.cells.every(e=>e.direction==='ltr'),JSON.stringify(view));
      assert.deepEqual(view.values.map(Number),[-1234,-12.5]);assert.ok(view.cells.every(e=>e.text.startsWith('-')),JSON.stringify(view));
    });
    await runCase('Mac visual checks 5 to 15 execute against the real Windows WebView',async()=>{
      const source=await readFile(new URL('./macos-visual-test.js',import.meta.url),'utf8');
      const adapted=source.replace('const invoke = window.__TAURI__.core.invoke;',`const invoke = async (command,args) => command==='visual_test_config' ? {numbers:[5,6,7,8,9,10,11,12,13,14,15],delay:0} : command==='visual_test_event' ? globalThis.qaMacVisualEvents.push(args.message) : window.__TAURI__.core.invoke(command,args);`).replace('await wait(5000);','await wait(0);');
      assert.notEqual(adapted,source,'Mac test adapter did not apply');
      await evaluate('globalThis.qaMacVisualEvents=[];'+adapted);
      const events=await evaluate('globalThis.qaMacVisualEvents');
      assert.ok(events.includes('PASS 5') && events.includes('PASS 6') && events.includes('PASS 7') && events.includes('PASS 8') && events.includes('PASS 9') && events.includes('PASS 10') && events.includes('PASS 11') && events.includes('PASS 12') && events.includes('PASS 13') && events.includes('PASS 14') && events.includes('PASS 15') && events.includes('VEQSQL_VISUAL_PASS'),JSON.stringify(events));
    });
    await runCase('Binary size labels follow all languages without changing the value',async()=>{
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const value={t:'Bytes',v:42},table=document.createElement('table');table.innerHTML='<tbody><tr>'+cell(value,0)+'</tr></tbody>';const item=table.querySelector('td');return {text:item.textContent,dir:item.dir,expected:SafeSqlI18n.translate('binary_size',{count:42}),value:value.v,images:table.querySelectorAll('img').length};})()`);
        assert.equal(view.text,view.expected,language);assert.equal(view.dir,'auto',language);assert.equal(view.value,42,language);assert.equal(view.images,0,language);
      }
    });
    await runCase('SQLite binary result is localized in UI and exports for all languages',async()=>{
      await select('LabSQLite');await submit("SELECT X'000102' AS payload");
      const raw=await evaluate('curTab().outcomes[0].result.rows[0][0]');
      assert.equal(raw.t,'Bytes');assert.equal(Number(raw.v),3);
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const htmlPath=join(reportDir,'sqlite-binary-'+language+'.html'),xlsxPath=join(reportDir,'sqlite-binary-'+language+'.xlsx');
        const view=await evaluate(`(async()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const result=curTab().outcomes[0].result,metadata=[{connection:'QA',database:'QA',kind:'sqlite',sql:"SELECT X'000102' AS payload"}];for(const [format,path] of [['html',${JSON.stringify(htmlPath)}],['xlsx',${JSON.stringify(xlsxPath)}]]) await invoke('export_xlsx',{sheets:[['QA',result]],metadata,path,format,language:${JSON.stringify(language)},executionLog:[]});return {cell:$('#gridWrap td.bin').textContent,expected:SafeSqlI18n.translate('binary_size',{count:3}),raw:result.rows[0][0]};})()`);
        assert.equal(view.cell,view.expected,language);assert.deepEqual(view.raw,raw,language);
        const html=await readFile(htmlPath,'utf8');assert.ok(html.includes(view.expected.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;')),language);
        await writeFile(join(reportDir,'sqlite-binary-'+language+'.json'),JSON.stringify({expected:view.expected}));
      }
    });
    await runCase('Saved result status follows language changes without changing its name',async()=>{
      await select('LabSQLite');await submit('SELECT 1 AS sample');
      await evaluate('$("#languageSelect").value="ja";$("#languageSelect").dispatchEvent(new Event("change"));VeqSqlOpenSavedResult(curTab(),0);true');
      await until(()=>evaluate('$("#saveResultDlg").open'),'Save result dialog did not open');
      await evaluate('$("#saveResultName").value="qa_language_status";$("#saveResultForm").requestSubmit();true');
      await until(()=>evaluate('$("#stMsg").textContent===SafeSqlI18n.translate("saved_result_saved",{name:"qa_language_status"})'),'Saved result status did not appear');
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {text:$('#stMsg').textContent,expected:SafeSqlI18n.translate('saved_result_saved',{name:'qa_language_status'})};})()`);
        assert.equal(view.text,view.expected,language);assert.ok(view.text.includes('qa_language_status'),language);
      }
      const raw='vendor raw 日本語 <raw> مرحبا';
      const view=await evaluate(`(()=>{setMsg(${JSON.stringify(raw)},true);$('#languageSelect').value='en';$('#languageSelect').dispatchEvent(new Event('change'));return $('#stMsg').textContent;})()`);
      assert.equal(view,raw);
    });
    await runCase('Macro query registration status follows language changes with its original name and SQL',async()=>{
      const name='qa_macro_顧客_<raw>_مرحبا', sql="SELECT '日本語 <raw> مرحبا' AS value";
      await evaluate(`(async()=>{newTab(${JSON.stringify(name)},${JSON.stringify(sql)},null,'sql');VeqSqlMacroQuerySidebar.setEnabled(true);await VeqSqlMacroQuerySidebar.register(curTab());return true;})()`);
      for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(async()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const queries=await invoke('list_macro_queries');return {status:$('#stMsg').textContent,expected:SafeSqlI18n.translate('macro_query_registered',{name:${JSON.stringify(name)}}),query:queries.find(q=>q.name===${JSON.stringify(name)})};})()`);
        assert.equal(view.status,view.expected,language);assert.equal(view.query?.name,name,language);assert.equal(view.query?.sql,sql,language);
      }
      await evaluate(`(async()=>{editor.value='SELECT 2';saveEditor();await VeqSqlMacroQuerySidebar.register(curTab());return true;})()`);
      for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(async()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const queries=await invoke('list_macro_queries');return {status:$('#stMsg').textContent,expected:SafeSqlI18n.translate('macro_query_duplicate'),query:queries.find(q=>q.name===${JSON.stringify(name)})};})()`);
        assert.equal(view.status,view.expected,language);assert.equal(view.query?.sql,sql,language);
      }
    });
    await runCase('SQL copy limit warning follows language changes for a real SQLite result',async()=>{
      await select('LabSQLite');await submit('WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<1001) SELECT i FROM n');
      const result=await evaluate(`(async()=>{const g=gridActive,o=g.tab.outcomes[g.resultIndex],originalClip=clip;const count=g.result.rows.length;let copies=0;try{clip=async()=>{copies++;return true;};if(count>=1001)await copyGridSql(g,o,{ranges:[{first:0,end:1001}],columns:[0]},'INSERT');}finally{clip=originalClip;}return {count,copies,status:$('#stMsg').textContent};})()`);
      assert.equal(result.count,1001);assert.equal(result.copies,0,'oversized result must not reach the clipboard');
      const message='コピー範囲が大きすぎます。行・列の選択を絞ってください';
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {text:$('#stMsg').textContent,expected:SafeSqlI18n.translateStatus(${JSON.stringify(message)})};})()`);
        assert.equal(view.text,view.expected,language);
      }
    });
    await runCase('SQLite diagnostic with a known-message table name remains verbatim',async()=>{
      await select('LabSQLite');
      const table='識別子が不正です',sql=`SELECT * FROM "${table}";`;
      await submit(sql);
      const outcome=await evaluate('({status:curTab().outcomes[0].status,message:curTab().outcomes[0].message})');
      assert.equal(outcome.status,'err');
      const prefix='SQLエラー: SQLの実行に失敗しました: ';
      assert.ok(outcome.message.startsWith(prefix),outcome.message);
      const detail=outcome.message.slice(prefix.length);assert.ok(detail.includes(table),detail);
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {raw:curTab().outcomes[0].message,text:$('#gridWrap .banner.err').textContent};})()`);
        assert.equal(view.raw,outcome.message,language);assert.ok(view.text.includes(detail),language+': '+view.text);
      }
    });
    await runCase('Exact application-like SQLite diagnostic remains verbatim after a failed update',async()=>{
      await select('LabSQLite');await submit('UPDATE qa_diagnostic_exact SET value=1 WHERE id=1','review');await endReview('1');
      const outcome=await evaluate('({status:curTab().outcomes[0].status,message:curTab().outcomes[0].message})');
      const diagnostic='識別子が不正です';assert.equal(outcome.status,'err');assert.ok(outcome.message.includes(diagnostic),outcome.message);
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {raw:curTab().outcomes[0].message,text:$('#gridWrap .banner.err').textContent};})()`);
        assert.equal(view.raw,outcome.message,language);assert.ok(view.text.includes(diagnostic),language+': '+view.text);
      }
      assert.equal(Number(await scalar('SELECT value FROM qa_diagnostic_exact WHERE id=1')),0);
    });
    await runCase('Backup failure status follows language while retaining unknown details',async()=>{
      const detail='vendor raw 日本語 <raw> مرحبا';
      await evaluate(`(async()=>{const original=flushWorkspace;try{flushWorkspace=async()=>{throw new Error(${JSON.stringify(detail)});};await manageProfileBackup(false);}finally{flushWorkspace=original;}return true;})()`);
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {text:$('#stMsg').textContent,expected:SafeSqlI18n.translate('profile_backup_error')+' '+${JSON.stringify(detail)}};})()`);
        assert.equal(view.text,view.expected,language);
      }
    });
    await runCase('Macro validation and help follow language changes without changing source',async()=>{
      const source='veqsql-macro 2\nmacro "QA"\nuse connection "LabSQLite"\nrows = query "qa_missing_query"\n';
      await evaluate(`(async()=>{newTab('QA macro',${JSON.stringify(source)},null,'macro');await VeqSqlMacroTabs.validate();return true;})()`);
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {output:$('#macroTabOutput').textContent,expected:SafeSqlI18n.translate('macro_refs_missing'),source:editor.value};})()`);
        assert.ok(view.output.includes(view.expected),language+': '+view.output);assert.ok(view.output.includes('qa_missing_query'),language);assert.equal(view.source,source,language);
      }
      await evaluate('$("#macroTabHelp").click();true');
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {output:$('#macroTabOutput').textContent,expected:SafeSqlI18n.translate('macro_help_text'),source:editor.value};})()`);
        assert.ok(view.output.includes(view.expected),language);assert.equal(view.source,source,language);
      }
    });
    await runCase('Keyed warning and raw diagnostic status follow language changes',async()=>{
      const details='vendor raw \u65e5\u672c\u8a9e <raw> \u0645\u0631\u062d\u0628\u0627';
      for (const descriptor of [{key:'disconnect_unknown_error',raw:details},{key:'export_text_clipped_with_warnings',values:{path:'C:/qa-result.xlsx'}},{key:'copy_result_warning'},{key:'paste_shortcut',values:{shortcut:'Ctrl+V'}}]) {
        await evaluate(`setMsg('',true,false,${JSON.stringify(descriptor)});true`);
        for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const d=${JSON.stringify(descriptor)};return {text:$('#stMsg').textContent,expected:SafeSqlI18n.translate(d.key,d.values)+(d.raw===undefined?'':': '+d.raw)};})()`);
          assert.equal(view.text,view.expected,`${language}: ${descriptor.key}`);
        }
      }
    });
    await runCase('Macro formatting refusal is localized while SQL formatting still works',async()=>{
      const macro='LET value = 1';
      await evaluate(`newTab('QA macro',${JSON.stringify(macro)},null,'macro');true`);
      for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(async()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));await formatAction();return {text:$('#stMsg').textContent,expected:SafeSqlI18n.translate('macro_format_blocked'),value:editor.value,kind:curTab().kind};})()`);
        assert.equal(view.text,view.expected,language);assert.equal(view.value,macro,language);assert.equal(view.kind,'macro',language);
      }
      const sql=await evaluate(`(async()=>{newTab('QA SQL','select 1 from example',null,'sql');await formatAction();return {value:editor.value,kind:curTab().kind};})()`);
      assert.equal(sql.kind,'sql');assert.match(sql.value,/select\s+1/i);assert.notEqual(sql.value,'select 1 from example');
    });
    await runCase('Arabic and Hindi empty editor guidance remains visible',async()=>{
      for (const language of ['ar','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));newTab('QA empty','',null,'sql');const style=getComputedStyle(editor,'::placeholder');return {value:editor.value,placeholder:editor.placeholder,direction:getComputedStyle(editor).direction,hintAlign:style.textAlign,opacity:style.opacity};})()`);
        assert.equal(view.value,'',language);assert.ok(view.placeholder.length>10,language);assert.equal(view.direction,'ltr',language);assert.notEqual(view.opacity,'0',language);
        if (language==='ar') assert.equal(view.hintAlign,'right',language);
        const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'i18n-empty-editor-'+language+'.png'),Buffer.from(shot.data,'base64'));
      }
    });
    await runCase('Result column dialog retranslates without changing column names or visibility',async()=>{
      try {
        await evaluate(`(()=>{const box=document.createElement('div'),tab=document.createElement('button');tab.textContent='QA';box.id='qa-column-dialog-host';box.append(tab);document.body.append(box);const result={columns:['顧客 <raw>','مرحبا'],rows:[]};VeqSqlResultColumns.attachMenu(box,tab,{result,onSelect(){},onChange(){}});box.querySelector('.rtab-menu').click();const check=document.querySelectorAll('.column-settings-list input')[0];check.checked=false;check.dispatchEvent(new Event('change'));})()`);
        for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const d=document.querySelector('.column-settings');return {heading:d.querySelector('h2').textContent,expected:SafeSqlI18n.translate('result_column_visibility'),note:d.querySelector('p').textContent,expectedNote:SafeSqlI18n.translate('result_column_visibility_help'),names:[...d.querySelectorAll('.column-settings-row span')].map(e=>e.textContent),checked:[...d.querySelectorAll('input')].map(e=>e.checked),buttons:[...d.querySelectorAll('.actions button')].map(e=>e.textContent),expectedButtons:['result_column_show_all','cancel','result_column_apply'].map(k=>SafeSqlI18n.translate(k))};})()`);
          assert.equal(view.heading,view.expected,language);assert.equal(view.note,view.expectedNote,language);assert.deepEqual(view.names,['1. 顧客 <raw>','2. مرحبا']);assert.deepEqual(view.checked,[false,true]);assert.deepEqual(view.buttons,view.expectedButtons);
        }
      } finally { await evaluate(`(()=>{const d=document.querySelector('.column-settings');if(d){d.close();d.remove()}document.querySelector('#qa-column-dialog-host')?.remove()})()`); }
    });
    await runCase('Business calendar switches languages without discarding unsaved input',async()=>{
      await evaluate('invoke("save_business_manual",{date:"2030-06-26",business:false,owner:null})');
      await evaluate('$("#businessCalendarOpen").click()');
      await until(()=>evaluate('$("#businessCalendarDlg").open && $("#businessWeekdays").querySelectorAll("input").length===7'),'Business calendar did not load');
      try {
        await evaluate(`(()=>{const checks=$('#businessWeekdays').querySelectorAll('input');checks[0].checked=!checks[0].checked;$('#businessWeekDay').value='3';$('#businessManualDate').value='2030-06-25';globalThis.qaCalendarChecked=[...checks].map(e=>e.checked);})()`);
        for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {checks:[...$('#businessWeekdays').querySelectorAll('input')].map(e=>e.checked),original:qaCalendarChecked,day:$('#businessWeekDay').value,date:$('#businessManualDate').value,labels:[...$('#businessWeekDay').querySelectorAll('option')].map(e=>e.textContent),expected:VeqSqlLocaleFormat.weekdays(document.documentElement.lang),manual:$('#businessManualList').textContent,closed:SafeSqlI18n.translate('business_closed')};})()`);
          assert.deepEqual(view.checks,view.original,language);assert.equal(view.day,'3',language);assert.equal(view.date,'2030-06-25',language);assert.deepEqual(view.labels,view.expected,language);assert.ok(view.manual.includes('2030-06-26') && view.manual.includes(view.closed),language);
        }
      } finally {await evaluate('$("#businessCalendarClose").click()');}
    });
    await runCase('License categories translate while the selected license text remains unchanged',async()=>{
      await evaluate('$("#btnLicenses").click()');
      await until(()=>evaluate('$("#licensesDlg").open && !$("#licenseContent").hidden && $("#licenseCategories").querySelectorAll("button").length>0'),'License catalog did not load');
      try {
        const original=await evaluate(`({text:$('#licenseText').textContent,name:$('#licenseName').textContent,doc:$('#licenseDocuments').value,selection:[...$('#licenseCategories').querySelectorAll('button')].find(e=>e.getAttribute('aria-pressed')==='true')?.dataset.i18n})`);
        assert.ok(original.name && original.text.length>0);
        for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {text:$('#licenseText').textContent,name:$('#licenseName').textContent,doc:$('#licenseDocuments').value,selection:[...$('#licenseCategories').querySelectorAll('button')].find(e=>e.getAttribute('aria-pressed')==='true')?.dataset.i18n,labels:[...$('#licenseCategories').querySelectorAll('button[data-i18n]')].map(e=>({text:e.textContent,expected:SafeSqlI18n.translate(e.dataset.i18n)}))};})()`);
          assert.equal(view.name,original.name,language);assert.equal(view.text,original.text,language);assert.equal(view.doc,original.doc,language);assert.equal(view.selection,original.selection,language);assert.ok(view.labels.length>0 && view.labels.every(item=>item.text===item.expected),language);
        }
      } finally {await evaluate('$("#licensesDlg").close()');}
    });
    await runCase('DDL help switches languages without modifying SQL examples',async()=>{
      await evaluate('$("#btnDdlHelp").click()');
      await until(()=>evaluate('$("#ddlHelpDlg").open && $("#ddlHelpRows").querySelectorAll("tr").length>0'),'DDL help did not load');
      try {
        const original=await evaluate('[...$("#ddlHelpRows").querySelectorAll("code")].map(e=>e.textContent)');
        for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {sql:[...$('#ddlHelpRows').querySelectorAll('code')].map(e=>e.textContent),labels:[...$('#ddlHelpRows').querySelectorAll('td[data-i18n]')].map(e=>({text:e.textContent,expected:SafeSqlI18n.translate(e.dataset.i18n)}))};})()`);
          assert.deepEqual(view.sql,original,language);assert.ok(view.labels.length>0,language);assert.ok(view.labels.every(item=>item.text===item.expected),language);
        }
      } finally {await evaluate('$("#ddlHelpDlg").close()');}
    });
    await runCase('Execution plan heading is localized while the DB plan remains unchanged',async()=>{
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const host=document.createElement('div'),info=document.createElement('div');document.body.append(host,info);try{const raw='SCAN 顧客 <raw> مرحبا';const result={columns:['id','parent','detail'],rows:[[{t:'Int',v:1},{t:'Int',v:0},{t:'Text',v:raw}]],elapsed_ms:1};VeqSqlExecutionPlan.render({result},host,info,'sqlite','');return {heading:host.querySelector('h3')?.textContent,expected:SafeSqlI18n.translate('plan_view_title'),body:host.textContent,raw,images:host.querySelectorAll('img').length};}finally{host.remove();info.remove();}})()`);
        assert.ok(view.heading.includes(view.expected),language);assert.ok(view.body.includes(view.raw),language);assert.equal(view.images,0,language);
      }
    });
    await runCase('SQLite connection test progress and success are localized in all languages',async()=>{
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const initial=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));$('#btnNewConn').click();const db=S.conns.find(c=>c.kind==='sqlite');if(!db)throw Error('Isolated SQLite connection missing');form.name.value='QA connection';form.kind.value='sqlite';form.kind.dispatchEvent(new Event('change'));form.database_file.value=db.database;$('#connTest').click();return {text:$('#connTestResult').textContent,expected:SafeSqlI18n.translate('legacy_c1822046d14a')};})()`);
        assert.equal(initial.text,initial.expected,language);
        const expected=await evaluate(`SafeSqlI18n.translate('legacy_d9c8f568aa47')`);
        try {
          await until(()=>evaluate(`!$('#connTest').disabled && $('#connTestResult').textContent===${JSON.stringify(expected)}`),'Connection success message missing: '+language,30);
          if(language==='ja') {
            const dbPath=await evaluate('form.database_file.value');
            for(const target of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
              const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(target)};$('#languageSelect').dispatchEvent(new Event('change'));return {text:$('#connTestResult').textContent,expected:SafeSqlI18n.translate('legacy_d9c8f568aa47'),path:form.database_file.value};})()`);
              assert.equal(view.text,view.expected,target);assert.equal(view.path,dbPath,target);
            }
            await evaluate(`form.name.value='QA edited';form.name.dispatchEvent(new Event('input',{bubbles:true}));$('#languageSelect').value='ja';$('#languageSelect').dispatchEvent(new Event('change'))`);
            assert.equal(await evaluate('$("#connTestResult").textContent'),'','old success reappeared after editing');
          }
        }
        finally {await evaluate('$("#connDlg").close()');}
      }
    });
    await runCase('Connection validation follows language changes without modifying input',async()=>{
      await evaluate(`$('#languageSelect').value='ja';$('#languageSelect').dispatchEvent(new Event('change'));$('#btnNewConn').click();form.name.value='QA invalid';form.kind.value='access';form.kind.dispatchEvent(new Event('change'));form.access_file.value='not-an-access-file.txt';$('#connTest').click()`);
      const raw='Accessの .accdb または .mdb ファイルを指定してください';
      try {
        await until(()=>evaluate(`$('#connTestResult').textContent===${JSON.stringify(raw)}`),'Access validation did not appear');
        for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {text:$('#connTestResult').textContent,expected:SafeSqlI18n.translateText(${JSON.stringify(raw)}),file:form.access_file.value,direction:getComputedStyle($('#connTestResult')).direction};})()`);
          assert.equal(view.text,view.expected,language);assert.equal(view.file,'not-an-access-file.txt',language);
        }
        const unknown='tnsnames.ora: vendor 日本語 <raw> مرحبا';
        const direction=await evaluate(`(()=>{$('#connTestResult').dataset.i18nError=${JSON.stringify(unknown)};$('#languageSelect').value='ar';$('#languageSelect').dispatchEvent(new Event('change'));return {text:$('#connTestResult').textContent,direction:getComputedStyle($('#connTestResult')).direction};})()`);
        assert.equal(direction.text,unknown);assert.equal(direction.direction,'ltr');
        await evaluate(`form.access_file.value='other.txt';form.access_file.dispatchEvent(new Event('input',{bubbles:true}));$('#languageSelect').value='ja';$('#languageSelect').dispatchEvent(new Event('change'))`);
        assert.equal(await evaluate('$("#connTestResult").textContent'),'','old validation error reappeared after editing');
      } finally {await evaluate('$("#connDlg").close()');}
    });
    await runCase('Comparison key validation is localized in all languages',async()=>{
      const result={columns:['顧客 <raw>'],rows:[[{t:'Int',v:1}]]};
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));globalThis.qaChooseKeys=chooseAutomaticComparisonKeys(${JSON.stringify(result)},${JSON.stringify(result)},false,null);$('#evidenceForm').dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}));return {open:$('#evidenceDlg').open,message:$('#evidenceErr').textContent,expected:SafeSqlI18n.translate('legacy_9f4d62feeb46'),label:$('#evidenceKeys').textContent};})()`);
        assert.equal(view.open,true,language);assert.equal(view.message,view.expected,language);assert.ok(view.label.includes('顧客 <raw>'),language);
        await evaluate('$("#evidenceCancel").click();qaChooseKeys');
      }
    });
    await runCase('Unavailable numeric values use localized text in all languages',async()=>{
      const result={t:'Float',v:null};
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const table=document.createElement('table');table.innerHTML='<tbody><tr>'+cell(${JSON.stringify(result)},0)+'</tr></tbody>';return {text:table.querySelector('td').textContent,expected:SafeSqlI18n.translate('legacy_bd9f3fddb71b')};})()`);
        assert.equal(view.text,view.expected,language);
      }
    });
    await runCase('Native file dialog exposes the SQL filter label to Windows automation in ten languages',async()=>{
      const helper=fileURLToPath(new URL('./test-native-filter.ps1',import.meta.url));
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const label=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const name=SafeSqlI18n.fileDialogLabels().sqlText;setTimeout(()=>$('#btnOpenFile').click(),50);return name;})()`);
        const output=execFileSync('powershell.exe',['-NoProfile','-NonInteractive','-File',helper,'-TargetProcessId',String(childPid),'-ExpectedLabel',label],{encoding:'utf8',timeout:20000,windowsHide:true});
        assert.equal(JSON.parse(output.replace(/^\uFEFF/, '')).matched,true,language+': file filter label missing from automation tree');
        await delay(200);
      }
    });
    const report={};
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      report[language]=await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); (()=>[...document.querySelectorAll("button[data-i18n]")].filter(e=>e.getClientRects().length && getComputedStyle(e).visibility!=="hidden" && e.clientWidth>0 && e.scrollWidth>e.clientWidth+1).map(e=>({id:e.id,key:e.dataset.i18n,text:e.textContent,scroll:e.scrollWidth,client:e.clientWidth})))()');
      const settings=await evaluate('$("#btnSettings").click(); (()=>[...$("#settingsDlg").querySelectorAll("button[data-i18n]")].filter(e=>e.getClientRects().length && getComputedStyle(e).visibility!=="hidden" && e.clientWidth>0 && e.scrollWidth>e.clientWidth+1).map(e=>({id:e.id,key:e.dataset.i18n,text:e.textContent,scroll:e.scrollWidth,client:e.clientWidth})))()');
      report[language].push(...settings.map(item=>({...item,surface:'settings'})));
      await evaluate('$("#settingsDlg").close(); true');
    }
    await writeFile(join(reportDir,'i18n-button-overflow.json'),JSON.stringify(report,null,2));
    await runCase('Visible translated buttons fit in the main and settings surfaces',async()=>{
      assert.equal(Object.keys(report).length,10);
      for(const [language,items] of Object.entries(report)) assert.deepEqual(items,[],language+': '+JSON.stringify(items));
    });
    return;
  }
  if (singleEngine) {
    await select(singleEngine);
    await runCase(singleEngine+' binds unchanged Arabic text after changing UI language',async()=>{
      const statement=singleEngine==='LabPostgreSQL'?'SELECT CAST(:qa_value AS TEXT) AS sample':singleEngine==='LabSQLServer'?'SELECT CAST(:qa_value AS NVARCHAR(100)) AS sample':singleEngine==='LabOracle'?'SELECT :qa_value AS sample FROM DUAL':'SELECT :qa_value AS sample',value='مرحبا <raw> \' &';
      await evaluate(`(()=>{$('#languageSelect').value='ar';$('#languageSelect').dispatchEvent(new Event('change'));curTab().params={};curTab().autoParams=false;globalThis.qaPrior=curTab().outcomes;editor.value=${JSON.stringify(statement)};saveEditor();$('#btnRun').click();return true;})()`);
      await until(()=>evaluate('$("#paramDlg").open'),'Parameter dialog did not open');
      const state=await evaluate(`(()=>{const input=$('#paramRows input');input.value=${JSON.stringify(value)};for(const language of ['en','ar']){$('#languageSelect').value=language;$('#languageSelect').dispatchEvent(new Event('change'));}return {value:input.value,sql:editor.value};})()`);
      assert.equal(state.value,value);assert.equal(state.sql,statement);
      await evaluate('$("#paramForm").requestSubmit(); true');await settled();
      const result=await evaluate('curTab().outcomes[0]');assert.equal(result.status,'ok',result.message);assert.equal(result.result.rows[0][0].v,value);
    });
    if(['LabPostgreSQL','LabMySQL','LabMariaDB'].includes(singleEngine)) await runCase(singleEngine+' execution plan retains database output across all languages',async()=>{
      const statement='EXPLAIN SELECT * FROM vqs_order WHERE order_id=1';await submit(statement);
      const baseline=await evaluate('({status:curTab().outcomes[0].status,rows:curTab().outcomes[0].result?.rows})');
      assert.equal(baseline.status,'ok');
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const raw=$('.plan-original pre');return {sql:editor.value,rows:curTab().outcomes[0].result.rows,raw:raw?.textContent,direction:raw&&getComputedStyle(raw).direction,heading:$('.plan-flow h4')?.textContent,expected:SafeSqlI18n.translate('legacy_80000000001e')};})()`);
        assert.equal(view.sql,statement,language);assert.deepEqual(view.rows,baseline.rows,language);
        assert.ok(view.raw?.toLowerCase().includes('vqs_order'),language+': '+view.raw);assert.equal(view.direction,'ltr',language);assert.equal(view.heading,view.expected,language);
        if(['ja','ar'].includes(language)) {await until(()=>evaluate('$("#macroQuerySidebarStatus").textContent===SafeSqlI18n.translate("macro_query_empty") && $("#macroFileSidebarStatus").textContent===SafeSqlI18n.translate("macro_file_empty") && $("#macroTaskStatus").textContent.includes(SafeSqlI18n.translate("macro_task_empty"))'),'Sidebar did not settle: '+language);const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});await writeFile(join(reportDir,'plan-'+singleEngine+'-'+language+'.png'),Buffer.from(shot.data,'base64'));}
      }
    });
    if(['LabSQLServer','LabOracle'].includes(singleEngine)) await runCase(singleEngine+' estimated plan retains database output across all languages',async()=>{
      const statement='SELECT * FROM vqs_order WHERE order_id=1';
      await evaluate(`(async()=>{editor.value=${JSON.stringify(statement)};saveEditor();paintEditor();editor.selectionStart=editor.selectionEnd=0;await run('explain');})()`);
      const baseline=await evaluate('({status:curTab().outcomes[0]?.status,message:curTab().outcomes[0]?.message,rows:curTab().outcomes[0]?.result?.rows})');
      assert.equal(baseline.status,'ok',baseline.message);assert.ok(baseline.rows.length>0);
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));const raw=$('.plan-original pre');return {sql:editor.value,rows:curTab().outcomes[0].result.rows,raw:raw?.textContent,direction:raw&&getComputedStyle(raw).direction,heading:$('.plan-flow h4')?.textContent,expected:SafeSqlI18n.translate('legacy_80000000001e')};})()`);
        assert.equal(view.sql,statement,language);assert.deepEqual(view.rows,baseline.rows,language);
        assert.ok(view.raw?.toLowerCase().includes('vqs_order'),language+': '+view.raw);assert.equal(view.direction,'ltr',language);assert.equal(view.heading,view.expected,language);
        if(['ja','ar'].includes(language)) {await until(()=>evaluate('$("#macroQuerySidebarStatus").textContent===SafeSqlI18n.translate("macro_query_empty") && $("#macroFileSidebarStatus").textContent===SafeSqlI18n.translate("macro_file_empty") && $("#macroTaskStatus").textContent.includes(SafeSqlI18n.translate("macro_task_empty"))'),'Sidebar did not settle: '+language);const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});await writeFile(join(reportDir,'plan-'+singleEngine+'-'+language+'.png'),Buffer.from(shot.data,'base64'));}
      }
    });
    const sql=singleEngine==='LabSQLServer'?'SELECT * FROM [veqsql_missing_i18n_table];':singleEngine==='LabOracle'?'SELECT * FROM VEQSQL_MISSING_I18N_TABLE':singleEngine==='LabPostgreSQL'?'SELECT * FROM "veqsql_missing_i18n_table";':'SELECT * FROM `veqsql_missing_i18n_table`;';
    await submit(sql);
    const result=await evaluate('curTab().outcomes[0]');
    assert.equal(result.status,'err',singleEngine);
    if (singleEngine==='LabOracle') assert.ok(result.message.includes('VEQSQL_MISSING_I18N_TABLE') || result.message.includes('処理の結果を確認できません') || result.message.includes('ODBCのSQL実行または結果取得に失敗しました'),result.message);
    else assert.ok(result.message.toLowerCase().includes('veqsql_missing_i18n_table'),singleEngine+': missing DB diagnostic');
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) await runCase(singleEngine+' real DB error: '+language,async()=>{
      const view=await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); ({raw:curTab().outcomes[0].message,display:$("#gridWrap .banner.err").textContent,expected:SafeSqlI18n.translateText(curTab().outcomes[0].message),sql:editor.value})');
      assert.equal(view.raw,result.message,language);
      assert.ok(view.display.includes(view.expected),language+': '+view.display);
      assert.equal(view.sql,sql,language);
    });
    if(singleEngine==='LabOracle') await runCase('Oracle state after failed statement is explicitly recorded',async()=>{
      const state=await evaluate(`(()=>{const id=curTab().conn;return {unknown:S.txUncertain.has(id),open:S.open.has(id),runDisabled:$('#btnRun').disabled,transaction:S.tx.has(id),message:curTab().outcomes[0]?.message};})()`);
      await writeFile(join(reportDir,'oracle-after-error.json'),JSON.stringify(state,null,2));
      if(state.unknown) assert.equal(state.runDisabled,true,'Unknown connection must not allow execution');
    });
    if(singleEngine==='LabOracle') await runCase('Oracle rollback recovery after failed read is recorded',async()=>{
      const state=await evaluate(`(async()=>{const id=curTab().conn;await tx('tx_rollback','rollback');return {unknown:S.txUncertain.has(id),open:S.open.has(id),runDisabled:$('#btnRun').disabled,transaction:S.tx.has(id),message:$('#stMsg').textContent};})()`);
      await writeFile(join(reportDir,'oracle-after-rollback.json'),JSON.stringify(state,null,2));
      if(state.unknown) assert.equal(state.runDisabled,true,'Unknown connection must not allow execution');
    });
    if(singleEngine==='LabOracle') await runCase('Oracle reconnect restores read execution after an unknown outcome',async()=>{
      const unknown=await evaluate('S.txUncertain.has(curTab().conn)');
      if(!unknown) return;
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        await evaluate(`$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));globalThis.qaDisconnect=disconnectConn(curTab().conn);true`);
        await until(()=>evaluate('$("#connectionConfirmDlg").open'),'Disconnect confirmation did not appear: '+language);
        const warning=await evaluate('({text:$("#connectionConfirmMessage").textContent,expected:SafeSqlI18n.translate("confirm_disconnect_unknown")})');
        assert.equal(warning.text,warning.expected,language);
        if(language!=='hi') {
          await evaluate('$("#connectionConfirmCancel").click();globalThis.qaDisconnect');
          const state=await evaluate('({open:S.open.has(curTab().conn),unknown:S.txUncertain.has(curTab().conn),runDisabled:$("#btnRun").disabled})');
          assert.equal(state.open,true,language);assert.equal(state.unknown,true,language);assert.equal(state.runDisabled,true,language);
        }
      }
      await evaluate('$("#connectionConfirmAccept").click(); globalThis.qaDisconnect');
      const after=await evaluate('({open:S.open.has(curTab().conn),unknown:S.txUncertain.has(curTab().conn),message:$("#stMsg").textContent})');
      assert.equal(after.open,false,JSON.stringify(after));assert.equal(after.unknown,false,JSON.stringify(after));
      await evaluate('connectConn(curTab().conn)');
      await submit('SELECT 1 AS sample FROM DUAL');
      const result=await evaluate('curTab().outcomes[0]');assert.equal(result.status,'ok',result.message);assert.equal(Number(result.result.rows[0][0].v),1);
    });
    return;
  }
  if (mode === 'i18n-comparison-smoke') {
    await select('LabSQLite');
    const query='SELECT id,-id AS negative,label FROM smoke_items WHERE id=1 ORDER BY id';
    await evaluate('$("#autoCompare").checked=true');
    await submit(query);
    await submit("UPDATE smoke_items SET label='after' WHERE id=1; "+query,'review');
    await endReview('1');
    assert.equal(await evaluate('S.tx.has(curTab().conn)'),true);
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Comparison UI with SQLite update: '+language,async()=>{
        const view=await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); (()=>{const pair=evidence.pairs[curTab().evidenceIndex];return {text:$("#gridWrap").textContent,before:SafeSqlI18n.translate("before"),after:SafeSqlI18n.translate("after"),values:[pair.before.rows[0][2].v,pair.after.rows[0][2].v],negative:[...$("#gridWrap").querySelectorAll("td.num:nth-child(4)")].map(e=>({text:e.textContent,direction:getComputedStyle(e).direction})),labels:[...$("#gridWrap").querySelectorAll(".evidence-side")].map(e=>({text:e.textContent,scroll:e.scrollWidth,client:e.clientWidth}))};})()');
        assert.ok(view.text.includes(view.before),language+': '+view.text);
        assert.ok(view.text.includes(view.after),language+': '+view.text);
        assert.ok(view.text.includes('before')&&view.text.includes('after'),language+': values');
        assert.deepEqual(view.values,['before','after']);
        assert.equal(view.negative.length,2,language);assert.ok(view.negative.every(cell=>cell.text==='-1' && cell.direction==='ltr'),language+': '+JSON.stringify(view.negative));
        assert.ok(view.labels.every(label=>label.scroll<=label.client+1),language+': clipped '+JSON.stringify(view.labels));
      });
    }
    await evaluate('$("#autoCompare").checked=false; true');
    await rollback();
    assert.equal(await scalar('SELECT label FROM smoke_items WHERE id=1'),'before');
    const all='SELECT id,label FROM smoke_items ORDER BY id';
    await evaluate('$("#autoCompare").checked=true');
    await submit(all);
    await submit('DELETE FROM smoke_items WHERE id=2','review');
    await endReview('1');
    await submit("INSERT INTO smoke_items(id,label) VALUES(3,'added')");
    assert.equal(await evaluate('curTab().outcomes[0].status'),'ok');
    await submit(all);
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Comparison UI with SQLite add/delete: '+language,async()=>{
        const view=await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); (()=>({text:$("#gridWrap").textContent,added:SafeSqlI18n.translate("diff_added"),deleted:SafeSqlI18n.translate("diff_deleted"),rows:[...$("#gridWrap").querySelectorAll("tbody tr")].map(x=>({className:x.className,text:x.textContent})),labels:[...$("#gridWrap").querySelectorAll(".evidence-side")].map(e=>({text:e.textContent,scroll:e.scrollWidth,client:e.clientWidth}))}))()');
        assert.ok(view.rows.some(row=>row.className.includes('evidence-added')&&row.text.includes(view.added)&&row.text.includes('added')),language+': added');
        assert.ok(view.rows.some(row=>row.className.includes('evidence-deleted')&&row.text.includes(view.deleted)&&row.text.includes('second')),language+': deleted');
        assert.ok(view.labels.every(label=>label.scroll<=label.client+1),language+': clipped '+JSON.stringify(view.labels));
      });
    }
    await evaluate('$("#autoCompare").checked=false; true');
    await rollback();
    assert.equal(Number(await scalar('SELECT COUNT(*) FROM smoke_items WHERE id IN (1,2)')),2);
    assert.equal(Number(await scalar('SELECT COUNT(*) FROM smoke_items WHERE id=3')),0);
    return;
  }
  if (mode === 'i18n-param-smoke') {
    await select('LabSQLite');
    for (const [type,value,description] of [['int','999999999999999999999999','整数'],['float','not-a-number','数値'],['bool','not-a-boolean','真偽値'],['date','not-a-date','日付(YYYY-MM-DD)'],['datetime','not-a-datetime','日時(YYYY-MM-DD HH:MM:SS)']]) for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Invalid '+type+' parameter in real SQLite: '+language,async()=>{
        const sql='SELECT :qa_value AS sample;';
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); curTab().params={qa_value:{type:'+JSON.stringify(type)+',value:'+JSON.stringify(value)+'}}; curTab().autoParams=true; true');
        await submit(sql);
        const info=await evaluate('({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent,sql:editor.value})');
        assert.equal(info.outcome.status,'err',JSON.stringify(info.outcome));
        assert.equal(info.sql,sql);
        assert.equal(info.outcome.message,'SQLエラー: :qa_value は'+description+'として正しくありません');
        const expected=await evaluate('SafeSqlI18n.translateText('+JSON.stringify(info.outcome.message)+')');
        assert.ok(info.text.includes(expected),language+': '+info.text);
        assert.ok(info.text.includes('qa_value'),language);
        if (type==='date'||type==='datetime') assert.ok(info.text.includes('YYYY-MM-DD'),language);
      });
    }
    return;
  }
  if (mode === 'i18n-sqlite-connect-smoke') {
    const missing=join(reportDir,'demo-fixture','missing.sqlite');
    const id=await evaluate(`(async()=>{const base=S.conns.find(c=>c.name==='LabSQLite');
      const config={...base,id:crypto.randomUUID(),name:'QA Missing SQLite',database:${JSON.stringify(missing)}};
      await invoke('save_connection',{config,password:null}); S.conns.push(config); return config.id;})()`);
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('SQLite connection error: '+language,async()=>{
        const info=await evaluate(`(async()=>{
          $('#languageSelect').value=${JSON.stringify(language)}; $('#languageSelect').dispatchEvent(new Event('change'));
          let raw=''; try { await invoke('connect',{id:${JSON.stringify(id)}}); } catch(error) {raw=String(error);}
          await guard(()=>connectConn(${JSON.stringify(id)}));
          return {raw,display:$('#stMsg').textContent}; })()`);
        assert.ok(info.raw.startsWith('接続エラー: SQLiteに接続できません: '),info.raw);
        const expected=await evaluate('SafeSqlI18n.translateText('+JSON.stringify(info.raw)+')');
        assert.equal(info.display,expected,language);
        assert.ok(info.display.includes(info.raw.slice('接続エラー: SQLiteに接続できません: '.length)),language);
      });
    }
    return;
  }
  if (mode === 'i18n-db-type-smoke') {
    await select('LabPostgreSQL');
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('PostgreSQL unsupported type: '+language,async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit('SELECT * FROM "LabPostgreSQL".pg_catalog.pg_type;');
        const info=await evaluate('({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("federated_postgres_type",{type:"OID"})})');
        assert.equal(info.outcome.status,'err',JSON.stringify(info.outcome));
        assert.ok(info.text.includes(info.expected),language+': '+info.text);
      });
    }
    return;
  }
  if (mode === 'i18n-review-limit-smoke') {
    await select('LabSQLite');
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Review limit error: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit('UPDATE qa_limit SET value=1 WHERE id<=5001;');
        const info=await evaluate('({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("review_count_exact_limit",{count:"5,001",limit:"5,000"})})');
        assert.equal(info.outcome.status,'err',JSON.stringify(info.outcome));
        assert.ok(info.text.includes(info.expected),language+': '+info.text);
      });
    }
    assert.equal(Number(await scalar('SELECT COUNT(*) FROM qa_limit WHERE value<>0;')),0,'Rejected updates must not change the source');
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Failed reviewed update rolls back: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit('UPDATE qa_rollback SET value=1 WHERE id<=2;','review');
        await endReview('2');
        const info=await evaluate('({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("review_result_rolled_back")})');
        assert.equal(info.outcome.status,'err',JSON.stringify(info.outcome));
        assert.ok(info.text.includes(info.expected),language+': '+info.text);
        assert.ok(info.text.includes('QA rollback'),language+': database diagnostic');
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM qa_rollback WHERE value<>0;')),0,language);
      });
    }
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Reviewed row count mismatch rolls back: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit('UPDATE qa_mismatch SET value=1 WHERE id<=2;','review');
        await endReview('2');
        const info=await evaluate('({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("review_mismatch_rolled_back",{expected:"2",actual:"1"})})');
        assert.equal(info.outcome.status,'err',JSON.stringify(info.outcome));
        assert.ok(info.text.includes(info.expected),language+': '+info.text);
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM qa_mismatch WHERE value<>0;')),0,language);
      });
    }
    return;
  }
  if (mode === 'i18n-startup-language-smoke') {
    const file=join(macroProfile,'startup-language');
    await runCase('Header logo is visible in both themes',async()=>{
      for(const [theme,expected] of [['dark','rgb(232, 235, 242)'],['light','rgb(20, 27, 45)']]) {
        const info=await evaluate('setTheme('+JSON.stringify(theme)+'); (()=>{const e=$(".logo-veq"),r=e.getBoundingClientRect();return {text:e.textContent,color:getComputedStyle(e).color,width:r.width,height:r.height};})()');
        assert.equal(info.text,'Veq');assert.equal(info.color,expected);assert.ok(info.width>0&&info.height>0);
      }
      await evaluate('setTheme("dark"); true');
    });
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Persist startup language: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await until(async()=>{try{return await readFile(file,'utf8')===language;}catch{return false;}},'Native language did not persist: '+language);
        const logo=await evaluate('(()=>{const l=$("#appLogo"),v=$(".logo-veq"),s=$(".logo-sql"),i=l.querySelector("img");return {dir:getComputedStyle(l).direction,mark:i.getBoundingClientRect().left,veq:v.getBoundingClientRect().left,sql:s.getBoundingClientRect().left};})()');
        assert.equal(logo.dir,'ltr',language);assert.ok(logo.mark<logo.veq&&logo.veq<logo.sql,language);
      });
    }
    await runCase('Repeated language changes persist the final choice',async()=>{
      const languages=['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
      for(let round=0;round<5;round++) for(const language of languages) {
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await until(async()=>{try{return await readFile(file,'utf8')===language;}catch{return false;}},'Native language did not persist in round '+round+': '+language);
      }
      assert.equal(await readFile(file,'utf8'),'hi');
      await evaluate(`(()=>{for(let i=0;i<30;i++){const value=${JSON.stringify(['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'])}[i%10];$('#languageSelect').value=value;$('#languageSelect').dispatchEvent(new Event('change'));}return true;})()`);
      await evaluate('setLanguage.trayUpdate');
      assert.equal(await readFile(file,'utf8'),'hi','Last rapidly selected language must persist');
    });
    return;
  }
  if (mode === 'i18n-federated-smoke') {
    await select('LabSQLite');
    for (const [table,key] of [['qa_view','legacy_800000000132'],['qa_virtual','legacy_800000000133'],['other.smoke_items','legacy_800000000131']]) {
      for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('SQLite '+table+' join error: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit('SELECT * FROM "LabSQLite".'+table+';');
        const info=await evaluate('({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate('+JSON.stringify(key)+')})');
        assert.equal(info.outcome.status,'err',JSON.stringify(info.outcome));
        assert.ok(info.text.includes(info.expected),language+': '+info.text);
        assert.ok(!info.text.includes('Database type is unavailable') && !info.text.includes('この種類のDBは未対応'),language+': '+info.text);
      });
      }
    }
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Missing connection qualifier: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit('SELECT * FROM "LabSQLite".smoke_items JOIN smoke_items ON 1=1;');
        const info=await evaluate('({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("legacy_800000000151")})');
        assert.equal(info.outcome.status,'err',JSON.stringify(info.outcome));
        assert.ok(info.text.includes(info.expected),language+': '+info.text);
      });
    }
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Federated SQL parse error retains detail: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit('SELECT * FROM "LabSQLite".smoke_items WHERE (;');
        const info=await evaluate('({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent})');
        assert.equal(info.outcome.status,'err',JSON.stringify(info.outcome));
        const prefix='SQLエラー: SQLを解析できません: ';
        assert.ok(info.outcome.message.startsWith(prefix),info.outcome.message);
        const detail=info.outcome.message.slice(prefix.length);
        assert.ok(detail.length>0);
        const expected=await evaluate('SafeSqlI18n.translateText('+JSON.stringify(info.outcome.message)+')');
        assert.ok(info.text.includes(expected),language+': '+info.text);
        assert.ok(info.text.includes(detail),language+': parser detail');
      });
    }
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Unsupported federated update syntax: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit('UPDATE "LabSQLite".smoke_items SET label=\'unsafe\' WHERE id=1 RETURNING id;');
        const info=await evaluate('({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("legacy_800000000155")})');
        assert.equal(info.outcome.status,'err',JSON.stringify(info.outcome));
        assert.ok(info.text.includes(info.expected),language+': '+info.text);
      });
    }
    assert.equal(await scalar('SELECT label FROM smoke_items WHERE id=1;'),'before','Rejected updates must not change the source');
    const readOnlyName='QA Read Only';
    await evaluate(`(async()=>{
      const base=S.conns.find(c=>c.name==='LabSQLite');
      const config={...base,id:crypto.randomUUID(),name:${JSON.stringify(readOnlyName)},read_only:true};
      await invoke('save_connection',{config,password:null});
      await invoke('connect',{id:config.id});
      S.conns.push(config); S.open.add(config.id);
      newTab(undefined,'',config.id); return true;
    })()`);
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('SQLite read-only setting remains protected: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit('PRAGMA query_only(OFF);');
        const info=await evaluate('({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("legacy_3c4794b7154d")})');
        assert.equal(info.outcome.status,'err',JSON.stringify(info.outcome));
        assert.ok(info.text.includes(info.expected),language+': '+info.text);
        await submit('UPDATE smoke_items SET label=\'unsafe\' WHERE id=1;');
        assert.equal((await evaluate('curTab().outcomes[0]')).status,'err',language);
      });
    }
    await select('LabSQLite');
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Choose the federated update target: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        const sql='UPDATE "QA Read Only".smoke_items SET label=\'unsafe\' WHERE id IN (SELECT id FROM "LabSQLite".smoke_items);';
        await evaluate('setMsg(""); editor.value='+JSON.stringify(sql)+'; saveEditor(); $("#btnRun").click(); true');
        const expected=await evaluate('SafeSqlI18n.translate("federated_choose_target",{name:"QA Read Only"})');
        await until(()=>evaluate('!runActivity.has(curTab()) && $("#stMsg").textContent==='+JSON.stringify(expected)), 'Target selection message did not appear: '+language);
      });
    }
    assert.equal(await scalar('SELECT label FROM smoke_items WHERE id=1;'),'before','Read-only attempts must not change the source');
    await evaluate(`globalThis.qaOriginalConfirm=confirmFederatedUpdate;
      confirmFederatedUpdate=(preview,...args)=>{globalThis.qaPlanToken=preview.token; return qaOriginalConfirm(preview,...args)}; true`);
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Expired federated update preview: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit('UPDATE "LabSQLite".smoke_items SET label=\'unsafe\' WHERE id IN (SELECT id FROM "QA Read Only".smoke_items) AND id=1;', 'review');
        await evaluate('invoke("discard_federated_plan",{token:qaPlanToken})');
        await evaluate('$("#federatedExpectedRows").value="1"; $("#federatedExpectedRows").dispatchEvent(new Event("input")); $("#federatedConfirmForm").requestSubmit(); true');
        await until(()=>evaluate('!$("#federatedConfirmDlg").open && !runActivity.has(curTab())'),'Expired preview did not finish');
        const info=await evaluate(`({actual:$("#stMsg").textContent,expected:SafeSqlI18n.translateText("反映前に中止: プレビューが無効です。再確認してください")})`);
        assert.equal(info.actual,info.expected,language);
      });
    }
    await evaluate('confirmFederatedUpdate=qaOriginalConfirm; true');
    assert.equal(await scalar('SELECT label FROM smoke_items WHERE id=1;'),'before','Expired previews must not change the source');
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Federated update transaction warning: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        try {
          await submit('UPDATE "LabSQLite".smoke_items SET label=\'after\' WHERE id IN (SELECT id FROM "QA Read Only".smoke_items) AND id=1;', 'review');
          await endReview('1');
          const info=await evaluate(`({outcome:curTab().outcomes[0],text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("federated_target_warning",{name:"LabSQLite"})})`);
          assert.equal(info.outcome.status,'ok',JSON.stringify(info.outcome));
          assert.ok(info.text.includes(info.expected),language+': '+info.text);
          assert.equal(await evaluate('S.tx.has(curTab().conn)'),true,language);
        } finally {
          if (await evaluate('S.tx.has(curTab().conn) || S.txUncertain.has(curTab().conn)')) await rollback();
        }
        assert.equal(await scalar('SELECT label FROM smoke_items WHERE id=1;'),'before','Rollback must restore the original value');
      });
    }
    return;
  }
  if (mode === 'i18n-write-warning-smoke') {
    await select('LabSQLite');
    const warning='DROP文です。オブジェクトが削除されます。';
    const languages=['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
    for (const [index,language] of languages.entries()) {
      await runCase('SQLite DROP warning: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        const name='qa_drop_'+index;
        await submit('BEGIN;');
        try {
          await submit('DROP TABLE '+name+';','review');
          await endReview(name);
          const outcome=await evaluate('curTab().outcomes[0]');
          assert.equal(outcome.status,'ok',outcome.message);
          assert.ok(outcome.result.warnings.includes(warning),language);
          const view=await evaluate('({text:$("#gridWrap").textContent,expected:SafeSqlI18n.translate("legacy_80000000011d")})');
          assert.ok(view.text.includes(view.expected),language+': '+view.text);
          assert.equal(await evaluate('S.tx.has(curTab().conn)'),true,language);
        } finally {
          if (await evaluate('S.tx.has(curTab().conn) || S.txUncertain.has(curTab().conn)')) await rollback();
        }
        assert.equal(Number(await scalar("SELECT COUNT(*) FROM sqlite_schema WHERE type='table' AND name='"+name+"';")),1,language);
      });
    }
    return;
  }
  if (mode === 'i18n-tns-smoke') {
    for(const [caseName,key] of [
      ['duplicate','legacy_800000000119'], ['quote','legacy_800000000115'],
      ['definition','legacy_800000000116'], ['parentheses','legacy_800000000118'],
      ['ifile','legacy_b5ac9d73d1c4'], ['missing','legacy_4e5fa44aca76'],
    ]) for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      const tnsPath=join(reportDir,'demo-fixture',caseName,'tnsnames.ora');
      await runCase('Oracle TNS '+caseName+' in connection dialog: '+language, async()=>{
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); $("#btnNewConn").click(); true');
        await until(()=>evaluate('$("#connDlg").open'),'Connection dialog did not open');
        const ready=await evaluate(`(() => {
          form.name.value='QA Oracle'; form.kind.value='oracle'; form.kind.dispatchEvent(new Event('change',{bubbles:true}));
          form.connection_backend.value='native'; form.connection_backend.dispatchEvent(new Event('change',{bubbles:true}));
          form.oracle_driver.value='Oracle QA'; form.oracle_method.value='tns'; form.oracle_method.dispatchEvent(new Event('change',{bubbles:true}));
          form.oracle_tns_file.value=${JSON.stringify(tnsPath)}; form.oracle_alias.value='QA';
          const valid=form.reportValidity(); if(valid) $('#connTest').click(); return valid;
        })()`);
        assert.equal(ready,true,'Oracle connection form was invalid');
        const expected=await evaluate('SafeSqlI18n.translate('+JSON.stringify(key)+')');
        try { await until(()=>evaluate('!$("#connTest").disabled && $("#connTestResult").textContent === '+JSON.stringify(expected)),'TNS error was not localized',20); }
        catch(error) { throw new Error(error.message+': '+await evaluate('$("#connTestResult").textContent')); }
        await evaluate('$("#connDlg").close(); true');
      });
    }
    return;
  }
  if (mode === 'i18n-export-smoke') {
    const sql = `SELECT '日本語 <raw>' AS value;`;
    const unknown = 'vendor: 日本語 <raw> {x}';
    const known = 'SQLエラー: PostgreSQLの文字列解釈が曖昧なため分析できません';
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      await runCase('Localized XLSX and HTML export: ' + language, async () => {
        const paths = ['xlsx','html'].map(ext => join(reportDir, 'execution-log-' + language + '.' + ext));
        const logs = await evaluate(`(async()=>{
          $('#languageSelect').value=${JSON.stringify(language)}; $('#languageSelect').dispatchEvent(new Event('change'));
          const sql=${JSON.stringify(sql)}, unknown=${JSON.stringify(unknown)}, known=${JSON.stringify(known)};
          const result={columns:['value'],rows:[[{t:'Text',v:'日本語 <raw>'}],[{t:'Text',v:'あ'.repeat(32768)}],[{t:'Text',v:'مرحبا <raw> (123)'}],[{t:'Text',v:'English <raw> (123)'}],[{t:'Bytes',v:42}]],affected:5,truncated:false,elapsed_ms:0,warnings:[]};
          const outcomes=[{status:'err',message:known,statement:sql},{status:'err',message:unknown,statement:sql},{status:'ok',statement:sql,result}];
          const executionLog=resultLogEntries(outcomes), sheets=[['result',result]], metadata=[{connection:'QA',database:'QA',kind:'sqlite',sql}];
          await invoke('export_xlsx',{sheets,metadata,path:${JSON.stringify(paths[0])},format:'xlsx',language:${JSON.stringify(language)},executionLog});
          await invoke('export_xlsx',{sheets,metadata,path:${JSON.stringify(paths[1])},format:'html',language:${JSON.stringify(language)},executionLog});
          const sample={columns:['顧客ID','顧客名','所在地'],rows:[[{t:'Int',v:1},{t:'Text',v:'山田商事'},{t:'Text',v:'東京都港区'}],[{t:'Int',v:2},{t:'Text',v:'佐藤産業'},{t:'Text',v:'愛知県名古屋市'}]],affected:2,truncated:false,elapsed_ms:0,warnings:[]};
          const sampleMetadata=[{connection:'サンプル接続',database:'sample.sqlite',kind:'sqlite',sql:"SELECT 1 AS 顧客ID, '山田商事' AS 顧客名, '東京都港区' AS 所在地 UNION ALL SELECT 2, '佐藤産業', '愛知県名古屋市'"}];
          await invoke('export_xlsx',{sheets:[['顧客一覧',sample]],metadata:sampleMetadata,path:${JSON.stringify(join(reportDir,'normal-sample-'+language+'.html'))},format:'html',language:${JSON.stringify(language)},executionLog:[]});
          return {executionLog,expected:SafeSqlI18n.translateText(known),clippedWarning:SafeSqlI18n.translate('export_excel_clipped'),binary:SafeSqlI18n.translate('binary_size',{count:42})};
        })()`);
        const evidencePaths=['xlsx','html'].map(ext=>join(reportDir,'comparison-'+language+'.'+ext));
        const comparison=await evaluate(`(async()=>{
          const before={columns:['id','名前'],rows:[[{t:'Int',v:1},{t:'Text',v:'変更前 <raw>'}],[{t:'Int',v:2},{t:'Text',v:'削除 <raw>'}]],affected:2,truncated:false,elapsed_ms:0,warnings:[]};
          const after={columns:['id','名前'],rows:[[{t:'Int',v:1},{t:'Text',v:'変更後 <raw>'}],[{t:'Int',v:3},{t:'Text',v:'追加 <raw>'}],[{t:'Int',v:4},{t:'Text',v:'إضافة <raw> (123)'}]],affected:3,truncated:false,elapsed_ms:0,warnings:[]};
          const pairs=[{title:'比較 <raw>',before,after,keys:[0]}], metadata=[{connection:'QA',database:'QA',kind:'sqlite',sql:${JSON.stringify(sql)}}];
          for(const [format,path] of ${JSON.stringify(evidencePaths)}.map((path,i)=>[i?'html':'xlsx',path])) await invoke('export_evidence_document',{pairs,separateSheets:false,metadata,options:[{order:null,differences_only:false}],format,path,language:${JSON.stringify(language)},executionLog:[]});
          return {before:SafeSqlI18n.translate('export_before'),after:SafeSqlI18n.translate('export_after'),deleted:SafeSqlI18n.translate('export_deleted'),added:SafeSqlI18n.translate('export_added')};
        })()`);
        await writeFile(join(reportDir,'comparison-'+language+'.json'),JSON.stringify(comparison));
        for(const path of evidencePaths) assert.ok((await stat(path)).size>0,path);
        if(language==='ar') {
          const ordinary=join(reportDir,'numeric-ar.html'), compared=join(reportDir,'comparison-numeric-ar.html');
          await evaluate(`(async()=>{const before={columns:['id','amount','name'],rows:[[{t:'Int',v:1},{t:'Float',v:-12.5},{t:'Text',v:'مرحبا'}]],affected:1,truncated:false,elapsed_ms:0,warnings:[]};const after={...before,rows:[[{t:'Int',v:1},{t:'Float',v:-13.5},{t:'Text',v:'مرحبا'}]]};const metadata=[{connection:'QA',database:'QA',kind:'sqlite',sql:'SELECT 1'}];await invoke('export_xlsx',{sheets:[['QA',before]],metadata,path:${JSON.stringify(ordinary)},format:'html',language:'ar',executionLog:[]});await invoke('export_evidence_document',{pairs:[{title:'QA',before,after,keys:[0]}],separateSheets:false,metadata,options:[{order:null,differences_only:false}],format:'html',path:${JSON.stringify(compared)},language:'ar',executionLog:[]});})()`);
          const normalHtml=await readFile(ordinary,'utf8'),diffHtml=await readFile(compared,'utf8');
          assert.ok(normalHtml.includes('<td dir="ltr">-12.5</td>'));assert.ok(diffHtml.includes('<td class="changed" dir="ltr">-13.5</td>'));
          assert.ok(normalHtml.includes('<td dir="auto">مرحبا</td>')&&diffHtml.includes('<td dir="auto">مرحبا</td>'));
        }
        assert.equal(logs.executionLog[0].message,logs.expected,language);
        assert.equal(logs.executionLog[1].message,unknown,language);
        assert.ok(logs.executionLog.every(item=>item.sql===sql),language);
        await writeFile(join(reportDir,'execution-log-' + language + '.json'),JSON.stringify({sql,unknown,known:logs.expected,long:'あ'.repeat(32768),clippedWarning:logs.clippedWarning,binary:logs.binary},null,2));
        for (const file of paths) assert.ok((await stat(file)).size>0,file);
        const protectedPath=join(reportDir,'too-long-' + language + '.xlsx');
        const htmlPath=join(reportDir,'too-long-' + language + '.html');
        await writeFile(protectedPath,'existing file must remain unchanged');
        const rejected=await evaluate(`(async()=>{
          const sql="SELECT '"+'x'.repeat(32768)+"'";
          const result={columns:['value'],rows:[[{t:'Text',v:'ok'}]],affected:1,truncated:false,elapsed_ms:0,warnings:[]};
          const sheets=[['result',result]],metadata=[{connection:'QA',database:'QA',kind:'sqlite',sql}],executionLog=[{title:'result',message:'ok',sql}];
          let error='';try{await invoke('export_xlsx',{sheets,metadata,path:${JSON.stringify(protectedPath)},format:'xlsx',language:${JSON.stringify(language)},executionLog});}catch(e){error=String(e);}
          await invoke('export_xlsx',{sheets,metadata,path:${JSON.stringify(htmlPath)},format:'html',language:${JSON.stringify(language)},executionLog});
          return {error,translated:SafeSqlI18n.translateText(error),expected:SafeSqlI18n.translate('known_error_export',{detail:SafeSqlI18n.translate('legacy_80000000011a')})};
        })()`);
        assert.equal(rejected.translated,rejected.expected,language);
        assert.equal(await readFile(protectedPath,'utf8'),'existing file must remain unchanged',language);
        assert.ok((await readFile(htmlPath,'utf8')).includes('x'.repeat(32768)),language);
      });
    }
    return;
  }
  if (mode === 'i18n-db-smoke') {
    for (const [engine, sql] of [
      ['LabSQLServer', 'SELECT * FROM [veqsql_missing_i18n_table];'],
      ['LabMySQL', 'SELECT * FROM `veqsql_missing_i18n_table`;'],
      ['LabMariaDB', 'SELECT * FROM `veqsql_missing_i18n_table`;'],
      ['LabPostgreSQL', 'SELECT * FROM "veqsql_missing_i18n_table";'],
    ]) {
      await runCase(engine + ' database error is displayed in all languages', async () => {
        await select(engine);
        await submit(sql);
        const result = await evaluate('({status:curTab().outcomes[0].status,message:curTab().outcomes[0].message})');
        assert.equal(result.status, 'err', engine);
        assert.ok(result.message.includes('veqsql_missing_i18n_table'), result.message);
        for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
            '; $("#languageSelect").dispatchEvent(new Event("change"));' +
            '({raw:curTab().outcomes[0].message,display:$("#gridWrap .banner.err").textContent,' +
            'expected:SafeSqlI18n.translateText(curTab().outcomes[0].message)})');
          assert.equal(view.raw,result.message,language);
          assert.ok(view.display.includes(view.expected),language + ': ' + view.display);
          assert.ok(view.display.includes('veqsql_missing_i18n_table'),language);
        }
      });
    }
    await runCase('LabOracle database error is displayed in all languages', async () => {
      await select('LabOracle');
      await submit('SELECT * FROM VEQSQL_MISSING_I18N_TABLE');
      const result = await evaluate('({status:curTab().outcomes[0].status,message:curTab().outcomes[0].message})');
      assert.equal(result.status, 'err');
      assert.ok(result.message.includes('VEQSQL_MISSING_I18N_TABLE') || result.message.includes('処理の結果を確認できません'), result.message);
      await writeFile(join(reportDir, 'oracle-error-message.json'), JSON.stringify(result, null, 2));
      for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
          '; $("#languageSelect").dispatchEvent(new Event("change"));' +
          '({raw:curTab().outcomes[0].message,display:$("#gridWrap .banner.err").textContent,' +
          'expected:SafeSqlI18n.translateText(curTab().outcomes[0].message)})');
        assert.equal(view.raw, result.message, language);
        assert.ok(view.display.includes(view.expected), language + ': ' + view.display);
        if (result.message.includes('VEQSQL_MISSING_I18N_TABLE')) assert.ok(view.display.includes('VEQSQL_MISSING_I18N_TABLE'), language);
      }
    });
    return;
  }
  if (mode === 'i18n-access-smoke') {
    if (process.env.VEQSQL_ACCESS_JOIN === '1') {
      if (process.env.VEQSQL_ACCESS_NATIVE === '1') {
        const nativeOpen=await evaluate(`(async()=>{try {
          const original=S.conns.find(c=>c.name==='LabAccess');
          await invoke('disconnect',{id:original.id}); S.open.delete(original.id);
          const config={...original,id:crypto.randomUUID(),name:'LabAccessNative',odbc_conn_str:original.odbc_conn_str.replace('VeqSQL Access Direct','Microsoft Access Driver (*.mdb, *.accdb)')};
          await invoke('save_connection',{config,password:null}); await invoke('connect',{id:config.id});
          S.conns.push(config); S.open.add(config.id); return {ok:true};
        } catch(error) { return {ok:false, detail:String(error?.message || error)}; }})()`);
        assert.ok(nativeOpen.ok,'Native Access setup: '+nativeOpen.detail);
      }
      await select('LabAccess');
      await runCase('Access and SQLite federated SELECT', async()=>{
        await submit('SELECT a.CustomerID, s.label FROM "LabAccess".Customers a JOIN "LabSQLite".smoke_items s ON a.CustomerID=s.id ORDER BY a.CustomerID');
        const result=await evaluate('curTab().outcomes[0]');
        assert.equal(result.status,'ok',result.message);
        assert.deepEqual(result.result.rows.map(row=>row.map(cell=>cell.v)),[[1,'before'],[2,'second']]);
      });
      await runCase('Access update using SQLite rows rolls back', async()=>{
        try {
          await submit('UPDATE "LabAccess".Customers SET City=\'QA City\' WHERE CustomerID IN (SELECT id FROM "LabSQLite".smoke_items WHERE id=1)', 'review');
          await endReview('1');
          const result=await evaluate('curTab().outcomes[0]');
          assert.equal(result.status,'ok',result.message);
          assert.equal(await scalar('SELECT City FROM Customers WHERE CustomerID=1'),'QA City');
        } finally {
          if (await evaluate('S.tx.has(curTab().conn) || S.txUncertain.has(curTab().conn)')) await rollback();
        }
        assert.equal(await scalar('SELECT City FROM Customers WHERE CustomerID=1'),'東京都');
      });
      await runCase('Access insert from SQLite rows rolls back', async()=>{
        try {
          await submit('INSERT INTO "LabAccess".Customers (CustomerID, CustomerName, City) SELECT id+100, label, \'QA City\' FROM "LabSQLite".smoke_items WHERE id=1', 'review');
          await endReview('1');
          const result=await evaluate('curTab().outcomes[0]');
          assert.equal(result.status,'ok',result.message);
          assert.equal(await scalar('SELECT COUNT(*) FROM Customers WHERE CustomerID=101'),1);
        } finally {
          if (await evaluate('S.tx.has(curTab().conn) || S.txUncertain.has(curTab().conn)')) await rollback();
        }
        assert.equal(await scalar('SELECT COUNT(*) FROM Customers WHERE CustomerID=101'),0);
      });
      await runCase('Access delete using SQLite rows rolls back', async()=>{
        try {
          await submit('DELETE FROM "LabAccess".Customers WHERE CustomerID IN (SELECT id+2 FROM "LabSQLite".smoke_items WHERE id=1)', 'review');
          await endReview('1');
          const result=await evaluate('curTab().outcomes[0]');
          assert.equal(result.status,'ok',result.message);
          assert.equal(await scalar('SELECT COUNT(*) FROM Customers WHERE CustomerID=3'),0);
        } finally {
          if (await evaluate('S.tx.has(curTab().conn) || S.txUncertain.has(curTab().conn)')) await rollback();
        }
        assert.equal(await scalar('SELECT COUNT(*) FROM Customers WHERE CustomerID=3'),1);
      });
      await select('LabSQLite');
      for (const scenario of [
        {name:'update', sql:'UPDATE "LabSQLite".smoke_items SET label=\'QA changed\' WHERE id IN (SELECT CustomerID FROM "LabAccess".Customers WHERE CustomerID=1)', query:'SELECT label FROM smoke_items WHERE id=1', before:'before', after:'QA changed'},
        {name:'insert', sql:'INSERT INTO "LabSQLite".smoke_items (id,label) SELECT CustomerID+100, CustomerName FROM "LabAccess".Customers WHERE CustomerID=1', query:'SELECT COUNT(*) FROM smoke_items WHERE id=101', before:0, after:1},
        {name:'delete', sql:'DELETE FROM "LabSQLite".smoke_items WHERE id IN (SELECT CustomerID FROM "LabAccess".Customers WHERE CustomerID=1)', query:'SELECT COUNT(*) FROM smoke_items WHERE id=1', before:1, after:0},
      ]) {
        await runCase('SQLite '+scenario.name+' using Access rows rolls back', async()=>{
          assert.equal(await scalar(scenario.query),scenario.before);
          try {
            await submit(scenario.sql,'review');
            await endReview('1');
            const result=await evaluate('curTab().outcomes[0]');
            assert.equal(result.status,'ok',result.message);
            assert.equal(await evaluate('S.tx.has(curTab().conn)'),true);
            assert.equal(await scalar(scenario.query),scenario.after);
          } finally {
            if (await evaluate('S.tx.has(curTab().conn) || S.txUncertain.has(curTab().conn)')) await rollback();
          }
          assert.equal(await scalar(scenario.query),scenario.before);
        });
      }
      for (const scenario of [
        {target:'LabAccess', source:'LabSQLite', sql:'UPDATE "LabAccess".Customers SET City=\'QA committed\' WHERE CustomerID IN (SELECT id FROM "LabSQLite".smoke_items WHERE id=1)', query:'SELECT City FROM Customers WHERE CustomerID=1', expected:'QA committed', sourceQuery:'SELECT label FROM smoke_items WHERE id=1', sourceExpected:'before'},
        {target:'LabSQLite', source:'LabAccess', sql:'UPDATE "LabSQLite".smoke_items SET label=\'QA committed\' WHERE id IN (SELECT CustomerID FROM "LabAccess".Customers WHERE CustomerID=1)', query:'SELECT label FROM smoke_items WHERE id=1', expected:'QA committed', sourceQuery:'SELECT City FROM Customers WHERE CustomerID=1', sourceExpected:'QA committed'},
        {target:'LabAccess', source:'LabSQLite', sql:'INSERT INTO "LabAccess".Customers (CustomerID, CustomerName, City) SELECT id+100, label, \'QA City\' FROM "LabSQLite".smoke_items WHERE id=1', query:'SELECT COUNT(*) FROM Customers WHERE CustomerID=101', expected:1, sourceQuery:'SELECT label FROM smoke_items WHERE id=1', sourceExpected:'QA committed'},
        {target:'LabSQLite', source:'LabAccess', sql:'INSERT INTO "LabSQLite".smoke_items (id,label) SELECT CustomerID+100, CustomerName FROM "LabAccess".Customers WHERE CustomerID=1', query:'SELECT COUNT(*) FROM smoke_items WHERE id=101', expected:1, sourceQuery:'SELECT City FROM Customers WHERE CustomerID=1', sourceExpected:'QA committed'},
        {target:'LabAccess', source:'LabSQLite', sql:'DELETE FROM "LabAccess".Customers WHERE CustomerID IN (SELECT id+2 FROM "LabSQLite".smoke_items WHERE id=1)', query:'SELECT COUNT(*) FROM Customers WHERE CustomerID=3', expected:0, sourceQuery:'SELECT label FROM smoke_items WHERE id=1', sourceExpected:'QA committed'},
        {target:'LabSQLite', source:'LabAccess', sql:'DELETE FROM "LabSQLite".smoke_items WHERE id IN (SELECT CustomerID FROM "LabAccess".Customers WHERE CustomerID=2)', query:'SELECT COUNT(*) FROM smoke_items WHERE id=2', expected:0, sourceQuery:'SELECT City FROM Customers WHERE CustomerID=1', sourceExpected:'QA committed'},
      ]) {
        await runCase(scenario.target+' federated '+scenario.sql.split(' ')[0]+' commit is visible to a fresh connection',async()=>{
          await select(scenario.target);
          await submit(scenario.sql,'review'); await endReview('1');
          const result=await evaluate('curTab().outcomes[0]'); assert.equal(result.status,'ok',result.message);
          assert.equal(await evaluate('S.tx.has(curTab().conn)'),true);
          await until(()=>evaluate('!pendingResultKeyLookups.get(curTab().conn)?.size && !pendingBackgroundMetadata.get(curTab().conn)?.size'),'Metadata did not finish',15);
          await evaluate('$("#btnCommit").click(); true');
          await until(()=>evaluate('!runningTransactions.has(curTab().conn) && !S.tx.has(curTab().conn)'),'Commit did not finish',30);
          assert.equal(await evaluate('S.txUncertain.has(curTab().conn)'),false);
          const baseName=process.env.VEQSQL_ACCESS_NATIVE === '1' && scenario.target==='LabAccess' ? 'LabAccessNative' : scenario.target;
          await evaluate(`(async()=>{const base=S.conns.find(c=>c.name===${JSON.stringify(baseName)}); const config={...base,id:crypto.randomUUID(),name:${JSON.stringify('QA Fresh '+scenario.target+' '+scenario.sql.split(' ')[0])}}; await invoke('save_connection',{config,password:null}); await invoke('connect',{id:config.id}); S.conns.push(config); S.open.add(config.id); newTab(undefined,'',config.id);})()`);
          assert.equal(await scalar(scenario.query),scenario.expected);
          await select(scenario.source);
          assert.equal(await scalar(scenario.sourceQuery),scenario.sourceExpected);
        });
      }
      return;
    }
    if(process.env.VEQSQL_ACCESS_DML==='1') await runCase('Access update is visible in its transaction and rolls back',async()=>{
      await select('LabAccess');
      await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change"))');
      const before=Number(await scalar('SELECT amount_cents FROM vqs_order WHERE order_id=1'));
      assert.ok(Number.isFinite(before));
      await submit('UPDATE vqs_order SET amount_cents=amount_cents+1 WHERE order_id=1','review');
      await endReview('1');
      const outcome=await evaluate('curTab().outcomes[0]'); assert.equal(outcome.status,'ok',outcome.message);
      assert.equal(await evaluate('S.tx.has(curTab().conn)'),true,'Access update must remain uncommitted');
      assert.equal(Number(await scalar('SELECT amount_cents FROM vqs_order WHERE order_id=1')),before+1);
      await rollback();
      assert.equal(Number(await scalar('SELECT amount_cents FROM vqs_order WHERE order_id=1')),before);
    });
    if(process.env.VEQSQL_ACCESS_DML==='1') await runCase('Access insert and delete are rolled back',async()=>{
      await select('LabAccess');
      const before=Number(await scalar('SELECT COUNT(*) FROM vqs_order'));
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_order WHERE order_id=9000001')),0);
      await submit("INSERT INTO vqs_order(order_id,customer_id,product_id,state_code,qty,amount_cents) VALUES(9000001,1,1,'OPEN',1,123)");
      let outcome=await evaluate('curTab().outcomes[0]'); assert.equal(outcome.status,'ok',outcome.message);
      await submit('DELETE FROM vqs_order WHERE order_id=2','review');
      await endReview('1'); outcome=await evaluate('curTab().outcomes[0]'); assert.equal(outcome.status,'ok',outcome.message);
      assert.equal(await evaluate('S.tx.has(curTab().conn)'),true);
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_order WHERE order_id=9000001')),1);
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_order WHERE order_id=2')),0);
      await rollback();
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_order')),before);
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_order WHERE order_id=9000001')),0);
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_order WHERE order_id=2')),1);
    });
    await runCase('Access binds unchanged Arabic text after changing UI language',async()=>{
      await select('LabAccess');
      const statement='SELECT TOP 1 :qa_value AS sample FROM vqs_order',value='مرحبا <raw> \' &';
      await evaluate(`(()=>{$('#languageSelect').value='ar';$('#languageSelect').dispatchEvent(new Event('change'));curTab().params={};curTab().autoParams=false;globalThis.qaPrior=curTab().outcomes;editor.value=${JSON.stringify(statement)};saveEditor();$('#btnRun').click();return true;})()`);
      await until(()=>evaluate('$("#paramDlg").open'),'Parameter dialog did not open');
      const state=await evaluate(`(()=>{const input=$('#paramRows input');input.value=${JSON.stringify(value)};for(const language of ['en','ar']){$('#languageSelect').value=language;$('#languageSelect').dispatchEvent(new Event('change'));}return {value:input.value,sql:editor.value};})()`);
      assert.equal(state.value,value);assert.equal(state.sql,statement);
      await evaluate('$("#paramForm").requestSubmit(); true');await settled();
      const result=await evaluate('curTab().outcomes[0]');assert.equal(result.status,'ok',result.message);assert.equal(result.result.rows[0][0].v,value);
    });
    await runCase('Access error follows selected language', async () => {
      await select('LabAccess');
      await submit('SELECT * FROM [VeqSQL_missing_test_table];');
      const result = await evaluate('({status:curTab().outcomes[0].status,message:curTab().outcomes[0].message})');
      assert.equal(result.status, 'err');
      assert.ok(result.message);
      const prefix='SQLエラー: SQLの実行に失敗しました: ';
      const detail=result.message.startsWith(prefix) ? result.message.slice(prefix.length) : result.message;
      await writeFile(join(reportDir,'access-error-message.json'),JSON.stringify(result,null,2));
      for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        const view = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
          '; $("#languageSelect").dispatchEvent(new Event("change"));' +
          '({raw:curTab().outcomes[0].message,display:$("#gridWrap .banner.err").textContent,' +
          'expected:SafeSqlI18n.translateText(curTab().outcomes[0].message)})');
        assert.equal(view.raw,result.message,language);
        assert.ok(view.display.includes(view.expected),language + ': ' + view.display);
        if (result.message.startsWith(prefix) || view.expected===result.message) assert.ok(view.display.includes(detail),language + ': ' + view.display);
      }
      const state=await evaluate('({uncertain:S.txUncertain.has(curTab().conn),badge:$("#txBadge .lbl").textContent,expected:SafeSqlI18n.translate("transaction_unknown")})');
      assert.equal(state.uncertain,true,'Access worker error must mark connection state uncertain');
      assert.equal(state.badge,state.expected,'Unknown connection state must be displayed');
      const blocked=await evaluate('(async()=>{const prior=curTab().outcomes; await run("all"); return {same:curTab().outcomes===prior,status:$("#stMsg").textContent,expected:SafeSqlI18n.translateText("接続状態が不明です。SQLの結果を確認し、ロールバックまたは手動で切断してください")};})()');
      assert.equal(blocked.same,true,'SQL must not run when the Access connection state is unknown');
      assert.equal(blocked.status,blocked.expected,'Unknown-state guidance must follow the selected language');
    });
    return;
  }
  if (mode === 'i18n-smoke') {
    const languages = ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
    const sql = "SELECT '日本語 <raw>' AS sample;";
    await evaluate('newTab(undefined,' + JSON.stringify(sql) + ',S.conns.find(c=>c.name==="LabSQLite").id); true');
    await submit(sql);
    for (const language of languages) {
      await runCase('Language switching and SQL preservation: ' + language, async () => {
        const state = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
          '; $("#languageSelect").dispatchEvent(new Event("change"));' +
          '({lang:document.documentElement.lang,dir:document.documentElement.dir,' +
          'editorDir:getComputedStyle(editor).direction,sql:editor.value,' +
          'value:curTab().outcomes[0].result.rows[0][0].v,' +
          'preview:document.querySelector(".grid .cell-preview")?.textContent,' +
          'previewDir:getComputedStyle(document.querySelector(".grid .cell-preview")).direction,' +
          'excelAria:$("#btnExcel").getAttribute("aria-label"),excelExpected:SafeSqlI18n.translate("excel_scope_title"),' +
          'menuAria:document.querySelector("nav.menu-bar").getAttribute("aria-label"),menuExpected:SafeSqlI18n.translate("main_menu"),' +
          'settings:document.querySelector("[data-i18n=settings]").textContent,' +
          'expected:SafeSqlI18n.translate("settings"),options:[...$("#languageSelect").options].map(x=>x.value)})');
        assert.equal(state.lang, language);
        assert.equal(state.dir, language === 'ar' ? 'rtl' : 'ltr');
        assert.equal(state.editorDir, 'ltr');
        assert.equal(state.sql, sql);
        assert.equal(state.value, '日本語 <raw>');
        assert.equal(state.preview, '日本語 <raw>');
        assert.equal(state.previewDir, 'ltr');
        assert.equal(state.excelAria, state.excelExpected);
        assert.equal(state.menuAria, state.menuExpected);
        assert.equal(state.settings, state.expected);
        assert.ok(languages.every(item => state.options.includes(item)));
        const errorDisplay = await evaluate(`(() => {
          setMsg('結合する接続が未接続です', true);
          const known = $('#stMsg').textContent;
          setMsg('vendor: 未知のDB診断 <raw>', true);
          const unknown = $('#stMsg').textContent;
          const drivers = 'Driver {raw}, 日本語 <driver>';
          const odbc = '接続エラー: ODBCに接続できません。接続先と認証情報を確認してください。VeqSQLは64bit版のため、対応する64bit ODBCドライバーが必要です。利用可能なドライバー: ' + drivers;
          setMsg(odbc, true);
          const odbcDisplay = $('#stMsg').textContent;
          const detail = 'vendor: 日本語 <raw> {path}';
          setMsg('終了できません: ' + detail, true, true);
          const appFailure = $('#stMsg').textContent;
          const fileError={code:'unmappable',message:'1行8列の文字を指定の文字コードで保存できません'};
          setMsg(fileErrorMessage(fileError), true);
          const fileFailure = $('#stMsg').textContent;
          setMsg('準備完了');
          return {known, expected: SafeSqlI18n.translate('legacy_800000000008'), unknown, drivers, odbcDisplay, odbcExpected:SafeSqlI18n.translateText(odbc), detail, appFailure, appFailureExpected:SafeSqlI18n.translate('status_exit_failed',{detail}),fileFailure,fileExpected:SafeSqlI18n.translate('file_unmappable_position',{line:'1',column:'8'})};
        })()`);
        assert.equal(errorDisplay.known, errorDisplay.expected);
        assert.equal(errorDisplay.unknown, 'vendor: 未知のDB診断 <raw>');
        assert.equal(errorDisplay.odbcDisplay, errorDisplay.odbcExpected);
        assert.ok(errorDisplay.odbcDisplay.includes(errorDisplay.drivers));
        assert.equal(errorDisplay.appFailure, errorDisplay.appFailureExpected);
        assert.ok(errorDisplay.appFailure.includes(errorDisplay.detail));
        assert.equal(errorDisplay.fileFailure,errorDisplay.fileExpected);
        if (language !== 'ja') {
          await until(() => evaluate('$("#macroQuerySidebarStatus").textContent===SafeSqlI18n.translate("macro_query_empty") && $("#macroFileSidebarStatus").textContent===SafeSqlI18n.translate("macro_file_empty") && $("#macroTaskStatus").textContent.includes(SafeSqlI18n.translate("macro_task_empty"))'), 'Macro sidebar translations did not refresh');
          const visibleJapanese = await evaluate(`(() => {
            const nodes = [], walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
            while (walker.nextNode()) {
              const node = walker.currentNode, parent = node.parentElement;
              if (!parent || !/${language === 'en' ? '[\\u3040-\\u30ff\\u4e00-\\u9fff]' : '[\\u3040-\\u30ff]'}/.test(node.data)) continue;
              if (parent.closest('.grid, #hl, textarea, select, script, style, [contenteditable]')) continue;
              if (!parent.getClientRects().length || getComputedStyle(parent).visibility === 'hidden') continue;
              nodes.push({tag: parent.tagName, id: parent.id, text: node.data.trim()});
            }
            return nodes;
          })()`);
          await writeFile(join(reportDir,'i18n-'+language+'-visible-japanese.json'), JSON.stringify(visibleJapanese,null,2));
          assert.deepEqual(visibleJapanese, [], language + ': visible untranslated Japanese');
        }
        const shot = await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'i18n-' + language + '.png'), Buffer.from(shot.data,'base64'));
        const dialog = await evaluate('$("#btnSettings").click(); ({open:$("#settingsDlg").open,title:$("#settingsTitle").textContent})');
        assert.equal(dialog.open, true);
        assert.equal(dialog.title, state.expected);
        if (language !== 'ja') {
          const visibleJapanese = await evaluate(`(() => {
            const nodes = [], walker = document.createTreeWalker(document.querySelector('#settingsDlg'), NodeFilter.SHOW_TEXT);
            while (walker.nextNode()) {
              const node = walker.currentNode, parent = node.parentElement;
              if (!parent || !/${language === 'en' ? '[\\u3040-\\u30ff\\u4e00-\\u9fff]' : '[\\u3040-\\u30ff]'}/.test(node.data)) continue;
              if (parent.closest('select, textarea, script, style, [contenteditable]')) continue;
              if (!parent.getClientRects().length || getComputedStyle(parent).visibility === 'hidden') continue;
              nodes.push({tag:parent.tagName,id:parent.id,text:node.data.trim()});
            }
            return nodes;
          })()`);
          await writeFile(join(reportDir,'i18n-'+language+'-settings-japanese.json'), JSON.stringify(visibleJapanese,null,2));
          assert.deepEqual(visibleJapanese, [], language + ': settings untranslated Japanese');
        }
        const settingsShot = await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'i18n-settings-' + language + '.png'), Buffer.from(settingsShot.data,'base64'));
        await evaluate('$("#settingsDlg").close(); true');
      });
    }
    await runCase('Result data remains inert and unchanged in every language', async () => {
      const payload=`<img src=x onerror="window.qaInjected=1">' 日本語 {raw}`;
      const literal=payload.replaceAll("'", "''");
      const dataSql=`SELECT '${literal}' AS sample;`;
      await evaluate('window.qaInjected=0; true');
      await submit(dataSql);
      for (const language of languages) {
        const state=await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); '+
          '({raw:curTab().outcomes[0].result.rows[0][0].v,preview:document.querySelector(".grid .cell-preview")?.textContent,'+
          'nodes:document.querySelectorAll(".grid img").length,injected:window.qaInjected,sql:editor.value})');
        assert.equal(state.raw,payload,language);
        assert.equal(state.preview,payload,language);
        assert.equal(state.nodes,0,language);
        assert.equal(state.injected,0,language);
        assert.equal(state.sql,dataSql,language);
      }
    });
    await runCase('Result duration uses the selected locale', async () => {
      await evaluate('globalThis.qaOriginalDuration=curTab().outcomes[0].result.elapsed_ms; curTab().outcomes[0].result.elapsed_ms=1234; true');
      try {
        for (const language of languages) {
          const view = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
            '; $("#languageSelect").dispatchEvent(new Event("change"));' +
            '({actual:$("#resElapsed").textContent,expected:SafeSqlI18n.translate("elapsed_time")+": "+(1234).toLocaleString(' + JSON.stringify(language) + ')+" ms"})');
          assert.equal(view.actual, view.expected, language);
        }
      } finally {
        await evaluate('curTab().outcomes[0].result.elapsed_ms=globalThis.qaOriginalDuration; renderResults(); true');
      }
    });
    await runCase('Saved result time uses the selected locale', async () => {
      const savedSql = "-- تعليق\nSELECT '日本語 <raw>' AS sample;";
      await submit(savedSql);
      await evaluate('VeqSqlOpenSavedResult(curTab(),0); true');
      await until(() => evaluate('$("#saveResultDlg").open'), 'Save-result dialog did not open');
      await evaluate('$("#saveResultName").value="qa_i18n_time"; $("#saveResultForm").requestSubmit(); true');
      await until(() => evaluate('!$("#saveResultDlg").open'), 'Save-result dialog did not close');
      const stored = await evaluate('invoke("saved_result_info",{name:"qa_i18n_time"})');
      assert.ok(stored?.saved_at);
      assert.ok(stored.sql.startsWith('-- تعليق\nSELECT '));
      for (const language of languages) {
        const view = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
          '; $("#languageSelect").dispatchEvent(new Event("change"));' +
          'showSavedResultInfo(["table:qa_i18n_time"]).then(()=>({open:$("#cellTextDlg").open, sql:$("#cellTextValue").textContent,sqlDir:getComputedStyle($("#cellTextValue")).direction, notice:$("#cellTextNotice").textContent,' +
          'expected:SafeSqlI18n.translate("saved_result_saved_time",{date:new Date(' + JSON.stringify(stored.saved_at) + ').toLocaleString(' + JSON.stringify(language) + ')})}))');
        assert.equal(view.open, true, language);
        assert.equal(view.sql, stored.sql, language);
        assert.equal(view.sqlDir, 'ltr', language);
        assert.ok(view.notice.startsWith(view.expected), language + ': ' + view.notice);
        await evaluate('$("#cellTextDlg").close(); true');
      }
    });
    await runCase('Reserved connection name error follows all languages', async()=>{
      const before=await evaluate('invoke("list_connections").then(rows=>rows.length)');
      for(const language of languages) {
        const view=await evaluate(`(async()=>{
          $("#languageSelect").value=${JSON.stringify(language)}; $("#languageSelect").dispatchEvent(new Event("change"));
          const base=S.conns.find(c=>c.name==='LabSQLite');
          await guard(()=>invoke('save_connection',{config:{...base,id:crypto.randomUUID(),name:'VEQSQL'},password:null}));
          return {actual:$("#stMsg").textContent,expected:SafeSqlI18n.translate('saved_result_reserved')};
        })()`);
        assert.equal(view.actual,view.expected,language);
      }
      assert.equal(await evaluate('invoke("list_connections").then(rows=>rows.length)'),before,'Rejected name must not save a connection');
    });
    await runCase('Duplicate saved result error follows all languages', async()=>{
      for(const language of languages) {
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); VeqSqlOpenSavedResult(curTab(),0); true');
        await until(()=>evaluate('$("#saveResultDlg").open'),'Save result dialog did not open: '+language);
        const expected=await evaluate('SafeSqlI18n.translate("known_error_sql",{detail:SafeSqlI18n.translate("saved_result_existing_name")})');
        await evaluate('$("#saveResultName").value="qa_i18n_time"; $("#saveResultForm").requestSubmit(); true');
        await until(()=>evaluate('$("#saveResultError").textContent==='+JSON.stringify(expected)),'Duplicate result error was not translated: '+language);
        assert.equal(await evaluate('$("#saveResultDlg").open'),true,language);
        await evaluate('$("#saveResultCancel").click(); true');
      }
    });
    await runCase('Arabic SQL history keeps SQL left to right', async () => {
      await evaluate('$("#languageSelect").value="ar"; $("#languageSelect").dispatchEvent(new Event("change")); $("#btnSqlHistory").click(); true');
      await until(() => evaluate('$("#sqlHistoryDlg").open && $("#sqlHistorySql").textContent.includes("تعليق")'), 'SQL history did not load');
      const view = await evaluate('({sql:$("#sqlHistorySql").textContent,sqlDir:getComputedStyle($("#sqlHistorySql")).direction,' +
        'summary:$(".sql-history-summary").textContent,summaryDir:getComputedStyle($(".sql-history-summary")).direction})');
      assert.ok(view.sql.startsWith('-- تعليق\nSELECT '));
      assert.equal(view.sqlDir, 'ltr');
      assert.ok(view.summary.includes('تعليق'));
      assert.equal(view.summaryDir, 'ltr');
      await evaluate('$("#sqlHistoryDlg").close(); true');
    });
    await runCase('Connection dialog labels follow each selected language', async () => {
      for (const language of languages) {
        const dialog = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
          '; $("#languageSelect").dispatchEvent(new Event("change")); $("#btnNewConn").click();' +
          `(() => {
            const dialog = $('#connDlg');
            const labels = [...dialog.querySelectorAll('[data-i18n]')]
              .filter(el => el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden')
              .map(el => ({key:el.dataset.i18n, actual:el.textContent, expected:SafeSqlI18n.translate(el.dataset.i18n)}));
            const technical = ['host','port','database_file','access_file','oracle_host','oracle_port','oracle_tns_file','odbc_conn_str','ssl_root_cert']
              .map(name => ({name, direction:getComputedStyle(dialog.querySelector('[name="'+name+'"]')).direction}));
            const password=dialog.querySelector('[name="password"]');
            const passwordHint=dialog.querySelector('#passwordSavedHint');
            return {open:dialog.open, direction:getComputedStyle(dialog).direction, labels, technical,passwordTitle:password.title,passwordPlaceholder:password.placeholder,passwordHint:passwordHint.textContent,passwordHintVisible:!!passwordHint.getClientRects().length,passwordDescribedBy:password.getAttribute('aria-describedby')};
          })()`);
        assert.equal(dialog.open, true);
        assert.equal(dialog.direction, language === 'ar' ? 'rtl' : 'ltr');
        assert.ok(dialog.labels.length > 5);
        for (const label of dialog.labels) assert.equal(label.actual, label.expected, language + ': ' + label.key);
        for (const field of dialog.technical) assert.equal(field.direction, 'ltr', language + ': ' + field.name);
        assert.equal(dialog.passwordTitle,dialog.passwordPlaceholder,language+': password hint must remain accessible when clipped');
        assert.equal(dialog.passwordHint,dialog.passwordPlaceholder,language+': visible password hint');
        assert.equal(dialog.passwordHintVisible,true,language+': password hint must be visible');
        assert.ok(dialog.passwordDescribedBy.split(/\s+/).includes('passwordSavedHint'),language+': password hint must be announced');
        const shot = await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'i18n-connection-' + language + '.png'), Buffer.from(shot.data,'base64'));
        const switching=await evaluate(`(()=>{
          form.kind.value='sqlite';form.kind.dispatchEvent(new Event('change'));
          const sqliteVisible=!!$('#passwordSavedHint').getClientRects().length || !!$('#passwordHelp').getClientRects().length;
          form.kind.value='postgres';form.kind.dispatchEvent(new Event('change'));
          return {sqliteVisible,postgresVisible:!!$('#passwordSavedHint').getClientRects().length && !!$('#passwordHelp').getClientRects().length};
        })()`);
        assert.equal(switching.sqliteVisible,false,language+': SQLite has no password field');
        assert.equal(switching.postgresVisible,true,language+': password guidance should return');
        await evaluate('$("#connDlg").close(); true');
      }
    });
    await runCase('Invalid Access file is explained in all languages', async () => {
      const before=await evaluate('invoke("list_connections").then(rows=>rows.length)');
      for(const language of languages) {
        await evaluate(`$("#languageSelect").value=${JSON.stringify(language)}; $("#languageSelect").dispatchEvent(new Event('change')); $("#btnNewConn").click();
          form.name.value='QA invalid'; form.kind.value='access'; form.kind.dispatchEvent(new Event('change'));
          form.access_file.value='not-an-access-file.txt'; $("#connTest").click(); true`);
        const expected=await evaluate('SafeSqlI18n.translateText("Accessの .accdb または .mdb ファイルを指定してください")');
        await until(()=>evaluate('$("#connTestResult").textContent==='+JSON.stringify(expected)),'Access validation did not appear: '+language);
        assert.equal(await evaluate('$("#connDlg").open'),true,language);
        await evaluate('$("#connDlg").close(); true');
      }
      assert.equal(await evaluate('invoke("list_connections").then(rows=>rows.length)'),before,'Validation must not save a connection');
    });
    await runCase('Invalid Oracle connection is explained in all languages', async () => {
      const before=await evaluate('invoke("list_connections").then(rows=>rows.length)');
      for(const language of languages) {
        await evaluate(`$("#languageSelect").value=${JSON.stringify(language)}; $("#languageSelect").dispatchEvent(new Event('change')); $("#btnNewConn").click();
          form.name.value='QA invalid'; form.kind.value='oracle'; form.kind.dispatchEvent(new Event('change'));
          form.connection_backend.value='direct'; form.connection_backend.dispatchEvent(new Event('change'));
          form.oracle_host.value='invalid#host'; form.oracle_port.value='1521'; form.oracle_service.value='FREEPDB1'; $("#connTest").click(); true`);
        const expected=await evaluate('SafeSqlI18n.translateText("Oracleのホスト、ポート、サービス名を確認してください")');
        await until(()=>evaluate('$("#connTestResult").textContent==='+JSON.stringify(expected)),'Oracle validation did not appear: '+language);
        assert.equal(await evaluate('$("#connDlg").open'),true,language);
        await evaluate('$("#connDlg").close(); true');
      }
      assert.equal(await evaluate('invoke("list_connections").then(rows=>rows.length)'),before,'Validation must not save a connection');
    });
    await runCase('Business calendar labels and weekdays follow all languages', async () => {
      await evaluate('invoke("save_business_manual",{date:"2031-02-03",business:false,owner:null})');
      try { for (const language of languages) {
        await evaluate('$("#languageSelect").value=' + JSON.stringify(language) + '; $("#languageSelect").dispatchEvent(new Event("change")); $("#btnSettings").click(); $("#businessCalendarOpen").click(); true');
        await until(() => evaluate('$("#businessCalendarDlg").open'), 'Business calendar did not open');
        const view = await evaluate('({title:$("#businessCalendarTitle").textContent,expected:SafeSqlI18n.translate("business_calendar_title"),' +
          'days:[...$("#businessWeekdays").querySelectorAll("label")].map(x=>x.textContent), expectedDays:VeqSqlLocaleFormat.weekdays(document.documentElement.lang)})');
        assert.equal(view.title,view.expected,language);
        assert.deepEqual(view.days,view.expectedDays,language);
        assert.equal(view.days.length,7,language);
        const manual=await evaluate('({value:$("#businessManualList bdi")?.textContent,direction:getComputedStyle($("#businessManualList bdi")).direction})');
        assert.equal(manual.value,'2031-02-03',language);
        assert.equal(manual.direction,'ltr',language);
        if (language === 'ar') {
          const fonts=await evaluate('({select:getComputedStyle($("#businessCountry")).fontFamily,body:getComputedStyle(document.body).fontFamily,editor:getComputedStyle($("#editor")).fontFamily})');
          assert.equal(fonts.select,fonts.body,'Arabic select should use the UI font');
          assert.notEqual(fonts.editor,fonts.body,'SQL editor should keep its monospace font');
        }
        const shot = await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'i18n-calendar-' + language + '.png'), Buffer.from(shot.data,'base64'));
        await evaluate('$("#businessCalendarDlg").close(); $("#settingsDlg").close(); true');
      } } finally { await evaluate('invoke("remove_business_manual",{date:"2031-02-03"})'); }
    });
    await runCase('Federated update confirmation title follows all languages', async () => {
      const sql = `UPDATE "LabSQLite".smoke_items SET label='changed' WHERE id=1;`;
      for (const language of languages) {
        await evaluate('$("#languageSelect").value=' + JSON.stringify(language) + '; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await submit(sql, 'review');
        const title = await evaluate('({actual:$("#federatedConfirmTitle").textContent, expected:SafeSqlI18n.translate("update_review"), previewDir:getComputedStyle([...document.querySelectorAll("#federatedBefore td")].find(cell=>cell.textContent==="before")).direction})');
        assert.equal(title.actual, title.expected, language);
        assert.equal(title.previewDir, 'ltr', language);
        const shot = await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'i18n-update-review-' + language + '.png'), Buffer.from(shot.data,'base64'));
        await evaluate('$("#federatedConfirmCancel").click(); true');
        await until(() => evaluate('!$("#federatedConfirmDlg").open && !runActivity.has(curTab())'), 'Cancelled review did not finish');
      }
      assert.equal(await scalar('SELECT label FROM smoke_items WHERE id=1;'), 'before');
    });
    for (const [caseName,sql,rawError] of [
      ['UPDATE without WHERE',`UPDATE "LabSQLite".smoke_items SET label='must_not_write';`,'SQLエラー: 複数DBのUPDATEにはWHERE条件が必要です'],
      ['DELETE without WHERE',`DELETE FROM "LabSQLite".smoke_items;`,'SQLエラー: 複数DBのDELETEにはWHERE条件が必要です'],
      ['UPDATE without primary key',`UPDATE "LabSQLite".smoke_without_primary SET label='must_not_write' WHERE id=1;`,'この種類のDBは未対応、またはビルドで無効です: UPDATE/DELETEには取得可能な主キーが必要です。主キーのない表には反映しません'],
      ['UPDATE of primary key',`UPDATE "LabSQLite".smoke_items SET id=id+100 WHERE id=1;`,'この種類のDBは未対応、またはビルドで無効です: 複数DBのUPDATEで主キー自体は変更できません'],
    ]) await runCase('Federated '+caseName+' is rejected in all languages', async () => {
      for (const language of languages) {
        await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
          '; $("#languageSelect").dispatchEvent(new Event("change")); setMsg(""); editor.value=' + JSON.stringify(sql) +
          '; saveEditor(); $("#btnRun").click(); true');
        const expected=await evaluate('SafeSqlI18n.translateText(' + JSON.stringify(rawError) + ')');
        try {
          await until(() => evaluate('!runActivity.has(curTab()) && ($("#stMsg").textContent === ' + JSON.stringify(expected) +
            ' || $("#gridWrap .banner.err")?.textContent.includes(' + JSON.stringify(expected) + '))'),
            'Missing or untranslated ' + caseName + ' rejection: ' + language, 12);
        } catch (error) {
          const observed=await evaluate('({message:$("#stMsg").textContent,result:$("#gridWrap .banner.err")?.textContent,dialog:$("#federatedConfirmDlg").open,active:runActivity.has(curTab())})');
          throw new Error(error.message + ': ' + JSON.stringify(observed));
        }
        assert.equal(await evaluate('$("#federatedConfirmDlg").open'),false,language);
      }
      assert.equal(await scalar('SELECT label FROM smoke_items WHERE id=1;'),'before');
      assert.equal(await scalar('SELECT label FROM smoke_items WHERE id=2;'),'second');
      assert.equal(await scalar('SELECT label FROM smoke_without_primary WHERE id=1;'),'untouched');
    });
    await runCase('Federated update with existing transaction is rejected in all languages', async () => {
      await submit('BEGIN;');
      assert.equal(await evaluate('S.tx.has(curTab().conn)'),true,'Transaction did not start');
      try {
        const sql=`UPDATE "LabSQLite".smoke_items SET label='must_not_write' WHERE id=1;`;
        const rawError='トランザクションエラー: 更新先の既存トランザクションを先に完了してください';
        for (const language of languages) {
          await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
            '; $("#languageSelect").dispatchEvent(new Event("change")); setMsg(""); editor.value=' + JSON.stringify(sql) +
            '; saveEditor(); $("#btnRun").click(); true');
          const txLabel = await evaluate('({actual:$("#stTx").textContent,expected:"● "+SafeSqlI18n.translate("transaction")})');
          assert.equal(txLabel.actual,txLabel.expected,language + ': transaction label');
          const expected=await evaluate('SafeSqlI18n.translateText(' + JSON.stringify(rawError) + ')');
          try {
            await until(() => evaluate('!runActivity.has(curTab()) && ($("#stMsg").textContent === ' + JSON.stringify(expected) +
              ' || $("#gridWrap .banner.err")?.textContent.includes(' + JSON.stringify(expected) + '))'),
              'Missing or untranslated transaction rejection: ' + language, 12);
          } catch (error) {
            const observed=await evaluate('({message:$("#stMsg").textContent,result:$("#gridWrap .banner.err")?.textContent,dialog:$("#federatedConfirmDlg").open})');
            throw new Error(error.message + ': ' + JSON.stringify(observed));
          }
          assert.equal(await evaluate('$("#federatedConfirmDlg").open'),false,language);
        }
      } finally { await rollback(); }
      assert.equal(await scalar('SELECT label FROM smoke_items WHERE id=1;'),'before');
    });
    await runCase('SQLite diagnostics remain unchanged across languages', async () => {
      const sql = 'SELECT * FROM "未存在_table_<raw>";';
      await submit(sql);
      const result = await evaluate('({status:curTab().outcomes[0].status,message:curTab().outcomes[0].message})');
      assert.equal(result.status, 'err');
      assert.ok(result.message.includes('未存在_table_<raw>'), result.message);
      assert.ok(result.message.startsWith('SQLエラー: SQLの実行に失敗しました: '), result.message);
      for (const language of languages) {
        const display = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
          '; $("#languageSelect").dispatchEvent(new Event("change"));' +
          '({raw:curTab().outcomes[0].message, text:$("#gridWrap .banner.err").textContent})');
        assert.equal(display.raw, result.message);
        const expected = await evaluate('SafeSqlI18n.translateText(curTab().outcomes[0].message)');
        assert.ok(display.text.includes(expected), language + ': ' + display.text);
        assert.ok(display.text.includes('未存在_table_<raw>'), language + ': ' + display.text);
        if (language === 'ar') {
          const fonts=await evaluate('({banner:getComputedStyle($("#gridWrap .banner.err")).fontFamily,body:getComputedStyle(document.body).fontFamily,editor:getComputedStyle($("#editor")).fontFamily})');
          assert.equal(fonts.banner,fonts.body,'Arabic error message should use the UI font');
          assert.notEqual(fonts.editor,fonts.body,'SQL editor should keep its monospace font');
          const detail=await evaluate('({text:$("#gridWrap .banner.err bdi")?.textContent,dir:getComputedStyle($("#gridWrap .banner.err bdi")).direction,images:$("#gridWrap .banner.err").querySelectorAll("img").length})');
          assert.equal(detail.text,result.message.slice('SQLエラー: SQLの実行に失敗しました: '.length),'DB diagnostic must remain unchanged');
          assert.equal(detail.dir,'ltr','English DB diagnostic should render left to right');
          assert.equal(detail.images,0,'DB diagnostics must not become HTML');
          const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
          await writeFile(join(reportDir,'i18n-error-ar.png'),Buffer.from(shot.data,'base64'));
        }
      }
      await evaluate('$("#languageSelect").value="ar"; $("#languageSelect").dispatchEvent(new Event("change")); globalThis.qaOriginalDiagnostic=curTab().outcomes[0].message; true');
      try {
        for (const prefix of ['SQLエラー: SQL Serverの操作に失敗しました: ', 'SQLエラー: 数値の読み取りに失敗しました: ', 'SQLエラー: バイナリの読み取りに失敗しました: ', 'SQLエラー: 値の読み取りに失敗しました: ', 'SQLエラー: 保存した結果のSQLite操作に失敗しました: ']) {
          const raw='vendor diagnostic <raw> (123)';
          const detail=await evaluate('curTab().outcomes[0].message='+JSON.stringify(prefix+raw)+'; renderResults(); ({text:$("#gridWrap .banner.err bdi")?.textContent,dir:getComputedStyle($("#gridWrap .banner.err bdi")).direction})');
          assert.equal(detail.text,raw,prefix);
          assert.equal(detail.dir,'ltr',prefix);
        }
      } finally { await evaluate('curTab().outcomes[0].message=qaOriginalDiagnostic; renderResults(); true'); }
    });
    await runCase('Long SQLite values stay data and their warning follows all languages', async () => {
      await submit("SELECT printf('%0100001d', 0) AS long_value;");
      const result = await evaluate('curTab().outcomes[0].result');
      assert.equal(result.truncated, true);
      assert.equal(result.rows[0][0].v.length, 100000);
      assert.ok(/^0+$/.test(result.rows[0][0].v));
      for (const language of languages) {
        const view = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
          '; $("#languageSelect").dispatchEvent(new Event("change"));' +
          '({raw:curTab().outcomes[0].result.rows[0][0].v, text:$("#gridWrap").textContent, expected:SafeSqlI18n.translate("legacy_6b53e8c32a8d")})');
        assert.equal(view.raw, result.rows[0][0].v, language);
        assert.ok(view.text.includes(view.expected), language + ': warning missing');
      }
    });
    await runCase('SQLite execution plan follows all languages and retains its raw plan', async () => {
      await submit('EXPLAIN QUERY PLAN SELECT 1;');
      const plan = await evaluate('({status:curTab().outcomes[0].status, rows:curTab().outcomes[0].result?.rows})');
      assert.equal(plan.status, 'ok');
      for (const language of languages) {
        const view = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
          '; $("#languageSelect").dispatchEvent(new Event("change"));' +
          '({flow:$(".plan-flow h4")?.textContent,expected:SafeSqlI18n.translate("legacy_80000000001e"),' +
          'raw:$(".plan-original pre")?.textContent,rawDir:getComputedStyle($(".plan-original pre")).direction,operation:$(".plan-tree-row strong")?.textContent,operationDir:getComputedStyle($(".plan-tree-row strong")).direction,rows:curTab().outcomes[0].result.rows})');
        assert.equal(view.flow, view.expected, language);
        assert.deepEqual(view.rows, plan.rows, language);
        assert.ok(view.raw && view.raw.includes('SCAN CONSTANT ROW'), language + ': ' + view.raw);
        assert.equal(view.rawDir, 'ltr', language);
        assert.equal(view.operation, 'SCAN CONSTANT ROW', language);
        assert.equal(view.operationDir, 'ltr', language);
        const shot = await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'i18n-plan-' + language + '.png'), Buffer.from(shot.data,'base64'));
      }
    });
    await runCase('English dialogs have no untranslated Japanese labels', async () => {
      await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change")); true');
      const dialogs = [
        ['#btnNewConn','#connDlg'],
        ['#btnSqlHistory','#sqlHistoryDlg'],
        ['#btnAbout','#aboutDlg'],
        ['#btnDdlHelp','#ddlHelpDlg'],
        ['#btnLicenses','#licensesDlg'],
      ];
      const found = {};
      for (const [button, selector] of dialogs) {
        await evaluate(`document.querySelector(${JSON.stringify(button)}).click(); true`);
        await until(() => evaluate(`document.querySelector(${JSON.stringify(selector)}).open`), `Dialog did not open: ${selector}`);
        await delay(300);
        found[selector] = await evaluate(`(() => {
          const nodes = [], walker = document.createTreeWalker(document.querySelector(${JSON.stringify(selector)}), NodeFilter.SHOW_TEXT);
          while (walker.nextNode()) {
            const node = walker.currentNode, parent = node.parentElement;
            if (!parent || !/[\\u3040-\\u30ff\\u4e00-\\u9fff]/.test(node.data)) continue;
            if (parent.closest('select, textarea, pre, code, script, style, .sql-history-summary, .sql-history-meta, [contenteditable]')) continue;
            if (!parent.getClientRects().length || getComputedStyle(parent).visibility === 'hidden') continue;
            nodes.push({tag:parent.tagName,id:parent.id,text:node.data.trim()});
          }
          return nodes;
        })()`);
        const shot = await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'i18n-en-' + selector.slice(1) + '.png'), Buffer.from(shot.data,'base64'));
        await evaluate(`document.querySelector(${JSON.stringify(selector)}).close(); true`);
      }
      await writeFile(join(reportDir,'i18n-english-dialogs-japanese.json'), JSON.stringify(found,null,2));
      assert.deepEqual(Object.values(found).flat(), []);
    });
    await runCase('Common dialogs have no Japanese kana labels in other languages', async () => {
      const dialogs=[['#btnNewConn','#connDlg'],['#btnSqlHistory','#sqlHistoryDlg'],['#btnAbout','#aboutDlg'],['#btnDdlHelp','#ddlHelpDlg'],['#btnLicenses','#licensesDlg']];
      const found={};
      for (const language of languages.filter(value=>value!=='ja')) {
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        for (const [button,selector] of dialogs) {
          await evaluate(`document.querySelector(${JSON.stringify(button)}).click(); true`);
          await until(()=>evaluate(`document.querySelector(${JSON.stringify(selector)}).open`),`Dialog did not open: ${language} ${selector}`);
          await delay(100);
          found[language+selector]=await evaluate(`(() => {
            const nodes=[],walker=document.createTreeWalker(document.querySelector(${JSON.stringify(selector)}),NodeFilter.SHOW_TEXT);
            while(walker.nextNode()) {
              const node=walker.currentNode,parent=node.parentElement;
              if(!parent || !/[\\u3040-\\u30ff]/.test(node.data)) continue;
              if(parent.closest('select, textarea, pre, code, script, style, .sql-history-summary, .sql-history-meta, [contenteditable]')) continue;
              if(!parent.getClientRects().length || getComputedStyle(parent).visibility==='hidden') continue;
              nodes.push({tag:parent.tagName,id:parent.id,text:node.data.trim()});
            }
            return nodes;
          })()`);
          await evaluate(`document.querySelector(${JSON.stringify(selector)}).close(); true`);
        }
      }
      await writeFile(join(reportDir,'i18n-common-dialogs-kana.json'),JSON.stringify(found,null,2));
      assert.deepEqual(Object.entries(found).filter(([,items])=>items.length),[]);
    });
    await runCase('PostgreSQL value read errors preserve raw details in each language', async () => {
      const cases=[['SQLエラー: 数値の読み取りに失敗しました: ','postgres_numeric_read_error'],
        ['SQLエラー: バイナリの読み取りに失敗しました: ','postgres_binary_read_error'],
        ['SQLエラー: 値の読み取りに失敗しました: ','postgres_value_read_error']];
      const detail='vendor 日本語 <img src=x onerror=window.qaInjected=1> {raw}';
      for(const language of languages) for(const [prefix,key] of cases) {
        const view=await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); '+
          'window.qaInjected=0; setMsg('+JSON.stringify(prefix+detail)+',true); '+
          '({actual:$("#stMsg").textContent,expected:SafeSqlI18n.translate('+JSON.stringify(key)+',{detail:'+JSON.stringify(detail)+'}),images:$("#stMsg").querySelectorAll("img").length,injected:window.qaInjected})');
        assert.equal(view.actual,view.expected,language+': '+key);
        assert.ok(view.actual.includes(detail),language+': '+key);
        assert.equal(view.images,0,language);
        assert.equal(view.injected,0,language);
      }
      await evaluate('setMsg("準備完了"); true');
    });
    await runCase('Connection setup errors preserve raw details in each language', async () => {
      const detail='vendor 日本語 <raw> {x}';
      for(const language of languages) for(const database of ['PostgreSQL','MySQL']) {
        const raw='接続エラー: '+database+'のセッション設定に失敗しました: '+detail;
        const state=await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); '+
          'setMsg('+JSON.stringify(raw)+',true); ({actual:$("#stMsg").textContent,expected:SafeSqlI18n.translate("db_session_setup_error",{database:'+JSON.stringify(database)+',detail:'+JSON.stringify(detail)+'})})');
        assert.equal(state.actual,state.expected,language+': '+database);
        assert.ok(state.actual.includes(detail),language+': '+database);
      }
      for(const language of languages) {
        const raw='接続エラー: 読み取り専用の設定に失敗しました: '+detail;
        const state=await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); '+
          'setMsg('+JSON.stringify(raw)+',true); ({actual:$("#stMsg").textContent,expected:SafeSqlI18n.translate("db_readonly_setup_error",{detail:'+JSON.stringify(detail)+'})})');
        assert.equal(state.actual,state.expected,language);
        assert.ok(state.actual.includes(detail),language);
      }
      await evaluate('setMsg("準備完了"); true');
    });
    await runCase('Synthetic tree warning translates without changing a database comment', async () => {
      await evaluate(`(() => {
        const cid = S.conns.find(c=>c.name==='LabSQLite').id, key = pk(cid, []);
        globalThis.qaTree = {key, had:S.kids.has(key), previous:S.kids.get(key), expanded:S.exp.has(key)};
        const comment = 'ACE OLE DBを利用できないか、ファイルがロックされている可能性があります';
        S.kids.set(key, [
          {kind:'folder',key:'folder:indexes',label:'インデックス（取得できません）',comment,expandable:false},
          {kind:'table',key:'table:qa_i18n_table',label:'qa_i18n_table',comment,expandable:false},
          {kind:'column',key:'column:qa_type',label:'qa_type',sub:'VARCHAR(30)',comment:'VARCHAR(30)（主キー情報は取得できません）',pk_info_unavailable:true,expandable:false},
          {kind:'column',key:'column:qa_no_type',label:'qa_no_type',comment:'主キー情報は取得できません',pk_info_unavailable:true,expandable:false},
          {kind:'column',key:'column:qa_raw',label:'qa_raw',sub:'VARCHAR(30)',comment:'主キー情報は取得できません',pk_info_unavailable:false,expandable:false}
        ]);
        S.exp.add(key); renderTree(); return true;
      })()`);
      try {
        for (const language of languages) {
          const view = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
            '; $("#languageSelect").dispatchEvent(new Event("change"));' +
            `(() => {
              const cid=S.conns.find(c=>c.name==='LabSQLite').id;
              const nodes=[...document.querySelectorAll('#tree .node')].filter(n=>n.dataset.c===cid);
              const folder=nodes.find(n=>n.dataset.k==='folder'), table=nodes.find(n=>n.dataset.k==='table');
              const column=name=>nodes.find(n=>n.dataset.k==='column' && n.querySelector('.lbl')?.textContent===name);
              return {label:folder?.querySelector('.lbl')?.textContent, tooltip:folder?.title, raw:table?.title,columnType:column('qa_type')?.title,columnEmpty:column('qa_no_type')?.title,columnRaw:column('qa_raw')?.title,columnTypeTag:!!column('qa_type')?.querySelector('.tag.ro'),columnRawTag:!!column('qa_raw')?.querySelector('.tag.ro'),
                expectedLabel:SafeSqlI18n.translate('legacy_8000000000f3'),expectedTooltip:SafeSqlI18n.translate('legacy_8000000000f4'),expectedPk:SafeSqlI18n.translate('legacy_8000000000c5')};
            })()`);
          assert.equal(view.label, view.expectedLabel, language);
          assert.equal(view.tooltip, view.expectedTooltip, language);
          assert.equal(view.raw, 'ACE OLE DBを利用できないか、ファイルがロックされている可能性があります', language);
          assert.equal(view.columnType, 'VARCHAR(30)（'+view.expectedPk+'）', language);
          assert.equal(view.columnEmpty, view.expectedPk, language);
          assert.equal(view.columnRaw, '主キー情報は取得できません', language);
          assert.equal(view.columnTypeTag,true,language);assert.equal(view.columnRawTag,false,language);
          if (['ja','en','ar'].includes(language)) {
            const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
            await writeFile(join(reportDir,'i18n-tree-synthetic-' + language + '.png'),Buffer.from(shot.data,'base64'));
          }
        }
      } finally {
        await evaluate('qaTree.had ? S.kids.set(qaTree.key,qaTree.previous) : S.kids.delete(qaTree.key); if (!qaTree.expanded) S.exp.delete(qaTree.key); renderTree(); true');
      }
    });
    await runCase('Synthetic federated update warning follows all languages', async () => {
      await evaluate(`(() => {
        globalThis.qaWarningTab=curTab(); globalThis.qaWarningOutcomes=qaWarningTab.outcomes; globalThis.qaWarningRtab=qaWarningTab.rtab;
        const name='営業DB <raw> {name}';
        qaWarningTab.outcomes=[{status:'ok',connectionId:qaWarningTab.conn,statement:'UPDATE qa_fixture',result:{columns:[],rows:[],affected:1,warnings:['更新先: '+name+'。この接続で確認し、コミットまたはロールバックしてください。']}}];
        qaWarningTab.rtab=0; renderResults(); return true;
      })()`);
      try {
        for (const language of languages) {
          const view=await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
            '; $("#languageSelect").dispatchEvent(new Event("change"));' +
            '({actual:$("#gridWrap .banner.warn")?.textContent,expected:SafeSqlI18n.translate("federated_target_warning",{name:"営業DB <raw> {name}"})})');
          assert.ok(view.actual?.includes(view.expected),language+': '+view.actual);
          assert.ok(view.actual.includes('営業DB <raw> {name}'),language);
        }
      } finally {await evaluate('qaWarningTab.outcomes=qaWarningOutcomes; qaWarningTab.rtab=qaWarningRtab; renderResults(); true');}
    });
    await runCase('Copied unavailable number uses the UI language and preserves user text', async () => {
      await evaluate(`(() => {
        globalThis.qaCopyTab=curTab(); globalThis.qaCopyOutcomes=qaCopyTab.outcomes;
        globalThis.qaCopyRtab=qaCopyTab.rtab; globalThis.qaOriginalClip=clip;
        qaCopyTab.outcomes=[{status:'ok',connectionId:qaCopyTab.conn,statement:'SELECT qa_copy_fixture',result:{columns:['value','text'],rows:[[{t:'Float',v:null},{t:'Text',v:'取得不可'}]],warnings:[]}}];
        qaCopyTab.rtab=0; clip=async text=>{globalThis.qaCopied=text;return true;}; return true;
      })()`);
      try {
        for (const language of languages) {
          const view=await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
            '; $("#languageSelect").dispatchEvent(new Event("change"));' +
            'copyResult(qaCopyTab).then(()=>({actual:qaCopied,expected:"value\\ttext\\n"+SafeSqlI18n.translate("legacy_bd9f3fddb71b")+"\\t取得不可"}))');
          assert.equal(view.actual,view.expected,language);
          await until(() => evaluate('$("#gridWrap .banner.warn")?.textContent.includes(SafeSqlI18n.translate("legacy_f629c1ed0b6f"))'),
            'Numeric precision warning did not follow ' + language);
        }
      } finally {
        await evaluate('clip=qaOriginalClip; qaCopyTab.outcomes=qaCopyOutcomes; qaCopyTab.rtab=qaCopyRtab; renderResults(); true');
      }
    });
    await runCase('Macro task failure notification preserves user name in all languages', async () => {
      const name='QA <img src=x onerror=alert(1)> مرحبا';
      for(const language of languages) {
        await evaluate('$("#languageSelect").value='+JSON.stringify(language)+'; $("#languageSelect").dispatchEvent(new Event("change")); true');
        await evaluate('T.event.emit("macro-task-finished",{id:'+JSON.stringify(name)+',ok:false})');
        const expected=await evaluate('SafeSqlI18n.translate("macro_task_failed",{name:'+JSON.stringify(name)+'})');
        await until(()=>evaluate('$("#macroTaskStatus").textContent==='+JSON.stringify(expected)),'Task notification was not localized: '+language);
        const state=await evaluate('({text:$("#macroTaskStatus").textContent,images:$("#macroTaskStatus").querySelectorAll("img").length})');
        assert.ok(state.text.includes(name),language);
        assert.equal(state.images,0,language);
      }
    });
    await runCase('Macro tab accessible label follows all languages', async () => {
      await evaluate('newTab("QA macro", "", null, "macro"); true');
      for (const language of languages) {
        const label = await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
          '; $("#languageSelect").dispatchEvent(new Event("change"));' +
          '({actual:document.querySelector(".macro-tab-mark")?.getAttribute("aria-label"),expected:SafeSqlI18n.translate("macro_new_tab")})');
        assert.equal(label.actual, label.expected, language);
      }
    });
    return;
  }
  if (mode === 'macro-standard-smoke') {
    await runCase('Standard edition hides macro functionality and retains SQL execution',async()=>{
      assert.equal(await evaluate('invoke("macro_feature_enabled")'),false);
      assert.equal(await evaluate('$("#btnMacroEditor").hidden && $("#btnMacroQueries").hidden'),true);
      await evaluate('$("#btnSettings").click()');
      assert.equal(await evaluate('getComputedStyle($("#macroTimezoneSection")).display'), 'none','Pro time-zone settings leaked into standard edition');
      await evaluate('$("#settingsCancel").click()');
      const commands=['get_macro_timezone_settings','set_macro_timezone','validate_macro_syntax','check_macro_references',
        'prepare_macro_approval','confirm_macro_approval','run_registered_macro','list_macro_history','macro_emergency_summary',
        'create_macro_query','list_macro_queries','update_macro_query','delete_macro_query'];
      for (const command of commands) {
        const outcome=await evaluate(`(async()=>{try {await invoke(${JSON.stringify(command)},{});return "unexpected success";} catch(error) {return String(error);}})()`);
        assert.match(outcome,/command .* not found/i,`${command} was registered or returned an unexpected error: ${outcome}`);
      }
      await evaluate('newTab("test","SELECT 42",null,"macro"); run("all");');
      assert.equal(await evaluate('curTab().outcomes.length'),0,'Macro text reached the SQL runner');
      await select('LabSQLite');
      assert.equal(Number(await scalar('SELECT 42')),42);
    });
    return;
  }
  if (mode === 'macro-crash-reopen' || mode === 'macro-save-crash-reopen') {
    await runCase('A terminated macro remains unknown and does not save later results',async()=>{
      await until(()=>evaluate('globalThis.VeqSqlMacroTabs?.enabled === true'), 'Pro macro controls did not become available');
      const entries=await evaluate('invoke("list_macro_history")');
      const interrupted=entries.find(e=>e.macro_id==='MacroSmoke' && e.status==='running' && e.stage===(mode === 'macro-save-crash-reopen' ? 'SAVE' : 'QUERY'));
      assert.ok(interrupted,'Interrupted query was not retained as running/unknown');
      assert.ok(!(interrupted.events||[]).includes('AFTER_TIMEOUT'),'A later instruction executed after termination');
      await evaluate('setLanguage("ja"); $("#btnMacroEditor").click(); $("#macroTabHistory").click()');
      await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("実行中・状態不明")'),'Interrupted status was not shown');
      const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'macro-crash-reopened-ja.png'),Buffer.from(shot.data,'base64'));
      await evaluate('newTab("Crash verification","",SAVED_RESULTS_ID)');
      assert.equal(Number(await scalar("SELECT count(*) FROM sqlite_schema WHERE name='MacroSmokeResult'")),0,'Interrupted query saved a result');
      if (mode === 'macro-save-crash-reopen') {
        assert.equal(await scalar('SELECT value FROM sentinel'),'preserved','Existing saved data did not survive');
        const {project}=JSON.parse(await readFile(join(reportDir,'macro-test-project.json'),'utf8'));
        assert.match(project,/^veqsql-lab-[a-f0-9]{12}$/);
        const {DatabaseSync}=await import('node:sqlite');
        const db=new DatabaseSync(join(process.env.APPDATA,'jp.local.safesql','demo',project,'saved-results.sqlite3'));
        try { assert.equal(db.prepare('PRAGMA integrity_check').get().integrity_check,'ok','Saved-result database integrity check failed'); }
        finally { db.close(); }
      }
    });
    return;
  }
  if (mode === 'macro-emergency-reopen') {
    await runCase('Emergency history remains visible after restarting the application',async()=>{
      await until(()=>evaluate('globalThis.VeqSqlMacroTabs?.enabled === true'), 'Pro macro controls did not become available');
      const summary=await evaluate('invoke("macro_emergency_summary")');
      assert.equal(summary.count,2); assert.equal(summary.truncated,false);
      assert.match(summary.latest_modified_utc,/^\d{4}-\d\d-\d\dT/);
      await evaluate('setLanguage("ja"); $("#btnMacroEditor").click(); $("#macroTabHistory").click()');
      await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("緊急記録が2件")'),'Emergency record count was not shown after restart');
      assert.ok((await evaluate('curTab().macroOutput')).includes(summary.latest_modified_utc),'Emergency file timestamp was not displayed after restart');
      const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'macro-emergency-reopened-ja.png'),Buffer.from(shot.data,'base64'));
    });
    return;
  }
  if (mode.startsWith('macro-restore-')) {
    await runCase('Restore a macro tab safely across application restarts: '+mode,async()=>{
      await until(()=>evaluate('globalThis.VeqSqlMacroTabs?.enabled === true'), 'Pro macro controls did not become available');
      if (mode === 'macro-restore-seed') {
        await evaluate('$("#btnSettings").click()');
        await until(()=>evaluate('$("#settingsDlg").open && !$("#settingsSave").disabled && !$("#macroTimezoneSection").hidden'), 'Time-zone settings did not load');
        await evaluate('$("#macroTimezone").value="Asia/Tokyo"; $("#settingsForm").dispatchEvent(new Event("submit",{bubbles:true,cancelable:true}));');
        await until(()=>evaluate('!$("#settingsDlg").open'), 'Time-zone setting did not save');
        await evaluate('(async()=>{const files=await invoke("recent_files"); const file=await invoke("choose_recent_file",{index:0,expectedPath:files[0]}); await openSelectedFiles([file]);})()');
        assert.equal(await evaluate('curTab().kind'),'macro');
        await evaluate('editor.value+="\\nunsaved marker";editor.dispatchEvent(new Event("input",{bubbles:true}));');
        await until(()=>evaluate('(async()=>{const s=JSON.parse(await invoke("load_workspace")||"{}");return s.open?.some(t=>t.kind==="macro"&&t.sql.endsWith("unsaved marker"));})()'), 'Initial macro edit was not autosaved');
        await evaluate('editor.setSelectionRange(editor.value.length,editor.value.length);editor.dispatchEvent(new KeyboardEvent("keydown",{key:"Tab",bubbles:true}));editor.setSelectionRange(7,7);saveEditor();');
        await until(()=>evaluate('(async()=>{const s=JSON.parse(await invoke("load_workspace")||"{}");return s.open?.some(t=>t.kind==="macro"&&t.sql.endsWith("unsaved marker    ")&&t.editorState?.start===7);})()'), 'Programmatic tab insertion was not autosaved');
      } else {
        assert.equal(await evaluate('invoke("get_macro_timezone_settings").then(x=>x.timezone)'),'Asia/Tokyo','Time zone did not survive application restart');
        await until(()=>evaluate('curTab()?.kind === "macro" && editor.value.includes("unsaved marker")'), 'Macro contents were not restored');
        assert.equal(await evaluate('editor.value.endsWith("    ")'),true);
        assert.equal(await evaluate('editor.selectionStart'),7);
        if(mode === 'macro-restore-reopen') {
          await until(()=>evaluate('!!curTab().file'), 'Unchanged original file was not reattached');
          assert.equal(await evaluate('isTabDirty(curTab())'),true);
        } else {
          await until(()=>evaluate('!curTab().file && !!curTab().macroOutput'), 'Externally changed file was not rejected');
          assert.equal(await evaluate('isTabDirty(curTab())'),true);
        }
      }
    });
    return;
  }
  if (mode === 'macro-lab-smoke') {
    await runCase('Run the distributed Lab macro and join its saved result',async()=>{
      await until(()=>evaluate('globalThis.VeqSqlMacroTabs?.enabled === true'),'Pro macro controls did not become available');
      if (process.env.VEQSQL_TEST_BUSINESS_CALENDAR === '1') {
        await evaluate('$("#businessCalendarOpen").click()');
        await until(()=>evaluate('$("#businessCalendarDlg").open'),'Business calendar did not open');
        const layout=await evaluate('(()=>{const a=document.querySelector(".business-calendar-rules").getBoundingClientRect(),b=document.querySelector(".business-calendar-manual").getBoundingClientRect();return {width:innerWidth,left:a.left,right:a.right,top:a.top,height:a.height,manualLeft:b.left,manualTop:b.top,manualHeight:b.height};})()');
        if(layout.width>700) {
          assert.ok(layout.manualLeft>=layout.right,'Manual holidays were not to the right of the rules');
          assert.ok(Math.abs(layout.top-layout.manualTop)<2 && Math.abs(layout.height-layout.manualHeight)<2,'Business calendar columns are not aligned');
          await call('Emulation.setDeviceMetricsOverride',{width:650,height:900,deviceScaleFactor:1,mobile:false});
          const narrow=await evaluate('(()=>{const a=document.querySelector(".business-calendar-rules").getBoundingClientRect(),b=document.querySelector(".business-calendar-manual").getBoundingClientRect();return {bottom:a.bottom,manualTop:b.top};})()');
          assert.ok(narrow.manualTop>=narrow.bottom,'Business calendar did not stack on a narrow screen');
          await call('Emulation.clearDeviceMetricsOverride');
        }
        assert.equal(await evaluate('$("#businessWeekdays").querySelectorAll("input").length'),7,'Weekday controls missing');
        await evaluate('$("#businessManualDate").value="2030-01-07";$("#businessManualMode").value="closed";$("#businessManualAdd").click()');
        await until(()=>evaluate('$("#businessManualList").textContent.includes("2030-01-07")'),'Manual holiday was not saved');
        assert.equal(await evaluate('invoke("load_business_calendar").then(s=>s.calendar.manual_dates["2030-01-07"])'),false);
        if (process.env.VEQSQL_TEST_WORLD_HOLIDAYS === '1') {
          await evaluate('$("#businessCountry").value="DE";$("#businessCountry").dispatchEvent(new Event("change"))');
          await until(()=>evaluate('invoke("load_business_calendar").then(s=>s.selected_country==="DE")'),'Country selection did not save');
          await evaluate('$("#businessRefresh").click()');
          await until(()=>evaluate('invoke("load_business_calendar").then(s=>s.country==="DE" && s.holidays.length>0)'),'German holiday feed was not saved',45);
          await until(()=>evaluate('!$("#businessCountry").disabled'),'Country selection did not finish');
          assert.equal(await evaluate('invoke("load_business_calendar").then(s=>s.calendar.manual_dates["2030-01-07"])'),false,'Changing country removed manual holiday');
          await evaluate('$("#businessCountry").value="JP";$("#businessCountry").dispatchEvent(new Event("change"))');
          await until(()=>evaluate('invoke("load_business_calendar").then(s=>s.selected_country==="JP" && s.country==="JP" && s.calendar.public_holidays.includes("2026-11-23"))'),'Japanese holiday data was not restored after switching',45);
          await until(()=>evaluate('!$("#businessCountry").disabled'),'Japanese country update did not finish');
          await evaluate('$("#businessManualDate").value="2026-11-23";$("#businessManualMode").value="closed";$("#businessManualAdd").click()');
          await until(()=>evaluate('$("#fileChoiceDlg").open'),'Holiday overlap selection was not shown');
          const overlapShot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
          await writeFile(join(reportDir,'holiday-overlap.png'),Buffer.from(overlapShot.data,'base64'));
          await evaluate('$("#fileChoiceActions button:last-child").click()');
          await until(()=>evaluate('invoke("load_business_calendar").then(s=>s.calendar.manual_owns_overlap.includes("2026-11-23"))'),'Holiday overlap ownership was not saved');
          await evaluate('$("#businessManualMode").value="open";$("#businessManualAdd").click()');
          await until(()=>evaluate('$("#fileChoiceDlg").open'),'Business-day overlap selection was not shown');
          await evaluate('$("#fileChoiceActions button:last-child").click()');
          await until(()=>evaluate('invoke("load_business_calendar").then(s=>s.calendar.manual_dates["2026-11-23"]===true && s.calendar.manual_owns_overlap.includes("2026-11-23"))'),'Business-day overlap choice was not saved');
        }
        const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'business-calendar.png'),Buffer.from(shot.data,'base64'));
        await evaluate('$("#businessCalendarClose").click()');
      }
      if (process.env.VEQSQL_TEST_CUSTOM_WINDOW === '1') {
        await until(()=>evaluate('!$("#windowControls").hidden'),'Custom title-bar controls did not appear');
        await evaluate('$("#windowMaximize").click()');
        await until(()=>evaluate('T.window.getCurrentWindow().isMaximized()'),'Custom maximize button did not maximize');
        await evaluate('$("#windowMaximize").click()');
        await until(()=>evaluate('T.window.getCurrentWindow().isMaximized().then(value=>!value)'),'Custom maximize button did not restore');
        const pid=Number(childPid);assert.ok(Number.isSafeInteger(pid) && pid>0);
        const handle=execFileSync('powershell.exe',['-NoProfile','-Command',`$h=(Get-Process -Id ${pid} -ErrorAction Stop).MainWindowHandle.ToInt64();if($h -eq 0){throw 'No main window'};$h`],{encoding:'utf8'}).trim();
        assert.match(handle,/^[1-9][0-9]*$/);
        await evaluate('$("#windowMinimize").click()');
        await until(()=>evaluate('T.window.getCurrentWindow().isMinimized()'),'Custom minimize button did not minimize');
        execFileSync('powershell.exe',['-NoProfile','-Command',`Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class VeqRestoreMinimized { [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int n); }'; [void][VeqRestoreMinimized]::ShowWindowAsync([IntPtr]${handle},9)`]);
        await until(()=>evaluate('T.window.getCurrentWindow().isMinimized().then(value=>!value)'),'Minimized window did not restore');
      }
      assert.equal(await evaluate('$("#btnTheme").nextElementSibling === $("#macroPanelToggle") && $("#macroPanelToggle svg") !== null'),true,'Macro panel icon was not next to the theme toggle');
      assert.equal(await evaluate('$("#macroPanel").hidden'),false,'Macro panel was not open by default');
      await evaluate('$("#macroPanelToggle").click()');
      assert.equal(await evaluate('$("#macroPanel").hidden && localStorage.getItem("veqsql.macroPanel.open")==="false"'),true,'Macro panel did not close or save its state');
      await evaluate('$("#macroPanelToggle").click()');
      assert.equal(await evaluate('!$("#macroPanel").hidden && localStorage.getItem("veqsql.macroPanel.open")==="true"'),true,'Macro panel did not reopen or save its state');
      assert.equal(await evaluate('$("#appLogo").closest(".brand-header") !== null && $("#appLogo").closest(".menu-bar") === null'),true,'Logo was not separated from the menu');
      if (await evaluate('invoke("app_edition")')==='Free') {
        await until(()=>evaluate('$("#appLogo img")?.src.endsWith("veqsql-mark.svg") && $("#appLogo .logo-veq")?.textContent === "Veq" && $("#appLogo .logo-sql")?.textContent === "SQL" && !$("#headerFreeBadge").hidden'),'Free header logo did not appear');
        assert.equal(await evaluate('$("#appLogo").closest(".brand-header") !== null && $("#appLogo").closest(".menu-bar") === null'),true,'Free logo was not separated from the menu');
        assert.equal(await evaluate('document.title'),'VeqSQL Free');
        await evaluate('$("#btnAbout").click()');
        await until(()=>evaluate('$("#aboutDlg").open && !$("#aboutFreeLogo").hidden'),'Free logo was not displayed');
        const aboutShot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'free-about.png'),Buffer.from(aboutShot.data,'base64'));
        await evaluate('$("#aboutDlg form button").click()');
        const freeMain=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'free-main.png'),Buffer.from(freeMain.data,'base64'));
        assert.equal(await evaluate('getComputedStyle($("#appLogo")).backgroundColor'),'rgba(0, 0, 0, 0)','Free logo background is not transparent');
        await evaluate('document.documentElement.dataset.theme="light"');
        const freeLight=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'free-main-light.png'),Buffer.from(freeLight.data,'base64'));
        await evaluate('document.documentElement.dataset.theme="dark"');
      } else {
        assert.equal(await evaluate('$("#appLogo .logo-veq")?.textContent + $("#appLogo .logo-sql")?.textContent'),'VeqSQL');
        const standardMain=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'standard-main.png'),Buffer.from(standardMain.data,'base64'));
      }
      const base='docs/acceptance/macro/current-lab';
      for(const [name,filename] of [['Lab Region State Summary','01-region-state.sql'],['Lab Change Snapshot','02-change-snapshot.sql']]) {
        const sql=await readFile(join(base,filename),'utf8');
        await evaluate(`invoke("create_macro_query",{name:${JSON.stringify(name)},sql:${JSON.stringify(sql)}})`);
      }
      await evaluate('VeqSqlMacroQuerySidebar.refresh()');
      assert.match(await evaluate('$("#macroQuerySidebarList").textContent'),/Lab Region State Summary/);
      await evaluate('setLanguage("en"); (async()=>{const files=await invoke("recent_files");const file=await invoke("choose_recent_file",{index:0,expectedPath:files[0]});await openSelectedFiles([file]);})()');
      assert.equal(await evaluate('curTab().kind'),'macro');
      await until(()=>evaluate('$("#macroFileSidebarList").textContent.includes("MacroSmoke.vqm")'),'Macro file link was not shown');
      await evaluate('$("#macroTabApprove").click()');
      await until(()=>evaluate('$("#fileChoiceDlg").open'),'Lab macro review did not open');
      const review=await evaluate('$("#fileChoiceMessage").textContent');
      assert.match(review,/Lab Region State Summary/); assert.match(review,/Lab Change Snapshot/);
      await evaluate('$("#fileChoiceActions button:last-child").click()');
      await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Registration saved")'),'Lab macro approval failed');
      await evaluate('$("#macroTabRun").click()');
      await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Initial baseline saved")'),'Lab macro baseline failed',45);
      await evaluate('$("#macroTabRun").click()');
      await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("modified: 0")'),'Lab macro comparison failed',45);
      if (process.env.VEQSQL_TEST_TASK_PARALLEL === '1') {
        assert.equal(await evaluate('invoke("app_edition")'),'Standard','Parallel task test needs the unlimited edition');
        await evaluate('invoke("create_macro_query",{name:"QA Slow Query",sql:"WITH RECURSIVE n(x) AS (VALUES(0) UNION ALL SELECT x+1 FROM n WHERE x<100000000) SELECT sum(x) AS total FROM n"})');
        await evaluate('invoke("create_macro_query",{name:"QA Fast Query",sql:"SELECT 1 AS id"})');
        for (const [filename,macroName,taskName] of [['Slow.vqm','QA Slow','AAA slow'],['Fast.vqm','QA Fast','BBB fast']]) {
          await evaluate(`(async()=>{const files=await invoke("recent_files");const i=files.findIndex(p=>p.endsWith(${JSON.stringify(filename)}));if(i<0)throw Error("fixture missing");const file=await invoke("choose_recent_file",{index:i,expectedPath:files[i]});await openSelectedFiles([file]);})()`);
          await evaluate('$("#macroTabApprove").click()');
          await until(()=>evaluate('$("#fileChoiceDlg").open'),`${macroName} review did not open`);
          await evaluate('$("#fileChoiceActions button:last-child").click()');
          await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Registration saved")'),`${macroName} approval failed`);
          await evaluate(`invoke("create_macro_task",{fileId:curTab().file.id,macroName:${JSON.stringify(macroName)},taskName:${JSON.stringify(taskName)},intervalSeconds:60})`);
        }
        let overlap;
        await until(async()=>{const rows=await evaluate('invoke("list_macro_history")');
          if(rows.some(r=>r.macro_id==='QA Slow' && r.status==='running' && r.stage==='QUERY') && rows.some(r=>r.macro_id==='QA Fast' && r.status==='succeeded')) {overlap=rows.filter(r=>r.macro_id==='QA Slow'||r.macro_id==='QA Fast');return true;}
          return false;},'Fast task did not finish while slow task was still running',100);
        await writeFile(join(reportDir,'parallel-overlap-history.json'),JSON.stringify(overlap,null,2));
        const protectedExit=await evaluate('invoke("prepare_scheduler_exit")');
        assert.equal(protectedExit,false,'An active scheduled task did not prevent exit');
        const removal=await evaluate('invoke("remove_macro_task",{id:"AAA slow"}).then(()=>"unexpected success", e=>String(e))');
        assert.match(removal,/Task is running/,'An active task was not protected from removal');
        await evaluate('setTimeout(()=>{void T.event.emit("tray-exit-request")},100); true');
        await until(()=>evaluate('$("#stMsg").textContent.includes("A scheduled task is running")'),'Exit warning was not displayed while the task ran',5);
        process.kill(Number(childPid),0);
        await until(()=>evaluate('invoke("list_macro_history").then(rows=>rows.some(r=>r.macro_id==="QA Slow" && r.status==="succeeded"))'),'Slow task did not finish',120);
        await evaluate('invoke("remove_macro_task",{id:"AAA slow"})');
        await evaluate('invoke("remove_macro_task",{id:"BBB fast"})');
        await evaluate('$("#macroTaskRefresh").click()');
        await until(()=>evaluate('!$("#macroTaskList").textContent.includes("AAA slow") && !$("#macroTaskList").textContent.includes("BBB fast")'),'Removed task list did not refresh');
        const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'parallel-tasks.png'),Buffer.from(shot.data,'base64'));
        const pid=Number(childPid);assert.ok(Number.isSafeInteger(pid) && pid>0);
        await evaluate('setTimeout(()=>{void T.event.emit("tray-exit-request")},100); true');
        await until(()=>{try{process.kill(pid,0);return false;}catch(error){if(error.code==='ESRCH')return true;throw error;}},'The tray exit event did not terminate the isolated process',30);
        return;
      }
      const priorRuns=await evaluate('invoke("list_macro_history").then(rows=>rows.filter(r=>r.macro_id==="Lab SQLite Snapshot" && r.status==="succeeded").length)');
      const scheduledRuns=Number(process.env.VEQSQL_TEST_TASK_RUNS || 1);
      assert.ok(Number.isSafeInteger(scheduledRuns) && scheduledRuns>=1 && scheduledRuns<=10,'Invalid scheduled test run count');
      await until(()=>evaluate('!$("#macroTaskSection").hidden'),'Scheduled task controls did not become available');
      await evaluate('$("#macroTaskNew").click()');
      await until(()=>evaluate('$("#macroTaskDlg").open'),'Scheduled task dialog did not open');
      await evaluate('$("#macroTaskName").value="QA interval"; $("#macroTaskMinutes").value="1"; $("#macroTaskForm").requestSubmit()');
      await until(()=>evaluate('invoke("list_macro_tasks").then(rows=>rows.some(r=>r.id==="QA interval" && r.interval_seconds===60))'),'Scheduled task registration failed');
      await until(()=>evaluate('$("#macroTaskList").textContent.includes("QA interval")'),'Scheduled task was not displayed');
      const edition=await evaluate('invoke("app_edition")');
      if (process.env.VEQSQL_TEST_REQUIRE_FREE === '1') assert.equal(edition,'Free','The installed package is not the Free edition');
      await evaluate('$("#macroTaskNew").click()');
      await until(()=>evaluate('$("#macroTaskDlg").open'),'Second task dialog did not open');
      await evaluate('$("#macroTaskName").value="QA second"; $("#macroTaskMinutes").value="2"; $("#macroTaskForm").requestSubmit()');
      if (edition==='Free') {
        await until(()=>evaluate('$("#macroTaskFormStatus").textContent.includes("Free allows one")'),'Free task limit was not explained');
        assert.equal((await evaluate('invoke("list_macro_tasks")')).length,1);
        await evaluate('$("#macroTaskCancel").click()');
        // Seed a second task only in this disposable profile to model a
        // previously-unlimited user moving to Free; never touch user data.
        assert.ok(macroProfile && /[\\/]demo[\\/]veqsql-lab-[0-9a-f]{12}$/i.test(macroProfile));
        execFileSync('python',['-c','import sqlite3,sys\nc=sqlite3.connect(sys.argv[1]); c.execute("INSERT INTO macro_schedule SELECT ?,macro_id,interval_seconds FROM macro_schedule WHERE id=?",("QA second","QA interval")); c.execute("INSERT INTO macro_schedule_binding SELECT ?,approval_tag FROM macro_schedule_binding WHERE id=?",("QA second","QA interval")); c.commit(); c.close()',join(macroProfile,'macro-schedule.sqlite3')]);
        await evaluate('$("#macroTaskRefresh").click()');
        await until(()=>evaluate('$("#macroTaskList").textContent.includes("QA second (Paused)") && $("#macroTaskList").textContent.includes("QA interval (Paused)")'),'Free downgrade did not pause both tasks');
        await evaluate('[...$("#macroTaskList").querySelectorAll("button")].find(b=>b.textContent.includes("QA second")).dispatchEvent(new MouseEvent("contextmenu",{bubbles:true}))');
        await evaluate('[...$("#ctx").querySelectorAll("button")].find(b=>b.textContent.includes("Enable this task")).click()');
        await until(()=>evaluate('$("#macroTaskList").textContent.includes("QA second (Active)") && $("#macroTaskList").textContent.includes("QA interval (Paused)")'),'Free task selection did not take effect');
        await evaluate('invoke("remove_macro_task",{id:"QA second"})');
        await until(()=>evaluate('invoke("list_macro_tasks").then(rows=>rows.length===1)'),'Seeded task removal failed');
        await evaluate('$("#macroTaskRefresh").click()');
      } else {
        await until(()=>evaluate('invoke("list_macro_tasks").then(rows=>rows.some(r=>r.id==="QA second"))'),'Standard second task was not added');
        await evaluate('invoke("remove_macro_task",{id:"QA second"})');
        await until(()=>evaluate('invoke("list_macro_tasks").then(rows=>rows.length===1)'),'Second task was not removed');
      }
      if (process.env.VEQSQL_TEST_TASK_CALENDAR === '1') {
        await evaluate('invoke("remove_macro_task",{id:"QA interval"})');
        await evaluate('$("#macroTaskNew").click()');
        await until(()=>evaluate('$("#macroTaskDlg").open'),'Calendar task dialog did not open');
        const date=new Date(Date.now()+3*86400000).toISOString().slice(0,10);
        await evaluate(`$("#macroTaskName").value="QA calendar";$("#macroScheduleType").value="weekly";$("#macroScheduleType").dispatchEvent(new Event("change"));$("#macroScheduleDate").value=${JSON.stringify(date)};$("#macroScheduleTime").value="09:00";setLanguage("ja")`);
        if (process.env.VEQSQL_TEST_BUSINESS_CALENDAR === '1') {
          await evaluate('$("#macroNextBusinessDay").checked=true');
          await evaluate('(async()=>{const zone=(await invoke("get_macro_timezone_settings")).timezone;const date=new Intl.DateTimeFormat("en-CA",{timeZone:zone,year:"numeric",month:"2-digit",day:"2-digit"}).format(new Date());await invoke("save_business_manual",{date,business:true,owner:"manual"});})()');
        }
        assert.equal(await evaluate('getComputedStyle($("#macroTaskMinutesRow")).display'),'none','Interval input remained visible for calendar schedule');
        const calendarShot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'calendar-settings-ja.png'),Buffer.from(calendarShot.data,'base64'));
        await evaluate('$("#macroTaskForm").requestSubmit()');
        await until(()=>evaluate('invoke("list_macro_calendars").then(c=>c["QA calendar"]?.frequency==="weekly")'),'Calendar task was not registered',30);
        if (process.env.VEQSQL_TEST_BUSINESS_CALENDAR === '1') {
          await until(()=>evaluate('invoke("list_macro_business_plans").then(p=>p["QA calendar"]?.available===true)'),'Business task preview unavailable');
        }
        assert.ok(macroProfile && /[\\/]demo[\\/]veqsql-lab-[0-9a-f]{12}$/i.test(macroProfile));
        if (process.env.VEQSQL_TEST_BUSINESS_ROLLOVER === '1') {
          await evaluate('(async()=>{const zone=(await invoke("get_macro_timezone_settings")).timezone;const today=new Intl.DateTimeFormat("en-CA",{timeZone:zone,year:"numeric",month:"2-digit",day:"2-digit"}).format(new Date());const tomorrow=new Date(Date.parse(today+"T00:00:00Z")+86400000).toISOString().slice(0,10);await invoke("save_business_manual",{date:today,business:false,owner:"manual"});await invoke("save_business_manual",{date:tomorrow,business:true,owner:"manual"});})()');
          execFileSync('python',['-c','import sqlite3,sys,time\nc=sqlite3.connect(sys.argv[1]); r=c.execute("UPDATE macro_schedule_business SET base_at=? WHERE id=?",(int(time.time())-1,"QA calendar")); assert r.rowcount==1; c.commit()',join(macroProfile,'macro-schedule.sqlite3')]);
          await until(()=>evaluate('invoke("list_macro_business_plans").then(p=>{const x=p["QA calendar"];if(!x?.available || x.next_at<=x.base_at)return false;const fmt=new Intl.DateTimeFormat("en-CA",{timeZone:x.zone,year:"numeric",month:"2-digit",day:"2-digit"});const base=fmt.format(new Date(x.base_at*1000));const next=fmt.format(new Date(x.next_at*1000));return next===new Date(Date.parse(base+"T00:00:00Z")+86400000).toISOString().slice(0,10);})'),'Holiday occurrence was not shifted to the next business day');
          await evaluate('(async()=>{const zone=(await invoke("get_macro_timezone_settings")).timezone;const today=new Intl.DateTimeFormat("en-CA",{timeZone:zone,year:"numeric",month:"2-digit",day:"2-digit"}).format(new Date());await invoke("save_business_manual",{date:today,business:true,owner:"manual"});})()');
        }
        execFileSync('python',['-c','import sqlite3,sys,time\nc=sqlite3.connect(sys.argv[1]); now=int(time.time())-1; r=c.execute("UPDATE macro_schedule_due SET next_at=? WHERE id=?",(now,"QA calendar")); assert r.rowcount==1; c.execute("UPDATE macro_schedule_business SET base_at=? WHERE id=?",(now,"QA calendar")); c.commit()',join(macroProfile,'macro-schedule.sqlite3')]);
        await until(()=>evaluate('invoke("list_macro_history").then(rows=>rows.filter(r=>r.macro_id==="Lab SQLite Snapshot" && r.status==="succeeded").length)').then(n=>n>priorRuns),'Calendar task did not execute',30);
        await evaluate('invoke("remove_macro_task",{id:"QA calendar"})');
        const pid=Number(childPid);assert.ok(Number.isSafeInteger(pid) && pid>0);
        await evaluate('setTimeout(()=>{void T.event.emit("tray-exit-request")},100); true');
        await until(()=>{try{process.kill(pid,0);return false;}catch(error){if(error.code==='ESRCH')return true;throw error;}},'The isolated process did not exit',30);
        return;
      }
      if (process.env.VEQSQL_TEST_TASK_SWITCH === '1') {
        assert.equal(edition,'Free');
        await evaluate('(async()=>{const files=await invoke("recent_files");const i=files.findIndex(p=>p.endsWith("Other.vqm"));if(i<0)throw Error("fixture missing");const file=await invoke("choose_recent_file",{index:i,expectedPath:files[i]});await openSelectedFiles([file]);})()');
        await evaluate('$("#macroTabApprove").click()');
        await until(()=>evaluate('$("#fileChoiceDlg").open'),'Other macro approval did not open');
        await evaluate('$("#fileChoiceActions button:last-child").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Registration saved")'),'Other macro approval failed');
        const rejected=await evaluate('invoke("create_macro_task",{fileId:curTab().file.id,macroName:"QA Other",taskName:"QA other task",intervalSeconds:60}).then(()=>false,()=>true)');
        assert.equal(rejected,true,'Free accepted a second task');
        await evaluate('invoke("remove_macro_task",{id:"QA interval"})');
        await evaluate('invoke("create_macro_task",{fileId:curTab().file.id,macroName:"QA Other",taskName:"QA other task",intervalSeconds:60})');
        assert.ok(macroProfile && /[\\/]demo[\\/]veqsql-lab-[0-9a-f]{12}$/i.test(macroProfile));
        await until(()=>{try{return execFileSync('python',['-c','import sqlite3,sys\nc=sqlite3.connect(sys.argv[1]); print(c.execute("SELECT count(*) FROM macro_schedule_due WHERE id=?",("QA other task",)).fetchone()[0])',join(macroProfile,'macro-schedule.sqlite3')],{encoding:'utf8'}).trim()==='1';}catch{return false;}},'Replacement task deadline was not initialized',20);
        execFileSync('python',['-c','import sqlite3,sys,time\nc=sqlite3.connect(sys.argv[1]); r=c.execute("UPDATE macro_schedule_due SET next_at=? WHERE id=?",(int(time.time())-1,"QA other task")); assert r.rowcount==1; c.commit()',join(macroProfile,'macro-schedule.sqlite3')]);
        await until(()=>evaluate('invoke("list_macro_history").then(rows=>rows.some(r=>r.macro_id==="QA Other" && r.status==="succeeded"))'),'Replacement macro did not run',30);
        assert.ok((await evaluate('invoke("list_macro_history")')).filter(r=>r.macro_id==='Lab SQLite Snapshot' && r.status==='succeeded').length>=priorRuns,'Previous history disappeared');
        assert.ok((await readFile(join(reportDir,'demo-fixture','MacroSmoke.vqm'))).length>0,'Previous macro file disappeared');
        await evaluate('invoke("remove_macro_task",{id:"QA other task"})');
        const pid=Number(childPid); assert.ok(Number.isSafeInteger(pid) && pid>0);
        await evaluate('setTimeout(()=>{void T.event.emit("tray-exit-request")},100); true');
        await until(()=>{try{process.kill(pid,0);return false;}catch(error){if(error.code==='ESRCH')return true;throw error;}},'The isolated process did not exit',30);
        return;
      }
      if (process.env.VEQSQL_TEST_TASK_TAMPER === '1' || process.env.VEQSQL_TEST_TASK_REAPPROVE === '1') {
        assert.ok(macroProfile && /[\\/]demo[\\/]veqsql-lab-[0-9a-f]{12}$/i.test(macroProfile));
        const file=join(reportDir,'demo-fixture','MacroSmoke.vqm');
        const original=await readFile(file);
        try {
          if (process.env.VEQSQL_TEST_TASK_REAPPROVE === '1') {
            await evaluate('(async()=>{const q=(await invoke("list_macro_queries")).find(q=>q.name==="Lab Region State Summary");if(!q)throw Error("query missing");await invoke("update_macro_query",{name:q.name,expected:q.sql,sql:q.sql+"\\n"});})()');
            await evaluate('$("#macroTabApprove").click()');
            await until(()=>evaluate('$("#fileChoiceDlg").open'),'Updated macro review did not open');
            await evaluate('$("#fileChoiceActions button:last-child").click()');
            await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Registration saved")'),'Updated macro approval failed');
          } else {
            await writeFile(file,Buffer.concat([original,Buffer.from('\n')]));
          }
          if (process.env.VEQSQL_TEST_TASK_JAPANESE === '1') await evaluate('setLanguage("ja")');
          await until(()=>{try{return execFileSync('python',['-c','import sqlite3,sys\nc=sqlite3.connect(sys.argv[1]); print(c.execute("SELECT count(*) FROM macro_schedule_due WHERE id=?",("QA interval",)).fetchone()[0])',join(macroProfile,'macro-schedule.sqlite3')],{encoding:'utf8'}).trim()==='1';}catch{return false;}},'Scheduler did not initialize the deadline',20);
          execFileSync('python',['-c','import sqlite3,sys,time\nc=sqlite3.connect(sys.argv[1]); r=c.execute("UPDATE macro_schedule_due SET next_at=? WHERE id=?",(int(time.time())-1,"QA interval")); assert r.rowcount==1; c.commit()',join(macroProfile,'macro-schedule.sqlite3')]);
          await until(()=>evaluate('invoke("list_macro_history").then(rows=>rows.some(r=>r.macro_id==="Lab SQLite Snapshot" && r.error_code==="CHANGED_SINCE_APPROVAL"))'),'Modified scheduled macro was not rejected',30);
          const failureText=process.env.VEQSQL_TEST_TASK_JAPANESE === '1' ? '失敗' : 'failed';
          await until(()=>evaluate(`$("#macroTaskStatus").textContent.includes(${JSON.stringify(failureText)})`),'Scheduled task failure was not displayed',15);
          const failureShot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
          await writeFile(join(reportDir,'scheduled-failure.png'),Buffer.from(failureShot.data,'base64'));
          const after=await evaluate('invoke("list_macro_history").then(rows=>rows.filter(r=>r.macro_id==="Lab SQLite Snapshot" && r.status==="succeeded").length)');
          assert.equal(after,priorRuns,'A modified scheduled macro executed');
        } finally { await writeFile(file,original); }
        await evaluate('invoke("remove_macro_task",{id:"QA interval"})');
        if (process.env.VEQSQL_TEST_TASK_REAPPROVE === '1') {
          await evaluate('invoke("create_macro_task",{fileId:curTab().file.id,macroName:"Lab SQLite Snapshot",taskName:"QA replacement",intervalSeconds:60})');
          await until(()=>{try{return execFileSync('python',['-c','import sqlite3,sys\nc=sqlite3.connect(sys.argv[1]); print(c.execute("SELECT count(*) FROM macro_schedule_due WHERE id=?",("QA replacement",)).fetchone()[0])',join(macroProfile,'macro-schedule.sqlite3')],{encoding:'utf8'}).trim()==='1';}catch{return false;}},'Replacement task deadline was not initialized',20);
          execFileSync('python',['-c','import sqlite3,sys,time\nc=sqlite3.connect(sys.argv[1]); r=c.execute("UPDATE macro_schedule_due SET next_at=? WHERE id=?",(int(time.time())-1,"QA replacement")); assert r.rowcount==1; c.commit()',join(macroProfile,'macro-schedule.sqlite3')]);
          await until(()=>evaluate('invoke("list_macro_history").then(rows=>rows.filter(r=>r.macro_id==="Lab SQLite Snapshot" && r.status==="succeeded").length)').then(n=>n>priorRuns),'Replacement task did not execute the reapproved macro',30);
          assert.ok((await evaluate('invoke("list_macro_history")')).some(r=>r.error_code==='CHANGED_SINCE_APPROVAL'),'Previous failure history disappeared');
          await evaluate('invoke("remove_macro_task",{id:"QA replacement"})');
          assert.deepEqual(await readFile(file),original,'Task removal changed the macro file');
        }
        const pid=Number(childPid);assert.ok(Number.isSafeInteger(pid) && pid>0);
        await evaluate('setTimeout(()=>{void T.event.emit("tray-exit-request")},100); true');
        await until(()=>{try{process.kill(pid,0);return false;}catch(error){if(error.code==='ESRCH')return true;throw error;}},'The isolated process did not exit',30);
        return;
      }
      const taskShot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'scheduled-task.png'),Buffer.from(taskShot.data,'base64'));
      if (process.env.VEQSQL_TEST_TASK_RESTART === '1') {
        const pid=Number(childPid); assert.ok(Number.isSafeInteger(pid) && pid>0);
        await evaluate('setTimeout(()=>{void T.event.emit("tray-exit-request")},100); true');
        await until(()=>{try{process.kill(pid,0);return false;}catch(error){if(error.code==='ESRCH')return true;throw error;}},'Seed process did not exit',30);
        return;
      }
      assert.equal(await evaluate('invoke("tray_available")'),true,'Tray did not initialize');
      const pid=Number(childPid);
      assert.ok(Number.isSafeInteger(pid) && pid>0);
      const command=process.env.VEQSQL_TEST_CUSTOM_WINDOW === '1' ? `$p=Get-Process -Id ${pid} -ErrorAction Stop; $h=$p.MainWindowHandle.ToInt64(); if ($h -eq 0) { throw 'No main window' }; $h` : `$p=Get-Process -Id ${pid} -ErrorAction Stop; $h=$p.MainWindowHandle.ToInt64(); if ($h -eq 0) { throw 'No main window' }; if (-not $p.CloseMainWindow()) { throw 'Close request failed' }; $h`;
      const handle=execFileSync('powershell.exe',['-NoProfile','-Command',command],{encoding:'utf8'}).trim();
      if(process.env.VEQSQL_TEST_CUSTOM_WINDOW === '1') await evaluate('$("#windowClose").click()');
      assert.match(handle,/^[1-9][0-9]*$/);
      const nativeVisible=()=>execFileSync('powershell.exe',['-NoProfile','-Command',`Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class VeqTestVisible { [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h); }'; [VeqTestVisible]::IsWindowVisible([IntPtr]${handle})`],{encoding:'utf8'}).trim()==='True';
      await delay(1500);
      assert.equal(nativeVisible(),false,'Close did not hide the window: '+await evaluate('$("#stMsg").textContent'));
      const memorySamples=[];
      for(let run=1;run<=scheduledRuns;run++) {
        await until(()=>evaluate('invoke("list_macro_history").then(rows=>rows.filter(r=>r.macro_id==="Lab SQLite Snapshot" && r.status==="succeeded").length)') .then(n=>n>=priorRuns+run),`Scheduled macro run ${run} did not finish`,90);
        process.kill(pid,0);
        const sample=JSON.parse(execFileSync('powershell.exe',['-NoProfile','-Command',`$all=@(Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId); $ids=[System.Collections.Generic.HashSet[int]]::new(); [void]$ids.Add(${pid}); do { $changed=$false; foreach($item in $all) { if($ids.Contains([int]$item.ParentProcessId) -and $ids.Add([int]$item.ProcessId)) { $changed=$true } } } while($changed); $list=@(Get-Process -Id @($ids) -ErrorAction SilentlyContinue); $p=Get-Process -Id ${pid} -ErrorAction Stop; @{workingSet=$p.WorkingSet64; privateBytes=$p.PrivateMemorySize64; handles=$p.HandleCount; treeProcesses=$list.Count; treeWorkingSet=($list | Measure-Object WorkingSet64 -Sum).Sum; treePrivateBytes=($list | Measure-Object PrivateMemorySize64 -Sum).Sum; treeHandles=($list | Measure-Object HandleCount -Sum).Sum} | ConvertTo-Json -Compress`],{encoding:'utf8'}));
        memorySamples.push({run,at:new Date().toISOString(),...sample});
        console.log(`Scheduled run ${run}/${scheduledRuns} completed`);
      }
      await writeFile(join(reportDir,'scheduled-soak-memory.json'),JSON.stringify(memorySamples,null,2));
      // Simulate a sleep/clock delay in this disposable test profile only.
      assert.ok(macroProfile && /[\\/]demo[\\/]veqsql-lab-[0-9a-f]{12}$/i.test(macroProfile));
      execFileSync('python',['-c','import sqlite3,sys,time\nc=sqlite3.connect(sys.argv[1]); r=c.execute("UPDATE macro_schedule_due SET next_at=? WHERE id=?",(int(time.time())-30,"QA interval")); assert r.rowcount==1; c.commit(); c.close()',join(macroProfile,'macro-schedule.sqlite3')]);
      await until(()=>evaluate('invoke("list_macro_history").then(rows=>rows.some(r=>r.macro_id==="Lab SQLite Snapshot" && r.status==="skipped" && r.error_code==="MISSED_SCHEDULE"))'),'Missed schedule was not recorded',30);
      await until(()=>evaluate('$("#macroTaskStatus").textContent.includes("skipped")'),'Missed schedule was not displayed',30);
      // Restore the exact isolated window using its previously captured handle.
      // This checks hide/continuation; it does not exercise the native tray menu.
      execFileSync('powershell.exe',['-NoProfile','-Command',`Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class VeqTestWindow { [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int n); }'; [void][VeqTestWindow]::ShowWindowAsync([IntPtr]${handle},5)`],{encoding:'utf8'});
      await delay(500);
      assert.equal(nativeVisible(),true,'The isolated window did not restore');
      await until(()=>evaluate('$("#macroTaskList").textContent.includes("QA interval")'),'Scheduled task did not appear');
      await evaluate('[...$("#macroTaskList").querySelectorAll("button")].find(b=>b.textContent.includes("QA interval")).dispatchEvent(new MouseEvent("contextmenu",{bubbles:true}))');
      await evaluate('[...$("#ctx").querySelectorAll("button")].find(b=>b.textContent.includes("Remove task")).click()');
      await until(()=>evaluate('$("#fileChoiceDlg").open'),'Task removal confirmation did not open');
      await evaluate('$("#fileChoiceActions button:last-child").click()');
      await until(()=>evaluate('invoke("list_macro_tasks").then(rows=>!rows.some(r=>r.id==="QA interval"))'),'Scheduled task removal failed');
      await select('LabSQLite');
      const joinSql=await readFile(join(base,'05-join-veqsql-and-labsqlite.sql'),'utf8');
      await submit(joinSql);
      const outcome=await evaluate('curTab().outcomes[0]');
      assert.equal(outcome.status,'ok',outcome.message);
      assert.equal(outcome.result.rows.length,2*(2+scheduledRuns));
      assert.deepEqual(outcome.result.rows.map(row=>Number(row[4].v)),Array(2*(2+scheduledRuns)).fill(0));
      const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'lab-macro-joined.png'),Buffer.from(shot.data,'base64'));
      await evaluate('$("#macroQueryNew").click()');
      assert.equal(await evaluate('curTab().kind'), 'sql');
      await evaluate('curTab().title="Sidebar Test"; editor.value="SELECT 42"; editor.dispatchEvent(new Event("input",{bubbles:true})); document.querySelector("#editorTabs .etab.active .tab-menu").click()');
      assert.match(await evaluate('$("#ctx").textContent'),/Pin|Unpin/);
      await evaluate('[...$("#ctx").querySelectorAll("button")].find(b=>b.textContent.includes("Register as macro query")).click()');
      assert.equal(await evaluate('$("#macroQueryNameDlg").open'),false);
      await until(()=>evaluate('$("#macroQuerySidebarList").textContent.includes("Sidebar Test")'),'Registered query was not added to the sidebar');
      await evaluate('[...$("#macroQuerySidebarList").querySelectorAll("button")].find(b=>b.textContent==="Sidebar Test").dispatchEvent(new MouseEvent("contextmenu",{bubbles:true}))');
      await evaluate('[...$("#ctx").querySelectorAll("button")].find(b=>b.textContent.includes("Rename query")).click()');
      await until(()=>evaluate('$("#macroQueryNameDlg").open'),'Query rename dialog did not open');
      await evaluate('$("#macroQueryNewName").value="Sidebar Renamed"; $("#macroQueryNameSave").click()');
      await until(()=>evaluate('invoke("list_macro_queries").then(q=>q.some(x=>x.name==="Sidebar Renamed" && x.sql==="SELECT 42") && !q.some(x=>x.name==="Sidebar Test"))'),'Query rename did not preserve the SQL');
      await until(()=>evaluate('[...$("#macroQuerySidebarList").querySelectorAll("button")].some(b=>b.textContent==="Sidebar Renamed")'),'Renamed query did not appear in the sidebar');

      await evaluate('editor.value="SELECT 43"; editor.dispatchEvent(new Event("input",{bubbles:true})); globalThis.qaQueryBeforeUpdate=[...$("#macroQuerySidebarList").querySelectorAll("button")].find(b=>b.textContent==="Sidebar Renamed"); qaQueryBeforeUpdate.dispatchEvent(new MouseEvent("contextmenu",{bubbles:true}))');
      await evaluate('[...$("#ctx").querySelectorAll("button")].find(b=>b.textContent.includes("Update from current SQL")).click()');
      await until(()=>evaluate('$("#fileChoiceDlg").open'),'Update confirmation did not open');
      await evaluate('$("#fileChoiceActions button:last-child").click()');
      await until(()=>evaluate('invoke("list_macro_queries").then(q=>q.some(x=>x.name==="Sidebar Renamed" && x.sql==="SELECT 43"))'),'Registered query update failed');
      await until(()=>evaluate('[...$("#macroQuerySidebarList").querySelectorAll("button")].some(b=>b.textContent==="Sidebar Renamed" && b!==qaQueryBeforeUpdate)'),'Updated query sidebar did not refresh');
      await evaluate('[...$("#macroQuerySidebarList").querySelectorAll("button")].find(b=>b.textContent==="Sidebar Renamed").dispatchEvent(new MouseEvent("contextmenu",{bubbles:true}))');
      await evaluate('[...$("#ctx").querySelectorAll("button")].find(b=>b.textContent.includes("Delete registration")).click()');
      await until(()=>evaluate('$("#fileChoiceDlg").open'),'Delete confirmation did not open');
      await evaluate('$("#fileChoiceActions button:last-child").click()');
      try { await until(()=>evaluate('!$("#macroQuerySidebarList").textContent.includes("Sidebar Renamed")'),'Registered query deletion failed'); }
      catch(error) {
        const detail=await evaluate('(async()=>({listed:$("#macroQuerySidebarList").textContent,status:$("#macroQuerySidebarStatus").textContent,dialog:$("#fileChoiceDlg").open,queries:await invoke("list_macro_queries")}))()');
        throw new Error(`${error.message}: ${JSON.stringify(detail)}`);
      }
      const links=await evaluate('invoke("list_macro_file_links")');
      const macroLink=links.find(link=>link.path.endsWith('MacroSmoke.vqm'));
      assert.ok(macroLink?.available);
      const macroBeforeRename=await readFile(macroLink.path);
      await evaluate('$("#macroFileSidebarList button").dispatchEvent(new MouseEvent("contextmenu",{bubbles:true}))');
      await evaluate('[...$("#ctx").querySelectorAll("button")].find(b=>b.textContent.includes("Rename macro display name")).click()');
      await until(()=>evaluate('$("#macroQueryNameDlg").open'),'Macro display rename dialog did not open');
      await evaluate('$("#macroQueryNewName").value="Lab Macro Display"; $("#macroQueryNameSave").click()');
      await until(()=>evaluate('invoke("list_macro_file_links").then(files=>files.some(f=>f.label==="Lab Macro Display"))'),'Macro display rename was not saved');
      assert.deepEqual(await readFile(macroLink.path),macroBeforeRename);
      const renameShot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'macro-sidebar-renamed.png'),Buffer.from(renameShot.data,'base64'));
      await rename(macroLink.path,join(reportDir,'MacroSmoke-moved.vqm'));
      await evaluate('VeqSqlMacroQuerySidebar.refreshFiles()');
      assert.match(await evaluate('$("#macroFileSidebarList").textContent'),/⚠.*Lab Macro Display/);
      assert.match(await evaluate('$("#macroFileSidebarList button").title'),/File not found/);
      const missingShot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'macro-link-missing.png'),Buffer.from(missingShot.data,'base64'));
      await evaluate('setLanguage("ja"); VeqSqlMacroQuerySidebar.refreshFiles()');
      assert.match(await evaluate('$("#macroFileSidebarList button").title'),/ファイルが見つかりません/);
      await evaluate('$("#macroFileSidebarList button").click()');
      await until(()=>evaluate('$("#macroFileSidebarStatus").textContent.includes("ファイルが見つかりません")'),'Missing macro link did not explain the failed open');
      const missingJa=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'macro-link-missing-ja.png'),Buffer.from(missingJa.data,'base64'));
      await evaluate('$("#macroFileNew").click()');
      assert.equal(await evaluate('curTab().kind'),'macro');
      // Exercise the same event used by the tray's Exit item. This does not
      // claim that the native menu itself was clicked.
      await evaluate('setTimeout(()=>{void T.event.emit("tray-exit-request")},100); true');
      await until(()=>{try{process.kill(pid,0);return false;}catch(error){if(error.code==='ESRCH')return true;throw error;}},'The tray exit event did not terminate the isolated process',30);
    });
    return;
  }
  if (mode === 'macro-task-reopen') {
    await runCase('Scheduled task survives application restart and runs again', async()=>{
      await until(()=>evaluate('invoke("list_macro_tasks").then(rows=>rows.some(r=>r.id==="QA interval" && r.interval_seconds===60))'),'Task was not retained after restart');
      const before=await evaluate('invoke("list_macro_history").then(rows=>rows.filter(r=>r.macro_id==="Lab SQLite Snapshot" && r.status==="succeeded").length)');
      await until(()=>evaluate('invoke("list_macro_history").then(rows=>rows.filter(r=>r.macro_id==="Lab SQLite Snapshot" && r.status==="succeeded").length)').then(n=>n>before),'Scheduled task did not run after restart',100);
      await evaluate('invoke("remove_macro_task",{id:"QA interval"})');
      await until(()=>evaluate('invoke("list_macro_tasks").then(rows=>rows.length===0)'),'Task removal after restart failed');
      const pid=Number(childPid); assert.ok(Number.isSafeInteger(pid) && pid>0);
      await evaluate('setTimeout(()=>{void T.event.emit("tray-exit-request")},100); true');
      await until(()=>{try{process.kill(pid,0);return false;}catch(error){if(error.code==='ESRCH')return true;throw error;}},'Reopened process did not exit',30);
    });
    return;
  }
  if (mode === 'macro-execution-smoke' || mode === 'macro-advanced-smoke' || mode === 'macro-connection-smoke' || mode === 'macro-concurrent-smoke' || mode === 'macro-concurrent-failure' || mode === 'macro-timeout-smoke' || mode === 'macro-crash-seed' || mode === 'macro-save-crash-seed') {
    const advanced=mode === 'macro-advanced-smoke';
    const connectionTest=mode === 'macro-connection-smoke';
    const concurrent=mode === 'macro-concurrent-smoke' || mode === 'macro-concurrent-failure';
    const concurrentFailure=mode === 'macro-concurrent-failure';
    const crashSmoke=mode === 'macro-crash-seed';
    const saveCrashSmoke=mode === 'macro-save-crash-seed';
    const timeoutSmoke=mode === 'macro-timeout-smoke' || crashSmoke;
    await runCase(timeoutSmoke ? 'Stop a SQLite macro after the 120-second query timeout' : advanced ? 'Import CSV and Excel, compare changes, export safely, and reject modified macro' : connectionTest ? 'Reject a changed connection after macro approval' : concurrent ? 'Keep the result visible after editing a running macro' : 'Approve and execute an isolated SQLite macro, then reject a modified file', async () => {
      await until(()=>evaluate('globalThis.VeqSqlMacroTabs?.enabled === true'), 'Pro macro controls did not become available');
      if(connectionTest) {
        const {id}=JSON.parse(await readFile(join(reportDir,'credential-test-id.json'),'utf8'));
        assert.match(id,/^[0-9a-f-]{36}$/);
        await evaluate(`(async()=>{const base=S.conns.find(c=>c.name==="LabSQLite"); globalThis.qaConnection={...base,id:${JSON.stringify(id)},name:"SmokeProfile"}; await invoke("save_connection",{config:qaConnection,password:"VeqSQL-Test-Password-Before"});})()`);
      }
      const querySql=timeoutSmoke ? 'WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000000) SELECT count(*) AS total FROM n' : concurrent ? 'WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<10000000) SELECT SUM('+ (concurrentFailure ? 'CASE WHEN x=10000000 THEN abs(-9223372036854775808) ELSE x END' : 'x') +') AS total FROM n' : mode === 'macro-execution-smoke' ? "SELECT id, CASE WHEN id=1 THEN 'NULL' || char(10) || 'tail' ELSE label END AS label FROM smoke_items ORDER BY id" : 'SELECT id, label FROM smoke_items ORDER BY id';
      await evaluate('setLanguage("en"); invoke("create_macro_query",{name:"Smoke Query",sql:'+JSON.stringify(querySql)+'})');
      const macroPath=await evaluate('(async()=>{const files=await invoke("recent_files"); if(files.length!==1) throw Error("Unexpected fixture history"); const file=await invoke("choose_recent_file",{index:0,expectedPath:files[0]}); await openSelectedFiles([file]); return files[0];})()');
      assert.ok(macroPath.toLowerCase().startsWith(join(reportDir,'demo-fixture').toLowerCase()), 'Macro file is outside the dedicated fixture');
      assert.equal(await evaluate('curTab().kind'),'macro');
      if (mode === 'macro-execution-smoke') {
        await evaluate('VeqSqlMacroQuerySidebar.refresh();VeqSqlMacroQuerySidebar.refreshFiles()');
        await until(()=>evaluate('$("#macroQuerySidebarList").textContent.includes("Smoke Query") && $("#macroFileSidebarList button")'),'Macro sidebar fixtures did not load');
        for(const kind of ['query','file']) {
          await evaluate(`(()=>{const button=${kind==='query'?'[...$("#macroQuerySidebarList").querySelectorAll("button")].find(b=>b.textContent==="Smoke Query")':'$("#macroFileSidebarList button")'};button.dispatchEvent(new MouseEvent("contextmenu",{bubbles:true}));const label=SafeSqlI18n.translate(${JSON.stringify(kind==='query'?'macro_query_rename':'macro_file_rename')});[...$("#ctx").querySelectorAll("button")].find(b=>b.textContent.includes(label)).click();})()`);
          await until(()=>evaluate('$("#macroQueryNameDlg").open'),'Rename dialog did not open');
          await evaluate('$("#macroQueryNewName").value=" ";$("#macroQueryNameSave").click();$("#macroQueryNewName").value="QA 業務 <raw>"');
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            const result=await evaluate(`(()=>{$("#languageSelect").value=${JSON.stringify(language)};$("#languageSelect").dispatchEvent(new Event("change"));return {title:$("#macroQueryNameTitle").textContent,expected:SafeSqlI18n.translate(${JSON.stringify(kind==='query'?'macro_query_rename':'macro_file_rename')}),error:$("#macroQueryNameStatus").textContent,expectedError:SafeSqlI18n.translate("macro_query_error"),name:$("#macroQueryNewName").value,open:$("#macroQueryNameDlg").open};})()`);
            assert.equal(result.title,result.expected,kind+': '+language);assert.equal(result.error,result.expectedError,kind+': '+language);assert.equal(result.name,'QA 業務 <raw>');assert.equal(result.open,true);
          }
          await evaluate('$("#macroQueryNameCancel").click();$("#languageSelect").value="en";$("#languageSelect").dispatchEvent(new Event("change"))');
        }
        await evaluate('$("#macroTaskNew").click()');
        await until(()=>evaluate('$("#macroTaskDlg").open'),'Task dialog did not open');
        await evaluate('$("#macroTaskName").value="QA 業務";$("#macroScheduleType").value="weekly";$("#macroScheduleType").dispatchEvent(new Event("change"));$("#macroScheduleDate").value="";$("#macroScheduleTime").value="";$("#macroTaskForm").dispatchEvent(new Event("submit",{bubbles:true,cancelable:true}));');
        for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const result=await evaluate(`(()=>{$("#languageSelect").value=${JSON.stringify(language)};$("#languageSelect").dispatchEvent(new Event("change"));return {message:$("#macroTaskFormStatus").textContent,expected:SafeSqlI18n.translate("macro_schedule_required"),name:$("#macroTaskName").value,frequency:$("#macroScheduleType").value,open:$("#macroTaskDlg").open};})()`);
          assert.equal(result.message,result.expected,language);assert.equal(result.name,'QA 業務');assert.equal(result.frequency,'weekly');assert.equal(result.open,true);
        }
        await evaluate('$("#macroTaskCancel").click();setLanguage("en")');
      }
      if (advanced) {
        await evaluate('(async()=>{const base=S.conns.find(c=>c.name==="LabSQLite"); await invoke("save_connection",{config:{...base,id:crypto.randomUUID(),name:"UnsupportedTest",kind:"postgres",host:"127.0.0.1",port:1,database:"test",user:"test"},password:null}); globalThis.savedMacroText=editor.value; editor.value=editor.value.replace("use connection \\\"LabSQLite\\\"","use connection \\\"UnsupportedTest\\\""); editor.dispatchEvent(new Event("input",{bubbles:true}));})()');
        assert.ok((await evaluate('editor.value')).includes('use connection "UnsupportedTest"'),'Fixture connection was not changed');
        for(const [language,expected] of [['en','This connection is not supported for macro execution'],['ja','この接続先はマクロ実行に未対応です']]) {
          await evaluate(`setLanguage(${JSON.stringify(language)}); $("#macroTabValidate").click()`);
          await until(()=>evaluate(`curTab().macroOutput?.includes(${JSON.stringify(expected)})`),`Unsupported connection warning missing in ${language}`,45);
          const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
          await writeFile(join(reportDir,`macro-unsupported-connection-${language}.png`),Buffer.from(shot.data,'base64'));
        }
        await evaluate('editor.value=savedMacroText; editor.dispatchEvent(new Event("input",{bubbles:true})); setLanguage("en")');
      }
      await evaluate('$("#macroTabValidate").click()');
      await until(()=>evaluate('curTab().macroOutput?.includes("Smoke Query") && curTab().macroOutput?.includes('+JSON.stringify(connectionTest?'SmokeProfile':'LabSQLite')+')'), 'Macro validation did not show its dependencies');
      if (advanced) {
        const details=await evaluate('curTab().macroOutput');
        for(const expected of ['inventory.csv','inventory.xlsx','SmokeCsv','SmokeExcel','MacroSmokeResult','fixed-report.xlsx','macro-errors.log']) assert.ok(details.includes(expected),expected);
        for(const expected of ['Encoding: utf8','Delimiter: ","','Use first row as headers: Yes','Column types (left to right): text, integer']) assert.ok(details.includes(expected),expected);
        await evaluate('$("#languageSelect").value="ja"; $("#languageSelect").dispatchEvent(new Event("change")); $("#macroTabValidate").click()');
        await until(()=>evaluate('curTab().macroOutput?.includes("CSV取込") && curTab().macroOutput?.includes("外部DBへの更新は行いません")'), 'Japanese operation summary did not appear');
        for(const expected of ['文字コード: utf8','区切り文字: ","','先頭行を見出しに使用: はい','列の型（左から順）: text, integer']) assert.ok((await evaluate('curTab().macroOutput')).includes(expected),expected);
        await evaluate('document.activeElement?.blur(); new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
        const validation=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'macro-validation-summary-ja.png'),Buffer.from(validation.data,'base64'));
        await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change")); $("#macroTabValidate").click()');
        await until(()=>evaluate('curTab().macroOutput?.includes("CSV import") && curTab().macroOutput?.includes("External databases are not modified")'), 'English operation summary did not appear');
      }
      if (mode === 'macro-execution-smoke') {
        await until(()=>evaluate('curTab().macroOutput?.includes("today and now use UTC")'), 'Macro validation timezone did not settle');
        assert.match(await evaluate('curTab().macroOutput'),/execution-time columns are included/);
        assert.match(await evaluate('curTab().macroOutput'),/today and now use UTC/);
        await evaluate('$("#languageSelect").value="ja"; $("#languageSelect").dispatchEvent(new Event("change"))');
        await until(()=>evaluate('curTab().macroOutput?.includes("実行時刻の追加列も比較対象") && curTab().macroOutput?.includes("today・nowの基準: UTC")'), 'Japanese timestamp comparison warning or timezone did not appear');
        assert.match(await evaluate('curTab().macroOutput'),/today・nowの基準: UTC/);
        await evaluate('document.activeElement?.blur(); new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
        const png=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'macro-timestamp-compare-ja.png'),Buffer.from(png.data,'base64'));
        await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change"))');
        await until(()=>evaluate('curTab().macroOutput?.includes("execution-time columns are included")'), 'English timestamp comparison warning did not reappear');
      }
      if (advanced) {
        const csvPath=join(reportDir,'demo-fixture','inventory.csv');
        const originalCsv=await readFile(csvPath);
        try {
          await writeFile(csvPath,'code,quantity,amount\n001,not-a-number,10.5\n');
          await evaluate('setLanguage("ja"); $("#macroTabApprove").click()');
          await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("2行目、2列目")'), 'Japanese import position did not appear',45);
          assert.equal(await evaluate('$("#fileChoiceDlg").open'),false,'Invalid data reached the approval dialog');
          await evaluate('document.activeElement?.blur(); new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
          const japanese=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
          await writeFile(join(reportDir,'macro-import-error-ja.png'),Buffer.from(japanese.data,'base64'));
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {text:curTab().macroOutput,expected:SafeSqlI18n.translate('macro_import_preview_position',{row:'2',column:'2'})};})()`);
            assert.equal(view.text,view.expected,language+': import error');
            assert.doesNotMatch(view.text,/not-a-number|inventory\.csv/,language+': private input must not be shown');
          }
          await evaluate('setLanguage("en")');
          await evaluate('$("#macroTabApprove").click()');
          await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("row 2, column 2")'), 'Invalid import did not identify the data position',45);
          assert.equal(await evaluate('$("#fileChoiceDlg").open'),false,'Invalid data reached the approval dialog');
          assert.doesNotMatch(await evaluate('curTab().macroOutput'),/not-a-number|inventory\.csv/);
          await evaluate('document.activeElement?.blur(); new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
          const png=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
          await writeFile(join(reportDir,'macro-import-error-en.png'),Buffer.from(png.data,'base64'));
          await writeFile(csvPath,'x'.repeat(1025)+',quantity,amount\n001,7,10.5\n');
          for(const [language,expected] of [['en','An import column name is too long'],['ja','取込ファイルの列名が長すぎます']]) {
            await evaluate(`setLanguage(${JSON.stringify(language)}); $("#macroTabApprove").click()`);
            await until(()=>evaluate(`!curTab().macroBusy && curTab().macroOutput?.includes(${JSON.stringify(expected)})`),`Oversized column name was not rejected in ${language}`,45);
            assert.equal(await evaluate('$("#fileChoiceDlg").open'),false);
            const image=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
            await writeFile(join(reportDir,`macro-column-limit-${language}.png`),Buffer.from(image.data,'base64'));
          }
          await evaluate('setLanguage("en")');
        } finally { await writeFile(csvPath,originalCsv); }
        const excelPath=join(reportDir,'demo-fixture','inventory.xlsx');
        const originalExcel=await readFile(excelPath);
        try {
          await writeFile(excelPath,await readFile(join(reportDir,'demo-fixture','inventory-long-header.xlsx')));
          for(const [language,expected] of [['en','An import column name is too long'],['ja','取込ファイルの列名が長すぎます']]) {
            await evaluate(`setLanguage(${JSON.stringify(language)}); $("#macroTabApprove").click()`);
            await until(()=>evaluate(`!curTab().macroBusy && curTab().macroOutput?.includes(${JSON.stringify(expected)})`),`Oversized Excel column was not rejected in ${language}`,45);
            assert.equal(await evaluate('$("#fileChoiceDlg").open'),false);
            const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
            await writeFile(join(reportDir,`macro-excel-column-limit-${language}.png`),Buffer.from(shot.data,'base64'));
          }
        } finally { await writeFile(excelPath,originalExcel); }
        await evaluate('setLanguage("en")');
        try {
          await writeFile(csvPath,'code,quantity,amount\n"a\tb\nc",7,10.5\n');
          await evaluate('$("#macroTabApprove").click()');
          await until(()=>evaluate('$("#fileChoiceDlg").open'),'Quoted CSV preview did not open',45);
          assert.ok((await evaluate('$("#fileChoiceView").textContent')).includes('"a\\tb\\nc"'),'Control characters were not escaped inside the preview cell');
          await evaluate(`(()=>{const box=$("#fileChoiceView"), text=box.querySelectorAll(".choice-notice").item(box.querySelectorAll(".choice-notice").length-1).firstChild, index=text.textContent.indexOf('"a\\\\tb\\\\nc"'); const range=document.createRange(); range.setStart(text,index);range.setEnd(text,index+9);box.scrollTop+=range.getBoundingClientRect().top-box.getBoundingClientRect().top-120;})()`);
          const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
          await writeFile(join(reportDir,'macro-quoted-import-preview-en.png'),Buffer.from(shot.data,'base64'));
          await evaluate('$("#fileChoiceActions button:first-child").click()');
          await until(()=>evaluate('!$("#fileChoiceDlg").open && !curTab().macroBusy'),'Quoted preview cancellation did not complete');
        } finally { await writeFile(csvPath,originalCsv); }
      }
      if (advanced) {
        await evaluate('$("#languageSelect").value="ja"; $("#languageSelect").dispatchEvent(new Event("change")); $("#macroTabApprove").click()');
        await until(()=>evaluate('$("#fileChoiceDlg").open'), 'Japanese approval preview did not open',45);
        assert.equal(await evaluate('$("#fileChoiceView").scrollTop'),0,'A previous preview scroll position hid the next notice');
        const japaneseReview=await evaluate('$("#fileChoiceView").textContent');
        assert.match(japaneseReview,/ファイル内容全体は承認で固定されません/);
        assert.match(japaneseReview,/2行 × 2列/);
        assert.equal(await evaluate(`(()=>{const box=$("#fileChoiceView"), text=box.querySelectorAll(".choice-notice")[1].firstChild, start=text.textContent.indexOf("ファイル内容全体は承認で固定されません"); const range=document.createRange(); range.setStart(text,start); range.setEnd(text,start+"ファイル内容全体は承認で固定されません".length); const clip=box.getBoundingClientRect(); return [...range.getClientRects()].every(rect=>rect.top>=clip.top && rect.bottom<=clip.bottom);})()`),true,'Import warning is not visible without scrolling');
        await evaluate('document.activeElement?.blur(); new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
        const japaneseApproval=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'macro-approval-ja.png'),Buffer.from(japaneseApproval.data,'base64'));
        await evaluate('$("#fileChoiceActions button:first-child").click()');
        await until(()=>evaluate('!$("#fileChoiceDlg").open && !curTab().macroBusy'), 'Japanese approval cancellation did not complete');
        await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change"))');
      }
      await evaluate('$("#macroTabApprove").click()');
      await until(()=>evaluate('$("#fileChoiceDlg").open'), 'Approval preview did not open');
      const reviewed=await evaluate('$("#fileChoiceView").textContent');
      assert.ok(reviewed.includes(querySql));
      assert.match(reviewed,/MacroSmokeResult/);
      if (advanced) {
        for (const expected of ['inventory.csv','inventory.xlsx','SmokeCsv','SmokeExcel','00123','fixed-report.xlsx','macro-errors.log']) assert.ok(reviewed.includes(expected),expected);
        assert.match(reviewed,/Approval does not lock the entire file contents/);
        assert.match(reviewed,/2 rows × 2 columns/);
        const png=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'macro-approval.png'),Buffer.from(png.data,'base64'));
      }
      if (mode === 'macro-execution-smoke') {
        // Simulate a second window changing settings while this review is open.
        await evaluate('invoke("set_macro_timezone",{timezone:"Asia/Tokyo"})');
        await evaluate('$("#fileChoiceActions button:last-child").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Registration failed")'), 'Changed time zone did not cancel the pending approval',45);
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && /not registered/i.test(curTab().macroOutput || "")'), 'The rejected review unexpectedly created an approval',45);
        await evaluate('invoke("set_macro_timezone",{timezone:"UTC"})');
        await evaluate('$("#macroTabApprove").click()');
        await until(()=>evaluate('$("#fileChoiceDlg").open'), 'Fresh approval did not open');
      }
      await evaluate('$("#fileChoiceActions button:last-child").click()');
      await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Registration saved")'), 'Macro approval did not complete',45);
      if (mode === 'macro-execution-smoke') {
        for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {text:curTab().macroOutput,expected:SafeSqlI18n.translate('macro_approved')};})()`);
          assert.ok(view.text.includes(view.expected),language+': approval result');
        }
        await evaluate('setLanguage("en")');
      }
      if (advanced) await evaluate('setLanguage("ja")');
      await evaluate('$("#macroTabRun").click()');
      if(saveCrashSmoke) {
        const {project}=JSON.parse(await readFile(join(reportDir,'macro-test-project.json'),'utf8'));
        assert.match(project,/^veqsql-lab-[a-f0-9]{12}$/);
        const journal=join(process.env.APPDATA,'jp.local.safesql','demo',project,'saved-results.sqlite3-journal');
        await until(async()=>{
          const running=await evaluate('(async()=>{const history=await invoke("list_macro_history");return history.some(h=>h.macro_id==="MacroSmoke" && h.status==="running" && h.stage==="SAVE");})()');
          if(!running) return false;
          try { return (await stat(journal)).size>0; } catch { return false; }
        },'The saved-result transaction did not reach its journal before interruption',20);
        assert.equal(await evaluate('curTab().macroBusy'),true);
        await writeFile(join(reportDir,'macro-crash-ready'),'ready'); return;
      }
      if(timeoutSmoke) {
        const start=Date.now();
        await until(()=>evaluate('(async()=>{const history=await invoke("list_macro_history");return history.some(h=>h.macro_id==="MacroSmoke" && h.status==="running" && h.stage==="QUERY");})()'), 'Long macro did not reach query execution');
        assert.equal(await evaluate('document.querySelector("#btnSettings") !== null'),true,'Application did not respond during execution');
        if (crashSmoke) {
          await delay(500);
          assert.equal(await evaluate('curTab().macroBusy'),true,'The isolated macro finished before the interruption');
          await writeFile(join(reportDir,'macro-crash-ready'),'ready'); return;
        }
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Execution stopped")'),'Macro did not stop after timeout',155);
        const elapsed=Date.now()-start;
        assert.ok(elapsed>=115000 && elapsed<155000,`Unexpected timeout: ${elapsed} ms`);
        const entries=await evaluate('invoke("list_macro_history")');
        const failed=entries.find(e=>e.macro_id==='MacroSmoke' && e.error_code==='QUERY_TIMEOUT');
        assert.ok(failed,'QUERY_TIMEOUT was not recorded');
        assert.ok(!(failed.events||[]).includes('AFTER_TIMEOUT'),'A subsequent step ran');
        await evaluate('newTab("Timeout verification","",SAVED_RESULTS_ID)');
        assert.equal(Number(await scalar("SELECT count(*) FROM sqlite_schema WHERE name='MacroSmokeResult'")),0,'Timed-out result was saved');
        return;
      }
      if(concurrent) {
        await until(()=>evaluate('(async()=>{const history=await invoke("list_macro_history");return history.some(h=>h.macro_id==="MacroSmoke" && h.status==="running" && h.stage==="QUERY");})()'), 'Long macro did not reach query execution');
        if(!concurrentFailure) {
          const approvedBytes=await readFile(macroPath);
          await writeFile(macroPath,Buffer.concat([approvedBytes,Buffer.from('\nlog "UNAPPROVED_ACTION"\n')]));
        }
        await evaluate('editor.value+="\\nchanged while running";editor.dispatchEvent(new Event("input",{bubbles:true}));');
        const expected=concurrentFailure?'Execution stopped':'Run:';
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("before your edits") && curTab().macroOutput?.includes('+JSON.stringify(expected)+')'), 'Completion was lost after editing',60);
        if(!concurrentFailure) {
          assert.equal(await evaluate('(async()=>{const entries=await invoke("list_macro_history");return entries.some(e=>(e.events||[]).includes("UNAPPROVED_ACTION"));})()'),false,'An unapproved instruction executed');
          await evaluate('editor.value=curTab().savedText; editor.dispatchEvent(new Event("input",{bubbles:true})); $("#macroTabRun").click()');
          await until(()=>evaluate('!curTab().macroBusy && /changed/i.test(curTab().macroOutput || "")'),'Externally changed macro was not rejected on the next run',45);
        }
        return;
      }
      await until(()=>evaluate(`!curTab().macroBusy && curTab().macroOutput?.includes(${JSON.stringify(advanced?'実行ID:':'Run:')})`), 'Approved macro did not complete',45);
      assert.match(await evaluate('curTab().macroOutput'),advanced ? /2行/ : /2 rows/);
      if (mode === 'macro-execution-smoke') {
        assert.ok((await evaluate('curTab().macroOutput')).includes('"NULL\\ntail"'),'Multiline result cell was not quoted and escaped');
        const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'macro-result-escaped-en.png'),Buffer.from(shot.data,'base64'));
        const before=await evaluate('(async()=>{const h=await invoke("list_macro_history");return {count:h.length,run:h.find(x=>x.macro_id==="MacroSmoke" && x.status==="skipped" && x.stage==="BASELINE")?.run_id};})()');
        assert.ok(before.run,'Initial comparison baseline was not recorded');
        for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {text:curTab().macroOutput,expected:SafeSqlI18n.translate('macro_run_preview'),font:getComputedStyle($('#macroTabOutput')).fontFamily,body:getComputedStyle(document.body).fontFamily};})()`);
          assert.ok(view.text.includes(view.expected),language+': run output');assert.ok(view.text.includes(before.run),language+': run ID');assert.ok(view.text.includes('"NULL\\ntail"'),language+': raw value');
          if(language==='ar' || language==='hi') assert.notEqual(view.font,view.body,language+': tabular result should keep its font');
        }
        await evaluate('$("#macroTabHistory").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes('+JSON.stringify(before.run)+')'),'History output did not appear');
        for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
          const view=await evaluate(`(()=>{$('#languageSelect').value=${JSON.stringify(language)};$('#languageSelect').dispatchEvent(new Event('change'));return {text:curTab().macroOutput,expected:SafeSqlI18n.translate('macro_status_skipped'),stage:SafeSqlI18n.translate('macro_stage_BASELINE'),font:getComputedStyle($('#macroTabOutput')).fontFamily,body:getComputedStyle(document.body).fontFamily};})()`);
          assert.ok(view.text.includes(view.expected),language+': history status');assert.ok(view.text.includes(view.stage),language+': history stage');assert.ok(view.text.includes(before.run),language+': history run ID');
          if(language==='ar' || language==='hi') assert.equal(view.font,view.body,language+': history should use the UI font');
          if(language==='ja' || language==='ar') {
            const image=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
            await writeFile(join(reportDir,`macro-history-stage-${language}.png`),Buffer.from(image.data,'base64'));
          }
        }
        const after=await evaluate('(async()=>(await invoke("list_macro_history")).length)()');
        assert.equal(after,before.count,'Language changes must not rerun the macro');
        await evaluate('$("#macroTabValidate").click()');
        await until(()=>evaluate('curTab().macroOutput?.includes(SafeSqlI18n.translate("macro_refs_ok"))'),'Validation output did not replace history');
        const fonts=await evaluate('({output:getComputedStyle($("#macroTabOutput")).fontFamily,body:getComputedStyle(document.body).fontFamily,history:$("#macroTabOutput").classList.contains("macro-history-output")})');
        assert.equal(fonts.history,false,'History style remained after validation');assert.notEqual(fonts.output,fonts.body,'Validation output should keep its existing font');
        await evaluate('setLanguage("en")');
      }
      if (advanced) {
        assert.match(await evaluate('curTab().macroOutput'),/結果数: \d+/);
        assert.match(await evaluate('curTab().macroOutput'),/初回のため比較基準を保存/);
        const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'macro-run-success-ja.png'),Buffer.from(shot.data,'base64'));
        await evaluate('setLanguage("en")');
      }
      await evaluate('newTab("Saved result verification","",SAVED_RESULTS_ID);');
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM "MacroSmokeResult"')),2);
      if (advanced) {
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM "SmokeCsv"')),2);
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM "SmokeExcel"')),2);
        assert.equal(await scalar('SELECT code FROM "SmokeCsv" WHERE quantity = 10'),'00123');
      }
      if (mode === 'macro-execution-smoke') {
        assert.ok(reviewed.includes('add column "executed_at" = now'));
        assert.match(reviewed,/execution-time columns are included/);
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM "MacroSmokeResult" WHERE executed_at IS NOT NULL')),2);
        assert.equal(await scalar('SELECT label FROM "MacroSmokeResult" WHERE id=1'),'NULL\ntail','Preview escaping changed the stored result');
      }
      await evaluate('selectTab(S.tabs.findIndex(t=>t.kind==="macro"));');
      if (mode === 'macro-execution-smoke') {
        // Exercise the actual distributed JOIN through VeqSQL's federation
        // path using only the dedicated demo SQLite and saved-result profile.
        const {DatabaseSync:FixtureDatabase}=await import('node:sqlite');
        const fixtureDb=new FixtureDatabase(join(reportDir,'demo-fixture','LabSQLite.sqlite'));
        try {fixtureDb.exec("CREATE TABLE vqs_change(order_id INTEGER PRIMARY KEY,amount_cents INTEGER,note_text TEXT); INSERT INTO vqs_change VALUES(101,1200,'a'),(102,2200,'b')");} finally {fixtureDb.close();}
        await select('LabSQLite');
        await submit("SELECT 'fixture-run' AS __veqsql_run_id, order_id, amount_cents, note_text FROM vqs_change");
        await until(()=>evaluate('$("#gridWrap td.rn")!==null'),'Snapshot result grid did not render');
        await evaluate('$("#gridWrap td.rn").dispatchEvent(new MouseEvent("contextmenu",{bubbles:true,cancelable:true})); [...$("#ctx").querySelectorAll("button")].find(b=>b.textContent.startsWith("Register results in VeqSQL")).click()');
        await evaluate('$("#saveResultName").value="LabMacroChangeHistory"; $("#saveResultForm").requestSubmit()');
        await until(()=>evaluate('$(".saved-tree-scroll")?.textContent.includes("LabMacroChangeHistory")'),'Sample snapshot was not saved');
        const sampleJoin=await readFile('docs/acceptance/macro/current-lab/05-join-veqsql-and-labsqlite.sql','utf8');
        await submit(sampleJoin);
        const joined=await evaluate('curTab().outcomes[0]');
        assert.equal(joined.status,'ok',joined.message);
        assert.equal(joined.result.rows.length,2);
        assert.deepEqual(joined.result.rows.map(row=>Number(row[4].v)),[0,0]);
        await evaluate('selectTab(S.tabs.findIndex(t=>t.kind==="macro"));');
        const {project}=JSON.parse(await readFile(join(reportDir,'macro-test-project.json'),'utf8'));
        assert.match(project,/^veqsql-lab-[a-f0-9]{12}$/);
        const {DatabaseSync}=await import('node:sqlite');
        const registry=new DatabaseSync(join(process.env.APPDATA,'jp.local.safesql','demo',project,'macro-registry.sqlite3'));
        try {
          for(let i=0;i<17;i++) registry.prepare("INSERT INTO macro_registration(id,path,tag) SELECT ?,path,tag FROM macro_registration WHERE id='MacroSmoke'").run(`ShadowMacro${String(i).padStart(2,'0')}`);
          await evaluate('$("#macroTabRevoke").click()');
          await until(()=>evaluate('$("#fileChoiceDlg").open && $("#fileChoiceTitle").textContent.includes("Select approval")'),'Multiple approval selection did not open');
          assert.match(await evaluate('$("#fileChoiceActions").textContent'),/MacroSmoke/);
          assert.match(await evaluate('$("#fileChoiceActions").textContent'),/ShadowMacro00/);
          await evaluate('$("#fileChoiceActions button:last-child").click()');
          await until(()=>evaluate('$("#fileChoiceDlg").open && $("#fileChoiceActions").textContent.includes("ShadowMacro16")'),'Next approval page did not open');
          await evaluate('[...document.querySelectorAll("#fileChoiceActions button")].find(b=>b.textContent.includes("ShadowMacro16")).click()');
          await until(()=>evaluate('$("#fileChoiceDlg").open && $("#fileChoiceMessage").textContent.includes("ShadowMacro16")'),'Selected approval confirmation did not open');
          await evaluate('$("#fileChoiceActions button:last-child").click()');
          await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Approval revoked")'),'Selected approval was not revoked');
          assert.equal(registry.prepare("SELECT COUNT(*) AS n FROM macro_registration WHERE id='ShadowMacro16'").get().n,0);
          assert.equal(registry.prepare("SELECT COUNT(*) AS n FROM macro_registration WHERE id='MacroSmoke'").get().n,1);
        } finally { registry.close(); }
        await evaluate('$("#macroTabRevoke").click()');
        await until(()=>evaluate('$("#fileChoiceDlg").open && $("#fileChoiceTitle").textContent.includes("Select approval")'),'Approval selection did not reopen');
        await evaluate('[...document.querySelectorAll("#fileChoiceActions button")].find(b=>b.textContent.includes("MacroSmoke")).click()');
        await until(()=>evaluate('$("#fileChoiceDlg").open'),'Revocation confirmation did not open');
        assert.match(await evaluate('$("#fileChoiceMessage").textContent'),/MacroSmoke/);
        await evaluate('$("#fileChoiceActions button:first-child").click()');
        await until(()=>evaluate('!$("#fileChoiceDlg").open && !curTab().macroBusy'),'Revocation cancellation did not finish');
        // Keep a genuine approval review pending while a separate revocation
        // proceeds, as if another window still had the old review open.
        await evaluate('(async()=>{globalThis.qaStaleApproval=await invoke("prepare_macro_approval",{fileId:curTab().file.id,name:"MacroSmoke"});})()');
        await evaluate('editor.value="invalid unsaved macro";editor.dispatchEvent(new Event("input",{bubbles:true}));');
        await evaluate('$("#macroTabRevoke").click()');
        await until(()=>evaluate('$("#fileChoiceDlg").open && $("#fileChoiceTitle").textContent.includes("Select approval")'),'Approval selection did not reopen');
        await evaluate('[...document.querySelectorAll("#fileChoiceActions button")].find(b=>b.textContent.includes("MacroSmoke")).click()');
        await until(()=>evaluate('$("#fileChoiceDlg").open && $("#fileChoiceMessage").textContent.includes("MacroSmoke")'),'Revocation confirmation did not reopen');
        await evaluate('$("#fileChoiceActions button:last-child").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Approval revoked")'),'Revocation did not complete');
        const staleResult=await evaluate('(async()=>{try {await invoke("confirm_macro_approval",{token:qaStaleApproval.token});return "accepted";} catch(error) {return String(error);}})()');
        assert.match(staleResult,/changed; review it again/i,'A pending review restored a revoked approval');
        await evaluate('editor.value=curTab().savedText;editor.dispatchEvent(new Event("input",{bubbles:true}));');
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && /not registered/i.test(curTab().macroOutput || "")'),'Revoked macro was allowed to run');
        await evaluate('$("#macroTabApprove").click()');
        await until(()=>evaluate('$("#fileChoiceDlg").open'),'Reapproval after revocation did not open');
        await evaluate('$("#fileChoiceActions button:last-child").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Registration saved")'),'Reapproval after revocation did not finish');
      }
      if (advanced) {
        const {project}=JSON.parse(await readFile(join(reportDir,'macro-test-project.json'),'utf8'));
        assert.match(project,/^veqsql-lab-[a-f0-9]{12}$/);
        const profile=join(process.env.APPDATA,'jp.local.safesql','demo',project);
        const {DatabaseSync}=await import('node:sqlite');
        // Simulate a backwards system-clock adjustment inside this isolated
        // profile without changing the machine clock.
        const comparisonHistory=new DatabaseSync(join(profile,'macro-history.sqlite3'));
        try {
          const baseline=comparisonHistory.prepare("SELECT run_id FROM macro_run WHERE macro_id=? AND status='skipped' AND stage='BASELINE'").get('MacroSmoke');
          assert.ok(baseline,'Initial comparison baseline is missing');
          comparisonHistory.prepare('UPDATE macro_run SET started_at=?, finished_at=? WHERE run_id=?').run('2099-01-01T00:00:00+00:00','2099-01-01T00:00:00+00:00',baseline.run_id);
        } finally { comparisonHistory.close(); }
        const savedDb=new DatabaseSync(join(profile,'saved-results.sqlite3'));
        const csvPath=join(reportDir,'demo-fixture','inventory.csv');
        const originalCsv=await readFile(csvPath);
        const before=savedDb.prepare('SELECT code, quantity FROM "SmokeCsv" ORDER BY code').all();
        try {
          savedDb.exec('CREATE UNIQUE INDEX qa_smoke_csv_unique ON "SmokeCsv"(code)');
          await writeFile(csvPath,'code,quantity,price\nDUP,10,1.00\nDUP,11,2.00\n');
          for(const [language,expected] of [['ja','インデックス・データの重複'],['en','indexes, duplicate values']]) {
            await evaluate(`setLanguage(${JSON.stringify(language)}); $("#macroTabRun").click()`);
            await until(()=>evaluate(`!curTab().macroBusy && curTab().macroOutput?.includes(${JSON.stringify(expected)})`),`Save failure advice did not appear in ${language}`,45);
            assert.deepEqual(savedDb.prepare('SELECT code, quantity FROM "SmokeCsv" ORDER BY code').all(),before,'Failed replacement changed the previous result');
            assert.equal(savedDb.prepare("SELECT COUNT(*) AS n FROM sqlite_schema WHERE type='index' AND name='qa_smoke_csv_unique'").get().n,1);
            const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
            await writeFile(join(reportDir,`macro-save-failure-${language}.png`),Buffer.from(shot.data,'base64'));
          }
        } finally { savedDb.close(); await writeFile(csvPath,originalCsv); await evaluate('setLanguage("en")'); }
        const lockedHistory=new DatabaseSync(join(profile,'macro-history.sqlite3'));
        try {
          lockedHistory.exec('BEGIN EXCLUSIVE');
          for(const [language,expected] of [['en','history could not be recorded'],['ja','実行履歴を記録できなかったため処理を停止しました']]) {
            await evaluate(`setLanguage(${JSON.stringify(language)}); $("#macroTabRun").click()`);
            await until(()=>evaluate(`!curTab().macroBusy && curTab().macroOutput?.includes(${JSON.stringify(expected)})`),`History recording failure was not reported in ${language}`,25);
            const png=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
            await writeFile(join(reportDir,`macro-history-failure-${language}.png`),Buffer.from(png.data,'base64'));
          }
        } finally { lockedHistory.exec('ROLLBACK'); lockedHistory.close(); }
        const emergency=await readdir(join(profile,'macro-emergency'));
        const failureFiles=emergency.filter(name=>/^macro-recording-failed-[a-f0-9]{32}\.log$/.test(name));
        assert.equal(failureFiles.length,2,'Both emergency history records were not written');
        for (const filename of failureFiles) assert.equal(await readFile(join(profile,'macro-emergency',filename),'utf8'),'Macro execution stopped: history recording failed.\n');
        await evaluate('$("#macroTabHistory").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("緊急記録が2件")'),'Retained emergency records were not shown after history recovery',25);
        const historyShot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'macro-emergency-summary-ja.png'),Buffer.from(historyShot.data,'base64'));
        await evaluate('setLanguage("en")');
        await evaluate('newTab("History failure verification","",SAVED_RESULTS_ID)');
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM "MacroSmokeResult"')),2,'A query ran after history recording failed');
        await evaluate('selectTab(S.tabs.findIndex(t=>t.kind==="macro"));');
        const excelPath=join(reportDir,'demo-fixture','inventory.xlsx'), originalExcel=await readFile(excelPath);
        try {
          await writeFile(excelPath,await readFile(join(reportDir,'demo-fixture','inventory-long-header.xlsx')));
          await evaluate('$("#macroTabRun").click()');
          await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Execution stopped")'),'Changed Excel header did not stop the macro',45);
          const entries=await evaluate('invoke("list_macro_history")');
          assert.ok(entries.some(e=>e.macro_id==='MacroSmoke' && e.error_code==='IMPORT_FAILED'),'Import failure was not recorded');
          await evaluate('newTab("Failed import verification","",SAVED_RESULTS_ID)');
          assert.equal(Number(await scalar('SELECT COUNT(*) FROM "SmokeExcel"')),2,'Failed import replaced the Excel result');
          assert.equal(Number(await scalar('SELECT COUNT(*) FROM "MacroSmokeResult"')),2,'A later query ran after import failure');
          await evaluate('selectTab(S.tabs.findIndex(t=>t.kind==="macro"));');
        } finally { await writeFile(excelPath,originalExcel); }
      }
      if (mode === 'macro-execution-smoke') {
        await evaluate('$("#languageSelect").value="ja"; $("#languageSelect").dispatchEvent(new Event("change"));');
        await evaluate('$("#btnSettings").click()');
        await until(()=>evaluate('$("#settingsDlg").open && !$("#settingsSave").disabled && !$("#macroTimezoneSection").hidden'), 'Time-zone settings did not load');
        assert.equal(await evaluate('$("#macroTimezone").value'),'UTC');
        await evaluate('$("#macroTimezone").value="Asia/Tokyo"; document.activeElement?.blur(); new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
        const settingsShot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,'macro-timezone-settings-ja.png'),Buffer.from(settingsShot.data,'base64'));
        await evaluate('$("#settingsForm").dispatchEvent(new Event("submit",{bubbles:true,cancelable:true}));');
        await until(()=>evaluate('!$("#settingsDlg").open'), 'Time-zone setting did not save');
        assert.equal(await evaluate('invoke("get_macro_timezone_settings").then(x=>x.timezone)'),'Asia/Tokyo');
        await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change"));');
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && /changed/i.test(curTab().macroOutput || "")'), 'The previous approval was accepted for a changed time zone',45);
        await evaluate('$("#macroTabApprove").click()');
        await until(()=>evaluate('$("#fileChoiceDlg").open'), 'Time-zone reapproval did not open');
        assert.match(await evaluate('$("#fileChoiceMessage").textContent'),/Asia\/Tokyo/);
        await evaluate('$("#fileChoiceActions button:last-child").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Registration saved")'), 'Time-zone reapproval did not finish',45);
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Run:") && curTab().macroOutput?.includes("Asia/Tokyo")'), 'Approved time-zone execution failed',45);
        // Corrupt only the uniquely named disposable demo profile, never the user's workspace.
        const {project}=JSON.parse(await readFile(join(reportDir,'macro-test-project.json'),'utf8'));
        assert.match(project,/^veqsql-lab-[a-f0-9]{12}$/);
        const {DatabaseSync}=await import('node:sqlite');
        const workspace=new DatabaseSync(join(process.env.APPDATA,'jp.local.safesql','demo',project,'workspace.db'));
        try { workspace.exec("UPDATE macro_settings SET timezone='Invalid/TimeZone' WHERE id=1"); } finally { workspace.close(); }
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("time zone is unavailable")'), 'An invalid time zone was not rejected',45);
        await evaluate('$("#btnSettings").click()');
        await until(()=>evaluate('$("#settingsDlg").open && !$("#macroTimezone").disabled && $("#macroTimezoneStatus").textContent.includes("invalid")'), 'Time-zone recovery did not appear');
        assert.equal(await evaluate('$("#macroTimezone").value'), '');
        assert.equal(await evaluate('$("#settingsSave").disabled'), true,'Recovery selected a zone without user action');
        await evaluate('$("#macroTimezone").value="UTC"; $("#macroTimezone").dispatchEvent(new Event("change")); $("#settingsForm").dispatchEvent(new Event("submit",{bubbles:true,cancelable:true}));');
        await until(()=>evaluate('!$("#settingsDlg").open'), 'Time-zone recovery did not save');
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && /changed/i.test(curTab().macroOutput || "")'), 'Recovery bypassed the approved time zone',45);
        await evaluate('$("#btnSettings").click()');
        await until(()=>evaluate('$("#settingsDlg").open && !$("#settingsSave").disabled'), 'Time-zone settings did not reopen');
        await evaluate('$("#macroTimezone").value="Asia/Tokyo"; $("#settingsForm").dispatchEvent(new Event("submit",{bubbles:true,cancelable:true}));');
        await until(()=>evaluate('!$("#settingsDlg").open'), 'Previously approved time zone did not save');
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Run:") && curTab().macroOutput?.includes("Asia/Tokyo")'), 'Previously approved time zone did not run',45);
        await evaluate('$("#macroTabHistory").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Asia/Tokyo")'), 'History did not show the execution time zone');
        assert.match(await evaluate('curTab().macroOutput'), /Macro time zone: Unknown/, 'Invalid time zone was not recorded as unknown');
        await evaluate('newTab("Time-zone result verification","",SAVED_RESULTS_ID);');
        const stamp=await scalar('SELECT executed_at FROM "MacroSmokeResult" ORDER BY rowid DESC LIMIT 1');
        assert.ok(Math.abs(Date.now()-Date.parse(stamp.replace(' ','T')+'+09:00'))<120000,'Saved timestamp was not Tokyo local time');
        await evaluate('selectTab(S.tabs.findIndex(t=>t.kind==="macro"));');
      }
      if (advanced) {
        const {DatabaseSync}=await import('node:sqlite');
        const source=new DatabaseSync(join(reportDir,'demo-fixture','LabSQLite.sqlite'));
        try {source.exec("UPDATE smoke_items SET label='changed' WHERE id=1");} finally {source.close();}
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Excel file created")'), 'Second macro run did not export Excel',45);
        assert.match(await evaluate('curTab().macroOutput'),/modified: 1/);
        await evaluate('$("#macroTabHistory").click()');
        await until(()=>evaluate('curTab().macroOutput?.includes("Differences found")'), 'Comparison branch was not recorded');
        const exportPath=join(reportDir,'demo-fixture','fixed-report.xlsx');
        const exported=await readFile(exportPath);
        await evaluate('S.kids.delete(pk(SAVED_RESULTS_ID,SAVED_RESULTS_TABLES));');
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Execution stopped")'), 'Existing Excel output was not rejected',45);
        assert.match(await evaluate('curTab().macroOutput'),/Reason: Excel export failed/,'Execution error reason was not displayed');
        const failedRuns=await evaluate('invoke("list_macro_history")');
        const exportFailure=failedRuns.find(entry=>entry.macro_id==='MacroSmoke' && entry.error_code==='EXPORT_FAILED');
        assert.ok(exportFailure?.events?.includes('No differences'),'Clock reversal selected an older comparison baseline');
        assert.equal(failedRuns[0]?.run_id,exportFailure.run_id,'Clock reversal hid the newest run in history');
        assert.equal(await evaluate('Array.isArray(S.kids.get(pk(SAVED_RESULTS_ID,SAVED_RESULTS_TABLES)))'),true,'Saved-result tree did not refresh after failure');
        assert.ok(exported.equals(await readFile(exportPath)),'Existing Excel output was overwritten');
        const externalLog=await readFile(join(reportDir,'demo-fixture','macro-errors.log'),'utf8');
        assert.match(externalLog,/EXPORT_FAILED/);
        assert.doesNotMatch(externalLog,/SELECT|smoke_items|changed/);
        await evaluate('newTab("Retained results verification","",SAVED_RESULTS_ID);');
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM "MacroSmokeResult"')),6);
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM "SmokeCsv"')),2);
        await evaluate('selectTab(S.tabs.findIndex(t=>t.kind==="macro"));');
        await evaluate('$("#macroTabHistory").click()');
        await until(()=>evaluate('curTab().macroOutput?.includes("EXPORT_FAILED") || curTab().macroOutput?.includes("Excel")'), 'Export failure was not recorded');
      }
      await evaluate('$("#macroTabHistory").click()');
      await until(()=>evaluate('curTab().macroOutput?.includes("MacroSmoke")'), 'Macro execution history did not appear');
      if(connectionTest) {
        assert.doesNotMatch(reviewed,/VeqSQL-Test-Password/);
        await evaluate('invoke("save_connection",{config:qaConnection,password:"VeqSQL-Test-Password-After"})');
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("Run:")'),'Password-only change invalidated the approval',45);
        assert.doesNotMatch(await evaluate('curTab().macroOutput'),/VeqSQL-Test-Password/);
        const history=await evaluate('invoke("list_macro_history")');
        assert.doesNotMatch(JSON.stringify(history),/VeqSQL-Test-Password/);
        await evaluate('invoke("save_connection",{config:{...qaConnection,read_only:!qaConnection.read_only},password:null})');
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && /changed/i.test(curTab().macroOutput || "")'), 'Changed connection was not rejected',45);
        await evaluate('invoke("save_connection",{config:qaConnection,password:null})');
      }
      const originalSql=querySql;
      const changedSql=originalSql+' LIMIT 1';
      await evaluate(`invoke("update_macro_query",{name:"Smoke Query",expected:${JSON.stringify(originalSql)},sql:${JSON.stringify(changedSql)}})`);
      await evaluate('$("#macroTabRun").click()');
      await until(()=>evaluate('!curTab().macroBusy && /changed/i.test(curTab().macroOutput || "")'), 'Changed registered query was not rejected',45);
      await evaluate(`invoke("update_macro_query",{name:"Smoke Query",expected:${JSON.stringify(changedSql)},sql:${JSON.stringify(originalSql)}})`);
      if (advanced) {
        await evaluate('VeqSqlMacroQuerySidebar.refresh()');
        await until(()=>evaluate('[...$("#macroQuerySidebarList").querySelectorAll("button")].some(b=>b.textContent==="Smoke Query")'),'Registered query did not appear');
        await evaluate('[...$("#macroQuerySidebarList").querySelectorAll("button")].find(b=>b.textContent==="Smoke Query").dispatchEvent(new MouseEvent("contextmenu",{bubbles:true}))');
        await evaluate('[...$("#ctx").querySelectorAll("button")].find(b=>b.textContent.includes(SafeSqlI18n.translate("macro_query_delete"))).click()');
        await until(()=>evaluate('$("#fileChoiceDlg").open'),'Query deletion confirmation did not appear');
        assert.match(await evaluate('$("#fileChoiceMessage").textContent'),/Macros using this query cannot run/);
        await evaluate('$("#fileChoiceActions button:last-child").click()');
        await until(()=>evaluate('invoke("list_macro_queries").then(q=>!q.some(x=>x.name==="Smoke Query"))'),'Query deletion did not complete');
        await evaluate('$("#macroTabRun").click()');
        await until(()=>evaluate('!curTab().macroBusy && curTab().macroOutput?.includes("registered query referenced by this macro was not found")'),'Deleted query did not stop execution',45);
        await evaluate(`invoke("create_macro_query",{name:"Smoke Query",sql:${JSON.stringify(originalSql)}})`);
      }
      const original=await readFile(macroPath);
      await writeFile(macroPath,Buffer.concat([original,Buffer.from('\n')]));
      await evaluate('$("#macroTabRun").click()');
      await until(()=>evaluate('!curTab().macroBusy && /changed|approval/i.test(curTab().macroOutput || "")'), 'Modified macro was not rejected',45);
      if (advanced) {
        await evaluate('invoke("create_macro_query",{name:"Large Test Query",sql:"SELECT 1"+" ".repeat(262136)})');
        const largeSource='veqsql-macro 2\nmacro "Large Macro"\nuse connection "LabSQLite"\n'+'rows = query "Large Test Query"\n'.repeat(64);
        await writeFile(macroPath,largeSource,'utf8');
        const error=await evaluate('(async()=>{try{await invoke("prepare_macro_approval",{fileId:curTab().file.id,name:"Large Macro"});return "unexpected success";}catch(e){return String(e);}})()');
        assert.equal(error,'Registered queries exceed the macro size limit');
        await evaluate('(async()=>{const tab=curTab(), loaded=await invoke("read_text_file",{id:tab.file.id,encoding:null}); const text=loaded.text.replace(/\\r\\n/g,"\\n"); Object.assign(tab,{sql:text,savedText:text,encoding:loaded.encoding,bom:loaded.bom,eol:loaded.eol,file:{...tab.file,...loaded}}); loadEditor();})()');
        for (const [language,expected] of [["en","Referenced queries exceed the 16 MiB total limit"],["ja","参照するクエリの合計が16 MiBを超えています"]]) {
          await evaluate(`setLanguage(${JSON.stringify(language)}); $("#macroTabApprove").click()`);
          await until(()=>evaluate(`!curTab().macroBusy && curTab().macroOutput?.includes(${JSON.stringify(expected)})`), `Limit explanation did not appear in ${language}`,45);
          assert.equal(await evaluate('$("#fileChoiceDlg").open'),false);
          const png=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
          await writeFile(join(reportDir,`macro-query-limit-${language}.png`),Buffer.from(png.data,'base64'));
        }
      }
    });
    return;
  }
  if (mode === 'macro-editor-smoke') {
    await runCase('Macro tabs validate independently of SQL and preserve editor state', async () => {
      await until(() => evaluate('globalThis.VeqSqlMacroTabs?.enabled === true && !$("#btnMacroEditor").hidden'), 'Pro macro controls did not become available');
      await call('Emulation.setDeviceMetricsOverride', {width:1440,height:900,deviceScaleFactor:1,mobile:false});
      await evaluate('setLanguage("ja"); $("#btnMacroEditor").click();');
      assert.equal(await evaluate('curTab().kind'), 'macro');
      assert.match(await evaluate('editor.placeholder'),/マクロ/);
      assert.match(await evaluate('editor.placeholder'),/veqsql-macro 2/);
      assert.equal(await evaluate('editor.value'),'');
      if (process.env.VEQSQL_MACRO_SAMPLES_DIR) {
        const names=['sample-sqlite.vqm','sample-sqlite-append.vqm','sample-timestamp.vqm','sample-csv-import.vqm','sample-excel-import.vqm','sample-compare.vqm','sample-excel-export.vqm','sample-error-log.vqm'];
        const prefix=process.env.VEQSQL_MACRO_SAMPLES_DIR.replaceAll('\\','/')+'/';
        for (const language of ['ja','en']) {
          await evaluate(`setLanguage(${JSON.stringify(language)})`);
          for (const name of names) {
            const source=(await readFile(join(process.env.VEQSQL_MACRO_SAMPLES_DIR,name),'utf8')).replaceAll('C:/CHANGE_ME/',prefix).replaceAll('C:/VeqSQL-Macro-Sample/',prefix);
            await evaluate(`editor.value=${JSON.stringify(source)}; editor.dispatchEvent(new Event('input',{bubbles:true})); curTab().macroOutput='PENDING'; $("#macroTabValidate").click()`);
            await until(()=>evaluate('curTab().macroOutput !== "PENDING"'),`${language}: ${name} did not validate`);
            assert.equal(await evaluate('curTab().macroErrorLine'),null,`${language}: ${name} has an error line`);
          }
        }
        await evaluate('editor.value=""; editor.dispatchEvent(new Event("input",{bubbles:true}));');
      }
      for(const [language,expected] of [['ja','マクロの使い方'],['en','Using macros']]) {
        for(const theme of ['light','dark']) {
          await evaluate(`setLanguage(${JSON.stringify(language)}); setTheme(${JSON.stringify(theme)}); $("#macroTabHelp").click()`);
          const saveAdvice=await evaluate('SafeSqlI18n.translate("macro_error_SAVE_FAILED")');
          assert.match(saveAdvice,language==='ja' ? /インデックス・データの重複/ : /indexes, duplicate values/);
          assert.ok((await evaluate('curTab().macroOutput')).includes(expected));
          assert.equal(await evaluate('editor.value'),'');
          const help=await evaluate('curTab().macroOutput');
          const examples=[...help.matchAll(/veqsql-macro 2\n[\s\S]*?(?:save rows into "History"|replace "ImportedCSV"|replace "ImportedExcel")/g)].map(match=>match[0]);
          assert.equal(examples.length,3,'Help examples were not found');
          for(const example of examples) {
            const source=example.replaceAll('/absolute/path/',join(reportDir,'demo-fixture').replaceAll('\\','/')+'/');
            await evaluate(`invoke("validate_macro_syntax",{source:${JSON.stringify(source)}})`);
          }
          const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
          await writeFile(join(reportDir,`macro-help-${language}-${theme}.png`),Buffer.from(shot.data,'base64'));
        }
      }
      await evaluate('setLanguage("ja")');
      await evaluate('document.activeElement?.blur(); new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
      const starterJa=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'macro-starter-ja.png'),Buffer.from(starterJa.data,'base64'));
      await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change"));');
      assert.match(await evaluate('editor.placeholder'),/register the connection and query first/i);
      await evaluate('document.activeElement?.blur(); new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
      const starterEn=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'macro-starter-en.png'),Buffer.from(starterEn.data,'base64'));
      await evaluate('$("#languageSelect").value="ja"; $("#languageSelect").dispatchEvent(new Event("change"));');
      assert.equal(await evaluate('$("#toolbar").hidden && !$("#macroToolbar").hidden'), true);
      for (const width of [1440,800]) {
        await call('Emulation.setDeviceMetricsOverride', {width,height:900,deviceScaleFactor:1,mobile:false});
        const layout=await evaluate('(()=>{const buttons=[...$("#macroToolbar").querySelectorAll("button:not([hidden])")].map(b=>b.getBoundingClientRect());return {width:buttons[0].width,tops:buttons.map(b=>Math.round(b.top))}})()');
        assert.ok(layout.width<300, 'Validate button expanded across the toolbar');
        assert.equal(new Set(layout.tops).size,1,'Macro buttons wrapped onto another row');
      }
      await call('Emulation.setDeviceMetricsOverride', {width:1440,height:900,deviceScaleFactor:1,mobile:false});
      const invalid='veqsql-macro 2\nmacro "Example"\nnot an instruction';
      await evaluate('editor.value='+JSON.stringify(invalid)+'; editor.dispatchEvent(new Event("input",{bubbles:true})); editor.dispatchEvent(new KeyboardEvent("keydown",{key:"F5",bubbles:true}));');
      await until(()=>evaluate('curTab().macroErrorLine === 3 && !$("#macroErrorJump").hidden'), 'The validation error did not identify line 3');
      assert.ok(await evaluate('$("#macroErrorJump").getBoundingClientRect().width < 300'), 'Error navigation button expanded across the results');
      assert.equal(await evaluate('curTab().outcomes.length'),0);
      await evaluate('$("#macroErrorJump").click()');
      assert.equal(await evaluate('editor.value.slice(0,editor.selectionStart).split("\\n").length'),3);
      await evaluate('editor.setSelectionRange(2,2); editor.scrollTop=0; saveEditor();');
      await select('LabSQLite');
      assert.equal(Number(await scalar('SELECT 42')),42);
      await evaluate('selectTab(S.tabs.findIndex(t=>t.kind==="macro"));');
      assert.equal(await evaluate('editor.value'),invalid);
      assert.equal(await evaluate('editor.selectionStart'),2);
      for (const theme of ['light','dark']) {
        await evaluate(`setTheme(${JSON.stringify(theme)}); document.activeElement?.blur();`);
        await evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
        const png=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
        await writeFile(join(reportDir,`macro-editor-${theme}.png`),Buffer.from(png.data,'base64'));
      }
      await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change")); $("#macroTabValidate").click();');
      await until(()=>evaluate('curTab().macroOutput?.startsWith("Line 3:")'), 'English validation message did not appear');
      assert.equal(await evaluate('$("#macroTabValidate").textContent'),'Validate');
      assert.match(await evaluate('$("#editorTabs").textContent'),/Query 1/);
      assert.match(await evaluate('$("#editorTabs").textContent'),/Macro/);
      assert.match(await evaluate('editor.placeholder'),/macro/i);
      await evaluate('document.activeElement?.blur(); new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
      const english=await call('Page.captureScreenshot',{format:'png',fromSurface:true,captureBeyondViewport:false});
      await writeFile(join(reportDir,'macro-editor-english.png'),Buffer.from(english.data,'base64'));
    });
    return;
  }
  if (mode === 'multi-comparison-checks') {
    if (process.env.VEQSQL_TEST_PG_STOP === '1') {
      assert.equal(process.env.VEQSQL_COMPARISON_ENGINE,'LabPostgreSQL');
      assert.ok(Number(labSize), 'Dedicated PostgreSQL lab required');
      await select('LabPostgreSQL');
      await runCase('PostgreSQL stopped query leaves uncertain connection and skips following SQL', async()=>{
        const psql=sql=>execFileSync('C:/Program Files/PostgreSQL/15/bin/psql.exe',['-h','127.0.0.1','-p','25493','-U','veqsql_test','-d','postgres','-Atc',sql],{encoding:'utf8',timeout:10000}).trim();
        assert.equal(psql('SHOW data_directory').replaceAll('\\','/').toLowerCase(),'c:/veqsql-safety-pg-20261130/data');
        await evaluate('globalThis.qaPrior=curTab().outcomes; setMsg(""); editor.value="SELECT pg_sleep(30); SELECT 42"; saveEditor(); $("#btnRun").click();');
        await until(()=>evaluate('!$("#btnStop").disabled'),'Stop is not available',10);
        await until(()=>psql("SELECT count(*) FROM pg_stat_activity WHERE query='SELECT pg_sleep(30)' AND state='active' AND wait_event='PgSleep'")==='1','PostgreSQL query did not start',10);
        await evaluate('$("#btnStop").click()');
        await settled(20);
        const observed=await evaluate('({outcomes:curTab().outcomes.map(o=>({status:o.status,cancelled:o.cancelled,message:o.message})),uncertain:S.txUncertain.has(curTab().conn),message:$("#stMsg").textContent})');
        await writeFile(join(reportDir,'postgres-stop-observed.json'),JSON.stringify(observed,null,2));
        assert.equal(observed.outcomes.length,1,JSON.stringify(observed));
        assert.notEqual(observed.outcomes[0].status,'ok',JSON.stringify(observed));
        assert.equal(observed.outcomes[0].cancelled,true,JSON.stringify(observed));
        assert.equal(observed.uncertain,true,JSON.stringify(observed));
      });
      return;
    }
    if (process.env.VEQSQL_SCREEN_ERRORS === '1') {
      assert.ok(Number(labSize) && process.env.VEQSQL_SCREEN_KIT,'Dedicated seven-DB lab required');
      const names=['SQLite','Access','PostgreSQL','MySQL','MariaDB','SQLServer','Oracle'];
      const failures=[];
      for(const name of names) {
        await select('Lab'+name);
        for(const file of ['01_存在しない表.sql','02_存在しない列.sql','03_重複キー.sql']) {
          try { await runCase('Screen kit expected error '+name+' '+file,async()=>{
            await select('Lab'+name);
            const sql=await readFile(join(process.env.VEQSQL_SCREEN_KIT,'02_DB別SQL',name,'エラー',file),'utf8');
            await submit(sql); const outcome=await evaluate('curTab().outcomes[0]');
            assert.equal(outcome.status,'err',JSON.stringify(outcome));
          }); } catch(error) { failures.push(name+' '+file+': '+error.message); }
          if (await evaluate('S.tx.has(curTab().conn) && !S.txUncertain.has(curTab().conn)')) await rollback();
          await evaluate('(async()=>{const id=curTab().conn; await invoke("disconnect",{id}); await invoke("connect",{id}); S.open.add(id); S.tx.delete(id); S.txUncertain.delete(id);})()');
        }
      }
      assert.equal(failures.length,0,failures.join('\n')); return;
    }
    if (process.env.VEQSQL_SCREEN_JOINS === '1') {
      assert.ok(Number(labSize) && process.env.VEQSQL_SCREEN_KIT,'Dedicated seven-DB lab required');
      const dir=join(process.env.VEQSQL_SCREEN_KIT,'03_複数DB結合');
      const folders=await readdir(dir,{withFileTypes:true});
      const names=folders.filter(item=>item.isDirectory() && item.name.includes('＋') && !item.name.includes('別サンプル')).map(item=>item.name);
      assert.equal(names.length,21);
      const failures=[];
      for(const name of names) {
        try { await runCase('Screen kit pair '+name,async()=>{
          await select('Lab'+name.split('＋')[0]);
          const sql=await readFile(join(dir,name,'01_差額照合.sql'),'utf8');
          await submit(sql); const result=await evaluate('curTab().outcomes[0]');
          assert.equal(result.status,'ok',result.message); assert.equal(result.result.rows.length,3);
          assert.deepEqual(result.result.rows.map(row=>Number(row[0].v)),[101,102,103]);
        }); } catch(error) { failures.push(name+': '+error.message); }
      }
      assert.equal(failures.length,0,failures.join('\n'));
      return;
    }
    const target=process.env.VEQSQL_COMPARISON_ENGINE || 'LabSQLite';
    const server=target!=='LabSQLite';
    assert.ok(!server || (Number(labSize) && ['LabPostgreSQL','LabMySQL','LabMariaDB','LabSQLServer','LabOracle'].includes(target)), 'Server comparison requires a dedicated lab');
    await select(target);
    const q1=server?'SELECT order_id, note_text FROM vqs_change WHERE order_id IN (101,102,104) ORDER BY order_id':'SELECT id, label FROM smoke_items ORDER BY id';
    const q2=server?'SELECT order_id, upper(note_text) AS upper_label FROM vqs_change WHERE order_id IN (101,102,104) ORDER BY order_id':'SELECT id, upper(label) AS upper_label FROM smoke_items ORDER BY id';
    if(server) {
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_change WHERE order_id IN (101,102)')),2);
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_change WHERE order_id=104')),0);
    }
    const writes=server?["UPDATE vqs_change SET note_text='qa_changed' WHERE order_id=101", "INSERT INTO vqs_change (order_id,amount_cents,note_text) VALUES (104,4500,'qa_added')",'DELETE FROM vqs_change WHERE order_id=102']:["UPDATE smoke_items SET label='changed' WHERE id=1", "INSERT INTO smoke_items VALUES(3,'added')",'DELETE FROM smoke_items WHERE id=2'];
    const sql=[q1,q2,...writes,q1,q2].join('; ');
    await runCase('Multiple SELECT and UPDATE/INSERT/DELETE produce two comparisons',async()=>{
      await evaluate('$("#autoCompare").checked=true; globalThis.qaPrior=curTab().outcomes; editor.value='+JSON.stringify(sql)+'; saveEditor(); paintEditor(); $("#btnRun").click()');
      const deadline=Date.now()+90000; let reviews=0, keys=0;
      while(Date.now()<deadline) {
        const state=await evaluate('({review:$("#federatedConfirmDlg").open,keys:$("#evidenceDlg").open,running:runningTabs.has(curTab()),changed:curTab().outcomes!==globalThis.qaPrior})');
        if(state.review) {
          const expected=await evaluate('$("#federatedConfirmSummary").textContent');
          assert.match(expected,/1/,'Unexpected review count');
          await evaluate('$("#federatedExpectedRows").value="1"; $("#federatedExpectedRows").dispatchEvent(new Event("input")); $("#federatedConfirmForm").requestSubmit()'); reviews++;
          await until(()=>evaluate('!$("#federatedConfirmDlg").open'),'Review did not close');
        } else if(state.keys) {
          await evaluate('$("#evidenceKeys input").checked=true; $("#evidenceForm").requestSubmit()'); keys++;
          await until(()=>evaluate('!$("#evidenceDlg").open'),'Key selection did not close');
        } else if(!state.running && state.changed) break;
        else await delay(100);
      }
      const data=await evaluate('({outcomes:curTab().outcomes.map(o=>({status:o.status,message:o.message,statement:o.statement})),pairs:evidence.pairs.map(p=>({before:p.before,after:p.after,keys:p.keys})),inTx:S.tx.has(curTab().conn),running:runningTabs.has(curTab())})');
      await writeFile(join(reportDir,'comparison-observed.json'),JSON.stringify({reviews,keys,...data},null,2));
      assert.equal(data.running,false,'SQL did not finish');
      assert.equal(data.outcomes.length,7,JSON.stringify(data.outcomes));
      assert.ok(data.outcomes.every(o=>o.status==='ok'),JSON.stringify(data.outcomes));
      assert.equal(data.pairs.length,2,'Expected two comparisons');
      for(const pair of data.pairs) {
        assert.deepEqual(pair.before.rows.map(r=>Number(r[0].v)),server?[101,102]:[1,2]);
        assert.deepEqual(pair.after.rows.map(r=>Number(r[0].v)),server?[101,104]:[1,3]);
        assert.notEqual(pair.before.rows[0][1].v,pair.after.rows[0][1].v);
      }
      assert.equal(data.inTx,true,'Changes should remain in the transaction');
      for(const separate of [true,false]) {
        const path=join(reportDir,separate?'comparison-separate.xlsx':'comparison-combined.xlsx');
        const payload=await evaluate(`(()=>{const snapshots=evidence.pairs.slice();return {pairs:snapshots.map(({title,before,after,keys})=>({title,before,after,keys})),metadata:snapshots.map(p=>({...p.metadata,sql:p.sql})),options:snapshots.map(p=>({order:p.order||null,differences_only:false})),executionLog:[...new Set(snapshots.map(p=>p.executionLog).filter(Boolean))].flat()};})()`);
        await evaluate('invoke("export_evidence_document",'+JSON.stringify({...payload,separateSheets:separate,format:'xlsx',path,language:'en'})+')');
      }
      await rollback();
      if(server) {
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_change WHERE order_id IN (101,102)')),2);
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_change WHERE order_id=104')),0);
        assert.equal(await scalar('SELECT note_text FROM vqs_change WHERE order_id=101'),data.pairs[0].before.rows[0][1].v);
        assert.equal(await scalar('SELECT note_text FROM vqs_change WHERE order_id=102'),data.pairs[0].before.rows[1][1].v);
      }
    });
    if (process.env.VEQSQL_MYSQL_TRIGGER_CHECK === '1') {
      assert.equal(target, 'LabMySQL', 'Trigger check requires the isolated MySQL fixture');
      await runCase('Triggered MySQL writes stop and preserve original rows', async()=>{
        await evaluate('$("#autoCompare").checked=false; setLanguage("ja");');
        await submit('UPDATE vqs_trigger_ui SET n=2 WHERE id=1', 'review');
        await endReview('1');
        const update = await evaluate('({status:curTab().outcomes[0].status,message:curTab().outcomes[0].message})');
        assert.notEqual(update.status, 'ok');
        assert.match(update.message, /\u30c8\u30ea\u30ac\u30fc|trigger/i);
        assert.match(await evaluate('$("#gridWrap").textContent'), /\u30c8\u30ea\u30ac\u30fc|trigger/i);
        assert.equal(Number(await scalar('SELECT n FROM vqs_trigger_ui WHERE id=1')), 1);
        await submit('INSERT INTO vqs_trigger_ui VALUES(2,2)');
        const insert = await evaluate('({status:curTab().outcomes[0].status,message:curTab().outcomes[0].message})');
        assert.notEqual(insert.status, 'ok');
        assert.match(insert.message, /\u30c8\u30ea\u30ac\u30fc|trigger/i);
        assert.match(await evaluate('$("#gridWrap").textContent'), /\u30c8\u30ea\u30ac\u30fc|trigger/i);
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_trigger_ui')), 1);
        await writeFile(join(reportDir,'trigger-check.json'),JSON.stringify({update,insert},null,2));
      });
    }
    return;
  }
  if (mode === 'procedure-checks') {
    const observations=[];
    const diagnostics={busyBeforeReview:0, busySnapshots:[], treeWaitMs:process.env.VEQSQL_PROC_TREE_WAIT_MS === '0' ? 0 : 2000, keyLookupDisabled:process.env.VEQSQL_PROC_DISABLE_KEY_LOOKUP === '1'};
    let managedId=null, proxyId=null, proxyServer=null, proxyArmed=false, proxyDrop=false, proxySockets=[], proxySawCommit=false, proxyDroppedBytes=0;
    if(process.env.VEQSQL_PROC_TARGET==='LabOracleManaged') {
      const fixture=JSON.parse(readFileSync(0,'utf8'));
      managedId=randomUUID();
      const config={id:managedId,name:'LabOracleManaged',kind:'odbc',host:'',port:null,database:'',user:'VEQSQL_LAB',read_only:false,odbc_conn_str:`Driver={Oracle Managed Provider};DBQ={//127.0.0.1:${fixture.oraclePort}/FREEPDB1};SAFESQL_MODE={oracle-direct};`};
      await evaluate(`(async()=>{await invoke('save_connection',${JSON.stringify({config,password:fixture.oraclePassword})});await invoke('connect',{id:${JSON.stringify(managedId)}});await refreshConns();S.open.add(${JSON.stringify(managedId)});})()`);
    }
    if(process.env.VEQSQL_PROC_TARGET==='LabPostgreSQLProxy') {
      const fixture=JSON.parse(readFileSync(0,'utf8'));
      assert.equal(fixture.postgresPort,27430,'Only the dedicated loopback database may be proxied');
      proxyServer=createServer(client=>{
        const upstream=netConnect({host:'127.0.0.1',port:fixture.postgresPort}); proxySockets.push(client,upstream);
        client.on('error',()=>{}); upstream.on('error',()=>{});
        client.on('data',data=>{if(proxyArmed && data.includes(Buffer.from('COMMIT'))) {proxySawCommit=true;proxyDrop=true;}upstream.write(data);}); upstream.on('data',data=>{if(!proxyDrop)client.write(data);else proxyDroppedBytes+=data.length;});
        client.on('close',()=>upstream.destroy()); upstream.on('close',()=>client.destroy());
      });
      await new Promise((resolve,reject)=>proxyServer.once('error',reject).listen(0,'127.0.0.1',resolve));
      proxyId=randomUUID();
      const config={id:proxyId,name:'LabPostgreSQLProxy',kind:'postgres',host:'127.0.0.1',port:proxyServer.address().port,database:'veqsql_lab',user:'veqsql_lab',read_only:false,ssl_mode:'disable'};
      await evaluate(`(async()=>{await invoke('save_connection',${JSON.stringify({config,password:fixture.postgresPassword})});await invoke('connect',{id:${JSON.stringify(proxyId)}});await refreshConns();S.open.add(${JSON.stringify(proxyId)});})()`);
    }
    async function check(engine,name,fn) {
      if(process.env.VEQSQL_PROC_SCENARIO && process.env.VEQSQL_PROC_SCENARIO!==name) return;
      try { await fn(); observations.push({engine,name,ok:true}); console.log('PASS '+engine+' '+name); }
      catch(error) { observations.push({engine,name,ok:false,error:error.message}); console.log('FAIL '+engine+' '+name+': '+error.message); }
      finally { if(await evaluate('$("#federatedConfirmDlg").open').catch(()=>false)) await endReview(null).catch(()=>{}); }
    }
    for(const engine of ['LabPostgreSQL','LabPostgreSQLProxy','LabMySQL','LabMariaDB','LabSQLServer','LabOracle','LabOracleManaged']) {
      if(process.env.VEQSQL_PROC_TARGET && process.env.VEQSQL_PROC_TARGET!==engine) continue;
      if(engine==='LabOracleManaged' && !managedId) continue;
      if(engine==='LabPostgreSQLProxy' && !proxyId) continue;
      await select(engine);
      const command=(name,args='')=>engine==='LabSQLServer' ? `EXEC vqs_proc_${name} ${args}` : `CALL vqs_proc_${name}(${args})`;
      if(engine==='LabPostgreSQLProxy') await check(engine,'commit-response-loss',async()=>{
        const container='veqsql-lab-bb7079092b99-postgres-1';
        const project=execFileSync('docker',['inspect','--format','{{index .Config.Labels "com.docker.compose.project"}}',container],{encoding:'utf8'}).trim();
        assert.equal(project,'veqsql-lab-bb7079092b99','Refusing to affect any non-test container');
        const psql=sql=>execFileSync('docker',['exec','-i',container,'sh','-c','PGPASSWORD="$POSTGRES_PASSWORD" exec psql -h 127.0.0.1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" -X -qAt -v ON_ERROR_STOP=1'],{input:sql,encoding:'utf8',timeout:15000}).trim();
        const before=psql('SELECT amount_cents FROM vqs_change WHERE order_id=101'); assert.match(before,/^-?\d+$/);
        let committed=false;
        try {
          await submit('CALL vqs_proc_update(7)','review'); await endReview('RUN');
          const update=await evaluate('curTab().outcomes[0]'); assert.equal(update.status,'ok',update.message);
          assert.equal(await evaluate('S.tx.has(curTab().conn)'),true);
          await until(()=>evaluate('!pendingResultKeyLookups.get(curTab().conn)?.size && !pendingBackgroundMetadata.get(curTab().conn)?.size'),'Metadata did not finish',15);
          assert.equal(await evaluate('$("#btnCommit").disabled'),false,'Commit button was not available');
          proxyArmed=true;
          await evaluate('$("#btnCommit").click(); true');
          try { await until(()=>{const value=psql('SELECT amount_cents FROM vqs_change WHERE order_id=101'); return Number(value)===Number(before)+7;},'Server did not commit during response loss',15); }
          catch(error) { const state=await evaluate('({uncertain:S.txUncertain.has(curTab().conn),transaction:S.tx.has(curTab().conn),message:$("#stMsg").textContent})'); await writeFile(join(reportDir,'commit-response-loss-diagnostic.json'),JSON.stringify({state,proxySawCommit,proxyDroppedBytes},null,2)); throw error; }
          committed=true;
          assert.equal(proxySawCommit,true,'Proxy must observe the COMMIT request');
          await until(()=>proxyDroppedBytes>0,'Proxy did not discard any server response',10);
          for(const socket of proxySockets)socket.destroy();
          await until(()=>evaluate('!runningTransactions.has(curTab().conn)'),'Commit did not finish after proxy disconnect',20);
          const state=await evaluate('({uncertain:S.txUncertain.has(curTab().conn),transaction:S.tx.has(curTab().conn),message:$("#stMsg").textContent})');
          await writeFile(join(reportDir,'commit-response-loss.json'),JSON.stringify({before,serverCommitted:committed,proxySawCommit,proxyDroppedBytes,state},null,2));
          assert.equal(state.uncertain,true,'Lost COMMIT response must leave transaction state uncertain');
        } finally {
          for(const socket of proxySockets)socket.destroy();
          const current=psql('SELECT amount_cents FROM vqs_change WHERE order_id=101');
          if(Number(current)===Number(before)+7) psql('UPDATE vqs_change SET amount_cents='+before+' WHERE order_id=101 AND amount_cents='+(Number(before)+7));
          else if(current!==before) throw new Error('Dedicated row changed unexpectedly; no automatic restoration was attempted');
        }
      });
      if(engine==='LabPostgreSQL') await check(engine,'key-display',async()=>{
        await submit('SELECT order_id FROM vqs_change WHERE order_id=101');
        await until(()=>evaluate('document.querySelector(".grid-column-key")?.hidden === false'), 'Primary key indicator did not appear', 20);
      });
      if(engine==='LabPostgreSQL') await check(engine,'connection-loss',async()=>{
        const container='veqsql-lab-bb7079092b99-postgres-1';
        const project=execFileSync('docker',['inspect','--format','{{index .Config.Labels "com.docker.compose.project"}}',container],{encoding:'utf8'}).trim();
        assert.equal(project,'veqsql-lab-bb7079092b99','Refusing to affect any non-test container');
        await submit(command('slow'),'review');
        await evaluate('$("#federatedExpectedRows").value="RUN"; $("#federatedExpectedRows").dispatchEvent(new Event("input")); $("#federatedConfirmForm").requestSubmit()');
        await until(()=>evaluate('!$("#btnStop").disabled'),'Slow procedure did not start',10);
        await delay(1200);
        const sql="SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname='veqsql_lab' AND usename='veqsql_lab' AND pid<>pg_backend_pid() AND state='active' AND query LIKE 'CALL vqs_proc_slow()%';";
        const ended=execFileSync('docker',['exec','-i',container,'sh','-c','PGPASSWORD="$POSTGRES_PASSWORD" exec psql -h 127.0.0.1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" -X -qAt -v ON_ERROR_STOP=1'],{input:sql,encoding:'utf8',timeout:15000}).trim();
        assert.equal(ended,'t','Expected exactly one dedicated slow procedure connection');
        await settled(20);
        const outcome=await evaluate('curTab().outcomes[0]');
        await writeFile(join(reportDir,'connection-loss-outcome.json'),JSON.stringify(outcome,null,2));
        assert.notEqual(outcome.status,'ok','A disconnected procedure must not report success');
      });
      if(engine==='LabPostgreSQL') await check(engine,'write-connection-loss',async()=>{
        const container='veqsql-lab-bb7079092b99-postgres-1';
        const project=execFileSync('docker',['inspect','--format','{{index .Config.Labels "com.docker.compose.project"}}',container],{encoding:'utf8'}).trim();
        assert.equal(project,'veqsql-lab-bb7079092b99','Refusing to affect any non-test container');
        const psql=sql=>execFileSync('docker',['exec','-i',container,'sh','-c','PGPASSWORD="$POSTGRES_PASSWORD" exec psql -h 127.0.0.1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" -X -qAt -v ON_ERROR_STOP=1'],{input:sql,encoding:'utf8',timeout:15000}).trim();
        psql('CREATE OR REPLACE PROCEDURE vqs_proc_slow_write() LANGUAGE plpgsql AS $$ BEGIN UPDATE vqs_change SET amount_cents=amount_cents+7 WHERE order_id=101; PERFORM pg_sleep(30); END $$;');
        const before=psql('SELECT amount_cents FROM vqs_change WHERE order_id=101');
        assert.match(before,/^-?\d+$/);
        await submit(command('slow_write'),'review');
        await evaluate('$("#federatedExpectedRows").value="RUN"; $("#federatedExpectedRows").dispatchEvent(new Event("input")); $("#federatedConfirmForm").requestSubmit()');
        const predicate="datname='veqsql_lab' AND usename='veqsql_lab' AND pid<>pg_backend_pid() AND state='active' AND query LIKE 'CALL vqs_proc_slow_write()%'";
        await until(()=>psql('SELECT COUNT(*) FROM pg_stat_activity WHERE '+predicate+" AND wait_event='PgSleep'")==='1','Dedicated procedure did not reach sleep after update',15);
        assert.equal(psql('SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE '+predicate),'t');
        await settled(20);
        const outcome=await evaluate('curTab().outcomes[0]');
        const after=psql('SELECT amount_cents FROM vqs_change WHERE order_id=101');
        const uiState=await evaluate('({uncertain:S.txUncertain.has(curTab().conn),transaction:S.tx.has(curTab().conn),open:S.open.has(curTab().conn),message:$("#stMsg").textContent})');
        await writeFile(join(reportDir,`${engine}-write-connection-loss.json`),JSON.stringify({before,after,outcome,uiState},null,2));
        assert.notEqual(outcome.status,'ok','A disconnected procedure must not report success');
        assert.equal(after,before,'Uncommitted test update must be rolled back by the database');
        assert.equal(uiState.uncertain,true,'Disconnected transaction must be shown as uncertain');
      });
      if(['LabMySQL','LabMariaDB'].includes(engine)) await check(engine,'write-connection-loss',async()=>{
        const maria=engine==='LabMariaDB', service=maria?'mariadb':'mysql';
        const container=`veqsql-lab-bb7079092b99-${service}-1`;
        const project=execFileSync('docker',['inspect','--format','{{index .Config.Labels "com.docker.compose.project"}}',container],{encoding:'utf8'}).trim();
        assert.equal(project,'veqsql-lab-bb7079092b99','Refusing to affect any non-test container');
        const command=maria?'MYSQL_PWD="$MARIADB_ROOT_PASSWORD" exec mariadb -h 127.0.0.1 -u root "$MARIADB_DATABASE" --batch --skip-column-names':'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" exec mysql -h 127.0.0.1 -u root "$MYSQL_DATABASE" --batch --skip-column-names';
        const query=sql=>execFileSync('docker',['exec','-i',container,'sh','-c',command],{input:sql,encoding:'utf8',timeout:15000}).trim();
        query('DROP PROCEDURE IF EXISTS vqs_proc_slow_write;\nDELIMITER $$\nCREATE PROCEDURE vqs_proc_slow_write() BEGIN UPDATE vqs_change SET amount_cents=amount_cents+7 WHERE order_id=101; DO SLEEP(30); END$$\nDELIMITER ;\n');
        const before=query('SELECT amount_cents FROM vqs_change WHERE order_id=101;'); assert.match(before,/^-?\d+$/);
        await submit('CALL vqs_proc_slow_write()','review');
        await evaluate('$("#federatedExpectedRows").value="RUN"; $("#federatedExpectedRows").dispatchEvent(new Event("input")); $("#federatedConfirmForm").requestSubmit()');
        // The server exposes the currently executing statement inside the routine.
        // A single exact match is required before terminating anything.
        const predicate="DB='veqsql_lab' AND USER='root' AND ID<>CONNECTION_ID() AND INFO='DO SLEEP(30)'";
        const id=await until(()=>{const value=query('SELECT ID FROM information_schema.PROCESSLIST WHERE '+predicate+';'); return /^\d+$/.test(value)?value:null;},'Dedicated procedure connection not found',15);
        await delay(1000);
        query('KILL CONNECTION '+id+';');
        await settled(20);
        const outcome=await evaluate('curTab().outcomes[0]');
        const after=query('SELECT amount_cents FROM vqs_change WHERE order_id=101;');
        const uiState=await evaluate('({uncertain:S.txUncertain.has(curTab().conn),transaction:S.tx.has(curTab().conn),open:S.open.has(curTab().conn),message:$("#stMsg").textContent})');
        await writeFile(join(reportDir,`${engine}-write-connection-loss.json`),JSON.stringify({before,after,outcome,uiState},null,2));
        assert.notEqual(outcome.status,'ok','A disconnected procedure must not report success');
        assert.equal(after,before,'Uncommitted test update must be rolled back by the database');
        assert.equal(uiState.uncertain,true,'Disconnected transaction must be shown as uncertain');
      });
      if(engine==='LabSQLServer') await check(engine,'write-connection-loss',async()=>{
        const container='veqsql-lab-bb7079092b99-sqlserver-1';
        const project=execFileSync('docker',['inspect','--format','{{index .Config.Labels "com.docker.compose.project"}}',container],{encoding:'utf8'}).trim();
        assert.equal(project,'veqsql-lab-bb7079092b99','Refusing to affect any non-test container');
        const query=sql=>execFileSync('docker',['exec','-i',container,'sh','-c','SQLCMDPASSWORD="$MSSQL_SA_PASSWORD" exec /opt/mssql-tools18/bin/sqlcmd -S localhost -U sa -C -b -d veqsql_lab -h -1 -W'],{input:sql+'\nGO\n',encoding:'utf8',timeout:15000}).trim();
        query("CREATE OR ALTER PROCEDURE dbo.vqs_proc_slow_write AS BEGIN SET NOCOUNT ON; UPDATE dbo.vqs_change SET amount_cents=amount_cents+7 WHERE order_id=101; WAITFOR DELAY '00:00:30'; END");
        const before=query('SET NOCOUNT ON; SELECT amount_cents FROM dbo.vqs_change WHERE order_id=101'); assert.match(before,/^-?\d+$/);
        await submit('EXEC vqs_proc_slow_write','review');
        await evaluate('$("#federatedExpectedRows").value="RUN"; $("#federatedExpectedRows").dispatchEvent(new Event("input")); $("#federatedConfirmForm").requestSubmit()');
        const sql="SET NOCOUNT ON; SELECT r.session_id FROM sys.dm_exec_requests r CROSS APPLY sys.dm_exec_sql_text(r.sql_handle) t WHERE r.database_id=DB_ID('veqsql_lab') AND r.session_id<>@@SPID AND r.wait_type='WAITFOR' AND t.text LIKE '%vqs_proc_slow_write%'";
        const id=await until(()=>{const value=query(sql); return /^\d+$/.test(value)?value:null;},'Dedicated procedure did not reach wait after update',15);
        query('KILL '+id);
        await settled(20);
        const outcome=await evaluate('curTab().outcomes[0]');
        const after=query('SET NOCOUNT ON; SELECT amount_cents FROM dbo.vqs_change WHERE order_id=101');
        const uiState=await evaluate('({uncertain:S.txUncertain.has(curTab().conn),transaction:S.tx.has(curTab().conn),open:S.open.has(curTab().conn),message:$("#stMsg").textContent})');
        await writeFile(join(reportDir,`${engine}-write-connection-loss.json`),JSON.stringify({before,after,outcome,uiState},null,2));
        assert.notEqual(outcome.status,'ok','A disconnected procedure must not report success');
        assert.equal(after,before,'Uncommitted test update must be rolled back by the database');
        assert.equal(uiState.uncertain,true,'Disconnected transaction must be shown as uncertain');
      });
      if(['LabOracle','LabOracleManaged'].includes(engine)) await check(engine,'write-connection-loss',async()=>{
        const container='veqsql-lab-bb7079092b99-oracle-1';
        const project=execFileSync('docker',['inspect','--format','{{index .Config.Labels "com.docker.compose.project"}}',container],{encoding:'utf8'}).trim();
        assert.equal(project,'veqsql-lab-bb7079092b99','Refusing to affect any non-test container');
        const query=sql=>{try{return execFileSync('docker',['exec','-i',container,'sh','-c','NLS_LANG=AMERICAN_AMERICA.AL32UTF8 exec sqlplus -s / as sysdba'],{input:'WHENEVER SQLERROR EXIT FAILURE\nSET PAGESIZE 0 HEADING OFF FEEDBACK OFF ECHO OFF VERIFY OFF TRIMSPOOL ON\nALTER SESSION SET CONTAINER=FREEPDB1;\n'+sql+'\nEXIT\n',encoding:'utf8',timeout:15000}).trim();}catch(error){throw new Error('Isolated Oracle probe failed: '+String(error.stdout||error.stderr||error.message).slice(-600));}};
        query('CREATE OR REPLACE PROCEDURE VEQSQL_LAB.vqs_proc_cut_write AS BEGIN UPDATE VEQSQL_LAB.vqs_change SET amount_cents=amount_cents+7 WHERE order_id=101; DBMS_SESSION.SLEEP(30); END;\n/');
        const before=query('SELECT amount_cents FROM VEQSQL_LAB.vqs_change WHERE order_id=101;'); assert.match(before,/^-?\d+$/);
        await submit('CALL vqs_proc_cut_write()','review');
        await evaluate('$("#federatedExpectedRows").value="RUN"; $("#federatedExpectedRows").dispatchEvent(new Event("input")); $("#federatedConfirmForm").requestSubmit()');
        const find="SELECT sid||','||serial# FROM v$session WHERE username='VEQSQL_LAB' AND status='ACTIVE' AND event='PL/SQL lock timer' AND con_id=SYS_CONTEXT('USERENV','CON_ID');";
        const id=await until(()=>{const value=query(find); return /^\d+,\d+$/.test(value)?value:null;},'Dedicated procedure did not reach wait after update',15);
        try { query("ALTER SYSTEM KILL SESSION '"+id+"' IMMEDIATE;"); }
        catch(error) { if (!/ORA-00031/.test(error.message)) throw error; }
        await settled(25);
        const outcome=await evaluate('curTab().outcomes[0]');
        const after=query('SELECT amount_cents FROM VEQSQL_LAB.vqs_change WHERE order_id=101;');
        const uiState=await evaluate('({uncertain:S.txUncertain.has(curTab().conn),transaction:S.tx.has(curTab().conn),open:S.open.has(curTab().conn),message:$("#stMsg").textContent})');
        await writeFile(join(reportDir,`${engine}-write-connection-loss.json`),JSON.stringify({before,after,outcome,uiState},null,2));
        assert.notEqual(outcome.status,'ok','A disconnected procedure must not report success');
        assert.equal(after,before,'Uncommitted test update must be rolled back by the database');
        assert.equal(uiState.uncertain,true,'Disconnected transaction must be shown as uncertain');
      });
      await check(engine,'review-cancel',async()=>{
        await submit(command('error'),'review'); await endReview(null);
        assert.ok((await evaluate('curTab().outcomes[0]')).cancelled);
      });
      if(engine==='LabOracle') await check(engine,'oracle-literal-update',async()=>{
        const before=Number(await scalar('SELECT amount_cents FROM vqs_change WHERE order_id=101'));
        await submit(command('update','7'),'review'); await endReview('RUN');
        const outcome=await evaluate('curTab().outcomes[0]'); assert.equal(outcome.status,'ok',outcome.message);
        const pending=await evaluate('S.tx.has(curTab().conn)');
        const after=Number(await scalar('SELECT amount_cents FROM vqs_change WHERE order_id=101'));
        assert.equal(after,before+7,'Procedure did not update the row');
        assert.equal(pending,true,'Procedure updated the row without an open transaction for rollback');
        await rollback();
      });
      await check(engine,'procedure-error',async()=>{
        await submit(command('error'),'review'); await endReview('RUN');
        const outcome=await evaluate('curTab().outcomes[0]');
        assert.notEqual(outcome.status,'ok',JSON.stringify(outcome));
        assert.match(outcome.message || '',/intentional/i,'Original procedure error not shown: '+outcome.message);
      });
      if(engine!=='LabOracle') await check(engine,'result-display',async()=>{
        await submit(command('result',engine==='LabPostgreSQL'?'7, NULL':'7'),'review'); await endReview('RUN');
        const result=await evaluate('curTab().outcomes[0]');
        assert.equal(result.status,'ok',result.message);
        assert.ok(result.result?.rows?.length,JSON.stringify(result));
        assert.equal(Number(result.result.rows[0][0].v),engine==='LabPostgreSQL'?8:7);
      });
      if(['LabOracle','LabOracleManaged'].includes(engine)) await check(engine,'oracle-out',async()=>{
        await submit(command('result','7, NULL'),'review'); await endReview('RUN');
        const result=await evaluate('curTab().outcomes[0]');
        assert.equal(result.status,'ok',result.message);
        assert.equal(Number(result.result?.rows?.[0]?.[0]?.v),8);
        await rollback();
      });
      if(['LabOracle','LabOracleManaged'].includes(engine)) await check(engine,'oracle-cursor',async()=>{
        await submit(command('cursor','7, NULL'),'review'); await endReview('RUN');
        const result=await evaluate('curTab().outcomes[0]');
        assert.equal(result.status,'ok',result.message);
        assert.deepEqual(result.result?.rows?.map(row=>Number(row[0].v)),[7,8]);
        if(process.env.VEQSQL_PROC_SCREENSHOT==='1') {
          await delay(300);
          const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true});
          await writeFile(join(reportDir,'oracle-cursor.png'),Buffer.from(shot.data,'base64'));
        }
        await rollback();
      });
      if(['LabOracle','LabOracleManaged'].includes(engine)) await check(engine,'oracle-error-code',async()=>{
        await submit(command('error'),'review'); await endReview('RUN');
        const result=await evaluate('curTab().outcomes[0]');
        assert.notEqual(result.status,'ok');assert.match(result.message,/ORA-20001/);
        await rollback();
      });
      if(engine==='LabPostgreSQL') await check(engine,'postgres-int32',async()=>{
        await evaluate('globalThis.qaPrior=curTab().outcomes; editor.value="CALL vqs_proc_result(:value, NULL)"; saveEditor(); paintEditor(); $("#btnRun").click()');
        await until(()=>evaluate('$("#paramDlg").open'),'Parameter dialog did not open',15);
        await evaluate('$("#paramRows select").value="int32"; $("#paramRows input").value="7"; $("#paramForm").requestSubmit()');
        await until(()=>evaluate('$("#federatedConfirmDlg").open'),'Procedure review did not open',30);
        await endReview('RUN');
        const result=await evaluate('curTab().outcomes[0]');
        assert.equal(result.status,'ok',result.message);
        assert.equal(Number(result.result?.rows?.[0]?.[0]?.v),8);
        await rollback();
      });
      if(['LabMySQL','LabMariaDB','LabSQLServer'].includes(engine)) await check(engine,'multiple-results',async()=>{
        await submit(command('result','7'),'review'); await endReview('RUN');
        const outcomes=await evaluate('curTab().outcomes');
        const values=outcomes.flatMap(o=>o.result?.rows||[]).map(row=>Number(row[0]?.v));
        assert.ok(values.includes(7)&&values.includes(8),'Both independent result sets must be available; observed '+JSON.stringify(values));
      });
      if(engine==='LabOracleManaged') await check(engine,'metadata-timeout',async()=>{
        const before=Number(await scalar('SELECT amount_cents FROM vqs_change WHERE order_id=101'));
        await evaluate('globalThis.qaReleaseMetadata=null; pendingResultKeyLookups.set(curTab().conn,new Set([new Promise(resolve=>{globalThis.qaReleaseMetadata=resolve})])); globalThis.qaPrior=curTab().outcomes; editor.value="UPDATE vqs_change SET amount_cents=amount_cents+7 WHERE order_id=101"; saveEditor(); paintEditor(); $("#btnRun").click()');
        await until(()=>evaluate('!runActivity.has(curTab()) && curTab().outcomes!==globalThis.qaPrior'),'Metadata timeout did not reject SQL',15);
        const outcome=await evaluate('({outcome:curTab().outcomes[0],review:$("#federatedConfirmDlg").open})');
        assert.equal(outcome.outcome.status,'err'); assert.match(outcome.outcome.message,/使用中|busy/i); assert.equal(outcome.review,false);
        await evaluate('qaReleaseMetadata(); pendingResultKeyLookups.delete(curTab().conn)');
        await delay(500);
        assert.equal(Number(await scalar('SELECT amount_cents FROM vqs_change WHERE order_id=101')),before,'Timed-out UPDATE must never execute');
      });
      if(engine==='LabOracleManaged') await check(engine,'metadata-stop',async()=>{
        const before=Number(await scalar('SELECT amount_cents FROM vqs_change WHERE order_id=101'));
        await evaluate('globalThis.qaReleaseMetadata=null; pendingResultKeyLookups.set(curTab().conn,new Set([new Promise(resolve=>{globalThis.qaReleaseMetadata=resolve})])); editor.value="UPDATE vqs_change SET amount_cents=amount_cents+7 WHERE order_id=101"; saveEditor(); paintEditor(); $("#btnRun").click()');
        await until(()=>evaluate('!!runActivity.get(curTab())?.cancelMetadataWait && !$("#btnStop").disabled'),'Stop was not available during metadata wait',10);
        if(process.env.VEQSQL_PROC_SCREENSHOT==='1') {
          const shot=await call('Page.captureScreenshot',{format:'png',fromSurface:true});
          await writeFile(join(reportDir,'metadata-wait.png'),Buffer.from(shot.data,'base64'));
        }
        await evaluate('$("#btnStop").click()');
        await until(()=>evaluate('!runActivity.has(curTab())'),'Metadata wait did not stop',10);
        assert.equal(await evaluate('$("#federatedConfirmDlg").open'),false);
        await evaluate('qaReleaseMetadata(); pendingResultKeyLookups.delete(curTab().conn)');
        await delay(500);
        assert.equal(Number(await scalar('SELECT amount_cents FROM vqs_change WHERE order_id=101')),before,'Stopped UPDATE must never execute');
      });
      await check(engine,'bound-update-rollback',async()=>{
        if (process.env.VEQSQL_PROC_DISABLE_KEY_LOOKUP === '1') {
          await evaluate('loadResultKeys = () => {}');
        }
        const before=Number(await scalar('SELECT amount_cents FROM vqs_change WHERE order_id=101'));
        // Tree metadata may still be loading on slower Oracle connections.
        // The default protects ordinary regression runs from tree refresh races.
        // Set to 0 in an isolated lab when investigating immediate re-execution.
        const treeWaitMs = process.env.VEQSQL_PROC_TREE_WAIT_MS === '0' ? 0 : 2000;
        await delay(treeWaitMs);
        if (process.env.VEQSQL_PROC_OVERLAP_SCHEMA === '1') {
          await evaluate('globalThis.qaWaitTrace=[]; globalThis.qaOriginalWait=waitForResultKeyLookup; waitForResultKeyLookup=async (...args)=>{const started=Date.now(); const result=await qaOriginalWait(...args); qaWaitTrace.push({result,ms:Date.now()-started}); return result;}; true');
        }
        if (process.env.VEQSQL_PROC_OVERLAP_SCHEMA === '1') {
          await evaluate('globalThis.qaSchemaOverlap=invoke("get_schema",{id:curTab().conn}).catch(()=>null); true');
        }
        const arg=engine==='LabPostgreSQL'?'CAST(:value AS integer)':':value';
        let reviewOpened=false;
        for(let attempt=0;attempt<30 && !reviewOpened;attempt++) {
          const attemptStarted=Date.now();
          await evaluate('globalThis.qaPrior=curTab().outcomes; $("#stMsg").textContent=""; editor.value='+JSON.stringify(command('update',arg))+'; saveEditor(); paintEditor(); $("#btnRun").click()');
          await until(()=>evaluate('$("#paramDlg").open'),'Parameter dialog did not open',15);
          await evaluate('$("#paramRows select").value="int"; $("#paramRows input").value="7"; $("#paramForm").requestSubmit()');
          const state=await until(()=>evaluate('$("#federatedConfirmDlg").open ? "review" : /接続が使用中|busy/i.test($("#stMsg").textContent) ? "busy" : curTab().outcomes!==globalThis.qaPrior ? "done" : null'),'Procedure did not reach review',30);
          if(state==='review') reviewOpened=true;
          else if(state==='busy') {
            diagnostics.busyBeforeReview++;
            const snapshot=await evaluate('({waitAvailable:typeof waitForResultKeyLookup === "function",pendingCount:typeof pendingResultKeyLookups === "undefined" ? -1 : pendingResultKeyLookups.get(curTab().conn)?.size || 0, backgroundPending:typeof pendingBackgroundMetadata === "undefined" ? -1 : pendingBackgroundMetadata.get(curTab().conn)?.size || 0, schemaLoading:typeof schemaLoads === "undefined" ? null : schemaLoads.has(curTab().conn),waitTrace:globalThis.qaWaitTrace || []})');
            diagnostics.busySnapshots.push({...snapshot,attemptMs:Date.now()-attemptStarted});
            if (process.env.VEQSQL_PROC_FAIL_ON_BUSY === '1') throw new Error('Connection busy before procedure review');
            console.log('RETRY '+engine+' connection busy before execution');
            await delay(500);
          }
          else throw new Error('Unexpected procedure outcome: '+await evaluate('$("#stMsg").textContent'));
        }
        assert.ok(reviewOpened,'Connection remained busy before procedure execution');
        if (process.env.VEQSQL_PROC_OVERLAP_SCHEMA === '1') diagnostics.waitTrace=await evaluate('globalThis.qaWaitTrace || []');
        assert.equal(await evaluate('$("#federatedConfirmDlg").open'),true,await evaluate('$("#stMsg").textContent'));
        await endReview('RUN'); const out=await evaluate('curTab().outcomes[0]'); assert.equal(out.status,'ok',out.message);
        const pending=await evaluate('S.tx.has(curTab().conn)');
        const after=Number(await scalar('SELECT amount_cents FROM vqs_change WHERE order_id=101'));
        assert.equal(after,before+7,'Procedure did not update the row');
        assert.equal(pending,true,'Procedure updated the row without an open transaction for rollback');
        await rollback(); assert.equal(Number(await scalar('SELECT amount_cents FROM vqs_change WHERE order_id=101')),before);
      });
      await check(engine,'stop',async()=>{
        await submit(command('slow'),'review');
        await evaluate('$("#federatedExpectedRows").value="RUN"; $("#federatedExpectedRows").dispatchEvent(new Event("input")); $("#federatedConfirmForm").requestSubmit()');
        await until(()=>evaluate('!$("#btnStop").disabled'),'Stop button did not become available',10);
        await delay(1200); const started=Date.now(); await evaluate('$("#btnStop").click()');
        await settled(15); const outcome=await evaluate('curTab().outcomes[0]');
        assert.ok(outcome.cancelled || outcome.status!=='ok',JSON.stringify(outcome));
        assert.ok(Date.now()-started<15000,'Cancellation exceeded 15 seconds');
      });
    }
    if(managedId) await evaluate(`invoke('delete_connection',{id:${JSON.stringify(managedId)}})`);
    if(proxyId) { for(const socket of proxySockets)socket.destroy(); await evaluate(`invoke('disconnect',{id:${JSON.stringify(proxyId)}})`).catch(()=>{}); await evaluate(`invoke('delete_connection',{id:${JSON.stringify(proxyId)}})`).catch(()=>{}); proxyServer.close(); }
    await writeFile(join(reportDir,'procedure-observations.json'),JSON.stringify(observations,null,2));
    await writeFile(join(reportDir,'procedure-diagnostics.json'),JSON.stringify(diagnostics,null,2));
    if(observations.some(item=>!item.ok)) throw new Error('Procedure checks found failures; see procedure-observations.json');
    return;
  }
  if (mode === 'toolbar-layout-checks') {
    for (const width of [900,1100,1440]) for (const language of ['ja','en']) {
      await runCase(`Toolbar single-row layout ${width} ${language}`, async()=>{
        await call('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});
        await evaluate(`setLanguage(${JSON.stringify(language)});`);
        const rects=await evaluate(`(()=>{const rect=s=>{const r=$(s).getBoundingClientRect();return {left:r.left,right:r.right,top:r.top,bottom:r.bottom,width:r.width}};return {toolbar:rect('#toolbar'),chip:rect('#connChip'),commit:rect('#btnCommit'),rollback:rect('#btnRollback'),stop:rect('#btnStop')};})()`);
        for(const name of ['commit','rollback','stop']) {
          assert.ok(rects[name].top < rects.chip.bottom && rects[name].bottom > rects.chip.top,`${name} moved to another row`);
          assert.ok(rects[name].left>=rects.toolbar.left && rects[name].right<=rects.toolbar.right,`${name} is clipped`);
        }
        assert.ok(rects.stop.right>rects.toolbar.right-25,'Stop is not right-aligned');
      });
    }
    return;
  }
  if (mode === 'manual-screenshots') {
    await call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
    const sql = 'SELECT order_id, customer, product, quantity, amount, status FROM orders ORDER BY order_id';
    const manualFailures = [];
    async function capture(name, language, dark = false) {
      await evaluate('document.activeElement?.blur(); new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
      const png = await call('Page.captureScreenshot', { format: 'png', fromSurface: true, captureBeyondViewport: false });
      const bytes = Buffer.from(png.data, 'base64');
      assert.equal(bytes.readUInt32BE(16), 1440); assert.equal(bytes.readUInt32BE(20), 900);
      await writeFile(join(reportDir, `${name}${dark ? '-dark' : ''}-${language}.png`), bytes);
    }
    async function scene(name, language, action) {
      try { await action(); console.log(`CAPTURE ${name}-${language}`); }
      catch (error) { manualFailures.push({name, language, error:error.message}); console.error(`NOT CAPTURED ${name}-${language}: ${error.message}`); }
      finally { await evaluate('document.querySelectorAll("dialog[open]").forEach(d=>d.close()); document.querySelectorAll("details.file-menu[open]").forEach(d=>d.open=false);').catch(()=>{}); }
    }
    for (const language of ['ja','en']) {
      await evaluate(`setLanguage(${JSON.stringify(language)}); setTheme('light');`);
      await select('LabSQLite');
      await scene('01-main',language,async()=>{
        await submit(sql); assert.equal((await evaluate('curTab().outcomes[0]')).status,'ok');
        await until(()=>evaluate('!!document.querySelector("#gridWrap table.grid")'),'Result grid did not render');
        await capture('01-main',language);
        if(language==='ja') { await evaluate('setTheme("dark")'); await capture('01-main',language,true); await evaluate('setTheme("light")'); }
      });
      await scene('02-connect',language,async()=>{
        await evaluate('$("#btnNewConn").click(); form.name.value="DemoSQLite"; form.kind.value="sqlite"; form.kind.dispatchEvent(new Event("change")); form.database_file.value="C:\\\\VeqSQL-demo\\\\DemoSales.sqlite";');
        assert.ok(await evaluate('$("#connDlg").open')); await capture('02-connect',language);
      });
      await scene('03-params',language,async()=>{
        await evaluate('editor.value="SELECT * FROM orders WHERE amount >= :minimum"; saveEditor(); paintEditor(); $("#btnRun").click();');
        await until(()=>evaluate('$("#paramDlg").open'),'Parameter dialog did not open',15); await capture('03-params',language);
        await evaluate('$("#paramCancel").click()');
      });
      await scene('04-review-update',language,async()=>{
        await submit("UPDATE orders SET status = 'Shipped' WHERE order_id = 1001",'review');
        await capture('04-review-update',language);
        await evaluate('$("#federatedExpectedRows").value="1"; $("#federatedExpectedRows").dispatchEvent(new Event("input"));');
        assert.equal(await evaluate('$("#federatedConfirmApply").disabled'),false);
        await capture('05-review-update-typed',language);
        await endReview(null);
      });
      await scene('06-review-drop',language,async()=>{
        await submit('DROP TABLE demo_drop','review'); await capture('06-review-drop',language); await endReview(null);
      });
      await scene('07-uncommitted',language,async()=>{
        await submit("UPDATE orders SET status='Shipped' WHERE order_id=1001",'review'); await endReview('1');
        assert.equal(await evaluate('S.tx.has(curTab().conn)'),true); await capture('07-uncommitted',language);
        await rollback();
      });
      await scene('08-compare',language,async()=>{
        const query='SELECT order_id, customer, product, quantity, amount, status FROM orders ORDER BY order_id';
        await evaluate('$("#autoCompare").checked=true'); await submit(query);
        await submit("UPDATE orders SET status='Shipped' WHERE order_id=1001",'review'); await endReview('1');
        await submit('DELETE FROM orders WHERE order_id=1002','review'); await endReview('1');
        await submit("INSERT INTO orders VALUES(1011,'Customer K','Product B',1,1500,'Open','Sample order')");
        await submit(query); await until(()=>evaluate('!!document.querySelector(".evidence-added") && !!document.querySelector(".evidence-deleted")'),'Comparison changes not shown');
        await evaluate('$(".evidence-only").click()'); await capture('08-compare',language); await evaluate('$("#autoCompare").checked=false'); await rollback();
      });
      await scene('09-cell-detail',language,async()=>{
        await submit('SELECT order_id, notes FROM orders WHERE order_id=1001');
        await until(()=>evaluate('!!$("#gridWrap .cell-more")'),'Long-value button not found');
        await evaluate('$("#gridWrap .cell-more").click()');
        await until(()=>evaluate('$("#cellTextDlg").open'),'Cell detail did not open'); await capture('09-cell-detail',language);
      });
      await scene('10-export-menu',language,async()=>{
        await submit(sql); await until(()=>evaluate('!!$("#gridWrap td.rn")'),'Grid not ready');
        await evaluate('$("#gridWrap td.rn").dispatchEvent(new MouseEvent("contextmenu",{bubbles:true,cancelable:true,clientX:500,clientY:570}))');
        await capture('10-export-menu',language); await evaluate('hideMenu()');
      });
      await scene('11-saved-results',language,async()=>{
        await evaluate('VeqSqlOpenSavedResult(curTab(),0)'); await until(()=>evaluate('$("#saveResultDlg").open'),'Save dialog not open');
        await evaluate(`$("#saveResultName").value=${JSON.stringify('OrderSnapshot_'+language)}; $("#saveResultForm").requestSubmit();`);
        await until(()=>evaluate(`$(".saved-tree-scroll")?.textContent.includes(${JSON.stringify('OrderSnapshot_'+language)})`),'Saved result not visible');
        await capture('11-saved-results',language);
      });
      await scene('12-federated',language,async()=>{
        if(language==='ja') {
          const path = join(reportDir,'demo-fixture','DemoMaster.sqlite');
          await evaluate(`(async()=>{const base=S.conns.find(c=>c.name==='LabSQLite'); await invoke('save_connection',{config:{...base,id:crypto.randomUUID(),name:'DemoMaster',database:${JSON.stringify(path)}},password:null}); await refreshConns(); const id=S.conns.find(c=>c.name==='DemoMaster').id; await connectConn(id);})()`);
        }
        const joined='SELECT o.order_id, o.customer, o.product, p.category, o.amount\nFROM "LabSQLite".orders o\nJOIN "DemoMaster".products p ON p.product=o.product\nORDER BY o.order_id';
        await submit(joined); const outcome=await evaluate('curTab().outcomes[0]'); assert.equal(outcome.status,'ok',outcome.message); assert.equal(outcome.result.rows.length,10);
        await capture('12-federated',language);
      });
      await scene('13-history',language,async()=>{
        await evaluate('$("#btnSqlHistory").click()'); await until(()=>evaluate('$("#sqlHistoryDlg").open'),'History did not open');
        await delay(500); await capture('13-history',language);
      });
      await scene('14-plan',language,async()=>{
        await submit('EXPLAIN QUERY PLAN SELECT * FROM orders WHERE order_id = 1001');
        assert.equal((await evaluate('curTab().outcomes[0]')).status,'ok'); await capture('14-plan',language);
      });
      await scene('15-settings',language,async()=>{
        await evaluate('$("#btnSettings").click()'); await until(()=>evaluate('$("#settingsDlg").open'),'Settings did not open');
        await delay(300); await capture('15-settings',language);
      });
      // WebView2's native select popup was absent from Page.captureScreenshot.
      // Do not save the closed selector as if it were the requested dropdown.
      manualFailures.push({name:'16-language',language,error:'Native dropdown is not captured by Page.captureScreenshot'});
      await scene('17-backup-menu',language,async()=>{
        await evaluate('$("#fileMenu").open=true'); await capture('17-backup-menu',language);
      });
      await scene('18-macro-editor',language,async()=>{
        if(language==='ja') await evaluate('invoke("create_macro_query",{name:"Order Summary",sql:"SELECT status, COUNT(*) AS orders FROM orders GROUP BY status"})');
        await evaluate('(async()=>{const files=await invoke("recent_files"); const i=files.findIndex(p=>p.endsWith("DailySummary.vqm")); if(i<0)throw Error("Demo macro missing"); const file=await invoke("choose_recent_file",{index:i,expectedPath:files[i]}); await openSelectedFiles([file]);})()');
        assert.equal(await evaluate('curTab().kind'),'macro'); await evaluate('$("#macroTabValidate").click()');
        await until(()=>evaluate('!curTab().macroBusy && !!curTab().macroOutput'),'Macro validation did not finish'); await capture('18-macro-editor',language);
      });
      await scene('19-macro-approve',language,async()=>{
        await evaluate('$("#macroTabApprove").click()'); await until(()=>evaluate('$("#fileChoiceDlg").open'),'Macro approval did not open');
        await capture('19-macro-approve',language);
        if(language==='ja') {
          await evaluate('$("#fileChoiceActions button:last-child").click()');
          await until(()=>evaluate('!curTab().macroBusy'),'Macro approval did not finish');
          await evaluate('(async()=>{const settings=await invoke("get_macro_timezone_settings"); const date=new Date(Date.now()+366*86400000).toISOString().slice(0,10); await invoke("create_macro_task",{fileId:curTab().file.id,macroName:"Daily Summary",taskName:"Daily Summary Task",intervalSeconds:60,calendar:{frequency:"once",start_date:date,time:"09:00",zone:settings.timezone},nextBusinessDay:true});})()');
        } else { await evaluate('$("#fileChoiceActions button:first-child").click()'); await until(()=>evaluate('!curTab().macroBusy'),'Macro approval cancellation did not finish'); }
      });
      await scene('20-macro-tasks',language,async()=>{
        await evaluate('$("#macroTaskRefresh").click()'); await until(()=>evaluate('$("#macroTaskList").textContent.includes("Daily Summary Task")'),'Demo task not visible');
        assert.match(await evaluate('$("#macroTaskList").textContent'),/\d{4}/,'Next scheduled date is not displayed');
        await capture('20-macro-tasks',language);
      });
    }
    await writeFile(join(reportDir,'manual-failures.json'), JSON.stringify(manualFailures,null,2));
    return;
  }
  if (mode === 'site-screenshots') {
    await runCase('Verified demo query and light/dark site screenshots', async () => {
      await call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
      await evaluate('setLanguage("ja");');
      const sql = `-- 注文明細と商品情報（SQLite × PostgreSQL）
SELECT o.order_id AS "注文番号",
       p.product_name AS "商品名",
       o.qty AS "数量",
       o.amount_cents AS "金額",
       o.state_code AS "状況",
       o.note_text AS "備考"
FROM "LabSQLite".demo_orders AS o
JOIN "LabPostgreSQL".public.vqs_product AS p
  ON p.product_id = o.product_id
ORDER BY o.order_id;`;
      await evaluate(`newTab("注文明細", ${JSON.stringify(sql)}, S.conns.find(c=>c.name==="LabSQLite").id);`);
      await submit(sql);
      const outcome = await evaluate('curTab().outcomes[0]');
      assert.equal(outcome.status, 'ok', outcome.message);
      assert.equal(outcome.result.rows.length, 12);
      assert.equal(Number(outcome.result.rows[11][0].v), 12);
      await until(() => evaluate('$("#gridWrap table.grid") && $(".logo")?.naturalWidth === 760'), 'The result grid or the VeqSQL title image did not render');
      assert.ok(await evaluate('$("#hl").textContent.includes("JOIN")'), 'The SQL is missing from the editor');
      for (const theme of ['light', 'dark']) {
        await evaluate(`setTheme(${JSON.stringify(theme)}); document.activeElement?.blur();`);
        const ready = await evaluate('(async()=>{ await new Promise(resolve=>requestAnimationFrame(resolve)); await Promise.allSettled(document.getAnimations().filter(a=>Number.isFinite(a.effect?.getComputedTiming().endTime)).map(a=>a.finished)); return document.documentElement.dataset.theme; })()');
        assert.equal(ready, theme);
        const png = await call('Page.captureScreenshot', { format: 'png', fromSurface: true, captureBeyondViewport: false });
        const bytes = Buffer.from(png.data, 'base64');
        assert.equal(bytes.readUInt32BE(16), 1440);
        assert.equal(bytes.readUInt32BE(20), 900);
        await writeFile(join(reportDir, `VeqSQL-${theme}.png`), bytes);
      }
    });
    return;
  }
  if (mode === 'review-layout') {
    await runCase('Review controls remain visible while scrolling a 1,000-row update preview', async () => {
      await select('LabSQLite');
      await evaluate('setLanguage("ja"); setTheme("light");');
      await submit('CREATE TABLE orders(id INTEGER PRIMARY KEY, qty INTEGER); ' +
        'WITH RECURSIVE seq(id) AS (VALUES(1) UNION ALL SELECT id+1 FROM seq WHERE id<1000) ' +
        'INSERT INTO orders SELECT id, 1 FROM seq');
      assert.ok((await evaluate('curTab().outcomes')).every(row => row.status === 'ok'));
      await evaluate('$("#btnCommit").click();');
      await until(() => evaluate('!S.tx.has(curTab().conn) && !S.busy.has(curTab().conn)'), 'Fixture commit did not finish');
      await submit('UPDATE orders SET qty=qty+1 WHERE id BETWEEN 1 AND 1000', 'review');
      assert.match(await evaluate('$("#federatedConfirmSummary").textContent'), /対象：1000件/);
      assert.equal(await evaluate('$("#federatedBefore tbody").rows.length'), 50);
      assert.equal(await evaluate('getComputedStyle($("#federatedCopyTarget")).display'), 'none');
      for (const [width, height, theme] of [[1280,720,'light'], [760,520,'light'], [480,340,'dark']]) {
        await call('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
        await evaluate(`setTheme(${JSON.stringify(theme)}); $(".review-content").scrollTop = 0;`);
        const controls = '["#federatedExpectedRows","#federatedConfirmCancel","#federatedConfirmApply"].every(selector=>{' +
          'const rect=$(selector).getBoundingClientRect(), dialog=$("#federatedConfirmDlg").getBoundingClientRect();' +
          'return rect.width>0 && rect.height>0 && rect.left>=dialog.left && rect.right<=dialog.right && rect.top>=0 && rect.bottom<=Math.min(innerHeight, dialog.bottom); })';
        assert.ok(await evaluate(controls), `Review controls are clipped at ${width}x${height}`);
        await evaluate('$(".review-content").scrollTop = $(".review-content").scrollHeight;');
        assert.ok(await evaluate(controls), `Review controls moved with the preview at ${width}x${height}`);
        await evaluate('$(".review-content").scrollTop = 0;');
        if (width === 760) {
          assert.ok(await evaluate('$("#federatedAfter tbody tr").getBoundingClientRect().bottom <= $(".review-controls").getBoundingClientRect().top'),
            'The first after-preview row is clipped in a medium window');
          const png = await call('Page.captureScreenshot', {format:'png', fromSurface:true});
          await writeFile(join(reportDir, 'VeqSQL-review-1000.png'), Buffer.from(png.data, 'base64'));
        }
      }
      await endReview(null);
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM orders WHERE qty<>1')), 0);
      await submit('DROP TABLE orders', 'review');
      assert.notEqual(await evaluate('getComputedStyle($("#federatedCopyTarget")).display'), 'none');
      assert.equal(await evaluate('getComputedStyle($("#federatedAfterDetails")).display'), 'none');
      await endReview(null);
    });
    await runCase('Review limit settings keep labels, fields and help text separated', async () => {
      await call('Emulation.setDeviceMetricsOverride', {width:640, height:480, deviceScaleFactor:1, mobile:false});
      for (const [language, theme] of [['ja','light'], ['en','dark']]) {
        await evaluate(`setLanguage(${JSON.stringify(language)}); setTheme(${JSON.stringify(theme)}); $("#btnSettings").click();`);
        const gap = (first, second) => evaluate(`$(${JSON.stringify(second)}).getBoundingClientRect().top - $(${JSON.stringify(first)}).getBoundingClientRect().bottom`);
        assert.ok(await gap('label[for="reviewLimit"]', '#reviewLimit') >= 8);
        assert.ok(await gap('#reviewLimit', '#reviewLimitHelp') >= 8);
        assert.ok(await gap('#reviewLimitHelp', '#rejectUnverifiedWrites') >= 20);
        if (language === 'ja') {
          const png = await call('Page.captureScreenshot', {format:'png', fromSurface:true});
          await writeFile(join(reportDir, 'VeqSQL-settings.png'), Buffer.from(png.data, 'base64'));
        }
        await evaluate('$("#reviewLimit").value="custom"; $("#reviewLimit").dispatchEvent(new Event("change"));');
        assert.ok(await gap('#reviewLimitCustomLabel span', '#reviewLimitCustom') >= 6);
        assert.ok(await gap('#reviewLimitCustom', '#reviewLimitHelp') >= 8);
        await evaluate('$("#settingsCancel").click();');
      }
    });
    return;
  }
  if (mode === 'write-policy') {
    const fixtures = [
      ['LabSQLite', 'CREATE TABLE policy_probe AS SELECT 1 AS id', 'SELECT COUNT(*) FROM policy_probe'],
      ['LabAccess', 'SELECT order_id INTO policy_probe FROM vqs_change'],
      ['LabPostgreSQL', 'SELECT 1 AS id INTO TEMP TABLE policy_probe', 'SELECT COUNT(*) FROM policy_probe'],
      ['LabMySQL', 'SELECT 1 INTO @policy_probe'],
      ['LabMariaDB', 'SELECT 1 INTO @policy_probe'],
      ['LabSQLServer', 'SELECT 1 AS id INTO #policy_probe'],
      ['LabOracle', 'CALL DBMS_OUTPUT.ENABLE(1000)'],
    ];
    async function setStrict(checked) {
      await evaluate(`$("#btnSettings").click(); $("#rejectUnverifiedWrites").checked=${checked}; $("#settingsForm").requestSubmit();`);
      assert.equal(await evaluate('storedUnverifiedWritePolicy()'), checked);
    }
    for (const [engine, sql, check] of fixtures) {
      await runCase(engine + ' stops an unverified write before execution', async () => {
        await select(engine);
        await evaluate('setLanguage("en")');
        await setStrict(false);
        const originalCount = Number(await scalar('SELECT COUNT(*) FROM vqs_change'));
        const batch = sql + '; SELECT COUNT(*) FROM vqs_change';
        await submit(batch, 'review');
        assert.match(await evaluate('$("#federatedConfirmSummary").textContent'), /affected row count cannot be verified/);
        assert.equal(await evaluate('$("#federatedBefore").textContent.trim()'), sql);
        await evaluate('$("#federatedExpectedRows").value="1"; $("#federatedExpectedRows").dispatchEvent(new Event("input"));');
        assert.equal(await evaluate('$("#federatedConfirmApply").disabled'), true);
        await endReview(null);
        assert.equal(await evaluate('curTab().outcomes.length'), 1);
        assert.notEqual(await evaluate('curTab().outcomes[0].status'), 'ok');
        await setStrict(true);
        await submit(batch);
        assert.equal(await evaluate('curTab().outcomes.length'), 1);
        assert.match(await evaluate('curTab().outcomes[0].message'), /現在の接続または設定/);
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_change')), originalCount);
        if (check) {
          await submit(check);
          assert.notEqual(await evaluate('curTab().outcomes[0].status'), 'ok');
          await setStrict(false);
          await submit(sql, 'review');
          await endReview('RUN');
          assert.equal(await evaluate('curTab().outcomes[0].status'), 'ok', await evaluate('curTab().outcomes[0].message'));
          assert.equal(Number(await scalar(check)), 1);
          if (await evaluate('S.tx.has(curTab().conn)')) await rollback();
        }
      });
    }
    await runCase('LabPostgreSQL approves MERGE without a fabricated row preview', async () => {
      await select('LabPostgreSQL');
      await setStrict(false);
      await submit('SELECT 1 AS id INTO TEMP TABLE policy_merge', 'review');
      await endReview('RUN');
      assert.equal(await evaluate('curTab().outcomes[0].status'), 'ok');
      await evaluate('$("#btnCommit").click();');
      await until(() => evaluate('!S.tx.has(curTab().conn) && !S.busy.has(curTab().conn)'), 'Temporary table commit did not finish');
      await submit('MERGE INTO policy_merge AS target USING (VALUES (1)) AS source(id) ' +
        'ON target.id = source.id WHEN MATCHED THEN UPDATE SET id = 2', 'review');
      assert.match(await evaluate('$("#federatedConfirmSummary").textContent'), /affected row count cannot be verified/);
      await endReview('RUN');
      assert.equal(await evaluate('curTab().outcomes[0].status'), 'ok', await evaluate('curTab().outcomes[0].message'));
      assert.equal(Number(await scalar('SELECT id FROM policy_merge')), 2);
      await rollback();
      assert.equal(Number(await scalar('SELECT id FROM policy_merge')), 1);
    });
    await runCase('LabSQLServer holds EXEC for approval and stops the remaining batch on cancellation', async () => {
      await select('LabSQLServer');
      await setStrict(false);
      const sql = "EXEC sys.sp_executesql N'SELECT 1 AS review_check'";
      const batch = sql + '; SELECT 2';
      await submit(batch, 'review');
      assert.equal(await evaluate('$("#federatedBefore").textContent.trim()'), sql);
      await endReview(null);
      assert.equal(await evaluate('curTab().outcomes.length'), 1);
      assert.equal(await evaluate('curTab().outcomes[0].cancelled'), true);
      await setStrict(true);
      await submit(batch);
      assert.equal(await evaluate('curTab().outcomes.length'), 1);
      assert.match(await evaluate('curTab().outcomes[0].message'), /現在の接続または設定/);
    });
    return;
  }
  if (mode?.startsWith('msix-profile-')) {
    const profile = JSON.parse(readFileSync(0, 'utf8'));
    const id = JSON.stringify(profile.connectionId);
    const ping = `invoke("connect", {id:${id}}).then(()=>true,()=>false)`;
    const marker = 'SELECT 71038 AS msix_update_probe';
    if (mode === 'msix-profile-seed') {
      await runCase('Installed profile saves a connection and retrieves its stored credential', async () => {
        const config = { id:profile.connectionId, name:'MSIX profile verification', kind:'postgres',
          host:'127.0.0.1', port:profile.port, database:'veqsql_lab', user:'veqsql_lab',
          read_only:true, ssl_mode:'disable' };
        const args = JSON.stringify({config, password:profile.password});
        assert.equal(await evaluate('invoke("save_connection", ' + args + ').then(()=>true,()=>false)'), true,
          'The packaged app could not save the dedicated connection');
        assert.equal(await evaluate(ping), true, 'The packaged app could not connect using the stored credential');
        await evaluate(`invoke("disconnect", {id:${id}})`);
      });
      await runCase('Installed profile persists SQL history, tabs and saved results', async () => {
        await select('LabSQLite');
        await evaluate(`newTab("MSIX profile probe", "", curTab().conn);`);
        assert.equal(Number(await scalar(marker)), 71038);
        await evaluate(`invoke("save_query_result", {name:"msix_profile_probe", result:curTab().outcomes[0].result, statement:${JSON.stringify(marker)}})`);
        await evaluate('flushWorkspace()');
        await evaluate('VeqSqlQueryHistory.flush()');
        assert.equal(await evaluate(`invoke("list_sql_history").then(rows=>rows.some(row=>row.sql===${JSON.stringify(marker)}))`), true);
      });
    } else if (mode === 'msix-profile-drivers') {
      const failures = [];
      const driverCase = async (name, action) => {
        try { await runCase(name, action); } catch (error) { failures.push(`${name}: ${error.message}`); }
      };
      await driverCase('Installed packaged ODBC worker opens a dedicated native Access file', async () => {
        assert.ok(!/[;{}\r\n]/.test(profile.accessPath));
        const config = {id:profile.connectionId + '-odbc', name:'MSIX native Access', kind:'odbc',
          read_only:true, odbc_conn_str:`Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ={${profile.accessPath}};SAFESQL_MODE={access};`};
        const accessId = JSON.stringify(config.id);
        await evaluate(`invoke("save_connection", {config:${JSON.stringify(config)},password:null})`);
        try {
          const opened = await evaluate(`invoke("connect", {id:${accessId}}).then(()=>({ok:true}),err=>({ok:false,detail:String(err?.message || err)}))`);
          assert.ok(opened.ok, `Access connect failed: ${opened.detail}`);
          await evaluate('refreshConns()');
          await evaluate(`S.open.add(${accessId}); newTab("MSIX native Access", "", ${accessId});`);
          assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_order')), Number(labSize));
        } finally {
          await evaluate(`invoke("delete_connection", {id:${accessId}})`);
        }
      });
      await driverCase('Installed Oracle Managed provider reads the dedicated Oracle database', async () => {
        const config = {id:profile.connectionId + '-oracle', name:'MSIX Managed Oracle', kind:'odbc', user:'VEQSQL_LAB',
          read_only:true, odbc_conn_str:`Driver={Oracle Managed Provider};DBQ={//127.0.0.1:${profile.oraclePort}/FREEPDB1};SAFESQL_MODE={oracle-direct};`};
        const oracleId = JSON.stringify(config.id);
        const args = JSON.stringify({ config, password:profile.oraclePassword });
        assert.equal(await evaluate('invoke("save_connection", ' + args + ').then(()=>true,()=>false)'), true);
        try {
          assert.equal(await evaluate(`invoke("connect", {id:${oracleId}}).then(()=>true,()=>false)`), true,
            'The packaged app could not open the bundled Oracle Managed connection');
          await evaluate('refreshConns()');
          await evaluate(`S.open.add(${oracleId}); newTab("MSIX Managed Oracle", "", ${oracleId});`);
          assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_order')), Number(labSize));
        } finally {
          await evaluate(`invoke("delete_connection", {id:${oracleId}})`);
        }
      });
      assert.equal(failures.length, 0, failures.join('\n'));
    } else {
      await runCase('Updated package restores the connection, tabs, SQL history and saved results', async () => {
        assert.equal(await evaluate(`invoke("list_connections").then(rows=>rows.some(row=>row.id===${id}))`), true);
        assert.equal(await evaluate('S.tabs.some(tab=>tab.title==="MSIX profile probe" && tab.sql.includes("msix_update_probe"))'), true);
        assert.equal(await evaluate(`invoke("list_sql_history").then(rows=>rows.some(row=>row.sql===${JSON.stringify(marker)}))`), true);
        assert.equal(await evaluate('invoke("saved_result_info", {name:"msix_profile_probe"}).then(Boolean)'), true);
        assert.equal(await evaluate(ping), true, 'The updated package could not connect using the stored credential');
        await evaluate(`invoke("disconnect", {id:${id}})`);
      });
    }
    return;
  }
  if (mode === 'review-limit-stress') {
    await changeReviewLimit('unlimited');
    await evaluate('$("#languageSelect").value="ja"; $("#languageSelect").dispatchEvent(new Event("change"));');
    for (const [engine, begin] of [['LabPostgreSQL', 'BEGIN'], ['LabSQLServer', 'BEGIN TRANSACTION']]) {
      await runCase(engine + ' approves and rolls back a 100,000-row review', async () => {
        await select(engine);
        const table = 'vqs_qa_' + randomBytes(6).toString('hex');
        try {
          await submit(`${begin}; CREATE TABLE ${table}(id INT NOT NULL PRIMARY KEY, n INT NOT NULL); ` +
            `INSERT INTO ${table} SELECT order_id, 2 FROM vqs_order`);
          const setup = await evaluate('curTab().outcomes');
          assert.equal(setup.length, 3);
          assert.ok(setup.every(item => item.status === 'ok'), setup.find(item => item.status !== 'ok')?.message);
          assert.equal(await evaluate('S.tx.has(curTab().conn)'), true);
          assert.equal(Number(await scalar(`SELECT COUNT(*) FROM ${table}`)), 100000);
          await submit(`UPDATE ${table} SET n=3 WHERE id>0`, 'review');
          const summary = await evaluate('$("#federatedConfirmSummary").textContent');
          assert.match(summary, /対象：100000件/);
          assert.equal(await evaluate('$("#federatedBefore tbody").rows.length'), 50);
          await evaluate('$("#federatedExpectedRows").value="50"; $("#federatedExpectedRows").dispatchEvent(new Event("input"));');
          assert.equal(await evaluate('$("#federatedConfirmApply").disabled'), true);
          await endReview('100000');
          const outcome = await evaluate('curTab().outcomes[0]');
          assert.equal(outcome.status, 'ok', outcome.message);
          assert.equal(outcome.result.affected, 100000);
          assert.equal(Number(await scalar(`SELECT COUNT(*) FROM ${table} WHERE n=3`)), 100000);
        } finally {
          if (await evaluate('S.tx.has(curTab().conn)')) await rollback();
        }
        const metadata = engine === 'LabPostgreSQL' ? `SELECT CASE WHEN to_regclass('${table}') IS NULL THEN 0 ELSE 1 END` :
          `SELECT CASE WHEN OBJECT_ID('${table}', 'U') IS NULL THEN 0 ELSE 1 END`;
        assert.equal(Number(await scalar(metadata)), 0, 'Rollback must discard the test table as well');
      });
    }
    await runCase('PostgreSQL target acquisition times out under a real lock and leaves the UI responsive', async () => {
      await select('LabPostgreSQL');
      const original = Number(await scalar('SELECT amount_cents FROM vqs_change WHERE order_id=101'));
      const [command, ...args] = JSON.parse(postgresCommand);
      const locker = spawn(command, args, { windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'] });
      let output = '', errors = '', startError;
      const closed = new Promise(resolve => locker.once('close', resolve));
      locker.stdout.on('data', chunk => { output += chunk; });
      locker.stderr.on('data', chunk => { errors += chunk; });
      locker.on('error', error => { startError = error; });
      locker.stdin.on('error', error => { startError = error; });
      try {
        locker.stdin.write('BEGIN;\nLOCK TABLE vqs_change IN ACCESS EXCLUSIVE MODE;\n\\echo VEQSQL_QA_LOCKED\n');
        await until(() => {
          if (startError || locker.exitCode !== null) throw new Error('Dedicated lock failed: ' + (startError?.message || errors));
          return output.includes('VEQSQL_QA_LOCKED');
        }, 'Dedicated PostgreSQL table lock did not start');
        const sql = 'UPDATE vqs_change SET amount_cents=amount_cents+1 WHERE order_id=101; ' +
          "INSERT INTO vqs_change (order_id,amount_cents,note_text) VALUES (987654321,4,'QA timeout')";
        const started = Date.now();
        await evaluate('globalThis.qaPrior=curTab().outcomes; editor.value=' + JSON.stringify(sql) + '; saveEditor(); $("#btnRun").click();');
        await until(() => evaluate('!!runActivity.get(curTab()) && !$("#btnStop").disabled'), 'Execution did not start');
        await delay(3000);
        assert.equal(await evaluate('!!runActivity.get(curTab()) && !$("#federatedConfirmDlg").open'), true);
        await evaluate('$("#btnSettings").click();');
        assert.equal(await evaluate('$("#settingsDlg").open'), true);
        await evaluate('$("#settingsCancel").click();');
        await settled(145);
        assert.ok(Date.now() - started >= 118000);
        const outcome = await evaluate('curTab().outcomes');
        assert.equal(outcome.length, 1);
        assert.match(outcome[0].message, /対象行の確認が120秒でタイムアウト/);
        assert.equal(await evaluate('$("#federatedConfirmDlg").open'), false);
        assert.equal(await evaluate('$("#btnCommit").disabled'), true);
        locker.stdin.write('SELECT amount_cents, (SELECT COUNT(*) FROM vqs_change WHERE order_id=987654321) FROM vqs_change WHERE order_id=101;\n');
        await until(() => output.split(/\r?\n/).includes(`${original}|0`), 'Database did not preserve the original row or block the following INSERT');
      } finally {
        locker.stdin.end('ROLLBACK;\n\\q\n');
        if (!await Promise.race([closed.then(() => true), delay(5000, false)])) locker.kill();
      }
    });
    return;
  }
  if (mode === 'review-limit' && Number(labSize)) {
    const failures = [];
    await changeReviewLimit('10000');
    await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change"));');
    for (const engine of expected) {
      try {
        await runCase(engine + ' confirms a reviewed mutation and rolls it back', async () => {
          await select(engine);
          const query = 'SELECT amount_cents FROM vqs_change WHERE order_id=101';
          const old = Number(await scalar(query));
          await submit('UPDATE vqs_change SET amount_cents=amount_cents+1 WHERE order_id=101', 'review');
          await endReview('1');
          const outcome = await evaluate('curTab().outcomes[0]');
          assert.equal(outcome.status, 'ok', outcome.message);
          assert.equal(outcome.result.affected, 1);
          assert.equal(await evaluate('S.tx.has(curTab().conn)'), true);
          assert.equal(Number(await scalar(query)), old + 1);
          await rollback();
          assert.equal(Number(await scalar(query)), old);
        });
      } catch (error) {
        failures.push(engine);
        if (await evaluate('S.tx.has(curTab().conn)')) await rollback();
      }
    }
    assert.equal(failures.length, 0, failures.join(', '));
    return;
  }
  if (mode === 'review-limit') {
    await select('LabSQLite');
    await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change"));');
    await runCase('Review limit: default boundary, custom setting and approval of 100,000 rows', async () => {
      await submit('CREATE TABLE bulk(id INTEGER PRIMARY KEY,n INTEGER); WITH RECURSIVE seq(i) AS ' +
        '(VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<100000) INSERT INTO bulk SELECT i,2 FROM seq');
      await evaluate('$("#btnCommit").click();');
      await until(() => evaluate('!S.tx.has(curTab().conn)'), 'Fixture commit did not finish');
      await submit('UPDATE bulk SET n=3 WHERE id<=5001');
      assert.match(await evaluate('curTab().outcomes[0].message'), /5,001.*5,000/);
      for (const [limit, count] of [['5000', 100], ['5000', 5000], ['10000', 5001], ['unlimited', 100000]]) {
        await changeReviewLimit(limit);
        await submit('UPDATE bulk SET n=3 WHERE id<=' + count, 'review');
        const summary = await evaluate('$("#federatedConfirmSummary").textContent');
        assert.match(summary, new RegExp('Rows: ' + count));
        assert.equal(await evaluate('$("#federatedBefore tbody").rows.length'), Math.min(50, count));
        assert.equal(await evaluate('$("#federatedConfirmApply").disabled'), true);
        await endReview(String(count));
        const outcome = await evaluate('curTab().outcomes[0]');
        assert.equal(outcome.status, 'ok', outcome.message);
        assert.equal(outcome.result.affected, count);
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM bulk WHERE n=3')), count);
        await rollback();
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM bulk WHERE n=3')), 0);
      }
    });
    await runCase('Native review expires after 120 seconds without executing any SQL after the preview', async () => {
      // This timed case requires an unanswered dialog even on an interactive QA desktop.
      await evaluate('globalThis.qaExpiryTab = curTab(); globalThis.qaExpiryEvents = [];' +
        'globalThis.qaExpiryInput = new AbortController();' +
        'for (const type of ["keydown", "click", "beforeinput", "cancel"]) {' +
        'window.addEventListener(type, event => { if (event.isTrusted) {' +
        'qaExpiryEvents.push(type); event.preventDefault(); event.stopImmediatePropagation(); }' +
        '}, {capture:true, signal:qaExpiryInput.signal}); }');
      const started = performance.now();
      let state;
      try {
        await submit('UPDATE bulk SET n=3 WHERE id=1; INSERT INTO bulk VALUES(100001,4)', 'review');
        await settled(140);
        state = await evaluate('({result:qaExpiryTab.outcomes, events:qaExpiryEvents, sameTab:curTab()===qaExpiryTab, status:$("#stMsg").textContent})');
      } finally {
        await evaluate('qaExpiryInput.abort()');
      }
      const result = state.result;
      const elapsed = Math.round(performance.now() - started);
      assert.equal(result.length, 1, JSON.stringify({elapsed, ...state}));
      assert.match(result[0].message, /120/, JSON.stringify({elapsed, ...state}));
      assert.ok(elapsed >= 118000, `Review expired after ${elapsed} ms`);
      assert.equal(await evaluate('$("#federatedConfirmDlg").open'), false);
      assert.equal(Number(await scalar('SELECT COUNT(*) FROM bulk WHERE n<>2')), 0);
    });
    return;
  }
  if (Number(labSize)) {
    for (const engine of expected) {
      await runCase(engine + ' connection and seeded row count', async () => {
        await select(engine);
        assert.equal(Number(await scalar('SELECT COUNT(*) FROM vqs_order')), Number(labSize));
      });
    }
    await runCase('Join all seven database engines from one SQL statement', async () => {
      await select('LabSQLite');
      const sql = await readFile(new URL('../docs/acceptance/windows-db-lab/sql/31-cross-db-seven.sql', import.meta.url), 'utf8');
      await submit(sql);
      const result = await evaluate('curTab().outcomes[0]');
      assert.equal(result.status, 'ok', result.message);
      assert.deepEqual(result.result.rows.map(row => row.map(cell => Number(cell.v))),
        [[101, 875], [102, 1750], [103, -525]]);
    });
    return;
  }

  await select('LabSQLite');
  await runCase('English and Japanese DDL help', async () => {
    for (const language of ['en', 'ja']) {
      await evaluate('$("#languageSelect").value=' + JSON.stringify(language) +
        '; $("#languageSelect").dispatchEvent(new Event("change")); $("#helpMenu").open=true; $("#btnDdlHelp").click();');
      await until(() => evaluate('$("#ddlHelpDatabase").options.length===7 && !$("#ddlHelpDatabase").disabled'), 'DDL help did not load');
      await evaluate('$("#ddlHelpDatabase").value="Oracle"; $("#ddlHelpDatabase").dispatchEvent(new Event("change"));');
      const content = await evaluate('$("#ddlHelpRows").textContent');
      assert.match(content, language === 'en' ? /Blocked by VeqSQL/ : /VeqSQL.*\u62d2\u5426/);
      await evaluate('$("#ddlHelpDlg").close();');
    }
    await evaluate('$("#languageSelect").value="en"; $("#languageSelect").dispatchEvent(new Event("change"));');
  });
  const before = 'SELECT label FROM smoke_items WHERE id=1';
  const update = "UPDATE smoke_items SET label='after' WHERE id=1";
  await runCase('Inline SQL parameters', async () => {
    assert.equal(await scalar('-- @param wanted = 1\nSELECT label FROM smoke_items WHERE id=:wanted'), 'before');
  });
  await runCase('Mandatory WHERE, wrong count, cancellation and rollback', async () => {
    await submit("UPDATE smoke_items SET label='wrong'");
    assert.match(await evaluate('curTab().outcomes[0].message'), /WHERE/);
    await submit(update + "; INSERT INTO smoke_items VALUES(3, 'should not run')", 'review');
    assert.match(await evaluate('$("#federatedBefore").textContent'), /before/);
    assert.match(await evaluate('$("#federatedAfter").textContent'), /after/);
    await evaluate('$("#federatedExpectedRows").value="2"; $("#federatedExpectedRows").dispatchEvent(new Event("input"));');
    assert.equal(await evaluate('$("#federatedConfirmApply").disabled'), true);
    await endReview(null);
    assert.equal(await scalar(before), 'before');
    assert.equal(Number(await scalar('SELECT COUNT(*) FROM smoke_items')), 2);
    await submit(update, 'review');
    await endReview('1');
    assert.equal(await evaluate('S.tx.has(curTab().conn)'), true);
    assert.equal(await scalar(before), 'after');
    await evaluate('tx("tx_rollback","Rollback complete")');
    assert.equal(await evaluate('S.tx.has(curTab().conn)'), false);
    assert.equal(await scalar(before), 'before');
  });
  await runCase('DROP review requires the target name', async () => {
    await submit('DROP TABLE main.smoke_items', 'review');
    await evaluate('$("#federatedExpectedRows").value="DROP"; $("#federatedExpectedRows").dispatchEvent(new Event("input"));');
    assert.equal(await evaluate('$("#federatedConfirmApply").disabled'), true);
    assert.match(await evaluate('$("#federatedConfirmSummary").textContent'), /main\.smoke_items/);
    await endReview(null);
    assert.equal(await scalar(before), 'before');
  });

  await runCase('Comparison evidence keeps the update uncommitted', async () => {
    const query = 'SELECT id,label FROM smoke_items WHERE id=1 ORDER BY id';
    await evaluate('$("#autoCompare").checked=true;');
    await submit(query);
    assert.equal(await evaluate('curTab().comparisonBaselines?.length'), 1);
    await submit(update + '; ' + query, 'review');
    await endReview('1');
    assert.equal(await evaluate('S.tx.has(curTab().conn)'), true);
    assert.deepEqual(await evaluate('(()=>{const p=evidence.pairs[curTab().evidenceIndex];return [p.before.rows[0][1].v,p.after.rows[0][1].v]})()'),
      ['before', 'after']);
    await evaluate('$("#autoCompare").checked=false; $("#btnRollback").click();');
    await until(() => evaluate('!S.tx.has(curTab().conn)'), 'Comparison rollback did not complete');
    assert.equal(await scalar(before), 'before');
  });

  await runCase('Save a result in VeqSQL and join it to another database', async () => {
    await submit('SELECT id,label FROM smoke_items WHERE id=1');
    await until(() => evaluate('$("#gridWrap td.rn") !== null'), 'Result grid did not render');
    await evaluate('$("#gridWrap td.rn").dispatchEvent(new MouseEvent("contextmenu", {bubbles:true, cancelable:true}));' +
      '[...$("#ctx").querySelectorAll("button")].find(button=>button.textContent.startsWith("Register results in VeqSQL")).click();');
    await evaluate('$("#saveResultName").value="qa_snapshot"; $("#saveResultForm").requestSubmit();');
    await until(() => evaluate('$(".saved-tree-scroll")?.textContent.includes("qa_snapshot")'), 'Saved result did not appear');
    assert.equal(await scalar('SELECT s.label FROM "VEQSQL".qa_snapshot AS s ' +
      'JOIN "LabSQLite".smoke_items AS t ON t.id=s.id WHERE t.id=1'), 'before');
  });

  await runCase('Wide result preserves all column values', async () => {
    await submit('SELECT ' + Array.from({ length: 128 }, (_, index) => `${index} AS col_${index}`).join(','));
    assert.deepEqual(await evaluate('(()=>{const r=curTab().outcomes[0].result;return [r.columns.length,Number(r.rows[0].at(-1).v)]})()'),
      [128, 127]);
  });

  await runCase('Heavy SQL cancellation and safe reuse', async () => {
    const sql = 'WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) ' +
      "SELECT sum(x) FROM n; INSERT INTO smoke_items VALUES(3, 'must not run')";
    await evaluate('globalThis.qaPrior=curTab().outcomes; setMsg(""); editor.value=' + JSON.stringify(sql) + '; saveEditor(); $("#btnRun").click();');
    await until(() => evaluate('!$("#btnStop").disabled'), 'Stop button never became available');
    await evaluate('$("#btnStop").click(); true');
    await settled();
    assert.equal(await evaluate('curTab().outcomes.some(o=>o.cancelled)'), true);
    assert.equal(Number(await scalar('SELECT COUNT(*) FROM smoke_items')), 2);
  });

  async function memory(label, round) {
    const heap = await call('Runtime.getHeapUsage');
    const dom = await call('Memory.getDOMCounters');
    assert.ok(heap.usedSize > 0 && dom.nodes > 0, 'WebView memory counters unavailable');
    samples.push({ label, round, jsUsedBytes: heap.usedSize, jsTotalBytes: heap.totalSize, domNodes: dom.nodes });
  }
  await runCase('Large results, row cap, virtual scrolling and WebView heap', async () => {
    await memory('baseline', 0);
    for (let round = 1; round <= Number(rounds); round++) {
      await submit('WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<150000) ' +
        "SELECT x, printf('%064d',x) AS payload FROM n");
      assert.deepEqual(await evaluate('(()=>{const r=curTab().outcomes[0].result;return [r.rows.length,r.truncated,Number(r.rows.at(-1)[0].v)]})()'),
        [100000, true, 100000]);
      await until(() => evaluate('$("#gridWrap table.grid") !== null'), 'Result grid did not render');
      assert.ok(await evaluate('$("#gridWrap").querySelectorAll("tbody tr:not(.virtual-spacer)").length < 500'));
      await evaluate('$("#gridWrap").scrollTop=$("#gridWrap").scrollHeight; $("#gridWrap").dispatchEvent(new Event("scroll"));');
      await until(() => evaluate('Number($("#gridWrap tbody tr:not(.virtual-spacer) td.rn:last-child")?.textContent || 0) > 90000 || $("#gridWrap tbody tr:not(.virtual-spacer):last-of-type")?.textContent.includes("100000") || [...$("#gridWrap").querySelectorAll("tbody td.rn")].some(cell=>Number(cell.textContent)>99000)'),
        'Virtual grid did not reach the final rows');
      await memory('large', round);
      assert.equal(Number(await scalar('SELECT 42')), 42);
      await memory('small', round);
    }
    const highest = Math.max(...samples.map(sample => sample.jsUsedBytes));
    if (Number(maxWebviewMib)) assert.ok(highest <= Number(maxWebviewMib) * 1024 ** 2, 'WebView heap limit exceeded');
  });
}

let webview;
try {
  webview = await openWebView();
  const pace = Number(process.env.VEQSQL_TEST_VISUAL_DELAY_MS || 0);
  if (!Number.isInteger(pace) || pace < 0 || pace > 3000) throw new Error('VEQSQL_TEST_VISUAL_DELAY_MS must be 0 to 3000');
  if (pace) {
    const originalEval = webview.eval.bind(webview);
    webview.eval = async expression => {
      // Delay UI actions only, never polling or transaction/scheduler timers.
      if (/\.click\s*\(\s*\)/.test(expression)) {
        const targets = [...expression.matchAll(/\$\(["'](#[\w-]+)["']\)\s*\.click\s*\(\s*\)/g)].map(m => m[1]);
        console.log('操作: ' + (targets.join(', ') || '画面のボタン'));
        await delay(pace);
        const result = await originalEval(expression);
        await delay(pace);
        return result;
      }
      return originalEval(expression);
    };
  }
  await main(webview);
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
} finally {
  webview?.close();
  await writeFile(join(reportDir, mode.startsWith('macro-restore-') ? `desktop-results-${mode}.json` : 'desktop-results.json'), JSON.stringify({ cases, memorySamples: samples }, null, 2));
}

