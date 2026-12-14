//! Drafts of unsaved edits (accounts spec, addendum 2026-12-09, "Drafts of unsaved
//! edits"): when the app may lose its process with unsaved edits, they are written to
//! the app's private storage, and the next start offers them back.
//!
//! - **When:** on Android when the activity pauses or stops, on the desktop when the
//!   window closes, and at most every [`INTERVAL`] seconds while edits are unsaved (only
//!   when they changed since the last draft), so a kill is covered too.
//! - **What:** the source and its layout, how it is shown, the time, and for each changed
//!   file its edited bytes and a hash of the bytes the session was opened from.
//! - **One per source:** each source's draft is its own file, named by a hash of the
//!   source; a new draft replaces only its own source's.
//! - **Removed** after a Save or a Discard of the edits it holds (only that source's).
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
/// The one draft file of earlier versions, in the drafts folder: still offered at start,
/// then removed.
const LEGACY_FILE: &str = "draft.bin";
/// The first line of a draft file: what it is, and the format's version.
const MAGIC: &str = "bankstander draft 1";
const TIME: &str = "%Y-%m-%dT%H:%M:%S";

/// Where drafts are kept, in the app's private storage, never in the sync folder: beside
/// the app's own `…/cache` folder (desktop: `%LOCALAPPDATA%\bankstander\drafts`), or
/// inside any other cache folder (the desktop's fallback in the temp folder), so never
/// loose in a shared folder. On Android it is `<app data>/no_backup/drafts`: never
/// cleared like the cache, and left out of Auto Backup and device transfer.
pub(crate) fn dir_for(cache_dir: &Path) -> PathBuf {
    dir_on(cache_dir, cfg!(target_os = "android"))
}

/// [`dir_for`] for `android` or not.
fn dir_on(cache_dir: &Path, android: bool) -> PathBuf {
    match (cache_dir.file_name().is_some_and(|n| n == "cache"), android) {
        (true, true) => cache_dir.with_file_name("no_backup").join("drafts"),
        (true, false) => cache_dir.with_file_name("drafts"),
        (false, _) => cache_dir.join("drafts"),
    }
}

/// Android's drafts folder of earlier versions (`<app data>/drafts`, which Auto Backup
/// copies): still read at start so no draft is lost, never written.
pub(crate) fn old_dir_for(cache_dir: &Path) -> Option<PathBuf> {
    (cfg!(target_os = "android") && cache_dir.file_name().is_some_and(|n| n == "cache")).then(|| cache_dir.with_file_name("drafts"))
}

