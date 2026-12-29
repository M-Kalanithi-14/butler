// Writes started in folder A and finished after folder B was opened (SPEC-004 review): A changes as asked, B stays untouched,
// and B's screen shows B only. Also: the buttons recover after an error. The answers are delayed by wrapping invoke.
// Synthetic folders under C:\demo only; the processes of this run's own WebView2 profile are stopped by PID.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync, readFileSync, rmSync, mkdtempSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { pick, pickBtn, openBtn, entries, close } from './menu.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const butler = process.env.BUTLER_EXE || path.resolve(here, '../../../../target/release/butler.exe');
const base = process.env.ALFRED_WRITES_DEMO || 'C:\\demo\\writes';
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-writes-'));
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const env = { ...process.env, BUTLER_USER_CONFIG: userCfg };
// Any failing CLI call fails the test, with the command, its exit code and both output streams.
const cli = (cwd, ...a) => {
  try { return execFileSync(butler, a, { cwd, env, stdio: 'pipe' }).toString(); } catch (e) {
    throw new Error(`butler ${a.join(' ')} failed in ${cwd}: exit ${e.status}\nstdout: ${e.stdout}\nstderr: ${e.stderr}`);
  }
};
const results = [];
const step = async (name, f) => { try { await f(); results.push([name, 'PASS']); } catch (e) { results.push([name, 'FAIL ' + String(e.message).split('\n')[0]]); throw e; } };
rmSync(base + '-A', { recursive: true, force: true }); rmSync(base + '-B', { recursive: true, force: true });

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
  app = spawn(exe, [], { stdio: 'ignore', env: { ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9224', WEBVIEW2_USER_DATA_FOLDER: profile } });
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9224'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  await page.setViewportSize({ width: 1100, height: 720 });
  await page.waitForSelector('#v-home:not([hidden])');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  await page.evaluate(() => {
    const old = window.__TAURI__, inv = old.core.invoke.bind(old.core);
    window.__slow = { hits: 0, delay: null, fail: null };
    window.__TAURI__ = { ...old, core: { ...old.core, invoke: async (c, a) => {
      if (c === 'call' && window.__slow.fail && window.__slow.fail(a)) { window.__slow.hits++; throw 'injected failure'; }
      const r = inv(c, a); r.catch(() => {}); // a late rejection is handled by the caller, not reported twice
      const ms = c === 'call' && window.__slow.delay ? window.__slow.delay(a) : 0;
      if (ms) { window.__slow.hits++; await new Promise((x) => setTimeout(x, ms)); }
      return r;
    } } };
    window.confirm = async () => { await new Promise((r) => setTimeout(r, 0)); return true; }; // asynchronous, but answered at once: the write must start before B is opened
  });
}
// The one CLI call whose failure is expected: a merge that stops on a conflict exits with 2 and says so. Anything else fails.
const conflictingMerge = (cwd, branch) => {
  try { execFileSync(butler, ['merge', branch], { cwd, env, stdio: 'pipe' }); } catch (e) {
    if (e.status === 2 && String(e.stderr).includes('Merge stopped')) return;
    throw new Error(`butler merge ${branch} failed in ${cwd}: exit ${e.status}\nstdout: ${e.stdout}\nstderr: ${e.stderr}`);
  }
  throw new Error(`butler merge ${branch} in ${cwd} should have stopped on a conflict`);
};
// `config get` of a key that was never set fails with exit 1 and says so; that is the answer being asked for.
const isUnset = (cwd, key) => {
  try { execFileSync(butler, ['config', 'get', key], { cwd, env, stdio: 'pipe' }); return false; } catch (e) {
    if (e.status === 1 && String(e.stderr).includes('is not set')) return true;
    throw new Error(`butler config get ${key} failed in ${cwd}: exit ${e.status}\nstdout: ${e.stdout}\nstderr: ${e.stderr}`);
  }
};
const nav = (v) => page.click(`#nav button[data-view="${v}"]`);
const openFolder = async (dir) => {
  await nav('home');
  await page.fill('#path', dir);
  await page.click('#open');
  await page.waitForFunction((d) => state.repo === d && document.querySelector('#bar-repo').textContent === d, dir, { timeout: 15000 });
  await page.waitForSelector('#status li, #clean:not([hidden])');
  await sleep(300);
};
const mk = (dir, files, msg) => {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  cli(dir, 'init', '.');
  for (const [f, t] of Object.entries(files)) writeFileSync(path.join(dir, f), t);
  cli(dir, 'commit', '-m', msg);
};
const A = base + '-A', B = base + '-B';
const rd = (d, f) => readFileSync(path.join(d, f), 'utf8');
const conflict = (dir) => { // main and side both change a.txt; the merge stops on it
  cli(dir, 'branch', 'create', 'side'); cli(dir, 'switch', 'side');
  writeFileSync(path.join(dir, 'a.txt'), 'side\n'); cli(dir, 'commit', '-m', 'Side edit');
  cli(dir, 'switch', 'main');
  writeFileSync(path.join(dir, 'a.txt'), 'main\n'); cli(dir, 'commit', '-m', 'Main edit');
  conflictingMerge(dir, 'side');
};
const selectVersion = async (text) => { await nav('versions'); await page.click(`#timeline li button:has-text("${text}")`); await page.waitForSelector('#version-actions:not([hidden])'); await page.waitForFunction(() => !document.querySelector('#v-amend-save').disabled); }; // the list opens when the answers are here
const selectFile = async (text, file) => { await selectVersion(text); await page.click(`#files li button:has-text("${file}")`); await page.waitForFunction(() => !document.querySelector('#f-actions').disabled); };

// One scenario: the write is sent from A, B is opened while its answer is still on the way.
async function elsewhere(name, { cmd, prepare = () => {}, begin, verify }) {
  if (process.env.ONLY && !name.includes(process.env.ONLY)) return;
  await step(`write elsewhere: ${name}`, async () => {
    mk(A, { 'a.txt': 'one\n' }, 'A base');
    mk(B, { 'b.txt': 'bee\n' }, 'B base');
    prepare();
    // Both ordinary saves and finishing a merge must keep A's warnings after switching to B.
    if (cmd === 'commit') {
      const config = path.join(A, '.butler', 'config.toml');
      writeFileSync(config, `${readFileSync(config, 'utf8')}\n[adapters]\npdftotext = 'ignored'\n`);
    }
    const bLog = cli(B, 'log'), bStatus = cli(B, 'status');
    await openFolder(A);
    if (cmd === 'commit') {
      await page.waitForSelector('#status-warn:visible');
      assert.match(await page.textContent('#status-warn'), /--global adapters\.pdftotext/);
    }
    await page.evaluate(([d, c]) => { window.__slow.hits = 0; window.__slow.delay = (a) => (a.cmd === c && a.args.repo === d ? 4000 : 0); }, [A, cmd]);
    await begin();
    await sleep(200);
    await openFolder(B);
    await sleep(4300); // the answer for A has arrived
    assert((await page.evaluate(() => window.__slow.hits)) > 0, 'the answer was not delayed');
    await page.evaluate(() => { window.__slow.delay = null; });
    await verify();
    assert.equal(cli(B, 'log'), bLog, 'B history changed');
    assert.equal(cli(B, 'status'), bStatus, 'B working folder changed');
    const s = await page.evaluate(() => ({ repo: state.repo, list: document.querySelector('#timeline').textContent, notice: document.querySelector('#notice').textContent, error: document.querySelector('#error').hidden ? '' : document.querySelector('#error').textContent, tl: state.graph.rows.map((r) => r.message) }));
    assert.equal(s.repo, B);
    if (cmd === 'commit') assert.equal(s.notice.split('--global adapters.pdftotext').length - 1, 1, s.notice);
    assert.deepEqual(s.tl, ['B base'], 'B shows something that is not B');
    assert(!/A base|Saved from A|Revert|Renamed/.test(s.list), s.list);
    assert(s.error === '' || s.error.includes('writes-A'), `an error showed up as B's: ${s.error}`);
    assert(s.notice.includes('writes-A') || s.error.includes('writes-A'), `no neutral message naming the folder: notice "${s.notice}" error "${s.error}"`);
    assert(/In the folder “writes-A”: /.test(s.notice + s.error), `the folder is not named in the agreed wording: notice "${s.notice}" error "${s.error}"`);
  });
}

try {
  await start();
  await elsewhere('save a version (and a second submit is ignored)', {
    cmd: 'commit', prepare: () => writeFileSync(path.join(A, 'a.txt'), 'two\n'),
    begin: async () => {
      await page.click('#save'); await page.fill('#msg', 'Saved from A'); await page.click('#commit-form button[value="ok"]');
      await page.evaluate(() => { $('msg').value = 'duplicate'; $('commit-form').requestSubmit(); });
    },
    verify: async () => { const l = cli(A, 'log'); assert(l.includes('Saved from A') && !l.includes('duplicate'), l); },
  });
  await elsewhere('edit the last message (amend)', {
    cmd: 'amend',
    begin: async () => { await selectVersion('A base'); await pickBtn(page, '#v-actions', 'Edit last message'); await page.fill('#v-amend-msg', 'Renamed in A'); await page.click('#v-amend-save'); },
    verify: async () => { assert(cli(A, 'log').includes('Renamed in A')); },
  });
  await elsewhere('revert', {
    cmd: 'revert', prepare: () => { writeFileSync(path.join(A, 'a.txt'), 'two\n'); cli(A, 'commit', '-m', 'A two'); },
    begin: async () => { await selectVersion('A two'); await pickBtn(page, '#v-actions', 'Revert this version'); },
    verify: async () => { assert(cli(A, 'log').includes('Revert') && rd(A, 'a.txt') === 'one\n'); },
  });
  await elsewhere('copy a change from another branch (pick)', {
    cmd: 'pick', prepare: () => { cli(A, 'branch', 'create', 'side'); cli(A, 'switch', 'side'); writeFileSync(path.join(A, 's.txt'), 'side\n'); cli(A, 'commit', '-m', 'Side change'); cli(A, 'switch', 'main'); },
    begin: async () => { await nav('versions'); await page.check('#g-all'); await page.waitForSelector('#timeline li button:has-text("Side change")'); await page.click('#timeline li button:has-text("Side change")'); await page.waitForFunction(() => !document.querySelector('#v-actions').disabled); await pickBtn(page, '#v-actions', 'Copy this change'); },
    verify: async () => { assert(existsSync(path.join(A, 's.txt')), 's.txt was not copied into A'); },
  });
  await elsewhere('restore a copy', {
    cmd: 'restore', prepare: () => { writeFileSync(path.join(A, 'a.txt'), 'two\n'); cli(A, 'commit', '-m', 'A two'); },
    begin: async () => { await selectFile('A two', 'a.txt'); await pickBtn(page, '#f-actions', 'Save a copy'); },
    verify: async () => {
      const n = await page.evaluate(() => document.querySelector('#notice').textContent);
      const p = n.replace(/^.*Saved a copy:\s*/, '').split(',')[0].trim();
      assert(p && existsSync(p), `no restored copy at "${p}" (${n})`);
      assert.equal(readFileSync(p.endsWith('a.txt') ? p : path.join(p, 'a.txt'), 'utf8'), 'two\n');
      rmSync(path.dirname(p.endsWith('a.txt') ? p : path.join(p, 'a.txt')), { recursive: true, force: true });
    },
  });
  await elsewhere('restore and replace', {
    cmd: 'restore', prepare: () => { writeFileSync(path.join(A, 'a.txt'), 'two\n'); cli(A, 'commit', '-m', 'A two'); },
    begin: async () => { await selectFile('A base', 'a.txt'); await pickBtn(page, '#f-actions', 'Go back to this version'); },
    verify: async () => { assert.equal(rd(A, 'a.txt'), 'one\n'); },
  });
  await elsewhere('stash changes', {
    cmd: 'stash_push', prepare: () => writeFileSync(path.join(A, 'a.txt'), 'wip\n'),
    begin: async () => { await nav('changes'); await page.fill('#st-note', 'note A'); await page.click('#st-push'); },
    verify: async () => { assert(cli(A, 'stash', 'list').includes('note A') && rd(A, 'a.txt') === 'one\n'); },
  });
  await elsewhere('restore stashed changes', {
    cmd: 'stash_pop', prepare: () => { writeFileSync(path.join(A, 'a.txt'), 'wip\n'); cli(A, 'stash', 'push', '-m', 'pop me'); },
    begin: async () => { await nav('changes'); await pick(page, '#stashes li', 'Restore'); },
    verify: async () => { assert(rd(A, 'a.txt') === 'wip\n' && !cli(A, 'stash', 'list').includes('pop me')); },
  });
  await elsewhere('delete a stash', {
    cmd: 'stash_drop', prepare: () => { writeFileSync(path.join(A, 'a.txt'), 'wip\n'); cli(A, 'stash', 'push', '-m', 'drop me'); },
    begin: async () => { await nav('changes'); await pick(page, '#stashes li', 'Delete'); },
    verify: async () => { assert(!cli(A, 'stash', 'list').includes('drop me') && rd(A, 'a.txt') === 'one\n'); },
  });
  await elsewhere('resolve a conflicted file', {
    cmd: 'resolve', prepare: () => conflict(A),
    begin: async () => { await page.evaluate(() => showMerge(null)); await page.click('#merge-conflicts li button'); await page.waitForSelector('#merge-side:not([hidden])'); await pickBtn(page, '#merge-actions', 'Keep mine'); },
    verify: async () => { assert.equal(rd(A, 'a.txt'), 'main\n'); },
  });
  await elsewhere('finish a merge', {
    cmd: 'commit', prepare: () => conflict(A),
    begin: async () => { await page.evaluate(() => showMerge(null)); await page.click('#merge-conflicts li button'); await page.waitForSelector('#merge-side:not([hidden])'); await pickBtn(page, '#merge-actions', 'Keep theirs'); await page.waitForFunction(() => !document.querySelector('#merge-finish').disabled); await page.fill('#merge-msg', 'Finish in A'); await page.click('#merge-finish'); },
    verify: async () => { assert(cli(A, 'log').includes('Finish in A')); },
  });
  await elsewhere('cancel a merge', {
    cmd: 'merge_abort', prepare: () => conflict(A),
    begin: async () => { await page.evaluate(() => showMerge(null)); await page.waitForSelector('#merge-cancel'); await page.click('#merge-cancel'); },
    verify: async () => { assert(!/conflict/i.test(cli(A, 'status')) && rd(A, 'a.txt') === 'main\n', cli(A, 'status')); },
  });
  await elsewhere('start a merge', {
    cmd: 'merge', prepare: () => { cli(A, 'branch', 'create', 'side'); cli(A, 'switch', 'side'); writeFileSync(path.join(A, 's.txt'), 'side\n'); cli(A, 'commit', '-m', 'Side add'); cli(A, 'switch', 'main'); },
    begin: async () => { await nav('branches'); await pick(page, '#branches li:has-text("side")', 'Merge'); await page.waitForSelector('#merge-start'); await page.click('#merge-start'); },
    verify: async () => { assert(existsSync(path.join(A, 's.txt'))); },
  });
  await elsewhere('create a branch', {
    cmd: 'branch_create',
    begin: async () => { await nav('branches'); await page.fill('#bname', 'made-in-A'); await page.click('#bcreate'); },
    verify: async () => { assert(cli(A, 'branch', 'list').includes('made-in-A') && !cli(B, 'branch', 'list').includes('made-in-A')); },
  });
  await elsewhere('switch branch', {
    cmd: 'switch', prepare: () => cli(A, 'branch', 'create', 'other'),
    begin: async () => { await nav('branches'); await pick(page, '#branches li:has-text("other")', 'Switch'); },
    verify: async () => { assert(/\*\s*other|other\s*\*|current.*other/i.test(cli(A, 'branch', 'list')) || cli(A, 'log', '--json').length > 0, cli(A, 'branch', 'list')); assert(/\*\s*other/.test(cli(A, 'branch', 'list')), cli(A, 'branch', 'list')); },
  });
  await elsewhere('add a review comment', {
    cmd: 'review', prepare: () => cli(A, 'keys', 'generate'), // reviews are signed
    begin: async () => {
      await selectVersion('A base'); await pickBtn(page, '#v-actions', 'Add comment');
      await page.waitForSelector('#nm-dlg[open]'); await page.fill('#nm-name', 'ok from A');
      await page.click('#nm-dlg button[value=ok]');
      // The dialog stays modal until the reply. Dismiss it after dispatch so Home is reachable while the write is pending.
      await page.waitForFunction(() => window.__slow.hits > 0);
      await page.keyboard.press('Escape');
      await page.waitForSelector('#nm-dlg', { state: 'hidden' });
    },
    verify: async () => { assert(cli(A, 'review', 'list').includes('ok from A'), cli(A, 'review', 'list')); },
  });
  await elsewhere('retention', {
    cmd: 'retention_set',
    begin: async () => { await nav('settings'); await page.selectOption('#ret-days', 'custom'); await page.fill('#ret-custom', '45'); await page.click('#ret-save'); },
    verify: async () => { assert(cli(A, 'config', 'get', 'retention.autosave_days').includes('45') && isUnset(B, 'retention.autosave_days')); },
  });
  await elsewhere('lock a file', {
    cmd: 'lock',
    begin: async () => { await selectFile('A base', 'a.txt'); await pickBtn(page, '#f-actions', 'Lock'); },
    verify: async () => { assert(cli(A, 'locks').includes('a.txt'), cli(A, 'locks')); },
  });
  await elsewhere('unlock a file', {
    cmd: 'unlock', prepare: () => cli(A, 'lock', 'a.txt'),
    begin: async () => { await selectFile('A base', 'a.txt'); await pickBtn(page, '#f-actions', 'Unlock'); },
    verify: async () => { assert(!cli(A, 'locks').includes('a.txt'), cli(A, 'locks')); },
  });

  // ---- buttons recover after an error ----
  mk(A, { 'a.txt': 'one\n' }, 'A base');
  writeFileSync(path.join(A, 'a.txt'), 'two\n'); cli(A, 'commit', '-m', 'A two');
  await step('error in show: buttons stay disabled with the reason and Try again, then recover', async () => {
    await openFolder(A);
    await page.evaluate(() => { window.__slow.fail = (a) => a.cmd === 'show'; });
    await nav('versions');
    await page.click('#timeline li button:has-text("A two")');
    await page.waitForSelector('#v-error:not([hidden])');
    assert((await page.textContent('#v-error-text')).includes('injected failure'));
    for (const id of ['v-actions', 'v-amend-save']) assert(await page.isDisabled(`#${id}`), `${id} enabled although nothing is known`);
    await page.evaluate(() => { window.__slow.fail = null; });
    await page.click('#v-error-retry');
    await page.waitForSelector('#v-error', { state: 'hidden' });
    await page.waitForFunction(() => !document.querySelector('#v-actions').disabled);
    assert.equal(await page.textContent('#selected'), 'A two');
  });
  await step('error in timeline: the version is known, so Revert works; the rest says why it cannot', async () => {
    await page.evaluate(() => { window.__slow.fail = (a) => a.cmd === 'timeline'; });
    await page.click('#timeline li button:has-text("A two")');
    await page.waitForSelector('#v-error:not([hidden])');
    assert(await page.isEnabled('#v-actions'), 'the list of a version that exists should open');
    await openBtn(page, '#v-actions');
    const ents = await entries(page), by = (t) => ents.find((e) => e.text.includes(t));
    assert(!by('Revert this version').off && by('Copy this change').off && by('Edit last message').off, 'the entries that need more facts say why they are grey: ' + JSON.stringify(ents));
    await close(page);
    assert(await page.isDisabled('#v-amend-save'));
    await page.evaluate(() => { window.__slow.fail = null; });
    await page.click('#v-error-retry');
    await page.waitForSelector('#v-error', { state: 'hidden' });
    assert(await page.isEnabled('#v-actions'));
  });
  await step('error in diff or history: restore buttons stay valid, the reason and Try again are shown', async () => {
    await page.click('#timeline li button:has-text("A two")');
    await page.waitForSelector('#files li button');
    await page.evaluate(() => { window.__slow.fail = (a) => a.cmd === 'diff' || a.cmd === 'history'; });
    await page.click('#files li button:has-text("a.txt")');
    await page.waitForSelector('#f-error:not([hidden])');
    assert(await page.isEnabled('#f-actions'), 'restore of a listed file is still possible');
    await openBtn(page, '#f-actions');
    assert((await entries(page)).filter((e) => /Save a copy|Go back/.test(e.text) && !e.off).length === 2, 'the restore entries are not usable');
    await close(page);
    await page.evaluate(() => { window.__slow.fail = null; });
    await page.click('#f-error-retry');
    await page.waitForSelector('#f-error', { state: 'hidden' });
  });
  console.log(results.map((r) => r.join('  ')).join('\n'));
} catch (e) {
  console.log(results.map((r) => r.join('  ')).join('\n'));
  console.error(e);
  process.exitCode = 1;
} finally {
  await browser?.close().catch(() => {});
  await kill();
  rmSync(A, { recursive: true, force: true }); rmSync(B, { recursive: true, force: true });
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
