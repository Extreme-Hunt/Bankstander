//! Drafts of unsaved edits (accounts spec, addendum 2026-12-09, "Drafts of unsaved
//! edits"): when the app may lose its process with unsaved edits, they are written to
//! the app's private storage, and the next start offers them back.
//!
//! - **When:** on Android when the activity pauses or stops, on the desktop when the
//!   window closes, and at most every [`INTERVAL`] seconds while edits are unsaved (only
//!   when they changed since the last draft), so a kill is covered too.
//! - **What:** the source and its layout, how it is shown, the time, and for each changed
//!   file its edited bytes and a hash of the bytes the session was opened from.
//! - **Removed** after a Save or a Discard of the edits it holds. There is one draft at a
//!   time: a new one replaces the old.
//!
//! [`Keeper`] holds the latest unsaved session (offered by the UI thread every frame) and
//! writes it; the Android lifecycle hook and the restart path reach it through
//! [`install`].

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use chrono::NaiveDateTime;
use osrs_sync::{AccountId, FileKind, Layout, SaveTarget};

use crate::session::Session;
use crate::ui::sync::Workspace;

/// The shortest time between two periodic drafts, in seconds.
pub(crate) const INTERVAL: f64 = 30.0;
/// The draft's file in the drafts folder.
const FILE: &str = "draft.bin";
/// The first line of a draft file: what it is, and the format's version.
const MAGIC: &str = "bankstander draft 1";
const TIME: &str = "%Y-%m-%dT%H:%M:%S";

/// Where drafts are kept, in the app's private storage, never in the sync folder: beside
/// the app's own `…/cache` folder (Android: `<app data>/drafts`, never cleared like the
/// cache; desktop: `%LOCALAPPDATA%\bankstander\drafts`), or inside any other cache folder
/// (the desktop's fallback in the temp folder), so never loose in a shared folder.
pub(crate) fn dir_for(cache_dir: &Path) -> PathBuf {
    if cache_dir.file_name().is_some_and(|n| n == "cache") {
        cache_dir.with_file_name("drafts")
    } else {
        cache_dir.join("drafts")
    }
}

/// A stable hash of a file's bytes (64-bit FNV-1a), to tell whether a source still holds
/// the bytes a draft was made from.
pub(crate) fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// One changed file of a draft.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DraftFile {
    pub kind: FileKind,
    /// The edited bytes.
    pub bytes: Vec<u8>,
    /// The hash of the bytes the session was opened from (`None`: there was no file).
    pub base: Option<u64>,
}

/// A draft of unsaved edits.
#[derive(Debug, Clone)]
pub(crate) struct Draft {
    /// The source as the start-up question names it: "<name>'s game folder", "<name>'s
    /// copy", or a folder's path.
    pub shown: String,
    /// When it was written (local time).
    pub at: NaiveDateTime,
    pub source: SaveTarget,
    /// The layout the session was saved with.
    pub layout: Layout,
    pub files: Vec<DraftFile>,
}

/// Appends the line `key value`; a value can't hold a line break.
fn put(out: &mut Vec<u8>, key: &str, value: &str) -> Result<(), String> {
    if value.contains('\n') {
        return Err(format!("its {key} holds a line break"));
    }
    out.extend_from_slice(format!("{key} {value}\n").as_bytes());
    Ok(())
}

fn put_path(out: &mut Vec<u8>, key: &str, p: &Path) -> Result<(), String> {
    put(out, key, p.to_str().ok_or_else(|| format!("its {key} folder's path isn't Unicode"))?)
}

/// The file kind called `name` ("entryswaps.dat").
fn kind_named(name: &str) -> Option<FileKind> {
    FileKind::ALL.into_iter().find(|k| k.file_name() == name)
}

/// Reads a draft file front to back.
struct Reader<'a> {
    rest: &'a [u8],
}

impl Reader<'_> {
    fn line(&mut self) -> Result<&str, String> {
        let end = self.rest.iter().position(|c| *c == b'\n').ok_or("it is cut short")?;
        let (text, rest) = (&self.rest[..end], &self.rest[end + 1..]);
        self.rest = rest;
        std::str::from_utf8(text).map_err(|_| "a line isn't UTF-8".to_string())
    }

    /// `len` bytes and the line break after them.
    fn bytes(&mut self, len: usize) -> Result<Vec<u8>, String> {
        if self.rest.len() <= len || self.rest[len] != b'\n' {
            return Err("it is cut short".into());
        }
        let b = self.rest[..len].to_vec();
        self.rest = &self.rest[len + 1..];
        Ok(b)
    }
}

