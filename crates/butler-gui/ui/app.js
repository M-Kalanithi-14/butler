'use strict';
// Every action goes to the Rust side (butler-gui `call`), which uses butler-core directly.
// `send` is the only place that sends a request, and only four wrappers use it (tests/ui.rs checks this):
//   appCall   requests that name no folder: version, languages, texts, user settings, Explorer menu
//   begin()   a READ for the folder open now; the answer is dropped if a newer read of that kind started or the folder changed
//   task()    a WRITE for the folder open when the user acted; it completes for that folder and reports where the user is
//   at(path)  one request for a folder given by its path (open, create)
const $ = (id) => document.getElementById(id);
const send = (cmd, args) => {
  const t = window.__TAURI__;
  if (!t) return Promise.reject('Open this page in the Alfred app.');
  return t.core.invoke('call', { cmd, args });
};
const appCall = (cmd, args = {}) => send(cmd, args);
const at = (repo) => ({ repo, call: (c, a = {}) => send(c, { ...a, repo }) });
// The Google Form behind "Ask a question or share feedback" (questions get a reply by e-mail); the links stay hidden while this is empty.
const FEEDBACK_URL = 'https://docs.google.com/forms/d/e/1FAIpQLSdRWFoRvF4u3Csy8uVrl1GZpuF95JDZNZMysz8Any_ON_uItg/viewform';
const THEMES = ['system', 'light', 'dark', 'oled'];
// Settings in the user config (no repository); errors are shown, not thrown.
const cfgGet = async (key) => (await appCall('config_get', { key, repo: null })).value;
const saveGui = (key, value) => appCall('config_set', { global: true, key, value, repo: null }).catch(fail);
// One request per kind is current at a time. A slow answer that arrives after a newer request started, or after another
// folder was opened, is dropped (`live()` is false), so it cannot overwrite what is on screen. Every call of an operation
// names its folder explicitly, taken when the operation starts.
const seq = {};
const begin = (name) => {
  const t = (seq[name] = (seq[name] || 0) + 1), repo = state.repo;
  return { repo, live: () => seq[name] === t && state.repo === repo, call: (c, a = {}) => send(c, { ...a, repo }) };
};
// A write belongs to the folder that was open when the user acted, whatever is open when it ends. `owner` is the folder
// a control was drawn for: if another folder is open by now the control is stale and nothing is sent.
const folderName = (p) => p.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || p;
function task(owner) {
  const repo = state.repo;
  if (!repo) throw new Error(state.T['write.nofolder']);
  if (owner && owner !== repo) throw new Error(state.T['write.stale']);
  const here = () => state.repo === repo;
  const where = (m) => state.T['write.elsewhere'].replace('{folder}', folderName(repo)).replace('{what}', () => m);
  return {
    repo, here,
    call: (c, a = {}) => send(c, { ...a, repo }),
    // the result goes to the notice line; from another folder it names the folder
    say: (m) => { $('notice').textContent = here() ? m : where(m); },
    fail: (e) => fail(here() ? e : where(String(e))),
  };
}
const running = new Map(); // key of a running write -> the buttons that show it as busy
const setBusy = (b, on) => { b.classList.toggle('busy', on); if (on) b.setAttribute('aria-busy', 'true'); else b.removeAttribute('aria-busy'); };
// Runs one write. The same write for the same folder cannot be started twice while it runs. Every button that
// asked for it shows a busy state until it ends (a second button pressed meanwhile joins the first).
async function act(key, fn, owner) {
  let t;
  try { t = task(owner); } catch (e) { return fail(e.message); }
  const k = `${t.repo}|${key}`;
  const btn = document.activeElement?.tagName === 'BUTTON' ? document.activeElement : null;
  if (running.has(k)) { if (btn) { running.get(k).add(btn); setBusy(btn, true); } return; }
  const buttons = new Set(btn ? [btn] : []);
  running.set(k, buttons);
  buttons.forEach((b) => setBusy(b, true));
  $('error').hidden = true;
  try { await fn(t); } catch (e) { t.fail(e); } finally { running.delete(k); buttons.forEach((b) => setBusy(b, false)); readAfterStep().catch(() => {}); }
}
// The dialog plug-in makes confirm() asynchronous, so a question must always be awaited (ask). Only one question at a
// time; an error or a closed dialog means "no". askThen asks BEFORE anything starts: nothing is busy and nothing changes
// until the answer is yes, and then only if folder, version, file and branch are still those that the question was about.
let asking = false;
async function ask(text) {
  if (asking) return false;
  asking = true;
  try { return (await confirm(text)) === true; } catch { return false; } finally { asking = false; }
}
const askKey = () => JSON.stringify([state.repo, state.rev, state.file, state.src, state.pick, state.mergeFile, $('bar-branch').textContent]);
async function askThen(text, go) {
  const before = askKey();
  if (!(await ask(text)) || askKey() !== before) return;
  await go();
}
const freshAutosaves = () => ({ items: [], more: false, flags: null, ret: null, sel: null, mode: null, renamed: false, savedAt: null });
const state = { repo: '', T: {}, EN: null, langs: [], langDlgWaits: false, rev: null, file: null, pick: null, view: 'home', versions: 0, graph: null, limit: 100, all: false, as: freshAutosaves() };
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
// The diff page follows the app's theme (light, dark or OLED, also when it is "system"), so no white block shows in
// dark and OLED. The page has its own colours; `data-theme` on its <html> picks them.
function effectiveTheme() { return document.documentElement.dataset.theme || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'); }
const withScheme = (html) => {
  const th = effectiveTheme();
  const m = `<meta name="color-scheme" content="${th === 'light' ? 'light' : 'dark'}">`;
  const h = html.replace(/<html(?![^>]*data-theme)/i, `<html data-theme="${th}"`);
  return /<head[^>]*>/i.test(h) ? h.replace(/<head[^>]*>/i, (x) => x + m) : m + h;
};
// A theme change recolours the pages already shown.
function rethemeFrames() { for (const id of ['diff', 'side-mine', 'side-theirs', 'as-diff']) { const f = document.getElementById(id); if (f && f.srcdoc) f.srcdoc = f.srcdoc.replace(/<html data-theme="\w+"/i, `<html data-theme="${effectiveTheme()}"`).replace(/<meta name="color-scheme" content="\w+">/i, `<meta name="color-scheme" content="${effectiveTheme() === 'light' ? 'light' : 'dark'}">`); } }
const icon = (p) => SVG(SHAPES[KIND[(p.split('.').pop() || '').toLowerCase()]] || SHAPES.file);
const dateOf = (t, tz) => new Date((t + tz * 60) * 1000).toISOString().replace('T', ' ').slice(0, 16);
// SPEC-004 FR-29: relative time from this computer's clock, after the date and in brackets. Seconds since 1970 only, so a
// change of daylight saving changes nothing. A month is 30 days, a year 365; "just now" under a minute; nothing for a
// date later than the clock. `butler` has the same steps in English (crates/butler-cli/src/reltime.rs).
const RTF = {};
const REL = [[31536000, 'year'], [2592000, 'month'], [86400, 'day'], [3600, 'hour'], [60, 'minute']];
function relTime(t, now = Math.floor(Date.now() / 1000), lg = document.documentElement.lang || 'en') {
  const s = now - t;
  if (!(s >= 0)) return '';
  if (s < 60) return state.T['time.now'] || 'just now';
  const [size, unit] = REL.find(([z]) => s >= z);
  return (RTF[lg] ||= new Intl.RelativeTimeFormat(lg, { numeric: 'always' })).format(-Math.floor(s / size), unit);
}
// A text with a relative time keeps its template (PH marks the place) and the time, so a timer can renew it in place.
const PH = '\u0001';
const relSuffix = (t) => { const r = relTime(t); return r ? ` (${r})` : ''; };
function stamp(el, tmpl, t) { el.dataset.t = t; el.dataset.tmpl = tmpl; el.textContent = tmpl.replace(PH, () => relSuffix(t)); }
function renewTimes() {
  for (const el of document.querySelectorAll('[data-tmpl]')) {
    const text = el.dataset.tmpl.replace(PH, () => relSuffix(Number(el.dataset.t)));
    if (el.textContent !== text) el.textContent = text; // only a changed text is written: focus and selection stay
  }
}

function fail(e) {
  const box = $('error');
  box.textContent = `${state.T['error.prefix'] || ''} ${e}`;
  box.hidden = false;
}
const guard = (f) => async (...a) => { $('error').hidden = true; try { await f(...a); } catch (e) { fail(e); } };

function row(list, text, onclick, meta, current, ico, chips) {
  const li = document.createElement('li');
  const b = document.createElement('button');
  if (ico) b.insertAdjacentHTML('afterbegin', ico);
  if (typeof text === 'object') { const sp = document.createElement('span'); stamp(sp, text.tmpl, text.t); b.append(sp); } else b.append(text);
  for (const c of chips || []) { const ch = document.createElement('span'); ch.className = `chip chip-${c.kind}${c.colour === undefined ? '' : ` lane-${c.colour % 8}`}`; ch.textContent = c.text; b.append(' ', ch); }
  if (meta) { const m = document.createElement('span'); m.className = 'meta'; if (typeof meta === 'object') stamp(m, ' ' + meta.tmpl, meta.t); else m.textContent = ' ' + meta; b.append(m); }
  if (current) b.setAttribute('aria-current', 'true');
  b.onclick = guard(onclick);
  li.append(b);
  list.append(li);
}

// A language that no native speaker has checked (the mark comes from Rust with the list): a warning line that stays,
// and, when the user has just changed to it, a popup. Both are in that language and in English.
function paintLangWarn(code, byUser) {
  const bad = state.langs.some((l) => l.code === code && !l.checked);
  $('lang-warn').hidden = !bad;
  if (!bad) return;
  const set = (el, v) => { if (el.textContent !== v) el.textContent = v; }; // unchanged text is not rewritten: no new announcement
  document.querySelectorAll('#lang-warn [data-lw], #lang-dlg [data-lw]').forEach((e) => set(e, (e.closest('.lw-en') ? state.EN : state.T)[e.dataset.lw] || ''));
  document.querySelectorAll('#lang-warn .lw-own, #lang-dlg .lw-own').forEach((e) => { e.lang = code; e.hidden = code === 'en'; });
  if (byUser) { if (tour.active()) state.langDlgWaits = true; else if (!$('lang-dlg').open) $('lang-dlg').showModal(); }
}

let langSeq = 0; // calls can overlap: only the newest one writes anything
async function setLang(code, byUser) {
  const mine = ++langSeq;
  state.enAsked ??= appCall('i18n', { lang: 'en' }); // English is loaded once
  const [T, EN] = await Promise.all([appCall('i18n', { lang: code }), state.enAsked]);
  if (mine !== langSeq) return;
  state.T = T; state.EN = EN; state.lang = code;
  document.documentElement.lang = code;
  document.querySelectorAll('[data-i18n-title]').forEach((e) => { e.title = state.T[e.dataset.i18nTitle] || e.title; });
  document.querySelectorAll('[data-i18n]').forEach((e) => { if (!e.dataset.err) e.textContent = state.T[e.dataset.i18n] || e.textContent; });
  document.querySelectorAll('[data-i18n-placeholder]').forEach((e) => { e.placeholder = state.T[e.dataset.i18nPlaceholder] || ''; });
  document.querySelectorAll('[data-i18n-label]').forEach((e) => { e.setAttribute('aria-label', state.T[e.dataset.i18nLabel] || ''); });
  localStorage.setItem('lang', code);
  $('nav').setAttribute('aria-label', state.T['nav.label'] || 'Main');
  $('diff').srcdoc = '';
  paintAutosaveCard();
  paintAutosaves();
  paintSync(state.remotes || []); // shared folders
  if (state.view === 'settings') loadLocks();
  if (state.rev) loadFolders(state.rev);
  pollUnfinished().catch(() => {});
  tour.repaint();
  renewTimes();
  paintLangWarn(code, byUser);
}

// The list of changed files. A file chosen from this list that is no longer in it (saved, or changed back) is not
// chosen any more: its buttons and its comparison go away with it.
let statusSig = '';
// An error of `status` stays in Changes until status works again, and "Nothing has changed" and Save are not shown
// meanwhile. Its text is set only when it changes, so a screen reader hears it once, not at every poll.
let statusErr = '';
function showStatusWarnings(warnings = []) {
  const box = $('status-warn'), text = warnings.join(' ');
  if (box.textContent !== text) box.textContent = text;
  box.hidden = !text;
}
// A save or comparison can return the same PDF warning already visible in Changes.
function extraWarnings(warnings = []) {
  const shown = state.view === 'changes' ? $('status-warn').textContent : '';
  return warnings.filter((w) => w !== shown);
}
function showStatusError(e) {
  showStatusWarnings();
  const msg = `${state.T['error.prefix'] || ''} ${e}`.trim();
  const box = $('status-err');
  if (msg !== statusErr) box.textContent = msg;
  statusErr = msg;
  box.hidden = false;
  statusSig = '';
  $('clean').hidden = true;
  $('save').hidden = true;
  $('status').replaceChildren();
}
function clearStatusError() {
  if (!statusErr) return;
  statusErr = '';
  $('status-err').hidden = true;
  $('status-err').textContent = '';
  $('save').hidden = false;
}
// The note on closing and on installing: fixed at the bottom of the window, so it is seen at any scroll position.
function showClosing(text) { const n = $('closing-note'); n.textContent = text; n.hidden = false; }
function paintStatus(st) {
  clearStatusError();
  showStatusWarnings(st.warnings);
  statusSig = JSON.stringify([st, state.lang, state.file]);
  const ul = $('status');
  // a new list keeps the focus on the row with the same path, and the scroll position
  const focused = ul.contains(document.activeElement) ? document.activeElement.dataset.path : null;
  const oldPaths = [...ul.querySelectorAll('button')].map((b) => b.dataset.path);
  const [sx, sy, st0] = [scrollX, scrollY, ul.scrollTop];
  const back = menuBack(ul);
  ul.replaceChildren();
  $('clean').hidden = !st.clean;
  $('other-vcs').hidden = !st.other_vcs;
  const add = (p, ...more) => { row(ul, p, ...more); ul.lastElementChild.querySelector('button').dataset.path = p; };
  const groups = [['added', 'status.added'], ['modified', 'status.modified'], ['deleted', 'status.deleted'], ['conflicted', 'status.conflicted']];
  for (const [k, label] of groups) for (const p of st[k]) add(p, () => pickFile(p, null), state.T[label], state.file === p, icon(p));
  for (const r of st.renamed) add(r.to, () => pickFile(r.to, null), `${state.T['status.renamed']}: ${r.from}`, state.file === r.to, icon(r.to));
  if (focused !== null) {
    // the focused row, else the next one of the old list that is still there, else the one before it, else the title
    const rows = [...ul.querySelectorAll('button')], at = oldPaths.indexOf(focused);
    const target = [focused, ...oldPaths.slice(at + 1), ...oldPaths.slice(0, at).reverse()].map((p) => rows.find((b) => b.dataset.path === p)).find(Boolean);
    (target || $('h-status')).focus({ preventScroll: true });
  }
  back();
  ul.scrollTop = st0; scrollTo(sx, sy);
  const names = [...groups.flatMap(([k]) => st[k]), ...st.renamed.map((r) => r.to)];
  // not while a question is open: its Yes would find the file gone
  if (!asking && state.file && state.pick === null && !names.includes(state.file)) {
    clearFileView();
    $('selected').textContent = '';
    if (state.view === 'changes') $('notice').textContent = state.T['diff.none'] || '';
  }
}
// Files changed outside Alfred show up without opening the folder again: when the window gets the focus and every few
// seconds while Changes is on screen. Only a changed list is drawn again.
// Never two at a time; not while a question is open, a step runs, a dialog or the tour is shown; the next one is due
// 4 s after the end of this one, or 10 times its duration when it was slow (a big folder), so the window stays free.
// A short polite message for screen readers when the list changed by itself, at most once in 15 s.
let announcedAt = 0;
function announce(text) {
  if (!text || Date.now() - announcedAt < 15000) return;
  announcedAt = Date.now();
  const e = $('sr-live'); e.textContent = '';
  setTimeout(() => { e.textContent = text; }, 50);
}
let pollDue = 0;
function pollChanges() {
  if (Date.now() < pollDue || !state.repo || state.view !== 'changes' || document.hidden || document.querySelector('dialog[open]') || tour.active()) return Promise.resolve();
  return pollOnce('changes', async () => {
    const t0 = performance.now();
    try {
      const op = begin('poll'), newer = seq.status; // a refresh() that starts meanwhile makes this answer old
      let st;
      try { st = await op.call('status'); } catch (e) {
        if (op.live() && state.view === 'changes' && !asking && !running.size && seq.status === newer) showStatusError(e);
        return;
      }
      if (!op.live() || state.view !== 'changes' || asking || running.size || seq.status !== newer) return;
      if (statusErr || JSON.stringify([st, state.lang, state.file]) !== statusSig) { const was = statusErr; paintStatus(st); if (!was) announce(state.T['changes.updated']); }
      await syncHistory();
    } finally { pollDue = Date.now() + Math.max(4000, 10 * (performance.now() - t0)); }
  });
}

// A list that could not be read says so in its own empty-text place, for as long as that is true; the next load restores the text.
function setEmpty(id, empty, err) {
  const e = $(id);
  if (err !== undefined) { e.textContent = `${state.T['error.prefix'] || ''} ${err}`.trim(); e.dataset.err = '1'; e.hidden = false; return; }
  if (e.dataset.err) { delete e.dataset.err; e.textContent = state.T[e.dataset.i18n] || e.textContent; }
  e.hidden = !empty;
}
async function refresh() {
  const op = begin('status');
  let st, failed = false, err;
  try { st = await op.call('status'); } catch (e) { failed = true; err = e; }
  if (!op.live()) return;
  if (failed) showStatusError(err); else paintStatus(st);
  // A failing part is emptied (never the old folder's) and its error is shown, the first one only; no "nothing here" text says the history is gone.
  let shown = false;
  const part = async (f, clear) => { try { await f(); } catch (e) { if (!op.live()) return; clear(e); if (!shown) { shown = true; fail(e); } } };
  await part(renderTimeline, (e) => { paintTimeline({ rows: [], more: false, lanes: [] }); graphSig = ''; setEmpty('timeline-empty', true, e); });
  const none = (ul, empty) => (e) => { $(ul).replaceChildren(); setEmpty(empty, true, e); };
  await part(async () => {
    const cur = (await op.call('branches')).find((b) => b.current);
    if (op.live()) $('bar-branch').textContent = cur ? cur.name : '';
  }, () => { $('bar-branch').textContent = ''; });
  if (!op.live()) return;
  await part(showReviews, none('reviews', 'reviews-empty'));
  await part(showStashes, none('stashes', 'stash-empty'));
}

// ---- Versions list and branch graph (SPEC-004 FR-15) ----------------------------------------------------------
// Both are drawn from one `graph` result, so rows and dots always line up: the dots are placed at the measured
// vertical centre of each list row, which also follows an expanded autosave group.
const SVGNS = 'http://www.w3.org/2000/svg';
const gel = (tag, attrs, parent) => {
  const e = document.createElementNS(SVGNS, tag);
  for (const k in attrs) e.setAttribute(k, attrs[k]);
  if (parent) parent.append(e);
  return e;
};
const LANE_W = 18, LANE_X0 = 14, PAGE = 200, MAX_LIMIT = 10000; // MAX_LIMIT is the most the `graph` request accepts

// Decorations become small chips: branches, "Current" on the version the folder is based on, tags, milestones.
const chipsOf = (r) => [
  // a branch chip has the colour of its lane
  ...r.branches.map((b) => ({ kind: 'branch', text: b, colour: (state.graph.lanes.find((l) => l.branch === b) || r).colour })),
  ...(r.head ? [{ kind: 'current', text: state.T['chip.current'] }] : []),
  ...r.tags.map((t) => ({ kind: 'tag', text: `${state.T['chip.tag']} ${t}` })),
  ...r.milestones.map((m) => ({ kind: 'milestone', text: `${state.T['chip.milestone']} ${m}` })),
];

async function renderTimeline() {
  const op = begin('graph');
  const g = await op.call('graph', { all: state.all, limit: state.limit });
  if (op.live()) { paintTimeline(g); graphSig = JSON.stringify([g, state.all, state.limit]); }
}
// Versions and the branch made outside the window (another window, the command line) show up when a view is entered,
// when the window gets the focus and at each poll of Changes. Nothing is drawn again when the answer is the same, so
// scroll, selection and typed text stay. A list that failed before (graphSig empty) is drawn again when it can be read.
let graphSig = '', syncErr = false;
async function syncHistory() {
  if (!state.repo || document.hidden || asking || running.size || document.querySelector('dialog[open]') || tour.active()) return;
  const op = begin('sync'), g0 = seq.graph; // a refresh() that starts meanwhile (seq.graph) makes this answer old
  let g, cur;
  try { [g, cur] = await Promise.all([op.call('graph', { all: state.all, limit: state.limit }), op.call('branches')]); } catch {
    if (op.live() && seq.graph === g0 && !running.size && !syncErr) { syncErr = true; await refresh(); } // readable before, not now: show the error once
    return;
  }
  if (!op.live() || seq.graph !== g0 || asking || running.size) return;
  syncErr = false;
  const sig = JSON.stringify([g, state.all, state.limit]), name = (cur.find((b) => b.current) || {}).name || '';
  if (sig !== graphSig) { paintTimeline(g); graphSig = sig; }
  if ($('bar-branch').textContent !== name) $('bar-branch').textContent = name;
}

function paintTimeline(g) {
  state.graph = g;
  state.versions = g.rows.length;
  const tu = $('timeline'), kept = tu.contains(document.activeElement) ? document.activeElement.dataset.id : null; // focus stays on the same version
  const back = menuBack(tu);
  tu.replaceChildren();
  setEmpty('timeline-empty', g.rows.length === 0);
  $('g-older').hidden = !g.more;
  $('g-more').hidden = state.limit >= MAX_LIMIT; // at the cap there is nothing more to ask for
  g.rows.forEach((r, i) => {
    const meta = (c) => ({ tmpl: `${c.author} · ${dateOf(c.time, c.tz_offset_min)}${PH}`, t: c.time });
    if (r.autosave_group > 1 && r.members) {
      // Folded autosaves: one row that expands into the members.
      const li = document.createElement('li'); li.dataset.row = i;
      const b = document.createElement('button');
      b.textContent = `${r.autosave_group} ${state.T['timeline.autosaves']}`;
      b.dataset.id = r.id;
      b.setAttribute('aria-expanded', 'false');
      const inner = document.createElement('ul'); inner.className = 'list group'; inner.hidden = true;
      for (const c of r.members) row(inner, c.message, () => pickVersion(c.id), meta(c), state.rev === c.id);
      b.onclick = () => { inner.hidden = !inner.hidden; b.setAttribute('aria-expanded', String(!inner.hidden)); };
      li.append(b, inner); tu.append(li);
      return;
    }
    row(tu, `${r.message}${r.reviews ? ` [${r.reviews}]` : ''}`, () => pickVersion(r.id), meta(r), state.rev === r.id, '', chipsOf(r));
    const li = tu.lastElementChild; li.dataset.row = i; li.firstElementChild.dataset.id = r.id;
  });
  drawGraph();
  paintNames();
  back();
  if (kept) tu.querySelector(`button[data-id="${kept}"]`)?.focus({ preventScroll: true });
}

const dotName = (r, i) => {
  const lane = state.graph.lanes.find((l) => l.lane === r.lane && l.first_row <= i && i <= l.last_row);
  const b = r.branches[0] || (lane && lane.branch);
  return b ? state.T['graph.dot'].replace('{m}', r.message || r.short).replace('{b}', b) : state.T['graph.dot_plain'].replace('{m}', r.message || r.short);
};

function drawGraph() {
  const slot = $('graph-slot'), wrap = $('tl-pane'), bar = $('graph-bar'), g = state.graph, tu = $('timeline');
  const sx = slot.scrollLeft; // kept over a redraw, with the focused dot and the dot that has the roving tabindex
  const focusId = slot.contains(document.activeElement) ? document.activeElement.closest('.gnode')?.dataset.id : null, tabId = slot.querySelector('.gnode[tabindex="0"]')?.dataset.id;
  slot.replaceChildren();
  const items = [...tu.children];
  if (!g || !g.rows.length || !items.length || !tu.getClientRects().length) { wrap.style.removeProperty('--graph-w'); wrap.style.removeProperty('--graph-gap'); bar.hidden = true; return; }
  const top = slot.getBoundingClientRect().top;
  // One read pass, then writes only.
  const ys = items.map((li) => { const r = li.firstElementChild.getBoundingClientRect(); return r.top - top + r.height / 2; });
  const height = tu.getBoundingClientRect().bottom - top;
  const X = (lane) => LANE_X0 + lane * LANE_W;
  const Y = (row) => (row < ys.length ? ys[row] : height + 12);
  const step = (row) => (row + 1 < ys.length ? ys[row + 1] : ys[row] + 24);
  const width = Math.ceil(X(Math.max(g.lane_count, 1) - 1) + LANE_X0);
  // A colour used again after 8 branches is dashed (lines) or hollow (dots): colour is never the only cue.
  const again = (lane, row) => g.lanes.length > 8 && g.lanes.findIndex((l) => l.lane === lane && l.first_row <= row && row <= l.last_row) >= 8;
  const svg = gel('svg', { width, height: Math.max(height, 1), viewBox: `0 0 ${width} ${Math.max(height, 1)}`, role: 'group', 'aria-label': state.T['graph.label'], class: 'graph' }, slot);
  const cls = (c) => `lane lane-${c % 8}`;
  const edges = gel('g', { class: 'edges', fill: 'none' }, svg);
  for (const e of g.edges) {
    const x1 = X(e.from_lane), x2 = X(e.to_lane), y1 = Y(e.from_row);
    const c = `${cls(e.colour)} edge${again(e.kind === 'close' ? e.to_lane : e.from_lane, e.kind === 'close' ? Math.min(e.to_row, g.rows.length - 1) : e.from_row) ? ' again' : ''}`;
    let d;
    if (e.kind === 'straight') d = `M${x1} ${y1}L${x2} ${Y(e.to_row)}`;
    else {
      const y2 = step(e.from_row), m = (y1 + y2) / 2;
      d = `M${x1} ${y1}C${x1} ${m} ${x2} ${m} ${x2} ${y2}`;
      if (e.kind === 'close') d += `L${x2} ${Y(e.to_row)}`; // then down to the second parent
    }
    gel('path', { d, class: c }, edges);
  }
  const nodes = gel('g', { class: 'nodes' }, svg);
  let first = true;
  g.rows.forEach((r, i) => {
    const x = X(r.lane), y = ys[i];
    const n = gel('g', { class: `gnode ${cls(r.colour)}`, 'data-row': i, 'data-id': r.id, tabindex: first ? 0 : -1, role: 'button', 'aria-label': dotName(r, i), transform: `translate(${x} ${y})` }, nodes);
    first = false;
    if (state.rev === r.id) n.classList.add('sel');
    gel('rect', { x: -9, y: -9, width: 18, height: 18, fill: 'transparent', class: 'hit' }, n); // larger hit area
    if (r.milestones.length) gel('rect', { x: -5, y: -5, width: 10, height: 10, transform: 'rotate(45)', class: 'dot milestone' }, n);
    else gel('circle', { r: r.autosave_group > 1 ? 3 : 5, class: `dot${r.autosave_group > 1 ? ' small' : ''}${again(r.lane, i) ? ' hollow' : ''}` }, n);
    if (r.head) gel('circle', { r: 8, class: 'ring', fill: 'none' }, n);
    if (r.tags.length) gel('path', { d: 'M6 -7L12 -4.5L6 -2Z', class: 'tagmark' }, n);
  });
  // The column is at most 240 px and at most 40 % of the pane; wider graphs scroll sideways through the bar at the pane's lower edge.
  const gw = Math.min(width, 240, Math.max(96, Math.floor(wrap.clientWidth * 0.4)));
  wrap.style.setProperty('--graph-w', `${gw}px`);
  wrap.style.setProperty('--graph-gap', '12px');
  const tabNode = tabId && [...slot.querySelectorAll('.gnode')].find((n) => n.dataset.id === tabId);
  if (tabNode) { slot.querySelectorAll('.gnode[tabindex="0"]').forEach((n) => { n.tabIndex = -1; }); tabNode.tabIndex = 0; }
  if (focusId) [...slot.querySelectorAll('.gnode')].find((n) => n.dataset.id === focusId)?.focus({ preventScroll: true });
  bar.hidden = width <= gw;
  bar.firstElementChild.style.width = `${width}px`;
  setX(sx);
}

// The pane is as high as the window leaves room for (never less than 14 rem), so its lower edge, and the bar on it,
// are in view without scrolling the page.
function fitPane() {
  const pane = $('tl-pane');
  if (!pane.getClientRects().length) return;
  const h = Math.max(224, Math.min(900, innerHeight - (pane.getBoundingClientRect().top + scrollY) - 24));
  if (pane.style.maxHeight !== `${h}px`) pane.style.maxHeight = `${h}px`;
}
// Sideways position of the graph column: the bar is what the user moves; the column follows.
function setX(x) {
  const slot = $('graph-slot'), bar = $('graph-bar');
  if (bar.hidden) { slot.scrollLeft = 0; return; }
  bar.scrollLeft = x;
  slot.scrollLeft = bar.scrollLeft;
}
// Brings row i and its dot into view in the pane, both ways, without moving the page.
function reveal(i) {
  const pane = $('tl-pane'), slot = $('graph-slot'), bar = $('graph-bar');
  const li = $('timeline').children[i], dot = slot.querySelector(`.gnode[data-row="${i}"]`);
  if (!li) return;
  const pr = pane.getBoundingClientRect(), lo = pr.bottom - (bar.hidden ? 0 : bar.offsetHeight), r = (dot || li).getBoundingClientRect(), q = li.getBoundingClientRect();
  const top = Math.min(r.top, q.top), bottom = Math.max(r.bottom, q.bottom);
  if (top < pr.top) pane.scrollTop += top - pr.top - 4; else if (bottom > lo) pane.scrollTop += Math.min(bottom - lo + 4, top - pr.top);
  if (dot && !bar.hidden) {
    const sr = slot.getBoundingClientRect(), dr = dot.getBoundingClientRect();
    if (dr.left < sr.left + 4) setX(slot.scrollLeft + dr.left - sr.left - 14); else if (dr.right > sr.right - 4) setX(slot.scrollLeft + dr.right - sr.right + 14);
  }
}

// Hover or focus on a dot lights its row, and the other way round; arrows move between dots; Enter or click selects.
const rowOf = (n) => $('timeline').children[Number(n.dataset.row)];
const light = (i, on) => {
  const li = $('timeline').children[i], dot = $('graph-slot').querySelector(`.gnode[data-row="${i}"]`);
  li?.firstElementChild.classList.toggle('hl', on);
  dot?.classList.toggle('hl', on);
};
function wireGraph() {
  const slot = $('graph-slot'), tu = $('timeline');
  const pick = (n) => guard(() => pickVersion(n.dataset.id))();
  for (const [root, on, off] of [[slot, 'mouseover', 'mouseout'], [slot, 'focusin', 'focusout'], [tu, 'mouseover', 'mouseout'], [tu, 'focusin', 'focusout']]) {
    const hit = (e) => (root === slot ? e.target.closest('.gnode') : e.target.closest('#timeline > li'));
    root.addEventListener(on, (e) => { const n = hit(e); if (n) light(Number(n.dataset.row), true); });
    root.addEventListener(off, (e) => { const n = hit(e); if (n) light(Number(n.dataset.row), false); });
  }
  slot.addEventListener('click', (e) => { const n = e.target.closest('.gnode'); if (n) pick(n); });
  slot.addEventListener('keydown', (e) => {
    const n = e.target.closest('.gnode');
    if (!n) return;
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pick(n); return; }
    const d = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
    if (!d && e.key !== 'Home' && e.key !== 'End') return;
    e.preventDefault();
    const all = [...slot.querySelectorAll('.gnode')], to = d ? all[all.indexOf(n) + d] : e.key === 'Home' ? all[0] : all[all.length - 1];
    if (to) { n.tabIndex = -1; to.tabIndex = 0; reveal(Number(to.dataset.row)); to.focus({ preventScroll: true }); }
  });
  const bar = $('graph-bar');
  bar.addEventListener('scroll', () => { if (slot.scrollLeft !== bar.scrollLeft) slot.scrollLeft = bar.scrollLeft; });
  slot.addEventListener('scroll', () => { if (bar.scrollLeft !== slot.scrollLeft) bar.scrollLeft = slot.scrollLeft; }); // also a native focus scroll
  // Shift + wheel and a sideways touchpad swipe over the graph move the column; a plain wheel scrolls the pane (and the page at its end).
  slot.addEventListener('wheel', (e) => {
    const k = e.deltaMode === 1 ? 16 : 1;
    const dx = (e.shiftKey ? (e.deltaX || e.deltaY) : Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : 0) * k;
    if (!dx || bar.hidden) return;
    const before = bar.scrollLeft; setX(before + dx);
    if (bar.scrollLeft !== before) e.preventDefault();
  }, { passive: false });
  slot.addEventListener('focusin', (e) => { const n = e.target.closest('.gnode'); if (n) reveal(Number(n.dataset.row)); });
  tu.addEventListener('focusin', (e) => { const li = e.target.closest('#timeline > li'); if (li) reveal(Number(li.dataset.row)); });
  let queued = false;
  const redraw = () => { fitPane(); if (!queued) { queued = true; requestAnimationFrame(() => { queued = false; drawGraph(); }); } };
  new ResizeObserver(redraw).observe(tu);
  new ResizeObserver(fitPane).observe(document.querySelector('section[data-view=versions]'));
  addEventListener('resize', redraw);
  $('g-all').onchange = guard(async () => { state.all = $('g-all').checked; state.limit = 100; await renderTimeline(); });
  $('g-more').onclick = guard(async () => { state.limit = Math.min(state.limit + PAGE, MAX_LIMIT); await renderTimeline(); });
}

