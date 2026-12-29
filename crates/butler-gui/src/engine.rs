//! The autosave engine of Alfred (SPEC-004 FR-19): the same engine as `butler watch`, run on its own thread for the
//! one folder that is open. The thread opens the repository itself and keeps its own path, so it never writes into
//! another folder; it is stopped when another folder is opened or the switch is turned off, and it ends with the
//! process. A second program that holds the engine lock (`butler watch`, another Alfred) is named in the status and
//! the thread takes over when the lock is free.
use butler_core::Repo;
use butler_types::Error;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What the status text says. `state`: `off`, `starting`, `idle`, `waiting` (changes seen, waiting for a pause),
/// `office` (a file is open in Office; `detail` names it), `stopped` (the folder waits to be put back), `busy` (another program saves this folder; `detail`
/// names it), `failed` (`detail` is the reason; the thread tries again). `saved_at` is the Unix time of the last
/// autosave made here (0: none yet).
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Status {
    pub state: String,
    pub detail: String,
    pub saved_at: i64,
}

struct Running {
    repo: PathBuf,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<Status>>,
    join: JoinHandle<()>,
}

/// Holds the engine thread of the folder that is open. One per process; tests make their own.
pub struct Autosaver {
    cur: Mutex<Option<Running>>,
}

/// The engine of this process, used by the `autosave_*` requests.
pub static ALFRED: Autosaver = Autosaver::new();

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Sleep up to `total`, in short steps, and return early when `stop` is set.
fn nap(stop: &AtomicBool, total: Duration) {
    let end = std::time::Instant::now() + total;
    while !stop.load(Ordering::Relaxed) && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The program named in "autosave is already running for this folder (butler watch (process 12))".
fn holder(msg: &str) -> String {
    match (msg.find(" ("), msg.rfind(')')) {
        (Some(a), Some(b)) if a + 2 < b => msg[a + 2..b].to_string(),
        _ => String::new(),
    }
}

fn run(
    repo: PathBuf,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<Status>>,
    prev: Option<JoinHandle<()>>,
    (quiet, poll): (Duration, Duration),
) {
    let set = |state: &str, detail: String, saved: Option<i64>| {
        let mut s = status.lock().unwrap_or_else(PoisonError::into_inner);
        s.state = state.into();
        s.detail = detail;
        if let Some(t) = saved {
            s.saved_at = t;
        }
    };
    if let Some(p) = prev {
        let _ = p.join(); // the engine of the same folder before this one lets go of its lock first
    }
    while !stop.load(Ordering::Relaxed) {
        set("starting", String::new(), None);
        match Repo::open(&repo).and_then(|r| {
            let engine = r.engine("Alfred")?;
            set("idle", String::new(), None);
            engine.watch(quiet, poll, &stop, &mut |m: String| {
                if m.starts_with("autosaved [") {
                    set("idle", String::new(), Some(now()));
                } else if m.starts_with("changed:") {
                    set("waiting", String::new(), None);
                } else if let Some(f) = m.strip_prefix("waiting: ") {
                    set(
                        "office",
                        f.trim_end_matches(" is open in Office").into(),
                        None,
                    );
                } else if let Some(e) = m.strip_prefix("autosave failed: ") {
                    // a stopped change waits to be put back: not a failure; the engine goes on by itself after that
                    if r.unfinished().is_some() {
                        set("stopped", String::new(), None);
                    } else {
                        set("failed", e.into(), None);
                    }
                } else {
                    set("idle", String::new(), None);
                }
            })
        }) {
            Ok(()) => {}
            Err(Error::Policy(_)) => break, // clinical profile: autosave is off, nothing to retry
            Err(Error::User(m)) if m.contains("already running") => set("busy", holder(&m), None),
            Err(e) => set("failed", e.to_string(), None),
        }
        nap(&stop, Duration::from_secs(3));
    }
    set("off", String::new(), None);
}

impl Autosaver {
    pub const fn new() -> Self {
        Self {
            cur: Mutex::new(None),
        }
    }

    /// Run the engine for `repo` (and for no other folder). Does not wait: the thread starts or takes over by itself.
    pub fn start(&self, repo: &Path, quiet: Duration, poll: Duration) {
        let mut cur = self.cur.lock().unwrap_or_else(PoisonError::into_inner);
        let prev = match cur.take() {
            Some(p)
                if super::plain(&p.repo) == super::plain(repo)
                    && !p.stop.load(Ordering::Relaxed)
                    && !p.join.is_finished() =>
            {
                *cur = Some(p);
                return; // already running here
            }
            Some(p) => {
                p.stop.store(true, Ordering::Relaxed);
                Some(p.join) // the new thread waits for it, so its own lock is never seen as another program's
            }
            None => None,
        };
        let (stop, status) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(Mutex::new(Status {
                state: "starting".into(),
                ..Status::default()
            })),
        );
        let (r, s, st) = (repo.to_path_buf(), stop.clone(), status.clone());
        let join = std::thread::spawn(move || run(r, s, st, prev, (quiet, poll)));
        *cur = Some(Running {
            repo: repo.to_path_buf(),
            stop,
            status,
            join,
        });
    }

    /// Stop the engine, whatever folder it runs for (the thread ends within a poll; nothing waits for it here).
    pub fn stop(&self) {
        if let Some(p) = &*self.cur.lock().unwrap_or_else(PoisonError::into_inner) {
            p.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Stop the engine and wait for its thread, at most `wait` (before the process ends for an update).
    /// Returns the folder it ran for, so the caller can start it again if the update fails.
    pub fn stop_and_wait(&self, wait: Duration) -> Option<PathBuf> {
        let running = self
            .cur
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let p = running?;
        p.stop.store(true, Ordering::Relaxed);
        let end = std::time::Instant::now() + wait;
        while !p.join.is_finished() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        Some(p.repo)
    }

    /// The folder the engine is set to run for now; `None` when it was stopped or never started.
    pub fn folder(&self) -> Option<PathBuf> {
        let cur = self.cur.lock().unwrap_or_else(PoisonError::into_inner);
        cur.as_ref()
            .filter(|p| !p.stop.load(Ordering::Relaxed))
            .map(|p| p.repo.clone())
    }

    /// The status for `repo`; `off` when the engine runs for no folder or another one.
    pub fn status(&self, repo: &Path) -> Status {
        let cur = self.cur.lock().unwrap_or_else(PoisonError::into_inner);
        match &*cur {
            Some(p)
                if super::plain(&p.repo) == super::plain(repo)
                    && !p.stop.load(Ordering::Relaxed) =>
            {
                p.status
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
            }
            _ => Status {
                state: "off".into(),
                ..Status::default()
            },
        }
    }
}

impl Default for Autosaver {
    fn default() -> Self {
        Self::new()
    }
}