/// A `file` line's value: "<name> <hash or -> <length>".
fn file_line(value: &str) -> Result<(FileKind, Option<u64>, usize), String> {
    let parts: Vec<&str> = value.split(' ').collect();
    let [name, base, len] = parts[..] else { return Err("a file line is unreadable".into()) };
    let kind = kind_named(name).ok_or("a file's name is unknown")?;
    let base = match base {
        "-" => None,
        h => Some(u64::from_str_radix(h, 16).map_err(|_| "a file's hash is unreadable")?),
    };
    Ok((kind, base, len.parse().map_err(|_| "a file's length is unreadable")?))
}

impl Draft {
    /// The draft's file contents: text lines, each file's bytes after its line.
    pub(crate) fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        out.extend_from_slice(format!("{MAGIC}\n").as_bytes());
        put(&mut out, "time", &self.at.format(TIME).to_string())?;
        put(&mut out, "shown", &self.shown)?;
        match &self.source {
            SaveTarget::Game(a) => put(&mut out, "game", &a.key())?,
            SaveTarget::Folder { dir, backup_dir } => {
                put_path(&mut out, "dir", dir)?;
                put_path(&mut out, "backup", backup_dir)?;
            }
        }
        let l = &self.layout;
        put_path(&mut out, "sync", &l.sync_dir)?;
        put_path(&mut out, "u0", &l.u0_users)?;
        put_path(&mut out, "u10", &l.u10_users)?;
        if let Some(pc) = &l.pc_users {
            put_path(&mut out, "pc", pc)?;
        }
        for f in &self.files {
            let base = f.base.map_or("-".to_string(), |h| format!("{h:016x}"));
            put(&mut out, "file", &format!("{} {base} {}", f.kind.file_name(), f.bytes.len()))?;
            out.extend_from_slice(&f.bytes);
            out.push(b'\n');
        }
        out.extend_from_slice(b"end\n");
        Ok(out)
    }

    /// Reads a draft file; `Err` says what is wrong with it.
    pub(crate) fn parse(b: &[u8]) -> Result<Draft, String> {
        let mut r = Reader { rest: b };
        if r.line()? != MAGIC {
            return Err("it is not a draft this version reads".into());
        }
        let (mut at, mut shown, mut game, mut dir, mut backup) = (None, None, None, None, None);
        let (mut sync, mut u0, mut u10, mut pc) = (None, None, None, None);
        let mut files = Vec::new();
        loop {
            let l = r.line()?;
            if l == "end" {
                break;
            }
            let (key, value) = l.split_once(' ').ok_or("a line has no value")?;
            let path = || Some(PathBuf::from(value));
            match key {
                "time" => at = Some(NaiveDateTime::parse_from_str(value, TIME).map_err(|_| "its time is unreadable")?),
                "shown" => shown = Some(value.to_string()),
                "game" => game = Some(AccountId::from_key(value).ok_or("its account is unreadable")?),
                "dir" => dir = path(),
                "backup" => backup = path(),
                "sync" => sync = path(),
                "u0" => u0 = path(),
                "u10" => u10 = path(),
                "pc" => pc = path(),
                "file" => {
                    let (kind, base, len) = file_line(value)?;
                    files.push(DraftFile { kind, bytes: r.bytes(len)?, base });
                }
                _ => return Err("a line is unknown".into()),
            }
        }
        if !r.rest.is_empty() {
            return Err("it goes on after its end".into());
        }
        let source = match (game, dir, backup) {
            (Some(a), None, None) => SaveTarget::Game(a),
            (None, Some(dir), Some(backup_dir)) => SaveTarget::Folder { dir, backup_dir },
            _ => return Err("its source is unreadable".into()),
        };
        let (Some(sync_dir), Some(u0_users), Some(u10_users)) = (sync, u0, u10) else {
            return Err("its folders are missing".into());
        };
        let layout = Layout { sync_dir, u0_users, u10_users, pc_users: pc };
        let (Some(at), Some(shown)) = (at, shown) else { return Err("its time or name is missing".into()) };
        if files.is_empty() {
            return Err("it holds no files".into());
        }
        Ok(Draft { shown, at, source, layout, files })
    }
}

/// Why a drafted file is not restored.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Skip {
    /// The file as read now can't be edited: not understood, or not readable (why).
    Locked(String),
    /// The file was there when the draft was made and is gone now.
    Gone,
    /// The draft's bytes of it don't read as its format.
    Damaged,
}

impl Skip {
    /// The dialog's line for file `kind`.
    pub(crate) fn line(&self, kind: FileKind) -> String {
        let name = kind.file_name();
        match self {
            Skip::Locked(why) => format!("{name} is not restored: it can't be edited now ({why})."),
            Skip::Gone => format!("{name} is not restored: the file is no longer there."),
            Skip::Damaged => format!("{name} is not restored: its draft is damaged."),
        }
    }
}

