//! An open set of game files: what was read, what parsed, and what changed.
//!
//! Only files that parsed (`Parsed::Ok`) can be edited or saved. A file the formats
//! crate doesn't understand is `Locked` and left exactly as it is; a copy to other
//! accounts still moves it, since it copies bytes.

use std::collections::HashMap;
use std::io;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, Utc};
use osrs_formats::{FormatError, Prefs, SwapFile};
use osrs_sync::{save_profile, FileKind, Fs, Layout, Refused, Report, SaveTarget};

use crate::swaps_state::sort_lines;

/// What kind of edit can't be written, without quoting it (the text may be private):
/// for the log and the session bar.
pub fn error_kind(e: &FormatError) -> &'static str {
    match e {
        FormatError::Unencodable { .. } => "text that can't be written as Windows-1252",
        FormatError::Malformed { .. } => "a name or option with a comma or line break",
        _ => "a file that can't be written",
    }
}

/// A part of the editor where edits are made, for counting them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Area {
    Swaps,
    ShiftSwaps,
    BankTags,
    GroundItems,
}

impl Area {
    pub const ALL: [Area; 4] = [Area::Swaps, Area::ShiftSwaps, Area::BankTags, Area::GroundItems];

    pub fn label(self) -> &'static str {
        match self {
            Area::Swaps => "Swaps",
            Area::ShiftSwaps => "Shift-click swaps",
            Area::BankTags => "Bank tags",
            Area::GroundItems => "Ground items",
        }
    }

    /// The file this area's edits land in.
    pub fn file(self) -> FileKind {
        match self {
            Area::Swaps => FileKind::EntrySwaps,
            Area::ShiftSwaps => FileKind::EntrySwapsAlt,
            Area::BankTags | Area::GroundItems => FileKind::Preferences2,
        }
    }

    /// The area an edit to `kind` is counted in when its source isn't known (a draft).
    fn of_file(kind: FileKind) -> Area {
        match kind {
            FileKind::EntrySwaps => Area::Swaps,
            FileKind::EntrySwapsAlt => Area::ShiftSwaps,
            FileKind::Preferences2 => Area::BankTags,
        }
    }
}

/// A file the editor may change (`Ok`), one it must leave alone (`Locked`, with the
/// reason), or one that isn't there.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed<T> {
    Ok(T),
    Locked(String),
    Missing,
}

