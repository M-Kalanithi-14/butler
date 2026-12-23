'use strict';
// Every action goes to the Rust side (butler-gui `call`), which uses butler-core directly.
const $ = (id) => document.getElementById(id);
const call = (cmd, args = {}) => {
  const t = window.__TAURI__;
  if (!t) return Promise.reject('Open this page in the Alfred app.');
  return t.core.invoke('call', { cmd, args: { ...(state.repo ? { repo: state.repo } : {}), ...args } });
};
// Set to the feedback form URL once it exists; the "Send feedback" links stay hidden while empty.
const FEEDBACK_URL = 'https://docs.google.com/forms/d/e/1FAIpQLSdRWFoRvF4u3Csy8uVrl1GZpuF95JDZNZMysz8Any_ON_uItg/viewform';
const THEMES = ['system', 'light', 'dark', 'oled'];
const LANG_CODES = ['en', 'hi', 'ta'];
// Settings in the user config (no repository); errors are shown, not thrown.
const cfgGet = async (key) => (await call('config_get', { key, repo: null })).value;
const saveGui = (key, value) => call('config_set', { global: true, key, value, repo: null }).catch(fail);
const state = { repo: '', T: {}, rev: null, file: null, pick: null, view: 'home' };
// Runs before first paint of the body (script is deferred in <head>).
applyTheme(localStorage.getItem('theme') || 'system');
// Esc dismisses the "?" tooltips (WCAG 1.4.13); hovering or focusing one shows it again.
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') document.querySelectorAll('.hint-wrap').forEach((w) => w.classList.add('dismissed')); });
document.addEventListener('pointerover', (e) => { const w = e.target.closest('.hint-wrap'); if (w) w.classList.remove('dismissed'); });
document.addEventListener('focusin', (e) => { const w = e.target.closest('.hint-wrap'); if (w) w.classList.remove('dismissed'); });
const recent = () => JSON.parse(localStorage.getItem('recent') || '[]');
// Line icons (Lucide shapes, ISC licence); static markup only, never file content.
const SVG = (d) => `<svg class="icon" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${d}</svg>`;
const SHAPES = {
  file: '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>',
  text: '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M16 13H8"/><path d="M16 17H8"/><path d="M10 9H8"/>',
  table: '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 9h18"/><path d="M3 15h18"/><path d="M9 3v18"/>',
  image: '<rect width="18" height="18" x="3" y="3" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/>',
};
const KIND = { docx: 'text', doc: 'text', txt: 'text', md: 'text', pdf: 'text', xlsx: 'table', csv: 'table', png: 'image', jpg: 'image', jpeg: 'image' };
// The diff page follows the app's colour scheme, so dark and OLED show no white block.
const withScheme = (html) => {
  const m = `<meta name="color-scheme" content="${getComputedStyle(document.documentElement).colorScheme}">`;
  return /<head[^>]*>/i.test(html) ? html.replace(/<head[^>]*>/i, (h) => h + m) : m + html;
};
const icon = (p) => SVG(SHAPES[KIND[(p.split('.').pop() || '').toLowerCase()]] || SHAPES.file);
const when = (t, tz) => new Date((t + tz * 60) * 1000).toISOString().replace('T', ' ').slice(0, 16);

function fail(e) {
  const box = $('error');
  box.textContent = `${state.T['error.prefix'] || ''} ${e}`;
  box.hidden = false;
}
const guard = (f) => async (...a) => { $('error').hidden = true; try { await f(...a); } catch (e) { fail(e); } };

function row(list, text, onclick, meta, current, ico) {
  const li = document.createElement('li');
  const b = document.createElement('button');
  if (ico) b.insertAdjacentHTML('afterbegin', ico);
  b.append(text);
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
  document.querySelectorAll('[data-i18n-label]').forEach((e) => { e.setAttribute('aria-label', state.T[e.dataset.i18nLabel] || ''); });
  localStorage.setItem('lang', code);
  $('nav').setAttribute('aria-label', state.T['nav.label'] || 'Main');
  $('diff').srcdoc = '';
}

async function refresh() {
  const st = await call('status');
  const ul = $('status'); ul.replaceChildren();
  $('clean').hidden = !st.clean;
  const groups = [['added', 'status.added'], ['modified', 'status.modified'], ['deleted', 'status.deleted'], ['conflicted', 'status.conflicted']];
  for (const [k, label] of groups) for (const p of st[k]) row(ul, p, () => pickFile(p, null), state.T[label], state.file === p, icon(p));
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
      const c = tl[i];
      const [m, meta] = line(c);
      row(tu, m, () => pickVersion(c.id), meta, state.rev === c.id);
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
  const cur = (await call('branches')).find((b) => b.current);
  $('bar-branch').textContent = cur ? cur.name : '';
  $('bar-repo').textContent = state.repo;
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
  for (const f of s.files) row(ul, f.path, () => pickFile(f.path, id), f.status, false, icon(f.path));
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
  $('diff').srcdoc = withScheme(d.html);
  const ul = $('history'); ul.replaceChildren();
  const hist = await call('history', { path });
  $('history-empty').hidden = hist.length > 0;
  for (const h of hist) row(ul, h.message, () => pickFile(path, h.id), `${h.author} · ${when(h.time, h.tz_offset_min)}`);
}

// The dialog plug-in makes confirm() async: always await it. Only one question at a time; errors and a closed dialog mean "no".
let asking = false;
async function ask(text) {
  if (asking) return false;
  asking = true;
  try { return (await confirm(text)) === true; } catch { return false; } finally { asking = false; }
}