/// What a draft's source holds now, read afresh at start-up.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Found {
    /// Restore applies the files `apply` (never empty); `changed`: one of them no longer
    /// matches the draft's hash. The files in `skip` are not applied, and why.
    Ready { changed: bool, apply: Vec<FileKind>, skip: Vec<(FileKind, Skip)> },
    /// None of the drafted files can be applied, and why.
    Nothing(Vec<(FileKind, Skip)>),
    /// The source is gone: none of its files is there.
    Gone,
    /// None of its files could be read (root refused, say): why.
    Unreadable(String),
}

/// Compares `draft` with `now`, its source read afresh. A drafted file is applied only
/// where `now` read and understood it, or where it is missing now and was missing then
/// too: a locked or missing file is never written (`Session::save`), so it is never
/// made an edit either.
pub(crate) fn check(draft: &Draft, now: &Session) -> Found {
    if now.nothing_read() {
        let why = FileKind::ALL.into_iter().find_map(|k| now.locked_reason(k)).unwrap_or_default();
        return Found::Unreadable(why.to_string());
    }
    if now.original.is_empty() && draft.files.iter().any(|f| f.base.is_some()) {
        return Found::Gone;
    }
    let (mut apply, mut skip) = (Vec::new(), Vec::new());
    for f in &draft.files {
        let why = if let Some(r) = now.locked_reason(f.kind) {
            Some(Skip::Locked(r.to_string()))
        } else if !now.original.contains_key(&f.kind) && f.base.is_some() {
            Some(Skip::Gone)
        } else if !now.clone().apply_edits([(f.kind, f.bytes.as_slice())]).is_empty() {
            Some(Skip::Damaged)
        } else {
            None
        };
        match why {
            Some(w) => skip.push((f.kind, w)),
            None => apply.push(f.kind),
        }
    }
    if apply.is_empty() {
        return Found::Nothing(skip);
    }
    let changed = draft.files.iter().filter(|f| apply.contains(&f.kind)).any(|f| now.original.get(&f.kind).map(|b| hash(b)) != f.base);
    Found::Ready { changed, apply, skip }
}

/// What [`Keeper::offer`] asks of the app this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Offer {
    /// Nothing new to write.
    Idle,
    /// New edits, written in this many seconds (ask for a frame then).
    Wait(f64),
    /// Write them now ([`Keeper::flush`], off the UI thread).
    Due,
}

/// The latest unsaved session and how it is shown.
#[derive(Clone)]
struct Snapshot {
    ws: Workspace,
    shown: String,
}

#[derive(Default)]
struct State {
    /// The latest session with unsaved edits, as of the last frame.
    pending: Option<Snapshot>,
    /// The revision last written (or found unwritable): not written again.
    last: Option<u64>,
    /// The source of the draft file this run wrote, while it is there. A draft from an
    /// earlier run is never this run's to remove on Save or Discard.
    written: Option<SaveTarget>,
    /// Sessions of this revision or older were saved or discarded: never drafted again.
    floor: u64,
    /// The written draft is out of date though its revision isn't (a save's read-back
    /// changed the session's base files): written again.
    stale: bool,
    /// When the last periodic write was due (the frame clock), or the first offer.
    since: Option<f64>,
}

/// Keeps the one draft: written by [`Keeper::flush`], removed after a save or discard.
pub(crate) struct Keeper {
    dir: PathBuf,
    /// Held by every change to the file, so a save's removal can't cross a write.
    write: Mutex<()>,
    state: Mutex<State>,
}

/// Writes `bytes` to `path` whole: a temporary file beside it, synced, renamed over it.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    // The rename itself is kept only once the folder is synced (Unix, Android); Windows
    // has no folder sync. The draft is in place by now, so a failed sync is only logged.
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        if let Err(e) = std::fs::File::open(dir).and_then(|d| d.sync_all()) {
            log::warn!("draft written, but its folder could not be synced: {e}");
        }
    }
    Ok(())
}

impl Keeper {
    pub(crate) fn new(dir: PathBuf) -> Keeper {
        Keeper { dir, write: Mutex::new(()), state: Mutex::new(State::default()) }
    }

    fn path(&self) -> PathBuf {
        self.dir.join(FILE)
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn writing(&self) -> std::sync::MutexGuard<'_, ()> {
        self.write.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The draft on disk, if there is a readable one. A damaged one is ignored, and
    /// logged (it is replaced by the next draft).
    pub(crate) fn load(&self) -> Option<Draft> {
        let path = self.path();
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            Err(e) => {
                log::warn!("draft not read: {e}");
                return None;
            }
        };
        match Draft::parse(&bytes) {
            Ok(d) => Some(d),
            Err(why) => {
                log::warn!("draft ignored: {why}");
                None
            }
        }
    }