impl<T> Parsed<T> {
    pub fn ok(&self) -> Option<&T> {
        match self {
            Parsed::Ok(v) => Some(v),
            _ => None,
        }
    }
    fn ok_mut(&mut self) -> Option<&mut T> {
        match self {
            Parsed::Ok(v) => Some(v),
            _ => None,
        }
    }
    pub fn locked(&self) -> Option<&str> {
        match self {
            Parsed::Locked(r) => Some(r),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Session {
    pub source: SaveTarget,
    swaps: Parsed<SwapFile>,
    swaps_alt: Parsed<SwapFile>,
    prefs: Parsed<Prefs>,
    /// The bytes of every file that was read.
    pub original: HashMap<FileKind, Vec<u8>>,
    /// What each parsed file encodes to as loaded. The model normalises CRLF, blank
    /// lines and a missing final newline, so this (not `original`) is what "unchanged"
    /// means: an unedited file is never dirty and never written.
    baseline: HashMap<FileKind, Vec<u8>>,
    /// Files edited since load; see `mark_changed`.
    changed: HashSet<FileKind>,
    /// See [`Session::revision`].
    revision: u64,
    /// Files whose read failed (not "missing": su refused, say).
    unread: HashSet<FileKind>,
    /// Edits made since load, by area; see `note_edit`.
    counts: HashMap<Area, usize>,
}

/// An open session and the layout its save uses (where `current/` and the backups are).
#[derive(Debug, Clone)]
pub struct Workspace {
    pub session: Session,
    pub layout: Layout,
}

/// A new revision, never given out before in this run.
fn next_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Where `kind` lives for `source`; `None` when the layout has no such folder
/// (a PC game target on a machine without the PC client).
pub fn file_path(l: &Layout, source: &SaveTarget, kind: FileKind) -> Option<PathBuf> {
    let dir = match source {
        SaveTarget::Game(a) => a.base(l)?,
        SaveTarget::Folder { dir, .. } => dir.clone(),
    };
    Some(dir.join(kind.file_name()))
}

/// Reads one file: `None` if it is missing, `Err` with a reason if it can't be read.
fn read(fs: &dyn Fs, l: &Layout, source: &SaveTarget, kind: FileKind) -> Result<Option<Vec<u8>>, String> {
    let Some(path) = file_path(l, source, kind) else { return Ok(None) };
    match fs.read(&path) {
        Ok(b) => Ok(Some(b)),
        // Root reads too say NotFound only for a file that isn't there; any other failure
        // (su refused, say) is not "missing", so a save can't write over the real file.
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("could not read {}: {e}", path.display())),
    }
}

fn parse<T>(read: &Result<Option<Vec<u8>>, String>, f: fn(&[u8]) -> Result<T, FormatError>) -> Parsed<T> {
    match read {
        Err(e) => Parsed::Locked(e.clone()),
        Ok(None) => Parsed::Missing,
        Ok(Some(b)) => match f(b) {
            Ok(v) => Parsed::Ok(v),
            Err(e) => Parsed::Locked(e.to_string()),
        },
    }
}

/// A swap file as the editor shows it: lines A-Z (spec addendum 4). This order is the
/// baseline, so loading an unsorted file doesn't mark it changed.
fn parse_sorted(b: &[u8]) -> Result<SwapFile, FormatError> {
    let mut f = SwapFile::parse(b)?;
    sort_lines(&mut f);
    Ok(f)
}

/// A swap file's bytes as saved: lines A-Z.
fn encode_sorted(f: &SwapFile) -> Result<Vec<u8>, FormatError> {
    let mut f = f.clone();
    sort_lines(&mut f);
    f.to_bytes()
}

impl Session {
    pub fn load(fs: &dyn Fs, l: &Layout, source: SaveTarget) -> Session {
        let reads: HashMap<FileKind, Result<Option<Vec<u8>>, String>> =
            FileKind::ALL.into_iter().map(|k| (k, read(fs, l, &source, k))).collect();
        let original = reads
            .iter()
            .filter_map(|(k, r)| match r {
                Ok(Some(b)) => Some((*k, b.clone())),
                _ => None,
            })
            .collect();
        let unread = reads.iter().filter(|(_, r)| r.is_err()).map(|(k, _)| *k).collect();
        let mut s = Session {
            swaps: parse(&reads[&FileKind::EntrySwaps], parse_sorted),
            swaps_alt: parse(&reads[&FileKind::EntrySwapsAlt], parse_sorted),
            prefs: parse(&reads[&FileKind::Preferences2], Prefs::parse),
            source,
            original,
            baseline: HashMap::new(),
            changed: HashSet::new(),
            revision: next_revision(),
            unread,
            counts: HashMap::new(),
        };
        s.baseline = FileKind::ALL
            .into_iter()
            .filter_map(|k| match s.encoded(k) {
                Some(Ok(b)) => Some((k, b)),
                _ => None,
            })
            .collect();
        s
    }

    /// Whether `other` is the same source and reads the same: every file encodes to the
    /// same bytes and is locked (or missing) alike. Swapping one for the other changes
    /// nothing the screens show.
    pub fn same_as(&self, other: &Session) -> bool {
        self.source == other.source
            && FileKind::ALL.into_iter().all(|k| self.encoded(k) == other.encoded(k) && self.locked_reason(k) == other.locked_reason(k))
    }

    /// No file could be read, and at least one read failed: a reading of this source
    /// that says nothing about its files (root was refused for a moment, say).
    pub fn nothing_read(&self) -> bool {
        self.original.is_empty() && !self.unread.is_empty()
    }

    /// After `saved` (this session's files read back from disk once a save wrote a
    /// snapshot of it) while this session was edited further. What is on disk now is
    /// every read-back file's baseline, so each parsed file takes its saved bytes as
    /// baseline and original: one that still reads as saved is no longer unsaved; one
    /// edited since stays unsaved against the saved bytes, so even an edit back to the
    /// bytes from before the save is written. A file the read-back couldn't parse is
    /// left as it was.
    pub fn adopt_saved(&mut self, saved: &Session) {
        for k in FileKind::ALL {
            let (Some(Ok(mine)), Some(theirs)) = (self.encoded(k), saved.baseline.get(&k)) else { continue };
            if mine == *theirs {
                self.changed.remove(&k);
            }
            self.baseline.insert(k, theirs.clone());
            match saved.original.get(&k) {
                Some(b) => self.original.insert(k, b.clone()),
                None => self.original.remove(&k),
            };
        }
        // What was counted is saved now. A file edited since is still unsaved, but the
        // edits since can't be told apart: it counts as one.
        self.counts.clear();
        for k in self.dirty() {
            self.counts.insert(Area::of_file(k), 1);
        }
    }

    /// Counts one edit in `area`; call it right after the change was made.
    pub fn note_edit(&mut self, area: Area) {
        *self.counts.entry(area).or_insert(0) += 1;
    }

    /// Edits not yet saved, over all areas; see `changes_by_area`.
    pub fn changes(&self) -> usize {
        self.changes_by_area().iter().map(|(_, n)| n).sum()
    }

    /// Edits not yet saved, per area (non-zero areas only, in `Area::ALL` order). An area
    /// whose file encodes to its loaded bytes counts 0: edited back is not an edit.
    pub fn changes_by_area(&self) -> Vec<(Area, usize)> {
        let same = |k: FileKind| matches!(self.encoded(k), Some(Ok(b)) if self.baseline.get(&k) == Some(&b));
        Area::ALL
            .into_iter()
            .filter_map(|a| {
                let n = self.counts.get(&a).copied().unwrap_or(0);
                (n > 0 && !same(a.file())).then_some((a, n))
            })
            .collect()
    }

    /// The files whose bytes on disk now differ from what this session read (or that
    /// appeared or went away). A read that fails counts as unchanged, so a flaky read
    /// never makes a reload. A file without edits that looks mid-write (cut short, say:
    /// the game or a restore is writing it) counts as unchanged too, so the next check
    /// reads it again once written; one with edits counts whatever it holds, so Save asks
    /// before writing over it.
    pub fn changed_on_disk(&self, fs: &dyn Fs, l: &Layout) -> Vec<FileKind> {
        let dirty = self.dirty();
        FileKind::ALL
            .into_iter()
            .filter(|&k| match read(fs, l, &self.source, k) {
                Ok(Some(now)) => Some(&now) != self.original.get(&k) && (dirty.contains(&k) || osrs_sync::looks_damaged(k, &now).is_none()),
                Ok(None) => self.original.contains_key(&k),
                Err(_) => false,
            })
            .collect()
    }

    /// The files `other`, a read of the same files, read differently from this session
    /// (bytes, or which are there).
    pub fn kinds_differing(&self, other: &Session) -> Vec<FileKind> {
        FileKind::ALL.into_iter().filter(|k| self.original.get(k) != other.original.get(k)).collect()
    }

    /// Reads just `kinds` again (model, original and baseline), dropping their edits and
    /// counts; other files keep theirs.
    pub fn reload_kinds(&mut self, fs: &dyn Fs, l: &Layout, kinds: &[FileKind]) {
        for &k in kinds {
            let r = read(fs, l, &self.source, k);
            match &r {
                Ok(Some(b)) => self.original.insert(k, b.clone()),
                _ => self.original.remove(&k),
            };
            if r.is_err() {
                self.unread.insert(k);
            } else {
                self.unread.remove(&k);
            }
            match k {
                FileKind::EntrySwaps => self.swaps = parse(&r, parse_sorted),
                FileKind::EntrySwapsAlt => self.swaps_alt = parse(&r, parse_sorted),
                FileKind::Preferences2 => self.prefs = parse(&r, Prefs::parse),
            }
            match self.encoded(k) {
                Some(Ok(b)) => self.baseline.insert(k, b),
                _ => self.baseline.remove(&k),
            };
            self.changed.remove(&k);
            self.counts.retain(|a, _| a.file() != k);
        }
        self.revision = next_revision();
    }

    /// Records that `kind`'s parsed model was edited. This is the one way to mark a
    /// file changed: `dirty()` is a cheap lookup of these marks (it runs every frame),
    /// so anything that mutates a model must go through `swaps_mut` / `swaps_alt_mut` /
    /// `prefs_mut` (which call this) or call this itself. Saving or reloading builds a
    /// new `Session`, which clears the marks.
    pub fn mark_changed(&mut self, kind: FileKind) {
        self.changed.insert(kind);
        self.revision = next_revision();
    }

    /// Changes on every load, edit and discard, and is unique in this run: a session
    /// with the revision of an earlier snapshot (its clone) is that same session with
    /// no edit since. A job that started from a snapshot checks it before replacing the
    /// session, so edits made meanwhile (on another screen) are never lost.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Resets every file to what was loaded, writing nothing: afterwards nothing is
    /// dirty. Callers holding view state tied to the models (selections, line numbers)
    /// must reset it as after a reload.
    pub fn discard(&mut self) {
        for kind in FileKind::ALL {
            let Some(b) = self.baseline.get(&kind) else { continue };
            // The baseline is what the parsed model encoded to, so it parses again.
            match kind {
                FileKind::EntrySwaps => self.swaps = parse(&Ok(Some(b.clone())), parse_sorted),
                FileKind::EntrySwapsAlt => self.swaps_alt = parse(&Ok(Some(b.clone())), parse_sorted),
                FileKind::Preferences2 => self.prefs = parse(&Ok(Some(b.clone())), Prefs::parse),
            }
        }
        self.changed.clear();
        self.counts.clear();
        self.revision = next_revision();
    }

    /// Applies a draft's edited bytes as unsaved edits (see `drafts`), counting one per
    /// file (preferences2 as bank tags): each file's model
    /// becomes what its bytes parse to, marked changed, over the file read now. A locked
    /// file is never made an edit (it is never written), and bytes that don't parse are
    /// left out; their kinds are returned. The caller decides whether a missing file may
    /// take a draft (`drafts::check`).
    pub fn apply_edits<'a>(&mut self, files: impl IntoIterator<Item = (FileKind, &'a [u8])>) -> Vec<FileKind> {
        let mut bad = Vec::new();
        for (kind, b) in files {
            if self.locked_reason(kind).is_some() {
                bad.push(kind);
                continue;
            }
            let ok = match kind {
                FileKind::EntrySwaps => parse_sorted(b).map(|f| self.swaps = Parsed::Ok(f)).is_ok(),
                FileKind::EntrySwapsAlt => parse_sorted(b).map(|f| self.swaps_alt = Parsed::Ok(f)).is_ok(),
                FileKind::Preferences2 => Prefs::parse(b).map(|p| self.prefs = Parsed::Ok(p)).is_ok(),
            };
            if ok {
                self.mark_changed(kind);
                self.note_edit(Area::of_file(kind));
            } else {
                bad.push(kind);
            }
        }
        bad
    }

