// Verify the JAR inventory prepared for packaging. This does not authenticate
// the manifest itself or verify the extracted Java runtime.
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = process.argv[2] ? resolve(process.argv[2]) :
  resolve(dirname(fileURLToPath(import.meta.url)), '../src-tauri/direct-db');
const manifest = JSON.parse(readFileSync(join(root, 'bundle-manifest.json'), 'utf8'));
if (!Array.isArray(manifest.files) || !manifest.files.length) throw Error('JAR inventory is missing');
const listed = new Set();
for (const entry of manifest.files) {
  if (!entry || typeof entry.file !== 'string' || !/^lib\/[A-Za-z0-9._-]+\.jar$/.test(entry.file)
      || typeof entry.sha256 !== 'string' || !/^[a-f0-9]{64}$/.test(entry.sha256)
      || listed.has(entry.file)) throw Error('Invalid or duplicate JAR inventory entry');
  listed.add(entry.file);
  const actual = createHash('sha256').update(readFileSync(join(root, entry.file))).digest('hex');
  if (actual !== entry.sha256) throw Error(`JAR hash mismatch: ${entry.file}`);
}
if (!listed.has('lib/veqsql-direct.jar')) throw Error('Direct worker JAR is missing from inventory');
for (const file of readdirSync(join(root, 'lib'))) {
  if (file.toLowerCase().endsWith('.jar') && !listed.has(`lib/${file}`)) throw Error(`Unlisted JAR: ${file}`);
}
console.log(`Verified ${listed.size} direct database JARs against the bundle manifest`);
