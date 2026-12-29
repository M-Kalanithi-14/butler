// SPEC history-tools AC-28 (FR-33): (1) each of the 7 questions of Alfred waits for the answer: "no" leaves folder and history
// byte-identical, nothing is busy and nothing changes while the question is open, "yes" does the step once. The stub of confirm
// is asynchronous like the real dialog plug-in and is answered by the test. (2) the findings (a) to (g) of the Linux test.
// Port 9228, synthetic folders under C:\demo only; stops only the processes of its own WebView2 profile, by PID.
// Pictures go to Q_SHOTS (default: a folder in the temp directory).
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { inflateSync } from 'node:zlib';
import { mkdirSync, writeFileSync, readFileSync, rmSync, mkdtempSync, readdirSync, statSync, openSync, writeSync, closeSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { createHash, randomBytes } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { pick, pickBtn } from './menu.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const butler = process.env.BUTLER_EXE || path.resolve(here, '../../../../target/release/butler.exe');
const base = process.env.ALFRED_Q_DEMO || 'C:\\demo\\questions';
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-q-'));
const shots = process.env.Q_SHOTS || mkdtempSync(path.join(tmpdir(), 'alfred-q-shots-'));
mkdirSync(shots, { recursive: true });
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const env = { ...process.env, BUTLER_USER_CONFIG: userCfg };
const cli = (cwd, ...a) => {
  try { return execFileSync(butler, a, { cwd, env, stdio: 'pipe' }).toString(); } catch (e) {
    throw new Error(`butler ${a.join(' ')} failed in ${cwd}: exit ${e.status}\nstdout: ${e.stdout}\nstderr: ${e.stderr}`);
  }
};
const results = [];
const step = async (name, f) => { try { await f(); results.push([name, 'PASS']); } catch (e) { results.push([name, 'FAIL ' + String(e.message).split('\n')[0]]); throw e; } };
const Q = base + '-q';
rmSync(Q, { recursive: true, force: true });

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
async function start(which = exe, extra = {}) {
  app = spawn(which, [], { stdio: 'ignore', env: { ...env, ...extra, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9228', WEBVIEW2_USER_DATA_FOLDER: profile } });
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9228'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  await page.setViewportSize({ width: 1100, height: 720 });
  await page.waitForSelector('#v-home:not([hidden])');
}
const nav = (v) => page.click(`#nav button[data-view="${v}"]`);
const openFolder = async (dir) => {
  await nav('home');
  await page.fill('#path', dir);
  await page.click('#open');
  await page.waitForFunction((d) => state.repo === d && document.querySelector('#bar-repo').textContent === d, dir, { timeout: 15000 });
  await page.waitForSelector('#status li, #clean:not([hidden])');
  await sleep(300);
};
const rd = (f) => readFileSync(path.join(Q, f), 'utf8');
const wr = (f, t) => writeFileSync(path.join(Q, f), t);

// Folder and history as bytes: every working file, and the history, branches, stashes and status as the CLI reports them.
const files = (d, out = []) => {
  for (const n of readdirSync(d).sort()) {
    if (n === '.butler') continue;
    const p = path.join(d, n);
    if (statSync(p).isDirectory()) files(p, out); else out.push(p);
  }
  return out;
};
const snap = () => {
  const h = createHash('sha256');
  for (const f of files(Q)) h.update(f).update(readFileSync(f));
  for (const a of [['log', '--json'], ['branch', 'list'], ['stash', 'list'], ['status', '--json']]) h.update(cli(Q, ...a));
  return h.digest('hex');
};
const logCount = () => JSON.parse(cli(Q, 'log', '--json')).commits.length;

// The stub of confirm is asynchronous like the dialog plug-in; the test answers it. Nothing may start before.
const stub = (kind = 'wait') => page.evaluate((k) => {
  window.__c = 0; window.__res = null;
  // 'wait': answered by the test; 'throw': the dialog fails; 'undefined': the dialog is closed without an answer
  window.confirm = () => { window.__c++; return k === 'throw' ? Promise.reject(new Error('dialog failed')) : k === 'undefined' ? Promise.resolve(undefined) : new Promise((r) => { window.__res = r; }); };
}, kind);
const calls = () => page.evaluate(() => window.__c);
const busy = () => page.evaluate(() => document.querySelectorAll('button.busy, [aria-busy=true]').length);
const answer = (v) => page.evaluate((x) => window.__res(x), v);
// Presses `go`, checks that the question is open and that nothing started or changed meanwhile, answers `no`, checks again.
async function asked(go, { yes = false } = {}) {
  const before = snap();
  await stub();
  await go();
  await page.waitForFunction(() => window.__c === 1, null, { timeout: 8000 });
  await sleep(700);
  assert.equal(await busy(), 0, 'a button is busy while the question is open');
  assert.equal(snap(), before, 'something changed before the answer');
  await answer(yes);
  await sleep(2000);
  assert.equal(await calls(), 1, 'the question was asked more than once');
  if (!yes) assert.equal(snap(), before, 'something changed after "no"');
  return before;
}

try {
  mkdirSync(Q, { recursive: true });
  cli(Q, 'init', '.');
  wr('a.txt', 'alpha\nbeta\n'); wr('b.txt', 'one\ntwo\n'); wr('k.txt', 'same on every branch\n');
  cli(Q, 'commit', '-m', 'Base');
  wr('a.txt', 'alpha\nbeta\ngamma\n');
  cli(Q, 'commit', '-m', 'Second');
  await start();
  await step('open the folder', async () => { await openFolder(Q); await nav('versions'); await page.waitForSelector('#timeline li:has-text("Second")'); });

  // ---- Part 1: the seven questions ------------------------------------------------------------------------------------------
  await step('Q1 go back with replace: no keeps the file, yes replaces it once', async () => {
    wr('a.txt', 'unsaved work\n');
    const go = async () => {
      await nav('versions');
      await page.click('#timeline > li > button >> nth=-1');
      await page.waitForSelector('#files button');
      await page.click('#files button:has-text("a.txt")');
      await page.waitForSelector('#f-actions:visible');
      await page.waitForFunction(() => !document.getElementById('f-actions').disabled);
      await pickBtn(page, '#f-actions', 'Go back to this version');
    };
    await asked(go);
    assert.equal(rd('a.txt'), 'unsaved work\n');
    await asked(go, { yes: true });
    assert.equal(rd('a.txt'), 'alpha\nbeta\n', 'yes did not replace');
    wr('a.txt', 'alpha\nbeta\ngamma\n'); // as in Second, so the folder is clean again
  });
  await step('Q2 revert: no leaves the history, yes makes one new version', async () => {
    const n = logCount();
    const go = async () => { await nav('versions'); await page.click('#timeline li button:has-text("Second")'); await page.waitForSelector('#version-actions:not([hidden])'); await page.waitForFunction(() => !document.getElementById('v-actions').disabled); await pickBtn(page, '#v-actions', 'Revert this version'); };
    await asked(go);
    assert.equal(logCount(), n);
    await asked(go, { yes: true });
    assert.equal(logCount(), n + 1, 'yes did not make exactly one version');
    assert(!rd('a.txt').includes('gamma'));
  });
  await step('Q3 edit the last message: no keeps it, yes changes it once', async () => {
    const msg = () => JSON.parse(cli(Q, 'log', '--json')).commits[0].message;
    const first = msg();
    const go = async () => {
      await nav('versions');
      await page.click('#timeline > li > button >> nth=0');
      await page.waitForSelector('#version-actions:not([hidden])');
      await page.waitForFunction(() => !document.getElementById('v-actions').disabled);
      await pickBtn(page, '#v-actions', 'Edit last message');
      await page.fill('#v-amend-msg', 'Better words');
      await page.click('#v-amend-save');
    };
    await asked(go);
    assert.equal(msg(), first);
    await asked(go, { yes: true });
    assert.equal(msg(), 'Better words');
  });
  await step('Q4 delete a stash: no keeps it, yes deletes it once', async () => {
    wr('b.txt', 'stash me\n');
    cli(Q, 'stash', 'push', '-m', 'to drop');
    const go = async () => { await nav('changes'); await page.waitForSelector('#stashes li:has-text("to drop")'); await pick(page, '#stashes li:has-text("to drop")', 'Delete'); };
    await openFolder(Q);
    await asked(go);
    assert(cli(Q, 'stash', 'list').includes('to drop'));
    await asked(go, { yes: true });
    assert(!cli(Q, 'stash', 'list').includes('to drop'));
  });
  await step('a failing dialog and a closed dialog count as no', async () => {
    const n = logCount(), before = snap();
    for (const kind of ['throw', 'undefined']) {
      await nav('versions'); await page.click('#timeline li button >> nth=0'); await page.waitForSelector('#version-actions:not([hidden])');
      await page.waitForFunction(() => !document.getElementById('v-actions').disabled);
      await stub(kind);
      await pickBtn(page, '#v-actions', 'Revert this version');
      await page.waitForFunction(() => window.__c === 1, null, { timeout: 8000 });
      await sleep(1500);
      assert.equal(logCount(), n, kind); assert.equal(snap(), before, kind); assert.equal(await busy(), 0, kind);
    }
  });
  // two conflicting files for the merge questions
  cli(Q, 'branch', 'create', 'draft'); cli(Q, 'switch', 'draft');
  wr('a.txt', 'alpha\nDRAFT\n'); wr('b.txt', 'one\nDRAFT2\n');
  cli(Q, 'commit', '-m', 'Draft work');
  cli(Q, 'switch', 'main');
  wr('a.txt', 'alpha\nMAIN\n'); wr('b.txt', 'one\nMAIN2\n');
  cli(Q, 'commit', '-m', 'Main work');
  await openFolder(Q);
  await nav('branches');
  await pick(page, '#branches li:has-text("draft")', 'Merge');
  await page.waitForSelector('#merge-files li:has-text("a.txt")');
  await page.click('#merge-start');
  await page.waitForFunction(() => document.querySelectorAll('#merge-conflicts li').length === 2);
  await step('Q5 keep theirs: no keeps the conflict, yes resolves it once', async () => {
    await page.click('#merge-conflicts li:has-text("a.txt") button');
    await page.waitForSelector('#merge-side:not([hidden])');
    const go = () => pickBtn(page, '#merge-actions', 'Keep theirs');
    await asked(go);
    assert.equal(await page.locator('#merge-conflicts li').count(), 2);
    await asked(go, { yes: true });
    await page.waitForFunction(() => document.querySelectorAll('#merge-conflicts li').length === 1);
    assert.equal(rd('a.txt'), 'alpha\nDRAFT\n');
  });
  await step('Q6 cancel the merge: no keeps it going, yes cancels it once', async () => {
    const go = () => page.click('#merge-cancel');
    await asked(go);
    assert.equal(await page.locator('#merge-conflicts li').count(), 1);
    await asked(go, { yes: true });
    await page.waitForFunction(() => document.querySelector('#v-merge').hidden);
    assert.equal(rd('a.txt'), 'alpha\nMAIN\n');
  });
  await step('Q7 carry the changes to another branch: no keeps the branch and the file, yes switches once', async () => {
    wr('k.txt', 'carry me\n');
    await openFolder(Q);
    const go = async () => { await nav('branches'); await pick(page, '#branches li:has-text("draft")', 'Switch'); };
    await asked(go);
    assert.equal(cli(Q, 'branch', 'list').split('\n').find((l) => l.includes('*') || l.includes('current')).includes('main'), true, 'the branch changed after no');
    await asked(go, { yes: true });
    await page.waitForSelector('#branches span[aria-current="true"]:has-text("draft")', { timeout: 5000 }).catch(async () => { throw new Error(`no switch; error: ${await page.textContent('#error')}; notice: ${await page.textContent('#notice')}`); });
    assert.equal(rd('k.txt'), 'carry me\n');
    await page.evaluate(() => { window.confirm = async () => true; });
  });

  // ---- Part 2: the findings (a) to (g) ---------------------------------------------------------------------------------------
  const ratio = async (sel, optSel) => page.evaluate(([s, o]) => {
    const rgb = (x) => x.match(/[\d.]+/g).map(Number);
    const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
    const c = (e) => { const cs = getComputedStyle(e); return [rgb(cs.color), rgb(cs.backgroundColor)]; };
    const one = (e) => { const [f, b] = c(e); const [x, y] = [lum(f), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
    return [one(document.querySelector(s)), one(document.querySelector(o))];
  }, [sel, optSel]);
  const theme = (t) => page.evaluate((x) => { applyTheme(x); }, t);
  await step('(a) the chosen language and its list can be read in light, dark and OLED', async () => {
    for (const t of ['light', 'dark', 'oled']) {
      await theme(t);
      const [sel, opt] = await ratio('#lang', '#lang option:checked');
      assert(sel >= 4.5 && opt >= 4.5, `${t}: select ${sel} option ${opt}`);
    }
    await theme('light');
  });
  await step('(b) a file changed outside Alfred shows in Changes without opening the folder again', async () => {
    cli(Q, 'commit', '-m', 'Carry work');
    await openFolder(Q);
    await nav('changes');
    await page.waitForSelector('#clean:not([hidden])');
    wr('c.txt', 'made elsewhere\n');
    await page.waitForSelector('#status li:has-text("c.txt")', { timeout: 12000 });
    rmSync(path.join(Q, 'c.txt'));
    await page.waitForSelector('#clean:not([hidden])', { timeout: 12000 });
  });
  await step('(c) the buttons for a file show only when a file is chosen', async () => {
    const vis = () => page.evaluate(() => ['f-actions'].filter((i) => document.getElementById(i).getClientRects().length > 0));
    wr('c.txt', 'one\n');
    await page.waitForSelector('#status li:has-text("c.txt")', { timeout: 12000 });
    assert.deepEqual(await vis(), [], 'buttons without a chosen file');
    await page.click('#status li button:has-text("c.txt")');
    await page.waitForSelector('#file-actions:not([hidden])');
    assert.equal((await vis()).length, 1, 'no Actions button with a chosen file');
    cli(Q, 'commit', '-m', 'C file'); // the chosen file is saved elsewhere: it is not chosen any more
    await page.waitForFunction(() => document.getElementById('file-actions').hidden, null, { timeout: 12000 });
    assert.deepEqual(await vis(), []);
    assert.equal(await page.textContent('#selected'), '');
    await nav('versions');
    await page.click('#timeline > li > button >> nth=0');
    await page.waitForSelector('#files button');
    assert.deepEqual(await vis(), [], 'a version without a chosen file');
  });
  await step('(f) what was chosen in Versions does not carry over to Changes', async () => {
    await nav('versions');
    await page.click('#timeline > li > button >> nth=0');
    await page.waitForSelector('#files button');
    await page.click('#files button >> nth=0');
    await page.waitForSelector('#file-actions:not([hidden])');
    await nav('changes');
    const s = await page.evaluate(() => ({ sel: document.getElementById('selected').textContent, fa: document.getElementById('file-actions').hidden, va: document.getElementById('version-actions').hidden, doc: document.getElementById('diff').srcdoc, files: document.getElementById('files').getClientRects().length, empty: document.getElementById('files-empty').getClientRects().length, rev: state.rev, file: state.file }));
    assert.deepEqual([s.sel, s.fa, s.va, s.doc, s.files, s.empty, s.rev, s.file], ['', true, true, '', 0, 0, null, null], JSON.stringify(s));
    await nav('versions');
    assert.equal(await page.evaluate(() => state.rev), null, 'the choice came back');
  });
  await step('(d) the comparison follows the theme, also when it changes while it is open', async () => {
    wr('a.txt', 'alpha\nchanged for the picture\n');
    await nav('changes');
    await page.waitForSelector('#status li:has-text("a.txt")', { timeout: 12000 });
    await page.click('#status li button:has-text("a.txt")');
    // the page sits in a sandboxed frame: read it through its frame handle, again after each reload
    const bg = async () => { try { const fr = await (await page.$('#diff')).contentFrame(); return await fr.evaluate(() => (document.body ? getComputedStyle(document.body).backgroundColor : '')); } catch { return ''; } };
    const waitBg = async (want, what) => { let got = ''; for (let i = 0; i < 40; i++) { got = await bg(); if (got === want) return; await sleep(150); } assert.equal(got, want, what); };
    const want = { light: 'rgb(255, 255, 255)', dark: 'rgb(13, 17, 23)', oled: 'rgb(0, 0, 0)' };
    for (const t of ['dark', 'oled', 'light', 'oled']) { await theme(t); await waitBg(want[t], `comparison in ${t}`); }
    // the theme "system" follows the computer's own change
    await page.evaluate(() => { applyTheme('system'); });
    await page.emulateMedia({ colorScheme: 'dark' });
    await waitBg(want.dark, 'system theme, computer dark');
    await page.emulateMedia({ colorScheme: 'light' });
    await waitBg(want.light, 'system theme, computer light');
    await page.emulateMedia({ colorScheme: null });
    await theme('light');
  });
  await step('(e) the comparison and the file states in a version are translated', async () => {
    const english = await (await (await page.$('#diff')).contentFrame()).evaluate(() => document.body.innerText);
    assert(/changed|added|removed|no changes/.test(english), english.slice(0, 200));
    cli(Q, 'commit', '-m', 'Words');
    wr('d.txt', 'new file\n');
    cli(Q, 'commit', '-m', 'New file');
    await openFolder(Q); // the timeline is read again
    for (const [code, re, state] of [['ta', /[\u0B80-\u0BFF]/, 'புதியது'], ['hi', /[\u0900-\u097F]/, 'नई']]) {
      await page.selectOption('#lang', code);
      await page.waitForFunction((c) => document.documentElement.lang === c, code);
      await page.waitForSelector('#lang-dlg[open]'); await page.click('#lang-dlg-close');
      await nav('versions');
      await page.click('#timeline > li > button >> nth=0');
      await page.waitForSelector('#files button');
      assert((await page.textContent('#files li')).includes(state), `${code}: file state ${await page.textContent('#files li')}`);
      await page.click('#files button >> nth=0');
      const fr = await (await page.$('#diff')).contentFrame();
      await fr.waitForSelector('body > *');
      const lang = await fr.evaluate(() => document.documentElement.lang);
      const text = await fr.evaluate(() => document.body.innerText);
      assert.equal(lang, code); assert(re.test(text) && !/\b(added|changed|removed)\b/.test(text), `${code}: ${text.slice(0, 300)}`);
      await page.screenshot({ path: path.join(shots, `compare-${code}.png`) });
    }
    await page.selectOption('#lang', 'en');
  });
  await step('(g) Switch and Merge look like buttons; an empty branch name has a text', async () => {
    await nav('branches');
    await page.waitForSelector('#branches li button');
    for (const t of ['light', 'dark', 'oled']) {
      await theme(t);
      await page.waitForFunction(() => document.getAnimations().length === 0);
      const m = await page.evaluate(() => {
        const st = (e) => { const c = getComputedStyle(e); return { bw: c.borderTopWidth, bc: c.borderTopColor, bg: c.backgroundColor }; };
        return { sw: st(document.querySelector('#branches li button')), ref: st(document.getElementById('bcreate')), ref2: st(document.getElementById('bname')) };
      });
      assert(parseFloat(m.sw.bw) > 0 && !/rgba\(0, 0, 0, 0\)|transparent/.test(m.sw.bc) && !/rgba\(0, 0, 0, 0\)/.test(m.sw.bg), `${t}: ${JSON.stringify(m)}`);
      assert.equal(m.sw.bc, m.ref2.bc, `${t}: border like the other controls`);
      await page.screenshot({ path: path.join(shots, `branches-${t}-en.png`) });
    }
    await theme('light');
    await page.fill('#bname', '   ');
    await page.click('#bcreate');
    await page.waitForFunction(() => document.getElementById('notice').textContent === 'Type a name for the new branch.');
    assert.equal(await page.evaluate(() => document.activeElement.id), 'bname');
    await page.selectOption('#lang', 'ta'); await page.waitForSelector('#lang-dlg[open]'); await page.click('#lang-dlg-close');
    await nav('branches');
    await page.click('#bcreate');
    assert.equal(await page.textContent('#notice'), 'புதிய கிளைக்கு ஒரு பெயரை உள்ளிடவும்.');
    for (const t of ['light', 'dark', 'oled']) { await theme(t); await page.waitForFunction(() => document.getAnimations().length === 0); await page.screenshot({ path: path.join(shots, `branches-${t}-ta.png`) }); }
    await theme('light');
    await page.selectOption('#lang', 'en');
  });
  await step('(h) the empty comparison box follows the theme of Alfred, not the computer', async () => {
    await nav('versions');
    await page.evaluate(() => clearFileView());
    await page.emulateMedia({ colorScheme: 'light' });
    // the colour really painted in the middle of the empty box (the canvas of the frame is not a computed style)
    const pixel = async () => {
      const png = await page.locator('#diff').screenshot();
      const idat = []; let w = 0, h = 0, ct = 0;
      for (let o = 8; o < png.length;) { const n = png.readUInt32BE(o), t = png.toString('latin1', o + 4, o + 8); if (t === 'IHDR') { w = png.readUInt32BE(o + 8); h = png.readUInt32BE(o + 12); ct = png[o + 17]; } if (t === 'IDAT') idat.push(png.subarray(o + 8, o + 8 + n)); o += 12 + n; }
      const bpp = ct === 6 ? 4 : 3, raw = inflateSync(Buffer.concat(idat)), row = w * bpp, out = Buffer.alloc(h * row);
      for (let y = 0; y < h; y++) {
        const f = raw[y * (row + 1)];
        for (let i = 0; i < row; i++) {
          const x = raw[y * (row + 1) + 1 + i], a = i >= bpp ? out[y * row + i - bpp] : 0, b = y ? out[(y - 1) * row + i] : 0, c = i >= bpp && y ? out[(y - 1) * row + i - bpp] : 0;
          const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
          out[y * row + i] = (x + [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][f]) & 255;
        }
      }
      const o = (h >> 1) * row + (w >> 1) * bpp;
      return `rgb(${out[o]}, ${out[o + 1]}, ${out[o + 2]})`;
    };
    for (const t of ['dark', 'oled']) {
      await theme(t); await sleep(500);
      assert.equal(await pixel(), t === 'dark' ? 'rgb(23, 28, 35)' : 'rgb(12, 12, 12)', `empty comparison in ${t}`);
    }
    await page.emulateMedia({ colorScheme: null });
    await theme('light');
  });
  // ---- the poll of Changes: cheap, never two at a time, quiet while a question is open --------------------------------
  const wrapInvoke = () => page.evaluate(() => {
    const old = window.__TAURI__, inv = old.core.invoke.bind(old.core);
    window.__st = { calls: 0, delay: 0, per: {}, delayCmd: {}, once: 0 };
    window.__TAURI__ = { ...old, dialog: old.dialog, core: { ...old.core, invoke: async (c, a) => {
      const r = inv(c, a); r.catch(() => {});
      if (c === 'call') {
        window.__st.per[a.cmd] = (window.__st.per[a.cmd] || 0) + 1;
        if (a.cmd === 'graph' && window.__st.failGraph) throw 'stub: graph failed';
        if (a.cmd === 'branches' && window.__st.failBranches) throw 'stub: branches failed';
        if (a.cmd === 'status') { window.__st.calls++; if (window.__st.fail) throw 'stub: status failed'; if (window.__st.once) { const ms = window.__st.once; window.__st.once = 0; await new Promise((x) => setTimeout(x, ms)); } else if (window.__st.delay) await new Promise((x) => setTimeout(x, window.__st.delay)); }
        const d = window.__st.delayCmd[a.cmd]; if (d) await new Promise((x) => setTimeout(x, d));
      }
      return r;
    } } };
  });
  const statusCalls = () => page.evaluate(() => window.__st.calls);
  await step('a slow status call gives no second call, and the next poll waits 10 times as long', async () => {
    await openFolder(Q); await nav('changes');
    await wrapInvoke();
    await page.evaluate(() => { window.__st.delay = 5000; });
    await sleep(14000); // a poll starts within 1 s, takes 5 s; a second one would be due after 4 s if there were no rule
    assert.equal(await statusCalls(), 1, 'a second status call started while or soon after a slow one');
    const due = await page.evaluate(() => pollDue - Date.now());
    assert(due > 20000, `the next poll is due in ${due} ms; it should wait at least 10 times the 5 s`);
    await page.evaluate(() => { window.__st.delay = 0; pollDue = 0; });
  });
  await step('an open question stops the poll', async () => {
    await page.evaluate(() => { window.__st.calls = 0; });
    await stub();
    await page.evaluate(() => { window.__q = ask('Really?'); });
    await sleep(6000);
    assert.equal(await statusCalls(), 0, 'the poll ran while a question was open');
    await answer(true);
    assert.equal(await page.evaluate(() => window.__q), true);
    await page.waitForFunction(() => window.__st.calls > 0, null, { timeout: 12000 });
  });
  await step('an error of status stays in Changes until status works again; no "Nothing has changed", no Save, no repeat for a screen reader', async () => {
    await page.evaluate(() => {
      window.__n = 0; new MutationObserver(() => { window.__n++; }).observe(document.getElementById('status-err'), { childList: true, characterData: true, subtree: true });
      window.__st.fail = true; pollDue = 0;
    });
    await page.waitForSelector('#status-err:not([hidden])', { timeout: 15000 });
    assert.equal(await page.isVisible('#clean'), false, '"Nothing has changed" is shown with an error');
    assert.equal(await page.isVisible('#save'), false, 'Save is shown with an error');
    await nav('versions'); await nav('changes');
    assert.equal(await page.isVisible('#status-err'), true, 'the error went with the change of view');
    assert.equal(await page.isVisible('#clean'), false);
    await page.evaluate(() => { pollDue = 0; }); await sleep(9000); // at least two more polls
    assert(await page.evaluate(() => window.__n) <= 2, `the error text was set again: ${await page.evaluate(() => window.__n)} changes`);
    await page.evaluate(() => { window.__st.fail = false; pollDue = 0; });
    await page.waitForSelector('#status-err', { state: 'hidden', timeout: 15000 });
    assert.equal(await page.isVisible('#save'), true, 'Save did not come back');
  });
  await step('a folder whose status fails shows nothing of the folder before: footer, versions, branch, stashes', async () => {
    const B = Q + '2';
    rmSync(B, { recursive: true, force: true }); mkdirSync(B);
    cli(B, 'init', '.'); writeFileSync(path.join(B, 'b.txt'), 'only here\n'); cli(B, 'commit', '-m', 'Only in B');
    assert(await page.evaluate(() => document.querySelector('#timeline').textContent.includes('Second')), 'precondition: the versions of A are listed');
    await page.evaluate(() => { window.__st.fail = true; });
    await nav('home'); await page.fill('#path', B); await page.click('#open');
    await page.waitForFunction((d) => state.repo === d && document.querySelector('#timeline').textContent.includes('Only in B'), B, { timeout: 15000 });
    const r = await page.evaluate(() => ({ bar: document.querySelector('#bar-repo').textContent, tl: document.querySelector('#timeline').textContent, st: document.querySelectorAll('#stashes li').length }));
    assert.equal(r.bar, B, 'the footer names another folder');
    assert(!r.tl.includes('Second') && !r.tl.includes('Base'), 'a version of the folder before is listed');
    assert.equal(r.st, 0, 'stashes of the folder before are listed');
    await nav('changes');
    assert.equal(await page.isVisible('#status-err'), true, 'the status error is not shown');
    assert.equal(await page.isVisible('#save'), false, 'Save is shown with an error');
    await page.evaluate(() => { window.__st.fail = false; });
    await openFolder(Q);
    rmSync(B, { recursive: true, force: true });
  });
  await step('a versions request that fails: the error is shown, nothing of the folder before, no "No versions yet"', async () => {
    const B = Q + '2';
    rmSync(B, { recursive: true, force: true }); mkdirSync(B);
    cli(B, 'init', '.'); writeFileSync(path.join(B, 'b.txt'), 'only here\n'); cli(B, 'commit', '-m', 'Only in B');
    await page.evaluate(() => { window.__st.failGraph = true; });
    await nav('home'); await page.fill('#path', B); await page.click('#open');
    await page.waitForFunction((d) => state.repo === d && !document.querySelector('#error').hidden, B, { timeout: 15000 });
    assert((await page.textContent('#error')).includes('stub: graph failed'), 'the error is not shown');
    const r = await page.evaluate(() => ({ tl: document.querySelector('#timeline').textContent }));
    assert(!r.tl.includes('Second') && !r.tl.includes('Base'), 'a version of the folder before is listed');
    // the message stays in the list's own place when the user goes to another view and back, until a load works
    await nav('changes'); await nav('versions');
    const own = await page.evaluate(() => { const e = document.querySelector('#timeline-empty'); return { shown: !e.hidden, text: e.textContent }; });
    assert(own.shown && own.text.includes('stub: graph failed') && !own.text.includes('No versions yet'), `the list shows: ${JSON.stringify(own)}`);
    await page.evaluate(() => { window.__st.failGraph = false; document.querySelector('#error').hidden = true; return refresh(); });
    const ok = await page.evaluate(() => ({ hidden: document.querySelector('#timeline-empty').hidden, text: document.querySelector('#timeline-empty').textContent, rows: document.querySelector('#timeline').textContent }));
    assert(ok.hidden && ok.text.startsWith('No versions yet') && ok.rows.includes('Only in B'), `after a good load: ${JSON.stringify(ok)}`);
    await openFolder(Q);
    rmSync(B, { recursive: true, force: true });
  });
  await step('branches that cannot be read say so, not "no branches"; the next good load brings the list back', async () => {
    await nav('branches');
    await page.waitForFunction(() => document.querySelectorAll('#branches li').length > 0);
    await page.evaluate(() => { window.__st.failBranches = true; });
    await nav('changes'); await nav('branches');
    await page.waitForFunction(() => document.querySelector('#branches-empty').textContent.includes('stub: branches failed') && !document.querySelector('#branches-empty').hidden, null, { timeout: 10000 });
    assert.equal(await page.evaluate(() => document.querySelectorAll('#branches li').length), 0, 'the old list stays');
    await page.evaluate(() => { window.__st.failBranches = false; document.querySelector('#error').hidden = true; });
    await nav('changes'); await nav('branches');
    await page.waitForFunction(() => document.querySelectorAll('#branches li').length > 0 && document.querySelector('#branches-empty').hidden, null, { timeout: 10000 });
    await nav('changes');
  });
  await step('focus, scroll and the chosen file stay when the list changes from outside', async () => {
    for (let i = 10; i < 70; i++) wr(`f${i}.txt`, `file ${i}\n`);
    await page.waitForSelector('#status li:has-text("f69.txt")', { timeout: 15000 });
    await page.click('#status li button[data-path="f40.txt"]');
    await page.waitForSelector('#file-actions:not([hidden])');
    await page.focus('#status li button[data-path="f50.txt"]');
    await page.evaluate(() => scrollTo(0, 300));
    const before = await page.evaluate(() => ({ y: scrollY, n: document.querySelectorAll('#status li').length }));
    wr('f05.txt', 'a new one\n'); // sorts before every other file: the rows move
    await page.waitForFunction((n) => document.querySelectorAll('#status li').length === n + 1, before.n, { timeout: 15000 });
    const after = await page.evaluate(() => ({ y: scrollY, focus: document.activeElement?.dataset?.path, file: state.file, actions: !document.getElementById('file-actions').hidden }));
    assert.equal(after.focus, 'f50.txt', 'the focus was lost');
    assert(Math.abs(after.y - before.y) <= 1, `the scroll moved from ${before.y} to ${after.y}`);
    assert.equal(after.file, 'f40.txt'); assert(after.actions, 'the chosen file was lost');
    assert.equal(await page.textContent('#sr-live'), 'The list of changes was updated.', 'no polite message for the screen reader');
  });
  await step('focus goes to the next row when its row leaves the list, and to the title when the list is empty', async () => {
    rmSync(path.join(Q, 'f50.txt'));
    await page.waitForFunction(() => !document.querySelector('#status button[data-path="f50.txt"]'), null, { timeout: 15000 });
    assert.equal(await page.evaluate(() => document.activeElement?.dataset?.path), 'f51.txt');
    for (const f of readdirSync(Q).filter((n) => /^f\d+\.txt$/.test(n))) rmSync(path.join(Q, f));
    await page.waitForSelector('#clean:not([hidden])', { timeout: 15000 });
    assert.equal(await page.evaluate(() => document.activeElement?.id), 'h-status');
  });
  await step('a long request: the polls make no second call and none while a step runs', async () => {
    await page.evaluate(() => { window.__st.per = {}; window.__st.delayCmd = { unfinished: 8000 }; });
    // a timer tick every 3 s; the first call takes 8 s: wait for it to start, then look while it is still running
    await page.waitForFunction(() => (window.__st.per.unfinished || 0) >= 1, null, { timeout: 8000 });
    await sleep(5000);
    assert.equal(await page.evaluate(() => window.__st.per.unfinished || 0), 1, 'a second "unfinished" call while the first was running');
    await sleep(7000); // it has ended; the timer may ask again after that
    await page.evaluate(() => { window.__st.delayCmd = {}; window.__st.per = {}; window.__long = act('long', () => new Promise((r) => setTimeout(r, 8000))); });
    await sleep(7000);
    const during = await page.evaluate(() => ({ u: window.__st.per.unfinished || 0, s: window.__st.per.status || 0, a: window.__st.per.autosave_status || 0 }));
    assert.deepEqual(during, { u: 0, s: 0, a: 0 }, 'a poll ran while a step was running');
    await page.evaluate(() => window.__long); await sleep(500);
  });
  await step('an old answer of the poll does not paint over the result of refresh()', async () => {
    await page.evaluate(() => { pollDue = 0; });
    wr('x1.txt', 'x\n');
    await page.evaluate(() => { window.__st.calls = 0; window.__st.once = 4000; });
    await page.waitForFunction(() => window.__st.calls >= 1, null, { timeout: 8000 }); // the poll has seen x1.txt, its answer is held
    rmSync(path.join(Q, 'x1.txt'));
    await page.evaluate(() => refresh());
    await page.waitForSelector('#clean:not([hidden])');
    await sleep(5000); // the held answer arrives
    assert.equal(await page.locator('#status li:has-text("x1.txt")').count(), 0, 'the old list was painted');
    assert.equal(await page.isVisible('#clean'), true);
  });
  await step('closing the window during a write waits for the write', async () => {
    // a big file makes the save take a few seconds
    const fd = openSync(path.join(Q, 'big.bin'), 'w');
    for (let i = 0; i < 500; i++) writeSync(fd, randomBytes(1 << 20));
    closeSync(fd);
    await openFolder(Q); await nav('changes');
    await page.waitForSelector('#status li:has-text("big.bin")', { timeout: 15000 });
    await page.click('#save'); await page.fill('#msg', 'Big save');
    await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => document.querySelector('button.busy'), null, { timeout: 8000 });
    execFileSync('powershell', ['-NoProfile', '-Command', `(Get-Process -Id ${app.pid}).CloseMainWindow() | Out-Null`]);
    await sleep(1500);
    const alive = () => { try { process.kill(app.pid, 0); return true; } catch { return false; } };
    assert.equal(alive(), true, 'the window closed in the middle of the write');
    assert((await page.textContent('#closing-note')).includes('finishing a step'), `no text while waiting: ${await page.textContent('#closing-note')}`);
    const note = await page.evaluate(() => {
      const e = document.getElementById('closing-note'), r = e.getBoundingClientRect(), c = getComputedStyle(e);
      const lum = (s) => { const v = s.match(/[\d.]+/g).slice(0, 3).map(Number).map((x) => { x /= 255; return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4; }); return 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]; };
      const a = lum(c.color), b = lum(c.backgroundColor);
      return { fixed: c.position === 'fixed', inside: r.top >= 0 && r.bottom <= innerHeight, ratio: (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) };
    });
    assert(note.fixed && note.inside, `the note is not in a fixed place in view: ${JSON.stringify(note)}`);
    assert(note.ratio >= 4.5, `contrast of the note is ${note.ratio}`);
    for (let i = 0; i < 120 && alive(); i++) await sleep(500);
    assert.equal(alive(), false, 'the window did not close after the write');
    assert(cli(Q, 'log').includes('Big save'), 'the save is not complete');
    assert(JSON.parse(cli(Q, 'status', '--json')).clean, 'the folder is not clean');
    await browser.close().catch(() => {}); page = null; await kill();
    await start();
    await openFolder(Q);
    assert.equal(await page.isHidden('#recover-banner'), true, 'an unfinished change is shown at the next start');
  });
  // The release build has no slow switch: this step needs a debug build of Alfred (ALFRED_DEBUG_EXE), where a step
  // can be made slow (the save) with BUTLER_ALFRED_TEST_SLOW_WRITE_MS. A step of 20 s is shut with a second close after 10 s.
  if (process.env.ALFRED_DEBUG_EXE) await step('a second close after 10 s ends a long step; the folder is whole after the restart', async () => {
    await browser.close().catch(() => {}); page = null; await kill();
    rmSync(path.join(Q, 'big.bin'), { force: true }); // the debug build would hash 500 MB very slowly
    writeFileSync(path.join(Q, 'slow.txt'), 'slow\n');
    await start(process.env.ALFRED_DEBUG_EXE, { BUTLER_ALFRED_TEST_SLOW_WRITE_MS: '25000' });
    await openFolder(Q); await nav('changes');
    await page.waitForSelector('#status li:has-text("slow.txt")', { timeout: 15000 });
    await page.click('#save'); await page.fill('#msg', 'Slow save');
    await page.click('#commit-form button[value="ok"]');
    await page.waitForFunction(() => document.querySelector('button.busy'), null, { timeout: 8000 });
    const alive = () => { try { process.kill(app.pid, 0); return true; } catch { return false; } };
    const close = () => execFileSync('powershell', ['-NoProfile', '-Command', `(Get-Process -Id ${app.pid}).CloseMainWindow() | Out-Null`]);
    close(); await sleep(1500);
    assert.equal(alive(), true, 'the first close did not wait');
    await sleep(2500); close(); await sleep(1000);
    assert.equal(alive(), true, 'a second close before 10 s must still wait');
    await sleep(8000); close();
    for (let i = 0; i < 20 && alive(); i++) await sleep(500);
    assert.equal(alive(), false, 'the second close after 10 s did not end Alfred');
    await browser.close().catch(() => {}); page = null; await kill();
    await start();
    await openFolder(Q);
    const st = JSON.parse(cli(Q, 'status', '--json'));
    const saved = cli(Q, 'log').includes('Slow save');
    const offered = await page.isVisible('#recover-banner');
    assert(saved ? st.clean : true, 'saved but the folder is not clean');
    assert(saved || offered || !st.clean, 'neither saved, nor changes kept, nor recovery offered');
    assert(cli(Q, 'fsck').length >= 0 && !/error|corrupt/i.test(cli(Q, 'fsck')), 'fsck is not clean');
  });
  console.log('PICTURES ' + shots);
  console.log(results.map((r) => r.join('  ')).join('\n'));
} catch (e) {
  console.log(results.map((r) => r.join('  ')).join('\n'));
  console.error(e);
  process.exitCode = 1;
} finally {
  await browser?.close().catch(() => {});
  await kill();
  rmSync(Q, { recursive: true, force: true });
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
