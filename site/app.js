/* Butler site: theme toggle, reviews, and the scripted Alfred window. No framework, no build step. */
(function () {
  'use strict';
  var root = document.documentElement;
  var motion = window.matchMedia('(prefers-reduced-motion: reduce)');
  var scheme = window.matchMedia('(prefers-color-scheme: dark)');
  var ISSUE = 'https://github.com/M-Kalanithi-14/butler/issues/new?template=feedback.yml';
  var FORM = 'https://docs.google.com/forms/d/e/1FAIpQLSdRWFoRvF4u3Csy8uVrl1GZpuF95JDZNZMysz8Any_ON_uItg/viewform';

  // Theme: System -> Light -> Dark -> Black -> System. System = no saved choice. The head script sets data-theme and data-mode before first paint.
  var toggles = [].slice.call(document.querySelectorAll('[data-theme-toggle]'));
  var NEXT = { system: 'light', light: 'dark', dark: 'black', black: 'system' };
  function stored() {
    try { var v = localStorage.getItem('theme'); return v === 'light' || v === 'dark' || v === 'black' ? v : 'system'; } catch (e) { return 'system'; }
  }
  var mode = stored();
  function paint() {
    root.setAttribute('data-mode', mode);
    root.setAttribute('data-theme', mode === 'system' ? (scheme.matches ? 'dark' : 'light') : mode);
    var name = 'Theme: ' + mode.charAt(0).toUpperCase() + mode.slice(1);
    toggles.forEach(function (b) { b.setAttribute('aria-label', name); b.title = name; });
  }
  paint();
  toggles.forEach(function (b) {
    b.addEventListener('click', function () {
      mode = NEXT[mode];
      try { if (mode === 'system') localStorage.removeItem('theme'); else localStorage.setItem('theme', mode); } catch (e) { /* private mode: the choice lasts for this page only */ }
      paint();
      b.classList.remove('squash'); void b.offsetWidth; b.classList.add('squash');
    });
    b.addEventListener('animationend', function () { b.classList.remove('squash'); });
  });
  // System follows the computer as it changes; another tab's choice is taken over.
  scheme.addEventListener('change', function () { if (mode === 'system') paint(); });
  window.addEventListener('storage', function (e) { if (e.key === 'theme' || e.key === null) { mode = stored(); paint(); } });

  // The file-type band: two rows, coupled. One position x drives both (row 1 = x, row 2 = -x, each wrapped at its own loop length), so they
  // roll at the same speed in opposite directions and a pull on either row moves the other the same distance the other way.
  // The mouse resting on it for 500 ms stops it, leaving starts it again, keyboard focus stops it. A press with less than 5 px of
  // movement is a click and opens the pages; a pull never does. Only transform moves, from one rAF loop that sleeps out of view.
  var band = document.querySelector('[data-band]');
  if (band) {
    var rest = 0, pulling = false, press = null, swallow = false, swallowT = 0;
    var calm = window.matchMedia('(prefers-reduced-motion: no-preference)');
    var masks = [].slice.call(band.querySelectorAll('.band-mask'));
    var widths = [], x = 0, BASE = -45, vel = BASE, run = false, last = 0, raf = 0, shown = false;
    var measure = function () { widths = masks.map(function (m) { return m.querySelector('.band-track').offsetWidth; }); };
    var paintBand = function () {
      masks.forEach(function (m, i) {
        var w = widths[i], v = i ? -x : x;
        if (w) m.style.setProperty('--x', (((v % w) + w) % w - w) + 'px');
      });
    };
    var paused = function () { return pulling || press || band.getAttribute('data-rest') === 'true' || band.matches(':focus-visible'); };
    var frame = function (t) {
      raf = 0;
      if (!run) return;
      var dt = Math.min((t - last) / 1000, 0.05);
      last = t;
      if (!pulling) {
        vel += (BASE - vel) * (1 - Math.exp(-dt * 3)); // a run-out after a pull settles to the calm speed
        if (!paused()) x += vel * dt;
        paintBand();
      }
      raf = requestAnimationFrame(frame);
    };
    var start = function () {
      if (run || !shown || document.hidden || !calm.matches) return;
      run = true; last = performance.now(); measure(); raf = requestAnimationFrame(frame);
    };
    var stop = function () { run = false; if (raf) cancelAnimationFrame(raf); raf = 0; };
    if (window.IntersectionObserver) new IntersectionObserver(function (en) { shown = en[0].isIntersecting; shown ? start() : stop(); }).observe(band);
    document.addEventListener('visibilitychange', function () { document.hidden ? stop() : start(); });
    calm.addEventListener('change', function () { calm.matches ? start() : stop(); });
    window.addEventListener('resize', measure);

    band.addEventListener('pointerenter', function (e) { if (e.pointerType === 'mouse' && !pulling) rest = setTimeout(function () { band.setAttribute('data-rest', 'true'); }, 500); });
    band.addEventListener('pointerleave', function () { clearTimeout(rest); band.removeAttribute('data-rest'); if (!pulling) press = null; }); // a press that leaves before it is a pull ends (a captured pull does not leave)
    band.addEventListener('pointerdown', function (e) {
      if (e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey || !calm.matches) return;
      swallow = false; clearTimeout(swallowT);
      var row = e.target.closest('.band-row');
      press = { id: e.pointerId, x0: e.clientX, lastX: e.clientX, lastT: e.timeStamp, v: 0, sign: row && row === masks[1].parentNode ? -1 : 1 };
    });
    band.addEventListener('pointermove', function (e) {
      if (!press || e.pointerId !== press.id) return;
      if (!(e.buttons & 1)) { if (pulling) release(e); else press = null; return; } // the main button is no longer held
      if (!pulling) {
        if (Math.abs(e.clientX - press.x0) < 5) return;
        pulling = true; swallow = true;
        band.setPointerCapture(e.pointerId);
        band.classList.add('band-pulling');
        clearTimeout(rest); band.removeAttribute('data-rest');
        press.lastX = press.x0; // the pulled row follows the pointer from where it was pressed
      }
      var d = (e.clientX - press.lastX) * press.sign, dt = Math.max(e.timeStamp - press.lastT, 1);
      x += d;
      press.v = 0.7 * press.v + 0.3 * (d / dt * 1000);
      press.lastX = e.clientX; press.lastT = e.timeStamp;
      paintBand();
    });
    var release = function (e) {
      if (!press || e.pointerId !== press.id || (e.type === 'lostpointercapture' && e.target !== band)) return; // touch captures to the tile first: that release bubbles here
      var p = press; press = null;
      if (!pulling) return;
      pulling = false;
      band.classList.remove('band-pulling');
      if (band.hasPointerCapture(p.id)) band.releasePointerCapture(p.id);
      vel = e.type === 'pointerup' && e.timeStamp - p.lastT < 80 ? Math.max(-1200, Math.min(1200, p.v)) : BASE;
      clearTimeout(swallowT); swallowT = setTimeout(function () { swallow = false; }, 500); // the click that follows a pull is dropped; a new press clears the flag too
    };
    ['pointerup', 'pointercancel', 'lostpointercapture'].forEach(function (n) { band.addEventListener(n, release); });
    band.addEventListener('click', function (e) { if (swallow) { e.preventDefault(); e.stopPropagation(); swallow = false; } }, true);
    band.addEventListener('dragstart', function (e) { e.preventDefault(); });
  }

  // Reviews: reviews.json is the only source. Text is set with textContent; links must be https.
  function el(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }
  function emptyCard() {
    var card = el('article', 'quote');
    card.appendChild(el('p', '', 'No reviews yet. Used Butler or Alfred on real work? Tell us what worked and what did not.'));
    var a = el('a', 'quote-link', 'Ask a question or share feedback');
    a.href = FORM; a.rel = 'noopener';
    card.appendChild(a);
    var g = el('a', 'quote-link', 'Or open a GitHub issue');
    g.href = ISSUE;
    card.appendChild(g);
    return card;
  }
  function reviewCard(r) {
    var card = el('figure', 'quote');
    var bq = el('blockquote');
    bq.appendChild(el('p', '', r.quote));
    card.appendChild(bq);
    var who = el('figcaption', 'who');
    if (typeof r.name === 'string' && r.name) who.appendChild(el('span', 'who-name', r.name));
    if (typeof r.role === 'string' && r.role) who.appendChild(el('span', 'who-role', r.role));
    if (typeof r.source_url === 'string' && /^https:\/\//.test(r.source_url)) {
      var s = el('a', 'quote-link', 'Source');
      s.href = r.source_url;
      s.rel = 'noopener noreferrer';
      s.target = '_blank';
      who.appendChild(s);
    }
    card.appendChild(who);
    return card;
  }
  // Two static skeleton cards hold the row while reviews.json loads.
  function skeleton() {
    var card = el('article', 'quote skel');
    card.setAttribute('aria-hidden', 'true');
    card.appendChild(el('span', 'skel-line'));
    card.appendChild(el('span', 'skel-line'));
    card.appendChild(el('span', 'skel-line s40'));
    return card;
  }
  // Skeletons fade out, then the real cards fade in. Reduced motion swaps at once.
  function swap(quotes, nodes) {
    var old = [].slice.call(quotes.children);
    var done = false;
    function fill() {
      if (done) return;
      done = true;
      quotes.textContent = '';
      nodes.forEach(function (n) { n.classList.add('enter'); quotes.appendChild(n); });
      quotes.removeAttribute('aria-busy');
    }
    if (motion.matches || !old.length) { fill(); return; }
    old.forEach(function (n) { n.classList.add('leave'); });
    old[0].addEventListener('transitionend', fill);
    setTimeout(fill, 300);
  }
  var quotes = document.getElementById('quotes');
  if (quotes) {
    quotes.setAttribute('aria-busy', 'true');
    quotes.appendChild(skeleton());
    quotes.appendChild(skeleton());
    fetch('reviews.json', { cache: 'no-cache' })
      .then(function (res) { return res.ok ? res.json() : []; })
      .catch(function () { return []; })
      .then(function (items) {
        var ok = Array.isArray(items) ? items.filter(function (r) { return r && typeof r.quote === 'string' && r.quote.trim() !== ''; }) : [];
        swap(quotes, ok.length ? ok.map(reviewCard) : [emptyCard()]);
      });
  }

  // Menu below 960px. Escape and a click or focus outside close it; Escape returns focus to the button.
  var menuBtn = document.querySelector('[data-menu-toggle]');
  var menu = document.getElementById('site-menu');
  if (menuBtn && menu) {
    var nav = menu.parentNode;
    var mobile = window.matchMedia('(max-width: 960px)');
    function isOpen() { return menu.classList.contains('open'); }
    function setMenu(open, back) {
      menu.classList.toggle('open', open);
      menuBtn.setAttribute('aria-expanded', String(open));
      if (open) { var first = menu.querySelector('a'); if (first) first.focus(); }
      else if (back) menuBtn.focus();
    }
    menuBtn.addEventListener('click', function () { setMenu(!isOpen()); });
    menu.addEventListener('click', function (e) { if (e.target.closest('a')) setMenu(false); });
    document.addEventListener('click', function (e) { if (isOpen() && !nav.contains(e.target)) setMenu(false); });
    document.addEventListener('focusin', function (e) { if (isOpen() && !nav.contains(e.target)) setMenu(false); });
    document.addEventListener('keydown', function (e) { if (e.key === 'Escape' && isOpen()) setMenu(false, true); });
    mobile.addEventListener('change', function () { if (!mobile.matches) setMenu(false); });
  }

  // The Alfred window. One script drives it: each scene is a pure function of elapsed time,
  // so a tab click can jump to any scene and the loop continues from there.
  var win = document.getElementById('win');
  if (win) demo(win);

  function demo(win) {
    function q(s) { return win.querySelector(s); }
    function qa(s) { return [].slice.call(win.querySelectorAll(s)); }
    function cls(node, c, on) { if (node) node.classList.toggle(c, !!on); }
    function text(node, s) { if (node && node.textContent !== s) node.textContent = s; }
    function hide(node, h) { if (node && node.hidden !== h) node.hidden = h; }
    function clamp(n, lo, hi) { return Math.max(lo, Math.min(hi, n)); }

    var panes = {};
    qa('[data-pane]').forEach(function (p) { panes[p.getAttribute('data-pane')] = p; });
    var tabs = qa('[data-tab]');
    var fills = tabs.map(function (b) { return b.querySelector('.prog i'); });
    var pill = q('.pill'), activeTab = -1;
    var files = qa('.file');
    var listView = q('[data-view="list"]');
    var diffView = q('[data-view="diff"]');
    var revealed = qa('.diff-doc .w').map(function (n, i) { return [n, 400 + i * 90]; })
      .concat(qa('.diff-csv .w').map(function (n, i) { return [n, 2000 + i * 160]; }));
    var dlg = q('[data-dlg]'), typed = q('[data-typed]'), save = q('[data-save]'), entry = q('[data-entry]');
    var bField = q('[data-bname]'), bNew = q('[data-new]'), bNewCur = q('[data-new-cur]'), bMainCur = q('[data-main-cur]');
    var bHead = q('[data-branch]'), create = q('[data-create]');
    var seg = { light: q('[data-seg="light"]'), dark: q('[data-seg="dark"]') };
    var MSG = 'Revise storage conditions';
    var BRANCH = 'field-trip';
    var themeWanted = null;

    function show(tab) { Object.keys(panes).forEach(function (k) { panes[k].hidden = k !== tab; }); }
    function opposite() { var effective = root.getAttribute('data-theme'); return effective === 'black' || effective === 'dark' ? 'light' : 'dark'; }

    var SCENES = [
      { tab: 'changes', dur: 3600, run: function (t) {
        show('changes');
        hide(listView, false); hide(diffView, true);
        files.forEach(function (f, i) { cls(f, 'on', t >= 200 + i * 300); });
      } },
      { tab: 'versions', dur: 3800, run: function (t) {
        show('versions');
        hide(dlg, t < 300 || t >= 2700);
        text(typed, MSG.slice(0, clamp(Math.floor((t - 500) / 55), 0, MSG.length)));
        cls(save, 'on', t >= 2200 && t < 2700);
        hide(entry, t < 2700);
      } },
      { tab: 'changes', dur: 4000, run: function (t) {
        show('changes');
        hide(listView, true); hide(diffView, false);
        revealed.forEach(function (p) { cls(p[0], 'on', t >= p[1]); });
      } },
      { tab: 'branches', dur: 3800, run: function (t) {
        show('branches');
        var typedName = t < 1700 ? BRANCH.slice(0, clamp(Math.floor((t - 300) / 70), 0, BRANCH.length)) : '';
        text(bField, typedName || 'branch name');
        cls(bField, 'muted-text', !typedName);
        cls(create, 'on', t >= 1500 && t < 1700);
        hide(bNew, t < 1700);
        var switched = t >= 2500;
        text(bNewCur, switched ? 'current' : 'new');
        hide(bMainCur, switched);
        text(bHead, switched ? BRANCH : 'main');
      } },
      { tab: 'settings', dur: 3600, run: function (t) {
        show('settings');
        var flip = t >= 1200 && t < 3000;
        // the window flips to the opposite theme for a while, then returns to the page theme
        themeWanted = flip ? opposite() : null;
        var effective = flip ? opposite() : root.getAttribute('data-theme');
        var dark = effective === 'dark' || effective === 'black';
        cls(seg.light, 'on', !dark);
        cls(seg.dark, 'on', dark);
      } }
    ];

    var idx = 0, t = 0, last = 0, dirty = true, hover = false, focus = false, inView = true;
    var reduced = motion.matches;
    if (reduced) { idx = 2; t = SCENES[2].dur; }

    function applyTheme(v) {
      if (v) { if (win.getAttribute('data-theme') !== v) win.setAttribute('data-theme', v); }
      else if (win.hasAttribute('data-theme')) win.removeAttribute('data-theme');
    }
    // The marker sits behind the active tab; it moves only when the tab changes.
    function placePill() {
      if (!pill || activeTab < 0) return;
      var b = tabs[activeTab];
      pill.style.width = b.offsetWidth + 'px';
      pill.style.height = b.offsetHeight + 'px';
      pill.style.transform = 'translate(' + b.offsetLeft + 'px,' + b.offsetTop + 'px)';
    }
    function render() {
      var s = SCENES[idx];
      themeWanted = null;
      s.run(t);
      applyTheme(themeWanted);
      var ai = -1;
      tabs.forEach(function (b, i) {
        var active = b.getAttribute('data-tab') === s.tab;
        if (active) { ai = i; b.setAttribute('aria-current', 'true'); } else b.removeAttribute('aria-current');
        fills[i].style.transform = 'scaleX(' + (active && !reduced ? clamp(t / s.dur, 0, 1) : 0).toFixed(3) + ')';
      });
      if (ai !== activeTab) { activeTab = ai; placePill(); }
    }
    window.addEventListener('resize', placePill);
    if (document.fonts) document.fonts.ready.then(placePill);
    function paused() { return hover || focus || !inView || document.hidden; }
    function tick(now) {
      var dt = last ? now - last : 0;
      last = now;
      if (!paused()) {
        t += dt;
        if (t >= SCENES[idx].dur) { idx = (idx + 1) % SCENES.length; t = 0; }
        dirty = true;
      }
      if (dirty) { render(); dirty = false; }
      requestAnimationFrame(tick);
    }
    function jump(i) {
      idx = i;
      t = reduced ? SCENES[i].dur : 0;
      if (reduced) render(); else dirty = true;
    }

    tabs.forEach(function (b) {
      b.addEventListener('click', function () {
        var tab = b.getAttribute('data-tab');
        var i = SCENES[idx].tab === tab ? idx : SCENES.map(function (s) { return s.tab; }).indexOf(tab);
        jump(i);
      });
    });
    win.addEventListener('pointerenter', function () { hover = true; });
    win.addEventListener('pointerleave', function () { hover = false; });
    win.addEventListener('focusin', function () { focus = true; });
    win.addEventListener('focusout', function (e) { focus = win.contains(e.relatedTarget); });
    if ('IntersectionObserver' in window) {
      new IntersectionObserver(function (entries) { inView = entries[0].isIntersecting; }, { threshold: 0.2 }).observe(win);
    }

    if (reduced) render(); else requestAnimationFrame(tick);
  }
})();

