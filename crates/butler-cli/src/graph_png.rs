//! `butler graph`: draw a `GraphLayout` as SVG and rasterise it to PNG with resvg (SPEC-004 FR-16).
use crate::graph_text::Typesetter;
use butler_core::{EdgeKind, GraphLayout, GRAPH_COLOURS};
use std::fmt::Write;

pub const WIDTH: u32 = 1200;
pub const HEADER: u32 = 56;
pub const ROW: u32 = 32;
pub const FOOTER: u32 = 36;
/// Rows beyond this are cut (a 400-row image is 13,000 px high).
pub const MAX_ROWS: usize = 400;
const LANE_W: f64 = 22.0;
const LEFT: f64 = 28.0;
/// Marker the file carries so a later run may replace it (and nothing else).
pub const TITLE: &str = "Butler version graph";

struct Theme {
    bg: &'static str,
    text: &'static str,
    muted: &'static str,
    chip_text: &'static str,
    stripe: &'static str,
    palette: [&'static str; GRAPH_COLOURS],
}

fn theme(dark: bool) -> Theme {
    if dark {
        Theme {
            bg: "#0d1117",
            text: "#e6edf3",
            muted: "#8b949e",
            chip_text: "#0d1117",
            stripe: "#161b22",
            palette: [
                "#58a6ff", "#f778ba", "#3fb950", "#e3b341", "#bc8cff", "#39c5cf", "#ff7b72",
                "#a5d6a7",
            ],
        }
    } else {
        Theme {
            bg: "#ffffff",
            text: "#1f2328",
            muted: "#59636e",
            chip_text: "#ffffff",
            stripe: "#f6f8fa",
            palette: [
                "#0969da", "#bf3989", "#1a7f37", "#9a6700", "#8250df", "#0a7f8f", "#cf222e",
                "#4d7c0f",
            ],
        }
    }
}

/// Text with control characters (which have no glyph and break nothing else) shown as U+FFFD, and
/// tab and line breaks as spaces.
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\t' | '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}' => ' ',
            c if c < ' '
                || ('\u{7f}'..='\u{9f}').contains(&c)
                || c == '\u{fffe}'
                || c == '\u{ffff}' =>
            {
                '\u{fffd}'
            }
            c => c,
        })
        .collect()
}

pub fn height(l: &GraphLayout) -> u32 {
    HEADER + ROW * l.rows.len() as u32 + FOOTER
}

