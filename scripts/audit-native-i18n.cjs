'use strict';
// Candidate finder, not a proof of completeness: inspect matches before translating.
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '..');
const catalog = JSON.parse(fs.readFileSync(path.join(root, 'ui/locales/ja.json'), 'utf8'));
const known = new Set(Object.values(catalog));
const knownLegacy = new Set(Object.entries(catalog).filter(([key]) => /^legacy_[0-9a-f]{12}$/.test(key)).map(([,value]) => value));
const prefixes = ['SQLエラー: ', '接続エラー: ', 'トランザクションエラー: ', '出力エラー: ', '資格情報エラー: ', '設定エラー: '];
function rustFiles(dir) {
  return fs.readdirSync(dir, {withFileTypes:true}).flatMap(entry => {
    const target = path.join(dir, entry.name);
    if (entry.isDirectory()) return rustFiles(target);
    if (!entry.isFile() || !entry.name.endsWith('.rs') || ['profile_locales.rs','export_locales.rs'].includes(entry.name)) return [];
    return [target];
  }).sort();
}
const files = rustFiles(path.join(root, 'src-tauri/src'));
if (process.argv.includes('--core')) files.push(...rustFiles(path.join(root, 'core/src')));
const rows = [];
for (const file of files) {
  const lines = fs.readFileSync(file, 'utf8').split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (/^\s*\/\//.test(line)) continue;
    for (const match of line.matchAll(/"([^"\\\n]+)"/g)) {
      const value = match[1];
      if (!/[\u3040-\u30ff\u4e00-\u9fff]/u.test(value) || known.has(value)) continue;
      if (value.length < 4) continue;
      // A matching prefixed message is only a hint: the actual error type and
      // display path must be checked before treating the candidate as covered.
      const hint = /[{}]/.test(value) ? 'dynamic-review' : prefixes.some(prefix => knownLegacy.has(prefix + value)) ? 'possible-prefixed-match' : 'review';
      rows.push([path.relative(root, file).split(path.sep).join('/'), String(i + 1), hint, value]);
    }
  }
}
const csv = [['source', 'line', 'hint', 'candidate'], ...rows]
  .map(row => row.map(value => '"' + value.replace(/"/g, '""') + '"').join(','))
  .join('\r\n') + '\r\n';
const output = process.argv[2];
if (!output) { console.error('Usage: node scripts/audit-native-i18n.cjs <output.csv> [--core]'); process.exitCode = 1; }
else {
  fs.writeFileSync(path.resolve(output), '\uFEFF' + csv, 'utf8');
  console.log(`Wrote ${rows.length} candidates to ${path.resolve(output)}`);
}
