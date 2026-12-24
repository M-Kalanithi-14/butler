//! Text for the graph picture: shaped with harfrust (so Hindi and Tamil letters reorder and join), drawn as
//! outlines. Nothing here goes through usvg's `<text>`, which loses the glyph order of Indic scripts when a
//! span follows other text.
use skrifa::font::glyph::outline::{DrawOptions, PathSink};
use skrifa::DrawMemory;
use std::collections::HashMap;
use std::fmt::Write;
use unicode_segmentation::UnicodeSegmentation;

/// Longest text measured or drawn, in characters; longer text is cut on a cluster boundary first.
const MAX_CHARS: usize = 512;
/// Characters kept in one grapheme cluster, so a pile of marks cannot blow up the outline data.
const MAX_CLUSTER: usize = 12;
/// System font faces opened in one run, whatever they turn out to cover. Opening one is a memory map and a
/// table-directory read, so this is a bound on the work, not a limit anyone meets (a typical machine has a few
/// hundred); characters still uncovered after it draw as missing.
const MAX_OPENED: usize = 3000;

const FONTS: [&[u8]; 3] = [
    include_bytes!("../assets/InstrumentSans-Regular.ttf"),
    include_bytes!("../assets/NotoSansDevanagari-Regular.ttf"),
    include_bytes!("../assets/NotoSansTamil-Regular.ttf"),
];

/// System families tried first, in this order, because each covers a lot and looks like a UI font: so a line
/// of Chinese or Arabic is drawn from one face and not from whichever file happens to be listed first.
/// Windows, macOS, Linux; families a machine lacks are simply absent.
const BROAD: [&str; 26] = [
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "PingFang SC",
    "Noto Sans CJK SC",
    "Yu Gothic UI",
    "Meiryo UI",
    "Hiragino Sans",
    "Noto Sans CJK JP",
    "Malgun Gothic",
    "Apple SD Gothic Neo",
    "Noto Sans CJK KR",
    "Microsoft JhengHei UI",
    "PingFang TC",
    "Noto Sans CJK TC",
    "Segoe UI",
    "Nirmala UI",
    "Noto Sans",
    "Arial",
    "Geeza Pro",
    "DejaVu Sans",
    "Arial Unicode MS",
    "Segoe UI Symbol",
    "Apple Symbols",
    "Segoe UI Emoji",
    "Apple Color Emoji",
    "Noto Color Emoji",
];

struct Face {
    font: skrifa::Font,
    upem: f64,
}

/// One shaped glyph, in font units of face `face`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub face: usize,
    pub id: u32,
    pub advance: f64,
    pub dx: f64,
    pub dy: f64,
}

/// System fonts, listed once; each face is opened (from a shared memory map, no copy) at most once.
struct Sys {
    db: fontdb::Database,
    /// Regular, upright faces first, every other face after them.
    order: Vec<fontdb::ID>,
    /// Faces before this position have been tried and, when usable, sit in `Typesetter::faces`.
    next: usize,
}

pub struct Typesetter {
    faces: Vec<Face>,
    sys: Option<Sys>,
    /// Character to the face that draws it, for characters the embedded fonts lack. A miss is kept too.
    fallback: HashMap<char, Option<usize>>,
    covered: HashMap<(usize, char), bool>,
}

/// Faces 0 to `EMBEDDED - 1` are the embedded fonts; later ones come from the system.
pub const EMBEDDED: usize = FONTS.len();

/// `text` cut to `MAX_CHARS` characters on a cluster boundary, with at most `MAX_CLUSTER` characters per
/// cluster; the flag says something was cut.
fn prepare(text: &str) -> (String, bool) {
    let (mut out, mut n, mut cut) = (String::new(), 0, false);
    for g in text.graphemes(true) {
        let len = g.chars().count();
        if n + len.min(MAX_CLUSTER) > MAX_CHARS {
            cut = true;
            break;
        }
        if len > MAX_CLUSTER {
            cut = true;
        }
        let mut kept: String = g.chars().take(MAX_CLUSTER).collect();
        // The cut must not leave a joiner or virama at the end: it would join to whatever comes next.
        while len > MAX_CLUSTER && kept.chars().count() > 1 && open_end(&kept) {
            kept.pop();
        }
        out.push_str(&kept);
        n += len.min(MAX_CLUSTER);
    }
    (out, cut)
}

