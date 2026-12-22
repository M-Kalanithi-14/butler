/* Butler site: theme toggle, reviews, and the scripted Alfred window. No framework, no build step. */
(function () {
  'use strict';
  var root = document.documentElement;
  var motion = window.matchMedia('(prefers-reduced-motion: reduce)');
  var scheme = window.matchMedia('(prefers-color-scheme: dark)');
  var ISSUE = 'https://github.com/M-Kalanithi-14/butler/issues/new?template=feedback.yml';
  var FORM = 'https://docs.google.com/forms/d/e/1FAIpQLSdRWFoRvF4u3Csy8uVrl1GZpuF95JDZNZMysz8Any_ON_uItg/viewform';

  // Theme. The inline script in <head> sets data-theme before first paint; this keeps the buttons in step.
  var toggles = [].slice.call(document.querySelectorAll('[data-theme-toggle]'));
  function paint(theme) {
    root.setAttribute('data-theme', theme);
    toggles.forEach(function (b) { b.setAttribute('aria-pressed', String(theme === 'dark')); });
  }
  function stored() {
    try { var v = localStorage.getItem('theme'); return v === 'light' || v === 'dark' ? v : null; } catch (e) { return null; }
  }
  paint(root.getAttribute('data-theme') === 'dark' ? 'dark' : 'light');
  toggles.forEach(function (b) {
    b.addEventListener('click', function () {
      var next = root.getAttribute('data-theme') === 'dark' ? 'light' : 'dark';
      try { localStorage.setItem('theme', next); } catch (e) { /* private mode: the choice lasts for this page only */ }
      paint(next);
      b.classList.remove('squash'); void b.offsetWidth; b.classList.add('squash');
    });
    b.addEventListener('animationend', function () { b.classList.remove('squash'); });
  });
  // Without a saved choice, follow the system setting as it changes.
  scheme.addEventListener('change', function (e) { if (!stored()) paint(e.matches ? 'dark' : 'light'); });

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
    var a = el('a', 'quote-link', 'Send feedback, anonymously if you like');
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
