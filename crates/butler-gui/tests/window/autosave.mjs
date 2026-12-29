// SPEC-004 AC-14 (FR-19): the autosave switch, the engine and the Autosaves list in the release Alfred window.
// Synthetic data under C:\demo only. Starts only Alfred, its WebView2 profile and the `butler watch` it needs, and stops
// them by PID. Port 9225. ALFRED_AUTOSAVE_QUIET_SECS=3 shortens the quiet period for the test.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync, readFileSync, rmSync, mkdtempSync, existsSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { pickBtn, openBtn, entries, close } from './menu.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const tdir = process.env.CARGO_TARGET_DIR || path.resolve(here, '../../../../target');
const butler = process.env.BUTLER_EXE || path.join(tdir, 'release/butler.exe');
// A debug build of Butler with the test hooks: its `switch` can be stopped half-way on purpose.
const hooked = process.env.HOOKS_BUTLER || path.resolve(tdir, '../target-hooks/debug/butler.exe');
const maker = process.env.MAKE_AUTOSAVES || path.join(tdir, 'release/examples/make_autosaves.exe');
const img = process.env.ALFRED_IMG || path.join(tmpdir(), 'alfred-test-shots'); // the guide's pictures: guide-pictures.mjs
mkdirSync(img, { recursive: true });
const base = process.env.ALFRED_AUTOSAVE_DEMO || 'C:\\demo\\autosave';
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-autosave-'));
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const env = { ...process.env, BUTLER_USER_CONFIG: userCfg, ALFRED_AUTOSAVE_QUIET_SECS: '3', ALFRED_AUTOSAVE_POLL_MS: '1000' };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const cli = (cwd, ...a) => {
  try { return execFileSync(butler, a, { cwd, env, stdio: 'pipe' }).toString(); } catch (e) {
    throw new Error(`butler ${a.join(' ')} failed in ${cwd}: exit ${e.status}\n${e.stdout}\n${e.stderr}`);
  }
};
const count = (d) => JSON.parse(cli(d, 'autosaves', '--all', '--json')).autosaves.length;
const results = [];
const step = async (name, f) => { try { await f(); results.push([name, 'PASS']); } catch (e) { results.push([name, 'FAIL ' + String(e.message).split('\n')[0]]); throw e; } };
const mk = (name, files = { 'notes.md': '# Notes\n\nFirst line.\n', 'budget.csv': 'item,cost\npaper,10\n' }) => {
  const d = path.join(base, name);
  rmSync(d, { recursive: true, force: true }); mkdirSync(d, { recursive: true });
  for (const [f, t] of Object.entries(files)) writeFileSync(path.join(d, f), t);
  cli(d, 'init', '.'); cli(d, 'commit', '-m', 'First version');
  return d;
};
rmSync(base, { recursive: true, force: true }); mkdirSync(base, { recursive: true });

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
async function start() {
  app = spawn(exe, [], { stdio: 'ignore', env: { ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9225', WEBVIEW2_USER_DATA_FOLDER: profile } });
  browser = page = null;
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9225'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  await page.setViewportSize({ width: 1100, height: 900 });
  await page.waitForSelector('#v-home:not([hidden])');
}
const restart = async () => { await browser?.close().catch(() => {}); await kill(); await sleep(1500); await start(); };
const nav = (v) => page.click(`#nav button[data-view="${v}"]`);
const openFolder = async (d) => {
  await nav('home'); await page.fill('#path', d); await page.click('#open');
  await page.waitForSelector('#status li, #clean:not([hidden])');
  await sleep(400);
};
const status = () => page.textContent('#as-status');
const waitStatus = (re, timeout = 30000) => page.waitForFunction((s) => new RegExp(s).test(document.querySelector('#as-status').textContent), re.source, { timeout });
const flip = async (on) => { await nav('settings'); if ((await page.isChecked('#as-on')) !== on) await page.click('#as-on'); await page.waitForFunction((v) => document.querySelector('#as-on').checked === v, on); };
const rows = () => page.locator('#autosaves li button');
const shot = (n) => page.screenshot({ path: path.join(img, n + '.png') });
let watcher = null;

try {
  const D = mk('main');
  await start();
  await step('the switch is off by default and says what autosave is', async () => {
    await openFolder(D);
    await nav('settings');
    assert.equal(await page.isChecked('#as-on'), false);
    assert((await page.textContent('#autosave-card')).includes('safety copy'));
    assert.equal((await page.textContent('#autosave-card h3')).trim(), 'Autosave');
    assert.equal((await page.textContent('#autosave-card label')).trim(), 'Autosave while I work');
    assert.equal(await page.evaluate(() => parentFolder('C:\\Work') + '|' + parentFolder('C:\\a\\b') + '|' + parentFolder('D:\\')), 'C:\\|C:\\a|D:\\', 'the default copy folder of a drive root keeps its backslash');
    assert.equal(await page.getAttribute('#as-status', 'aria-live'), 'polite');
    assert(!/commit|HEAD/.test(await page.textContent('#autosave-card')));
  });
  await step('empty state explains autosave to a beginner', async () => {
    await nav('versions');
    const t = await page.textContent('#autosaves-empty');
    assert(t.includes('safety copy') && t.includes('this computer only') && t.includes('not send') || t.includes('not sent'), t);
    assert(t.includes('do not replace saving a version'), t);
  });
  await step('switch on, edit, wait: "Autosaved HH:MM" and a list entry under Today (AC-14)', async () => {
    await flip(true);
    for (let i = 0; i < 40 && !/autosave\s*=\s*true/.test(readFileSync(path.join(D, '.butler', 'config.toml'), 'utf8')); i++) await sleep(150); // the request is answered a moment after the click
    assert.match(readFileSync(path.join(D, '.butler', 'config.toml'), 'utf8'), /autosave\s*=\s*true/);
    await sleep(4000);
    writeFileSync(path.join(D, 'notes.md'), '# Notes\n\nSecond line, edited.\n');
    await page.waitForFunction(() => /Waiting for a pause|Autosaved \d\d:\d\d/.test(document.querySelector('#as-status').textContent), null, { timeout: 15000 });
    await waitStatus(/^Autosaved \d\d:\d\d$/);
    assert.equal(count(D), 1);
    await nav('versions');
    await page.waitForSelector('#autosaves li button');
    assert.equal(await page.locator('#autosaves h4').first().textContent(), 'Today');
    assert((await rows().first().textContent()).includes('1 file changed'), await rows().first().textContent());
    assert((await rows().first().textContent()).includes('main'));
  });
  await step('look at the changes in the themed diff view', async () => {
    await rows().first().click();
    await pickBtn(page, '#as-menu', 'See the changes');
    await page.frameLocator('#as-diff').locator('body').filter({ hasText: 'Second line' }).waitFor();
    const html = await page.evaluate(() => document.getElementById('as-diff').srcdoc);
    assert(!html.includes('Butler diff</h1>') && !/\+\d+ -\d+ ~\d+/.test(html) && html.includes('changed'), 'the preview shows the Butler heading or its marks');
    // the whole screen, in a window as tall as the page, not scrolled
    await page.setViewportSize({ width: 1100, height: 1400 });
    await page.evaluate(() => scrollTo(0, 0)); await sleep(500);
    await page.screenshot({ path: path.join(img, 'autosaves.png') });
    await page.setViewportSize({ width: 1100, height: 900 });
  });
  await step('bring back says first what is replaced; the present state is kept as an autosave', async () => {
    writeFileSync(path.join(D, 'notes.md'), 'unsaved words\n');
    await pickBtn(page, '#as-menu', 'Bring back');
    await page.waitForFunction(() => !document.getElementById('as-panel-counts').hidden);
    const counts = await page.textContent('#as-panel-counts');
    assert(/files replaced 1, files put back 0, files removed 0/.test(counts), counts);
    const t = await page.textContent('#as-panel-text');
    assert(t.includes('replaced') && t.includes('kept first as an autosave'), t);
    assert.equal(readFileSync(path.join(D, 'notes.md'), 'utf8'), 'unsaved words\n', 'nothing happened yet');
    await page.click('#as-go');
    await page.waitForFunction(() => document.querySelector('#as-result').textContent.includes('Brought back'));
    assert.equal(await page.textContent('#notice'), '', 'a second live region spoke');
    await page.waitForFunction(() => document.activeElement.id === 'as-detail-title', null, { timeout: 15000 }).catch(() => {});
    assert.equal(await page.evaluate(() => document.activeElement.id), 'as-detail-title', 'focus after an action');
    assert.equal(await page.getAttribute('#as-list-status', 'aria-live'), null);
    assert.match(readFileSync(path.join(D, 'notes.md'), 'utf8'), /Second line, edited/);
    assert.equal(count(D), 2);
    await page.waitForFunction(() => document.querySelectorAll('#autosaves li button').length === 2);
  });
  await step('save a copy to another folder', async () => {
    await rows().first().click();
    await pickBtn(page, '#as-menu', 'Save a copy');
    const out = path.join(base, 'copies');
    await page.fill('#as-to', out);
    await page.click('#as-go');
    await page.waitForFunction(() => document.querySelector('#as-result').textContent.includes('Saved a copy in'));
    const made = (await page.textContent('#as-result')).match(/in (.*)\.$/)[1];
    assert(existsSync(path.join(made, 'notes.md')), made);
  });
  await step('save as a version asks for the message', async () => {
    await rows().first().click();
    await pickBtn(page, '#as-menu', 'Save as a version');
    assert.equal(await page.inputValue('#as-msg'), 'Saved from an autosave');
    await page.fill('#as-msg', 'Kept from autosave');
    await page.click('#as-go');
    await page.waitForFunction(() => document.querySelector('#as-result').textContent.includes('Saved as a version'));
    assert(cli(D, 'log').includes('Kept from autosave'));
  });
  await step('delete asks in the page, cancel changes nothing, confirm deletes', async () => {
    const n = count(D);
    await rows().first().click();
    await pickBtn(page, '#as-menu', 'Delete');
    assert((await page.textContent('#as-panel-title')).includes('Delete this autosave'));
    await page.click('#as-cancel');
    assert.equal(count(D), n);
    await pickBtn(page, '#as-menu', 'Delete');
    await page.click('#as-go');
    await page.waitForFunction(() => document.querySelector('#as-result').textContent.includes('was deleted'));
    assert.equal(count(D), n - 1);
    await page.waitForFunction((k) => document.querySelectorAll('#autosaves li button').length === k, n - 1);
    await page.waitForFunction(() => !!document.activeElement.closest('#autosaves'), null, { timeout: 15000 }).catch(() => {});
    assert(await page.evaluate(() => !!document.activeElement.closest('#autosaves')), 'focus goes to the list after a delete');
  });
  await step('retention is explained beside the switch', async () => {
    await nav('settings');
    const t = await page.textContent('#as-keep');
    assert(/kept for 30 days/.test(t) && /oldest one is from/.test(t), t);
  });
  await step('the switch stays on after a restart and the engine runs again', async () => {
    await restart();
    await openFolder(D);
    await nav('settings');
    assert.equal(await page.isChecked('#as-on'), true);
    const before = count(D);
    await sleep(4000);
    writeFileSync(path.join(D, 'budget.csv'), 'item,cost\npaper,10\nink,25\n');
    await waitStatus(/^Autosaved \d\d:\d\d$/);
    assert.equal(count(D), before + 1);
    await page.locator('#autosave-card').screenshot({ path: path.join(img, 'autosave-switch.png') });
  });
  await step('a file open in Word is named, and autosave tries again later', async () => {
    writeFileSync(path.join(D, '~$report.docx'), 'x');
    writeFileSync(path.join(D, 'budget.csv'), 'item,cost\npaper,10\nink,25\nstamps,4\n');
    await waitStatus(/open in Word, Excel or PowerPoint/);
    assert((await status()).includes('~$report.docx'));
    const n = count(D);
    rmSync(path.join(D, '~$report.docx'));
    await page.waitForFunction(() => /^Autosaved/.test(document.querySelector('#as-status').textContent), null, { timeout: 30000 });
    await sleep(500);
    assert.equal(count(D), n + 1);
  });
  await step('with `butler watch` running there is no double autosave, and Alfred takes over when it stops', async () => {
    const W = mk('watched');
    await flip(false);
    watcher = spawn(butler, ['watch', '--interval', '3'], { cwd: W, env, stdio: 'ignore' });
    await sleep(2500);
    await openFolder(W);
    await flip(true);
    await waitStatus(/Another program is already autosaving this folder.*butler watch/);
    writeFileSync(path.join(W, 'notes.md'), 'edited while watch runs\n');
    await sleep(9000);
    assert.equal(count(W), 1, 'a double autosave');
    execFileSync('taskkill', ['/PID', String(watcher.pid), '/T', '/F'], { stdio: 'ignore' }); watcher = null;
    await waitStatus(/^(Autosave is on|Autosaved)/, 30000);
    writeFileSync(path.join(W, 'notes.md'), 'edited after watch stopped\n');
    await page.waitForFunction(() => /^Autosaved \d\d:\d\d$/.test(document.querySelector('#as-status').textContent), null, { timeout: 30000 });
    await sleep(500);
    assert.equal(count(W), 2);
  });
  await step('changing the folder while autosave runs stops it and never writes into another folder', async () => {
    const A = mk('folder-a'), B = mk('folder-b');
    await openFolder(A); await flip(true);
    await sleep(1500);
    writeFileSync(path.join(A, 'notes.md'), 'edit in A\n');
    await openFolder(B); // A's engine stops here
    writeFileSync(path.join(A, 'notes.md'), 'edit in A, later\n');
    writeFileSync(path.join(B, 'notes.md'), 'edit in B\n');
    await sleep(12000);
    assert.equal(count(B), 0, 'B has its switch off but was written to');
    assert(count(A) <= 1, `A was written to after it was closed: ${count(A)}`);
    const a1 = count(A);
    await sleep(6000);
    assert.equal(count(A), a1);
  });
  await step('a stopped switch: banner, plain refusals, autosave waits, the button puts the folder back byte for byte', async () => {
    const S = mk('stopped', { 'a.txt': 'on main\n', 'keep.txt': 'same\n' });
    cli(S, 'branch', 'create', 'b'); cli(S, 'switch', 'b');
    writeFileSync(path.join(S, 'a.txt'), 'on b\n'); writeFileSync(path.join(S, 'new-on-b.txt'), 'only b\n'); cli(S, 'commit', '-m', 'On b');
    cli(S, 'switch', 'main');
    const snap = () => JSON.stringify(['a.txt', 'keep.txt'].map((f) => readFileSync(path.join(S, f), 'utf8')).concat(existsSync(path.join(S, 'new-on-b.txt'))));
    const before = snap();
    await openFolder(S); await flip(true); await waitStatus(/^Autosave is on|^Autosaved/);
    // a real `butler switch b` that stops half-way and cannot roll back
    let failed = false;
    try { execFileSync(hooked, ['switch', 'b'], { cwd: S, env: { ...env, BUTLER_FAULT_AT: 'tree_before_remove,tree_rollback' }, stdio: 'pipe' }); } catch { failed = true; }
    assert(failed && existsSync(path.join(S, '.butler', 'tmp', 'apply.journal')), 'the stopped switch left no journal');
    writeFileSync(path.join(S, 'mine.txt'), 'my own unsaved work\n');
    await page.waitForSelector('#recover-banner:not([hidden])', { timeout: 20000 });
    const b = await page.textContent('#recover-banner');
    assert(b.includes('was stopped part-way') && b.includes('Your saved versions are safe') && b.includes('only the files that the stopped step touched') && b.includes('Other unsaved work stays'), b);
    assert(!b.includes('butler recover'));
    for (const v of ['changes', 'versions', 'branches', 'settings', 'about']) { await nav(v); assert(await page.isVisible('#recover-banner'), `no banner on ${v}`); }
    // another action that changes things gives a plain text pointing to the button
    await nav('changes'); await page.click('#save'); await page.fill('#msg', 'x'); await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => document.getElementById('error').textContent.includes('Put the folder back'));
    assert(!(await page.textContent('#error')).includes('butler recover'));
    // autosave says it waits, and does not stop
    await waitStatus(/Autosave waits until the folder is put back/, 40000);
    await page.click('#recover-go');
    await page.waitForFunction(() => document.getElementById('recover-banner').hidden);
    assert((await page.textContent('#notice')).includes('Done. Files put back'), await page.textContent('#notice'));
    assert.equal(snap(), before, 'the folder is not as it was before the switch');
    assert.equal(readFileSync(path.join(S, 'mine.txt'), 'utf8'), 'my own unsaved work\n', 'other unsaved work was touched');
    assert(cli(S, 'branch').includes('* main'));
    await waitStatus(/^Autosaved \d\d:\d\d$/, 60000); // it goes on by itself
    assert(!(await page.isVisible('#recover-banner')));
  });
  // A record as the core writes it, or any other text; `kept` is the keep folder that the record names.
  const record = (S, text) => { const tmp = path.join(S, '.butler', 'tmp'); mkdirSync(path.join(tmp, 'keep-1-1'), { recursive: true }); writeFileSync(path.join(tmp, 'apply.journal'), text); };
  const asideFolders = (S) => readdirSync(path.dirname(S)).filter((n) => n.startsWith(`${path.basename(S)} - kept originals`)).map((n) => path.join(path.dirname(S), n));
  await step('a real kill after some files were written: the button puts back more than nothing', async () => {
    const S = mk('killed', { 'a.txt': 'on main\n', 'c.txt': 'c main\n', 'keep.txt': 'same\n' });
    cli(S, 'branch', 'create', 'b'); cli(S, 'switch', 'b');
    writeFileSync(path.join(S, 'a.txt'), 'on b\n'); writeFileSync(path.join(S, 'c.txt'), 'c on b\n'); writeFileSync(path.join(S, 'new-on-b.txt'), 'only b\n'); cli(S, 'commit', '-m', 'On b');
    cli(S, 'switch', 'main');
    const snap = () => JSON.stringify(['a.txt', 'c.txt', 'keep.txt'].map((f) => readFileSync(path.join(S, f), 'utf8')).concat(existsSync(path.join(S, 'new-on-b.txt'))));
    const before = snap();
    await openFolder(S);
    let code = null;
    try { execFileSync(hooked, ['switch', 'b'], { cwd: S, env: { ...env, BUTLER_CRASH_AT: 'apply_step_3' }, stdio: 'pipe' }); } catch (e) { code = e.status; }
    assert.equal(code, 86, 'the switch was not killed by the crash hook');
    assert.notEqual(snap(), before, 'the kill came before any file was written');
    await page.waitForSelector('#recover-banner:not([hidden])', { timeout: 20000 });
    assert((await page.textContent('#recover-text')).includes("The switch to 'b' was stopped part-way"), await page.textContent('#recover-text'));
    await page.click('#recover-go');
    await page.waitForFunction(() => document.getElementById('recover-banner').hidden);
    const n = (await page.textContent('#notice')).match(/Files put back: (\d+)/);
    assert(n && Number(n[1]) > 0, await page.textContent('#notice'));
    assert.equal(snap(), before, 'not byte for byte as before');
  });
  await step('a damaged record: plain words, the explained way out, a confirmation, nothing deleted', async () => {
    const S = mk('damaged');
    record(S, '{"what":"cut');
    writeFileSync(path.join(S, 'notes.md'), 'unsaved work\n');
    await openFolder(S);
    await page.waitForSelector('#recover-banner:not([hidden])', { timeout: 20000 });
    const b = await page.textContent('#recover-banner');
    assert(b.includes('is damaged') && b.includes('no file of your project was touched') && !b.includes('butler recover'), b);
    assert(await page.isHidden('#recover-go') && await page.isVisible('#recover-aside'));
    assert.equal(await page.textContent('#recover-aside'), 'Set the kept copies aside');
    await page.click('#recover-aside');
    assert(await page.isVisible('#recover-confirm'));
    const c = await page.textContent('#recover-confirm');
    assert(c.includes('next to your project') && c.includes('kept originals') && c.includes('No file of your project changes') && c.includes('half switched') && c.includes('Go back to this version (replace)'), c);
    assert.equal(await page.evaluate(() => document.activeElement.id), 'recover-confirm-title');
    await page.click('#recover-aside-cancel');
    assert(await page.isHidden('#recover-confirm') && existsSync(path.join(S, '.butler', 'tmp', 'apply.journal')), 'cancel changed something');
    // an action that needs the folder says what to press
    await nav('changes'); await page.click('#save'); await page.fill('#msg', 'x'); await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => document.getElementById('error').textContent.includes('Set the kept copies aside'));
    await page.click('#recover-aside'); await page.click('#recover-aside-go');
    await page.waitForFunction(() => document.getElementById('recover-banner').hidden);
    assert((await page.textContent('#notice')).includes('Done. The kept copies are now in the folder'), await page.textContent('#notice'));
    const moved = asideFolders(S);
    assert(moved.length === 1 && existsSync(path.join(moved[0], 'apply.journal')) && existsSync(path.join(moved[0], 'keep-1-1')), 'the record was not moved aside');
    assert.equal(readFileSync(path.join(S, 'notes.md'), 'utf8'), 'unsaved work\n', 'a project file changed');
    for (const m of moved) rmSync(m, { recursive: true, force: true });
  });
  await step('a record in use by another program says try again; the banner of another folder goes at once', async () => {
    const S = mk('locked');
    mkdirSync(path.join(S, '.butler', 'tmp', 'apply.journal'), { recursive: true }); // cannot be read as a file
    await openFolder(S);
    await page.waitForSelector('#recover-banner:not([hidden])', { timeout: 20000 });
    assert((await page.textContent('#recover-text')).includes('Try again in a moment'), await page.textContent('#recover-text'));
    assert(await page.isHidden('#recover-go') && await page.isHidden('#recover-aside'));
    const other = mk('locked-other');
    await openFolder(other);
    assert(await page.isHidden('#recover-banner'), 'the banner of the folder before is still shown');
    rmSync(path.join(S, '.butler', 'tmp', 'apply.journal'), { recursive: true, force: true });
  });
  await step('entries that cannot be put back are listed and the way out stays open', async () => {
    const S = mk('unsafe');
    record(S, '{"what":"The switch to \'b\'","kind":"switch","name":"b","keep":"keep-1-1","id":"x","ops":1}\n{"op":"replaced","path":"../evil.txt","i":0}\n{"end":true}\n');
    await openFolder(S);
    await page.waitForSelector('#recover-banner:not([hidden])', { timeout: 20000 });
    await page.click('#recover-go');
    await page.waitForFunction(() => !document.getElementById('recover-left').hidden);
    assert((await page.textContent('#recover-left')).includes('../evil.txt'), await page.textContent('#recover-left'));
    assert(await page.isVisible('#recover-aside'));
    await page.click('#recover-aside'); await page.click('#recover-aside-go');
    await page.waitForFunction(() => document.getElementById('recover-banner').hidden);
    for (const m of asideFolders(S)) rmSync(m, { recursive: true, force: true });
  });
  await step('a command that is only working shows no banner', async () => {
    const W = mk('working');
    await openFolder(W);
    const r = await page.evaluate(async (d) => { const t = window.__TAURI__.core; return (await t.invoke('call', { cmd: 'unfinished', args: { repo: d } })).state; }, W);
    assert.equal(r, null);
  });
  await step('the clinical profile set while autosave runs: the switch shows off with the reason', async () => {
    const K = mk('clinical-live');
    await openFolder(K); await flip(true); await waitStatus(/^Autosave is on|^Autosaved/);
    cli(K, 'config', 'set', 'profile.name', 'clinical');
    writeFileSync(path.join(K, 'notes.md'), 'edited under clinical\n');
    await page.waitForFunction(() => document.getElementById('as-on').disabled && !document.getElementById('as-on').checked, null, { timeout: 60000 });
    assert((await page.textContent('#autosave-card')).includes('clinical profile'));
    assert.equal(count(K), 0);
  });
  await step('200 autosaves: pages of 50 with Show more', async () => {
    const F = mk('many');
    execFileSync(maker, [F, '200'], { env });
    await openFolder(F);
    await nav('versions');
    await page.waitForFunction(() => document.querySelectorAll('#autosaves li button').length === 50);
    assert((await page.textContent('#as-shown')).includes('50 of 200'));
    for (const n of [100, 150, 200]) { await page.click('#as-more'); await page.waitForFunction((k) => document.querySelectorAll('#autosaves li button').length === k, n); }
    assert(await page.isHidden('#as-more-row'));
    await rows().nth(120).click(); // a late page works as well
    assert((await page.textContent('#as-detail-title')).includes('main'));
  });
  await step('clinical profile: switch off with the reason; older autosaves are listed and can be deleted', async () => {
    const C = mk('clinical');
    execFileSync(maker, [C, '3'], { env });
    cli(C, 'config', 'set', 'profile.name', 'clinical');
    await openFolder(C);
    await nav('settings');
    assert(await page.isDisabled('#as-on'));
    assert((await page.textContent('#autosave-card')).includes('clinical profile') && (await page.textContent('#autosave-card')).includes('stays on this disk'));
    await nav('versions');
    await page.waitForFunction(() => document.querySelectorAll('#autosaves li button').length === 3);
    await rows().first().click();
    await openBtn(page, '#as-menu');
    const ents = await entries(page), by = (t) => ents.find((e) => e.text.includes(t));
    assert(by('Bring back').off && by('See the changes').off && by('Save a copy').off && !by('Delete').off, JSON.stringify(ents));
    await close(page);
    await pickBtn(page, '#as-menu', 'Delete'); await page.click('#as-go');
    await page.waitForFunction(() => document.querySelector('#as-result').textContent.includes('was deleted'));
    assert((await page.textContent('#as-result')).includes('data stays on disk'));
    await page.waitForFunction(() => document.querySelectorAll('#autosaves li button').length === 2);
  });
  console.log(results.map((r) => r.join('  ')).join('\n'));
} catch (e) {
  console.log(results.map((r) => r.join('  ')).join('\n'));
  console.error(e);
  process.exitCode = 1;
} finally {
  if (watcher) try { execFileSync('taskkill', ['/PID', String(watcher.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* gone */ }
  await browser?.close().catch(() => {});
  await kill();
  rmSync(base, { recursive: true, force: true });
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
