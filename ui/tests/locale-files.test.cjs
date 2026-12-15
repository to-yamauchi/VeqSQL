'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {spawnSync} = require('node:child_process');

// Node's recursive rm can terminate on some Windows exFAT volumes. Remove only
// files created beneath our own temporary directories without following links.
function removeTemporaryTree(root) {
  for (const entry of fs.readdirSync(root, {withFileTypes:true})) {
    const child = path.join(root, entry.name);
    if (entry.isDirectory()) removeTemporaryTree(child);
    else fs.unlinkSync(child);
  }
  fs.rmdirSync(root);
}

test('macro v2 help is available in every supported language',()=>{
  for(const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    const catalog=JSON.parse(fs.readFileSync(path.join(__dirname,'../locales',`${lang}.json`),'utf8'));
    assert.match(catalog.macro_help_v2,/veqsql-macro 2/,lang);
    assert.match(catalog.macro_help_v2,/for row in rows/,lang);
    assert.match(catalog.macro_help_v2,/if row\.amount >= 1000000/,lang);
  }
});

test('literal tr calls in UI scripts refer to existing translations',()=>{
  const catalog=require('../locales/ja.json'), values=new Set(Object.values(catalog));
  const dynamicPrefixes=new Set(['license_group_','sql_history_','macro_error_','macro_status_','macro_stage_']);
  let checked=0;
  function scan(dir) {
    for(const entry of fs.readdirSync(dir,{withFileTypes:true})) {
      const file=path.join(dir,entry.name);
      if(entry.isDirectory()) { if(!['locales','tests'].includes(entry.name)) scan(file); continue; }
      if(!entry.isFile() || !entry.name.endsWith('.js') || entry.name==='i18n.js') continue;
      const source=fs.readFileSync(file,'utf8');
      for(const match of source.matchAll(/\btr\(\s*(["'])([^"'\n]+)\1/g)) {
        const literal=match[2], suffix=source.slice(match.index+match[0].length);
        if(dynamicPrefixes.has(literal) && /^\s*\+/.test(suffix)) continue;
        assert.ok(Object.hasOwn(catalog,literal) || values.has(literal),`${file}: missing translation ${literal}`);
        checked++;
      }
    }
  }
  scan(path.join(__dirname,'..'));
  assert.ok(checked>100,`Too few UI translation calls inspected: ${checked}`);
});

test('dynamic macro, SQL history and license category keys exist in every locale',()=>{
  const macro=fs.readFileSync(path.join(__dirname,'../macro-tab.js'),'utf8');
  const history=fs.readFileSync(path.join(__dirname,'../../src-tauri/src/query_history.rs'),'utf8');
  const about=fs.readFileSync(path.join(__dirname,'../about.js'),'utf8');
  const keys=[];
  for(const [name,prefix,minimum] of [['executionErrors','macro_error_',17],['statuses','macro_status_',6],['stages','macro_stage_',11],['errors','macro_error_',26]]) {
    const match=macro.match(new RegExp(`(?:const |,\\s*)${name}=new Set\\(\\[([^\\]]+)\\]\\)`));
    assert.ok(match,`Missing dynamic set ${name}`);
    const values=[...match[1].matchAll(/"([^"]+)"/g)].map(m=>m[1]);
    assert.ok(values.length>=minimum,`${name} extraction is incomplete`);
    keys.push(...values.map(value=>prefix+value));
    if(name==='stages') {
      const runner=fs.readFileSync(path.join(__dirname,'../../core/src/macro_runner.rs'),'utf8');
      const stored=fs.readFileSync(path.join(__dirname,'../../core/src/macro_history.rs'),'utf8');
      const generated=[...runner.matchAll(/RunStatus::(?:Running|Failed|Skipped),\s*"([A-Z]+)"/g),...runner.matchAll(/\(RunStatus::(?:Skipped|Succeeded),\s*"([A-Z]+)"\)/g),...runner.matchAll(/\},\s*"([A-Z]+)",/g)].map(m=>m[1]);
      assert.ok(generated.length>=10,'Macro stage extraction is incomplete');
      assert.match(stored,/'running', 'starting'/);
      for(const stage of ['starting',...generated]) assert.ok(values.includes(stage),`Missing macro stage: ${stage}`);
    }
  }
  const variants=/pub enum ExecutionKind\s*\{([^}]+)\}/.exec(history);
  assert.ok(variants,'Missing SQL history kind enum');
  const kinds=[...variants[1].matchAll(/\b([A-Z][A-Za-z]*)\s*,/g)].map(m=>m[1].toLowerCase());
  assert.ok(kinds.length>=6,'SQL history kind extraction is incomplete');
  keys.push(...kinds.map(kind=>'sql_history_'+kind));
  const categories=/const categoryOrder\s*=\s*\[([^\]]+)\]/.exec(about);
  assert.ok(categories,'Missing license categories');
  const groups=[...categories[1].matchAll(/"([^"]+)"/g)].map(m=>m[1]);
  assert.ok(groups.length>=3,'License category extraction is incomplete');
  keys.push(...groups.map(group=>'license_group_'+group));
  for(const language of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    const catalog=require('../locales/'+language+'.json');
    for(const key of keys) assert.ok(typeof catalog[key]==='string' && catalog[key].trim(),`${language}: ${key}`);
  }
});

test('Japanese static accessible labels, tooltips and placeholders declare translation keys',()=>{
  const html=fs.readFileSync(path.join(__dirname,'../index.html'),'utf8');
  const catalog=require('../locales/ja.json');
  let checked=0;
  for(const [tag] of html.matchAll(/<[^>]+>/g)) {
    for(const [attribute,keyAttribute] of [['title','data-i18n-title'],['aria-label','data-i18n-aria'],['placeholder','data-i18n-placeholder']]) {
      const value=new RegExp(`(?:^|\\s)${attribute}="([^"]*)"`).exec(tag);
      if(!value || !/[\u3040-\u30ff\u4e00-\u9fff]/u.test(value[1])) continue;
      const key=new RegExp(`(?:^|\\s)${keyAttribute}="([^"]+)"`).exec(tag);
      assert.ok(key,`${attribute}: ${value[1]}`);
      assert.ok(Object.hasOwn(catalog,key[1]),`${attribute}: unknown key ${key[1]}`);
      checked++;
    }
  }
  assert.ok(checked>20,`Too few translated attributes found: ${checked}`);
});

test('long English interface strings are not accidentally copied into other language catalogs', () => {
  const english = require('../locales/en.json');
  // Add reviewed language/key pairs here if a future technical term must remain
  // identical. Short common words and product names are intentionally excluded.
  const reviewedIdentical = new Set();
  for (const language of ['zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    const catalog = require('../locales/' + language + '.json');
    for (const [key, text] of Object.entries(english)) {
      if (text.length < 18 || !/[A-Za-z]{3}/.test(text)) continue;
      if (reviewedIdentical.has(`${language}/${key}`)) continue;
      assert.notEqual(catalog[key], text, `${language}/${key} matches English; translate or document a reviewed exception`);
    }
  }
});

test('bulk translation CSV round trips and rejects placeholder damage without changing files', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'veqsql-locale-'));
  try {
    fs.mkdirSync(path.join(root, 'scripts'), {recursive:true});
    fs.mkdirSync(path.join(root, 'ui'), {recursive:true});
    fs.mkdirSync(path.join(root, 'core/src'), {recursive:true});
    fs.mkdirSync(path.join(root, 'src-tauri/src'), {recursive:true});
    fs.copyFileSync(path.join(__dirname, '../../scripts/manage-locales.cjs'), path.join(root, 'scripts/manage-locales.cjs'));
    fs.copyFileSync(path.join(__dirname, '../../scripts/generate-export-locales.cjs'), path.join(root, 'scripts/generate-export-locales.cjs'));
    fs.copyFileSync(path.join(__dirname, '../../scripts/generate-profile-locales.cjs'), path.join(root, 'scripts/generate-profile-locales.cjs'));
    fs.mkdirSync(path.join(root, 'ui/locales'));
    for (const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
      fs.copyFileSync(path.join(__dirname, '../locales', lang + '.json'), path.join(root, 'ui/locales', lang + '.json'));
    }
    const run = (...args) => spawnSync(process.execPath, [path.join(root, 'scripts/manage-locales.cjs'), ...args], {encoding:'utf8'});
    const csv = path.join(root, 'work.csv');
    assert.equal(run('export', csv).status, 0);
    assert.equal(run('import', csv).status, 0);
    const target = path.join(root, 'ui/locales/zh-CN.json');
    const before = fs.readFileSync(target, 'utf8');
    const original = JSON.parse(before).review_preview_sample;
    const split = path.join(root, 'per-language');
    assert.equal(run('export-languages', split).status, 0);
    assert.equal(fs.readdirSync(split).length, 10);
    assert.notEqual(run('export-languages', split).status, 0);
    const splitCsv = path.join(split, 'zh-CN.csv');
    assert.equal(run('import-language', splitCsv, 'zh-CN').status, 0);
    const splitContent = fs.readFileSync(splitCsv, 'utf8');
    fs.writeFileSync(splitCsv, splitContent.replace(original, '???'), 'utf8');
    const damaged = run('import-language', splitCsv, 'zh-CN');
    assert.notEqual(damaged.status, 0);
    assert.match(damaged.stderr, /Possible encoding damage: zh-CN\/review_preview_sample/);
    assert.equal(fs.readFileSync(target, 'utf8'), before);
    fs.writeFileSync(splitCsv, splitContent.replace(original, '\uFFFD'), 'utf8');
    assert.notEqual(run('import-language', splitCsv, 'zh-CN').status, 0);
    assert.equal(fs.readFileSync(target, 'utf8'), before);
    fs.writeFileSync(splitCsv, splitContent.replace(original, original.replace('{shown}', '{wrong}')), 'utf8');
    assert.notEqual(run('import-language', splitCsv, 'zh-CN').status, 0);
    assert.equal(fs.readFileSync(target, 'utf8'), before);
    const contents = fs.readFileSync(csv, 'utf8');
    assert.ok(contents.includes(original));
    fs.writeFileSync(csv, contents.replace(original, ''), 'utf8');
    assert.equal(run('import', csv).status, 0);
    assert.equal(JSON.parse(fs.readFileSync(target, 'utf8')).review_preview_sample, original);
    const withoutRow = contents.replace(/^"review_preview_sample",[^\r\n]*\r?\n/m, '');
    assert.notEqual(withoutRow, contents);
    fs.writeFileSync(csv, withoutRow, 'utf8');
    assert.equal(run('import', csv).status, 0);
    assert.equal(JSON.parse(fs.readFileSync(target, 'utf8')).review_preview_sample, original);
    fs.writeFileSync(csv, contents.replace(original, original.replace('{shown}', '{wrong}')), 'utf8');
    const rejected = run('import', csv);
    assert.notEqual(rejected.status, 0);
    assert.match(rejected.stderr, /Placeholder mismatch/);
    assert.equal(fs.readFileSync(target, 'utf8'), before);
    const incomplete = JSON.parse(before);
    delete incomplete.review_preview_sample;
    fs.writeFileSync(target, JSON.stringify(incomplete), 'utf8');
    assert.notEqual(run('build', '--strict').status, 0);
    assert.equal(run('build').status, 0);
    fs.writeFileSync(target, before, 'utf8');
    for (const lang of ['ja','en']) {
      const file = path.join(root, 'ui/locales', lang + '.json');
      const catalog = JSON.parse(fs.readFileSync(file, 'utf8'));
      const existing = Object.keys(catalog).find(key => /^legacy_[0-9a-f]{12}$/.test(key));
      catalog.legacy_ffffffffffff = catalog[existing];
      fs.writeFileSync(file, JSON.stringify(catalog), 'utf8');
    }
    const duplicate = run('build', '--strict');
    assert.notEqual(duplicate.status, 0);
    assert.match(duplicate.stderr, /Duplicate legacy source/);
    for (const lang of ['ja','en']) {
      const file = path.join(root, 'ui/locales', lang + '.json');
      const catalog = JSON.parse(fs.readFileSync(file, 'utf8'));
      delete catalog.legacy_ffffffffffff;
      if (lang === 'en') catalog.row_count = catalog.row_count.replace('{count}', '');
      fs.writeFileSync(file, JSON.stringify(catalog), 'utf8');
    }
    const badSource = run('build', '--strict');
    assert.notEqual(badSource.status, 0);
    assert.match(badSource.stderr, /Source placeholder mismatch: row_count/);
  } finally {
    removeTemporaryTree(root);
  }
});

