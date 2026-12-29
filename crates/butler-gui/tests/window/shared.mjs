// SPEC-011 AC-4: shared folders. Two projects and one shared folder: add (refusals), send, copy, change on both sides,
// get, merge with a conflict; two folders (the person chooses); a folder that is gone; a folder that is no shared folder;
// a harmful folder; remove; a second press; closing the window during a send.
// Drives Alfred over CDP with a throw-away profile. Needs the DEBUG Alfred (ALFRED_DEBUG_EXE: it has BUTLER_ALFRED_TEST_SLOW_WRITE_MS)
// and butler.exe (BUTLER_EXE). HOOKS_BUTLER (a Butler built with the test hooks) makes the harmful folder; without it that step is skipped.
// Synthetic data only. Port 9233.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync, existsSync, renameSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { pick } from './menu.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_DEBUG_EXE || path.resolve(here, '../../src-tauri/target/debug/butler-desktop.exe');
const butler = process.env.BUTLER_EXE || path.resolve(here, '../../../../target/release/butler.exe');
const hooks = process.env.HOOKS_BUTLER;
const root = process.env.ALFRED_SHARED_DEMO || 'C:\\demo\\shared';
const [A, B, S, S2, OTHER, H, HC, BAD, NEWC] = ['a', 'b', 'drive', 'drive2', 'other', 'harmful', 'harmful-copy', 'plain', 'new-copy'].map((n) => path.join(root, n));
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-shared-'));
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const env = { ...process.env, BUTLER_USER_CONFIG: userCfg };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const cliIn = (cwd, ...a) => execFileSync(butler, a, { cwd, env, stdio: 'pipe' }).toString();
const put = (d, f, t) => { mkdirSync(path.dirname(path.join(d, f)), { recursive: true }); writeFileSync(path.join(d, f), t); };
const read = (d, f) => readFileSync(path.join(d, f), 'utf8').replace(/\r\n/g, '\n');
const save = (d, msg) => cliIn(d, 'commit', '-m', msg);

