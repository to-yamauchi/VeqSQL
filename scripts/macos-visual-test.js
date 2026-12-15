(async () => {
  const invoke = window.__TAURI__.core.invoke;
  const config = await invoke('visual_test_config');
  const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
  const log = message => invoke('visual_test_event', { message });
  async function action(name, selector, check) {
    const element = document.querySelector(selector);
    if (!element || !element.getClientRects().length || element.disabled) throw new Error(`${name}: 操作対象が見つからないか無効です`);
    element.style.outline = '4px solid #ffca28';
    await log(`操作前: ${name}`); await wait(config.delay);
    element.click();
    await log(`操作後: ${name}`); await wait(config.delay);
    element.style.outline = '';
    if (check && !check()) throw new Error(`${name}: 期待した画面になりませんでした`);
  }
  try {
    await wait(5000);
    const checks = {
      1: async () => { await action('設定を開く','#btnSettings',()=>document.querySelector('#settingsDlg').open); await action('設定を閉じる','#settingsCancel',()=>!document.querySelector('#settingsDlg').open); },
      2: async () => { const before=document.documentElement.dataset.theme; await action('テーマを切り替える','#btnTheme',()=>document.documentElement.dataset.theme!==before); await action('テーマを戻す','#btnTheme',()=>document.documentElement.dataset.theme===before); },
      3: async () => { const select=document.querySelector('#languageSelect'); if (!select || ![...select.options].some(o=>o.value==='en')) throw new Error('英語が選択できません'); const original=select.value; for(const value of ['en',original]) { select.style.outline='4px solid #ffca28'; await log(`操作前: 言語を ${value} に変更`); await wait(config.delay); select.value=value; select.dispatchEvent(new Event('change',{bubbles:true})); await log(`操作後: 言語を ${value} に変更`); await wait(config.delay); if(select.value!==value) throw new Error('言語の選択に失敗しました'); select.style.outline=''; } },
      4: async () => { await action('接続追加を開く','#btnNewConn',()=>document.querySelector('#connDlg').open); await action('接続追加を閉じる','#connCancel',()=>!document.querySelector('#connDlg').open); },
      5: async () => {
        const select=document.querySelector('#languageSelect'), editor=document.querySelector('#editor');
        if(!select || !editor) throw new Error('言語またはSQL入力欄がありません');
        const originalLanguage=select.value, originalSql=editor.value;
        const sql="SELECT '日本語 <raw> مرحبا' AS value;", diagnostic='vendor: 未知のDB診断 <raw> مرحبا';
        try {
          editor.value=sql; editor.dispatchEvent(new Event('input',{bubbles:true}));
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            if(![...select.options].some(option=>option.value===language)) throw new Error(`${language}: 言語がありません`);
            await log(`操作前: 言語を ${language} に変更`); await wait(config.delay);
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));await wait(config.delay);
            if(document.documentElement.lang!==language || document.documentElement.dir!==(language==='ar'?'rtl':'ltr')) throw new Error(`${language}: 画面の言語または方向が不正です`);
            if(editor.value!==sql || getComputedStyle(editor).direction!=='ltr') throw new Error(`${language}: SQL原文または方向が変わりました`);
            if (language==='ar' || language==='hi') {
              const placeholder=getComputedStyle(editor,'::placeholder'), body=getComputedStyle(document.body);
              if(placeholder.fontFamily!==body.fontFamily) throw new Error(`${language}: SQL欄の案内フォントが不正です`);
              if(language==='ar' && placeholder.textAlign!=='right') throw new Error(`${language}: SQL欄の案内位置が不正です`);
            }
            if(document.querySelector('#btnSettings').textContent!==SafeSqlI18n.translate('settings')) throw new Error(`${language}: 設定ラベルが不正です`);
            if(SafeSqlI18n.translateText(diagnostic)!==diagnostic) throw new Error(`${language}: 未知のDB診断が変わりました`);
            await log(`確認済み: ${language}`);
          }
        } finally {
          editor.value=originalSql;editor.dispatchEvent(new Event('input',{bubbles:true}));
          select.value=originalLanguage;select.dispatchEvent(new Event('change',{bubbles:true}));
        }
      },
      6: async () => {
        const select=document.querySelector('#languageSelect'), original=select.value;
        const wrap=document.createElement('div'), info=document.createElement('div');
        wrap.style.cssText='position:fixed;left:-10000px;top:0;width:800px';document.body.append(wrap);
        try {
          select.value='ar';select.dispatchEvent(new Event('change',{bubbles:true}));
          const plan=JSON.stringify([{Plan:{'Node Type':'Seq Scan','Relation Name':'عملاء','Plan Rows':3,'Total Cost':2,Filter:'name = <img src=x>'}}]);
          VeqSqlExecutionPlan.render({result:{columns:['QUERY PLAN'],rows:[[{t:'Text',v:plan}]],elapsed_ms:0}},wrap,info,'postgres','');
          const pick=selector=>{const e=wrap.querySelector(selector);return {text:e?.textContent,direction:e && getComputedStyle(e).direction};};
          const operation=pick('.plan-tree-row strong'), object=pick('.plan-tree-object'), detail=pick('.plan-tree-detail'), estimate=pick('.plan-tree-estimates');
          if(operation.text!=='Seq Scan' || operation.direction!=='ltr' || object.text!=='عملاء' || object.direction!=='rtl' || !detail.text?.includes('<img src=x>') || detail.direction!=='ltr' || estimate.direction!=='ltr' || wrap.querySelectorAll('img').length) throw new Error('実行計画の原文または方向が不正です');
        } finally {wrap.remove();select.value=original;select.dispatchEvent(new Event('change',{bubbles:true}));}
      },
      7: async () => {
        const select=document.querySelector('#languageSelect'), original=select.value;
        const table=document.createElement('table');document.body.append(table);
        try {
          select.value='ar';select.dispatchEvent(new Event('change',{bubbles:true}));
          table.innerHTML='<tbody><tr>'+cell({t:'Int',v:-1234},0)+cell({t:'Float',v:-12.5},1)+'</tr></tbody>';
          const cells=[...table.querySelectorAll('td.num')];
          if(cells.length!==2 || cells[0].textContent!=='-1234' || Number(cells[1].textContent)!==-12.5 || cells.some(value=>getComputedStyle(value).direction!=='ltr')) throw new Error('結果表の負数または表示方向が不正です');
        } finally {table.remove();select.value=original;select.dispatchEvent(new Event('change',{bubbles:true}));}
      },
      8: async () => {
        const select=document.querySelector('#languageSelect'), original=select.value;
        const table=document.createElement('table'), value={t:'Bytes',v:42};document.body.append(table);
        try {
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));
            table.innerHTML='<tbody><tr>'+cell(value,0)+'</tr></tbody>';
            const item=table.querySelector('td.bin');
            if(!item || item.textContent!==SafeSqlI18n.translate('binary_size',{count:42}) || item.dir!=='auto' || value.v!==42 || table.querySelectorAll('img').length) throw new Error(`${language}: バイナリサイズ表示が不正です`);
          }
        } finally {table.remove();select.value=original;select.dispatchEvent(new Event('change',{bubbles:true}));}
      },
      9: async () => {
        const select=document.querySelector('#languageSelect'), originalLanguage=select.value, originalTab=curTab();
        const source='veqsql-macro 2\nmacro "QA"\nuse connection "qa_missing_connection"\nrows = query "qa_missing_query"\n';
        let tab;
        try {
          for(let i=0;i<100 && !globalThis.VeqSqlMacroTabs?.enabled;i++) await wait(100);
          if(!globalThis.VeqSqlMacroTabs?.enabled) throw new Error('マクロ検証機能が利用できません');
          newTab('QA macro',source,null,'macro');tab=curTab();
          await globalThis.VeqSqlMacroTabs.validate();
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));
            const result=document.querySelector('#macroTabOutput').textContent;
            if(!result.includes(SafeSqlI18n.translate('macro_refs_missing')) || !result.includes('qa_missing_query') || editor.value!==source) throw new Error(`${language}: マクロ検証結果または原文が不正です`);
          }
          document.querySelector('#macroTabHelp').click();
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));
            if(!document.querySelector('#macroTabOutput').textContent.includes(SafeSqlI18n.translate('macro_help_text')) || editor.value!==source) throw new Error(`${language}: マクロヘルプまたは原文が不正です`);
          }
          document.querySelector('#macroTabHistory').click();
          for(let i=0;i<200 && tab.macroBusy;i++) await wait(100);
          if(tab.macroBusy || tab.macroOutputKind!=='history') throw new Error('マクロ履歴を表示できません');
          for(const language of ['ar','hi']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));
            const output=document.querySelector('#macroTabOutput');
            if(getComputedStyle(output).fontFamily!==getComputedStyle(document.body).fontFamily || editor.value!==source) throw new Error(`${language}: 履歴フォントまたはマクロ原文が不正です`);
          }
          await globalThis.VeqSqlMacroTabs.validate();
          const output=document.querySelector('#macroTabOutput');
          if(output.classList.contains('macro-history-output') || getComputedStyle(output).fontFamily===getComputedStyle(document.body).fontFamily || editor.value!==source) throw new Error('検証結果のフォントまたはマクロ原文が不正です');
        } finally {
          if(tab && S.tabs.includes(tab)) closeTab(S.tabs.indexOf(tab));
          if(S.tabs.includes(originalTab)) selectTab(S.tabs.indexOf(originalTab));
          select.value=originalLanguage;select.dispatchEvent(new Event('change',{bubbles:true}));
        }
      },
      10: async () => {
        const select=document.querySelector('#languageSelect'), original=select.value;
        const name=`visual-i18n-${crypto.randomUUID()}`,sql='SELECT 77123', dialog=document.querySelector('#macroQueryNameDlg');
        let created=false;
        try {
          for(let i=0;i<100 && !globalThis.VeqSqlMacroTabs?.enabled;i++) await wait(100);
          if(!globalThis.VeqSqlMacroTabs?.enabled) throw new Error('マクロ機能が利用できません');
          await invoke('create_macro_query',{name,sql});created=true;
          await VeqSqlMacroQuerySidebar.refresh();
          const button=[...document.querySelectorAll('#macroQuerySidebarList button')].find(item=>item.textContent===name);
          if(!button) throw new Error('試験用クエリが一覧にありません');
          button.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true}));
          const rename=[...document.querySelectorAll('#ctx button')].find(item=>item.textContent.includes(SafeSqlI18n.translate('macro_query_rename')));
          if(!rename) throw new Error('名前変更メニューがありません');
          rename.click();if(!dialog.open) throw new Error('名前変更画面が開きません');
          const input=document.querySelector('#macroQueryNewName');input.value=' ';document.querySelector('#macroQueryNameSave').click();input.value='QA 日本語 <raw>';
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));
            if(document.querySelector('#macroQueryNameTitle').textContent!==SafeSqlI18n.translate('macro_query_rename') || document.querySelector('#macroQueryNameStatus').textContent!==SafeSqlI18n.translate('macro_query_error') || input.value!=='QA 日本語 <raw>' || !dialog.open) throw new Error(`${language}: 名前変更画面の翻訳または入力値が不正です`);
          }
        } finally {
          if(dialog.open) document.querySelector('#macroQueryNameCancel').click();
          if(created) await invoke('delete_macro_query',{name,expected:sql});
          select.value=original;select.dispatchEvent(new Event('change',{bubbles:true}));
        }
      },
      11: async () => {
        const select=document.querySelector('#languageSelect'),original=select.value;
        const host=document.createElement('div'), tab=document.createElement('button');
        host.append(tab);document.body.append(host);
        try {
          VeqSqlResultColumns.attachMenu(host,tab,{result:{columns:['顧客 <raw>','مرحبا'],rows:[]},onSelect(){},onChange(){}});
          host.querySelector('.rtab-menu').click();
          const dialog=document.querySelector('.column-settings');
          if(!dialog?.open) throw new Error('結果列設定が開きません');
          const first=dialog.querySelector('input');first.checked=false;first.dispatchEvent(new Event('change'));
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));
            const labels=[...dialog.querySelectorAll('.column-settings-row span')].map(e=>e.textContent);
            const checked=[...dialog.querySelectorAll('input')].map(e=>e.checked);
            const keys=['result_column_show_all','cancel','result_column_apply'];
            const buttons=[...dialog.querySelectorAll('.actions button')].map(e=>e.textContent);
            if(dialog.querySelector('h2').textContent!==SafeSqlI18n.translate('result_column_visibility') || dialog.querySelector('p').textContent!==SafeSqlI18n.translate('result_column_visibility_help') || labels.join('|')!=='1. 顧客 <raw>|2. مرحبا' || checked.join(',')!=='false,true' || buttons.some((text,index)=>text!==SafeSqlI18n.translate(keys[index])) || buttons.length!==keys.length) throw new Error(`${language}: 結果列設定の翻訳または入力状態が不正です`);
          }
        } finally {
          const dialog=document.querySelector('.column-settings');if(dialog){dialog.close();dialog.remove();}host.remove();
          select.value=original;select.dispatchEvent(new Event('change',{bubbles:true}));
        }
      },
      12: async () => {
        const select=document.querySelector('#languageSelect'), original=select.value, originalTab=curTab();
        const source='veqsql-macro 2\nmacro "QA"\nuse connection "qa_missing_connection"\nrows = query "qa_missing_query"\n';
        let tab;
        try {
          for(let i=0;i<100 && !globalThis.VeqSqlMacroTabs?.enabled;i++) await wait(100);
          if(!globalThis.VeqSqlMacroTabs?.enabled) throw new Error('マクロ機能が利用できません');
          for(let i=0;i<100 && document.querySelector('#macroTaskSection').hidden;i++) await wait(100);
          if(document.querySelector('#macroTaskSection').hidden) throw new Error('タスク機能が利用できません');
          newTab('QA task',source,null,'macro');tab=curTab();tab.file={id:1};tab.savedText=source;
          document.querySelector('#macroTaskNew').click();
          const dialog=document.querySelector('#macroTaskDlg');
          for(let i=0;i<100 && !dialog.open;i++) await wait(100);
          if(!dialog.open) throw new Error('タスク登録画面が開きません');
          const name=document.querySelector('#macroTaskName'),frequency=document.querySelector('#macroScheduleType');
          name.value='QA 日本語 <raw>';frequency.value='weekly';frequency.dispatchEvent(new Event('change'));
          document.querySelector('#macroScheduleDate').value='';document.querySelector('#macroScheduleTime').value='';
          document.querySelector('#macroTaskForm').dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}));
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));
            if(document.querySelector('#macroTaskFormStatus').textContent!==SafeSqlI18n.translate('macro_schedule_required') || name.value!=='QA 日本語 <raw>' || frequency.value!=='weekly' || editor.value!==source || !dialog.open) throw new Error(`${language}: タスク登録画面の翻訳または入力値が不正です`);
          }
        } finally {
          const dialog=document.querySelector('#macroTaskDlg');if(dialog.open) document.querySelector('#macroTaskCancel').click();
          if(tab && S.tabs.includes(tab)) {tab.file=null;closeTab(S.tabs.indexOf(tab));}
          if(S.tabs.includes(originalTab)) selectTab(S.tabs.indexOf(originalTab));
          select.value=original;select.dispatchEvent(new Event('change',{bubbles:true}));
        }
      },
      13: async () => {
        const select=document.querySelector('#languageSelect'),original=select.value;
        const sql=`SELECT '日本語 <raw> مرحبا' /* visual-${crypto.randomUUID()} */`;
        try {
          VeqSqlQueryHistory.record({connectionId:'visual-qa',connection:'QA <raw>',kind:'statement',sql});
          await VeqSqlQueryHistory.flush();document.querySelector('#btnSqlHistory').click();
          const dialog=document.querySelector('#sqlHistoryDlg');
          let item;
          for(let i=0;i<100;i++) {item=[...document.querySelector('#sqlHistoryList').children].find(entry=>entry.historyEntry?.sql===sql);if(item)break;await wait(100);}
          if(!dialog.open || !item) throw new Error('試験用SQL履歴が表示されません');
          item.click();
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));
            item=[...document.querySelector('#sqlHistoryList').children].find(entry=>entry.historyEntry?.sql===sql);
            if(document.querySelector('#sqlHistorySql').textContent!==sql || item?.getAttribute('aria-pressed')!=='true' || !item.querySelector('.sql-history-meta').textContent.includes(SafeSqlI18n.translate('sql_history_statement'))) throw new Error(`${language}: 履歴の翻訳・SQL原文・選択が不正です`);
          }
        } finally {
          const dialog=document.querySelector('#sqlHistoryDlg');if(dialog.open)dialog.close();
          select.value=original;select.dispatchEvent(new Event('change',{bubbles:true}));
        }
      },
      14: async () => {
        const select=document.querySelector('#languageSelect'),original=select.value;
        const dialog=document.querySelector('#businessCalendarDlg');
        try {
          document.querySelector('#businessCalendarOpen').click();
          for(let i=0;i<100 && (!dialog.open || document.querySelectorAll('#businessWeekdays input').length!==7);i++) await wait(100);
          if(!dialog.open || document.querySelectorAll('#businessWeekdays input').length!==7) throw new Error('営業日カレンダーが開きません');
          const checks=[...document.querySelectorAll('#businessWeekdays input')];checks[0].checked=!checks[0].checked;
          const expectedChecks=checks.map(input=>input.checked),day=document.querySelector('#businessWeekDay'),date=document.querySelector('#businessManualDate');
          day.value='3';date.value='2030-06-25';
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));
            const current=[...document.querySelectorAll('#businessWeekdays input')].map(input=>input.checked);
            const labels=[...day.options].map(option=>option.textContent),expected=VeqSqlLocaleFormat.weekdays(document.documentElement.lang);
            if(JSON.stringify(current)!==JSON.stringify(expectedChecks) || day.value!=='3' || date.value!=='2030-06-25' || JSON.stringify(labels)!==JSON.stringify(expected)) throw new Error(`${language}: 営業日カレンダーの言語または入力状態が不正です`);
          }
        } finally {
          if(dialog.open)document.querySelector('#businessCalendarClose').click();
          select.value=original;select.dispatchEvent(new Event('change',{bubbles:true}));
        }
      },
      15: async () => {
        const select=document.querySelector('#languageSelect'),original=select.value,dialog=document.querySelector('#licensesDlg');
        try {
          document.querySelector('#btnLicenses').click();
          for(let i=0;i<150 && (document.querySelector('#licenseContent').hidden || !document.querySelector('#licenseCategories button'));i++) await wait(100);
          if(!dialog.open || document.querySelector('#licenseContent').hidden) throw new Error('ライセンス一覧を読み込めません');
          const text=document.querySelector('#licenseText').textContent,name=document.querySelector('#licenseName').textContent,documentValue=document.querySelector('#licenseDocuments').value;
          if(!name || !text) throw new Error('ライセンス本文がありません');
          for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));
            const buttons=[...document.querySelectorAll('#licenseCategories button[data-i18n]')];
            if(!buttons.length || buttons.some(button=>button.textContent!==SafeSqlI18n.translate(button.dataset.i18n)) || document.querySelector('#licenseText').textContent!==text || document.querySelector('#licenseName').textContent!==name || document.querySelector('#licenseDocuments').value!==documentValue) throw new Error(`${language}: ライセンス一覧の翻訳または本文が不正です`);
          }
        } finally {
          if(dialog.open)dialog.close();select.value=original;select.dispatchEvent(new Event('change',{bubbles:true}));
        }
      },
      16: async () => {
        const select=document.querySelector('#languageSelect'),original=select.value;
        try {
          for(const language of ['ja','en']) {
            select.value=language;select.dispatchEvent(new Event('change',{bubbles:true}));await wait(100);
            const bounds=selector=>{const element=document.querySelector(selector);if(!element)throw new Error(`${selector}: 要素がありません`);return element.getBoundingClientRect();};
            const toolbar=bounds('#toolbar'),chip=bounds('#connChip'),stop=bounds('#btnStop');
            for(const selector of ['#btnCommit','#btnRollback','#btnStop']) {
              const rect=bounds(selector);
              if(rect.width<=0 || rect.top>=chip.bottom || rect.bottom<=chip.top || rect.left<toolbar.left || rect.right>toolbar.right) throw new Error(`${language}: ${selector} が接続欄と同じ行に収まっていません`);
            }
            if(stop.right<toolbar.right-25)throw new Error(`${language}: 停止ボタンが右端にありません`);
          }
        } finally {select.value=original;select.dispatchEvent(new Event('change',{bubbles:true}));}
      }
    };
    for (const n of config.numbers) { await log(`試験 ${n} 開始`); await checks[n](); await log(`PASS ${n}`); }
    await log('VEQSQL_VISUAL_PASS');
  } catch (error) { await log(`VEQSQL_VISUAL_FAIL ${error.message}`); }
})();
