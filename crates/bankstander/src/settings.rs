//! The app's own settings: the Display settings, the file versions to edit anyway
//! (`versions`) and the account opened live last. They are kept with every other user
//! setting in the sync folder's `settings.txt` (`osrs_sync::settings`, whose `Doc` reads
//! and writes it the same tolerant way in every build), so they survive a cleared cache
//! and a reinstall. The ones that differ per device (the Display settings and the
//! account opened last) have [`DEVICE`] before their key: the sync folder is shared by
//! the phone and the PC.
//!
//! [`Prefs`] holds them as the app uses them: as last read, with this run's own changes
//! on top, which the [`Writer`] writes on its own thread. On the desktop before a sync
//! folder is chosen they are kept in the app's own settings folder ([`dir_for`]), and
//! move into the sync folder's file once one is (the keys it lacks). The phone, which
//! reads the sync folder's file only with root after the first frame, starts with a
//! start-up copy of its Display settings ([`LocalPaths::start`]), kept after every read
//! and write of that file and never written into it.
//!
//! A later build's new value of a key this build knows (`ui_scale=175`, a new `font=`)
//! reads as that key's default here; only a change of that setting writes over it.
//!
//! Nothing here draws: the types are plain data, which the UI shows and edits.
// Clippy 1.100.1 false positive: it flags this module's test `thread_local!`, whose
// initializer is already `const { … }` (lint attributes on the macro call are ignored).
#![cfg_attr(test, allow(clippy::missing_const_for_thread_local))]

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use osrs_sync::settings::Doc;
use osrs_sync::{AccountId, Fs};

use crate::controller::FsMaker;

/// Before the key of a setting that is this device kind's own.
pub(crate) const DEVICE: &str = if cfg!(target_os = "android") { "phone." } else { "pc." };

/// The account opened live last (this device's).
const LAST_ACCOUNT: &str = "last_account";

/// The app's own settings folder, in its private storage, beside the drafts (see
/// `drafts::dir_for`): beside the app's own `…/cache` folder (desktop:
/// `%LOCALAPPDATA%\bankstander\settings`), or inside any other cache folder (the desktop's
/// fallback in the temp folder); on Android `<app data>/no_backup/settings`. It holds the
/// desktop's settings while no sync folder is chosen.
pub(crate) fn dir_for(cache_dir: &Path) -> PathBuf {
    dir_on(cache_dir, cfg!(target_os = "android"))
}

/// [`dir_for`] for `android` or not.
fn dir_on(cache_dir: &Path, android: bool) -> PathBuf {
    match (cache_dir.file_name().is_some_and(|n| n == "cache"), android) {
        (true, true) => cache_dir.with_file_name("no_backup").join("settings"),
        (true, false) => cache_dir.with_file_name("settings"),
        (false, _) => cache_dir.join("settings"),
    }
}

/// "Interface size" steps, in percent. 110 % is the step a 360 or 384 dp phone has room
/// for (see `layout::MIN_SCALED_WIDTH`).
pub const UI_SCALES: [u16; 5] = [100, 110, 125, 150, 200];

/// Settings > Display > "Font": the RuneScape faces (the default) or Noto Sans for every
/// text. Android's native text fields keep the system font either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontChoice {
    #[default]
    RuneScape,
    NotoSans,
}

/// The herb labels' length: RuneLite's short or medium name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelLength {
    Short,
    Medium,
}

/// "Hold before dragging (ms)" (Settings > Display): how long a touch on a draggable must
/// be held still before a move drags it rather than scrolling, 0 to [`DragHold::MAX_MS`]
/// milliseconds. At 0 a move past the touch slop drags at once (a swipe that starts off
/// the draggables still scrolls). A mouse never waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragHold(u16);

impl Default for DragHold {
    /// [`DragHold::DEFAULT_MS`].
    fn default() -> Self {
        DragHold(Self::DEFAULT_MS)
    }
}

impl DragHold {
    pub const MAX_MS: u16 = 1000;
    /// The default hold: how long a touch is held still before it may drag what it is on
    /// (see `widgets::drag_gesture`); a move before that scrolls.
    pub const DEFAULT_MS: u16 = 250;
    pub const OFF: DragHold = DragHold(0);

    /// `ms` if in range (0 to [`Self::MAX_MS`]).
    pub fn from_ms(ms: u16) -> Option<Self> {
        (ms <= Self::MAX_MS).then_some(DragHold(ms))
    }

    pub fn ms(self) -> u16 {
        self.0
    }

    pub fn secs(self) -> f64 {
        f64::from(self.0) / 1000.0
    }
}

/// Settings > Display: the herb labels on item slots, the holds before dragging, the
/// interface size and the font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DisplaySettings {
    pub seeds: bool,
    pub herbs: bool,
    pub grimy: bool,
    pub plants: bool,
    pub length: LabelLength,
    /// "Bank: hold before dragging" (bank items and tags), and "Swaps: …" (the swap
    /// chips). A file without them: the default.
    pub bank_drag_hold: DragHold,
    pub swaps_drag_hold: DragHold,
    /// "Interface size" in percent (one of [`UI_SCALES`]; one the screen has no room
    /// for is used as a smaller step, see `layout::fit_scale`), `None` until the user
    /// picks one (until then the default decided at start from the monitor, see
    /// `layout::auto_scale`).
    pub ui_scale: Option<u16>,
    /// "Font": the RuneScape faces (the default) or Noto Sans.
    pub font: FontChoice,
    /// The first start's offer to build the fonts and menus was answered (Build or Not
    /// now): it is never made again.
    pub build_offered: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        DisplaySettings { seeds: true, herbs: true, grimy: true, plants: true, length: LabelLength::Short, bank_drag_hold: DragHold::default(), swaps_drag_hold: DragHold::default(), ui_scale: None, font: FontChoice::RuneScape, build_offered: false }
    }
}

/// A change to the settings: keys and their new values (none takes the key out).
pub(crate) type Edits = Vec<(String, Vec<String>)>;

/// This device's key `name`.
fn key(name: &str) -> String {
    format!("{DEVICE}{name}")
}

/// The Display settings' keys (after [`DEVICE`]).
const DISPLAY_KEYS: [&str; 10] = ["seeds", "herbs", "grimy", "plants", "length", "bank_drag_hold", "swaps_drag_hold", "ui_scale", "font", "build_offered"];

impl DisplaySettings {
    /// This device's Display settings in `d`: a missing key, or one with a bad value, is
    /// that key's default; the others are read as they are.
    pub(crate) fn from_doc(d: &Doc) -> DisplaySettings {
        let mut s = DisplaySettings::default();
        for name in DISPLAY_KEYS {
            if let Some(v) = d.get(&key(name)) {
                s.read(name, v);
            }
        }
        s
    }

