//! Fixtures shared by the unit tests: the osrs-formats u0 files and a session that
//! holds some of them.

use crate::session::Session;
use osrs_sync::{AccountId, FileKind, Fs, Layout, MemFs, Place, Report, SaveTarget};

pub const PREFS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat");
pub const SWAPS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swaps_u0.dat");
pub const SWAPS_ALT: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swapsalt_u0.dat");

/// How the app shows the time of the backup at `path`, `<set folder>/<file name>` (in the
/// device's zone).
pub fn backup_time(path: &str) -> String {
    crate::controller::when_stamp(osrs_sync::parse_backup_path(std::path::Path::new(path)).expect("a backup path").1, chrono::Utc::now(), &chrono::Local, false)
}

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

/// Every account on the phone (u0 and u10) pulled into its copy with `pull_account`, in
/// one report: the setup of tests that need copies and sync records, as a Copy's first
/// step makes them (a save makes only those of the kinds it writes).
pub fn pull_every(fs: &dyn Fs, l: &Layout, at: chrono::DateTime<chrono::Utc>) -> Report {
    let mut rep = Report::default();
    for a in osrs_sync::discover(fs, l).accounts.into_iter().filter(|a| a.place.is_phone()) {
        rep.append(osrs_sync::pull_account(fs, l, &a, at).expect("a discovered account"));
    }
    rep
}

/// Calls `done` until it says yes, briefly yielding between calls (background work runs
/// on real threads); panics, naming `what`, only after 30 s.
pub fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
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

/// An edit to `s`'s preferences2 in `area`, through [`Session::commit`] as the screens
/// make it (undoable, counted, a new revision).
pub fn edit_prefs(s: &mut Session, area: crate::session::Area, f: impl FnOnce(&mut osrs_formats::Prefs)) {
    s.commit(area, |_, p: &mut osrs_formats::Prefs| {
        f(p);
        Ok::<_, std::convert::Infallible>(None)
    })
    .unwrap();
}

/// An edit to `s`'s entryswaps (`alt`: entryswapsalt), through [`Session::commit`].
pub fn edit_swaps(s: &mut Session, alt: bool, f: impl FnOnce(&mut osrs_formats::SwapFile)) {
    let area = if alt { crate::session::Area::ShiftSwaps } else { crate::session::Area::Swaps };
    s.commit(area, |_, sw: &mut osrs_formats::SwapFile| {
        f(sw);
        Ok::<_, std::convert::Infallible>(None)
    })
    .unwrap();
}

/// An unsaved edit to `s`'s preferences2 with no undo step, as a draft put back leaves
/// it (`Session::apply_edits`): for layouts measured with Save alone in the session bar.
pub fn unsaved_prefs_edit(s: &mut Session, area: crate::session::Area, f: impl FnOnce(&mut osrs_formats::Prefs)) {
    let mut edited = s.clone();
    edit_prefs(&mut edited, area, f);
    let files = edited.encode().unwrap();
    assert!(s.apply_edits(files.iter().map(|(k, b)| (*k, b.as_slice()))).is_empty());
}

/// The folder a review-PNG test (the ignored wgpu `*screenshots` tests) writes `group`'s
/// PNGs to: `.superpowers/shots/<group>` at the repo root, created if missing. Git-ignored
/// by the tracked root `.gitignore`: the PNGs show game art and are never committed.
pub fn review_png_dir(group: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.superpowers/shots").join(group);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    dir
}

#[test]
fn review_png_dir_is_created_under_shots() {
    let dir = review_png_dir("t");
    assert!(dir.ends_with(".superpowers/shots/t"), "{}", dir.display());
    assert!(dir.is_dir());
    let _ = std::fs::remove_dir(&dir);
}

/// The shots are ignored by the tracked root `.gitignore` itself, not only by an
/// untracked `.superpowers/.gitignore` a fresh clone doesn't have (U10). Skipped (said
/// on stderr) without git.
#[test]
fn shot_folder_is_git_ignored() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let Ok(out) = std::process::Command::new("git").current_dir(&root).args(["check-ignore", "-v", ".superpowers/shots/x.png"]).output() else {
        eprintln!("shot_folder_is_git_ignored: no git; not run");
        return;
    };
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "not ignored: {said}");
    assert!(said.starts_with(".gitignore:"), "ignored by {said}, not the tracked root .gitignore");
}
