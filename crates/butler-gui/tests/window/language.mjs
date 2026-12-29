// SPEC history-tools AC-27 (FR-32): the order of the language menu, the popup and the lasting yellow warning for languages that
// no native speaker has checked. Drives the release Alfred window over CDP, with a restart on one WebView2 profile and a
// throw-away BUTLER_USER_CONFIG. Synthetic data only. Port 9227. Kills only its own processes, by PID.
// Pictures go to LANG_SHOTS (default: a folder in the temp directory); only docs/img/language.png is written to the guide.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync, rmSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const guideImg = process.env.ALFRED_IMG || path.join(tmpdir(), 'alfred-test-shots'); // the guide's pictures: guide-pictures.mjs
mkdirSync(guideImg, { recursive: true });
const demo = process.env.ALFRED_LANG_DEMO || 'C:\\demo\\language-project';
const profile = mkdtempSync(path.join(tmpdir(), 'alfred-lang-'));
const shots = process.env.LANG_SHOTS || mkdtempSync(path.join(tmpdir(), 'alfred-lang-shots-'));
const userCfg = path.join(profile, 'butler-user.toml');
writeFileSync(userCfg, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n'); // no gui.tour: a first start, the tour is shown
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
rmSync(demo, { recursive: true, force: true });
mkdirSync(demo, { recursive: true });
writeFileSync(path.join(demo, 'notes.md'), '# Demo project\n\nFirst draft of the notes.\n');
mkdirSync(shots, { recursive: true });

let app = null, browser = null, page = null;
const launch = () => spawn(exe, [], { stdio: 'ignore', env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9227', WEBVIEW2_USER_DATA_FOLDER: profile, BUTLER_USER_CONFIG: userCfg } });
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
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9227'); page = browser.contexts()[0]?.pages()[0]; } catch { /* not up yet */ }
  }
  assert(page, 'no window over CDP');
  page.on('pageerror', (e) => console.error('PAGEERROR', e.message));
  await page.setViewportSize({ width: 1100, height: 720 });
  await page.waitForSelector('#v-home:not([hidden])');
}
const results = [];
const step = async (name, f) => { try { await f(); results.push([name, 'PASS']); } catch (e) { results.push([name, 'FAIL ' + String(e.message).split('\n')[0]]); throw e; } };
const nav = (v) => page.click(`#nav button[data-view="${v}"]`);
const pick = async (code) => { await page.selectOption('#lang', code); await page.waitForFunction((c) => document.documentElement.lang === c && document.getElementById('lang').value === c, code); await sleep(100); }; // the texts arrive a moment after the change
const dlgOpen = () => page.evaluate(() => document.getElementById('lang-dlg').open);
const warnShown = () => page.evaluate(() => !document.getElementById('lang-warn').hidden);
const focusId = () => page.evaluate(() => document.activeElement?.id);
const waitDlg = (open) => page.waitForFunction((o) => document.getElementById('lang-dlg').open === o, open, { timeout: 8000 });
const theme = (t) => page.evaluate((x) => { applyTheme(x); }, t);

// WCAG contrast from computed rgb() strings.
const rgba = (s) => { const m = s.match(/[\d.]+/g).map(Number); return { r: m[0], g: m[1], b: m[2], a: m[3] ?? 1 }; };
const lum = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b); };
const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
const warnContrast = async () => {
  const s = await page.evaluate(() => {
    const w = document.getElementById('lang-warn'), cs = (e) => getComputedStyle(e);
    return { bg: cs(w).backgroundColor, texts: [...w.querySelectorAll('strong, span[data-lw], a')].filter((e) => e.getClientRects().length).map((e) => cs(e).color) };
  });
  return Math.min(...s.texts.map((t) => ratio(rgba(t), rgba(s.bg))));
};

