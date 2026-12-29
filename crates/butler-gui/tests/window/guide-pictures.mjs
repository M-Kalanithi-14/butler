// Makes every picture of the guide (docs/img), numbered, in the light and the dark theme: n.png and n.dark.png, the same
// size. One command: `npm run guide:pictures` (needs the environment of README.md, "Guide pictures").
// Never by hand: the demo history, the clock, the window size and the numbers are all made here. Synthetic data only.
//  - The demo folders are made with a test-hooks Butler (HOOKS_BUTLER) whose BUTLER_TEST_COMMIT_TIME fixes the time of
//    every version, so a second run gives the same pictures. The window clock (Date) and the time zone (UTC) are fixed too.
//  - The numbers are round marks in an own layer on top of the page (in the top layer, so also above a dialog). They exist
//    only while the picture is taken, in this script, never in the program.
//  - Runs the DEBUG Alfred (ALFRED_DEBUG_EXE): only it can take a local update manifest, which the picture of the update
//    choices needs. The window is the same as in the release program. Port 9230. Stops only its own processes, by PID.
import { chromium } from 'playwright-core';
import { spawn, spawnSync, execFileSync } from 'node:child_process';
import http from 'node:http';
import { mkdirSync, writeFileSync, readFileSync, rmSync, mkdtempSync, existsSync, statSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { docx } from './fixtures.mjs';
import { pick, pickBtn } from './menu.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_DEBUG_EXE || path.resolve(here, '../../src-tauri/target/debug/butler-desktop.exe');
const hooked = process.env.HOOKS_BUTLER;
const autosaver = process.env.MAKE_AUTOSAVES_HOOKS;
const fixtureExe = process.env.UPDATE_FIXTURE || path.resolve(process.env.CARGO_TARGET_DIR || 'target', 'debug/examples/update_fixture.exe');
const butlerForFixture = process.env.BUTLER_EXE;
const out = process.env.GUIDE_IMG_OUT || path.resolve(here, '../../../../docs/img');
const root = process.env.GUIDE_DEMO_ROOT || 'C:\\demo\\guide'; // demo names only; "C:\demo" is what the pictures show
for (const [n, v] of [['ALFRED_DEBUG_EXE', exe], ['HOOKS_BUTLER', hooked], ['MAKE_AUTOSAVES_HOOKS', autosaver], ['UPDATE_FIXTURE', fixtureExe], ['BUTLER_EXE', butlerForFixture]]) assert(v && existsSync(v), `${n} is needed (see README.md, Guide pictures)`);
mkdirSync(out, { recursive: true });

// ---------- the fixed clock ----------
const NOW = Date.UTC(2026, 2, 12, 15, 0, 0); // Thursday 12 March 2026, 15:00 UTC: "now" in every picture
const at = (y, mo, d, h = 9, mi = 0) => Math.floor(Date.UTC(y, mo - 1, d, h, mi) / 1000);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------- the demo folders ----------
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-guide-'));
const userCfg = path.join(profile, 'butler-user.toml');
const cfgText = (tour) => `[user]\nname = "Demo User"\nemail = "demo@example.com"\n${tour ? '[gui]\ntour = "done"\n' : ''}[update]\nmode = "notify"\n`;
writeFileSync(userCfg, cfgText(false)); // a first start: the tour begins by itself
const env = (t) => ({ ...process.env, BUTLER_USER_CONFIG: userCfg, CI: '1', ...(t ? { BUTLER_TEST_COMMIT_TIME: String(t) } : {}) });
const cli = (dir, args, t, extra = {}) => execFileSync(hooked, args, { cwd: dir, env: { ...env(t), ...extra }, stdio: 'pipe' }).toString();
const put = (dir, name, text) => { mkdirSync(path.dirname(path.join(dir, name)), { recursive: true }); writeFileSync(path.join(dir, name), text); };
const fresh = (name) => { const d = path.join(root, name); rmSync(d, { recursive: true, force: true }); mkdirSync(d, { recursive: true }); cli(d, ['init', '.']);
  cli(d, ['config', 'set', 'core.device_id', `guide-${name}`]); // a version's id holds the device: fixed, so the ids in the pictures repeat
  return d; };
mkdirSync(root, { recursive: true });

const D = {};
function buildProject() {
  const d = (D.project = fresh('project'));
  put(d, 'notes.md', '# Garden club notes\n\nWe meet on the first Monday of the month.\n');
  put(d, 'budget.csv', 'item,cost\nseeds,40\ntools,120\n');
  put(d, 'old-draft.txt', 'An early idea for the spring fair.\n');
  put(d, 'log.txt', 'entry 0\n');
  cli(d, ['commit', '-m', 'First version'], at(2026, 1, 12));
  put(d, 'budget.csv', 'item,cost\nseeds,40\ntools,120\nsoil,65\n');
  cli(d, ['commit', '-m', 'Add the soil to the budget'], at(2026, 1, 13));
  put(d, 'notes.md', '# Garden club notes\n\nWe meet on the first Monday of the month.\nThe spring fair is in May.\n');
  put(d, 'Fair-plan.docx', docx(['Spring fair plan', 'Stalls: plants, tools, cakes.']));
  cli(d, ['commit', '-m', 'Plan the spring fair'], at(2026, 1, 14));
  cli(d, ['branch', 'create', 'experiment'], at(2026, 1, 14, 12));
  cli(d, ['branch', 'create', 'reviewer-comments'], at(2026, 1, 14, 12));
  cli(d, ['switch', 'experiment'], at(2026, 1, 14, 12));
  put(d, 'notes.md', '# Garden club notes\n\nWe meet on the first Monday of the month.\nThe spring fair is in May.\nIdea: a plant swap table.\n');
  cli(d, ['commit', '-m', 'Try a plant swap table'], at(2026, 1, 15, 15));
  cli(d, ['switch', 'reviewer-comments'], at(2026, 1, 15, 16));
  put(d, 'notes.md', '# Garden club notes\n\nWe meet on the first Monday of the month.\nThe spring fair is in May. (Check the date with the hall.)\n');
  cli(d, ['commit', '-m', "Reviewer's comment on the fair date"], at(2026, 3, 10, 9)); // recent, so that it is on the first page of "all branches"
  cli(d, ['switch', 'main'], at(2026, 3, 10, 10));
  for (let i = 1; i <= 100; i++) { // more than one page of versions, so that "Show older versions" appears
    put(d, 'log.txt', `entry ${i}\n`);
    cli(d, ['commit', '-m', `Update the log, entry ${i}`], at(2026, 1, 20) + i * 9 * 3600);
  }
  cli(d, ['merge', 'experiment', '-m', 'Join the plant swap idea'], at(2026, 3, 9, 10));
  put(d, 'budget.csv', 'item,cost\nseeds,40\ntools,120\nsoil,65\nflyers,30\n');
  cli(d, ['commit', '-m', 'Add the flyers'], at(2026, 3, 11, 16));
  put(d, 'notes.md', '# Garden club notes\n\nWe meet on the first Monday of the month.\nThe spring fair is in May.\nIdea: a plant swap table.\nThe hall is booked for 16 May.\n');
  cli(d, ['commit', '-m', 'Note the hall booking'], at(2026, 3, 12, 12, 40));
  // what the Changes screen shows: a changed, a new and a removed file
  put(d, 'notes.md', '# Garden club notes\n\nWe meet on the first Monday of the month.\nThe spring fair is in May.\nIdea: a plant swap table.\nThe hall is booked for 16 May, from 10:00 to 16:00.\n');
  put(d, 'volunteers.txt', 'Asha\nMei\nTomas\n');
  rmSync(path.join(d, 'old-draft.txt'));
}
function buildMerge() {
  const d = (D.merge = fresh('newsletter'));
  put(d, 'intro.md', '# Spring newsletter\n\nWelcome, gardeners.\nThe fair is on 16 May.\n');
  put(d, 'prices.csv', 'item,price\nplant,3\ncake,2\n');
  put(d, 'thanks.txt', 'Thank you to all helpers.\n');
  cli(d, ['commit', '-m', 'First newsletter'], at(2026, 2, 2));
  cli(d, ['branch', 'create', 'design-update'], at(2026, 2, 2, 12));
  put(d, 'intro.md', '# Spring newsletter\n\nWelcome, gardeners.\nThe fair is on 16 May at the village hall.\n');
  put(d, 'prices.csv', 'item,price\nplant,4\ncake,2\n');
  cli(d, ['commit', '-m', 'Hall and new prices'], at(2026, 2, 3));
  cli(d, ['switch', 'design-update'], at(2026, 2, 3, 12));
  put(d, 'intro.md', '# Spring newsletter\n\nWelcome, dear gardeners.\nThe fair is on 16 May, 10:00.\n');
  put(d, 'prices.csv', 'item,price\nplant,3.50\ncake,2.50\n');
  put(d, 'thanks.txt', 'Thank you to all our helpers.\n');
  cli(d, ['commit', '-m', 'New look for the newsletter'], at(2026, 2, 4));
  cli(d, ['switch', 'main'], at(2026, 2, 4, 12));
}
function buildDrafts() {
  const d = (D.drafts = fresh('drafts'));
  put(d, 'notes.md', '# Draft notes\n\nFirst page.\n');
  cli(d, ['config', 'set', 'retention.enabled', 'false']); // the clock of the computer is later than the demo dates: nothing may be removed
  cli(d, ['commit', '-m', 'First version'], at(2026, 3, 10, 9));
  // five autosaves at different times (the notes change before each, so that each one is a real change)
  [[2026, 3, 11, 16, 45], [2026, 3, 11, 17, 30], [2026, 3, 12, 11, 5], [2026, 3, 12, 13, 20], [2026, 3, 12, 14, 10]].forEach((t, i) => {
    put(d, 'notes.md', `# Draft notes\n\nFirst page.\nSecond page, edit ${i + 1}.\n`);
    execFileSync(autosaver, [d, '1'], { env: { ...env(at(...t)) }, stdio: 'pipe' });
  });
}
function buildClinical() {
  const d = (D.clinical = fresh('clinic-notes'));
  cli(d, ['config', 'set', 'profile.name', 'clinical']);
  put(d, '.butlerattributes', '*.docx phi\n');
  put(d, 'summary.txt', 'Synthetic summary.\n');
  put(d, 'Visit-1.docx', docx(['Synthetic visit note']));
  cli(d, ['commit', '-m', 'First version', '--reason', 'Start of the demo folder'], at(2026, 3, 2));
  put(d, 'Visit-1.docx', docx(['Synthetic visit note', 'Second line']));
}
function buildStopped() {
  const d = (D.stopped = fresh('switch-demo'));
  put(d, 'a.txt', 'on main\n'); put(d, 'c.txt', 'c on main\n'); put(d, 'keep.txt', 'same\n');
  cli(d, ['commit', '-m', 'First version'], at(2026, 3, 1));
  cli(d, ['branch', 'create', 'other'], at(2026, 3, 1, 10)); cli(d, ['switch', 'other'], at(2026, 3, 1, 10));
  put(d, 'a.txt', 'on other\n'); put(d, 'c.txt', 'c on other\n'); put(d, 'new-on-other.txt', 'only other\n');
  cli(d, ['commit', '-m', 'Work on the other branch'], at(2026, 3, 2));
  cli(d, ['switch', 'main'], at(2026, 3, 2, 10));
  let code = null;
  try { cli(d, ['switch', 'other'], at(2026, 3, 3), { BUTLER_CRASH_AT: 'apply_step_3' }); } catch (e) { code = e.status; }
  assert.equal(code, 86, 'the switch was not stopped by the crash hook');
  const d2 = (D.damaged = fresh('record-demo'));
  put(d2, 'a.txt', 'a\n');
  cli(d2, ['commit', '-m', 'First version'], at(2026, 3, 1));
  const tmp = path.join(d2, '.butler', 'tmp');
  mkdirSync(path.join(tmp, 'keep-1-1'), { recursive: true });
  writeFileSync(path.join(tmp, 'apply.journal'), '{"what":"cut');
}
console.log('making the demo folders');
buildProject(); buildMerge(); buildDrafts(); buildClinical(); buildStopped();

// ---------- the update that the picture of the update choices checks for ----------
const fx = path.join(profile, 'fixture');
mkdirSync(fx);
execFileSync(fixtureExe, [fx, butlerForFixture]);
const pubkey = readFileSync(path.join(fx, 'pubkey.b64'), 'utf8');
const sig = readFileSync(path.join(fx, 'installer.sig.b64'), 'utf8');
let offered = null;
const server = http.createServer((req, res) => {
  if (req.url === '/alfred.json' && offered) {
    res.setHeader('content-type', 'application/json');
    res.end(JSON.stringify({ version: offered, notes: 'Please update.\n\nWhat was wrong\n- Alfred asked twice before it saved.\n- The tour jumped to the wrong button.', pub_date: '2026-03-12T10:00:00Z',
      platforms: { 'windows-x86_64': { signature: sig, url: `http://127.0.0.1:${server.address().port}/installer.exe` } } }));
  } else { res.statusCode = 404; res.end(); }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));

// ---------- the window ----------
const PORT = '9230';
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
const FIX = `(() => { const F = ${NOW}, R = Date; class D extends R { constructor(...a) { if (a.length === 0) super(F); else super(...a); } static now() { return F; } } window.Date = D; })();`;
async function start() {
  app = spawn(exe, [], { stdio: 'ignore', env: { ...process.env, BUTLER_USER_CONFIG: userCfg,
    BUTLER_ALFRED_UPDATE_URL: `http://127.0.0.1:${server.address().port}/alfred.json`, BUTLER_ALFRED_UPDATE_PUBKEY: pubkey,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, WEBVIEW2_USER_DATA_FOLDER: profile } });
  for (let i = 0; i < 80 && !page; i++) {
    await sleep(500);
    try { browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  const cdp = await browser.contexts()[0].newCDPSession(page);
  await cdp.send('Emulation.setTimezoneOverride', { timezoneId: 'UTC' });
  await page.addInitScript(FIX);
  await page.setViewportSize({ width: 1100, height: 720 });
}
process.on('exit', () => { for (const pid of new Set([...(app ? [app.pid] : []), ...mine()])) try { execFileSync('taskkill', ['/PID', String(pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* gone */ } });
const frames = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
const calm = () => page.waitForFunction(() => document.getAnimations().length === 0);
const settled = () => page.waitForFunction(() => !document.querySelector('button.busy') && !document.getElementById('dlg').open, null, { timeout: 30000 });
const nav = (v) => page.click(`#nav button[data-view="${v}"]`);
const openFolder = async (p) => {
  await nav('home');
  await page.fill('#path', p);
  await page.click('#open');
  await page.waitForSelector('#status', { state: 'attached' });
  await page.waitForFunction((d) => state.repo === d, p, { timeout: 20000 });
  await sleep(600);
};

// ---------- the numbers ----------
const lum = (hex) => { const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)); return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]; };
const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
const MARK = { light: { fill: '#0b3d91', text: '#ffffff', ring: '#ffffff' }, dark: { fill: '#ffd84d', text: '#101418', ring: '#101418' } };
for (const [t, m] of Object.entries(MARK)) assert(ratio(m.fill, m.text) >= 4.5, `number contrast in ${t}`);
const R = 12; // the same size in every picture
async function rectOf(sels) {
  const rects = [];
  for (const sel of sels) {
    let r = null;
    if (sel.startsWith('fl:')) { // "fl:#diff|th:nth-child(1)": an element inside a frame
      const [frame, inner] = sel.slice(3).split('|');
      const b = await page.frameLocator(frame).locator(inner).first().boundingBox();
      if (b) r = [b.x, b.y, b.x + b.width, b.y + b.height];
    } else {
      r = await page.evaluate((s) => {
        // "li|text=abc >> button": the elements `li` that hold the text, then `button` inside the first of them
        const [head, ...rest] = s.split(' >> ');
        const [css, text] = head.split('|text=');
        let found = [...document.querySelectorAll(css)].filter((e) => !text || e.textContent.includes(text));
        for (const x of rest) found = found.flatMap((e) => [...e.querySelectorAll(x)]);
        const el = found.find((e) => { const b = e.getBoundingClientRect(); return b.width > 0 && b.height > 0 && getComputedStyle(e).visibility !== 'hidden'; });
        if (!el) return null;
        const b = el.getBoundingClientRect(); return [b.left, b.top, b.right, b.bottom];
      }, sel);
    }
    assert(r, `no visible element for ${sel}`);
    rects.push(r);
  }
  return [Math.min(...rects.map((x) => x[0])), Math.min(...rects.map((x) => x[1])), Math.max(...rects.map((x) => x[2])), Math.max(...rects.map((x) => x[3]))];
}
async function drawMarks(marks, theme) {
  const spots = [];
  for (const [i, m] of marks.entries()) {
    const sels = Array.isArray(m.sel) ? m.sel : [m.sel];
    const [l, t, r, b] = await rectOf(sels);
    const side = m.side || 'left';
    const midY = Math.min(t + (b - t) / 2, t + 20);
    const [x, y] = side === 'left' ? [l - R - 8, midY] : side === 'right' ? [r + R + 8, midY] : side === 'top' ? [l + R, t - R - 4] : [l + R, b + R + 4];
    spots.push({ n: i + 1, x: x + (m.dx || 0), y: y + (m.dy || 0) });
  }
  await page.evaluate(({ spots, c, R }) => {
    document.getElementById('__marks')?.remove();
    const layer = document.createElement('div');
    layer.id = '__marks';
    layer.setAttribute('popover', 'manual'); // the top layer: above a dialog as well
    layer.style.cssText = `position:absolute;inset:auto;top:0;left:0;width:100%;height:${document.documentElement.scrollHeight}px;margin:0;padding:0;border:0;background:transparent;overflow:visible;pointer-events:none;`;
    for (const s of spots) {
      const d = document.createElement('div');
      d.textContent = String(s.n);
      d.style.cssText = `position:absolute;left:${s.x - R}px;top:${s.y - R}px;width:${2 * R}px;height:${2 * R}px;box-sizing:border-box;border-radius:50%;background:${c.fill};color:${c.text};border:2px solid ${c.ring};font:700 13px/${2 * R - 4}px "Segoe UI",system-ui,sans-serif;text-align:center;`;
      layer.append(d);
    }
    document.body.append(layer);
    layer.showPopover();
  }, { spots, c: MARK[theme], R });
}
const clearMarks = () => page.evaluate(() => document.getElementById('__marks')?.remove());

// One picture in both themes, same size. `clip`: [selector of the top, selector of the bottom, extra px below] or a fixed
// height; the width is the window width (1100). `vh`: height of the window while the picture is taken.
const made = [];
async function pic(name, { vh = 1800, top = null, bottom = null, pad = 16, lead = 12, height = null, marks = [], x = null, width = null, keepFocus = false, readme = null } = {}) {
  await page.setViewportSize({ width: 1100, height: vh });
  await frames(); await calm();
  await page.evaluate(() => { scrollTo(0, 0); for (const e of document.querySelectorAll('.content, main, .shell')) e.scrollTop = 0; });
  await page.evaluate(() => { if (!document.getElementById('__nocaret')) { const st = document.createElement('style'); st.id = '__nocaret'; st.textContent = '*{caret-color:transparent!important}'; document.head.append(st); } }); // a blinking caret would change the picture from run to run
  await page.mouse.move(1090, vh - 5);
  if (!keepFocus) await page.evaluate(() => document.activeElement?.blur?.());
  let clip = null;
  for (const [theme, file] of [['light', `${name}.png`], ['dark', `${name}.dark.png`]]) {
    await page.evaluate((t) => { applyTheme(t); const s = document.getElementById('theme'); if (s) s.value = t; }, theme);
    await frames(); await calm(); await sleep(250);
    if (!clip) {
      const t0 = top ? Math.floor((await rectOf([top]))[1] - lead) : 0;
      const y0 = t0 < 120 ? 0 : t0; // near the top: keep the menu in the picture
      const y1 = height ? y0 + height : bottom ? Math.ceil((await rectOf([bottom]))[3] + pad) : await page.evaluate(() => document.documentElement.scrollHeight);
      // a picture that starts lower down leaves out the menu on the left (240 px); all are 1,085 px wide at most (the window without its scroll bar)
      clip = { x: x ?? (y0 > 0 ? 240 : 0), y: y0, width: width ?? (y0 > 0 ? 845 : 1085), height: y1 - y0 };
    }
    // README.md shows the same screen without numbers (light only, and the dark theme of Settings as readme-dark.png), at most 900 px high
    const f = !readme ? null : theme === 'light' ? `readme-${readme}.png` : readme === 'settings' ? 'readme-dark.png' : null;
    if (f) {
      await page.screenshot({ path: path.join(out, f), clip: { ...clip, height: Math.min(clip.height, 900) }, fullPage: true });
      made.push(f);
    }
    if (marks.length) await drawMarks(marks, theme);
    // Full-page capture resizes the WebView, closing an open Actions list before the dark shot.
    await page.screenshot({ path: path.join(out, file), clip, fullPage: bottom !== '#ctx' });
    await clearMarks();
    made.push(file);
  }
  await page.setViewportSize({ width: 1100, height: 720 });
}
const settle = async () => { await settled(); await frames(); await calm(); };

// ---------- the pictures ----------
const T0 = Date.now();
await start();
await page.waitForSelector('#v-home:not([hidden])');
await page.evaluate(() => localStorage.setItem('theme', 'light'));
await page.reload();
await page.waitForSelector('#v-home:not([hidden])');

// a first start begins the tour by itself: skipped here; the picture of the tour is made later with "Show the tour again"
await page.waitForSelector('#tour-title', { timeout: 20000 });
await page.click('#tour-skip');
await page.waitForFunction(() => !document.querySelector('.tour-pop'));
// the tour: the step "Save a version"
await openFolder(D.project);
await nav('settings');
await page.click('#tour-again-settings');
await page.waitForSelector('#tour-title');
for (let i = 0; i < 30 && (await page.textContent('#tour-title')) !== 'Save a version'; i++) { await page.keyboard.press('ArrowRight'); await sleep(350); }
assert.equal(await page.textContent('#tour-title'), 'Save a version');
await page.setViewportSize({ width: 1100, height: 900 });
await page.evaluate(() => scrollTo(0, 0));
await page.waitForFunction(() => { const r = document.querySelector('.tour-ring').getBoundingClientRect(); return r.width > 8 && r.top >= 0 && r.bottom < innerHeight && scrollY === 0; });
await sleep(600);
await pic('tour', { vh: 900, marks: [{ sel: '.tour-ring', side: 'left' }, { sel: '#tour-count', side: 'left' }, { sel: '#tour-back', side: 'left' }, { sel: '#tour-skip', side: 'left' }], height: 900 });
await page.click('#tour-skip');
await page.waitForFunction(() => !document.querySelector('.tour-pop'));

// Folders (welcome)
await page.evaluate(([a, b, c]) => localStorage.setItem('recent', JSON.stringify([a, b, c])), [D.project, D.merge, D.drafts]);
await page.reload();
await page.waitForSelector('#v-home:not([hidden]) #recent button');
await pic('welcome', { readme: 'welcome', vh: 720, height: 720, marks: [{ sel: '#path' }, { sel: '#browse', side: 'right' }, { sel: '#open', side: 'top' }, { sel: '#create', side: 'right' }, { sel: '#recent' }] });

// Changes
await openFolder(D.project);
await page.waitForSelector('#status li');
await pic('changes', { readme: 'changes', vh: 1400, bottom: '#st-push', pad: 18, marks: [{ sel: '#status li:nth-child(2) .meta', side: 'right' }, { sel: '#status li:nth-child(2)' }, { sel: '#save', side: 'left' }, { sel: ['#push', '#pull'], side: 'bottom' }, { sel: '#st-push', side: 'right' }] });
// the hint beside the buttons that are switched off
await page.focus('.hint-wrap:has(#push) .hint');
await page.waitForSelector('#push-tip', { state: 'visible' });
await pic('sync-soon', { vh: 720, top: '#save', bottom: '#push-tip', pad: 24, lead: 80, keepFocus: true });
await page.keyboard.press('Escape');
await page.waitForSelector('#push-tip', { state: 'hidden' });
await nav('home');
await page.waitForSelector('#v-home:not([hidden]) #recent button');
await pic('changes-layout', { vh: 720, height: 720, marks: [{ sel: '#nav', side: 'right' }, { sel: '#lang', side: 'right' }, { sel: '#statusbar', side: 'top' }] });
await nav('changes');

// the dialog for a new version
await page.click('#save');
await page.waitForSelector('#dlg[open]');
await page.fill('#msg', 'Update the notes and the volunteer list');
await pic('commit-dialog', { vh: 720, height: 720, marks: [{ sel: '#msg', side: 'left' }, { sel: '#reason', side: 'left' }, { sel: '#commit-form button[value="ok"]', side: 'top' }, { sel: '#commit-form button[value="cancel"]', side: 'top' }] });
await page.click('#commit-form button[value="cancel"]');
await page.waitForFunction(() => !document.getElementById('dlg').open);

// Versions
await nav('versions');
await page.waitForSelector('#timeline li');
await settle();
await pic('versions', { readme: 'versions', vh: 1000, top: '#h-time', bottom: '#tl-pane', pad: 12, marks: [{ sel: ['#s-text', '#s-go'], side: 'left' }, { sel: '#g-all', side: 'left' }, { sel: '#graph-slot', side: 'left' }, { sel: '#timeline > li:nth-child(2) .meta', side: 'right' }] });
await page.evaluate(() => { const c = document.querySelector('#tl-pane .timeline-wrap').parentElement; for (const e of [document.getElementById('tl-pane'), ...document.querySelectorAll('#tl-pane *')]) if (e.scrollHeight > e.clientHeight + 50) e.scrollTop = e.scrollHeight; });
await sleep(300);
await pic('versions-older', { vh: 1000, top: '#h-time', height: 1000, marks: [{ sel: '#g-more', side: 'right' }] });
await page.evaluate(() => { for (const e of [document.getElementById('tl-pane'), ...document.querySelectorAll('#tl-pane *')]) e.scrollTop = 0; });

// a version of the current branch: its files, and the actions for one file
await page.click('#timeline > li:nth-child(1) > button');
await page.waitForSelector('#files button');
await page.click('#files button:has-text("notes.md")');
await page.waitForSelector('#f-actions:visible');
await settle();
await page.frameLocator('#diff').locator('body').filter({ hasText: 'hall' }).waitFor();
// the list of versions is made short for this picture: the part below it, which the picture shows, is then on the first screens
await page.evaluate(() => { document.getElementById('tl-pane').style.maxHeight = '12rem'; });
await frames(); await sleep(500);
await page.frameLocator('#diff').locator('body').filter({ hasText: 'hall' }).waitFor();
console.log('diff text in frame:', (await page.frameLocator('#diff').locator('body').innerText()).slice(0, 60).replace(/\n/g, ' '));
await pic('versions-file-actions', { vh: 3400, top: '#h-diff', bottom: '#f-actions', pad: 240, marks: [{ sel: '#f-actions', side: 'left' }] });
await pickBtn(page, '#f-actions', 'Who changed');
await page.waitForSelector('#blame-list li');
await settle();
await pic('blame', { vh: 1900, top: '#blame-box', bottom: '#blame-list' });
await page.evaluate(() => { document.getElementById('tl-pane').style.maxHeight = ''; });

// the actions for the version of another branch
await page.check('#g-all');
await settle();
await page.waitForSelector('#timeline li:has-text("Reviewer")');
await page.click('#timeline li:has-text("Reviewer") > button');
await page.waitForSelector('#version-actions:not([hidden])');
await settle();
await pic('version-actions', { vh: 1400, top: '#version-actions', bottom: '#version-actions', pad: 40, lead: 0, marks: [{ sel: '#v-actions', side: 'left' }] });
await page.uncheck('#g-all');

// search
await page.fill('#s-text', 'plant swap');
await page.click('#s-go');
await page.waitForSelector('#s-results li');
await settle();
await pic('search', { vh: 1400, top: '#h-time', bottom: '#s-results', pad: 16 });
await page.evaluate(() => { document.getElementById('s-text').value = ''; document.getElementById('s-results').replaceChildren(); });

// the branch graph beside the list
await pic('graph-pane', { vh: 1400, top: '#tl-pane', height: 430 });

// What changed (a text file)
await nav('changes');
await page.click('#status li:has-text("notes.md") button');
await page.frameLocator('#diff').locator('body').filter({ hasText: 'hall' }).waitFor();
await settle();
await pic('diff', { readme: 'diff', vh: 1700, top: '#h-diff', bottom: '#diff', pad: -170, marks: ['Where', 'Kind', 'Before', 'After', 'Words'].map((_, i) => ({ sel: `fl:#diff|th:nth-child(${i + 1})`, side: 'top', dy: 8 })) });

// Branches
await nav('branches');
await page.waitForSelector('#branches li');
await page.fill('#bname', '');
await pic('branches', { readme: 'branches', vh: 1400, top: '#h-br', bottom: '#bcreate', pad: 16, marks: [{ sel: '#branches li|text=experiment >> button[aria-haspopup=menu]', side: 'top' }, { sel: '#bname', side: 'left' }, { sel: '#bcreate', side: 'right' }] });

// Autosaves (a folder of its own)
await openFolder(D.drafts);
await nav('versions');
await page.waitForSelector('#autosaves button, #autosaves li');
await settle();
await page.click('#autosaves li button, #autosaves button >> nth=0');
await page.waitForSelector('#as-detail:not([hidden])');
await settle();
await pic('autosaves', { vh: 1900, top: '#as-heading', bottom: '#autosaves', pad: 16, marks: [{ sel: '#autosaves', side: 'left' }, { sel: '#as-menu', side: 'left' }] });

// Merge: the preview, then the conflicts
await openFolder(D.merge);
await nav('branches');
await page.waitForSelector('#branches li:has-text("design-update")');
await pick(page, '#branches li:has-text("design-update")', 'Merge');
await page.waitForSelector('#v-merge:not([hidden]) #merge-files li');
await settle();
await pic('merge', { vh: 1100, top: '#h-merge', bottom: '#merge-start-row', pad: 16, marks: [{ sel: '#merge-files', side: 'left' }, { sel: '#merge-start', side: 'left' }] });
await page.click('#merge-start');
await page.waitForSelector('#merge-conflicts li');
await settle();
await page.click('#merge-conflicts li:has-text("prices.csv") button');
await page.waitForSelector('#merge-side:not([hidden])');
// Answer the native questions only in this synthetic merge.
await page.evaluate(() => { window.__nativeConfirm = window.confirm; window.confirm = async () => state.repo.endsWith('newsletter'); });
await pickBtn(page, '#merge-actions', 'Keep theirs');
await settle();
await page.evaluate(() => { window.confirm = window.__nativeConfirm; delete window.__nativeConfirm; }); // restore native confirm
await page.waitForSelector('#merge-conflicts li');
await page.click('#merge-conflicts li:has-text("intro.md") button');
await page.waitForSelector('#merge-side:not([hidden])');
await settle();
await pic('merge-conflicts', { vh: 1900, top: '#h-merge', bottom: '#merge-cancel', pad: 40, marks: [{ sel: ['#merge-conflicts'], side: 'left' }, { sel: '#merge-actions', side: 'top' }, { sel: '#merge-left', side: 'left' }, { sel: '#merge-finish', side: 'bottom' }, { sel: '#merge-cancel', side: 'bottom' }] });
await page.click('#merge-cancel');
await settle();

// the clinical profile: the warning before a save
await openFolder(D.clinical);
await page.click('#save');
await page.waitForSelector('#dlg[open]');
await page.waitForFunction(() => !document.getElementById('phi-warn').hidden && document.getElementById('phi-warn').textContent.length > 10);
await page.fill('#msg', 'Add the second line to the visit note');
await page.fill('#reason', 'Correct the visit note after review');
await pic('clinical-warning', { vh: 720, height: 720, marks: [{ sel: '#phi-warn', side: 'left' }] });
await page.click('#commit-form button[value="cancel"]');
await page.waitForFunction(() => !document.getElementById('dlg').open);

// a stopped step, and a damaged record
await openFolder(D.stopped);
await page.waitForSelector('#recover-banner:not([hidden])', { timeout: 20000 });
await settle();
await pic('recover-banner', { vh: 720, height: 340, marks: [{ sel: '#recover-text', side: 'left' }, { sel: '#recover-go', side: 'left' }] });
await openFolder(D.damaged);
await page.waitForSelector('#recover-banner:not([hidden])', { timeout: 20000 });
await page.waitForSelector('#recover-aside:not([hidden])');
await settle();
await pic('recover-banner-damaged', { vh: 720, height: 340, marks: [{ sel: '#recover-text', side: 'left' }, { sel: '#recover-aside', side: 'left' }] });

// Settings
await openFolder(D.project);
await nav('settings');
await page.waitForSelector('#as-on:not([disabled])');
await settle();
await pic('settings', { readme: 'settings', vh: 2600, bottom: '#tour-again-settings', pad: 18, marks: [{ sel: '#theme', side: 'left' }, { sel: ['#aname', '#aemail'], side: 'left' }, { sel: '#ssave', side: 'right' }, { sel: '#update-card h3', side: 'left' }, { sel: '#shell-card h3', side: 'left' }, { sel: '#as-on', side: 'left' }, { sel: '#retention-card h3', side: 'left' }, { sel: '#tour-again-settings', side: 'right' }] });
await pic('autosave-switch', { vh: 2600, top: '#autosave-card', bottom: '#as-keep', pad: 10 });
await pic('retention', { vh: 2600, top: '#retention-card', bottom: '#ret-days', pad: 10 });

// the four update choices, with an update that is ready
offered = JSON.parse(readFileSync(path.resolve(here, '../../src-tauri/tauri.conf.json'), 'utf8')).version.replace(/\.(\d+)\.\d+$/, (_, m) => `.${Number(m) + 1}.0`); // always newer than this Alfred
await page.click('#ucheck');
await page.waitForFunction(() => /is available/.test(document.getElementById('upd-status').textContent), null, { timeout: 40000 });
await page.waitForSelector('#uinstall:not([hidden])');
await settle();
await pic('updates', { vh: 2600, top: '#update-card', bottom: '#uinstall', pad: 14, marks: [{ sel: '#updmode', side: 'left' }, { sel: '#ucheck', side: 'right' }, { sel: '#uinstall', side: 'right' }] });
offered = null;
await page.evaluate(() => { for (const id of ['upd-status', 'upd-notes']) document.getElementById(id).textContent = ''; document.getElementById('uinstall').hidden = true; document.getElementById('upd-banner').hidden = true; });

// the closing message
await nav('changes');
await page.evaluate(() => showClosing(state.T['close.waiting']));
await pic('closing-message', { vh: 720, top: '#closing-note', bottom: '#closing-note', pad: 24, x: 240, width: 845 });
await page.evaluate(() => { document.getElementById('closing-note').hidden = true; });

// The garden club shares its plan. Keep this history separate from the long graph above.
const club = fresh('club'), shared = path.join(root, 'shared');
mkdirSync(shared, { recursive: true });
put(club, 'plans/fair.txt', 'Book the hall for May.\n');
put(club, '.butlerignore', '*.tmp\n');
put(club, 'draft.tmp', 'Working notes\n');
cli(club, ['commit', '-m', 'Book the hall'], at(2026, 3, 12, 10));
cli(club, ['lock', 'plans/fair.txt', '--note', 'Checking the date']);
// Lock creation uses the real clock even in a hooks build. Fix only this demo record's time.
const lockFile = path.join(club, '.butler', 'locks.json');
const locks = JSON.parse(readFileSync(lockFile, 'utf8'));
locks[0].time = at(2026, 3, 12, 11);
writeFileSync(lockFile, JSON.stringify(locks));
await openFolder(club);
await nav('settings');
await page.waitForSelector('#ign-list li:has-text("draft.tmp")');
await page.waitForSelector('#locks-list li:has-text("Checking the date")');
await pic('ignore-rules', { top: '#ign-card', bottom: '#ign-card', marks: [{ sel: '#ign-text' }, { sel: '#ign-save' }, { sel: '#ign-list' }] });
await pic('locks', { top: '#care-locks', bottom: '#care-locks', marks: [{ sel: '#locks-list li' }, { sel: '#locks-list button', side: 'right' }] });
await page.click('#care-quick');
await page.waitForSelector('#care-check-result:has-text("All good")');
await page.evaluate(() => { window.__nativeConfirm = window.confirm; window.confirm = async () => false; }); // decline the trial, never run the cleanup
await page.click('#care-gc-go');
await page.waitForSelector('#care-gc-result:has-text("Trial run, nothing was changed")');
await settle();
await page.fill('#care-git-to', path.join(root, 'club-git'));
await pic('project-care', { top: '#care-card', bottom: '#care-git', marks: [{ sel: '#care-quick' }, { sel: '#care-full', side: 'right' }, { sel: '#care-gc-go' }, { sel: '#care-git-to' }] });
await page.evaluate(() => { window.confirm = window.__nativeConfirm; delete window.__nativeConfirm; }); // restore native confirm
await nav('versions');
await page.click('#timeline li > button');
await page.waitForSelector('#version-folders:not([hidden])');
await page.click('#version-folders summary');
await page.waitForSelector('#saved-folders li:has-text("plans")');
await pic('restore-folder', { top: '#version-actions', bottom: '#version-actions', marks: [{ sel: '#v-actions', side: 'right' }, { sel: '#saved-folders button', side: 'right' }] });
await page.setViewportSize({ width: 1100, height: 1100 });
await page.click('#timeline li > button', { button: 'right', position: { x: 20, y: 10 } });
await page.waitForSelector('#ctx button:has-text("RO-Crate")');
await pic('version-menu', { vh: 1100, bottom: '#ctx', keepFocus: true, marks: [{ sel: '#ctx button|text=Name this version' }, { sel: '#ctx button|text=Save a copy' }, { sel: '#ctx button|text=RO-Crate' }, { sel: '#ctx button|text=Go back' }] });
await page.keyboard.press('Escape');
await pickBtn(page, '#v-actions', 'Name this version');
await page.fill('#nm-name', 'fair-plan');
await page.fill('#nm-msg', 'Ready to share');
await pic('name-version', { vh: 720, height: 720, marks: [{ sel: '#nm-name' }, { sel: '#nm-msg' }, { sel: '#nm-extra fieldset' }] });
await page.click('#nm-dlg button[value=cancel]');
cli(club, ['unlock', 'plans/fair.txt']);
cli(club, ['remote', 'add', 'origin', shared]);
await openFolder(club);
await nav('sync');
await page.waitForSelector('#sync-list li');
await pic('shared-folders', { bottom: '#sync-list', marks: [{ sel: '#sync-add' }, { sel: '#sync-list li' }] });
await nav('home');
await page.fill('#copy-from', shared);
await page.fill('#copy-to', path.join(root, 'club-copy'));
await pic('copy-project', { top: '#copy-card', bottom: '#copy-card', marks: [{ sel: '#copy-from' }, { sel: '#copy-to' }, { sel: '#copy-go' }] });

// a language that is not checked: the lasting warning (the popup is closed first)
await nav('home'); // a short page: the language list at the bottom of the menu is in the picture
await page.selectOption('#lang', 'ta');
await page.waitForFunction(() => document.documentElement.lang === 'ta' && document.getElementById('lang').value === 'ta');
await page.waitForFunction(() => document.getElementById('lang-dlg').open, null, { timeout: 8000 }).catch(() => {});
if (await page.evaluate(() => document.getElementById('lang-dlg').open)) { await page.click('#lang-dlg-close'); await page.waitForFunction(() => !document.getElementById('lang-dlg').open); }
await page.waitForSelector('#lang-warn:not([hidden])');
await pic('language', { vh: 720, top: 'label[for=lang]', bottom: '#lang', pad: 14, x: 0, width: 340 });
await pic('language-warning', { vh: 720, bottom: '#lang', pad: 16, marks: [{ sel: '#lang', side: 'right' }, { sel: '#lang-warn', side: 'left' }, { sel: '.lw-report', side: 'left' }] });
await page.selectOption('#lang', 'en');
await page.waitForFunction(() => document.documentElement.lang === 'en');

await page.evaluate(() => applyTheme('light'));
await browser.close().catch(() => {});
await kill();
server.close();

// ---------- the pictures are checked ----------
const png = (f) => { const b = readFileSync(path.join(out, f)); return [b.readUInt32BE(16), b.readUInt32BE(20), b.length]; };
let bytes = 0;
for (const f of made.filter((x) => !x.includes('.dark.') && !x.startsWith('readme-'))) {
  const [w, h] = png(f), [dw, dh, db] = png(f.replace('.png', '.dark.png'));
  assert(w <= 1100, `${f} is wider than 1,100 px`);
  assert(w === dw && h === dh, `${f} and its dark picture differ in size: ${w}x${h} / ${dw}x${dh}`);
  bytes += png(f)[2] + db;
}
const opt = spawnSync('python', [path.join(here, 'optimize-png.py'), ...made.map((f) => path.join(out, f))], { encoding: 'utf8' });
console.log(opt.status === 0 ? opt.stdout.trim() : `size step skipped (${(opt.stderr || 'no python').split('\n').at(-2)})`);
for (const f of made.filter((x) => !x.includes('.dark.') && !x.startsWith('readme-'))) { const [w, h] = png(f), [dw, dh] = png(f.replace('.png', '.dark.png')); assert(w === dw && h === dh, `${f}: sizes differ after the size step`); }
console.log(`${made.length} pictures made in ${Math.round((Date.now() - T0) / 1000)} s; ${(bytes / 1024).toFixed(0)} KB before the size step`);