// The selected version is marked in the list and on the graph.
function markSelected() {
  document.querySelectorAll('#timeline button[data-id]').forEach((b) => { if (b.dataset.id === state.rev) b.setAttribute('aria-current', 'true'); else b.removeAttribute('aria-current'); });
  const li = document.querySelector(`#timeline > li[data-row] > button[data-id="${state.rev}"]`)?.parentElement;
  if (li) reveal(Number(li.dataset.row)); // the selected version comes into view in the list and on the graph
  document.querySelectorAll('#graph-slot .gnode').forEach((n) => n.classList.toggle('sel', n.dataset.id === state.rev));
}

async function showReviews() {
  const op = begin('reviews'), rev = state.rev;
  const list = await op.call('reviews', rev ? { rev } : {});
  if (!op.live() || rev !== state.rev) return;
  const ul = $('reviews'); ul.replaceChildren();
  setEmpty('reviews-empty', list.length === 0);
  for (const r of list) row(ul, `${r.verdict}: ${r.reviewer}${r.message ? ' — ' + r.message : ''}`, async () => {}, r.valid ? '' : '⚠');
}

// The buttons that change history stay disabled until the answers for the selected version are on screen. If loading
// fails they are restored from what is known: a version that `show` found can still be reverted; with nothing known they
// stay disabled, with the reason and "Try again" in view.
const GUARDED = ['v-amend-save', 'v-actions'];
function loadError(box, text, retry) {
  $(box).hidden = !text;
  if (!text) return;
  $(`${box}-text`).textContent = state.T['load.failed'].replace('{e}', text);
  $(`${box}-retry`).onclick = guard(retry);
}
// A short line under "What changed" (id `v-note` or `f-note`); `key` is its text, none hides it. It follows the language.
function note(id, key) {
  const e = $(id);
  e.hidden = !key;
  if (key) { e.dataset.i18n = key; e.textContent = state.T[key]; } else { delete e.dataset.i18n; e.textContent = ''; }
}
// Nothing of the file that was shown before stays when the version, folder or branch changes. The counters are raised, so
// an answer of an older file request or blame request that arrives late is dropped (`live()`).
function clearFileView() {
  seq.file = (seq.file || 0) + 1; seq.blame = (seq.blame || 0) + 1;
  state.file = state.pick = state.src = null;
  $('diff').srcdoc = '';
  $('history').replaceChildren(); $('history-empty').hidden = true;
  $('blame-list').replaceChildren(); $('blame-box').hidden = true;
  $('file-actions').hidden = true;
  dropMenu($('file-actions'));
  loadError('f-error', '');
}
async function pickVersion(id) {
  const op = begin('version');
  state.rev = id; clearFileView(); paintNames();
  state.vf = null; dropMenu($('version-actions'));
  $('version-folders').hidden = true; $('saved-folders').replaceChildren();
  for (const b of GUARDED) $(b).disabled = true;
  loadError('v-error', '');
  note('f-note', ''); note('v-note', '');
  let known = false, first = false;
  try {
    const s = await op.call('show', { rev: id });
    if (!op.live()) return;
    known = true; first = s.first;
    loadFolders(id);
    $('selected').textContent = s.message;
    $('selected-when').hidden = false; stamp($('selected-when'), `${dateOf(s.time, s.tz_offset_min)}${PH}`, s.time);
    note('v-note', s.first ? 'version.first' : s.merge ? 'version.merge_note' : '');
    const ul = $('files'); ul.replaceChildren();
    $('files-empty').hidden = true;
    // a file removed in this version is restored from the version before it
    for (const f of s.files) {
      row(ul, f.path, () => pickFile(f.path, id, f.status === 'deleted' ? s.parent : null), state.T[`status.${f.status}`] || f.status, false, icon(f.path));
      const b = ul.lastElementChild.firstElementChild;
      b.dataset.path = f.path; b.dataset.rev = id; b.dataset.from = f.status === 'deleted' ? s.parent || '' : '';
    }
    $('file-actions').hidden = true;
    $('blame-box').hidden = true;
    markSelected();
    await showVersionActions(id, op, first);
    if (!op.live()) return;
    await showReviews();
  } catch (e) {
    if (!op.live()) return;
    // the version exists (show worked): its list opens, and the entries that need more say so; nothing else is claimed
    $('version-actions').hidden = !known;
    if (known) bindVersionList(id, op.repo, { id, repo: op.repo, first, unknown: true });
    loadError('v-error', String(e), () => pickVersion(id));
  }
}

