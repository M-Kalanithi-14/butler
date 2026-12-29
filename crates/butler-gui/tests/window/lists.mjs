// SPEC-011 AC-11: the one "Actions" list of every thing (version, file, branch, name, autosave, stash, file with a merge conflict).
// Drives Alfred over CDP with a throw-away profile (the debug build is fine: ALFRED_DEBUG_EXE, else ALFRED_EXE).
// Needs butler.exe (BUTLER_EXE): it makes the test folders. Synthetic data only. Port 9240.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { openBtn, pickBtn, pick, entries, close } from './menu.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_DEBUG_EXE || process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const butler = process.env.BUTLER_EXE || path.resolve(here, '../../../../target/release/butler.exe');
const demo = process.env.ALFRED_LISTS_DEMO || 'C:\\demo\\lists';
const demoMerge = `${demo}-merge`, demoAuto = `${demo}-auto`;
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-lists-'));
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const env = { ...process.env, BUTLER_USER_CONFIG: userCfg, ALFRED_AUTOSAVE_QUIET_SECS: '3', ALFRED_AUTOSAVE_POLL_MS: '1000' };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const cliIn = (cwd, ...a) => execFileSync(butler, a, { cwd, env, stdio: 'pipe' }).toString();
const cli = (...a) => cliIn(demo, ...a);
const save = (cwd, file, text, msg) => { mkdirSync(path.dirname(path.join(cwd, file)), { recursive: true }); writeFileSync(path.join(cwd, file), text); cliIn(cwd, 'commit', '-m', msg); };

for (const d of [demo, demoMerge, demoAuto]) { rmSync(d, { recursive: true, force: true }); mkdirSync(d, { recursive: true }); }
cli('init', '.');
save(demo, 'a.txt', '1\n', 'First'); save(demo, 'b.txt', 'b\n', 'Second'); save(demo, 'sub/c.txt', 'c\n', 'Third');
cli('milestone', 'm1', '--rev', 'HEAD~1'); cli('tag', 't1');
for (const b of ['dd', 'mv']) cli('branch', 'create', b);
cli('switch', '--create', 'side'); save(demo, 'side.txt', 's\n', 'Side only'); cli('switch', 'main');
writeFileSync(path.join(demo, 'a.txt'), 'wip\n'); cli('stash', 'push', '-m', 'wip');
writeFileSync(path.join(demo, 'new.txt'), 'new\n'); mkdirSync(path.join(demo, 'tools')); writeFileSync(path.join(demo, 'tools', 'x.dat'), 'x');
// a merge that stops on a conflict
cliIn(demoMerge, 'init', '.'); save(demoMerge, 'a.txt', 'base\n', 'Base');
cliIn(demoMerge, 'switch', '--create', 'draft'); save(demoMerge, 'a.txt', 'draft\n', 'Draft'); cliIn(demoMerge, 'switch', 'main');
save(demoMerge, 'a.txt', 'main\n', 'Main');
try { cliIn(demoMerge, 'merge', 'draft'); } catch { /* it stops on the conflict, on purpose */ }
cliIn(demoAuto, 'init', '.'); save(demoAuto, 'notes.md', '# Notes\n', 'First');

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
const view = (v) => page.click(`#nav button[data-view="${v}"]`);
const openFolder = async (d) => { await view('home'); await page.fill('#path', d); await page.click('#open'); await page.waitForFunction((p) => document.getElementById('bar-repo').textContent === p, d, { timeout: 20000 }); await sleep(500); };
const version = async (msg) => {
  await view('versions');
  await page.locator('#timeline li > button', { hasText: msg }).first().click();
  await page.waitForFunction((m) => document.getElementById('selected').textContent === m && !document.getElementById('v-actions').disabled, msg, { timeout: 15000 });
};
const names = (e) => e.map((x) => x.text);
const list = async () => ({ ents: await entries(page), lines: await page.locator('#ctx hr').count() });
const active = () => page.evaluate(() => document.activeElement?.id || document.activeElement?.getAttribute('aria-label') || document.activeElement?.dataset?.path || document.activeElement?.tagName);
const hidden = () => page.evaluate(() => document.getElementById('ctx').hidden);
// confirm() is a stub that records the question and answers as told
const stub = (answers) => page.evaluate((a) => { window.__q = []; window.__ans = a.slice(); window.confirm = async (t) => { window.__q.push(t); await new Promise((r) => setTimeout(r, 100)); return window.__ans.length ? window.__ans.shift() : false; }; }, answers);
const asked = () => page.evaluate(() => window.__q);
const results = [];
const step = async (name, f) => { try { await f(); results.push([name, 'PASS']); } catch (e) { results.push([name, 'FAIL ' + String(e.message).split('\n')[0]]); throw e; } };

