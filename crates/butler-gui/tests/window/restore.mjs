// SPEC-011 AC-6, port 9238. Save and replace folders and versions using synthetic files under C:/demo.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import { close, entries, openBtn, pickBtn } from './menu.mjs';
import { projectWindow } from './project-window.mjs';

await projectWindow('restore', 9238, async ({ base, page, cli, openProject, question, answer, writes }) => {
  const [demo, other, folder, whole] = ['work', 'other', 'folder-copy', 'version-copy'].map((name) => path.join(base, name));
  const names = Array.from({ length: 12 }, (_, i) => `notes/${String(i).padStart(2, '0')}.txt`);
  const read = (d, file) => readFileSync(path.join(d, file), 'utf8');
  const put = (file, text) => writeFileSync(path.join(demo, file), text);
  mkdirSync(path.join(demo, 'notes/sub'), { recursive: true });
  mkdirSync(other);
  cli(other, 'init', '.');
  writeFileSync(path.join(other, 'top.txt'), 'other project');
  cli(demo, 'init', '.');
  for (const n of names) put(n, `saved ${n}`);
  put('notes/sub/keep.txt', 'unchanged');
  put('top.txt', 'first');
  cli(demo, 'commit', '-m', 'First version');
  put('top.txt', 'middle');
  cli(demo, 'commit', '-m', 'Only top changed');
  put('top.txt', 'latest');
  put(names[0], 'latest');
  cli(demo, 'commit', '-m', 'Latest version');
  const id = JSON.parse(cli(demo, '--json', 'log')).commits[1].id;
  const choose = (to) => page.evaluate((p) => { window.__TAURI__.dialog.open = async () => p; }, to);
  const saved = (to) => page.waitForFunction((p) => !running.size && document.getElementById('notice').textContent.includes(p), to);
  const back = 'Go back to this version (replace)', copy = 'Save a copy of this folder';
  const actions = '#saved-folders button[aria-label="Actions for notes"]';
  await openProject(demo);
  await page.click('#nav button[data-view=versions]');
  await page.locator('#timeline li > button', { hasText: 'Only top changed' }).first().click();
  await page.waitForSelector('#v-actions:enabled');
  await page.click('#version-folders summary');
  await page.waitForSelector(actions);
  assert.equal(await page.locator('#saved-folders li').count(), 2, 'includes the unchanged subfolder');
  assert.equal(await page.locator('#files button').count(), 1, 'only top.txt changed in this version');
  await openBtn(page, actions);
  const items = [{ text: copy, off: '', danger: false }, { text: back, off: '', danger: true }];
  assert.deepEqual(await entries(page), items);
  assert.equal(await page.locator('#ctx hr + button.ctx-danger:last-child').count(), 1);
  await close(page);
  await choose(folder);
  await page.locator('#saved-folders li').first().click({ button: 'right' });
  await page.waitForSelector('#ctx:not([hidden])');
  assert.deepEqual(await entries(page), items);
  await page.keyboard.press('Enter');
  await saved(folder);
  for (const n of names) assert.equal(read(folder, n), `saved ${n}`);
  assert.equal(read(folder, 'notes/sub/keep.txt'), 'unchanged');
  assert(!existsSync(path.join(folder, 'top.txt')));
  assert.equal(read(demo, names[0]), 'latest');

  // Right-click a different version while the middle one stays selected.
  mkdirSync(whole);
  await choose(whole);
  await page.locator('#timeline li > button', { hasText: 'First version' }).first().click({ button: 'right' });
  await page.click('#ctx button:has-text("Save a copy of this version")');
  await saved(whole);
  assert.equal(read(whole, 'top.txt'), 'first');
  assert.equal(read(whole, 'notes/sub/keep.txt'), 'unchanged');
  assert.equal(await page.textContent('#selected'), 'Only top changed');
  await pickBtn(page, '#v-actions', 'Save a copy of this version');
  await page.waitForSelector('#error:not([hidden])');
  assert.match(await page.textContent('#error'), /not empty/);
  assert.equal(read(whole, 'top.txt'), 'first');

  // Clean: one short question. No file changes before Yes.
  for (const yes of [false, true]) {
    await pickBtn(page, '#v-actions', back);
    assert.equal(await question(), `Replace project files with the copies from version ${id.slice(0, 12)}?`);
    assert.equal(read(demo, 'top.txt'), 'latest');
    await answer(yes);
    assert.equal(read(demo, 'top.txt'), yes ? 'middle' : 'latest');
  }
  assert.equal((await writes()).filter((c) => c === 'restore_replace').length, 1);

  // Dirty: ten names, the remaining count, and neither the unrelated draft nor the extra file.
  for (const n of names) put(n, `draft ${n}`);
  put('notes/extra.txt', 'extra');
  put('top.txt', 'outside');
  await page.focus(actions);
  await page.keyboard.press('Enter');
  await page.waitForSelector('#ctx:not([hidden])');
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  const q = await question();
  assert.match(q, /Replace files in “notes”/);
  assert.match(q, /lose unsaved changes.*\(12\)/);
  assert.deepEqual(q.split('\n').slice(3), [...names.slice(0, 10), 'and 2 more']);
  assert(!q.includes('top.txt') && !q.includes('extra.txt'));
  for (const n of names) assert.equal(read(demo, n), `draft ${n}`);
  await answer(false);
  assert.equal((await writes()).filter((c) => c === 'restore_replace').length, 1);

  await pickBtn(page, actions, back);
  assert.equal(await question(), q);
  put(names[11], 'edited during the question'); // one of the two names beyond the cut
  await answer(true);
  assert.match(await page.textContent('#error'), /may have changed/);
  assert.equal(read(demo, names[11]), 'edited during the question');
  assert.equal(read(demo, names[0]), `draft ${names[0]}`);
  await pickBtn(page, actions, back);
  assert.equal(await question(), q);
  await answer(true);
  for (const n of names) assert.equal(read(demo, n), `saved ${n}`);
  assert.equal(read(demo, 'notes/extra.txt'), 'extra');
  assert.equal(read(demo, 'top.txt'), 'outside');

  await pickBtn(page, '#v-actions', back);
  assert.match(await question(), /unsaved changes.*\(1\):\ntop\.txt$/);
  const before = await writes();
  await openProject(other);
  await answer(true);
  assert.deepEqual(await writes(), before, 'a late Yes sent no request');
  assert.equal(read(other, 'top.txt'), 'other project');
  assert.equal(read(demo, 'top.txt'), 'outside');

  // The folder chooser is asynchronous too. Even reopening the same project invalidates its answer.
  await openProject(demo);
  await page.click('#nav button[data-view=versions]');
  await page.evaluate(() => { window.__TAURI__.dialog.open = () => new Promise((resolve) => { window.__chosen = resolve; }); });
  await page.locator('#timeline li > button', { hasText: 'First version' }).first().click({ button: 'right' });
  await page.click('#ctx button:has-text("Save a copy of this version")');
  await page.waitForFunction(() => !!window.__chosen);
  await openProject(other);
  await openProject(demo);
  const stale = path.join(base, 'stale');
  await page.evaluate((p) => window.__chosen(p), stale);
  await page.waitForFunction(() => !running.size);
  assert.deepEqual(await writes(), before, 'a late choice sent no request');
  assert(!existsSync(stale));
});
console.log('PASS restore (AC-6)');