    /// Sets the setting `name` from `v`, if `v` is a value of it.
    fn read(&mut self, name: &str, v: &str) {
        let flag = |to: &mut bool| {
            if let Ok(b) = v.parse() {
                *to = b;
            }
        };
        match name {
            "seeds" => flag(&mut self.seeds),
            "herbs" => flag(&mut self.herbs),
            "grimy" => flag(&mut self.grimy),
            "plants" => flag(&mut self.plants),
            "length" => match v {
                "short" => self.length = LabelLength::Short,
                "medium" => self.length = LabelLength::Medium,
                _ => {}
            },
            "bank_drag_hold" | "swaps_drag_hold" => {
                // Milliseconds (past the range: the most there is); an earlier build
                // saved Off, Short or Long.
                let ms = match v {
                    "off" => Some(0),
                    "short" => Some(250),
                    "long" => Some(500),
                    n => n.parse::<u32>().ok().map(|n| n.min(u32::from(DragHold::MAX_MS)) as u16),
                };
                if let Some(h) = ms.and_then(DragHold::from_ms) {
                    *(if name == "bank_drag_hold" { &mut self.bank_drag_hold } else { &mut self.swaps_drag_hold }) = h;
                }
            }
            "font" => match v {
                "runescape" => self.font = FontChoice::RuneScape,
                "noto_sans" => self.font = FontChoice::NotoSans,
                _ => {}
            },
            "build_offered" => flag(&mut self.build_offered),
            "ui_scale" => self.ui_scale = v.parse::<u16>().ok().filter(|p| UI_SCALES.contains(p)),
            _ => {}
        }
    }

    /// The change from `before` to these settings: only the keys whose value differs (a
    /// key never changed is never written, so a value not yet read is never written over).
    pub(crate) fn changes_from(&self, before: &DisplaySettings) -> Edits {
        let was = before.edits();
        self.edits().into_iter().zip(was).filter(|(now, was)| now != was).map(|(now, _)| now).collect()
    }

    /// The change that saves these settings: every key, `ui_scale` only once picked.
    pub(crate) fn edits(&self) -> Edits {
        let length = if self.length == LabelLength::Short { "short" } else { "medium" };
        let font = if self.font == FontChoice::NotoSans { "noto_sans" } else { "runescape" };
        let values = [
            self.seeds.to_string(),
            self.herbs.to_string(),
            self.grimy.to_string(),
            self.plants.to_string(),
            length.to_string(),
            self.bank_drag_hold.ms().to_string(),
            self.swaps_drag_hold.ms().to_string(),
            self.ui_scale.map(|p| p.to_string()).unwrap_or_default(),
            font.to_string(),
            self.build_offered.to_string(),
        ];
        DISPLAY_KEYS.iter().zip(values).map(|(name, v)| (key(name), if v.is_empty() { Vec::new() } else { vec![v] })).collect()
    }
}

/// The account opened live last, as kept in `d` (this device's).
pub(crate) fn last_account(d: &Doc) -> Option<AccountId> {
    d.get(&key(LAST_ACCOUNT)).and_then(AccountId::from_key)
}

/// The change that keeps `a` as the account opened live last.
pub(crate) fn last_account_edit(a: &AccountId) -> Edits {
    vec![(key(LAST_ACCOUNT), vec![a.key()])]
}

/// Whether `k`'s values are a list both devices add to (the edit-version answers): a
/// write adds this device's values to the file's, never drops one.
fn is_shared_list(k: &str) -> bool {
    k.starts_with(crate::versions::KEY)
}

/// Sets `k` to `values` in `d`; a shared list ([`is_shared_list`]) keeps its values and
/// gains the others.
fn put<S: AsRef<str>>(d: &mut Doc, k: &str, values: &[S]) {
    if !is_shared_list(k) {
        d.set(k, values);
        return;
    }
    let mut all: Vec<String> = d.values(k).into_iter().map(str::to_string).collect();
    for v in values {
        if !all.iter().any(|a| a == v.as_ref()) {
            all.push(v.as_ref().to_string());
        }
    }
    d.set(k, &all);
}

/// Gives `d` the keys of `fill` it lacks (`d` wins per key), and the values of the
/// shared lists it lacks.
fn fill_in(d: &mut Doc, fill: &Doc) {
    for k in fill.keys() {
        if is_shared_list(k) || !d.has(k) {
            put(d, k, &fill.values(k));
        }
    }
}

/// This device's own settings in `d`: its keys and the edit-version answers (not the
/// folder's shared ones: removed accounts, Keep backups).
fn own_settings(d: &Doc) -> Doc {
    let mut own = Doc::default();
    for k in d.keys() {
        if k.starts_with(DEVICE) || is_shared_list(k) {
            own.set(k, &d.values(k));
        }
    }
    own
}

/// The phone's start-up copy of its Display settings, in its private storage.
pub(crate) const START_FILE: &str = "settings-start.txt";

/// The start-up copy of `d`: this device's Display settings, the ones the first frame
/// draws with.
fn start_copy(d: &Doc) -> Doc {
    let mut copy = Doc::default();
    for name in DISPLAY_KEYS {
        let k = key(name);
        let values = d.values(&k);
        if !values.is_empty() {
            copy.set(&k, &values);
        }
    }
    copy
}

/// Keeps the start-up copy of `d` (the sync folder's file as just read or written) in
/// `path`, atomically, if it changed. It is only ever read at start (never written into
/// the sync folder's file), so a failure costs one start with the defaults.
fn keep_start_copy(path: &Path, d: &Doc) {
    let text = start_copy(d).render();
    if local_text(path).as_deref() == Some(text.as_str()) {
        return;
    }
    if let Err(e) = osrs_sync::write_atomic(path, text.as_bytes()) {
        log::warn!("keeping the start-up copy of the settings failed: {e}");
    }
}

/// Whether `target`'s settings file is read at start: not the sync folder on the phone
/// (root, which the first frame never waits for).
fn reads_at_start(target: &Target) -> bool {
    matches!(target, Target::Local(_)) || !(cfg!(target_os = "android") || phone_start())
}