const revertVersion = (id, repo) => askThen(state.T['version.revert_confirm'], () => act(`revert:${id}`, async (t) => {
  await afterVersionCommand(t, await t.call('revert', { rev: id }));
}, repo));

// FR-11, the list of a version. Copy (pick) is possible only for a version off the current branch; edit message only for the
// latest one; the first version has nothing before it, so Revert is off and says why. `f` holds these facts; `unknown` means
// that they could not be read (the error and Try again are in view).
async function versionFacts(id) {
  if (state.vf?.id === id && state.vf.repo === state.repo && state.vf.unknown) return state.vf; // read again at every opening, except after a failed read
  const op = begin('vfacts');
  const [s, tl] = await Promise.all([op.call('show', { rev: id }), op.call('timeline')]);
  return { id, repo: op.repo, first: s.first, latest: tl.length > 0 && tl[0].id === id, here: tl.some((c) => c.id === id) };
}
async function versionMenu(id, repo) {
  const current = restoreChoice(repo);
  const facts = await versionFacts(id);
  return current() ? versionItems(id, repo, facts) : [];
}
function bindVersionList(id, repo, f) {
  state.vf = f;
  $('v-actions').disabled = false;
  $('v-actions').setAttribute('aria-label', fillT('act.for', { name: $('selected').textContent }));
  $('v-actions').onclick = () => { if (pressed($('v-actions'))) return; const r = $('v-actions').getBoundingClientRect(); openMenu($('v-actions'), versionMenu(id, repo), r.left, r.bottom, r.top); };
}
async function showVersionActions(id, op, first) {
  const tl = await op.call('timeline');
  if (!op.live()) return;
  const latest = tl.length > 0 && tl[0].id === id;
  $('v-amend-msg').value = (tl.find((c) => c.id === id) || {}).message || '';
  $('v-amend-box').hidden = true;
  // the folder and version are bound now, so a later click cannot act on another one
  $('v-amend-save').dataset.rev = id;
  $('version-actions').hidden = false;
  $('v-amend-save').disabled = false;
  bindVersionList(id, op.repo, { id, repo: op.repo, first, latest, here: tl.some((c) => c.id === id) });
}

// SPEC-004 FR-1: search the history. A hit opens that version's file.
// "line=2" is shown as "line 2"; a place that starts with its kind ("cell id=5") does not say the kind twice.
const placeOf = (kind, loc) => { const l = loc.replace(/^(\w+)=/, '$1 '); return !kind || l.startsWith(kind) ? l : `${kind} ${l}`; };
async function runSearch() {
  const text = $('s-text').value;
  if (!text.trim()) return;
  const op = begin('search');
  const r = await op.call('search', { text, regex: $('s-regex').checked, path: $('s-path').value.trim() });
  if (!op.live()) return;
  const ul = $('s-results'); ul.replaceChildren();
  $('s-empty').hidden = r.hits.length > 0;
  for (const h of r.hits) {
    const where = { tmpl: `${state.T['search.' + h.op]} · ${h.path} · ${placeOf(h.kind, h.locator)} · ${h.author} · ${dateOf(h.time, h.tz_offset_min)}${PH}`, t: h.time };
    row(ul, h.text.slice(0, 160), () => openHit(h.commit, h.path), where);
  }
  $('notice').textContent = r.warnings.join(' ');
}

async function openHit(commit, path) {
  await pickVersion(commit);
  if (state.rev !== commit) return; // another version was chosen meanwhile
  await pickFile(path, commit);
}

// SPEC-004 FR-2: the version that last changed each unit of the selected file.
async function showBlame() {
  const op = begin('blame'), path = state.file, rev = state.src;
  const b = await op.call('blame', { path, rev });
  if (!op.live() || path !== state.file || rev !== state.src) return;
  const ul = $('blame-list'); ul.replaceChildren();
  $('blame-empty').hidden = b.blame.lines.length > 0;
  for (const l of b.blame.lines) {
    const text = `${placeOf('', l.locator)}${l.text ? ': ' + l.text.slice(0, 120) : ''}`;
    row(ul, text, () => openHit(l.commit, state.file), { tmpl: `${state.T['blame.by']} ${l.author} · ${dateOf(l.time, l.tz_offset_min)}${PH} · ${l.commit.slice(0, 12)}`, t: l.time });
  }
  $('blame-box').hidden = false;
  $('notice').textContent = b.warnings.join(' ');
}

// SPEC-004 FR-3 to FR-6: undo-style commands. A conflict leaves a merge in progress, shown on the merge screen.
// The notes of a command (links that could not be made, ...) follow its result line, as in the command line.
const outcomeText = (o) => state.T[`outcome.${o}`] || o;
const withNotes = (msg, r) => [msg, ...(r.notes || []), ...(r.warnings || [])].join(' ');
async function afterVersionCommand(t, r) {
  if (t.here()) await refresh();
  if (t.here() && r.conflicts.length) await showMerge(null);
  t.say(withNotes(`${state.T['version.done']} ${outcomeText(r.outcome)}`, r));
}

// Edits the message of the version that was shown (`id`); the backend refuses if that is no longer the latest one.
async function amendLatest() {
  const id = $('v-amend-save').dataset.rev, message = $('v-amend-msg').value.trim(), owner = state.repo;
  if (!id || state.rev !== id) return;
  // the changed files of the folder that go into the version, said before the step; a failed request says so too
  const taken = await begin('amend_files').call('amend_files').catch(() => null);
  const also = !taken ? state.T['version.amend_fail'] : taken.files.length ? fill('version.amend_files', { files: taken.text }) : '';
  await askThen(`${state.T['version.amend_confirm']}${also ? ` ${also}` : ''}`, () => act(`amend:${id}`, async (t) => {
    await t.call('amend', { message, expect: id });
    t.say(state.T['version.done']);
    if (!t.here()) return;
    state.rev = null; clearFileView();
    $('version-actions').hidden = true;
    await refresh();
  }, owner));
}

// SPEC-004 FR-4: stashes are local; list, restore (pop) and delete (drop, after a confirm).
async function showStashes() {
  const op = begin('stashes');
  const list = await op.call('stash_list');
  if (!op.live()) return;
  const ul = $('stashes'), back = menuBack(ul); ul.replaceChildren();
  setEmpty('stash-empty', list.length === 0);
  for (const s of list) {
    const li = document.createElement('li'); li.className = 'row';
    const name = document.createElement('span');
    stamp(name, `${s.message || s.id.slice(0, 12)} · ${dateOf(s.time, 0)}${PH}`, s.time);
    // FR-11: one list for a stash, by the button and by right-click
    li.append(name, actionsFor(li, s.message || s.id.slice(0, 12), () => [
      { text: state.T['stash.restore'], run: () => act(`stash_pop:${s.id}`, async (t) => {
        const r = await t.call('stash_pop', { id: s.id });
        if (r.conflicts.length) return afterVersionCommand(t, r);
        t.say(withNotes(state.T['stash.restored'], r));
        if (t.here()) await refresh();
      }, op.repo) },
      { text: state.T['stash.drop'], danger: true, run: () => askThen(state.T['stash.drop_confirm'], () => act(`stash_drop:${s.id}`, async (t) => {
        await t.call('stash_drop', { id: s.id });
        t.say(state.T['stash.deleted']);
        if (t.here()) await showStashes();
      }, op.repo)) },
    ]));
    ul.append(li);
  }
  back();
}

// SPEC-004 FR-8: merge screen. Preview first; with conflicts, a list of files and a side-by-side view.
async function showMerge(branch) {
  if (branch) state.mergeBranch = branch;
  const op = begin('merge');
  const inProgress = (await op.call('status')).conflicted.length > 0;
  if (!op.live()) return;
  let warnings = [];
  $('merge-branch').textContent = state.mergeBranch && branch !== null ? `${state.T['merge.title']}: ${state.mergeBranch}` : '';
  $('merge-preview-box').hidden = $('merge-start-row').hidden = inProgress;
  $('merge-conflict-box').hidden = !inProgress;
  if (!inProgress) {
    const preview = await op.call('merge_preview', { branch: state.mergeBranch });
    if (!op.live()) return;
    const files = preview.files;
    warnings = preview.warnings;
    $('merge-none').hidden = files.length > 0;
    const ul = $('merge-files'); ul.replaceChildren();
    for (const f of files) {
      const li = document.createElement('li');
      li.textContent = `${f.path} · ${state.T['status.' + f.status] || f.status}`;
      ul.append(li);
    }
  }
  $('merge-msg').value = state.mergeBranch ? `${state.T['merge.title']} ${state.mergeBranch}` : state.T['merge.title'];
  await showView('merge');
  if (!op.live()) return;
  if (inProgress) await renderConflicts();
  else $('notice').textContent = warnings.join(' ');
}

async function renderConflicts() {
  const op = begin('conflicts');
  const st = await op.call('status');
  if (!op.live()) return;
  const left = st.conflicted.length;
  $('merge-left').textContent = state.T['merge.left'].replace('{n}', left);
  $('merge-finish').disabled = left > 0;
  const ul = $('merge-conflicts'), back = menuBack(ul); ul.replaceChildren();
  for (const p of st.conflicted) { row(ul, p, () => showSide(p), '', p === state.mergeFile, icon(p)); ul.lastElementChild.firstElementChild.dataset.path = p; }
  $('merge-side').hidden = !st.conflicted.includes(state.mergeFile);
  if ($('merge-side').hidden) dropMenu($('merge-side'));
  back();
}
// FR-11: the list of a file with a merge conflict; the harmless entry first, the two that choose a side after the line
const conflictItems = (path, repo) => [
  { text: state.T['merge.mark'], run: () => resolveFile(path, 'mark_resolved', repo) },
  { text: state.T['merge.keep_mine'], danger: true, run: () => resolveFile(path, 'keep_mine', repo) },
  { text: state.T['merge.keep_theirs'], danger: true, run: () => resolveFile(path, 'keep_theirs', repo) },
];

async function showSide(path) {
  state.mergeFile = path;
  const op = begin('side');
  const d = await op.call('merge_sides', { path, lang: state.lang });
  if (!op.live() || state.mergeFile !== path) return;
  $('notice').textContent = d.warnings.join(' ');
  $('merge-file').textContent = path;
  $('merge-actions').setAttribute('aria-label', fillT('act.for', { name: path }));
  $('merge-actions').onclick = () => { if (pressed($('merge-actions'))) return; const r = $('merge-actions').getBoundingClientRect(); openMenu($('merge-actions'), conflictItems(path, op.repo), r.left, r.bottom, r.top); };
  $('side-mine').srcdoc = withScheme(d.mine);
  $('side-theirs').srcdoc = withScheme(d.theirs);
  await renderConflicts();
}

function resolveFile(path, mode, owner) {
  const go = () => act(`resolve:${path}`, async (t) => {
    await t.call('resolve', { path, mode });
    t.say(state.T['merge.resolved']);
    if (!t.here()) return;
    if (state.mergeFile === path) state.mergeFile = null;
    await renderConflicts();
  }, owner);
  return mode === 'keep_theirs' ? askThen(state.T['merge.keep_theirs_confirm'], go) : go();
}

async function leaveMerge(t, text) {
  if (t.here()) {
    state.mergeFile = null;
    await refresh();
    if (t.here()) await showView('branches');
  }
  t.say(text);
}

// ---- A stopped change (SPEC-004 FR-17 follow-up): the banner offers the way out ------------------------------------
// `unfinished` gives {kind, name, state} (state: stopped | finished | damaged | locked), or no state when nothing waits
// or another command is working now. The banner belongs to the folder it was asked for (`dataset.repo`): it is hidden
// at once when another folder opens, and its buttons send nothing for any other folder. Words are built here only.
const hideRecover = () => { const b = $('recover-banner'); b.hidden = true; b.dataset.repo = ''; $('recover-confirm').hidden = true; state.left = null; };
// The polls that run on a timer share this rule: never two of the same kind at a time, none while a step or a question is
// open, so a long request (push, pull) is not met by a queue of status calls behind it.
const polls = {};
function pollOnce(name, fn) {
  if (polls[name] || asking || running.size) return Promise.resolve();
  polls[name] = true;
  return Promise.resolve().then(fn).finally(() => { polls[name] = false; if (name === 'unfinished' && againAfterRead) readAfterStep().catch(() => {}); });
}
const pollUnfinished = () => pollOnce('unfinished', readUnfinished);
// After a step the list of unfinished work is read once more. An older read that is still running may have started
// before the step ended, so it is not enough: read again when it is done (never two at the same time).
let againAfterRead = false;
async function readAfterStep() {
  if (polls.unfinished) { againAfterRead = true; return; }
  polls.unfinished = true;
  try { do { againAfterRead = false; await readUnfinished(); } while (againAfterRead); } finally { polls.unfinished = false; }
}
async function readUnfinished() {
  if (!state.repo) { hideRecover(); return; }
  const op = begin('unfinished');
  const u = await op.call('unfinished');
  if (!op.live()) return;
  paintRecover(op.repo, u);
}
function paintRecover(repo, u) {
  if (!u.state) { hideRecover(); return; }
  const b = $('recover-banner'), T = state.T;
  const what = fill(T[`recover.kind.${u.kind}`] ? `recover.kind.${u.kind}` : 'recover.kind.other', { name: u.name });
  const left = state.left?.repo === repo ? state.left.files : [];
  b.dataset.repo = repo; b.dataset.state = u.state; b.hidden = false;
  $('recover-text').textContent = u.state === 'damaged' ? T['recover.damaged'] : u.state === 'locked' ? T['recover.locked'] : fill(u.state === 'finished' ? 'recover.finished' : 'recover.banner', { what });
  $('recover-left').hidden = !left.length;
  $('recover-left').textContent = left.length ? fill('recover.left', { files: left.join(', ') }) : '';
  $('recover-what').hidden = u.state !== 'stopped' || left.length > 0;
  $('recover-go').hidden = u.state === 'damaged' || u.state === 'locked';
  const aside = u.state === 'damaged' || (u.state === 'stopped' && left.length > 0);
  $('recover-aside').hidden = !aside;
  if (!aside) $('recover-confirm').hidden = true;
}
function recoverText(r) {
  if (!r.done) return state.T['recover.none'];
  // The same facts as `butler recover`: a finished record puts nothing back; saved branches and versions; files you deleted.
  const parts = [r.finished ? state.T['recover.finished_done'] : fill('recover.done', { n: r.put_back, m: r.removed })];
  if (r.state_back.length) parts.push(fill('recover.state', { items: r.state_back.join(', ') }));
  for (const c of r.your_copies) parts.push(fill('recover.copy', { copy: c }));
  if (r.already_gone.length) parts.push(fill('recover.gone', { files: r.already_gone.join(', ') }));
  const left = [...r.incomplete, ...r.refused];
  if (left.length) parts.push(fill('recover.left', { files: left.join(', ') }));
  return parts.join(' ');
}
const recoverRepo = () => $('recover-banner').dataset.repo || state.repo;
function putFolderBack() {
  return act('recover', async (t) => {
    const r = await t.call('recover');
    t.say(recoverText(r));
    if (!t.here()) return;
    const files = [...(r.incomplete || []), ...(r.refused || [])];
    state.left = files.length ? { repo: t.repo, files } : null;
    await readUnfinished();
    await refresh();
    document.querySelector('#nav button[aria-current=page]')?.focus();
  }, recoverRepo());
}
// The way out when the folder cannot be put back: the kept copies and the note move to a folder beside the project.
// It is explained first, in the page, and only then done.
function askSetAside() { $('recover-confirm').hidden = false; $('recover-confirm-title').focus(); }
function cancelSetAside() { $('recover-confirm').hidden = true; $('recover-aside').focus(); }
function setAside() {
  return act('discard', async (t) => {
    const r = await t.call('discard');
    t.say(r.done ? fill('recover.aside.done', { folder: r.moved_to }) + (r.note ? ' ' + r.note : '') : state.T['recover.none']);
    if (!t.here()) return;
    state.left = null;
    $('recover-confirm').hidden = true;
    await readUnfinished();
    await refresh();
    document.querySelector('#nav button[aria-current=page]')?.focus();
  }, recoverRepo());
}

