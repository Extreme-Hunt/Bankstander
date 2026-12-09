//! Fixtures shared by the unit tests: the osrs-formats u0 files and a session that
//! holds some of them.

use crate::session::Session;
use osrs_sync::{AccountId, FileKind, Layout, MemFs, Place, SaveTarget};

pub const PREFS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat");
pub const SWAPS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swaps_u0.dat");
pub const SWAPS_ALT: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swapsalt_u0.dat");

/// The phone's u0 fixture account, opened with only `files` in its game folder.
pub fn session_with(files: &[(FileKind, &[u8])]) -> Session {
    let fs = MemFs::new();
    let l = Layout::android_default();
    let a = AccountId::fixture(Place::U0);
    let base = a.base(&l).unwrap();
    for (k, bytes) in files {
        fs.put(&base.join(k.file_name()).to_string_lossy().replace('\\', "/"), bytes);
    }
    Session::load(&fs, &l, SaveTarget::Game(a))
}

/// Calls `done` until it says yes, briefly yielding between calls (background work runs
/// on real threads); panics, naming `what`, only after 10 s.
pub fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// A gate a test's stand-in for a slow download waits at until the test opens it, so
/// "still running" is a state the test controls rather than a race against a timer.
pub struct Gate {
    open: std::sync::Mutex<bool>,
    changed: std::sync::Condvar,
}

impl Gate {
    pub const fn new() -> Gate {
        Gate { open: std::sync::Mutex::new(false), changed: std::sync::Condvar::new() }
    }

    /// Waits until the gate is open (at most 10 s, so a test that never opens it fails
    /// rather than hangs).
    pub fn pass(&self) {
        let open = self.open.lock().unwrap();
        let (open, _) = self.changed.wait_timeout_while(open, std::time::Duration::from_secs(10), |o| !*o).unwrap();
        assert!(*open, "the gate was never opened");
    }

    pub fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.changed.notify_all();
    }
}