test('generated runtime catalogs match every language file', () => {
  const generated = require('../locales/catalogs.js');
  for (const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    const json = JSON.parse(fs.readFileSync(path.join(__dirname, '../locales', lang + '.json'), 'utf8'));
    assert.deepEqual(generated[lang], json, `Generated runtime catalog is stale: ${lang}`);
  }
  const check = spawnSync(process.execPath, [path.join(__dirname, '../../scripts/generate-export-locales.cjs'), '--check'], {encoding:'utf8'});
  assert.equal(check.status, 0, check.stderr);
  const profileCheck = spawnSync(process.execPath, [path.join(__dirname, '../../scripts/generate-profile-locales.cjs'), '--check'], {encoding:'utf8'});
  assert.equal(profileCheck.status, 0, profileCheck.stderr);
});

test('native string candidate audit reports untranslated literals but skips known ones', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'veqsql-i18n-audit-'));
  try {
    const output = path.join(root, 'candidates.csv');
    const run = spawnSync(process.execPath, [path.join(__dirname, '../../scripts/audit-native-i18n.cjs'), output], {encoding:'utf8'});
    assert.equal(run.status, 0, run.stderr);
    const report = fs.readFileSync(output, 'utf8');
    assert.match(report, /^\uFEFF"source","line","hint","candidate"/);
    assert.doesNotMatch(report, /"未接続です"/);
    const coreReport = path.join(root, 'core.csv');
    const coreRun = spawnSync(process.execPath, [path.join(__dirname, '../../scripts/audit-native-i18n.cjs'), coreReport, '--core'], {encoding:'utf8'});
    assert.equal(coreRun.status, 0, coreRun.stderr);
    const coreText = fs.readFileSync(coreReport, 'utf8');
    assert.match(coreText, /"core\/src\//);
    assert.match(coreText, /"possible-prefixed-match","比較ではMySQL・MariaDBの実行可能コメントを含むSQLを再実行できません"/);
    assert.match(coreText, /"dynamic-review","PostgreSQLのセッション設定に失敗しました: \{e\}"/);
  } finally { removeTemporaryTree(root); }
});

