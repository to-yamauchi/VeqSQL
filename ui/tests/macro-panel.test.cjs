const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const source = fs.readFileSync(require('node:path').join(__dirname, '../macro-panel.js'), 'utf8');

function openPanel(storage) {
  const panel = { hidden: false };
  const button = { attributes: {}, setAttribute(k,v) { this.attributes[k]=v; }, addEventListener(_,fn) { this.click=fn; } };
  const classes = new Set();
  const app = { classList: { toggle(name,on) { on ? classes.add(name) : classes.delete(name); } } };
  const document = { getElementById: id => id === 'macroPanel' ? panel : button, querySelector: () => app };
  vm.runInNewContext(source, { document, localStorage: storage });
  return { panel, button, classes };
}

test('panel opens by default and restores its most recent visibility', () => {
  const data = new Map();
  const storage = { getItem: k => data.get(k) ?? null, setItem: (k,v) => data.set(k,v) };
  let ui = openPanel(storage);
  assert.equal(ui.panel.hidden, false);
  assert.equal(ui.button.attributes['aria-expanded'], 'true');
  ui.button.click();
  assert.equal(ui.panel.hidden, true);
  assert.ok(ui.classes.has('macro-panel-closed'));
  ui = openPanel(storage);
  assert.equal(ui.panel.hidden, true);
  ui.button.click();
  assert.equal(openPanel(storage).panel.hidden, false);
});

test('panel remains usable when local storage is unavailable', () => {
  const ui = openPanel({getItem() {throw Error();}, setItem() {throw Error();}});
  assert.equal(ui.panel.hidden, false);
  ui.button.click();
  assert.equal(ui.panel.hidden, true);
});