// Enhance the native disclosures as a single dock. All releases stays inline.
document.querySelectorAll('[data-warn-dock]').forEach(function (cards) {
  var ids = Array.from(cards.children, function (c) { return c.dataset.warnId; });
  var key = 'butler-warnings', saved = {};
  try { saved = JSON.parse(localStorage.getItem(key)) || {}; } catch (e) { /* storage unavailable */ }
  var seen = new Set(Array.isArray(saved.seen) ? saved.seen : []);
  var edges = ['top', 'right', 'bottom', 'left'];
  var home = edges.includes(saved.edge) ? saved.edge : edges.includes(saved.side) ? saved.side : 'left';
  var edge = home;
  var pos = Number.isFinite(saved.pos) ? clamp(saved.pos, 1) : 0.4;
  var download = cards.closest('section#download'), header = document.querySelector('body > header');
  var immediate = !download || location.hash === '#download';
  if (download && !window.IntersectionObserver) return; // retain the inline disclosures
  var narrow = matchMedia('(max-width: 960px)');
  var mouse = matchMedia('(hover: hover) and (pointer: fine)');
  var reduced = matchMedia('(prefers-reduced-motion: reduce)');
  var stage = document.createElement('div'), dock = document.createElement('div');
  stage.className = 'warn-stage';
  dock.className = 'warn-dock';
  dock.inert = true;
  dock.setAttribute('role', 'region');
  dock.setAttribute('aria-label', 'Warnings');
  dock.innerHTML = '<div class="warn-bar"><button type="button" class="warn-count" aria-controls="warnings" aria-describedby="warn-help"></button>' +
    '<h2 class="warn-title"></h2><button type="button" class="warn-min" aria-label="Minimise warnings">−</button></div>' +
    '<span id="warn-help" hidden>Use arrow keys to move along the edge or the inward arrow to switch to the opposite edge.</span>';
  var bar = dock.querySelector('.warn-bar'), count = dock.querySelector('.warn-count');
  var title = dock.querySelector('.warn-title'), min = dock.querySelector('.warn-min');
  var label = ids.length + (ids.length === 1 ? ' warning' : ' warnings');
  count.setAttribute('aria-label', label);
  // The mark is thick at the tip and thin at the dot, so that one sees which end looks at the mouse.
  count.innerHTML = '<svg class="warn-i" viewBox="0 0 24 24" aria-hidden="true" focusable="false">' +
    '<path d="M12 2.4 1.1 21.3h21.8z"/><g stroke="none" fill="currentColor"><path d="M12 10.5c-1.05 0-1.75.75-1.6 1.75l.6 3.2c.1.55.5.85 1 .85s.9-.3 1-.85l.6-3.2c.15-1-.55-1.75-1.6-1.75z"/><circle cx="12" cy="18.35" r="1.1"/></g></svg><span></span>';
  var icon = count.querySelector('svg'), mark = icon.querySelector('g'), text = count.querySelector('span');
  text.textContent = label;
  cards.id = 'warnings';
  cards.before(stage);
  stage.append(dock);
  dock.append(cards);

  function clamp(n, max) { return Math.max(0, Math.min(n, max)); }
  function save() {
    try { localStorage.setItem(key, JSON.stringify({ edge: home, pos: pos, seen: Array.from(seen) })); } catch (e) { /* page only */ }
  }

  // The triangle's centroid is (12, 15), not the centre of the viewBox. Only the
  // mark turns. Cache the screen coordinates between moves of the dock itself.
  var pointer, centre, angle = 0, frame = 0, slide;
  function look() {
    frame = 0;
    var target = 0;
    if (pointer) {
      if (!centre || slide) {
        var r = icon.getBoundingClientRect();
        centre = { x: r.left + r.width / 2, y: r.top + r.height * 15 / 24 };
      }
      target = Math.atan2(pointer.x - centre.x, centre.y - pointer.y) * 180 / Math.PI;
    }
    var delta = (target - angle + 540) % 360 - 180;
    angle = Math.abs(delta) < 0.1 ? target : (angle + delta * 0.15 + 540) % 360 - 180;
    mark.setAttribute('transform', 'rotate(' + angle + ' 12 15)');
    if (angle !== target || (slide && pointer)) aim();
  }
  function aim() {
    if (!frame && active && !document.hidden && (pointer || angle)) frame = requestAnimationFrame(look);
  }
  function resetMark() {
    cancelAnimationFrame(frame);
    frame = angle = 0;
    pointer = null;
    mark.removeAttribute('transform');
  }
  window.addEventListener('pointermove', function (e) {
    if (!mouse.matches || reduced.matches || e.pointerType !== 'mouse') return;
    pointer = { x: e.clientX, y: e.clientY };
    aim();
  }, { passive: true });
  window.addEventListener('pointerdown', function (e) { if (e.pointerType === 'touch') resetMark(); }, { passive: true });
  document.documentElement.addEventListener('pointerleave', function () { pointer = null; aim(); });
  mouse.addEventListener('change', resetMark);
  reduced.addEventListener('change', function () {
    resetMark(); stopSlide(); clearFrozen();
    if (reduced.matches && !drag) { applyState(dest); place(true); }
  });

  var active = false, state = 'peek', dest = 'peek', drag, moved, top, width, height, anchor = pos;
  var size = 58, visible = 38;
  function vertical() { return edge === 'left' || edge === 'right'; }
  function travel() { return Math.max(1, (vertical() ? height : width) - size); }
  function move(x, y) {
    dock.style.transform = 'translate(' + x + 'px,' + y + 'px)';
    centre = null;
    aim();
  }
  // Find the nearest gap along the edge without changing the saved position.
  function clearControls(wanted) {
    var spans = [], side = vertical();
    // Reserve the transparent part of the phone button too, not just the yellow strip.
    var hit = visible < 24 ? (side ? 24 : 48) : Math.max(visible, 24);
    document.querySelectorAll('a[href],input,textarea,button,select,summary').forEach(function (c) {
      if (stage.contains(c)) return;
      Array.from(c.getClientRects()).forEach(function (r) {
        if (!r.width || !r.height || r.right <= 0 || r.left >= width || r.bottom <= top || r.top >= top + height) return;
        var distance = { left: r.left, right: width - r.right, top: r.top - top, bottom: top + height - r.bottom };
        if (distance[edge] < hit) spans.push(side ? [r.top - top, r.bottom - top] : [r.left, r.right]);
      });
    });
    var start = 0, best, gap = Infinity;
    function consider(end) {
      if (end < start) return;
      var candidate = Math.max(start, Math.min(end, wanted));
      if (Math.abs(candidate - wanted) < gap) { best = candidate; gap = Math.abs(candidate - wanted); }
    }
    spans.sort(function (a, b) { return a[0] - b[0]; }).forEach(function (span) {
      consider(span[0] - size - 3);
      start = Math.max(start, span[1] + 3);
    });
    consider(travel());
    return best;
  }
  function place(force) {
    if (drag || slide || (!active && !force)) return;
    top = Math.max(0, header.getBoundingClientRect().bottom);
    stage.style.top = top + 'px';
    width = stage.clientWidth;
    height = stage.clientHeight;
    visible = parseFloat(getComputedStyle(stage).getPropertyValue('--peek-visible')) || 38;
    var w = dock.offsetWidth, h = dock.offsetHeight, inset = 0;
    if (state === 'peek') {
      edge = home;
      var free = narrow.matches ? clearControls(pos * travel()) : pos * travel();
      // A fully occupied edge can borrow another one; this is never saved.
      if (free == null) {
        for (var i = 0; i < edges.length && free == null; i++) {
          edge = edges[i];
          free = clearControls(pos * travel());
        }
      }
      anchor = free == null ? pos : free / travel();
      dock.dataset.edge = edge;
      inset = size - visible;
    }
    var along = anchor * travel();
    var x = vertical() ? (edge === 'left' ? -inset : width - w + inset) : clamp(along + (size - w) / 2, width - w);
    var y = vertical() ? clamp(along + (size - h) / 2, height - h) : (edge === 'top' ? -inset : height - h + inset);
    move(x, y);
  }
  var EASE = 'cubic-bezier(.33,0,.2,1)', anims = [], trans = 0;
  function effOp(el) { return el.getClientRects().length ? parseFloat(getComputedStyle(el).opacity) || 0 : 0; }
  function snapshot() {
    var sr = stage.getBoundingClientRect(), r = dock.getBoundingClientRect(), ir = icon.getBoundingClientRect(), br = bar.getBoundingClientRect();
    return { x: r.left - sr.left, y: r.top - sr.top, w: r.width, h: r.height, stageW: sr.width, stageH: sr.height,
      iconX: ir.left - sr.left, iconY: ir.top - sr.top, iconW: ir.width, iconH: ir.height, barH: br.height,
      textOp: effOp(text), warnsOp: effOp(cards), minOp: effOp(min),
      warnsTf: getComputedStyle(cards).transform, warnsOrg: getComputedStyle(cards).transformOrigin, sliding: !!slide };
  }
  function snapRect(s) { return { x: s.x, y: s.y, w: s.w, h: s.h }; }
  function dockRect() {
    var sr = stage.getBoundingClientRect(), r = dock.getBoundingClientRect();
    return { x: r.left - sr.left, y: r.top - sr.top, w: r.width, h: r.height };
  }
  function sameRect(a, b) { return Math.abs(a.x - b.x) < 0.6 && Math.abs(a.y - b.y) < 0.6 && Math.abs(a.w - b.w) < 0.6 && Math.abs(a.h - b.h) < 0.6; }
  function clearFrozen() {
    dock.style.width = ''; dock.style.height = '';
    bar.style.height = '';
    text.style.opacity = '';
    cards.style.opacity = ''; cards.style.transform = ''; cards.style.transformOrigin = '';
    min.style.opacity = '';
    icon.style.transform = ''; icon.style.transformOrigin = '';
  }
  function cancelAnims() {
    trans++;
    anims.forEach(function (a) { try { a.cancel(); } catch (e) { /* already finished */ } });
    anims = []; slide = null; centre = null;
  }
  function stopSlide() { cancelAnims(); }
  function applyState(next) {
    state = next;
    dock.dataset.state = state;
    dock.dataset.edge = edge;
    count.setAttribute('aria-expanded', String(state === 'open'));
    var parent = state === 'open' ? title : count;
    if (icon.parentNode !== parent || text.parentNode !== parent || icon.nextSibling !== text) parent.append(icon, text);
  }
  function measureRect(forState) {
    var prev = state;
    applyState(forState);
    place();
    var r = dockRect();
    applyState(prev);
    return r;
  }
  function peekCentre() { return edge === 'left' ? [39, 29] : edge === 'right' ? [19, 29] : edge === 'top' ? [29, 39] : [29, 19]; }
  function offscreenRect(r) {
    var o = { x: r.x, y: r.y, w: r.w, h: r.h };
    if (edge === 'left') o.x = r.x - r.w; else if (edge === 'right') o.x = r.x + r.w;
    else if (edge === 'top') o.y = r.y - r.h; else o.y = r.y + r.h;
    return o;
  }
  // How the insides follow the dock from the snapshot to a state. startState is the state whose
  // layout the mark sits in while the movement runs; layoutState is that layout at its end (the
  // same, except that 'peek' is only applied when a shrinking movement is already there).
  function morph(snap, startState, layoutState, finalState, hold) {
    var barTo = hold ? snap.barH : (finalState === 'peek' ? 58 : 48);
    var localIcon = [snap.iconX - snap.x + snap.iconW / 2, snap.iconY - snap.y + snap.iconH / 2];
    var visEnd = hold ? localIcon : finalState === 'peek' ? peekCentre() : [27, 24];
    var layStart = [startState === 'peek' ? 29 : 27, snap.barH / 2];
    var layEnd = [layoutState === 'peek' ? 29 : 27, barTo / 2];
    return {
      barFrom: snap.barH, barTo: barTo,
      textFrom: snap.textOp, textTo: hold ? snap.textOp : (finalState === 'peek' ? 0 : 1),
      warnsFrom: snap.warnsOp, warnsTo: hold ? snap.warnsOp : (finalState === 'open' ? 1 : 0), warnsTf: snap.warnsTf,
      minFrom: snap.minOp, minTo: hold ? snap.minOp : (finalState === 'open' ? 1 : 0),
      iconFrom: 'translate(' + (localIcon[0] - layStart[0]) + 'px,' + (localIcon[1] - layStart[1]) + 'px) scale(' + (snap.iconW / (startState === 'peek' ? 34 : 26)) + ')',
      iconTo: 'translate(' + (visEnd[0] - layEnd[0]) + 'px,' + (visEnd[1] - layEnd[1]) + 'px) scale(' + ((finalState === 'peek' ? 34 : 26) / (layoutState === 'peek' ? 34 : 26)) + ')'
    };
  }
  function play(fromRect, toRect, duration, m, done) {
    var token = ++trans;
    anims = [];
    function add(el, keyframes) {
      var a = el.animate(keyframes, { duration: duration, easing: EASE, fill: 'both' });
      anims.push(a);
      return a;
    }
    icon.style.transformOrigin = '50% 50%';
    if (m.warnsTo > 0 || m.warnsFrom > 0) {
      cards.style.transformOrigin = edge === 'left' ? 'left center' : edge === 'right' ? 'right center' : edge === 'top' ? 'center top' : 'center bottom';
    }
    var main = add(dock, [
      { transform: 'translate(' + fromRect.x + 'px,' + fromRect.y + 'px)', width: fromRect.w + 'px', height: fromRect.h + 'px', visibility: 'visible' },
      { transform: 'translate(' + toRect.x + 'px,' + toRect.y + 'px)', width: toRect.w + 'px', height: toRect.h + 'px', visibility: 'visible' }
    ]);
    slide = main;
    if (m.textFrom > 0 || m.textTo > 0) add(text, [{ opacity: m.textFrom }, { opacity: m.textTo }]);
    if (m.warnsFrom > 0 || m.warnsTo > 0) {
      var wFrom = m.warnsFrom > 0 && m.warnsTf && m.warnsTf !== 'none' ? m.warnsTf : (m.warnsTo > 0 ? 'scale(.94)' : 'scale(1)');
      var wTo = m.warnsTo > 0 ? 'scale(1)' : 'translate(' + (edge === 'left' ? '-10px' : edge === 'right' ? '10px' : '0px') + ',' + (edge === 'top' ? '-10px' : edge === 'bottom' ? '10px' : '0px') + ') scale(.94)';
      add(cards, [{ opacity: m.warnsFrom, transform: wFrom }, { opacity: m.warnsTo, transform: wTo }]);
    }
    if (m.minFrom > 0 || m.minTo > 0) add(min, [{ opacity: m.minFrom }, { opacity: m.minTo }]);
    if (Math.abs(m.barTo - m.barFrom) > 0.01) add(bar, [{ height: m.barFrom + 'px' }, { height: m.barTo + 'px' }]);
    if (m.iconFrom !== 'translate(0px,0px) scale(1)' || m.iconTo !== 'translate(0px,0px) scale(1)') {
      add(icon, [{ transform: m.iconFrom }, { transform: m.iconTo }]);
    }
    main.onfinish = function () {
      if (token !== trans) return;
      var end = snapshot();
      cancelAnims();
      clearFrozen();
      if (done) done(end);
      centre = null;
      aim();
    };
    aim();
  }
  function dragFreeze(snap) {
    dock.style.width = snap.w + 'px'; dock.style.height = snap.h + 'px';
    bar.style.height = snap.barH + 'px';
    text.style.opacity = snap.textOp;
    cards.style.opacity = snap.warnsOp;
    if (snap.warnsTf && snap.warnsTf !== 'none') cards.style.transform = snap.warnsTf;
    cards.style.transformOrigin = snap.warnsOrg;
    min.style.opacity = snap.minOp;
    move(snap.x, snap.y);
    icon.style.transformOrigin = '50% 50%';
    icon.style.transform = 'none';
    var sr = stage.getBoundingClientRect(), ir = icon.getBoundingClientRect();
    var scale = ir.width ? snap.iconW / ir.width : 1;
    icon.style.transform = 'translate(' + ((snap.iconX + snap.iconW / 2) - (ir.left + ir.width / 2 - sr.left)) + 'px,' +
      ((snap.iconY + snap.iconH / 2) - (ir.top + ir.height / 2 - sr.top)) + 'px) scale(' + scale + ')';
  }
  function settle(next, entering) {
    cancelAnims();
    clearFrozen();
    dest = next;
    if (entering) anchor = pos;
    applyState(next);
    place(true);
  }
  function render(next, entering) {
    dest = next;
    if (next !== 'peek') pendingBack = false;
    if (reduced.matches || !dock.animate) { settle(next, entering); return; }
    if (entering && immediate) { immediate = false; settle(next, entering); return; }
    var snap = snapshot(), was = state;
    cancelAnims();
    clearFrozen();
    if (next === 'peek' && was === 'open' && !entering) {
      var miniRect = measureRect('mini');
      play(snapRect(snap), miniRect, 220, morph(snap, 'open', 'open', 'mini'), function (end) {
        applyState('mini');
        place();
        focusBackCount();
        var peekRect = measureRect('peek');
        play(snapRect(end), peekRect, 480, morph(end, 'mini', 'mini', 'peek'), function () { applyState('peek'); place(); focusBackCount(); });
      });
      return;
    }
    if (next === 'peek') {
      var peekRect = measureRect('peek');
      if (was === 'peek' && !snap.sliding && !entering && sameRect(snapRect(snap), peekRect)) { applyState('peek'); place(); return; }
      var morphSnap = entering && !snap.sliding ? snapshot() : snap;
      var fromPeek = entering && !snap.sliding ? offscreenRect(peekRect) : snapRect(snap);
      play(fromPeek, peekRect, entering ? 420 : 480, morph(morphSnap, was, was, 'peek'), function () { applyState('peek'); place(); focusBackCount(); });
      return;
    }
    if (next === 'mini' && was === 'open') {
      var miniRect2 = measureRect('mini');
      play(snapRect(snap), miniRect2, entering ? 420 : 260, morph(snap, 'open', 'open', 'mini'), function () { applyState('mini'); place(); });
      return;
    }
    applyState(next);
    if (entering) anchor = pos;
    place();
    var toRect = dockRect();
    var morphSnap2 = entering && !snap.sliding ? snapshot() : snap;
    var fromRect = entering && !snap.sliding ? offscreenRect(toRect) : snapRect(snap);
    play(fromRect, toRect, entering ? 420 : 260, morph(morphSnap2, next, next, next), function () { place(); });
  }
  function slideOut() {
    var snap = snapshot(), was = state;
    cancelAnims();
    clearFrozen();
    dest = 'peek';
    play(snapRect(snap), offscreenRect(snapRect(snap)), 420, morph(snap, was, was, was, true), function () { applyState('peek'); place(true); });
  }

  var preview, timeout, hovering = false, returningFocus = false, pendingBack = false, held = false;
  function focusBackCount() {
    if (!pendingBack || state === 'open') return;
    pendingBack = false;
    returningFocus = true;
    count.focus({ preventScroll: true });
    returningFocus = false;
  }
  function clearTimers() {
    clearTimeout(preview); clearTimeout(timeout);
    preview = timeout = 0;
  }
  function retract() {
    if (state === 'mini' && dest !== 'peek' && !drag && !hovering && !held && !preview && !timeout) render('peek');
  }
  function leave() {
    if (state !== 'mini') return;
    clearTimeout(timeout);
    timeout = setTimeout(function () { timeout = 0; retract(); }, 400);
  }
  function reveal() {
    if (active && !drag && (state === 'peek' || (state === 'mini' && dest === 'peek') || (state === 'open' && dest === 'mini'))) render('mini');
  }
  dock.addEventListener('pointerenter', function (e) {
    if (e.pointerType === 'mouse' && mouse.matches) { hovering = true; reveal(); }
  });
  dock.addEventListener('pointerleave', function () { hovering = false; leave(); });
  count.addEventListener('focus', function () { if (!returningFocus) { held = true; reveal(); } });
  count.addEventListener('blur', function () { held = false; leave(); });
  count.addEventListener('click', function (e) {
    if (!active || (moved && e.detail)) return;
    clearTimers();
    render('open');
    min.focus({ preventScroll: true });
  });
  function minimise(back) {
    clearTimers();
    pendingBack = !!back;
    render('peek');
    focusBackCount();
  }
  min.addEventListener('click', function () { minimise(true); });
  document.addEventListener('click', function (e) { if (state === 'open' && !dock.contains(e.target)) minimise(false); });
  document.addEventListener('keydown', function (e) {
    if (state === 'open' && e.key === 'Escape') { e.preventDefault(); minimise(true); }
  });

  bar.addEventListener('keydown', function (e) {
    var i = ['ArrowUp', 'ArrowRight', 'ArrowDown', 'ArrowLeft'].indexOf(e.key);
    if (i < 0 || drag || e.altKey || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    if (edges[i] === edge) return;
    if (edges[(i + 2) % 4] === edge) edge = edges[i];
    else pos = clamp(anchor + (i === 0 || i === 3 ? -24 : 24) / travel(), 1);
    home = edge;
    anchor = pos;
    dock.dataset.edge = edge;
    stopSlide(); clearFrozen(); applyState(dest); place(); save();
  });
  // Capture on the button itself when closed, so a tap is still a native click.
  bar.addEventListener('pointerdown', function (e) {
    if (drag || e.button !== 0 || !e.isPrimary || min.contains(e.target)) return;
    e.preventDefault();
    (state === 'open' ? bar : count).setPointerCapture(e.pointerId);
    moved = false;
    var dragSnap = snapshot();
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, rect: dock.getBoundingClientRect(), snap: dragSnap };
    cancelAnims();
    clearFrozen();
    dragFreeze(dragSnap);
  });
  bar.addEventListener('pointermove', function (e) {
    if (!drag || drag.id !== e.pointerId) return;
    var dx = e.clientX - drag.x, dy = e.clientY - drag.y;
    if (!moved && Math.hypot(dx, dy) < 5) return;
    moved = true;
    move(clamp(drag.rect.left + dx, width - drag.rect.width), clamp(drag.rect.top - top + dy, height - drag.rect.height));
  });
  function finish(e) {
    if (!drag || drag.id !== e.pointerId || (e.type === 'lostpointercapture' && e.target !== bar && e.target !== count)) return;
    var cur = snapshot(), wasDest = dest, wasState = state;
    drag = null;
    if (moved && e.type === 'pointerup') {
      var distances = [e.clientY - top, width - e.clientX, top + height - e.clientY, e.clientX];
      edge = edges[distances.indexOf(Math.min.apply(null, distances))];
      pos = clamp(((vertical() ? e.clientY - top : e.clientX) - size / 2) / travel(), 1);
      home = edge;
      anchor = pos;
      dock.dataset.edge = edge;
      save();
    }
    var glideDest = wasDest === 'open' ? 'open' : !moved ? wasDest : hovering ? 'mini' : 'peek';
    if (glideDest === 'open') pendingBack = false;
    if (reduced.matches || !dock.animate) {
      cancelAnims();
      clearFrozen();
      dest = glideDest;
      applyState(glideDest);
      place();
      focusBackCount();
      if (glideDest === 'mini') leave();
      return;
    }
    dest = glideDest;
    cancelAnims();
    clearFrozen();
    var kept, toRect, done;
    if (glideDest === 'peek') {
      kept = wasState;
      toRect = measureRect('peek');
      done = function () { applyState('peek'); place(); focusBackCount(); };
    } else if (glideDest === 'mini' && wasState === 'open') {
      kept = 'open';
      toRect = measureRect('mini');
      done = function () { applyState('mini'); place(); focusBackCount(); if (!hovering) leave(); };
    } else {
      kept = glideDest;
      applyState(glideDest);
      place();
      toRect = dockRect();
      done = function () { place(); focusBackCount(); if (glideDest === 'mini' && !hovering) leave(); };
    }
    if (sameRect(snapRect(cur), toRect) && wasState === glideDest) {
      applyState(glideDest);
      place();
      focusBackCount();
      if (glideDest === 'mini' && !hovering) leave();
      return;
    }
    play(snapRect(cur), toRect, 420, morph(cur, kept, kept, glideDest), done);
  }
  ['pointerup', 'pointercancel', 'lostpointercapture'].forEach(function (name) { bar.addEventListener(name, finish); });

  var inView = !download;
  function sync() {
    if (document.hidden) { cancelAnimationFrame(frame); frame = 0; return; }
    if (inView === active) { aim(); return; }
    active = inView;
    dock.inert = !active;
    if (!active) {
      drag = null;
      hovering = false;
      pendingBack = false;
      clearTimers();
      cancelAnimationFrame(frame); frame = 0;
      if (reduced.matches || !dock.animate) { settle('peek', false); return; }
      slideOut();
      return;
    }
    var fresh = ids.some(function (id) { return !seen.has(id); });
    render(fresh ? 'mini' : 'peek', true);
    if (fresh) {
      ids.forEach(function (id) { seen.add(id); });
      preview = setTimeout(function () { preview = 0; retract(); }, 4000);
    }
    if (fresh || saved.side) save();
  }
  document.addEventListener('visibilitychange', sync);
  if (download) {
    new IntersectionObserver(function (entries) {
      inView = entries[entries.length - 1].isIntersecting;
      sync();
    }).observe(download);
  }
  sync();
  window.addEventListener('resize', place);
  window.addEventListener('scroll', function () { if (active && narrow.matches && state === 'peek') place(); }, { passive: true });
  new ResizeObserver(place).observe(dock);
});

