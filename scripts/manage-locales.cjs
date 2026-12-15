'use strict';
// Export application-owned strings for bulk translation and import them safely.
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '..');
const dir = path.join(root, 'ui/locales');
const languages = ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
const read = code => JSON.parse(fs.readFileSync(path.join(dir, code + '.json'), 'utf8').replace(/^\uFEFF/, ''));
const write = (file, data) => fs.writeFileSync(file, JSON.stringify(data, null, 2) + '\n', 'utf8');
const params = text => [...new Set([...text.matchAll(/\{([A-Za-z_][A-Za-z_0-9]*)\}/g)].map(m => m[1]))].sort().join(',');
function validate(catalogs) {
  const keys = Object.keys(catalogs.ja);
  const set = new Set(keys);
  if (Object.keys(catalogs.en).length !== keys.length || keys.some(k => typeof catalogs.en[k] !== 'string' || !catalogs.en[k].trim())) throw Error('English catalog does not match Japanese catalog');
  const englishPluralKeys = new Set(['row_count','result_rows','affected_rows','retrieved_rows']);
  for (const key of keys) {
    const japanese = new Set(params(catalogs.ja[key]).split(',').filter(Boolean));
    const english = new Set(params(catalogs.en[key]).split(',').filter(Boolean));
    const missing = [...japanese].some(name => !english.has(name));
    const extra = [...english].some(name => !japanese.has(name) && !(name === 'suffix' && englishPluralKeys.has(key)));
    if (missing || extra) throw Error(`Source placeholder mismatch: ${key}`);
  }
  const legacySources = new Map();
  for (const key of keys.filter(key => /^legacy_[0-9a-f]{12}$/.test(key))) {
    const source = catalogs.ja[key];
    if (legacySources.has(source)) throw Error(`Duplicate legacy source: ${legacySources.get(source)} and ${key}`);
    legacySources.set(source, key);
  }
  for (const lang of languages) {
    for (const [key, text] of Object.entries(catalogs[lang])) {
      if (!set.has(key) || typeof text !== 'string' || !text.trim()) throw Error(`Invalid translation: ${lang}/${key}`);
      // These sequences typically indicate replacement during an encoding conversion.
      // Report the key without logging translation content or user-provided data.
      if (/\uFFFD|\?{3}/u.test(text)) throw Error(`Possible encoding damage: ${lang}/${key}`);
      // Existing Japanese and English strings have a small number of intentional
      // plural differences; additional languages follow the English placeholders.
      if (lang !== 'ja' && lang !== 'en' && params(text) !== params(catalogs.en[key])) throw Error(`Placeholder mismatch: ${lang}/${key}`);
    }
  }
  return keys;
}
function csvRead(text) {
  const rows = []; let row = [], cell = '', quoted = false, closed = false;
  text = text.replace(/^\uFEFF/, '');
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i+1] === '"') { cell += '"'; i++; }
      else if (c === '"') { quoted = false; closed = true; }
      else cell += c;
    } else if (c === '"' && cell === '' && !closed) quoted = true;
    else if (c === ',' || c === '\n' || c === '\r') {
      row.push(cell); cell = ''; closed = false;
      if (c !== ',') { rows.push(row); row = []; if (c === '\r' && text[i+1] === '\n') i++; }
    } else {
      if (closed || c === '"') throw Error('Malformed CSV');
      cell += c;
    }
  }
  if (quoted) throw Error('Unclosed CSV quote');
  if (cell !== '' || row.length || closed) { row.push(cell); rows.push(row); }
  return rows;
}
const quote = value => '"' + value.replace(/"/g, '""') + '"';
const action = process.argv[2];
const usage = 'Usage: node scripts/manage-locales.cjs export|import <file.csv> | export-languages <directory> | import-language <file.csv> <language> | build [--strict]';
if (action === '--help' || action === '-h') { console.log(usage); process.exit(0); }
try {
  const catalogs = Object.fromEntries(languages.map(lang => [lang, read(lang)]));
  const keys = validate(catalogs);
  const target = process.argv[3] && path.resolve(process.argv[3]);
  if (action === 'export-languages') {
    if (!target) throw Error('Specify a new output directory');
    fs.mkdirSync(target, {recursive: true});
    const files = languages.map(lang => path.join(target, lang + '.csv'));
    if (files.some(file => fs.existsSync(file))) throw Error('Output file already exists; choose a new directory');
    languages.forEach((lang, i) => {
      const rows = [['key', 'ja', lang], ...keys.map(key => [key, catalogs.ja[key], catalogs[lang][key] || ''])];
      fs.writeFileSync(files[i], '\uFEFF' + rows.map(row => row.map(quote).join(',')).join('\r\n') + '\r\n', {encoding:'utf8', flag:'wx'});
    });
    console.log(`Exported ${keys.length} keys per language to ${target}`);
  } else if (action === 'export') {
    if (!target) throw Error('Specify an output CSV path');
    const rows = [['key', ...languages], ...keys.map(key => [key, ...languages.map(lang => catalogs[lang][key] || '')])];
    fs.writeFileSync(target, '\uFEFF' + rows.map(row => row.map(quote).join(',')).join('\r\n') + '\r\n', 'utf8');
    console.log(`Exported ${keys.length} keys to ${target}`);
  } else if (action === 'import-language') {
    const lang = process.argv[4];
    if (!target || !languages.slice(2).includes(lang)) throw Error('Specify a CSV path and a target language other than ja or en');
    const rows = csvRead(fs.readFileSync(target, 'utf8'));
    if (JSON.stringify(rows.shift()) !== JSON.stringify(['key','ja',lang])) throw Error('Unexpected CSV columns');
    const pending = Object.fromEntries(languages.map(code => [code, {...catalogs[code]}]));
    const seen = new Set();
    for (const row of rows) {
      if (row.length !== 3) throw Error('Wrong CSV column count');
      const [key, source, value] = row;
      if (!Object.hasOwn(catalogs.ja, key) || seen.has(key)) throw Error(`Unknown or duplicate key: ${key}`);
      if (source !== catalogs.ja[key]) throw Error(`Source text changed: ${key}`);
      seen.add(key);
      if (value.trim()) pending[lang][key] = value;
    }
    validate(pending);
    write(path.join(dir, lang + '.json'), pending[lang]);
    console.log(`Imported ${seen.size} keys for ${lang}; preserved missing keys and blank values`);
  } else if (action === 'import') {
    if (!target) throw Error('Specify an input CSV path');
    const rows = csvRead(fs.readFileSync(target, 'utf8'));
    const expected = ['key', ...languages];
    if (JSON.stringify(rows.shift()) !== JSON.stringify(expected)) throw Error('Unexpected CSV columns');
    const seen = new Set(); const pending = Object.fromEntries(languages.map(lang => [lang, {...catalogs[lang]}]));
    for (const row of rows) {
      if (row.length !== expected.length) throw Error('Wrong CSV column count');
      const [key, ...texts] = row;
      if (!Object.hasOwn(catalogs.ja, key) || seen.has(key)) throw Error(`Unknown or duplicate key: ${key}`);
      seen.add(key);
      if (texts[0] !== catalogs.ja[key] || texts[1] !== catalogs.en[key]) throw Error(`Source text changed: ${key}`);
      for (let i = 2; i < languages.length; i++) {
        const lang = languages[i], text = texts[i];
        // A CSV may have been exported before a translation was added.
        // Blank cells never erase the current catalog entry.
        if (!text.trim()) continue;
        pending[lang][key] = text;
      }
    }
    // Older exports may predate newly added keys. Their absence must not erase
    // translations that were added since the export.
    validate(pending);
    const originals = new Map();
    try {
      for (const lang of languages.slice(2)) {
        const file = path.join(dir, lang + '.json');
        originals.set(file, fs.readFileSync(file));
        write(file, pending[lang]);
      }
    } catch (err) {
      for (const [file, bytes] of originals) fs.writeFileSync(file, bytes);
      throw err;
    }
    console.log(`Imported translations for ${seen.size} keys; preserved ${keys.length - seen.size} keys absent from CSV`);
  } else if (action === 'build') {
    const result = {ja: catalogs.ja, en: catalogs.en};
    for (const lang of languages.slice(2)) {
      if (Object.keys(catalogs[lang]).length === keys.length) result[lang] = catalogs[lang];
      else if (process.argv.includes('--strict')) throw Error(`Incomplete catalog: ${lang}`);
      else console.log(`Not included: ${lang} (${Object.keys(catalogs[lang]).length}/${keys.length})`);
    }
    const output = '"use strict";\n// Generated by scripts/manage-locales.cjs. Do not edit directly.\nconst VeqSqlLocaleCatalogs = ' + JSON.stringify(result, null, 2) + ';\nif (typeof module !== "undefined") module.exports = VeqSqlLocaleCatalogs;\n';
    fs.writeFileSync(path.join(dir, 'catalogs.js'), output, 'utf8');
    const child = require('node:child_process').spawnSync(process.execPath, [path.join(__dirname, 'generate-export-locales.cjs')], {stdio:'inherit'});
    if (child.status !== 0) throw Error('Export translation generation failed');
    const profile = require('node:child_process').spawnSync(process.execPath, [path.join(__dirname, 'generate-profile-locales.cjs')], {stdio:'inherit'});
    if (profile.status !== 0) throw Error('Native dialog translation generation failed');
  } else throw Error(usage);
} catch (err) { console.error(err.message); process.exitCode = 1; }
