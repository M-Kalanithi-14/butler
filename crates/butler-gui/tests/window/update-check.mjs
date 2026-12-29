// Alfred "Check now" against a local update manifest. Debug build only (the override is ignored in release). Never clicks install.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_DEBUG_EXE || path.resolve(here, '../../src-tauri/target/debug/butler-desktop.exe');
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-update-profile-'));
const userCfg = path.join(profile, 'butler-user.toml'); // synthetic author, keeps the real user config untouched
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Local manifest in the Tauri static JSON format, offering 9.9.9. The download URL is never fetched (no install).
const manifest = {
  version: '9.9.9',
  notes: 'local test manifest',
  pub_date: '2026-01-01T00:00:00Z',
  platforms: { 'windows-x86_64': { signature: 'unused', url: 'http://127.0.0.1/unused.exe' } },
};
const server = http.createServer((req, res) => {
  if (req.url === '/alfred.json') {
    res.setHeader('content-type', 'application/json');
    res.end(JSON.stringify(manifest));
  } else {
    res.statusCode = 404;
    res.end();
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const { port } = server.address();

let app;
let browser;
let page;
const results = [];
try {
  app = spawn(exe, [], {
    stdio: 'ignore',
    env: {
      ...process.env,
      BUTLER_ALFRED_UPDATE_URL: `http://127.0.0.1:${port}/alfred.json`,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9222',
      WEBVIEW2_USER_DATA_FOLDER: profile,
      BUTLER_USER_CONFIG: userCfg,
    },
  });
  await sleep(8000);
  for (let i = 0; i < 20 && !page; i++) {
    try {
      browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
      page = browser.contexts()[0]?.pages()[0];
    } catch { await sleep(500); }
  }
  assert(page, 'no window page over CDP');
  await page.setViewportSize({ width: 1100, height: 720 });
  await page.click('#nav button[data-view="settings"]');
  await page.click('#ucheck');
  await page.waitForFunction(() => { const t = document.querySelector('#upd-status').textContent; return t.length > 0 && !t.startsWith('Checking'); }, null, { timeout: 40000 });
  const status = await page.textContent('#upd-status');
  assert.equal(status, 'Alfred 9.9.9 is available.');
  results.push(['Check now reports the local manifest version', 'PASS']);
} catch (e) {
  results.push(['Check now reports the local manifest version', 'FAIL ' + String(e.message).split('\n')[0]]);
  process.exitCode = 1;
} finally {
  console.log(results.map((r) => r.join('  ')).join('\n'));
  await browser?.close().catch(() => {});
  if (app) {
    try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* already exited */ }
  }
  server.close();
  await sleep(1000);
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 }); // WebView2 may still hold files for a moment
}
