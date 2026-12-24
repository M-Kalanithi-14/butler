// WCAG contrast scan of what is on screen (SPEC-004 AC-9). Runs in the page; returns the minimums and every failure.
// Text: 4.5 (3 for large text). Controls with a visible boundary (border or fill): 3 against what is behind them.
export const scan = (rootSel) => {
    const parse = (s) => { const m = s.match(/[\d.]+/g).map(Number); return [m[0], m[1], m[2], m[3] ?? 1]; };
    const over = (f, b) => [0, 1, 2].map((i) => f[i] * f[3] + b[i] * (1 - f[3])).concat(1);
    const lum = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
    const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
    // What is painted behind an element: its ancestors' backgrounds, composited from the first opaque one.
    const bgOf = (e) => {
      const chain = [];
      for (let n = e; n; n = n.parentElement) { const c = parse(getComputedStyle(n).backgroundColor); chain.push(c); if (c[3] === 1) break; }
      let acc = chain[chain.length - 1][3] === 1 ? chain.pop() : [255, 255, 255, 1];
      while (chain.length) acc = over(chain.pop(), acc);
      return acc;
    };
    const visible = (e) => { const cs = getComputedStyle(e); return e.getClientRects().length > 0 && cs.visibility === 'visible' && cs.display !== 'none'; };
    const name = (e) => (e.id ? `#${e.id}` : e.tagName.toLowerCase() + (e.className && typeof e.className === 'string' ? '.' + e.className.trim().split(/\s+/)[0] : ''));
    const out = { minText: 99, minUi: 99, fails: [], text: 0, ui: 0 };
    const top = document.querySelector(rootSel);
    const w = document.createTreeWalker(top, NodeFilter.SHOW_TEXT);
    for (let n = w.nextNode(); n; n = w.nextNode()) {
      if (!n.nodeValue.trim()) continue;
      const e = n.parentElement;
      if (!e || e.closest('script,style,iframe,option,[hidden]') || e.closest(':disabled') || !visible(e)) continue;
      const cs = getComputedStyle(e);
      const bg = bgOf(e);
      const r = ratio(over(parse(cs.color), bg), bg);
      const px = parseFloat(cs.fontSize), large = px >= 24 || (px >= 18.66 && Number(cs.fontWeight) >= 700);
      out.text++; out.minText = Math.min(out.minText, r);
      if (r < (large ? 3 : 4.5)) out.fails.push(`text ${r.toFixed(2)} ${name(e)} "${n.nodeValue.trim().slice(0, 30)}"`);
    }
    for (const e of top.querySelectorAll('button,input,select,[role=switch]')) {
      if (e.disabled || e.closest('[hidden]') || !visible(e) || (e.type === 'checkbox' && e.getAttribute('role') !== 'switch')) continue;
      const cs = getComputedStyle(e);
      const parent = bgOf(e.parentElement);
      const own = parse(cs.backgroundColor);
      const bw = parseFloat(cs.borderTopWidth), bc = parse(cs.borderTopColor);
      const hasEdge = bw > 0 && bc[3] > 0, hasFill = own[3] === 1 && ratio(own, parent) > 1.05; // a tint (selected row) is a state, not a boundary
      if (!hasEdge && !hasFill) continue; // text-only control: covered by the text check
      const edge = hasEdge ? ratio(over(bc, parent), parent) : 0;
      const fill = own[3] > 0 ? ratio(over(own, parent), parent) : 0;
      const r = Math.max(edge, fill);
      out.ui++; out.minUi = Math.min(out.minUi, r);
      if (r < 3) out.fails.push(`ui ${r.toFixed(2)} ${name(e)}`);
    }
    // Branch graph marks (lines, dots, rings): 3:1 against the panel behind them.
    for (const e of top.querySelectorAll('.graph .edge, .graph .dot, .graph .ring, .graph .tagmark')) {
      const cs = getComputedStyle(e), paint = e.matches('.edge, .ring, .dot.hollow') ? cs.stroke : cs.fill;
      if (!paint || paint === 'none') continue;
      const bg = bgOf(e.closest('svg').parentElement), c = parse(paint);
      const r = ratio(over(c, bg), bg);
      out.graph = (out.graph || 0) + 1; out.minUi = Math.min(out.minUi, r);
      if (r < 3) out.fails.push(`graph ${r.toFixed(2)} ${e.getAttribute('class')}`);
    }
    return out;
};

// Keyboard focus indicator of one element: the outline colour against what is behind it (3:1).
export const focusRatio = (sel) => {
  const e = document.querySelector(sel);
  const cs = getComputedStyle(e);
  const parse = (x) => { const m = x.match(/[\d.]+/g).map(Number); return [m[0], m[1], m[2], m[3] ?? 1]; };
  const lum = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  let bg = [255, 255, 255, 1];
  for (let n = e.parentElement; n; n = n.parentElement) { const c = parse(getComputedStyle(n).backgroundColor); if (c[3] === 1) { bg = c; break; } }
  const o = parse(cs.outlineColor), [x, y] = [lum(o), lum(bg)].sort((p, q) => q - p);
  return { style: cs.outlineStyle, width: parseFloat(cs.outlineWidth), ratio: (x + 0.05) / (y + 0.05) };
};
