// Shared setup for the lock and restore tests. Each run owns one new folder, including the WebView2 profile.
import { chromium } from 'playwright-core';
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.env.ALFRED_DEBUG_EXE || process.env.ALFRED_EXE || path.resolve(here, '../../src-tauri/target/release/butler-desktop.exe');
const butler = process.env.BUTLER_EXE || path.resolve(here, '../../../../target/release/butler.exe');

export async function projectWindow(name, port, test) {
  mkdirSync('C:/demo', { recursive: true });
  const base = mkdtempSync(path.join('C:/demo', `alfred-${name}-`));
  const env = { ...process.env, BUTLER_USER_CONFIG: path.join(base, 'user.toml') };
  const cli = (cwd, ...args) => execFileSync(butler, args, { cwd, env, stdio: 'pipe' }).toString();
  let app, browser, page;
  const errors = [];
  try {
    writeFileSync(env.BUTLER_USER_CONFIG, '[user]\nname = "Demo User"\nemail = "demo@example.com"\n[gui]\ntour = "done"\nlanguage = "en"\n');
    app = spawn(exe, [], { cwd: base, stdio: 'ignore', env: { ...env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, WEBVIEW2_USER_DATA_FOLDER: path.join(base, 'profile'),
    } });
    for (let i = 0; !page && i < 80; i++) {
      await new Promise((resolve) => setTimeout(resolve, 500));
      try {
        browser ??= await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
        page = browser.contexts()[0]?.pages()[0];
      } catch { /* the window is starting */ }
    }
    assert(page, 'no Alfred window over CDP');
    page.on('pageerror', (e) => errors.push(e.message));
    await page.setViewportSize({ width: 1100, height: 1000 });
    await page.waitForSelector('#v-home:not([hidden])');
    const openProject = async (folder) => {
      await page.click('#nav button[data-view=home]');
      await page.fill('#path', folder);
      await page.click('#open');
      await page.waitForFunction((p) => document.getElementById('bar-repo').textContent === p && state.view === 'changes', folder);
    };
    // Hold the real asynchronous question open until the test has checked the files and the requests.
    await page.evaluate(() => {
      window.confirm = (text) => new Promise((resolve) => { window.__question = text; window.__answer = resolve; });
      const old = window.__TAURI__, invoke = old.core.invoke.bind(old.core);
      window.__writes = [];
      window.__TAURI__ = { ...old, dialog: old.dialog, core: { ...old.core, invoke: (cmd, x) => {
        if (['unlock', 'restore_copy', 'restore_replace', 'restore'].includes(x?.cmd)) window.__writes.push(x.cmd);
        return invoke(cmd, x);
      } } };
    });
    const question = async () => {
      await page.waitForFunction(() => window.__answer && !running.size);
      return page.evaluate(() => window.__question);
    };
    const answer = async (yes) => {
      await page.evaluate((v) => { window.__answer(v); window.__answer = null; }, yes);
      await page.waitForFunction(() => !asking && !running.size);
    };
    const writes = () => page.evaluate(() => window.__writes);
    await test({ base, page, cli, openProject, question, answer, writes });
    assert.deepEqual(errors, []);
  } finally {
    await browser?.close().catch(() => {});
    if (app?.pid && app.exitCode === null) {
      try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* already closed */ }
    }
    rmSync(base, { recursive: true, force: true, maxRetries: 15, retryDelay: 100 });
  }
}
