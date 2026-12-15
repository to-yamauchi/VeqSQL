import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { closeSync, createReadStream, mkdirSync, openSync, readdirSync, writeFileSync } from 'node:fs';
import { access, mkdtemp, readFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { startMemorySampling, finishMemorySampling } from './test-memory.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const { values: options } = parseArgs({ options: {
  preset: { type: 'string' }, suite: { type: 'string', multiple: true },
  'report-dir': { type: 'string' }, 'soak-seconds': { type: 'string' },
  'max-rss-mib': { type: 'string' }, 'windows-app': { type: 'string' }, installer: { type: 'string' },
  'package-full-name': { type: 'string' },
  'msix-profile-record': { type: 'string' },
  'lab-directory': { type: 'string' }, 'ui-rounds': { type: 'string' },
  'max-webview-mib': { type: 'string' }, online: { type: 'boolean' },
  'allow-unrun': { type: 'boolean' }, 'workspace-only': { type: 'boolean' }, list: { type: 'boolean' }, help: { type: 'boolean' },
} });
const cargoBase = ['test', '--locked', ...(options.online ? [] : ['--offline'])];
const core = [...cargoBase, '-p', 'safesql-core', '--all-features'];
const integration = readdirSync(join(root, 'core/tests'))
  .filter(name => name.endsWith('.rs')).sort()
  .flatMap(name => ['--test', name.slice(0, -3)]);
const ui = readdirSync(join(root, 'ui/tests'))
  .filter(name => name.endsWith('.test.cjs')).sort()
  .map(name => join('ui', 'tests', name));
const inputs = name => options[name] ? resolve(options[name]) : undefined;
const timed = { timeout: 45 * 60_000 };
// The native credential store is outside an isolated workspace. Do not run
// credential-related tests when the caller explicitly requests isolation.
const workspaceSkips = options['workspace-only']
  ? ['--', '--skip', 'macro_key::tests::', '--skip', 'config::tests::credential_snapshot_and_restore_round_trip', '--skip', 'support_identity::tests::', '--skip', 'failed_connection_file_save_restores_real_credential']
  : [];
const windowsOnly = () => process.platform === 'win32' ? null : 'Windows WebView2 is required';
const tlsVariables = ['VEQSQL_TLS_CA', 'VEQSQL_TLS_WRONG_CA',
  ...['PG', 'MY', 'MARIA', 'MS'].flatMap(db => ['OFF', 'ON', 'EXPIRED', 'DATABASE', 'USER', 'PASSWORD']
    .map(key => 'VEQSQL_TLS_' + db + '_' + key))];

function integer(name, fallback, min, max) {
  const input = options[name];
  if (input === undefined) return fallback;
  const value = Number(input);
  if (!/^\d+$/.test(input) || !Number.isSafeInteger(value) || value < min || value > max) {
    throw new Error(name + ' must be between ' + min + ' and ' + max);
  }
  return value;
}

async function desktop(suite, dir) {
  const app = inputs('windows-app');
  const lab = inputs('lab-directory');
  const profileMode = ['msix-profile-seed', 'msix-profile-reopen', 'msix-profile-drivers'].includes(suite);
  const needsLab = profileMode || ['seven-db', 'review-limit-db', 'review-limit-stress', 'site-screenshots', 'write-policy'].includes(suite);
  const review = ['review-limit', 'review-limit-db'].includes(suite);
  if (!app) return { unrun: 'Specify --windows-app with an unpacked VeqSQL.exe' };
  if (needsLab && !lab) return { unrun: 'Specify --lab-directory with a completed seven-DB demo' };
  if (profileMode && (!options['package-full-name'] || !options['msix-profile-record'])) {
    return { unrun: 'Specify the registered --package-full-name and --msix-profile-record' };
  }
  try {
    await access(app);
    if (needsLab) await access(join(lab, 'setup-complete'));
  } catch {
    return { unrun: 'The application or completed DB demo was not found' };
  }
  return {
    command: 'python', args: ['scripts/test-desktop-windows.py', '--app', app, '--output', dir,
      ...(options['package-full-name'] ? ['--package-full-name', options['package-full-name']] : []),
      ...(profileMode ? ['--msix-profile-mode', suite, '--msix-profile-record', inputs('msix-profile-record')] : []),
      ...(needsLab ? ['--lab', lab] : ['--rounds', String(integer('ui-rounds', 3, 1, 100))]),
      ...(review ? ['--review-limit-checks'] : []),
      ...(suite === 'review-limit-stress' ? ['--review-limit-stress'] : []),
      ...(suite === 'site-screenshots' ? ['--site-screenshots'] : []),
      ...(suite === 'write-policy' ? ['--write-policy-checks'] : []),
      ...(suite === 'review-layout' ? ['--review-layout'] : []),
      ...(suite === 'macro-standard' ? ['--macro-standard-smoke'] : []),
      ...(suite === 'macro-advanced' ? ['--macro-advanced-smoke'] : []),
      ...(suite === 'macro-execution' ? ['--macro-execution-smoke'] : []),
      ...(suite === 'macro-lab' ? ['--macro-lab-smoke'] : []),
      ...(suite === 'macro-connection' ? ['--macro-connection-smoke'] : []),
      ...(suite === 'macro-editor' ? ['--macro-editor-smoke'] : []),
      ...(suite === 'macro-restore' ? ['--macro-restore-smoke'] : []),
      ...(suite === 'macro-emergency-restart' ? ['--macro-emergency-restart'] : []),
      ...(suite === 'macro-crash-restart' ? ['--macro-crash-restart'] : []),
      ...(suite === 'macro-save-crash-restart' ? ['--macro-save-crash-restart'] : []),
      ...(suite === 'desktop' && options['max-webview-mib']
        ? ['--max-webview-mib', String(integer('max-webview-mib', undefined, 1, 65536))] : [])],
    timeout: 35 * 60_000,
  };
}