#[cfg(test)]
thread_local! {
    static PHONE_START: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// This thread's apps start as the phone does: the sync folder's file is not read at
/// start ([`reads_at_start`]).
#[cfg(test)]
pub(crate) fn phone_start_for_test() {
    PHONE_START.with(|p| p.set(true));
}

fn phone_start() -> bool {
    #[cfg(test)]
    return PHONE_START.with(std::cell::Cell::get);
    #[cfg(not(test))]
    false
}

/// Where the app keeps settings in its private storage: the desktop's while no sync
/// folder is chosen, and the phone's start-up copy.
#[derive(Debug, Clone)]
pub(crate) struct LocalPaths {
    /// The app's settings folder ([`dir_for`]): the desktop's `settings.txt` while no sync
    /// folder is chosen.
    pub(crate) dir: PathBuf,
    /// The phone's start-up copy of its Display settings (`no_backup/settings-start.txt`,
    /// beside the drafts folder): see [`Prefs::new`].
    pub(crate) start: PathBuf,
}

impl LocalPaths {
    /// The paths of the app whose cache folder is `cache_dir`.
    pub(crate) fn of(cache_dir: &Path) -> LocalPaths {
        let drafts = crate::drafts::dir_for(cache_dir);
        let private = drafts.parent().unwrap_or(&drafts);
        LocalPaths { dir: dir_for(cache_dir), start: private.join(START_FILE) }
    }

    /// The desktop's settings file while no sync folder is chosen.
    pub(crate) fn store(&self) -> PathBuf {
        self.dir.join(osrs_sync::settings::FILE)
    }

    /// The desktop's settings kept while no sync folder is chosen, if there are any.
    fn read_store(&self) -> Option<Doc> {
        local_text(&self.store()).map(|t| Doc::parse(&t))
    }
}

/// The text of the file `p`, if it is there and readable (one that can't be read is
/// left, and read again at the next start).
fn local_text(p: &Path) -> Option<String> {
    std::fs::read(p).ok().map(|b| osrs_sync::settings::text_of(&b))
}

/// Where settings are written: the sync folder, through the jobs' files (`FsMaker`:
/// root on the phone), or the desktop's own settings folder before one is chosen.
#[derive(Clone)]
pub(crate) enum Target {
    Sync { fs: FsMaker, dir: PathBuf },
    Local(PathBuf),
}

impl Target {
    pub(crate) fn dir(&self) -> &Path {
        match self {
            Target::Sync { dir, .. } | Target::Local(dir) => dir,
        }
    }

    pub(crate) fn fs(&self) -> Box<dyn Fs + Send> {
        match self {
            Target::Sync { fs, .. } => fs.make(),
            Target::Local(_) => Box::new(osrs_sync::LocalFs),
        }
    }

    /// The writer's files: they read afresh every time (no cache), so the writer can keep
    /// them across writes (on the phone, one root shell).
    fn writer_fs(&self) -> Box<dyn Fs + Send> {
        match self {
            Target::Sync { fs, .. } => fs.make_uncached(),
            Target::Local(_) => Box::new(osrs_sync::LocalFs),
        }
    }
}

/// How long the writer waits after a change before it writes: changes made meanwhile
/// (a number typed digit by digit) are written together, once.
pub(crate) const WRITE_AFTER: Duration = Duration::from_secs(1);

/// [`WRITE_AFTER`] for the phone's sync folder (A3): each write there is a root command,
/// so changes made a few seconds apart are written together. Nothing is lost by the
/// wait: the pause and the exit write what is pending at once (`kick_installed`).
pub(crate) const PHONE_WRITE_AFTER: Duration = Duration::from_secs(5);

/// How long the writer waits after a change before it writes to `target` (`phone`: the
/// app runs as the phone's).
pub(crate) fn write_after(target: &Target, phone: bool) -> Duration {
    match target {
        Target::Sync { .. } if phone => PHONE_WRITE_AFTER,
        _ => WRITE_AFTER,
    }
}

/// Whether the app runs as the phone's: on Android, and in tests that start so.
pub(crate) fn phone() -> bool {
    cfg!(target_os = "android") || phone_start()
}

/// How long the writer keeps its files (on the phone, a root shell) after a write: the
/// next write within that time needs no new `su` (A3).
const KEEP_SHELL: Duration = Duration::from_secs(30);

/// Writes settings changes on its own thread, so a change never waits for the disk (or
/// root) on the UI thread. Each write is `osrs_sync::settings::update_in`: a strict read
/// first (a file that can't be read is never written over), then the changes, then one
/// atomic write. A failed write keeps its changes for the next try (the next change, or a
/// flush), never retried in a loop. Dropping the writer writes what is pending first: the
/// desktop waits for it; the phone never waits for root at exit (see [`Writer::finish`]).
pub(crate) struct Writer {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

struct Shared {
    pending: Mutex<Pending>,
    cv: Condvar,
    wait: Duration,
    /// The phone's start-up copy, kept after each read and write of the sync folder's
    /// file. Only the phone has one, and only its writer never makes the exit wait.
    start: Option<PathBuf>,
    /// How long the files of the last write are kept for the next ([`KEEP_SHELL`]).
    keep: Duration,
    /// The time `keep` is measured by (tests move it on by hand).
    clock: Arc<dyn Fn() -> Instant + Send + Sync>,
}

#[derive(Default)]
struct Pending {
    target: Option<Target>,
    /// The keys to set (the latest values of each).
    set: BTreeMap<String, Vec<String>>,
    /// The keys to give the file if it lacks them.
    fill: Doc,
    /// The desktop's no-folder settings file, to delete once written.
    cleanup: Vec<PathBuf>,
    /// The file as read, to keep the start-up copy of.
    copy: Option<Doc>,
    /// When to write.
    due: Option<Instant>,
    busy: bool,
    stop: bool,
    /// Writes tried so far.
    tries: u64,
    /// Why the last write failed, until the app takes it.
    failure: Option<String>,
    /// Asks for a frame after a failed write, so its toast shows (EC-5).
    repaint: Option<crate::background::Repaint>,
}

impl Pending {
    fn has_work(&self) -> bool {
        !self.set.is_empty() || !self.fill.is_empty() || !self.cleanup.is_empty()
    }

    fn ready(&self) -> bool {
        self.has_work() && self.target.is_some() && (self.stop || self.due.is_some_and(|d| d <= Instant::now()))
    }
}

/// One write: `fill` the keys the file lacks, then `set`; the file as written.
fn write_once(fs: &dyn Fs, target: &Target, set: &BTreeMap<String, Vec<String>>, fill: &Doc) -> io::Result<Doc> {
    osrs_sync::settings::update_in(fs, target.dir(), |d| {
        fill_in(d, fill);
        for (k, v) in set {
            put(d, k, v);
        }
    })
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(&self) {
        // The files of the last write (its folder, when last used): kept for the next
        // write for `keep` (A3: one root shell on the phone), then let go.
        let mut kept: Option<(PathBuf, Box<dyn Fs + Send>, Instant)> = None;
        let mut p = self.lock();
        loop {
            if let Some(doc) = p.copy.take() {
                p.busy = true;
                drop(p);
                if let Some(start) = &self.start {
                    keep_start_copy(start, &doc);
                }
                p = self.lock();
                p.busy = false;
                self.cv.notify_all();
                continue;
            }
            if p.ready() {
                let target = p.target.clone().expect("ready");
                let (set, fill, cleanup) = (std::mem::take(&mut p.set), std::mem::take(&mut p.fill), std::mem::take(&mut p.cleanup));
                p.due = None;
                p.busy = true;
                drop(p);
                let now = (self.clock)();
                let fs = match kept.take() {
                    Some((dir, fs, used)) if dir == target.dir() && now < used + self.keep => fs,
                    _ => target.writer_fs(),
                };
                let result = write_once(&*fs, &target, &set, &fill).map(|doc| {
                    if let (Some(start), Target::Sync { .. }) = (&self.start, &target) {
                        keep_start_copy(start, &doc);
                    }
                });
                if result.is_ok() {
                    for f in &cleanup {
                        let name = f.file_name().unwrap_or_default().to_string_lossy();
                        match std::fs::remove_file(f) {
                            Ok(()) => log::info!("{name} is in the settings file now: deleted"),
                            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                            Err(e) => log::warn!("deleting {name} failed: {e}"),
                        }
                    }
                }
                // Kept only after a write that worked: a failed one may have left its
                // shell broken.
                if result.is_ok() {
                    kept = Some((target.dir().to_path_buf(), fs, (self.clock)()));
                } else {
                    drop(fs);
                }
                p = self.lock();
                p.busy = false;
                p.tries += 1;
                match result {
                    Ok(()) => p.failure = None,
                    Err(e) => {
                        log::warn!("saving the settings failed: {e}");
                        p.failure = Some(e.to_string());
                        // Kept for the next try; a change made meanwhile wins.
                        for (k, v) in set {
                            p.set.entry(k).or_insert(v);
                        }
                        fill_in(&mut p.fill, &fill);
                        p.cleanup.extend(cleanup);
                    }
                }
                // A failed write asks for a frame (EC-5), outside the lock (egui takes
                // its own), before a flush waiting on it is let go.
                if let Some(r) = p.failure.is_some().then(|| p.repaint.clone()).flatten() {
                    drop(p);
                    r.request();
                    p = self.lock();
                }
                self.cv.notify_all();
                if p.stop && p.failure.is_some() {
                    break;
                }
                continue;
            }
            if p.stop {
                break;
            }
            let idle_left = kept.as_ref().map(|(_, _, used)| (*used + self.keep).saturating_duration_since((self.clock)()));
            if idle_left.is_some_and(|left| left.is_zero()) {
                // Let go outside the lock: ending a root shell may take a moment.
                drop(p);
                kept = None;
                p = self.lock();
                continue;
            }
            let due_left = p.due.filter(|_| p.has_work()).map(|d| d.saturating_duration_since(Instant::now()));
            let wake = [due_left, idle_left].into_iter().flatten().min();
            p = match wake {
                Some(left) => self.cv.wait_timeout(p, left).unwrap_or_else(|e| e.into_inner()).0,
                None => self.cv.wait(p).unwrap_or_else(|e| e.into_inner()),
            };
        }
        drop(p);
    }

    fn writing(&self) -> bool {
        let p = self.lock();
        p.busy || p.copy.is_some() || (p.has_work() && p.target.is_some() && p.due.is_some())
    }

    /// Makes what is pending due now.
    fn kick(&self) {
        self.lock().due = Some(Instant::now());
        self.cv.notify_all();
    }
}

impl Writer {
    /// A writer that writes `wait` after the last change. On the phone (`start`: its
    /// start-up copy, kept from what is read and written) it never makes the exit wait.
    pub(crate) fn spawn(wait: Duration, start: Option<PathBuf>) -> Writer {
        Writer::spawn_keeping(wait, start, KEEP_SHELL, Arc::new(Instant::now))
    }

    /// [`Writer::spawn`], keeping the files of a write for `keep` after it, by `clock`.
    fn spawn_keeping(wait: Duration, start: Option<PathBuf>, keep: Duration, clock: Arc<dyn Fn() -> Instant + Send + Sync>) -> Writer {
        let shared = Arc::new(Shared { pending: Mutex::new(Pending::default()), cv: Condvar::new(), wait, start, keep, clock });
        let theirs = shared.clone();
        let thread = std::thread::Builder::new().name("settings-writer".into()).spawn(move || theirs.run()).ok();
        if thread.is_none() {
            log::warn!("the settings writer could not start: settings are not saved");
        }
        Writer { shared, thread }
    }

    /// Writes into `target` soon: `set` (each key's latest values win; a shared list
    /// gains them), `fill` (keys the file lacks), then deletes `moved` (the desktop's
    /// no-folder settings file, whose keys are `fill`). What is pending moves to `target`.
    pub(crate) fn request(&self, target: Target, set: Edits, fill: &Doc, moved: Option<PathBuf>) {
        let mut p = self.shared.lock();
        p.target = Some(target);
        p.set.extend(set);
        fill_in(&mut p.fill, fill);
        p.cleanup.extend(moved);
        p.due = Some(Instant::now() + self.shared.wait);
        self.shared.cv.notify_all();
    }

    /// Writes what is pending now and waits until that write was tried (with nothing
    /// pending, at once).
    pub(crate) fn flush(&self) {
        if self.thread.is_none() {
            return;
        }
        let mut p = self.shared.lock();
        let tried = p.tries + u64::from(p.busy);
        p.due = Some(Instant::now());
        self.shared.cv.notify_all();
        while p.busy || p.copy.is_some() || (p.has_work() && p.target.is_some() && p.tries <= tried) {
            p = self.shared.cv.wait(p).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The app exits: writes what is pending now. The desktop waits for it; the phone
    /// only starts it (Java's main thread must never wait for root), as the pause does.
    pub(crate) fn finish(&self) {
        if self.shared.start.is_some() {
            self.shared.kick();
        } else {
            self.flush();
        }
    }

    /// Keeps the start-up copy (on the phone) of `file`, the sync folder's file as just
    /// read, on the writer's thread: the one thread that writes it.
    fn keep_copy(&self, file: &Doc) {
        if self.shared.start.is_some() {
            self.shared.lock().copy = Some(file.clone());
            self.shared.cv.notify_all();
        }
    }

    /// Why the last write failed, once.
    pub(crate) fn take_failure(&self) -> Option<String> {
        self.shared.lock().failure.take()
    }

    /// Asks for a frame through `r` after each failed write (EC-5).
    pub(crate) fn set_repaint(&self, r: crate::background::Repaint) {
        self.shared.lock().repaint = Some(r);
    }

    /// Whether a write is due or running (EC-6: the restart waits for it). A failed write
    /// waits for the next change, so it doesn't count. (The restart asks the installed
    /// one: [`writing_installed`].)
    #[cfg(test)]
    pub(crate) fn writing(&self) -> bool {
        self.shared.writing()
    }

    /// Makes this the writer the Android lifecycle hook kicks ([`kick_installed`]).
    pub(crate) fn install(&self) {
        *INSTALLED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::downgrade(&self.shared));
    }
}

impl Drop for Writer {
    /// Writes what is pending; the desktop waits for it, the phone never waits for root
    /// (the thread finishes the write on its own).
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.cv.notify_all();
        if let Some(t) = self.thread.take() {
            if self.shared.start.is_none() {
                let _ = t.join();
            }
        }
    }
}

static INSTALLED: Mutex<Option<std::sync::Weak<Shared>>> = Mutex::new(None);

/// Makes the installed writer ([`Writer::install`]) write its pending changes now,
/// without waiting: the activity pauses or stops, and Java's main thread must not wait
/// for a root write.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn kick_installed() {
    if let Some(s) = installed() {
        s.kick();
    }
}

/// Whether the installed writer has a write due or running (see [`Writer::writing`]):
/// the restart waits for it, as for a job (EC-6).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn writing_installed() -> bool {
    installed().is_some_and(|s| s.writing())
}