    /// Called every frame with the open session: keeps it if it has unsaved edits newer
    /// than the last draft, and says whether a periodic write is due (`now`: the frame
    /// clock, in seconds).
    pub(crate) fn offer(&self, ws: Option<&Workspace>, shown: impl FnOnce(&Workspace) -> String, now: f64) -> Offer {
        let mut st = self.state();
        let since = *st.since.get_or_insert(now);
        if let Some(w) = ws.filter(|w| !w.session.dirty().is_empty() && w.session.revision() > st.floor) {
            let rev = w.session.revision();
            if st.pending.as_ref().map(|p| p.ws.session.revision()) != Some(rev) {
                st.pending = Some(Snapshot { ws: w.clone(), shown: shown(w) });
            }
        }
        let new = st.pending.as_ref().is_some_and(|p| st.stale || st.last != Some(p.ws.session.revision()));
        if !new {
            return Offer::Idle;
        }
        let left = INTERVAL - (now - since);
        if left > 0.0 {
            return Offer::Wait(left);
        }
        st.since = Some(now);
        Offer::Due
    }

    /// Writes the kept session's draft if it is newer than the last one; true if a draft
    /// was written. Edits that can't be encoded yet are not written (the older draft
    /// stays); edits back to the files as opened remove this run's draft.
    pub(crate) fn flush(&self) -> bool {
        let _w = self.writing();
        let snap = {
            let st = self.state();
            match &st.pending {
                Some(p) if st.stale || st.last != Some(p.ws.session.revision()) => p.clone(),
                _ => return false,
            }
        };
        let s = &snap.ws.session;
        let rev = s.revision();
        let files = match s.encode() {
            Ok(f) => f,
            Err(_) => {
                // The error quotes the user's text: the log doesn't.
                log::warn!("draft not written: an edit can't be written to the game's files yet");
                self.state().last = Some(rev);
                return false;
            }
        };
        if files.is_empty() {
            self.remove_own(&mut self.state());
            self.state().last = Some(rev);
            return false;
        }
        let draft = Draft {
            shown: snap.shown.clone(),
            at: chrono::Local::now().naive_local(),
            source: s.source.clone(),
            layout: snap.ws.layout.clone(),
            files: files.into_iter().map(|(kind, bytes)| DraftFile { kind, bytes, base: s.original.get(&kind).map(|b| hash(b)) }).collect(),
        };
        let written = draft.to_bytes().and_then(|b| write_atomic(&self.path(), &b).map_err(|e| e.to_string()));
        let mut st = self.state();
        st.last = Some(rev);
        match written {
            Ok(()) => {
                st.written = Some(draft.source);
                st.stale = false;
                true
            }
            Err(e) => {
                log::warn!("draft not written: {e}");
                false
            }
        }
    }

    /// Removes the draft file if this run wrote it.
    fn remove_own(&self, st: &mut State) {
        if st.written.take().is_some() {
            self.delete_file();
        }
    }

    fn delete_file(&self) {
        match std::fs::remove_file(self.path()) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => log::warn!("draft not removed: {e}"),
        }
    }

    /// After every write of a save of `source` at `revision` succeeded (on the job's
    /// thread, so it holds even if the app never sees the result): its edits are on
    /// disk, so a draft of them goes. Edits made after that revision stay drafted.
    pub(crate) fn saved(&self, source: &SaveTarget, revision: u64) {
        self.forget(source, revision);
    }

    /// The open session of `source` at `revision` is being discarded: its draft goes.
    pub(crate) fn discarded(&self, source: &SaveTarget, revision: u64) {
        self.forget(source, revision);
    }

    fn forget(&self, source: &SaveTarget, revision: u64) {
        let _w = self.writing();
        let mut st = self.state();
        st.floor = st.floor.max(revision);
        if st.pending.as_ref().is_some_and(|p| p.ws.session.source == *source && p.ws.session.revision() <= revision) {
            st.pending = None;
        }
        let newer = st.pending.is_some() && st.last.is_some_and(|r| r > revision);
        if st.written.as_ref() == Some(source) && !newer {
            self.remove_own(&mut st);
        }
    }

    /// The open session's base files changed without an edit (a save's read-back while
    /// it was edited further): its draft is written again with the new hashes.
    pub(crate) fn refresh(&self) {
        // After a running write, so it can't clear `stale` for the old hashes.
        let _w = self.writing();
        let mut st = self.state();
        st.pending = None;
        st.stale = true;
    }

    /// The draft on disk was restored as the open session's edits (`revision`, of
    /// `source`): it is now this run's, removed by a Save or Discard.
    pub(crate) fn adopt(&self, source: &SaveTarget, revision: u64) {
        let mut st = self.state();
        st.written = Some(source.clone());
        st.last = Some(revision);
    }

    /// "Discard draft": deletes the draft on disk, whoever wrote it.
    pub(crate) fn remove(&self) {
        let _w = self.writing();
        self.state().written = None;
        self.delete_file();
    }
}