rmSync(root, { recursive: true, force: true });
for (const d of [A, S, OTHER, BAD]) mkdirSync(d, { recursive: true });
cliIn(A, 'init', '.'); put(A, 'a.txt', 'one\n'); save(A, 'First');
cliIn(OTHER, 'init', '.'); put(OTHER, 'x.txt', 'x\n'); save(OTHER, 'Other project');
put(BAD, 'note.txt', 'not a shared folder\n');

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
const alive = () => { try { process.kill(app.pid, 0); return true; } catch { return false; } };
const start = async (extra = {}) => {
  page = null;
  app = spawn(exe, [], { stdio: 'ignore', env: { ...env, ...extra, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9233', WEBVIEW2_USER_DATA_FOLDER: profile } });
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9233'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  await page.setViewportSize({ width: 1100, height: 900 });
  await page.waitForSelector('#v-home:not([hidden])');
  // the folder dialog and the question are stubs: `__pick` is the folder the dialog gives, `__q` the questions asked
  await page.evaluate(() => {
    window.__pick = null; window.__q = []; window.__ans = [];
    window.__TAURI__.dialog.open = async () => window.__pick;
    window.confirm = async (t) => { window.__q.push(t); await new Promise((r) => setTimeout(r, 150)); return window.__ans.length ? window.__ans.shift() : true; };
  });
};
const view = (v) => page.click(`#nav button[data-view="${v}"]`);
const openProject = async (d) => {
  await page.evaluate(() => { document.querySelector('#nav button[data-view="home"]').click(); });
  await page.waitForSelector('#v-home:not([hidden])');
  await page.fill('#path', d); await page.click('#open');
  await page.waitForFunction((p) => document.getElementById('bar-repo').textContent === p, d, { timeout: 20000 });
  await page.waitForFunction(() => document.getElementById('bar-branch').textContent !== '', null, { timeout: 20000 });
  // `open` ends by showing Changes; a click on another page before that would be undone
  await page.waitForFunction(() => document.querySelector('#nav button[aria-current=page]')?.dataset.view === 'changes', null, { timeout: 20000 });
};
const notice = () => page.textContent('#notice');
const noticeIs = (re) => page.waitForFunction((s) => new RegExp(s).test(document.getElementById('notice').textContent), re.source, { timeout: 30000 });
const errorIs = (re) => page.waitForFunction((s) => !document.getElementById('error').hidden && new RegExp(s).test(document.getElementById('error').textContent), re.source, { timeout: 30000 });
const idle = () => page.waitForFunction(() => !document.querySelector('button.busy'), null, { timeout: 30000 });
const listed = () => page.locator('#sync-list li > span:first-child').allTextContents();
const addFolder = async (p) => {
  await view('sync'); await page.evaluate((x) => { window.__pick = x; }, p);
  await page.click('#sync-add');
};
const sendGet = async (id) => { await view('changes'); await page.click(`#${id}`); };

try {
  await start();
  await openProject(A);

  // ---- no folder yet: Send and Get are off and the hint says where to add one ----------------------------------------
  await view('changes');
  for (const id of ['push', 'pull']) { assert(await page.isDisabled(`#${id}`), `${id} on without a folder`); }
  assert(/Add a shared folder first/.test(await page.textContent('#push-tip')));
  assert(!/later version/.test(await page.evaluate(() => document.body.textContent)), 'the old hint is gone');
  await view('sync');
  assert(await page.isVisible('#sync-empty'));

  // ---- add: the project itself, a folder inside it and a project of somebody are refused, with the reason -----------
  mkdirSync(path.join(A, 'inner'), { recursive: true });
  for (const [p, re] of [[A, /project itself or lies inside it/], [path.join(A, 'inner'), /project itself or lies inside it/], [OTHER, /Butler project/]]) {
    await addFolder(p);
    await errorIs(re); await idle();
    assert.equal((await listed()).length, 0, `${p} was added`);
  }
  await addFolder(S);
  await noticeIs(/Added/);
  await page.waitForFunction(() => document.querySelectorAll('#sync-list li').length === 1, null, { timeout: 10000 });
  assert((await listed())[0].toLowerCase() === S.toLowerCase());
  await addFolder(S); await errorIs(/already in the list/);
  for (const id of ['push', 'pull']) { await view('changes'); assert(!(await page.isDisabled(`#${id}`)), `${id} off with a folder`); }
  assert(/Send puts your saved versions/.test(await page.textContent('#push-tip')));

  // ---- send ---------------------------------------------------------------------------------------------------------
  await page.click('#push'); await noticeIs(/Sent 1 new version to/);
  assert(existsSync(path.join(S, 'FORMAT')) && readdirSync(path.join(S, 'packs')).length > 0, 'the folder holds the versions');
  await idle();
  await page.click('#push'); await noticeIs(/Nothing new to send/);
  await idle();

  // ---- copy to this computer: refusals first (no half project), then the copy ----------------------------------------
  await openProject(OTHER);
  await page.evaluate(() => { document.querySelector('#nav button[data-view="home"]').click(); });
  await page.waitForSelector('#v-home:not([hidden])');
  const copy = async (from, to) => { await page.fill('#copy-from', from); await page.fill('#copy-to', to); await page.click('#copy-go'); };
  await copy('', ''); await page.waitForFunction(() => !document.getElementById('copy-error').hidden, null, { timeout: 10000 });
  assert(/Choose the shared folder/.test(await page.textContent('#copy-error')));
  await copy(BAD, B); await page.waitForFunction(() => /not a shared folder/.test(document.getElementById('copy-error').textContent), null, { timeout: 20000 });
  assert(!existsSync(B), 'a copy from a folder that is no shared folder made a folder');
  mkdirSync(B, { recursive: true }); put(B, 'mine.txt', 'x');
  await copy(S, B); await page.waitForFunction(() => /not empty/.test(document.getElementById('copy-error').textContent), null, { timeout: 20000 });
  assert(!existsSync(path.join(B, '.butler')) && readdirSync(B).join() === 'mine.txt', 'the full folder was touched');
  rmSync(B, { recursive: true, force: true });
  await copy(S, path.join(S, 'inside')); await page.waitForFunction(() => /one inside the other/.test(document.getElementById('copy-error').textContent), null, { timeout: 20000 });
  await copy(S, B);
  await page.waitForFunction((p) => document.getElementById('bar-repo').textContent === p, B, { timeout: 30000 });
  assert.equal(read(B, 'a.txt'), 'one\n');
  assert(/First/.test(cliIn(B, 'log')));
  // the copy already knows the shared folder: Send and Get are on
  await view('changes'); await page.waitForFunction(() => !document.getElementById('push').disabled, null, { timeout: 10000 });

  // ---- change on both sides ------------------------------------------------------------------------------------------
  put(B, 'a.txt', 'one\nfrom B\n'); save(B, 'B edit'); cliIn(B, 'tag', 't1');
  await page.click('#push'); await noticeIs(/Sent 1 new version/); await idle();
  put(A, 'a.txt', 'one\nfrom A\n'); put(A, 'only-a.txt', 'a\n'); save(A, 'A edit'); cliIn(A, 'tag', 't1');
  cliIn(A, 'push');
  // B: unsaved changes are in the way (nothing changes)
  put(B, 'b2.txt', 'wip\n');
  await page.click('#pull'); await errorIs(/unsaved changes are in the way/); await idle();
  assert.equal(read(B, 'b2.txt'), 'wip\n');
  fs_rm(path.join(B, 'b2.txt'));
  // B Sends while A's newer version is there: it says so
  await page.click('#push'); await noticeIs(/other side has newer versions/); await idle();
  // Get: both changed a.txt -> the merge screen
  await page.click('#pull');
  await page.waitForSelector('#v-merge:not([hidden]), section[data-view="merge"]:not([hidden])', { timeout: 30000 });
  await noticeIs(/changed on both sides/);
  // the warning of the engine (the name t1 differs between the devices) stands below the result line
  await page.waitForFunction(() => /t1 differs between devices/.test(document.getElementById('sync-notes').textContent), null, { timeout: 10000 });
  assert.equal(await page.getAttribute('#sync-notes', 'aria-live'), 'polite');
  await page.waitForFunction(() => /a\.txt/.test(document.getElementById('merge-conflicts').textContent), null, { timeout: 15000 });
  await page.click('#merge-conflicts li button');
  await page.waitForSelector('#merge-actions:not([hidden])');
  await page.click('#merge-actions'); await page.waitForSelector('#ctx:not([hidden])');
  await page.click('#ctx button:has-text("Keep mine")'); await page.waitForFunction(() => !document.getElementById('merge-finish').disabled, null, { timeout: 15000 });
  await page.click('#merge-finish');
  await page.waitForFunction(() => document.querySelector('#nav button[aria-current=page]')?.dataset.view === 'branches', null, { timeout: 30000 });
  assert.equal(read(B, 'a.txt'), 'one\nfrom B\n');
  assert.equal(read(B, 'only-a.txt'), 'a\n', 'the file of A arrived');
  assert(/A edit/.test(cliIn(B, 'log')) && /B edit/.test(cliIn(B, 'log')));
  await page.click('#nav button[data-view="changes"]'); await page.click('#push'); await noticeIs(/Sent/); await idle();
  // A gets the merge (no clash now); the lists, the open file view and the branch are new
  await openProject(A);
  await view('versions');
  const before = await page.locator('#timeline li').count();
  await sendGet('pull'); await noticeIs(/Got new versions from/); await idle();
  await view('versions');
  await page.waitForFunction((n) => document.querySelectorAll('#timeline li').length > n, before, { timeout: 15000 });
  assert.equal(read(A, 'a.txt'), 'one\nfrom B\n');
  await sendGet('pull'); await noticeIs(/Nothing new in/); await idle();

  // ---- a folder that is gone: plain words, nothing is made again -------------------------------------------------------
  renameSync(S, `${S}-away`);
  await sendGet('push'); await errorIs(/not there.*connect the drive/); await idle();
  await sendGet('pull'); await errorIs(/not there.*connect the drive/); await idle();
  assert(!existsSync(S), 'Send made the folder again');
  await view('sync'); await page.waitForFunction(() => /not found/.test(document.getElementById('sync-list').textContent), null, { timeout: 10000 });
  renameSync(`${S}-away`, S);

  // ---- a folder that is no shared folder ------------------------------------------------------------------------------
  await addFolder(BAD); await noticeIs(/Added/);
  await page.waitForFunction(() => document.querySelectorAll('#sync-list li').length === 2, null, { timeout: 10000 });

  // ---- two folders: the person chooses --------------------------------------------------------------------------------
  await view('changes'); await page.click('#push');
  await page.waitForSelector('#sync-dlg[open]');
  assert.equal(await page.locator('#sync-dlg-list button').count(), 2);
  await page.locator('#sync-dlg-list button', { hasText: 'plain' }).click();
  await errorIs(/not a shared folder/); await idle();
  assert.equal(readdirSync(BAD).join(), 'note.txt', 'Send wrote into a folder with other files');
  // Cancel does nothing
  await page.click('#pull'); await page.waitForSelector('#sync-dlg[open]'); await page.click('#sync-dlg button[value=cancel]');
  assert(!(await page.evaluate(() => document.getElementById('sync-dlg').open)));

  // ---- remove forgets the folder only ---------------------------------------------------------------------------------
  await view('sync');
  await page.evaluate(() => { window.__ans = [false]; });
  await pick(page, '#sync-list li:has-text("plain")', 'Remove this folder');
  await sleep(500);
  assert.equal(await page.locator('#sync-list li').count(), 2, 'removed although the answer was no');
  await pick(page, '#sync-list li:has-text("plain")', 'Remove this folder');
  await page.waitForFunction(() => document.querySelectorAll('#sync-list li').length === 1, null, { timeout: 10000 });
  const q = await page.evaluate(() => window.__q);
  assert(q.some((t) => /stay where they are/.test(t)), `the question: ${q}`);
  assert(existsSync(BAD) && readdirSync(BAD).join() === 'note.txt', 'the folder or its files are gone');
  assert(/still there/.test(await notice()));

  // ---- a harmful folder: nothing of it is written ---------------------------------------------------------------------
  if (hooks) {
    mkdirSync(H, { recursive: true }); mkdirSync(path.join(root, 'harm-shared'), { recursive: true });
    const hb = (cwd, ...a) => execFileSync(hooks, a, { cwd, env: { ...env, BUTLER_SAVE_VCS: '1' }, stdio: 'pipe' }).toString();
    hb(H, 'init', '.'); put(H, 'ok.txt', 'fine\n'); put(H, '.git/hooks/post-checkout', '#!/bin/sh\necho owned\n'); hb(H, 'commit', '-m', 'attack');
    hb(H, 'remote', 'add', 'origin', path.join(root, 'harm-shared')); hb(H, 'push');
    await openProject(OTHER);
    await page.evaluate(() => { document.querySelector('#nav button[data-view="home"]').click(); });
    await copy(path.join(root, 'harm-shared'), HC);
    await page.waitForFunction((p) => document.getElementById('bar-repo').textContent === p, HC, { timeout: 30000 });
    assert.equal(read(HC, 'ok.txt'), 'fine\n');
    assert(!existsSync(path.join(HC, '.git')), 'a hook was written by the copy');
  } else console.log('SKIPPED harmful folder: HOOKS_BUTLER is not set');

  // ---- slow work: the window stays usable, a second press does nothing, closing waits ---------------------------------------
  await browser.close().catch(() => {}); await kill();
  await start({ BUTLER_ALFRED_TEST_SLOW_WRITE_MS: '6000' });
  await openProject(A);
  put(A, 'slow.txt', 'slow\n'); save(A, 'Slow one');
  await view('changes');
  await page.click('#push');
  await page.waitForFunction(() => document.getElementById('push').classList.contains('busy'), null, { timeout: 5000 });
  assert(/Sending to/.test(await notice()), 'the window does not say that it works');
  await page.evaluate(() => document.getElementById('push').click()); // a second press joins the first
  await view('versions'); await view('branches'); await view('changes'); // the window answers meanwhile
  assert.equal(await page.evaluate(() => document.querySelectorAll('button.busy').length) >= 1, true);
  await noticeIs(/Sent 1 new version/); await idle();
  assert.equal(((await page.textContent('#notice')).match(/Sent/g) || []).length, 1);
  // closing the window in the middle of a Send waits for it
  put(A, 'slow2.txt', 'slow\n'); save(A, 'Slow two');
  await page.click('#push');
  await page.waitForFunction(() => document.getElementById('push').classList.contains('busy'), null, { timeout: 5000 });
  execFileSync('powershell', ['-NoProfile', '-Command', `(Get-Process -Id ${app.pid}).CloseMainWindow() | Out-Null`]);
  await sleep(1500);
  assert.equal(alive(), true, 'the window closed in the middle of Send');
  for (let i = 0; i < 60 && alive(); i++) await sleep(500);
  assert.equal(alive(), false, 'the window did not close after Send');
  cliIn(B, 'pull');
  assert(/Slow two/.test(cliIn(B, 'log')), 'the version of the Send is not in the shared folder');
  console.log('PASS shared (AC-4)');
} finally {
  await browser?.close().catch(() => {});
  await kill();
  rmSync(root, { recursive: true, force: true });
  rmSync(`${S}-away`, { recursive: true, force: true });
  rmSync(profile, { recursive: true, force: true });
}
function fs_rm(p) { rmSync(p, { force: true }); }
