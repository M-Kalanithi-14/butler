// Exercise the real startup and banner code without WebView2 or a package manager.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

const read = (file) => readFileSync(new URL(file, import.meta.url), 'utf8');
const js = read('../ui/app.js');
const updates = js.slice(js.indexOf('const plainNotes ='), js.indexOf('// Guided tour'));
const catalogue = read('../src/i18n.rs');
const url = 'https://github.com/M-Kalanithi-14/butler/releases';
for (const [i, lang] of ['en', 'hi', 'ta'].entries()) {
  const T = {};
  for (const key of ['update.managed', 'update.package', 'update.package_only', 'update.available']) {
    T[key] = catalogue.split(`("${key}", "`)[i + 1].split('"')[0];
  }
  for (const [managed, page] of [['sudo dnf upgrade alfred-butler', url], ['', url], ['scoop update Alfred', null], ['winget upgrade MK.Alfred', null]]) {
    const nodes = {}, calls = [];
    const $ = id => nodes[id] ??= { hidden: true };
    const appCall = async () => ({ mode: 'download', managed, download_page: page });
    const invoke = async c => {
      if (c === 'update_report') return null;
      calls.push(c);
      return { version: '9.9.9', managed: c === 'update_prepare' ? managed : undefined };
    };
    await runInNewContext(`let found; ${updates}\nstartUpdates()`, { $, state: { T }, appCall, invoke });
    assert.deepEqual(calls, [page ? 'update_check' : 'update_prepare']);
    const text = $('upd-banner-text').textContent;
    assert.equal(text, $('upd-status').textContent);
    assert(text.includes('9.9.9') && text.includes(managed) && !text.includes('{'));
    assert.equal(text.includes(url), !!page);
    assert.equal($('upd-dl').hidden, !page);
    assert(!$('upd-banner').hidden && $('uinstall').hidden && $('upd-banner-install').hidden);
    if (!page && !i) assert.equal(text, `Alfred 9.9.9 is available. Update it with: ${managed}`);
  }
  console.log(`${lang}: Linux command + page, page only, Scoop and winget command only PASS`);
}