/// Ends in something that wants a following letter: a joiner or a virama.
fn open_end(g: &str) -> bool {
    g.chars().next_back().is_some_and(|c| {
        matches!(
            c as u32,
            0x200d
                | 0x94d
                | 0x9cd
                | 0xa4d
                | 0xacd
                | 0xb4d
                | 0xbcd
                | 0xc4d
                | 0xccd
                | 0xd4d
                | 0x1039
                | 0x17d2
        )
    })
}

/// Characters that take the font of the text around them: spaces, ASCII punctuation, joiners.
fn neutral(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}') || (c.is_ascii() && !c.is_ascii_alphanumeric())
}

/// Characters a shaper hides (joiners, variation selectors, tags, zero-width marks): they take the face
/// of the text before them, whether or not it has a glyph for them, so a sequence is never split.
fn ignorable(c: char) -> bool {
    matches!(c as u32,
        0xad | 0x34f | 0x61c | 0x180b..=0x180f | 0x200b..=0x200f | 0x202a..=0x202e
        | 0x2060..=0x206f | 0xfe00..=0xfe0f | 0xfeff | 0xe0000..=0xe0fff)
}

/// Private-use and non-characters: no font can be asked for them. Icon fonts put unrelated pictures there,
/// so a system face that happens to map one would draw something that is not the writer's text.
fn no_fallback(c: char) -> bool {
    matches!(c as u32, 0xe000..=0xf8ff | 0xfdd0..=0xfdef | 0xf0000..=0x10ffff)
        || c as u32 & 0xfffe == 0xfffe
}

/// The embedded face a character prefers: 1 Devanagari, 2 Tamil, otherwise 0.
fn preferred(c: char) -> usize {
    match c as u32 {
        0x900..=0x97f | 0xa8e0..=0xa8ff | 0x1cd0..=0x1cff => 1,
        0xb80..=0xbff => 2,
        _ => 0,
    }
}

impl Typesetter {
    pub fn new() -> Typesetter {
        let faces = FONTS
            .iter()
            .map(|d| {
                let font = skrifa::Font::new(d.to_vec(), 0).expect("embedded font");
                Face {
                    upem: f64::from(font.units_per_em()),
                    font,
                }
            })
            .collect();
        Typesetter {
            faces,
            sys: None,
            fallback: HashMap::new(),
            covered: HashMap::new(),
        }
    }

    /// The face has a glyph with an outline for `c` (a colour-only glyph, as in bitmap emoji fonts, does not
    /// count: there is nothing to draw). Spaces need no outline.
    fn drawable(&self, face: usize, c: char) -> bool {
        let f = &self.faces[face].font;
        f.charmap()
            .map_unicode(c)
            .filter(|g| g.to_u32() != 0)
            .is_some_and(|g| c.is_whitespace() || f.outline_glyphs().get(g).is_some())
    }

    fn covers(&mut self, face: usize, c: char) -> bool {
        if let Some(r) = self.covered.get(&(face, c)) {
            return *r;
        }
        let r = self.drawable(face, c);
        self.covered.insert((face, c), r);
        r
    }

