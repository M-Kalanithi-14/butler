/* Butler guide: page menu, "On this page", tabs, copy buttons, image dialog and search. No framework, no request to another host. */
(function () {
  'use strict';
  var doc = document, body = doc.body;
  var live = doc.getElementById('glive');
  function say(t) { if (live) { live.textContent = ''; setTimeout(function () { live.textContent = t; }, 30); } }
  function all(s, r) { return [].slice.call((r || doc).querySelectorAll(s)); }
  function el(tag, cls, text) { var n = doc.createElement(tag); if (cls) n.className = cls; if (text != null) n.textContent = text; return n; }
  function store(k, v) { try { if (v === undefined) return localStorage.getItem(k); localStorage.setItem(k, v); } catch (e) { return null; } }

  // Page menu: on a phone the page list is a drawer. Esc closes it and focus goes back to the button.
  (function () {
    var nav = doc.getElementById('guide-nav'), btns = all('[data-guide-menu]');
    if (!nav || !btns.length) return;
    var opener = btns[0], scrim = el('div', 'gscrim'), mq = matchMedia('(max-width:759.98px)');
    nav.parentNode.insertBefore(scrim, nav);
    function set(open, back) {
      nav.classList.toggle('open', open); scrim.classList.toggle('open', open);
      body.classList.toggle('menu-open', open);
      opener.setAttribute('aria-expanded', String(open));
      if (open) { (nav.querySelector('[aria-current]') || nav.querySelector('a')).focus(); }
      else if (back) opener.focus();
    }
    btns.forEach(function (b) { b.addEventListener('click', function () { set(!nav.classList.contains('open'), true); }); });
    scrim.addEventListener('click', function () { set(false, true); });
    nav.addEventListener('click', function (e) { if (e.target.closest('a')) set(false); });
    doc.addEventListener('keydown', function (e) {
      if (!nav.classList.contains('open')) return;
      if (e.key === 'Escape') { e.preventDefault(); set(false, true); return; }
      if (e.key !== 'Tab') return;
      var f = all('a,button,summary', nav).filter(function (n) { return n.checkVisibility ? n.checkVisibility() : n.offsetParent; });
      var first = f[0], last = f[f.length - 1];
      if (e.shiftKey && doc.activeElement === first) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && doc.activeElement === last) { e.preventDefault(); first.focus(); }
    });
    mq.addEventListener('change', function () { if (!mq.matches && nav.classList.contains('open')) set(false); });
  })();

  // On this page: the link of the section being read is marked.
  (function () {
    var links = all('.gtoc a'), inline = all('.gtoc-inline a');
    if (!links.length) return;
    var box = doc.querySelector('.gtoc'), track = doc.querySelector('.gtoc-track');
    if (!box || !track) return;
    var list = box.querySelector('ul'), clip = track.querySelector('rect');
    if (!list || !clip) return;
    var paths = all('path', track), article = doc.querySelector('.doc');
    var header = doc.querySelector('.gbar');
    var heads = links.map(function (a) { return doc.getElementById(decodeURIComponent(a.hash.slice(1))); });
    var current, height, stops, pending = false, dirty = true;
    var target = -1;

    function drawTrack() {
      var bounds = list.getBoundingClientRect(), top = box.scrollTop;
      var origin = bounds.top - box.getBoundingClientRect().top + top;
      var d = '', previousX, previousBottom, active;
      links.forEach(function (a) {
        var rect = a.getBoundingClientRect();
        var x = a.parentElement.classList.contains('l3') ? 16 : 4;
        var start = rect.top - bounds.top;
        if (!d) d = 'M' + x + ' ' + start;
        else if (x !== previousX) {
          // Vertical tangents at both ends keep the bend smooth in either direction.
          var mid = (previousBottom + start) / 2;
          d += ' V' + (mid - 6) + ' C' + previousX + ' ' + mid + ' ' + x + ' ' + mid + ' ' + x + ' ' + (mid + 6);
        }
        previousX = x;
        previousBottom = rect.bottom - bounds.top;
        if (a === current) active = { y: start, height: rect.height };
      });
      d += ' V' + previousBottom;
      track.style.top = origin + 'px';
      track.setAttribute('height', bounds.height);
      paths.forEach(function (path) { path.setAttribute('d', d); });
      if (!active) return;
      var first = !clip.hasAttribute('y');
      if (first) clip.style.transition = 'none';
      clip.setAttribute('y', active.y);
      clip.setAttribute('height', active.height);
      if (first) {
        clip.getBoundingClientRect(); // Flush the initial position before enabling the glide.
        clip.style.removeProperty('transition');
      }
      var rowTop = origin + active.y, bottom = rowTop + active.height;
      if (rowTop < top) box.scrollTop = rowTop;
      else if (bottom > top + height) box.scrollTop = bottom - height;
    }

    function measure(y) {
      var line = (header ? header.offsetHeight : 0) + innerHeight / 3;
      var previous = -Infinity;
      stops = heads.map(function (h) {
        if (!h || !h.getClientRects().length) return Infinity;
        // Give short introductions a full wheel step before the first subheading.
        previous = Math.max(h.getBoundingClientRect().top + y - line, previous + 150);
        return previous;
      });
      height = box.clientHeight;
    }
    function update() {
      pending = false;
      var y = scrollY;
      if (dirty) measure(y);
      var n = target;
      if (n < 0) {
        n = 0;
        stops.forEach(function (stop, i) { if (stop <= y) n = i; });
      }
      var next = (height ? links : inline)[n];
      if (!dirty && next === current) return;
      dirty = false;
      if (current !== next) {
        if (current) current.removeAttribute('aria-current');
        if (next) next.setAttribute('aria-current', 'location');
        current = next;
      }
      if (height && next) drawTrack();
    }
    function schedule() {
      if (!pending) { pending = true; requestAnimationFrame(update); }
    }
    function refresh() { dirty = true; schedule(); }
    function followHash() {
      target = links.findIndex(function (a) { return a.hash === location.hash; });
      refresh();
    }
    // Native fragment scrolling is not user input, even when it spans many frames.
    function releaseHash() {
      if (target < 0) return;
      target = -1;
      schedule();
    }
    window.addEventListener('pointerdown', releaseHash, { passive: true });
    window.addEventListener('wheel', releaseHash, { passive: true });
    window.addEventListener('touchmove', releaseHash, { passive: true });
    window.addEventListener('keydown', function (e) {
      if (['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'PageUp', 'PageDown', ' ', 'Home', 'End'].indexOf(e.key) >= 0) releaseHash();
    });
    window.addEventListener('scroll', schedule, { passive: true });
    window.addEventListener('resize', refresh);
    window.addEventListener('hashchange', followHash);
    window.addEventListener('load', refresh);
    if (doc.fonts) doc.fonts.ready.then(refresh);
    if (window.ResizeObserver && article) new ResizeObserver(refresh).observe(article);
    followHash();
  })();

  // Tabs: the choice is remembered for every page. Without this script all parts show under their labels.
  // A link to a section inside a hidden tab opens that tab (for that group only; the remembered choice stays).
  (function () {
    var groups = all('[data-tabs]');
    function show(t) {
      var g = t.closest('[data-tabs]');
      all('[role=tab]', g).forEach(function (o) {
        var on = o === t;
        o.setAttribute('aria-selected', String(on)); o.tabIndex = on ? 0 : -1;
        doc.getElementById(o.getAttribute('aria-controls')).classList.toggle('sel', on);
      });
    }
    function pick(g, label, focus) {
      var hit = all('[role=tab]', g).filter(function (t) { return t.dataset.label === label; })[0];
      if (!hit) return false;
      show(hit);
      if (focus) hit.focus();
      return true;
    }
    // Open the tab that holds element `el`, if it is hidden. Returns true when something was changed.
    function reveal(el) {
      var panel = el && el.closest('.tabpanel');
      if (!panel || panel.classList.contains('sel')) return false;
      show(doc.getElementById(panel.id + '-tab'));
      return true;
    }
    function target() {
      if (!location.hash.length) return null;
      try { return doc.getElementById(decodeURIComponent(location.hash.slice(1))); } catch (e) { return null; }
    }
    function follow() { var el = target(); if (el && el.closest('.tabpanel')) { reveal(el); el.scrollIntoView(); } }
    groups.forEach(function (g) {
      var tabs = all('[role=tab]', g);
      var saved = store('guide-tab');
      if (saved) pick(g, saved);
      tabs.forEach(function (t, i) {
        t.addEventListener('click', function () {
          store('guide-tab', t.dataset.label);
          groups.forEach(function (o) { pick(o, t.dataset.label); });
        });
        t.addEventListener('keydown', function (e) {
          var n = e.key === 'ArrowRight' ? i + 1 : e.key === 'ArrowLeft' ? i - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? tabs.length - 1 : -1;
          if (n < 0) return;
          e.preventDefault();
          n = (n + tabs.length) % tabs.length;
          store('guide-tab', tabs[n].dataset.label);
          groups.forEach(function (o) { pick(o, tabs[n].dataset.label, o === g); });
        });
      });
    });
    if (groups.length) {
      follow();
      window.addEventListener('hashchange', follow);
      // a link to the section that is already the address does not fire hashchange
      doc.addEventListener('click', function (e) {
        var a = e.target.closest && e.target.closest('a[href*="#"]');
        if (!a || a.pathname !== location.pathname || a.host !== location.host || !a.hash) return;
        var el = doc.getElementById(decodeURIComponent(a.hash.slice(1)));
        if (el && reveal(el)) setTimeout(function () { el.scrollIntoView(); }, 0);
      });
    }
  })();

  // Copy buttons on command blocks. The confirmation is also spoken.
  all('.ccopy').forEach(function (b) {
    var t = b.querySelector('span');
    b.addEventListener('click', function () {
      var pre = b.closest('.cmd').querySelector('pre'), text = pre.hasAttribute('data-exact') ? pre.textContent : pre.textContent.replace(/\n$/, '');
      function done() { t.textContent = 'Copied'; say('Copied to the clipboard'); setTimeout(function () { t.textContent = 'Copy'; }, 1800); }
      function fallback() {
        var ta = el('textarea'); ta.value = text; ta.setAttribute('readonly', ''); ta.style.cssText = 'position:fixed;left:-999px';
        body.appendChild(ta); ta.select();
        try { if (doc.execCommand('copy')) done(); else say('Could not copy. Select the text and copy it by hand.'); } catch (e) { say('Could not copy. Select the text and copy it by hand.'); }
        body.removeChild(ta); b.focus();
      }
      if (navigator.clipboard) navigator.clipboard.writeText(text).then(done, fallback); else fallback();
    });
  });

  // Pictures open larger in a dialog.
  (function () {
    var links = all('.shot-link'), d, img, cap, from;
    if (!links.length || !window.HTMLDialogElement) return;
    function build() {
      d = el('dialog', 'glight'); d.setAttribute('aria-label', 'Picture, enlarged');
      var x = el('button', 'gl-x', 'Close'); x.type = 'button';
      img = el('img'); cap = el('p');
      d.appendChild(x); d.appendChild(img); d.appendChild(cap); body.appendChild(d);
      x.addEventListener('click', function () { d.close(); });
      d.addEventListener('click', function (e) { if (e.target === d) d.close(); });
      d.addEventListener('close', function () { if (from) from.focus(); });
    }
    // The link of this figure that the page theme shows now (a figure may hold a light and a dark link).
    function shown(a) {
      var l = a.parentNode.querySelectorAll('.shot-link'), k;
      for (k = 0; k < l.length; k++) if (getComputedStyle(l[k]).display !== 'none') return l[k];
      return a;
    }
    function fill(a) {
      var i = a.querySelector('img'), c = a.parentNode.querySelector('figcaption'), t = c, k;
      for (k = 0; c && k < c.children.length; k++) if (getComputedStyle(c.children[k]).display !== 'none') t = c.children[k];
      from = a; img.src = a.href; img.alt = i.alt || (t ? t.textContent : ''); cap.textContent = t ? t.textContent : '';
    }
    // Theme change while the picture is open: show the picture of the new theme, with a short fade.
    var last = null;
    doc.addEventListener('focusin', function (e) { last = e.target.closest('.shot-link'); });
    doc.addEventListener('pointerdown', function () { last = null; });
    function follow() {
      if (!d || !d.open) {
        var f = last && shown(last); // the keyboard stays on the picture that shows
        if (f && f !== last && (doc.activeElement === last || doc.activeElement === doc.body)) f.focus({ preventScroll: true });
        return;
      }
      var n = shown(from);
      if (n === from) return;
      fill(n);
      if (img.animate && !matchMedia('(prefers-reduced-motion: reduce)').matches) img.animate([{ opacity: 0 }, { opacity: 1 }], 200);
    }
    new MutationObserver(follow).observe(doc.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
    matchMedia('(prefers-color-scheme: dark)').addEventListener('change', follow);
    links.forEach(function (a) {
      a.addEventListener('click', function (e) {
        if (e.ctrlKey || e.metaKey || e.shiftKey || e.button) return;
        e.preventDefault();
        if (!d) build();
        fill(a);
        d.showModal();
      });
    });
  })();

  // Search. The index of this guide version is loaded when the dialog first opens.
  (function () {
    var dlg = doc.getElementById('gsearch'), openers = all('[data-search-open]');
    if (!dlg) return;
    if (!dlg.showModal) { openers.forEach(function (b) { b.hidden = true; }); return; }
    var input = doc.getElementById('gs-q'), list = doc.getElementById('gs-list'), msg = doc.getElementById('gs-msg');
    var entries = null, loading = null, hits = [], act = -1, from = null;
    function load() {
      if (entries) return Promise.resolve();
      if (!loading) {
        loading = fetch(dlg.dataset.index).then(function (r) { if (!r.ok) throw new Error('index'); return r.json(); })
          .then(function (d) { entries = d.entries; })
          .catch(function () { loading = null; throw new Error('index'); });
      }
      return loading;
    }
    function openSearch() {
      if (dlg.open) return;
      from = doc.activeElement; dlg.showModal(); input.focus(); input.select();
      load().then(run, failed);
    }
    function esc(s) { return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'); }
    function marked(parent, text, re) {
      text.split(re).forEach(function (part, i) { if (!part) return; if (i % 2) parent.appendChild(el('mark', '', part)); else parent.appendChild(doc.createTextNode(part)); });
    }
    // A snippet starts at the beginning of the sentence before the match when it is near, else at a word; it never cuts a word.
    function snippet(text, words) {
      var low = text.toLowerCase(), at = -1;
      words.forEach(function (w) { var i = low.indexOf(w); if (i >= 0 && (at < 0 || i < at)) at = i; });
      var s = 0;
      if (at > 60) {
        var before = text.slice(Math.max(0, at - 90), at), dot = Math.max(before.lastIndexOf('. '), before.lastIndexOf('? '), before.lastIndexOf('! '));
        if (dot >= 0) s = Math.max(0, at - 90) + dot + 2;
        else { s = at - 40; var sp = text.indexOf(' ', s); s = sp >= 0 && sp < at ? sp + 1 : at; }
      }
      var end = Math.min(text.length, s + 160);
      if (end < text.length) { var cut = text.lastIndexOf(' ', end); if (cut > at) end = cut; }
      return (s > 0 ? '\u2026' : '') + text.slice(s, end) + (end < text.length ? '\u2026' : '');
    }
    function run() {
      var q = input.value.trim().toLowerCase(), words = q.split(/\s+/).filter(Boolean);
      list.textContent = ''; hits = []; act = -1;
      input.setAttribute('aria-expanded', 'false'); input.removeAttribute('aria-activedescendant');
      if (q.length < 2 || !entries) { msg.textContent = 'Type a word or two, such as commit or restore.'; return; }
      var scored = [];
      entries.forEach(function (en, order) {
        var head = en[2].toLowerCase(), text = en[4].toLowerCase(), page = en[0].toLowerCase(), score = 0;
        for (var i = 0; i < words.length; i++) {
          var w = words[i], s = 0, c = 0, p = -1;
          if (head.indexOf(w) >= 0) s += head === w ? 20 : 10;
          if (page.indexOf(w) >= 0) s += 3;
          while ((p = text.indexOf(w, p + 1)) >= 0 && c < 5) c++;
          s += c;
          if (!s) return;
          score += s;
        }
        scored.push([score, order, en]);
      });
      scored.sort(function (a, b) { return b[0] - a[0] || a[1] - b[1]; });
      hits = scored.slice(0, 12).map(function (s) { return s[2]; });
      if (!hits.length) {
        msg.textContent = '';
        msg.appendChild(doc.createTextNode('No results for \u201c' + input.value.trim() + '\u201d. Try one word, a different spelling, or browse with the guide menu.'));
        return;
      }
      var re = new RegExp('(' + words.map(esc).join('|') + ')', 'i');
      hits.forEach(function (en, i) {
        var li = el('li'), a = el('a'), h = el('span', 'gs-h'), x = el('span', 'gs-x2');
        li.id = 'gs-' + i; li.setAttribute('role', 'option');
        a.href = en[1] + (en[3] ? '#' + en[3] : ''); a.tabIndex = -1;
        a.appendChild(el('span', 'gs-p', en[0]));
        marked(h, en[2], re); a.appendChild(h);
        marked(x, snippet(en[4], words), re); a.appendChild(x);
        a.addEventListener('click', function () { dlg.close(); });
        li.appendChild(a); list.appendChild(li);
      });
      msg.textContent = hits.length + (hits.length === 1 ? ' result' : ' results');
      input.setAttribute('aria-expanded', 'true');
      move(0);
    }
    function move(i) {
      if (!hits.length) return;
      act = (i + hits.length) % hits.length;
      all('li', list).forEach(function (li, k) { li.setAttribute('aria-selected', String(k === act)); });
      input.setAttribute('aria-activedescendant', 'gs-' + act);
      doc.getElementById('gs-' + act).scrollIntoView({ block: 'nearest' });
    }
    openers.forEach(function (b) { b.addEventListener('click', openSearch); });
    doc.addEventListener('keydown', function (e) {
      var t = e.target, typing = t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName));
      if (e.key === '/' && !typing && !e.ctrlKey && !e.metaKey && !e.altKey && !doc.querySelector('dialog[open]')) { e.preventDefault(); openSearch(); }
    });
    function failed() { msg.textContent = 'Search could not be loaded. Use the guide menu to find a page.'; }
    input.addEventListener('input', function () { if (entries) run(); else load().then(run, failed); }); // tries the index again after a failure
    input.addEventListener('keydown', function (e) {
      if (e.key === 'ArrowDown') { e.preventDefault(); move(act + 1); }
      else if (e.key === 'ArrowUp') { e.preventDefault(); move(act - 1); }
      else if (e.key === 'Escape') { e.preventDefault(); dlg.close(); } // closes even when the browser's own Esc handling is held back
      else if (e.key === 'Enter') { e.preventDefault(); var a = act >= 0 && doc.querySelector('#gs-' + act + ' a'); if (a) { var u = a.href; dlg.close(); location.href = u; } }
    });
    dlg.addEventListener('click', function (e) { if (e.target === dlg || e.target.closest('[data-search-close]')) dlg.close(); });
    dlg.addEventListener('close', function () { if (from && doc.contains(from)) from.focus(); });
  })();
})();
