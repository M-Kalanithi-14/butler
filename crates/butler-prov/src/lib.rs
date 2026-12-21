//! Provenance capture for `butler run` and the PROV-O / RO-Crate exports (SPEC §13.5, M8).
use butler_types::{Error, ProvRecord, Result};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

// ---- capture ----------------------------------------------------------------

/// Environment variables worth recording. `PATH` is left out on purpose.
const ENV_ALLOW: &[&str] = &["CONDA_DEFAULT_ENV", "VIRTUAL_ENV", "PYTHONHASHSEED"];

pub struct RunInfo {
    pub exit_code: i32,
    pub started: i64,
    pub ended: i64,
    pub env: BTreeMap<String, String>,
    pub tool_versions: BTreeMap<String, String>,
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// First line of `<tool> --version`, for tools we know how to ask.
fn tool_version(argv0: &str) -> Option<(String, String)> {
    let stem = Path::new(argv0)
        .file_stem()?
        .to_string_lossy()
        .to_lowercase();
    let flag = match stem.as_str() {
        "python" | "python3" | "py" | "node" | "rustc" | "cargo" | "julia" | "rscript" | "ruby"
        | "perl" => "--version",
        "java" => "-version",
        _ => return None,
    };
    let o = Command::new(argv0).arg(flag).output().ok()?;
    let text = [o.stdout, o.stderr].concat();
    let line = String::from_utf8_lossy(&text)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())?
        .to_string();
    Some((stem, line))
}

/// Run a command with the terminal attached (no shell unless `shell`) and record how it went.
pub fn run(argv: &[String], shell: bool, cwd: &Path) -> Result<RunInfo> {
    let first = argv.first().ok_or_else(|| {
        Error::User("no command given; example: butler run -- python make_fig.py".into())
    })?;
    let tool_versions = tool_version(first).into_iter().collect();
    let env = ENV_ALLOW
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v)))
        .collect();
    let mut c = if shell {
        let line = argv.join(" ");
        let mut c = Command::new(if cfg!(windows) { "cmd" } else { "sh" });
        c.args([if cfg!(windows) { "/C" } else { "-c" }, &line]);
        c
    } else {
        let mut c = Command::new(first);
        c.args(&argv[1..]);
        c
    };
    let started = now();
    let st = c.current_dir(cwd).status().map_err(|e| {
        Error::User(format!(
            "cannot start '{first}': {e}; check the command name and PATH"
        ))
    })?;
    Ok(RunInfo {
        exit_code: st.code().unwrap_or(-1),
        started,
        ended: now(),
        env,
        tool_versions,
    })
}

// ---- RDF model ----------------------------------------------------------------

pub enum Obj {
    Iri(String),
    Str(String),
    DateTime(String),
    Int(i64),
}

pub struct Triple {
    pub s: String,
    /// Prefixed name such as `prov:used`, or `a`.
    pub p: &'static str,
    pub o: Obj,
}

/// One recorded run, with who made it.
pub struct Run<'a> {
    pub commit: String,
    pub agent: String,
    pub agent_name: String,
    pub rec: &'a ProvRecord,
}

fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn iso(t: i64) -> String {
    jiff::Timestamp::from_second(t).map_or_else(|_| t.to_string(), |t| t.to_string())
}

fn file_iri(path: &str, hash: &str) -> String {
    format!(
        "urn:butler:file/{}@{}",
        pct(path),
        &hash[..32.min(hash.len())]
    )
}

pub fn triples(runs: &[Run]) -> Vec<Triple> {
    let mut v = vec![];
    let t = |v: &mut Vec<Triple>, s: &str, p: &'static str, o: Obj| {
        v.push(Triple {
            s: s.to_string(),
            p,
            o,
        })
    };
    for r in runs {
        let (act, agent) = (
            format!("urn:butler:run/{}", r.commit),
            format!("urn:butler:agent/{}", r.agent),
        );
        t(&mut v, &act, "a", Obj::Iri("prov:Activity".into()));
        t(
            &mut v,
            &act,
            "prov:startedAtTime",
            Obj::DateTime(iso(r.rec.started)),
        );
        t(
            &mut v,
            &act,
            "prov:endedAtTime",
            Obj::DateTime(iso(r.rec.ended)),
        );
        t(
            &mut v,
            &act,
            "prov:wasAssociatedWith",
            Obj::Iri(agent.clone()),
        );
        t(
            &mut v,
            &act,
            "butler:command",
            Obj::Str(r.rec.command.join(" ")),
        );
        t(
            &mut v,
            &act,
            "butler:exitCode",
            Obj::Int(r.rec.exit_code.into()),
        );
        t(
            &mut v,
            &act,
            "butler:workingDirectory",
            Obj::Str(r.rec.cwd.clone()),
        );
        t(&mut v, &agent, "a", Obj::Iri("prov:Agent".into()));
        t(
            &mut v,
            &agent,
            "butler:name",
            Obj::Str(r.agent_name.clone()),
        );
        for i in &r.rec.inputs {
            let e = file_iri(&i.path, &i.content_hash.to_hex());
            t(&mut v, &e, "a", Obj::Iri("prov:Entity".into()));
            t(&mut v, &e, "butler:path", Obj::Str(i.path.clone()));
            t(&mut v, &act, "prov:used", Obj::Iri(e));
        }
        for o in &r.rec.outputs {
            let e = file_iri(&o.path, &o.content_hash.to_hex());
            t(&mut v, &e, "a", Obj::Iri("prov:Entity".into()));
            t(&mut v, &e, "butler:path", Obj::Str(o.path.clone()));
            t(&mut v, &e, "prov:wasGeneratedBy", Obj::Iri(act.clone()));
            t(&mut v, &e, "prov:wasAttributedTo", Obj::Iri(agent.clone()));
        }
    }
    v
}