// contrast of the text of the open list's entry against what is under it (the panel and the colour of the hover or focus)
const ratio = (sel) => page.evaluate((s) => {
  const el = document.querySelector(s);
  const parse = (c) => { const m = c.match(/[\d.]+/g).map(Number); return [m[0], m[1], m[2], m[3] ?? 1]; };
  const over = (top, under) => [0, 1, 2].map((i) => top[i] * top[3] + under[i] * (1 - top[3]));
  let base = [255, 255, 255];
  const chain = []; for (let e = el; e; e = e.parentElement) chain.push(parse(getComputedStyle(e).backgroundColor));
  for (const c of chain.reverse()) if (c[3] > 0) base = over(c, base);
  const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  const a = lum(parse(getComputedStyle(el).color)), b = lum(base), [hi, lo] = a > b ? [a, b] : [b, a];
  return (hi + 0.05) / (lo + 0.05);
}, sel);

const GONE = ['v-revert', 'v-pick', 'v-amend', 'v-revert-hint', 'copy', 'replace', 'lock', 'unlock', 'blame', 'keep-mine', 'keep-theirs', 'mark-resolved', 'as-look', 'as-bring', 'as-copy', 'as-version', 'as-delete', 'rmsg', 'review-actions'];
const STAY = ['save', 'st-push', 's-go', 'bcreate', 'merge-start', 'merge-finish', 'merge-cancel', 'merge-back', 'as-settings', 'g-more'];

