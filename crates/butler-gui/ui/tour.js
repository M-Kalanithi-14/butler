'use strict';
// Guided tour (SPEC-004 FR-13): a ring around one control, the rest dimmed, and a popover that says what it does.
// Generic on purpose: the host (app.js) gives the steps and the hooks, and keeps the saved state.
//   host.steps   [{key, view, sel, fallback, repo: bool (needs an open folder), when(): bool, prep(): Promise}]  texts are tour.<key>.title / .text
//   (a step with a fallback target points there when `sel` has nothing to show, and says tour.<key>.empty)
//   host.t(key), host.show(view), host.save(value, resumeOnOpen), host.progress(value) (optional: the step now shown; quiet, in order with save), host.view() -> current view, host.hasRepo()
// Steps that need a folder are counted even before one is open; the last folder-free step then offers "Go to Folders".
function createTour(host) {
  const el = (tag, cls, parent) => { const e = document.createElement(tag); if (cls) e.className = cls; if (parent) parent.append(e); return e; };
  const skipped = new Set();
  let ui = null, cur = null, dir = 1, before = null, startView = 'home', busy = false;
  let gen = 0, tsel = '', empty = false; // gen: one number per tour run, so a late render of a closed tour does nothing

  // All steps that apply count towards M, also one that turns out to have nothing to show (it is passed over, not removed).
  const eligible = () => host.steps.filter((s) => (s.repo && !host.hasRepo()) || !s.when || s.when());
  // A control that is hidden by itself (not by the screen it is on) can never be shown: the tour knows that before it gets there.
  // Steps that prepare their screen first (prep) are judged when they are reached.
  const hiddenByItself = (s) => {
    if (s.prep) return false;
    const e = document.querySelector(s.sel) || (s.fallback && document.querySelector(s.fallback));
    if (!e) return false; // not drawn yet: judged when reached
    for (let n = e; n && n !== document.body; n = n.parentElement) {
      if ((n.hidden || getComputedStyle(n).display === 'none') && !n.matches('.view, #app, main')) return true;
    }
    return false;
  };
  const reach = () => eligible().filter((s) => !skipped.has(s.key) && !hiddenByItself(s)); // the ones that can be shown
  // The step after `step` when it cannot be shown yet because no folder is open.
  const waiting = (step) => { const l = reach(), n = l[l.indexOf(step) + 1]; return n && n.repo && !host.hasRepo() ? n : null; };
  // Hidden or missing targets are skipped; offsetParent is null for display:none and for a hidden ancestor.
  const shown = (e) => !!e && e.getClientRects().length > 0 && e.getBoundingClientRect().width > 0;

  // Where to resume when the tour is closed: at the current step, or later when none is shown yet.
  const resume = () => (cur ? `step:${cur.key}` : 'later');

  // The box in the middle of the window, nothing dimmed with a hole: used when a step cannot point at its target.
  function centre() {
    if (!ui) return;
    ui.dim.style.clipPath = 'none';
    Object.assign(ui.ring.style, { left: '0px', top: '0px', width: '0px', height: '0px' });
    const pw = ui.pop.offsetWidth, ph = ui.pop.offsetHeight;
    Object.assign(ui.pop.style, { left: `${Math.max(8, Math.round((innerWidth - pw) / 2))}px`, top: `${Math.max(8, Math.round((innerHeight - ph) / 2))}px` });
  }

  function build() {
    ui = { dim: el('div', 'tour-dim', document.body), ring: el('div', 'tour-ring', document.body) };
    const p = el('div', 'tour-pop', document.body);
    p.setAttribute('role', 'dialog');
    p.setAttribute('aria-modal', 'true');
    p.setAttribute('aria-labelledby', 'tour-title');
    p.setAttribute('aria-describedby', 'tour-text');
    p.tabIndex = -1;
    const top = el('div', 'tour-top', p);
    const live = el('p', 'tour-count', top); // announced on every step
    live.id = 'tour-count';
    live.setAttribute('aria-live', 'polite');
    live.setAttribute('role', 'status');
    const x = el('button', 'tour-x', top);
    x.type = 'button'; x.id = 'tour-close';
    x.innerHTML = '<svg class="icon" viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>';
    const body = el('div', 'tour-body', p);
    body.setAttribute('aria-live', 'polite');
    const title = el('h2', 'tour-title', body); title.id = 'tour-title';
    const text = el('p', 'tour-text', body); text.id = 'tour-text';
    const note = el('p', 'tour-text', body); note.id = 'tour-note';
    const acts = el('div', 'tour-actions', p);
    const left = el('div', 'group', acts), right = el('div', 'group', acts);
    const btn = (id, cls, parent) => { const b = el('button', cls, parent); b.type = 'button'; b.id = id; return b; };
    Object.assign(ui, { pop: p, live, x, title, text, note, skip: btn('tour-skip', 'tour-link', left), later: btn('tour-later', 'tour-link', left), back: btn('tour-back', '', right), next: btn('tour-next', 'primary', right) });
    x.onclick = () => end(resume());
    ui.skip.onclick = () => end('done');
    ui.later.onclick = () => end('later');
    ui.back.onclick = () => go(-1);
    ui.next.onclick = () => { const w = waiting(cur); return w ? end(`step:${w.key}`, 'home', true) : reach().at(-1) === cur ? end('done') : go(1); };
    document.addEventListener('keydown', onKey, true);
    window.addEventListener('resize', place);
    window.addEventListener('scroll', place, true);
  }

  // Keyboard: Tab stays in the popover, Esc closes (and resumes here), Left and Right are Back and Next.
  function onKey(e) {
    if (!ui) return;
    if (e.key === 'Escape') { e.preventDefault(); e.stopImmediatePropagation(); end(resume()); return; }
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      if (e.target.closest && e.target.closest('input,select,textarea')) return;
      e.preventDefault();
      (e.key === 'ArrowLeft' ? ui.back : ui.next).click();
      return;
    }
    if (e.key !== 'Tab') return;
    const f = [...ui.pop.querySelectorAll('button:not(:disabled)')].filter((b) => !b.hidden);
    const i = f.indexOf(document.activeElement);
    e.preventDefault();
    f[(i + (e.shiftKey ? -1 : 1) + f.length) % f.length]?.focus();
  }

  function place() {
    if (!ui || !cur) return;
    const t = document.querySelector(tsel);
    if (!shown(t)) return sync();
    const r = t.getBoundingClientRect(), pad = 6, vw = innerWidth, vh = innerHeight;
    if (r.bottom <= 0 || r.top >= vh || r.right <= 0 || r.left >= vw) return centre(); // the target cannot be brought into view
    const x1 = Math.max(0, Math.floor(r.left - pad)), y1 = Math.max(0, Math.floor(r.top - pad)), x2 = Math.min(vw, Math.ceil(r.right + pad)), y2 = Math.min(vh, Math.ceil(r.bottom + pad));
    const set = (e, l, tp, w, h) => Object.assign(e.style, { left: `${l}px`, top: `${tp}px`, width: `${Math.max(0, w)}px`, height: `${Math.max(0, h)}px` });
    // one dim layer with a hole (even-odd), so no seams show between panes
    ui.dim.style.clipPath = `polygon(evenodd, 0 0, ${vw}px 0, ${vw}px ${vh}px, 0 ${vh}px, 0 0, ${x1}px ${y1}px, ${x1}px ${y2}px, ${x2}px ${y2}px, ${x2}px ${y1}px, ${x1}px ${y1}px)`;
    set(ui.ring, x1, y1, x2 - x1, y2 - y1);
    const pw = ui.pop.offsetWidth, ph = ui.pop.offsetHeight, g = 12;
    const spots = [
      [x1, y2 + g, vh - y2 - g >= ph], // below
      [x1, y1 - g - ph, y1 - g >= ph], // above
      [x2 + g, y1, vw - x2 - g >= pw], // right
      [x1 - g - pw, y1, x1 - g >= pw], // left
    ];
    const hit = spots.find((s) => s[2]);
    let [l, tp] = hit || [vw - pw - 16, vh - ph - 16];
    l = Math.min(Math.max(8, l), Math.max(8, vw - pw - 8));
    tp = Math.min(Math.max(8, tp), Math.max(8, vh - ph - 8));
    Object.assign(ui.pop.style, { left: `${l}px`, top: `${tp}px` });
  }

  // Texts for the current step; run again when the language changes.
  function paint() {
    const step = cur;
    const list = eligible(), n = list.indexOf(step) + 1;
    ui.live.textContent = host.t('tour.step').replace('{n}', n).replace('{m}', list.length);
    ui.title.textContent = host.t(`tour.${step.key}.title`);
    ui.text.textContent = host.t(`tour.${step.key}.${empty ? 'empty' : 'text'}`);
    ui.back.textContent = host.t('tour.back');
    ui.back.disabled = reach()[0] === step;
    ui.note.textContent = waiting(step) ? host.t('tour.pause') : '';
    ui.note.hidden = !ui.note.textContent;
    ui.next.textContent = host.t(waiting(step) ? 'tour.folders' : reach().at(-1) === step ? 'tour.finish' : 'tour.next');
    ui.skip.textContent = host.t('tour.skip');
    ui.later.textContent = host.t('tour.later');
    ui.x.title = host.t('tour.close');
    ui.x.setAttribute('aria-label', host.t('tour.close'));
    ui.pop.setAttribute('aria-label', host.t('tour.label'));
  }

  async function render(step) {
    const g = gen;
    cur = step;
    const live = () => ui && gen === g && cur === step; // false once the tour closed or moved on
    // A view that fails to load never stops the repaint: the step is then shown for whatever is on screen.
    try { await host.show(step.view || host.view()); } catch { /* shown below as far as possible */ }
    if (!live()) return;
    // a failed preparation (for example no earlier version to compare) still leaves the control on screen
    if (step.prep) { await step.prep().catch(() => {}); if (!live()) return; }
    let t = document.querySelector(step.sel);
    tsel = step.sel; empty = false;
    if (!shown(t) && step.fallback) { t = document.querySelector(step.fallback); tsel = step.fallback; empty = true; }
    if (!shown(t)) { skipped.add(step.key); return next(); }
    try { t.scrollIntoView({ block: 'nearest', inline: 'nearest' }); } catch { /* place() centres the box if needed */ }
    paint();
    place();
    if (host.progress) host.progress(`step:${step.key}`); // the window may be closed without Close: a restart goes on here
    ui.next.focus();
    place();
  }

  // Whatever goes wrong while a step is drawn, the box shows that step's text inside the window, and Close works.
  async function safeRender(step) {
    try { await render(step); } catch {
      if (!ui || cur !== step) return;
      try { paint(); } catch { /* texts stay as they are */ }
      centre();
    }
  }

  // The target went away (a view changed under the tour): show the current step again.
  async function sync() {
    if (!ui || !cur || busy) return;
    busy = true;
    try { await safeRender(cur); } finally { busy = false; }
  }

  // Next step in the direction of travel; at the end going forward the tour is finished.
  async function next() {
    if (!ui) return;
    const list = reach(), i = list.indexOf(cur);
    const at = (x) => host.steps.indexOf(x), c = at(cur);
    // a step just dropped from the list: take the neighbour on the side we are moving to
    const s = i >= 0 ? list[i + dir] : dir > 0 ? list.find((x) => at(x) > c) : list.filter((x) => at(x) < c).at(-1);
    if (s) return safeRender(s);
    if (dir > 0 || !list.length) return end('done');
    return safeRender(list[0]);
  }

  async function go(d) {
    if (busy) return;
    busy = true; dir = d;
    try { await next(); } finally { busy = false; }
  }

  async function end(state, view, resume) {
    if (!ui) return;
    gen++;
    document.removeEventListener('keydown', onKey, true);
    window.removeEventListener('resize', place);
    window.removeEventListener('scroll', place, true);
    [ui.dim, ui.ring, ui.pop].forEach((e) => e.remove());
    ui = null; cur = null;
    Promise.resolve(host.show(view || startView)).catch(() => {}); // the screen is back at once; the saving below may take longer
    await host.save(state, resume);
    if (before && document.contains(before)) before.focus();
  }

  // key: resume at that step (or the first one after it that still applies); none: from the start.
  async function start(key) {
    if (ui) return;
    skipped.clear();
    gen++;
    before = document.activeElement;
    startView = host.view();
    build();
    dir = 1;
    const all = host.steps, from = key ? all.findIndex((s) => s.key === key) : 0;
    let first = reach().find((s) => all.indexOf(s) >= Math.max(0, from)) || reach()[0];
    // saved at a folder step but no folder is open: wait at the last folder-free step
    if (first && first.repo && !host.hasRepo()) first = reach().filter((s) => !s.repo).at(-1);
    if (!first) return end('done');
    busy = true;
    try { await safeRender(first); } finally { busy = false; }
  }

  return { start, sync, active: () => !!ui, repaint: () => { if (ui && cur) { paint(); place(); } } };
}