try {
  await start();
  const contrasts = [];
  await step('menu order is English, Tamil, Hindi, and the page keeps no list of its own', async () => {
    assert.deepEqual(await page.$$eval('#lang option', (o) => o.map((x) => x.value)), ['en', 'ta', 'hi']);
    assert.equal(await page.evaluate(() => typeof LANG_CODES), 'undefined');
    assert.equal(await warnShown(), false, 'warning in English');
    assert.equal(await dlgOpen(), false);
  });
  await step('a change during the tour does not break it; the popup comes when the tour is closed', async () => {
    await page.waitForSelector('.tour-pop');
    await page.evaluate(() => { const s = document.getElementById('lang'); s.value = 'ta'; s.dispatchEvent(new Event('change')); });
    await page.waitForFunction(() => !document.getElementById('lang-warn').hidden);
    assert.equal(await dlgOpen(), false, 'popup over the tour');
    assert.equal(await page.locator('.tour-pop').count(), 1, 'tour gone');
    await page.click('#tour-skip');
    await waitDlg(true);
    await page.keyboard.press('Escape');
    await waitDlg(false);
    await page.waitForFunction(() => document.activeElement?.id === 'lang', null, { timeout: 3000 }); // the close event comes a moment after the dialog is closed
    await pick('en');
  });
  for (const [code, how] of [['ta', 'button'], ['hi', 'Esc'], ['ta', 'Esc'], ['hi', 'button']]) {
    await step(`change to ${code}: popup opens, closes with ${how}, focus returns to the menu`, async () => {
      await pick(code);
      await waitDlg(true);
      const d = await page.evaluate(() => {
        const dlg = document.getElementById('lang-dlg');
        return { own: dlg.querySelector('.lw-own h2').textContent, en: dlg.querySelector('.lw-en h2').textContent, ownLang: dlg.querySelector('.lw-own').lang, enLang: dlg.querySelector('.lw-en').lang, label: document.getElementById(dlg.getAttribute('aria-labelledby')).textContent };
      });
      assert.equal(d.en, 'This translation is not checked');
      assert(d.own && d.own !== d.en && d.label === d.own, JSON.stringify(d));
      assert.equal(d.ownLang, code); assert.equal(d.enLang, 'en');
      if (how === 'Esc') await page.keyboard.press('Escape'); else await page.click('#lang-dlg-close');
      await waitDlg(false);
      await page.waitForFunction(() => document.activeElement?.id === 'lang', null, { timeout: 3000 }); // the close event comes a moment after the dialog is closed
      assert.equal(await warnShown(), true);
      await pick('en'); // the next change shows the popup again
      assert.equal(await warnShown(), false);
      assert.equal(await dlgOpen(), false);
    });
  }
  await step('Tamil: the warning is on every page, once in the language and once in English, without new announcements', async () => {
    await pick('ta'); await waitDlg(true); await page.click('#lang-dlg-close'); await waitDlg(false);
    await page.fill('#path', demo);
    await page.click('#create');
    await page.waitForSelector('#status li');
    const w = await page.evaluate(() => {
      const e = document.getElementById('lang-warn');
      return { first: e === document.querySelector('.content').firstElementChild, role: e.getAttribute('role'), close: !!e.querySelector('button'), own: e.querySelector('.lw-own').lang, en: e.querySelector('.lw-en').lang, enText: e.querySelector('.lw-en [data-lw="lang.warn.text"]').textContent, word: e.querySelector('.lw-en strong').textContent, ownText: e.querySelector('.lw-own span').textContent, href: e.querySelector('a').href };
    });
    assert(w.first && w.role === 'status' && !w.close);
    assert.equal(w.own, 'ta'); assert.equal(w.en, 'en'); assert.equal(w.word, 'Warning');
    assert.equal(w.enText, 'No native speaker has checked this translation yet, so some words may be wrong.');
    assert(/[\u0B80-\u0BFF]/.test(w.ownText), w.ownText);
    assert(w.href.startsWith('https://docs.google.com/forms/'), w.href);
    await page.evaluate(() => { window.__mut = 0; new MutationObserver((r) => { window.__mut += r.length; }).observe(document.getElementById('lang-warn'), { subtree: true, childList: true, characterData: true, attributes: true }); });
    for (const v of ['home', 'changes', 'versions', 'branches', 'settings', 'about']) {
      await nav(v);
      assert.equal(await warnShown(), true, `warning missing on ${v}`);
      const top = await page.evaluate(() => document.getElementById('lang-warn').getBoundingClientRect().bottom <= document.querySelector('.view:not([hidden]), main .view:not([hidden])').getBoundingClientRect().top + 1);
      assert(top, `warning overlaps the page ${v}`);
    }
    assert.equal(await page.evaluate(() => window.__mut), 0, 'the warning changed at a page change');
    await nav('home');
  });
  await step('the warning stays after a restart, without a popup; Hindi too', async () => {
    await browser.close().catch(() => {}); await kill(); await sleep(1500); await start();
    await page.waitForFunction(() => document.documentElement.lang === 'ta');
    assert.equal(await warnShown(), true);
    assert.equal(await dlgOpen(), false);
    assert.equal(await page.$eval('#lang', (s) => s.value), 'ta');
  });
  await step('contrast of at least 4.5:1, no overflow and no hidden content at 800 px and at 200% zoom; pictures', async () => {
    for (const code of ['ta', 'hi']) {
      if (code === 'hi') { await pick('hi'); await waitDlg(true); await page.click('#lang-dlg-close'); await waitDlg(false); }
      for (const t of ['light', 'dark', 'oled']) {
        await theme(t);
        await page.evaluate(() => { document.getElementById('upd-banner').hidden = true; }); // a real update check may show it; not part of this picture
        const c = await warnContrast();
        contrasts.push(`${code}/${t} ${c.toFixed(2)}`);
        assert(c >= 4.5, `${code} ${t}: ${c}`);
        for (const w of [1100, 800, 400]) { // 400 CSS px is 800 px at 200% zoom
          await page.setViewportSize({ width: w, height: 720 });
          await page.evaluate(() => scrollTo(0, 0));
          const m = await page.evaluate(() => {
            const e = document.getElementById('lang-warn'), r = e.getBoundingClientRect(), v = document.querySelector('#v-home').getBoundingClientRect();
            return { h: r.height, over: e.scrollWidth - e.clientWidth, doc: document.documentElement.scrollWidth - document.documentElement.clientWidth, gap: v.top - r.bottom, right: r.right - innerWidth };
          });
          assert(m.over <= 0 && m.gap >= 0, `${code} ${t} ${w}: ${JSON.stringify(m)}`);
          if (w >= 800) assert(m.h <= 130 && m.doc <= 0, `${code} ${t} ${w}: ${JSON.stringify(m)}`);
          if (t === 'light' || w !== 400) await page.screenshot({ path: path.join(shots, `${code}-${t}-${w}.png`) });
        }
        await page.setViewportSize({ width: 1100, height: 720 });
      }
      await theme('light');
      if (code === 'ta') await page.screenshot({ path: path.join(guideImg, 'language.png'), clip: { x: 0, y: 0, width: 1100, height: 400 } });
    }
    // the popup itself, in two themes
    await pick('en'); await pick('ta'); await waitDlg(true);
    await page.screenshot({ path: path.join(shots, 'popup-ta-light.png') });
    await theme('oled'); await page.screenshot({ path: path.join(shots, 'popup-ta-oled.png') });
    await page.click('#lang-dlg-close'); await waitDlg(false);
    await theme('light');
  });
  await step('quick changes ta, hi, en, ta with a slow first answer: text, lang, menu, warning and popup agree', async () => {
    await page.evaluate(() => {
      const old = window.__TAURI__, inv = old.core.invoke.bind(old.core); let n = 0;
      window.__TAURI__ = { ...old, dialog: old.dialog, core: { ...old.core, invoke: async (c, a) => { const r = inv(c, a); if (c === 'call' && a.cmd === 'i18n' && a.args.lang === 'ta' && n++ === 0) await new Promise((x) => setTimeout(x, 1500)); return r; } } };
    });
    await pick('en');
    await page.evaluate(async () => { // the first answer (ta) arrives last
      const s = document.getElementById('lang'), go = (v) => { s.value = v; s.dispatchEvent(new Event('change')); };
      go('ta'); go('hi'); go('en'); go('ta');
    });
    await sleep(2500);
    const r = await page.evaluate(() => ({ lang: document.documentElement.lang, menu: document.getElementById('lang').value, label: document.querySelector('label[for=lang]').textContent, warn: !document.getElementById('lang-warn').hidden, ownLang: document.querySelector('#lang-warn .lw-own').lang, dlg: document.getElementById('lang-dlg').open, T: state.T['lang.label'] }));
    assert.deepEqual([r.lang, r.menu, r.warn, r.ownLang, r.dlg], ['ta', 'ta', true, 'ta', true], JSON.stringify(r));
    assert.equal(r.label, r.T);
    await page.click('#lang-dlg-close'); await waitDlg(false);
    await pick('en');
  });
  await step('the link in the popup has contrast of at least 4.5:1 in light, dark and OLED', async () => {
    await pick('ta'); await waitDlg(true);
    for (const t of ['light', 'dark', 'oled']) {
      await theme(t);
      const s = await page.evaluate(() => { const cs = getComputedStyle; const a = document.querySelector('#lang-dlg a'); return { fg: cs(a).color, bg: cs(document.getElementById('lang-dlg')).backgroundColor }; });
      const c = ratio(rgba(s.fg), rgba(s.bg));
      contrasts.push(`popup-link ${t} ${c.toFixed(2)}`);
      assert(c >= 4.5, `${t}: ${c}`);
    }
    await theme('light');
    await page.click('#lang-dlg-close'); await waitDlg(false);
    await pick('en');
  });
  await step('back to English: both are gone', async () => {
    await pick('en');
    assert.equal(await warnShown(), false);
    assert.equal(await dlgOpen(), false);
    assert.equal(await page.evaluate(() => document.getElementById('lang-warn').getBoundingClientRect().height), 0);
  });
  await step('with the mark set to checked: neither shows', async () => {
    await page.evaluate(() => state.langs.forEach((l) => { l.checked = true; }));
    for (const c of ['ta', 'hi']) {
      await pick(c);
      await page.waitForFunction((x) => document.documentElement.lang === x, c);
      assert.equal(await warnShown(), false, `${c} warning`);
      assert.equal(await dlgOpen(), false, `${c} popup`);
    }
    await pick('en');
  });
  console.log('LANG-CONTRAST ' + contrasts.join(' | '));
  console.log('PICTURES ' + shots);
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
