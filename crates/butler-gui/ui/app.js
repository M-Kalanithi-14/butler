'use strict';
// Every action goes to the Rust side (butler-gui `call`), which uses butler-core directly.
const $ = (id) => document.getElementById(id);
const call = (cmd, args = {}) => {
  const t = window.__TAURI__;
  if (!t) return Promise.reject('Open this page in the Alfred app.');
  return t.core.invoke('call', { cmd, args: { ...(state.repo ? { repo: state.repo } : {}), ...args } });
};
const state = { repo: '', T: {}, rev: null, file: null, pick: null, view: 'home' };
const recent = () => JSON.parse(localStorage.getItem('recent') || '[]');
const ICONS = { docx: '📄', doc: '📄', xlsx: '📊', csv: '📊', pptx: '📽️', pdf: '📕', png: '🖼️', jpg: '🖼️', jpeg: '🖼️', dcm: '🩻', txt: '📝', md: '📝', json: '🧾', ipynb: '📓' };
const icon = (p) => ICONS[(p.split('.').pop() || '').toLowerCase()] || '📁';
const when = (t, tz) => new Date((t + tz * 60) * 1000).toISOString().replace('T', ' ').slice(0, 16);

function fail(e) {
  const box = $('error');
  box.textContent = `${state.T['error.prefix'] || ''} ${e}`;
  box.hidden = false;
}
const guard = (f) => async (...a) => { $('error').hidden = true; try { await f(...a); } catch (e) { fail(e); } };

function row(list, text, onclick, meta, current) {
  const li = document.createElement('li');
  const b = document.createElement('button');
  b.textContent = text;
  if (meta) { const m = document.createElement('span'); m.className = 'meta'; m.textContent = ' ' + meta; b.append(m); }
  if (current) b.setAttribute('aria-current', 'true');
  b.onclick = guard(onclick);
  li.append(b);
  list.append(li);
}

async function setLang(code) {
  state.T = await window.__TAURI__.core.invoke('call', { cmd: 'i18n', args: { lang: code } });
  document.documentElement.lang = code;
  document.querySelectorAll('[data-i18n-title]').forEach((e) => { e.title = state.T[e.dataset.i18nTitle] || e.title; });
  document.querySelectorAll('[data-i18n]').forEach((e) => { e.textContent = state.T[e.dataset.i18n] || e.textContent; });
  localStorage.setItem('lang', code);
  $('nav').setAttribute('aria-label', state.T['nav.label'] || 'Main');
  $('diff').srcdoc = '';
}

async function refresh() {
  const st = await call('status');
  const ul = $('status'); ul.replaceChildren();
  $('clean').hidden = !st.clean;
  const groups = [['added', 'status.added'], ['modified', 'status.modified'], ['deleted', 'status.deleted'], ['conflicted', 'status.conflicted']];
  for (const [k, label] of groups) for (const p of st[k]) row(ul, `${icon(p)} ${p}`, () => pickFile(p, null), state.T[label], state.file === p);
  const tl = await call('timeline', { limit: 100 });
  const tu = $('timeline'); tu.replaceChildren();
  $('timeline-empty').hidden = tl.length > 0;
  const line = (c) => {
    const refs = c.refs.length ? ` (${c.refs.join(', ')})` : '';
    const rv = c.reviews ? ` [${c.reviews}]` : '';
    return [`${c.message}${refs}${rv}`, `${c.author} · ${when(c.time, c.tz_offset_min)}`];
  };
  // Consecutive autosave commits collapse into one expandable group.
  for (let i = 0; i < tl.length;) {
    let j = i;
    while (j < tl.length && tl[j].kind === 'Autosave') j++;
    if (j - i < 2) {
      const [m, meta] = line(tl[i]);
      row(tu, m, () => pickVersion(tl[i].id), meta, state.rev === tl[i].id);
      i++;
      continue;
    }
    const li = document.createElement('li');
    const b = document.createElement('button');
    b.textContent = `${j - i} ${state.T['timeline.autosaves']}`;
    b.setAttribute('aria-expanded', 'false');
    const inner = document.createElement('ul'); inner.className = 'list group'; inner.hidden = true;
    for (const c of tl.slice(i, j)) { const [m, meta] = line(c); row(inner, m, () => pickVersion(c.id), meta, state.rev === c.id); }
    b.onclick = () => { inner.hidden = !inner.hidden; b.setAttribute('aria-expanded', String(!inner.hidden)); };
    li.append(b, inner); tu.append(li);
    i = j;
  }
  await showReviews();
}

