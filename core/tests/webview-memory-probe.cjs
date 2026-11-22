// Diagnostic-only CDP client: reads memory counters / captures a heap snapshot.
// It only reads fixed diagnostic counters; it never invokes app commands or operates the UI.
const fs = require('node:fs');
const path = require('node:path');
const [portText, directory, label, mode = 'sample'] = process.argv.slice(2);
if (!/^\d+$/.test(portText || '') || !directory || !/^[a-z0-9-]+$/.test(label || '') || !['sample','gc','snapshot'].includes(mode)) {
  throw new Error('Usage: node webview-memory-probe.cjs PORT EVIDENCE_DIRECTORY LABEL [sample|gc|snapshot]');
}
(async () => {
  const pages = await (await fetch(`http://127.0.0.1:${Number(portText)}/json/list`)).json();
  const targets = pages.filter(p => p.type === 'page' && p.url === 'http://tauri.localhost/');
  if (targets.length !== 1) throw new Error('Expected exactly one isolated Tauri page');
  const target = new URL(targets[0].webSocketDebuggerUrl);
  if (target.hostname !== '127.0.0.1') throw new Error('Diagnostic target must be local');
  fs.mkdirSync(directory, {recursive:true});
  const socket = new WebSocket(target.href), pending = new Map(), logs = []; let nextId = 0, snapshotFile;
  socket.addEventListener('message', event => {
    const message = JSON.parse(String(event.data));
    if(message.method === 'Log.entryAdded' && logs.length < 30) {
      const entry = message.params.entry;
      logs.push({source:entry.source,level:entry.level,text:entry.text.slice(0,700)});
    }
    if (message.method === 'HeapProfiler.addHeapSnapshotChunk' && snapshotFile !== undefined) fs.writeSync(snapshotFile, message.params.chunk);
    const waiter = pending.get(message.id);
    if (waiter) {pending.delete(message.id); clearTimeout(waiter.timer); message.error ? waiter.reject(new Error(JSON.stringify(message.error))) : waiter.resolve(message.result);}
  });
  await new Promise((resolve,reject) => {socket.addEventListener('open',resolve,{once:true});socket.addEventListener('error',reject,{once:true});});
  const call = (method, params={}) => new Promise((resolve,reject) => {
    const id = ++nextId, timer = setTimeout(() => {pending.delete(id); reject(new Error(`Timed out: ${method}`));},60000);
    pending.set(id,{resolve,reject,timer});socket.send(JSON.stringify({id,method,params}));
  });
  try {
    await call('Log.enable');
    const before = await call('Runtime.getHeapUsage');
    if (mode !== 'sample') await call('HeapProfiler.collectGarbage');
    const heap = await call('Runtime.getHeapUsage'), dom = await call('Memory.getDOMCounters');
    const counters = await call('Runtime.evaluate', {expression: 'JSON.stringify({tabs:S.tabs.length,retainedRows:S.tabs.reduce((n,t)=>n+t.outcomes.reduce((m,o)=>m+(o.result?.rows?.length||0),0),0),comparisonPairs:evidence.pairs.length,callbacks:window.__TAURI_INTERNALS__.callbacks.size})',returnByValue:true});
    if(counters.exceptionDetails) throw new Error('Application diagnostic counters unavailable');
    const app = JSON.parse(counters.result.value);
    if (mode === 'snapshot') {
      snapshotFile = fs.openSync(path.join(directory,`${label}.heapsnapshot`),'wx');
      await call('HeapProfiler.takeHeapSnapshot',{reportProgress:false});
    }
    const sample={label,mode,time:new Date().toISOString(),before,heap,dom,app,logs};
    fs.appendFileSync(path.join(directory,'heap-samples.jsonl'),JSON.stringify(sample)+'\n');
    console.log(JSON.stringify(sample));
  } finally {if(snapshotFile !== undefined) fs.closeSync(snapshotFile);socket.close();}
})().catch(error => {console.error(error);process.exitCode=1;});
