// SPEC-011 AC-7, AC-8 (T-6): Project care in Settings: the check (good, and with a damaged object), free disk space (trial, the
// question, the real run; absent in clinical, greyed in a merge), the Git export and the RO-Crate export of a version
// (also refused folders), compared with the exports of `butler` byte for byte. Synthetic data only. Port 9236.
// Drives Alfred over CDP with a throw-away profile (ALFRED_DEBUG_EXE, else ALFRED_EXE). Needs butler.exe (BUTLER_EXE) and git.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, readdirSync, rmSync, existsSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_DEBUG_EXE || process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const butler = process.env.BUTLER_EXE || path.resolve(here, '../../../../target/release/butler.exe');
const demo = process.env.ALFRED_CARE_DEMO || 'C:\\demo\\care';
const out = `${demo}-out`, clin = `${demo}-clinical`;
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-care-'));
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\n');
const env = { ...process.env, BUTLER_USER_CONFIG: userCfg };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const cli = (cwd, ...a) => execFileSync(butler, a, { cwd, env, stdio: 'pipe' }).toString();
const git = (cwd, ...a) => execFileSync('git', a, { cwd, stdio: 'pipe' }).toString();
const file = (...p) => path.join(demo, ...p);
const all = (d, base = d) => readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? all(path.join(d, e.name), base) : [path.relative(base, path.join(d, e.name))])).sort();

