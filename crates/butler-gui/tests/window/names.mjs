// SPEC-011 AC-2 and AC-3: names for versions (milestone, tag), a branch from an old version, rename and delete of branches.
// Drives Alfred over CDP with a throw-away profile (the debug build is fine: ALFRED_DEBUG_EXE, else ALFRED_EXE).
// Needs butler.exe (BUTLER_EXE): it makes the test folders and says what `butler log` and `butler branch` show. Synthetic data only. Port 9232.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { pick } from './menu.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_DEBUG_EXE || process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const butler = process.env.BUTLER_EXE || path.resolve(here, '../../../../target/release/butler.exe');
const demo = process.env.ALFRED_NAMES_DEMO || 'C:\\demo\\names';
const demo2 = `${demo}-2`, demo3 = `${demo}-clinical`;
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-names-'));
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const env = { ...process.env, BUTLER_USER_CONFIG: userCfg };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const cliIn = (cwd, ...a) => execFileSync(butler, a, { cwd, env, stdio: 'pipe' }).toString();
const cli = (...a) => cliIn(demo, ...a);
const branches = (cwd = demo) => cliIn(cwd, 'branch').split('\n').filter(Boolean).map((l) => l.replace(/^[* ]\s*/, '').split(' ')[0]);
const current = (cwd = demo) => cliIn(cwd, 'branch').split('\n').find((l) => l.startsWith('*')).replace(/^\*\s*/, '').split(' ')[0];

for (const d of [demo, demo2, demo3]) { rmSync(d, { recursive: true, force: true }); mkdirSync(d, { recursive: true }); }
const save = (cwd, text, msg, ...more) => { writeFileSync(path.join(cwd, 'a.txt'), text); cliIn(cwd, 'commit', '-m', msg, ...more); };
cli('init', '.');
save(demo, '1\n', 'First'); save(demo, '2\n', 'Second'); save(demo, '3\n', 'Third');
for (const b of ['merged', 'dd', 'slow', 'mv']) cli('branch', 'create', b);
cli('switch', '--create', 'side'); writeFileSync(path.join(demo, 'side.txt'), 's'); cli('commit', '-m', 'Side only'); cli('switch', 'main');
cliIn(demo2, 'init', '.'); save(demo2, 'x\n', 'Other project');
cliIn(demo3, 'init', '.'); cliIn(demo3, 'config', 'set', 'profile.name', 'clinical');
save(demo3, 'c1\n', 'First', '--reason', 'first version here');
cliIn(demo3, 'switch', '--create', 'side'); save(demo3, 'c2\n', 'Side only', '--reason', 'work on a side branch'); cliIn(demo3, 'switch', 'main');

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
const view = async (v) => { await page.click(`#nav button[data-view="${v}"]`); };
const version = async (msg) => {
  await view('versions');
  await page.locator('#timeline li > button', { hasText: msg }).first().click();
  await page.waitForFunction((m) => document.getElementById('selected').textContent === m && !document.getElementById('v-actions').disabled, msg, { timeout: 15000 });
};
const chips = (msg) => page.locator('#timeline li', { hasText: msg }).first().textContent();
const dlgOpen = () => page.waitForSelector('#nm-dlg[open]');
const dlgGone = () => page.waitForFunction(() => !document.getElementById('nm-dlg').open, null, { timeout: 15000 });
const err = () => page.textContent('#nm-error');
// WebView2 over CDP does not emit dialog events: confirm() is a stub that records the question, waits for `__gate` if set, then answers.
const stub = (answers) => page.evaluate((a) => {
  window.__q = []; window.__ans = a.slice(); window.__gate = null;
  window.confirm = async (t) => { window.__q.push(t); if (window.__gate) await window.__gate; await new Promise((r) => setTimeout(r, 150)); return window.__ans.length ? window.__ans.shift() : true; };
}, answers);
const asked = () => page.evaluate(() => window.__q);
const rowOf = (b) => page.locator('#branches li').filter({ has: page.locator('span').filter({ hasText: new RegExp(`^${b}( \\(current\\))?$`) }) });
const inBranches = async (b) => { await view('branches'); await page.waitForFunction(() => document.querySelectorAll('#branches li').length > 0, null, { timeout: 15000 }); await sleep(300); return rowOf(b); };
const vmenu = async (text) => { await page.click('#v-actions'); await page.waitForSelector('#ctx:not([hidden])'); await page.click(`#ctx button:has-text("${text}")`); };
const bmenu = async (b, text) => { await rowOf(b).locator('button[aria-haspopup=menu]').click(); await page.waitForSelector('#ctx:not([hidden])'); await page.click(`#ctx button:has-text("${text}")`); };
const idle = () => page.waitForFunction(() => !window.__inflight && !document.querySelector('button.busy'), null, { timeout: 15000 });

