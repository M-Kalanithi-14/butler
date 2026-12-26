/* Butler site: theme toggle, reviews, and the scripted Alfred window. No framework, no build step. */
(function () {
  'use strict';
  var root = document.documentElement;
  var motion = window.matchMedia('(prefers-reduced-motion: reduce)');
  var scheme = window.matchMedia('(prefers-color-scheme: dark)');
  var ISSUE = 'https://github.com/M-Kalanithi-14/butler/issues/new?template=feedback.yml';
  var FORM = 'https://docs.google.com/forms/d/e/1FAIpQLSdRWFoRvF4u3Csy8uVrl1GZpuF95JDZNZMysz8Any_ON_uItg/viewform';

  // Theme: System -> Light -> Dark -> System. System = no saved choice. The head script sets data-theme and data-mode before first paint.
  var toggles = [].slice.call(document.querySelectorAll('[data-theme-toggle]'));
  var NEXT = { system: 'light', light: 'dark', dark: 'system' };
  function stored() {
    try { var v = localStorage.getItem('theme'); return v === 'light' || v === 'dark' ? v : 'system'; } catch (e) { return 'system'; }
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
    var paint = function () {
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
        paint();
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
      paint();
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
    function opposite() { return root.getAttribute('data-theme') === 'dark' ? 'light' : 'dark'; }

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
        cls(seg.light, 'on', effective !== 'dark');
        cls(seg.dark, 'on', effective === 'dark');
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

// Enhance the native disclosures as a single dock. Only the heading is a drag surface:
// the cards themselves still scroll, select text and open links normally.
document.querySelectorAll('.warns').forEach(function (cards) {
  var ids = Array.from(cards.children, function (c) { return c.dataset.warnId; });
  var key = 'butler-warnings', saved = {};
  try { saved = JSON.parse(localStorage.getItem(key)) || {}; } catch (e) { /* storage unavailable */ }
  var seen = new Set(Array.isArray(saved.seen) ? saved.seen : []);
  var firstNew = ids.findIndex(function (id) { return !seen.has(id); });
  var mini = saved.mini === true && firstNew < 0;
  ids.forEach(function (id) { seen.add(id); });
  var sides = ['top', 'right', 'bottom', 'left'];
  var side = sides.includes(saved.side) ? saved.side : 'right';
  var narrow = matchMedia('(width < 640px)');
  var header = document.querySelector('body > header');
  var dock = document.createElement('div');
  dock.className = 'warn-dock';
  dock.setAttribute('role', 'region');
  dock.setAttribute('aria-label', 'Warnings');
  dock.innerHTML = '<div class="warn-bar"><button type="button" class="warn-count" aria-controls="warnings"></button>' +
    '<select aria-label="Move warnings to" title="Move warnings to"><option value="top">Top</option><option value="right">Right</option>' +
    '<option value="bottom">Bottom</option><option value="left">Left</option></select>' +
    '<button type="button" class="warn-min" aria-label="Minimise warnings"><span aria-hidden="true">−</span> Minimise</button></div>';
  var count = dock.querySelector('.warn-count'), select = dock.querySelector('select'), min = dock.querySelector('.warn-min');
  count.append(cards.querySelector('.warn-i').cloneNode(true), ids.length + (ids.length === 1 ? ' warning' : ' warnings'));
  cards.id = 'warnings';
  cards.before(dock);
  dock.append(cards);

  function save() {
    try { localStorage.setItem(key, JSON.stringify({ side: side, mini: mini, seen: Array.from(seen) })); } catch (e) { /* page only */ }
  }
  function move(x, y) {
    dock.style.transform = 'translate(' + Math.round(x) + 'px,' + Math.round(y) + 'px)';
  }
  // If a page control crosses the tab, tuck the tab just inside it on the same side.
  // Both edges can be busy at once, e.g. between two releases' download buttons.
  function clearControls(x, y, atTop) {
    var w = dock.offsetWidth, h = dock.offsetHeight;
    var spans = [];
    document.querySelectorAll('input,textarea,button,.btn,select,summary').forEach(function (c) {
      if (dock.contains(c)) return;
      var r = c.getBoundingClientRect();
      if (r.right > x && r.left < x + w && r.bottom > top && r.top < innerHeight) spans.push(r);
    });
    spans.sort(function (a, b) { return atTop ? a.top - b.top : b.bottom - a.bottom; });
    spans.forEach(function (r) {
      if (r.bottom > y && r.top < y + h) y = atTop ? Math.ceil(r.bottom) + 4 : Math.floor(r.top) - h - 4;
    });
    return Math.max(top, Math.min(bottom, y));
  }
  var drag, moved, top, right, bottom;
  function place(snap) {
    dock.classList.toggle('warn-snap', snap === true);
    var edge = narrow.matches && (side === 'left' || side === 'right') ? 'bottom' : side;
    select.value = edge;
    select.options[1].hidden = select.options[1].disabled = narrow.matches;
    select.options[3].hidden = select.options[3].disabled = narrow.matches;
    top = header.offsetHeight;
    dock.style.setProperty('--warn-top', top + 'px');
    right = document.documentElement.clientWidth - dock.offsetWidth;
    bottom = window.innerHeight - dock.offsetHeight;
    var x = edge === 'left' ? 0 : edge === 'right' ? right : right / 2;
    var y = edge === 'top' ? top : edge === 'bottom' ? bottom : (top + bottom) / 2;
    if (mini && narrow.matches) y = clearControls(x, y, edge === 'top');
    move(x, y);
  }
  function render() {
    dock.classList.toggle('warn-mini', mini);
    count.setAttribute('aria-expanded', String(!mini));
    count.title = mini ? 'Open warnings or drag to move' : 'Minimise warnings or drag to move';
    place();
    save();
  }
  function toggle(e) {
    if (e.detail && moved && e.currentTarget === count) return;
    mini = !mini;
    render();
    (mini ? count : min).focus({ preventScroll: true });
  }
  min.addEventListener('click', toggle);
  count.addEventListener('click', toggle);
  select.addEventListener('change', function () { side = select.value; place(true); save(); });
  count.addEventListener('pointerdown', function (e) {
    if (drag || e.button !== 0 || !e.isPrimary) return;
    // Suppress native link dragging at the press point when the dock moves away.
    e.preventDefault();
    count.focus({ preventScroll: true });
    count.setPointerCapture(e.pointerId);
    moved = false;
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, rect: dock.getBoundingClientRect() };
    dock.classList.remove('warn-snap');
    move(drag.rect.left, drag.rect.top);
  });
  count.addEventListener('pointermove', function (e) {
    if (!drag || drag.id !== e.pointerId) return;
    var dx = e.clientX - drag.x, dy = e.clientY - drag.y;
    if (!moved && Math.hypot(dx, dy) < 5) return;
    moved = true;
    move(Math.max(0, Math.min(right, drag.rect.left + dx)), Math.max(top, Math.min(bottom, drag.rect.top + dy)));
  });
  function finish(e) {
    if (!drag || drag.id !== e.pointerId) return;
    drag = null;
    if (moved && e.type === 'pointerup') {
      var distances = [e.clientY - top, narrow.matches ? Infinity : innerWidth - e.clientX,
        innerHeight - e.clientY, narrow.matches ? Infinity : e.clientX];
      side = sides[distances.indexOf(Math.min.apply(null, distances))];
      save();
    }
    place(true);
  }
  ['pointerup', 'pointercancel', 'lostpointercapture'].forEach(function (name) { count.addEventListener(name, finish); });
  window.addEventListener('resize', place);
  window.addEventListener('scroll', function () { if (!drag && mini && narrow.matches) place(); });
  new ResizeObserver(function () { if (!drag) place(); }).observe(dock);
  render();
  if (firstNew > 0) cards.scrollTop = cards.children[firstNew].offsetTop - cards.children[0].offsetTop;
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
