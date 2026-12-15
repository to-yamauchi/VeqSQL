"use strict";
// Pure, bounded completion rules; no SQL, file or OS operation is performed.
(() => {
  const keywords = ["veqsql-macro", "macro", "use connection", "query", "with", "if", "else", "end", "for", "in", "and", "or", "try", "catch", "command", "command_stdout", "command_stderr", "log", "error log file", "load csv", "load excel", "encoding", "delimiter", "headers", "types", "sheet", "range", "replace", "add column", "save", "into", "compare", "key", "with previous", "export excel", "from", "today", "now", "true", "false", "null", "date", "datetime", "decimal"];
  function scan(text) {
    let state="code", escape=false, masked="";
    for(let i=0;i<text.length;i++) {
      const c=text[i], n=text[i+1];
      if(state==="line") { if(c==='\n') {state="code";masked+='\n';} else masked+=' '; continue; }
      if(state==="block") { if(c==='*'&&n==='/'){masked+='  ';i++;state="code";} else masked+=c==='\n'?'\n':' '; continue; }
      if(state==="string") {
        masked+=c==='\n'?'\n':' ';
        if(escape) escape=false; else if(c==='\\') escape=true; else if(c==='"') state="code";
        continue;
      }
      if(c==='"') {state="string";masked+=' ';}
      else if((c==='-'&&n==='-')||(c==='/'&&n==='/')) {state="line";masked+='  ';i++;}
      else if(c==='/'&&n==='*') {state="block";masked+='  ';i++;}
      else masked+=c;
    }
    return {state,masked};
  }
  function context(source,cursor) {
    const before=source.slice(0,cursor), {state,masked}=scan(before);
    if(state==='line'||state==='block')return null;
    if(state==='string') {
      const line=before.slice(before.lastIndexOf('\n')+1);
      const match=/(?:\bquery|\bconnection)\s+"((?:\\.|[^"\\])*)$/iu.exec(line);
      if(!match)return null;
      const legacy=/^\s*veqsql-macro\s+1\s*$/m.test(masked);
      let prefix; try {prefix=legacy ? match[1] : JSON.parse('"'+match[1]+'"');} catch {return null;}
      return {type:/\bconnection\s+"/iu.test(match[0])?'connection':'query',prefix,raw:match[1],legacy};
    }
    const match=/[\p{L}\p{N}_]*$/u.exec(masked), prefix=match?.[0]||'';
    // A bare property needs result schema, which is not available statically.
    if(masked.slice(0,masked.length-prefix.length).endsWith('.'))return null;
    const names=[];
    for(const m of masked.matchAll(/(?:^|\n)\s*([\p{L}_][\p{L}\p{N}_]*)\s*=/gu))names.push(m[1]);
    for(const m of masked.matchAll(/(?:^|\n)\s*for\s+([\p{L}_][\p{L}\p{N}_]*)\s+in\b/giu))names.push(m[1]);
    return {type:'code',prefix,names};
  }
  function candidates(source,cursor,{queries=[],connections=[],force=false}={}) {
    const ctx=context(source,cursor); if(!ctx||(!force&&!ctx.prefix))return [];
    const names=ctx.type==='code' ? [...keywords,...ctx.names] : ctx.type==='query' ? queries : connections;
    const seen=new Set(), lower=ctx.prefix.toLocaleLowerCase();
    return names.map(x=>typeof x==='string'?{name:x}:x)
      .filter(x=>x&&typeof x.name==='string'&&x.name.length<=256&&!/[\x00-\x1f\x7f]/.test(x.name)&&(!ctx.legacy||!x.name.includes('"'))&&x.name.toLocaleLowerCase().startsWith(lower))
      .filter(x=>{if(seen.has(x.name))return false;seen.add(x.name);return true;}).slice(0,50).map(item=>{
        const label=item.name;
        if(ctx.type==='code')return {label,kind:'macro',replaceLength:ctx.prefix.length,insertText:label};
        const quoted=ctx.legacy ? label : JSON.stringify(label).slice(1,-1);
        return {label,detail:typeof item.detail==='string'?item.detail:'',kind:'macro',replaceLength:ctx.raw.length,insertText:quoted+(source[cursor]==='"'?'':'"')};
      });
  }
  // Only show a default when it can be determined unambiguously from code;
  // comments and malformed or incomplete strings must not invent a target.
  function defaultConnection(source) {
    const lines=source.split('\n'), masks=scan(source).masked.split('\n'), names=[];
    for(let i=0;i<lines.length;i++) {
      if(!/^\s*use\s+connection\s+/iu.test(masks[i])) continue;
      const match=/^\s*use\s+connection\s+("(?:\\.|[^"\\])*")/iu.exec(lines[i]);
      if(!match || masks[i].slice(match[0].length).trim()) return '';
      try { const name=JSON.parse(match[1]); if(typeof name!=='string'||!name) return ''; names.push(name); }
      catch { return ''; }
    }
    return names.length===1 ? names[0] : '';
  }
  const api={context,candidates,defaultConnection};
  if(typeof module!=='undefined'&&module.exports)module.exports=api;
  if(typeof globalThis!=='undefined')globalThis.VeqSqlMacroCompletion=api;
})();
