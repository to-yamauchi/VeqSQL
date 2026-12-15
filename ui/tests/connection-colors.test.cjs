const test = require('node:test');
const assert = require('node:assert/strict');
const colors = require('../connection-colors.js');
test('shared palette updates existing connections, custom stays independent', () => {
  colors.restore(null);
  colors.set('a','production'); colors.set('b','production'); colors.set('c','custom','#AA22EE');
  colors.setPalette({production:'#123456',test:'#abcdef',development:'#987654'});
  assert.equal(colors.get('a').color,'#123456'); assert.equal(colors.get('b').color,'#123456');
  assert.equal(colors.get('c').color,'#aa22ee');
  const saved = JSON.parse(JSON.stringify(colors.snapshot())); colors.restore(null); colors.restore(saved);
  assert.equal(colors.get('a').color,'#123456'); assert.equal(colors.get('c').color,'#aa22ee');
  colors.set('a',''); assert.equal(colors.get('a'),null); assert.equal(colors.get('b').color,'#123456');
});
test('invalid persisted or injected values do not become styles', () => {
  colors.restore({palette:{production:'red; color:red'},assignments:{x:{category:'custom',color:'red; color:red'},y:{category:'test'},z:{category:'other'}}});
  assert.equal(colors.get('x'),null); assert.equal(colors.get('z'),null); assert.equal(colors.get('y').color,colors.defaults.test);
  assert.throws(()=>colors.set('x','custom','#123; color:red'));
  assert.throws(()=>colors.setPalette({production:'#123456',test:'red',development:'#123456'}));
});