static INSTALLED: OnceLock<Arc<Keeper>> = OnceLock::new();

/// Makes `k` the keeper the Android lifecycle hook and the restart path write.
pub(crate) fn install(k: Arc<Keeper>) {
    let _ = INSTALLED.set(k);
}

/// Writes the installed keeper's draft (Android: the activity pauses or stops).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn flush_installed() {
    if let Some(k) = INSTALLED.get() {
        if k.flush() {
            log::info!("draft written");
        }
    }
}

/// How long a restart waits for a running file operation: one root command's limit, and
/// a margin for the operation's last steps.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const RESTART_WAIT: Duration = Duration::from_secs(osrs_sync::rootfs::SU_TIMEOUT.as_secs() + 10);

/// Waits while `busy`, checking every `step`, at most `limit`: `Some(waited)` once it is
/// not, `None` if it still is after `limit`.
pub(crate) fn wait_while(mut busy: impl FnMut() -> bool, limit: Duration, step: Duration, mut sleep: impl FnMut(Duration)) -> Option<Duration> {
    let mut waited = Duration::ZERO;
    while busy() {
        if waited >= limit {
            return None;
        }
        sleep(step);
        waited += step;
    }
    Some(waited)
}

/// Before the process ends for a restart (Android, a second activity): writes the draft,
/// then lets a running file operation finish (a save's own removal of the draft then
/// happens too), at most [`RESTART_WAIT`]. `keeper`: the installed one.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn before_restart(keeper: Option<&Keeper>, busy: impl FnMut() -> bool, limit: Duration, sleep: impl FnMut(Duration)) {
    if keeper.is_some_and(|k| k.flush()) {
        log::info!("draft written before the restart");
    }
    match wait_while(busy, limit, Duration::from_millis(100), sleep) {
        Some(d) if d.is_zero() => {}
        Some(d) => log::info!("restart waited {} ms for a running file operation", d.as_millis()),
        None => log::warn!("restart: a file operation still runs after {} s; restarting anyway", limit.as_secs()),
    }
}

/// Waits `d` by `poll`ing for at most what is left, until `d` has passed by `now`: a
/// poll may return early (an event came), and is called again for the rest. A poll that
/// says the activity is gone (`true`) ends the wait at once; so does the result.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn pump_for(d: Duration, mut now: impl FnMut() -> std::time::Instant, mut poll: impl FnMut(Duration) -> bool) -> bool {
    let end = now() + d;
    loop {
        let left = end.saturating_duration_since(now());
        if left.is_zero() {
            return false;
        }
        if poll(left) {
            return true;
        }
    }
}

/// [`before_restart`], waiting by `poll`ing (see [`pump_for`]) rather than sleeping.
/// Once a poll says the activity is gone (Android's Destroy), Android no longer waits on
/// this thread: a running job is still waited for, by `sleep`ing, within the same
/// limit (it is never cut short). Returns whether to restart: not once the activity is
/// gone, because the user left.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn before_restart_polling(
    keeper: Option<&Keeper>,
    busy: impl FnMut() -> bool,
    limit: Duration,
    mut now: impl FnMut() -> std::time::Instant,
    mut poll: impl FnMut(Duration) -> bool,
    mut sleep: impl FnMut(Duration),
) -> bool {
    let mut gone = false;
    let pump = |d| {
        if gone {
            sleep(d);
        } else if pump_for(d, &mut now, &mut poll) {
            log::info!("restart: the activity is gone; a running job is still waited for, then the app ends");
            gone = true;
        }
    };
    before_restart(keeper, busy, limit, pump);
    !gone
}

