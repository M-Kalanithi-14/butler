// Where the system has no File Explorer menu (Linux, macOS) Alfred hides that card and its tour step, and a card that
// fails does not stop the others. The answer of the backend is stubbed in the page: `supported: false`, and an error.
// Drives the release Alfred window over CDP with a throw-away profile. Synthetic data only. Port 9228.
// Kills only its own processes, by PID.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-shell-'));
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let app = null, browser = null, page = null;
const mine = () => {
  const ps = `Get-CimInstance Win32_Process | ?{ $_.Name -ne 'powershell.exe' -and $_.CommandLine -like '*${path.basename(profile)}*' } | %{ $_.ProcessId }`;
  try { return execFileSync('powershell', ['-NoProfile', '-Command', ps]).toString().split(/\s+/).filter(Boolean).map(Number); } catch { return []; }
};
const kill = async () => {
  for (let i = 0; i < 20; i++) {
    for (const pid of new Set([...(app ? [app.pid] : []), ...mine()])) try { execFileSync('taskkill', ['/PID', String(pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* gone */ }
    await sleep(500);
    if (!mine().length) return;
  }
};
// Answers `shell_status` with `answer` (a value, or an Error to throw) and runs the settings loader again.
const settings = (answer) => page.evaluate(async (a) => {
  const old = window.__TAURI__, inv = old.core.invoke.bind(old.core);
  window.__TAURI__ = { ...old, dialog: old.dialog, core: { ...old.core, invoke: async (c, x) => {
    if (c === 'call' && x.cmd === 'shell_status') { if (a.error) throw a.error; return a.value; }
    return inv(c, x);
  } } };
  try { await loadSettings(); } finally { window.__TAURI__ = old; }
  return { hidden: document.getElementById('shell-card').hidden, retention: !document.getElementById('retention-card').hidden, tour: TOUR_STEPS.find((s) => s.key === 'shell').when() };
}, answer);

try {
  app = spawn(exe, [], { stdio: 'ignore', env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9228', WEBVIEW2_USER_DATA_FOLDER: profile, BUTLER_USER_CONFIG: userCfg } });
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9228'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  await page.waitForSelector('#v-home:not([hidden])');
  const none = await settings({ value: { supported: false, installed: false, missing: [] } });
  assert.equal(none.hidden, true, 'the card is hidden where there is no menu');
  assert.equal(none.tour, false, 'and so is its tour step');
  assert.equal(none.retention, true, 'the other cards still load');
  const has = await settings({ value: { supported: true, installed: false, missing: [] } });
  assert.equal(has.hidden, false);
  assert.equal(has.tour, true);
  const broken = await settings({ error: 'the Explorer menu could not be read' });
  assert.equal(broken.retention, true, 'a card that fails does not stop the others');
  console.log('PASS shell card');
} finally {
  await browser?.close().catch(() => {});
  await kill();
}
