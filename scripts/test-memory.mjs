import { execFile } from 'node:child_process';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { promisify } from 'node:util';

const run = promisify(execFile);

export function startMemorySampling(dir) {
  const started = Date.now(), samples = [];
  let pending;
  const timer = setInterval(() => {
    if (pending) return;
    pending = (async () => {
      try {
        const text = (await readFile(join(dir, 'test.pid'), 'utf8')).trim();
        if (!/^\d+$/.test(text) || Number(text) < 1 || Number(text) > 0xffffffff) return;
        const command = process.platform === 'win32'
          ? ['powershell.exe', ['-NoProfile', '-Command', '(Get-Process -Id ' + text + ' -ErrorAction Stop).WorkingSet64']]
          : ['ps', ['-p', text, '-o', 'rss=']];
        const { stdout } = await run(...command, { windowsHide: true, timeout: 1800 });
        const rssBytes = Number(stdout.trim()) * (process.platform === 'win32' ? 1 : 1024);
        if (rssBytes > 0) samples.push({ seconds: (Date.now() - started) / 1000, rssBytes });
      } catch {
        // No child yet, or the child has just exited.
      }
    })().finally(() => { pending = null; });
  }, 2000);
  return { samples, async stop() { clearInterval(timer); await pending; } };
}

export async function finishMemorySampling(monitor, dir, maxRssMib) {
  await monitor.stop();
  const { samples } = monitor;
  const peak = samples.reduce((max, sample) => Math.max(max, sample.rssBytes), 0);
  const summary = { samples: samples.length, peakRssBytes: peak, limitRssMib: maxRssMib ?? null };
  if (samples.length < 2) summary.problem = 'RSS was not sampled enough to verify the soak';
  else if (maxRssMib !== undefined && peak > maxRssMib * 1024 ** 2) summary.problem = 'RSS limit exceeded';
  try {
    summary.workload = JSON.parse(await readFile(join(dir, 'core-summary.json'), 'utf8'));
    if (!summary.workload.passed) summary.problem ??= 'Soak workload did not complete';
  } catch {
    summary.problem ??= 'Soak workload summary was not written';
  }
  await writeFile(join(dir, 'memory.json'), JSON.stringify({ ...summary, measurements: samples }, null, 2));
  return summary;
}