const suites = {
  ui: () => ({ command: process.execPath, args: ['--test', ...ui], ...timed }),
  'portable-core': () => ({ command: 'cargo', args: [...cargoBase, '-p', 'safesql-core', '--no-default-features', '--features', 'sqlite,pro-macros', '--lib', ...workspaceSkips], ...timed }),
  'portable-integration': () => ({ command: 'cargo', args: [...cargoBase, '-p', 'safesql-core', '--no-default-features', '--features', 'sqlite,pro-macros', '--test', 'sqlite', '--test', 'cross_platform_workflow'], ...timed }),
  'portable-ddl': () => ({ command: 'cargo', args: [...cargoBase, '-p', 'safesql-core', '--no-default-features', '--features', 'sqlite,pro-macros', '--test', 'sqlite', 'generated_ddl_round_trips_composite_primary_key_order', '--', '--ignored', '--exact'], ...timed }),
  'portable-xlsx': () => ({ command: 'cargo', args: [...cargoBase, '-p', 'safesql-core', '--no-default-features', '--features', 'sqlite,pro-macros', '--lib', 'excel::tests::', '--', '--ignored'], ...timed }),
  core: () => ({ command: 'cargo', args: [...core, '--lib', ...workspaceSkips], ...timed }),
  integration: () => ({ command: 'cargo', args: [...core, ...integration], ...timed }),
  app: () => ({ command: 'cargo', args: [...cargoBase, '--manifest-path', 'src-tauri/Cargo.toml', '--features', 'release-safe', ...workspaceSkips], ...timed }),
  'app-standard': () => ({ command: 'cargo', args: ['check', '--locked', ...(options.online ? [] : ['--offline']), '--manifest-path', 'src-tauri/Cargo.toml', '--no-default-features', '--features', 'release-safe'], ...timed }),
  tls: () => {
    const missing = tlsVariables.filter(name => !(name.endsWith('_PASSWORD') ? name in process.env : process.env[name]));
    return missing.length ? { unrun: 'Dedicated loopback TLS fixtures required: ' + missing.join(', ') } :
      { command: 'cargo', args: [...core, '--test', 'tls_modes', '--', '--ignored', '--test-threads=1'], ...timed };
  },
  soak: dir => {
    const seconds = integer('soak-seconds', 600, 60, 7200);
    return { command: 'cargo',
      args: [...core, '--test', 'stability_soak', '--', '--ignored', '--nocapture', '--test-threads=1'],
      timeout: (seconds + 1800) * 1000, memory: true, env: {
        VEQSQL_SOAK_SECONDS: String(seconds), VEQSQL_SOAK_PID: join(dir, 'test.pid'),
        VEQSQL_SOAK_PROGRESS: join(dir, 'progress.json'), VEQSQL_SOAK_SUMMARY: join(dir, 'core-summary.json'),
      } };
  },
  desktop: dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('desktop', dir),
  'macro-standard': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('macro-standard', dir),
  'macro-advanced': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('macro-advanced', dir),
  'macro-execution': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('macro-execution', dir),
  'macro-lab': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('macro-lab', dir),
  'macro-connection': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('macro-connection', dir),
  'macro-editor': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('macro-editor', dir),
  'macro-restore': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('macro-restore', dir),
  'macro-emergency-restart': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('macro-emergency-restart', dir),
  'macro-crash-restart': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('macro-crash-restart', dir),
  'macro-save-crash-restart': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('macro-save-crash-restart', dir),
  'seven-db': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('seven-db', dir),
  'review-limit': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('review-limit', dir),
  'review-limit-db': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('review-limit-db', dir),
  'review-limit-stress': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('review-limit-stress', dir),
  'msix-profile-seed': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('msix-profile-seed', dir),
  'msix-profile-reopen': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('msix-profile-reopen', dir),
  'msix-profile-drivers': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('msix-profile-drivers', dir),
  'site-screenshots': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('site-screenshots', dir),
  'write-policy': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('write-policy', dir),
  'review-layout': dir => windowsOnly() ? { unrun: windowsOnly() } : desktop('review-layout', dir),
};
const presets = {
  'cross-platform': ['ui', 'portable-core', 'portable-integration', 'portable-ddl', 'portable-xlsx'],
  dev: ['ui', 'core'],
  release: ['ui', 'core', 'app', 'app-standard'],
  regression: ['ui', 'core', 'integration', 'app', 'app-standard'],
  full: ['ui', 'core', 'integration', 'app', 'app-standard', 'tls', 'desktop', 'seven-db', 'soak'],
};

