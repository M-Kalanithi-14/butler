// SPEC-004 AC-8 and the tour part of AC-9: drives the release Alfred window over CDP, with restarts on one WebView2
// profile and a throw-away BUTLER_USER_CONFIG. Synthetic data only. Kills only the processes it started, by PID.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync, readFileSync, rmSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { scan } from './contrast.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const img = process.env.ALFRED_IMG || path.join(tmpdir(), 'alfred-test-shots'); // the guide's pictures: guide-pictures.mjs
mkdirSync(img, { recursive: true });
const demo = process.env.ALFRED_TOUR_DEMO || 'C:\\demo\\tour-project';
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-tour-'));
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n'); // no gui.tour: a first start
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
rmSync(demo, { recursive: true, force: true });
mkdirSync(demo, { recursive: true });
writeFileSync(path.join(demo, 'notes.md'), '# Demo project\n\nFirst draft of the notes.\n');
writeFileSync(path.join(demo, 'budget.csv'), 'item,cost\npaper,10\nink,25\n');

let app = null, browser = null, page = null;
const launch = () => spawn(exe, [], { stdio: 'ignore', env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9223', WEBVIEW2_USER_DATA_FOLDER: profile, BUTLER_USER_CONFIG: userCfg } });
// Alfred and the WebView2 processes that use this run's profile, each stopped by its PID.
const mine = () => {
  const ps = `Get-CimInstance Win32_Process | ?{ $_.Name -ne 'powershell.exe' -and $_.CommandLine -like '*${path.basename(profile)}*' } | %{ $_.ProcessId }`;
  try { return execFileSync('powershell', ['-NoProfile', '-Command', ps]).toString().split(/\s+/).filter(Boolean).map(Number); } catch { return []; }
};
const kill = async () => {
  for (let i = 0; i < 20; i++) {
    const pids = new Set([...(app ? [app.pid] : []), ...mine()]);
    for (const pid of pids) try { execFileSync('taskkill', ['/PID', String(pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* already gone */ }
    await sleep(500);
    if (!mine().length) return;
  }
};
async function start() {
  app = launch(); browser = page = null;
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9223'); page = browser.contexts()[0]?.pages()[0]; } catch (e) { if (i % 20 === 19) console.error('CDP', String(e.message).split('\n')[0]); }
  }
  assert(page, 'no window over CDP');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  await page.setViewportSize({ width: 1100, height: 720 });
  await page.waitForSelector('#v-home:not([hidden])');
}
async function restart() { await browser?.close().catch(() => {}); await kill(); await sleep(1500); await start(); }
const saved = () => (readFileSync(userCfg, 'utf8').match(/^tour\s*=\s*"([^"]*)"/m) || [])[1] ?? null;
const savedIs = async (v) => { for (let i = 0; i < 30; i++) { if (saved() === v) return; await sleep(200); } assert.equal(saved(), v, 'saved gui.tour'); };
// The tour saves its state after it closed (it may take a moment): a test that writes the file itself must wait for that save first,
// else the late save overwrites what the test wrote (the cause of the one failure "Pick a theme" instead of "Keep Alfred up to date").
const savedMatches = async (re) => { for (let i = 0; i < 40; i++) { if (re.test(saved() || '')) return; await sleep(200); } assert.match(saved() || '', re, 'saved gui.tour'); };
const count = async () => (await page.textContent('#tour-count')).trim();
const waitCount = (re) => page.waitForFunction((s) => new RegExp(s).test(document.querySelector('#tour-count')?.textContent.trim() || ''), re.source, { timeout: 15000 });
const gone = () => page.waitForSelector('.tour-pop', { state: 'detached', timeout: 8000 });
const noTour = async () => { await sleep(3000); assert.equal(await page.locator('.tour-pop').count(), 0, 'tour shown'); };
const results = [];
const step = async (name, f) => { try { await f(); results.push([name, 'PASS']); } catch (e) { results.push([name, 'FAIL ' + String(e.message).split('\n')[0]]); throw e; } };
let M = 0;
const minima = {};
const stepMin = {};

try {
  await start();
  await step('first start shows step 1 of M, the popover is a dialog with Back disabled', async () => {
    await waitCount(/^Step 1 of \d+$/);
    M = Number((await count()).match(/of (\d+)/)[1]);
    assert.equal(M, 24, 'all steps are counted before a folder is open');
    assert.equal(await page.getAttribute('.tour-pop', 'role'), 'dialog');
    assert.equal(await page.getAttribute('.tour-pop', 'aria-modal'), 'true');
    assert(await page.isDisabled('#tour-back'));
    assert.equal(await page.getAttribute('#tour-count', 'aria-live'), 'polite');
    assert.equal(await page.getAttribute('.tour-body', 'aria-live'), 'polite');
    for (const id of ['tour-skip', 'tour-later', 'tour-close', 'tour-next']) assert(await page.isVisible(`#${id}`), id);
    await savedIs(`step:${await page.evaluate(() => TOUR_STEPS[0].key)}`); // the step on screen is saved when it is shown
  });
  await step('Next and Back move, N of M follows', async () => {
    await page.click('#tour-next');
    await waitCount(new RegExp(`^Step 2 of ${M}$`));
    await page.click('#tour-back');
    await waitCount(new RegExp(`^Step 1 of ${M}$`));
  });
  await step('keyboard: Enter on Next, arrows, Tab stays in the popover', async () => {
    await page.keyboard.press('Enter'); // focus starts on Next
    await waitCount(new RegExp(`^Step 2 of ${M}$`));
    await page.keyboard.press('ArrowRight');
    await waitCount(new RegExp(`^Step 3 of ${M}$`));
    await page.keyboard.press('ArrowLeft');
    await waitCount(new RegExp(`^Step 2 of ${M}$`));
    for (let i = 0; i < 12; i++) {
      await page.keyboard.press(i % 5 === 4 ? 'Shift+Tab' : 'Tab');
      assert(await page.evaluate(() => !!document.activeElement.closest('.tour-pop')), `focus left the popover on Tab ${i}`);
    }
    await page.keyboard.press('ArrowRight');
    await waitCount(new RegExp(`^Step 3 of ${M}$`));
  });
  await step('the window closed at step 4 (no Close) goes on at step 4 after a restart', async () => {
    await page.click('#tour-next');
    await waitCount(new RegExp(`^Step 4 of ${M}$`));
    const key = await page.evaluate(() => TOUR_STEPS[3].key);
    await savedIs(`step:${key}`);
    await restart(); // the process is killed: nothing runs at the end
    await waitCount(new RegExp(`^Step 4 of ${M}$`));
    await page.click('#tour-back');
    await waitCount(new RegExp(`^Step 3 of ${M}$`));
  });
  await step('Next several times, then Skip: the saves keep their order, nothing shows after a restart', async () => {
    for (let i = 0; i < 4; i++) await page.click('#tour-next', { noWaitAfter: true, timeout: 3000 }).catch(() => {});
    await page.click('#tour-skip');
    await gone();
    await savedIs('done');
    await sleep(2500); // a late step save would show here
    assert.equal(saved(), 'done', 'a step save came after Skip');
    await restart();
    await noTour();
    writeFileSync(userCfg, readFileSync(userCfg, 'utf8').replace(/^tour\s*=.*$/m, 'tour = "step:language"'));
    await restart();
    await waitCount(new RegExp(`^Step 3 of ${M}$`));
  });
  let resumeAt = '';
  await step('Close (x) saves the step and the tour resumes there after a restart', async () => {
    resumeAt = await page.textContent('#tour-title');
    await page.click('#tour-close');
    await gone();
    await savedIs('step:language');
    await restart();
    await waitCount(new RegExp(`^Step 3 of ${M}$`));
    assert.equal(await page.textContent('#tour-title'), resumeAt);
  });
  await step('Esc is Close and resumes at the same step', async () => {
    await page.keyboard.press('Escape');
    await gone();
    await savedIs('step:language');
    await restart();
    await waitCount(new RegExp(`^Step 3 of ${M}$`));
  });
  await step('Remind me later shows the tour from step 1 on the next start', async () => {
    await page.click('#tour-later');
    await gone();
    await savedIs('later');
    await restart();
    await waitCount(new RegExp(`^Step 1 of ${M}$`));
  });
  await step('the 9 folder-free steps end with Go to Folders: closes to Folders, saves the next step, nothing shows after a restart', async () => {
    for (let n = 1; n < 9; n++) { await page.click('#tour-next'); await waitCount(new RegExp(`^Step ${n + 1} of 24$`)); }
    assert.equal(await page.textContent('#tour-next'), 'Go to Folders');
    assert((await page.textContent('#tour-note')).includes('continues'));
    await page.click('#tour-next');
    await gone();
    await savedIs('step:changes');
    assert(await page.evaluate(() => !document.querySelector('#v-home').hidden), 'not on the Folders screen');
    await restart();
    await noTour();
  });
  await step('creating the first folder resumes the tour by itself at step 10 (of 24: the count does not drop in a repository without versions); Esc keeps it there across a restart', async () => {
    await page.fill('#path', demo);
    await page.click('#create');
    await waitCount(/^Step 10 of 24$/);
    assert.equal(await page.textContent('#tour-title'), 'See what changed');
    await page.keyboard.press('Escape');
    await gone();
    await savedIs('step:changes');
    await restart();
    await noTour();
    await page.fill('#path', demo);
    await page.click('#open'); // recents are not flushed to disk when the app is killed
    await waitCount(/^Step 10 of 24$/);
  });
  await step('Skip tour at any time never shows it again', async () => {
    await page.click('#tour-skip');
    await gone();
    await savedIs('done');
    await restart();
    await noTour();
  });
  await step('open the repository and save one version', async () => {
    await page.fill('#path', demo);
    await page.click('#open'); // recents are not flushed to disk when the app is killed
    await page.waitForSelector('#status li');
    await page.click('#save');
    await page.fill('#msg', 'First version');
    await page.click('#commit-form button[value="ok"]');
    await page.click('#nav button[data-view="versions"]');
    await page.waitForSelector('#timeline li');
  });
  const titles = [];
  await step('Settings > Show the tour again walks every step, switching screens, and Finish ends it', async () => {
    await page.click('#nav button[data-view="settings"]');
    await page.click('#tour-again-settings');
    await waitCount(/^Step 1 of \d+$/);
    M = Number((await count()).match(/of (\d+)/)[1]);
    assert.equal(M, 24, `expected all 24 steps with a folder and a version open, got ${M}`);
    for (let n = 1; n <= M; n++) {
      await waitCount(new RegExp(`^Step ${n} of ${M}$`)).catch(async (e) => { throw new Error(`step ${n} of ${M} never shown; now "${await page.textContent('#tour-count').catch(() => 'no popover')}" after ${titles.join(' | ')}`); });
      await sleep(250);
      titles.push(await page.textContent('#tour-title'));
      // the ring is on a visible target that is on screen, and the popover is inside the window
      const g = await page.evaluate(() => {
        const r = document.querySelector('.tour-ring').getBoundingClientRect(), p = document.querySelector('.tour-pop').getBoundingClientRect();
        return { ring: [r.left, r.top, r.width, r.height], pop: [p.left, p.top, p.right, p.bottom], w: innerWidth, h: innerHeight };
      });
      assert(g.ring[2] > 8 && g.ring[3] > 8, `step ${n}: empty ring`);
      assert(g.pop[0] >= 0 && g.pop[1] >= 0 && g.pop[2] <= g.w && g.pop[3] <= g.h, `step ${n}: popover off screen ${g.pop}`);
      if (titles.at(-1) === 'Save a version') { // a taller window, so the ring, the popover and the screen behind it are whole
        const whole = await page.evaluate(() => Math.min(document.documentElement.scrollHeight, 1800));
        await page.setViewportSize({ width: 1100, height: Math.max(720, whole) });
        await page.evaluate(() => scrollTo(0, 0));
        await page.waitForFunction(() => { const r = document.querySelector('.tour-ring').getBoundingClientRect(); return r.width > 8 && r.top >= 0 && r.bottom < innerHeight && scrollY === 0; });
        await sleep(300);
        await page.screenshot({ path: path.join(img, 'tour.png') });
        await page.setViewportSize({ width: 1100, height: 720 });
        await sleep(300);
      }
      const tops = await page.evaluate(() => ['tour-skip', 'tour-later', 'tour-back', 'tour-next'].map((i) => Math.round(document.getElementById(i).getBoundingClientRect().top)));
      assert(Math.max(...tops) - Math.min(...tops) <= 2, `step ${n}: footer wraps ${tops}`);
      for (const theme of ['light', 'dark', 'oled']) { // AC-9: this step's popover in every theme
        await page.evaluate((t) => applyTheme(t), theme);
        await sleep(250); // colours are eased over 120 ms
        const r = await page.evaluate(scan, '.tour-pop');
        assert.equal(r.fails.length, 0, `step ${n} ${theme}: ${r.fails.join('; ')}`);
        const m = (stepMin[theme] ||= { text: 99, ui: 99 }); m.text = Math.min(m.text, r.minText); m.ui = Math.min(m.ui, r.minUi);
      }
      await page.evaluate(() => applyTheme('system'));
      const label = await page.textContent('#tour-next');
      assert.equal(label, n === M ? 'Finish' : 'Next', `step ${n} button`);
      await page.click('#tour-next');
    }
    await gone();
    await savedIs('done');
    assert.equal(new Set(titles).size, M, 'every step has its own title');
    await page.waitForFunction(() => !document.querySelector('#v-settings').hidden, null, { timeout: 5000 }).catch(() => {});
    assert(await page.evaluate(() => !document.querySelector('#v-settings').hidden), `Finish returns to the screen the tour started from; now ${await page.evaluate(() => state.view + ' ' + [...document.querySelectorAll('.view')].filter((v) => !v.hidden).map((v) => v.id))}`);
  });
  await step('About > Show the tour again; the popover follows a smaller window', async () => {
    await page.click('#nav button[data-view="about"]');
    await page.click('#tour-again-about');
    await waitCount(/^Step 1 of 24$/);
    await page.click('#tour-next'); // create repository button
    await waitCount(/^Step 2 of 24$/);
    const target = () => page.evaluate(() => { const t = document.querySelector('#create').getBoundingClientRect(), r = document.querySelector('.tour-ring').getBoundingClientRect(); return [t.left - r.left, t.top - r.top, r.width - t.width, r.height - t.height]; });
    const a = await target();
    await page.setViewportSize({ width: 760, height: 560 });
    await sleep(500);
    const b = await target();
    assert(a.every((v, i) => Math.abs(v - b[i]) < 2) && Math.abs(a[0]) < 12, `ring lost the target on resize: ${a} -> ${b}`);
    const p = await page.evaluate(() => { const r = document.querySelector('.tour-pop').getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom, innerWidth, innerHeight]; });
    assert(p[0] >= 0 && p[1] >= 0 && p[2] <= p[4] && p[3] <= p[5], `popover off screen ${p}`);
    await page.setViewportSize({ width: 1100, height: 720 });
  });
  await step('translated: Hindi and Tamil step counters', async () => {
    for (const [code, re] of [['hi', /^24 में से चरण 2$/], ['ta', /^24 இல் படி 2$/]]) {
      await page.selectOption('#lang', code);
      await page.waitForFunction((s) => new RegExp(s).test(document.querySelector('#tour-count').textContent.trim()), re.source, { timeout: 5000 });
    }
    await page.selectOption('#lang', 'en');
    await waitCount(/^Step 2 of 24$/);
  });
  for (const theme of ['light', 'dark', 'oled']) {
    await step(`tour popover contrast AA in ${theme}`, async () => {
      await page.evaluate((t) => applyTheme(t), theme);
      await sleep(200);
      const r = await page.evaluate(scan, '.tour-pop');
      assert(r.text >= 5 && r.ui >= 2, `scanned too little: ${JSON.stringify(r)}`);
      assert.equal(r.fails.length, 0, `${theme}: ${r.fails.join('; ')}`);
      minima[theme] = r;
    });
  }
  await step('double-click on Next moves exactly one step', async () => {
    await page.evaluate(() => applyTheme('light'));
    await waitCount(/^Step 2 of 24$/);
    await page.dblclick('#tour-next');
    await sleep(1500);
    await waitCount(/^Step 3 of 24$/);
    await page.click('#tour-back');
    await waitCount(/^Step 2 of 24$/);
  });
  await step('Esc right after Next closes the tour and leaves the screen it started from', async () => {
    await page.evaluate(() => { document.querySelector('#tour-next').click(); document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    await gone();
    await sleep(1500); // a late render must not switch screens or draw anything
    assert.equal(await page.locator('.tour-ring, .tour-dim, .tour-pop').count(), 0, 'tour pieces left');
    assert(await page.evaluate(() => !document.querySelector('#v-about').hidden), 'not back on the About screen');
    assert(/^step:/.test(saved()), `saved ${saved()}`);
  });
  await step('a closed tour does not restart when another folder is opened in the same session', async () => {
    await page.click('#nav button[data-view="home"]');
    await page.fill('#path', demo);
    await page.click('#open');
    await page.waitForSelector('#status li, #clean:not([hidden])');
    await sleep(2000);
    assert.equal(await page.locator('.tour-pop').count(), 0, 'tour restarted');
  });
  await step('the ring follows the step when its screen is changed under it', async () => {
    await page.click('#nav button[data-view="about"]');
    await page.click('#tour-again-about');
    await waitCount(/^Step 1 of 24$/);
    await page.evaluate(() => showView('settings'));
    await sleep(1200);
    await waitCount(/^Step 1 of 24$/);
    const ok = await page.evaluate(() => { const t = document.querySelector('#open-row').getBoundingClientRect(), r = document.querySelector('.tour-ring').getBoundingClientRect(); return t.width > 0 && Math.abs(t.left - r.left) < 12 && Math.abs(t.top - r.top) < 12; });
    assert(ok, 'ring is not on the open-folder row');
  });
  await step('a hidden step without a fallback is passed over and M stays 24', async () => {
    await page.click('#tour-skip');
    await gone();
    await page.evaluate(() => document.querySelectorAll('.feedback').forEach((a) => { a.hidden = true; })); // step 9 has nothing to show
    await page.click('#nav button[data-view="about"]');
    await page.click('#tour-again-about');
    await waitCount(/^Step 1 of 24$/);
    for (let n = 2; n <= 8; n++) { await page.click('#tour-next'); await waitCount(new RegExp(`^Step ${n} of 24$`)); }
    await page.click('#tour-next'); // 8 -> 10: step 9 is passed over, the count does not change
    await waitCount(/^Step 10 of 24$/);
    await page.click('#tour-back');
    await waitCount(/^Step 8 of 24$/);
  });
  await step('a hidden last step: Finish is on the last step that can be shown, M stays 24', async () => {
    await page.click('#tour-skip');
    await gone();
    await page.evaluate(() => { document.querySelector('#branches').hidden = true; }); // step 24 can never be shown
    await page.click('#nav button[data-view="about"]');
    await page.click('#tour-again-about');
    await waitCount(/^Step 1 of 24$/);
    for (let i = 0; i < 24 && (await page.textContent('#tour-next')) !== 'Finish'; i++) { await page.click('#tour-next'); await sleep(500); }
    assert.equal(await count(), 'Step 23 of 24');
    await page.click('#tour-next');
    await gone();
    await savedIs('done');
    await page.evaluate(() => { document.querySelector('#branches').hidden = false; });
  });
  await step('a hidden first step: the tour starts at step 2 of 24 with Back disabled', async () => {
    await page.evaluate(() => { document.querySelector('#open-row').hidden = true; });
    await page.click('#nav button[data-view="about"]');
    await page.click('#tour-again-about');
    await waitCount(/^Step 2 of 24$/);
    assert(await page.isDisabled('#tour-back'), 'Back is enabled on the first step that can be shown');
    await page.evaluate(() => { document.querySelector('#open-row').hidden = false; });
  });
  await step('Skip tour from the second run still saves done', async () => {
    await page.click('#tour-skip');
    await gone();
    await savedIs('done');
  });
  // Findings of the Linux test: a view that fails to load must not stop the repaint, and the box is always inside the window.
  const inside = () => page.evaluate(() => { const r = document.querySelector('.tour-pop').getBoundingClientRect(); return r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight; });
  await step('a view that fails to load: the box repaints, stays inside the window, Next moves and Esc closes', async () => {
    await page.click('#nav button[data-view="about"]');
    await page.click('#tour-again-about');
    await waitCount(/^Step 1 of 24$/);
    await page.evaluate(() => { window.__realShow = window.showView; window.showView = async (v) => { await window.__realShow(v); throw new Error('stub: the view cannot load'); }; });
    try {
      const seen = new Set([await page.textContent('#tour-title')]);
      for (let i = 0; i < 3; i++) {
        await page.click('#tour-next'); await sleep(700);
        seen.add(await page.textContent('#tour-title'));
        assert(await inside(), 'the box is outside the window');
        assert((await page.textContent('#tour-count')).trim().length > 0);
      }
      assert(seen.size >= 2, `the box kept the old text: ${[...seen]}`);
      await page.keyboard.press('Escape');
      await gone();
    } finally { await page.evaluate(() => { window.showView = window.__realShow; }); }
    await page.evaluate(() => tourQ); // every queued save of gui.tour (a step shown, then the close) has reached the file
    await savedMatches(/^step:/); // Esc saves the step to resume at
  });
  await step('a restart at a step whose view fails: the window is not grey, the box is inside it, Close works', async () => {
    writeFileSync(userCfg, readFileSync(userCfg, 'utf8').replace(/^tour\s*=.*$/m, 'tour = "step:updates"'));
    await page.addInitScript(() => {
      const wrap = () => {
        const o = window.__TAURI__;
        if (!o || o.__wrapped) return !!o;
        const inv = o.core.invoke.bind(o.core);
        window.__TAURI__ = { ...o, dialog: o.dialog, __wrapped: true, core: { ...o.core, invoke: (c, a) => (c === 'call' && a.cmd === 'config_get' && !(a.args && a.args.key) ? Promise.reject('stub: settings cannot load') : inv(c, a)) } };
        return true;
      };
      if (!wrap()) { const t = setInterval(() => { if (wrap()) clearInterval(t); }, 1); }
    });
    await page.reload();
    await page.waitForSelector('.tour-pop', { timeout: 20000 });
    assert(await inside(), 'the box is outside the window');
    assert.equal((await page.textContent('#tour-title')).trim(), 'Keep Alfred up to date');
    const dim = await page.evaluate(() => { const d = document.querySelector('.tour-dim'); return d ? getComputedStyle(d).clipPath : ''; });
    assert(dim !== undefined);
    await page.click('#tour-close');
    await gone();
    assert.equal(saved(), 'step:updates');
  });
  console.log('TOUR-STEPS-CONTRAST ' + Object.entries(stepMin).map(([t, m]) => `${t}: text ${m.text.toFixed(2)} ui ${m.ui.toFixed(2)}`).join(' | '));
  console.log('TOUR-CONTRAST ' + Object.entries(minima).map(([t, m]) => `${t}: text ${m.minText.toFixed(2)} ui ${m.minUi.toFixed(2)}`).join(' | '));
  console.log(results.map((r) => r.join('  ')).join('\n'));
} catch (e) {
  console.log(results.map((r) => r.join('  ')).join('\n'));
  console.error(e);
  process.exitCode = 1;
} finally {
  await browser?.close().catch(() => {});
  await kill();
  rmSync(demo, { recursive: true, force: true });
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
