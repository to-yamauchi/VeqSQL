'use strict';
// Audit draft catalogs without changing the languages available to users.
const fs = require('node:fs');
const path = require('node:path');
const read = code => JSON.parse(fs.readFileSync(path.join(__dirname, '../ui/locales', code + '.json'), 'utf8').replace(/^\uFEFF/, ''));
const english = read('en');
const keys = new Set(Object.keys(read('ja')));
const expected = ['zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
const strict = process.argv.includes('--strict');
let invalid = false;
for (const locale of expected) {
  const entries = read(locale);
  if (!entries || typeof entries !== 'object') { console.error(`${locale}: missing catalog`); invalid = true; continue; }
  let complete = 0;
  for (const [key, text] of Object.entries(entries)) {
    if (!keys.has(key) || typeof text !== 'string' || !text.trim()) { console.error(`${locale}: invalid ${key}`); invalid = true; continue; }
    const params = value => [...value.matchAll(/\{([A-Za-z_][A-Za-z_0-9]*)\}/g)].map(m => m[1]).sort().join(',');
    if (params(text) !== params(english[key])) { console.error(`${locale}: placeholders differ for ${key}`); invalid = true; continue; }
    complete++;
  }
  console.log(`${locale}: ${complete}/${keys.size} translated; ${keys.size-complete} pending`);
  if (strict && complete !== keys.size) invalid = true;
}
if (invalid) process.exitCode = 1;