async function execute(spec, log) {
  return new Promise(resolveResult => {
    const fd = openSync(log, 'w');
    let timedOut = false;
    let child;
    try {
      child = spawn(spec.command, spec.args, {
        cwd: root, env: { ...process.env, CARGO_TERM_COLOR: 'never', ...spec.env },
        stdio: ['ignore', fd, fd], windowsHide: true, detached: process.platform !== 'win32',
      });
    } finally {
      closeSync(fd);
    }
    const timer = setTimeout(() => {
      timedOut = true;
      if (!child.pid) return;
      if (process.platform === 'win32') {
        const cleanup = spawn('taskkill.exe', ['/PID', String(child.pid), '/T', '/F'], { windowsHide: true, stdio: 'ignore' });
        cleanup.once('error', () => child.kill());
      } else {
        try { process.kill(-child.pid, 'SIGKILL'); }
        catch (error) { if (error.code !== 'ESRCH') child.kill('SIGKILL'); }
      }
    }, spec.timeout);
    child.once('error', error => {
      clearTimeout(timer);
      resolveResult({ error: error.code || 'spawn failed' });
    });
    child.once('exit', (code, signal) => {
      clearTimeout(timer);
      resolveResult({ code, signal, timedOut });
    });
  });
}

function counts(log) {
  const totals = { passed: 0, failed: 0, ignored: 0, skipped: 0, filtered: 0 };
  for (const match of log.matchAll(/test result: [^\n]*?(\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; (\d+) filtered out/g)) {
    totals.passed += Number(match[1]);
    totals.failed += Number(match[2]);
    totals.ignored += Number(match[3]);
    totals.filtered += Number(match[4]);
  }
  for (const [key, label] of [['passed', 'pass'], ['failed', 'fail'], ['skipped', 'skipped']]) {
    const match = log.match(new RegExp('^[^\\r\\n]*?' + label + ' (\\d+)\\r?$', 'm'));
    if (match) totals[key] += Number(match[1]);
  }
  return totals;
}

function sourceIdentity() {
  const git = args => execFileSync('git', args, { cwd: root, encoding: 'utf8', windowsHide: true,
    stdio: ['ignore', 'pipe', 'ignore'], timeout: 10000 }).trim();
  try {
    return { commit: git(['rev-parse', 'HEAD']), dirty: Boolean(git(['status', '--porcelain', '--untracked-files=normal'])) };
  } catch {
    return { commit: null, dirty: null };
  }
}

async function artifactIdentity(option) {
  const path = inputs(option);
  if (!path) return null;
  const hash = createHash('sha256');
  try {
    for await (const chunk of createReadStream(path)) hash.update(chunk);
    return { file: basename(path), sha256: hash.digest('hex') };
  } catch (error) {
    return { file: basename(path), sha256: null, error: error.code || 'read failed' };
  }
}

function recordedTests(name, log) {
  if (name === 'ui') {
    return [...log.matchAll(/^[✔✖﹣] (.+?) \(\d+(?:\.\d+)?ms\)\r?$/gm)].map(match => match[1]);
  }
  return [...log.matchAll(/^test (\S+) \.\.\. (?:ok|FAILED|ignored)(?:[,\r\n]|$)/gm)].map(match => match[1]);
}

async function main() {
  if (options.list || options.help) {
    console.log('Usage: node scripts/test.mjs [--preset cross-platform|dev|release|regression|full] [--suite NAME ...] [--allow-unrun] [--workspace-only]');
    console.log('Suites: ' + Object.keys(suites).join(', '));
    console.log('See docs/TESTING.md for fixture, memory and report options.');
    return;
  }
  if (options.preset && !Object.hasOwn(presets, options.preset)) throw new Error('Unknown preset: ' + options.preset);
  const names = [...new Set([...(options.preset ? presets[options.preset] : options.suite ? [] : presets.dev), ...(options.suite ?? [])])];
  for (const name of names) if (!Object.hasOwn(suites, name)) throw new Error('Unknown suite: ' + name);
  const report = options['report-dir'] ? inputs('report-dir') : await mkdtemp(join(tmpdir(), 'veqsql-tests-'));
  if (options['report-dir']) mkdirSync(report);
  const summary = { startedAt: new Date().toISOString(), platform: process.platform, workspaceOnly: !!options['workspace-only'],
    excludedTests: options['workspace-only'] ? ['macro_key::tests::', 'config::tests::credential_snapshot_and_restore_round_trip', 'support_identity::tests::', 'failed_connection_file_save_restores_real_credential'] : [], source: sourceIdentity(),
    windowsApp: await artifactIdentity('windows-app'), installer: await artifactIdentity('installer'), suites: [] };
  const catalog = {};
  const save = () => writeFileSync(join(report, 'summary.json'), JSON.stringify(summary, null, 2) + '\n');
  console.log('Reports: ' + report);
  for (const name of names) {
    let result;
    const started = Date.now();
    const dir = join(report, name);
    mkdirSync(dir);
    try {
      const spec = await suites[name](dir);
      if (spec.unrun) {
        result = { status: 'not-run', reason: spec.unrun };
      } else {
        console.log('RUN ' + name);
        const log = join(dir, 'output.log');
        const monitor = spec.memory ? startMemorySampling(dir) : null;
        let execution;
        try { execution = await execute(spec, log); }
        finally { await monitor?.stop(); }
        const passed = execution.code === 0 && !execution.timedOut;
        result = { status: passed ? 'passed' : 'failed', ...execution, log: name + '/output.log' };
        if (['ui', 'core', 'integration', 'portable-core', 'portable-integration', 'portable-ddl', 'portable-xlsx', 'app', 'tls', 'soak'].includes(name)) {
          const output = await readFile(log, 'utf8');
          result.tests = counts(output);
          catalog[name] = recordedTests(name, output);
          if (passed && result.tests.passed === 0) {
            result.status = 'failed';
            result.reason = 'No tests passed; check the test filter and features';
          }
        }
        if (monitor) {
          const memory = await finishMemorySampling(monitor, dir, integer('max-rss-mib', undefined, 1, 65536));
          result.memory = memory;
          if (memory.problem) {
            result.status = 'failed';
            result.reason ??= memory.problem;
          }
        }
        if (passed && ['desktop', 'seven-db', 'review-limit', 'review-limit-db', 'review-limit-stress', 'msix-profile-seed', 'msix-profile-reopen', 'msix-profile-drivers', 'site-screenshots', 'write-policy', 'review-layout'].includes(name)) {
          const desktopResult = JSON.parse(await readFile(join(dir, 'desktop-results.json'), 'utf8'));
          catalog[name] = desktopResult.cases.map(item => item.name);
          result.tests = { passed: desktopResult.cases.filter(item => item.passed).length };
          if (!result.tests.passed || desktopResult.cases.some(item => !item.passed)) {
            result.status = 'failed';
            result.reason = 'Desktop test results are missing or incomplete';
          }
        }
      }
    } catch (error) {
      result = { status: 'failed', reason: error.message };
    }
    summary.suites.push({ name, seconds: (Date.now() - started) / 1000, ...result });
    console.log(result.status.toUpperCase() + ' ' + name + (result.reason ? ' — ' + result.reason : ''));
    save();
  }
  summary.finishedAt = new Date().toISOString();
  summary.notRun = summary.suites.filter(suite => suite.status === 'not-run').map(({ name, reason }) => ({ name, reason }));
  writeFileSync(join(report, 'test-catalog.json'), JSON.stringify(catalog, null, 2) + '\n');
  save();
  for (const { name, reason } of summary.notRun) console.log('NOT RUN: ' + name + ' — ' + reason);
  if (summary.suites.some(suite => suite.status === 'failed')) process.exitCode = 1;
  else if (!options['allow-unrun'] && summary.suites.some(suite => suite.status === 'not-run')) process.exitCode = 2;
}

main().catch(error => { console.error(error.message); process.exitCode = 1; });