async function showReviews() {
  const ul = $('reviews'); ul.replaceChildren();
  const list = await call('reviews', state.rev ? { rev: state.rev } : {});
  $('reviews-empty').hidden = list.length > 0;
  for (const r of list) row(ul, `${r.verdict}: ${r.reviewer}${r.message ? ' — ' + r.message : ''}`, async () => {}, r.valid ? '' : '⚠');
  $('review-actions').hidden = !state.rev;
}

async function pickVersion(id) {
  state.rev = id; state.file = null;
  const s = await call('show', { rev: id });
  $('selected').textContent = s.message;
  const ul = $('files'); ul.replaceChildren();
  $('files-empty').hidden = true;
  for (const f of s.files) row(ul, `${icon(f.path)} ${f.path}`, () => pickFile(f.path, id), f.status);
  $('file-actions').hidden = true;
  await showReviews();
}

async function pickFile(path, rev) {
  state.file = path; state.pick = rev;
  $('notice').textContent = '';
  $('selected').textContent = path;
  $('file-actions').hidden = false;
  $('copy').hidden = $('replace').hidden = !rev;
  const d = await call('diff', rev ? { rev, path } : { path });
  $('diff').srcdoc = d.html;
  const ul = $('history'); ul.replaceChildren();
  const hist = await call('history', { path });
  $('history-empty').hidden = hist.length > 0;
  for (const h of hist) row(ul, h.message, () => pickFile(path, h.id), `${h.author} · ${when(h.time, h.tz_offset_min)}`);
}

async function restore(mode) {
  if (mode === 'replace' && !confirm(state.T['restore.confirm'])) return;
  const r = await call('restore', { rev: state.pick, path: state.file, mode });
  $('notice').textContent = `${state.T['restore.done']} ${r.to || r.restored.join(', ')}`;
  await refresh();
}

async function open(path) {
  await call('open', { repo: path });
  state.repo = path;
  localStorage.setItem('recent', JSON.stringify([path, ...recent().filter((p) => p !== path)].slice(0, 8)));
  $('app').hidden = false;
  await refresh();
  showView('changes');
}

function renderRecent() {
  const ul = $('recent'); ul.replaceChildren();
  const r = recent();
  $('recent-empty').hidden = r.length > 0;
  for (const p of r) row(ul, p, async () => { $('path').value = p; await open(p); });
}

async function showBranches() {
  const ul = $('branches'); ul.replaceChildren();
  const list = await call('branches');
  $('branches-empty').hidden = list.length > 0;
  for (const b of list) {
    const li = document.createElement('li');
    li.className = 'row';
    const name = document.createElement('span');
    name.textContent = `${b.name}${b.current ? ' (' + state.T['branches.current'] + ')' : ''}`;
    if (b.current) name.setAttribute('aria-current', 'true');
    li.append(name);
    const meta = document.createElement('span'); meta.className = 'meta'; meta.textContent = b.subject; li.append(meta);
    if (!b.current) {
      const sw = document.createElement('button'); sw.textContent = state.T['branches.switch'];
      sw.onclick = guard(async () => {
        try { await call('switch', { name: b.name }); } catch (e) {
          if (!/uncommitted|not committed/.test(String(e)) || !confirm(state.T['branches.carry'])) throw e;
          await call('switch', { name: b.name, carry: true });
        }
        await refresh(); await showBranches();
      });
      const mg = document.createElement('button'); mg.textContent = state.T['branches.merge'];
      mg.onclick = guard(async () => {
        const r = await call('merge', { branch: b.name });
        $('notice').textContent = `${state.T['branches.merged']} ${r.outcome}`;
        if (r.conflicts.length) fail(`${state.T['branches.conflicts']} ${r.conflicts.map((c) => c.path).join(', ')}`);
        await refresh(); await showBranches();
      });
      li.append(sw, mg);
    }
    ul.append(li);
  }
}

