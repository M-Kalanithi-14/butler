//! Test helper for the window tests: `make_autosaves <folder> <n>` makes `n` autosaves of an existing Butler folder
//! by changing `autosave-demo.txt` each time (the same call the engine makes).
use butler_core::Repo;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, n) = (&a[1], a[2].parse::<usize>().expect("n"));
    let r = Repo::open(std::path::Path::new(dir)).expect("open");
    for i in 0..n {
        std::fs::write(
            std::path::Path::new(dir).join("autosave-demo.txt"),
            format!("draft {i}\n"),
        )
        .unwrap();
        r.autosave().expect("autosave");
    }
}