/// [`before_restart`] with the installed keeper and the Sync screen's running jobs. It
/// waits by `poll`ing the new activity's events (`AndroidApp::poll_events`, which
/// answers Android's lifecycle calls), never by sleeping: Java's main thread waits for
/// them, and a sleep would freeze it into an "app not responding". `poll` returns
/// whether the activity is gone (Destroy); see [`before_restart_polling`], whose answer
/// (restart or not) this returns.
#[cfg(target_os = "android")]
pub(crate) fn before_restart_installed(poll: impl FnMut(Duration) -> bool) -> bool {
    let busy = || crate::ui::sync::jobs_running() > 0;
    before_restart_polling(INSTALLED.get().map(|k| k.as_ref()), busy, RESTART_WAIT, std::time::Instant::now, poll, std::thread::sleep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use osrs_formats::SwapLine;
    use osrs_sync::Place;

    use crate::test_support::{session_with, PREFS, SWAPS, SWAPS_ALT};

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join("bankstander-drafts").join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn sample() -> Draft {
        Draft {
            shown: "Test Main · u0's game folder".into(),
            at: NaiveDate::from_ymd_opt(2026, 12, 9).unwrap().and_hms_opt(18, 52, 4).unwrap(),
            source: SaveTarget::Game(AccountId::fixture(Place::U0)),
            layout: Layout::android_default(),
            files: vec![
                DraftFile { kind: FileKind::EntrySwaps, bytes: b"1\nA,B\n\nwith\nbreaks\n".to_vec(), base: Some(hash(SWAPS)) },
                DraftFile { kind: FileKind::Preferences2, bytes: PREFS.to_vec(), base: None },
            ],
        }
    }

    fn same(a: &Draft, b: &Draft) {
        assert_eq!((&a.shown, a.at, &a.source, &a.files), (&b.shown, b.at, &b.source, &b.files));
        let (la, lb) = (&a.layout, &b.layout);
        assert_eq!((&la.sync_dir, &la.u0_users, &la.u10_users, &la.pc_users), (&lb.sync_dir, &lb.u0_users, &lb.u10_users, &lb.pc_users));
    }

    #[test]
    fn draft_round_trip() {
        let d = sample();
        same(&Draft::parse(&d.to_bytes().unwrap()).unwrap(), &d);
        let mut f = sample();
        f.source = SaveTarget::Folder { dir: "/w/stuff".into(), backup_dir: "/w/osrs_backups/stuff".into() };
        f.layout.pc_users = Some(PathBuf::from(r"C:\Users\x\AppData\Local\Jagex\Old School Runescape\users"));
        same(&Draft::parse(&f.to_bytes().unwrap()).unwrap(), &f);
    }

    #[test]
    fn damaged_drafts_are_refused() {
        let good = sample().to_bytes().unwrap();
        let longer = [good.clone(), b"x".to_vec()].concat();
        let bad: [&[u8]; 4] = [&good[..good.len() - 1], &good[..good.len() / 2], b"something else\n", &longer];
        for bad in bad {
            assert!(Draft::parse(bad).is_err());
        }
    }

    /// The u0 fixtures as the open session, in a layout whose game folder is the fixtures'.
    fn open() -> Workspace {
        Workspace { session: session_with(&[(FileKind::EntrySwaps, SWAPS), (FileKind::EntrySwapsAlt, SWAPS_ALT), (FileKind::Preferences2, PREFS)]), layout: Layout::android_default() }
    }

    fn edit(w: &mut Workspace, name: &str) {
        w.session.swaps_mut().unwrap().upsert(SwapLine::from_csv(&format!("{name},Drop")));
    }

    fn shown(_: &Workspace) -> String {
        "Test Main · u0's game folder".into()
    }

    #[test]
    fn written_when_dirty_never_when_clean() {
        let k = Keeper::new(scratch("dirty-clean"));
        let mut w = open();
        assert_eq!(k.offer(Some(&w), shown, 0.0), Offer::Idle);
        assert_eq!(k.offer(Some(&w), shown, 100.0), Offer::Idle, "clean: never due");
        assert!(!k.flush());
        assert!(k.load().is_none());
        edit(&mut w, "Zz one");
        assert_eq!(k.offer(Some(&w), shown, 100.0), Offer::Due, "the interval since the first offer is over");
        assert!(k.flush());
        let d = k.load().unwrap();
        assert_eq!(d.source, w.session.source);
        assert_eq!(d.files.len(), 1);
        assert_eq!(d.files[0].kind, FileKind::EntrySwaps);
        assert_eq!(d.files[0].bytes, w.session.encode().unwrap()[0].1);
        assert_eq!(d.files[0].base, Some(hash(SWAPS)));
    }

    #[test]
    fn at_most_every_interval_and_not_rewritten_unchanged() {
        let dir = scratch("interval");
        let k = Keeper::new(dir.clone());
        let mut w = open();
        k.offer(Some(&w), shown, 0.0);
        edit(&mut w, "Zz one");
        assert_eq!(k.offer(Some(&w), shown, 10.0), Offer::Wait(20.0));
        assert_eq!(k.offer(Some(&w), shown, 30.0), Offer::Due);
        assert!(k.flush());
        // Unchanged since: nothing new, however long.
        assert_eq!(k.offer(Some(&w), shown, 100.0), Offer::Idle);
        assert!(!k.flush(), "not written again");
        edit(&mut w, "Zz two");
        assert_eq!(k.offer(Some(&w), shown, 40.0), Offer::Wait(20.0), "30 s after the last write");
        assert_eq!(k.offer(Some(&w), shown, 60.0), Offer::Due);
    }

    /// Pause and close write at once, whatever the interval.
    #[test]
    fn flush_writes_the_latest_at_once() {
        let k = Keeper::new(scratch("flush"));
        let mut w = open();
        edit(&mut w, "Zz one");
        k.offer(Some(&w), shown, 0.0);
        edit(&mut w, "Zz two");
        k.offer(Some(&w), shown, 1.0);
        assert!(k.flush());
        assert_eq!(k.load().unwrap().files[0].bytes, w.session.encode().unwrap()[0].1);
    }

    #[test]
    fn removed_on_save_and_on_discard() {
        let k = Keeper::new(scratch("save-discard"));
        let mut w = open();
        edit(&mut w, "Zz one");
        k.offer(Some(&w), shown, 0.0);
        assert!(k.flush());
        k.saved(&w.session.source, w.session.revision());
        assert!(k.load().is_none(), "saved: removed");
        // The pre-save session, still shown until the save's result arrives, is not
        // drafted again.
        k.offer(Some(&w), shown, 100.0);
        assert!(!k.flush());
        edit(&mut w, "Zz two");
        k.offer(Some(&w), shown, 200.0);
        assert!(k.flush());
        k.discarded(&w.session.source, w.session.revision());
        assert!(k.load().is_none(), "discarded: removed");
    }

    /// A save of an older snapshot keeps the draft of edits made since.
    #[test]
    fn save_of_an_older_snapshot_keeps_newer_edits() {
        let k = Keeper::new(scratch("older-save"));
        let mut w = open();
        edit(&mut w, "Zz one");
        let snapshot = w.session.revision();
        edit(&mut w, "Zz two");
        k.offer(Some(&w), shown, 0.0);
        assert!(k.flush());
        k.saved(&w.session.source, snapshot);
        assert!(k.load().is_some());
    }

    /// A draft from an earlier run stays until this run writes one: saving or discarding
    /// other edits doesn't remove it.
    #[test]
    fn an_earlier_runs_draft_stays_until_replaced() {
        let dir = scratch("earlier");
        let d = sample();
        write_atomic(&dir.join(FILE), &d.to_bytes().unwrap()).unwrap();
        let k = Keeper::new(dir);
        let mut w = open();
        edit(&mut w, "Zz one");
        k.discarded(&w.session.source, w.session.revision());
        k.saved(&w.session.source, w.session.revision());
        assert_eq!(k.load().unwrap().shown, d.shown);
        k.remove();
        assert!(k.load().is_none(), "Discard draft deletes it");
    }

    #[test]
    fn damaged_draft_is_ignored_and_logged() {
        crate::test_log::init();
        let dir = scratch("damaged");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), b"bankstander draft 1\ntime 2026-12-09T18:52:04\nfile entryswaps.dat - 999\nshort").unwrap();
        assert!(Keeper::new(dir).load().is_none());
        assert!(crate::test_log::lines().iter().any(|l| l == "draft ignored: it is cut short"), "logged");
    }

    #[test]
    fn check_tells_changed_gone_and_unreadable() {
        let w = open();
        let mut d = sample();
        d.files = vec![DraftFile { kind: FileKind::EntrySwaps, bytes: SWAPS.to_vec(), base: Some(hash(SWAPS)) }];
        assert_eq!(check(&d, &w.session), Found::Ready { changed: false, apply: vec![FileKind::EntrySwaps], skip: vec![] });
        d.files[0].base = Some(hash(b"other"));
        assert_eq!(check(&d, &w.session), Found::Ready { changed: true, apply: vec![FileKind::EntrySwaps], skip: vec![] });
        assert_eq!(check(&d, &session_with(&[])), Found::Gone);
        let fs = osrs_sync::MemFs::new();
        let l = Layout::android_default();
        let a = AccountId::fixture(Place::U0);
        fs.fail_reads_under(&a.base(&l).unwrap().to_string_lossy().replace('\\', "/"));
        assert!(matches!(check(&d, &Session::load(&fs, &l, SaveTarget::Game(a))), Found::Unreadable(_)));
    }

    /// The restart's waits poll events until the whole step has passed, however early
    /// each poll returns.
    #[test]
    fn pump_for_polls_until_the_time_is_up() {
        let t0 = std::time::Instant::now();
        let clock = std::cell::Cell::new(t0);
        let mut polls = Vec::new();
        let gone = pump_for(Duration::from_millis(100), || clock.get(), |left| {
            polls.push(left);
            // An event after 30 ms at most.
            clock.set(clock.get() + left.min(Duration::from_millis(30)));
            false
        });
        let ms: Vec<u128> = polls.iter().map(|d| d.as_millis()).collect();
        assert_eq!(ms, [100, 70, 40, 10]);
        assert_eq!(clock.get() - t0, Duration::from_millis(100));
        assert!(!gone);
    }

    /// The activity going away (Destroy) ends the restart's wait at once, even while a
    /// job still runs; the draft is written first all the same.
    #[test]
    fn restart_wait_after_destroy_sleeps_for_the_job_then_does_not_restart() {
        let k = Keeper::new(scratch("restart-gone"));
        let mut w = open();
        edit(&mut w, "Zz gone");
        k.offer(Some(&w), shown, 0.0);
        let clock = std::cell::Cell::new(std::time::Instant::now());
        let (mut polls, mut slept) = (0, Duration::ZERO);
        // The job runs for 10 checks; Destroy comes with the fifth event.
        let mut checks = 0;
        let busy = || {
            checks += 1;
            checks <= 10
        };
        let poll = |left: Duration| {
            polls += 1;
            clock.set(clock.get() + left.min(Duration::from_millis(30)));
            polls == 5
        };
        let restart = before_restart_polling(Some(&k), busy, Duration::from_secs(40), || clock.get(), poll, |d| slept += d);
        assert!(!restart, "the user left: no restart");
        assert_eq!(polls, 5, "no poll after Destroy");
        assert!(slept > Duration::ZERO, "the job is still waited for, by sleeping");
        assert!(k.load().is_some(), "the draft is written first");
        // Without Destroy: polled throughout, then restarted. Still bounded when the job
        // never ends, by sleeping too.
        let mut sleeps = 0;
        assert!(before_restart_polling(None, || false, Duration::from_secs(40), std::time::Instant::now, |_| true, |_| sleeps += 1));
        let clock = std::cell::Cell::new(std::time::Instant::now());
        let tick = |d: Duration| {
            clock.set(clock.get() + d);
            true
        };
        let mut total = Duration::ZERO;
        assert!(!before_restart_polling(None, || true, Duration::from_secs(1), || clock.get(), tick, |d| total += d));
        assert!(total <= Duration::from_secs(1), "bounded: {total:?}");
        assert_eq!(sleeps, 0);
    }

    #[test]
    fn drafts_folder_is_beside_the_apps_cache_only() {
        assert_eq!(dir_for(Path::new("/data/user/0/app/cache")), Path::new("/data/user/0/app/drafts"));
        assert_eq!(dir_for(Path::new("/tmp/bankstander")), Path::new("/tmp/bankstander/drafts"));
    }

    /// Restore applies a drafted file only where it was read and understood now, or
    /// missing then and now; locked, gone and damaged ones are named and left out.
    #[test]
    fn check_applies_only_editable_files() {
        let base = Some(hash(SWAPS));
        let file = |kind, bytes: &[u8], base| DraftFile { kind, bytes: bytes.to_vec(), base };
        let mut d = sample();
        d.files = vec![file(FileKind::EntrySwaps, SWAPS, base), file(FileKind::EntrySwapsAlt, SWAPS_ALT, None), file(FileKind::Preferences2, PREFS, Some(1))];
        // entryswapsalt.dat missing then and now; preferences2.dat there then, gone now.
        let now = session_with(&[(FileKind::EntrySwaps, SWAPS)]);
        assert_eq!(
            check(&d, &now),
            Found::Ready { changed: false, apply: vec![FileKind::EntrySwaps, FileKind::EntrySwapsAlt], skip: vec![(FileKind::Preferences2, Skip::Gone)] }
        );
        // A file not understood now, and a damaged draft of another.
        let mut now = session_with(&[(FileKind::EntrySwaps, SWAPS), (FileKind::Preferences2, PREFS)]);
        now.set_prefs_for_test(crate::session::Parsed::Locked("unknown file version".into()));
        d.files = vec![file(FileKind::EntrySwaps, b"\xff\xfe not swaps", base), file(FileKind::Preferences2, PREFS, Some(hash(PREFS)))];
        let skip = vec![(FileKind::EntrySwaps, Skip::Damaged), (FileKind::Preferences2, Skip::Locked("unknown file version".into()))];
        assert_eq!(check(&d, &now), Found::Nothing(skip));
    }

    #[test]
    fn restart_waits_for_a_running_job_then_gives_up() {
        let k = Keeper::new(scratch("restart"));
        let mut w = open();
        edit(&mut w, "Zz one");
        k.offer(Some(&w), shown, 0.0);
        let mut left = 3;
        let mut slept = Duration::ZERO;
        before_restart(Some(&k), || { left -= 1; left > 0 }, Duration::from_secs(40), |d| slept += d);
        assert!(k.load().is_some(), "the draft is written first");
        assert_eq!(slept, Duration::from_millis(200), "waited until the job ended");
        assert_eq!(wait_while(|| true, Duration::from_secs(1), Duration::from_millis(100), |_| {}), None, "gives up");
        assert_eq!(wait_while(|| false, Duration::from_secs(1), Duration::from_millis(100), |_| panic!("no wait")), Some(Duration::ZERO));
        assert_eq!(RESTART_WAIT, Duration::from_secs(40));
    }
}
