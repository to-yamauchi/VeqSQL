const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
function fixture(mac=false){
 const names=['name','kind','host','port','database','database_file','user','odbc_conn_str','access_file','oracle_driver','oracle_method','oracle_host','oracle_port','oracle_service','oracle_tns_file','oracle_alias','connection_backend','default_schema'];
 const form={dataset:{},read_only:{checked:true},reset(){for(const n of names)this[n].value='';this.oracle_method.value='direct';}};for(const n of names)form[n]={value:''};form.name.value='試験';form.oracle_method.value='direct';form.connection_backend.value='direct';
 const elements={'#connSave':{dataset:{},textContent:''},'#connTest':{},'#connTestResult':{classList:{remove(){}}}};
 const dlg={open:false,showModal(){this.open=true;}};
 const c=vm.createContext({form,dlg,$:id=>elements[id],crypto:{randomUUID:()=> 'new'},T:false,syncKind(){},VeqSqlPlatform:{mac}});
 const part=(a,b)=>source.slice(source.indexOf(a),source.indexOf(b,source.indexOf(a)));
 vm.runInContext('let connDialogEpoch=0,connFormRevision=0,savingConnection=false;'+part('function connectionAttributes(','function syncKind()')+part('function openDialog(c)','\nasync function delConn(c)')+part('function connectionFormConfig()','\nform.addEventListener'),c);return{c,form};
}
test('MacでAccessをODBC不要の設定として保存・再編集する',()=>{const{c,form}=fixture(true);form.kind.value='access';form.access_file.value='/Users/test/日本語.accdb';const cfg=c.connectionFormConfig();assert.equal(c.connectionAttributes(cfg.odbc_conn_str).get('driver'),'VeqSQL Access Direct');c.openDialog(cfg);assert.equal(form.kind.value,'access');assert.equal(form.connection_backend.value,'direct');});
test('Oracle同梱接続では外部ODBCドライバー名を要求しない',()=>{const{c,form}=fixture();form.kind.value='oracle';form.user.value='user';form.oracle_host.value='localhost';form.oracle_service.value='FREEPDB1';const cfg=c.connectionFormConfig();assert.equal(c.connectionAttributes(cfg.odbc_conn_str).get('driver'),'VeqSQL Oracle Direct');c.openDialog(cfg);assert.equal(form.connection_backend.value,'direct');assert.equal(form.oracle_host.value,'localhost');});
test('Windows標準のAccess接続を維持する',()=>{const{c,form}=fixture();form.connection_backend.value='native';form.kind.value='access';form.access_file.value='C:\\data\\sample.accdb';assert.equal(c.connectionAttributes(c.connectionFormConfig().odbc_conn_str).get('driver'),'Microsoft Access Driver (*.mdb, *.accdb)');});
test('connection file chooser passes the selected language filter and retains the selected path',async()=>{
 const i18n=require('../i18n.js'),langs=['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
 const begin=source.indexOf('async function chooseConnectionFile('),end=source.indexOf('$("#chooseSqliteFile").onclick',begin);
 const calls=[],input={value:''};
 const ctx=vm.createContext({T:true,dlg:{open:true},SafeSqlI18n:i18n,$:()=>({textContent:''}),guard:fn=>fn(),invoke:async(command,args)=>{calls.push({command,...args});return '/tmp/日本語.sqlite';}});
 vm.runInContext('let connDialogEpoch=1,connFormRevision=0;'+source.slice(begin,end),ctx);
 try{for(const lang of langs){i18n.setLanguage(lang);await ctx.chooseConnectionFile('sqlite',input);const call=calls.at(-1);assert.equal(call.command,'choose_connection_file');assert.equal(call.kind,'sqlite');assert.equal(call.allFiles,i18n.translate('file_filter_all'));assert.equal(input.value,'/tmp/日本語.sqlite');}}
 finally{i18n.setLanguage('ja');}
});

test('default schema is preserved for Oracle and PostgreSQL connection editing',()=>{
 const {c,form}=fixture();
 form.kind.value='oracle';form.user.value='reader';form.oracle_host.value='localhost';form.oracle_service.value='FREEPDB1';form.default_schema.value='DATA_OWNER';
 const cfg=c.connectionFormConfig();assert.equal(cfg.default_schema,'DATA_OWNER');c.openDialog(cfg);assert.equal(form.default_schema.value,'DATA_OWNER');
 form.kind.value='postgres';form.default_schema.value='sales';assert.equal(c.connectionFormConfig().default_schema,'sales');
 form.kind.value='mysql';assert.equal(c.connectionFormConfig().default_schema,null);
});
