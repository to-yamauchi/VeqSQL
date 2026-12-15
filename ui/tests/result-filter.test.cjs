"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const {predicate, build, append} = require("../result-filter.js");

test("generates quoted, typed conditions without executing cell content", () => {
  assert.equal(predicate('顧客"名', {t:"Text",v:"O'Reilly"}, "postgres"), '"顧客""名" = \'O\'\'Reilly\'');
  assert.equal(predicate("名]前", {t:"Text",v:"大阪"}, "mssql"), "[名]]前] = N'大阪'");
  assert.equal(predicate("x", {t:"Null"}, "sqlite"), '"x" IS NULL');
  assert.equal(predicate("large", {t:"Int",v:"9007199254740993"}, "sqlite"), '"large" = 9007199254740993');
  assert.equal(predicate("x", {t:"Bool",v:true}, "postgres"), '"x" = TRUE');
  assert.throws(() => predicate("x", {t:"Text",v:"a\\b"}, "mysql"));
  assert.throws(() => predicate("x", {t:"Bytes",v:3}, "sqlite"));
  assert.throws(() => predicate("x]", {t:"Text",v:"x"}, "access"));
  assert.throws(() => predicate("x\\`", {t:"Text",v:"x"}, "mysql"));
});

test("wraps the original SQL and retains comments, and clearing restores it", () => {
  const sql="SELECT id FROM t; -- note", masked="SELECT id FROM t;        ";
  assert.equal(build(sql,masked,'"id" = 1'), 'SELECT * FROM (\nSELECT id FROM t -- note\n) veqsql_filter WHERE (\n"id" = 1\n)');
  assert.equal(build(sql,masked," "),sql);
  assert.equal(append("x = 1 OR x = 2",'"id" = 3'),'(x = 1 OR x = 2) AND ("id" = 3)');
  assert.equal(append("WHERE x = 1",'"id" = 3'),'(x = 1) AND ("id" = 3)');
});

test("SQLite re-query filters database rows and treats selected text as data", () => {
  const {DatabaseSync}=require('node:sqlite');
  const db=new DatabaseSync(':memory:');
  try {
    db.exec("CREATE TABLE t(id INTEGER, name TEXT); INSERT INTO t VALUES(1, 'O''Reilly'), (2, 'other'), (3, NULL)");
    const source='SELECT id, name FROM t WHERE id > :min ORDER BY id;';
    const where=predicate('name',{t:'Text',v:"O'Reilly"},'sqlite');
    const sql=build(source,source,where);
    const rows=db.prepare(sql).all({':min':0});
    assert.deepEqual(rows.map(r=>r.id),[1]);
    const injection=predicate('name',{t:'Text',v:"' OR 1=1 --"},'sqlite');
    assert.equal(db.prepare(build(source,source,injection)).all({':min':0}).length,0);
    assert.deepEqual(db.prepare(build(source,source,predicate('name',{t:'Null'},'sqlite'))).all({':min':0}).map(r=>r.id),[3]);
    assert.equal(db.prepare(source).all({':min':0}).length,3);
  } finally { db.close(); }
});


test("filters cached typed values, grouping and NULL", () => {
  const {filterRows}=require('../result-filter.js');
  const rows=[[{t:'Int',v:1},{t:'Text',v:"O'Reilly"}],[{t:'Int',v:2},{t:'Null'}],[{t:'Int',v:3},{t:'Text',v:'open'}]];
  assert.deepEqual(filterRows(['id','name'],rows,`("id" >= 2 AND "name" IS NULL) OR "name" = 'O''Reilly'`),[rows[0],rows[1]]);
  assert.deepEqual(filterRows(['id','name'],rows,`name LIKE 'op%'`),[rows[2]]);
  assert.equal(filterRows(['id','name'],rows,''),rows);
  assert.throws(()=>filterRows(['id','name'],rows,'id = 1; DELETE FROM t'));
  assert.throws(()=>filterRows(['id','id'],rows,'id = 1'));
});


test("condition editor starts closed and can be opened and closed", () => {
  const fs=require('node:fs'), path=require('node:path'), vm=require('node:vm');
  const html=fs.readFileSync(path.join(__dirname,'../index.html'),'utf8');
  assert.match(html, /id="resultWhereToggle"[^>]*aria-expanded="false"/);
  assert.match(html, /id="resultWhereEditor"[^>]*hidden/);
  const source=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8');
  const editor={hidden:true}, toggle={setAttribute(k,v){this[k]=v;}}, bar={classList:{toggle(k,v){this[k]=v;}}};
  const context=vm.createContext({$:id=>({'#resultWhereEditor':editor,'#resultWhereToggle':toggle,'#resultWhereBar':bar})[id]});
  const start=source.indexOf('function setResultWhereOpen('), end=source.indexOf('\naddEventListener(',start);
  vm.runInContext(source.slice(start,end),context);
  toggle.onclick(); assert.equal(editor.hidden,false); assert.equal(toggle['aria-expanded'],'true'); assert.equal(bar.classList['is-open'],true);
  toggle.onclick(); assert.equal(editor.hidden,true); assert.equal(toggle['aria-expanded'],'false'); assert.equal(bar.classList['is-open'],false);
});