async function restore(mode) {
  const { pick: rev, file: path } = state; // read before the question, the user may click elsewhere meanwhile
  if (mode === 'replace' && !(await ask(state.T['restore.confirm']))) return;
  const r = await call('restore', { rev, path, mode });
  $('notice').textContent = `${state.T['restore.done']} ${r.to || r.restored.join(', ')}`;
  await refresh();
}

async function open(path) {
  await call('open', { repo: path });
  state.repo = path;
  localStorage.setItem('recent', JSON.stringify([path, ...recent().filter((p) => p !== path)].slice(0, 8)));
  $('app').hidden = $('statusbar').hidden = false;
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
          if (!/uncommitted|not committed/.test(String(e)) || !(await ask(state.T['branches.carry']))) throw e;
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
  if (t === 'light' || t === 'dark' || t === 'oled') document.documentElement.dataset.theme = t; else delete document.documentElement.dataset.theme;
  localStorage.setItem('theme', t);
}

async function loadSettings() {
  const c = await call('config_get', { repo: null });
  $('aname').value = c['user.name'] || '';
  $('aemail').value = c['user.email'] || '';
  // Unset means on (the default in SPEC-003).
  $('autoupd').checked = (await cfgGet('update.auto_check')) !== 'false';
}

// Update check and install run in Rust (signed manifest, signed file); the UI only asks and shows progress.
let found = null;
const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const availableText = (u) => state.T['update.available'].replace('{v}', u.version);
async function checkForUpdate(quiet) {
  if (!quiet) $('upd-status').textContent = state.T['update.checking'];
  let u;
  try { u = await invoke('update_check'); } catch (e) {
    if (!quiet) $('upd-status').textContent = `${state.T['update.error']} ${e}`;
    return;
  }
  found = u;
  if (!quiet) {
    $('upd-status').textContent = u ? availableText(u) : state.T['update.current'];
    $('upd-notes').textContent = u?.notes || '';
    $('uinstall').hidden = !u;
  } else if (u) {
    $('upd-banner-text').textContent = availableText(u);
    $('upd-banner').hidden = false;
  }
}
async function installUpdate() {
  if (!found) return;
  const progress = $('upd-progress');
  const ch = new window.__TAURI__.core.Channel();
  ch.onmessage = ([done, total]) => {
    progress.hidden = false;
    if (total) progress.value = Math.round((done * 100) / total); else progress.removeAttribute('value');
  };
  $('upd-status').textContent = state.T['update.installing'];
  $('uinstall').disabled = $('upd-banner-install').disabled = true;
  try {
    // The version on screen is sent back, so the install refuses if the manifest now offers another one.
    await invoke('update_install', { progress: ch, version: found.version });
  } catch (e) {
    progress.hidden = true;
    $('upd-status').textContent = `${state.T['update.error']} ${e}`;
  } finally {
    $('uinstall').disabled = $('upd-banner-install').disabled = false;
  }
}

window.addEventListener('DOMContentLoaded', async () => {
  const sel = $('lang');
  const t = window.__TAURI__;
  $('theme').value = localStorage.getItem('theme') || 'system';
  if (!t) { fail('Open this page in the Alfred app.'); return; }
  for (const l of await t.core.invoke('call', { cmd: 'languages', args: {} })) sel.add(new Option(l.name, l.code));
  sel.value = localStorage.getItem('lang') || 'en';
  sel.onchange = () => { setLang(sel.value); saveGui('gui.language', sel.value); };
  await setLang(sel.value);
  // The user config is the durable copy (WebView2 may not flush localStorage); localStorage gave the first paint.
  const savedTheme = await cfgGet('gui.theme');
  if (THEMES.includes(savedTheme)) { applyTheme(savedTheme); $('theme').value = savedTheme; }
  const savedLang = await cfgGet('gui.language');
  if (savedLang && savedLang !== sel.value && LANG_CODES.includes(savedLang)) { sel.value = savedLang; await setLang(savedLang); }
  const v = await call('version');
  $('v-alfred').textContent = await t.core.invoke('alfred_version');
  $('v-butler').textContent = v.version;
  document.querySelectorAll('.feedback').forEach((a) => { a.href = FEEDBACK_URL; a.hidden = !FEEDBACK_URL; });
  document.querySelectorAll('#nav button').forEach((b) => { b.onclick = guard(() => showView(b.dataset.view)); });
  $('browse').onclick = guard(async () => {
    const p = await t.dialog.open({ directory: true });
    if (p) $('path').value = p;
  });
  $('open').onclick = guard(() => open($('path').value.trim()));
  $('create').onclick = guard(async () => { const p = $('path').value.trim(); await call('init', { repo: p }); await open(p); });
  $('theme').onchange = () => { applyTheme($('theme').value); saveGui('gui.theme', $('theme').value); };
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
  $('copy').onclick = guard(() => restore('copy'));
  $('replace').onclick = guard(() => restore('replace'));
  $('lock').onclick = guard(async () => { await call('lock', { path: state.file }); });
  $('unlock').onclick = guard(async () => { await call('unlock', { path: state.file }); });
  document.querySelectorAll('[data-verdict]').forEach((b) => {
    b.onclick = guard(async () => { await call('review', { rev: state.rev, verdict: b.dataset.verdict, message: $('rmsg').value }); $('rmsg').value = ''; await showReviews(); });
  });
  await guard(loadSettings)();
  $('ucheck').onclick = guard(() => checkForUpdate(false));
  $('uinstall').onclick = guard(installUpdate);
  $('upd-banner-install').onclick = guard(installUpdate);
  $('upd-banner-close').onclick = () => { $('upd-banner').hidden = true; };
  $('autoupd').onchange = () => saveGui('update.auto_check', String($('autoupd').checked));
  // One quiet check per app start, only when the user has not switched it off.
  if ((await cfgGet('update.auto_check')) !== 'false') checkForUpdate(true);
  await showView('home');
});
