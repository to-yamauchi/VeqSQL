const test = require('node:test');
const assert = require('node:assert/strict');
const { split } = require('../automatic-write-results.js');
const row = (id, value) => [{t:'Int',v:id},{t:'Text',v:value}];
function fixture() {
  const before = {columns:['id','value'], rows:[row(1,'old')], truncated:false};
  const after = {columns:['id','value'], rows:[row(1,'new')], truncated:false};
  const stmt = 'UPDATE item SET value = ? WHERE id = ?';
  return {in_transaction:true, outcomes:[{status:'ok',statement:stmt,result:{columns:[],rows:[]}}, {status:'ok',statement:stmt,result:before}, {status:'ok',statement:stmt,result:after}], automatic_comparisons:[{statement:stmt,before_index:1,after_index:2,keys:[0],comparison:{before:[{counterpart:0,changed:[false,true]}],after:[{counterpart:0,changed:[false,true]}]}}]};
}
test('write comparison separates private rows from ordinary results', () => {
  const result = fixture(), out = split(result);
  assert.equal(out.outcomes.length,1); assert.equal(out.pairs.length,1);
  assert.equal(out.pairs[0].before.rows[0][1].v,'old'); assert.equal(out.pairs[0].after.rows[0][1].v,'new');
  assert.equal(result.outcomes.length,3);
});
test('no comparison keeps normal results', () => { const result=fixture(); result.automatic_comparisons=[]; assert.equal(split(result).outcomes,result.outcomes); });
test('rejects failed, cancelled, or committed executions', () => {
  for (const change of [{in_transaction:false},{cancel_requested:true},{transaction_state_uncertain:true}]) assert.throws(()=>split(Object.assign(fixture(),change)));
  const failed=fixture(); failed.outcomes[0].status='err'; assert.throws(()=>split(failed));
});
test('rejects invalid indices, columns, keys and row mapping', () => {
  for (const mutate of [r=>r.automatic_comparisons[0].before_index=0,r=>r.outcomes[2].result.columns=['other'],r=>r.automatic_comparisons[0].keys=[2],r=>r.automatic_comparisons[0].comparison.after[0].counterpart=null,r=>r.outcomes[2].result.truncated=true]) { const r=fixture(); mutate(r); assert.throws(()=>split(r)); }
});
test('several writes retain their comparison order and normal outcomes', () => {
  const one=fixture(), two=fixture();
  const result={in_transaction:true,outcomes:[one.outcomes[0],two.outcomes[0],one.outcomes[1],one.outcomes[2],two.outcomes[1],two.outcomes[2]],automatic_comparisons:[{...one.automatic_comparisons[0],before_index:2,after_index:3},{...two.automatic_comparisons[0],before_index:4,after_index:5}]};
  result.outcomes[5].result.rows[0][1].v='second';
  const splitResult=split(result);
  assert.equal(splitResult.outcomes.length,2); assert.equal(splitResult.pairs.length,2);
  assert.equal(splitResult.pairs[1].after.rows[0][1].v,'second');
});
test('accepts a deletion and rejects a non-reciprocal added row', () => {
  const deleted=fixture(); deleted.outcomes[2].result.rows=[];
  deleted.automatic_comparisons[0].comparison={before:[{counterpart:null,changed:[true,true]}],after:[]};
  assert.equal(split(deleted).pairs[0].after.rows.length,0);
  const added=fixture(); added.outcomes[2].result.rows.push(row(2,'new'));
  added.automatic_comparisons[0].comparison.after.push({counterpart:0,changed:[true,true]});
  assert.throws(()=>split(added));
});