const CONTEXT: [(&str, &str); 4] = [
    ("prov", "http://www.w3.org/ns/prov#"),
    ("xsd", "http://www.w3.org/2001/XMLSchema#"),
    ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
    ("butler", "urn:butler:vocab:"),
];

pub fn jsonld(tr: &[Triple]) -> Value {
    let mut order: Vec<&str> = vec![];
    let mut nodes: BTreeMap<&str, Map<String, Value>> = BTreeMap::new();
    for t in tr {
        if !nodes.contains_key(t.s.as_str()) {
            order.push(&t.s);
            nodes.insert(&t.s, Map::from_iter([("@id".to_string(), json!(t.s))]));
        }
        let n = nodes.get_mut(t.s.as_str()).expect("inserted above");
        let val = match &t.o {
            Obj::Iri(i) => json!({"@id": i}),
            Obj::Str(s) => json!(s),
            Obj::DateTime(d) => json!({"@value": d, "@type": "xsd:dateTime"}),
            Obj::Int(i) => json!(i),
        };
        let key = if t.p == "a" { "@type" } else { t.p };
        let val = if t.p == "a" {
            json!(match &t.o {
                Obj::Iri(i) => i.clone(),
                _ => String::new(),
            })
        } else {
            val
        };
        match n.get_mut(key) {
            None => {
                n.insert(key.to_string(), val);
            }
            Some(Value::Array(a)) => {
                if !a.contains(&val) {
                    a.push(val);
                }
            }
            Some(old) => {
                if *old != val {
                    *old = json!([old.clone(), val]);
                }
            }
        }
    }
    let ctx: Map<String, Value> = CONTEXT
        .iter()
        .map(|(k, v)| (k.to_string(), json!(v)))
        .collect();
    json!({"@context": ctx, "@graph": order.iter().filter_map(|k| nodes.remove(k)).map(Value::Object).collect::<Vec<_>>()})
}

fn ttl_str(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    )
}

pub fn turtle(tr: &[Triple]) -> String {
    let mut out: String = CONTEXT
        .iter()
        .map(|(k, v)| format!("@prefix {k}: <{v}> .\n"))
        .collect();
    let mut order: Vec<&str> = vec![];
    for t in tr {
        if !order.contains(&t.s.as_str()) {
            order.push(&t.s);
        }
    }
    for s in order {
        out.push_str(&format!("\n<{s}>"));
        let mut first = true;
        let mut done: Vec<String> = vec![];
        for t in tr.iter().filter(|t| t.s == s) {
            let o = match &t.o {
                Obj::Iri(i) if i.starts_with("prov:") => i.clone(),
                Obj::Iri(i) => format!("<{i}>"),
                Obj::Str(x) => ttl_str(x),
                Obj::DateTime(d) => format!("\"{d}\"^^xsd:dateTime"),
                Obj::Int(i) => i.to_string(),
            };
            let line = format!("{} {o}", t.p);
            if done.contains(&line) {
                continue;
            }
            out.push_str(if first { " " } else { " ;\n    " });
            out.push_str(&line);
            done.push(line);
            first = false;
        }
        out.push_str(" .\n");
    }
    out
}

// ---- RO-Crate 1.1 --------------------------------------------------------------

pub struct CrateFile {
    pub path: String,
    pub size: u64,
}

fn mime(path: &str) -> Option<&'static str> {
    Some(match path.rsplit('.').next()?.to_lowercase().as_str() {
        "csv" => "text/csv",
        "txt" | "md" => "text/plain",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "pdf" => "application/pdf",
        "py" => "text/x-python",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => return None,
    })
}