// ---- Autosave (SPEC-004 FR-19) --------------------------------------------------------------------------------
// The engine runs in Rust for the folder that is open (see `engine.rs`); this side only switches it, shows its status
// and lists, shows and acts on the autosaves. Every write names its folder through task().
const AS_STATE_KEYS = { starting: 'autosave.st.starting', waiting: 'autosave.st.waiting', stopped: 'autosave.st.stopped' };
const fill = (key, vals = {}) => Object.entries(vals).reduce((t, [k, v]) => t.replace(`{${k}}`, () => v), state.T[key] || key);
const lang = () => document.documentElement.lang || 'en';
const clock = (t) => new Date(t * 1000).toLocaleTimeString(lang(), { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' });
const longDate = (t) => new Date(t * 1000).toLocaleDateString(lang(), { day: 'numeric', month: 'long', year: 'numeric' });
const dayKey = (d) => d.getFullYear() * 10000 + d.getMonth() * 100 + d.getDate();
function dayLabel(t) {
  const d = new Date(t * 1000), now = new Date(), y = new Date(now);
  y.setDate(now.getDate() - 1);
  return dayKey(d) === dayKey(now) ? state.T['autosaves.today'] : dayKey(d) === dayKey(y) ? state.T['autosaves.yesterday'] : longDate(t);
}
function statusText(s) {
  switch (s.state) {
    case 'office': return fill('autosave.st.office', { files: s.detail });
    case 'failed': return fill('autosave.st.failed', { e: s.detail });
    case 'busy': return s.detail ? fill('autosave.st.busy', { who: s.detail }) : state.T['autosave.st.busy_plain'];
    case 'idle': return s.saved_at ? fill('autosave.st.saved', { time: clock(s.saved_at) }) : state.T['autosave.st.idle'];
    default: return state.T[AS_STATE_KEYS[s.state]] || '';
  }
}
// Quiet status: the text changes only when it is different, so a screen reader hears each change once.
function paintAutosaveStatus(s) {
  const text = statusText(s || { state: 'off' });
  for (const id of ['as-status', 'as-list-status']) if ($(id).textContent !== text) $(id).textContent = text;
}
function paintAutosaveCard() {
  const A = state.as, f = A.flags, clinical = !!(f && f.clinical);
  $('as-norepo').hidden = !!state.repo;
  $('as-clinical').hidden = $('as-clinical-disk').hidden = !clinical;
  $('as-on').disabled = !state.repo || !f || clinical;
  $('as-on').checked = !!(f && f.enabled && !clinical);
  let keep = '';
  if (f && A.ret && !clinical) {
    if (!A.ret.enabled) keep = state.T['autosave.keep_off'];
    else {
      keep = fill('autosave.keep', { n: A.ret.days });
      if (!f.count) keep += ' ' + state.T['autosave.none_yet'];
      else if (f.oldest) {
        const gone = f.oldest + A.ret.days * 86400;
        keep += ' ' + (gone * 1000 > Date.now() ? fill('autosave.oldest_future', { when: longDate(f.oldest), gone: longDate(gone) }) : fill('autosave.oldest_due', { when: longDate(f.oldest) }));
      }
    }
  }
  $('as-keep').textContent = keep;
  paintAutosaveStatus(f ? f.status : null);
}
async function loadAutosaveCard() {
  const op = begin('as-card');
  if (!state.repo) { state.as = freshAutosaves(); paintAutosaveCard(); return; }
  const [flags, ret] = await Promise.all([op.call('autosave_get'), op.call('retention_get')]);
  if (!op.live()) return;
  state.as.flags = flags; state.as.ret = ret;
  paintAutosaveCard();
}
// The status is read every few seconds (a lock, not the folder); a new autosave also refreshes the list on screen.
const pollAutosave = () => pollOnce('autosave', readAutosave);
async function readAutosave() {
  if (!state.repo || document.hidden || !state.as.flags || !state.as.flags.enabled || state.as.flags.clinical) return;
  const op = begin('as-status');
  const s = await op.call('autosave_status');
  if (!op.live()) return;
  state.as.flags.status = s;
  paintAutosaveStatus(s);
  if (s.state === 'off') return loadAutosaveCard(); // ended by itself (the folder became clinical): show the switch as it is
  const before = state.as.savedAt;
  state.as.savedAt = s.saved_at;
  if (before !== null && s.saved_at !== before && state.view === 'versions') await loadAutosaves();
}
function switchAutosave() {
  const enabled = $('as-on').checked;
  return act('autosave_set', async (t) => {
    try {
      const r = await t.call('autosave_set', { enabled });
      if (!t.here()) return;
      state.as.flags = r;
      paintAutosaveCard();
      if (!enabled) $('as-status').textContent = state.T['autosave.turned_off']; // the status line is the one live region
    } catch (e) { if (t.here()) $('as-on').checked = !enabled; throw e; }
  }, state.repo);
}

const asSummary = (i) => {
  const parts = [['f_added', i.added], ['f_modified', i.modified], ['f_deleted', i.deleted]].filter(([, n]) => n).map(([k, n]) => fill(`autosaves.${k}_${n === 1 ? 'one' : 'other'}`, { n }));
  return parts.length ? parts.join(', ') : state.T['autosaves.no_change'];
};
async function loadAutosaves(more) {
  if (!state.repo) return;
  const op = begin('autosaves'), A = state.as;
  const skip = more ? A.items.length : 0, limit = more ? 50 : Math.max(50, A.items.length);
  const [page, flags] = await Promise.all([op.call('autosaves', { skip, limit }), op.call('autosave_get')]);
  if (!op.live()) return;
  A.flags = flags; A.more = page.more;
  A.items = more ? [...A.items, ...page.items] : page.items;
  if (A.sel && !A.items.some((i) => i.id === A.sel.id) && !A.more) closeAutosaveDetail();
  paintAutosaves();
  paintAutosaveCard();
}
function paintAutosaves() {
  const A = state.as, host = $('autosaves'), back = menuBack(host);
  host.replaceChildren();
  const clinical = !!(A.flags && A.flags.clinical);
  $('as-clinical-list').hidden = !clinical;
  $('autosaves-empty').hidden = A.items.length > 0 || !A.flags;
  $('autosaves-empty').textContent = state.T['autosaves.empty'];
  let ul = null, last = null;
  for (const i of A.items) {
    const k = dayKey(new Date(i.time * 1000));
    if (k !== last) {
      last = k;
      const h = document.createElement('h4'); h.className = 'day'; h.textContent = dayLabel(i.time);
      ul = document.createElement('ul'); ul.className = 'list';
      host.append(h, ul);
    }
    row(ul, { tmpl: `${clock(i.time)}${PH}`, t: i.time }, () => selectAutosave(i), asSummary(i), A.sel && A.sel.id === i.id, '', [{ kind: 'branch', text: i.branch }]);
    ul.lastElementChild.firstElementChild.dataset.id = i.id;
  }
  $('as-more-row').hidden = !A.more;
  $('as-shown').textContent = A.flags ? fill('autosaves.shown', { n: A.items.length, m: A.flags.count }) : '';
  if (A.sel) paintAutosaveDetail();
  back();
}
// FR-11: the list of an autosave, from its row (right-click) and from its details (button): the same entries. Entries that cannot
// be used now stay, grey, with the reason. The four that change something open the panel that says first what will happen;
// "bring back" and "delete" replace or remove something, so they stand last.
function autosaveItems(i) {
  const clinical = !!(state.as.flags && state.as.flags.clinical), why = clinical ? state.T['act.clinical'] : '';
  const go = (f) => async () => {
    if (state.as.sel?.id !== i.id) { if (!state.as.items.some((x) => x.id === i.id)) return; await selectAutosave(i); }
    return f();
  };
  const panel = (m) => go(() => openAutosavePanel(m));
  return [
    { text: state.T['autosaves.look'], off: why || (i.based_on ? '' : state.T['autosaves.no_base']), run: go(lookAutosave) },
    { text: state.T['autosaves.copy'], off: why, run: panel('copy') },
    { text: state.T['autosaves.version'], off: why, run: panel('version') },
    { text: state.T['autosaves.bring'], danger: true, off: why, run: panel('bring') },
    { text: state.T['autosaves.delete'], danger: true, run: panel('delete') },
  ];
}
function paintAutosaveDetail() {
  const A = state.as, i = A.sel, clinical = !!(A.flags && A.flags.clinical);
  $('as-detail').hidden = !i;
  if (!i) return;
  stamp($('as-detail-title'), fill('autosaves.selected', { when: `${longDate(i.time)} ${clock(i.time)}${PH}`, branch: i.branch }), i.time);
  $('as-detail-sum').textContent = asSummary(i);
  $('as-detail-note').hidden = clinical || !!i.based_on;
  $('as-menu').setAttribute('aria-label', fillT('act.for', { name: $('as-detail-title').textContent }));
  if (A.mode) paintAutosavePanel();
}
function closeAutosaveDetail() {
  state.as.sel = null; state.as.mode = null;
  dropMenu($('as-detail'));
  $('as-detail').hidden = $('as-panel').hidden = $('as-diff').hidden = true;
  $('as-diff').srcdoc = '';
}
async function selectAutosave(i) {
  const A = state.as, op = begin('as-select');
  A.sel = i; A.mode = null; A.renamed = false;
  $('as-panel').hidden = $('as-diff').hidden = true; $('as-diff').srcdoc = '';
  $('as-result').textContent = '';
  paintAutosaveDetail();
  document.querySelectorAll('#autosaves button[data-id]').forEach((b) => { if (b.dataset.id === i.id) b.setAttribute('aria-current', 'true'); else b.removeAttribute('aria-current'); });
  $('as-detail-title').focus();
  $('as-detail').scrollIntoView({ block: 'nearest' });
  // An autosave of a renamed branch ("was: dev") may be brought back here after a yes; the bring-back panel asks.
  if (i.branch.startsWith('was: ') && !(A.flags && A.flags.clinical)) {
    const r = await op.call('autosave_renamed', { id: i.id });
    if (op.live() && A.sel && A.sel.id === i.id) A.renamed = r.ok;
  }
}
async function lookAutosave() {
  const i = state.as.sel, op = begin('as-diff');
  const d = await op.call('autosave_diff', { id: i.id, lang: state.lang });
  if (!op.live() || !state.as.sel || state.as.sel.id !== i.id) return;
  $('notice').textContent = (d.warnings || []).join(' ');
  $('as-diff').srcdoc = withScheme(d.html);
  $('as-diff').hidden = false;
  $('as-diff').scrollIntoView({ block: 'nearest' });
}
// One confirmation panel for the four actions that change something: it says what will happen first.
const AS_PANELS = { bring: ['autosaves.bring', 'autosaves.bring_text', 'autosaves.bring_go'], copy: ['autosaves.copy', 'autosaves.copy_text', 'autosaves.copy_go'], version: ['autosaves.version', 'autosaves.version_text', 'autosaves.version_go'], delete: ['autosaves.delete_title', 'autosaves.delete_text', 'autosaves.delete_go'] };
function paintAutosavePanel() {
  const A = state.as, [title, text, go] = AS_PANELS[A.mode];
  $('as-panel-title').textContent = state.T[title];
  $('as-panel-text').textContent = state.T[text];
  const extra = A.mode === 'bring' && A.renamed ? fill('autosaves.renamed', { branch: A.sel.branch }) : '';
  $('as-panel-extra').textContent = extra; $('as-panel-extra').hidden = !extra;
  $('as-go').textContent = state.T[go];
  $('as-go').classList.toggle('danger', A.mode === 'delete'); $('as-go').classList.toggle('primary', A.mode !== 'delete');
  $('as-copy-field').hidden = A.mode !== 'copy'; $('as-msg-field').hidden = A.mode !== 'version';
  $('as-go').disabled = A.mode === 'copy' && !$('as-to').value.trim();
}
// The folder that holds `p`; a drive root keeps its backslash ("C:\\", not the drive-relative "C:").
function parentFolder(p) {
  const up = p.replace(/[\\/]+$/, '').replace(/[\\/][^\\/]*$/, '');
  return /^[A-Za-z]:$/.test(up) ? `${up}\\` : up || p;
}
function openAutosavePanel(mode) {
  const A = state.as;
  A.mode = mode;
  if (mode === 'copy' && !$('as-to').value) $('as-to').value = parentFolder(state.repo);
  if (mode === 'version') $('as-msg').value = state.T['autosaves.version_default'];
  $('as-panel').hidden = false;
  $('as-panel-counts').hidden = true;
  paintAutosavePanel();
  if (mode === 'bring') showBringCounts(A.sel.id);
  // delete: the safe button first; the others: the field to fill, else the safe button
  (mode === 'copy' ? $('as-to') : mode === 'version' ? $('as-msg') : $('as-cancel')).focus();
  $('as-panel').scrollIntoView({ block: 'nearest' });
}
// What bringing the autosave back would do to the folder as it is now (asked when the panel opens).
async function showBringCounts(id) {
  const op = begin('as-preview');
  const c = await op.call('autosave_preview', { id }).catch(() => null);
  if (!op.live() || !c || state.as.mode !== 'bring' || !state.as.sel || state.as.sel.id !== id) return;
  $('notice').textContent = c.warnings.join(' ');
  const same = !c.replaced && !c.put_back && !c.removed;
  $('as-panel-counts').textContent = same ? state.T['autosaves.bring_same'] : fill('autosaves.bring_counts', { m: c.replaced, d: c.put_back, a: c.removed });
  $('as-panel-counts').hidden = false;
}
function runAutosavePanel() {
  const A = state.as, i = A.sel, mode = A.mode, renamed = A.renamed, to = $('as-to').value.trim(), message = $('as-msg').value.trim();
  if (!i || !mode) return;
  return act(`autosave:${mode}:${i.id}`, async (t) => {
    let text = '';
    if (mode === 'bring') {
      const r = await t.call('autosave_restore', { id: i.id, mode: 'replace', renamed_ok: renamed });
      text = state.T['autosaves.restored'] + (r.kept_as ? ' ' + state.T['autosaves.kept'] : '');
    } else if (mode === 'copy') {
      const r = await t.call('autosave_restore', { id: i.id, mode: 'copy', to });
      text = fill('autosaves.copied', { to: r.copy_to });
    } else if (mode === 'version') {
      await t.call('autosave_save_version', { id: i.id, message });
      text = state.T['autosaves.versioned'];
    } else {
      const r = await t.call('autosave_drop', { id: i.id });
      text = state.T['autosaves.deleted'] + (r.note ? ' ' + r.note : '');
    }
    if (!t.here()) return t.say(text); // from another folder the notice names the folder
    $('as-result').textContent = text; // the one live region of this action
    A.mode = null; $('as-panel').hidden = true;
    if (mode === 'delete') closeAutosaveDetail();
    await loadAutosaves(); // the list is current after every action
    if (mode === 'bring' || mode === 'version') await refresh(); // the folder or the versions changed
    ($('as-detail').hidden ? document.querySelector('#autosaves button') || $('as-heading') : $('as-detail-title')).focus();
  }, state.repo);
}

// SPEC-004 FR-10: retention of old autosaves, per repository. Values outside 1 to 3650 are refused here and by core.
const RET_CHOICES = [15, 30, 60, 90];
function retDays() {
  const v = $('ret-days').value === 'custom' ? $('ret-custom').value.trim() : $('ret-days').value;
  const n = Number(v);
  return Number.isInteger(n) && n >= 1 && n <= 3650 && v !== '' ? n : null;
}
function checkCustom() {
  const bad = $('ret-days').value === 'custom' && retDays() === null;
  $('ret-error').hidden = !bad;
  $('ret-custom').setAttribute('aria-invalid', String(bad));
  return !bad;
}
async function loadRetention() {
  const op = begin('retention');
  const c = state.repo ? await op.call('retention_get') : null;
  if (!op.live()) return;
  const days = c ? c.days : 30;
  $('ret-norepo').hidden = !!state.repo;
  $('ret-clinical').hidden = !(c && c.clinical);
  $('ret-on').checked = c ? c.enabled : true;
  $('ret-days').value = RET_CHOICES.includes(days) ? String(days) : 'custom';
  for (const o of $('ret-days').options) if (o.value !== 'custom') o.textContent = `${o.value} ${state.T['retention.unit']}`;
  $('ret-custom').value = days;
  $('ret-custom-box').hidden = $('ret-days').value !== 'custom';
  $('ret-error').hidden = true;
  const lock = !c || c.clinical;
  for (const id of ['ret-on', 'ret-days', 'ret-custom', 'ret-save']) $(id).disabled = lock;
  $('ret-preview').disabled = !c;
}

// `from` (a file removed in version `rev`): the version to restore it from and to read its history; default `rev`.
async function pickFile(path, rev, from) {
  const op = begin('file');
  state.file = path; state.pick = rev; state.src = from || rev;
  note('f-note', from ? 'file.deleted_note' : '');
  if (!rev) note('v-note', '');
  $('f-actions').disabled = true; // until this file's answers are on screen
  $('notice').textContent = '';
  $('selected').textContent = path;
  $('selected-when').hidden = true;
  $('file-actions').hidden = false;
  loadError('f-error', '');
  const problems = [];
  try {
    const d = await op.call('diff', rev ? { rev, path, lang: state.lang } : { path, lang: state.lang });
    if (!op.live()) return;
    $('notice').textContent = extraWarnings(d.warnings).join(' ');
    $('diff').srcdoc = withScheme(d.html);
  } catch (e) { if (!op.live()) return; $('diff').srcdoc = ''; problems.push(String(e)); }
  let hist = [];
  try {
    hist = await op.call('history', { path });
    if (!op.live()) return;
  } catch (e) { if (!op.live()) return; problems.push(String(e)); }
  // the file came from a list of this version or folder, so restoring it is valid whatever the preview said
  $('f-actions').disabled = false;
  $('f-actions').setAttribute('aria-label', fillT('act.for', { name: path }));
  $('f-actions').onclick = () => { if (pressed($('f-actions'))) return; const r = $('f-actions').getBoundingClientRect(); openMenu($('f-actions'), fileItems(path, rev, from, op.repo), r.left, r.bottom, r.top); };
  const ul = $('history'); ul.replaceChildren();
  $('history-empty').hidden = hist.length > 0;
  for (const h of hist) row(ul, h.message, () => pickFile(path, h.id), { tmpl: `${h.author} · ${dateOf(h.time, h.tz_offset_min)}${PH}`, t: h.time });
  loadError('f-error', problems.join(' '), () => pickFile(path, rev, from));
}

// Restores a file from a version, in the folder that was open when the user opened the list.
function restore(mode, rev, path, owner) {
  const go = () => act(`restore:${mode}:${path}`, async (t) => {
    const r = await t.call('restore', { rev, path, mode });
    t.say(withNotes(r.to ? `${state.T['restore.copied']} ${r.to}` : `${state.T['restore.done']} ${r.restored.join(', ')}`, r));
    if (t.here()) await refresh();
  }, owner);
  return mode === 'replace' ? askThen(state.T['restore.confirm'], go) : go();
}

// A saved folder has its own Actions, even when no file in it changed since the parent version.
async function loadFolders(rev) {
  const op = begin('folders'), opened = seq.open;
  const current = () => op.live() && seq.open === opened && state.rev === rev;
  let paths;
  try { paths = await op.call('restore_folders', { rev }); }
  catch (e) { if (current()) loadError('v-error', String(e), () => pickVersion(rev)); return; }
  if (!current()) return;
  const ul = $('saved-folders'), back = menuBack(ul);
  ul.replaceChildren();
  for (const path of paths) {
    const li = document.createElement('li'); li.className = 'row';
    li.append(path, actionsFor(li, path, () => current() ? restoreItems(rev, path, op.repo) : []));
    ul.append(li);
  }
  $('version-folders').hidden = !paths.length;
  back();
}

// A right-click may be on a different version from the selected one. Keep its id and the original
// selection throughout the menu, chooser, preview and question, even if a project is closed and reopened.
function restoreChoice(repo) {
  const opened = seq.open, choice = askKey(), version = seq.version;
  return () => state.repo === repo && seq.open === opened && seq.version === version && askKey() === choice;
}
// The same stopped change that blocks unlock also blocks a whole-project replacement.
function recoveryReason(repo) {
  const banner = $('recover-banner');
  if (banner.hidden || banner.dataset.repo !== repo) return '';
  const key = { locked: 'recover.err.locked', damaged: 'recover.err.damaged' }[banner.dataset.state];
  return state.T[key || 'recover.refused'];
}
function restoreItems(rev, path, repo) {
  const current = restoreChoice(repo), copy = state.T[path === '.' ? 'restore.copy' : 'restore.folder_copy'];
  const run = (what, fn) => current() && careStep(what, fn, repo, 'crate-working');
  return [
    { text: copy, run: async () => {
      if (!current()) return;
      const to = await window.__TAURI__.dialog.open({ directory: true, title: state.T['restore.choose'] });
      if (!to) return;
      return run(copy, async (t) => {
        const r = await t.call('restore_copy', { rev, path, to, lang: lang() });
        t.say(withNotes(`${state.T['restore.copied']} ${r.to}`, r));
      });
    } },
    { text: state.T['restore.replace'], danger: true, off: path === '.' ? recoveryReason(repo) : '', run: async () => {
      let p;
      await run(state.T['restore.check'], async (t) => { p = await t.call('restore_preview', { rev, path, lang: lang() }); });
      if (!p || !current()) return;
      await askThen(restoreQuestion(p, path), () => run(state.T['restore.working'], async (t) => {
        const r = await t.call('restore_replace', { rev: p.rev, path, stamp: p.stamp, lang: lang() });
        t.say(withNotes(fillT('restore.finished', { n: r.restored.length }), r));
        if (current()) await refresh();
      }));
    } },
  ];
}
function restoreQuestion({ rev, unsaved }, path) {
  const q = fillT(path === '.' ? 'restore.version_q' : 'restore.folder_q', { rev: rev.slice(0, 12), folder: path });
  if (!unsaved.length) return q;
  const names = unsaved.slice(0, 10);
  if (unsaved.length > 10) names.push(fillT('care.check.more', { n: unsaved.length - 10 }));
  return [q, '', fillT('restore.unsaved', { n: unsaved.length }), ...names].join('\n');
}

async function open(path) {
  const tk = (seq.open = (seq.open || 0) + 1);
  await at(path).call('open');
  if (seq.open !== tk) return; // a newer open started
  closeCtx(false);
  $('care-locks').hidden = true; $('locks-list').replaceChildren();
  $('locks-hint').textContent = ''; $('locks-retry').hidden = true;
  // nothing selected in another folder carries over (its version ids do not exist here)
  if (state.repo !== path) { state.rev = state.file = state.pick = state.src = state.mergeFile = null; note('v-note', ''); note('f-note', ''); state.limit = 100; syncErr = false; graphSig = ''; clearFileView(); hideRecover(); state.as = freshAutosaves(); closeAutosaveDetail(); paintAutosaveCard(); $('version-actions').hidden = $('file-actions').hidden = $('blame-box').hidden = true; }
  state.repo = path;
  state.remotes = []; setSyncButtons(); loadSync().catch(() => {}); // shared folders of this project
  $('bar-repo').textContent = path; // nothing of the folder before stays in the footer
  localStorage.setItem('recent', JSON.stringify([path, ...recent().filter((p) => p !== path)].slice(0, 8)));
  $('app').hidden = $('statusbar').hidden = false;
  // The engine follows the folder that is open: on for this one when its switch is on, stopped otherwise.
  await at(path).call('autosave_sync').catch(fail);
  await refresh();
  if (seq.open === tk) await loadAutosaveCard().catch(fail);
  await readUnfinished().catch(() => {});
  if (seq.open !== tk) return;
  showView('changes');
  resumeTour();
}

function renderRecent() {
  const ul = $('recent'); ul.replaceChildren();
  const r = recent();
  $('recent-empty').hidden = r.length > 0;
  for (const p of r) row(ul, p, async () => { $('path').value = p; await open(p); });
}

async function showBranches() {
  const op = begin('branches');
  let list;
  try { list = await op.call('branches'); } catch (e) { if (op.live()) { $('branches').replaceChildren(); setEmpty('branches-empty', true, e); } throw e; }
  if (!op.live()) return;
  const ul = $('branches'), back = menuBack(ul); ul.replaceChildren();
  setEmpty('branches-empty', list.length === 0);
  for (const b of list) {
    const li = document.createElement('li');
    li.className = 'row';
    const name = document.createElement('span');
    name.textContent = `${b.name}${b.current ? ' (' + state.T['branches.current'] + ')' : ''}`;
    if (b.current) name.setAttribute('aria-current', 'true');
    li.append(name);
    const meta = document.createElement('span'); meta.className = 'meta'; meta.textContent = b.subject; li.append(meta);
    const done = async (t, r) => {
      t.say(withNotes(state.T['branch.switched'], r));
      if (t.here()) { clearFileView(); await refresh(); await showBranches(); }
    };
    const goTo = async () => {
      let carry = false; // the first try changes nothing when the folder has unsaved changes; then the user is asked
      await act(`switch:${b.name}`, async (t) => {
        let r;
        try { r = await t.call('switch', { name: b.name }); } catch (e) {
          if (!/uncommitted|not committed/.test(String(e))) throw e;
          carry = true;
          return;
        }
        await done(t, r);
      }, op.repo);
      if (carry) await askThen(state.T['branches.carry'], () => act(`switch:${b.name}:carry`, async (t) => done(t, await t.call('switch', { name: b.name, carry: true })), op.repo));
    };
    const here = b.current ? state.T['br.current'] : '';
    li.append(actionsFor(li, b.name, () => [
      { text: state.T['br.switch'], off: here, run: goTo },
      { text: state.T['br.merge'], off: here, run: () => showMerge(b.name) },
      { text: state.T['br.rename'], run: () => openNm(renameCfg(b.name, op.repo)) },
      { text: fill('br.delete', { name: b.name }), danger: true, off: here, run: () => deleteBranch(b.name, op.repo) },
    ]));
    ul.append(li);
  }
  back();
}

// What was chosen in Versions (version, file, buttons, comparison) does not carry over to Changes, nor the other way round.
const isPane = (x) => x === 'changes' || x === 'versions';
function dropChoice() {
  state.rev = null; clearFileView();
  $('selected').textContent = ''; $('selected-when').hidden = true;
  note('v-note', ''); note('f-note', '');
  $('files').replaceChildren(); $('files-empty').hidden = false;
  $('version-actions').hidden = $('v-amend-box').hidden = true;
  dropMenu($('version-actions'));
  markSelected();
}
async function showView(v) {
  if (v !== state.view && isPane(v) && isPane(state.view)) dropChoice();
  state.view = v;
  document.body.dataset.pane = v;
  $('notice').textContent = v === 'changes' && !state.file ? state.T['diff.none'] || '' : '';
  document.querySelectorAll('.view').forEach((s) => { s.hidden = !s.dataset.view.split(' ').includes(v); });
  document.querySelectorAll('#nav button').forEach((b) => {
    b.disabled = 'needsRepo' in b.dataset && !state.repo;
    if (b.dataset.view === v) b.setAttribute('aria-current', 'page'); else b.removeAttribute('aria-current');
  });
  if (v === 'home') renderRecent();
  if (v === 'branches') await showBranches();
  if (v === 'sync') await loadSync(); // shared folders
  if (v === 'settings') await loadSettings();
  if (v === 'versions' && state.repo) loadAutosaves().catch(fail);
  if (v === 'changes' || v === 'versions') syncHistory().catch(() => {});
  tour.sync();
}

function applyTheme(t) {
  if (t === 'light' || t === 'dark' || t === 'oled') document.documentElement.dataset.theme = t; else delete document.documentElement.dataset.theme;
  localStorage.setItem('theme', t);
  rethemeFrames();
}

// Names for versions and branch changes (SPEC-011 FR-2, FR-3). The engine checks every name; the window only asks, and a
// name it refuses stays in the dialog with the reason. `nm` is what the open dialog does; a dialog that was closed, or
// whose folder is not open any more, takes no result.
let nm = null;
function openNm(c) {
  nm = c;
  $('nm-title').textContent = c.title; $('nm-intro').textContent = c.intro; $('nm-label').textContent = c.label;
  $('nm-name').value = c.value || ''; $('nm-msg').value = '';
  document.querySelector('input[name=nm-kind][value=milestone]').checked = true;
  $('nm-extra').hidden = !c.extra; $('nm-error').hidden = true;
  $('nm-dlg').showModal(); $('nm-name').focus();
}
const closeNm = (c) => { if (nm === c) $('nm-dlg').close(); };
const nameCfg = (id, repo) => ({
  title: state.T['vname.button'], intro: state.T['nm.name_intro'], label: state.T['nm.name'], extra: true, repo, key: `name:${id}`,
  go: async (t, v) => { await t.call('name_version', { rev: id, ...v }); return state.T['vname.saved']; },
  after: () => renderTimeline(),
});
const branchCfg = (id, repo) => ({
  title: state.T['vbranch.button'], intro: state.T['nm.branch_intro'], label: state.T['nm.branch_name'], extra: false, repo, key: `branch_from:${id}`,
  go: async (t, v) => { await t.call('branch_create', { name: v.name, rev: id }); return fill('vbranch.done', { name: v.name }); },
  after: () => renderTimeline(),
});
const renameCfg = (old, repo) => ({
  title: fill('nm.rename_title', { name: old }), intro: state.T['nm.rename_intro'], label: state.T['nm.rename_name'], value: old, extra: false, repo, key: `rename:${old}`,
  go: async (t, v) => {
    await t.call('branch_rename', { old, name: v.name });
    if (t.here() && state.mergeBranch === old) state.mergeBranch = v.name;
    return fill('brename.done', { name: v.name });
  },
  after: async () => { await refresh(); await showBranches(); },
});
function wireNm() {
  $('nm-dlg').addEventListener('close', () => { nm = null; });
  $('nm-form').onsubmit = guard((e) => {
    e.preventDefault(); // the dialog stays open until the engine has accepted the name
    const c = nm;
    if (!c || e.submitter?.value !== 'ok') return $('nm-dlg').close();
    const name = $('nm-name').value.trim(), show = (m) => { $('nm-error').textContent = m; $('nm-error').hidden = false; };
    if (!name && !c.optional) { show(state.T['nm.empty']); return $('nm-name').focus(); }
    $('nm-error').hidden = true;
    const v = { name, message: $('nm-msg').value, kind: document.querySelector('input[name=nm-kind]:checked').value };
    return act(c.key, async (t) => {
      let done;
      try { done = await c.go(t, v); } catch (err) {
        if (t.here() && nm === c) return show(String(err));
        closeNm(c);
        return t.fail(err);
      }
      closeNm(c);
      t.say(done);
      if (t.here()) await c.after(t);
    }, c.repo);
  });
}
// The names on the selected version, each with a button that deletes the name only.
// The review actions need a message and a key: the message is typed in the same small window as a name (`optional`: it may stay empty).
const reviewCfg = (verdict, key, id, repo) => ({
  title: state.T[key], intro: state.T['review.intro'], label: state.T['review.message'], extra: false, optional: true, repo, key: `review:${id}:${verdict}`,
  go: async (t, v) => { await t.call('review', { rev: id, verdict, message: v.name }); return state.T['review.saved']; },
  after: async () => { await renderTimeline(); await showReviews(); },
});
// FR-11, the list of a version (`f`: versionFacts). The one place where the message of a review is asked is the small window above.
const versionItems = (id, repo, f) => {
  const unknown = f.unknown ? state.T['act.unknown'] : '', review = (verdict, key) => ({ text: state.T[key], run: () => openNm(reviewCfg(verdict, key, id, repo)) });
  const [copy, replace] = restoreItems(id, '.', repo);
  return [
    { text: state.T['vname.button'], run: () => openNm(nameCfg(id, repo)) },
    { text: state.T['vbranch.button'], run: () => openNm(branchCfg(id, repo)) },
    copy,
    careCrateItem(id, repo), // Project care
    { text: state.T['version.pick'], off: unknown || (f.here ? state.T['act.pick_here'] : ''),
      run: () => act(`pick:${id}`, async (t) => afterVersionCommand(t, await t.call('pick', { rev: id })), repo) },
    { text: state.T['version.amend'], off: unknown || (f.latest ? '' : state.T['version.amend_only_latest']),
      run: async () => { if (state.rev !== id) await pickVersion(id); if (state.rev === id) { $('v-amend-box').hidden = false; $('v-amend-msg').focus(); } } },
    review('request', 'review.request'), review('approve', 'review.approve'), review('comment', 'review.comment'), review('changes', 'review.changes'),
    { text: state.T['version.revert'], off: f.first ? state.T['version.first_revert'] : '', run: () => revertVersion(id, repo) },
    replace,
  ];
};
function paintNames() {
  const ul = $('v-names'), r = state.rev && state.graph?.rows.find((x) => x.id === state.rev), repo = state.repo;
  const back = menuBack(ul);
  ul.replaceChildren();
  if (!r) return;
  for (const [kind, list] of [['milestone', r.milestones], ['tag', r.tags]]) {
    for (const n of list) {
      const li = document.createElement('li'), what = state.T[`chip.${kind}`];
      li.append(`${what} ${n}`);
      li.append(actionsFor(li, `${what} ${n}`, () => [{ text: fill('vname.delete', { name: n }), danger: true,
        run: () => askThen(fill('vname.delete_q', { kind: what, name: n }), () => act(`name_delete:${kind}:${n}`, async (t) => {
          await t.call('name_delete', { name: n, kind });
          t.say(state.T['vname.deleted']);
          if (t.here()) await renderTimeline();
        }, repo)) }]));
      ul.append(li);
    }
  }
  back();
}
// Delete a branch: the engine says how many versions only this branch holds. None: one question. Some: a second question
// with the number. The deletion carries the tip and the number that were asked about; the engine refuses if either moved.
const deleting = new Set();
async function deleteBranch(name, repo) {
  const k = `${repo}|${name}`;
  if (deleting.has(k)) return; // a double click
  deleting.add(k);
  try {
    const op = begin('branch_loss');
    if (op.repo !== repo) throw new Error(state.T['write.stale']);
    const l = await op.call('branch_loss', { name });
    if (!op.live()) return;
    if (l.refused) { $('notice').textContent = fill('bdel.clinical', { name, n: l.only_here }); return; }
    if (!(await ask(fill('bdel.q', { name })))) return;
    if (l.only_here > 0 && !(await ask(fill('bdel.q2', { name, n: l.only_here })))) return;
    if (state.repo !== repo) return;
    await act(`branch_delete:${name}`, async (t) => {
      await t.call('branch_delete', { name, tip: l.tip, lost: l.only_here });
      t.say(fill('bdel.done', { name }));
    }, repo);
    if (state.repo === repo) { await refresh(); await showBranches(); }
  } finally { deleting.delete(k); }
}

// FR-11, the list of a file. `pick` is the version it is shown in (none: the file in the folder), `from` the version that has
// it when the file was removed there. Saving a copy and going back need a version; going back replaces the file, so it is last.
function fileItems(path, pick, from, repo) {
  const src = from || pick, lock = (cmd, done) => act(`${cmd}:${path}`, async (t) => {
    try { await t.call(cmd, { path, lang: lang() }); }
    catch (e) {
      // A missing drive has the same inline explanation here as it does in Project care.
      const list = t.here() && await t.call('locks', { lang: lang() }).catch(() => null);
      if (list?.missing) return t.say(list.hint);
      throw e;
    }
    t.say(state.T[done]);
  }, repo);
  const dir = path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '';
  const ext = (path.split('/').pop().match(/^.+\.([^.]+)$/) || [])[1];
  const never = (kind, text, p) => ({ text, run: () => act('ignore', async (t) => {
    const r = await t.call('ignore_add', { kind, path: p || path });
    const what = r.added ? 'ign.done' : 'ign.exists';
    t.say(fillT(what, { line: r.line }) + (r.tracked.length ? ` ${fillT('ign.tracked', { n: r.tracked.length })}` : ''));
    if (t.here()) await refresh();
    // the Settings text is new again, unless the person has changed it: then it stays and the stamp refuses an old save
    if (t.here() && state.ignRepo === state.repo) await loadIgnore('auto');
  }, repo) });
  return [
    { text: state.T['blame.button'], run: async () => { if (state.file !== path || state.pick !== (pick || null) || state.src !== (src || null)) await pickFile(path, pick || null, from || undefined); if (state.file === path) await showBlame(); } },
    { text: state.T['lock.button'], run: () => lock('lock', 'lock.done') },
    { text: state.T['unlock.button'], run: () => lock('unlock', 'unlock.done') },
    ...(pick ? [{ text: state.T['restore.copy'], run: () => restore('copy', src, path, repo) }] : []),
    never('file', state.T['ctx.file']),
    ...(dir ? [never('folder', fillT('ctx.folder', { folder: dir }), dir)] : []),
    ...(ext ? [never('type', fillT('ctx.type', { type: `*.${ext}` }))] : []),
    ...(pick ? [{ text: state.T['restore.replace'], danger: true, run: () => restore('replace', src, path, repo) }] : []),
  ];
}
// "Never save ..." (SPEC-011 FR-1): the right-click menu of a changed file and the rules text in Settings. The rules
// are read, checked and written by the engine (ignore_get, ignore_add, ignore_set); the window only asks.
let ctxFrom = null;
function closeCtx(back) {
  const m = $('ctx');
  if (m.hidden) return;
  m.hidden = true; m.replaceChildren();
  ctxFrom?.setAttribute?.('aria-expanded', 'false');
  if (back && ctxFrom?.isConnected) ctxFrom.focus();
  ctxFrom = null;
}
// A thing whose button is gone or changed takes its open list with it.
const dropMenu = (box) => { if (ctxFrom && box.contains(ctxFrom)) closeCtx(false); };
// The list of a thing that is drawn again closes, and the focus goes to the new button of the same thing, if there is one.
const menuBack = (box) => {
  const f = ctxFrom && box.contains(ctxFrom) ? ctxFrom : null;
  if (!f) return () => {};
  const q = f.dataset.path ? `button[data-path="${CSS.escape(f.dataset.path)}"]` : f.dataset.id ? `button[data-id="${f.dataset.id}"]` : `button[aria-label="${CSS.escape(f.getAttribute('aria-label'))}"]`;
  closeCtx(false);
  return () => box.querySelector(q)?.focus({ preventScroll: true });
};
// A click on the button of an open list closes it: the pointer-down already did, so that click opens nothing. Only a primary
// press counts, and only for a moment: a right-click or a press that never ends in a click leaves nothing behind.
const pressed = (b) => { const t = Number(b.dataset.was || 0); delete b.dataset.was; return Date.now() - t < 1500; };
const fillT = (k, v) => Object.entries(v).reduce((t, [n, x]) => t.replace(`{${n}}`, () => x), state.T[k] || '');
// The one list of actions of a thing (a changed file, a version, a name, a branch). `items`: { text, run, danger, off }.
// A dangerous entry (it deletes something) stands at the end after a line and has the danger colour; its words say it too.
// `off` is the reason an entry is not possible now: it stays, greyed, reachable with the arrow keys, and does nothing.
// `items` may be a promise (facts that must be read first). `top` is the upper edge of the button that opened the list: when
// the list does not fit below it, it goes above it, so it never covers the button (a double click then cannot choose an entry).
function openMenu(from, items, x, y, top) {
  if (items.then) return guard(async () => { const list = await items; if (from.isConnected) openMenu(from, list, x, y, top); })();
  closeCtx(false);
  if (!items.length) return;
  ctxFrom = from;
  from.setAttribute?.('aria-expanded', 'true');
  const m = $('ctx');
  items.forEach((it, i) => {
    if (it.danger && i > 0 && !items[i - 1].danger) { const hr = document.createElement('hr'); hr.setAttribute('role', 'separator'); m.append(hr); }
    const b = document.createElement('button');
    b.type = 'button'; b.setAttribute('role', 'menuitem'); b.tabIndex = -1; b.textContent = it.text;
    if (it.danger) b.classList.add('ctx-danger');
    if (it.off) {
      b.setAttribute('aria-disabled', 'true');
      const w = document.createElement('span'); w.className = 'why'; w.textContent = it.off; b.append(w);
      b.onclick = (e) => e.preventDefault();
    } else b.onclick = guard((e) => { if (e.detail > 1) return; closeCtx(true); return it.run(); }); // the 2nd click of a double click chooses nothing
    m.append(b);
  });
  m.hidden = false;
  const h = m.offsetHeight, fits = y + h <= innerHeight - 4;
  m.style.left = `${Math.max(0, Math.min(x, innerWidth - m.offsetWidth - 4))}px`;
  m.style.top = `${Math.max(0, Math.min(!fits && top !== undefined && top - h >= 0 ? top - h : y, innerHeight - h - 4))}px`;
  m.querySelector('button').focus();
}
// "Actions" button of a thing, and the right-click on the thing: the same list.
function actionsFor(li, name, items) {
  const b = document.createElement('button');
  b.textContent = state.T['act.button']; b.setAttribute('aria-label', fillT('act.for', { name }));
  b.setAttribute('aria-haspopup', 'menu'); b.setAttribute('aria-expanded', 'false');
  b.onclick = () => {
    if (pressed(b)) return;
    const r = b.getBoundingClientRect(); openMenu(b, items(), r.left, r.bottom, r.top);
  };
  li.addEventListener('contextmenu', (e) => { e.preventDefault(); openMenu(b, items(), e.clientX, e.clientY); });
  return b;
}
// Right-click, Shift+F10 and the menu key on a row of a list open the same list as its "Actions" button. `itemsFor(button)`
// gives the entries (or a promise of them).
function wireMenu(box, sel, itemsFor) {
  const show = (b, x, y) => { if (state.repo) openMenu(b, itemsFor(b), x, y); };
  box.addEventListener('contextmenu', (e) => {
    const b = e.target.closest(sel);
    if (!b) return;
    e.preventDefault();
    const r = b.getBoundingClientRect();
    // from the keyboard the event has no position (0, 0): the menu opens at the row
    show(b, e.clientX || r.left + 16, e.clientY || r.bottom);
  });
  box.addEventListener('keydown', (e) => {
    const b = e.target.closest(sel);
    if (b && (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey))) {
      e.preventDefault();
      const r = b.getBoundingClientRect();
      show(b, r.left + 16, r.bottom);
    }
  });
}
function wireCtx() {
  const m = $('ctx');
  // FR-11: the lists of files (in Changes, in a version, with a merge conflict), versions and autosaves
  wireMenu($('status'), 'button[data-path]', (b) => fileItems(b.dataset.path, null, null, state.repo));
  wireMenu($('files'), 'button[data-path]', (b) => fileItems(b.dataset.path, b.dataset.rev, b.dataset.from, state.repo));
  wireMenu($('merge-conflicts'), 'button[data-path]', (b) => conflictItems(b.dataset.path, state.repo));
  wireMenu($('timeline'), 'button[data-id]', (b) => versionMenu(b.dataset.id, state.repo)); // also without selecting the version
  wireMenu($('autosaves'), 'button[data-id]', (b) => { const i = state.as.items.find((x) => x.id === b.dataset.id); return i ? autosaveItems(i) : []; });
  m.addEventListener('keydown', (e) => {
    const all = [...m.querySelectorAll('button')], i = all.indexOf(document.activeElement);
    if (e.key === 'ArrowDown') all[(i + 1) % all.length].focus();
    else if (e.key === 'ArrowUp') all[(i - 1 + all.length) % all.length].focus();
    else if (e.key === 'Home') all[0].focus();
    else if (e.key === 'End') all.at(-1).focus();
    else if (e.key === 'Escape' || e.key === 'Tab') closeCtx(true);
    else return;
    e.preventDefault(); e.stopPropagation();
  });
  document.addEventListener('pointerdown', (e) => { if (e.button === 0 && ctxFrom?.contains?.(e.target)) ctxFrom.dataset.was = String(Date.now()); if (!m.contains(e.target)) closeCtx(false); }, true);
  addEventListener('blur', () => closeCtx(false));
  addEventListener('resize', () => closeCtx(false));
  $('ign-reload').onclick = guard(() => loadIgnore('explicit'));
  $('ign-save').onclick = guard(() => {
    if (state.ignRepo !== state.repo) return; // the text in the box belongs to no open folder
    return act('ignore_set', async (t) => {
      $('ign-error').hidden = true;
      const text = $('ign-text').value, stamp = state.ignStamp;
      try { await t.call('ignore_set', { text, stamp }); } catch (err) { $('ign-error').textContent = String(err); $('ign-error').hidden = false; return; }
      $('ign-status').textContent = state.T['ign.saved'];
      if (t.here()) await loadIgnore('saved', text);
    }, state.ignRepo);
  });
}
// Reads the rules and the list of ignored files. What happens to the text box depends on why:
// 'visit' (Settings opened) and 'auto' (after a menu rule): the box is replaced only if the person has not changed it, which
// is looked at again when the answer is here; 'explicit' (Load the rules again): replaced, except what was typed after the click;
// 'saved' (after the person's own Save of `sent`): the new stamp is taken only if the file holds exactly what was sent.
// A box that is kept keeps its old stamp as well, so that the next Save refuses if the file changed meanwhile.
// A box that belongs to another folder is always emptied first.
async function loadIgnore(mode = 'visit', sent = '') {
  const none = !state.repo, fresh = state.ignRepo !== state.repo;
  const txt = $('ign-text'), ul = $('ign-list');
  $('ign-norepo').hidden = !none;
  for (const id of ['ign-text', 'ign-save', 'ign-reload']) $(id).disabled = none;
  $('ign-error').hidden = true;
  if (mode === 'visit' || mode === 'explicit') $('ign-status').textContent = '';
  if (none || fresh) {
    state.ignRepo = null; state.ignLoaded = ''; state.ignStamp = '';
    txt.value = ''; ul.replaceChildren(); $('ign-link').hidden = true; $('ign-none').hidden = true;
    if (none) return;
    $('ign-save').disabled = txt.disabled = true; // until the text of this folder is here
  }
  const before = mode === 'saved' ? sent : txt.value;
  const op = begin('ignore'), r = await op.call('ignore_get');
  if (!op.live()) return;
  const now = txt.value, lf = (x) => x.replace(/\r\n/g, '\n');
  if (fresh || (mode === 'explicit' ? now === before : mode === 'saved' ? false : now === state.ignLoaded)) {
    txt.value = r.text; // a text box holds LF only; the engine gives each line its own end back
    state.ignLoaded = txt.value; state.ignStamp = r.stamp; state.ignRepo = op.repo;
  } else if (mode === 'saved' && lf(r.text) === lf(sent)) {
    state.ignLoaded = lf(r.text); state.ignStamp = r.stamp;
    if (now === sent) txt.value = r.text; // typed since: the text stays
  }
  $('ign-link').hidden = !r.link;
  for (const id of ['ign-text', 'ign-save']) $(id).disabled = r.link;
  if (r.ignored_error) { $('ign-error').textContent = r.ignored_error; $('ign-error').hidden = false; }
  ul.replaceChildren();
  for (const p of r.ignored) { const li = document.createElement('li'); li.className = 'meta'; li.textContent = p; ul.append(li); }
  if (r.ignored_more) { const li = document.createElement('li'); li.className = 'meta'; li.textContent = fillT('ign.more', { n: r.ignored_more }); ul.append(li); }
  $('ign-none').hidden = r.ignored.length > 0 || !!r.ignored_error;
}

// ---- Project care (SPEC-011 FR-6): locks on this computer and in the shared folder ---------------------------------------
async function loadLocks() {
  const op = begin('locks'), opened = seq.open, ul = $('locks-list');
  const current = () => op.live() && seq.open === opened;
  $('care-locks').hidden = !op.repo;
  if (!op.repo) return;
  let list;
  try { list = await op.call('locks', { lang: lang() }); }
  catch (e) { list = { hint: String(e), locks: [], missing: true }; }
  if (!current()) return;
  const back = menuBack(ul);
  ul.replaceChildren();
  $('locks-hint').textContent = [list.hint, !list.missing && !list.locks.length && state.T['locks.empty']].filter(Boolean).join(' ');
  $('locks-retry').hidden = !list.missing;
  for (const lock of list.locks) {
    const li = document.createElement('li'), info = document.createElement('div');
    li.className = 'row'; info.append(lock.path);
    const { name, device } = lock.owner;
    const line = (text) => { const s = document.createElement('span'); s.className = 'meta'; s.textContent = text; info.append(s); };
    line(fillT('locks.details', { name, device, time: new Date(lock.time * 1000).toLocaleString(lang()) }));
    if (lock.note) line(fillT('locks.note', { note: lock.note }));
    if (!lock.mine) line(fillT('locks.ask', { name }));
    li.append(info, actionsFor(li, lock.path, () => lockItems(lock, op.repo, current)));
    ul.append(li);
  }
  back();
}
function lockItems({ path, mine, owner, stamp }, repo, current) {
  if (!current()) return [];
  const release = (force) => current() && act(`unlock:${path}`, async (t) => {
    try {
      await t.call('unlock', { path, force, stamp, lang: lang() });
      t.say(state.T['unlock.done']);
    } catch (e) {
      t.say(String(e)); // a disconnected drive is explained in the list, too
    } finally {
      if (current()) await loadLocks();
    }
  }, repo);
  const off = recoveryReason(repo);
  const unlock = { text: state.T['unlock.button'], off, run: () => release(false) };
  if (mine) return [unlock];
  const { name, device } = owner;
  return [
    { ...unlock, off: fillT('locks.ask', { name }) },
    { text: state.T['locks.force'], danger: true, off, run: () => current() && askThen(fillT('locks.confirm', { name, device, path }), () => release(true)) },
  ];
}

// ---- Project care (SPEC-011 FR-8, FR-9): check, free disk space, exports ------------------------------------------------
// Every long step goes through careStep: one `act` key for all of them, so a second press joins the first and two never run
// on one project; the engine gives no progress, so the window shows what runs and for how long. Autosave is paused by the
// Rust side while a step that writes runs.
const CARE_BUTTONS = ['care-quick', 'care-full', 'care-gc-go', 'care-git-to', 'care-git-browse', 'care-git-go'];
const careBytes = (n) => { const u = ['B', 'KB', 'MB', 'GB', 'TB']; let i = 0; while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; } return `${i ? n.toFixed(1) : n} ${u[i]}`; };
function careStep(what, fn, owner, status = 'care-working') {
  return act('care', async (t) => {
    const st = $(status), t0 = Date.now();
    const paint = () => { st.textContent = fillT('care.working', { what, s: Math.floor((Date.now() - t0) / 1000) }); };
    paint();
    const iv = setInterval(paint, 1000);
    try { await fn(t); } finally { clearInterval(iv); st.textContent = ''; }
  }, owner);
}
async function loadCare() {
  const none = !state.repo, fresh = state.careRepo !== state.repo;
  state.careRepo = state.repo;
  if (fresh) for (const id of ['care-check-result', 'care-gc-result', 'care-git-result', 'care-gc-lost']) $(id).textContent = '';
  if (fresh) { $('care-check-list').replaceChildren(); $('care-check-help').hidden = true; $('care-gc-lost').hidden = true; $('care-git-to').value = ''; }
  $('care-norepo').hidden = !none;
  for (const id of CARE_BUTTONS) $(id).disabled = none;
  $('care-gc-off').hidden = true;
  if (fresh) $('care-gc').hidden = !none;
  if (none) return;
  const op = begin('care'), c = await op.call('care_state');
  if (!op.live()) return;
  // No free space section for clinical projects; other blocks show a reason.
  $('care-gc').hidden = c.clinical;
  $('care-gc-off').textContent = c.gc_block || ''; $('care-gc-off').hidden = !c.gc_block;
  $('care-gc-go').disabled = !!c.gc_block;
  if (c.gc_block) $('care-gc-go').setAttribute('aria-describedby', 'care-gc-off'); else $('care-gc-go').removeAttribute('aria-describedby');
}
async function careCheck(full) {
  const repo = state.repo;
  await careStep(state.T[full ? 'care.check.full' : 'care.check.quick'], async (t) => {
    const r = await t.call('care_fsck', { full });
    const bad = r.problems.length, msg = bad ? fillT('care.check.bad', { n: bad, m: r.checked }) : fillT('care.check.ok', { n: r.checked });
    if (!t.here()) return t.say(msg);
    $('care-check-result').textContent = msg;
    const ul = $('care-check-list'); ul.replaceChildren();
    for (const p of r.problems.slice(0, 200)) { const li = document.createElement('li'); li.className = 'meta'; li.textContent = p; ul.append(li); }
    if (bad > 200) { const li = document.createElement('li'); li.className = 'meta'; li.textContent = fillT('care.check.more', { n: bad - 200 }); ul.append(li); }
    $('care-check-help').hidden = !bad;
  }, repo);
}
// Free disk space: trial run, then the question, then the real run; the two results are compared. The real run is given
// the numbers of the trial; if something grew meanwhile it changes nothing and the new trial is asked about again.
const gcNums = (x) => ({ size: careBytes(x.size), packed: x.packed, dup: x.already_packed_loose_removed, dead: x.unreachable_removed, young: x.unreachable_kept_young, ar: x.retention.removed.length });
function showGcTrial(x, changed) {
  $('care-gc-result').textContent = (changed ? `${state.T['care.gc.changed']} ` : '') + fillT('care.gc.trial', gcNums(x));
  $('care-gc-lost').textContent = state.T['care.gc.lost']; $('care-gc-lost').hidden = false;
}
async function careGc() {
  const repo = state.repo;
  let trial = null;
  await careStep(state.T['care.gc.trial_what'], async (t) => {
    const r = await t.call('care_gc_trial');
    if (!t.here()) return;
    trial = r; showGcTrial(r, false);
  }, repo);
  let changed = false;
  while (trial) {
    const n = gcNums(trial); let next = null;
    const why = changed ? `${state.T['care.gc.changed']}\n\n` : '';
    await askThen(`${why}${fillT('care.gc.trial', n)}\n\n${state.T['care.gc.lost']}\n\n${fillT('care.gc.question', n)}`, () => careStep(state.T['care.gc.run_what'], async (t) => {
      const r = await t.call('care_gc_run', { agreed: { packed: n.packed, dup: n.dup, dead: n.dead, ar: n.ar } });
      if (r.changed) { if (t.here()) { next = r.trial; showGcTrial(r.trial, true); } return; }
      const d = { packed: r.packed, dup: r.already_packed_loose_removed, dead: r.unreachable_removed, young: r.unreachable_kept_young, ar: r.retention.removed.length, before: careBytes(r.before), after: careBytes(r.after) };
      const same = d.packed === n.packed && d.dup === n.dup && d.dead === n.dead && d.ar === n.ar && d.young === n.young;
      const details = [...new Set([r.retention.note, ...r.retention.warnings].filter(Boolean))];
      const msg = [fillT('care.gc.done', d), same ? state.T['care.gc.same'] : fillT('care.gc.differs', n), state.T['care.gc.size_note'],
        ...details.map((detail) => fillT('care.gc.details', { detail }))].join(' ');
      if (!t.here()) return t.say(msg);
      $('care-gc-result').textContent = msg; $('care-gc-lost').hidden = true;
      await loadCare();
    }, repo));
    trial = next; changed = true;
  }
}
// An export goes into a new or empty folder that the person chooses; the engine's side refuses anything else.
function careGit() {
  const to = $('care-git-to').value.trim();
  if (!to) { $('care-git-result').textContent = state.T['care.dest_none']; return $('care-git-to').focus(); }
  $('care-git-result').textContent = '';
  return careStep(state.T['care.git.what'], async (t) => {
    const r = await t.call('care_export_git', { to });
    const msg = fillT('care.git.done', { to: r.to, commits: r.commits, branches: r.branches.length, tags: r.tags.length, lfs: r.lfs_files });
    if (t.here()) $('care-git-result').textContent = msg;
    t.say(msg);
  }, state.repo);
}
// The entry of the Actions list of a version: one version as a RO-Crate folder.
const careCrateItem = (id, repo) => ({ text: state.T['care.crate.entry'], run: async () => {
  const to = await window.__TAURI__.dialog.open({ directory: true, title: state.T['care.crate.pick'] });
  if (!to) return;
  return careStep(state.T['care.crate.what'], async (t) => {
    const r = await t.call('care_export_crate', { rev: id, to });
    t.say(fillT('care.crate.done', { to: r.to, files: r.files }));
  }, repo, 'crate-working');
} });
function wireCare() {
  $('locks-retry').onclick = guard(loadLocks);
  $('care-quick').onclick = guard(() => careCheck(false));
  $('care-full').onclick = guard(() => careCheck(true));
  $('care-gc-go').onclick = guard(careGc);
  $('care-git-go').onclick = guard(careGit);
  $('care-git-browse').onclick = guard(async () => { const p = await window.__TAURI__.dialog.open({ directory: true }); if (p) $('care-git-to').value = p; });
}

