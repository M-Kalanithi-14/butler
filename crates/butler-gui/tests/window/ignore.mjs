// SPEC-011 AC-1: "Never save ..." from the right-click menu (mouse and keyboard) and the rules text in Settings.
// Drives Alfred over CDP with a throw-away profile (the debug build is fine: ALFRED_DEBUG_EXE, else ALFRED_EXE).
// Needs butler.exe (BUTLER_EXE) to make the test folder. Synthetic data only. Port 9231. Stops only its own processes.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_DEBUG_EXE || process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const butler = process.env.BUTLER_EXE || path.resolve(here, '../../../../target/release/butler.exe');
const demo = process.env.ALFRED_IGNORE_DEMO || 'C:\\demo\\ignore';
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-ignore-'));
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const env = { ...process.env, BUTLER_USER_CONFIG: userCfg };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const cli = (...a) => execFileSync(butler, a, { cwd: demo, env, stdio: 'pipe' }).toString();
const file = (...p) => path.join(demo, ...p);
const rules = () => readFileSync(file('.butlerignore'), 'utf8');

rmSync(demo, { recursive: true, force: true });
for (const d of ['sub', 'tools']) mkdirSync(file(d), { recursive: true });
writeFileSync(file('tracked.md'), '# tracked\n');
cli('init', '.');
cli('commit', '-m', 'First version');
writeFileSync(file('.butlerignore'), '# my own note\r\n*.bak2\r\n');
for (const [f, t] of [['newfile.txt', 'n'], ['sub/inner.txt', 'i'], ['sub/data.xyz', 'x'], ['tools/a.dat', 'a'], ['tools/b.dat', 'b'], ['keep.txt', 'k']]) writeFileSync(file(f), t);
writeFileSync(file('tracked.md'), '# tracked\n\nchanged\n');

let app, browser, page;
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
const row = (p) => page.locator(`#status button[data-path="${p}"]`);
// the list of a file holds more than these entries (who changed it, lock, unlock: SPEC-011 T-3b); here the "never save" ones
const items = async () => {
  const prefixes = await page.evaluate(() => ['ctx.file', 'ctx.folder', 'ctx.type'].map((key) => state.T[key].split('{')[0]));
  return (await page.locator('#ctx button').allTextContents()).filter((text) => prefixes.some((prefix) => text.startsWith(prefix)));
};
const gone = (p) => page.waitForFunction((x) => !document.querySelector(`#status button[data-path="${x}"]`), p, { timeout: 15000 });
const focusedPath = () => page.evaluate(() => document.activeElement?.dataset?.path);

