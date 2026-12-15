const test = require('node:test');
const assert = require('node:assert/strict');
const i18n = require('../i18n.js');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const japanese = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]/u;
const {ja:baseJa, en:baseEn} = require('../locales/catalogs.js');
const baseCatalogs = {ja:baseJa, en:baseEn};

test('MySQL transaction safety errors are localized without a Japanese prefix',()=>{
  const messages=[
    ['トランザクションエラー: The transaction state is unknown; reconnect before writing.','mysql_tx_state_unknown'],
    ['トランザクションエラー: The transaction could not be verified; the statement was not executed.','mysql_tx_start_unverified'],
  ];
  try {
    for(const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(lang);
      for(const [message,key] of messages) assert.equal(i18n.translateText(message),i18n.translate('known_error_transaction',{detail:i18n.translate(key)}),lang);
    }
  } finally { i18n.setLanguage('ja'); }
});

test('unrecognized database diagnostics with mixed scripts remain unchanged',()=>{
  const fragments=['日本語','مرحبا','हिन्दी','中文','한국어','<img src=x>','\'quoted\'','{name}','-12.5','\\path'];
  const messages=Array.from({length:100},(_,i)=>`SQLエラー: vendor-${i} ${fragments[i%fragments.length]} ${fragments[(i*7+3)%fragments.length]}`);
  try {
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      for(const raw of messages) assert.equal(i18n.translateText(raw),raw,`${language}: ${raw}`);
    }
  } finally {i18n.setLanguage('ja');}
});

test('database details matching application text remain verbatim inside driver wrappers',()=>{
  const wrappers=[
    ['SQLエラー: SQLの実行に失敗しました: ','known_sqlx_execution_error'],
    ['SQLエラー: SQL Serverの操作に失敗しました: ','mssql_operation_error'],
    ['接続エラー: SQLiteに接続できません: ','sqlite_connect_error'],
    ['接続エラー: MySQLのバージョンを取得できません: ','mysql_version_error'],
    ['接続エラー: SQL Serverに接続できません: ','mssql_connect_error'],
    ['接続エラー: 読み取り専用の設定に失敗しました: ','db_readonly_setup_error'],
    ['SQLエラー: 数値の読み取りに失敗しました: ','postgres_numeric_read_error'],
    ['SQLエラー: バイナリの読み取りに失敗しました: ','postgres_binary_read_error'],
    ['SQLエラー: 値の読み取りに失敗しました: ','postgres_value_read_error'],
    ['SQLエラー: 保存した結果のSQLite操作に失敗しました: ','saved_results_db_error'],
  ];
  const details=['識別子が不正です','試作接続の状態を確認できません','مرحبا <raw> 日本語','{detail} \'quoted\''];
  try {
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      for(const [prefix,key] of wrappers) for(const detail of details) {
        const raw=prefix+detail;
        assert.equal(i18n.translateText(raw),language==='ja'?raw:i18n.translate(key,{detail}),`${language}: ${key}`);
        assert.ok(i18n.translateText(raw).includes(detail),`${language}: detail changed`);
      }
    }
  } finally {i18n.setLanguage('ja');}
});

test('execution plan literal guidance resolves through catalogs in all ten languages',()=>{
  const source=fs.readFileSync(path.join(__dirname,'../execution-plan.js'),'utf8');
  const messages=[...source.matchAll(/\btr\(\s*(["'])([^"'\n]+)\1/g)].map(match=>match[2]);
  assert.ok(messages.length>=30,'execution plan string extraction is incomplete');
  try {
    for(const message of messages) {
      const keys=Object.entries(baseJa).filter(([key,value])=>/^legacy_[0-9a-f]{12}$/.test(key)&&value===message).map(([key])=>key);
      assert.ok(keys.length,`Missing execution plan translation: ${message}`);
      for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        i18n.setLanguage(language);
        assert.ok(keys.map(key=>i18n.translate(key)).includes(i18n.translateText(message)),`${language}: ${message}`);
      }
    }
  } finally {i18n.setLanguage('ja');}
});

test('Excel export error prefix matches the actual Rust error source',()=>{
  const source=fs.readFileSync(path.join(__dirname,'../../core/src/excel.rs'),'utf8');
  const error=fs.readFileSync(path.join(__dirname,'../../core/src/error.rs'),'utf8');
  assert.match(source,/Error::Export\(format!\("Excel出力に失敗しました: \{e\}"\)\)/);
  assert.match(error,/#\[error\("出力エラー: \{0\}"\)\]\s*Export\(String\)/);
  const raw='出力エラー: Excel出力に失敗しました: vendor <raw> مرحبا';
  try {for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']){
    i18n.setLanguage(language);const translated=i18n.translateText(raw);
    assert.equal(translated,language==='ja'?raw:i18n.translate('excel_export_error',{detail:'vendor <raw> مرحبا'}),language);
  }} finally {i18n.setLanguage('ja');}
});

test('legacy text membership only recognizes exact catalog entries',()=>{
  assert.equal(i18n.hasLegacyText('DB（形式不明）'),true);
  for(const raw of ['DB（形式不明） ', 'DB（形式不明）<raw>', 'vendor 日本語 <raw>', '', null]) {
    assert.equal(i18n.hasLegacyText(raw),false,String(raw));
    assert.equal(i18n.translateText(raw),raw,String(raw));
  }
});

test('execution plan advisor references existing catalog keys',()=>{
  const source=fs.readFileSync(path.join(__dirname,'../optional/plan-advisor.js'),'utf8');
  const keys=[...source.matchAll(/\btr\(\s*(["'])([^"'\n]+)\1/g)].map(match=>match[2]);
  assert.ok(keys.length>=10,'advisor key extraction is incomplete');
  for(const key of keys) assert.ok(Object.hasOwn(baseJa,key),`Missing advisor key: ${key}`);
});

test('experimental Access worker configuration error is localized without altering unknown diagnostics',()=>{
  const message='設定エラー: 試作ワーカーはAccess専用です';
  try {
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      const result=i18n.translateText(message);
      if(language==='ja') assert.equal(result,message);
      else assert.notEqual(result,message,language);
      assert.equal(i18n.translateText(message+' <vendor>'),message+' <vendor>',language);
    }
  } finally {i18n.setLanguage('ja');}
});

test('macro format refusal has a distinct, translated explanation in every language',()=>{
  const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  assert.match(source,/SafeSqlI18n\.translate\("macro_format_blocked"\)/);
  try {
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      const text=i18n.translate('macro_format_blocked');
      assert.notEqual(text,i18n.translate('macro_sql_blocked'),language);
      assert.ok(text.length>10 && !text.includes('???'),language);
    }
    i18n.setLanguage('en');assert.match(i18n.translate('macro_format_blocked'),/format/i);
  } finally {i18n.setLanguage('ja');}
});

test('keyed status follows language changes while preserving supplied names and raw errors',()=>{
  const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const start=source.indexOf('let msgTimer, statusMessage'),end=source.indexOf('\nconst guard =',start);
  assert.ok(start>=0 && end>start);
  const element={textContent:'',classList:{toggle(){}}}, context=vm.createContext({$:()=>element,SafeSqlI18n:i18n,setTimeout:()=>1,clearTimeout(){}});
  vm.runInContext(source.slice(start,end),context);
  const name='顧客 <raw> مرحبا';
  try {
    i18n.setLanguage('ja');context.setMsg(i18n.translate('saved_result_saved',{name}),false,true,{key:'saved_result_saved',values:{name}});
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);context.renderStatusMessage();
      assert.equal(element.textContent,i18n.translate('saved_result_saved',{name}),language);assert.ok(element.textContent.includes(name),language);
    }
    context.setMsg('',false,true,{key:'macro_query_registered',values:{name}});
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);context.renderStatusMessage();
      assert.equal(element.textContent,i18n.translate('macro_query_registered',{name}),language);
      assert.ok(element.textContent.includes(name),language);
    }
    const detail='vendor raw \u65e5\u672c\u8a9e <raw> \u0645\u0631\u062d\u0628\u0627';
    for (const original of [detail,'バックアップのファイル操作に失敗しました (PermissionDenied)']) {
      context.setMsg('',true,true,{key:'profile_backup_error',detail:original});
      for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        i18n.setLanguage(language);context.renderStatusMessage();
        assert.equal(element.textContent,`${i18n.translate('profile_backup_error')} ${i18n.translateText(original)}`,`${language}: profile detail`);
        if(original===detail) assert.ok(element.textContent.includes(detail),language);
      }
    }
    for (const key of ['disconnect_unknown_error','delete_unknown_error']) {
      context.setMsg('',true,false,{key,raw:detail});
      for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        i18n.setLanguage(language);context.renderStatusMessage();
        assert.equal(element.textContent,`${i18n.translate(key)}: ${detail}`,`${language}: ${key}`);
      }
    }
    for (const [key,values] of [['export_text_clipped',{path:name}],['export_text_clipped_with_warnings',{path:name}],['export_result_warning',{path:name}],['copy_result_warning',{}],['paste_shortcut',{shortcut:'Ctrl+V'}]]) {
      context.setMsg('',true,false,{key,values});
      for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        i18n.setLanguage(language);context.renderStatusMessage();
        assert.equal(element.textContent,i18n.translate(key,values),`${language}: ${key}`);
      }
    }
    const raw='vendor raw 日本語 <raw> مرحبا';context.setMsg(raw,true);i18n.setLanguage('en');context.renderStatusMessage();assert.equal(element.textContent,raw);
  } finally {i18n.setLanguage('ja');}
});