    /// Opens the next system face that can be opened and adds it to `faces`; false when none is left.
    fn open_next(&mut self) -> bool {
        let sys = self.sys.get_or_insert_with(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts(); // slow, so only when a character needs it
            let mut faces: Vec<&fontdb::FaceInfo> = db.faces().collect();
            // Regular upright faces first, then well-known broad faces (see `BROAD`), then the rest in the
            // order the system lists them. The sort is stable.
            faces.sort_by_key(|f| {
                let plain = f.weight == fontdb::Weight::NORMAL && f.style == fontdb::Style::Normal;
                let rank = BROAD
                    .iter()
                    .position(|b| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(b)));
                (!plain, rank.unwrap_or(BROAD.len()))
            });
            let order = faces.iter().map(|f| f.id).collect();
            Sys { db, order, next: 0 }
        });
        while sys.next < sys.order.len() && sys.next < MAX_OPENED {
            let id = sys.order[sys.next];
            sys.next += 1;
            // SAFETY: the file is mapped read-only. As with every font loader, a font file that is cut short
            // while this process runs can make a read fail; fonts are installed files, not user data.
            // The map is shared by all faces of a collection (.ttc) and kept alive by the `skrifa::Font`.
            let font = unsafe { sys.db.make_shared_face_data(id) }
                .and_then(|(data, index)| skrifa::Font::new(data, index));
            if let Some(font) = font {
                self.faces.push(Face {
                    upem: f64::from(font.units_per_em()),
                    font,
                });
                return true;
            }
        }
        false
    }

    /// A system face that draws `c`. Faces already open come first (so one face serves a whole line), then
    /// new ones are opened one at a time, regular upright faces before the others, and only as far as needed.
    fn system(&mut self, c: char) -> Option<usize> {
        if let Some(r) = self.fallback.get(&c) {
            return *r;
        }
        let mut found = (EMBEDDED..self.faces.len()).find(|f| self.drawable(*f, c));
        while found.is_none() && self.open_next() {
            let at = self.faces.len() - 1;
            if self.drawable(at, c) {
                found = Some(at);
            }
        }
        self.fallback.insert(c, found);
        found
    }

    fn face_for(&mut self, c: char, current: Option<usize>) -> usize {
        if ignorable(c) {
            return current.unwrap_or(0);
        }
        if neutral(c) {
            if let Some(f) = current.filter(|f| self.covers(*f, c)) {
                return f;
            }
        }
        let p = preferred(c);
        if self.covers(p, c) {
            return p;
        }
        if let Some(f) = (0..EMBEDDED).find(|f| self.covers(*f, c)) {
            return f;
        }
        if let Some(f) = current.filter(|f| *f >= EMBEDDED && self.covers(*f, c)) {
            return f;
        }
        if no_fallback(c) {
            return 0; // drawn as the missing-glyph box
        }
        self.system(c).unwrap_or(0)
    }

    /// Glyphs in visual (left to right) order.
    pub fn shape(&mut self, text: &str) -> Vec<Glyph> {
        let mut out = vec![];
        let (text, _) = prepare(text);
        let text = text.as_str();
        if text.is_empty() {
            return out;
        }
        let bidi = unicode_bidi::BidiInfo::new(text, Some(unicode_bidi::Level::ltr()));
        let para = &bidi.paragraphs[0];
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        for run in runs {
            let rtl = levels[run.start].is_rtl();
            // Same-font pieces of this run, in logical order.
            let mut pieces: Vec<(usize, std::ops::Range<usize>)> = vec![];
            let mut cur = None;
            for (i, c) in text[run.clone()].char_indices() {
                let f = self.face_for(c, cur);
                cur = Some(f);
                let at = run.start + i;
                match pieces.last_mut() {
                    Some((pf, r)) if *pf == f => r.end = at + c.len_utf8(),
                    _ => pieces.push((f, at..at + c.len_utf8())),
                }
            }
            if rtl {
                pieces.reverse();
            }
            for (f, r) in pieces {
                self.shape_piece(f, &text[r], rtl, &mut out);
            }
        }
        out
    }

    fn shape_piece(&self, face: usize, text: &str, rtl: bool, out: &mut Vec<Glyph>) {
        let font = &self.faces[face].font;
        let mut buf = harfrust::Buffer::new();
        buf.push_str(text);
        buf.set_direction(if rtl {
            harfrust::Direction::RightToLeft
        } else {
            harfrust::Direction::LeftToRight
        });
        buf.guess_segment_properties(); // script and language from the text, features at their defaults
        let shaper = harfrust::ShaperFont::new(font);
        if harfrust::shape(&shaper, &mut buf, harfrust::ShapeOptions::new()).is_err() {
            return;
        }
        for (i, p) in buf.glyph_infos().iter().zip(buf.glyph_positions()) {
            out.push(Glyph {
                face,
                id: i.glyph_id,
                advance: f64::from(p.x_advance),
                dx: f64::from(p.x_offset),
                dy: f64::from(p.y_offset),
            });
        }
    }

    pub fn width(&self, glyphs: &[Glyph], size: f64) -> f64 {
        glyphs
            .iter()
            .map(|g| g.advance * size / self.faces[g.face].upem)
            .sum()
    }

    pub fn text_width(&mut self, text: &str, size: f64) -> f64 {
        let g = self.shape(text);
        self.width(&g, size)
    }

    /// `text` cut to fit `max` pixels, ending in an ellipsis when it had to be cut.
    pub fn fit(&mut self, text: &str, size: f64, max: f64) -> String {
        let (text, cut) = prepare(text);
        if !cut && self.text_width(&text, size) <= max {
            return text;
        }
        // Cut only between grapheme clusters, and never right after a joiner or virama.
        let clusters: Vec<&str> = text.graphemes(true).collect();
        let build = |n: usize| {
            let mut n = n;
            while n > 0 && open_end(clusters[n - 1]) {
                n -= 1;
            }
            let mut s: String = clusters[..n].concat();
            s.push('\u{2026}');
            s
        };
        let (mut lo, mut hi) = (0, clusters.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if self.text_width(&build(mid), size) <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        build(lo)
    }

    /// An SVG `<path>` for the text with its baseline starting at (`x`, `baseline`); right-aligned when `end`.
    pub fn path(
        &mut self,
        text: &str,
        x: f64,
        baseline: f64,
        size: f64,
        fill: &str,
        end: bool,
    ) -> String {
        let glyphs = self.shape(text);
        let mut pen = x - if end { self.width(&glyphs, size) } else { 0.0 };
        let mut d = String::new();
        for g in &glyphs {
            let face = &self.faces[g.face];
            let s = size / face.upem;
            if let Some(o) = face.font.outline_glyphs().get(skrifa::GlyphId::new(g.id)) {
                let mut sink = Sink {
                    d: &mut d,
                    ox: pen + g.dx * s,
                    oy: baseline - g.dy * s,
                    s,
                };
                let _ = o.draw(&DrawOptions::default(), DrawMemory::Scratch, &mut sink);
            }
            pen += g.advance * s;
        }
        if d.is_empty() {
            return String::new();
        }
        format!(r#"<path fill="{fill}" d="{d}"/>"#)
    }
}

/// Font-unit outline commands as SVG path data, scaled and moved to the pen position (y flipped).
struct Sink<'a> {
    d: &'a mut String,
    ox: f64,
    oy: f64,
    s: f64,
}

