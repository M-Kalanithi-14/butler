//! `diff --format html`: one self-contained page, before and after side by side (SPEC §8.3, M5-A6).
//! shortcut: no pptx slide thumbnails (they need LibreOffice); add as an optional step when it is found.
use super::*;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn words(c: &butler_adapters::Change) -> String {
    c.inline
        .iter()
        .map(|i| match i.op.as_str() {
            "delete" => format!("<del>{}</del>", esc(&i.text)),
            _ => format!("<ins>{}</ins>", esc(&i.text)),
        })
        .collect()
}

// Colours are variables: light by default, dark when the system asks for it, and `<html data-theme="light|dark|oled">`
// (set by Alfred from its own theme) wins over the system. Text on the added and removed colours is at least 4.5:1.
const CSS: &str = ":root{--bg:#fff;--fg:#1b1f23;--muted:#57606a;--line:#d0d7de;--head:#f6f8fa;--del:#ffd7d5;--ins:#ccffd8;--add:#1a7f37;--rem:#cf222e;--mod:#9a6700;--mov:#0969da}\
@media(prefers-color-scheme:dark){:root:not([data-theme]){--bg:#0d1117;--fg:#e6edf3;--muted:#9198a1;--line:#30363d;--head:#161b22;--del:#5c1d1b;--ins:#13441f;--add:#3fb950;--rem:#f85149;--mod:#d29922;--mov:#58a6ff}}\
:root[data-theme=dark]{--bg:#0d1117;--fg:#e6edf3;--muted:#9198a1;--line:#30363d;--head:#161b22;--del:#5c1d1b;--ins:#13441f;--add:#3fb950;--rem:#f85149;--mod:#d29922;--mov:#58a6ff}\
:root[data-theme=oled]{--bg:#000;--fg:#f2f2f2;--muted:#a6a6a6;--line:#333;--head:#0c0c0c;--del:#5c1d1b;--ins:#13441f;--add:#3fb950;--rem:#f85149;--mod:#d29922;--mov:#58a6ff}\
body{font:15px/1.5 system-ui,sans-serif;margin:2rem auto;max-width:72rem;padding:0 1rem;color:var(--fg);background:var(--bg)}\
h1{font-size:1.4rem}h2{font-size:1.1rem;margin-top:2rem;border-bottom:1px solid var(--line);padding-bottom:.3rem}\
.meta{color:var(--muted);font-size:.9rem}table{border-collapse:collapse;width:100%;margin:.5rem 0}\
th,td{border:1px solid var(--line);padding:.35rem .6rem;vertical-align:top;text-align:left}th{background:var(--head)}\
td.pre{white-space:pre-wrap;overflow-wrap:break-word}del{background:var(--del);color:var(--fg);text-decoration:line-through}ins{background:var(--ins);color:var(--fg);text-decoration:none}\
.add{border-left:4px solid var(--add)}.remove{border-left:4px solid var(--rem)}.modify{border-left:4px solid var(--mod)}.move{border-left:4px solid var(--mov)}\
.pics{display:flex;gap:1rem;flex-wrap:wrap}.pics figure{margin:0}.pics img{max-width:34rem;max-height:24rem;border:1px solid var(--line)}\
.note{color:var(--muted);font-style:italic}";

fn table(c: &butler_adapters::ChangeSet) -> String {
    let mut o = String::from("<table><thead><tr><th>Where</th><th>Kind</th><th>Before</th><th>After</th><th>Words</th></tr></thead><tbody>");
    for ch in &c.changes {
        let op = format!("{:?}", ch.op).to_lowercase();
        o.push_str(&format!(
            "<tr class=\"{op}\"><td>{}{}</td><td>{}</td><td class=\"pre\">{}</td><td class=\"pre\">{}</td><td class=\"pre\">{}</td></tr>",
            esc(&ch.locator),
            ch.label.as_ref().map(|l| format!("<br><span class=\"meta\">{}</span>", esc(l))).unwrap_or_default(),
            esc(&ch.kind),
            esc(ch.before.as_deref().unwrap_or("")),
            esc(ch.after.as_deref().unwrap_or("")),
            words(ch)
        ));
    }
    o.push_str("</tbody></table>");
    o
}

pub fn render(files: &[FileDiff]) -> String {
    let mut o = format!("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Butler diff</title><style>{CSS}</style></head><body><h1>Butler diff</h1>");
    if files.is_empty() {
        o.push_str("<p>No differences.</p>");
    }
    for f in files {
        let c = &f.changeset;
        let s = &c.summary;
        o.push_str(&format!(
            "<section><h2>{} <span class=\"meta\">{} &middot; {} &middot; +{} -{} ~{} &gt;{}</span></h2>",
            esc(&f.path),
            esc(f.status),
            esc(&c.adapter),
            s.added,
            s.removed,
            s.modified,
            s.moved
        ));
        if let Some(p) = &f.preview {
            o.push_str("<div class=\"pics\">");
            for (name, src) in [("Before", &p.old), ("After", &p.new)] {
                if let Some(u) = src {
                    o.push_str(&format!("<figure><figcaption>{name}</figcaption><img alt=\"{name}\" src=\"{u}\"></figure>"));
                }
            }
            o.push_str("</div>");
        }
        if !c.changes.is_empty() {
            o.push_str(&table(c));
        } else if f.preview.is_none() {
            o.push_str("<p class=\"note\">No meaningful changes.</p>");
        }
        for n in c.notes.iter().chain(f.warnings.iter()) {
            o.push_str(&format!("<p class=\"note\">{}</p>", esc(n)));
        }
        if c.truncated {
            o.push_str("<p class=\"note\">More changes exist than are shown.</p>");
        }
        for p in &f.via_proxy {
            o.push_str(&format!("<h3>Via proxy: {}</h3>", esc(&p.path)));
            o.push_str(&table(p));
        }
        o.push_str("</section>");
    }
    o.push_str("</body></html>");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_stays_self_contained() {
        let opts = butler_adapters::DiffOptions::default();
        let mut cs = butler_adapters::ChangeSet::new("text", 1, &opts);
        cs.push(
            butler_adapters::Change::new(butler_adapters::Op::Modify, "lines", "line=1")
                .before("<b>x</b>")
                .after("y & z"),
        );
        let f = FileDiff {
            path: "a<b>.txt".into(),
            status: "modified",
            changeset: cs,
            warnings: vec![],
            via_proxy: vec![],
            preview: None,
        };
        let h = render(&[f]);
        assert!(
            h.contains("a&lt;b&gt;.txt")
                && h.contains("&lt;b&gt;x&lt;/b&gt;")
                && h.contains("y &amp; z")
        );
        assert!(!h.contains("http://") && !h.contains("https://") && !h.contains("<script"));
        // the page follows the system theme, and `data-theme` on <html> (set by Alfred) overrides it
        assert!(h.contains("prefers-color-scheme:dark") && h.contains(":root[data-theme=oled]"));
        assert!(h.contains(":root:not([data-theme])"));
    }
}