// copy buttons for SHA-256 sums
(function () {
  document.querySelectorAll('.copy[data-copy]').forEach(function (b) {
    b.addEventListener('click', function () {
      var t = document.getElementById(b.dataset.copy).textContent;
      var done = function () { b.textContent = 'Copied'; setTimeout(function () { b.textContent = 'Copy'; }, 1600); };
      if (navigator.clipboard) navigator.clipboard.writeText(t).then(done, function () {}); else { var r = document.createRange(); r.selectNodeContents(document.getElementById(b.dataset.copy)); getSelection().removeAllRanges(); getSelection().addRange(r); }
    });
  });
})();


// guide pages: copy buttons need JavaScript, so they start hidden; Escape or a click outside closes the version list and the update box
(function () {
  document.querySelectorAll('.copy[hidden]').forEach(function (b) { b.hidden = false; });
  var boxes = [].slice.call(document.querySelectorAll('.docs-top details'));
  document.addEventListener('keydown', function (e) {
    if (e.key !== 'Escape') return;
    boxes.forEach(function (d) { if (d.open) { d.open = false; d.querySelector('summary').focus(); } });
  });
  document.addEventListener('click', function (e) {
    boxes.forEach(function (d) { if (d.open && !d.contains(e.target)) d.open = false; });
  });
})();

// The version chooser keeps the #section you are reading when the other version has the same heading. Without JavaScript the plain link is used.
(function () {
  var links = document.querySelectorAll('.chooser li a');
  if (!window.fetch || !location.hash) return;
  var id = decodeURIComponent(location.hash.slice(1));
  links.forEach(function (a) {
    a.addEventListener('click', function (e) {
      if (e.ctrlKey || e.metaKey || e.shiftKey || e.button) return;
      e.preventDefault();
      var go = function (hash) { location.href = a.href + hash; };
      fetch(a.href).then(function (r) { return r.ok ? r.text() : ''; }).catch(function () { return ''; })
        .then(function (text) { go(text.indexOf('id="' + id + '"') >= 0 ? '#' + encodeURIComponent(id) : ''); });
    });
  });
})();
