// Drives the release Alfred window over CDP. Synthetic data only.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync, readFileSync, rmSync, mkdtempSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const img = path.resolve(here, '../../../../docs/img');
const demo = process.env.ALFRED_DEMO || 'C:\\demo\\project';
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-profile-'));
const userCfg = path.join(profile, 'butler-user.toml'); // synthetic author, keeps the real user config untouched
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync(img, { recursive: true });
rmSync(demo, { recursive: true, force: true });
mkdirSync(demo, { recursive: true });
writeFileSync(path.join(demo, 'notes.md'), '# Demo project\n\nFirst draft of the notes.\n');
writeFileSync(path.join(demo, 'budget.csv'), 'item,cost\npaper,10\nink,25\n');

const app = spawn(exe, [], {
  stdio: 'ignore',
  env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9222', WEBVIEW2_USER_DATA_FOLDER: profile, BUTLER_USER_CONFIG: userCfg },
});
const results = [];
const step = async (name, f) => {
  try { await f(); results.push([name, 'PASS']); } catch (e) { results.push([name, 'FAIL ' + String(e.message).split('\n')[0]]); throw e; }
};

function memoryMB() {
  const ps = `$p=Get-CimInstance Win32_Process|?{$_.ProcessId -eq ${app.pid} -or ($_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -like '*${path.basename(profile)}*')};` +
    `[math]::Round((($p|%{(Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue).WorkingSet64}|Measure-Object -Sum).Sum)/1MB,1);$p.Count`;
  const [mb, n] = execFileSync('powershell', ['-NoProfile', '-Command', ps]).toString().trim().split(/\s+/);
  return { mb, n };
}

let browser;
try {
  await sleep(8000);
  const mem = memoryMB();
  let page;
  for (let i = 0; i < 20 && !page; i++) {
    try {
      browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
      page = browser.contexts()[0]?.pages()[0];
    } catch { await sleep(500); }
  }
  assert(page, 'no window page over CDP');
  await page.setViewportSize({ width: 1100, height: 720 });
  const shot = (n) => page.screenshot({ path: path.join(img, n + '.png') });
  const nav = (v) => page.click(`#nav button[data-view="${v}"]`);

  await step('welcome', async () => {
    await page.evaluate((d) => localStorage.setItem('recent', JSON.stringify([d])), demo);
    await page.reload();
    await page.waitForSelector('#v-home:not([hidden]) #recent button');
    assert.equal(await page.title(), 'Alfred');
    await shot('welcome');
  });
  await step('create+open repository', async () => {
    await page.fill('#path', demo);
    await page.click('#create');
    await page.waitForSelector('#status li');
    assert.equal(await page.getAttribute('#nav button[data-view="changes"]', 'aria-current'), 'page');
  });
  await step('changes lists files', async () => {
    const t = await page.textContent('#status');
    assert(t.includes('notes.md') && t.includes('budget.csv'));
    await shot('changes');
  });
  await step('save a version', async () => {
    await page.click('#save');
    await page.fill('#msg', 'First version');
    await page.click('#commit-form button[value="ok"]');
    await nav('versions');
    await page.waitForSelector('#timeline li');
    assert((await page.textContent('#timeline')).includes('First version'));
  });
  await step('view a diff', async () => {
    writeFileSync(path.join(demo, 'notes.md'), '# Demo project\n\nSecond draft of the notes.\nA new line.\n');
    await page.reload(); // refresh() is only run after actions; reopen from recents
    await page.click('#recent button');
    await page.waitForSelector('#status li');
    await page.click('#status li button');
    const f = page.frameLocator('#diff');
    await f.locator('body').filter({ hasText: 'Second draft' }).waitFor();
    await shot('diff');
  });
  await step('save second version', async () => {
    await nav('changes');
    await page.click('#save');
    await page.fill('#msg', 'Revise the notes');
    await page.click('#commit-form button[value="ok"]');
    await nav('versions');
    await page.waitForSelector('#timeline li:has-text("Revise the notes")');
  });
  await step('versions screen', async () => { await shot('versions'); });
  await step('create + switch branch', async () => {
    await nav('branches');
    await page.fill('#bname', 'experiment');
    await page.click('#bcreate');
    await page.waitForSelector('#branches li:has-text("experiment")');
    await page.click('#branches li:has-text("experiment") button:first-of-type');
    await page.waitForSelector('#branches span[aria-current="true"]:has-text("experiment")');
    await shot('branches');
  });
  await step('carry changes on switch', async () => {
    // make the branches differ first, otherwise switching needs no carry
    writeFileSync(path.join(demo, 'notes.md'), '# Demo project\n\nExperiment only.\n');
    await nav('changes');
    await page.click('#save');
    await page.fill('#msg', 'Experiment change');
    await page.click('#commit-form button[value="ok"]');
    await page.waitForSelector('#status li', { state: 'detached' }).catch(() => {});
    writeFileSync(path.join(demo, 'budget.csv'), 'item,cost\npaper,10\nink,25\nstamps,5\n');
    // WebView2 over CDP does not emit Playwright 'dialog' events, so stub confirm and count calls
    await page.evaluate(() => { window.__c = 0; window.confirm = () => { window.__c++; return true; }; });
    await nav('branches');
    await page.click('#branches li:has-text("main") button:first-of-type');
    await page.waitForSelector('#branches span[aria-current="true"]:has-text("main")');
    assert.equal(await page.evaluate(() => window.__c), 1, 'no carry confirm');
    assert(readFileSync(path.join(demo, 'budget.csv'), 'utf8').includes('stamps'));
  });
  await step('settings + dark theme', async () => {
    await nav('settings');
    await shot('settings');
    await page.selectOption('#theme', 'dark');
    assert.equal(await page.getAttribute('html', 'data-theme'), 'dark');
    await shot('dark');
  });
  console.log(results.map((r) => r.join('  ')).join('\n'));
  console.log(`MEMORY idle 8s: ${mem.mb} MB over ${mem.n} processes`);
} catch (e) {
  console.log(results.map((r) => r.join('  ')).join('\n'));
  console.error(e);
  process.exitCode = 1;
} finally {
  await browser?.close().catch(() => {});
  execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' });
  await sleep(1000);
  rmSync(demo, { recursive: true, force: true });
  rmSync(profile, { recursive: true, force: true });
}
