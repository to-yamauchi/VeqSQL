'use strict';
// Generate trusted native backup/restore warning strings from locale files.
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '..');
const codes = ['ja','en','zh-CN','ko','es','de','fr','ar','pt-BR','hi'];
const keys = ['profile_native_backup_title','profile_native_restore_title','profile_native_backup_notice',
  'profile_native_backup_macro','profile_native_choose_save','profile_native_restore_notice',
  'profile_native_restore_macro','profile_native_restore_schedule','cancel','tray_open','exit',
  'legacy_c9ee14ca93ab','legacy_80000000014d','profile_backup_storage_error'];
const rust = text => {
  if (typeof text !== 'string' || !text.trim() || /[\x00-\x08\x0b\x0c\x0e-\x1f]/.test(text)) throw Error('Invalid native dialog text');
  return JSON.stringify(text);
};
const lines = ['// Generated from ui/locales/*.json. Do not edit directly.', '#[rustfmt::skip]',
  'pub(super) fn text(language: &str, key: &str) -> Option<&\'static str> {',
  '    match (language, key) {'];
for (const code of codes) {
  const catalog = JSON.parse(fs.readFileSync(path.join(root, 'ui/locales', code + '.json'), 'utf8'));
  for (const key of keys) lines.push(`        (${rust(code)}, ${rust(key)}) => Some(${rust(catalog[key])}),`);
}
lines.push('        _ => None,', '    }', '}', '');
const target = path.join(root, 'src-tauri/src/profile_locales.rs');
const output = lines.join('\n');
if (process.argv.includes('--check')) {
  if (fs.readFileSync(target, 'utf8') !== output) { console.error('Native dialog translations are stale'); process.exitCode = 1; }
} else fs.writeFileSync(target, output, 'utf8');
