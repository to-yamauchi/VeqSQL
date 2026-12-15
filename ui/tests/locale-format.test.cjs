'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const format = require('../locale-format.js');

test('weekdays preserve Monday-first ordering and use the selected language', () => {
  assert.deepEqual(format.weekdays('ja'), ['月','火','水','木','金','土','日']);
  assert.deepEqual(format.weekdays('en'), ['Mon','Tue','Wed','Thu','Fri','Sat','Sun']);
  for (const locale of ['zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    const expected = new Intl.DateTimeFormat(locale, {weekday:'short', timeZone:'UTC'});
    assert.deepEqual(format.weekdays(locale),
      Array.from({length:7}, (_, i) => expected.format(new Date(Date.UTC(2025, 0, 6+i)))));
  }
});

test('country and schedule formatting use the selected locale and requested timezone', () => {
  assert.equal(format.regions('fr').of('JP'), new Intl.DisplayNames(['fr'], {type:'region'}).of('JP'));
  const seconds = Date.UTC(2025, 0, 6, 12, 34, 56) / 1000;
  for (const locale of ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi']) {
    const selected = locale === 'en' ? 'en-CA' : locale === 'ja' ? 'ja-JP' : locale;
    for (const timeZone of ['UTC','Asia/Tokyo','America/New_York']) {
      const expected = new Intl.DateTimeFormat(selected, {timeZone, dateStyle:'short', timeStyle:'medium'}).format(new Date(seconds*1000));
      assert.equal(format.scheduledTime(seconds, locale, timeZone), expected, `${locale} ${timeZone}`);
    }
    assert.notEqual(format.scheduledTime(seconds, locale, 'UTC'),format.scheduledTime(seconds, locale, 'Asia/Tokyo'),locale);
  }
  assert.equal(format.scheduledTime(seconds, 'en', 'invalid-zone'), new Date(seconds*1000).toISOString());
});
