// Prepare a self-contained direct DB adapter. Build-time networking only; no runtime downloads.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import crypto from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../src-tauri/direct-db');
const platform=process.platform==='darwin'?'mac':process.platform==='win32'?'windows':null;
if(!platform)throw Error('Direct bundle packaging currently supports Windows and macOS');
const arch=process.arch==='arm64'?'aarch64':process.arch==='x64'?'x64':null;
const key=`${platform}-${arch}`;
const runtimeSpecs=JSON.parse(fs.readFileSync(path.join(root,'runtimes.json'),'utf8'));
const spec=runtimeSpecs[key];
if(!spec)throw Error(`Unsupported runtime: ${key}`);
const cache=path.join(process.env.LOCALAPPDATA||path.join(os.homedir(),'Library','Caches'),'VeqSQL-build','direct-db');
fs.mkdirSync(cache,{recursive:true});
function run(cmd,args){const p=spawnSync(cmd,args,{stdio:'inherit',windowsHide:true});if(p.error)throw p.error;if(p.status!==0)throw Error(`${path.basename(cmd)} failed`);}
function digest(file){return crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');}
async function download(item,file){
 if(fs.existsSync(file)&&digest(file)===item.sha256)return;
 const r=await fetch(item.url);if(!r.ok)throw Error(`Download failed: HTTP ${r.status}`);
 const bytes=Buffer.from(await r.arrayBuffer());
 if(crypto.createHash('sha256').update(bytes).digest('hex')!==item.sha256)throw Error('Download SHA-256 mismatch');
 fs.writeFileSync(file,bytes);
}
function copyTree(source,destination){
 fs.mkdirSync(destination,{recursive:true});
 for(const e of fs.readdirSync(source,{withFileTypes:true})){
  const src=path.join(source,e.name),dst=path.join(destination,e.name);
  if(e.isDirectory())copyTree(src,dst);
  else if(e.isSymbolicLink()){
   const link=fs.readlinkSync(src);if(path.isAbsolute(link))throw Error('Absolute runtime symlink');
   fs.symlinkSync(link,dst);
  }else {fs.writeFileSync(dst,fs.readFileSync(src));if(platform==='mac')fs.chmodSync(dst,fs.statSync(src).mode & 0o777);}
 }
}
async function runtime(item,label){
 const archive=path.join(cache,item.file);await download(item,archive);
 const dir=path.join(cache,item.sha256.slice(0,16)+'-'+label);
 if(!fs.existsSync(path.join(dir,'.complete'))){
  fs.mkdirSync(dir,{recursive:true});
  if(item.file.endsWith('.zip')){
   // Pass filesystem paths as environment values, never interpolate them into shell code.
   const p=spawnSync('powershell.exe',['-NoProfile','-NonInteractive','-Command','Expand-Archive -LiteralPath $env:VEQSQL_ARCHIVE -DestinationPath $env:VEQSQL_EXTRACT -Force'],{stdio:'inherit',windowsHide:true,env:{...process.env,VEQSQL_ARCHIVE:archive,VEQSQL_EXTRACT:dir}});
   if(p.status!==0)throw Error('JDK/JRE extraction failed');
  }else run('tar',['-xzf',archive,'-C',dir]);
  fs.writeFileSync(path.join(dir,'.complete'),item.sha256);
 }
 const top=fs.readdirSync(dir,{withFileTypes:true}).filter(e=>e.isDirectory());if(top.length!==1)throw Error('Unexpected runtime archive');
 let home=path.join(dir,top[0].name);if(platform==='mac')home=path.join(home,'Contents','Home');return home;
}
const deps=JSON.parse(fs.readFileSync(path.join(root,'dependencies.json'),'utf8'));
for(const item of deps){const file=path.join(root,'lib',item.file);fs.mkdirSync(path.dirname(file),{recursive:true});await download(item,file);}
let jdk=process.env.JAVA_HOME;
const javac=(home)=>path.join(home,'bin',platform==='windows'?'javac.exe':'javac');
if(jdk&&fs.existsSync(javac(jdk))){const v=spawnSync(javac(jdk),['-version'],{encoding:'utf8',windowsHide:true});if(Number((v.stdout+v.stderr).match(/javac\s+(\d+)/)?.[1]||0)<17)jdk=null;}
if(!jdk||!fs.existsSync(javac(jdk)))jdk=await runtime(spec.jdk,'jdk');
const classes=path.join(cache,'classes-'+key);fs.mkdirSync(classes,{recursive:true});
run(javac(jdk),['--release','17','-encoding','UTF-8','-cp',path.join(root,'lib','*'),'-d',classes,path.join(root,'src','com','veqsql','DirectWorker.java')]);
run(path.join(jdk,'bin',platform==='windows'?'jar.exe':'jar'),['--create','--file',path.join(root,'lib','veqsql-direct.jar'),'-C',classes,'.']);
const target=process.argv.find(a=>a.startsWith('--target='))?.split('=')[1]||'';
const targetArchitectures=platform==='mac' ? (target==='universal-apple-darwin'?['aarch64','x64']:[target==='aarch64-apple-darwin'?'aarch64':target==='x86_64-apple-darwin'?'x64':arch]) : ['x64'];
const runtimeRecords=[];
for(const targetArch of targetArchitectures){
 const selected=runtimeSpecs[`${platform}-${targetArch}`].jre;
 const runtimeHome=await runtime(selected,'jre');
 const destination=platform==='mac'?path.join(root,'runtime',targetArch):path.join(root,'runtime');
 const marker=path.join(destination,'.veqsql-runtime.json');
 if(fs.existsSync(destination)&&(!fs.existsSync(marker)||JSON.parse(fs.readFileSync(marker,'utf8')).sha256!==selected.sha256))throw Error('Existing direct-db/runtime belongs to another runtime version; move it aside before rebuilding');
 if(!fs.existsSync(destination)){copyTree(runtimeHome,destination);fs.writeFileSync(marker,JSON.stringify({platform:`${platform}-${targetArch}`,...selected},null,2));}
 if(platform==='mac' && !(fs.statSync(path.join(destination,'bin','java')).mode & 0o111))throw Error('Bundled Java executable permission missing');
 runtimeRecords.push({platform:`${platform}-${targetArch}`,...selected});
}
// Runtime legal notices remain in the bundle; original JAR legal notices are also included in each JAR.
const licenses=path.join(root,'licenses');fs.mkdirSync(licenses,{recursive:true});
fs.copyFileSync(path.join(root,'dependencies.json'),path.join(licenses,'dependencies.json'));
fs.copyFileSync(path.join(root,'runtimes.json'),path.join(licenses,'runtimes.json'));
fs.writeFileSync(path.join(licenses,'NOTICE.txt'),'VeqSQL direct DB adapter\nUCanAccess / Jackcess: Apache-2.0; HSQLDB: BSD. See included component license and notice files.\nGson: Apache-2.0, see gson-LICENSE.txt.\nOracle JDBC Thin: Oracle Free Distribution, Hosting, and Use Terms and Conditions, license in JAR.\nEclipse Temurin: GPLv2 with Classpath Exception, license and legal directory in runtime.\n');
const inventory=[];
for(const entry of fs.readdirSync(path.join(root,'lib'))){if(entry.endsWith('.jar'))inventory.push({file:`lib/${entry}`,sha256:digest(path.join(root,'lib',entry))});}
fs.writeFileSync(path.join(root,'bundle-manifest.json'),JSON.stringify({platform:key,runtimes:runtimeRecords,files:inventory},null,2)+'\n');
console.log(`Prepared direct database bundle: ${key}`);
