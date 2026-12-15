"use strict";
// The generated predicate is shown to the user and is never used for writes.
(() => {
  function predicate(column, value, dialect) {
    if (typeof column !== "string" || !column || /[\u0000-\u001f]/u.test(column)) throw new Error("invalid column");
    if ((dialect === "access" && column.includes("]")) || ((dialect === "mysql" || dialect === "postgres") && column.includes("\\"))) throw new Error("invalid column");
    const identifier = dialect === "mysql" ? "`" + column.replaceAll("`", "``") + "`"
      : dialect === "mssql" || dialect === "access" ? "[" + column.replaceAll("]", "]]") + "]"
      : '"' + column.replaceAll('"', '""') + '"';
    if (value?.t === "Null") return identifier + " IS NULL";
    if (value?.t === "Bool") return identifier + " = " + (dialect === "postgres" ? (value.v ? "TRUE" : "FALSE") : (value.v ? "1" : "0"));
    if (value?.t === "Int" && /^-?\d+$/.test(String(value.v))) return identifier + " = " + String(value.v);
    if (value?.t === "Float" && Number.isFinite(value.v)) return identifier + " = " + String(value.v);
    if (value?.t !== "Text" || typeof value.v !== "string" || value.v.length > 4000 || /[\u0000-\u001f\u007f]/u.test(value.v) || ((dialect === "mysql" || dialect === "postgres") && value.v.includes("\\"))) throw new Error("unsupported value");
    return identifier + " = " + (dialect === "mssql" ? "N" : "") + "'" + value.v.replaceAll("'", "''") + "'";
  }
  function build(statement, masked, condition) {
    const trimmed = condition.trim().replace(/^where\b\s*/i, "");
    if (!trimmed) return statement;
    const end = masked.search(/\s*$/);
    let source = statement;
    if (end > 0 && masked[end - 1] === ";") source = statement.slice(0, end - 1) + statement.slice(end);
    return `SELECT * FROM (\n${source}\n) veqsql_filter WHERE (\n${trimmed}\n)`;
  }
  function append(current, clause) {
    const condition = current.trim().replace(/^where\b\s*/i, "");
    return condition ? `(${condition}) AND (${clause})` : clause;
  }
  // A deliberately small SQL-like expression parser. It never executes JavaScript or SQL.
  function filterRows(columns, rows, expression) {
    const source = expression.trim().replace(/^where\b\s*/i, "");
    if (!source) return rows;
    const tokens = [];
    const re = /\s*(?:([()]|<=|>=|<>|!=|=|<|>)|("(?:[^"]|"")*"|`(?:[^`]|``)*`|\[(?:[^\]]|\]\])*\])|(N?'(?:[^']|'')*')|(-?\d+(?:\.\d+)?)|([\p{L}_][\p{L}\p{N}_$]*))/uy;
    let at = 0;
    while (at < source.length) {
      if (!source.slice(at).trim()) break;
      re.lastIndex = at; const m = re.exec(source);
      if (!m) throw new Error("Unsupported condition");
      tokens.push(m[1] ? {type:"op",value:m[1]} : m[2] ? {type:"id",value:m[2][0] === '[' ? m[2].slice(1,-1).replaceAll(']]',']') : m[2].slice(1,-1).replaceAll(m[2][0]+m[2][0],m[2][0])} : m[3] ? {type:"literal",value:m[3].replace(/^N?'/,'').slice(0,-1).replaceAll("''","'")} : m[4] ? {type:"number",value:m[4]} : {type:"word",value:m[5]});
      at = re.lastIndex;
    }
    let i=0;
    const accept = v => tokens[i]?.value.toUpperCase() === v ? (++i,true) : false;
    const expect = v => { if (!accept(v)) throw new Error("Unsupported condition"); };
    function operand() {
      const t=tokens[i++]; if (!t) throw new Error("Unsupported condition");
      if (t.type === "number") return () => /^-?\d+$/.test(t.value) ? BigInt(t.value) : Number(t.value);
      if (t.type === "literal") return () => t.value;
      if (t.type === "word" && /^(NULL|TRUE|FALSE)$/i.test(t.value)) { const v=t.value.toUpperCase(); return () => v === 'NULL' ? null : v === 'TRUE'; }
      if (t.type !== "id" && t.type !== "word") throw new Error("Unsupported condition");
      const matches=columns.map((name,index)=>name.toLowerCase()===t.value.toLowerCase()?index:-1).filter(index=>index>=0);
      if (matches.length !== 1) throw new Error("Unknown or ambiguous column: " + t.value);
      return row => { const cell=row[matches[0]]; if (!cell || cell.t === "Null") return null; if (cell.t === "Int") { try { return BigInt(cell.v); } catch { throw new Error("Unsupported value"); } } if (cell.t === "Float" || cell.t === "Bool" || cell.t === "Text") return cell.v; throw new Error("Unsupported value"); };
    }
    function comparison() {
      if (accept('(')) { const e=or(); expect(')'); return e; }
      const left=operand();
      if (accept('IS')) { const neg=accept('NOT'); expect('NULL'); return row => (left(row) === null) !== neg; }
      const op=tokens[i++]?.value?.toUpperCase();
      if (!['=','!=','<>','<','>','<=','>=','LIKE'].includes(op)) throw new Error("Unsupported condition");
      const right=operand();
      return row => { const a=left(row), b=right(row); if (a === null || b === null) return false;
        if (op === 'LIKE') { if (typeof a !== 'string' || typeof b !== 'string') return false; const pattern=b.replace(/[.*+?^${}()|[\]\\]/g,'\\$&').replaceAll('%','.*').replaceAll('_','.'); return new RegExp('^'+pattern+'$','su').test(a); }
        if ((typeof a === 'boolean' && (b === 0n || b === 1n)) || (typeof b === 'boolean' && (a === 0n || a === 1n))) { const x=Number(a), y=Number(b); return op === '=' ? x === y : op === '!=' || op === '<>' ? x !== y : false; }
        if (typeof a !== typeof b && !(typeof a === 'bigint' && typeof b === 'number') && !(typeof a === 'number' && typeof b === 'bigint')) return false;
        switch(op) { case '=': return a === b || ((typeof a === 'bigint' || typeof b === 'bigint') && a == b); case '!=': case '<>': return a != b; case '<': return a < b; case '>': return a > b; case '<=': return a <= b; case '>=': return a >= b; }
      };
    }
    function and() { let e=comparison(); while (accept('AND')) { const l=e,r=comparison(); e=row=>l(row)&&r(row); } return e; }
    function or() { let e=and(); while (accept('OR')) { const l=e,r=and(); e=row=>l(row)||r(row); } return e; }
    const evaluate=or(); if (i !== tokens.length) throw new Error("Unsupported condition");
    return rows.filter(evaluate);
  }
  const api = {predicate, build, append, filterRows};
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  if (typeof globalThis !== "undefined") globalThis.VeqSqlResultFilter = api;
})();
