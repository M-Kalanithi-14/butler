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
const img = process.env.ALFRED_IMG || path.resolve(here, '../../../../docs/img');
const port = process.env.ALFRED_PORT || '9222'; // another port lets a second build be tested on the same machine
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

// Same WebView2 profile on every launch, so localStorage (theme, recents) survives a restart.
const launch = () => spawn(exe, [], {
  stdio: 'ignore',
  env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, WEBVIEW2_USER_DATA_FOLDER: profile, BUTLER_USER_CONFIG: userCfg },
});
let app = launch();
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
let page;
const contrastRows = [];
const contrastLine = () => 'CONTRAST ' + contrastRows.map(([t, c]) => `${t} label ${c.label.toFixed(2)} select ${c.select.toFixed(2)} border ${c.border.toFixed(2)}`).join(' | ');
async function connect() {
  for (let i = 0; i < 20 && !page; i++) {
    try {
      browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
      page = browser.contexts()[0]?.pages()[0];
    } catch { await sleep(500); }
  }
  assert(page, 'no window page over CDP');
  await page.setViewportSize({ width: 1100, height: 720 });
}
// Relative luminance and WCAG contrast from computed rgb() / rgba() strings.
function rgba(s) { const m = s.match(/[\d.]+/g).map(Number); return { r: m[0], g: m[1], b: m[2], a: m[3] ?? 1 }; }
function over(fg, bg) { return { r: fg.r * fg.a + bg.r * (1 - fg.a), g: fg.g * fg.a + bg.g * (1 - fg.a), b: fg.b * fg.a + bg.b * (1 - fg.a), a: 1 }; }
function lum(c) { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b); }
function contrast(fg, bg) { const [a, b] = [lum(fg), lum(bg)].sort((x, y) => y - x); return (a + 0.05) / (b + 0.05); }
async function languageBar() {
  const s = await page.evaluate(() => {
    const cs = (sel) => getComputedStyle(document.querySelector(sel));
    return { side: cs('.side').backgroundColor, label: cs('label[for=lang]').color, select: cs('#lang').color, border: cs('#lang').borderTopColor, selectBg: cs('#lang').backgroundColor };
  });
  const bg = rgba(s.side);
  return {
    label: contrast(over(rgba(s.label), bg), bg),
    select: contrast(over(rgba(s.select), over(rgba(s.selectBg), bg)), over(rgba(s.selectBg), bg)),
    border: contrast(over(rgba(s.border), bg), bg),
  };
}