fn installed() -> Option<Arc<Shared>> {
    INSTALLED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(std::sync::Weak::upgrade)
}

/// The settings as the app uses them, and their saving.
pub(crate) struct Prefs {
    /// As last read, with this run's changes on top.
    doc: Doc,
    /// This run's changes (each key's latest values), put on top of every read.
    mine: BTreeMap<String, Vec<String>>,
    paths: LocalPaths,
    /// The folder whose settings file was read last, with the desktop's no-folder settings
    /// put in it (`None`: none yet; on the phone until the first account read).
    read_from: Option<PathBuf>,
    /// The phone's start-up copy, read at start (the writer keeps it).
    start: Option<PathBuf>,
    writer: Writer,
}

impl Prefs {
    /// The settings at start, written to `target` `wait` after a change. Its file is read
    /// now, unless it is the sync folder on the phone (root, which the first frame never
    /// waits for: the first account read brings it, see [`Prefs::read`]); until then, or
    /// if it can't be read, the desktop's no-folder settings, else the defaults. On the
    /// phone the Display settings come from the start-up copy ([`LocalPaths::start`]) the
    /// last read or write of the file left, so the first frame has the font and size it
    /// will keep.
    pub(crate) fn new(paths: LocalPaths, target: &Target, wait: Duration) -> Prefs {
        let now = reads_at_start(target);
        let start = (!now).then(|| paths.start.clone());
        let writer = Writer::spawn(wait, start.clone());
        let mut prefs = Prefs { doc: Doc::default(), mine: BTreeMap::new(), paths, read_from: None, start, writer };
        let read = now.then(|| osrs_sync::settings::read_in(&*target.fs(), target.dir()));
        match read {
            Some(Ok(doc)) => prefs.read(target, doc),
            failed => {
                if let Some(Err(e)) = failed {
                    log::warn!("reading the settings failed: {e}");
                }
                prefs.doc = prefs.paths.read_store().unwrap_or_default();
                if let Some(text) = prefs.start.as_deref().and_then(local_text) {
                    let copy = start_copy(&Doc::parse(&text));
                    for k in copy.keys() {
                        prefs.doc.set(k, &copy.values(k));
                    }
                }
            }
        }
        prefs
    }