async function showView(v) {
  state.view = v;
  $('notice').textContent = v === 'changes' && !state.file ? state.T['diff.none'] || '' : '';
  document.querySelectorAll('.view').forEach((s) => { s.hidden = !s.dataset.view.split(' ').includes(v); });
  document.querySelectorAll('#nav button').forEach((b) => {
    b.disabled = 'needsRepo' in b.dataset && !state.repo;
    if (b.dataset.view === v) b.setAttribute('aria-current', 'page'); else b.removeAttribute('aria-current');
  });
  if (v === 'home') renderRecent();
  if (v === 'branches') await showBranches();
  if (v === 'settings') await loadSettings();
}

function applyTheme(t) {
  if (t === 'light' || t === 'dark') document.documentElement.dataset.theme = t; else delete document.documentElement.dataset.theme;
  localStorage.setItem('theme', t);
}

async function loadSettings() {
  const c = await call('config_get', { repo: null });
  $('aname').value = c['user.name'] || '';
  $('aemail').value = c['user.email'] || '';
}

window.addEventListener('DOMContentLoaded', async () => {
  const sel = $('lang');
  const t = window.__TAURI__;
  applyTheme(localStorage.getItem('theme') || 'system');
  $('theme').value = localStorage.getItem('theme') || 'system';
  if (!t) { fail('Open this page in the Alfred app.'); return; }
  for (const l of await t.core.invoke('call', { cmd: 'languages', args: {} })) sel.add(new Option(l.name, l.code));
  sel.value = localStorage.getItem('lang') || 'en';
  sel.onchange = () => setLang(sel.value);
  await setLang(sel.value);
  const v = await call('version');
  $('v-alfred').textContent = $('v-butler').textContent = v.version;
  document.querySelectorAll('#nav button').forEach((b) => { b.onclick = guard(() => showView(b.dataset.view)); });
  $('browse').onclick = guard(async () => {
    const p = await t.dialog.open({ directory: true });
    if (p) $('path').value = p;
  });
  $('open').onclick = guard(() => open($('path').value.trim()));
  $('create').onclick = guard(async () => { const p = $('path').value.trim(); await call('init', { repo: p }); await open(p); });
  $('theme').onchange = () => applyTheme($('theme').value);
  $('ssave').onclick = guard(async () => {
    await call('config_set', { global: true, key: 'user.name', value: $('aname').value });
    await call('config_set', { global: true, key: 'user.email', value: $('aemail').value });
    $('notice').textContent = state.T['settings.saved'];
  });
  $('bcreate').onclick = guard(async () => { await call('branch_create', { name: $('bname').value.trim() }); $('bname').value = ''; await showBranches(); });
  $('save').onclick = () => $('dlg').showModal();
  $('commit-form').onsubmit = guard(async (e) => {
    if (e.submitter && e.submitter.value !== 'ok') return;
    await call('commit', { message: $('msg').value, reason: $('reason').value });
    $('msg').value = ''; $('reason').value = ''; await refresh();
  });
  $('push').onclick = guard(async () => { await call('push'); await refresh(); });
  $('pull').onclick = guard(async () => { await call('pull'); await refresh(); });
  $('copy').onclick = guard(() => restore('copy'));
  $('replace').onclick = guard(() => restore('replace'));
  $('lock').onclick = guard(async () => { await call('lock', { path: state.file }); });
  $('unlock').onclick = guard(async () => { await call('unlock', { path: state.file }); });
  document.querySelectorAll('[data-verdict]').forEach((b) => {
    b.onclick = guard(async () => { await call('review', { rev: state.rev, verdict: b.dataset.verdict, message: $('rmsg').value }); $('rmsg').value = ''; await showReviews(); });
  });
  await guard(loadSettings)();
  await showView('home');
});