test('native comparison and Oracle alias diagnostics are localized in all catalogs', () => {
  const core=path.join(__dirname,'../../core/src');
  const conn=fs.readFileSync(path.join(core,'conn.rs'),'utf8');
  const start=conn.indexOf('pub fn comparison_select(');
  const end=conn.indexOf('\n    pub fn ',start+1);
  assert.ok(start>=0 && end>start,'comparison_select source not found');
  const comparison=[...conn.slice(start,end).matchAll(/Error::Sql\(\s*"([^"\n]+)"\.into\(\)/g)].map(m=>m[1]);
  const tns=fs.readFileSync(path.join(core,'drivers/odbc/oracle_tns.rs'),'utf8').split('#[cfg(test)]')[0];
  const alias=[...tns.matchAll(/invalid\("([^"\n]+)"\)/g)].map(m=>m[1]);
  assert.ok(comparison.length>=6 && alias.length>=10,'diagnostic extraction is incomplete');
  try {
    for (const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(lang);
      for (const [prefix,messages] of [['SQLエラー: ',comparison],['接続エラー: tnsnames.ora: ',alias]]) {
        for (const message of messages) {
          const raw=prefix+message, result=i18n.translateText(raw);
          if (lang==='ja') assert.equal(result,raw,lang+': '+message);
          else assert.notEqual(result,raw,lang+': '+message);
          assert.equal(i18n.translateText(raw+' <vendor raw>'),raw+' <vendor raw>',lang+': preserve unknown diagnostics');
        }
      }
    }
  } finally { i18n.setLanguage('ja'); }
});

test('reserved saved-results connection error uses the existing key in every language', () => {
  const message='VEQSQLは保存した結果に予約された接続名です';
  try {
    for (const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(lang);
      assert.equal(i18n.translateText(message),i18n.translate('saved_result_reserved'),lang);
      assert.equal(i18n.translateText(message+' vendor <raw>'),message+' vendor <raw>',lang);
    }
  } finally { i18n.setLanguage('ja'); }
});

test('every catalog placeholder preserves arbitrary input verbatim across languages', () => {
  const langs=['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
  try {
    for (const lang of langs) {
      i18n.setLanguage(lang);
      const catalog=require('../locales/'+lang+'.json');
      for (const [key,template] of Object.entries(catalog)) {
        const names=[...new Set([...template.matchAll(/\{([A-Za-z_][A-Za-z_0-9]*)\}/g)].map(m=>m[1]))];
        const params=Object.fromEntries(names.map(name=>[name,`<${name}> 日本語 {raw} ' &`]));
        const result=i18n.translate(key,params);
        for (const name of names) {
          if (name==='suffix' && lang!=='en' && ['row_count','result_rows','affected_rows','retrieved_rows'].includes(key)) continue;
          assert.ok(result.includes(params[name]),`${lang}/${key}/${name}`);
        }
      }
    }
  } finally { i18n.setLanguage('ja'); }
});

test('literal Japanese strings passed to translation helpers have a legacy mapping', () => {
  const known = new Set(Object.entries(baseJa).filter(([key]) => /^legacy_[0-9a-f]{12}$/.test(key)).map(([,value]) => value));
  const scan = dir => {
    for (const entry of fs.readdirSync(dir, {withFileTypes:true})) {
      if (entry.isDirectory()) { if (entry.name !== 'locales' && entry.name !== 'tests') scan(path.join(dir, entry.name)); continue; }
      if (!entry.isFile() || !entry.name.endsWith('.js')) continue;
      const file = path.join(dir, entry.name), text = fs.readFileSync(file, 'utf8');
      for (const match of text.matchAll(/(?:translateText|\btr)\(\s*["']([^"'\n]+)["']/g)) {
        if (japanese.test(match[1])) assert.ok(known.has(match[1]), `${file}: ${match[1]}`);
      }
    }
  };
  scan(path.join(__dirname, '..'));
});

test('literal Japanese UI exceptions translate in each non-Japanese language', () => {
  const scan = dir => {
    for (const entry of fs.readdirSync(dir,{withFileTypes:true})) {
      if (entry.isDirectory()) { if (entry.name!=='locales' && entry.name!=='tests') scan(path.join(dir,entry.name)); continue; }
      if (!entry.isFile() || !entry.name.endsWith('.js') || entry.name==='i18n.js') continue;
      const file=path.join(dir,entry.name), source=fs.readFileSync(file,'utf8');
      for (const [,message] of source.matchAll(/new Error\(\s*["']([^"'\r\n]+)["']\s*\)/g)) {
        if (japanese.test(message)) assert.notEqual(i18n.translateText(message),message,`${file}: ${message}`);
      }
    }
  };
  try {
    for (const language of ['en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      scan(path.join(__dirname,'..'));
    }
  } finally { i18n.setLanguage('ja'); }
});

test('connection form validation and fallback execution errors translate in every language', () => {
  const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const messages=[...source.matchAll(/\bconnectionValidation\(\s*"([^"\n]+)"/g)].map(match=>match[1]);
  const fallback=/throw new Error\(outcome\?\.message \|\| "([^"\n]+)"\)/.exec(source);
  assert.ok(messages.length>=7,'connection validation messages were not found');
  assert.ok(fallback,'execution fallback was not found');
  messages.push(fallback[1]);
  try {
    for(const language of ['en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      for(const message of messages) assert.notEqual(i18n.translateText(message),message,`${language}: ${message}`);
    }
  } finally {i18n.setLanguage('ja');}
});

test('literal Japanese status messages use their catalog translations in every language', () => {
  let checked = 0;
  const statusMessages = [];
  const scan = dir => {
    for (const entry of fs.readdirSync(dir, {withFileTypes:true})) {
      if (entry.isDirectory()) { if (entry.name !== 'locales' && entry.name !== 'tests') scan(path.join(dir, entry.name)); continue; }
      if (!entry.isFile() || !entry.name.endsWith('.js') || entry.name === 'i18n.js') continue;
      const file = path.join(dir, entry.name), source = fs.readFileSync(file, 'utf8');
      for (const [, , message] of source.matchAll(/\bsetMsg\(\s*(["'])([^"'\n]+)\1/g)) {
        if (!japanese.test(message)) continue;
        const keys = Object.entries(baseJa).filter(([key, value]) => /^legacy_[0-9a-f]{12}$/.test(key) && value === message).map(([key]) => key);
        assert.ok(keys.length, `${file}: missing key for ${message}`);
        statusMessages.push({file, message, keys});
        checked++;
      }
    }
  };
  try {
    scan(path.join(__dirname, '..'));
    assert.ok(checked > 30, `Only ${checked} status messages checked`);
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      for (const {file, message, keys} of statusMessages) {
        const expected = keys.map(key => i18n.translate(key));
        const actual = i18n.translateStatus(message);
        assert.ok(expected.includes(actual), `${language} ${file}: ${message}`);
        if (language === 'en') assert.notEqual(actual, message, `${file}: untranslated English status ${message}`);
      }
    }
  }
  finally { i18n.setLanguage('ja'); }
});

test('conditional execution and cancellation status messages use all language catalogs', () => {
  const source = fs.readFileSync(path.join(__dirname, '../app.js'), 'utf8');
  const start = source.indexOf('setMsg(postgresStop ?');
  assert.notEqual(start, -1, 'execution status dispatch was not found');
  const end = source.indexOf('`${what}', start);
  assert.ok(end > start, 'execution status dispatch did not contain its completion branch');
  const branches = [...source.slice(start, end).matchAll(/"([^"\n]+)"/g)].map(match => match[1]).filter(value => japanese.test(value));
  assert.ok(branches.length >= 6, `Only ${branches.length} conditional statuses found`);
  try {
    for (const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      for (const message of branches) {
        const keys = Object.entries(baseJa).filter(([key, value]) => /^legacy_[0-9a-f]{12}$/.test(key) && value === message).map(([key]) => key);
        assert.ok(keys.length, `${language}: no key for ${message}`);
        assert.ok(keys.map(key => i18n.translate(key)).includes(i18n.translateStatus(message)), `${language}: ${message}`);
      }
    }
  } finally { i18n.setLanguage('ja'); }
});

test('literal Japanese Core errors translate in each non-Japanese language', () => {
  const prefixes={Sql:'SQLエラー: ',Connect:'接続エラー: ',Transaction:'トランザクションエラー: ',Unsupported:'この種類のDBは未対応、またはビルドで無効です: ',Export:'出力エラー: ',Config:'設定エラー: ',Credential:'資格情報エラー: '};
  const testOnly=new Map([['drivers/odbc.rs',new Set(['SQLエラー: テスト待機がタイムアウトしました'])],['conn.rs',new Set(['SQLエラー: 実行失敗','トランザクションエラー: 照会失敗'])]]);
  let checked=0;
  const scan = dir => {
    for(const entry of fs.readdirSync(dir,{withFileTypes:true})) {
      const file=path.join(dir,entry.name);
      if(entry.isDirectory()){scan(file);continue;}
      if(!entry.isFile()||!entry.name.endsWith('.rs')) continue;
      const source=fs.readFileSync(file,'utf8'), relative=path.relative(path.join(__dirname,'../../core/src'),file).split(path.sep).join('/'), testStart=source.indexOf('#[cfg(test)]');
      for(const match of source.matchAll(/(?:Error|crate::Error|crate::error::Error)::(Sql|Connect|Transaction|Unsupported|Export|Config|Credential)\(\s*"([^"\\]+)"/g)) {
        const [,kind,message]=match;
        if(!japanese.test(message)) continue;
        const full=prefixes[kind]+message;
        if(testStart>=0 && match.index>testStart && testOnly.get(relative)?.has(full)) continue;
        assert.notEqual(i18n.translateText(full),full,`${file}: ${full}`);
        checked++;
      }
    }
  };
  try {
    for (const language of ['en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      checked=0;
      i18n.setLanguage(language);
      scan(path.join(__dirname,'../../core/src'));
      assert.ok(checked>50,`${language}: Only ${checked} errors checked`);
    }
  }
  finally { i18n.setLanguage('ja'); }
});

test('literal desktop command errors translate in each non-Japanese language', () => {
  const messages=[];
  const scan=dir=>{
    for(const entry of fs.readdirSync(dir,{withFileTypes:true})) {
      const file=path.join(dir,entry.name);
      if(entry.isDirectory()){scan(file);continue;}
      if(!entry.isFile() || !entry.name.endsWith('.rs')) continue;
      let source=fs.readFileSync(file,'utf8');
      const tests=source.search(/#\[cfg\(test\)\]\s*mod tests\s*\{/);
      if(tests>=0) source=source.slice(0,tests);
      for(const [,message] of source.matchAll(/\bErr\(\s*"([^"\\\n]+)"/g)) {
        if(japanese.test(message)) messages.push({file,message});
      }
    }
  };
  scan(path.join(__dirname,'../../src-tauri/src'));
  assert.ok(messages.some(({message})=>message==='VEQSQLは保存した結果に予約された接続名です'),'reserved connection error was not found');
  try {
    for(const language of ['en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      for(const {file,message} of messages) assert.notEqual(i18n.translateText(message),message,`${language} ${file}: ${message}`);
    }
  } finally {i18n.setLanguage('ja');}
});

test('known connection and update errors translate in every language without translating unknown diagnostics', () => {
  const rows = JSON.parse(fs.readFileSync(path.join(__dirname, '../../docs/work/known-errors-20261127.json'), 'utf8'));
  const langs = ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
  try {
    for (const lang of langs) {
      i18n.setLanguage(lang);
      const catalog = JSON.parse(fs.readFileSync(path.join(__dirname, '../locales', lang + '.json'), 'utf8'));
      const odbcBase=baseJa.odbc_connection_error;
      const drivers='Driver {raw}, 日本語 <driver>';
      const odbcList=odbcBase+'。利用可能なドライバー: '+drivers;
      assert.equal(i18n.translateText(odbcBase),catalog.odbc_connection_error,lang);
      assert.equal(i18n.translateText(odbcList),lang==='ja'?odbcList:i18n.translate('odbc_connection_error_drivers',{drivers}),lang);
      assert.ok(i18n.translateText(odbcList).includes(drivers),lang);
      assert.equal(i18n.translateText(odbcBase+' vendor unknown'),odbcBase+' vendor unknown',lang);
      const targetName = 'DB {raw} <営業>。この接続で確認し、コミットまたはロールバックしてください。';
      for(const [raw,key] of [['この種類のDBは未対応、またはビルドで無効です: PostgreSQL型 '+targetName+' は精度や意味を保持できないため結合用に取り込めません','federated_postgres_type'],['この種類のDBは未対応、またはビルドで無効です: MySQL型 '+targetName+' の結合には対応していません','federated_mysql_type']]) {
        assert.equal(i18n.translateText(raw),i18n.translate(key,{type:targetName}),lang);
      }
      const sqliteType='SQLエラー: SQLite値の型 '+targetName+' は結合用に取り込めません';
      assert.equal(i18n.translateText(sqliteType),lang==='ja'?sqliteType:i18n.translate('known_error_sql',{detail:i18n.translate('federated_sqlite_type',{type:targetName})}),lang);
      const targetInstruction='更新先の接続「'+targetName+'」を選択して実行してください。コミット・ロールバックは更新先の接続で行います。';
      assert.equal(i18n.translateText(targetInstruction),lang==='ja'?targetInstruction:i18n.translate('federated_choose_target',{name:targetName}),lang);
      assert.equal(i18n.translateText('Mutation target is not connected'),catalog.federated_mutation_target_disconnected,lang);
      const targetWarning = '更新先: ' + targetName + '。この接続で確認し、コミットまたはロールバックしてください。';
      assert.equal(i18n.translateText('更新対象は0件です。変更は行っていません。'),catalog.federated_no_changes,lang);
      assert.equal(i18n.translateText(targetWarning),lang==='ja' ? targetWarning : i18n.translate('federated_target_warning',{name:targetName}),lang);
      assert.ok(i18n.translateText(targetWarning).includes(targetName),lang + ': raw target name');
      assert.equal(i18n.translateText('更新先: unknown vendor diagnostic'),'更新先: unknown vendor diagnostic',lang);
      for (const [key, texts] of Object.entries(rows)) assert.equal(i18n.translateText(texts[0]), catalog[key]);
      for (let n = 0xe5; n <= 0xec; n++) {
        const key = 'legacy_8000000000' + n.toString(16);
        const raw = '接続エラー: ' + baseJa[key];
        const expected = lang === 'ja' ? raw : i18n.translate('known_error_connection', {detail:catalog[key]});
        assert.equal(i18n.translateText(raw), expected, lang + ': ' + key);
      }
      for (let n = 0x108; n <= 0x10e; n++) {
        const key = 'legacy_800000000' + n.toString(16);
        const raw = 'SQLエラー: ' + baseJa[key];
        const expected = lang === 'ja' ? raw : i18n.translate('known_error_sql', {detail:catalog[key]});
        assert.equal(i18n.translateText(raw), expected, lang + ': ' + key);
      }
      for (let n = 0x114; n <= 0x119; n++) {
        const key = 'legacy_800000000' + n.toString(16);
        const raw = '接続エラー: ' + baseJa[key];
        const expected = lang === 'ja' ? raw : i18n.translate('known_error_connection', {detail:catalog[key]});
        assert.equal(i18n.translateText(raw), expected, lang + ': ' + key);
      }
      for (let n = 0x11b; n <= 0x120; n++) {
        const key = 'legacy_800000000' + n.toString(16);
        const prefix = n >= 0x11f ? 'SQLエラー: ' : '';
        const raw = prefix + baseJa[key];
        const expected = lang === 'ja' ? raw : prefix ? i18n.translate('known_error_sql', {detail:catalog[key]}) : catalog[key];
        assert.equal(i18n.translateText(raw), expected, lang + ': ' + key);
      }
      for (let n = 0x121; n <= 0x126; n++) {
        const key='legacy_800000000'+n.toString(16), raw='出力エラー: '+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja' ? raw : i18n.translate('known_error_export',{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x127; n <= 0x12c; n++) {
        const key='legacy_800000000'+n.toString(16);
        const prefix=n===0x129 ? 'この種類のDBは未対応、またはビルドで無効です: ' : 'SQLエラー: ';
        const outer=n===0x129 ? 'known_db_unavailable' : 'known_error_sql';
        const raw=prefix+baseJa[key];
        assert.equal(i18n.translateText(raw),n===0x129 ? catalog[key] : lang==='ja' ? raw : i18n.translate(outer,{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x12d; n <= 0x12f; n++) {
        const key='legacy_800000000'+n.toString(16);
        const prefix=n===0x12d ? '接続エラー: ' : 'トランザクションエラー: ';
        const outer=n===0x12d ? 'known_error_connection' : 'known_error_transaction';
        const raw=prefix+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja' ? raw : i18n.translate(outer,{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x130; n <= 0x134; n++) {
        const key='legacy_800000000'+n.toString(16), unsupported=n>=0x131 && n<=0x133;
        const prefix=unsupported ? 'この種類のDBは未対応、またはビルドで無効です: ' : 'SQLエラー: ';
        const raw=prefix+baseJa[key], outer=unsupported ? 'known_db_unavailable' : 'known_error_sql';
        assert.equal(i18n.translateText(raw),unsupported ? catalog[key] : lang==='ja' ? raw : i18n.translate(outer,{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x135; n <= 0x138; n++) {
        const key='legacy_800000000'+n.toString(16), raw='トランザクションエラー: '+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja' ? raw : i18n.translate('known_error_transaction',{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x139; n <= 0x13a; n++) {
        const key='legacy_800000000'+n.toString(16);
        assert.equal(i18n.translateText(baseJa[key]),catalog[key],lang+': '+key);
        const wrapped='Error: '+baseJa[key];
        assert.equal(i18n.translateText(wrapped),lang==='ja' ? wrapped : i18n.translate('known_error_generic',{detail:catalog[key]}),lang+': wrapped '+key);
      }
      for (let n = 0x13b; n <= 0x13f; n++) {
        const key='legacy_800000000'+n.toString(16), unsupported=n===0x13c;
        const raw=(unsupported ? 'この種類のDBは未対応、またはビルドで無効です: ' : 'SQLエラー: ')+baseJa[key];
        assert.equal(i18n.translateText(raw),unsupported ? catalog[key] : lang==='ja' ? raw : i18n.translate('known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x140; n <= 0x143; n++) {
        const key='legacy_800000000'+n.toString(16), unsupported=n>=0x142;
        const raw=(unsupported ? 'この種類のDBは未対応、またはビルドで無効です: ' : 'SQLエラー: ')+baseJa[key];
        assert.equal(i18n.translateText(raw),unsupported ? catalog[key] : lang==='ja' ? raw : i18n.translate('known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x144; n <= 0x147; n++) {
        const key='legacy_800000000'+n.toString(16), unsupported=n===0x146;
        const raw=(unsupported ? 'この種類のDBは未対応、またはビルドで無効です: ' : 'SQLエラー: ')+baseJa[key];
        assert.equal(i18n.translateText(raw),unsupported ? catalog[key] : lang==='ja' ? raw : i18n.translate('known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x148; n <= 0x14b; n++) {
        const key='legacy_800000000'+n.toString(16), connection=n===0x148;
        const raw=(connection ? '接続エラー: ' : 'SQLエラー: ')+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja' ? raw : i18n.translate(connection?'known_error_connection':'known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      assert.equal(i18n.translateText(baseJa.legacy_80000000014c),catalog.legacy_80000000014c,lang);
      assert.equal(i18n.translateText(baseJa.legacy_80000000014d),catalog.legacy_80000000014d,lang);
      for (let n = 0x14e; n <= 0x150; n++) {
        const key='legacy_800000000'+n.toString(16), sql=n===0x14e;
        const raw=(sql ? 'SQLエラー: ' : 'トランザクションエラー: ')+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja' ? raw : i18n.translate(sql?'known_error_sql':'known_error_transaction',{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x151; n <= 0x154; n++) {
        const key='legacy_800000000'+n.toString(16), unsupported=n===0x152;
        const raw=(unsupported ? 'この種類のDBは未対応、またはビルドで無効です: ' : 'SQLエラー: ')+baseJa[key];
        assert.equal(i18n.translateText(raw),unsupported ? catalog[key] : lang==='ja' ? raw : i18n.translate('known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x155; n <= 0x157; n++) {
        const key='legacy_800000000'+n.toString(16), unsupported=n===0x155;
        const raw=(unsupported ? 'この種類のDBは未対応、またはビルドで無効です: ' : 'SQLエラー: ')+baseJa[key];
        assert.equal(i18n.translateText(raw),unsupported ? catalog[key] : lang==='ja' ? raw : i18n.translate('known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      for (let n = 0x158; n <= 0x15a; n++) {
        const key='legacy_800000000'+n.toString(16), config=n===0x15a;
        const raw=(config ? '設定エラー: ' : 'SQLエラー: ')+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja' ? raw : i18n.translate(config?'known_error_config':'known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      assert.equal(i18n.translateText('Error: '+baseJa.legacy_80000000014c),lang==='ja' ? 'Error: '+baseJa.legacy_80000000014c : i18n.translate('known_error_generic',{detail:catalog.legacy_80000000014c}),lang);
      assert.equal(require('../locales/pt-BR.json').legacy_800000000122,'Não há resultados para comparar.');
      assert.equal(require('../locales/hi.json').legacy_800000000122,'तुलना करने के लिए कोई परिणाम नहीं हैं।');
      const unknownTns='接続エラー: tnsnames.ora: vendor raw 日本語 <detail>';
      assert.equal(i18n.translateText(unknownTns),unknownTns,lang);
      const setupDetail='vendor 日本語 <raw> {x}';
      for(const detail of [setupDetail,'SQLエラー: パラメータ :abc の値が指定されていません','反映前に中止: vendor 日本語 <raw>']) {
        const raw='反映前に中止: '+detail;
        const localized=detail.startsWith('反映前に中止: ')?detail:i18n.translateText(detail);
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate('known_error_before_apply',{detail:localized}),lang);
      }
      for(const key of ['saved_result_invalid_name','saved_result_complete_only','saved_result_incomplete','saved_result_binary','saved_result_existing_name','result_sql_limit']) {
        const raw='SQLエラー: '+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate('known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      assert.equal(i18n.translateText(baseJa.legacy_800000000173),lang==='ja'?baseJa.legacy_800000000173:catalog.legacy_800000000173,lang+': result size warning');
      assert.equal(i18n.translateText(baseJa.legacy_800000000174),lang==='ja'?baseJa.legacy_800000000174:catalog.legacy_800000000174,lang+': worker truncation warning');
      for(let n=0x175;n<=0x176;n++) {
        const key='legacy_800000000'+n.toString(16), raw='SQLエラー: '+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate('known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      for(let n=0x177;n<=0x17b;n++) {
        const key='legacy_800000000'+n.toString(16), disabled=n!==0x177;
        const raw=(disabled?'この種類のDBは未対応、またはビルドで無効です: ':'SQLエラー: ')+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate(disabled?'known_db_unavailable':'known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      for(let n=0x17c;n<=0x181;n++) {
        const key='legacy_800000000'+n.toString(16), kind=n<=0x17d?'connection':n===0x17f?'config':'unsupported';
        const prefixes={connection:'接続エラー: ',config:'設定エラー: ',unsupported:'この種類のDBは未対応、またはビルドで無効です: '};
        const translations={connection:'known_error_connection',config:'known_error_config',unsupported:'known_db_unavailable'};
        const raw=prefixes[kind]+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate(translations[kind],{detail:catalog[key]}),lang+': '+key);
      }
      for(let n=0x15b;n<=0x169;n++) {
        const key='legacy_800000000'+n.toString(16), raw='SQLエラー: '+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate('known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      for(let n=0x16a;n<=0x172;n++) {
        const key='legacy_800000000'+n.toString(16), transaction=n===0x172, raw=(transaction?'トランザクションエラー: ':'SQLエラー: ')+baseJa[key];
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate(transaction?'known_error_transaction':'known_error_sql',{detail:catalog[key]}),lang+': '+key);
      }
      for(const [type,key,format] of [['整数','legacy_67e2bb6ef67b',''],['数値','param_type_number',''],['真偽値','legacy_a2e91c68f659',''],['日付(YYYY-MM-DD)','legacy_666819e1782e','(YYYY-MM-DD)'],['日時(YYYY-MM-DD HH:MM:SS)','legacy_11b74db9d1db','(YYYY-MM-DD HH:MM:SS)']]) {
        const name='日本語 <raw> {x}',raw='SQLエラー: :'+name+' は'+type+'として正しくありません';
        const expected=lang==='ja'?raw:i18n.translate('known_error_sql',{detail:i18n.translate('param_invalid',{name,type:i18n.translate(key)+format})});
        assert.equal(i18n.translateText(raw),expected,lang+': '+type);
      }
      const unknownParam='SQLエラー: :x はvendor型として正しくありません';
      assert.equal(i18n.translateText(unknownParam),unknownParam,lang);
      const directState='トランザクションエラー: 試作接続の状態を確認できません';
      assert.equal(i18n.translateText(directState),lang==='ja'?directState:i18n.translate('direct_connection_state_unknown'),lang);
      const savedDbError='SQLエラー: 保存した結果のSQLite操作に失敗しました: '+setupDetail;
      assert.equal(i18n.translateText(savedDbError),lang==='ja'?savedDbError:i18n.translate('saved_results_db_error',{detail:setupDetail}),lang);
      assert.ok(i18n.translateText(savedDbError).includes(setupDetail),lang);
      for(const [prefix,key] of [['SQLエラー: 反映を中止し、全件ロールバックしました: ','apply_rollback_complete'],['トランザクションエラー: 反映を中止しましたがロールバックを確認できません。結果と接続状態を確認してください: ','apply_rollback_unknown']]) {
        const raw=prefix+setupDetail;
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate(key,{detail:setupDetail}),lang);
        const nested='SQLエラー: パラメータ :abc の値が指定されていません';
        assert.equal(i18n.translateText(prefix+nested),lang==='ja'?prefix+nested:i18n.translate(key,{detail:nested}),lang);
      }
      const missingColumn='SQLエラー: 反映先に列 日本語 <raw> {x} がありません';
      assert.equal(i18n.translateText(missingColumn),lang==='ja'?missingColumn:i18n.translate('apply_column_missing',{name:'日本語 <raw> {x}'}),lang);
      for(const drivers of ['',setupDetail]) {
        const raw='接続エラー: 接続文字列にDriverがありません。利用可能なドライバー: '+drivers;
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate('odbc_missing_driver',{drivers}),lang);
        assert.ok(i18n.translateText(raw).includes(drivers));
      }
      for(const [prefix,key] of [['接続エラー: 接続設定が不正です: ','sqlite_config_error'],['出力エラー: Excel出力に失敗しました: ','excel_export_error']]) {
        const raw=prefix+setupDetail;
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate(key,{detail:setupDetail}),lang+': '+key);
        assert.ok(i18n.translateText(raw).includes(setupDetail));
      }
      for(const state of ['', '42S02']) {
        const raw='SQLエラー: ODBCのSQL実行または結果取得に失敗しました'+(state?' (SQLSTATE: '+state+')':'');
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate(state?'odbc_execution_error_state':'odbc_execution_error',{state}),lang);
      }
      const unknownOdbc='SQLエラー: ODBCのSQL実行または結果取得に失敗しました (SQLSTATE: vendor 日本語)';
      assert.equal(i18n.translateText(unknownOdbc),unknownOdbc,lang);
      for(let n=0xa8;n<=0xac;n++) {
        const key='legacy_8000000000'+n.toString(16), raw='SQLエラー: '+baseJa[key]+'。接続状態を確認してください';
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate('access_stage_connection_unknown',{reason:catalog[key]}),lang+': '+key);
      }
      const unknownAccess='SQLエラー: Accessの未知の障害。接続状態を確認してください';
      assert.equal(i18n.translateText(unknownAccess),unknownAccess,lang);
      for(const [prefix,key] of [['接続エラー: SQLiteに接続できません: ','sqlite_connect_error'],['接続エラー: SQLiteの読み取り専用設定に失敗しました: ','sqlite_readonly_setup_error'],['接続エラー: SQLiteの停止設定に失敗しました: ','sqlite_cancel_setup_error'],['接続エラー: MySQLのバージョンを取得できません: ','mysql_version_error']]) {
        const raw=prefix+setupDetail;
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate(key,{detail:setupDetail}),lang+': '+key);
      }
      for (const [prefix,key] of [['接続エラー: SQL Serverに接続できません: ','mssql_connect_error'],['接続エラー: 通信設定に失敗しました: ','mssql_network_setup_error'],['SQLエラー: SQL Serverの操作に失敗しました: ','mssql_operation_error']]) {
        const raw=prefix+setupDetail, translated=i18n.translateText(raw);
        assert.equal(translated,lang==='ja'?raw:i18n.translate(key,{detail:setupDetail}),lang+': '+key);
        assert.ok(translated.includes(setupDetail),lang+': raw diagnostic');
      }
      for(const database of ['PostgreSQL','MySQL']) {
        const raw='接続エラー: '+database+'のセッション設定に失敗しました: '+setupDetail;
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate('db_session_setup_error',{database,detail:setupDetail}),lang);
      }
      const readonlyRaw='接続エラー: 読み取り専用の設定に失敗しました: '+setupDetail;
      assert.equal(i18n.translateText(readonlyRaw),lang==='ja'?readonlyRaw:i18n.translate('db_readonly_setup_error',{detail:setupDetail}),lang);
      const parserDetail='Expected identifier: 日本語 <raw> {x}', parserError='SQLエラー: SQLを解析できません: '+parserDetail;
      assert.equal(i18n.translateText(parserError),lang==='ja'?parserError:i18n.translate('sql_parse_error_detail',{detail:parserDetail}),lang);
      assert.ok(i18n.translateText(parserError).includes(parserDetail),lang);
      const backup='バックアップのファイル操作に失敗しました (PermissionDenied)';
      const rawParameter='SQLエラー: パラメータ :日本語<raw>{x} の値が指定されていません';
      assert.equal(i18n.translateText(rawParameter),lang==='ja'?rawParameter:i18n.translate('parameter_value_missing',{name:'日本語<raw>{x}'}),lang);
      for(const [minimum,key] of [['','review_count_exact_limit'],['少なくとも','review_count_minimum_limit']]) {
        const raw='SQLエラー: 対象件数は'+minimum+'12,345件です。確認対象の上限（5,000件）を超えました。WHERE条件で絞るか、設定で上限を上げられます。';
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate(key,{count:'12,345',limit:'5,000'}),lang);
      }
      assert.equal(i18n.translateText(backup),lang==='ja'?backup:i18n.translate('profile_backup_storage_error',{kind:'PermissionDenied'}),lang);
      assert.equal(i18n.translateText('バックアップのファイル操作に失敗しました (vendor 日本語 <raw>)'),'バックアップのファイル操作に失敗しました (vendor 日本語 <raw>)',lang);
      for(const [suffix,key] of [['トランザクション全体をロールバックし、後続SQLを中止しました。','review_mismatch_rolled_back'],['ロールバックを確認できません。接続先の状態を確認してください。後続SQLは中止しました。','review_mismatch_rollback_unknown']]) {
        const raw='トランザクションエラー: 承認件数（12件）と実際の影響件数（9件）が一致しません。'+suffix;
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate(key,{expected:'12',actual:'9'}),lang+': '+key);
      }
      for(const [reason,key,params] of [['実際の影響件数を確認できませんでした。','review_reason_affected_unknown',{}],['停止要求があったか、更新後のトランザクションを確認できませんでした。','review_reason_stop_or_unknown',{}],['更新の実行に失敗しました。vendor 日本語 <raw> {x}','review_reason_execution_error',{detail:'vendor 日本語 <raw> {x}'}]]) for(const [suffix,result] of [['トランザクション全体をロールバックし、後続SQLを中止しました。','review_result_rolled_back'],['ロールバックを確認できません。接続先の状態を確認してください。後続SQLは中止しました。','review_result_rollback_unknown']]) {
        const raw='トランザクションエラー: '+reason+suffix;
        assert.equal(i18n.translateText(raw),lang==='ja'?raw:i18n.translate('known_error_transaction',{detail:i18n.translate(key,params)+' '+i18n.translate(result)}),lang+': '+key+'/'+result);
      }
      for (const [prefix,key] of [
        ['SQLエラー: 数値の読み取りに失敗しました: ','postgres_numeric_read_error'],
        ['SQLエラー: バイナリの読み取りに失敗しました: ','postgres_binary_read_error'],
        ['SQLエラー: 値の読み取りに失敗しました: ','postgres_value_read_error'],
      ]) {
        const detail='vendor 日本語 <raw> {detail}', raw=prefix+detail;
        assert.equal(i18n.translateText(raw),lang==='ja' ? raw : i18n.translate(key,{detail}),lang+': '+key);
        assert.ok(i18n.translateText(raw).includes(detail),lang+': raw detail');
      }
      const unknownUnsupported='この種類のDBは未対応、またはビルドで無効です: vendor raw 日本語 <detail>';
      assert.equal(i18n.translateText(unknownUnsupported),unknownUnsupported,lang);
      for (const [key, prefix, outer] of [
        ['legacy_8000000000dc', '接続エラー: ', 'known_error_connection'],
        ['legacy_8000000000dd', '設定エラー: ', 'known_error_config'],
        ['legacy_8000000000de', '', ''],
        ['legacy_8000000000df', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_8000000000e0', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_8000000000e1', '接続エラー: ', 'known_error_connection'],
        ['legacy_8000000000e2', '接続エラー: ', 'known_error_connection'],
        ['legacy_8000000000e3', '接続エラー: ', 'known_error_connection'],
        ['legacy_8000000000e4', '接続エラー: ', 'known_error_connection'],
        ['legacy_8000000000ed', 'この種類のDBは未対応、またはビルドで無効です: ', 'known_db_unavailable'],
        ['legacy_8000000000ee', 'この種類のDBは未対応、またはビルドで無効です: ', 'known_db_unavailable'],
        ['legacy_8000000000ef', 'この種類のDBは未対応、またはビルドで無効です: ', 'known_db_unavailable'],
        ['legacy_8000000000f0', 'この種類のDBは未対応、またはビルドで無効です: ', 'known_db_unavailable'],
        ['legacy_8000000000f1', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_8000000000f2', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_8000000000f6', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_8000000000f7', 'この種類のDBは未対応、またはビルドで無効です: ', 'known_db_unavailable'],
        ['legacy_8000000000f8', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_8000000000f9', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_8000000000fa', 'トランザクションエラー: ', 'known_error_transaction'],
        ['legacy_8000000000fc', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_8000000000fd', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_8000000000fe', 'この種類のDBは未対応、またはビルドで無効です: ', 'known_db_unavailable'],
        ['legacy_8000000000ff', 'この種類のDBは未対応、またはビルドで無効です: ', 'known_db_unavailable'],
        ['legacy_800000000100', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_800000000101', 'トランザクションエラー: ', 'known_error_transaction'],
        ['legacy_800000000102', '設定エラー: ', 'known_error_config'],
        ['legacy_800000000103', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_800000000104', 'この種類のDBは未対応、またはビルドで無効です: ', 'known_db_unavailable'],
        ['legacy_800000000105', '設定エラー: ', 'known_error_config'],
        ['legacy_800000000106', 'トランザクションエラー: ', 'known_error_transaction'],
        ['legacy_800000000107', 'SQLエラー: ', 'known_error_sql'],
        ['legacy_80000000011a', '出力エラー: ', 'known_error_export'],
      ]) {
        const source = prefix + baseJa[key];
        const expected = lang === 'ja' ? source : prefix ? i18n.translate(outer, {detail:catalog[key]}) : catalog[key];
        assert.equal(i18n.translateText(source), expected, lang + ': ' + key);
      }
      for (const [key, prefix, outer] of [['legacy_80000000001c','SQLエラー: ','known_error_sql'],['legacy_800000000017','出力エラー: ','known_error_export']]) {
        const expected = lang === 'ja' ? prefix + rows[key][0] : i18n.translate(outer, {detail:catalog[key]});
        assert.equal(i18n.translateText(prefix + rows[key][0]), expected);
      }
      for (const [prefix,key] of [['資格情報エラー: ','known_error_credential'],['設定エラー: ','known_error_config']]) {
        const known = prefix + rows.legacy_800000000001[0];
        const expected = lang === 'ja' ? known : i18n.translate(key, {detail:catalog.legacy_800000000001});
        assert.equal(i18n.translateText(known), expected);
        const unknown = prefix + 'DB vendor raw 日本語';
        assert.equal(i18n.translateText(unknown), unknown);
      }
      const configError = '設定エラー: ' + rows.legacy_80000000005d[0];
      assert.equal(i18n.translateText(configError), lang === 'ja' ? configError : i18n.translate('known_error_config',{detail:catalog.legacy_80000000005d}));
      const raw = 'DB vendor error: unknown detail 日本語';
      assert.equal(i18n.translateText(raw), raw);
      const rawDetail = 'vendor: 日本語 <raw> {name}';
      const wrapped = 'SQLエラー: SQLの実行に失敗しました: ' + rawDetail;
      const localized = lang === 'ja' ? wrapped : i18n.translate('known_sqlx_execution_error', {detail:rawDetail});
      assert.equal(i18n.translateText(wrapped), localized);
      assert.ok(localized.includes(rawDetail));
    }
  } finally { i18n.setLanguage('ja'); }
});

test('Japanese static accessibility labels, titles and placeholders have translation keys', () => {
  const html = fs.readFileSync(path.join(__dirname, '../index.html'), 'utf8');
  for (const match of html.matchAll(/<[a-z][^>]*>/gi)) {
    const tag = match[0];
    for (const [attr, keyAttr] of [['aria-label','data-i18n-aria'],['title','data-i18n-title'],['placeholder','data-i18n-placeholder']]) {
      const value = tag.match(new RegExp(`(?:^|\\s)${attr}="([^"]*)"`));
      if (!value || !japanese.test(value[1])) continue;
      const key = tag.match(new RegExp(`(?:^|\\s)${keyAttr}="([^"]+)"`));
      assert.ok(key, `${attr} is missing ${keyAttr}: ${tag}`);
      assert.ok(Object.hasOwn(baseJa, key[1]) && Object.hasOwn(baseEn, key[1]), `Unknown key ${key[1]}`);
    }
  }
});

test('Japanese static text in the application shell has a translation key', () => {
  const html = fs.readFileSync(path.join(__dirname, '../index.html'), 'utf8');
  const stack = [], voidTags = new Set(['area','base','br','col','embed','hr','img','input','link','meta','param','source','track','wbr']);
  for (const [token] of html.matchAll(/<!--[\s\S]*?-->|<![^>]*>|<[^>]+>|[^<]+/g)) {
    if (token.startsWith('<!')) continue;
    const closing = /^<\s*\/\s*([\w-]+)/.exec(token);
    if (closing) {
      const name=closing[1].toLowerCase(), index=stack.findLastIndex(item=>item.name===name);
      if (index>=0) stack.length=index;
      continue;
    }
    if (token.startsWith('<')) {
      const tag=/^<\s*([\w-]+)/.exec(token);
      if (tag) {
        const translatedParent=stack.find(item=>item.key);
        assert.ok(!translatedParent, `data-i18n=${translatedParent?.key} would replace child <${tag[1]}> when the language changes`);
      }
      if (tag && !voidTags.has(tag[1].toLowerCase()) && !/\/\s*>$/.test(token)) {
        const key=/\sdata-i18n="([^"]+)"/.exec(token);
        if (key) assert.ok(Object.hasOwn(baseJa,key[1]) && Object.hasOwn(baseEn,key[1]),`Unknown key ${key[1]}`);
        stack.push({name:tag[1].toLowerCase(),key:key?.[1],languagePicker:/\sid="languageSelect"/.test(token)});
      }
      continue;
    }
    if (!japanese.test(token) || stack.some(item=>['script','style'].includes(item.name))) continue;
    const languageName=stack.at(-1)?.name==='option' && stack.some(item=>item.languagePicker);
    assert.ok(languageName || stack.some(item=>item.key), `Untranslated static text: ${token.trim()}`);
  }
});

test('every static accessibility label in the application shell has a translation key', () => {
  const html=fs.readFileSync(path.join(__dirname,'../index.html'),'utf8');
  for(const [tag] of html.matchAll(/<[a-z][^>]*>/gi)) {
    if (/\saria-label="[^"]*"/.test(tag)) assert.match(tag,/\sdata-i18n-aria="[^"]+"/,tag);
  }
});

test('additional catalogs must be complete and preserve placeholders before activation', () => {
  const source = fs.readFileSync(path.join(__dirname, '../i18n.js'), 'utf8');
  const context = vm.createContext({ module: { exports: {} }, VeqSqlLocaleCatalogs: baseCatalogs });
  vm.runInContext(source, context);
  const isolated = context.module.exports;
  isolated.setLanguage('en');
  const entries = Object.fromEntries(isolated.listKeys().map(key => [key, isolated.translate(key)]));
  const keyWithParameter = Object.keys(entries).find(key => /\{[A-Za-z_][A-Za-z_0-9]*\}/.test(entries[key]));
  assert.throws(() => isolated.registerLocale('ar', {settings: 'Settings'}), /Incomplete/);
  assert.throws(() => isolated.setLanguage('ar'), /Unsupported/);
  const bad = {...entries, [keyWithParameter]: 'Missing interpolation'};
  assert.throws(() => isolated.registerLocale('ar', bad), /Invalid translation/);
  assert.throws(() => isolated.registerLocale('xx', entries), /Unsupported/);
  entries.status_exit_failed = 'Exit error: {detail}';
  isolated.registerLocale('ar', entries);
  isolated.setLanguage('ar');
  assert.equal(isolated.direction(), 'rtl');
  assert.equal(isolated.translate('settings'), entries.settings);
  entries.settings = 'changed after registration';
  assert.notEqual(isolated.translate('settings'), entries.settings);
  assert.throws(() => isolated.registerLocale('ar', entries), /already registered/);
  assert.equal(isolated.translateText('unrecognized database error'), 'unrecognized database error');
  assert.equal(isolated.translateStatus('終了できません: raw DB message'), 'Exit error: raw DB message');
});

test('legacy messages have stable keys and retain their English compatibility mapping', () => {
  const keys = i18n.listKeys().filter(key => /^legacy_[0-9a-f]{12}$/.test(key));
  assert.ok(keys.length >= 323, 'Existing legacy translations must not disappear');
  try {
    for (const key of keys) {
      i18n.setLanguage('ja'); const original = i18n.translate(key);
      i18n.setLanguage('en'); const english = i18n.translate(key);
      assert.equal(i18n.translateText(original), english, key);
    }
  } finally { i18n.setLanguage('ja'); }
});

test('localized dynamic statuses preserve names and paths in all draft languages', () => {
  const source = fs.readFileSync(path.join(__dirname, '../i18n.js'), 'utf8');
  const context = vm.createContext({module:{exports:{}}, VeqSqlLocaleCatalogs:baseCatalogs});
  vm.runInContext(source, context);
  const isolated = context.module.exports;
  isolated.setLanguage('en');
  const base = Object.fromEntries(isolated.listKeys().map(key => [key, isolated.translate(key)]));
  const file = 'C:/業務/SELECT <raw>.sql';
  for (const lang of ['zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    const draft = JSON.parse(fs.readFileSync(path.join(__dirname, '../locales', lang + '.json'), 'utf8'));
    isolated.registerLocale(lang, {...base, ...draft});
    isolated.setLanguage(lang);
    assert.equal(isolated.translateStatus(`${file} を保存しました（履歴を保存できませんでした）`),
      isolated.translate('status_saved_history', {file}));
    assert.equal(isolated.translateStatus(`Excelに出力しました: ${file}`),
      isolated.translate('status_excel_done', {path:file}));
    for (const key of ['row_count','result_rows','affected_rows','retrieved_rows']) {
      assert.equal(isolated.translate(key, {count:2,suffix:'s'}), isolated.translate(key, {count:2,suffix:''}), `${lang}/${key}`);
    }
    const actual = isolated.translateStatus('すべてを実行しました（2件・パラメータ3個をバインド）');
    assert.equal(actual, isolated.translate('status_sql_completed_params', {
      scope:isolated.translateText('すべて'), count:'2', params:'3', suffix:'', paramSuffix:'',
    }), lang);
    const name = 'DB_日本語/SELECT';
    assert.equal(isolated.translateText(`接続が見つかりません: ${name}`), isolated.translate('known_connection_missing', {name}), lang);
    const unknown = 'SQLエラー: vendor data <raw>';
    assert.equal(isolated.translateText(unknown), unknown, lang);
    assert.equal(isolated.translateText('処理の結果を確認できません（SQLSTATE: HY000）。DB側の状態と接続状態を確認してください'),
      isolated.translate('known_odbc_unknown', {state:'HY000'}), lang);
    assert.equal(isolated.translateText('処理の結果を確認できません（Oracleエラー: ORA-20001）。DB側の状態と接続状態を確認してください'),
      isolated.translate('known_oracle_unknown', {state:'ORA-20001'}), lang);
  }
  isolated.setLanguage('en');
  assert.equal(isolated.translateStatus('すべてを実行しました（2件・パラメータ3個をバインド）'), 'All statements completed (2 statements; 3 bound parameters)');
});

test('cursor position is translated without changing SQL text', () => {
  const app = fs.readFileSync(path.join(__dirname, '../app.js'), 'utf8');
  const start = app.indexOf('function updatePos()'), end = app.indexOf('\n', start);
  const sql = 'SELECT 日本語\nFROM example';
  const editor = {value:sql, selectionStart:sql.length};
  const label = {textContent:''};
  const context = vm.createContext({editor, $:() => label, SafeSqlI18n:i18n});
  vm.runInContext(app.slice(start, end), context);
  try {
    i18n.setLanguage('ja'); context.updatePos();
    assert.equal(label.textContent, '行 2、列 13');
    i18n.setLanguage('en'); context.updatePos();
    assert.equal(label.textContent, 'Ln 2, Col 13');
    assert.equal(editor.value, sql);
  } finally { i18n.setLanguage('ja'); }
});

test('business calendar week choices have Japanese and English labels', () => {
  try {
    for (let n=1;n<=5;n++) {
      i18n.setLanguage('ja'); assert.equal(i18n.translate(`business_week_${n}`),`第${n}週`);
      i18n.setLanguage('en'); assert.equal(i18n.translate(`business_week_${n}`),`Week ${n}`);
    }
    const html=fs.readFileSync(path.join(__dirname,'../index.html'),'utf8');
    for (let n=1;n<=5;n++) assert.match(html,new RegExp(`data-i18n="business_week_${n}"`));
  } finally { i18n.setLanguage('ja'); }
});

test('native file dialog labels follow the selected language', () => {
  try {
    i18n.setLanguage('ja');
    assert.equal(i18n.fileDialogLabels().allFiles, 'すべて');
    i18n.setLanguage('es');
    assert.equal(i18n.fileDialogLabels().allFiles, 'Todos los archivos');
    assert.equal(i18n.fileDialogLabels().sqlText, 'SQL / Texto');
    i18n.setLanguage('ar');
    assert.equal(i18n.fileDialogLabels().text, 'نص');
  } finally { i18n.setLanguage('ja'); }
});

test('native file filter labels satisfy backend validation in all ten languages',()=>{
  try {
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      const labels=i18n.fileDialogLabels();
      for(const [field,key] of [['sqlText','file_filter_sql_text'],['allFiles','file_filter_all'],['text','file_filter_text']]) {
        const value=labels[field];
        assert.equal(value,i18n.translate(key),`${language}: ${field}`);
        assert.ok(value.trim() && Array.from(value).length<=80,`${language}: ${field}`);
        assert.doesNotMatch(value,/[\u0000-\u001f\u007f-\u009f]/u,`${language}: ${field}`);
      }
    }
  } finally {i18n.setLanguage('ja');}
});

test('macro output warning does not imply that a drive-letter path is private', () => {
  try {
    i18n.setLanguage('ja');
    assert.match(i18n.translate('macro_output_location_unknown'),/共有状態は判定できません.*ネットワークドライブ.*共有されたローカルフォルダー/);
    i18n.setLanguage('en');
    assert.match(i18n.translate('macro_output_location_unknown'),/cannot be determined.*network drives.*shared local folders/);
  } finally { i18n.setLanguage('ja'); }
});

test('macro import and comparison notices retain Japanese text', () => {
  i18n.setLanguage('ja');
  for (const key of ['macro_editor_notice','macro_reason_excel','macro_csv_preview_notice','macro_error_IMPORT_FAILED','macro_error_IMPORT_TIMEOUT','macro_compare_baseline']) {
    const value=i18n.translate(key);
    assert.match(value,japanese,key);
    assert.doesNotMatch(value,/\?\?\?/,key);
  }
});

test('empty macro editor shows a starter example in both languages', () => {
  for(const language of ['ja','en']) {
    i18n.setLanguage(language);
    const hint=i18n.translate('macro_editor_hint');
    assert.match(hint,/veqsql-macro 2\nmacro "My Macro"\nuse connection ".+"\nrows = query ".+"/);
  }
  i18n.setLanguage('ja');
});

test('macro help explains registration, current limits and retained results in both languages', () => {
  try {
    for(const language of ['ja','en']) {
      i18n.setLanguage(language);
      const text=i18n.translate('macro_help_text');
      assert.match(text,/veqsql-macro 2\nmacro "My Macro"\nuse connection "LabSQLite"\nrows = query "MyQuery"\nsave rows into "History"/);
      assert.match(text,language==='ja'?/Free版は１件.*無印版は複数登録/:/Free permits one task; Standard permits multiple/);
      assert.match(text,language==='ja'?/外部DBの更新.*未対応/:/Writing to external databases is not supported/);
      assert.match(text,language==='ja'?/失敗前に完了した保存結果は残ります/:/Results saved before a failure remain/);
    }
  } finally { i18n.setLanguage('ja'); }
});

test('macro execution reason is localized in Japanese and English', () => {
  i18n.setLanguage('ja');
  assert.equal(i18n.translate('macro_run_id',{id:'abc'}),'実行ID: abc');
  assert.equal(i18n.translate('macro_result_count',{count:2}),'結果数: 2');
  assert.match(i18n.translate('macro_run_reason',{reason:i18n.translate('macro_error_QUERY_TIMEOUT')}),/理由: SQLがタイムアウト/);
  assert.match(i18n.translate('macro_error_SAVE_FAILED'),/列・インデックス・データの重複/);
  assert.match(i18n.translate('macro_error_SAVE_FAILED'),/アクセス権と空き容量/);
  i18n.setLanguage('en');
  assert.equal(i18n.translate('macro_run_id',{id:'abc'}),'Run: abc');
  assert.equal(i18n.translate('macro_result_count',{count:2}),'Results: 2');
  assert.match(i18n.translate('macro_run_reason',{reason:i18n.translate('macro_error_QUERY_TIMEOUT')}),/Reason: Query timed out/);
  assert.match(i18n.translate('macro_error_SAVE_FAILED'),/columns, indexes, duplicate values/);
  assert.match(i18n.translate('macro_error_SAVE_FAILED'),/access permissions and available disk space/);
  i18n.setLanguage('ja');
});

test('ファイル名と接続名を保ったまま動的な案内を翻訳する', () => {
  i18n.setLanguage('en');
  try {
    assert.equal(i18n.translateStatus('売上DB に接続しました'), 'Connected to 売上DB');
    assert.equal(i18n.translateStatus('顧客.sql を開きました'), 'Opened 顧客.sql');
    assert.equal(i18n.translateStatus('選択範囲を実行しました（2件・パラメータ1個をバインド）'), 'Selection completed (2 statements; 1 bound parameter)');
    assert.equal(i18n.translateText('SQLエラー: 売上DBの独自診断'), 'SQLエラー: 売上DBの独自診断');
    assert.match(i18n.translateText('反映前に中止: 反映先・確認件数が一致しないかプレビューの有効期限が切れました。再確認してください'), /^Canceled before applying: /);
  } finally { i18n.setLanguage('ja'); }
});

test('Oracle文字置換の警告と比較エラーを日英で表示する', () => {
  const warning = 'Oracleの結果は文字が置換または欠落している可能性があります。比較エビデンスには使用できません';
  i18n.setLanguage('en');
  assert.match(i18n.translateText(warning), /substituted or missing characters/);
  assert.match(i18n.translateText(`Error: ${warning}`), /substituted or missing characters/);
  assert.match(i18n.translateText(`出力エラー: ${warning}`), /Export error:.*comparison evidence/);
  assert.match(i18n.translate('copy_result_warning'), /check its warnings/i);
  assert.match(i18n.translate('export_result_warning', {path:'result.xlsx'}), /check the result warnings: result\.xlsx/i);
  assert.match(i18n.translate('export_text_clipped', {path:'result.xlsx'}), /truncated: result\.xlsx/i);
  assert.match(i18n.translate('export_text_clipped_with_warnings', {path:'result.xlsx'}), /also check result and numeric warnings: result\.xlsx/i);
  assert.match(i18n.translateText('クリップボードにコピーできませんでした'), /could not copy/i);
  assert.match(i18n.translateText('コピー後に編集内容または選択が変わったため切り取りを中止しました'), /cut was canceled/i);
  i18n.setLanguage('ja');
  assert.equal(i18n.translateText(warning), warning);
});

test('比較とExcelの既知エラーのみ接頭辞付きでも英訳する', () => {
  const duplicate='比較キーが重複しています。一意になる列を選択してください';
  const length='Excelのセル文字数上限を超える値があるため、比較エビデンスを正確に出力できません';
  i18n.setLanguage('en');
  assert.match(i18n.translateText(duplicate), /keys are duplicated/i);
  assert.match(i18n.translateText(`Error: ${duplicate}`), /^Error:.*keys are duplicated/i);
  assert.match(i18n.translateText(`出力エラー: ${length}`), /^Export error:.*cell text limit/i);
  assert.match(i18n.translateText('Error: 切り詰めまたは精度不明の結果は比較できません'), /truncated results/i);
  assert.match(i18n.translateText('SQLエラー: 比較ではMySQL・MariaDBの実行可能コメントを含むSQLを再実行できません'), /cannot rerun.*executable comments/i);
  assert.match(i18n.translateText('SQLエラー: 比較ではロックを取得するSELECTを再実行できません'), /cannot rerun.*acquires locks/i);
  assert.match(i18n.translateText('SQLエラー: 比較ではシーケンスを変更する可能性のあるSELECTを再実行できません'), /cannot rerun.*may change a sequence/i);
  assert.match(i18n.translateText('SQLエラー: 比較ではPostgreSQLの文字列解釈が曖昧なSQLを再実行できません'), /string interpretation is ambiguous/i);
  assert.match(i18n.translateText('SQLエラー: PostgreSQLの文字列解釈が曖昧なため実行できません。ドル引用などを使用してください。'), /string interpretation is ambiguous.*dollar quoting/i);
  assert.match(i18n.translateText('SQLエラー: 比較ではロックヒントを含む可能性があるSQLを再実行できません。識別子の場合は角括弧で囲んでください'), /may contain a locking hint.*square brackets/i);
  for (const unknown of ['Error: SELECT * FROM 日本語', '出力エラー: 顧客テーブルが見つかりません', 'Error: 比較キーが重複しています secret']) {
    assert.equal(i18n.translateText(unknown), unknown);
  }
  i18n.setLanguage('ja');
  assert.equal(i18n.translateText(`出力エラー: ${length}`), `出力エラー: ${length}`);
});

test('日本語と英語を切り替え、明示した変数だけを埋め込む', () => {
  i18n.setLanguage('ja');
  assert.equal(i18n.translate('result', {number: 3}), '結果 3');
  i18n.setLanguage('en');
  assert.equal(i18n.translate('result', {number: 3}), 'Result 3');
  assert.equal(i18n.translate('pending_stop'), 'Stop requested');
  assert.match(i18n.translateText('接続またはトランザクション状態を確認できず、後続のSQLを中止しました'), /could not be verified/);
  assert.equal(i18n.translateText('補完候補を取得できませんでした'), 'Could not retrieve completion suggestions');
  assert.equal(i18n.translateText('補完用のスキーマを更新できませんでした'), 'Could not refresh the schema for completion');
  assert.throws(() => i18n.setLanguage('unsupported'));
  assert.throws(() => i18n.translate('unknown_key'));
});

test('停止未対応と接続使用中を英語で明確にし、未知のDB原文は変更しない', () => {
  i18n.setLanguage('en');
  assert.match(i18n.translateText('このDBの停止要求にはまだ対応していません'), /not yet supported/);
  assert.match(i18n.translateText('停止できるSQLは実行されていません'), /no SQL execution/i);
  assert.match(i18n.translateText('別のSQLが実行中のため、この停止要求は送りません'), /different SQL execution/);
  assert.match(i18n.translateText('接続が使用中のためトランザクションを操作できません。処理の完了後に再試行してください'), /connection is busy/i);
  assert.match(i18n.translateText('トランザクションエラー: ロールバックできるトランザクションを確認できません。SQLの結果をDB側で確認し、必要に応じて接続を切断して再接続してください'), /check the SQL outcome.*disconnect and reconnect/i);
  assert.equal(i18n.translateText('DB独自のエラー: 日本語'), 'DB独自のエラー: 日本語');
  i18n.setLanguage('ja');
  assert.equal(i18n.translateText('このDBの停止要求にはまだ対応していません'), 'このDBの停止要求にはまだ対応していません');
});

test('結合中の強制終了エラーを英語で区別し、未知のDBエラーは保持する', () => {
  const stale = '取込先が変わりました。再度停止対象を確認してください';
  const failed = '緊急終了の要求に失敗しました。SQLと接続の状態は不明です';
  const unsupported = 'この接続では緊急終了を利用できません';
  i18n.setLanguage('en');
  assert.match(i18n.translateText(stale), /source.*changed/i);
  assert.match(i18n.translateText(failed), /failed.*unknown/i);
  assert.match(i18n.translateText(unsupported), /unavailable/i);
  assert.equal(i18n.translateText('人事DB: 独自エラー'), '人事DB: 独自エラー');
  i18n.setLanguage('ja');
  assert.equal(i18n.translateText(stale), stale);
  assert.equal(i18n.translateText(failed), failed);
});

test('高精度数値を文字列として取り込む警告を日英で表示する', () => {
  const warning = '高精度数値は文字列として取り込みました。比較・並び順・演算はSQLiteの規則に従い、元DBの数値演算と異なる場合があります。';
  i18n.setLanguage('en');
  assert.match(i18n.translateText(warning), /high-precision numbers.*as text/i);
  assert.match(i18n.translateText(warning), /comparisons, ordering, and arithmetic/i);
  i18n.setLanguage('ja');
  assert.equal(i18n.translateText(warning), warning);
});

test('未コミットの切断・削除確認を英語にし、接続名と拒否時の状態を保つ', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const section = (start, end) => source.slice(source.indexOf(start), source.indexOf(end, source.indexOf(start)));
  const prompts = [], calls = [];
  const ctx = vm.createContext({
    SafeSqlI18n:i18n, S:{tabs:[], tx:new Set(['db']), open:new Set(['db'])}, runningTabs:new WeakSet(),
    confirmConnectionAction:async (message) => { prompts.push(message); return false; },
    invoke:async (...args) => { calls.push(args); }, setMsg(){},
  });
  i18n.setLanguage('en');
  vm.runInContext(section('async function disconnectConn(cid)', '\nfunction leafMatch'), ctx);
  vm.runInContext(section('async function delConn(c)', '\n$("#btnNewConn")'), ctx);
  await ctx.disconnectConn('db');
  await ctx.delConn({id:'db', name:'日本語DB'});
  assert.match(prompts[0], /uncommitted changes/i);
  assert.match(prompts[1], /日本語DB/);
  assert.match(prompts[1], /discard/i);
  assert.equal(calls.length, 0);
  assert.ok(ctx.S.tx.has('db'));
  assert.ok(ctx.S.open.has('db'));
  assert.match(i18n.translateText('処理の結果を確認できません。DB側の状態と接続状態を確認してください'), /operation outcome is unknown/);
  assert.match(i18n.translateText('処理の結果を確認できません（SQLSTATE: 42S02）。DB側の状態と接続状態を確認してください'), /SQLSTATE: 42S02/);
  assert.match(i18n.translateText('処理の結果を確認できません（SQLSTATE: 72000/ORA-20001）。DB側の状態と接続状態を確認してください'), /72000\/ORA-20001/);
  assert.match(i18n.translateText('処理の結果を確認できません（Oracleエラー: ORA-20001）。DB側の状態と接続状態を確認してください'), /ORA-20001/);
  assert.match(i18n.translateText('停止要求後のSQLの結果を確認できません。更新結果と接続状態を確認してください'), /after the stop request is unknown/);
  assert.match(i18n.translateText('トランザクションエラー: ODBCのコミット結果を確認できません。DB側の状態を確認してください'), /commit outcome is unknown/);
  i18n.setLanguage('ja');
});

test('状態不明の切断は結果を断定せず確認し拒否なら接続を維持する', async () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('async function disconnectConn(cid)'), end = source.indexOf('\nfunction leafMatch', start);
  const prompts = [], calls = [];
  const S = {tabs:[], tx:new Set(['db']), txUncertain:new Set(['db']), open:new Set(['db'])};
  const ctx = vm.createContext({ SafeSqlI18n:i18n, S, runningTabs:new WeakSet(),
    confirmConnectionAction:async (message) => { prompts.push(message); return false; }, invoke:async (...args) => calls.push(args) });
  i18n.setLanguage('en'); vm.runInContext(source.slice(start, end), ctx);
  await ctx.disconnectConn('db');
  assert.match(prompts[0], /outcome.*unknown/i); assert.match(prompts[0], /may discard/i);
  assert.equal(calls.length, 0); assert.equal(S.open.has('db'), true); assert.equal(S.txUncertain.has('db'), true);
  i18n.setLanguage('ja');
});

test('指定されたUIだけを翻訳し、SQLや入力値は変更しない', () => {
  const text = {dataset:{i18n:'save'}, textContent:'保存'};
  const input = {dataset:{i18nPlaceholder:'editor_hint'}, value:'SELECT 日本語 FROM 表', setAttribute(k,v){this[k]=v;}};
  const icon = {dataset:{i18nTitle:'excel_current'}, attributes:{'aria-label':'旧'}, setAttribute(k,v){this.attributes[k]=v;}, hasAttribute(k){return k in this.attributes;}};
  const inputLabel = {dataset:{i18nAria:'encoding'}, setAttribute(k,v){this[k]=v;}};
  const root = {querySelectorAll(selector){return ({'[data-i18n]':[text],'[data-i18n-placeholder]':[input],'[data-i18n-title]':[icon],'[data-i18n-aria]':[inputLabel]})[selector];}};
  i18n.setLanguage('en'); i18n.apply(root);
  assert.equal(text.textContent, 'Save');
  assert.match(input.placeholder, /Enter SQL/);
  assert.equal(input.value, 'SELECT 日本語 FROM 表');
  assert.equal(icon.attributes['aria-label'], 'Export current result to Excel');
  assert.equal(inputLabel['aria-label'], 'Encoding');
  i18n.setLanguage('ja'); i18n.apply(root);
  assert.equal(text.textContent, '保存');
  assert.equal(inputLabel['aria-label'], '文字コード');
  assert.equal(input.value, 'SELECT 日本語 FROM 表');
});

test('選択を保存し、不正な保存値は日本語へ戻す', () => {
  const source = fs.readFileSync(path.join(__dirname, '..', 'app.js'), 'utf8');
  const start = source.indexOf('function setLanguage(language)'), end = source.indexOf('function dragResize(', start);
  assert.ok(start >= 0 && end > start);
  const select = {append(){}}, values = {}, document = {documentElement:{lang:''}, createElement:()=>({}), querySelectorAll:() => []};
  const ctx = vm.createContext({SafeSqlI18n:i18n, document, $:() => select, store:{get:(k) => values[k],set:(k,v) => {values[k]=v;}}, S:{tabs:[]},
    hideMenu(){}, hideSuggest(){}, renderStatusMessage(){}, renderTree(){}});
  vm.runInContext(source.slice(start,end), ctx);
  assert.equal(document.documentElement.lang, 'ja');
  select.onchange({target:{value:'en'}});
  assert.equal(values.language, 'en');
  assert.equal(document.documentElement.lang, 'en');
  ctx.setLanguage('unexpected');
  assert.equal(values.language, 'ja');
});

test('Arabic sets RTL while the SQL editor and highlighting stay LTR', () => {
  const i18nSource = fs.readFileSync(path.join(__dirname, '../i18n.js'), 'utf8');
  const isolatedContext = vm.createContext({ module: {exports:{}}, VeqSqlLocaleCatalogs: baseCatalogs });
  vm.runInContext(i18nSource, isolatedContext);
  const isolated = isolatedContext.module.exports;
  isolated.setLanguage('en');
  isolated.registerLocale('ar', Object.fromEntries(isolated.listKeys().map(key => [key, isolated.translate(key)])));
  const app = fs.readFileSync(path.join(__dirname, '../app.js'), 'utf8');
  const start = app.indexOf('function setLanguage(language)'), end = app.indexOf('for (const [code, label]', start);
  const doc = {documentElement:{}, querySelectorAll:() => []};
  const context = vm.createContext({SafeSqlI18n:isolated, document:doc, $:() => ({}), store:{set(){}}, renderStatusMessage(){}});
  vm.runInContext(app.slice(start, end), context);
  context.setLanguage('ar');
  assert.equal(doc.documentElement.lang, 'ar');
  assert.equal(doc.documentElement.dir, 'rtl');
  context.setLanguage('en');
  assert.equal(doc.documentElement.dir, 'ltr');
  const html = fs.readFileSync(path.join(__dirname, '../index.html'), 'utf8');
  assert.match(html, /class="editor-wrap" id="editorWrap" dir="ltr"/);
});

test('rapid language changes update the tray in the same order', async () => {
  const source = fs.readFileSync(path.join(__dirname, '../app.js'), 'utf8');
  const start = source.indexOf('function setLanguage(language)'), end = source.indexOf('for (const [code, label]', start);
  const calls = [], pending = [];
  const document = {documentElement:{}, querySelectorAll:() => []};
  const context = vm.createContext({SafeSqlI18n:i18n, document, $:() => ({}), store:{set(){}}, renderStatusMessage(){}, T:{},
    invoke(_command, args) { calls.push(args.language); return new Promise(resolve => pending.push(resolve)); }});
  vm.runInContext(source.slice(start, end), context);
  try {
    context.setLanguage('es');
    context.setLanguage('ar');
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(calls, ['es']);
    pending.shift()();
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(calls, ['es','ar']);
    pending.shift()();
    await context.setLanguage.trayUpdate;
  } finally { i18n.setLanguage('ja'); }
});

test('connection diagnostic rerender preserves unknown mixed-language source text',()=>{
  const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const start=source.indexOf('function setLanguage(language)'),end=source.indexOf('for (const [code, label]',start);
  const raw='tnsnames.ora: vendor 日本語 <raw> مرحبا',result={dataset:{i18nError:raw},textContent:''},select={};
  const document={documentElement:{},querySelectorAll:()=>[]};
  const context=vm.createContext({SafeSqlI18n:i18n,document,$:selector=>selector==='#connTestResult'?result:select,store:{set(){}},renderStatusMessage(){}});
  vm.runInContext(source.slice(start,end),context);
  try {for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']){
    context.setLanguage(language);assert.equal(result.textContent,raw,language);
  }} finally {i18n.setLanguage('ja');}
  assert.match(fs.readFileSync(path.join(__dirname,'../index.html'),'utf8'),/id="connTestResult"[^>]*dir="auto"/);
});

test('HTMLとJavaScriptが参照する翻訳キーを両言語で検査する', () => {
  const ui = path.join(__dirname, '..');
  const files = fs.readdirSync(ui, {recursive:true})
    .filter(file => /\.(?:html|js)$/.test(file) && !file.startsWith('tests') && file !== 'i18n.js');
  const keys = new Map();
  for (const file of files) {
    const source = fs.readFileSync(path.join(ui,file), 'utf8');
    if (file.endsWith('.html')) {
      for (const line of source.replace(/<!--[\s\S]*?-->/g,'').split('\n')) {
        if (japanese.test(line)) assert.match(line,/\bdata-i18n(?:-placeholder|-title|-aria)?=/,`${file}: ${line.trim()}`);
      }
    }
    for (const [,key] of source.matchAll(/data-i18n(?:-placeholder|-title|-aria)?="([a-z][a-z0-9_]+)"/g)) keys.set(key,file);
    for (const [,key] of source.matchAll(/\.translate\(\s*["']([a-z][a-z0-9_]+)["']/g)) keys.set(key,file);
    for (const [,descriptor] of source.matchAll(/\b(?:menuKey|headingKey):([^,\n}]+)/g)) {
      const choices = Array.from(descriptor.matchAll(/["']([a-z][a-z0-9_]+)["']/g), match => match[1]);
      assert.ok(choices.length, `${file}: menu items must declare translation keys`);
      for (const key of choices) keys.set(key,file);
    }
    for (const [,key] of source.matchAll(/\btr\(\s*["']([a-z][a-z0-9_]+)["']\s*[,)]/g)) keys.set(key,file);
  }
  assert.ok(keys.size > 100);
  try {
    for (const [key, file] of keys) {
      const read = language => {
        i18n.setLanguage(language);
        assert.doesNotThrow(() => i18n.translate(key), `${file}: ${key} (${language})`);
        return i18n.translate(key);
      };
      const placeholders = text => [...new Set(text.match(/(?<!\{)\{[a-zA-Z_][a-zA-Z_0-9]*\}(?!\})/g))].sort();
      const reference=placeholders(read('en'));
      for(const language of ['ja','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
        assert.deepEqual(placeholders(read(language)),reference,`${file}: ${key} (${language})`);
      }
    }
  } finally {
    i18n.setLanguage('ja');
  }
});

test('every persisted macro calendar frequency has a localized task label', () => {
  const source=fs.readFileSync(path.join(__dirname,'../../core/src/macro_calendar.rs'),'utf8');
  const match=/pub enum Frequency\s*\{([^}]*)\}/.exec(source);
  assert.ok(match,'Frequency enum was not found');
  const frequencies=[...match[1].matchAll(/^\s*([A-Z][A-Za-z0-9]*)\s*,/gm)].map(item=>item[1].replace(/[A-Z]/g,(letter,index)=>(index?'_':'')+letter.toLowerCase()));
  assert.ok(frequencies.length>0);
  try {
    for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(language);
      for(const frequency of frequencies) assert.doesNotThrow(()=>i18n.translate('macro_schedule_'+frequency),language+': '+frequency);
    }
  } finally { i18n.setLanguage('ja'); }
});

test('固定文言のステータスと互換翻訳に英語がある', () => {
  const ui = path.join(__dirname,'..');
  i18n.setLanguage('en');
  try {
    for (const file of fs.readdirSync(ui,{recursive:true}).filter(file => file.endsWith('.js') && !file.startsWith('tests') && file !== 'i18n.js')) {
      const source = fs.readFileSync(path.join(ui,file),'utf8');
      for (const [,text] of source.matchAll(/\b(?:setMsg|translateText)\(\s*["']([^"'\n]+)["']/g)) {
        if (japanese.test(text)) {
          assert.notEqual(i18n.translateStatus(text),text,`${file}: ${text}`);
        }
      }
    }
  } finally {
    i18n.setLanguage('ja');
  }
});

test('結果のメニューは翻訳キーで日英表示し、生データだけを原文で表示する', () => {
  const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const buttons=[];
  const ctx=vm.createContext({
    SafeSqlI18n:i18n, esc:text=>String(text),
    ctx:{appendChild:button=>buttons.push(button),classList:{remove(){}},style:{},getBoundingClientRect:()=>({width:10,height:10})},
    document:{createElement:()=>({})},innerWidth:100,innerHeight:100,
  });
  vm.runInContext(source.slice(source.indexOf('function showMenu('),source.indexOf('const hideMenu',source.indexOf('function showMenu('))),ctx);
  const keys=['result_copy_cell','result_copy_row','result_copy_column','result_copy_table','result_save_sql','result_save_html'];
  try {
    i18n.setLanguage('en');
    ctx.showMenu(0,0,[...keys.map(menuKey=>({menuKey})),{menuKey:'result_copy_dml',params:{operation:'INSERT'}},{dataText:'顧客.sql'}]);
    assert.deepEqual(buttons.map(button=>button.innerHTML),[
      'Copy cell','Copy row','Copy column','Copy entire table','Save results as SQL…','Save results as HTML…','Copy as INSERT SQL','顧客.sql',
    ].map(text=>`<span>${text}</span>`));
    assert.throws(()=>ctx.showMenu(0,0,[{label:'未登録'}]),/Missing translation/);
    i18n.setLanguage('ja');
    buttons.length=0;
    ctx.showMenu(0,0,[{menuKey:'result_copy_cell'}]);
    assert.equal(buttons[0].innerHTML,'<span>セルをコピー</span>');
  } finally {
    i18n.setLanguage('ja');
  }
});

test('saved results and query history use the selected UI language', () => {
  i18n.setLanguage('en');
  try {
    assert.equal(i18n.translate('saved_results'), 'Saved results');
    assert.equal(i18n.translate('sql_history'), 'SQL history');
    assert.equal(i18n.translate('sql_history_refresh'), 'Refresh results');
    assert.match(i18n.translateText('SQL実行履歴を読み込めませんでした'), /could not load/i);
  } finally {
    i18n.setLanguage('ja');
  }
  assert.equal(i18n.translate('saved_results'), '保存した結果');
  assert.equal(i18n.translate('sql_history'), 'SQL実行履歴');
});

test('keyed app status retains unrecognized diagnostic details verbatim', () => {
  i18n.setLanguage('en');
  try {
    const detail = 'vendor error: SELECT * FROM x <not translated>';
    assert.equal(i18n.translateStatus(`\u30bf\u30d6\u306e\u81ea\u52d5\u4fdd\u5b58\u306b\u5931\u6557\u3057\u307e\u3057\u305f: ${detail}`), `Could not autosave tabs: ${detail}`);
    assert.equal(i18n.translateStatus(`\u7d42\u4e86\u3067\u304d\u307e\u305b\u3093: ${detail}`), `Could not exit: ${detail}`);
  } finally { i18n.setLanguage('ja'); }
});

test('application-owned failure wrappers are passed to status translation', () => {
  const source = fs.readFileSync(path.join(__dirname, '../app.js'), 'utf8');
  for (const prefix of ['終了できません', '終了時の確認を設定できません', 'タブの復元・保存に失敗しました', 'ファイルのドロップを設定できません']) {
    const calls = source.split('\n').filter(line => line.includes('setMsg(`' + prefix + ': ${error}`'));
    assert.ok(calls.length, prefix);
    for (const call of calls) assert.ok(call.includes(', true, true)'), call);
  }
  const detail = 'vendor: 日本語 <raw> {file}';
  const wrappers = [
    ['終了できません', 'status_exit_failed'],
    ['終了時の確認を設定できません', 'status_exit_setup_failed'],
    ['タブの復元・保存に失敗しました', 'status_restore_failed'],
    ['ファイルのドロップを設定できません', 'status_drop_setup_failed'],
  ];
  try {
    for (const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(lang);
      for (const [prefix,key] of wrappers) {
        const actual = i18n.translateStatus(prefix + ': ' + detail);
        assert.equal(actual, i18n.translate(key, {detail}), lang + ': ' + key);
        assert.ok(actual.includes(detail), lang + ': raw detail');
      }
    }
  } finally { i18n.setLanguage('ja'); }
});

test('file errors translate by type while preserving unknown I/O details', () => {
  const source='12行34列の文字を指定の文字コードで保存できません';
  const detail='vendor: 日本語 <raw> {path}';
  const io='ファイル操作に失敗しました: '+detail;
  try {
    for(const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      i18n.setLanguage(lang);
      assert.equal(i18n.translateFileError({code:'unmappable',message:source}),i18n.translate('file_unmappable_position',{line:'12',column:'34'}),lang);
      assert.equal(i18n.translateFileError({code:'io',message:io}),i18n.translate('file_io_detail',{detail}),lang);
      assert.equal(i18n.translateText(io),io,lang+': non-file diagnostic');
      assert.equal(i18n.translateFileError({code:'other',message:io}),io,lang+': unknown file error');
      assert.ok(i18n.translateFileError({code:'io',message:io}).includes(detail),lang);
      for(let n=0x10f;n<=0x113;n++) {
        const key='legacy_800000000'+n.toString(16);
        assert.equal(i18n.translateFileError({code:'file',message:baseJa[key]}),i18n.translate(key),lang+': '+key);
      }
    }
  } finally { i18n.setLanguage('ja'); }
});

test('export execution log localizes known errors and warnings but preserves SQL and unknown diagnostics', () => {
  const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const start=source.indexOf('function resultLogEntries('), end=source.indexOf('async function exportCurrentResult(',start);
  assert.ok(start>=0 && end>start);
  const ctx=vm.createContext({SafeSqlI18n:i18n,resultComment:()=>'',resultTabLabel:()=>({label:'result'})});
  vm.runInContext(source.slice(start,end),ctx);
  const sql='SELECT * FROM "日本語 <raw>"';
  const known='SQLエラー: '+baseJa.legacy_8000000000f6;
  const unknown='vendor: 日本語 <raw> {x}';
  const outcomes=[{status:'err',message:known,statement:sql},{status:'err',message:unknown,statement:sql},
    {status:'ok',statement:sql,result:{columns:[],affected:1,warnings:[baseJa.legacy_8000000000fb]}}];
  try {
    for(const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']){
      i18n.setLanguage(lang);
      const log=ctx.resultLogEntries(outcomes);
      assert.equal(log[0].message,i18n.translateText(known),lang);
      assert.equal(log[1].message,unknown,lang);
      assert.ok(log[2].message.includes(i18n.translate('legacy_8000000000fb')),lang);
      for(const item of log)assert.equal(item.sql,sql,lang);
    }
  } finally {i18n.setLanguage('ja');}
});