async function loadSettings() {
  const c = await appCall('config_get', { repo: null });
  $('aname').value = c['user.name'] || '';
  $('aemail').value = c['user.email'] || '';
  const mode = (await appCall('update_mode', {})).mode;
  document.querySelectorAll('input[name=updmode]').forEach((r) => { r.checked = r.value === mode; });
  // one card that fails does not stop the others
  for (const card of [loadShell, loadIgnore, loadRetention, loadAutosaveCard, loadCare, loadLocks]) await guard(card)();
}

// ---- Shared folders (SPEC-011 FR-4, FR-5): the engine's remotes, Send (push), Get (pull), Copy (clone) -----------------
// `state.remotes` is the list of the open project ({ name, path, here }). Send and Get are on when it is not empty. Send,
// Get and Copy run in Rust off the window thread; the window stays usable and the notice line says that it works. Send and
// Get share one key, so a second press does nothing and the two never run at once on one project.
const setSyncButtons = () => {
  const on = !!state.repo && (state.remotes || []).length > 0;
  for (const id of ['push', 'pull']) { $(id).disabled = !on; $(id).setAttribute('aria-disabled', on ? 'false' : 'true'); $(`${id}-tip`).textContent = state.T[on ? 'sync.tip' : 'sync.none'] || ''; }
};
async function loadSync() {
  const op = begin('remotes');
  let list = [];
  try { list = await op.call('remote_list'); } catch (e) { if (op.live()) paintSync([]); throw e; }
  if (op.live()) paintSync(list);
}
function paintSync(list) {
  state.remotes = list; setSyncButtons();
  const ul = $('sync-list'), back = menuBack(ul); ul.replaceChildren();
  $('sync-empty').hidden = list.length > 0;
  for (const r of list) {
    const li = document.createElement('li'); li.className = 'row';
    const name = document.createElement('span'); name.textContent = r.path; li.append(name);
    if (!r.here) { const m = document.createElement('span'); m.className = 'meta'; m.textContent = state.T['sync.gone']; li.append(m); }
    li.append(actionsFor(li, r.path, () => [
      { text: state.T['sync.send_to'], run: () => syncDo('push', r) },
      { text: state.T['sync.get_from'], run: () => syncDo('pull', r) },
      { text: state.T['sync.remove'], danger: true, run: () => askThen(fill('sync.remove.q', { folder: r.path }), () => act('remote_remove', async (t) => {
        await t.call('remote_remove', { name: r.name });
        t.say(state.T['sync.removed']);
        if (t.here()) await loadSync();
      })) },
    ]));
    ul.append(li);
  }
  back();
}
// One shared folder: the action goes there. Several: the person chooses in a small dialog.
function syncChoose(kind) {
  const list = state.remotes || [];
  if (!list.length) return fail(state.T['sync.none']);
  if (list.length === 1) return syncDo(kind, list[0]);
  $('sync-dlg-what').textContent = state.T[kind === 'push' ? 'sync.choose.send' : 'sync.choose.get'];
  const box = $('sync-dlg-list'); box.replaceChildren();
  for (const r of list) {
    const b = document.createElement('button'); b.type = 'button'; b.textContent = r.path;
    b.onclick = guard(() => { $('sync-dlg').close(); return syncDo(kind, r); });
    box.append(b);
  }
  $('sync-dlg').showModal(); box.querySelector('button').focus();
}
// The warnings of the engine (a name that differs between devices, a version still being copied, links not made): plain text, 10 lines, then the rest counted.
const showNotes = (w = []) => {
  const ul = $('sync-notes'); ul.replaceChildren();
  for (const x of w.slice(0, 10)) { const li = document.createElement('li'); li.textContent = x; ul.append(li); }
  if (w.length > 10) { const li = document.createElement('li'); li.textContent = fill('sync.more', { n: w.length - 10 }); ul.append(li); }
};
const syncDo = (kind, r) => act('sync', async (t) => {
  if (![...running.keys()].some((k) => k.startsWith('copy|'))) showNotes(); // not the notes of a Copy that still runs
  t.say(fill(kind === 'push' ? 'sync.sending' : 'sync.getting', { folder: r.path }));
  const res = await t.call(kind, { remote: r.name });
  if (t.here()) showNotes(res.warnings);
  if (kind === 'push') {
    const n = res.versions_sent;
    t.say(fill(n === 0 ? 'sync.sent.none' : n === 1 ? 'sync.sent.one' : 'sync.sent.many', { n, folder: r.path }) + (res.newer ? ` ${state.T['sync.newer']}` : ''));
    return;
  }
  t.say(fill(res.conflicts ? 'sync.conflict' : res.tips_brought ? 'sync.got' : 'sync.got.none', { folder: r.path }));
  if (!t.here() || !(res.conflicts || res.tips_brought)) return;
  // versions, branch, status bar and the open file are new
  clearFileView(); graphSig = '';
  await refresh();
  if (res.conflicts) { await showMerge(null); t.say(fill('sync.conflict', { folder: r.path })); } // the merge screen clears the notice line
});
function wireSync(tauri) {
  $('push').onclick = guard(() => syncChoose('push'));
  $('pull').onclick = guard(() => syncChoose('pull'));
  $('sync-dlg').addEventListener('close', () => { $('sync-dlg-list').replaceChildren(); });
  $('sync-add').onclick = guard(async () => {
    const p = await tauri.dialog.open({ directory: true });
    if (!p) return;
    await act('remote_add', async (t) => {
      const r = await t.call('remote_add', { path: p });
      t.say(fill('sync.added', { folder: p }));
      if (!t.here()) return;
      $('sync-warn').textContent = r.warning ? fill('sync.warn', { detail: r.warning }) : ''; $('sync-warn').hidden = !r.warning;
      await loadSync();
    });
  });
  for (const [b, f] of [['copy-from-browse', 'copy-from'], ['copy-to-browse', 'copy-to']]) $(b).onclick = guard(async () => { const p = await tauri.dialog.open({ directory: true }); if (p) $(f).value = p; });
  $('copy-go').onclick = guard(async () => {
    const folder = $('copy-from').value.trim(), dest = $('copy-to').value.trim(), st = $('copy-status'), er = $('copy-error');
    er.hidden = true; st.textContent = '';
    if (!folder || !dest) { er.textContent = state.T['sync.copy.need']; er.hidden = false; return; }
    if (running.has(`copy|${dest}`)) return;
    running.set(`copy|${dest}`, new Set()); setBusy($('copy-go'), true);
    st.textContent = state.T['sync.copy.working'];
    if (![...running.keys()].some((k) => k.endsWith('|sync'))) showNotes(); // not the notes of a Send or Get that still runs
    try {
      const r = await appCall('clone', { folder, dest });
      st.textContent = state.T['sync.copy.done']; showNotes(r.warnings);
      $('path').value = r.root;
      await open(r.root);
    } catch (e) { st.textContent = ''; er.textContent = String(e); er.hidden = false; } finally { running.delete(`copy|${dest}`); setBusy($('copy-go'), false); }
  });
}