    /// The settings as the app uses them.
    pub(crate) fn doc(&self) -> &Doc {
        &self.doc
    }

    /// Whether the settings were read from where they are written (the build offer
    /// waits for it, so an answered one is never made again).
    pub(crate) fn known(&self) -> bool {
        self.read_from.is_some()
    }

    /// Whether `target`'s settings file was read before.
    pub(crate) fn read_before(&self, target: &Target) -> bool {
        self.read_from.as_deref() == Some(target.dir())
    }

    /// Takes in `file`, the settings file of `target` as just read. This run's changes
    /// stay on top. The first read of a sync folder puts in it the desktop's no-folder
    /// settings (the keys its file lacks), and this run's changes, and deletes that file
    /// once that is written; a folder read after another one (the desktop chose another)
    /// also gets this device's own settings from the one before (see [`own_settings`]), as
    /// keys its file lacks.
    pub(crate) fn read(&mut self, target: &Target, file: Doc) {
        let mut doc = file;
        if !self.read_before(target) {
            let store = matches!(target, Target::Sync { .. }).then(|| self.paths.read_store()).flatten();
            let moved = store.is_some().then(|| self.paths.store());
            let mut fill = store.unwrap_or_default();
            if self.read_from.is_some() {
                fill_in(&mut fill, &own_settings(&self.doc));
            }
            fill_in(&mut doc, &fill);
            if !fill.is_empty() || moved.is_some() || !self.mine.is_empty() {
                let mine = self.mine.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                self.writer.request(target.clone(), mine, &fill, moved);
            }
            self.read_from = Some(target.dir().to_path_buf());
        }
        for (k, v) in &self.mine {
            put(&mut doc, k, v);
        }
        self.writer.keep_copy(&doc);
        self.doc = doc;
    }

    /// Changes the settings now, and saves the change in `target` soon.
    pub(crate) fn set(&mut self, target: Target, edits: Edits) {
        for (k, v) in &edits {
            self.doc.set(k, v);
            self.mine.insert(k.clone(), v.clone());
        }
        self.writer.request(target, edits, &Doc::default(), None);
    }