pub fn svg(
    l: &GraphLayout,
    dark: bool,
    date: &dyn Fn(i64, i16) -> String,
    drawn: &str,
    ts: &mut Typesetter,
) -> String {
    let t = theme(dark);
    let n = l.rows.len();
    let h = height(l);
    let x = |lane: usize| LEFT + lane as f64 * LANE_W;
    let y = |row: usize| HEADER as f64 + row as f64 * ROW as f64 + ROW as f64 / 2.0;
    let col = |c: usize| t.palette[c % GRAPH_COLOURS];
    let mut s = String::new();
    let _ = write!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{h}" viewBox="0 0 {WIDTH} {h}"><rect width="{WIDTH}" height="{h}" fill="{}"/>"#,
        t.bg
    );
    s.push_str(&ts.path(TITLE, LEFT, 34.0, 18.0, t.text, false));
    // The picture cannot renew its relative times, so it says when they were worked out.
    s.push_str(&ts.path(drawn, WIDTH as f64 - 24.0, 34.0, 13.0, t.muted, true));
    for i in (0..n).step_by(2) {
        let _ = write!(
            s,
            r#"<rect x="0" y="{}" width="{WIDTH}" height="{ROW}" fill="{}"/>"#,
            HEADER as usize + i * ROW as usize,
            t.stripe
        );
    }
    // Lines first, dots on top.
    for e in &l.edges {
        let (ax, bx) = (x(e.from_lane), x(e.to_lane));
        let (ay, by) = (
            y(e.from_row),
            if e.to_row >= n {
                (HEADER + ROW * n as u32) as f64
            } else {
                y(e.to_row)
            },
        );
        let d = match e.kind {
            EdgeKind::Straight => format!("M{ax} {ay} L{bx} {by}"),
            EdgeKind::Close => {
                let m = (ay + ROW as f64).min(by);
                format!(
                    "M{ax} {ay} C{ax} {c} {bx} {c} {bx} {m} L{bx} {by}",
                    c = (ay + m) / 2.0
                )
            }
            EdgeKind::Open => {
                // Only the curve: the parent's lane already has a line down to the parent.
                let m = (ay + ROW as f64).min(by);
                format!("M{ax} {ay} C{ax} {c} {bx} {c} {bx} {m}", c = (ay + m) / 2.0)
            }
        };
        let _ = write!(
            s,
            r#"<path d="{d}" fill="none" stroke="{}" stroke-width="2.4" stroke-linecap="round"/>"#,
            col(e.colour)
        );
    }
    let text_x = x(l.lane_count.max(1)) + 14.0;
    let right_x = WIDTH as f64 - 24.0;
    for (i, r) in l.rows.iter().enumerate() {
        let (cx, cy, c) = (x(r.lane), y(i), col(r.colour));
        if r.autosave_group > 1 || r.kind == "Autosave" {
            let _ = write!(
                s,
                r#"<circle cx="{cx}" cy="{cy}" r="3.2" fill="{}" stroke="{c}" stroke-width="1.6"/>"#,
                t.bg
            );
        } else if !r.milestones.is_empty() {
            let _ = write!(
                s,
                r#"<rect x="{}" y="{}" width="11" height="11" transform="rotate(45 {cx} {cy})" fill="{c}" stroke="{}" stroke-width="2"/>"#,
                cx - 5.5,
                cy - 5.5,
                t.bg
            );
        } else {
            let _ = write!(
                s,
                r#"<circle cx="{cx}" cy="{cy}" r="5.5" fill="{c}" stroke="{}" stroke-width="2"/>"#,
                t.bg
            );
        }
        if r.head {
            let _ = write!(
                s,
                r#"<circle cx="{cx}" cy="{cy}" r="9" fill="none" stroke="{c}" stroke-width="1.5"/>"#
            );
        }
        let ty = cy + 4.5;
        s.push_str(&ts.path(&r.short, text_x, ty, 13.0, t.muted, false));
        let mut tx = text_x + 104.0;
        let chips = r
            .branches
            .iter()
            .map(|b| (b.as_str(), true))
            .chain(r.milestones.iter().map(|m| (m.as_str(), true)))
            .chain(r.tags.iter().map(|g| (g.as_str(), false)));
        for (name, filled) in chips {
            let label = ts.fit(&clean(name), 13.0, 190.0);
            let w = ts.text_width(&label, 13.0) + 14.0;
            let milestone = r.milestones.iter().any(|m| m == name);
            let colour = if milestone { t.palette[3] } else { c };
            if filled {
                let _ = write!(
                    s,
                    r#"<rect x="{tx}" y="{}" width="{w}" height="18" rx="9" fill="{colour}"/>"#,
                    cy - 9.0
                );
                s.push_str(&ts.path(&label, tx + 7.0, ty, 13.0, t.chip_text, false));
            } else {
                let _ = write!(
                    s,
                    r#"<rect x="{tx}" y="{}" width="{w}" height="18" rx="4" fill="none" stroke="{}" stroke-width="1.2"/>"#,
                    cy - 9.0,
                    t.muted
                );
                s.push_str(&ts.path(&label, tx + 7.0, ty, 13.0, t.muted, false));
            }
            tx += w + 6.0;
        }
        let who = ts.fit(&clean(&r.author), 13.0, 120.0);
        let when = date(r.time, r.tz_offset_min);
        let right = format!("{who}  \u{b7}  {when}");
        let msg = if r.autosave_group > 1 {
            format!("{} autosaves", r.autosave_group)
        } else {
            clean(&r.message)
        };
        let room = (right_x - ts.text_width(&right, 13.0) - 20.0 - tx).max(60.0);
        let msg = ts.fit(&msg, 13.0, room);
        s.push_str(&ts.path(&msg, tx, ty, 13.0, t.text, false));
        s.push_str(&ts.path(&right, right_x, ty, 13.0, t.muted, true));
    }
    if l.more {
        let y = (HEADER + ROW * n as u32 + 22) as f64;
        s.push_str(&ts.path(
            "Older versions are not shown (use --limit)",
            text_x,
            y,
            13.0,
            t.muted,
            false,
        ));
    }
    s.push_str("</svg>");
    s
}

/// PNG bytes, with the text chunks `Software: Butler` and `Title: Butler version graph`.
pub fn png(
    l: &GraphLayout,
    dark: bool,
    date: &dyn Fn(i64, i16) -> String,
    drawn: &str,
) -> Result<Vec<u8>, String> {
    let svg = svg(l, dark, date, drawn, &mut Typesetter::new());
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&svg, &opt).map_err(|e| e.to_string())?;
    let (w, h) = (WIDTH, height(l));
    let mut pm = resvg::tiny_skia::Pixmap::new(w, h).ok_or("image too large")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pm.as_mut(),
    );
    let mut out = vec![];
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.add_text_chunk("Software".into(), "Butler".into())
        .map_err(|e| e.to_string())?;
    enc.add_text_chunk("Title".into(), TITLE.into())
        .map_err(|e| e.to_string())?;
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    // The background is opaque, so premultiplied and straight pixels are the same.
    wr.write_image_data(pm.data()).map_err(|e| e.to_string())?;
    wr.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// True when `bytes` start like a PNG written by `png` above.
pub fn is_butler_graph(head: &[u8]) -> bool {
    let key = format!("Title\0{TITLE}");
    head.starts_with(b"\x89PNG\r\n\x1a\n") && head.windows(key.len()).any(|w| w == key.as_bytes())
}

/// The viewer is only ever started on a `.png`, never on something a shell would run.
pub fn is_png_name(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"))
}

/// Write `bytes` to a new, uniquely named file next to `path`, then move it into place.
pub fn write_new(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => std::path::Path::new("."),
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = dir.join(format!(".butler-graph-{}-{nanos}.tmp", std::process::id()));
    let done = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&tmp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}