// File Explorer menu (SPEC-004 FR-9): the same per-user entries the installer writes.
async function loadShell() {
  const st = await appCall('shell_status');
  state.shellOk = st.supported !== false;
  $('shell-card').hidden = !state.shellOk; // no File Explorer menu where the system has none
  if (!state.shellOk) return;
  $('shell-status').textContent = state.T[st.installed ? 'settings.shell.on' : 'settings.shell.off'];
  $('shell-toggle').textContent = state.T[st.installed ? 'settings.shell.remove' : 'settings.shell.add'];
  $('shell-toggle').dataset.installed = st.installed ? '1' : '';
}

// Folder or file named by the Explorer menu or a second start: open its repository (and file history).
async function handleOpen(req) {
  if (!req) return;
  if (req.error) return fail(req.error);
  await open(req.repo);
  if (req.file) await pickFile(req.file, null);
}

// Update check and install run in Rust (signed manifest, signed file); the UI only asks and shows progress.
let found = null;
const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
// "None of the fallback platforms [...] were found": the release has no update file for this system.
const noFile = (e) => /fallback platforms|platform.*(not found|were not found)/i.test(String(e));
const updateError = (e) => { $('upd-dl').hidden = !noFile(e); return noFile(e) ? state.T['update.no_file'] : `${state.T['update.error']} ${e}`; };
// Release notes as plain text with their line breaks: markdown signs of headings, lists and emphasis are left out.
const plainNotes = (t) => String(t || '').replace(/\r\n?/g, '\n').replace(/^\s{0,3}#{1,6}\s+/gm, '').replace(/^\s*[-*+]\s+/gm, '\u2022 ').replace(/(\*{1,3})(?=\S)([^*\n]*?\S)\1/g, '$2').replace(/`([^`\n]+)`/g, '$1').replace(/\n{3,}/g, '\n\n').trim();
const availableText = (u) => state.T['update.available'].replace('{v}', u.version);
const managedText = (u) => state.T['update.managed'].replace('{v}', u.version).replace('{cmd}', u.managed);
function showManagedUpdate(u, settings) {
  const cmd = u.managed ?? settings.managed;
  if (cmd == null) return false;
  found = null;
  const key = cmd ? 'update.package' : 'update.package_only';
  const text = state.T[key].replace('{v}', u.version).replace('{cmd}', cmd).replace('{url}', settings.download_page);
  $('upd-status').textContent = $('upd-banner-text').textContent = text;
  $('upd-dl').hidden = !settings.download_page;
  $('upd-banner').hidden = false;
  $('uinstall').hidden = $('upd-banner-install').hidden = $('upd-banner-try').hidden = true;
  return true;
}
async function checkForUpdate(quiet, settings) {
  if (!quiet) $('upd-status').textContent = state.T['update.checking'];
  let u;
  try { u = await invoke('update_check'); } catch (e) {
    if (!quiet) $('upd-status').textContent = updateError(e);
    return;
  }
  if (u) settings ??= await appCall('update_mode', {});
  if (u && settings.download_page && showManagedUpdate(u, settings)) {
    $('upd-notes').textContent = plainNotes(u.notes);
    return;
  }
  found = u;
  if (!quiet) {
    $('upd-status').textContent = u ? (u.managed ? managedText(u) : availableText(u)) : state.T['update.current'];
    $('upd-notes').textContent = plainNotes(u?.notes);
    $('upd-dl').hidden = true;
    $('uinstall').hidden = !u || !!u.managed;
  } else if (u) {
    $('upd-banner-text').textContent = u.managed ? managedText(u) : availableText(u);
    $('upd-banner-install').hidden = !!u.managed;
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
  $('uinstall').disabled = $('upd-banner-install').disabled = $('upd-banner-try').disabled = true;
  try {
    // The version on screen is sent back, so the install refuses if the manifest now offers another one.
    await invoke('update_install', { progress: ch, version: found.version, lang: state.lang });
  } catch (e) {
    progress.hidden = true;
    $('upd-status').textContent = updateError(e);
  } finally {
    $('uinstall').disabled = $('upd-banner-install').disabled = $('upd-banner-try').disabled = false;
  }
}

// The update choices (history-tools FR-27): off | notify | download | install. The shell does the work for the last two
// (it keeps the verified download; with `install` it installs when Alfred is closed) and the page only says so.
async function startUpdates() {
  const report = await invoke('update_report').catch(() => null);
  const failedText = (v) => state.T['update.not_installed'].replace('{v}', v);
  // an installation that did not finish: said in simple words with a button to try now; never tried again by itself
  const showTry = (v) => {
    found = { version: v };
    $('upd-banner-text').textContent = failedText(v);
    $('upd-banner-install').hidden = true;
    $('upd-banner-try').hidden = false;
    $('upd-banner').hidden = false;
  };
  if (report?.kind === 'done') $('notice').textContent = state.T['update.done'].replace('{v}', report.version);
  const settings = await appCall('update_mode', {});
  if (report?.kind === 'failed' && !settings.download_page) { $('notice').textContent = failedText(report.version); showTry(report.version); }
  if (settings.mode === 'off') return;
  if (settings.mode === 'notify' || settings.download_page) { await checkForUpdate(true, settings); return; }
  const u = await invoke('update_prepare').catch(() => null);
  if (!u) return;
  if (u.mode === 'failed') { showTry(u.version); return; }
  found = { version: u.version };
  const text = u.managed ? managedText(u)
    : state.T[u.mode === 'install' ? 'update.on_close' : 'update.ready'].replace('{v}', u.version);
  $('upd-status').textContent = text;
  $('upd-banner-text').textContent = text;
  $('upd-banner-install').hidden = !!u.managed || u.mode === 'install';
  $('uinstall').hidden = !!u.managed;
  $('upd-banner').hidden = false;
}

// Guided tour (SPEC-004 FR-13). Saved in the user config as gui.tour: done, later, or step:<key> (closed there).
// Steps that need an open folder are left out until one is open; "Show the tour again" then covers them.
const tourPickVersion = async () => {
  if (state.rev || !state.versions) return;
  const tl = await begin('tour').call('timeline', { limit: 1 });
  if (tl[0]) await pickVersion(tl[0].id);
};
// The folder-free steps come first; the rest are counted too and shown once a folder is open.
const TOUR_STEPS = [
  { key: 'open', view: 'home', sel: '#open-row' },
  { key: 'create', view: 'home', sel: '#create' },
  { key: 'language', sel: '#lang' },
  { key: 'theme', view: 'settings', sel: '#theme' },
  { key: 'autosave', view: 'settings', sel: '#autosave-card' },
  { key: 'retention', view: 'settings', sel: '#retention-card' },
  { key: 'shell', view: 'settings', sel: '#shell-card', when: () => state.shellOk !== false },
  { key: 'updates', view: 'settings', sel: '#update-card' },
  { key: 'feedback', view: 'settings', sel: '#help-card .feedback' },
  { key: 'changes', view: 'changes', sel: '#changes-box', repo: true },
  { key: 'save', view: 'changes', sel: '#save', repo: true },
  { key: 'stash', view: 'changes', sel: '#stash-row', repo: true },
  { key: 'search', view: 'versions', sel: '#search-form', repo: true },
  { key: 'actions', view: 'versions', sel: '#v-actions', fallback: '#timeline-empty', repo: true, prep: tourPickVersion },
  { key: 'graph', view: 'versions', sel: '#graph-slot svg', fallback: '#timeline-empty', repo: true },
  { key: 'autosaves', view: 'versions', sel: '#autosaves-intro', repo: true },
  { key: 'blame', view: 'versions', sel: '#f-actions', fallback: '#timeline-empty', repo: true,
    prep: async () => {
      await tourPickVersion();
      if (!state.rev || !$('file-actions').hidden) return;
      const f = (await begin('tour').call('show', { rev: state.rev })).files[0];
      if (f) await pickFile(f.path, state.rev);
    } },
  { key: 'names', view: 'versions', sel: '#h-time', repo: true },
  { key: 'restore', view: 'versions', sel: '#tl-pane', repo: true },
  { key: 'sharing', view: 'sync', sel: '#sync-add', repo: true },
  { key: 'rules', view: 'settings', sel: '#ign-text', repo: true },
  { key: 'locks', view: 'settings', sel: '#locks-h', repo: true },
  { key: 'care', view: 'settings', sel: '#care-check', repo: true },
  { key: 'merge', view: 'branches', sel: '#branches', repo: true },
];
// Every write of gui.tour goes through one chain, so the file gets them in the order they were made: a step shown last never
// lands after the Skip, Finish or Later that came after it.
let tourQ = Promise.resolve();
const tourWrite = (v, quiet) => (tourQ = tourQ.then(() => (quiet ? appCall('config_set', { global: true, key: 'gui.tour', value: v, repo: null }).catch(() => {}) : saveGui('gui.tour', v))));
const tour = createTour({
  steps: TOUR_STEPS,
  t: (k) => state.T[k] || k,
  show: (v) => showView(v),
  view: () => state.view,
  save: (v, resume) => {
    state.tourSaved = resume ? v : null;
    if (state.langDlgWaits) { state.langDlgWaits = false; setTimeout(() => { if (!$('lang-warn').hidden && !$('lang-dlg').open) $('lang-dlg').showModal(); }); } // the popup that the tour held back
    return tourWrite(v);
  },
  progress: (v) => { tourWrite(v, true); }, // not awaited: a slow or failing save never holds up the next step
  hasRepo: () => !!state.repo,
});
// A tour closed at "Go to Folders" carries on by itself when the first folder is opened.
const resumeTour = () => {
  const k = (state.tourSaved || '').startsWith('step:') ? state.tourSaved.slice(5) : '';
  if (TOUR_STEPS.some((x) => x.key === k && x.repo) && !tour.active()) tour.start(k);
};

window.addEventListener('DOMContentLoaded', async () => {
  const sel = $('lang');
  const t = window.__TAURI__;
  $('theme').value = localStorage.getItem('theme') || 'system';
  if (!t) { fail('Open this page in the Alfred app.'); return; }
  state.langs = await appCall('languages');
  for (const l of state.langs) sel.add(new Option(l.name, l.code));
  sel.value = localStorage.getItem('lang') || 'en';
  sel.onchange = () => { state.langChosen = true; setLang(sel.value, true); saveGui('gui.language', sel.value); };
  $('lang-dlg').onclose = () => sel.focus();
  await setLang(sel.value);
  // The user config is the durable copy (WebView2 may not flush localStorage); localStorage gave the first paint.
  const savedTheme = await cfgGet('gui.theme');
  if (THEMES.includes(savedTheme)) { applyTheme(savedTheme); $('theme').value = savedTheme; }
  const savedLang = await cfgGet('gui.language');
  if (savedLang && !state.langChosen && savedLang !== sel.value && state.langs.some((l) => l.code === savedLang)) { sel.value = savedLang; await setLang(savedLang); }
  const v = await appCall('version');
  $('v-alfred').textContent = await t.core.invoke('alfred_version');
  $('v-butler').textContent = v.version;
  document.querySelectorAll('.feedback').forEach((a) => { a.href = FEEDBACK_URL; a.hidden = !FEEDBACK_URL; });
  document.querySelectorAll('#nav button').forEach((b) => { b.onclick = guard(() => showView(b.dataset.view)); });
  $('browse').onclick = guard(async () => {
    const p = await t.dialog.open({ directory: true });
    if (p) $('path').value = p;
  });
  wireSync(t); // shared folders
  $('open').onclick = guard(() => open($('path').value.trim()));
  $('create').onclick = guard(async () => {
    const p = $('path').value.trim();
    if (running.has(`init|${p}`)) return;
    running.set(`init|${p}`, new Set());
    try { await at(p).call('init'); await open(p); } finally { running.delete(`init|${p}`); }
  });
  wireGraph();
  // relative times, about once a minute; not while the window is hidden, and once when it is shown again
  setInterval(() => { if (!document.hidden) renewTimes(); }, 60000);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) { renewTimes(); pollChanges().catch(() => {}); } });
  window.addEventListener('focus', () => { pollChanges().catch(() => {}); if (state.view !== 'changes') syncHistory().catch(() => {}); });
  setInterval(() => pollChanges().catch(() => {}), 1000); // checks the due time; see pollChanges
  // with the theme "system" the comparison pages follow the computer's own change of theme
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', rethemeFrames);
  // after F5 WebView2 can leave a sandboxed srcdoc frame without a layout; toggling display forces one
  for (const id of ['diff', 'side-mine', 'side-theirs', 'as-diff']) { const f = $(id); f.addEventListener('load', () => { f.style.display = 'none'; f.getBoundingClientRect(); f.style.display = ''; }); }
  $('theme').onchange = () => { applyTheme($('theme').value); saveGui('gui.theme', $('theme').value); };
  $('ssave').onclick = guard(async () => {
    await appCall('config_set', { global: true, key: 'user.name', value: $('aname').value });
    await appCall('config_set', { global: true, key: 'user.email', value: $('aemail').value });
    $('notice').textContent = state.T['settings.saved'];
  });
  $('bcreate').onclick = guard(() => {
    const name = $('bname').value.trim();
    if (!name) { $('notice').textContent = state.T['branches.name_empty']; return $('bname').focus(); }
    return act('branch_create', async (t) => {
      await t.call('branch_create', { name });
      t.say(state.T['branch.created']);
      if (!t.here()) return;
      $('bname').value = '';
      await showBranches();
    });
  });
  $('save').onclick = guard(async () => {
    // clinical profile: say before the save which `phi` files the check cannot read (FR-20)
    // a failed request is not "no warning": it says that the check could not be done
    const w = $('phi-warn'), r = await begin('phi').call('unchecked_phi').catch(() => null), files = r ? r.files : [];
    const more = files.length > 10 ? ` ${fill('commit.phimore', { n: files.length - 10 })}` : '';
    w.textContent = !r ? state.T['commit.phifail'] : files.length ? fill('commit.phiwarn', { files: files.slice(0, 10).join(', ') + more }) : '';
    w.hidden = !w.textContent;
    document.querySelector('label[for=reason]').textContent = state.T[r && r.clinical ? 'commit.reason_required' : 'commit.reason'];
    if (w.hidden) $('dlg').removeAttribute('aria-describedby'); else $('dlg').setAttribute('aria-describedby', 'phi-warn');
    $('dlg').showModal();
  });
  $('commit-form').onsubmit = guard((e) => {
    if (e.submitter && e.submitter.value !== 'ok') return;
    const message = $('msg').value, reason = $('reason').value, branch = $('bar-branch').textContent;
    // the text stays in the dialog until the save worked; a refused save (also another branch) keeps it
    const clear = () => { $('msg').value = ''; $('reason').value = ''; };
    return act('commit', async (t) => {
      let r;
      try { r = await t.call('commit', { message, reason, branch }); } catch (e) {
        if (/nothing to commit/.test(String(e))) { clear(); return t.say(state.T['commit.nothing']); } // a clean folder is not an error for a beginner
        if (t.here()) await refresh(); // a branch changed from outside shows now, so the next save goes to it
        throw e;
      }
      clear();
      if (t.here()) await refresh();
      t.say(withNotes(state.T['commit.saved'], t.here() ? { ...r, warnings: extraWarnings(r.warnings) } : r));
    });
  });
  // Versions search and undo commands (SPEC-004 FR-1 to FR-6), merge (FR-8), retention (FR-10).
  $('s-more').onclick = () => { const open = $('s-more-box').hidden; $('s-more-box').hidden = !open; $('s-more').setAttribute('aria-expanded', String(open)); };
  $('search-form').onsubmit = (e) => { e.preventDefault(); guard(runSearch)(); };
  $('v-amend-save').onclick = guard(amendLatest);
  $('st-push').onclick = guard(() => {
    const message = $('st-note').value.trim();
    return act('stash_push', async (t) => {
      try { await t.call('stash_push', { message }); } catch (e) {
        if (!/no local changes|no commits yet/.test(String(e))) throw e;
        return t.say(state.T['stash.nothing']);
      }
      t.say(state.T['stash.saved']);
      if (!t.here()) return;
      $('st-note').value = '';
      await refresh();
    });
  });
  $('merge-start').onclick = guard(() => {
    const branch = state.mergeBranch, message = $('merge-msg').value.trim();
    return act('merge', async (t) => {
      const r = await t.call('merge', { branch, message });
      if (r.conflicts.length) {
        if (t.here()) await showMerge(null);
        return t.say(withNotes(state.T['merge.conflicted'], r));
      }
      await leaveMerge(t, withNotes(`${state.T['merge.done']} ${outcomeText(r.outcome)}`, r));
    });
  });
  $('merge-back').onclick = guard(() => showView('branches'));
  $('merge-finish').onclick = guard(() => {
    const message = $('merge-msg').value.trim(), branch = $('bar-branch').textContent;
    return act('merge_finish', async (t) => {
      let r;
      try { r = await t.call('commit', { message, branch }); } catch (e) { if (t.here()) await refresh(); throw e; } // another branch by now: show it
      await leaveMerge(t, withNotes(state.T['merge.done'], r));
    });
  });
  $('merge-cancel').onclick = guard(() => askThen(state.T['merge.cancel_confirm'], () => act('merge_cancel', async (t) => {
    await t.call('merge_abort');
    await leaveMerge(t, state.T['merge.cancelled']);
  })));
  wireCtx();
  wireNm();
  wireCare();
  $('ret-days').onchange = () => { $('ret-custom-box').hidden = $('ret-days').value !== 'custom'; checkCustom(); };
  $('ret-custom').oninput = checkCustom;
  $('ret-save').onclick = guard(() => {
    if (!checkCustom()) return $('ret-custom').focus();
    const enabled = $('ret-on').checked, days = retDays();
    return act('retention', async (t) => {
      await t.call('retention_set', { enabled, days });
      t.say(state.T['retention.saved']);
      if (t.here()) { $('ret-status').textContent = state.T['retention.saved']; await loadAutosaveCard(); }
    });
  });
  $('ret-preview').onclick = guard(async () => {
    const op = begin('ret-preview');
    const ret = (await op.call('gc_dry_run')).retention;
    if (!op.live()) return;
    const ul = $('ret-list'); ul.replaceChildren();
    for (const x of ret.removed) {
      const li = document.createElement('li'); li.className = 'meta';
      stamp(li, `${x.message} · ${x.branch} · ${dateOf(x.time, 0)}${PH}`, x.time);
      ul.append(li);
    }
    $('ret-none').hidden = ret.removed.length > 0;
    $('ret-status').textContent = ret.note || (ret.removed.length ? state.T['retention.would'] : '');
  });
  $('recover-go').onclick = guard(putFolderBack);
  $('recover-aside').onclick = askSetAside;
  $('recover-aside-cancel').onclick = cancelSetAside;
  $('recover-aside-go').onclick = guard(setAside);
  $('as-on').onchange = guard(switchAutosave);
  $('as-settings').onclick = guard(() => showView('settings'));
  $('as-more').onclick = guard(() => loadAutosaves(true));
  $('as-menu').onclick = () => { if (pressed($('as-menu'))) return; const r = $('as-menu').getBoundingClientRect(); openMenu($('as-menu'), autosaveItems(state.as.sel), r.left, r.bottom, r.top); };
  $('as-cancel').onclick = () => { state.as.mode = null; $('as-panel').hidden = true; $('as-menu').focus(); };
  $('as-close').onclick = () => { closeAutosaveDetail(); paintAutosaves(); };
  $('as-go').onclick = guard(runAutosavePanel);
  $('as-to').oninput = () => { $('as-go').disabled = !$('as-to').value.trim(); };
  $('as-browse').onclick = guard(async () => { const p = await t.dialog.open({ directory: true }); if (p) { $('as-to').value = p; $('as-go').disabled = false; } });
  setInterval(() => { pollAutosave().catch(() => {}); pollUnfinished().catch(() => {}); }, 3000); // a failed poll is not an error to show
  await guard(loadSettings)();
  $('ucheck').onclick = guard(() => checkForUpdate(false));
  $('uinstall').onclick = guard(installUpdate);
  $('upd-banner-install').onclick = guard(installUpdate);
  $('upd-banner-try').onclick = guard(installUpdate);
  $('upd-banner-close').onclick = () => { $('upd-banner').hidden = true; };
  document.querySelectorAll('input[name=updmode]').forEach((r) => { r.onchange = () => saveGui('update.mode', r.value); });
  $('shell-toggle').onclick = guard(async () => {
    await appCall($('shell-toggle').dataset.installed === '1' ? 'shell_uninstall' : 'shell_install');
    $('notice').textContent = state.T['settings.shell.done'];
    await loadShell();
  });
  // One quiet check per app start, only when the user has not switched it off.
  startUpdates().catch(() => {});
  await showView('home');
  // Start arguments (--open / --history from the Explorer menu), then later starts while Alfred is open.
  await guard(handleOpen)(await t.core.invoke('start_request').catch((e) => ({ error: String(e) })));
  await t.event.listen('alfred-open', guard((e) => handleOpen(e.payload)));
  await t.event.listen('alfred-installing', () => { showClosing(state.T['update.closing_install']); });
  await t.event.listen('alfred-closing', () => { showClosing(state.T['close.waiting']); });
  $('tour-again-settings').onclick = $('tour-again-about').onclick = () => tour.start();
  // First start (nothing saved) and "Remind me later" begin at step 1; a closed tour resumes where it was.
  const saved = await cfgGet('gui.tour').catch(() => null);
  state.tourSaved = (saved || '').startsWith('step:') ? saved : null;
  if (!saved || saved === 'later') tour.start();
  else if (saved.startsWith('step:')) { if (state.repo || !TOUR_STEPS.find((x) => x.key === saved.slice(5))?.repo) tour.start(saved.slice(5)); }
});