try {
  app = spawn(exe, [], { stdio: 'ignore', env: { ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9231', WEBVIEW2_USER_DATA_FOLDER: profile } });
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9231'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  await page.setViewportSize({ width: 1100, height: 900 });
  await page.waitForSelector('#v-home:not([hidden])');
  await page.click('#nav button[data-view="home"]');
  await page.fill('#path', demo); await page.click('#open');
  await page.waitForSelector('#status li');

  // mouse: file at the root has no folder entry
  await row('newfile.txt').click({ button: 'right' });
  assert.deepEqual(await items(), ['Never save this file', 'Never save files of this type (*.txt)']);
  assert.equal(await page.getAttribute('#ctx', 'role'), 'menu');
  assert.equal(await page.getAttribute('#ctx button', 'role'), 'menuitem');
  await page.keyboard.press('Escape');
  assert.equal(await page.locator('#ctx').isHidden(), true);
  assert.equal(await focusedPath(), 'newfile.txt', 'Esc gives the focus back');

  // mouse: a folder in a folder; the folder is named
  await row('sub/inner.txt').click({ button: 'right' });
  assert.deepEqual(await items(), ['Never save this file', 'Never save this folder (sub)', 'Never save files of this type (*.txt)']);
  await page.click('#ctx button:has-text("Never save this folder")');
  await gone('sub/inner.txt'); await gone('sub/data.xyz');
  assert.equal(rules(), '# my own note\r\n*.bak2\r\n/sub/\r\n', 'comments and CRLF kept');
  assert(/Never|will not save|\/sub\//.test(await page.textContent('#notice')));

  // keyboard: Shift+F10, arrows, Enter
  await row('tools/a.dat').focus();
  await page.keyboard.press('Shift+F10');
  await page.waitForSelector('#ctx:not([hidden])');
  assert.equal(await page.evaluate(() => document.activeElement.firstChild.textContent), 'Who changed this?');
  for (let i = 0; i < 5; i++) await page.keyboard.press('ArrowDown');
  assert.equal(await page.evaluate(() => document.activeElement.textContent), 'Never save files of this type (*.dat)');
  await page.keyboard.press('ArrowDown');
  assert.equal(await page.evaluate(() => document.activeElement.firstChild.textContent), 'Who changed this?', 'wraps round');
  await page.keyboard.press('Escape');
  await row('tools/a.dat').focus();
  await page.keyboard.press('ContextMenu');
  await page.waitForSelector('#ctx:not([hidden])');
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Enter');
  await gone('tools/a.dat'); await gone('tools/b.dat');
  assert.equal(rules(), '# my own note\r\n*.bak2\r\n/sub/\r\n*.dat\r\n');
  assert.equal(await page.locator('#ctx').isHidden(), true);

  // a file that is already in a version stays tracked, and the window says so
  await row('tracked.md').click({ button: 'right' });
  await page.click('#ctx button:has-text("Never save this file")');
  await page.waitForFunction(() => /still tracks|already in a saved version/.test(document.getElementById('notice').textContent));
  assert(await row('tracked.md').count(), 'the changed tracked file stays in the list');
  // the same rule again: nothing is added
  const before = rules();
  await row('tracked.md').click({ button: 'right' });
  await page.click('#ctx button:has-text("Never save this file")');
  await page.waitForFunction(() => /already/.test(document.getElementById('notice').textContent));
  assert.equal(rules(), before);

  // the Settings text is renewed after a rule from the menu, unless the person has changed it
  await page.click('#nav button[data-view="settings"]');
  await page.waitForFunction(() => document.getElementById('ign-text').value.includes('/tools') || document.getElementById('ign-text').value.includes('*.dat'));
  await page.click('#nav button[data-view="changes"]');
  writeFileSync(file('later1.txt'), '1'); writeFileSync(file('later2.bin'), '2');
  await row('later1.txt').waitFor({ timeout: 20000 });
  await row('later1.txt').click({ button: 'right' });
  await page.click('#ctx button:has-text("Never save this file")');
  await gone('later1.txt');
  await page.waitForFunction(() => document.getElementById('ign-text').value.includes('/later1.txt'), null, { timeout: 15000 });
  await page.click('#nav button[data-view="settings"]');
  await page.waitForFunction(() => document.querySelector('#ign-list li') && !document.getElementById('ign-save').disabled);
  await sleep(500); // the page has loaded its text
  await page.fill('#ign-text', 'my unsaved edit');
  await page.click('#nav button[data-view="changes"]');
  await row('later2.bin').waitFor({ timeout: 20000 });
  await row('later2.bin').click({ button: 'right' });
  await page.click('#ctx button:has-text("Never save this file")');
  await gone('later2.bin');
  assert.equal(await page.inputValue('#ign-text'), 'my unsaved edit', 'the text of the person stays');
  await page.click('#nav button[data-view="settings"]');
  await page.click('#ign-reload');
  await page.waitForFunction(() => document.getElementById('ign-text').value.includes('/later2.bin'));

  // the next save leaves them out
  cli('commit', '-m', 'Second version');
  const shown = cli('show', 'HEAD', '--json');
  for (const p of ['sub/inner.txt', 'sub/data.xyz', 'tools/a.dat', 'tools/b.dat']) assert(!shown.includes(p), `${p} is not in the new version`);
  assert(shown.includes('keep.txt'));

  // settings: text, list, bad text, a change on disk
  await page.click('#nav button[data-view="settings"]');
  await page.waitForFunction(() => document.getElementById('ign-text').value.includes('/sub/') && [...document.querySelectorAll('#ign-list li')].some((l) => l.textContent === 'sub/') && [...document.querySelectorAll('#ign-list li')].some((l) => l.textContent.startsWith('tools/')), null, { timeout: 15000 });
  await sleep(500); // a second load may still redraw the same list
  assert.equal(await page.inputValue('#ign-text'), rules().replace(/\r\n/g, '\n'), 'a text box holds LF only');
  await page.waitForFunction(() => document.querySelectorAll('#ign-list li').length > 0);
  const list = await page.locator('#ign-list li').allTextContents();
  assert(list.includes('sub/') && list.some((x) => x.startsWith('tools/')), JSON.stringify(list));
  await page.fill('#ign-text', rules() + '[z-a]\r\n');
  await page.click('#ign-save');
  await page.waitForSelector('#ign-error:not([hidden])');
  assert(new RegExp('line ' + (rules().split('\n').length)).test(await page.textContent('#ign-error')), await page.textContent('#ign-error'));
  assert(!rules().includes('[z-a]'), 'a text that cannot be read is not written');
  assert(!/Rules saved/.test(await page.textContent('#ign-status')));
  await page.fill('#ign-text', rules() + '*.log\r\n');
  const outside = rules() + '# edited elsewhere\r\n';
  writeFileSync(file('.butlerignore'), outside);
  await page.click('#ign-save');
  await page.waitForFunction(() => /changed on disk/.test(document.getElementById('ign-error').textContent));
  assert.equal(rules(), outside, 'a file that changed on disk is not overwritten');
  await page.click('#ign-reload');
  await page.waitForFunction(() => document.getElementById('ign-text').value.includes('edited elsewhere'));
  await page.fill('#ign-text', rules() + '*.log\r\n');
  await page.click('#ign-save');
  await page.waitForFunction(() => /Rules saved/.test(document.getElementById('ign-status').textContent));
  assert(rules().endsWith('*.log\r\n'));

  // Hindi, and the menu in the three themes (text against its own background)
  await page.selectOption('#lang', 'hi');
  await page.waitForSelector('#lang-dlg[open]'); await page.keyboard.press('Escape'); // the notice for a language no native speaker checked
  await page.click('#nav button[data-view="changes"]');
  await page.waitForSelector('#status button');
  await page.locator('#status button').first().click({ button: 'right' });
  assert((await items())[0].includes('कभी न सहेजें'), (await items()).join('|'));
  await page.keyboard.press('Escape');
  await page.selectOption('#lang', 'en');
  for (const theme of ['light', 'dark', 'oled']) {
    await page.evaluate((t) => applyTheme(t), theme);
    await page.locator('#status button').first().click({ button: 'right' });
    const c = await page.evaluate(() => { const s = getComputedStyle(document.getElementById('ctx')); return [s.color, s.backgroundColor]; });
    const L = (s) => { const m = s.match(/[\d.]+/g).map(Number).slice(0, 3).map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * m[0] + 0.7152 * m[1] + 0.0722 * m[2]; };
    const [a, b] = [L(c[0]), L(c[1])].sort((x, y) => y - x);
    assert((a + 0.05) / (b + 0.05) >= 4.5, `${theme} menu contrast`);
    await page.keyboard.press('Escape');
  }

  // Typing while a call runs (SPEC-011 FR-1): replies are delayed in the page so that the typing surely falls in between.
  // `inflight` names the call whose reply is held back; the file has changed by then.
  await page.evaluate(() => {
    const old = window.__TAURI__, inv = old.core.invoke.bind(old.core);
    window.__delay = {}; window.__inflight = '';
    window.__TAURI__ = { ...old, dialog: old.dialog, core: { ...old.core, invoke: async (c, x) => {
      const r = await inv(c, x), ms = window.__delay[x?.cmd];
      if (ms) { window.__inflight = x.cmd; await new Promise((f) => setTimeout(f, ms)); window.__inflight = ''; }
      return r;
    } } };
  });
  const hold = (cmd, ms) => page.evaluate(([c, m]) => { window.__delay[c] = m; }, [cmd, ms]);
  const held = (cmd) => page.waitForFunction((c) => window.__inflight === c, cmd, { timeout: 15000 });
  const typeNow = (t) => page.evaluate((v) => { document.getElementById('ign-text').value = v; }, t);
  const box = () => page.inputValue('#ign-text');
  const idle = () => page.waitForFunction(() => !window.__inflight && !document.querySelector('button.busy'), null, { timeout: 15000 });
  const loaded = () => page.waitForFunction(() => document.getElementById('ign-text').value === state.ignLoaded && !document.getElementById('ign-save').disabled && !window.__inflight, null, { timeout: 15000 });
  const toSettings = async () => { await page.click('#nav button[data-view="settings"]'); await loaded(); };
  const lf = (t) => t.replace(/\r\n/g, '\n');

  const fails = [];
  const attempt = async (n, f) => { try { await f(); } catch (e) { fails.push(`${n}: ${String(e.message).split('\n')[0]}`); } };
  // 1. typing during the menu add: the text stays, the old stamp stays, Save refuses, the menu rule is in the file
  await attempt('case 1', async () => {
    await toSettings();
    await page.click('#nav button[data-view="changes"]');
    writeFileSync(file('t1.txt'), '1');
    await row('t1.txt').waitFor({ timeout: 20000 });
    await hold('ignore_get', 1500);
    await row('t1.txt').click({ button: 'right' });
    await page.click('#ctx button:has-text("Never save this file")');
    await held('ignore_get');
    await typeNow('typed during the add');
    await idle(); await hold('ignore_get', 0);
    assert.equal(await box(), 'typed during the add', 'typing during a menu add is kept');
    assert(rules().includes('/t1.txt'));
    await page.click('#nav button[data-view="settings"]');
    await sleep(800);
    assert.equal(await box(), 'typed during the add');
    await page.click('#ign-save');
    await page.waitForFunction(() => /changed on disk/.test(document.getElementById('ign-error').textContent), null, { timeout: 15000 });
    assert(rules().includes('/t1.txt') && !rules().includes('typed during'), 'Save after the menu add refuses; the menu rule stays');
  });
  // 2. typing during Save: the saved text is the one that was sent; what was typed since stays; the next Save works
  await attempt('case 2', async () => {
    await page.click('#nav button[data-view="settings"]'); await sleep(800);
    await page.click('#ign-reload'); await idle(); await loaded();
    await page.fill('#ign-text', lf(rules()) + '*.save1\n');
    await hold('ignore_get', 1500);
    await page.click('#ign-save');
    await held('ignore_get');
    await typeNow(lf(rules()) + '*.save2\n');
    await idle(); await hold('ignore_get', 0);
    assert(rules().includes('*.save1') && !rules().includes('*.save2'));
    assert.equal(await box(), lf(rules()) + '*.save2\n', 'typing during Save is kept');
    await page.click('#ign-save');
    for (let i = 0; i < 50 && !rules().includes('*.save2'); i++) await sleep(100);
    assert(rules().includes('*.save2'), 'the next Save works: the stamp is the new one');
  });
  // 3. Load the rules again replaces the text, but not what is typed after the click
  await attempt('case 3', async () => {
    await page.click('#nav button[data-view="settings"]'); await sleep(800);
    await page.fill('#ign-text', 'to be dropped');
    await page.click('#ign-reload'); await idle(); await sleep(300);
    assert.equal(await box(), lf(rules()), 'Load the rules again replaces the text');
    await page.fill('#ign-text', 'to be dropped');
    await hold('ignore_get', 1500);
    await page.click('#ign-reload');
    await held('ignore_get');
    await typeNow('typed after the click');
    await idle(); await hold('ignore_get', 0);
    assert.equal(await box(), 'typed after the click');
  });
  // 4. leaving Settings and coming back keeps an unsaved edit
  await attempt('case 4', async () => {
    await page.click('#nav button[data-view="settings"]'); await sleep(800);
    await page.fill('#ign-text', 'typed after the click');
    await page.click('#nav button[data-view="changes"]');
    await sleep(300);
    await page.click('#nav button[data-view="settings"]');
    await sleep(1000);
    assert.equal(await box(), 'typed after the click', 'an unsaved edit survives a visit elsewhere');
  });
  // 5. another project never shows or saves the text of this one
  await attempt('case 5', async () => {
    const demo2 = demo + '2';
    rmSync(demo2, { recursive: true, force: true }); mkdirSync(demo2, { recursive: true });
    writeFileSync(path.join(demo2, 'a.txt'), 'a');
    execFileSync(butler, ['init', '.'], { cwd: demo2, env, stdio: 'pipe' });
    try {
      await page.click('#nav button[data-view="home"]');
      await page.fill('#path', demo2); await page.click('#open');
      await page.waitForSelector('#status li');
      await hold('ignore_get', 1500);
      await page.click('#nav button[data-view="settings"]');
      await held('ignore_get');
      assert.equal(await box(), '', 'the text of the other project is gone while the new one loads');
      assert.equal(await page.isDisabled('#ign-save'), true, 'and Save waits');
      await idle(); await hold('ignore_get', 0);
      await loaded();
      assert.equal(await box(), '');
      assert(!existsSync(path.join(demo2, '.butlerignore')));
    } finally { rmSync(demo2, { recursive: true, force: true }); }
  });
  assert.deepEqual(fails, [], 'typing cases');
  console.log('PASS ignore (AC-1)');
} finally {
  await browser?.close().catch(() => {});
  await kill();
  rmSync(demo, { recursive: true, force: true });
}
