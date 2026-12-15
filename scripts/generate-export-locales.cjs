'use strict';
// Generate standalone Core labels from the shared language files.
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '..');
const keys = ['export_log','export_tab','export_outcome','export_timestamp','export_connection','export_kind',
  'export_unchanged','export_before','export_after','export_deleted','export_added','export_comparison',
  'export_status','export_warning','export_truncated','export_excel_clipped','binary_size'];
const codes = {'zh-CN':'ZhCn', ko:'Ko', es:'Es', de:'De', fr:'Fr', ar:'Ar', 'pt-BR':'PtBr', hi:'Hi'};
const read = code => JSON.parse(fs.readFileSync(path.join(root, 'ui/locales', code + '.json'), 'utf8'));
const ja = read('ja'), en = read('en');
const rust = text => {
  if (typeof text !== 'string' || !text.trim() || /[\x00-\x08\x0b\x0c\x0e-\x1f]/.test(text)) throw Error('Invalid export label');
  return JSON.stringify(text);
};
const lines = [
  '// Generated from ui/locales/*.json by scripts/generate-export-locales.cjs.',
  '// Do not edit directly.',
  '#[rustfmt::skip]',
  'pub(super) fn label(language: super::ExportLanguage, ja: &\'static str, en: &\'static str) -> &\'static str {',
  '    use super::ExportLanguage::*;',
  '    match (language, ja) {',
];
for (const [code, variant] of Object.entries(codes)) {
  const catalog = read(code);
  for (const key of keys) {
    if (!ja[key] || !en[key] || !catalog[key]) throw Error(`Missing export translation: ${code}/${key}`);
    lines.push(`        (${variant}, ${rust(ja[key])}) => ${rust(catalog[key])},`);
  }
}
lines.push('        (Ja, _) => ja,', '        _ => en,', '    }', '}', '');
const output = lines.join('\n');
const target = path.join(root, 'core/src/export_locales.rs');
if (process.argv.includes('--check')) {
  if (fs.readFileSync(target, 'utf8') !== output) { console.error('Generated export labels are stale'); process.exitCode = 1; }
} else fs.writeFileSync(target, output, 'utf8');
