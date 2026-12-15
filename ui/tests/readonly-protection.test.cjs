const test=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const vm=require('node:vm');
function fixture(){
  const notice={textContent:'',classList:{toggle(name,hidden){this.hidden=hidden;}}};
  const context=vm.createContext({$:()=>notice,VeqSqlLocaleCatalogs:require('../locales/catalogs.js')});
  vm.runInContext(fs.readFileSync(path.join(__dirname,'../i18n.js'),'utf8'),context);
  const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  vm.runInContext(source.slice(source.indexOf('function isBestEffortReadOnly('),source.indexOf('function renderChrome(')),context);
  return {context,notice};
}
test('読み取り専用のDB側保護とベストエフォートを日英で区別する',()=>{
  const {context:c}=fixture();
  for(const kind of ['mssql','odbc','access','oracle'])assert.match(c.readOnlyProtectionNotice({kind,read_only:true}),/ベストエフォート/);
  for(const kind of ['sqlite','postgres','mysql'])assert.match(c.readOnlyProtectionNotice({kind,read_only:true}),/DB側の設定/);
  vm.runInContext('SafeSqlI18n.setLanguage("en")',c);
  assert.match(c.readOnlyProtectionNotice({kind:'mssql',read_only:true}),/best effort/);
  assert.match(c.readOnlyProtectionNotice({kind:'postgres',read_only:true}),/database settings/);
});
test('設定OFFや接続変更後は保護案内を隠し、値をHTMLとして挿入しない',()=>{
  const {context:c,notice}=fixture();
  c.updateReadOnlyProtectionNotice({kind:'odbc',read_only:true});assert.equal(notice.classList.hidden,false);
  c.updateReadOnlyProtectionNotice({kind:'odbc',read_only:false});assert.equal(notice.textContent,'');assert.equal(notice.classList.hidden,true);
  c.updateReadOnlyProtectionNotice(null);assert.equal(notice.classList.hidden,true);
  assert.equal(Object.hasOwn(notice,'innerHTML'),false);
});

test('read-only notice includes the SELECT function side-effect warning in every language',()=>{
  const {context:c}=fixture();
  for(const lang of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    vm.runInContext(`SafeSqlI18n.setLanguage(${JSON.stringify(lang)})`,c);
    const warning=vm.runInContext('SafeSqlI18n.translate("macro_db_readonly_notice")',c);
    assert.ok(c.readOnlyProtectionNotice({kind:'postgres',read_only:true}).includes(warning),lang);
    assert.equal(c.readOnlyProtectionNotice({kind:'postgres',read_only:false}),'');
  }
});


test("result safety notices are placed in the status bar and preserve their full text", () => {
  const fs=require('node:fs'), path=require('node:path');
  const html=fs.readFileSync(path.join(__dirname,'../index.html'),'utf8');
  const footer=html.slice(html.indexOf('<footer class="status">'),html.indexOf('</footer>'));
  for (const id of ['readOnlyProtectionNotice','resultRunNotice','resultSourceNotice','tlsWarning']) {
    assert.match(footer,new RegExp(`id="${id}"`));
    assert.equal(html.indexOf(`id="${id}"`),html.lastIndexOf(`id="${id}"`));
  }
  const {context:c,notice}=fixture();
  c.updateReadOnlyProtectionNotice({kind:'sqlite',read_only:true});
  assert.equal(notice.title,notice.textContent); assert.ok(notice.title.length>0);
});