try {
  app = spawn(exe, [], { stdio: 'ignore', env: { ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9232', WEBVIEW2_USER_DATA_FOLDER: profile } });
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9232'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  await page.setViewportSize({ width: 1100, height: 900 });
  await page.waitForSelector('#v-home:not([hidden])');
  await page.fill('#path', demo); await page.click('#open');
  await page.waitForFunction(() => document.getElementById('bar-branch').textContent === 'main', null, { timeout: 20000 });
  await page.evaluate(() => {
    const old = window.__TAURI__, inv = old.core.invoke.bind(old.core);
    window.__delay = {}; window.__inflight = '';
    window.__TAURI__ = { ...old, dialog: old.dialog, core: { ...old.core, invoke: async (c, x) => {
      const r = await inv(c, x), ms = window.__delay[x?.cmd];
      if (ms) { window.__inflight = x.cmd; await new Promise((f) => setTimeout(f, ms)); window.__inflight = ''; }
      return r;
    } } };
  });

  // ---- AC-2: milestone and tag, make and delete ------------------------------------------------------------------
  await stub([]);
  await version('Second');
  // keyboard: Enter on the button opens the dialog, the focus goes into the name
  await page.focus('#v-actions'); await page.keyboard.press('Enter');
  await page.waitForSelector('#ctx:not([hidden])');
  assert.equal(await page.getAttribute('#v-actions', 'aria-expanded'), 'true');
  await page.keyboard.press('Enter');
  await dlgOpen();
  assert.equal(await page.evaluate(() => document.activeElement.id), 'nm-name');
  assert.equal(await page.textContent('#nm-title'), 'Name this version');
  const kinds = await page.locator('#nm-dlg fieldset .meta').allTextContents();
  assert(kinds.length === 2 && kinds.every((k) => k.length > 20), 'each kind has a sentence');
  // a name that the engine refuses stays in the dialog, with the message, and the reason
  await page.fill('#nm-name', 'my milestone'); await page.fill('#nm-msg', 'Handed in');
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => !document.getElementById('nm-error').hidden, null, { timeout: 15000 });
  assert(/not a valid name/.test(await err()) && /no spaces/.test(await err()), await err());
  assert.equal(await page.inputValue('#nm-name'), 'my milestone'); assert.equal(await page.inputValue('#nm-msg'), 'Handed in');
  assert(await page.evaluate(() => document.getElementById('nm-dlg').open));
  await page.fill('#nm-name', ''); await page.keyboard.press('Enter');
  assert(/Type a name/.test(await err()));
  await page.fill('#nm-name', 'm1'); await page.keyboard.press('Enter');
  await dlgGone();
  await page.waitForFunction(() => /Milestone m1/.test(document.getElementById('timeline').textContent), null, { timeout: 15000 });
  assert(/milestone: m1/.test(cli('log')), 'butler log shows the milestone');
  assert(/has a name now/.test(await page.textContent('#notice')));
  assert.equal(await page.evaluate(() => document.activeElement.id), 'v-actions', 'the focus goes back to the button');
  // a milestone name twice is refused; a tag on the same version with the mouse and no message
  await vmenu('Name this version');
  await dlgOpen();
  await page.fill('#nm-name', 'm1'); await page.click('#nm-dlg button[value=ok]');
  await page.waitForFunction(() => /already exists/.test(document.getElementById('nm-error').textContent), null, { timeout: 15000 });
  assert.equal(await page.inputValue('#nm-name'), 'm1');
  await page.check('input[name=nm-kind][value=tag]');
  await page.fill('#nm-name', 't1'); await page.click('#nm-dlg button[value=ok]');
  await dlgGone();
  await page.waitForFunction(() => /Tag t1/.test(document.getElementById('timeline').textContent), null, { timeout: 15000 });
  assert(/tag: t1/.test(cli('log')));
  // cancel keeps nothing
  await vmenu('Name this version'); await dlgOpen(); await page.fill('#nm-name', 'nope'); await page.click('#nm-dlg button[value=cancel]'); await dlgGone();
  assert(!/nope/.test(cli('log')));
  // the kind starts at Milestone each time
  await vmenu('Name this version'); await dlgOpen();
  assert.equal(await page.isChecked('input[name=nm-kind][value=milestone]'), true, 'the kind starts at Milestone');
  await page.keyboard.press('Escape'); await dlgGone();
  // the names of the version, each with a delete that asks and says that the version stays
  assert.deepEqual(await page.locator('#v-names li').allTextContents(), ['Milestone m1Actions', 'Tag t1Actions']);
  await stub([false]);
  await pick(page, '#v-names li:first-child', 'Delete the name');
  await page.waitForFunction(() => window.__q.length === 1);
  assert(/Only the name goes/.test((await asked())[0]) && /version itself.*stays/.test((await asked())[0]), (await asked())[0]);
  await sleep(300);
  assert(/milestone: m1/.test(cli('log')), 'no: nothing is deleted');
  await stub([true, true]);
  await pick(page, '#v-names li:first-child', 'Delete the name');
  await page.waitForFunction(() => !/Milestone m1/.test(document.getElementById('timeline').textContent), null, { timeout: 15000 });
  assert(!/milestone: m1/.test(cli('log')) && /tag: t1/.test(cli('log')));
  await pick(page, '#v-names li:first-child', 'Delete the name');
  await page.waitForFunction(() => !/Tag t1/.test(document.getElementById('timeline').textContent), null, { timeout: 15000 });
  assert(!/tag: t1/.test(cli('log')) && /Second/.test(cli('log')), 'the version stays');
  assert.equal((await page.locator('#v-names li').count()), 0);
  // a name made in the graph's version too: the graph dot selects the same version
  await page.locator('#graph-slot .gnode').nth(1).click();
  await page.waitForFunction(() => document.getElementById('selected').textContent === 'Second' && !document.getElementById('v-actions').disabled, null, { timeout: 15000 });
  await vmenu('Name this version'); await dlgOpen(); await page.check('input[name=nm-kind][value=milestone]'); await page.fill('#nm-name', 'g1'); await page.fill('#nm-msg', 'From the graph'); await page.keyboard.press('Enter'); await dlgGone();
  await page.waitForFunction(() => /Milestone g1/.test(document.getElementById('timeline').textContent), null, { timeout: 15000 });
  assert(/milestone: g1/.test(cli('log')));

  // ---- AC-3: a branch from an old version -----------------------------------------------------------------------
  const before = readFileSync(path.join(demo, 'a.txt'), 'utf8');
  await version('First');
  await vmenu('New branch from this version'); await dlgOpen();
  assert.equal(await page.textContent('#nm-title'), 'New branch from this version');
  assert(/does not change the files in your folder/.test(await page.textContent('#nm-intro')) && /Switch/.test(await page.textContent('#nm-intro')));
  assert.equal(await page.isHidden('#nm-msg'), true, 'a branch has no message or kind');
  await page.fill('#nm-name', 'bad name'); await page.keyboard.press('Enter');
  await page.waitForFunction(() => /not a valid name/.test(document.getElementById('nm-error').textContent), null, { timeout: 15000 });
  assert.equal(await page.inputValue('#nm-name'), 'bad name');
  await page.fill('#nm-name', 'main'); await page.keyboard.press('Enter');
  await page.waitForFunction(() => /already exists/.test(document.getElementById('nm-error').textContent), null, { timeout: 15000 });
  await page.fill('#nm-name', 'old'); await page.keyboard.press('Enter'); await dlgGone();
  await page.waitForFunction(() => /Your folder is unchanged/.test(document.getElementById('notice').textContent), null, { timeout: 15000 });
  assert(branches().includes('old') && current() === 'main', 'the branch is made; the folder stays on main');
  assert.equal(readFileSync(path.join(demo, 'a.txt'), 'utf8'), before, 'no file changed');
  assert(cli('branch').split('\n').find((l) => /\bold\b/.test(l)).includes(cli('log').split('\n').find((l) => /First/.test(l)).slice(0, 12)), 'old starts at First');

  // rename: refused names stay in the dialog
  await inBranches('old');
  await bmenu('old', 'Rename'); await dlgOpen();
  assert(/old/.test(await page.textContent('#nm-title')) && (await page.inputValue('#nm-name')) === 'old');
  assert.equal(await page.isHidden('#nm-extra'), true);
  for (const [bad, re] of [['side', /already exists/], ['has space', /not a valid name/], ['-x', /not a valid name/], ...(process.platform === 'win32' ? [['OLD', /already exists.*another name first/]] : [])]) {
    await page.fill('#nm-name', bad); await page.keyboard.press('Enter');
    await page.waitForFunction(() => !document.getElementById('nm-error').hidden, null, { timeout: 15000 });
    assert(re.test(await err()), `${bad}: ${await err()}`);
    assert.equal(await page.inputValue('#nm-name'), bad, 'the typed text stays');
    await page.evaluate(() => { document.getElementById('nm-error').hidden = true; });
  }
  await page.fill('#nm-name', 'older'); await page.keyboard.press('Enter'); await dlgGone();
  await page.waitForFunction(() => /now called older/.test(document.getElementById('notice').textContent), null, { timeout: 15000 });
  assert(branches().includes('older') && !branches().includes('old'));
  // the current branch: rename shows the new name everywhere; delete is not offered
  await inBranches('main');
  // ---- the list of actions of a branch -----------------------------------------------------------------------
  const trig = rowOf('main').locator('button[aria-haspopup=menu]');
  assert.equal(await trig.getAttribute('aria-label'), 'Actions for main');
  assert.equal(await trig.getAttribute('aria-expanded'), 'false');
  await trig.focus(); await page.keyboard.press('Enter');
  await page.waitForSelector('#ctx:not([hidden])');
  assert.equal(await trig.getAttribute('aria-expanded'), 'true');
  assert.equal(await page.getAttribute('#ctx', 'role'), 'menu');
  const entries = () => page.evaluate(() => [...document.querySelectorAll('#ctx button')].map((b) => [b.firstChild.textContent, b.getAttribute('aria-disabled'), b.querySelector('.why')?.textContent || '']));
  assert.deepEqual(await entries(), [['Switch to this branch', 'true', 'You are on this branch.'], ['Merge into the current branch', 'true', 'You are on this branch.'], ['Rename this branch', null, ''], ['Delete branch main', 'true', 'You are on this branch.']]);
  assert.equal(await page.locator('#ctx hr[role=separator]').count(), 1, 'a line before the dangerous entry');
  assert.equal(await page.evaluate(() => document.querySelector('#ctx').children[3].tagName), 'HR');
  // a greyed entry is reached with the arrow keys and does nothing
  assert.equal(await page.evaluate(() => document.activeElement.firstChild.textContent), 'Switch to this branch', 'the first entry has the focus, greyed or not');
  await page.keyboard.press('End');
  assert.equal(await page.evaluate(() => document.activeElement.firstChild.textContent), 'Delete branch main');
  await page.keyboard.press('Home'); await page.keyboard.press('ArrowUp');
  assert.equal(await page.evaluate(() => document.activeElement.firstChild.textContent), 'Delete branch main', 'wraps round');
  await stub([true]);
  await page.keyboard.press('Enter'); await sleep(500);
  assert.equal(await page.locator('#ctx').isHidden(), false, 'a greyed entry does not close the list');
  assert.equal((await asked()).length, 0); assert(branches().includes('main'));
  await page.keyboard.press('Escape');
  assert.equal(await page.evaluate(() => document.activeElement.getAttribute('aria-label')), 'Actions for main', 'the focus goes back to the button');
  assert.equal(await trig.getAttribute('aria-expanded'), 'false');
  // the same list with the right button on the row; the button closes it again
  await rowOf('main').click({ button: 'right' });
  await page.waitForSelector('#ctx:not([hidden])');
  assert.equal((await entries()).length, 4);
  await page.keyboard.press('Escape');
  await trig.click(); await page.waitForSelector('#ctx:not([hidden])'); await trig.click();
  await page.waitForFunction(() => document.getElementById('ctx').hidden);
  // a right-click on the button of the open list opens a list again, and the next click on the button still works
  await trig.click(); await page.waitForSelector('#ctx:not([hidden])');
  await trig.click({ button: 'right' }); await page.waitForSelector('#ctx:not([hidden])');
  await page.keyboard.press('Escape');
  await trig.click();
  await page.waitForSelector('#ctx:not([hidden])', { timeout: 3000 });
  // the list behind an open menu is drawn again: the menu closes, the focus is on the new button of the same branch
  await page.evaluate(() => showBranches());
  await page.waitForFunction(() => document.getElementById('ctx').hidden && document.activeElement?.getAttribute('aria-label') === 'Actions for main', null, { timeout: 5000 });
  assert.equal(await page.evaluate(() => document.querySelector('#branches').contains(document.activeElement)), true);
  // the dangerous entry of another branch: danger colour, contrast in three themes, also when it is chosen; the others keep the text colour
  const col = async (sel) => page.evaluate((x) => { const e = document.querySelector(x); const s = getComputedStyle(e); return { c: s.color, bg: getComputedStyle(document.getElementById('ctx')).backgroundColor, text: getComputedStyle(document.documentElement).getPropertyValue('--text'), danger: getComputedStyle(document.documentElement).getPropertyValue('--danger') }; }, sel);
  const Lm = (s) => { const m = s.match(/[\d.]+/g).map(Number).slice(0, 3).map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * m[0] + 0.7152 * m[1] + 0.0722 * m[2]; };
  const ratio = (a, b) => { const [x, y] = [Lm(a), Lm(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
  for (const theme of ['light', 'dark', 'oled']) {
    await page.evaluate((t) => applyTheme(t), theme);
    await rowOf('side').locator('button[aria-haspopup=menu]').click(); await page.waitForSelector('#ctx:not([hidden])');
    const d = await col('#ctx button.ctx-danger'), n = await col('#ctx button:nth-of-type(3)');
    assert.notEqual(d.c, n.c, `${theme}: the dangerous entry has another colour`);
    assert(ratio(d.c, d.bg) >= 4.5, `${theme}: danger text ${d.c} on ${d.bg}`);
    await page.keyboard.press('End'); // chosen: the focus colour behind it
    const sel = await page.evaluate(() => { const b = document.activeElement; const s = getComputedStyle(b); return [s.color, s.backgroundColor, getComputedStyle(document.getElementById('ctx')).backgroundColor]; });
    // the selected entry's own background is a translucent tint over the panel: take the panel behind it
    assert(ratio(sel[0], sel[2]) >= 4.5, `${theme}: selected danger entry`);
    assert(/Delete/.test(await page.evaluate(() => document.activeElement.textContent)), 'the word says it too');
    await page.keyboard.press('Escape');
  }
  await page.evaluate(() => applyTheme('light'));
  // the list stays inside the window at 800 x 600 and at 200 % text, and scrolls when it is higher than the window
  const inside = () => page.evaluate(() => { const r = document.getElementById('ctx').getBoundingClientRect(); return r.top >= 0 && r.left >= 0 && r.bottom <= innerHeight && r.right <= innerWidth; });
  await page.setViewportSize({ width: 800, height: 600 });
  await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
  await rowOf('side').locator('button[aria-haspopup=menu]').click(); await page.waitForSelector('#ctx:not([hidden])');
  assert(await inside(), 'inside the window at 800 x 600 and 200 % text');
  await page.keyboard.press('Escape');
  await page.setViewportSize({ width: 800, height: 180 });
  await rowOf('side').locator('button[aria-haspopup=menu]').click(); await page.waitForSelector('#ctx:not([hidden])');
  assert(await inside(), 'inside a very low window');
  assert(await page.evaluate(() => { const m = document.getElementById('ctx'); return m.scrollHeight > m.clientHeight && getComputedStyle(m).overflowY === 'auto'; }), 'the list scrolls');
  await page.keyboard.press('End');
  assert(await page.evaluate(() => { const m = document.getElementById('ctx').getBoundingClientRect(), b = document.activeElement.getBoundingClientRect(); return b.bottom <= m.bottom + 1 && b.top >= m.top - 1; }), 'the chosen entry is in view');
  await page.keyboard.press('Escape');
  await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
  await page.setViewportSize({ width: 1100, height: 900 });

  await bmenu('main', 'Rename'); await dlgOpen();
  await page.fill('#nm-name', 'trunk'); await page.keyboard.press('Enter'); await dlgGone();
  await page.waitForFunction(() => document.getElementById('bar-branch').textContent === 'trunk', null, { timeout: 15000 });
  assert.equal(current(), 'trunk');
  assert(/HEAD -> trunk/.test(cli('log')));
  await page.waitForFunction(() => { const n = [...document.querySelectorAll('#branches li > span:first-child')].map((x) => x.textContent); return n.includes('trunk (current)') && !n.some((x) => x.startsWith('main')); }, null, { timeout: 15000 });
  await version('Third');
  assert(/trunk/.test(await chips('Third')) && !/main/.test(await chips('Third')), 'the timeline shows the new name');

  // ---- delete: a branch that another branch holds: one question --------------------------------------------------
  await stub([true]);
  await inBranches('merged');
  await bmenu('merged', 'Delete branch');
  await page.waitForFunction(() => /was deleted/.test(document.getElementById('notice').textContent), null, { timeout: 15000 });
  assert.equal((await asked()).length, 1);
  assert(/Delete the branch merged/.test((await asked())[0]) && /Only the name of the branch goes/.test((await asked())[0]));
  assert(!branches().includes('merged'));
  // a double click on Delete: one question, one deletion, no error
  await stub([true]);
  await inBranches('dd');
  await rowOf('dd').locator('button[aria-haspopup=menu]').click(); await page.waitForSelector('#ctx:not([hidden])');
  await page.evaluate(() => { const b = [...document.querySelectorAll('#ctx button')].find((x) => /Delete branch/.test(x.textContent)); b.click(); b.click(); }); // a double click
  await page.waitForFunction(() => /was deleted/.test(document.getElementById('notice').textContent), null, { timeout: 15000 });
  await sleep(600); await idle();
  assert.equal((await asked()).length, 1, 'a double click asks once');
  assert(await page.isHidden('#error'), `no error: ${await page.textContent('#error')}`);
  assert(!branches().includes('dd'));
  // a branch with versions that no other branch holds: a second question with the number; "no" keeps it
  await stub([true, false]);
  await inBranches('side');
  await bmenu('side', 'Delete branch');
  await page.waitForFunction(() => window.__q.length === 2, null, { timeout: 15000 });
  const q = await asked();
  assert(/1 version\(s\) are on no other branch, tag or milestone/.test(q[1]) && /disappear from the lists/.test(q[1]) && /later clean-up/.test(q[1]), q[1]);
  await sleep(500);
  assert(branches().includes('side'), 'no: the branch stays');
  await stub([true, true]);
  await inBranches('side');
  await bmenu('side', 'Delete branch');
  await page.waitForFunction(() => /was deleted/.test(document.getElementById('notice').textContent), null, { timeout: 15000 });
  assert.equal((await asked()).length, 2);
  assert(!branches().includes('side'));
  // the branch moved while the question was open (another program): refused, nothing is deleted
  await stub([true]);
  await page.evaluate(() => { window.__gate = new Promise((res) => { window.__open = res; }); });
  await inBranches('mv');
  await bmenu('mv', 'Delete branch');
  await page.waitForFunction(() => window.__q.length === 1, null, { timeout: 15000 });
  cli('switch', 'mv'); save(demo, 'moved\n', 'Moved on'); cli('switch', 'trunk');
  await page.evaluate(() => window.__open());
  await page.waitForFunction(() => !document.getElementById('error').hidden, null, { timeout: 15000 });
  assert(/changed after you were asked/.test(await page.textContent('#error')), await page.textContent('#error'));
  assert(branches().includes('mv'), 'a moved branch is not deleted');
  // the clinical profile: said in plain words, no question
  await view('home'); await page.fill('#path', demo3); await page.click('#open');
  await page.waitForFunction(() => document.getElementById('bar-branch').textContent === 'main' && /clinical/.test(document.getElementById('bar-repo').textContent), null, { timeout: 20000 });
  await stub([true]);
  await inBranches('side');
  await bmenu('side', 'Delete branch');
  await page.waitForFunction(() => /clinical profile does not allow/.test(document.getElementById('notice').textContent), null, { timeout: 15000 });
  assert.equal((await asked()).length, 0, 'no question that would end in a refusal');
  assert(branches(demo3).includes('side'));

  // ---- text in Hindi and Tamil, and the dialog in the three themes ------------------------------------------------
  await view('home'); await page.fill('#path', demo); await page.click('#open');
  await page.waitForFunction(() => document.getElementById('bar-branch').textContent === 'trunk', null, { timeout: 20000 });
  await version('Second');
  for (const [lang, want] of [['hi', 'इस संस्करण को नाम दें'], ['ta', 'இந்தப் பதிப்புக்குப் பெயரிடு']]) {
    await page.selectOption('#lang', lang);
    await page.waitForSelector('#lang-dlg[open]', { timeout: 3000 }).then(() => page.keyboard.press('Escape')).catch(() => {});
    await page.click('#v-actions'); await page.waitForSelector('#ctx:not([hidden])');
    assert.equal(await page.textContent('#ctx button:nth-of-type(1)'), want);
    await page.click('#ctx button:nth-of-type(1)'); await dlgOpen();
    assert.equal(await page.textContent('#nm-title'), want);
    assert((await page.textContent('#nm-intro')).length > 20);
    await page.keyboard.press('Escape'); await dlgGone();
    await view('branches'); await page.waitForFunction(() => document.querySelectorAll('#branches li button').length > 2);
    assert(!/Actions/.test(await page.textContent('#branches')), 'the buttons are in the language');
    await version('Second');
  }
  await page.selectOption('#lang', 'en');
  const L = (s) => { const m = s.match(/[\d.]+/g).map(Number).slice(0, 3).map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * m[0] + 0.7152 * m[1] + 0.0722 * m[2]; };
  for (const theme of ['light', 'dark', 'oled']) {
    await page.evaluate((t) => applyTheme(t), theme);
    await vmenu('Name this version'); await dlgOpen();
    const c = await page.evaluate(() => { const s = getComputedStyle(document.getElementById('nm-dlg')); const h = getComputedStyle(document.querySelector('#nm-dlg .meta')); return [s.color, s.backgroundColor, h.color]; });
    assert.equal(await page.evaluate(() => getComputedStyle(document.querySelector('#nm-dlg fieldset')).paddingLeft), '12px', 'the kinds sit inside their box');
    if (process.env.NAMES_SHOTS && theme !== 'oled') for (const w of [390, 800]) { await page.setViewportSize({ width: w, height: 900 }); await page.locator('#nm-dlg').screenshot({ path: path.join(process.env.NAMES_SHOTS, `kinds-${theme}-${w}.png`) }); await page.setViewportSize({ width: 1100, height: 900 }); }
    for (const fg of [c[0], c[2]]) { const [a, b] = [L(fg), L(c[1])].sort((x, y) => y - x); assert((a + 0.05) / (b + 0.05) >= 4.5, `${theme} dialog contrast ${fg} on ${c[1]}`); }
    await page.keyboard.press('Escape'); await dlgGone();
  }
  await page.evaluate(() => applyTheme('light'));

  // ---- a slow reply after another project was opened --------------------------------------------------------------
  await stub([true]);
  await inBranches('older');
  await page.evaluate(() => { window.__delay.branch_delete = 2500; });
  await bmenu('older', 'Delete branch');
  await page.waitForFunction(() => window.__inflight === 'branch_delete', null, { timeout: 15000 });
  await view('home'); await page.fill('#path', demo2); await page.click('#open');
  await page.waitForFunction(() => /names-2/.test(document.getElementById('bar-repo').textContent), null, { timeout: 20000 });
  await page.evaluate(() => { window.__delay.branch_delete = 0; });
  await idle();
  const n = await page.textContent('#notice');
  assert(/names/.test(n) && /was deleted/.test(n), `the reply names the folder it belongs to: ${n}`);
  assert(await page.isHidden('#error'));
  assert.equal(await page.evaluate(() => document.getElementById('bar-branch').textContent), current(demo2), 'the open project is not changed');
  assert(!branches().includes('older') && branches(demo).includes('mv'));
  await view('branches'); await page.waitForFunction(() => document.querySelectorAll('#branches li').length === 1, null, { timeout: 15000 });
  console.log('PASS names (AC-2, AC-3)');
} finally {
  await browser?.close().catch(() => {});
  await kill();
  for (const d of [demo, demo2, demo3]) rmSync(d, { recursive: true, force: true });
  rmSync(profile, { recursive: true, force: true });
}
