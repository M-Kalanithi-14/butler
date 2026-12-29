// SPEC history-tools AC-23 (FR-27), Alfred: the update choices against a local signed test manifest with a throw-away key.
// Needs a DEBUG build of Alfred (ALFRED_DEBUG_EXE: it takes the local manifest, the test key and the slow-save switch) and
// examples/update_fixture.exe from CARGO_TARGET_DIR. The fake installer is a copy of butler.exe (it only prints an error
// for the installer arguments). Port 9229. Never touches the installed Alfred or the real settings (BUTLER_USER_CONFIG).
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync, readFileSync, rmSync, mkdtempSync, existsSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_DEBUG_EXE || path.resolve(here, '../../src-tauri/target/debug/butler-desktop.exe');
const butler = process.env.BUTLER_EXE;
const fixtureExe = process.env.UPDATE_FIXTURE || path.resolve(process.env.CARGO_TARGET_DIR || 'target', 'debug/examples/update_fixture.exe');
assert(butler && existsSync(butler), 'BUTLER_EXE is needed (the fake installer is a copy of it)');
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-upd-'));
const fx = path.join(profile, 'fixture');
mkdirSync(fx);
execFileSync(fixtureExe, [fx, butler]);
const pubkey = readFileSync(path.join(fx, 'pubkey.b64'), 'utf8');
const installer = readFileSync(path.join(fx, 'installer.exe'));
const sig = readFileSync(path.join(fx, 'installer.sig.b64'), 'utf8');
const userCfg = path.join(profile, 'butler-user.toml');
const kept = path.join(profile, 'updates', 'alfred');
const marker = path.join(kept, 'installed.txt');
const setMode = (m) => writeFileSync(userCfg, `[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n[update]\nmode = "${m}"\n`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const step = async (name, f) => { try { await f(); results.push([name, 'PASS']); } catch (e) { results.push([name, 'FAIL ' + String(e.message).split('\n')[0]]); throw e; } };

let down = false, offered = '9.9.9', hits = 0, platformKey = 'windows-x86_64', notesText = 'test';
const server = http.createServer((req, res) => {
  if (down) { res.statusCode = 500; res.end(); } else if (req.url === '/alfred.json') {
    res.setHeader('content-type', 'application/json');
    res.end(JSON.stringify({ version: offered, notes: notesText, pub_date: '2026-01-01T00:00:00Z',
      platforms: { [platformKey]: { signature: sig, url: `http://127.0.0.1:${server.address().port}/installer.exe` } } }));
  } else if (req.url === '/installer.exe') { hits++; res.end(installer); } else { res.statusCode = 404; res.end(); }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));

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
async function start(extra = {}) {
  page = null;
  app = spawn(exe, [], { stdio: 'ignore', env: { ...process.env, ...extra, BUTLER_USER_CONFIG: userCfg,
    BUTLER_ALFRED_UPDATE_URL: `http://127.0.0.1:${server.address().port}/alfred.json`, BUTLER_ALFRED_UPDATE_PUBKEY: pubkey,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9229', WEBVIEW2_USER_DATA_FOLDER: profile } });
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9229'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  await page.waitForSelector('#v-home:not([hidden])');
}
const closeWindow = () => execFileSync('powershell', ['-NoProfile', '-Command', `(Get-Process -Id ${app.pid}).CloseMainWindow() | Out-Null`]);
const stop = async () => { await browser?.close().catch(() => {}); await kill(); };
const wait = async (what, f, ms = 40000) => { const end = Date.now() + ms; while (!(await f())) { assert(Date.now() < end, `timed out: ${what}`); await sleep(300); } };
const keptFiles = () => (existsSync(kept) ? readdirSync(kept) : []);

try {
  await step('Check now: Linux packages show upgrade instructions, standalone copies offer install', async () => {
    setMode('off');
    await start();
    await page.click('#nav button[data-view="settings"]');
    const command = 'sudo apt update && sudo apt install --only-upgrade alfred-butler';
    const url = 'https://github.com/M-Kalanithi-14/butler/releases';
    await page.evaluate(({ command, url }) => {
      const old = window.__TAURI__, invoke = old.core.invoke.bind(old.core);
      window.__TAURI__ = { ...old, core: { ...old.core, invoke: async (c, a) => {
        if (c === 'update_check') return { version: '9.9.9', notes: 'Test release' };
        if (c === 'call' && a.cmd === 'update_mode') return window.standalone
          ? { mode: 'off', managed: null, download_page: null }
          : { mode: 'off', managed: command, download_page: url };
        return invoke(c, a);
      } } };
    }, { command, url });
    await page.click('#ucheck');
    await page.waitForFunction((cmd) => document.querySelector('#upd-status').textContent.includes(cmd), command);
    assert((await page.textContent('#upd-status')).includes(url));
    assert.equal(await page.isVisible('#upd-dl'), true);
    assert.equal(await page.getAttribute('#upd-dl', 'href'), url);
    assert.equal(await page.isVisible('#uinstall'), false);
    await page.click('#upd-banner-close');
    await page.evaluate(() => { window.standalone = true; });
    await page.click('#ucheck');
    await page.waitForSelector('#uinstall:visible');
    assert.equal(await page.isVisible('#upd-dl'), false);
    assert(!(await page.textContent('#upd-status')).includes(command));
    await stop();
  });
  await step('winget startup prepares command-only guidance without an install button', async () => {
    setMode('off');
    await start();
    await page.click('#nav button[data-view="settings"]');
    const command = 'winget upgrade MK.Alfred';
    const calls = await page.evaluate(async (managed) => {
      const old = window.__TAURI__, calls = [];
      window.__TAURI__ = { ...old, core: { ...old.core, invoke: async (c, a) => {
        if (c === 'update_report') return null;
        if (c === 'call' && a.cmd === 'update_mode') return { mode: 'download', managed, download_page: null };
        if (c === 'update_prepare' || c === 'update_check') {
          calls.push(c);
          return { version: '9.9.9', managed };
        }
        return old.core.invoke(c, a);
      } } };
      try { await startUpdates(); } finally { window.__TAURI__ = old; }
      return calls;
    }, command);
    assert.deepEqual(calls, ['update_prepare']);
    assert.equal(await page.textContent('#upd-banner-text'), `Alfred 9.9.9 is available. Update it with: ${command}`);
    for (const id of ['upd-dl', 'uinstall', 'upd-banner-install']) assert.equal(await page.isVisible(`#${id}`), false);
    await stop();
  });
  await step('notify: tells the user and downloads nothing', async () => {
    setMode('notify'); hits = 0;
    await start();
    await wait('the banner', () => page.isVisible('#upd-banner'));
    await sleep(2000);
    assert.equal(hits, 0, 'notify downloaded the file');
    assert.deepEqual(keptFiles().filter((n) => n.startsWith('alfred-')), []);
    await stop();
  });
  await step('off: no check at all', async () => {
    setMode('off'); hits = 0; let asked = 0;
    const count = (req) => { if (req.url === '/alfred.json') asked++; };
    server.on('request', count);
    await start(); await sleep(3000);
    server.off('request', count);
    assert.equal(asked, 0, 'off asked for the manifest');
    assert.equal(await page.isVisible('#upd-banner'), false);
    await stop();
  });
  await step('download: keeps the verified file, installs nothing, and closing does not install', async () => {
    setMode('download'); hits = 0;
    await start();
    await wait('the kept file', () => keptFiles().includes('alfred-9.9.9.bin'));
    await wait('the banner text', async () => /downloaded/.test(await page.textContent('#upd-banner-text')));
    assert.equal(hits, 1);
    closeWindow();
    await wait('Alfred to close', () => !alive(), 20000);
    assert.equal(existsSync(marker), false, 'download mode installed on closing');
    assert(keptFiles().includes('alfred-9.9.9.bin'));
    await stop();
  });
  await step('install: a kept file that was changed is not installed; closing then just closes', async () => {
    setMode('install'); hits = 0;
    await start();
    await wait('the banner text', async () => /when you close/.test(await page.textContent('#upd-banner-text')));
    writeFileSync(path.join(kept, 'alfred-9.9.9.bin'), Buffer.concat([installer, Buffer.from('x')]));
    closeWindow();
    await wait('Alfred to close', () => !alive(), 20000);
    assert.equal(existsSync(marker), false, 'a changed file was installed');
    assert.equal(keptFiles().includes('alfred-9.9.9.bin'), false, 'a changed file was kept');
    await stop();
  });
  await step('install: never while a write runs; installs when the window is closed and nothing is in use', async () => {
    hits = 0;
    const folder = mkdtempSync(path.join(tmpdir(), 'alfred-upd-folder-'));
    writeFileSync(path.join(folder, 'a.txt'), 'a\n');
    execFileSync(butler, ['init', folder], { env: { ...process.env, BUTLER_USER_CONFIG: userCfg } });
    await start({ BUTLER_ALFRED_TEST_SLOW_WRITE_MS: '12000' });
    await wait('the kept file', () => keptFiles().includes('alfred-9.9.9.bin'));
    await page.fill('#path', folder); await page.click('#open');
    await page.waitForFunction((d) => state.repo === d, folder, { timeout: 20000 });
    await page.click('#nav button[data-view="changes"]');
    await page.waitForSelector('#status li:has-text("a.txt")', { timeout: 20000 });
    await page.click('#save'); await page.fill('#msg', 'Slow');
    await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => document.querySelector('button.busy'), null, { timeout: 8000 });
    closeWindow(); await sleep(3000);
    assert.equal(alive(), true, 'closed during a write');
    assert.equal(existsSync(marker), false, 'installed while a write ran');
    await wait('the installation after the write', () => !alive(), 40000);
    assert.equal(readFileSync(marker, 'utf8'), '9.9.9', 'the installation did not start after the write');
    await stop();
    rmSync(folder, { recursive: true, force: true });
    // the marker stays: the installer of the fake release did nothing, so the next start finds the old version
  });
  await step('an installer that did not finish: said at the next start with a button; not tried again by itself; Try now tries', async () => {
    assert.equal(existsSync(marker), true, 'the earlier step left no note');
    offered = '9.9.9'; setMode('install'); hits = 0;
    await start();
    await wait('the message', async () => /was not installed/.test(await page.textContent('#upd-banner-text')));
    assert.equal(await page.isVisible('#upd-banner-try'), true, 'no Try now button');
    assert.equal(existsSync(marker), false, 'the note was not taken');
    assert.equal(readFileSync(path.join(kept, 'failed.txt'), 'utf8'), '9.9.9');
    await wait('the kept file', () => keptFiles().includes('alfred-9.9.9.bin'));
    closeWindow();
    await wait('Alfred to close', () => !alive(), 20000);
    assert.equal(existsSync(marker), false, 'the same version was tried again by itself');
    await stop();
    await start();
    await page.waitForSelector('#upd-banner-try:not([hidden])', { timeout: 30000 });
    await page.click('#upd-banner-try');
    await wait('the installation to start', () => !alive(), 40000);
    assert.equal(readFileSync(marker, 'utf8'), '9.9.9', 'Try now did not start the installation');
    await stop();
  });
  await step('a change that waits in the open folder (its journal is open): nothing is installed on closing', async () => {
    rmSync(marker, { force: true });
    rmSync(path.join(kept, 'failed.txt'), { force: true });
    const hooked = process.env.HOOKS_BUTLER;
    assert(hooked && existsSync(hooked), 'HOOKS_BUTLER is needed');
    const folder = mkdtempSync(path.join(tmpdir(), 'alfred-upd-journal-'));
    const run = (args, extra = {}) => execFileSync(hooked, args, { cwd: folder, env: { ...process.env, BUTLER_USER_CONFIG: userCfg, ...extra }, stdio: 'pipe' });
    run(['init', '.']);
    for (const [f, t] of [['a.txt', 'main\n'], ['c.txt', 'c main\n']]) writeFileSync(path.join(folder, f), t);
    run(['commit', '-m', 'Base']);
    run(['branch', 'create', 'b']); run(['switch', 'b']);
    writeFileSync(path.join(folder, 'a.txt'), 'on b\n'); writeFileSync(path.join(folder, 'c.txt'), 'c on b\n'); writeFileSync(path.join(folder, 'new-on-b.txt'), 'only b\n');
    run(['commit', '-m', 'On b']); run(['switch', 'main']);
    await start();
    await wait('the kept file', () => keptFiles().includes('alfred-9.9.9.bin'));
    await page.fill('#path', folder); await page.click('#open');
    await page.waitForFunction((d) => state.repo === d, folder, { timeout: 20000 });
    let code = null;
    try { run(['switch', 'b'], { BUTLER_CRASH_AT: 'apply_step_3' }); } catch (e) { code = e.status; }
    assert.equal(code, 86, 'the switch was not stopped by the crash hook');
    await page.waitForSelector('#recover-banner:not([hidden])', { timeout: 20000 });
    closeWindow();
    await wait('Alfred to close', () => !alive(), 20000);
    assert.equal(existsSync(marker), false, 'an update was installed while a change waited in the folder');
    await stop();
    rmSync(folder, { recursive: true, force: true });
  });
  await step('no network at closing: nothing is marked, no message, tried again at a later closing', async () => {
    rmSync(marker, { force: true });
    rmSync(path.join(kept, 'failed.txt'), { force: true });
    down = false; offered = '9.9.9'; setMode('install');
    await start();
    await wait('the kept file', () => keptFiles().includes('alfred-9.9.9.bin'));
    down = true;
    closeWindow();
    await wait('Alfred to close', () => !alive(), 30000);
    assert.equal(existsSync(path.join(kept, 'failed.txt')), false, 'an error before the installer started was kept as a failure');
    assert.equal(existsSync(marker), false);
    await stop();
    await start();
    await sleep(3000);
    assert.equal(await page.isVisible('#upd-banner-try'), false, 'a false "not installed" message');
    down = false;
    await stop();
  });
  await step('an older release is never downloaded or kept', async () => {
    offered = '0.0.1'; setMode('install'); hits = 0;
    await start(); await sleep(4000);
    assert.equal(hits, 0, 'an older release was downloaded');
    assert.deepEqual(keptFiles().filter((n) => n.startsWith('alfred-')), []);
    await stop();
  });
  await step('release notes keep their line breaks as plain text, without markdown signs', async () => {
    offered = '9.9.9'; platformKey = 'windows-x86_64'; setMode('notify');
    notesText = '# Please update\n\nWhat was wrong\n- Alfred asked twice\n- Another **point** <b>kept as text</b>\n- Ignores *.tmp files, see #42\n';
    await start();
    await page.click('#nav button[data-view="settings"]');
    await page.click('#ucheck');
    await wait('the notes', async () => (await page.textContent('#upd-notes')).length > 0);
    const n = await page.evaluate(() => ({ text: document.getElementById('upd-notes').textContent, ws: getComputedStyle(document.getElementById('upd-notes')).whiteSpace, html: document.getElementById('upd-notes').children.length }));
    assert.equal(n.text, 'Please update\n\nWhat was wrong\n\u2022 Alfred asked twice\n\u2022 Another point <b>kept as text</b>\n\u2022 Ignores *.tmp files, see #42');
    assert.equal(n.ws, 'pre-line');
    assert.equal(n.html, 0, 'the notes were taken as HTML');
    await stop();
  });
  await step('the release program holds no test switch of the update path', async () => {
    const rel = process.env.ALFRED_EXE;
    if (!rel) return; // needs the release build
    const bin = readFileSync(rel);
    for (const name of ['BUTLER_ALFRED_UPDATE_URL', 'BUTLER_ALFRED_UPDATE_PUBKEY', 'BUTLER_ALFRED_TEST_SLOW_WRITE_MS']) {
      for (const enc of ['latin1', 'utf16le']) assert.equal(bin.includes(Buffer.from(name, enc)), false, `${name} is in the release program (${enc})`);
    }
  });
  await step('a system without an update file: simple words and the downloads link, not the raw error', async () => {
    offered = '9.9.9'; platformKey = 'linux-x86_64'; setMode('notify');
    await start();
    await page.click('#nav button[data-view="settings"]');
    await page.click('#ucheck');
    await page.waitForFunction(() => /no update file/i.test(document.querySelector('#upd-status').textContent), null, { timeout: 30000 });
    assert.equal(await page.isVisible('#upd-dl'), true);
    assert(!/fallback/i.test(await page.textContent('#upd-status')));
    await stop();
  });
} catch (e) {
  console.error(e);
  process.exitCode = 1;
} finally {
  console.log(results.map((r) => r.join('  ')).join('\n'));
  await stop().catch(() => {});
  server.close();
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
