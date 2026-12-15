const test = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const vm = require('node:vm');

const app = readFileSync(require.resolve('../app.js'), 'utf8');
const settings = app.slice(app.indexOf('function normalizeReviewLimit('), app.indexOf('function setLanguage('));

test('review limit settings persist validated presets and recover from invalid data', () => {
  const controls = new Map();
  const $ = id => {
    if (!controls.has(id)) controls.set(id, { showModal() {}, close() {}, reportValidity() {} });
    return controls.get(id);
  };
  let saved = null;
  let savedPolicy = null;
  let savedAutomatic = null;
  const context = vm.createContext({ $, store: {
    get: key => key === 'writeReviewLimit' ? saved : key === 'automaticWriteComparison' ? savedAutomatic : savedPolicy,
    set: (key, value) => { if (key === 'writeReviewLimit') saved = value; else if (key === 'automaticWriteComparison') savedAutomatic = value; else savedPolicy = value; },
  } });
  vm.runInContext(settings, context);
  const open = () => $('#btnSettings').onclick();
  const submit = () => $('#settingsForm').onsubmit({ preventDefault() {} });
  for (const invalid of ['{', '-1', '0', '1000001', '1e99', '"10000"', '[]', null]) {
    saved = invalid;
    vm.runInContext('currentReviewLimit = storedReviewLimit();', context);
    open();
    assert.equal($('#reviewLimit').value, '5000');
  }
  $('#reviewLimit').value = 'unlimited';
  submit();
  assert.equal(context.storedReviewLimit(), 'unlimited');
  $('#reviewLimit').value = 'custom';
  $('#reviewLimit').onchange();
  assert.equal($('#reviewLimitCustom').disabled, false);
  $('#reviewLimitCustom').valueAsNumber = 12500;
  submit();
  open();
  assert.equal($('#reviewLimit').value, 'custom');
  assert.equal($('#reviewLimitCustom').value, 12500);
  assert.equal(context.storedUnverifiedWritePolicy(), false);
  assert.equal(context.storedAutomaticWriteComparison(), true);
  $('#automaticWriteComparison').checked = false;
  submit();
  assert.equal(context.storedAutomaticWriteComparison(), false);
  $('#rejectUnverifiedWrites').checked = true;
  submit();
  assert.equal(savedPolicy, 'true');
  open();
  assert.equal($('#rejectUnverifiedWrites').checked, true);
  savedPolicy = 'invalid';
  assert.equal(context.storedUnverifiedWritePolicy(), true);
});
