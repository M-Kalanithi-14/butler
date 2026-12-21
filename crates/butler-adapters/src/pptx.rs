//! PPTX: slides in order with title, text frames, notes, images, layout (SPEC §8.4).
use super::ooxml::*;
use super::*;
use roxmltree::Node;
use serde_json::{json, Value};

pub struct Pptx;

fn paragraphs(n: Node) -> String {
    n.descendants()
        .filter(|p| p.is_element() && p.tag_name().name() == "p")
        .map(|p| {
            p.descendants()
                .filter(|t| t.is_element() && matches!(t.tag_name().name(), "t"))
                .map(|t| t.text().unwrap_or(""))
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl FormatAdapter for Pptx {
    fn id(&self) -> &'static str {
        "pptx"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["pptx", "pptm", "potx"]
    }
    fn detect(&self, path: &Path, head: &[u8]) -> Detection {
        Detection {
            confidence: if self.extensions().contains(&ext_of(path).as_str())
                && head.starts_with(b"PK\x03\x04")
            {
                95
            } else {
                0
            },
        }
    }
    fn default_policy(&self) -> Policy {
        Policy::Lock
    }
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError> {
        let mut pkg = Pkg::open(input, limits)?;
        let main = pkg
            .rels("", limits)
            .ok()
            .and_then(|r| {
                r.into_values()
                    .find(|(_, t)| t.ends_with("/officeDocument"))
                    .map(|(p, _)| p)
            })
            .unwrap_or_else(|| "ppt/presentation.xml".into());
        let rels = pkg.rels(&main, limits)?;
        let ids: Vec<(String, String)> = pkg
            .xml(&main, limits, |d| {
                d.descendants()
                    .filter(|n| n.is_element() && n.tag_name().name() == "sldId")
                    .map(|n| {
                        (
                            n.attribute("id").unwrap_or("").to_string(),
                            n.attribute((R_NS, "id")).unwrap_or("").to_string(),
                        )
                    })
                    .collect()
            })?
            .ok_or_else(|| {
                AdapterError::Parse(format!("{main} is missing; is this a PowerPoint file?"))
            })?;
        let mut slides = vec![];
        for (id, rid) in ids {
            let Some((part, _)) = rels.get(&rid) else {
                continue;
            };
            let srels = pkg.rels(part, limits)?;
            let shapes = pkg
                .xml(part, limits, |d| {
                    let (mut title, mut shapes) = (String::new(), vec![]);
                    for sp in d
                        .descendants()
                        .filter(|n| n.is_element() && n.tag_name().name() == "sp")
                    {
                        let Some(tx) = child(sp, "txBody") else {
                            continue;
                        };
                        let text = paragraphs(tx);
                        let name = sp
                            .descendants()
                            .find(|n| n.is_element() && n.tag_name().name() == "cNvPr")
                            .and_then(|n| n.attribute("name"))
                            .unwrap_or("")
                            .to_string();
                        let ph = sp
                            .descendants()
                            .find(|n| n.is_element() && n.tag_name().name() == "ph")
                            .and_then(|n| n.attribute("type"))
                            .unwrap_or("");
                        if matches!(ph, "title" | "ctrTitle") {
                            title = text.clone();
                        }
                        shapes.push(json!({"name": name, "text": text}));
                    }
                    (title, shapes)
                })?
                .unwrap_or_default();
            let mut notes = String::new();
            let mut images = serde_json::Map::new();
            let mut layout = String::new();
            for (target, ty) in srels.values() {
                if ty.ends_with("/notesSlide") {
                    notes = pkg
                        .xml(target, limits, |d| {
                            // only the body placeholder holds the notes text; the slide image and number are separate
                            d.descendants()
                                .filter(|sp| sp.is_element() && sp.tag_name().name() == "sp")
                                .filter(|sp| {
                                    sp.descendants().any(|p| {
                                        p.is_element()
                                            && p.tag_name().name() == "ph"
                                            && p.attribute("type") == Some("body")
                                    })
                                })
                                .filter_map(|sp| child(sp, "txBody").map(paragraphs))
                                .collect::<Vec<_>>()
                                .join("\n")
                        })?
                        .unwrap_or_default();
                } else if ty.ends_with("/image") {
                    images.insert(target.clone(), Value::String(pkg.hash(target)?));
                } else if ty.ends_with("/slideLayout") {
                    layout = pkg
                        .xml(target, limits, |d| {
                            d.descendants()
                                .find(|n| n.is_element() && n.tag_name().name() == "cSld")
                                .and_then(|n| n.attribute("name"))
                                .unwrap_or("")
                                .to_string()
                        })?
                        .unwrap_or_default();
                }
            }
            slides.push(json!({"id": id, "title": shapes.0, "shapes": shapes.1, "notes": notes, "images": images, "layout": layout}));
        }
        Ok(json!({"slides": slides}))
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let mut cs = ChangeSet::new("pptx", 1, opts);
        let list = |c: &Canonical| c["slides"].as_array().cloned().unwrap_or_default();
        let (la, lb) = (list(a), list(b));
        let id = |s: &Value| s["id"].as_str().unwrap_or("").to_string();
        let (ia, ib): (Vec<String>, Vec<String>) =
            (la.iter().map(id).collect(), lb.iter().map(id).collect());
        let label = |s: &Value| {
            Some(s["title"].as_str().unwrap_or("").to_string()).filter(|t| !t.is_empty())
        };
        for (i, s) in la.iter().enumerate().filter(|(_, s)| !ib.contains(&id(s))) {
            let mut c = Change::new(Op::Remove, "slide", format!("slide={}", i + 1));
            c.label = label(s);
            cs.push(c);
        }
        for (j, s) in lb.iter().enumerate().filter(|(_, s)| !ia.contains(&id(s))) {
            let mut c = Change::new(Op::Add, "slide", format!("slide={}", j + 1));
            c.label = label(s);
            cs.push(c);
        }
        for (sid, from, to) in moves(&ia, &ib) {
            let mut c = Change::new(Op::Move, "slide", format!("slide={}->{}", from + 1, to + 1));
            c.label = lb.iter().find(|s| id(s) == sid).and_then(label);
            cs.push(c);
        }
        for (j, sb) in lb.iter().enumerate() {
            let Some(sa) = la.iter().find(|s| id(s) == id(sb)) else {
                continue;
            };
            let loc = format!("slide={}", j + 1);
            let text_change = |kind: &str, loc: String, x: &str, y: &str, cs: &mut ChangeSet| {
                let mut c = Change::new(Op::Modify, kind, loc).before(x).after(y);
                c.inline = word_inline(x, y);
                cs.push(c);
            };
            if sa["title"] != sb["title"] {
                text_change(
                    "slide_title",
                    loc.clone(),
                    sa["title"].as_str().unwrap_or(""),
                    sb["title"].as_str().unwrap_or(""),
                    &mut cs,
                );
            }
            let shapes = |s: &Value| s["shapes"].as_array().cloned().unwrap_or_default();
            let (xa, xb) = (shapes(sa), shapes(sb));
            let is_title = |s: &Value, t: &Value| s["text"] == *t;
            for y in &xb {
                let name = y["name"].as_str().unwrap_or("");
                match xa.iter().find(|x| x["name"] == y["name"]) {
                    Some(x) if x["text"] != y["text"] => {
                        // a title edit is already reported as slide_title
                        if !(is_title(x, &sa["title"])
                            && is_title(y, &sb["title"])
                            && sa["title"] != sb["title"])
                        {
                            text_change(
                                "text",
                                format!("{loc},shape={name}"),
                                x["text"].as_str().unwrap_or(""),
                                y["text"].as_str().unwrap_or(""),
                                &mut cs,
                            );
                        }
                    }
                    None => cs.push(
                        Change::new(Op::Add, "shape", format!("{loc},shape={name}"))
                            .after(y["text"].as_str().unwrap_or("")),
                    ),
                    _ => {}
                }
            }
            for x in xa
                .iter()
                .filter(|x| !xb.iter().any(|y| y["name"] == x["name"]))
            {
                cs.push(
                    Change::new(
                        Op::Remove,
                        "shape",
                        format!("{loc},shape={}", x["name"].as_str().unwrap_or("")),
                    )
                    .before(x["text"].as_str().unwrap_or("")),
                );
            }
            if sa["notes"] != sb["notes"] {
                text_change(
                    "notes",
                    format!("{loc},notes"),
                    sa["notes"].as_str().unwrap_or(""),
                    sb["notes"].as_str().unwrap_or(""),
                    &mut cs,
                );
            }
            if sa["layout"] != sb["layout"] {
                cs.push(
                    Change::new(Op::Modify, "layout", loc.clone())
                        .before(sa["layout"].as_str().unwrap_or(""))
                        .after(sb["layout"].as_str().unwrap_or("")),
                );
            }
            diff_parts(
                "image",
                &format!("{loc},"),
                &sa["images"],
                &sb["images"],
                &mut cs,
            );
        }
        Ok(cs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, Value> {
        BTreeMap::from([(
            "slides".to_string(),
            json!(c["slides"].as_array().map_or(0, Vec::len)),
        )])
    }
}
