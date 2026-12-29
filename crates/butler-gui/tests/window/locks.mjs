// SPEC-011 AC-5, port 9237. Two made-up devices and one local project under C:/demo.
import { existsSync, mkdirSync, renameSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import { close, entries, openBtn, pickBtn } from './menu.mjs';
import { projectWindow } from './project-window.mjs';

await projectWindow('locks', 9237, async ({ base, page, cli, openProject, question, answer, writes }) => {
  const [local, a, b, shared, away] = ['Local', 'Asha', 'Bala', 'shared', 'away'].map((n) => path.join(base, n));
  mkdirSync(shared);
  for (const d of [local, a, b]) {
    mkdirSync(d);
    writeFileSync(path.join(d, 'draft.txt'), 'Draft');
    cli(d, 'init', '.');
    cli(d, 'config', 'set', 'user.name', path.basename(d));
    cli(d, 'config', 'set', 'locks.confirm_wait_secs', '0');
    if (d !== local) cli(d, 'remote', 'add', 'origin', shared);
  }
  const locks = (d) => JSON.parse(cli(d, '--json', 'locks')).locks;
  const settings = async (d) => {
    await openProject(d);
    await page.click('#nav button[data-view=settings]');
    await page.waitForSelector('#care-card #care-locks:not([hidden])');
  };
  const actions = '#locks-list button[aria-haspopup=menu]';
  const force = 'Remove their lock (butler unlock --force)';
  const empty = () => page.waitForFunction(() => /No files are locked/.test(document.querySelector('#locks-hint').textContent));

  cli(local, 'lock', 'draft.txt');
  await settings(local);
  await page.waitForSelector(actions);
  assert.match(await page.textContent('#locks-hint'), /No shared folder/);
  assert.equal(await page.isHidden('#error'), true);
  await pickBtn(page, actions, 'Unlock');
  await empty();
  assert.deepEqual(locks(local), []);

  cli(a, 'lock', 'draft.txt', '--note', 'Checking <figures>');
  const [record] = locks(b);
  await settings(a);
  await page.waitForSelector(actions);
  assert.equal(await page.locator(actions).count(), 1);
  const row = await page.textContent('#locks-list li');
  const time = await page.evaluate((t) => new Date(t * 1000).toLocaleString('en'), record.time);
  for (const field of ['draft.txt', 'Asha', record.owner.device, time, 'Checking <figures>']) assert(row.includes(field), field);
  await page.focus(actions);
  await page.keyboard.press('Enter');
  await page.waitForSelector('#ctx:not([hidden])');
  assert.deepEqual(await entries(page), [{ text: 'Unlock', off: '', danger: false }]);
  await page.keyboard.press('Enter');
  await empty();
  assert.deepEqual(locks(b), [], 'releasing here also releases on the shared folder');

  cli(a, 'lock', 'draft.txt', '--note', 'Editing');
  await settings(b);
  await page.waitForSelector(actions);
  assert.match(await page.textContent('#locks-list'), /Ask Asha to unlock/);
  await page.click('#locks-list li', { button: 'right' });
  await page.waitForSelector('#ctx:not([hidden])');
  const items = await entries(page);
  assert.deepEqual(items.map((i) => i.text), ['Unlock', force]);
  assert.match(items[0].off, /Ask Asha/);
  assert(items[1].danger);
  assert.equal(await page.locator('#ctx hr + button.ctx-danger:last-child').count(), 1);
  await page.keyboard.press('Enter'); // a grey entry does nothing
  assert.equal(await page.isVisible('#ctx'), true);
  await close(page);
  await openBtn(page, actions);
  assert.deepEqual(await entries(page), items);
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  const q = await question();
  assert(q.includes('draft.txt') && q.includes('Asha') && q.includes(record.owner.device) && q.includes('lose work'), q);
  assert.equal(locks(b).length, 1);
  await answer(false);
  assert.deepEqual(await writes(), ['unlock', 'unlock']);
  assert.equal(locks(b).length, 1);

  // An answer about a previous project cannot release anything, even on returning to the same project.
  await pickBtn(page, actions, force);
  await question();
  await openProject(local);
  await settings(b);
  await page.waitForSelector(actions);
  await answer(true);
  assert.deepEqual(await writes(), ['unlock', 'unlock']);
  assert.equal(locks(b).length, 1);

  await pickBtn(page, actions, force);
  await question();
  cli(a, 'unlock', 'draft.txt');
  cli(a, 'lock', 'draft.txt', '--note', 'Second edit');
  await answer(true);
  assert.match(await page.textContent('#notice'), /lock has changed/);
  assert.match(await page.textContent('#locks-list'), /Second edit/);
  assert.equal(locks(b).length, 1);
  await pickBtn(page, actions, force);
  await question();
  await answer(true);
  await empty();
  assert.deepEqual(locks(b), []);

  renameSync(shared, away);
  await settings(b);
  await page.waitForFunction(() => /connect the drive/.test(document.querySelector('#locks-hint').textContent));
  assert.equal(await page.isHidden('#error'), true);
  assert.equal(await page.locator(actions).count(), 0);
  assert(!existsSync(shared), 'a disconnected drive stayed disconnected');
  renameSync(away, shared);
  await page.click('#locks-retry');
  await empty();
  assert.equal(await page.isHidden('#locks-retry'), true);
});
console.log('PASS locks (AC-5)');