    pub fn swaps(&self) -> &Parsed<SwapFile> {
        &self.swaps
    }

    pub fn swaps_alt(&self) -> &Parsed<SwapFile> {
        &self.swaps_alt
    }

    pub fn prefs(&self) -> &Parsed<Prefs> {
        &self.prefs
    }

    /// Test-only: replaces the parsed prefs (e.g. with `Locked`) without marking it changed.
    #[cfg(test)]
    pub(crate) fn set_prefs_for_test(&mut self, p: Parsed<Prefs>) {
        self.prefs = p;
    }

    // The `*_mut` accessors are the only way outside this module to get `&mut` to a
    // model. Each marks the file changed *when called*, so call them only when
    // actually editing, never every frame for rendering (use `swaps()`, `swaps_alt()`,
    // `prefs()` for that).

    /// The entryswaps model for editing; marks it changed.
    pub fn swaps_mut(&mut self) -> Option<&mut SwapFile> {
        self.mark_changed(FileKind::EntrySwaps);
        self.swaps.ok_mut()
    }

    /// The entryswapsalt model for editing; marks it changed. Call only when editing.
    pub fn swaps_alt_mut(&mut self) -> Option<&mut SwapFile> {
        self.mark_changed(FileKind::EntrySwapsAlt);
        self.swaps_alt.ok_mut()
    }

