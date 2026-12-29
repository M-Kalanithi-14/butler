//! SPEC-011 FR-4: what Alfred's page "Shared folders" relies on in the engine.
use butler_core::Repo;
use std::fs;
use std::path::Path;

fn repo(d: &Path) -> Repo {
    let (r, _) = Repo::init(d).unwrap();
    r.config_set("user.name", "T", false).unwrap();
    r
}

fn save(d: &Path, r: &Repo, name: &str, text: &str) {
    fs::write(d.join(name), text).unwrap();
    r.commit(name, false, &[]).unwrap();
}

#[test]
fn a_project_is_never_a_shared_folder() {
    let t = tempfile::tempdir().unwrap();
    let (p, other) = (t.path().join("p"), t.path().join("other"));
    let r = repo(&p);
    repo(&other);
    fs::create_dir(p.join("inner")).unwrap();
    for (f, word) in [
        (p.clone(), "this project"),
        (p.join("inner"), "this project"),
        (p.join("not-yet"), "this project"),
        (other, "Butler project"),
    ] {
        let e = r.remote_add("s", &f).unwrap_err().to_string();
        assert!(e.contains(word), "{f:?}: {e}");
        assert!(r.remotes().unwrap().is_empty(), "{f:?} was added");
    }
    r.remote_add("s", &t.path().join("shared")).unwrap();
}

#[test]
fn send_counts_versions_and_get_says_what_it_brought() {
    let t = tempfile::tempdir().unwrap();
    let (pa, pb, shared) = (
        t.path().join("a"),
        t.path().join("b"),
        t.path().join("shared"),
    );
    let a = repo(&pa);
    save(&pa, &a, "x.txt", "1\n");
    save(&pa, &a, "y.txt", "2\n");
    a.remote_add("s", &shared).unwrap();
    assert_eq!(a.push(None, None).unwrap().versions_sent, 2);
    assert_eq!(a.push(None, None).unwrap().versions_sent, 0);
    let (b, got, _) = Repo::clone_from(&shared, &pb).unwrap();
    assert_eq!(got.tips_brought, 1);
    assert!(!b.remote_newer(None).unwrap());
    save(&pa, &a, "z.txt", "3\n");
    a.push(None, None).unwrap();
    assert!(b.remote_newer(None).unwrap(), "A sent a version B lacks");
    assert!(!a.remote_newer(None).unwrap());
    assert_eq!(b.pull(None).unwrap().tips_brought, 1);
    assert!(!b.remote_newer(None).unwrap());
    assert_eq!(b.pull(None).unwrap().tips_brought, 0);
}