impl Sink<'_> {
    fn p(&self, x: f32, y: f32) -> (f64, f64) {
        (
            self.ox + f64::from(x) * self.s,
            self.oy - f64::from(y) * self.s,
        )
    }
}

impl PathSink for Sink<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.p(x, y);
        let _ = write!(self.d, "M{x:.2} {y:.2}");
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.p(x, y);
        let _ = write!(self.d, "L{x:.2} {y:.2}");
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let ((a, b), (x, y)) = (self.p(cx0, cy0), self.p(x, y));
        let _ = write!(self.d, "Q{a:.2} {b:.2} {x:.2} {y:.2}");
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let ((a, b), (c, e), (x, y)) = (self.p(cx0, cy0), self.p(cx1, cy1), self.p(x, y));
        let _ = write!(self.d, "C{a:.2} {b:.2} {c:.2} {e:.2} {x:.2} {y:.2}");
    }
    fn close(&mut self) {
        self.d.push('Z');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Glyph ids of the pieces, to tell which glyph is which: shape the matra and the base alone.
    fn ids(t: &mut Typesetter, s: &str) -> Vec<u32> {
        t.shape(s).iter().map(|g| g.id).collect()
    }

    #[test]
    fn hindi_i_matra_is_drawn_before_its_base() {
        let mut t = Typesetter::new();
        // ह + ि : the matra glyph must come first, then the base
        let g = ids(&mut t, "\u{939}\u{93f}");
        let base = ids(&mut t, "\u{939}")[0];
        assert_eq!(g.len(), 2, "{g:?}");
        assert_ne!(g[0], base, "matra first");
        assert_eq!(g[1], base, "base second");
        // हिन्दी: the first glyph is the matra form, not ह
        let w = ids(&mut t, "\u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940}");
        assert_ne!(w[0], base);
        assert!(w.iter().position(|x| *x == base) > Some(0));
    }

    #[test]
    fn reph_goes_above_and_matra_before_ra() {
        let mut t = Typesetter::new();
        // रिपोर्ट: र + ि + प + ो + र + ् + ट
        let s = "\u{930}\u{93f}\u{92a}\u{94b}\u{930}\u{94d}\u{91f}";
        let g = ids(&mut t, s);
        let ra = ids(&mut t, "\u{930}")[0];
        let ttta = ids(&mut t, "\u{91f}")[0];
        // the i-matra comes first, before the plain ra
        assert_ne!(g[0], ra, "{g:?}");
        assert_eq!(g[1], ra, "{g:?}");
        // र् before ट becomes a reph glyph placed after ट, and the halant form of ra is not drawn
        let last = *g.last().unwrap();
        assert_ne!(last, ttta, "reph follows the base: {g:?}");
        assert_eq!(
            g.iter().filter(|x| **x == ra).count(),
            1,
            "second ra became a reph: {g:?}"
        );
    }

    #[test]
    fn tamil_ai_sign_goes_before_the_consonant() {
        let mut t = Typesetter::new();
        // அறிக்கை: அ ற ி க ் க ை
        let g = ids(&mut t, "\u{b85}\u{bb1}\u{bbf}\u{b95}\u{bcd}\u{b95}\u{bc8}");
        let ka = ids(&mut t, "\u{b95}")[0];
        let ai = ids(&mut t, "\u{b95}\u{bc8}");
        // கை is drawn as the ai sign then க
        assert_eq!(ai.len(), 2, "{ai:?}");
        assert_eq!(ai[1], ka, "{ai:?}");
        assert_ne!(ai[0], ka);
        assert_eq!(&g[g.len() - 2..], &ai[..], "{g:?}");
    }

    #[test]
    fn widths_and_fit() {
        let mut t = Typesetter::new();
        let w = t.text_width("Butler", 13.0);
        assert!(w > 20.0 && w < 80.0, "{w}");
        let cut = t.fit("a very long message indeed", 13.0, 60.0);
        assert!(
            cut.ends_with('\u{2026}') && t.text_width(&cut, 13.0) <= 60.0,
            "{cut}"
        );
        assert_eq!(t.fit("short", 13.0, 60.0), "short");
        assert!(t
            .path("Hi", 0.0, 10.0, 13.0, "#000", false)
            .starts_with("<path"));
    }

    /// Cuts that fall inside a cluster move to its start, and never leave a halant or joiner before the dots.
    #[test]
    fn fit_cuts_only_between_clusters() {
        let mut t = Typesetter::new();
        let marks = format!("a{}", "\u{301}".repeat(2000));
        let family = "x\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}y";
        let conjunct = "\u{915}\u{94d}\u{937}\u{93f} \u{928}\u{94d}\u{926}\u{940} \u{939}\u{94d}";
        for text in [marks.as_str(), family, conjunct] {
            let whole = t.text_width(text, 13.0);
            let mut w = 1.0;
            while w < whole + 20.0 {
                let cut = t.fit(text, 13.0, w);
                let kept = cut.strip_suffix('\u{2026}').unwrap_or(&cut);
                let clusters: Vec<&str> = text.graphemes(true).collect();
                let kept_clusters: Vec<&str> = kept.graphemes(true).collect();
                // what is kept is a whole number of clusters (the long mark pile is capped inside prepare)
                if text.len() < 100 {
                    assert!(
                        clusters.concat().starts_with(kept),
                        "{text:?} cut at {w}: {kept:?}"
                    );
                    let n = kept_clusters.len();
                    assert_eq!(kept_clusters, clusters[..n], "{text:?} cut at {w}");
                }
                assert!(
                    kept == cut || !kept.ends_with(['\u{200d}', '\u{94d}']),
                    "{text:?} at {w}: {kept:?}"
                );
                w += 3.0;
            }
        }
    }

    #[test]
    fn long_and_heavy_text_is_limited_first() {
        let (p, cut) = prepare(&"x".repeat(5000));
        assert!(cut && p.chars().count() <= MAX_CHARS);
        let (p, cut) = prepare(&format!("a{}b", "\u{301}".repeat(2000)));
        assert!(cut && p.chars().count() <= MAX_CHARS);
        assert!(
            p.chars().count() <= MAX_CLUSTER + 1,
            "{}",
            p.chars().count()
        );
        let mut t = Typesetter::new();
        assert!(t.shape(&"\u{301}".repeat(100_000)).len() <= MAX_CHARS * 2);
        let cut = t.fit(&"w".repeat(100_000), 13.0, 1e9);
        assert!(cut.ends_with('\u{2026}') && cut.chars().count() <= MAX_CHARS + 1);
    }

    /// Which of `chars` some installed font maps to a glyph, found with fontdb and skrifa alone (not with the
    /// code under test), so a test can tell "this machine has no such font" from "the fallback is broken".
    fn installed(chars: &[char]) -> Vec<char> {
        use skrifa::MetadataProvider;
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut have = std::collections::BTreeSet::new();
        let ids: Vec<_> = db.faces().map(|f| f.id).collect();
        for id in ids {
            db.with_face_data(id, |data, index| {
                if let Ok(font) = skrifa::FontRef::from_index(data, index) {
                    let cm = font.charmap();
                    have.extend(
                        chars
                            .iter()
                            .filter(|c| cm.map(**c).is_some_and(|g| g.to_u32() != 0)),
                    );
                }
            });
        }
        have.into_iter().collect()
    }

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    fn one(t: &mut Typesetter, s: &str) -> u32 {
        t.shape(s)[0].id
    }

    #[test]
    fn cjk_is_drawn_from_a_system_face() {
        for text in [
            "\u{6f22}\u{5b57}\u{65e5}\u{672c}\u{8a9e}\u{4e2d}\u{6587}",
            "\u{3072}\u{3089}\u{304c}\u{306a}\u{30ab}\u{30bf}\u{30ab}\u{30ca}",
        ] {
            if installed(&chars(text)).len()
                < chars(text)
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
            {
                eprintln!("SKIPPED: no installed font covers {text}");
                continue;
            }
            let mut t = Typesetter::new();
            let g = t.shape(text);
            assert_eq!(g.len(), text.chars().count(), "{text}");
            for x in &g {
                assert_ne!(x.id, 0, "{text}: a character drew as missing");
                assert!(x.face >= EMBEDDED, "{text}: drawn from an embedded font");
                assert!(x.advance > 0.0);
            }
            // One face for the whole line, and it really has outlines to draw.
            assert!(g.iter().all(|x| x.face == g[0].face), "{text}: mixed faces");
            assert!(t.path(text, 0.0, 30.0, 20.0, "#000", false).len() > 200);
        }
    }

    #[test]
    fn hebrew_and_arabic_come_from_a_system_face_in_visual_order() {
        let he = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}"; // shin lamed vav final mem
        if installed(&chars(he)).len() == 4 {
            let mut t = Typesetter::new();
            let g = t.shape(he);
            let ids: Vec<u32> = g.iter().map(|x| x.id).collect();
            assert!(g.iter().all(|x| x.id != 0 && x.face >= EMBEDDED), "{g:?}");
            // Right to left: the last letter is the leftmost glyph.
            let alone: Vec<u32> = he
                .chars()
                .rev()
                .map(|c| one(&mut t, &c.to_string()))
                .collect();
            assert_eq!(ids, alone);
            // Inside a left-to-right line only the Hebrew run is reversed.
            let line = t.shape("ab \u{5e9}\u{5dc}\u{5d5}\u{5dd} cd");
            let lat = |t: &mut Typesetter, s: &str| one(t, s);
            let mut want = vec![lat(&mut t, "a"), lat(&mut t, "b"), lat(&mut t, " ")];
            want.extend(&alone);
            want.extend([lat(&mut t, " "), lat(&mut t, "c"), lat(&mut t, "d")]);
            assert_eq!(line.iter().map(|x| x.id).collect::<Vec<_>>(), want);
        } else {
            eprintln!("SKIPPED: no installed font covers Hebrew");
        }
        let ar = "\u{633}\u{644}\u{627}\u{645}\u{628}"; // seen lam alef meem beh
        if installed(&chars(ar)).len() == 5 {
            let mut t = Typesetter::new();
            let word = t.shape(ar);
            assert!(
                word.iter().all(|x| x.id != 0 && x.face >= EMBEDDED),
                "{word:?}"
            );
            // (fonts differ in whether lam + alef become one glyph)
            assert!((4..=5).contains(&word.len()), "{word:?}");
            // Joined forms in right-to-left order: beh beh beh is final, medial, initial from left to right.
            let ids = |t: &mut Typesetter, s: &str| -> Vec<u32> {
                t.shape(s).iter().map(|g| g.id).collect()
            };
            let (two, three) = (
                ids(&mut t, "\u{628}\u{628}"),
                ids(&mut t, "\u{628}\u{628}\u{628}"),
            );
            assert_eq!(three.len(), 3);
            // (some fonts draw the medial form like the initial one, so only the ends are compared)
            assert_eq!((three[0], three[2]), (two[0], two[1]), "{two:?} {three:?}");
            assert_ne!(two[0], two[1], "final and initial differ: {two:?}");
        } else {
            eprintln!("SKIPPED: no installed font covers Arabic");
        }
    }

    /// 100 commit messages, more than 1,000 distinct Chinese characters in all: each has a glyph.
    #[test]
    fn a_hundred_chinese_messages_all_have_glyphs() {
        let all: Vec<char> = (0..2000u32)
            .filter_map(|i| char::from_u32(0x4e00 + i))
            .collect();
        let covered = installed(&all);
        if covered.len() < 1000 {
            eprintln!(
                "SKIPPED: installed fonts cover only {} common Chinese characters",
                covered.len()
            );
            return;
        }
        let covered = &covered[..1100.min(covered.len())];
        let mut t = Typesetter::new();
        let start = std::time::Instant::now();
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..100 {
            let msg: String = (0..40)
                .map(|k| covered[(i * 11 + k) % covered.len()])
                .collect();
            seen.extend(msg.chars());
            let g = t.shape(&msg);
            assert_eq!(g.len(), 40);
            assert!(
                g.iter().all(|x| x.id != 0),
                "message {i} has a missing glyph"
            );
        }
        assert!(seen.len() > 1000, "{}", seen.len());
        eprintln!(
            "100 messages, {} distinct characters: {:?}, {} system faces opened",
            seen.len(),
            start.elapsed(),
            t.faces.len() - EMBEDDED
        );
    }

    /// The hostile set of the CLI test, on the typesetter: 400 distinct CJK characters get glyphs from the
    /// system, 500 unassigned and private-use characters draw as the missing box without a search for each,
    /// and nothing is slow.
    #[test]
    fn hostile_text_uses_the_fallback_and_stays_fast() {
        let cjk: Vec<char> = (0..400u32)
            .filter_map(|i| char::from_u32(0x4e00 + i))
            .collect();
        let odd: String = (0..500u32)
            .filter_map(|i| char::from_u32(if i % 2 == 0 { 0xe000 + i } else { 0x378 + i }))
            .collect();
        let start = std::time::Instant::now();
        let mut t = Typesetter::new();
        let g = t.shape(&cjk.iter().collect::<String>());
        let opened = t.faces.len() - EMBEDDED;
        if installed(&cjk).len() == cjk.len() {
            assert_eq!(g.len(), cjk.len());
            assert!(g.iter().all(|x| x.id != 0 && x.face >= EMBEDDED));
            assert!(opened >= 1);
        } else {
            eprintln!("SKIPPED the CJK part: no installed font covers all 400");
        }
        let marks = format!("a{}", "\u{301}".repeat(2000));
        let long = "word ".repeat(6000);
        let big = "\u{e9}".repeat(1 << 20);
        let emoji = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{1f600}".repeat(60);
        for text in [&odd, &marks, &long, &big, &emoji] {
            t.fit(text, 13.0, 700.0);
            assert!(!t.path(text, 0.0, 20.0, 13.0, "#000", false).contains("NaN"));
        }
        let later = (t.faces.len(), t.sys.as_ref().map(|s| s.next));
        // A second pass finds every answer, misses included, in the cache: no face is opened again.
        t.fit(&odd, 13.0, 700.0);
        t.shape(&cjk.iter().collect::<String>());
        assert_eq!(later, (t.faces.len(), t.sys.as_ref().map(|s| s.next)));
        // The private-use half of `odd` is the missing box; so is the unassigned half, which was searched once.
        let missing = t.shape("\u{e000}\u{e002}\u{f8ff}");
        assert!(missing.iter().all(|x| x.id == 0 && x.face == 0));
        let notdef = t.faces[0]
            .font
            .outline_glyphs()
            .get(skrifa::GlyphId::new(0));
        assert!(notdef.is_some(), "the placeholder box exists");
        eprintln!(
            "hostile set: {:?}, {opened} faces opened for the CJK part",
            start.elapsed()
        );
        assert!(start.elapsed() < std::time::Duration::from_secs(20));
    }

    #[test]
    fn a_cut_cluster_never_ends_in_a_joiner_or_virama() {
        for tail in ['\u{200d}', '\u{94d}'] {
            let long = format!(
                "a{}{tail}{}",
                "\u{301}".repeat(MAX_CLUSTER - 2),
                "\u{301}".repeat(5)
            );
            assert_eq!(long.graphemes(true).count(), 1, "one cluster");
            let (p, cut) = prepare(&long);
            assert!(cut);
            assert!(!p.ends_with(tail), "{p:?}");
            assert!(p.chars().count() <= MAX_CLUSTER);
        }
    }

    /// What emoji do: a glyph with an outline, drawn as a path, or the missing-glyph box; never anything else.
    #[test]
    fn emoji_draw_an_outline_or_the_placeholder() {
        let mut t = Typesetter::new();
        for e in [
            "\u{1f600}",
            "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
            "\u{2764}\u{fe0f}",
            "\u{1f1ee}\u{1f1f3}",
        ] {
            let g = t.shape(e);
            assert!(!g.is_empty(), "{e}");
            for x in &g {
                let face = &t.faces[x.face].font;
                let has = face
                    .outline_glyphs()
                    .get(skrifa::GlyphId::new(x.id))
                    .is_some();
                assert!(
                    has || x.id == 0,
                    "{e}: glyph {} of face {} has no outline",
                    x.id,
                    x.face
                );
                let family = face
                    .names()
                    .get(skrifa::string::StringId::FAMILY_NAME)
                    .and_then(|n| n.english_or_first())
                    .map(|n| n.name().chars().collect::<String>());
                eprintln!("{e:?}: {family:?} glyph {} outline {has}", x.id);
            }
            let p = t.path(e, 0.0, 30.0, 20.0, "#000", false);
            let d = p.split("d=\"").nth(1).unwrap_or("");
            assert!(
                d.trim_end_matches("\"/>")
                    .chars()
                    .all(|c| "MLQCZ0123456789.- ".contains(c)),
                "{p}"
            );
        }
    }

    /// Draws the lines of a reference page (`<p>` lines) at 36 px, 70 px apart, for a side-by-side look:
    /// `REF_HTML=ref.html OUT=mine.png cargo test -p butler-cli --bin butler render_reference -- --ignored`
    #[test]
    #[ignore]
    fn render_reference_lines() {
        let html = std::fs::read_to_string(std::env::var("REF_HTML").unwrap()).unwrap();
        let lines: Vec<&str> = html
            .split("<p")
            .skip(1)
            .map(|p| p.split_once('>').unwrap().1.split("</p>").next().unwrap())
            .collect();
        let (w, h) = (1000u32, 70 * lines.len() as u32 + 10);
        let mut t = Typesetter::new();
        let mut svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><rect width="{w}" height="{h}" fill="#fff"/>"##
        );
        for (i, l) in lines.iter().enumerate() {
            svg += &t.path(l, 20.0, 50.0 + 70.0 * i as f64, 36.0, "#000", false);
        }
        svg += "</svg>";
        let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).unwrap();
        let mut pm = resvg::tiny_skia::Pixmap::new(w, h).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pm.as_mut(),
        );
        pm.save_png(std::env::var("OUT").unwrap()).unwrap();
    }
}