    /// The preferences2 model for editing; marks it changed. Call only when editing.
    pub fn prefs_mut(&mut self) -> Option<&mut Prefs> {
        self.mark_changed(FileKind::Preferences2);
        self.prefs.ok_mut()
    }

    /// The current encoding of `kind`, or `None` if it is locked or missing.
    fn encoded(&self, kind: FileKind) -> Option<Result<Vec<u8>, FormatError>> {
        match kind {
            FileKind::EntrySwaps => self.swaps.ok().map(encode_sorted),
            FileKind::EntrySwapsAlt => self.swaps_alt.ok().map(encode_sorted),
            FileKind::Preferences2 => self.prefs.ok().map(Prefs::to_bytes),
        }
    }

    /// Why `kind` can't be edited, if it is locked.
    pub fn locked_reason(&self, kind: FileKind) -> Option<&str> {
        match kind {
            FileKind::EntrySwaps => self.swaps.locked(),
            FileKind::EntrySwapsAlt => self.swaps_alt.locked(),
            FileKind::Preferences2 => self.prefs.locked(),
        }
    }

    /// Parsed files marked changed since load. A cheap lookup, safe to call every
    /// frame; `encode`/`save` still compare real bytes, so a marked file that was
    /// edited back to its loaded state is not written.
    pub fn dirty(&self) -> Vec<FileKind> {
        FileKind::ALL
            .into_iter()
            .filter(|k| self.changed.contains(k) && self.parsed(*k))
            .collect()
    }

    /// Whether `kind` parsed (so it can be encoded); cheap, unlike `encoded`.
    fn parsed(&self, kind: FileKind) -> bool {
        match kind {
            FileKind::EntrySwaps => self.swaps.ok().is_some(),
            FileKind::EntrySwapsAlt => self.swaps_alt.ok().is_some(),
            FileKind::Preferences2 => self.prefs.ok().is_some(),
        }
    }

    /// The bytes to write: parsed and changed files only.
    pub fn encode(&self) -> Result<Vec<(FileKind, Vec<u8>)>, FormatError> {
        let mut out = Vec::new();
        for kind in FileKind::ALL {
            if let Some(r) = self.encoded(kind) {
                let b = r?;
                if self.baseline.get(&kind) != Some(&b) {
                    out.push((kind, b));
                }
            }
        }
        Ok(out)
    }

    /// Writes the changed files to `source` (see `save_profile`; a game target also
    /// updates `current/`, and saving into the PC client's folder is refused while the
    /// game runs). Locked and missing files are never written.
    pub fn save(&self, fs: &dyn Fs, l: &Layout, now: DateTime<Utc>) -> Result<Report, Refused> {
        let files = match self.encode() {
            Ok(f) => f,
            Err(e) => {
                // The error quotes the user's text: the log only says what kind it is.
                let kind = error_kind(&e);
                let mut rep = Report::default();
                rep.fail_private(format!("Nothing saved: {e}"), &format!("Nothing saved: {kind}"));
                return Ok(rep);
            }
        };
        let mut rep = if files.is_empty() { Report::default() } else { save_profile(fs, l, &self.source, &files, now)? };
        for kind in FileKind::ALL {
            let name = kind.file_name();
            let text = if files.iter().any(|(k, _)| *k == kind) {
                // Its own line came from the write (a file missing on disk too).
                continue;
            } else if let Some(reason) = self.locked_reason(kind) {
                format!("Left as is (not understood): {name}: {reason}")
            } else if !self.original.contains_key(&kind) {
                format!("Missing, not written: {name}")
            } else {
                format!("Unchanged: {name}")
            };
            rep.ok(text);
        }
        Ok(rep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    use chrono::NaiveDate;
    use osrs_formats::SwapLine;
    use osrs_sync::{AccountId, MemFs, Place};

    use crate::test_support::{PREFS, SWAPS, SWAPS_ALT};

    /// An opened folder (one outside `current/<key>/`, `current/` itself, or an account's
    /// copy) is read and saved under the game's own file names, in that folder.
    #[test]
    fn opened_folder_files_have_the_game_names() {
        let copy = Path::new("/x/bankstander/current").join("u0-1234567890123456789");
        for (dir, sync) in [(Path::new("/elsewhere/stuff"), Some("/s")), (Path::new("/x/bankstander/current"), Some("/s")), (&*copy, None)] {
            let (t, l) = SaveTarget::for_folder(dir, sync.map(Path::new)).unwrap();
            for k in FileKind::ALL {
                assert_eq!(file_path(&l, &t, k).unwrap(), dir.join(k.file_name()), "{dir:?}");
            }
        }
    }
    const SYNC: &str = "/storage/emulated/0/Documents/bankstander";

    fn now() -> DateTime<Utc> {
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(20, 15, 0).unwrap().and_utc()
    }

    fn game_file(l: &Layout, k: FileKind) -> String {
        let base = AccountId::fixture(Place::U0).base(l).unwrap().to_string_lossy().replace('\\', "/");
        format!("{base}/{}", k.file_name())
    }

    fn cur_file(k: FileKind) -> String {
        format!("{SYNC}/current/u0-5555555555555555555/{}", k.file_name())
    }

    /// The u0 game folder holding the fixtures, plus `current/u0-<id>/` copies of them.
    fn seeded(prefs: &[u8]) -> (MemFs, Layout) {
        let fs = MemFs::new();
        let l = Layout::android_default();
        for (k, b) in [(FileKind::EntrySwaps, SWAPS), (FileKind::EntrySwapsAlt, SWAPS_ALT), (FileKind::Preferences2, prefs)] {
            fs.put(&game_file(&l, k), b);
            fs.put(&cur_file(k), b);
        }
        (fs, l)
    }

    /// A game file that looks mid-write (cut short) is not a change: nothing is reloaded
    /// from it, and the next check reads it again.
    #[test]
    fn changed_on_disk_skips_a_file_that_looks_mid_write() {
        let (fs, l) = seeded(PREFS);
        let s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        let swaps = game_file(&l, FileKind::EntrySwaps);
        let cut = &SWAPS[..SWAPS.len() - 1];
        assert!(!cut.ends_with(b"\n"));
        fs.put(&swaps, cut);
        let prefs = game_file(&l, FileKind::Preferences2);
        fs.put(&prefs, &PREFS[..PREFS.len() / 2]);
        assert_eq!(s.changed_on_disk(&fs, &l), Vec::<FileKind>::new(), "both look mid-write");
        // Written whole: a change.
        let mut whole = SWAPS.to_vec();
        whole.extend_from_slice(b"Zz new,Drop,Use\n");
        fs.put(&swaps, &whole);
        assert_eq!(s.changed_on_disk(&fs, &l), vec![FileKind::EntrySwaps]);
    }

    /// A file with edits is another matter: any difference from what was read, mid-write
    /// or not, is a change (Save then asks before writing over it).
    #[test]
    fn changed_on_disk_counts_a_mid_write_file_that_has_edits() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        edit_ground(&mut s, "Zz mine");
        fs.put(&game_file(&l, FileKind::Preferences2), &PREFS[..PREFS.len() / 2]);
        fs.put(&game_file(&l, FileKind::EntrySwaps), &SWAPS[..SWAPS.len() - 1]);
        assert_eq!(s.changed_on_disk(&fs, &l), vec![FileKind::Preferences2], "the edited one counts; the other is skipped");
    }

    fn new_line() -> SwapLine {
        SwapLine::from_csv("Zz test item,Drop,Use")
    }

    #[test]
    fn unparseable_prefs_is_locked_and_never_saved() {
        let (fs, l) = seeded(b"\x06\x00\x00rest of an unknown file");
        let mut s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        match &s.prefs {
            Parsed::Locked(reason) => assert!(reason.contains("version"), "{reason}"),
            other => panic!("expected Locked, got {other:?}"),
        }
        assert!(matches!(s.swaps, Parsed::Ok(_)));
        assert_eq!(s.original[&FileKind::Preferences2], b"\x06\x00\x00rest of an unknown file");
        s.swaps_mut().unwrap().upsert(new_line());
        let files = s.encode().unwrap();
        assert_eq!(files.iter().map(|(k, _)| *k).collect::<Vec<_>>(), vec![FileKind::EntrySwaps]);
        assert_eq!(s.dirty(), vec![FileKind::EntrySwaps]);
        let rep = s.save(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), b"\x06\x00\x00rest of an unknown file");
    }