/// `ro-crate-metadata.json` content for a folder that holds `files` (SPEC §14 M8 A3).
pub fn rocrate(name: &str, files: &[CrateFile], runs: &[Run], published: i64) -> Value {
    let id_of = |p: &str| pct(p);
    let in_crate = |p: &str| files.iter().any(|f| f.path == p);
    let mut g: Vec<Value> = vec![
        json!({"@id": "ro-crate-metadata.json", "@type": "CreativeWork",
               "conformsTo": {"@id": "https://w3id.org/ro/crate/1.1"}, "about": {"@id": "./"}}),
        json!({"@id": "./", "@type": "Dataset", "name": name,
               "description": format!("Files of {name} exported from a Butler repository"),
               "datePublished": iso(published), "license": {"@id": "#license"},
               "hasPart": files.iter().map(|f| json!({"@id": id_of(&f.path)})).collect::<Vec<_>>()}),
        json!({"@id": "#license", "@type": "CreativeWork", "name": "Not specified; all rights reserved by the authors"}),
    ];
    for f in files {
        let mut e = json!({"@id": id_of(&f.path), "@type": "File", "name": f.path, "contentSize": f.size.to_string()});
        if let Some(m) = mime(&f.path) {
            e["encodingFormat"] = json!(m);
        }
        g.push(e);
    }
    for r in runs {
        let refs = |v: &[butler_types::PathVersion]| {
            v.iter()
                .filter(|p| in_crate(&p.path))
                .map(|p| json!({"@id": id_of(&p.path)}))
                .collect::<Vec<_>>()
        };
        g.push(json!({"@id": format!("#run-{}", &r.commit[..12.min(r.commit.len())]), "@type": "CreateAction",
                      "name": format!("run: {}", r.rec.command.join(" ")),
                      "startTime": iso(r.rec.started), "endTime": iso(r.rec.ended),
                      "actionStatus": {"@id": if r.rec.exit_code == 0 { "http://schema.org/CompletedActionStatus" } else { "http://schema.org/FailedActionStatus" }},
                      "agent": {"@id": format!("#agent-{}", r.agent)},
                      "object": refs(&r.rec.inputs), "result": refs(&r.rec.outputs)}));
        g.push(
            json!({"@id": format!("#agent-{}", r.agent), "@type": "Person", "name": r.agent_name}),
        );
    }
    json!({"@context": "https://w3id.org/ro/crate/1.1/context", "@graph": g})
}

#[cfg(test)]
mod tests {
    use super::*;
    use butler_types::{ObjectId, PathVersion};

    fn rec() -> ProvRecord {
        let pv = |p: &str| PathVersion {
            path: p.into(),
            content_hash: ObjectId::of("x", p.as_bytes()),
            size: 3,
        };
        ProvRecord {
            v: 1,
            command: vec!["python".into(), "a b.py".into()],
            cwd: ".".into(),
            exit_code: 0,
            started: 1_700_000_000,
            ended: 1_700_000_005,
            inputs: vec![pv("in.csv")],
            outputs: vec![pv("out dir/fig.png")],
            env: BTreeMap::new(),
            tool_versions: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }

    #[test]
    fn prov_jsonld_and_turtle_have_the_core_terms() {
        let r = rec();
        let runs = [Run {
            commit: "c".repeat(64),
            agent: "d".repeat(32),
            agent_name: "T".into(),
            rec: &r,
        }];
        let tr = triples(&runs);
        let j = jsonld(&tr).to_string();
        for k in [
            "prov:Activity",
            "prov:Entity",
            "prov:wasGeneratedBy",
            "prov:used",
            "out%20dir/fig.png",
        ] {
            assert!(j.contains(k), "{k} missing in {j}");
        }
        let t = turtle(&tr);
        assert!(
            t.contains("prov:wasGeneratedBy <urn:butler:run/") && t.contains("a prov:Activity"),
            "{t}"
        );
    }

    #[test]
    fn crate_lists_every_file() {
        let r = rec();
        let files = [
            CrateFile {
                path: "in.csv".into(),
                size: 3,
            },
            CrateFile {
                path: "out dir/fig.png".into(),
                size: 9,
            },
        ];
        let c = rocrate(
            "demo",
            &files,
            &[Run {
                commit: "c".repeat(64),
                agent: "d".repeat(32),
                agent_name: "T".into(),
                rec: &r,
            }],
            1_700_000_000,
        );
        let g = c["@graph"].as_array().unwrap();
        assert!(g
            .iter()
            .any(|e| e["@id"] == "./" && e["@type"] == "Dataset"));
        assert!(g
            .iter()
            .any(|e| e["@id"] == "out%20dir/fig.png" && e["@type"] == "File"));
        assert!(g.iter().any(|e| e["@type"] == "CreateAction"));
    }
}