try {
  await sleep(8000);
  const mem = memoryMB();
  await connect();
  const shot = (n) => page.screenshot({ path: path.join(img, n + '.png') });
  // The guide shows the light or the dark picture to match the page, so each screen is taken in both themes
  // in the same state: n.png (light) and n.dark.png. `again` shows the screen anew when it was drawn in the old theme (the diff page).
  const both = async (n, again) => {
    await page.mouse.move(1050, 700); // no hover tip in the picture
    const was = await page.evaluate(() => document.documentElement.dataset.theme || '');
    for (const [t, name] of [['light', n], ['dark', n + '.dark']]) {
      await page.evaluate((x) => { document.documentElement.dataset.theme = x; }, t);
      if (again) await again();
      await sleep(400);
      await shot(name);
    }
    await page.evaluate((w) => { if (w) document.documentElement.dataset.theme = w; else delete document.documentElement.dataset.theme; }, was);
    if (again) await again();
  };
  const nav = (v) => page.click(`#nav button[data-view="${v}"]`);

  await step('welcome', async () => {
    await page.evaluate((d) => localStorage.setItem('recent', JSON.stringify([d])), demo);
    await page.reload();
    await page.waitForSelector('#v-home:not([hidden]) #recent button');
    assert.equal(await page.title(), 'Alfred');
    await both('welcome');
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
    await both('changes');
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
    await both('diff', async () => { await page.click('#status li button'); await f.locator('body').filter({ hasText: 'Second draft' }).waitFor(); });
  });
  await step('save second version', async () => {
    await nav('changes');
    await page.click('#save');
    await page.fill('#msg', 'Revise the notes');
    await page.click('#commit-form button[value="ok"]');
    await nav('versions');
    await page.waitForSelector('#timeline li:has-text("Revise the notes")');
  });
  await step('versions screen', async () => { await both('versions'); });
  await step('timeline click selects the version clicked', async () => {
    // Newest is the first row, oldest the last; main has exactly these two versions here.
    const rows = page.locator('#timeline > li > button');
    const n = await rows.count();
    assert.equal(n, 2, `expected 2 versions, got ${n}`);
    await rows.nth(0).click();
    await sleep(800);
    assert.equal(await page.textContent('#selected'), 'Revise the notes', 'newest click selected the wrong version');
    await rows.nth(n - 1).click();
    await sleep(800);
    assert.equal(await page.textContent('#selected'), 'First version', 'oldest click selected the wrong version');
  });
  await step('create + switch branch', async () => {
    await nav('branches');
    await page.fill('#bname', 'experiment');
    await page.click('#bcreate');
    await page.waitForSelector('#branches li:has-text("experiment")');
    await page.click('#branches li:has-text("experiment") button:first-of-type');
    await page.waitForSelector('#branches span[aria-current="true"]:has-text("experiment")');
    await both('branches');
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
    // async like the dialog plug-in (a synchronous stub hid the data-loss fault in 1.2.1); window.__a is the next answer
    await page.evaluate(() => { window.__c = 0; window.__a = true; window.confirm = async () => { window.__c++; await new Promise((r) => setTimeout(r, 300)); return window.__a; }; });
    await nav('branches');
    await page.click('#branches li:has-text("main") button:first-of-type');
    await page.waitForSelector('#branches span[aria-current="true"]:has-text("main")');
    assert.equal(await page.evaluate(() => window.__c), 1, 'no carry confirm');
    assert(readFileSync(path.join(demo, 'budget.csv'), 'utf8').includes('stamps'));
  });
  await step('answer no to carry keeps branch and file', async () => {
    const before = readFileSync(path.join(demo, 'budget.csv'));
    await page.evaluate(() => { window.__c = 0; window.__a = false; });
    await nav('branches');
    await page.click('#branches li:has-text("experiment") button:first-of-type');
    await sleep(1500);
    assert.equal(await page.evaluate(() => window.__c), 1, 'carry question not asked');
    assert(await page.isVisible('#branches span[aria-current="true"]:has-text("main")'), 'branch changed after no');
    assert(readFileSync(path.join(demo, 'budget.csv')).equals(before), 'file changed after no');
  });
  await step('answer no to replace keeps file', async () => {
    const f = path.join(demo, 'notes.md');
    writeFileSync(f, 'unsaved work\n');
    const before = readFileSync(f);
    await nav('versions');
    await page.click('#timeline > li > button >> nth=-1');
    await page.waitForSelector('#files button');
    await page.click('#files button:has-text("notes.md")');
    await page.waitForSelector('#replace:visible');
    await page.evaluate(() => { window.__c = 0; window.__a = false; });
    await page.click('#replace');
    await sleep(1500);
    assert.equal(await page.evaluate(() => window.__c), 1, 'replace question not asked');
    assert(readFileSync(f).equals(before), 'file replaced after no');
    // yes: replaced only after the answer
    await page.evaluate(() => { window.__a = true; });
    await page.click('#replace');
    await sleep(1500);
    assert(!readFileSync(f).equals(before), 'file not replaced after yes');
  });
  await step('settings + dark theme', async () => {
    await nav('settings');
    await both('settings');
    await page.selectOption('#theme', 'dark');
    assert.equal(await page.getAttribute('html', 'data-theme'), 'dark');
    await shot('dark');
  });
  await step('sync buttons disabled', async () => {
    await nav('changes');
    for (const id of ['push', 'pull']) {
      assert(await page.isDisabled(`#${id}`), `${id} enabled`);
      assert.equal(await page.getAttribute(`#${id}`, 'aria-disabled'), 'true');
    }
  });
  await step('sync hint shows and Escape hides it', async () => {
    await page.focus('.hint-wrap:has(#push) .hint');
    await page.waitForSelector('#push-tip', { state: 'visible' });
    await both('sync-soon');
    await page.keyboard.press('Escape');
    await page.waitForSelector('#push-tip', { state: 'hidden' });
  });
  for (const t of ['light', 'dark']) {
    await step(`language bar contrast ${t}`, async () => {
      await nav('settings');
      await page.selectOption('#theme', t);
      const c = await languageBar();
      contrastRows.push([t, c]);
      assert(c.label >= 4.5 && c.select >= 4.5, `text contrast ${JSON.stringify(c)}`);
      assert(c.border >= 3, `border contrast ${JSON.stringify(c)}`);
    });
  }
  await step('OLED theme persists after restart', async () => {
    await nav('settings');
    await page.selectOption('#theme', 'oled');
    assert.equal(await page.getAttribute('html', 'data-theme'), 'oled');
    assert.equal(await page.evaluate(() => getComputedStyle(document.body).backgroundColor), 'rgb(0, 0, 0)');
    await shot('oled');
    const c = await languageBar();
    contrastRows.push(['oled', c]);
    assert(c.label >= 4.5 && c.select >= 4.5, `text contrast ${JSON.stringify(c)}`);
    assert(c.border >= 3, `border contrast ${JSON.stringify(c)}`);
    await sleep(3000);
    browser = undefined; page = undefined;
    try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* already exited */ }
    await sleep(2000);
    app = launch();
    await sleep(8000);
    await connect();
    assert.equal(await page.getAttribute('html', 'data-theme'), 'oled', 'theme not restored after restart');
    assert.equal(await page.evaluate(() => getComputedStyle(document.body).backgroundColor), 'rgb(0, 0, 0)');
  });
  await step('updates: switch persists and Check now shows a status', async () => {
    await nav('settings');
    await page.uncheck('#autoupd');
    await page.reload();
    await page.waitForSelector('#v-home:not([hidden])');
    await nav('settings');
    assert.equal(await page.isChecked('#autoupd'), false, 'switch not saved');
    await page.check('#autoupd');
    await page.reload();
    await page.waitForSelector('#v-home:not([hidden])');
    await nav('settings');
    assert.equal(await page.isChecked('#autoupd'), true, 'switch not restored');
    // The manifest is not published yet, so this is an error or "up to date": either way a status, no crash.
    await page.click('#ucheck');
    await page.waitForFunction(() => { const t = document.querySelector('#upd-status').textContent; return t.length > 0 && !t.startsWith('Checking'); }, null, { timeout: 40000 });
    assert((await page.textContent('#upd-status')).length > 0);
    await both('updates');
  });
  console.log(contrastLine());
  console.log(results.map((r) => r.join('  ')).join('\n'));
  console.log(`MEMORY idle 8s: ${mem.mb} MB over ${mem.n} processes`);
} catch (e) {
  console.log(results.map((r) => r.join('  ')).join('\n'));
  console.log(contrastLine());
  console.error(e);
  process.exitCode = 1;
} finally {
  await browser?.close().catch(() => {});
  try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* already exited */ }
  await sleep(1000);
  rmSync(demo, { recursive: true, force: true });
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 }); // WebView2 may still hold files for a moment
}