    #[test]
    fn untouched_session_is_not_dirty() {
        let (fs, l) = seeded(PREFS);
        let s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        assert!(matches!(s.prefs, Parsed::Ok(_)));
        assert!(matches!(s.swaps_alt, Parsed::Ok(_)));
        assert_eq!(s.original.len(), 3);
        assert!(s.dirty().is_empty(), "{:?}", s.dirty());
        assert!(s.encode().unwrap().is_empty());
        // Saving an untouched session writes nothing and says so.
        let before: Vec<_> = fs.paths();
        let rep = s.save(&fs, &l, now()).unwrap();
        assert_eq!(fs.paths(), before);
        assert_eq!(rep.failures, 0);
        assert!(rep.lines.iter().any(|x| x.text == "Unchanged: entryswaps.dat"), "{:?}", rep.lines);
    }

    #[test]
    fn missing_file_is_missing() {
        let fs = MemFs::new();
        let l = Layout::android_default();
        fs.put(&game_file(&l, FileKind::EntrySwaps), SWAPS);
        let s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        assert!(matches!(s.swaps, Parsed::Ok(_)));
        assert_eq!(s.swaps_alt, Parsed::Missing);
        assert_eq!(s.prefs, Parsed::Missing);
        assert_eq!(s.original.keys().collect::<Vec<_>>(), vec![&FileKind::EntrySwaps]);
    }

