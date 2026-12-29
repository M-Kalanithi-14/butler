// Drives the release Alfred window over CDP. Synthetic data only.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync, readFileSync, rmSync, mkdtempSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { scan, focusRatio } from './contrast.mjs';
import { docx, png } from './fixtures.mjs';
import { pick, pickBtn, openBtn, entries, close } from './menu.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
// The pictures of the guide are made by guide-pictures.mjs (npm run guide:pictures); these test shots go to a temp folder.
const img = process.env.ALFRED_IMG || path.join(tmpdir(), 'alfred-test-shots');
const port = process.env.ALFRED_PORT || '9222'; // another port lets a second build be tested on the same machine
const demo = process.env.ALFRED_DEMO || 'C:\\demo\\project';
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-profile-'));
const userCfg = path.join(profile, 'butler-user.toml'); // synthetic author, keeps the real user config untouched
// gui.tour = done keeps the guided tour (tour.mjs tests it) out of the way of these steps.
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// Waits depend on what is on screen, not on time, so a loaded machine only makes them slower.
const frames = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
const calm = () => page.waitForFunction(() => document.getAnimations().length === 0);
const settled = () => page.waitForFunction(() => !document.querySelector('button.busy') && !document.getElementById('dlg').open, null, { timeout: 30000 });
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
let perf = null;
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
let hist = null; // synthetic history repository of the history steps
const contrastRows = [];
const contrastLine = () => 'CONTRAST ' + contrastRows.map(([t, c]) => `${t} label ${c.label.toFixed(2)} select ${c.select.toFixed(2)} border ${c.border.toFixed(2)}`).join(' | ');
async function connect() {
  for (let i = 0; i < 60 && !page; i++) {
    try {
      browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
      page = browser.contexts()[0]?.pages()[0];
    } catch { /* not up yet */ }
    if (!page) await sleep(500); // no page yet: wait before the next try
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
  // A picture of the whole screen: the window is made as tall as the page (up to 2000 px) so nothing is cut off or scrolled away.
  const shot = async (n) => {
    const vp = page.viewportSize(), h = await page.evaluate(() => Math.min(document.documentElement.scrollHeight, 2000));
    if (h > vp.height) { await page.setViewportSize({ width: vp.width, height: h }); await frames(); await calm(); }
    await page.evaluate(() => { scrollTo(0, 0); document.getElementById('upd-banner').hidden = true; }); // a real update check may show its banner; it is not part of the pictures
    await page.screenshot({ path: path.join(img, n + '.png') });
    if (h > vp.height) { await page.setViewportSize(vp); await frames(); }
  };
  // The guide shows the light or the dark picture to match the page, so each screen is taken in both themes
  // in the same state: n.png (light) and n.dark.png. `again` shows the screen anew when it was drawn in the old theme (the diff page).
  const both = async (n, again) => {
    await page.mouse.move(1050, 700); // no hover tip in the picture
    const [was, wasList] = await page.evaluate(() => [document.documentElement.dataset.theme || '', document.getElementById('theme').value]);
    for (const [t, name] of [['light', n], ['dark', n + '.dark']]) {
      // the Theme list shows the theme of the picture
      await page.evaluate((x) => { document.documentElement.dataset.theme = x; document.getElementById('theme').value = x; }, t);
      if (again) await again();
      await sleep(400);
      await shot(name);
    }
    await page.evaluate(([w, l]) => { if (w) document.documentElement.dataset.theme = w; else delete document.documentElement.dataset.theme; document.getElementById('theme').value = l; }, [was, wasList]);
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
    // plain words, as in the autosave preview: no Butler heading and no "+1 -0 ~0" marks
    const html = await page.evaluate(() => document.getElementById('diff').srcdoc);
    assert(!html.includes('Butler diff</h1>') && !/\+\d+ -\d+ ~\d+/.test(html) && /\d+ (added|changed|removed)|no changes/.test(html), 'the diff shows the Butler heading or its marks: ' + html.replace(/<style[\s\S]*?<\/style>/g, '').slice(0, 700));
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
  await step('versions screen: compact search, branch and Current chips instead of HEAD ->', async () => {
    assert(await page.isHidden('#s-more-box'));
    await page.click('#s-more');
    assert(await page.isVisible('#s-path'));
    await page.click('#s-more');
    const t = await page.textContent('#timeline');
    assert(!t.includes('HEAD'), 'git jargon in the timeline');
    assert(await page.locator('#timeline .chip-branch').first().isVisible() && await page.locator('#timeline .chip-current').count() === 1, 'chips');
    const [s, l] = await page.evaluate(() => [document.querySelector('#search-form').getBoundingClientRect().bottom, document.querySelector('#timeline').getBoundingClientRect().top]);
    assert(l - s < 80, `list is not directly under the search: ${l - s}`);
    await both('versions');
  });
  await step('timeline click selects the version clicked', async () => {
    // Newest is the first row, oldest the last; main has exactly these two versions here.
    const rows = page.locator('#timeline > li > button');
    const n = await rows.count();
    assert.equal(n, 2, `expected 2 versions, got ${n}`);
    await rows.nth(0).click();
    await page.waitForFunction(() => document.getElementById('selected').textContent === 'Revise the notes').catch(() => {});
    assert.equal(await page.textContent('#selected'), 'Revise the notes', 'newest click selected the wrong version');
    await rows.nth(n - 1).click();
    await page.waitForFunction(() => document.getElementById('selected').textContent === 'First version').catch(() => {});
    assert.equal(await page.textContent('#selected'), 'First version', 'oldest click selected the wrong version');
  });
  await step('create + switch branch', async () => {
    await nav('branches');
    await page.fill('#bname', 'experiment');
    await page.click('#bcreate');
    await page.waitForSelector('#branches li:has-text("experiment")');
    await pick(page, '#branches li:has-text("experiment")', 'Switch');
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
    // Navigation reveals the old list before showBranches replaces its rows and closes their menu.
    await settled();
    const oldRow = await page.$('#branches li');
    assert(oldRow, 'expected a branch row from the previous visit');
    await nav('branches');
    await page.waitForFunction(row => !row.isConnected, oldRow);
    await pick(page, '#branches li:has-text("main")', 'Switch');
    await page.waitForSelector('#branches span[aria-current="true"]:has-text("main")');
    assert.equal(await page.evaluate(() => window.__c), 1, 'no carry confirm');
    assert(readFileSync(path.join(demo, 'budget.csv'), 'utf8').includes('stamps'));
  });
  await step('answer no to carry keeps branch and file', async () => {
    const before = readFileSync(path.join(demo, 'budget.csv'));
    await page.evaluate(() => { window.__c = 0; window.__a = false; });
    await nav('branches');
    await pick(page, '#branches li:has-text("experiment")', 'Switch');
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
    await page.waitForSelector('#f-actions:visible');
    await page.evaluate(() => { window.__c = 0; window.__a = false; });
    await pickBtn(page, '#f-actions', 'Go back to this version');
    await sleep(1500);
    assert.equal(await page.evaluate(() => window.__c), 1, 'replace question not asked');
    assert(readFileSync(f).equals(before), 'file replaced after no');
    // yes: replaced only after the answer
    await page.evaluate(() => { window.__a = true; });
    await pickBtn(page, '#f-actions', 'Go back to this version');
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
  await step('sync buttons disabled without a shared folder', async () => {
    await nav('changes');
    for (const id of ['push', 'pull']) {
      assert(await page.isDisabled(`#${id}`), `${id} enabled`);
      assert.equal(await page.getAttribute(`#${id}`, 'aria-disabled'), 'true');
    }
  });
  await step('sync hint shows where to add a folder and Escape hides it', async () => {
    await page.focus('.hint-wrap:has(#push) .hint');
    await page.waitForSelector('#push-tip', { state: 'visible' });
    assert(/Add a shared folder first/.test(await page.textContent('#push-tip')));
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
    await connect(); // retries until the window answers
    await page.waitForFunction(() => document.documentElement.dataset.theme === 'oled' && document.querySelector('#nav button'), null, { timeout: 60000 });
    assert.equal(await page.getAttribute('html', 'data-theme'), 'oled', 'theme not restored after restart');
    assert.equal(await page.evaluate(() => getComputedStyle(document.body).backgroundColor), 'rgb(0, 0, 0)');
  });
  await step('updates: the four choices persist and Check now shows a status', async () => {
    await nav('settings');
    await page.check('input[name=updmode][value=off]');
    await page.waitForFunction(async () => (await appCall('update_mode', {})).mode === 'off');
    await page.reload();
    await page.waitForSelector('#v-home:not([hidden])');
    await nav('settings');
    assert.equal(await page.isChecked('input[name=updmode][value=off]'), true, 'choice not saved');
    // download and install are saved but not left on: a start with them would look for the real release
    for (const m of ['download', 'install']) {
      await page.check(`input[name=updmode][value=${m}]`);
      await page.waitForFunction(async (m) => (await appCall('update_mode', {})).mode === m, m);
    }
    await page.check('input[name=updmode][value=notify]');
    await page.waitForFunction(async () => (await appCall('update_mode', {})).mode === 'notify');
    await page.reload();
    await page.waitForSelector('#v-home:not([hidden])');
    await nav('settings');
    assert.equal(await page.isChecked('input[name=updmode][value=notify]'), true, 'choice not restored');
    // The manifest is not published yet, so this is an error or "up to date": either way a status, no crash.
    await page.click('#ucheck');
    await page.waitForFunction(() => { const t = document.querySelector('#upd-status').textContent; return t.length > 0 && !t.startsWith('Checking'); }, null, { timeout: 40000 });
    assert((await page.textContent('#upd-status')).length > 0);
    await both('updates');
  });
  // SPEC-004 T-5: history tools, the merge screen and retention, on a synthetic repository of its own.
  await nav('home');
  hist = `${demo}-history`; // a short synthetic path: screenshots show it in the status bar
  rmSync(hist, { recursive: true, force: true });
  mkdirSync(hist, { recursive: true });
  const proj = path.join(hist, 'proj');
  const waitSel = (sel, st) => page.waitForSelector(sel, { timeout: 8000, ...(st ? { state: st } : {}) }).catch(async () => { throw new Error(`no ${sel}; error: ${await page.textContent("#error")}; notice: ${await page.textContent("#notice")}`); });
  const saveVersion = async (msg) => {
    await nav('changes');
    await page.click('#save');
    await page.fill('#msg', msg);
    await page.click('#commit-form button[value="ok"]');
    await settled();
  };
  await step('history: a repository with two versions', async () => {
    mkdirSync(proj);
    writeFileSync(path.join(proj, 'a.txt'), 'alpha\nbeta\n');
    writeFileSync(path.join(proj, 'b.txt'), 'one\ntwo\n');
    await page.fill('#path', proj);
    await page.click('#create');
    await page.waitForSelector('#status li');
    await saveVersion('Base');
    await nav('versions');
    await page.waitForSelector('#timeline li:has-text("Base")', { timeout: 5000 }).catch(async (e) => { throw new Error('Base not saved; timeline: ' + (await page.textContent('#timeline')) + ' error: ' + (await page.textContent('#error'))); });
    await nav('changes');
    writeFileSync(path.join(proj, 'a.txt'), 'alpha\nbeta\ngamma\n');
    await saveVersion('Second');
    await nav('versions');
    await page.waitForSelector('#timeline li:has-text("Second")');
  });
  await step('search finds a line and opens its version', async () => {
    await page.fill('#s-text', 'gamma');
    await page.click('#s-go');
    await page.waitForSelector('#s-results li button');
    await page.click('#s-results li button');
    await page.waitForFunction(() => document.querySelector('#selected').textContent === 'a.txt');
    await shot('search');
  });
  await step('who changed this: blame lists the lines', async () => {
    await pickBtn(page, '#f-actions', 'Who changed');
    await page.waitForSelector('#blame-list li');
    assert((await page.textContent('#blame-list')).includes('gamma'));
    await shot('blame');
  });
  await step('revert this version undoes it', async () => {
    await nav('versions');
    await page.click('#timeline li button:has-text("Second")');
    await page.waitForSelector('#version-actions:not([hidden])');
    await page.evaluate(() => { window.confirm = async () => { await new Promise((r) => setTimeout(r, 300)); return true; }; });
    await pickBtn(page, '#v-actions', 'Revert this version');
    await sleep(500); // the question is answered after 300 ms, then the step runs
    await settled();
    for (let i = 0; i < 40 && readFileSync(path.join(proj, 'a.txt'), 'utf8').includes('gamma'); i++) await sleep(150);
    const diag = `error: ${await page.textContent('#error')} notice: ${await page.textContent('#notice')}`;
    assert(!readFileSync(path.join(proj, 'a.txt'), 'utf8').includes('gamma'), `revert did not undo the version; ${diag}`);
  });
  await step('stash changes, restore them, delete a stash after confirm', async () => {
    writeFileSync(path.join(proj, 'a.txt'), 'wip\n');
    await nav('changes');
    await page.fill('#st-note', 'wip');
    await page.click('#st-push');
    await page.waitForSelector('#stashes li:has-text("wip")');
    assert.equal(readFileSync(path.join(proj, 'a.txt'), 'utf8'), 'alpha\nbeta\n');
    await pick(page, '#stashes li:has-text("wip")', 'Restore stashed changes');
    await page.waitForFunction(() => document.querySelectorAll('#stashes li').length === 0);
    assert.equal(readFileSync(path.join(proj, 'a.txt'), 'utf8'), 'wip\n');
    writeFileSync(path.join(proj, 'b.txt'), 'changed\n');
    await page.fill('#st-note', 'drop me');
    await page.click('#st-push');
    await page.waitForSelector('#stashes li:has-text("drop me")');
    await page.evaluate(() => { window.confirm = async () => { await new Promise((r) => setTimeout(r, 300)); return true; }; });
    await pick(page, '#stashes li:has-text("drop me")', 'Delete');
    await page.waitForFunction(() => document.querySelectorAll('#stashes li').length === 0);
  });
  await step('merge: two-file conflict, keep mine on one and keep theirs on the other, then finish', async () => {
    await nav('branches');
    await page.fill('#bname', 'draft');
    await page.click('#bcreate');
    await waitSel('#branches li:has-text("draft")');
    await pick(page, '#branches li:has-text("draft")', 'Switch');
    await waitSel('#branches span[aria-current="true"]:has-text("draft")');
    writeFileSync(path.join(proj, 'a.txt'), 'alpha\nDRAFT\n');
    writeFileSync(path.join(proj, 'b.txt'), 'one\nDRAFT2\n');
    await saveVersion('Draft work');
    await nav('branches');
    await pick(page, '#branches li:has-text("main")', 'Switch');
    await waitSel('#branches span[aria-current="true"]:has-text("main")');
    writeFileSync(path.join(proj, 'a.txt'), 'alpha\nMAIN\n');
    writeFileSync(path.join(proj, 'b.txt'), 'one\nMAIN2\n');
    await saveVersion('Main work');
    await nav('branches');
    await pick(page, '#branches li:has-text("draft")', 'Merge');
    await waitSel('#v-merge:not([hidden])');
    await waitSel('#merge-files li:has-text("a.txt")');
    await page.click('#merge-start');
    await page.waitForFunction(() => document.querySelectorAll('#merge-conflicts li').length === 2);
    const names = await page.$$eval('#merge-conflicts li button', (bs) => bs.map((b) => b.textContent.trim()));
    const main = { 'a.txt': 'alpha\nMAIN\n', 'b.txt': 'one\nMAIN2\n' };
    const draft = { 'a.txt': 'alpha\nDRAFT\n', 'b.txt': 'one\nDRAFT2\n' };
    await page.click('#merge-conflicts li button');
    await waitSel('#merge-side:not([hidden])');
    await shot('merge');
    await pickBtn(page, '#merge-actions', 'Keep mine');
    await page.waitForFunction(() => document.querySelectorAll('#merge-conflicts li').length === 1);
    await page.click('#merge-conflicts li button');
    await waitSel('#merge-side:not([hidden])');
    await page.evaluate(() => { window.confirm = async () => { await new Promise((r) => setTimeout(r, 300)); return true; }; });
    await pickBtn(page, '#merge-actions', 'Keep theirs');
    await waitSel('#merge-finish:not([disabled])');
    await page.click('#merge-finish');
    await page.waitForFunction(() => document.querySelector('#v-merge').hidden, null, { timeout: 30000 }).catch(() => {});
    assert(await page.evaluate(() => document.querySelector('#v-merge').hidden), `merge still open; notice=${await page.textContent('#notice')} error=${await page.textContent('#error')} conflicts=${await page.textContent('#merge-conflicts')} left=${await page.textContent('#merge-left')}`);
    assert.equal(readFileSync(path.join(proj, names[0]), 'utf8'), main[names[0]], 'keep mine');
    assert.equal(readFileSync(path.join(proj, names[1]), 'utf8'), draft[names[1]], 'keep theirs');
  });
  await step('retention: custom days are validated, then 45 is saved', async () => {
    await nav('settings');
    await page.selectOption('#ret-days', 'custom');
    await page.fill('#ret-custom', '0');
    await page.click('#ret-save');
    await page.waitForSelector('#ret-error:not([hidden])');
    assert.equal(await page.getAttribute('#ret-custom', 'aria-invalid'), 'true');
    await page.fill('#ret-custom', '45');
    await page.click('#ret-save');
    await page.waitForFunction(() => document.querySelector('#ret-status').textContent.length > 0 && document.querySelector('#ret-error').hidden);
    await shot('retention');
    await nav('home');
    await page.locator('#recent button', { hasText: proj }).click();
    await page.waitForSelector('#status li, #clean:not([hidden])');
    await nav('settings');
    assert.equal(await page.inputValue('#ret-days'), 'custom', 'custom not restored');
    assert.equal(await page.inputValue('#ret-custom'), '45', 'days not saved');
  });
  // A merge left in conflict, to scan the conflict screen in every theme.
  await step('a second merge conflict is left open for the contrast scan', async () => {
    await nav('branches');
    await page.fill('#bname', 'clash');
    await page.click('#bcreate');
    await waitSel('#branches li:has-text("clash")');
    await pick(page, '#branches li:has-text("clash")', 'Switch');
    await waitSel('#branches span[aria-current="true"]:has-text("clash")');
    writeFileSync(path.join(proj, 'a.txt'), 'clash side\n');
    await saveVersion('Clash work');
    await nav('branches');
    await pick(page, '#branches li:has-text("main")', 'Switch');
    await waitSel('#branches span[aria-current="true"]:has-text("main")');
    writeFileSync(path.join(proj, 'a.txt'), 'main side\n');
    await saveVersion('Main side');
    await nav('branches');
    await pick(page, '#branches li:has-text("clash")', 'Merge');
    await waitSel('#v-merge:not([hidden])');
    await page.click('#merge-start');
    await page.waitForFunction(() => document.querySelectorAll('#merge-conflicts li').length === 1);
  });
  // AC-9: every screen in every theme, text >= 4.5 (large 3) and visible control boundaries >= 3.
  const minima = {};
  let diffPages = 0, insDel = 0;
  const screens = {
    home: async () => { await nav('home'); },
    changes: async () => { await nav('changes'); },
    'save dialog': async () => { await nav('changes'); await page.click('#save'); await page.waitForSelector('#dlg[open]'); },
    versions: async () => {
      await nav('versions');
      await page.click('#timeline > li > button');
      await page.waitForSelector('#files li button');
      await page.click('#files li button');
      await page.waitForSelector('#file-actions:not([hidden])');
      await pickBtn(page, '#f-actions', 'Who changed');
      await page.waitForSelector('#blame-list li');
    },
    branches: async () => { await nav('branches'); },
    'update banner and error bar': async () => {
      await nav('home');
      await page.evaluate(() => { $('upd-banner-text').textContent = 'Alfred 9.9.9 is available.'; $('upd-banner').hidden = false; $('error').textContent = 'Something went wrong: example'; $('error').hidden = false; });
    },
    'search results': async () => {
      await page.evaluate(() => { $('upd-banner').hidden = true; $('error').hidden = true; });
      await nav('versions');
      await page.fill('#s-text', 'alpha');
      await page.click('#s-more');
      await page.click('#s-go');
      await page.waitForSelector('#s-results li button');
    },
    'hover and focus states': async () => {
      await nav('changes');
      for (const sel of ['#save', '#st-push', '#nav button[data-view="versions"]', '#st-note']) {
        await page.hover(sel);
        // The whole body is scanned: the previous button can still be fading out.
        await page.evaluate(async (selector) => {
          let previous;
          for (let frame = 0; frame < 300; frame++) {
            await new Promise(requestAnimationFrame);
            const colours = [...document.querySelectorAll('button, input[role=switch]')].map(el => {
              const s = getComputedStyle(el);
              return [s.color, s.backgroundColor, s.borderTopColor].join('/');
            }).join('|');
            if (document.getAnimations().some(a => a instanceof CSSTransition)) previous = undefined;
            else if (colours === previous) return;
            else previous = colours;
          }
          throw new Error(`Hover colours did not settle: ${selector}`);
        }, sel);
        const r = await page.evaluate(scan, 'body');
        assert.equal(r.fails.length, 0, `hover ${sel}: ${r.fails.join('; ')}`);
      }
      for (const sel of ['#save', '#st-note', '#lang', '#nav button[data-view="settings"]']) {
        await page.focus(sel); await page.keyboard.press('Tab'); await page.keyboard.press('Shift+Tab'); // keyboard modality, so :focus-visible applies
        const f = await page.evaluate(focusRatio, sel);
        assert(f.style !== 'none' && f.width >= 2 && f.ratio >= 3, `focus ring on ${sel}: ${JSON.stringify(f)}`);
      }
      await page.mouse.move(0, 0);
    },
    'merge conflict': async () => {
      await page.evaluate(() => showMerge(null));
      await page.waitForSelector('#merge-conflicts li button');
      await page.click('#merge-conflicts li button');
      await page.waitForSelector('#merge-side:not([hidden])');
    },
    settings: async () => { await nav('settings'); },
    about: async () => { await nav('about'); },
  };
  for (const theme of ['light', 'dark', 'oled']) {
    await step(`contrast AA ${theme}`, async () => {
      await page.evaluate((t) => applyTheme(t), theme);
      const min = { text: 99, ui: 99 };
      for (const [name, go] of Object.entries(screens)) {
        await go();
        await frames(); await calm();
        const r = await page.evaluate(scan, 'body');
        min.text = Math.min(min.text, r.minText); min.ui = Math.min(min.ui, r.minUi);
        assert(r.text > 0, `${name}: nothing scanned`);
        assert.equal(r.fails.length, 0, `${theme} ${name}: ${r.fails.join('; ')}`);
        // the diff pages inside the window follow the theme too: same limits, and no white page in dark or OLED
        for (const id of ['#diff', '#side-mine', '#side-theirs']) {
          if (!(await page.isVisible(id)) || !(await page.evaluate((i) => !!document.querySelector(i).srcdoc, id))) continue;
          const fr = await (await page.$(id)).contentFrame();
          await fr.waitForSelector('body > *'); // the page has loaded
          const d = await fr.evaluate(scan, 'body');
          assert(d.text > 0, `${theme} ${name} ${id}: nothing scanned in the diff page`);
          assert.equal(d.fails.length, 0, `${theme} ${name} ${id}: ${d.fails.join('; ')}`);
          min.text = Math.min(min.text, d.minText);
          const bg = await fr.evaluate(() => getComputedStyle(document.body).backgroundColor);
          assert.equal(bg === 'rgb(255, 255, 255)', theme === 'light', `${theme} ${name} ${id}: page background ${bg}`);
          diffPages++;
          if (id !== '#diff') { assert((await fr.evaluate(() => document.querySelectorAll('ins, del').length)) > 0); insDel++; }
        }
        if (name === 'save dialog') await page.keyboard.press('Escape');
      }
      minima[theme] = min;
    });
  }
  await step('diff pages were scanned in every theme, with added and removed words', async () => { assert(diffPages >= 6 && insDel >= 3, `${diffPages} diff pages, ${insDel} with added and removed words`); });
  await step('cancel the open merge', async () => {
    await page.evaluate(() => { window.confirm = async () => { await new Promise((r) => setTimeout(r, 300)); return true; }; });
    await page.evaluate(() => begin('test').call('merge_abort'));
    await page.evaluate(() => refresh());
  });
  await step('visible keyboard focus on a nav button and a field', async () => {
    for (const sel of ['#nav button[data-view="settings"]', '#lang']) {
      await page.focus(sel);
      await page.keyboard.press('Tab'); await page.keyboard.press('Shift+Tab');
      const o = await page.evaluate((s) => { const cs = getComputedStyle(document.querySelector(s)); return [cs.outlineStyle, parseFloat(cs.outlineWidth)]; }, sel);
      assert(o[0] !== 'none' && o[1] >= 2, `no focus outline on ${sel}: ${o}`);
    }
  });
  // AC-10: the branch graph. Two branches, a merge, a tag and a milestone, built with the CLI in a synthetic folder.
  const butler = process.env.BUTLER_EXE || path.resolve(here, '../../../../target/release/butler.exe');
  // Any failing CLI call fails the test, with the command, its exit code and both output streams (nothing is tolerated).
  const cli = (cwd, ...a) => {
    for (let tries = 0; ; tries++) {
    try { return execFileSync(butler, a, { cwd, env: { ...process.env, BUTLER_USER_CONFIG: userCfg }, stdio: 'pipe' }); } catch (e) {
      if (e.status === null && tries < 2) continue; // not an answer of Butler: the process was cut off (a loaded machine)
      throw new Error(`butler ${a.join(' ')} failed in ${cwd}: exit ${e.status}\nstdout: ${e.stdout}\nstderr: ${e.stderr}`);
    }
    }
  };
  const gdir = `${demo}-graph`;
  const openFolder = async (dir) => { await nav('home'); await page.fill('#path', dir); await page.click('#open'); await waitSel('#status li, #clean:not([hidden])'); await nav('versions'); await waitSel('#graph-slot .gnode'); await sleep(600); };
  // Dot centre against its row's centre, for every row (in px).
  const misalign = () => page.evaluate(() => {
    const rows = [...document.querySelector('#timeline').children];
    return Math.max(...rows.map((li, i) => {
      const b = li.firstElementChild.getBoundingClientRect(), d = document.querySelector(`#graph-slot .gnode[data-row="${i}"] .dot`).getBoundingClientRect();
      return Math.abs(b.top + b.height / 2 - (d.top + d.height / 2));
    }));
  });
  await step('graph: two branches, a merge, a tag and a milestone are drawn', async () => {
    rmSync(gdir, { recursive: true, force: true });
    mkdirSync(gdir, { recursive: true });
    const w = (f, t) => writeFileSync(path.join(gdir, f), t);
    cli(gdir, 'init', '.');
    w('base.txt', 'base\n'); cli(gdir, 'commit', '-m', 'Base');
    cli(gdir, 'branch', 'create', 'draft'); cli(gdir, 'switch', 'draft');
    w('d1.txt', 'one\n'); cli(gdir, 'commit', '-m', 'Draft one');
    w('d2.txt', 'two\n'); cli(gdir, 'commit', '-m', 'Draft two');
    cli(gdir, 'switch', 'main');
    w('m1.txt', 'main\n'); cli(gdir, 'commit', '-m', 'Main work');
    cli(gdir, 'tag', 'pre-merge');
    cli(gdir, 'merge', 'draft');
    cli(gdir, 'milestone', 'v1', '-m', 'first');
    await openFolder(gdir);
    const g = await page.evaluate(() => ({ rows: state.graph.rows.length, kinds: state.graph.edges.map((e) => e.kind), lanes: state.graph.lane_count }));
    assert.equal(g.rows, 5, JSON.stringify(g));
    assert(g.kinds.includes('open') && g.kinds.includes('close') && g.lanes === 2, JSON.stringify(g));
    const d = await page.evaluate(() => ({
      edges: document.querySelectorAll('#graph-slot .edge').length, dots: document.querySelectorAll('#graph-slot .gnode').length,
      xs: [...new Set([...document.querySelectorAll('#graph-slot .gnode')].map((n) => n.getAttribute('transform').match(/translate\(([\d.]+)/)[1]))].length,
      milestone: document.querySelectorAll('#graph-slot .dot.milestone').length, ring: document.querySelectorAll('#graph-slot .ring').length,
      tags: document.querySelectorAll('#graph-slot .tagmark').length,
      chip: (() => { const c = document.querySelector('#timeline .chip-branch'), dot = document.querySelector('#graph-slot .gnode[data-row="0"] .dot'); return { text: c.textContent, chip: getComputedStyle(c).color, dot: getComputedStyle(dot).fill, border: getComputedStyle(c).borderTopColor }; })(),
      colours: new Set([...document.querySelectorAll('#graph-slot .edge')].map((e) => getComputedStyle(e).stroke)).size,
    }));
    assert.equal(d.edges, g.kinds.length); assert.equal(d.dots, 5); assert.equal(d.xs, 2, 'two lanes'); assert.equal(d.milestone, 1);
    assert.equal(d.ring, 1); assert(d.tags >= 1);
    assert.equal(d.chip.text, 'main'); assert.equal(d.chip.chip, d.chip.dot, 'branch chip is not in its lane colour'); assert.equal(d.chip.border, d.chip.dot);
    assert(d.colours >= 2, 'each branch has its own colour');
    assert.equal(await page.locator('#graph-slot .lname, #graph-slot .swatch').count(), 0, 'separate name column is gone');
    assert(!(await page.textContent('#timeline')).includes('HEAD'));
    assert((await misalign()) <= 2, `rows and dots are ${await misalign()} px apart`);
    await page.evaluate(() => { $('s-results').replaceChildren(); $('s-text').value = ''; $('s-more-box').hidden = true; $('s-more').setAttribute('aria-expanded', 'false'); applyTheme('light'); });
    await frames(); await calm();
    await shot('graph');
  });
  await step('graph: click, Enter and arrows select the version of that dot; hover lights the row', async () => {
    const pickBy = async (i) => { await page.click(`#graph-slot .gnode[data-row="${i}"] .hit`); await page.waitForFunction((k) => state.rev === state.graph.rows[k].id, i); };
    for (const i of [3, 1]) {
      await pickBy(i);
      const r = await page.evaluate((n) => ({ rev: state.rev, id: state.graph.rows[n].id, sel: document.querySelector('#selected').textContent, msg: state.graph.rows[n].message, cur: [...document.querySelectorAll('#timeline button[aria-current="true"]')].map((b) => b.dataset.id) }), i);
      assert.equal(r.rev, r.id, 'wrong version selected'); assert.equal(r.sel, r.msg); assert.deepEqual(r.cur, [r.id]);
    }
    await page.focus('#graph-slot .gnode[data-row="0"]');
    await page.keyboard.press('ArrowDown');
    assert.equal(await page.evaluate(() => document.activeElement.dataset.row), '1');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => state.rev === state.graph.rows[2].id).catch(() => {});
    assert.equal(await page.evaluate(() => state.rev === state.graph.rows[2].id), true, 'Enter on the third dot');
    const want = await page.evaluate(() => `Version ${state.graph.rows[2].message}, branch `); // rows tie on the second, so read the order from the layout
    assert((await page.getAttribute('#graph-slot .gnode[data-row="2"]', 'aria-label')).startsWith(want));
    await page.hover('#graph-slot .gnode[data-row="3"] .hit');
    assert(await page.evaluate(() => document.querySelector('#timeline').children[3].firstElementChild.classList.contains('hl')), 'row not lit by dot');
    await page.mouse.move(0, 0);
    await page.hover('#timeline > li:nth-child(2) > button');
    assert(await page.evaluate(() => document.querySelector('#graph-slot .gnode[data-row="1"]').classList.contains('hl')), 'dot not lit by row');
    await page.mouse.move(0, 0);
  });
  await step('graph: dots stay on their rows when an autosave group is expanded', async () => {
    // Autosaves sit on a hidden ref, so a folded group is injected into the answer of `graph` (same shape as the core gives).
    await page.evaluate(() => {
      const row = state.graph.rows[1];
      row.autosave_group = 3;
      row.members = [0, 1, 2].map((k) => ({ id: row.id, message: `Autosaved work ${k}`, author: row.author, time: row.time, tz_offset_min: row.tz_offset_min }));
      paintTimeline(state.graph);
    });
    await frames();
    assert((await misalign()) <= 2, `folded: ${await misalign()}`);
    await page.click('#timeline > li:nth-child(2) > button');
    await page.waitForSelector('#timeline > li:nth-child(2) > ul:not([hidden])');
    await frames();
    assert((await misalign()) <= 2, `expanded: ${await misalign()}`);
    const h = await page.evaluate(() => document.querySelector('#graph-slot svg').getBoundingClientRect().height - (document.querySelector('#timeline').getBoundingClientRect().bottom - document.querySelector('#graph-slot').getBoundingClientRect().top));
    assert(Math.abs(h) <= 2, `graph height differs from the list by ${h}`);
    await page.click('#timeline > li:nth-child(2) > button');
    await frames();
    assert((await misalign()) <= 2, 'collapsed again');
  });
  await step('graph: Show all branches redraws', async () => {
    await page.evaluate(() => renderTimeline());
    await page.check('#g-all');
    await page.waitForFunction(() => state.all === true);
    await frames();
    assert((await misalign()) <= 2);
    await page.uncheck('#g-all');
    await frames();
  });
  // SPEC-004 FR-12: normal situations show no error to a beginner. The first version has no parent.
  const fdir = `${demo}-first`;
  const fileBtn = (name) => page.locator('#files li button', { hasText: name });
  const diffText = () => page.evaluate(() => $('diff').srcdoc);
  const noErrors = async () => { assert.equal(await page.isHidden('#error'), true, await page.textContent('#error')); assert.equal(await page.isHidden('#f-error'), true); assert.equal(await page.isHidden('#v-error'), true); };
  await step('first version: a Word file, a table and a picture show as new, with their content', async () => {
    rmSync(fdir, { recursive: true, force: true });
    mkdirSync(fdir, { recursive: true });
    writeFileSync(path.join(fdir, 'report.docx'), docx(['Opening paragraph of the report']));
    writeFileSync(path.join(fdir, 'rows.csv'), 'id,name\n1,Ann\n2,Bo\n');
    writeFileSync(path.join(fdir, 'scan.png'), png(32, 24));
    cli(fdir, 'init', '.');
    cli(fdir, 'commit', '-m', 'First version');
    await openFolder(fdir);
    await page.click('#timeline > li:first-child > button');
    await page.waitForFunction(() => $('files').children.length === 3);
    await noErrors();
    assert((await page.textContent('#v-note')).includes('everything in it is new'));
    await page.waitForFunction(() => !document.getElementById('v-actions').disabled); // set after the file list
    await openBtn(page, '#v-actions');
    const revert = (await entries(page)).find((e) => e.text.includes('Revert this version'));
    assert(revert.off.includes('nothing to go back to'), 'revert of the first version must be off, with the reason');
    await close(page);
    for (const [f, want] of [['report.docx', 'Opening paragraph of the report'], ['rows.csv', 'Ann'], ['scan.png', 'data:image/png;base64,']]) {
      await fileBtn(f).click();
      await page.waitForFunction((w) => $('diff').srcdoc.includes(w), want);
      await frames();
      await noErrors();
      assert((await diffText()).includes('added'), `${f} is not shown as added`);
      assert.equal(await page.isDisabled('#f-actions'), false);
    }
    assert((await diffText()).includes('32x24'));
  });
  await step('removed file: its note, restore from the version before; renamed file listed; nothing to save is no error', async () => {
    rmSync(path.join(fdir, 'rows.csv'));
    cli(fdir, 'commit', '-m', 'Remove rows');
    await openFolder(fdir);
    await page.click('#timeline > li:first-child > button');
    await page.waitForFunction(() => $('files').children.length === 1);
    assert.equal(await page.isHidden('#v-note'), true, 'only the first version and merges carry a note');
    await fileBtn('rows.csv').click();
    await page.waitForFunction(() => !$('f-note').hidden);
    assert((await page.textContent('#f-note')).includes('removed in this version'));
    await page.waitForFunction(() => !$('f-actions').disabled);
    await page.evaluate(() => { window.confirm = async () => { await new Promise((r) => setTimeout(r, 300)); return true; }; });
    await pickBtn(page, '#f-actions', 'Go back to this version');
    await page.waitForFunction(() => $('notice').textContent.includes('rows.csv'));
    assert(existsSync(path.join(fdir, 'rows.csv')), 'the file did not come back');
    await noErrors();
    // a renamed file appears in Changes
    cli(fdir, 'commit', '-m', 'Back');
    execFileSync('cmd', ['/c', 'rename', path.join(fdir, 'report.docx'), 'summary.docx']);
    await openFolder(fdir);
    await nav('changes');
    await page.waitForFunction(() => $('status').textContent.includes('summary.docx'));
    assert((await page.textContent('#status')).includes('report.docx'), 'the old name is shown');
    await page.click('#status li button');
    await page.waitForFunction(() => $('diff').srcdoc.includes('summary.docx'));
    await noErrors();
    // saving a clean folder says so, in plain words
    await page.click('#save'); await page.fill('#msg', 'Renamed'); await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => $('notice').textContent.includes('Saved'));
    await page.click('#save'); await page.fill('#msg', 'Again'); await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => $('notice').textContent.includes('Nothing to save'));
    await noErrors();
    await page.click('#st-push');
    await page.waitForFunction(() => $('notice').textContent.includes('Nothing to put aside'));
    await noErrors();
    await openFolder(gdir); // the steps after this one use the graph folder
    rmSync(fdir, { recursive: true, force: true });
    rmSync(`${fdir} restored`, { recursive: true, force: true });
  });
  await step('busy state: a second button pressed for the same action joins the first and both are cleared at the end', async () => {
    await nav('changes');
    const r = await page.evaluate(async () => {
      const a = $('save'), b = $('st-push');
      let run;
      a.focus(); const p1 = act('probe', () => new Promise((x) => { run = x; }));
      b.focus(); const p2 = act('probe', async () => {});
      const during = [a, b].map((x) => x.getAttribute('aria-busy'));
      run(); await p1; await p2;
      return { during, after: [a, b].map((x) => x.getAttribute('aria-busy')), left: document.querySelectorAll('.busy, [aria-busy]').length };
    });
    assert.deepEqual(r.during, ['true', 'true']);
    assert.deepEqual(r.after, [null, null]);
    assert.equal(r.left, 0);
    await nav('versions'); // the next steps use the list of versions
  });
  // Stale answers: the test slows chosen answers down by wrapping invoke, then shows the newer choice wins.
  const slowInvoke = () => page.evaluate(() => {
    const old = window.__TAURI__, inv = old.core.invoke.bind(old.core); // the core object is read-only, so the whole API object is replaced
    window.__slow = { hits: 0, rule: null };
    const invoke = async (c, a) => {
      const r = inv(c, a), ms = c === 'call' && window.__slow.rule ? window.__slow.rule(a) : 0;
      if (ms) { window.__slow.hits++; await new Promise((x) => setTimeout(x, ms)); }
      return r;
    };
    window.__TAURI__ = { ...old, dialog: old.dialog, core: { ...old.core, invoke } };
  });
  await step('stale answers: the newer version selection, its files and its buttons win', async () => {
    await slowInvoke();
    const rows = await page.evaluate(() => state.graph.rows.map((r) => ({ id: r.id, message: r.message })));
    const A = rows.find((r) => r.message === 'Draft two'), B = rows.find((r) => r.message === 'Draft one');
    await page.evaluate((id) => { window.__slow.rule = (a) => (a.cmd === 'show' && a.args.rev === id ? 2000 : 0); }, A.id);
    await page.click(`#timeline button[data-id="${A.id}"]`);
    assert(await page.isDisabled('#v-actions'), 'the list of the version is open to use while the version loads');
    await page.click(`#timeline button[data-id="${B.id}"]`);
    await sleep(3000); // the slow answer for A has arrived by now
    assert(await page.evaluate(() => window.__slow.hits) > 0, 'the answer was not delayed');
    const r = await page.evaluate(() => ({ rev: state.rev, sel: $('selected').textContent, files: [...document.querySelectorAll('#files li')].map((l) => l.textContent), off: $('v-actions').disabled }));
    assert.equal(r.rev, B.id); assert.equal(r.sel, 'Draft one'); assert(r.files.join().includes('d1.txt') && !r.files.join().includes('d2.txt'), JSON.stringify(r.files));
    assert.equal(r.off, false, 'the list is still disabled');
    await page.evaluate(() => { window.confirm = async () => { await new Promise((r) => setTimeout(r, 300)); return true; }; });
    await pickBtn(page, '#v-actions', 'Revert this version');
    await page.waitForFunction(() => state.graph.rows[0].message.includes('Draft one'), null, { timeout: 15000 }).catch(() => {});
    await settled();
    const top = await page.evaluate(() => state.graph.rows[0].message);
    assert(top.includes('Draft one'), `revert acted on another version: ${top}`);
    await page.evaluate(() => { window.__slow.rule = null; });
  });
  await step('stale answers: a slow answer for the old folder never replaces the new folder', async () => {
    const other = `${demo}-other`;
    rmSync(other, { recursive: true, force: true });
    mkdirSync(other, { recursive: true });
    cli(other, 'init', '.');
    writeFileSync(path.join(other, 'o.txt'), 'o\n'); cli(other, 'commit', '-m', 'Other only');
    await page.evaluate((d) => { window.__slow.hits = 0; window.__slow.rule = (a) => (a.cmd === 'graph' && a.args.repo === d ? 2500 : 0); }, gdir);
    await page.evaluate(() => { renderTimeline(); }); // slow, for the folder that is open now
    await sleep(200);
    await page.evaluate(() => { window.__slow.rule = null; });
    await nav('home');
    await page.fill('#path', other);
    await page.click('#open');
    await page.waitForSelector('#status li, #clean:not([hidden])');
    await nav('versions');
    await page.waitForFunction(() => state.graph && state.graph.rows[0] && state.graph.rows[0].message === 'Other only');
    await sleep(3200); // the old answer arrives now
    const m = await page.evaluate(() => ({ rows: state.graph.rows.map((r) => r.message), list: $('timeline').textContent, hits: window.__slow.hits }));
    assert(m.hits > 0, 'the answer was not delayed');
    assert.deepEqual(m.rows, ['Other only']); assert(m.list.includes('Other only') && !m.list.includes('Draft'), m.list);
    rmSync(other, { recursive: true, force: true });
  });
  await step('graph: 1,000 versions draw and scroll smoothly', async () => {
    const big = `${demo}-big`;
    rmSync(big, { recursive: true, force: true });
    mkdirSync(big, { recursive: true });
    cli(big, 'init', '.');
    writeFileSync(path.join(big, 'f.txt'), 'x\n'); cli(big, 'commit', '-m', 'v0');
    cli(big, 'branch', 'create', 'side'); cli(big, 'switch', 'side'); cli(big, 'commit', '--allow-empty', '-m', 'side work'); cli(big, 'switch', 'main');
    for (let i = 1; i < 1000; i++) cli(big, 'commit', '--allow-empty', '-m', `v${i}`);
    cli(big, 'merge', 'side');
    await openFolder(big);
    const m = await page.evaluate(async () => {
      state.limit = 1100;
      const t0 = performance.now();
      await renderTimeline();
      const render = performance.now() - t0;
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
      const t1 = performance.now(); drawGraph(); const draw = performance.now() - t1;
      // scroll through the list and note the longest frame
      let worst = 0, last = performance.now();
      const pane = document.getElementById('tl-pane'), dist = pane.scrollHeight - pane.clientHeight;
      for (let k = 1; k <= 40; k++) {
        pane.scrollTop = (dist * k) / 40;
        await new Promise((r) => requestAnimationFrame(r));
        const now = performance.now(); worst = Math.max(worst, now - last); last = now;
      }
      pane.scrollTop = 0;
      return { rows: state.graph.rows.length, nodes: document.querySelectorAll('#graph-slot .gnode').length, render, draw, worst, more: state.graph.more };
    });
    perf = m;
    assert(m.rows >= 1000 && m.nodes === m.rows, JSON.stringify(m));
    assert(m.draw < 600 && m.worst < 250, `too slow: ${JSON.stringify(m)}`);
  });
  // SPEC-004 AC-24 (FR-28): 30 branches and 1,000 versions in one pane.
  await step('graph pane: 30 branches, 1,000 versions; every lane and row by mouse and by keyboard, dots on their rows, bar in view, at 800 and 1440 px', async () => {
    await page.evaluate(() => { document.getElementById('upd-banner').hidden = true; }); // a real update check may show it and move the pane down; not part of this test
    const big = `${demo}-big`;
    const ids = JSON.parse(cli(big, 'log', '--json', '--limit', '1100')).commits.map((c) => c.id);
    for (let k = 1; k <= 29; k++) {
      cli(big, 'branch', 'create', `b${k}`, '--rev', ids[k * 30]);
      cli(big, 'switch', `b${k}`); cli(big, 'commit', '--allow-empty', '-m', `tip ${k}`); cli(big, 'switch', 'main');
    }
    await openFolder(big);
    if (!(await page.isChecked('#g-all'))) await page.check('#g-all');
    await page.evaluate(async () => { state.limit = 1100; await renderTimeline(); });
    await page.waitForFunction(() => state.graph.rows.length >= 1029 && state.graph.lane_count >= 30 && document.querySelectorAll('#graph-slot .gnode').length === state.graph.rows.length, null, { timeout: 60000 });
    for (const [w, h] of [[1440, 900], [800, 600]]) {
      await page.setViewportSize({ width: w, height: h });
      await page.evaluate(() => scrollTo(0, 0)); await frames(); await calm(); await sleep(300);
      const geo = () => page.evaluate(() => {
        const pane = $('tl-pane'), slot = $('graph-slot'), bar = $('graph-bar'), pr = pane.getBoundingClientRect(), br = bar.getBoundingClientRect();
        const rows = [...$('timeline').children], inView = (r) => r.bottom > pr.top && r.top < pr.bottom;
        let off = 0;
        for (const [i, li] of rows.entries()) {
          const b = li.firstElementChild.getBoundingClientRect(); if (!inView(b)) continue;
          const d = slot.querySelector(`.gnode[data-row="${i}"] .dot`).getBoundingClientRect();
          off = Math.max(off, Math.abs(b.top + b.height / 2 - (d.top + d.height / 2)));
        }
        return { barShown: !bar.hidden, barIn: br.top >= 0 && br.bottom <= innerHeight, barInPane: br.bottom <= pr.bottom + 1, pageY: scrollY, off, ph: pane.clientHeight, sw: slot.scrollWidth, cw: slot.clientWidth };
      });
      let g = await geo();
      assert(g.barShown && g.barIn && g.barInPane && g.pageY === 0, `bar not in view at ${w}: ${JSON.stringify(g)}`);
      assert(g.sw > g.cw && g.ph > 150 && g.off < 1.5, `${w}: ${JSON.stringify(g)}`);
      // mouse: the wheel over the list moves list and graph together, at several positions the dots stay on their rows
      const lp = await page.locator('#timeline').boundingBox();
      await page.mouse.move(lp.x + 40, lp.y + 60);
      for (let k = 0; k < 4; k++) { await page.mouse.wheel(0, 700); await frames(); g = await geo(); assert(g.off < 1.5 && g.pageY === 0, `line-up ${w}: ${JSON.stringify(g)}`); }
      let guard = 0;
      while (guard++ < 400 && !(await page.evaluate(() => { const p = $('tl-pane'); return p.scrollTop + p.clientHeight >= p.scrollHeight - 1; }))) await page.mouse.wheel(0, 4000);
      await page.evaluate(() => scrollTo(0, 0)); // at its end the pane passes the wheel on to the page
      await frames();
      const last = await page.evaluate(() => { const pr = $('tl-pane').getBoundingClientRect(), r = $('timeline').lastElementChild.getBoundingClientRect(); return r.bottom <= pr.bottom + 1 && r.top >= pr.top; });
      assert(last, `last row not reached with the mouse at ${w}`);
      // Shift + wheel over the graph: the last lane; plain wheel outside the pane scrolls the page
      await page.evaluate(() => scrollTo(0, 0));
      const sp = await page.locator('#tl-pane').boundingBox(); // the graph column is the left edge of the pane
      await page.mouse.move(sp.x + 20, sp.y + 40);
      await page.evaluate(() => { window.__w = []; $('graph-slot').addEventListener('wheel', (e) => window.__w.push([e.deltaX, e.deltaY, e.shiftKey, e.deltaMode, e.defaultPrevented])); });
      await page.keyboard.down('Shift');
      const atEnd = () => page.evaluate(() => { const sl = $('graph-slot'), max = sl.scrollWidth - sl.clientWidth; return max > 50 && sl.scrollLeft >= max - 1; });
      // The real wheel through CDP is not always delivered to the small window of 800 px; there the same event is made by hand.
      for (let k = 0; k < 20 && !(await atEnd()); k++) { await page.mouse.wheel(0, 300); await frames(); }
      if (!(await atEnd())) {
        assert.equal(w, 800, 'the real Shift + wheel did not reach the last lane');
        await page.evaluate(() => { for (let k = 0; k < 5; k++) $('graph-slot').dispatchEvent(new WheelEvent('wheel', { deltaY: 300, shiftKey: true, bubbles: true, cancelable: true })); });
      }
      await page.keyboard.up('Shift'); await frames();
      const lane = await page.evaluate(() => {
        const slot = $('graph-slot'), sr = slot.getBoundingClientRect(), L = state.graph.lane_count - 1;
        const dot = [...slot.querySelectorAll('.gnode')].filter((n) => state.graph.rows[n.dataset.row].lane === L)[0];
        const dr = dot.getBoundingClientRect(); return { sl: slot.scrollLeft, max: slot.scrollWidth - slot.clientWidth, x: dr.left >= sr.left && dr.right <= sr.right, bar: $('graph-bar').scrollLeft };
      });
      assert(lane.sl >= lane.max - 1 && lane.bar === lane.sl, `Shift + wheel: ${JSON.stringify(lane)} ${JSON.stringify(await page.evaluate(() => window.__w.slice(0, 3)))} at ${JSON.stringify(sp)}`);
      await page.evaluate(() => { const p = $('tl-pane'); p.scrollTop = p.scrollHeight; });
      g = await geo(); assert(g.off < 1.5, `line-up at the end ${w}: ${JSON.stringify(g)}`);
      await page.evaluate(() => { $('graph-bar').scrollLeft = 0; $('tl-pane').scrollTop = 0; });
      // outside the pane the page scrolls
      await page.mouse.move(5, 5); await page.mouse.wheel(0, 300); await sleep(200);
      assert((await page.evaluate(() => scrollY)) > 0 || (await page.evaluate(() => document.documentElement.scrollHeight <= innerHeight)), 'page does not scroll outside the pane');
      await page.evaluate(() => scrollTo(0, 0));
      // keyboard only: first dot, End, then back by arrows to the dot of the last lane and the first row
      await page.focus('#graph-slot .gnode[tabindex="0"]');
      await page.keyboard.press('End'); await frames();
      let f = await page.evaluate(() => { const n = document.activeElement, nr = n.getBoundingClientRect(), pr = $('tl-pane').getBoundingClientRect(), sr = $('graph-slot').getBoundingClientRect(); return { row: Number(n.dataset.row), n: state.graph.rows.length, y: nr.bottom <= pr.bottom + 1 && nr.top >= pr.top - 1, x: nr.left >= sr.left - 1 && nr.right <= sr.right + 1, page: scrollY }; });
      assert(f.row === f.n - 1 && f.y && f.x && f.page === 0, `End: ${JSON.stringify(f)}`);
      await page.keyboard.press('Home'); await frames();
      const target = await page.evaluate(() => { const L = state.graph.lane_count - 1; return state.graph.rows.findIndex((r) => r.lane === L); });
      for (let k = 0; k < target; k++) await page.keyboard.press('ArrowDown');
      await frames();
      f = await page.evaluate(() => { const n = document.activeElement, nr = n.getBoundingClientRect(), pr = $('tl-pane').getBoundingClientRect(), sr = $('graph-slot').getBoundingClientRect(); return { row: Number(n.dataset.row), lane: state.graph.rows[n.dataset.row].lane, last: state.graph.lane_count - 1, y: nr.bottom <= pr.bottom + 1 && nr.top >= pr.top - 1, x: nr.left >= sr.left - 1 && nr.right <= sr.right + 1, page: scrollY }; });
      assert(f.lane === f.last && f.y && f.x && f.page === 0, `last lane by keyboard ${w}: ${JSON.stringify(f)}`);
      // Tab is not trapped: the next Tab leaves the graph
      await page.keyboard.press('Tab');
      assert(await page.evaluate(() => !document.activeElement.closest('#graph-slot')), 'Tab stays in the graph');
      await page.evaluate(() => { const p = $('tl-pane'); p.scrollTop = 0; $('graph-bar').scrollLeft = 0; });
      if (w === 800) await shot('graph-pane-800');
    }
    await page.setViewportSize({ width: 1100, height: 720 });
    await shot('graph-pane');
    rmSync(big, { recursive: true, force: true });
  });
  // FR-29: the times renew themselves in place.
  await step('relative time: shown after the date and renewed without moving focus or scroll', async () => {
    await openFolder(gdir);
    const t = await page.evaluate(async () => {
      const b = document.querySelector('#timeline > li:first-child .meta');
      const before = b.textContent;
      b.dataset.t = String(Math.floor(Date.now() / 1000) - 7200);
      document.querySelector('#timeline > li:first-child > button').focus();
      renewTimes();
      return { before, after: b.textContent, focus: document.activeElement.parentElement === b.closest('li') };
    });
    assert(/\(just now\)$/.test(t.before) || /\(\d+ \w+ ago\)$/.test(t.before), t.before);
    assert(t.after.endsWith('(2 hours ago)') && t.focus, JSON.stringify(t));
  });
  await step('version change clears the file view; a late answer does not fill it again; focus and the pane name survive a redraw', async () => {
    await openFolder(gdir);
    const rows = await page.evaluate(() => state.graph.rows.map((r) => ({ id: r.id, message: r.message })));
    const A = rows.find((r) => r.message === 'Draft one'), B = rows.find((r) => r.message === 'Draft two');
    const view = () => page.evaluate(() => ({ diff: $('diff').srcdoc, hist: $('history').children.length, blame: !$('blame-box').hidden, file: state.file, actions: !$('file-actions').hidden }));
    await page.click(`#timeline button[data-id="${A.id}"]`);
    await page.waitForFunction(() => $('files').children.length >= 1 && !$('files').textContent.includes('d2.txt'));
    await page.click('#files li button');
    await page.waitForFunction(() => $('diff').srcdoc.length > 0 && !$('f-actions').disabled);
    await pickBtn(page, '#f-actions', 'Who changed');
    await page.waitForFunction(() => !$('blame-box').hidden);
    let v = await view();
    assert(v.diff && v.blame && v.hist >= 1, 'the file view did not fill: ' + JSON.stringify(v));
    await page.click(`#timeline button[data-id="${B.id}"]`);
    await page.waitForFunction((id) => state.rev === id, B.id);
    v = await view();
    assert(!v.diff && v.hist === 0 && !v.blame && !v.file && !v.actions, 'the old file stayed on screen: ' + JSON.stringify(v));
    // a slow answer for the old file arrives after the version changed
    await page.evaluate(() => { window.__slow.hits = 0; window.__slow.rule = (a) => (a.cmd === 'diff' || a.cmd === 'history' || a.cmd === 'blame' ? 1500 : 0); });
    await page.click('#files li button');
    await page.click(`#timeline button[data-id="${A.id}"]`);
    await sleep(2500);
    v = await view();
    assert(await page.evaluate(() => window.__slow.hits) > 0, 'the answers were not delayed');
    assert(!v.diff && v.hist === 0 && !v.blame, 'a late answer filled the view: ' + JSON.stringify(v));
    await page.evaluate(() => { window.__slow.rule = null; });
    // a redraw keeps the focus on the same row and the same dot, and the roving tabindex
    await page.focus(`#timeline button[data-id="${B.id}"]`);
    await page.evaluate(async () => { await renderTimeline(); });
    assert.equal(await page.evaluate(() => document.activeElement.dataset.id), B.id, 'the focused row was lost');
    await page.focus('#graph-slot .gnode[tabindex="0"]');
    await page.keyboard.press('ArrowDown'); await page.keyboard.press('ArrowDown');
    const dot = await page.evaluate(() => document.activeElement.dataset.id);
    await page.evaluate(async () => { await renderTimeline(); drawGraph(); });
    const after = await page.evaluate(() => ({ id: document.activeElement.dataset.id, tabs: [...document.querySelectorAll('#graph-slot .gnode[tabindex="0"]')].map((n) => n.dataset.id) }));
    assert.equal(after.id, dot, 'the focused dot was lost'); assert.deepEqual(after.tabs, [dot]);
    // the pane is a named region, in every language
    const names = [];
    for (const lg of ['en', 'hi', 'ta']) names.push(await page.evaluate(async (l) => { await setLang(l); const p = $('tl-pane'); return `${p.getAttribute('role')}|${p.getAttribute('aria-label')}`; }, lg));
    await page.evaluate(() => setLang('en'));
    assert(names.every((n) => n.startsWith('region|') && n.length > 8) && new Set(names).size === 3, names.join(' / '));
  });
  // AC-24 (FR-29): the limits, in three languages. Differences of seconds only, so a change of daylight saving (23 h of
  // real time on a day with 24 h on the clock) cannot change the text.
  await step('relative time: 0 s, 59 s, 1 min, 23 h, 1 day, 30 days, 1 year, the future and a clock change, in en, hi and ta', async () => {
    const out = {};
    for (const lg of ['en', 'hi', 'ta']) {
      out[lg] = await page.evaluate(async (l) => {
        await setLang(l);
        const now = 2_000_000_000, r = (s) => relTime(now - s, now, l);
        return { zero: r(0), s59: r(59), min: r(60), h23: r(23 * 3600), d1: r(86400), d30: r(30 * 86400), y1: r(365 * 86400), future: r(-1), dst: r(23 * 3600 + 3599) };
      }, lg);
    }
    await page.evaluate(() => setLang('en'));
    assert.deepEqual(out.en, { zero: 'just now', s59: 'just now', min: '1 minute ago', h23: '23 hours ago', d1: '1 day ago', d30: '1 month ago', y1: '1 year ago', future: '', dst: '23 hours ago' });
    for (const lg of ['hi', 'ta']) {
      const o = out[lg];
      assert(o.zero && o.zero === o.s59 && o.zero !== 'just now', `${lg}: ${JSON.stringify(o)}`);
      for (const k of ['min', 'h23', 'd1', 'd30', 'y1']) assert(o[k] && /\p{L}/u.test(o[k]) && o[k] !== out.en[k], `${lg} ${k}: ${JSON.stringify(o)}`);
      assert.equal(o.future, ''); assert.equal(o.dst, o.h23);
      assert(new Set([o.min, o.h23, o.d1, o.d30, o.y1]).size === 5, `${lg}: ${JSON.stringify(o)}`);
    }
  });
  // SPEC-history-tools FR-43 (b), (c), (d), (e): a save goes to the branch the window shows; outside changes show up
  // without a reload; the clinical refusals use Alfred's own words; a folder with no project says what to press.
  const odir = `${demo}-outside`, cdir = `${demo}-clinical`, ndir = `${demo}-noproject`;
  const openIn = async (dir) => { await nav('home'); await page.fill('#path', dir); await page.click('#open'); await waitSel('#status li, #clean:not([hidden])'); };
  await step('outside: a branch changed from the command line refuses the save, keeps the text, then the second save goes there', async () => {
    for (const d of [odir, cdir, ndir]) { rmSync(d, { recursive: true, force: true }); mkdirSync(d, { recursive: true }); }
    writeFileSync(path.join(odir, 'a.txt'), 'one\n');
    cli(odir, 'init', '.'); cli(odir, 'commit', '-m', 'Base');
    await openIn(odir);
    await page.waitForFunction(() => document.getElementById('bar-branch').textContent === 'main');
    await page.evaluate(() => { pollDue = Date.now() + 120000; }); // the window has not seen the change yet
    cli(odir, 'branch', 'create', 'other'); cli(odir, 'switch', 'other');
    writeFileSync(path.join(odir, 'a.txt'), 'two\n');
    await page.click('#save');
    await page.fill('#msg', 'Mine');
    await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => !document.getElementById('error').hidden && document.getElementById('error').textContent.includes('Nothing'), null, { timeout: 10000 }).catch(() => {});
    const err = await page.textContent('#error');
    assert(err.includes('Nothing was saved') && err.includes('"other"'), 'no refusal: ' + err);
    assert(!cli(odir, 'log').toString().includes('Mine'), 'the refused save wrote a version');
    await page.waitForFunction(() => document.getElementById('bar-branch').textContent === 'other');
    await page.click('#save');
    assert.equal(await page.inputValue('#msg'), 'Mine', 'the typed message was lost');
    await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => document.getElementById('notice').textContent.includes('Saved a version'), null, { timeout: 10000 });
    assert(cli(odir, 'log').toString().includes('Mine') && cli(odir, 'branch').toString().includes('other'), 'the second save did not land');
  });
  await step('outside: a version and a branch made outside appear when the view is entered again; nothing is redrawn when nothing changed', async () => {
    writeFileSync(path.join(odir, 'a.txt'), 'three\n');
    cli(odir, 'commit', '-m', 'Made outside');
    await nav('home'); await nav('versions');
    await page.waitForSelector('#timeline li:has-text("Made outside")', { timeout: 8000 });
    // same answer again: the very same list elements stay, so scroll and selection stay
    await page.evaluate(() => { window.__row = document.querySelector('#timeline li'); });
    await page.evaluate(() => syncHistory()); await page.evaluate(() => syncHistory());
    assert(await page.evaluate(() => window.__row === document.querySelector('#timeline li')), 'the list was drawn again without a change');
    // the branch in the status bar follows the command line, at the latest at the next poll of Changes; typed text stays
    await nav('changes');
    await page.evaluate(() => { pollDue = 0; });
    await page.fill('#st-note', 'keep me');
    cli(odir, 'switch', 'main');
    await page.waitForFunction(() => document.getElementById('bar-branch').textContent === 'main', null, { timeout: 20000 });
    assert.equal(await page.inputValue('#st-note'), 'keep me', 'typed text was lost');
  });
  await step('clinical: the refusals and the label use Alfred\'s own words, and the text stays', async () => {
    writeFileSync(path.join(cdir, '.butlerattributes'), '*.csv phi\n');
    writeFileSync(path.join(cdir, 'p.csv'), 'patient_name,date_of_birth\nx,1\n');
    cli(cdir, 'init', '.'); cli(cdir, 'config', 'set', 'profile.name', 'clinical');
    await openIn(cdir);
    await page.click('#save');
    await page.waitForSelector('#dlg[open]');
    assert((await page.textContent('label[for=reason]')).includes('required'), 'the label does not say that the reason is required');
    await page.fill('#msg', 'First'); 
    await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => !document.getElementById('error').hidden && /reason/i.test(document.getElementById('error').textContent), null, { timeout: 10000 }).catch(() => {});
    let err = await page.textContent('#error');
    assert(/reason/i.test(err) && !err.includes('--'), 'reason refusal: ' + err);
    await page.click('#save');
    assert.equal(await page.inputValue('#msg'), 'First');
    await page.fill('#reason', 'needed for the study');
    await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => !document.getElementById('error').hidden && /identifiers/.test(document.getElementById('error').textContent), null, { timeout: 10000 }).catch(() => {});
    err = await page.textContent('#error');
    assert(/identifiers/.test(err) && !err.includes('--'), 'identifier refusal: ' + err);
    await page.click('#save');
    assert.equal(await page.inputValue('#reason'), 'needed for the study');
    await page.click('#commit-form button[value="cancel"]');
  });
  await step('open: a folder with no project says what to press', async () => {
    await nav('home'); await page.fill('#path', ndir); await page.click('#open');
    await page.waitForSelector('#error:not([hidden])');
    const err = await page.textContent('#error');
    assert(err.includes('Create repository here') && !err.includes('FORMAT'), err);
    assert.equal(await page.getAttribute('#nav button[data-view="home"]', 'aria-current'), 'page');
  });
  for (const d of [odir, cdir, ndir]) rmSync(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  rmSync(gdir, { recursive: true, force: true });
  console.log('GRAPH-PERF ' + JSON.stringify(perf));
  console.log('CONTRAST-AA ' + Object.entries(minima).map(([t, m]) => `${t}: text ${m.text.toFixed(2)} ui ${m.ui.toFixed(2)}`).join(' | '));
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
  if (hist) rmSync(hist, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 }); // WebView2 may still hold files for a moment
}