/// The name of a source's draft file: 16 hex digits of a hash of the source.
pub(crate) fn file_name_of(source: &SaveTarget) -> String {
    let id = match source {
        SaveTarget::Game(a) => format!("game {}", a.key()),
        SaveTarget::Folder { dir, backup_dir } => format!("dir {}\nbackup {}", dir.to_string_lossy(), backup_dir.to_string_lossy()),
    };
    format!("{:016x}.bin", hash(id.as_bytes()))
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

/// A draft read from disk.
pub(crate) struct Stored {
    pub draft: Draft,
    /// It was in the old single file (`draft.bin`): not under its source's name.
    pub legacy: bool,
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
    /// The sources whose draft file this run wrote, while it is there. A draft from an
    /// earlier run is never this run's to remove on Save or Discard.
    written: Vec<SaveTarget>,
    /// Sessions of this revision or older were saved or discarded: never drafted again.
    floor: u64,
    /// The written draft is out of date though its revision isn't (a save's read-back
    /// changed the session's base files): written again.
    stale: bool,
    /// When the last periodic write was due (the frame clock), or the first offer.
    since: Option<f64>,
}

/// Keeps the drafts, one per source: written by [`Keeper::flush`], removed after a save or
/// discard.
pub(crate) struct Keeper {
    dir: PathBuf,
    /// An earlier version's drafts folder, read too (Android).
    old_dir: Option<PathBuf>,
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
    let put = || -> io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    };
    if let Err(e) = put() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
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
        Keeper { dir, old_dir: None, write: Mutex::new(()), state: Mutex::new(State::default()) }
    }

    /// Also reads (and removes from) an earlier version's drafts folder.
    pub(crate) fn with_old_dir(mut self, old: Option<PathBuf>) -> Keeper {
        self.old_dir = old;
        self
    }

    fn path(&self, source: &SaveTarget) -> PathBuf {
        self.dir.join(file_name_of(source))
    }

    /// Whether a draft of `source` is in its own file (not the old single one).
    pub(crate) fn has_named(&self, source: &SaveTarget) -> bool {
        self.path(source).exists()
    }

    /// The old single file's places.
    fn legacy_paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        std::iter::once(&self.dir).chain(self.old_dir.as_ref()).map(|d| d.join(LEGACY_FILE))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn writing(&self) -> std::sync::MutexGuard<'_, ()> {
        self.write.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The drafts on disk, oldest first. A damaged one is ignored, and logged (it is
    /// replaced by the next draft of its source).
    pub(crate) fn load(&self) -> Vec<Stored> {
        let mut found = Vec::new();
        for dir in std::iter::once(&self.dir).chain(self.old_dir.as_ref()) {
            let names = match std::fs::read_dir(dir) {
                Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.path()).collect::<Vec<_>>(),
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => {
                    log::warn!("drafts not listed: {e}");
                    continue;
                }
            };
            for path in names.into_iter().filter(|p| p.extension().is_some_and(|x| x == "bin")) {
                let bytes = match std::fs::read(&path) {
                    Ok(b) => b,
                    Err(e) => {
                        log::warn!("draft not read: {e}");
                        continue;
                    }
                };
                match Draft::parse(&bytes) {
                    Ok(draft) => found.push(Stored { draft, legacy: path.file_name().is_some_and(|n| n == LEGACY_FILE) }),
                    Err(why) => log::warn!("draft ignored: {why}"),
                }
            }
        }
        found.sort_by_key(|s| s.draft.at);
        found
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
            let mut st = self.state();
            self.remove_own(&mut st, &s.source);
            st.last = Some(rev);
            return false;
        }
        let draft = Draft {
            shown: snap.shown.clone(),
            at: chrono::Local::now().naive_local(),
            source: s.source.clone(),
            layout: snap.ws.layout.clone(),
            files: files.into_iter().map(|(kind, bytes)| DraftFile { kind, bytes, base: s.original.get(&kind).map(|b| hash(b)) }).collect(),
        };
        let bytes = match draft.to_bytes() {
            Ok(b) => b,
            Err(e) => {
                // Not a failure a retry would mend.
                log::warn!("draft not written: {e}");
                self.state().last = Some(rev);
                return false;
            }
        };
        let written = write_atomic(&self.path(&draft.source), &bytes);
        let mut st = self.state();
        match written {
            Ok(()) => {
                st.last = Some(rev);
                if !st.written.contains(&draft.source) {
                    st.written.push(draft.source);
                }
                st.stale = false;
                true
            }
            Err(e) => {
                // `last` stays as it was, so the next flush tries again.
                log::warn!("draft not written (will retry): {e}");
                false
            }
        }
    }

    /// Removes `source`'s draft file if this run wrote it.
    fn remove_own(&self, st: &mut State, source: &SaveTarget) {
        if let Some(i) = st.written.iter().position(|s| s == source) {
            st.written.remove(i);
            Self::delete_file(&self.path(source));
        }
    }

    fn delete_file(path: &Path) {
        match std::fs::remove_file(path) {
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
        let newer = st.pending.as_ref().is_some_and(|p| p.ws.session.source == *source) && st.last.is_some_and(|r| r > revision);
        if !newer {
            self.remove_own(&mut st, source);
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

    /// `stored`, read from disk, was restored as the open session's edits (`revision`,
    /// of its source): it is now this run's, removed by a Save or Discard. A legacy
    /// draft is first written under its source's name, then its old file goes; if that
    /// write fails the old file stays, and the next flush writes the draft again.
    pub(crate) fn adopt(&self, stored: &Stored, revision: u64) {
        let _w = self.writing();
        let source = &stored.draft.source;
        if stored.legacy {
            // The source's own file may hold newer edits: never written over.
            if self.path(source).exists() {
                log::warn!("legacy draft not moved: its source already has a draft file");
                return;
            }
            let moved = stored.draft.to_bytes().map_err(io::Error::other).and_then(|b| write_atomic(&self.path(source), &b));
            match moved {
                Ok(()) => self.legacy_paths().for_each(|p| Self::delete_file(&p)),
                Err(e) => {
                    log::warn!("draft not moved to its new file (will retry): {e}");
                    return;
                }
            }
        }
        let mut st = self.state();
        if !st.written.contains(source) {
            st.written.push(source.clone());
        }
        st.last = Some(revision);
    }

    /// "Discard draft": deletes `stored`'s file, whoever wrote it.
    pub(crate) fn remove(&self, stored: &Stored) {
        let _w = self.writing();
        let source = &stored.draft.source;
        self.state().written.retain(|s| s != source);
        if stored.legacy {
            self.legacy_paths().for_each(|p| Self::delete_file(&p));
        } else {
            Self::delete_file(&self.path(source));
        }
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

    /// The one draft on disk.
    fn only(k: &Keeper) -> Draft {
        let mut all = k.load();
        assert_eq!(all.len(), 1, "one draft");
        all.remove(0).draft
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
        assert!(k.load().is_empty());
        edit(&mut w, "Zz one");
        assert_eq!(k.offer(Some(&w), shown, 100.0), Offer::Due, "the interval since the first offer is over");
        assert!(k.flush());
        let d = only(&k);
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
        assert_eq!(only(&k).files[0].bytes, w.session.encode().unwrap()[0].1);
    }

    #[test]
    fn removed_on_save_and_on_discard() {
        let k = Keeper::new(scratch("save-discard"));
        let mut w = open();
        edit(&mut w, "Zz one");
        k.offer(Some(&w), shown, 0.0);
        assert!(k.flush());
        k.saved(&w.session.source, w.session.revision());
        assert!(k.load().is_empty(), "saved: removed");
        // The pre-save session, still shown until the save's result arrives, is not
        // drafted again.
        k.offer(Some(&w), shown, 100.0);
        assert!(!k.flush());
        edit(&mut w, "Zz two");
        k.offer(Some(&w), shown, 200.0);
        assert!(k.flush());
        k.discarded(&w.session.source, w.session.revision());
        assert!(k.load().is_empty(), "discarded: removed");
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
        assert_eq!(k.load().len(), 1);
    }

    /// A draft from an earlier run stays until this run writes one: saving or discarding
    /// other edits doesn't remove it.
    #[test]
    fn an_earlier_runs_draft_stays_until_replaced() {
        let dir = scratch("earlier");
        let d = sample();
        write_atomic(&dir.join(file_name_of(&d.source)), &d.to_bytes().unwrap()).unwrap();
        let k = Keeper::new(dir);
        let mut w = open();
        edit(&mut w, "Zz one");
        k.discarded(&w.session.source, w.session.revision());
        k.saved(&w.session.source, w.session.revision());
        let stored = k.load().remove(0);
        assert_eq!(stored.draft.shown, d.shown);
        k.remove(&stored);
        assert!(k.load().is_empty(), "Discard draft deletes it");
    }

    #[test]
    fn damaged_draft_is_ignored_and_logged() {
        crate::test_log::init();
        let dir = scratch("damaged");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("0123456789abcdef.bin"), b"bankstander draft 1\ntime 2026-12-09T18:52:04\nfile entryswaps.dat - 999\nshort").unwrap();
        assert!(Keeper::new(dir).load().is_empty());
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
        assert_eq!(k.load().len(), 1, "the draft is written first");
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
        assert_eq!(dir_on(Path::new("/home/u/bankstander/cache"), false), Path::new("/home/u/bankstander/drafts"));
        assert_eq!(dir_on(Path::new("/tmp/bankstander"), false), Path::new("/tmp/bankstander/drafts"));
        assert_eq!(dir_on(Path::new("/tmp/bankstander"), true), Path::new("/tmp/bankstander/drafts"));
        assert_eq!(dir_for(Path::new("/tmp/bankstander")), Path::new("/tmp/bankstander/drafts"));
    }

    /// Auto Backup leaves out `no_backup`, and the old folder is read, never written.
    #[test]
    fn android_drafts_live_in_no_backup() {
        assert_eq!(dir_on(Path::new("/data/user/0/app/cache"), true), Path::new("/data/user/0/app/no_backup/drafts"));
        assert_eq!(dir_on(Path::new("/data/user/0/app/cache"), true).file_name().unwrap(), "drafts");
        let old = old_dir_for(Path::new("/data/user/0/app/cache"));
        assert_eq!(old.is_some(), cfg!(target_os = "android"));
        assert_eq!(old_dir_for(Path::new("/tmp/bankstander")), None);
        // The old folder's draft is offered, and Discard removes it from there.
        let (dir, old) = (scratch("no-backup-new"), scratch("no-backup-old"));
        let d = sample();
        write_atomic(&old.join(LEGACY_FILE), &d.to_bytes().unwrap()).unwrap();
        let k = Keeper::new(dir.clone()).with_old_dir(Some(old.clone()));
        let all = k.load();
        assert_eq!((all.len(), all[0].legacy), (1, true));
        k.remove(&all[0]);
        assert!(k.load().is_empty());
        assert!(!old.join(LEGACY_FILE).exists());
    }

    /// A second source's edits never replace or remove the first's draft.
    fn other_source() -> SaveTarget {
        SaveTarget::Folder { dir: "/w/stuff".into(), backup_dir: "/w/osrs_backups/stuff".into() }
    }

    #[test]
    fn a_new_draft_replaces_only_its_own_source() {
        let dir = scratch("per-source");
        let (a, mut b) = (sample(), sample());
        b.source = other_source();
        write_atomic(&dir.join(file_name_of(&a.source)), &a.to_bytes().unwrap()).unwrap();
        write_atomic(&dir.join(file_name_of(&b.source)), &b.to_bytes().unwrap()).unwrap();
        let name = file_name_of(&a.source);
        assert_eq!(name.len(), 16 + 4);
        assert!(name[..16].bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
        assert_ne!(name, file_name_of(&b.source));
        let k = Keeper::new(dir.clone());
        let mut w = open();
        edit(&mut w, "Zz one");
        k.offer(Some(&w), shown, 0.0);
        assert!(k.flush());
        let all = k.load();
        assert_eq!(all.len(), 2, "the other source's draft stays: {}", all.len());
        let mine = all.iter().find(|s| s.draft.source == w.session.source).unwrap();
        assert_eq!(mine.draft.files[0].bytes, w.session.encode().unwrap()[0].1, "replaced");
        assert!(all.iter().any(|s| s.draft.source == b.source && s.draft.files == b.files), "untouched");
    }

    #[test]
    fn save_removes_only_its_own_draft() {
        let dir = scratch("save-own");
        let mut other = sample();
        other.source = other_source();
        write_atomic(&dir.join(file_name_of(&other.source)), &other.to_bytes().unwrap()).unwrap();
        let k = Keeper::new(dir);
        let mut w = open();
        edit(&mut w, "Zz one");
        k.offer(Some(&w), shown, 0.0);
        assert!(k.flush());
        assert_eq!(k.load().len(), 2);
        k.saved(&w.session.source, w.session.revision());
        let left = k.load();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].draft.source, other.source, "the other source's draft is kept");
        // An earlier run's draft of that source is not this run's to remove.
        k.discarded(&other.source, w.session.revision());
        assert_eq!(k.load().len(), 1);
    }

    /// The old single file is offered like any draft, and removed when answered.
    #[test]
    fn legacy_draft_bin_is_offered_and_then_removed() {
        let dir = scratch("legacy");
        let d = sample();
        write_atomic(&dir.join(LEGACY_FILE), &d.to_bytes().unwrap()).unwrap();
        let k = Keeper::new(dir.clone());
        let all = k.load();
        assert_eq!((all.len(), all[0].legacy), (1, true));
        // Restored: its edits move to the source's own file at once, the old one goes.
        k.adopt(&all[0], 1);
        assert!(!dir.join(LEGACY_FILE).exists());
        let now = k.load();
        assert_eq!((now.len(), now[0].legacy), (1, false));
        assert!(dir.join(file_name_of(&d.source)).exists());
        // Discarded: gone.
        write_atomic(&dir.join(LEGACY_FILE), &d.to_bytes().unwrap()).unwrap();
        let legacy = k.load().into_iter().find(|s| s.legacy).unwrap();
        k.remove(&legacy);
        assert!(!dir.join(LEGACY_FILE).exists());
    }

    /// Restoring the old file never overwrites a newer draft of the same source.
    #[test]
    fn a_legacy_restore_never_overwrites_the_sources_own_draft() {
        let dir = scratch("legacy-newer");
        let old = sample();
        let mut newer = sample();
        newer.files[0].bytes = b"1\nNewer,Drop\n".to_vec();
        let named = dir.join(file_name_of(&old.source));
        write_atomic(&dir.join(LEGACY_FILE), &old.to_bytes().unwrap()).unwrap();
        write_atomic(&named, &newer.to_bytes().unwrap()).unwrap();
        let k = Keeper::new(dir.clone());
        let all = k.load();
        assert_eq!(all.len(), 2);
        let legacy = all.iter().find(|s| s.legacy).unwrap();
        let before = std::fs::read(&named).unwrap();
        k.adopt(legacy, 1);
        assert_eq!(std::fs::read(&named).unwrap(), before, "the newer draft is untouched");
        assert!(dir.join(LEGACY_FILE).exists(), "and the old one is kept");
        assert!(k.has_named(&old.source));
    }

    /// A write that fails for I/O is tried again by the next flush, with no temporary
    /// file left behind.
    #[test]
    fn failed_draft_write_is_retried_on_next_flush() {
        let dir = scratch("retry");
        let k = Keeper::new(dir.clone());
        let mut w = open();
        edit(&mut w, "Zz one");
        k.offer(Some(&w), shown, 0.0);
        // A folder where the file goes: the rename fails after the temporary is written.
        let file = dir.join(file_name_of(&w.session.source));
        std::fs::create_dir_all(&file).unwrap();
        assert!(!k.flush(), "the write fails");
        assert!(!file.with_extension("tmp").exists(), "no temporary file is left");
        assert_eq!(k.offer(Some(&w), shown, 100.0), Offer::Due, "still due");
        std::fs::remove_dir(&file).unwrap();
        assert!(k.flush(), "the same revision is written by the next flush");
        assert_eq!(only(&k).source, w.session.source);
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
        assert_eq!(k.load().len(), 1, "the draft is written first");
        assert_eq!(slept, Duration::from_millis(200), "waited until the job ended");
        assert_eq!(wait_while(|| true, Duration::from_secs(1), Duration::from_millis(100), |_| {}), None, "gives up");
        assert_eq!(wait_while(|| false, Duration::from_secs(1), Duration::from_millis(100), |_| panic!("no wait")), Some(Duration::ZERO));
        assert_eq!(RESTART_WAIT, Duration::from_secs(40));
    }
}