    #[test]
    fn edit_then_save_writes_only_changed_file() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        s.swaps_mut().unwrap().upsert(new_line());
        let expected = s.swaps.ok().unwrap().to_bytes().unwrap();
        assert_eq!(s.dirty(), vec![FileKind::EntrySwaps]);
        let rep = s.save(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        let texts: Vec<&str> = rep.lines.iter().map(|x| x.text.as_str()).collect();
        assert!(texts.contains(&"edited entryswaps.dat -> u0-5555555555555555555: entryswaps.dat"), "{texts:?}");
        assert!(texts.contains(&"edited entryswaps.dat -> current/u0-5555555555555555555/entryswaps.dat"), "{texts:?}");
        assert!(!texts.iter().any(|t| t.starts_with("edited entryswapsalt") || t.starts_with("edited preferences2")), "{texts:?}");
        assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), expected);
        assert_eq!(fs.get(&cur_file(FileKind::EntrySwaps)).unwrap(), expected);
        assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwapsAlt)).unwrap(), SWAPS_ALT);
        assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), PREFS);
        assert_eq!(fs.get(&cur_file(FileKind::Preferences2)).unwrap(), PREFS);
        // One backup of the game file. The current/ copy held the same bytes, so that
        // backup is its backup too.
        let backups = fs.paths().iter().filter(|p| p.starts_with(&format!("{SYNC}/osrs_backups/u0-5555555555555555555/"))).count();
        assert_eq!(backups, 1);
    }

    #[test]
    fn folder_session_reads_game_names() {
        let fs = MemFs::new();
        let l = Layout::android_default();
        fs.put("/w/stuff/entryswaps.dat", SWAPS);
        fs.put("/w/stuff/preferences2.dat", PREFS);
        // Old flat names are not read.
        fs.put("/w/stuff/entryswapsalt_u10.dat", SWAPS);
        let src = SaveTarget::Folder { dir: "/w/stuff".into(), backup_dir: "/w/osrs_backups/stuff".into() };
        let s = Session::load(&fs, &l, src);
        assert!(matches!(s.swaps, Parsed::Ok(_)));
        assert!(matches!(s.prefs, Parsed::Ok(_)));
        assert_eq!(s.swaps_alt, Parsed::Missing);
    }

    fn crlf_swaps() -> Vec<u8> {
        let text = String::from_utf8(SWAPS.to_vec()).unwrap();
        text.trim_end().replace("\r\n", "\n").replace('\n', "\r\n").into_bytes()
    }

    #[test]
    fn non_canonical_swap_files_load_clean_and_save_unchanged() {
        let crlf = crlf_swaps();
        let no_newline = SWAPS.trim_ascii_end().to_vec();
        for raw in [crlf, no_newline] {
            assert_ne!(raw, SWAPS, "fixture must be non-canonical");
            let (fs, l) = seeded(PREFS);
            fs.put(&game_file(&l, FileKind::EntrySwaps), &raw);
            let mut s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
            assert!(s.dirty().is_empty());
            assert!(s.encode().unwrap().is_empty(), "unedited non-canonical file must not be rewritten");
            let before = fs.paths();
            let rep = s.save(&fs, &l, now()).unwrap();
            assert_eq!(fs.paths(), before);
            assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), raw);
            assert!(rep.lines.iter().any(|x| x.text == "Unchanged: entryswaps.dat"), "{:?}", rep.lines);
            // A real edit is dirty and saved.
            s.swaps_mut().unwrap().upsert(new_line());
            assert_eq!(s.dirty(), vec![FileKind::EntrySwaps]);
            let rep = s.save(&fs, &l, now()).unwrap();
            assert_eq!(rep.failures, 0, "{:?}", rep.lines);
            assert_ne!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), raw);
        }
    }

    /// Swap files are shown sorted A-Z from load; that order is the baseline, so an
    /// unsorted file is neither dirty nor rewritten until it is edited, then saved sorted.
    #[test]
    fn load_sorted_is_not_dirty() {
        let unsorted = b"1\nZaff,Trade,Talk-to\nbanker,Collect\nApple,Eat\nBanker,Bank\n";
        let (fs, l) = seeded(PREFS);
        fs.put(&game_file(&l, FileKind::EntrySwaps), unsorted);
        fs.put(&game_file(&l, FileKind::EntrySwapsAlt), unsorted);
        let mut s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        let names = |f: &SwapFile| f.lines.iter().map(|l| format!("{},{}", l.name, l.options.join(","))).collect::<Vec<_>>();
        let sorted = ["Apple,Eat", "banker,Collect", "Banker,Bank", "Zaff,Trade,Talk-to"];
        assert_eq!(names(s.swaps().ok().unwrap()), sorted);
        assert_eq!(names(s.swaps_alt().ok().unwrap()), sorted);
        assert!(s.dirty().is_empty(), "{:?}", s.dirty());
        assert!(s.encode().unwrap().is_empty(), "loading alone writes nothing");
        // A line out of place (as a model edit might leave it) is written sorted.
        s.swaps_alt_mut().unwrap().lines.push(SwapLine::from_csv("Aardvark,Pet"));
        let files = s.encode().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0], (FileKind::EntrySwapsAlt, b"1\nAardvark,Pet\nApple,Eat\nbanker,Collect\nBanker,Bank\nZaff,Trade,Talk-to\n".to_vec()));
    }

    #[test]
    fn discard_reverts_all_dirty_files_and_is_not_dirty() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        let (swaps, alt, prefs) = (s.swaps.clone(), s.swaps_alt.clone(), s.prefs.clone());
        s.swaps_mut().unwrap().upsert(new_line());
        s.swaps_alt_mut().unwrap().upsert(new_line());
        s.prefs_mut().unwrap().hidden_ground_items_mut().push("Discard me".into());
        assert_eq!(s.dirty().len(), 3);
        let before = fs.paths();
        s.discard();
        assert!(s.dirty().is_empty(), "{:?}", s.dirty());
        assert_eq!((&s.swaps, &s.swaps_alt, &s.prefs), (&swaps, &alt, &prefs));
        assert!(s.encode().unwrap().is_empty());
        assert_eq!(fs.paths(), before, "nothing is written");
        assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), SWAPS);
    }

    /// A session that can't be encoded saves nothing, says why in one short line, and
    /// logs it like every other failure.
    #[test]
    fn unencodable_session_saves_nothing_and_logs_it() {
        crate::test_log::init();
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        s.swaps_mut().unwrap().upsert(SwapLine::from_csv("Zz unsaveable,Wield\u{2192}"));
        let before = fs.paths();
        let rep = s.save(&fs, &l, now()).unwrap();
        assert_eq!(fs.paths(), before, "nothing written");
        assert_eq!(rep.failures, 1);
        let line = "Nothing saved: text cannot be written as Windows-1252: \"Wield\u{2192}\"";
        assert_eq!(rep.lines[0].text, line);
        let logged = crate::test_log::lines();
        assert!(logged.iter().any(|l| l == "Nothing saved: text that can't be written as Windows-1252"), "logged");
        assert!(!logged.iter().any(|l| l.contains("Wield")), "without the user's text");
    }

    /// A save's read-back clears the unsaved mark of each file not edited since the
    /// snapshot it wrote; a file edited meanwhile stays unsaved.
    #[test]
    fn adopt_saved_keeps_only_files_edited_since() {
        let (fs, l) = seeded(PREFS);
        let src = SaveTarget::Game(AccountId::fixture(Place::U0));
        let mut s = Session::load(&fs, &l, src.clone());
        s.swaps_mut().unwrap().upsert(new_line());
        s.prefs_mut().unwrap().hidden_ground_items_mut().push("Saved".into());
        let snapshot = s.clone();
        // Edited further while the snapshot is saved: entryswaps only.
        s.swaps_mut().unwrap().upsert(SwapLine::from_csv("Zz later,Eat"));
        assert_eq!(snapshot.save(&fs, &l, now()).unwrap().failures, 0);
        let saved = Session::load(&fs, &l, src);
        s.adopt_saved(&saved);
        assert_eq!(s.dirty(), vec![FileKind::EntrySwaps]);
        assert_eq!(s.encode().unwrap().iter().map(|(k, _)| *k).collect::<Vec<_>>(), vec![FileKind::EntrySwaps]);
        assert!(s.prefs().ok().unwrap().hidden_ground_items().iter().any(|n| n == "Saved"));
    }

    /// A file edited before the save's snapshot and again after it is measured against
    /// the saved bytes: edited back to how it was before the save, it is still written.
    #[test]
    fn adopt_saved_then_edit_back_is_written() {
        let (fs, l) = seeded(PREFS);
        let src = SaveTarget::Game(AccountId::fixture(Place::U0));
        let mut s = Session::load(&fs, &l, src.clone());
        s.prefs_mut().unwrap().hidden_ground_items_mut().push("Saved".into());
        let snapshot = s.clone();
        s.prefs_mut().unwrap().hidden_ground_items_mut().push("Later".into());
        assert_eq!(snapshot.save(&fs, &l, now()).unwrap().failures, 0);
        s.adopt_saved(&Session::load(&fs, &l, src.clone()));
        assert_eq!(s.dirty(), vec![FileKind::Preferences2], "edited since the snapshot");
        // Back to the bytes from before the save.
        let items = s.prefs_mut().unwrap().hidden_ground_items_mut();
        items.retain(|n| n != "Saved" && n != "Later");
        assert_eq!(s.encode().unwrap().iter().map(|(k, _)| *k).collect::<Vec<_>>(), vec![FileKind::Preferences2], "differs from the disk");
        assert_eq!(s.save(&fs, &l, now()).unwrap().failures, 0);
        assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), PREFS, "the disk is back too");
    }

    /// A reading where every read failed says nothing about the files.
    #[test]
    fn nothing_read_only_when_every_read_failed() {
        let (fs, l) = seeded(PREFS);
        let src = SaveTarget::Game(AccountId::fixture(Place::U0));
        assert!(!Session::load(&fs, &l, src.clone()).nothing_read());
        let base = AccountId::fixture(Place::U0).base(&l).unwrap().to_string_lossy().replace('\\', "/");
        fs.fail_reads_under(&format!("{base}/entryswaps.dat"));
        assert!(!Session::load(&fs, &l, src.clone()).nothing_read(), "one failed, the others read");
        fs.fail_reads_under(&base);
        assert!(Session::load(&fs, &l, src).nothing_read());
        assert!(!Session::load(&MemFs::new(), &l, SaveTarget::Game(AccountId::fixture(Place::U10))).nothing_read(), "all missing");
    }

    /// A draft's bytes become unsaved edits over the files as read now; bytes that don't
    /// parse are left out.
    #[test]
    fn apply_edits_makes_unsaved_edits() {
        let (fs, l) = seeded(PREFS);
        let src = SaveTarget::Game(AccountId::fixture(Place::U0));
        let mut edited = Session::load(&fs, &l, src.clone());
        edited.swaps_mut().unwrap().upsert(new_line());
        let files = edited.encode().unwrap();
        let mut s = Session::load(&fs, &l, src);
        let bad = s.apply_edits(files.iter().map(|(k, b)| (*k, b.as_slice())).chain([(FileKind::Preferences2, &b"\x06junk"[..])]));
        assert_eq!(bad, vec![FileKind::Preferences2]);
        assert_eq!(s.dirty(), vec![FileKind::EntrySwaps]);
        assert_eq!(s.encode().unwrap(), files, "saved as the draft holds them");
    }

    #[test]
    fn marked_but_unchanged_file_is_not_written() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        s.mark_changed(FileKind::Preferences2);
        assert_eq!(s.dirty(), vec![FileKind::Preferences2]);
        assert!(s.encode().unwrap().is_empty());
    }

    /// Any discovered account, not just the two the app used to know: its game folder
    /// (a save mirrors into its own `current/<key>/` and is refused while the game runs)
    /// and its working copies.
    #[test]
    fn opens_any_account_game_folder_and_copy() {
        let fs = MemFs::new();
        let l = Layout::android_default();
        let alt = AccountId::new(Place::U0, "1234567890123456789");
        let base = alt.base(&l).unwrap().to_string_lossy().replace('\\', "/");
        fs.put(&format!("{base}/entryswaps.dat"), SWAPS);
        let mut s = Session::load(&fs, &l, SaveTarget::Game(alt.clone()));
        assert!(matches!(s.swaps, Parsed::Ok(_)));
        s.swaps_mut().unwrap().upsert(new_line());
        fs.set_running(true);
        assert!(matches!(s.save(&fs, &l, now()), Err(Refused::GameRunning)));
        fs.set_running(false);
        let rep = s.save(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        let copy = format!("{SYNC}/current/u0-1234567890123456789/entryswaps.dat");
        assert_eq!(fs.get(&copy), fs.get(&format!("{base}/entryswaps.dat")));
        assert_eq!(fs.get(&cur_file(FileKind::EntrySwaps)), None, "the main u0 account's copy is untouched");
        let s = Session::load(&fs, &l, SaveTarget::current(&l, &alt));
        assert!(matches!(s.swaps, Parsed::Ok(_)));
        assert_eq!(s.swaps_alt, Parsed::Missing);
    }

    #[test]
    fn pc_folder_opened_with_another_spelling_is_guarded() {
        let fs = MemFs::new();
        let mut l = Layout::android_default();
        l.pc_users = Some(PathBuf::from(r"C:\Nope\Pc\Users"));
        let dir = PathBuf::from(r"\\?\c:\nope\pc\users\123\");
        fs.put(&dir.join("entryswaps.dat").to_string_lossy(), SWAPS);
        let src = SaveTarget::Folder { dir, backup_dir: PathBuf::from("/s/osrs_backups/pc-123") };
        let mut s = Session::load(&fs, &l, src);
        s.swaps_mut().unwrap().upsert(new_line());
        fs.set_running(true);
        assert!(matches!(s.save(&fs, &l, now()), Err(Refused::GameRunning)));
    }

    fn game() -> SaveTarget {
        SaveTarget::Game(AccountId::fixture(Place::U0))
    }

    fn edit_ground(s: &mut Session, name: &str) {
        s.prefs_mut().unwrap().hidden_ground_items_mut().push(name.to_string());
        s.note_edit(Area::GroundItems);
    }

    fn edit_swaps(s: &mut Session, name: &str) {
        s.swaps_mut().unwrap().upsert(SwapLine::from_csv(&format!("{name},Drop,Use")));
        s.note_edit(Area::Swaps);
    }

    #[test]
    fn edit_count_by_area() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        assert_eq!(s.changes(), 0);
        edit_swaps(&mut s, "Zz one");
        edit_swaps(&mut s, "Zz two");
        edit_ground(&mut s, "Zz ground");
        assert_eq!(s.changes(), 3);
        assert_eq!(s.changes_by_area(), vec![(Area::Swaps, 2), (Area::GroundItems, 1)]);
        assert_eq!(Area::ShiftSwaps.label(), "Shift-click swaps");
    }

    #[test]
    fn edit_back_to_baseline_counts_zero() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_ground(&mut s, "Zz ground");
        assert_eq!(s.changes(), 1);
        s.prefs_mut().unwrap().hidden_ground_items_mut().pop();
        s.note_edit(Area::GroundItems);
        assert_eq!(s.changes(), 0);
        assert!(s.changes_by_area().is_empty());
    }

    #[test]
    fn count_resets_on_discard_and_load() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_swaps(&mut s, "Zz one");
        assert_eq!(s.changes(), 1);
        s.discard();
        assert_eq!(s.changes(), 0);
        edit_swaps(&mut s, "Zz one");
        let fresh = Session::load(&fs, &l, game());
        assert_eq!(fresh.changes(), 0);
    }

    #[test]
    fn apply_edits_counts_one_per_file() {
        let (fs, l) = seeded(PREFS);
        let mut e = Session::load(&fs, &l, game());
        edit_swaps(&mut e, "Zz one");
        edit_ground(&mut e, "Zz ground");
        let files = e.encode().unwrap();
        let mut s = Session::load(&fs, &l, game());
        s.apply_edits(files.iter().map(|(k, b)| (*k, b.as_slice())));
        assert_eq!(s.changes_by_area(), vec![(Area::Swaps, 1), (Area::BankTags, 1)]);
    }

    #[test]
    fn adopt_saved_resets_counts() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_swaps(&mut s, "Zz one");
        s.save(&fs, &l, now()).unwrap();
        let back = Session::load(&fs, &l, game());
        s.adopt_saved(&back);
        assert_eq!(s.changes(), 0);
    }

    #[test]
    fn changed_on_disk_sees_game_writes() {
        let (fs, l) = seeded(PREFS);
        let s = Session::load(&fs, &l, game());
        assert!(s.changed_on_disk(&fs, &l).is_empty());
        fs.put(&game_file(&l, FileKind::Preferences2), b"other bytes");
        assert_eq!(s.changed_on_disk(&fs, &l), vec![FileKind::Preferences2]);
    }

    #[test]
    fn reload_kinds_keeps_other_edits() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_swaps(&mut s, "Zz one");
        edit_ground(&mut s, "Zz ground");
        let rev = s.revision();
        let mut p = Prefs::parse(PREFS).unwrap();
        p.hidden_ground_items_mut().push("Zz game wrote".into());
        fs.put(&game_file(&l, FileKind::Preferences2), &p.to_bytes().unwrap());
        s.reload_kinds(&fs, &l, &[FileKind::Preferences2]);
        assert_ne!(s.revision(), rev);
        assert_eq!(s.changes_by_area(), vec![(Area::Swaps, 1)]);
        assert_eq!(s.dirty(), vec![FileKind::EntrySwaps]);
        assert!(s.prefs().ok().unwrap().hidden_ground_items().contains(&"Zz game wrote".to_string()));
        assert!(s.changed_on_disk(&fs, &l).is_empty());
    }
}