for (const d of [demo, out, clin]) rmSync(d, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
for (const d of [demo, clin]) {
  mkdirSync(path.join(d, 'sub'), { recursive: true });
  writeFileSync(path.join(d, 'a.txt'), 'one\n');
  writeFileSync(path.join(d, 'sub', 'b.txt'), 'bee\n');
  cli(d, 'init', '.'); cli(d, 'commit', '-m', 'First version');
  writeFileSync(path.join(d, 'a.txt'), 'two\n');
  writeFileSync(path.join(d, 'big.bin'), Buffer.alloc(1_300_000, 7)); // above the Git LFS threshold
  cli(d, 'commit', '-m', 'Second version');
}
cli(demo, 'milestone', 'm1', '-m', 'A milestone');
cli(clin, 'config', 'set', 'profile.name', 'clinical');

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
const text = (id) => page.textContent(`#${id}`);
const settings = async () => { await page.click('#nav button[data-view="settings"]'); await page.waitForSelector('#v-settings:not([hidden])'); await page.waitForFunction(() => document.getElementById('care-norepo').hidden, null, { timeout: 15000 }); await page.waitForFunction(() => !document.getElementById('care-quick').disabled, null, { timeout: 15000 }); };
const openProject = async (p) => { await page.click('#nav button[data-view="home"]'); await page.fill('#path', p); await page.click('#open'); await page.waitForFunction((x) => (document.getElementById('bar-repo').textContent.split(/[\\/]/).pop() || '').toLowerCase() === x, p.split(/[\\/]/).pop().toLowerCase(), { timeout: 15000 }); await page.waitForSelector('section[data-view="changes"]:not([hidden])'); };
const stub = (answers) => page.evaluate((a) => {
  window.__q = []; window.__ans = a.slice();
  window.confirm = async (t) => { window.__q.push(t); await new Promise((r) => setTimeout(r, 150)); return window.__ans.length ? window.__ans.shift() : true; };
}, answers);
const asked = () => page.evaluate(() => window.__q);
const pickFolder = (p) => page.evaluate((x) => { window.__TAURI__.dialog.open = async () => x; }, p);
const idle = () => page.waitForFunction(() => document.getElementById('care-working').textContent === '', null, { timeout: 120000 });
const errorText = async () => { await page.waitForFunction(() => !document.getElementById('error').hidden, null, { timeout: 15000 }); return text('error'); };
const noError = () => page.evaluate(() => { document.getElementById('error').hidden = true; });

try {
  app = spawn(exe, [], { stdio: 'ignore', env: { ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9236', WEBVIEW2_USER_DATA_FOLDER: profile } });
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9236'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  await page.setViewportSize({ width: 1100, height: 1000 });
  await page.waitForSelector('#v-home:not([hidden])');

  // no folder open: the part says so and does nothing
  await page.click('#nav button[data-view="settings"]');
  await page.waitForSelector('#v-settings:not([hidden])');
  await page.waitForFunction(() => !document.getElementById('care-norepo').hidden, null, { timeout: 15000 });
  for (const id of ['care-quick', 'care-full', 'care-gc-go', 'care-git-go']) assert.equal(await page.isDisabled(`#${id}`), true, id);

  await openProject(demo);
  await settings();
  assert.match(await text('care-card'), /None of this changes your project files/);

  // ---- the check: good, with the keyboard and with the mouse -------------------------------------------------------------
  await page.click('#care-quick');
  await page.waitForFunction(() => /All good/.test(document.getElementById('care-check-result').textContent), null, { timeout: 60000 });
  assert.equal(await page.isHidden('#care-check-help'), true);
  await page.click('#care-full');
  await page.waitForFunction(() => /All good\. \d+ stored items/.test(document.getElementById('care-check-result').textContent), null, { timeout: 120000 });

  // a second press does nothing: one request for two presses, and the window says what runs
  const n = await page.evaluate(async () => {
    const el = document.getElementById('care-working'), res = document.getElementById('care-check-result'); let calls = 0;
    const ob = new MutationObserver((l) => { calls += l.length; }); // each finished check writes its result once
    ob.observe(res, { childList: true });
    document.getElementById('care-full').click(); document.getElementById('care-quick').click();
    const said = el.textContent;
    await new Promise((r) => setTimeout(r, 4000));
    ob.disconnect();
    return { calls, said };
  });
  assert.equal(n.calls, 1, `two presses, one check ${JSON.stringify(n)}`);
  assert.match(n.said, /Full check: working for \d+ s/);
  await idle();

  // ---- a damaged object: the check says so and what to do; it changes nothing --------------------------------------------
  const loose = path.join(demo, '.butler', 'objects', 'loose');
  const objs = all(loose).map((f) => path.join(loose, f));
  assert(objs.length > 3, 'loose objects');
  const victim = objs.find((f) => statSync(f).size < 1000); // a small object, not the big file
  const keep = readFileSync(victim);
  rmSync(victim);
  const before = all(path.join(demo, '.butler')).join('|');
  await page.click('#care-quick');
  await page.waitForFunction(() => /problem\(s\) found/.test(document.getElementById('care-check-result').textContent), null, { timeout: 60000 });
  assert((await page.locator('#care-check-list li').count()) >= 1);
  assert.equal(await page.isVisible('#care-check-help'), true);
  assert.match(await text('care-check-help'), /do not delete anything[\s\S]*shared folder[\s\S]*Problems/);
  await page.click('#care-full');
  await page.waitForFunction(() => /problem\(s\) found/.test(document.getElementById('care-check-result').textContent) && !document.getElementById('care-working').textContent, null, { timeout: 120000 });
  assert.equal(all(path.join(demo, '.butler')).join('|'), before, 'a check changes nothing');
  writeFileSync(victim, keep); // put the object back
  await page.click('#care-quick');
  await page.waitForFunction(() => /All good/.test(document.getElementById('care-check-result').textContent), null, { timeout: 60000 });
  assert.equal(await page.locator('#care-check-list li').count(), 0, 'the list is gone with the damage');

  // ---- free disk space: trial first, the question, the real run ---------------------------------------------------------
  const packs = () => (existsSync(path.join(demo, '.butler', 'objects', 'packs')) ? readdirSync(path.join(demo, '.butler', 'objects', 'packs')).length : 0);
  const files = () => `${readFileSync(file('a.txt'))}|${readFileSync(file('sub', 'b.txt'))}|${statSync(file('big.bin')).size}`;
  const mine0 = files();
  await stub([false, true]);
  await page.click('#care-gc-go');
  await page.waitForFunction(() => window.__q.length === 1 && window.__ans.length === 1, null, { timeout: 60000 });
  await idle(); await sleep(400); // the answer "no" is given
  let q = (await asked())[0];
  assert.match(q, /^Trial run, nothing was changed\. The project store is [\d.]+ \w+ now\. A real run would pack \d+ single stored items/);
  assert.match(q, /What can be lost for good[\s\S]*deleted[\s\S]*14 days[\s\S]*another program/);
  assert.match(q, /Free disk space now\?/);
  assert.match(await text('care-gc-result'), /^Trial run, nothing was changed/);
  assert.equal(await page.isVisible('#care-gc-lost'), true);
  assert.equal(packs(), 0, 'no is no: nothing was packed');
  const trial = (await text('care-gc-result')).match(/pack (\d+) single stored items into one file, delete (\d+) single copies .* delete (\d+) items/).slice(1).map(Number);
  // Keep the real run and add deterministic retention diagnostics to its result.
  await page.evaluate(() => {
    const old = window.__TAURI__, inv = old.core.invoke.bind(old.core);
    window.__TAURI__ = { ...old, dialog: old.dialog, core: { ...old.core, invoke: async (c, x) => {
      const result = await inv(c, x);
      if (x?.cmd === 'care_gc_run') {
        result.retention.note = 'Could not read a shared folder.';
        result.retention.warnings.push(result.retention.note, 'Could not finish one chain.');
        window.__TAURI__ = old;
      }
      return result;
    } } };
  });
  await page.click('#care-gc-go');
  await page.waitForFunction(() => /^Done\./.test(document.getElementById('care-gc-result').textContent), null, { timeout: 120000 });
  const done = await text('care-gc-result');
  assert.equal(done.split('Could not read a shared folder.').length, 2);
  assert.match(done, /Could not finish one chain\./);
  assert.match(done, /Packed (\d+), deleted (\d+) single copies that were packed already, deleted (\d+) items that nothing held/);
  assert.deepEqual(done.match(/Packed (\d+), deleted (\d+) single copies that were packed already, deleted (\d+) items/).slice(1).map(Number), trial, 'the real run agrees with the trial');
  assert.match(done, /The numbers are the same as in the trial run\./);
  assert.match(done, /project store was [\d.]+ \w+, now [\d.]+ \w+/);
  assert((await asked()).length === 2 && /Free disk space now\?/.test((await asked())[1]));
  assert(packs() > 0, 'packed');
  assert.equal(files(), mine0, 'the project files are untouched');
  cli(demo, 'fsck', '--full');

  // ---- the exports: refused folders, then the two results against `butler` --------------------------------------------
  const inside = file('inner-export');
  const full = path.join(out, 'full'); mkdirSync(full); writeFileSync(path.join(full, 'x.txt'), 'x');
  await page.fill('#care-git-to', '');
  await page.click('#care-git-go');
  assert.match(await text('care-git-result'), /Choose a folder first/);
  await noError();
  for (const [to, want] of [[demo, /project or a folder inside it/], [inside, /project or a folder inside it/], [full, /not empty/], [path.join(demo, 'a.txt'), /project or a folder inside it/], [`${out}\\x\\..\\y`, /\.\./], ['relative', /full path|absolute/i]]) {
    await page.fill('#care-git-to', to);
    await page.click('#care-git-go');
    assert.match(await errorText(), want, `refused: ${to}`);
    await noError(); await idle();
  }
  writeFileSync(path.join(out, 'afile'), 'x');
  await page.fill('#care-git-to', path.join(out, 'afile')); await page.click('#care-git-go');
  assert.match(await errorText(), /file, not a folder/); await noError();
  assert(!existsSync(inside), 'a refused export makes nothing');

  const gitA = path.join(out, 'alfred-git'), gitB = path.join(out, 'butler-git');
  await page.fill('#care-git-to', gitA);
  await page.click('#care-git-go');
  await page.waitForFunction(() => /^Git repository made in/.test(document.getElementById('care-git-result').textContent), null, { timeout: 120000 });
  assert.match(await text('care-git-result'), /2 versions, 1 branch\(es\), 1 name\(s\), 1 large file\(s\) as small notes that point to them \(LFS\)/);
  cli(demo, 'export', 'git', gitB);
  assert.equal(git(gitA, 'for-each-ref'), git(gitB, 'for-each-ref'), 'same branches, names and commit ids');
  assert.equal(git(gitA, 'log', '--all', '--format=%H %an %ae %at %s'), git(gitB, 'log', '--all', '--format=%H %an %ae %at %s'));
  assert.equal(git(gitA, 'ls-tree', '-r', 'main'), git(gitB, 'ls-tree', '-r', 'main'));
  const lfsA = all(path.join(gitA, '.git', 'lfs')), lfsB = all(path.join(gitB, '.git', 'lfs'));
  assert.deepEqual(lfsA, lfsB); assert(lfsA.length >= 1);
  for (const f of lfsA) assert(readFileSync(path.join(gitA, '.git', 'lfs', f)).equals(readFileSync(path.join(gitB, '.git', 'lfs', f))), `LFS ${f}`);
  assert.match(await text('notice'), /Git repository made/);
  await page.click('#care-git-go'); // the folder has files now
  assert.match(await errorText(), /not empty/); await noError();

  // the research package of one version: its Actions list
  await page.click('#nav button[data-view="versions"]');
  await page.locator('#timeline li > button', { hasText: 'Second version' }).first().click();
  await page.waitForFunction(() => document.getElementById('selected').textContent === 'Second version' && !document.getElementById('v-actions').disabled, null, { timeout: 15000 });
  const crateA = path.join(out, 'alfred-crate'), crateB = path.join(out, 'butler-crate');
  await pickFolder(full);
  await page.click('#v-actions'); await page.waitForSelector('#ctx:not([hidden])');
  const entries = await page.locator('#ctx button').allTextContents();
  assert(entries.includes('Export as a research package (RO-Crate)'), entries.join('|'));
  await page.click('#ctx button:has-text("RO-Crate")');
  assert.match(await errorText(), /not empty/, 'a folder with files is refused'); await noError();
  assert.equal(await page.evaluate(() => document.activeElement.id), 'v-actions', 'the focus goes back');
  await pickFolder(crateA);
  // Read the status at the request boundary, even when the export takes less than a frame.
  await page.evaluate(() => {
    const old = window.__TAURI__, inv = old.core.invoke.bind(old.core);
    window.__TAURI__ = { ...old, dialog: old.dialog, core: { ...old.core, invoke: (c, x) => {
      if (x?.cmd === 'care_export_crate') {
        const status = document.querySelector('section[data-view="versions"] #crate-working');
        window.__crateProgress = status?.getClientRects().length ? status.textContent : '';
      }
      return inv(c, x);
    } } };
  });
  await page.click('#v-actions'); await page.waitForSelector('#ctx:not([hidden])');
  await page.click('#ctx button:has-text("RO-Crate")');
  await page.waitForFunction(() => /Research package made in/.test(document.getElementById('notice').textContent), null, { timeout: 120000 });
  assert.match(await text('notice'), new RegExp(`${crateA.replace(/[\\.]/g, '\\$&')}: |in ${crateA.replace(/[\\.]/g, '\\$&')}`));
  assert.match(await page.evaluate(() => window.__crateProgress), /Research package: working for \d+ s/);
  assert.equal(await text('crate-working'), '');
  cli(demo, 'export', 'rocrate', 'HEAD', '--to', crateB);
  assert.deepEqual(all(crateA), all(crateB));
  for (const f of all(crateA)) assert(readFileSync(path.join(crateA, f)).equals(readFileSync(path.join(crateB, f))), `crate ${f}`);

  // ---- the clinical profile: no free space section, the check still works ------------------------------------------------
  await openProject(clin);
  await settings();
  await page.waitForFunction(() => document.getElementById('care-gc-go').disabled, null, { timeout: 15000 });
  assert.equal(await page.isHidden('#care-gc'), true);
  assert.equal(await page.getByRole('button', { name: 'Free disk space' }).count(), 0);
  await page.click('#care-quick');
  await page.waitForFunction(() => /All good/.test(document.getElementById('care-check-result').textContent), null, { timeout: 60000 });
  assert.equal(await text('care-gc-result'), '', 'the result of the other project is gone');

  // ---- a merge that is not finished: greyed with the reason ----------------------------------------------------------------
  const firstId = JSON.parse(cli(demo, '--json', 'log')).commits.at(-1).id;
  cli(demo, 'branch', 'create', 'side', '--rev', firstId); cli(demo, 'switch', 'side');
  writeFileSync(file('a.txt'), 'side\n'); cli(demo, 'commit', '-m', 'Side');
  cli(demo, 'switch', 'main');
  try { cli(demo, 'merge', 'side'); } catch { /* conflicts end with an exit code */ }
  await openProject(demo);
  await settings();
  await page.waitForFunction(() => /merge is not finished/.test(document.getElementById('care-gc-off').textContent), null, { timeout: 15000 });
  assert.equal(await page.isVisible('#care-gc'), true);
  assert.equal(await page.isDisabled('#care-gc-go'), true);
  assert.equal(await page.getAttribute('#care-gc-go', 'aria-describedby'), 'care-gc-off');
  assert.equal(await text('care-gc-result'), '');

  console.log('PASS care (AC-7, AC-8)');
} catch (e) {
  await page?.screenshot({ path: path.join(process.env.ALFRED_IMG || tmpdir(), 'care-fail.png') }).catch(() => {});
  console.error('STATE', await page?.evaluate(() => [`active=${document.activeElement?.id} disabled=${document.getElementById('care-quick').disabled} onclick=${typeof document.getElementById('care-quick').onclick}`, 'error', 'care-working', 'care-check-result', 'care-gc-result', 'care-git-result', 'notice'].map((i) => i.startsWith('active') ? i : `${i}: ${document.getElementById(i)?.textContent}`).join('\n')).catch(() => '?'));
  throw e;
} finally {
  await browser?.close().catch(() => {});
  await kill();
  for (const d of [demo, out, clin]) rmSync(d, { recursive: true, force: true });
}