    pub(crate) fn writer(&self) -> &Writer {
        &self.writer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_sync::{Layout, MemFs};

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join("bankstander-settings").join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// The paths of an app whose cache folder is `<root>/cache`.
    fn paths(root: &Path) -> LocalPaths {
        LocalPaths::of(&root.join("cache"))
    }

    /// A sync folder in memory, written through `FsMaker` as the jobs write it.
    fn sync_target(fs: &Arc<MemFs>) -> (Target, String) {
        let l = Layout::android_default();
        let mut maker = FsMaker::new(std::env::temp_dir());
        maker.use_for_test(fs.clone());
        let file = l.sync_dir.join(osrs_sync::settings::FILE).to_string_lossy().replace('\\', "/");
        (Target::Sync { fs: maker, dir: l.sync_dir }, file)
    }

    fn text(fs: &MemFs, file: &str) -> String {
        String::from_utf8(fs.get(file).unwrap_or_default()).unwrap()
    }

    fn prefs_on(p: &LocalPaths) -> Prefs {
        Prefs { doc: Doc::default(), mine: BTreeMap::new(), paths: p.clone(), read_from: None, start: None, writer: Writer::spawn(Duration::from_secs(60), None) }
    }

    /// The settings folder is in the app's private storage, beside the drafts: on Android
    /// in `no_backup` (never cleared with the cache), on the desktop beside `cache`.
    #[test]
    fn settings_live_beside_drafts_not_in_the_cache() {
        assert_eq!(dir_on(Path::new("/data/user/0/app/cache"), true), Path::new("/data/user/0/app/no_backup/settings"));
        assert_eq!(dir_on(Path::new("C:/x/bankstander/cache"), false), Path::new("C:/x/bankstander/settings"));
        assert_eq!(dir_on(Path::new("/tmp/t"), false), Path::new("/tmp/t/settings"));
        assert_eq!(dir_on(Path::new("/tmp/t"), true), Path::new("/tmp/t/settings"));
    }

    /// A bad value resets only its key; the others are read, a missing one is its default.
    #[test]
    fn a_bad_value_resets_only_its_key() {
        let d = Doc::parse(&format!("{DEVICE}seeds=maybe\n{DEVICE}herbs=false\n{DEVICE}font=comic\n{DEVICE}length=medium\n{DEVICE}bank_drag_hold=lots\n{DEVICE}swaps_drag_hold=0\n{DEVICE}ui_scale=175\n"));
        let s = DisplaySettings::from_doc(&d);
        assert!(s.seeds, "the default");
        assert!(!s.herbs);
        assert_eq!((s.font, s.length, s.bank_drag_hold, s.swaps_drag_hold, s.ui_scale), (FontChoice::RuneScape, LabelLength::Medium, DragHold::default(), DragHold::OFF, None));
        // The other device's keys are not this one's.
        let other = if DEVICE == "pc." { "phone." } else { "pc." };
        assert_eq!(DisplaySettings::from_doc(&Doc::parse(&format!("{other}seeds=false\n"))), DisplaySettings::default());
    }

    /// Every setting reads back as saved; earlier builds' words and a hold past the range
    /// still read; Interface size is saved only once picked.
    #[test]
    fn display_round_trips() {
        let holds = [0, 1, 250, 999, 1000].map(|ms| DragHold::from_ms(ms).unwrap());
        for (i, (bank_drag_hold, swaps_drag_hold)) in holds.iter().flat_map(|&b| holds.iter().map(move |&w| (b, w))).enumerate() {
            let font = if i % 2 == 0 { FontChoice::NotoSans } else { FontChoice::RuneScape };
            let s = DisplaySettings { seeds: false, herbs: true, grimy: false, plants: false, length: LabelLength::Medium, bank_drag_hold, swaps_drag_hold, ui_scale: UI_SCALES.get(i % (UI_SCALES.len() + 1)).copied(), font, build_offered: bank_drag_hold.ms() == 0 };
            let mut d = Doc::default();
            for (k, v) in s.edits() {
                d.set(&k, &v);
            }
            assert_eq!(DisplaySettings::from_doc(&d), s);
        }
        for (word, ms) in [("off", 0), ("short", 250), ("long", 500), ("5000", 1000)] {
            let s = DisplaySettings::from_doc(&Doc::parse(&format!("{DEVICE}bank_drag_hold={word}\n")));
            assert_eq!(s.bank_drag_hold.ms(), ms, "{word}");
        }
        let unpicked = DisplaySettings::default().edits();
        assert!(unpicked.iter().any(|(k, v)| k.ends_with("ui_scale") && v.is_empty()));
    }

    /// Changes wait before they are written (here 10 s), together; a flush writes at once.
    /// Keys this build doesn't read are kept.
    #[test]
    fn writes_wait_and_keep_other_keys() {
        let fs = Arc::new(MemFs::new());
        let (target, file) = sync_target(&fs);
        fs.put(&file, b"later.key=1\nkeep_backups=last 9\n");
        let w = Writer::spawn(Duration::from_secs(10), None);
        w.request(target.clone(), vec![("pc.ui_scale".into(), vec!["125".into()])], &Doc::default(), None);
        w.request(target, vec![("pc.ui_scale".into(), vec!["150".into()])], &Doc::default(), None);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(text(&fs, &file), "later.key=1\nkeep_backups=last 9\n", "not yet");
        w.flush();
        let t = text(&fs, &file);
        assert!(t.ends_with("\nlater.key=1\nkeep_backups=last 9\npc.ui_scale=150\n"), "{t}");
    }

    /// A file that can't be read is never written over: the change is kept, said once,
    /// and written by the next try once the file can be read.
    #[test]
    fn nothing_is_written_before_the_file_is_read() {
        let fs = Arc::new(MemFs::new());
        let (target, file) = sync_target(&fs);
        fs.put(&file, b"removed_account=u0-1\n");
        fs.fail_reads_under(&file);
        let w = Writer::spawn(Duration::ZERO, None);
        w.request(target, vec![("pc.font".into(), vec!["noto_sans".into()])], &Doc::default(), None);
        w.flush();
        assert_eq!(text(&fs, &file), "removed_account=u0-1\n", "not written over");
        assert!(w.take_failure().is_some(), "said");
        assert_eq!(w.take_failure(), None, "once");
        fs.clear_failures();
        w.flush();
        let t = text(&fs, &file);
        assert!(t.contains("removed_account=u0-1\n") && t.contains("pc.font=noto_sans\n"), "{t}");
    }

    /// EC-5: a write that failed asks for a frame, so its toast shows without a touch.
    #[test]
    fn a_failed_write_asks_for_a_frame() {
        let fs = Arc::new(MemFs::new());
        let (target, file) = sync_target(&fs);
        fs.put(&file, b"x=1\n");
        fs.fail_reads_under(&file);
        let w = Writer::spawn(Duration::ZERO, None);
        let frames = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let f = frames.clone();
        w.set_repaint(crate::background::Repaint::new(move || {
            f.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        w.request(target, vec![("pc.font".into(), vec!["noto_sans".into()])], &Doc::default(), None);
        w.flush();
        assert!(frames.load(std::sync::atomic::Ordering::SeqCst) >= 1, "a frame asked for");
        assert!(w.take_failure().is_some());
    }

    /// EC-6: the restart waits while the writer has a write due or running: until it was
    /// tried, never while a failed write waits for the next change.
    #[test]
    fn writing_lasts_until_the_write_was_tried() {
        let fs = Arc::new(MemFs::new());
        let (target, file) = sync_target(&fs);
        let w = Writer::spawn(Duration::from_secs(60), None);
        assert!(!w.writing(), "nothing to write");
        w.request(target.clone(), vec![("pc.seeds".into(), vec!["false".into()])], &Doc::default(), None);
        assert!(w.writing(), "a write is due");
        w.flush();
        assert!(!w.writing(), "written");
        fs.fail_reads_under(&file);
        w.request(target, vec![("pc.seeds".into(), vec!["true".into()])], &Doc::default(), None);
        w.flush();
        assert!(!w.writing(), "a failed write waits for the next change: no wait for it");
    }

    /// A3: the phone's writes go through one root shell (one `Fs` made) while they come
    /// within a while of each other; it is dropped once idle, and every write still reads
    /// the file afresh (a change made by another writer meanwhile is kept).
    #[test]
    fn writes_share_one_shell_until_idle() {
        let fs = Arc::new(MemFs::new());
        let (target, file) = sync_target(&fs);
        let made = match &target {
            Target::Sync { fs, .. } => fs.made_for_test(),
            Target::Local(_) => unreachable!(),
        };
        // A clock the test moves on by hand: no real waiting.
        let (t0, later) = (Instant::now(), Arc::new(std::sync::atomic::AtomicU64::new(0)));
        let l = later.clone();
        let clock = Arc::new(move || t0 + Duration::from_secs(l.load(std::sync::atomic::Ordering::SeqCst)));
        let w = Writer::spawn_keeping(Duration::ZERO, None, Duration::from_secs(30), clock);
        w.request(target.clone(), vec![("pc.seeds".into(), vec!["false".into()])], &Doc::default(), None);
        w.flush();
        fs.put(&file, format!("{}other.key=1\n", text(&fs, &file)).as_bytes());
        w.request(target.clone(), vec![("pc.herbs".into(), vec!["false".into()])], &Doc::default(), None);
        w.flush();
        assert_eq!(made(), 1, "one shell for both writes");
        let t = text(&fs, &file);
        assert!(t.contains("other.key=1\n") && t.contains("pc.seeds=false\n") && t.contains("pc.herbs=false\n"), "read afresh: {t}");
        later.store(31, std::sync::atomic::Ordering::SeqCst);
        w.request(target, vec![("pc.grimy".into(), vec!["false".into()])], &Doc::default(), None);
        w.flush();
        assert_eq!(made(), 2, "idle: the shell was let go, a new one made");
    }

    /// A failed write's files are not kept: the next try makes new ones (on the phone a
    /// fresh root shell), in case the failure left the shell broken.
    #[test]
    fn a_failed_write_keeps_no_shell() {
        let fs = Arc::new(MemFs::new());
        let (target, file) = sync_target(&fs);
        let made = match &target {
            Target::Sync { fs, .. } => fs.made_for_test(),
            Target::Local(_) => unreachable!(),
        };
        fs.put(&file, b"x=1\n");
        fs.fail_reads_under(&file);
        let w = Writer::spawn(Duration::ZERO, None);
        w.request(target, vec![("pc.seeds".into(), vec!["false".into()])], &Doc::default(), None);
        w.flush();
        assert!(w.take_failure().is_some());
        fs.clear_failures();
        w.flush();
        assert!(text(&fs, &file).contains("pc.seeds=false\n"));
        assert_eq!(made(), 2, "a new one after the failure");
    }

    /// A3: on the phone changes wait longer before they are written (the pause and the
    /// exit write what is pending at once); the desktop and the app's own folder don't.
    #[test]
    fn the_phone_waits_longer_before_a_write() {
        let fs = Arc::new(MemFs::new());
        let (sync, _) = sync_target(&fs);
        let local = Target::Local(PathBuf::from("x"));
        assert_eq!(write_after(&sync, true), PHONE_WRITE_AFTER);
        assert!(PHONE_WRITE_AFTER >= Duration::from_secs(5));
        assert_eq!(write_after(&sync, false), WRITE_AFTER);
        assert_eq!(write_after(&local, true), WRITE_AFTER);
    }

    /// Dropped (the app closing), the writer writes what is pending first.
    #[test]
    fn dropping_the_writer_writes_what_is_pending() {
        let fs = Arc::new(MemFs::new());
        let (target, file) = sync_target(&fs);
        let w = Writer::spawn(Duration::from_secs(60), None);
        w.request(target, vec![("pc.seeds".into(), vec!["false".into()])], &Doc::default(), None);
        drop(w);
        assert!(text(&fs, &file).ends_with("\npc.seeds=false\n"));
    }

    /// The desktop before a sync folder is chosen: the settings are kept in the app's own
    /// settings folder, read at start; once a folder is chosen they move into its file.
    #[test]
    fn the_desktop_keeps_settings_until_a_folder_is_chosen() {
        let root = scratch("no-folder");
        let p = paths(&root);
        let local = Target::Local(p.dir.clone());
        let mut prefs = Prefs::new(p.clone(), &local, Duration::from_secs(60));
        assert!(prefs.known(), "read at start");
        prefs.set(local.clone(), vec![(key("font"), vec!["noto_sans".into()])]);
        drop(prefs);
        assert!(std::fs::read_to_string(p.store()).unwrap().contains(&format!("{DEVICE}font=noto_sans\n")));
        let mut again = Prefs::new(p.clone(), &local, Duration::from_secs(60));
        assert_eq!(DisplaySettings::from_doc(again.doc()).font, FontChoice::NotoSans, "kept for the next start");
        // A folder is chosen: what was kept moves into its file.
        let fs = Arc::new(MemFs::new());
        let (sync, file) = sync_target(&fs);
        again.read(&sync, Doc::default());
        again.writer().flush();
        assert!(text(&fs, &file).contains(&format!("{DEVICE}font=noto_sans\n")));
        assert!(!p.store().exists(), "and goes from the app's folder");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The phone's start (the sync folder's file read later, with root) on `fs`, with the
    /// start-up copy `copy` kept in `root`'s private storage.
    fn phone_prefs(root: &Path, fs: &Arc<MemFs>, copy: Option<&str>) -> (LocalPaths, Target, String, Prefs) {
        phone_start_for_test();
        let p = paths(root);
        if let Some(c) = copy {
            std::fs::create_dir_all(p.start.parent().unwrap()).unwrap();
            std::fs::write(&p.start, c).unwrap();
        }
        let (target, file) = sync_target(fs);
        let prefs = Prefs::new(p.clone(), &target, Duration::from_secs(60));
        (p, target, file, prefs)
    }

    fn copy_text(p: &LocalPaths) -> String {
        std::fs::read_to_string(&p.start).unwrap_or_default()
    }

    /// On the phone the first frame has the start-up copy's Display settings (the sync
    /// folder's file comes with the first account read); once that file is read it wins,
    /// and the copy follows it, as it follows every write.
    #[test]
    fn the_phone_starts_with_its_start_up_copy() {
        let root = scratch("start-copy");
        let fs = Arc::new(MemFs::new());
        let copy = format!("{DEVICE}font=noto_sans\n{DEVICE}ui_scale=150\n{DEVICE}seeds=false\n");
        let (p, target, file, mut prefs) = phone_prefs(&root, &fs, Some(&copy));
        let s = DisplaySettings::from_doc(prefs.doc());
        assert_eq!((s.font, s.ui_scale, s.seeds), (FontChoice::NotoSans, Some(150), false), "before the read");
        assert!(!prefs.known());
        // The file says otherwise: it wins, and the copy follows it.
        prefs.read(&target, Doc::parse(&format!("{DEVICE}font=runescape\n{DEVICE}ui_scale=125\nphone.x=1\npc.y=2\n")));
        prefs.writer().flush();
        let s = DisplaySettings::from_doc(prefs.doc());
        assert_eq!((s.font, s.ui_scale, s.seeds), (FontChoice::RuneScape, Some(125), true));
        let c = copy_text(&p);
        assert!(c.contains(&format!("{DEVICE}font=runescape\n")) && c.contains(&format!("{DEVICE}ui_scale=125\n")), "{c}");
        assert!(!c.contains("seeds") && !c.contains(".x=") && !c.contains(".y="), "only this device's Display settings: {c}");
        // A write: the copy follows the file as written.
        let herbs = DisplaySettings { herbs: false, ..DisplaySettings::from_doc(prefs.doc()) };
        prefs.set(target.clone(), herbs.edits());
        prefs.writer().flush();
        assert!(copy_text(&p).contains(&format!("{DEVICE}herbs=false\n")), "{}", copy_text(&p));
        assert!(text(&fs, &file).contains(&format!("{DEVICE}herbs=false\n")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The start-up copy never goes into the sync folder's file: not with a change made
    /// before the read (only the changed setting is written), not with the first read's
    /// private settings; and a file that can't be read is never written over.
    #[test]
    fn the_start_up_copy_never_goes_into_the_file() {
        let root = scratch("start-copy-not-shared");
        let fs = Arc::new(MemFs::new());
        let copy = format!("{DEVICE}font=noto_sans\n{DEVICE}ui_scale=150\n");
        let (_, target, file, mut prefs) = phone_prefs(&root, &fs, Some(&copy));
        // Unreadable: nothing is written.
        fs.put(&file, b"later.key=x\n");
        fs.fail_reads_under(&file);
        let before = DisplaySettings::from_doc(prefs.doc());
        let seeds = DisplaySettings { seeds: false, ..before };
        prefs.set(target.clone(), seeds.changes_from(&before));
        prefs.writer().flush();
        assert_eq!(text(&fs, &file), "later.key=x\n", "never written over");
        assert!(prefs.writer().take_failure().is_some());
        // Readable again: only the change is written.
        fs.clear_failures();
        prefs.writer().flush();
        let t = text(&fs, &file);
        assert!(t.contains(&format!("{DEVICE}seeds=false\n")) && t.contains("later.key=x\n"), "{t}");
        assert_eq!(t.lines().filter(|l| l.starts_with(DEVICE)).count(), 1, "the copy's values (and the defaults) stay out: {t}");
        // The first read writes nothing of the copy.
        let doc = osrs_sync::settings::read_in(&*target.fs(), target.dir()).unwrap();
        prefs.read(&target, doc);
        prefs.writer().flush();
        let t = text(&fs, &file);
        assert!(!t.contains(&format!("{DEVICE}font=")) && !t.contains(&format!("{DEVICE}ui_scale=")), "{t}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The desktop reads its file at start, and keeps no start-up copy.
    #[test]
    fn the_desktop_keeps_no_start_up_copy() {
        let root = scratch("no-start-copy");
        let p = paths(&root);
        let fs = Arc::new(MemFs::new());
        let (target, file) = sync_target(&fs);
        fs.put(&file, format!("{DEVICE}font=noto_sans\n").as_bytes());
        let prefs = Prefs::new(p.clone(), &target, Duration::from_secs(60));
        assert_eq!(DisplaySettings::from_doc(prefs.doc()).font, FontChoice::NotoSans);
        drop(prefs);
        assert!(!p.start.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A second sync folder in `fs` (the desktop's "Choose..." picked another).
    fn other_target(fs: &Arc<MemFs>) -> (Target, String) {
        let mut maker = FsMaker::new(std::env::temp_dir());
        maker.use_for_test(fs.clone());
        let dir = PathBuf::from("/other/sync");
        (Target::Sync { fs: maker, dir: dir.clone() }, dir.join(osrs_sync::settings::FILE).to_string_lossy().replace('\\', "/"))
    }

    /// Another sync folder read later in the run keeps this device's settings (its keys
    /// and the edit-version answers) as the keys its file lacks; its file wins per key,
    /// and the shared keys (removed accounts, Keep backups) stay that folder's own.
    #[test]
    fn another_folder_keeps_this_devices_settings() {
        let root = scratch("another-folder");
        let p = paths(&root);
        let fs = Arc::new(MemFs::new());
        let (a, _) = sync_target(&fs);
        let (b, b_file) = other_target(&fs);
        let mut prefs = prefs_on(&p);
        prefs.read(&a, Doc::parse(&format!("{DEVICE}font=noto_sans\n{DEVICE}ui_scale=150\n{DEVICE}seeds=false\nedit_version.entryswaps=3\nkeep_backups=last 9\nremoved_account=u0-1\n")));
        fs.put(&b_file, format!("{DEVICE}seeds=true\n").as_bytes());
        prefs.read(&b, Doc::parse(&text(&fs, &b_file)));
        let s = DisplaySettings::from_doc(prefs.doc());
        assert_eq!((s.font, s.ui_scale, s.seeds), (FontChoice::NotoSans, Some(150), true), "kept; the folder's file wins per key");
        assert_eq!(prefs.doc().values("edit_version.entryswaps"), ["3"]);
        assert!(!prefs.doc().has("keep_backups") && !prefs.doc().has("removed_account"), "the folder's own");
        prefs.writer().flush();
        let t = text(&fs, &b_file);
        for want in [format!("{DEVICE}font=noto_sans\n"), format!("{DEVICE}ui_scale=150\n"), format!("{DEVICE}seeds=true\n"), "edit_version.entryswaps=3\n".into()] {
            assert!(t.contains(&want), "{want} in {t}");
        }
        assert!(!t.contains("keep_backups") && !t.contains("removed_account"), "{t}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The edit-version answers are one list both devices add to: a write adds this
    /// device's answers to the file's (never drops one the other device added).
    #[test]
    fn version_answers_are_merged() {
        let root = scratch("versions-merge");
        let p = paths(&root);
        let fs = Arc::new(MemFs::new());
        let (target, file) = sync_target(&fs);
        fs.put(&file, b"edit_version.entryswaps=4\nedit_version.entryswaps=3\n");
        let mut prefs = prefs_on(&p);
        prefs.read(&target, Doc::parse(&text(&fs, &file)));
        assert_eq!(prefs.doc().values("edit_version.entryswaps"), ["4", "3"], "both, in use");
        prefs.writer().flush();
        assert!(text(&fs, &file).contains("edit_version.entryswaps=4\nedit_version.entryswaps=3\n"), "{}", text(&fs, &file));
        // The other device adds 9 meanwhile; this one adds 5 from what it knew.
        osrs_sync::settings::update_in(&*target.fs(), target.dir(), |d| d.set("edit_version.entryswaps", &["4", "3", "9"])).unwrap();
        prefs.set(target.clone(), vec![("edit_version.entryswaps".into(), vec!["4".into(), "3".into(), "5".into()])]);
        prefs.writer().flush();
        let d = Doc::parse(&text(&fs, &file));
        assert_eq!(d.values("edit_version.entryswaps"), ["4", "3", "9", "5"]);
        // And a read keeps both too.
        prefs.read(&target, d);
        assert_eq!(prefs.doc().values("edit_version.entryswaps"), ["4", "3", "9", "5"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Files whose writes wait until `gate` is let go (a root write that takes long).
    struct Held {
        inner: Arc<MemFs>,
        gate: Arc<Mutex<()>>,
    }

    impl Fs for Held {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> { self.inner.read(p) }
        fn write(&self, p: &Path, d: &[u8]) -> io::Result<()> {
            let _held = self.gate.lock().unwrap_or_else(|e| e.into_inner());
            self.inner.write(p, d)
        }
        fn info(&self, p: &Path) -> io::Result<Option<osrs_sync::FileInfo>> { self.inner.info(p) }
        fn is_dir(&self, p: &Path) -> io::Result<bool> { self.inner.is_dir(p) }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> { self.inner.create_dir_all(p) }
        fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> { self.inner.fix_app_perms(p) }
        fn game_running(&self) -> io::Result<bool> { self.inner.game_running() }
        fn stop_game(&self) -> io::Result<()> { self.inner.stop_game() }
        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> { self.inner.list_dir(p) }
        fn remove_dir_all(&self, p: &Path) -> io::Result<()> { self.inner.remove_dir_all(p) }
        fn remove_file(&self, p: &Path) -> io::Result<()> { self.inner.remove_file(p) }
        fn create_dir(&self, p: &Path) -> io::Result<()> { self.inner.create_dir(p) }
        fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> { self.inner.rename_dir(from, to, origin) }
        fn remove_empty_dirs(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<()>> { self.inner.remove_empty_dirs(paths) }
    }

    /// On the phone the app's exit never waits for a root write (Java's main thread
    /// would): the exit only starts the write, as the pause does, and the writer is left
    /// to finish it.
    #[test]
    fn the_phone_never_waits_for_root_at_exit() {
        let root = scratch("exit-no-wait");
        phone_start_for_test();
        let mem = Arc::new(MemFs::new());
        let gate = Arc::new(Mutex::new(()));
        let mut maker = FsMaker::new(std::env::temp_dir());
        maker.use_any_for_test(Arc::new(Held { inner: mem.clone(), gate: gate.clone() }));
        let l = Layout::android_default();
        let target = Target::Sync { fs: maker, dir: l.sync_dir.clone() };
        let file = l.sync_dir.join(osrs_sync::settings::FILE).to_string_lossy().replace('\\', "/");
        let mut prefs = Prefs::new(paths(&root), &target, Duration::from_secs(60));
        let held = gate.lock().unwrap();
        prefs.set(target.clone(), vec![(key("seeds"), vec!["false".into()])]);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            prefs.writer().finish();
            drop(prefs);
            let _ = tx.send(());
        });
        let ended = rx.recv_timeout(Duration::from_secs(2));
        drop(held);
        assert!(ended.is_ok(), "the exit waited for the root write");
        // The write still goes through once root answers.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !text(&mem, &file).contains(&format!("{DEVICE}seeds=false\n")) {
            assert!(Instant::now() < deadline, "written in the end");
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
