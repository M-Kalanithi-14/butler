// Idle cost of autosave (SPEC-004 FR-19): processor time and memory of Alfred (and its WebView2 processes) over 60 s in a
// folder with 5,000 files, with the switch off and then on. Synthetic data; stops only its own processes, by PID. Port 9226.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync, rmSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const tdir = process.env.CARGO_TARGET_DIR || path.resolve(here, '../../../../target');
const butler = path.join(tdir, 'release/butler.exe');
const base = 'C:\\demo\\autosave-idle';
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-idle-'));
const userCfg = path.join(profile, 'u.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const env = { ...process.env, BUTLER_USER_CONFIG: userCfg };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
rmSync(base, { recursive: true, force: true });
for (let d = 0; d < 50; d++) { mkdirSync(path.join(base, `d${d}`), { recursive: true }); for (let f = 0; f < 100; f++) writeFileSync(path.join(base, `d${d}`, `f${f}.txt`), `file ${d}-${f}\n`); }
execFileSync(butler, ['init', '.'], { cwd: base, env }); execFileSync(butler, ['commit', '-m', 'Five thousand files'], { cwd: base, env });

const mine = () => {
  const ps = `Get-CimInstance Win32_Process | ?{ $_.Name -ne 'powershell.exe' -and $_.CommandLine -like '*${path.basename(profile)}*' } | %{ $_.ProcessId }`;
  try { return execFileSync('powershell', ['-NoProfile', '-Command', ps]).toString().split(/\s+/).filter(Boolean).map(Number); } catch { return []; }
};
// Total processor seconds and working set (MB) of Alfred and its own WebView2 processes.
const sample = (pids) => {
  const ps = `$p=Get-Process -Id ${pids.join(',')} -ErrorAction SilentlyContinue; "$(($p|Measure-Object CPU -Sum).Sum) $(($p|Measure-Object WorkingSet64 -Sum).Sum/1MB)"`;
  const [cpu, mb] = execFileSync('powershell', ['-NoProfile', '-Command', ps]).toString().trim().split(/\s+/).map(Number);
  return { cpu, mb };
};
const app = spawn(exe, [], { stdio: 'ignore', env: { ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9226', WEBVIEW2_USER_DATA_FOLDER: profile } });
let browser, page;
try {
  for (let i = 0; i < 80 && !page; i++) { await sleep(500); try { browser = await chromium.connectOverCDP('http://127.0.0.1:9226'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ } }
  await page.setViewportSize({ width: 1100, height: 800 });
  await page.waitForSelector('#v-home:not([hidden])');
  await page.fill('#path', base); await page.click('#open');
  await page.waitForSelector('#status li, #clean:not([hidden])');
  await page.click('#nav button[data-view="settings"]');
  const out = [];
  for (const on of [false, true]) {
    if ((await page.isChecked('#as-on')) !== on) await page.click('#as-on');
    await sleep(on ? 50000 : 15000); // settle: the first check of the folder runs after the 30 s pause (one-off cost, not idle)
    const pids = [app.pid, ...mine()];
    const a = sample(pids); await sleep(60000); const b = sample(pids);
    out.push({ switch: on ? 'on' : 'off', cpu_percent_of_one_core: +(((b.cpu - a.cpu) / 60) * 100).toFixed(2), memory_mb: +b.mb.toFixed(0), processes: pids.length });
  }
  console.log('IDLE-5000-FILES ' + JSON.stringify(out));
} finally {
  await browser?.close().catch(() => {});
  for (let i = 0; i < 10 && mine().length + 1; i++) {
    for (const pid of new Set([app.pid, ...mine()])) try { execFileSync('taskkill', ['/PID', String(pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* gone */ }
    await sleep(500);
    if (!mine().length) break;
  }
  rmSync(base, { recursive: true, force: true });
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