test('translated macro help preserves the original executable examples', () => {
  const locales = path.join(__dirname, '../locales');
  const en = JSON.parse(fs.readFileSync(path.join(locales, 'en.json'), 'utf8'));
  const main = en.macro_help_text.slice(en.macro_help_text.indexOf('veqsql-macro 2'), en.macro_help_text.indexOf('\n\nsave rows into'));
  const examples = en.macro_help_import_examples.split('\n\n').slice(0,2)
    .map(part => part.slice(part.indexOf('veqsql-macro 2')));
  for (const lang of ['zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    const data = JSON.parse(fs.readFileSync(path.join(locales, lang + '.json'), 'utf8'));
    assert.ok(data.macro_help_text.includes(main), lang);
    for (const example of examples) assert.ok(data.macro_help_import_examples.includes(example), lang);
  }
});
test('script audit flags probable cross-language mixups without treating technical names as errors', () => {
  const {scan}=require('../../scripts/audit-locale-scripts.cjs');
  const findings=scan('pt-BR',{translated:'Não há resultados.',wrong:'तुलना करने के लिए कोई परिणाम नहीं हैं।',technical:'SQL / HTML / Excel'});
  assert.deepEqual(findings.map(({key,script})=>({key,script})),[{key:'wrong',script:'devanagari'}]);
  assert.equal(scan('hi',{valid:'तुलना करने के लिए कोई परिणाम नहीं हैं।'}).length,0);
  assert.equal(scan('ar',{valid:'لا توجد نتائج للمقارنة.'}).length,0);
  // Cross-script examples remain review candidates; the audit never rewrites or rejects them.
  assert.equal(scan('en',{example:'Example: 日本語'}).length,1);
});

test('identical translation audit reports matching long strings across languages as review candidates', () => {
  const {scanIdentical}=require('../../scripts/audit-locale-scripts.cjs');
  const shared='Uma tradução suficientemente longa para revisão';
  const result=scanIdentical({ja:{item:shared},es:{item:shared,short:'SQL'},'pt-BR':{item:shared,short:'SQL'},fr:{item:'Une traduction différente pour le contrôle'}});
  assert.deepEqual(result,[{languages:['es','pt-BR'],key:'item',text:shared}]);
});

test('short English reuse is reported for review without treating shared terms as an error',()=>{
  const {scanEnglishReuse}=require('../../scripts/audit-locale-scripts.cjs');
  const findings=scanEnglishReuse({ja:{a:'状態',b:'SQL',c:'保存',d:'ポート'},en:{a:'Status',b:'SQL',c:'Save',d:'Port'},de:{a:'Status',b:'SQL',c:'Speichern',d:'Port'}});
  assert.deepEqual(findings,[{language:'de',key:'a',text:'Status'},{language:'de',key:'d',text:'Port'}]);
});

test('Japanese reuse audit identifies shared Chinese characters for human review',()=>{
  const {scanJapaneseReuse}=require('../../scripts/audit-locale-scripts.cjs');
  const findings=scanJapaneseReuse({ja:{save:'保存',query:'検索',sql:'SQL'},'zh-CN':{save:'保存',query:'搜索',sql:'SQL'}});
  assert.deepEqual(findings,[{language:'zh-CN',key:'save',text:'保存'}]);
});


test('macro help describes multiple databases and permission limits',()=>{
  for(const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']){
    const catalog=require('../locales/'+lang+'.json');
    for(const name of ['PostgreSQL','MySQL','MariaDB','SQL Server','Access','Oracle'])
      assert.ok(catalog.macro_help_text.includes(name) || (name==="SQL Server" && catalog.macro_help_text.includes("SQL-Server")),`${lang}: ${name}`);
    assert.ok(catalog.macro_db_readonly_notice.length>20,lang);
    assert.ok(catalog.macro_validation_scope.length>10,lang);
  }
});