try {
  app = spawn(exe, [], { stdio: 'ignore', env: { ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9240', WEBVIEW2_USER_DATA_FOLDER: profile } });
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9240'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  await page.setViewportSize({ width: 1100, height: 900 });
  await page.waitForSelector('#v-home:not([hidden])');
  await openFolder(demo);
  // one hook for delay and failure of a request, to see the busy state and the error message
  await page.evaluate(() => {
    const old = window.__TAURI__, inv = old.core.invoke.bind(old.core);
    window.__hook = { delay: {}, fail: {} };
    window.__calls = [];
    window.__TAURI__ = { ...old, dialog: old.dialog, core: { ...old.core, invoke: async (c, x) => {
      const cmd = x?.cmd;
      if (c === 'call') window.__calls.push(cmd);
      if (window.__hook.delay[cmd]) await new Promise((f) => setTimeout(f, window.__hook.delay[cmd]));
      if (window.__hook.fail[cmd]) throw new Error('injected failure');
      return inv(c, x);
    } } };
  });
  await stub([]);

  await step('the old buttons are gone, the buttons for the whole project stay', async () => {
    for (const id of GONE) assert.equal(await page.locator(`#${id}`).count(), 0, `#${id} is still there`);
    assert.equal(await page.locator('[data-verdict]').count(), 0);
    for (const id of STAY) assert.equal(await page.locator(`#${id}`).count(), 1, `#${id} is missing`);
  });

  // ---- version -----------------------------------------------------------------------------------------------------------
  const VERSION = ['Name this version', 'New branch from this version', 'Save a copy of this version', 'Export as a research package (RO-Crate)', 'Copy this change to the current branch', 'Edit last message', 'Ask for review', 'Approve', 'Add comment', 'Ask for changes', 'Revert this version', 'Go back to this version (replace)'];
  const off = (items, text) => items.find((item) => item.text === text).off;
  await step('version: every entry, grey ones with the reason, by button, right-click and keyboard', async () => {
    await version('Second');
    await openBtn(page, '#v-actions');
    let l = await list();
    assert.deepEqual(names(l.ents), VERSION);
    assert.equal(l.lines, 1); assert.equal(l.ents.at(-1).danger, true);
    assert.match(off(l.ents, 'Copy this change to the current branch'), /already on the current branch/); assert.match(off(l.ents, 'Edit last message'), /Only the latest version/);
    assert.equal(off(l.ents, 'Revert this version'), ''); assert.equal(await page.getAttribute('#v-actions', 'aria-expanded'), 'true');
    const same = JSON.stringify(l);
    await page.keyboard.press('Escape');
    assert.equal(await hidden(), true); assert.equal(await active(), 'v-actions', 'Esc gives the focus back');
    // right-click on a row of the list: the same list, also for a version that is not selected
    await page.locator('#timeline li > button', { hasText: 'Second' }).first().click({ button: 'right' });
    await page.waitForSelector('#ctx:not([hidden])');
    assert.equal(JSON.stringify(await list()), same, 'the list of the row is the list of the button');
    await close(page);
    await page.locator('#timeline li > button', { hasText: 'Third' }).first().click({ button: 'right' });
    await page.waitForSelector('#ctx:not([hidden])');
    l = await list();
    assert.equal(off(l.ents, 'Edit last message'), '', 'the latest version can be edited'); assert.equal(await page.evaluate(() => document.getElementById('selected').textContent), 'Second', 'a right-click does not select');
    await page.keyboard.press('Escape');
    // Shift+F10 and the menu key on a row
    for (const key of ['Shift+F10', 'ContextMenu']) {
      await page.locator('#timeline li > button', { hasText: 'Third' }).first().focus();
      await page.keyboard.press(key);
      await page.waitForSelector('#ctx:not([hidden])');
      assert.deepEqual(names((await list()).ents), VERSION, key);
      await page.keyboard.press('Escape');
    }
    // the first version has nothing before it; a version of another branch can be copied
    await version('First');
    await openBtn(page, '#v-actions');
    assert.match(off(await entries(page), 'Revert this version'), /nothing to go back to/);
    await close(page);
    await page.check('#g-all');
    await version('Side only');
    await openBtn(page, '#v-actions');
    assert.equal(off(await entries(page), 'Copy this change to the current branch'), '', 'copy is possible for a version of another branch');
    await close(page);
    await page.uncheck('#g-all');
  });
  await step('Tab closes, a click outside closes, a grey entry does nothing, a double click chooses nothing', async () => {
    await version('Second');
    await openBtn(page, '#v-actions'); await page.keyboard.press('Tab');
    assert.equal(await hidden(), true); assert.equal(await active(), 'v-actions');
    await openBtn(page, '#v-actions'); await page.click('#h-time');
    assert.equal(await hidden(), true);
    await openBtn(page, '#v-actions');
    await stub([]);
    const editMessage = page.locator('#ctx button:has-text("Edit last message")');
    assert.equal(await editMessage.getAttribute('aria-disabled'), 'true', 'Edit last message is intentionally unavailable for this version');
    let calls = await page.evaluate(() => window.__calls.length);
    await editMessage.click({ force: true });
    let effects = await page.evaluate((n) => ({ questions: window.__q.length, calls: window.__calls.slice(n) }), calls);
    assert.equal(effects.questions, 0, 'a grey entry opened no question');
    assert(!effects.calls.some((cmd) => ['revert', 'pick'].includes(cmd)), `a grey entry sent no revert or copy request: ${effects.calls}`);
    assert.equal(await hidden(), false, 'a grey entry keeps the list open');
    assert.equal(await page.getAttribute('#ctx button:has-text("Edit last message")', 'aria-disabled'), 'true');
    assert.equal(await page.evaluate(() => document.getElementById('v-amend-box').hidden), true);
    const copyChange = page.locator('#ctx button:has-text("Copy this change")');
    assert.equal(await copyChange.getAttribute('aria-disabled'), 'true', 'copy is intentionally unavailable on the current branch');
    calls = await page.evaluate(() => window.__calls.length);
    await copyChange.click({ force: true });
    effects = await page.evaluate((n) => ({ questions: window.__q.length, calls: window.__calls.slice(n) }), calls);
    assert.equal(effects.questions, 0, 'a grey entry opened no question');
    assert(!effects.calls.some((cmd) => ['revert', 'pick'].includes(cmd)), `a grey entry sent no revert or copy request: ${effects.calls}`);
    assert.equal(await page.evaluate(() => document.getElementById('error').hidden && !document.querySelector('button.busy')), true, 'nothing ran');
    await close(page);
    await page.dblclick('#v-actions');
    await sleep(500);
    assert.equal(await page.evaluate(() => document.getElementById('nm-dlg').open || !document.getElementById('v-amend-box').hidden || window.__q.length > 0), false, 'a double click chose an entry');
    if (!(await hidden())) await close(page);
  });
  await step('review: the message is asked in the small window, in one place only', async () => {
    await pickBtn(page, '#v-actions', 'Add comment');
    await page.waitForSelector('#nm-dlg[open]');
    assert.equal(await page.textContent('#nm-title'), 'Add comment');
    assert.equal(await page.locator('#nm-extra').isHidden(), true);
    assert.equal(await page.locator('#rmsg').count(), 0);
    await page.click('#nm-dlg button[value=cancel]');
    await page.waitForFunction(() => !document.getElementById('nm-dlg').open);
    // the review can have an empty message: the error of a missing key stays in the window
    await pickBtn(page, '#v-actions', 'Ask for review');
    await page.waitForSelector('#nm-dlg[open]');
    await page.click('#nm-dlg button[value=ok]');
    await page.waitForFunction(() => !document.getElementById('nm-error').hidden || !document.getElementById('nm-dlg').open, null, { timeout: 15000 });
    assert.notEqual(await page.textContent('#nm-error').catch(() => ''), 'Type a name first.', 'an empty message is allowed');
    if (await page.evaluate(() => document.getElementById('nm-dlg').open)) await page.click('#nm-dlg button[value=cancel]');
    await page.waitForFunction(() => !document.getElementById('nm-dlg').open);
  });
  await step('edit last message and revert keep their question, busy state and error', async () => {
    await version('Third');
    await pickBtn(page, '#v-actions', 'Edit last message');
    assert.equal(await page.evaluate(() => document.getElementById('v-amend-box').hidden), false);
    assert.equal(await page.evaluate(() => document.activeElement.id), 'v-amend-msg');
    await stub([false]);
    await pickBtn(page, '#v-actions', 'Revert this version');
    await page.waitForFunction(() => window.__q.length === 1);
    assert.match((await asked())[0], /undoes this one/);
    await sleep(400);
    assert.equal(cli('log').includes('Revert'), false, 'a "no" changed nothing');
    // a failing request: the error message stands in the page
    await page.evaluate(() => { window.__hook.fail.pick = true; window.__hook.fail.revert = true; });
    await stub([true]);
    await pickBtn(page, '#v-actions', 'Revert this version');
    await page.waitForFunction(() => !document.getElementById('error').hidden, null, { timeout: 8000 });
    assert.match(await page.textContent('#error'), /injected failure/);
    await page.evaluate(() => { window.__hook.fail = {}; });
  });

  // ---- file ----------------------------------------------------------------------------------------------------------------
  await step('file: the same list in Changes and in a version; the danger entry is last, after a line', async () => {
    await view('changes');
    await page.waitForSelector('#status button[data-path="tools/x.dat"]');
    await page.locator('#status button[data-path="tools/x.dat"]').click({ button: 'right' });
    await page.waitForSelector('#ctx:not([hidden])');
    let l = await list();
    assert.deepEqual(names(l.ents), ['Who changed this?', 'Lock', 'Unlock', 'Never save this file', 'Never save this folder (tools)', 'Never save files of this type (*.dat)']);
    assert.equal(l.lines, 0);
    await close(page);
    await version('First');
    await page.locator('#files button', { hasText: 'a.txt' }).click();
    await page.waitForFunction(() => !document.getElementById('f-actions').disabled);
    await openBtn(page, '#f-actions');
    l = await list();
    assert.deepEqual(names(l.ents), ['Who changed this?', 'Lock', 'Unlock', 'Save a copy of this version', 'Never save this file', 'Never save files of this type (*.txt)', 'Go back to this version (replace)']);
    assert.equal(l.ents.at(-1).danger, true); assert.equal(l.lines, 1);
    assert.equal(await page.evaluate(() => document.querySelector('#ctx hr').nextElementSibling.textContent.startsWith('Go back')), true, 'the line stands before the danger entry');
    const same = JSON.stringify(l);
    await close(page);
    assert.equal(await active(), 'f-actions');
    await page.locator('#files button', { hasText: 'a.txt' }).click({ button: 'right' });
    await page.waitForSelector('#ctx:not([hidden])');
    assert.equal(JSON.stringify(await list()), same, 'the row and the button give the same list');
    await close(page);
    // "Go back" asks, and a "no" keeps the current working file unchanged.
    const before = readFileSync(path.join(demo, 'a.txt'), 'utf8');
    assert.equal(before, '1\n', 'the earlier stash restored the fixture to First');
    await stub([false]);
    await pickBtn(page, '#f-actions', 'Go back to this version');
    await page.waitForFunction(() => window.__q.length === 1);
    assert.match((await asked())[0], /Replace the file/);
    await sleep(300);
    assert.equal(readFileSync(path.join(demo, 'a.txt'), 'utf8'), before);
  });
  await step('busy state while an entry runs, and its error message', async () => {
    await page.evaluate(() => { window.__hook.delay.lock = 1500; });
    await openBtn(page, '#f-actions');
    await page.click('#ctx button:has-text("Lock")');
    await page.waitForFunction(() => document.getElementById('f-actions').classList.contains('busy') && document.getElementById('f-actions').getAttribute('aria-busy') === 'true', null, { timeout: 4000 });
    await page.waitForFunction(() => /Locked/.test(document.getElementById('notice').textContent), null, { timeout: 8000 });
    assert.equal(await page.evaluate(() => document.getElementById('f-actions').classList.contains('busy')), false);
    await page.evaluate(() => { window.__hook.delay = {}; window.__hook.fail.unlock = true; });
    await pickBtn(page, '#f-actions', 'Unlock');
    await page.waitForFunction(() => !document.getElementById('error').hidden);
    assert.match(await page.textContent('#error'), /injected failure/);
    await page.evaluate(() => { window.__hook.fail = {}; });
    cli('unlock', 'a.txt');
  });

  // ---- branch, name, stash --------------------------------------------------------------------------------------------------
  await step('branch: four entries, delete last in the danger colour and with its question; the current branch is grey', async () => {
    await view('branches');
    await page.waitForFunction(() => document.querySelectorAll('#branches li').length >= 4);
    const row = (b) => page.locator('#branches li').filter({ has: page.locator('span').filter({ hasText: new RegExp(`^${b}( \\(current\\))?$`) }) });
    await row('main').locator('button[aria-haspopup=menu]').click();
    await page.waitForSelector('#ctx:not([hidden])');
    let l = await list();
    assert.deepEqual(names(l.ents), ['Switch to this branch', 'Merge into the current branch', 'Rename this branch', 'Delete branch main']);
    assert(l.ents[0].off && l.ents[1].off && !l.ents[2].off && l.ents[3].off && l.ents[3].danger); assert.equal(l.lines, 1);
    await close(page);
    await row('dd').locator('button[aria-haspopup=menu]').click();
    await page.waitForSelector('#ctx:not([hidden])');
    l = await list();
    assert(l.ents.every((e) => !e.off));
    await close(page);
    await stub([false]);
    await pick(page, '#branches li:has-text("dd")', 'Delete branch dd');
    await page.waitForFunction(() => window.__q.length === 1);
    assert.match((await asked())[0], /Delete the branch dd/);
    await sleep(300);
    assert(cli('branch').includes('dd'), 'a "no" changed nothing');
  });
  await step('name: one entry, delete, with its question', async () => {
    await version('Second');
    await page.waitForFunction(() => document.querySelectorAll('#v-names li').length >= 1);
    await page.locator('#v-names li button[aria-haspopup=menu]').first().click();
    await page.waitForSelector('#ctx:not([hidden])');
    const l = await list();
    assert.equal(l.ents.length, 1); assert(l.ents[0].danger && /^Delete the name/.test(l.ents[0].text));
    await stub([false]);
    await page.click('#ctx button');
    await page.waitForFunction(() => window.__q.length === 1);
    assert.match((await asked())[0], /Only the name goes/);
  });
  await step('stash: restore, then delete after a line, with its question', async () => {
    await view('changes');
    await page.waitForSelector('#stashes li');
    await page.locator('#stashes li button[aria-haspopup=menu]').click();
    await page.waitForSelector('#ctx:not([hidden])');
    const l = await list();
    assert.deepEqual(names(l.ents), ['Restore stashed changes', 'Delete']); assert(l.ents[1].danger); assert.equal(l.lines, 1);
    await close(page);
    await page.locator('#stashes li').click({ button: 'right' });
    await page.waitForSelector('#ctx:not([hidden])');
    assert.deepEqual(names((await list()).ents), ['Restore stashed changes', 'Delete'], 'a right-click gives the same list');
    await close(page);
    await stub([false]);
    await pick(page, '#stashes li', 'Delete');
    await page.waitForFunction(() => window.__q.length === 1);
    assert.match((await asked())[0], /Delete this stash/);
    await sleep(300);
    assert(cli('stash', 'list').includes('wip'), 'a "no" changed nothing');
  });

  // ---- a list that is drawn again while it is open -----------------------------------------------------------------------------
  await step('lists drawn again while a list is open: it closes and the focus goes to the same thing', async () => {
    await view('branches');
    await page.waitForFunction(() => document.querySelectorAll('#branches li').length >= 4);
    await page.locator('#branches li:has-text("mv") button[aria-haspopup=menu]').click();
    await page.waitForSelector('#ctx:not([hidden])');
    await page.evaluate(() => showBranches());
    await page.waitForFunction(() => document.getElementById('ctx').hidden);
    await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Actions for mv');
    await view('versions');
    await page.locator('#timeline li > button', { hasText: 'Second' }).first().click({ button: 'right' });
    await page.waitForSelector('#ctx:not([hidden])');
    const id = await page.evaluate(() => document.activeElement && state.graph.rows.find((r) => r.message === 'Second').id);
    await page.evaluate(() => renderTimeline());
    await page.waitForFunction(() => document.getElementById('ctx').hidden);
    await page.waitForFunction((x) => document.activeElement?.dataset?.id === x, id);
    await view('changes');
    await page.locator('#status button[data-path="new.txt"]').click({ button: 'right' });
    await page.waitForSelector('#ctx:not([hidden])');
    writeFileSync(path.join(demo, 'later.txt'), 'l\n');
    await page.waitForFunction(() => document.getElementById('ctx').hidden, null, { timeout: 15000 });
    await page.waitForFunction(() => document.activeElement?.dataset?.path === 'new.txt');
    rmSync(path.join(demo, 'later.txt'));
  });

  // ---- size of the window and of the text; colours ----------------------------------------------------------------------------
  await step('the list scrolls and stays inside the window at 800 x 600 and at 200 % text', async () => {
    await version('Second');
    for (const [w, h, fs] of [[800, 600, '15px'], [800, 600, '30px'], [390, 600, '30px']]) {
      await page.setViewportSize({ width: w, height: h });
      await page.evaluate((f) => { document.documentElement.style.fontSize = f; }, fs);
      await sleep(300);
      await page.evaluate(() => document.getElementById('v-actions').scrollIntoView({ block: 'end' }));
      await openBtn(page, '#v-actions');
      const g = await page.evaluate(() => { const r = document.getElementById('ctx').getBoundingClientRect(), m = document.getElementById('ctx'); return { ok: r.left >= 0 && r.top >= 0 && r.right <= innerWidth + 0.5 && r.bottom <= innerHeight + 0.5, scrolls: m.scrollHeight > m.clientHeight, h: r.height }; });
      assert(g.ok, `the list is outside the window at ${w} x ${h}, text ${fs}: ${JSON.stringify(g)}`);
      await page.keyboard.press('End');
      const last = await page.evaluate(() => { const b = [...document.querySelectorAll('#ctx button')].at(-1), r = b.getBoundingClientRect(), m = document.getElementById('ctx').getBoundingClientRect(); return r.bottom <= m.bottom + 1 && r.top >= m.top - 1; });
      assert(last, `the last entry cannot be reached at ${w} x ${h}, text ${fs}`);
      if (fs === '30px') assert(g.scrolls, `the list should scroll at text ${fs}: ${JSON.stringify(g)}`);
      await close(page);
      // a double click on the button, also where the list covers it, chooses no entry
      await page.dblclick('#v-actions');
      await sleep(400);
      assert.equal(await page.evaluate(() => document.getElementById('nm-dlg').open || !document.getElementById('v-amend-box').hidden), false, 'a double click chose an entry');
      if (!(await hidden())) await close(page);
    }
    await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
    await page.setViewportSize({ width: 1100, height: 900 });
  });
  await step('danger entries have a contrast of 4.5 in the three themes, also under the pointer and with the focus', async () => {
    await view('changes');
    await page.waitForSelector('#stashes li');
    for (const theme of ['light', 'dark', 'oled']) {
      await page.evaluate((t) => applyTheme(t), theme);
      await openBtn(page, '#stashes li button[aria-haspopup=menu]');
      const d = '#ctx button.ctx-danger';
      assert(await ratio(d) >= 4.5, `${theme}: danger entry ${await ratio(d)}`);
      await page.hover(d); assert(await ratio(d) >= 4.5, `${theme}: danger entry under the pointer ${await ratio(d)}`);
      await page.hover('#ctx button:first-child');
      await page.keyboard.press('End');
      assert.equal(await page.evaluate(() => document.activeElement.classList.contains('ctx-danger')), true);
      assert(await ratio(d) >= 4.5, `${theme}: danger entry with the focus ${await ratio(d)}`);
      // red is not the only sign: the line before it and its words
      assert.equal(await page.locator('#ctx hr').count(), 1);
      await close(page);
      await view('branches');
      await page.waitForFunction(() => document.querySelectorAll('#branches li').length >= 4);
      await openBtn(page, '#branches li:has-text("main") button[aria-haspopup=menu]'); // the current branch has grey entries
      assert(await page.$('#ctx button[aria-disabled=true]'), 'no grey entry to measure');
      assert(await ratio('#ctx button[aria-disabled=true]') >= 4.5, `${theme}: grey entry ${await ratio('#ctx button[aria-disabled=true]')}`);
      await close(page);
      await view('changes');
    }
    await page.evaluate(() => applyTheme('light'));
  });

  // ---- file with a merge conflict, autosave -----------------------------------------------------------------------------------
  await step('merge conflict: edit and mark resolved first, then keep mine and keep theirs after a line (keep theirs asks)', async () => {
    await openFolder(demoMerge);
    await page.evaluate(() => showMerge(null));
    await page.waitForSelector('#merge-conflicts li button');
    await page.click('#merge-conflicts li button');
    await page.waitForSelector('#merge-side:not([hidden])');
    await openBtn(page, '#merge-actions');
    let l = await list();
    assert.deepEqual(names(l.ents), ['Edit and mark resolved', 'Keep mine', 'Keep theirs']);
    assert(!l.ents[0].danger && l.ents[1].danger && l.ents[2].danger); assert.equal(l.lines, 1);
    const same = JSON.stringify(l);
    await close(page);
    await page.locator('#merge-conflicts li button').click({ button: 'right' });
    await page.waitForSelector('#ctx:not([hidden])');
    assert.equal(JSON.stringify(await list()), same);
    await close(page);
    await stub([false]);
    await pickBtn(page, '#merge-actions', 'Keep theirs');
    await page.waitForFunction(() => window.__q.length === 1);
    assert.match((await asked())[0], /Replace your version/);
    await sleep(300);
    assert.equal(await page.locator('#merge-conflicts li').count(), 1, 'a "no" resolved nothing');
  });
  await step('autosave: the list of an autosave from the row and from its details; delete and bring back after a line', async () => {
    await openFolder(demoAuto);
    await view('settings');
    if (!(await page.isChecked('#as-on'))) await page.click('#as-on');
    await page.waitForFunction(() => document.getElementById('as-on').checked);
    await sleep(4000);
    writeFileSync(path.join(demoAuto, 'notes.md'), '# Notes\n\nSecond line.\n');
    await view('versions');
    await page.waitForSelector('#autosaves li button', { timeout: 40000 });
    await page.locator('#autosaves li button').first().click();
    await page.waitForSelector('#as-detail:not([hidden])');
    await openBtn(page, '#as-menu');
    const l = await list();
    assert.deepEqual(names(l.ents), ['See the changes', 'Save a copy to another folder', 'Save as a version', 'Bring back these files', 'Delete']);
    assert(l.ents[3].danger && l.ents[4].danger && !l.ents[0].danger); assert.equal(l.lines, 1);
    const same = JSON.stringify(l);
    await close(page);
    await page.locator('#autosaves li button').first().click({ button: 'right' });
    await page.waitForSelector('#ctx:not([hidden])');
    assert.equal(JSON.stringify(await list()), same, 'the row and the details give the same list');
    // drawn again while open
    await page.evaluate(() => paintAutosaves());
    await page.waitForFunction(() => document.getElementById('ctx').hidden);
    await page.waitForFunction(() => document.activeElement?.dataset?.id);
    await pickBtn(page, '#as-menu', 'Delete');
    assert.match(await page.textContent('#as-panel-title'), /Delete this autosave/);
    await page.click('#as-cancel');
    assert.equal(await active(), 'as-menu', 'the focus goes back to the button');
    await page.click('#as-close');
  });
  console.log(results.map((r) => r.join('  ')).join('\n'));
  console.log('PASS lists (AC-11)');
} catch (e) {
  console.log(results.map((r) => r.join('  ')).join('\n'));
  console.error(e);
  process.exitCode = 1;
} finally {
  await browser?.close().catch(() => {});
  await kill();
  for (const d of [demo, demoMerge, demoAuto]) rmSync(d, { recursive: true, force: true });
  rmSync(profile, { recursive: true, force: true });
}
