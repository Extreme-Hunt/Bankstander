//! An open set of game files: what was read, what parsed, and what changed.
//!
//! Only files that parsed (`Parsed::Ok`) can be edited or saved. A file the formats
//! crate doesn't understand is `Locked` and left exactly as it is; a copy to other
//! accounts still moves it, since it copies bytes. A file in a version the formats crate
//! doesn't know that reads cleanly with the known layout is parsed, but read only until
//! that version is accepted (see `versions`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use chrono::{DateTime, Utc};
use osrs_formats::{FormatError, Prefs, SwapFile};
use osrs_sync::{same_version, save_profile, version_of, FileKind, Fs, Layout, Refused, Report, SaveTarget, Unusable, Versions};

use crate::swaps_state::sort_lines;

/// What kind of edit can't be written, without quoting it (the text may be private):
/// for the log.
pub fn error_kind(e: &FormatError) -> &'static str {
    match e {
        FormatError::Unencodable { .. } => "text that can't be written as Windows-1252",
        FormatError::Malformed { .. } => "a name or option with a comma or line break",
        _ => "a file that can't be written",
    }
}

/// The part of the editor `kind`'s edits come from, for a message.
fn where_label(kind: FileKind) -> &'static str {
    match kind {
        FileKind::EntrySwaps => Area::Swaps.label(),
        FileKind::EntrySwapsAlt => Area::ShiftSwaps.label(),
        FileKind::Preferences2 => "Bank tags or Ground items",
    }
}

/// Why `kind`'s edits can't be saved, naming the text and where it is, for the person
/// who typed it (on screen only; the log uses [`error_kind`]). `ground_item` says the text
/// is a hidden ground item rather than a bank tag, for the preferences file.
fn error_text(kind: FileKind, e: &FormatError, ground_item: bool) -> String {
    let place = match kind {
        FileKind::EntrySwaps => "swap",
        FileKind::EntrySwapsAlt => "shift-click swap",
        FileKind::Preferences2 if ground_item => "hidden ground item",
        FileKind::Preferences2 => "bank tag",
    };
    match e {
        FormatError::Unencodable { text } => match osrs_formats::first_unencodable(text) {
            Some(c) => format!("Can't save: the {place} \"{text}\" has a character the game can't store ({c})"),
            None => format!("Can't save: {text}"),
        },
        FormatError::Malformed { what, .. } => format!("Can't save: {what} (in {})", where_label(kind)),
        _ => format!("Can't save: {}", error_kind(e)),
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
    #[cfg(test)]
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

/// The most undo steps a session keeps; the oldest goes first.
pub const UNDO_STEPS: usize = 50;

/// A remove or reorder just made, for an Undo toast: `Removed "Bucket"`.
#[derive(Debug, Clone, PartialEq)]
pub struct Snack {
    pub text: String,
}

/// One file's parsed model, as kept by an undo step.
#[derive(Debug, Clone)]
enum Model {
    Swaps(Parsed<SwapFile>),
    SwapsAlt(Parsed<SwapFile>),
    Prefs(Parsed<Prefs>),
}

impl Model {
    fn kind(&self) -> FileKind {
        match self {
            Model::Swaps(_) => FileKind::EntrySwaps,
            Model::SwapsAlt(_) => FileKind::EntrySwapsAlt,
            Model::Prefs(_) => FileKind::Preferences2,
        }
    }
}

/// A model as an undo step keeps it; made only in this module (see [`Editable`]).
pub struct Kept(Model);

/// A file's parsed model that [`Session::commit`] edits: [`SwapFile`] (entryswaps and
/// entryswapsalt) or [`Prefs`] (preferences2). Its two functions take or make what only
/// a `Session` holds, so outside this module they are of no use: the one way to change a
/// model is `commit`.
pub trait Editable: Clone + PartialEq + Sized {
    /// `kind`'s model of these, if `kind` is a file of this type.
    fn pick<'a>(swaps: &'a mut Parsed<SwapFile>, swaps_alt: &'a mut Parsed<SwapFile>, prefs: &'a mut Parsed<Prefs>, kind: FileKind) -> Option<&'a mut Parsed<Self>>;
    /// `kind`'s model `p`, as an undo step keeps it.
    fn kept(p: Parsed<Self>, kind: FileKind) -> Kept;
}

impl Editable for SwapFile {
    fn pick<'a>(swaps: &'a mut Parsed<SwapFile>, swaps_alt: &'a mut Parsed<SwapFile>, _: &'a mut Parsed<Prefs>, kind: FileKind) -> Option<&'a mut Parsed<Self>> {
        match kind {
            FileKind::EntrySwaps => Some(swaps),
            FileKind::EntrySwapsAlt => Some(swaps_alt),
            FileKind::Preferences2 => None,
        }
    }

    fn kept(p: Parsed<Self>, kind: FileKind) -> Kept {
        Kept(if kind == FileKind::EntrySwapsAlt { Model::SwapsAlt(p) } else { Model::Swaps(p) })
    }
}

impl Editable for Prefs {
    fn pick<'a>(_: &'a mut Parsed<SwapFile>, _: &'a mut Parsed<SwapFile>, prefs: &'a mut Parsed<Prefs>, kind: FileKind) -> Option<&'a mut Parsed<Self>> {
        (kind == FileKind::Preferences2).then_some(prefs)
    }

    fn kept(p: Parsed<Self>, _: FileKind) -> Kept {
        Kept(Model::Prefs(p))
    }
}

/// What undo (or redo) puts back: one file's model and the edit counts of that moment.
#[derive(Debug, Clone)]
struct Step {
    model: Model,
    counts: HashMap<Area, usize>,
}

/// What is unsaved, worked out once per revision.
#[derive(Debug, Clone, Default)]
struct Dirty {
    /// See [`Session::dirty`].
    files: Vec<FileKind>,
    /// The preferences2 areas that differ from the file as read (see `prefs_areas`).
    prefs_areas: Vec<Area>,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub source: SaveTarget,
    swaps: Parsed<SwapFile>,
    swaps_alt: Parsed<SwapFile>,
    prefs: Parsed<Prefs>,
    /// The bytes of every file that was read (or, after a save, written).
    original: HashMap<FileKind, Vec<u8>>,
    /// What each parsed file encodes to as loaded. The model normalises CRLF, blank
    /// lines and a missing final newline, so this (not `original`) is what "unchanged"
    /// means: an unedited file is never dirty and never written.
    baseline: HashMap<FileKind, Vec<u8>>,
    /// [`Session::dirty`] as of this revision; emptied whenever the revision, a
    /// baseline or the counts change.
    dirty: OnceLock<Dirty>,
    /// See [`Session::revision`].
    revision: u64,
    /// Files whose read failed (not "missing": su refused, say).
    unread: HashSet<FileKind>,
    /// Edits made since load, by area; see `note_edit`.
    counts: HashMap<Area, usize>,
    /// Undo steps, oldest first (at most [`UNDO_STEPS`]), and the steps undone, latest
    /// last. Both only ever hold states of this reading of the files: a load, save,
    /// discard or reload empties them.
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    /// The latest remove or reorder, until taken.
    snack: Option<Snack>,
    /// The versions the user said to edit anyway: a file in another version the formats
    /// crate doesn't know is read only (see [`Session::read_only`]).
    versions: Versions,
    /// The revision whose undo history this session may take over (see
    /// [`Session::keep_history_from`]): its own, or for a snapshot the session's it was
    /// taken of.
    history_of: u64,
    /// A read-only file an edit was tried on (see [`Session::tried_read_only`]), until taken.
    tried: Option<FileKind>,
}

/// A three-way merge of a file's edits with the file on disk now (see
/// [`Session::merge_with_disk`]): what both sides changed differently, named for the user
/// (`bank tag "farming"`, `the swap for "Coins"`). With none it is clean.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Merge {
    pub clashes: Vec<String>,
}

impl Merge {
    pub fn clean(&self) -> bool {
        self.clashes.is_empty()
    }
}

/// An open session and the layout its save uses (where `current/` and the backups are).
#[derive(Debug, Clone)]
pub struct Workspace {
    pub session: Session,
    pub layout: Layout,
    /// A folder session's newest game file time, when it was read: when the copy was
    /// last written ("Copy 17 Dec 12:58"). `None` for the game's own files, and when no
    /// time is known.
    pub copy_at: Option<DateTime<Utc>>,
}

impl Workspace {
    /// Reads `source` (see [`Session::load`]); a folder's file times too, in one batch.
    pub fn load(fs: &dyn Fs, layout: Layout, source: SaveTarget) -> Workspace {
        let copy_at = match &source {
            SaveTarget::Game(_) => None,
            SaveTarget::Folder { .. } => {
                let paths: Vec<PathBuf> = FileKind::ALL.into_iter().filter_map(|k| file_path(&layout, &source, k)).collect();
                fs.stat_many(&paths).into_iter().filter_map(|i| i.ok()??.modified).max().map(DateTime::<Utc>::from)
            }
        };
        Workspace { session: Session::load(fs, &layout, source), layout, copy_at }
    }

    /// The same session without its undo steps ([`Session::snapshot`]), for a job.
    pub fn snapshot(&self) -> Workspace {
        Workspace { session: self.session.snapshot(), layout: self.layout.clone(), copy_at: self.copy_at }
    }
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

/// A swap file as read (see `parse`). One that doesn't parse because it is empty or its
/// first line is no version number is locked with the reason the sync gives
/// (`osrs_sync::looks_damaged_at_rest`), not as an unknown version "".
fn parse_swaps(read: &Result<Option<Vec<u8>>, String>, kind: FileKind) -> Parsed<SwapFile> {
    match (parse(read, parse_sorted), read) {
        (Parsed::Locked(e), Ok(Some(b))) => Parsed::Locked(osrs_sync::looks_damaged_at_rest(kind, b).unwrap_or(e)),
        (p, _) => p,
    }
}

/// A swap file as the editor shows it: lines A-Z (spec addendum 4). This order is the
/// baseline, so loading an unsorted file doesn't mark it changed.
fn parse_sorted(b: &[u8]) -> Result<SwapFile, FormatError> {
    let mut f = SwapFile::parse_any_version(b)?;
    sort_lines(&mut f);
    Ok(f)
}

/// A swap file's bytes as saved: lines A-Z.
fn encode_sorted(f: &SwapFile) -> Result<Vec<u8>, FormatError> {
    let mut f = f.clone();
    sort_lines(&mut f);
    f.to_bytes()
}

/// The areas in which `mine` differs from `theirs`: hidden ground items, bank tags (any
/// other difference), or both. Bank tags if they don't differ at all.
fn prefs_areas(mine: &Prefs, theirs: &Prefs) -> Vec<Area> {
    let without_ground = |p: &Prefs| {
        let mut p = p.clone();
        p.hidden_ground_items_mut().clear();
        p
    };
    let ground = mine.hidden_ground_items() != theirs.hidden_ground_items();
    let bank = without_ground(mine) != without_ground(theirs);
    match (bank, ground) {
        (false, true) => vec![Area::GroundItems],
        (true, true) => vec![Area::BankTags, Area::GroundItems],
        _ => vec![Area::BankTags],
    }
}

/// The most names the change sheet gives an area (see `Session::changes_named_by_area`).
const NAMED: usize = 5;

/// The areas in which `mine`, a changed `kind` file (a draft's), differs from `opened`,
/// the file it was changed from (`None`: there was none). Of preferences2, both areas
/// when either can't be read.
pub fn areas_changed(kind: FileKind, mine: &[u8], opened: Option<&[u8]>) -> Vec<Area> {
    match kind {
        FileKind::Preferences2 => match (Prefs::parse_any_version(mine), opened.map(Prefs::parse_any_version)) {
            (Ok(mine), Some(Ok(theirs))) => prefs_areas(&mine, &theirs),
            _ => vec![Area::BankTags, Area::GroundItems],
        },
        k => vec![Area::of_file(k)],
    }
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
        let revision = next_revision();
        let mut s = Session {
            swaps: parse_swaps(&reads[&FileKind::EntrySwaps], FileKind::EntrySwaps),
            swaps_alt: parse_swaps(&reads[&FileKind::EntrySwapsAlt], FileKind::EntrySwapsAlt),
            prefs: parse(&reads[&FileKind::Preferences2], Prefs::parse_any_version),
            source,
            original,
            baseline: HashMap::new(),
            dirty: OnceLock::new(),
            revision,
            unread,
            counts: HashMap::new(),
            undo: VecDeque::new(),
            redo: Vec::new(),
            snack: None,
            versions: Versions::default(),
            history_of: revision,
            tried: None,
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

    /// This session without its undo and redo steps (each a whole model): what a draft
    /// keeps of it, and what a disk check reads against. The same revision, files, edits
    /// and counts; put back in place of this session, it takes this one's history (see
    /// [`Self::keep_history_from`]).
    pub fn snapshot(&self) -> Session {
        Session {
            source: self.source.clone(),
            swaps: self.swaps.clone(),
            swaps_alt: self.swaps_alt.clone(),
            prefs: self.prefs.clone(),
            original: self.original.clone(),
            baseline: self.baseline.clone(),
            dirty: self.dirty.clone(),
            revision: self.revision,
            unread: self.unread.clone(),
            counts: self.counts.clone(),
            undo: VecDeque::new(),
            redo: Vec::new(),
            snack: None,
            versions: self.versions.clone(),
            history_of: self.revision,
            tried: None,
        }
    }

    /// `kind`'s bytes as read (or as a save wrote them); `None` if it was missing or
    /// couldn't be read.
    pub fn original(&self, kind: FileKind) -> Option<&[u8]> {
        self.original.get(&kind).map(Vec::as_slice)
    }

    /// Whether any file was read.
    pub fn read_any(&self) -> bool {
        !self.original.is_empty()
    }

    /// A save wrote `bytes` to `kind`, and its read-back is not taken in (it failed on
    /// another file): they are what is on disk now, so the next check doesn't take them
    /// for the game's changes. Not an edit: the model and what is unsaved stay.
    pub fn note_written(&mut self, kind: FileKind, bytes: Vec<u8>) {
        self.original.insert(kind, bytes);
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
            let (Some(Ok(_)), Some(theirs)) = (self.encoded(k), saved.baseline.get(&k)) else { continue };
            self.baseline.insert(k, theirs.clone());
            match saved.original.get(&k) {
                Some(b) => self.original.insert(k, b.clone()),
                None => self.original.remove(&k),
            };
        }
        self.dirty = OnceLock::new();
        self.clear_undo();
        // What was counted is saved now. A file edited since is still unsaved, but the
        // edits since can't be told apart: each area it differs in counts as one.
        self.counts.clear();
        for k in self.dirty() {
            let areas = match (k, self.prefs.ok(), saved.prefs.ok()) {
                (FileKind::Preferences2, Some(mine), Some(theirs)) => prefs_areas(mine, theirs),
                _ => vec![Area::of_file(k)],
            };
            for a in areas {
                self.counts.insert(a, 1);
            }
        }
    }

    /// Counts one edit in `area`; see `commit`.
    fn note_edit(&mut self, area: Area) {
        *self.counts.entry(area).or_insert(0) += 1;
        // An unencodable file is unsaved only once edited (see `dirty`).
        self.dirty = OnceLock::new();
    }

    /// Edits not yet saved, over all areas; see `changes_by_area`.
    pub fn changes(&self) -> usize {
        self.changes_by_area().iter().map(|(_, n)| n).sum()
    }

    /// Edits not yet saved, per area (non-zero areas only, in `Area::ALL` order). An area
    /// whose file encodes to its loaded bytes counts 0: edited back is not an edit. So does
    /// a preferences2 area that is as read while the other one differs.
    pub fn changes_by_area(&self) -> Vec<(Area, usize)> {
        let dirty = self.unsaved();
        Area::ALL
            .into_iter()
            .filter_map(|a| {
                let n = self.counts.get(&a).copied().unwrap_or(0);
                let differs = dirty.files.contains(&a.file()) && (a.file() != FileKind::Preferences2 || dirty.prefs_areas.contains(&a));
                (n > 0 && differs).then_some((a, n))
            })
            .collect()
    }

    /// [`Self::changes_by_area`], each area with the names that differ from the file as
    /// read: bank tags (added, removed or changed; a renamed tag by both names), swap
    /// lines (Swaps, Shift-click swaps), hidden ground items (added or removed). A-Z, at
    /// most [`NAMED`], then "…". Worked out anew each call: for the change sheet, not
    /// for every frame of a screen.
    pub fn changes_named_by_area(&self) -> Vec<(Area, usize, Vec<String>)> {
        self.changes_by_area().into_iter().map(|(a, n)| (a, n, self.names_changed(a))).collect()
    }

    /// The names `area` differs in from the file as read (see `changes_named_by_area`).
    fn names_changed(&self, area: Area) -> Vec<String> {
        let as_read = self.baseline.get(&area.file());
        let mut names: Vec<String> = match area {
            Area::Swaps | Area::ShiftSwaps => {
                let mine = if area == Area::Swaps { &self.swaps } else { &self.swaps_alt };
                let theirs = as_read.and_then(|b| SwapFile::parse_any_version(b).ok()).map(|f| f.lines).unwrap_or_default();
                let mine = mine.ok().map(|f| f.lines.as_slice()).unwrap_or_default();
                let (a, b): (HashSet<_>, HashSet<_>) = (mine.iter().collect(), theirs.iter().collect());
                a.symmetric_difference(&b).map(|l| l.name.clone()).collect()
            }
            Area::BankTags | Area::GroundItems => {
                let theirs = as_read.and_then(|b| Prefs::parse_any_version(b).ok());
                let (Some(mine), Some(theirs)) = (self.prefs.ok(), theirs) else { return Vec::new() };
                if area == Area::GroundItems {
                    let (a, b): (HashSet<&String>, HashSet<&String>) = (mine.hidden_ground_items().iter().collect(), theirs.hidden_ground_items().iter().collect());
                    a.symmetric_difference(&b).map(|n| n.to_string()).collect()
                } else {
                    let tags = |p: &Prefs| osrs_formats::read_tags(p).unwrap_or_default();
                    let (mine, theirs) = (tags(mine), tags(&theirs));
                    // A tag by its name; its slot is where it is stored, not a change.
                    let same = |t: &osrs_formats::BankTag, others: &[osrs_formats::BankTag]| {
                        others.iter().any(|o| o.name == t.name && o.icon == t.icon && o.items == t.items)
                    };
                    let added = mine.iter().filter(|t| !same(t, &theirs));
                    let removed = theirs.iter().filter(|t| !same(t, &mine));
                    added.chain(removed).map(|t| t.name.clone()).collect()
                }
            }
        };
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        if names.len() > NAMED {
            names.truncate(NAMED);
            names.push("…".into());
        }
        names
    }

    /// The areas with unsaved changes: those whose file is unsaved (see [`Self::dirty`]);
    /// of preferences2, the areas that differ from the file as read. In `Area::ALL` order.
    pub fn areas_unsaved(&self) -> Vec<Area> {
        let dirty = self.unsaved();
        Area::ALL.into_iter().filter(|a| dirty.files.contains(&a.file()) && (a.file() != FileKind::Preferences2 || dirty.prefs_areas.contains(a))).collect()
    }

    /// The files whose bytes on disk now differ from what this session read (or that
    /// appeared or went away). A read that fails counts as unchanged, so a flaky read
    /// never makes a reload. A file without edits that looks mid-write (cut short, say:
    /// the game or a restore is writing it) counts as unchanged too, so the next check
    /// reads it again once written; one with unsaved edits (see `dirty`) counts whatever
    /// it holds, so Save asks before writing over it. A swap file whose only flaw is a
    /// missing final newline (saved by Notepad) is mid-write only while the game runs:
    /// the game is asked then, and only then (a failed check counts as running).
    pub fn changed_on_disk(&self, fs: &dyn Fs, l: &Layout) -> Vec<FileKind> {
        let dirty = self.dirty();
        let mut running = None;
        let mut whole = |k: FileKind, now: &[u8]| {
            osrs_sync::looks_damaged(k, now).is_none()
                || (osrs_sync::looks_damaged_at_rest(k, now).is_none() && !*running.get_or_insert_with(|| fs.game_running().unwrap_or(true)))
        };
        FileKind::ALL
            .into_iter()
            .filter(|&k| match read(fs, l, &self.source, k) {
                Ok(Some(now)) => Some(&now) != self.original.get(&k) && (dirty.contains(&k) || whole(k, &now)),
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
            self.take_read(k, r);
        }
        self.clear_undo();
        self.bump();
    }

    /// `k` as `r` read it (model, original and baseline), its counts dropped; the caller
    /// clears the undo steps and bumps the revision.
    fn take_read(&mut self, k: FileKind, r: Result<Option<Vec<u8>>, String>) {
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
            FileKind::EntrySwaps | FileKind::EntrySwapsAlt => {
                let p = parse_swaps(&r, k);
                if k == FileKind::EntrySwaps {
                    self.swaps = p;
                } else {
                    self.swaps_alt = p;
                }
            }
            FileKind::Preferences2 => self.prefs = parse(&r, Prefs::parse_any_version),
        }
        match self.encoded(k) {
            Some(Ok(b)) => self.baseline.insert(k, b),
            _ => self.baseline.remove(&k),
        };
        self.counts.retain(|a, _| a.file() != k);
    }

    /// A draft's edits of `kind` put back over the file as read now, which the game
    /// changed since: `edited` (the draft's bytes, made over `opened`, the bytes the draft's
    /// session was opened from) merged with it as Keep my changes merges
    /// ([`Self::merge_with_disk`]: `opened` is the base, `edited` mine, the file now
    /// theirs). Afterwards the file now is what was read, and the merge is the unsaved
    /// model, counted as `apply_edits` counts. `None`, and nothing changes, when `kind`
    /// wasn't read now or can't be edited, or either draft side doesn't parse.
    pub fn merge_draft(&mut self, kind: FileKind, opened: &[u8], edited: &[u8]) -> Option<Merge> {
        if self.locked_reason(kind).is_some() {
            return None;
        }
        let now = self.original.get(&kind)?.clone();
        let mut trial = self.clone();
        trial.take_read(kind, Ok(Some(opened.to_vec())));
        if !trial.apply_edits([(kind, edited)]).is_empty() {
            return None;
        }
        let m = trial.merge_with_disk(kind, &now)?;
        *self = trial;
        Some(m)
    }

    /// Merges `kind`'s edits with `disk`, the file as it is on disk now, three ways (see
    /// `Prefs::merge`, `SwapFile::merge`): what was read is the base, the model is mine,
    /// `disk` is theirs. Afterwards `disk` is what was read (original and baseline) and the
    /// model is the merge: the user's changes, over the game's, still unsaved and counted
    /// as before; where both changed the same tag or menu (the returned clashes) the
    /// user's is taken. A new reading of the file, so no undo step of it goes back past
    /// it (those of the other files stay). `None`, and nothing changes, when `kind` isn't
    /// edited as parsed, is read only, or `disk` doesn't parse or is another version.
    pub fn merge_with_disk(&mut self, kind: FileKind, disk: &[u8]) -> Option<Merge> {
        let base = self.baseline.get(&kind)?;
        // One version on all three sides (see `version_clash`), and one that may be edited
        // (osrs-sync's rule, `Versions::check`).
        let one = same_version(&version_of(kind, base), &version_of(kind, disk)) && self.version(kind).is_some_and(|v| same_version(&v, &version_of(kind, base)));
        if !one || self.read_only(kind).is_some() || self.versions.check(kind, disk).is_err() {
            return None;
        }
        // Everything that can fail comes before the model is replaced.
        let (baseline, clashes) = match kind {
            FileKind::EntrySwaps | FileKind::EntrySwapsAlt => {
                let model = if kind == FileKind::EntrySwaps { &mut self.swaps } else { &mut self.swaps_alt };
                let theirs = parse_sorted(disk).ok()?;
                let mut m = SwapFile::merge(&parse_sorted(base).ok()?, model.ok()?, &theirs);
                let baseline = encode_sorted(&theirs).ok()?;
                sort_lines(&mut m.value);
                // The version as the game's file writes it ("01" stays "01").
                m.value.header = theirs.header.clone();
                *model = Parsed::Ok(m.value);
                (baseline, m.clashes)
            }
            FileKind::Preferences2 => {
                let theirs = Prefs::parse_any_version(disk).ok()?;
                let mut m = Prefs::merge(&Prefs::parse_any_version(base).ok()?, self.prefs.ok()?, &theirs);
                m.value.version = theirs.version;
                let baseline = theirs.to_bytes().ok()?;
                self.prefs = Parsed::Ok(m.value);
                (baseline, m.clashes)
            }
        };
        self.original.insert(kind, disk.to_vec());
        self.baseline.insert(kind, baseline);
        self.unread.remove(&kind);
        self.undo.retain(|s| s.model.kind() != kind);
        self.redo.retain(|s| s.model.kind() != kind);
        self.carry_counts(&[kind]);
        self.snack = None;
        self.bump();
        Some(Merge { clashes })
    }

    /// [`Self::merge_with_disk`] with `kind` as it is on disk now; `None` if it can't be
    /// read (or is missing).
    pub fn merge_from_disk(&mut self, fs: &dyn Fs, l: &Layout, kind: FileKind) -> Option<Merge> {
        let disk = read(fs, l, &self.source, kind).ok()??;
        self.merge_with_disk(kind, &disk)
    }

    /// A new revision: the models (or what they are measured against) changed. Everything
    /// that changes a model calls it, since `dirty()` is worked out once per revision (it
    /// runs every frame) and jobs compare revisions before replacing the session.
    fn bump(&mut self) {
        self.revision = next_revision();
        self.dirty = OnceLock::new();
    }

    /// Changes on every load, edit, undo, redo and discard, and is unique in this run: a
    /// session with the revision of an earlier snapshot (its clone) is that same session
    /// with no edit since. A job that started from a snapshot checks it before replacing the
    /// session, so edits made meanwhile (on another screen) are never lost.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Resets every file to what was loaded, writing nothing: afterwards nothing is
    /// dirty. Callers holding view state tied to the models (selections, line numbers)
    /// must reset it as after a reload.
    pub fn discard(&mut self) {
        for kind in FileKind::ALL {
            // A swaps file that wasn't there (started, or put in from a draft) goes again.
            if kind != FileKind::Preferences2 && !self.original.contains_key(&kind) && self.locked_reason(kind).is_none() {
                match kind {
                    FileKind::EntrySwaps => self.swaps = Parsed::Missing,
                    _ => self.swaps_alt = Parsed::Missing,
                }
                self.baseline.remove(&kind);
                continue;
            }
            let Some(b) = self.baseline.get(&kind) else { continue };
            // The baseline is what the parsed model encoded to, so it parses again.
            match kind {
                FileKind::EntrySwaps => self.swaps = parse(&Ok(Some(b.clone())), parse_sorted),
                FileKind::EntrySwapsAlt => self.swaps_alt = parse(&Ok(Some(b.clone())), parse_sorted),
                FileKind::Preferences2 => self.prefs = parse(&Ok(Some(b.clone())), Prefs::parse_any_version),
            }
        }
        self.counts.clear();
        self.clear_undo();
        self.bump();
    }

    /// Applies a draft's edited bytes as unsaved edits (see `drafts`), counting one per
    /// file (preferences2: one per area it differs in): each file's model
    /// becomes what its bytes parse to, marked changed, over the file read now. A locked
    /// file is never made an edit (it is never written), and bytes that don't parse are
    /// left out; their kinds are returned, as are those of a read-only file and of bytes in
    /// another version than the file read now (or, for a missing file, in a version not
    /// accepted). The caller decides whether a missing file may take a draft
    /// (`drafts::check`).
    pub fn apply_edits<'a>(&mut self, files: impl IntoIterator<Item = (FileKind, &'a [u8])>) -> Vec<FileKind> {
        let files: Vec<(FileKind, &[u8])> = files.into_iter().collect();
        let kinds: Vec<FileKind> = files.iter().map(|(k, _)| *k).collect();
        // A draft put back is not a step to undo: those files' steps go; the other files'
        // stay (a held file put in mid-session, I2).
        self.undo.retain(|s| files.iter().all(|(k, _)| s.model.kind() != *k));
        self.redo.retain(|s| files.iter().all(|(k, _)| s.model.kind() != *k));
        self.snack = None;
        let mut bad = Vec::new();
        for (kind, b) in files {
            // Only in the version of the file read now (any, if it is missing), and one
            // that may be edited.
            let v = version_of(kind, b);
            let other = self.version(kind).is_some_and(|now| !same_version(&now, &v));
            if self.locked_reason(kind).is_some() || self.read_only(kind).is_some() || other || !self.editable(kind, b) {
                bad.push(kind);
                continue;
            }
            let ok = match kind {
                FileKind::EntrySwaps => parse_sorted(b).map(|f| self.swaps = Parsed::Ok(f)).is_ok(),
                FileKind::EntrySwapsAlt => parse_sorted(b).map(|f| self.swaps_alt = Parsed::Ok(f)).is_ok(),
                FileKind::Preferences2 => Prefs::parse_any_version(b).map(|p| self.prefs = Parsed::Ok(p)).is_ok(),
            };
            if ok {
                self.bump();
                let as_read = || self.baseline.get(&kind).and_then(|b| Prefs::parse_any_version(b).ok());
                let areas = match (kind, self.prefs.ok()) {
                    (FileKind::Preferences2, Some(mine)) => as_read().map_or_else(|| vec![Area::of_file(kind)], |theirs| prefs_areas(mine, &theirs)),
                    _ => vec![Area::of_file(kind)],
                };
                for a in areas {
                    self.note_edit(a);
                }
            } else {
                bad.push(kind);
            }
        }
        let applied: Vec<FileKind> = kinds.into_iter().filter(|k| !bad.contains(k)).collect();
        self.carry_counts(&applied);
        bad
    }

    /// The undo and redo steps kept when `kinds` were read anew or put in (their own steps
    /// gone) take this session's counts of `kinds`: undoing another file's step then
    /// leaves theirs as they are now (as `keep_history_from` does).
    fn carry_counts(&mut self, kinds: &[FileKind]) {
        let now: Vec<(Area, usize)> = self.counts.iter().filter(|(a, _)| kinds.contains(&a.file())).map(|(a, n)| (*a, *n)).collect();
        for s in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            s.counts.retain(|a, _| !kinds.contains(&a.file()));
            s.counts.extend(now.iter().copied());
        }
    }

    /// The one way to edit a model. `edit` gets `area`'s file's model as it is and a copy
    /// to change, and returns the snack (the Undo toast's text of a remove or reorder;
    /// see `take_snack`) or refuses (`Err`, returned as is). Only a copy that differs from
    /// the model is an edit, made whole here: the model as it was becomes an undo step
    /// (the steps undone can't be redone after it), the copy takes its place, the session
    /// gets a new revision (so a job started before never replaces it) and the edit is
    /// counted in `area`. Returns whether it was. A locked, missing or read-only file is
    /// never edited (`edit` doesn't run).
    ///
    /// The models change otherwise only by a new reading of the files, never an edit of
    /// the user's: load, `reload_kinds`, `merge_with_disk` (Keep my changes), `discard`,
    /// `apply_edits` and `merge_draft` (a draft put back), `undo` and `redo`. Each is in this module and
    /// gets a new revision too.
    pub fn commit<M: Editable, E>(&mut self, area: Area, edit: impl FnOnce(&M, &mut M) -> Result<Option<String>, E>) -> Result<bool, E> {
        let kind = area.file();
        if self.tried_read_only(kind) {
            return Ok(false);
        }
        let Some(slot) = M::pick(&mut self.swaps, &mut self.swaps_alt, &mut self.prefs, kind) else {
            debug_assert!(false, "{area:?} is not an edit to a {}", std::any::type_name::<M>());
            return Ok(false);
        };
        let Some(now) = slot.ok() else { return Ok(false) };
        let mut trial = now.clone();
        let snack = edit(now, &mut trial)?;
        if trial == *now {
            return Ok(false);
        }
        let was = std::mem::replace(slot, Parsed::Ok(trial));
        self.undo.push_back(Step { model: M::kept(was, kind).0, counts: self.counts.clone() });
        if self.undo.len() > UNDO_STEPS {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.snack = snack.map(|text| Snack { text });
        self.bump();
        self.note_edit(area);
        Ok(true)
    }

    /// Test-only: keeps `kind`'s model and counts as an undo step, as `commit` does, for
    /// the tests of undo itself.
    #[cfg(test)]
    fn push_undo(&mut self, kind: FileKind, area: Area, snack: Option<String>) {
        debug_assert_eq!(area.file(), kind, "{area:?} is not an edit to {kind:?}");
        self.undo.push_back(Step { model: self.model(kind), counts: self.counts.clone() });
        if self.undo.len() > UNDO_STEPS {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.snack = snack.map(|text| Snack { text });
    }

    /// Puts back the file of the last undo step, with the counts of then; returns its kind.
    /// A new revision, but not an edit: nothing is written.
    pub fn undo(&mut self) -> Option<FileKind> {
        let step = self.undo.pop_back()?;
        let kind = step.model.kind();
        let back = self.restore(step);
        self.redo.push(back);
        Some(kind)
    }

    /// Makes again the edit the last undo took back; returns its file's kind.
    pub fn redo(&mut self) -> Option<FileKind> {
        let step = self.redo.pop()?;
        let kind = step.model.kind();
        let back = self.restore(step);
        self.undo.push_back(back);
        Some(kind)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[cfg(test)]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The snack of the latest remove or reorder, once.
    pub fn take_snack(&mut self) -> Option<Snack> {
        self.snack.take()
    }

    /// Whether `kind` is read only (see [`Session::read_only`]); if it is, an edit was
    /// tried on it, which the screen then says (see [`Session::take_tried`]). Every edit
    /// asks this first: a refused one is never silent.
    pub fn tried_read_only(&mut self, kind: FileKind) -> bool {
        let refused = self.read_only(kind).is_some();
        if refused {
            self.tried = Some(kind);
        }
        refused
    }

    /// The read-only file an edit was last tried on, once.
    pub fn take_tried(&mut self) -> Option<FileKind> {
        self.tried.take()
    }

    /// `kind`'s model as it is now.
    fn model(&self, kind: FileKind) -> Model {
        match kind {
            FileKind::EntrySwaps => Model::Swaps(self.swaps.clone()),
            FileKind::EntrySwapsAlt => Model::SwapsAlt(self.swaps_alt.clone()),
            FileKind::Preferences2 => Model::Prefs(self.prefs.clone()),
        }
    }

    /// Puts `step` in place, a new revision; returns the state it replaced.
    fn restore(&mut self, step: Step) -> Step {
        let back = Step { model: self.model(step.model.kind()), counts: std::mem::replace(&mut self.counts, step.counts) };
        match step.model {
            Model::Swaps(m) => self.swaps = m,
            Model::SwapsAlt(m) => self.swaps_alt = m,
            Model::Prefs(m) => self.prefs = m,
        }
        self.snack = None;
        self.bump();
        back
    }

    fn clear_undo(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.snack = None;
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
        self.dirty = OnceLock::new();
    }

    // Test-only: the models for editing in place, for this module's tests (each a new
    // revision). Everything else edits through `commit`.

    #[cfg(test)]
    fn swaps_mut(&mut self) -> Option<&mut SwapFile> {
        self.bump();
        self.swaps.ok_mut()
    }

    #[cfg(test)]
    fn swaps_alt_mut(&mut self) -> Option<&mut SwapFile> {
        self.bump();
        self.swaps_alt.ok_mut()
    }

    #[cfg(test)]
    fn prefs_mut(&mut self) -> Option<&mut Prefs> {
        self.bump();
        self.prefs.ok_mut()
    }

    /// Whether [`Self::start_swaps_alt`] would: entryswapsalt is missing, and entryswaps
    /// reads in the version this app knows, whose header the new file takes.
    pub fn can_start_swaps_alt(&self) -> bool {
        self.swaps_alt == Parsed::Missing && self.swaps.ok().is_some_and(|f| f.header == SwapFile::VERSION)
    }

    /// Starts Shift-click swaps for an account with no entryswapsalt: an empty file to
    /// edit. Not an edit by itself: its baseline is the empty file, so nothing is unsaved
    /// (or written by Save) until it has a line. Discard and reload take it back to
    /// missing. Returns whether it did (see [`Self::can_start_swaps_alt`]).
    pub fn start_swaps_alt(&mut self) -> bool {
        if !self.can_start_swaps_alt() {
            return false;
        }
        let file = SwapFile { header: SwapFile::VERSION.into(), lines: Vec::new() };
        let Ok(empty) = encode_sorted(&file) else { return false };
        self.baseline.insert(FileKind::EntrySwapsAlt, empty);
        self.swaps_alt = Parsed::Ok(file);
        self.bump();
        true
    }

    /// The current encoding of `kind`, or `None` if it is locked or missing.
    fn encoded(&self, kind: FileKind) -> Option<Result<Vec<u8>, FormatError>> {
        match kind {
            FileKind::EntrySwaps => self.swaps.ok().map(encode_sorted),
            FileKind::EntrySwapsAlt => self.swaps_alt.ok().map(encode_sorted),
            FileKind::Preferences2 => self.prefs.ok().map(|p| self.prefs_bytes(p)),
        }
    }

    /// `p`'s bytes, with one rule: an empty hidden ground items section the file as read
    /// didn't have is left out (hiding an item on a fresh account, then showing it again,
    /// is no edit; see `Prefs::hidden_ground_items_mut`).
    fn prefs_bytes(&self, p: &Prefs) -> Result<Vec<u8>, FormatError> {
        use osrs_formats::HIDDEN_GROUND_ITEMS as GROUND;
        if !p.tail.iter().any(|t| t.kind == GROUND && t.names.is_empty()) {
            return p.to_bytes();
        }
        let as_read = self.baseline.get(&FileKind::Preferences2).and_then(|b| Prefs::parse_any_version(b).ok());
        if !as_read.is_some_and(|b| b.tail.iter().all(|t| t.kind != GROUND)) {
            return p.to_bytes();
        }
        let mut p = p.clone();
        p.tail.retain(|t| !(t.kind == GROUND && t.names.is_empty()));
        p.to_bytes()
    }

    /// The version of `kind` as read, when it reads cleanly but osrs-sync's rule
    /// (`Versions::check` over the bytes read) doesn't let it be written: the file is read
    /// only until that version is accepted. Nothing edits it, a draft doesn't go into it
    /// and a save leaves it as it is.
    pub fn read_only(&self, kind: FileKind) -> Option<String> {
        match self.versions.check(kind, self.original.get(&kind)?) {
            Err(Unusable { clean: true, version }) => Some(version),
            _ => None,
        }
    }

    /// The versions the user said to edit anyway (see `versions`); the files read in one
    /// of them are no longer read only. Not an edit.
    pub fn set_versions(&mut self, v: &Versions) {
        self.versions = v.clone();
    }

    /// `old`'s undo and redo steps, when this session is `old` read again in a job (its
    /// snapshot, with some files read again or merged): those of the files that read as
    /// `old` read them. A step of a file read again would put back an older reading, so
    /// it goes; in the steps kept, the counts of those files are this session's. Any other
    /// session (a fresh read, `old` edited since) takes nothing.
    pub fn keep_history_from(&mut self, old: &Session) {
        if self.history_of != old.revision || self.source != old.source {
            return;
        }
        let same = |k: &FileKind| self.original.get(k) == old.original.get(k) && self.baseline.get(k) == old.baseline.get(k);
        let kept: HashSet<FileKind> = FileKind::ALL.into_iter().filter(same).collect();
        let counts = &self.counts;
        let carry = |s: &Step| {
            kept.contains(&s.model.kind()).then(|| {
                let mut s = s.clone();
                s.counts.retain(|a, _| kept.contains(&a.file()));
                s.counts.extend(counts.iter().filter(|(a, _)| !kept.contains(&a.file())).map(|(a, n)| (*a, *n)));
                s
            })
        };
        let undo = old.undo.iter().filter_map(carry).collect();
        let redo = old.redo.iter().filter_map(carry).collect();
        self.undo = undo;
        self.redo = redo;
    }

    /// The version of `kind`'s model, known or not (`None`: locked or missing).
    fn version(&self, kind: FileKind) -> Option<String> {
        match kind {
            FileKind::EntrySwaps => self.swaps.ok().map(|f| f.header.clone()),
            FileKind::EntrySwapsAlt => self.swaps_alt.ok().map(|f| f.header.clone()),
            FileKind::Preferences2 => self.prefs.ok().map(|p| p.version.to_string()),
        }
    }

    /// Whether `data`, a `kind` file, may be edited: osrs-sync's rule
    /// (`Versions::check`) lets it be written.
    fn editable(&self, kind: FileKind, data: &[u8]) -> bool {
        self.versions.check(kind, data).is_ok()
    }

    /// `kind`'s version as read and the version of `disk`, the file on disk now, when they
    /// differ: edits made in one version are never merged with, or written over, another.
    /// Every `disk` that isn't damaged has a version (see
    /// `osrs_sync::looks_damaged_at_rest`: a save runs with the game closed, so a missing
    /// final newline is no damage): one that doesn't read cleanly in it (a new layout) is
    /// another version too, never merged with nor written over.
    pub fn version_clash(&self, kind: FileKind, disk: &[u8]) -> Option<(String, String)> {
        if osrs_sync::looks_damaged_at_rest(kind, disk).is_some() {
            return None;
        }
        let (mine, theirs) = (self.version(kind)?, version_of(kind, disk));
        (!same_version(&mine, &theirs)).then_some((mine, theirs))
    }

    /// Why `kind` can't be edited, if it is locked.
    pub fn locked_reason(&self, kind: FileKind) -> Option<&str> {
        match kind {
            FileKind::EntrySwaps => self.swaps.locked(),
            FileKind::EntrySwapsAlt => self.swaps_alt.locked(),
            FileKind::Preferences2 => self.prefs.locked(),
        }
    }

    /// The files with unsaved edits: parsed files that encode differently from the
    /// baseline, or can't be encoded once edited (as read, such a file holds nothing of
    /// the user's). Edited back to how it was opened, by hand or by undo, a file is not
    /// unsaved. Worked out once per revision, so safe every frame.
    pub fn dirty(&self) -> Vec<FileKind> {
        self.unsaved().files.clone()
    }

    /// [`Self::dirty`] and the preferences2 areas that differ, as of this revision.
    fn unsaved(&self) -> &Dirty {
        self.dirty.get_or_init(|| {
            let edited = |k: FileKind| self.counts.iter().any(|(a, n)| a.file() == k && *n > 0);
            let files: Vec<FileKind> = FileKind::ALL
                .into_iter()
                .filter(|&k| match self.encoded(k) {
                    Some(Ok(b)) => self.baseline.get(&k) != Some(&b),
                    Some(Err(_)) => edited(k),
                    None => false,
                })
                .collect();
            let prefs_areas = if files.contains(&FileKind::Preferences2) {
                let as_read = self.baseline.get(&FileKind::Preferences2).and_then(|b| Prefs::parse_any_version(b).ok());
                match (self.prefs.ok(), as_read) {
                    (Some(mine), Some(theirs)) => prefs_areas(mine, &theirs),
                    // Unencodable or without a baseline: both may differ.
                    _ => vec![Area::BankTags, Area::GroundItems],
                }
            } else {
                Vec::new()
            };
            Dirty { files, prefs_areas }
        })
    }

    /// Why the edits can't be saved, in plain words naming the text and where (`None` when
    /// they can). Shown to the person who typed the text; never logged. The file says
    /// where the text is; within preferences2 the area (bank tag or hidden ground item) is
    /// told by the text, since the format error carries only the text.
    pub fn save_error(&self) -> Option<String> {
        FileKind::ALL.into_iter().find_map(|kind| {
            let e = self.encoded(kind)?.err()?;
            let ground = match (&e, self.prefs.ok()) {
                (FormatError::Unencodable { text }, Some(p)) => p.tail.iter().any(|t| t.names.contains(text)),
                _ => false,
            };
            Some(error_text(kind, &e, ground))
        })
    }

    /// The bytes to write: parsed and changed files only, never a read-only one.
    pub fn encode(&self) -> Result<Vec<(FileKind, Vec<u8>)>, FormatError> {
        let mut out = Vec::new();
        for kind in FileKind::ALL.into_iter().filter(|&k| self.read_only(k).is_none()) {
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
        let mut rep = if files.is_empty() { Report::default() } else { save_profile(fs, l, &self.source, &files, now, &self.versions)? };
        for kind in FileKind::ALL {
            let name = kind.file_name();
            let text = if files.iter().any(|(k, _)| *k == kind) {
                // Its own line came from the write (a file missing on disk too).
                continue;
            } else if let Some(reason) = self.locked_reason(kind) {
                format!("Left as is (not understood): {name}: {reason}")
            } else if let Some(v) = self.read_only(kind) {
                format!("Left as is (read only): {name} is version {v}")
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

    /// The session's tests drive the domain commands (the state modules), not the views.
    #[test]
    fn session_tests_do_not_import_ui() {
        let ui = ["crate", "::ui::"].concat();
        assert!(!include_str!("session.rs").contains(&ui), "session.rs names {ui}");
    }

    /// An opened folder (one outside `current/<key>/`, `current/` itself, or an account's
    /// copy) is read and saved under the game's own file names, in that folder.
    #[test]
    fn opened_folder_files_have_the_game_names() {
        let copy = Path::new("/x/bankstander/current").join("u0-1234567890123456789");
        for (dir, sync) in [(Path::new("/elsewhere/stuff"), Some("/s")), (Path::new("/x/bankstander/current"), Some("/s")), (&*copy, None)] {
            let (t, l) = SaveTarget::for_folder(dir, sync.map(Path::new), None).unwrap();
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

    /// A game file that looks mid-write (cut short) is not a change while the game may be
    /// writing it: nothing is reloaded from it, and the next check reads it again.
    #[test]
    fn changed_on_disk_skips_a_file_that_looks_mid_write() {
        let (fs, l) = seeded(PREFS);
        fs.set_running(true);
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

    /// A swap file that only lacks its final newline (saved by Notepad) is whole once the
    /// game is closed: it is a change, and reloads. One damaged otherwise never is.
    #[test]
    fn changed_on_disk_takes_a_file_without_a_final_newline_with_the_game_closed() {
        let (fs, l) = seeded(PREFS);
        let s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        let mut notepad = SWAPS.to_vec();
        notepad.extend_from_slice(b"Zz new,Drop,Use");
        fs.put(&game_file(&l, FileKind::EntrySwaps), &notepad);
        fs.put(&game_file(&l, FileKind::Preferences2), &PREFS[..PREFS.len() / 2]);
        assert_eq!(s.changed_on_disk(&fs, &l), vec![FileKind::EntrySwaps]);
    }

    /// A file with edits is another matter: any difference from what was read, mid-write
    /// or not, is a change (Save then asks before writing over it).
    #[test]
    fn changed_on_disk_counts_a_mid_write_file_that_has_edits() {
        let (fs, l) = seeded(PREFS);
        fs.set_running(true);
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

    /// Shift-click swaps started for an account without entryswapsalt.dat: nothing to
    /// save until it has a line; then Save creates the file, and Discard or a reload
    /// takes it back to missing.
    #[test]
    fn started_alt_file_is_clean_until_it_has_a_line() {
        let fs = MemFs::new();
        let l = Layout::android_default();
        fs.put(&game_file(&l, FileKind::EntrySwaps), SWAPS);
        let target = SaveTarget::Game(AccountId::fixture(Place::U0));
        let mut s = Session::load(&fs, &l, target.clone());
        let add = |s: &mut Session| {
            s.commit::<SwapFile, ()>(Area::ShiftSwaps, |_, f| {
                f.upsert(new_line());
                Ok(None)
            })
            .unwrap()
        };
        let revision = s.revision();
        assert!(s.start_swaps_alt());
        assert_ne!(s.revision(), revision);
        assert_eq!(s.swaps_alt.ok().unwrap(), &SwapFile { header: SwapFile::VERSION.into(), lines: vec![] });
        assert!(!s.start_swaps_alt(), "only a missing file is started");
        assert!(s.dirty().is_empty(), "{:?}", s.dirty());
        assert!(s.encode().unwrap().is_empty());
        let before = fs.paths();
        let rep = s.save(&fs, &l, now()).unwrap();
        assert_eq!(fs.paths(), before);
        assert!(rep.lines.iter().any(|x| x.text == "Missing, not written: entryswapsalt.dat"), "{:?}", rep.lines);

        assert!(add(&mut s));
        assert_eq!((s.dirty(), s.changes()), (vec![FileKind::EntrySwapsAlt], 1));
        assert!(s.undo().is_some());
        assert!(s.dirty().is_empty(), "no line again");
        assert!(add(&mut s));
        let mut discarded = s.clone();
        discarded.discard();
        assert_eq!(discarded.swaps_alt, Parsed::Missing);
        assert!(discarded.dirty().is_empty());
        let mut reloaded = s.clone();
        reloaded.reload_kinds(&fs, &l, &[FileKind::EntrySwapsAlt]);
        assert_eq!(reloaded.swaps_alt, Parsed::Missing);

        // The game makes the file before the save: its lines and the new one merge.
        let mut merged = s.clone();
        assert!(merged.merge_with_disk(FileKind::EntrySwapsAlt, SWAPS_ALT).is_some());
        let lines = parse_sorted(SWAPS_ALT).unwrap().lines.len();
        assert_eq!(merged.swaps_alt.ok().unwrap().lines.len(), lines + 1);

        let expected = s.swaps_alt.ok().unwrap().to_bytes().unwrap();
        let rep = s.save(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwapsAlt)).unwrap(), expected);
    }

    /// Not without an entryswaps.dat in the version the app knows to take the header from.
    #[test]
    fn alt_file_is_not_started_without_a_known_swaps_file() {
        let l = Layout::android_default();
        for swaps in [None, Some(&b"2\nAltar,Pray-at\n"[..])] {
            let fs = MemFs::new();
            if let Some(b) = swaps {
                fs.put(&game_file(&l, FileKind::EntrySwaps), b);
            }
            let mut s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
            assert!(!s.start_swaps_alt());
            assert_eq!(s.swaps_alt, Parsed::Missing);
        }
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
        // One set: the game's three files (the current/ copy is never backed up), its
        // completion mark and its origin, Save.
        let set = format!("{SYNC}/osrs_backups/u0-5555555555555555555/");
        let mark = |p: &str| p.ends_with(osrs_sync::SET_COMPLETE) || p.rsplit('/').next().is_some_and(|n| n.starts_with(osrs_sync::ORIGIN_PREFIX));
        let backups = fs.paths().iter().filter(|p| p.starts_with(&set) && !mark(p)).count();
        assert_eq!(backups, 3);
        assert_eq!(osrs_sync::list_backups(&fs, &l, &AccountId::fixture(Place::U0)).iter().map(|s| s.origin.clone()).collect::<Vec<_>>(), [Some(osrs_sync::Origin::Save)]);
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

    /// Task 3 Minor 3: held edits put in mid-session keep their count when another file's
    /// edit is undone: the undo steps kept carry this session's counts of the applied file.
    #[test]
    fn undo_after_apply_edits_keeps_the_applied_files_count() {
        let (fs, l) = seeded(PREFS);
        let src = SaveTarget::Game(AccountId::fixture(Place::U0));
        let mut held = Session::load(&fs, &l, src.clone());
        held.swaps_mut().unwrap().upsert(new_line());
        let files = held.encode().unwrap();
        let mut s = Session::load(&fs, &l, src);
        crate::test_support::edit_swaps(&mut s, true, |f| {
            f.lines.remove(0);
        });
        assert!(s.apply_edits(files.iter().map(|(k, b)| (*k, b.as_slice()))).is_empty());
        assert_eq!(s.changes_by_area(), vec![(Area::Swaps, 1), (Area::ShiftSwaps, 1)]);
        assert_eq!(s.undo(), Some(FileKind::EntrySwapsAlt));
        assert_eq!(s.changes_by_area(), vec![(Area::Swaps, 1)], "the held edit still counts");
        assert_eq!(s.redo(), Some(FileKind::EntrySwapsAlt));
        assert_eq!(s.changes_by_area(), vec![(Area::Swaps, 1), (Area::ShiftSwaps, 1)]);
    }

    #[test]
    fn new_revision_alone_is_not_unsaved() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        s.bump();
        assert!(s.dirty().is_empty(), "a new revision without a change: nothing unsaved");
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

    /// Windows spellings (a verbatim `\\?\` prefix, other capitals): elsewhere a `\` is no
    /// separator, so these strings name no folder at all.
    #[test]
    #[cfg(windows)]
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

    /// preferences2 holds two areas: one counts only while it differs from the file as
    /// read, so a bank edit taken back by hand isn't "1 change" next to the ground item.
    #[test]
    fn prefs_area_counts_only_when_it_differs() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_ground(&mut s, "Zz ground");
        let tag = s.prefs().ok().unwrap().clone();
        s.prefs_mut().unwrap().set(osrs_sync::NAME_KEY, osrs_formats::Value::Str("Zz renamed".into()));
        s.note_edit(Area::BankTags);
        assert_eq!(s.changes_by_area(), vec![(Area::BankTags, 1), (Area::GroundItems, 1)]);
        *s.prefs_mut().unwrap() = tag;
        s.note_edit(Area::BankTags);
        assert_eq!(s.changes_by_area(), vec![(Area::GroundItems, 1)], "the bank tags are as read again");
    }

    /// The message names the offending text and where it is (a tag, a swap, a ground
    /// item), and the character the game can't store.
    #[test]
    fn save_error_names_the_text_and_where() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        assert_eq!(s.save_error(), None);
        s.prefs_mut().unwrap().set(osrs_sync::NAME_KEY, osrs_formats::Value::Str("Zz\u{2192}tag".into()));
        s.note_edit(Area::BankTags);
        assert_eq!(
            s.save_error().unwrap(),
            "Can't save: the bank tag \"Zz\u{2192}tag\" has a character the game can't store (\u{2192})"
        );
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_ground(&mut s, "Zz\u{1f600}");
        assert_eq!(
            s.save_error().unwrap(),
            "Can't save: the hidden ground item \"Zz\u{1f600}\" has a character the game can't store (\u{1f600})"
        );
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_swaps(&mut s, "Zz\u{2192}swap");
        assert_eq!(
            s.save_error().unwrap(),
            "Can't save: the swap \"Zz\u{2192}swap\" has a character the game can't store (\u{2192})"
        );
    }

    /// A parsed file that can't be written back is unsaved only once it was edited: as
    /// read (or only taken for editing) it holds nothing of the user's.
    #[test]
    fn unencodable_file_is_dirty_only_when_edited() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        s.swaps_mut().unwrap().lines[0].options[0] = "a,b".into();
        assert!(s.encode().is_err(), "can't be written");
        assert!(s.dirty().is_empty(), "not edited");
        s.note_edit(Area::Swaps);
        assert_eq!(s.dirty(), vec![FileKind::EntrySwaps], "edited");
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

    /// One per file; preferences2 one per area it differs in.
    #[test]
    fn apply_edits_counts_one_per_file() {
        let (fs, l) = seeded(PREFS);
        let mut e = Session::load(&fs, &l, game());
        edit_swaps(&mut e, "Zz one");
        edit_ground(&mut e, "Zz ground");
        let files = e.encode().unwrap();
        let mut s = Session::load(&fs, &l, game());
        s.apply_edits(files.iter().map(|(k, b)| (*k, b.as_slice())));
        assert_eq!(s.changes_by_area(), vec![(Area::Swaps, 1), (Area::GroundItems, 1)]);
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

    // ---- One notion of "unsaved"; undo (UX step 3, task 1) ---------------------------

    fn bytes(s: &Session, k: FileKind) -> Vec<u8> {
        s.encoded(k).unwrap().unwrap()
    }

    fn hidden(s: &Session) -> Vec<String> {
        s.prefs().ok().unwrap().hidden_ground_items().to_vec()
    }

    /// A ground edit as the Ground screen makes it: undoable, then counted.
    fn undoable_ground(s: &mut Session, name: &str) {
        s.push_undo(FileKind::Preferences2, Area::GroundItems, None);
        edit_ground(s, name);
    }

    /// Edited back by hand, a file is not unsaved: nothing to save, nothing to ask about.
    #[test]
    fn edit_then_revert_by_hand_is_not_dirty() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_ground(&mut s, "Zz ground");
        assert_eq!(s.dirty(), vec![FileKind::Preferences2]);
        s.prefs_mut().unwrap().hidden_ground_items_mut().pop();
        s.note_edit(Area::GroundItems);
        assert!(s.dirty().is_empty(), "{:?}", s.dirty());
        assert_eq!(s.changes(), 0);
        // Edited back before the disk check: the game's mid-write file is skipped, as for an
        // unedited one.
        fs.put(&game_file(&l, FileKind::Preferences2), &PREFS[..PREFS.len() / 2]);
        assert!(s.changed_on_disk(&fs, &l).is_empty());
    }

    #[test]
    fn undo_restores_the_file_and_count() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        let before = bytes(&s, FileKind::Preferences2);
        assert!(!s.can_undo() && s.undo().is_none(), "nothing to undo after a load");
        undoable_ground(&mut s, "Zz one");
        undoable_ground(&mut s, "Zz two");
        assert_eq!(s.changes(), 2);
        assert!(s.can_undo() && !s.can_redo());
        let rev = s.revision();
        assert_eq!(s.undo(), Some(FileKind::Preferences2));
        assert_ne!(s.revision(), rev, "views and drafts see the change");
        assert_eq!(s.changes(), 1, "the count as it was");
        assert!(hidden(&s).contains(&"Zz one".to_string()) && !hidden(&s).contains(&"Zz two".to_string()));
        assert!(s.can_redo());
        assert_eq!(s.undo(), Some(FileKind::Preferences2));
        assert_eq!(bytes(&s, FileKind::Preferences2), before);
        assert!(s.dirty().is_empty(), "back to the file as opened");
        assert_eq!(s.changes(), 0);
        assert!(!s.can_undo());
        assert_eq!(s.undo(), None);
    }

    /// Every write point pushes an undo step before it writes; undo gives back that file.
    #[test]
    fn undo_each_write_point() {
        use crate::{bank_state as bank, ground_state as ground, swaps_state as swaps};
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        for alt in [false, true] {
            let kind = if alt { FileKind::EntrySwapsAlt } else { FileKind::EntrySwaps };
            let before = bytes(&s, kind);
            swaps::apply_edit(&mut s, alt, &swaps::Edit::Delete(0));
            assert_ne!(bytes(&s, kind), before);
            assert_eq!(s.undo(), Some(kind), "alt: {alt}");
            assert_eq!(bytes(&s, kind), before, "alt: {alt}");
        }
        let before = bytes(&s, FileKind::Preferences2);
        bank_op(&mut s, bank::Op::RemoveItem(0)).unwrap();
        assert_ne!(bytes(&s, FileKind::Preferences2), before);
        assert_eq!(s.undo(), Some(FileKind::Preferences2));
        assert_eq!(bytes(&s, FileKind::Preferences2), before);
        ground::commit(&mut s, &ground::Op::Add("Zz hidden".into())).unwrap();
        assert_ne!(bytes(&s, FileKind::Preferences2), before);
        assert_eq!(s.undo(), Some(FileKind::Preferences2));
        assert_eq!(bytes(&s, FileKind::Preferences2), before);
        assert!(s.dirty().is_empty() && s.changes() == 0);
    }

    #[test]
    fn redo_after_undo() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        undoable_ground(&mut s, "Zz one");
        let after = bytes(&s, FileKind::Preferences2);
        assert!(s.redo().is_none(), "nothing undone yet");
        s.undo();
        let rev = s.revision();
        assert_eq!(s.redo(), Some(FileKind::Preferences2));
        assert_ne!(s.revision(), rev);
        assert_eq!(bytes(&s, FileKind::Preferences2), after);
        assert_eq!(s.changes(), 1, "the count from before the undo");
        assert!(!s.can_redo() && s.can_undo());
        s.undo();
        assert!(s.dirty().is_empty());
    }

    #[test]
    fn new_edit_clears_redo() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        undoable_ground(&mut s, "Zz one");
        s.undo();
        assert!(s.can_redo());
        undoable_ground(&mut s, "Zz two");
        assert!(!s.can_redo());
        assert_eq!(s.redo(), None);
    }

    #[test]
    fn undo_stack_caps_at_50() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        for i in 0..51 {
            undoable_ground(&mut s, &format!("Zz {i}"));
        }
        for i in 0..50 {
            assert!(s.undo().is_some(), "undo {i}");
        }
        assert!(!s.can_undo() && s.undo().is_none(), "the oldest step was dropped");
        assert_eq!(hidden(&s).last().map(String::as_str), Some("Zz 0"), "so the first edit stays");
    }

    /// Undo never reaches back past a load, save, discard or reload.
    #[test]
    fn save_discard_reload_clear_undo() {
        let (fs, l) = seeded(PREFS);
        let both = |s: &Session| s.can_undo() || s.can_redo();
        let mut s = Session::load(&fs, &l, game());
        let dirty_both = |s: &mut Session| {
            undoable_ground(s, "Zz one");
            undoable_ground(s, "Zz two");
            s.undo();
            assert!(s.can_undo() && s.can_redo());
        };
        dirty_both(&mut s);
        s.discard();
        assert!(!both(&s), "discard");
        dirty_both(&mut s);
        s.reload_kinds(&fs, &l, &[FileKind::EntrySwaps]);
        assert!(!both(&s), "reload of any file");
        dirty_both(&mut s);
        assert_eq!(s.save(&fs, &l, now()).unwrap().failures, 0);
        s.adopt_saved(&Session::load(&fs, &l, game()));
        assert!(!both(&s), "save");
        assert!(!both(&Session::load(&fs, &l, game())), "load");
    }

    /// Removing and reordering offer a snack (an Undo toast) naming the thing; adding
    /// doesn't. Each is taken once.
    #[test]
    fn remove_snack_is_offered() {
        use crate::swaps_state::{apply_edit, Edit};
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        let name = s.swaps().ok().unwrap().lines[0].name.clone();
        apply_edit(&mut s, false, &Edit::Delete(0));
        assert_eq!(s.take_snack(), Some(Snack { text: format!("Removed \"{name}\"") }));
        assert_eq!(s.take_snack(), None, "taken once");
        apply_edit(&mut s, false, &Edit::AddLine { name: "Zz new".into(), options: vec!["Drop".into()] });
        assert!(s.can_undo());
        assert_eq!(s.take_snack(), None, "an add has none");
    }

    /// The snack names what went or moved, as the screens show it.
    #[test]
    fn snack_texts_name_the_thing() {
        use crate::swaps_state::{apply_edit, Edit};
        use crate::{bank_state as bank, ground_state as ground};
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        s.swaps_mut().unwrap().lines.insert(0, SwapLine::from_csv("Aa bucket,Fill,Empty,-Drop"));
        let snack = |s: &mut Session, e: Edit| {
            apply_edit(s, false, &e);
            s.take_snack().map(|n| n.text)
        };
        assert_eq!(snack(&mut s, Edit::Dash { line: 0, opt: 0 }).as_deref(), Some("Hid \"Fill\""));
        assert_eq!(snack(&mut s, Edit::Dash { line: 0, opt: 0 }).as_deref(), Some("Showing \"Fill\" again"));
        assert_eq!(snack(&mut s, Edit::Move { line: 0, from: 2, to: 0 }).as_deref(), Some("Moved \"Drop\""));
        assert_eq!(snack(&mut s, Edit::Remove { line: 0, opt: 1 }).as_deref(), Some("\"Fill\" back to the game's order"));
        assert_eq!(snack(&mut s, Edit::Add { line: 0, opt: "Use".into() }), None);
        let st = bank::BankState::from_prefs(s.prefs().ok().unwrap()).unwrap();
        let (tag0, tag1) = (st.tags[0].name.trim_end().to_owned(), st.tags[1].name.trim_end().to_owned());
        let item = st.tags[0].items[0].id;
        let commit = |s: &mut Session, op: bank::Op| {
            let _ = bank_op(s, op);
            s.take_snack().map(|n| n.text)
        };
        assert_eq!(commit(&mut s, bank::Op::Place(0, 7, 9)), Some(format!("Moved \"Item {item}\"")));
        assert_eq!(commit(&mut s, bank::Op::RemoveItem(0)), Some(format!("Removed \"Item {item}\"")));
        assert_eq!(commit(&mut s, bank::Op::MoveTag(1, 0)), Some(format!("Moved \"{tag1}\"")));
        assert_eq!(commit(&mut s, bank::Op::AddTag("Zz tag".into(), 257)), None);
        assert_eq!(commit(&mut s, bank::Op::DeleteTag(1)), Some(format!("Deleted tag \"{tag0}\"")));
        let _ = ground::commit(&mut s, &ground::Op::Add("Zz hidden".into()));
        assert_eq!(s.take_snack(), None);
        let i = hidden(&s).iter().position(|n| n == "Zz hidden").unwrap();
        let _ = ground::commit(&mut s, &ground::Op::Remove(i));
        assert_eq!(s.take_snack().map(|n| n.text).as_deref(), Some("Removed \"Zz hidden\""));
    }

    /// After a save while edited further, a still-unsaved preferences2 is counted by the
    /// areas that really differ from the saved file.
    #[test]
    fn adopt_saved_counts_prefs_by_the_area_that_differs() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_ground(&mut s, "Zz saved");
        let snapshot = s.clone();
        edit_ground(&mut s, "Zz later");
        assert_eq!(snapshot.save(&fs, &l, now()).unwrap().failures, 0);
        s.adopt_saved(&Session::load(&fs, &l, game()));
        assert_eq!(s.changes_by_area(), vec![(Area::GroundItems, 1)]);
    }

    /// A bank tag edit as the Bank screen commits it, on the tags as the prefs hold them
    /// (the first tag open). An item's name is "Item {id}".
    fn bank_op(s: &mut Session, op: crate::bank_state::Op) -> Result<crate::bank_state::BankState, String> {
        let st = crate::bank_state::BankState::from_prefs(s.prefs().ok().unwrap()).unwrap();
        crate::bank_state::commit(s, st, op, &|id| format!("Item {id}")).map_err(|e| e.to_string())
    }

    /// A bank tag edit as the Bank screen makes it (renames the first tag).
    fn edit_bank(s: &mut Session, name: &str) {
        let _ = bank_op(s, crate::bank_state::Op::Rename(0, name.into()));
    }

    /// Each area with changes names what differs from the file as read: tag names (a
    /// renamed tag by both names), swap line names, ground item names; at most five, A-Z,
    /// then "…". An area edited back to how it was read is not listed.
    #[test]
    fn changes_are_named_by_area() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        let first = osrs_formats::read_tags(s.prefs().ok().unwrap()).unwrap()[0].name.clone();
        edit_bank(&mut s, "Zz farming");
        for i in (0..7).rev() {
            edit_swaps(&mut s, &format!("Zz {i}"));
        }
        edit_ground(&mut s, "Zz ground");
        let mut tags = vec![first, "Zz farming".to_string()];
        tags.sort_by_key(|n| n.to_lowercase());
        let five: Vec<String> = (0..5).map(|i| format!("Zz {i}")).chain(["…".to_string()]).collect();
        assert_eq!(
            s.changes_named_by_area(),
            vec![(Area::Swaps, 7, five), (Area::BankTags, 1, tags), (Area::GroundItems, 1, vec!["Zz ground".to_string()])]
        );
        // A swap line's options changed: its name, once.
        let mut s = Session::load(&fs, &l, game());
        let line = s.swaps().ok().unwrap().lines[0].clone();
        crate::test_support::edit_swaps(&mut s, false, |f| f.lines[0].options.push("Zz".into()));
        assert_eq!(s.changes_named_by_area(), vec![(Area::Swaps, 1, vec![line.name])]);
        // Edited back: nothing to name.
        crate::test_support::edit_swaps(&mut s, false, |f| {
            f.lines[0].options.pop();
        });
        assert!(s.changes_named_by_area().is_empty());
    }

    #[test]
    fn adopt_saved_counts_prefs_by_bank_tags_when_only_they_differ() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_ground(&mut s, "Zz saved");
        let snapshot = s.clone();
        edit_bank(&mut s, "Zz later");
        assert_eq!(snapshot.save(&fs, &l, now()).unwrap().failures, 0);
        s.adopt_saved(&Session::load(&fs, &l, game()));
        assert_eq!(s.changes_by_area(), vec![(Area::BankTags, 1)]);
    }

    #[test]
    fn adopt_saved_counts_prefs_by_both_areas_when_both_differ() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_swaps(&mut s, "Zz saved");
        let snapshot = s.clone();
        edit_bank(&mut s, "Zz later");
        edit_ground(&mut s, "Zz later");
        assert_eq!(snapshot.save(&fs, &l, now()).unwrap().failures, 0);
        s.adopt_saved(&Session::load(&fs, &l, game()));
        assert_eq!(s.changes_by_area(), vec![(Area::BankTags, 1), (Area::GroundItems, 1)]);
        assert_eq!(s.dirty(), vec![FileKind::Preferences2], "the swaps are saved");
    }

    // ---- Keep my changes: a three-way merge with the file on disk -------------------------

    /// The game's preferences2.dat now: `f` applied to what is on disk.
    fn game_changes_prefs(fs: &MemFs, l: &Layout, f: impl FnOnce(&mut Prefs)) -> Vec<u8> {
        let path = game_file(l, FileKind::Preferences2);
        let mut p = Prefs::parse(&fs.get(&path).unwrap()).unwrap();
        f(&mut p);
        let b = p.to_bytes().unwrap();
        fs.put(&path, &b);
        b
    }

    /// An int setting the editor never edits.
    fn other_setting(p: &Prefs) -> u16 {
        p.records.iter().find(|r| matches!(r.value, osrs_formats::Value::Int(_)) && r.key < 0x0565).unwrap().key
    }

    fn tag_names(b: &[u8]) -> Vec<String> {
        osrs_formats::read_tags(&Prefs::parse(b).unwrap()).unwrap().into_iter().map(|t| t.name).collect()
    }

    /// The game changed a setting of its own (and hid an item) while a tag was edited:
    /// the merge is clean, and the saved file has both.
    #[test]
    fn keep_mine_keeps_the_games_other_settings() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_bank(&mut s, "Zz mine");
        let key = other_setting(s.prefs().ok().unwrap());
        let theirs = game_changes_prefs(&fs, &l, |p| {
            p.set(key, osrs_formats::Value::Int(424242));
            p.hidden_ground_items_mut().push("From the game".into());
        });
        assert_eq!(s.changed_on_disk(&fs, &l), vec![FileKind::Preferences2]);
        let before = s.revision();
        let m = s.merge_from_disk(&fs, &l, FileKind::Preferences2).expect("merged");
        assert!(m.clean(), "{m:?}");
        assert_ne!(s.revision(), before);
        assert_eq!(s.original[&FileKind::Preferences2], theirs, "what is on disk is the new original");
        assert!(s.changed_on_disk(&fs, &l).is_empty());
        assert_eq!(s.changes_by_area(), vec![(Area::BankTags, 1)], "the edit is still unsaved");
        assert!(!s.can_undo(), "a new reading of the file");
        assert_eq!(s.save(&fs, &l, now()).unwrap().failures, 0);
        let written = fs.get(&game_file(&l, FileKind::Preferences2)).unwrap();
        let p = Prefs::parse(&written).unwrap();
        assert_eq!(p.get(key), Some(&osrs_formats::Value::Int(424242)), "the game's setting");
        assert!(p.hidden_ground_items().iter().any(|n| n == "From the game"), "the game's hidden item");
        assert_eq!(tag_names(&written)[0], "Zz mine", "my edit");
    }

    /// The game added a swap line while another was edited: both are saved.
    #[test]
    fn keep_mine_merges_swap_lines() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_swaps(&mut s, "Zz mine");
        s.swaps_mut().unwrap().lines.retain(|x| x.name != "Banker");
        let path = game_file(&l, FileKind::EntrySwaps);
        let mut theirs = fs.get(&path).unwrap();
        theirs.extend_from_slice(b"Zz theirs,Use,Drop\n");
        fs.put(&path, &theirs);
        let m = s.merge_from_disk(&fs, &l, FileKind::EntrySwaps).expect("merged");
        assert!(m.clean(), "{m:?}");
        assert_eq!(s.save(&fs, &l, now()).unwrap().failures, 0);
        let written = SwapFile::parse(&fs.get(&path).unwrap()).unwrap();
        let has = |n: &str| written.lines.iter().any(|x| x.name == n);
        assert!(has("Zz mine") && has("Zz theirs"), "both lines");
        assert!(!has("Banker"), "my removal");
        assert_eq!(written.lines.len(), SwapFile::parse(SWAPS).unwrap().lines.len() + 1);
    }

    /// The same tag changed on both sides: the merge names it, and takes mine of it; the
    /// game's other change stays. A file on disk that doesn't parse can't be merged.
    #[test]
    fn merge_with_disk_names_a_tag_both_changed() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_bank(&mut s, "Zz mine");
        let key = other_setting(s.prefs().ok().unwrap());
        game_changes_prefs(&fs, &l, |p| {
            let mut t = osrs_formats::read_tags(p).unwrap();
            t[0].name = "Zz theirs".into();
            osrs_formats::write_tags(p, &t).unwrap();
            p.set(key, osrs_formats::Value::Int(7));
        });
        let mut trial = s.clone();
        let m = trial.merge_from_disk(&fs, &l, FileKind::Preferences2).expect("merged");
        assert_eq!(m.clashes, vec!["bank tag \"Zz mine\" (the game's: \"Zz theirs\")".to_string()]);
        let mine = trial.prefs().ok().unwrap();
        assert_eq!(osrs_formats::read_tags(mine).unwrap()[0].name, "Zz mine");
        assert_eq!(mine.get(key), Some(&osrs_formats::Value::Int(7)));
        // Cut short on disk: no merge, nothing changed.
        let path = game_file(&l, FileKind::Preferences2);
        fs.put(&path, &PREFS[..PREFS.len() / 2]);
        let rev = s.revision();
        assert_eq!(s.merge_from_disk(&fs, &l, FileKind::Preferences2), None);
        assert_eq!(s.revision(), rev);
        assert_eq!(s.original[&FileKind::Preferences2], PREFS);
    }

    /// A fresh account (no hidden items section): hiding an item and showing it again
    /// leaves nothing unsaved.
    #[test]
    fn hide_then_unhide_ground_item_is_clean() {
        let mut fresh = vec![5, 0, 2, 0x00, 0x10, 0, 0, 0, 0, 1, 0x02, 0x34, 2];
        fresh.extend_from_slice(b"Alt\0");
        fresh.extend_from_slice(&[0, 0]);
        let (fs, l) = seeded(&fresh);
        let mut s = Session::load(&fs, &l, game());
        crate::ground_state::add_ground_item(s.prefs_mut().unwrap(), "Bones").unwrap();
        s.note_edit(Area::GroundItems);
        assert_eq!(s.changes(), 1);
        crate::ground_state::remove_ground_item(s.prefs_mut().unwrap(), 0);
        s.note_edit(Area::GroundItems);
        assert!(s.dirty().is_empty(), "{:?}", s.dirty());
        assert_eq!(s.changes(), 0);
        assert!(s.encode().unwrap().is_empty());
        // Hidden again: unsaved, and written with the section.
        crate::ground_state::add_ground_item(s.prefs_mut().unwrap(), "Ashes").unwrap();
        s.note_edit(Area::GroundItems);
        assert_eq!(s.dirty(), vec![FileKind::Preferences2]);
        assert_eq!(s.changes_by_area(), vec![(Area::GroundItems, 3)]);
    }

    // ---- One commit path (review fixes, task 2) ---------------------------------------

    /// `commit` is the whole edit: a new revision, an undo step, one count and the snack,
    /// with the model replaced by the edited copy.
    #[test]
    fn commit_is_one_undoable_counted_edit() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        let before = s.revision();
        let changed = s.commit(Area::GroundItems, |_, p: &mut Prefs| {
            p.hidden_ground_items_mut().push("Zz committed".into());
            Ok::<_, ()>(Some("Hid \"Zz committed\"".into()))
        });
        assert_eq!(changed, Ok(true));
        assert_ne!(s.revision(), before, "a new revision: a job started before can't replace it");
        assert_eq!(s.changes_by_area(), vec![(Area::GroundItems, 1)]);
        assert_eq!(s.take_snack().map(|x| x.text).as_deref(), Some("Hid \"Zz committed\""));
        assert!(hidden(&s).contains(&"Zz committed".to_string()));
        assert_eq!(s.undo(), Some(FileKind::Preferences2));
        assert!(!hidden(&s).contains(&"Zz committed".to_string()), "undo puts back the model as it was");
        assert!(s.dirty().is_empty());
        // The swaps files too, each its own area.
        s.commit(Area::ShiftSwaps, |_, f: &mut SwapFile| {
            f.upsert(SwapLine::from_csv("Zz shift,Drop"));
            Ok::<_, ()>(None)
        })
        .unwrap();
        assert_eq!(s.dirty(), vec![FileKind::EntrySwapsAlt]);
        assert_eq!(s.changes_by_area(), vec![(Area::ShiftSwaps, 1)]);
    }

    /// An edit that changes nothing, or is refused, is no edit: same revision, no undo
    /// step, nothing counted, the model untouched.
    #[test]
    fn commit_of_no_change_or_refused_is_no_edit() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        let before = s.revision();
        assert_eq!(s.commit(Area::Swaps, |_, _: &mut SwapFile| Ok::<_, ()>(Some("x".into()))), Ok(false));
        let refused = s.commit(Area::Swaps, |_, f: &mut SwapFile| {
            f.upsert(SwapLine::from_csv("Zz refused,Drop"));
            Err("no")
        });
        assert_eq!(refused, Err("no"));
        assert_eq!(s.revision(), before);
        assert!(!s.can_undo());
        assert_eq!(s.changes(), 0);
        assert!(s.take_snack().is_none());
        assert!(s.swaps().ok().unwrap().lines.iter().all(|x| x.name != "Zz refused"));
    }

    /// The edit sees the model as it is (`now`) beside the copy it changes.
    #[test]
    fn commit_shows_the_edit_the_model_as_it_is() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        let n = s.swaps().ok().unwrap().lines.len();
        s.commit(Area::Swaps, |now, f: &mut SwapFile| {
            assert_eq!(now.lines.len(), n);
            f.lines.clear();
            assert_eq!(now.lines.len(), n, "the copy is edited, not the model");
            Ok::<_, ()>(None)
        })
        .unwrap();
        assert!(s.swaps().ok().unwrap().lines.is_empty());
    }

    /// A locked file is never edited: the edit isn't even run.
    #[test]
    fn commit_to_a_locked_file_is_no_edit() {
        let (fs, l) = seeded(b"\x06\x00\x00rest of an unknown file");
        let mut s = Session::load(&fs, &l, game());
        let before = s.revision();
        let r = s.commit(Area::BankTags, |_, _: &mut Prefs| -> Result<Option<String>, ()> { panic!("run on a locked file") });
        assert_eq!(r, Ok(false));
        assert_eq!(s.revision(), before);
    }

    /// A snapshot (for a draft) is the session without its undo and redo steps: same
    /// revision, same files and edits, so the draft holds exactly what the user had.
    #[test]
    fn snapshot_leaves_out_undo_steps() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        for name in ["Zz a", "Zz b"] {
            s.commit(Area::GroundItems, |_, p: &mut Prefs| {
                p.hidden_ground_items_mut().push(name.into());
                Ok::<_, ()>(None)
            })
            .unwrap();
        }
        s.undo();
        let snap = s.snapshot();
        assert!(!snap.can_undo() && !snap.can_redo());
        assert_eq!(snap.revision(), s.revision());
        assert_eq!(snap.encode().unwrap(), s.encode().unwrap());
        assert_eq!(snap.changes_by_area(), s.changes_by_area());
        assert_eq!(snap.original(FileKind::Preferences2), s.original(FileKind::Preferences2));
        assert!(snap.same_as(&s));
    }

    /// A save that failed part way: the files it wrote are noted as what is on disk, so
    /// the next check doesn't take them for the game's.
    #[test]
    fn note_written_is_what_is_on_disk() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        edit_ground(&mut s, "Zz written");
        let bytes = s.encode().unwrap().remove(0).1;
        fs.put(&game_file(&l, FileKind::Preferences2), &bytes);
        assert_eq!(s.changed_on_disk(&fs, &l), vec![FileKind::Preferences2]);
        s.note_written(FileKind::Preferences2, bytes.clone());
        assert_eq!(s.original(FileKind::Preferences2), Some(&bytes[..]));
        assert!(s.changed_on_disk(&fs, &l).is_empty());
    }

    /// A merge is a new reading of that file only: undo steps of the other files stay.
    #[test]
    fn merge_keeps_other_files_undo_steps() {
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        s.push_undo(FileKind::EntrySwaps, Area::Swaps, None);
        edit_swaps(&mut s, "Zz swap");
        s.push_undo(FileKind::Preferences2, Area::GroundItems, None);
        edit_ground(&mut s, "Zz mine");
        game_changes_prefs(&fs, &l, |p| p.hidden_ground_items_mut().push("From the game".into()));
        assert!(s.merge_from_disk(&fs, &l, FileKind::Preferences2).unwrap().clean());
        assert_eq!(s.undo(), Some(FileKind::EntrySwaps), "the swaps step stays; the prefs one went");
        assert_eq!(s.undo(), None);
    }

    // ---- Files in a version bankstander doesn't know --------------------------------

    /// The u0 game folder with these files in it (only these).
    fn seeded_with(files: &[(FileKind, &[u8])]) -> (MemFs, Layout) {
        let fs = MemFs::new();
        let l = Layout::android_default();
        for (k, b) in files {
            fs.put(&game_file(&l, *k), b);
        }
        (fs, l)
    }

    /// The prefs fixture as version 6: the same layout, another version byte.
    fn prefs_v6() -> Vec<u8> {
        let mut b = PREFS.to_vec();
        b[0] = 6;
        b
    }

    const SWAPS_V2: &[u8] = b"2\nBanker,Bank,Talk-to\nAltar,Pray-at\n";

    fn accepted(pairs: &[(crate::versions::Format, &str)]) -> crate::versions::Versions {
        let mut a = crate::versions::Versions::default();
        for (f, v) in pairs {
            a.insert(*f, v);
        }
        a
    }

    /// A file in another version that reads cleanly is read, but is read only until its
    /// version is accepted: no edit goes in, nothing is unsaved.
    #[test]
    fn an_unknown_version_is_read_only_until_accepted() {
        use crate::versions::Format;
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, SWAPS_V2), (FileKind::Preferences2, &prefs_v6())]);
        let mut s = Session::load(&fs, &l, game());
        assert_eq!(s.swaps().ok().map(|f| f.lines.len()), Some(2), "everything is read");
        assert_eq!(s.read_only(FileKind::EntrySwaps), Some("2".into()));
        assert_eq!(s.read_only(FileKind::Preferences2), Some("6".into()));
        assert_eq!(s.read_only(FileKind::EntrySwapsAlt), None, "missing");
        let before = s.revision();
        let r = s.commit(Area::Swaps, |_, f: &mut SwapFile| -> Result<Option<String>, ()> {
            f.upsert(new_line());
            Ok(None)
        });
        assert_eq!((r, s.revision(), s.dirty()), (Ok(false), before, Vec::new()), "refused, nothing changed");
        s.set_versions(&accepted(&[(Format::Swaps, "2")]));
        assert_eq!(s.read_only(FileKind::EntrySwaps), None);
        assert_eq!(s.read_only(FileKind::Preferences2), Some("6".into()), "per file kind");
        crate::test_support::edit_swaps(&mut s, false, |f| f.upsert(new_line()));
        assert_eq!(s.dirty(), vec![FileKind::EntrySwaps]);
        let r = s.commit(Area::GroundItems, |_, p: &mut Prefs| -> Result<Option<String>, ()> {
            p.hidden_ground_items_mut().push("Bones".into());
            Ok(None)
        });
        assert_eq!(r, Ok(false), "preferences2.dat is still read only");
    }

    /// A save keeps each file's own version; a read-only file is left as it is, and its
    /// line says so. A read-only file is never written, even with an edit in its model.
    #[test]
    fn a_save_keeps_the_version_and_leaves_a_read_only_file_alone() {
        use crate::versions::Format;
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, SWAPS_V2), (FileKind::Preferences2, &prefs_v6())]);
        let mut s = Session::load(&fs, &l, game());
        s.set_versions(&accepted(&[(Format::Prefs, "6")]));
        crate::test_support::edit_prefs(&mut s, Area::GroundItems, |p| p.hidden_ground_items_mut().push("Bones".into()));
        let rep = s.save(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        let saved = fs.get(&game_file(&l, FileKind::Preferences2)).unwrap();
        assert_eq!(saved[0], 6, "its own version");
        assert_eq!(Prefs::parse_any_version(&saved).unwrap().hidden_ground_items().last().map(String::as_str), Some("Bones"));
        let lines: Vec<String> = rep.lines.iter().map(|l| l.text.clone()).collect();
        assert!(lines.iter().any(|t| t == "Left as is (read only): entryswaps.dat is version 2"), "{lines:#?}");
        // Edited while accepted, then no longer accepted: the edit is not written.
        s.set_versions(&accepted(&[(Format::Swaps, "2")]));
        crate::test_support::edit_swaps(&mut s, false, |f| f.upsert(new_line()));
        s.set_versions(&accepted(&[]));
        assert!(s.encode().unwrap().is_empty());
        s.save(&fs, &l, now()).unwrap();
        assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), SWAPS_V2);
    }

    /// Another version that doesn't read cleanly stays locked, naming its version.
    #[test]
    fn an_unknown_version_that_does_not_read_cleanly_is_locked() {
        let mut longer = prefs_v6();
        longer.extend_from_slice(&[0, 1]);
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, b"2\r\nA,x\r\n"), (FileKind::Preferences2, &longer)]);
        let s = Session::load(&fs, &l, game());
        assert_eq!(s.locked_reason(FileKind::EntrySwaps), Some("unknown file version \"2\""));
        assert_eq!(s.locked_reason(FileKind::Preferences2), Some("unknown file version \"6\""));
    }

    /// Keep my changes merges only when what was read, the edits and the game's file now are
    /// one version; another version on disk is no merge.
    #[test]
    fn a_merge_needs_one_version() {
        use crate::versions::Format;
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, SWAPS_V2)]);
        let mut s = Session::load(&fs, &l, game());
        s.set_versions(&accepted(&[(Format::Swaps, "2"), (Format::Swaps, "3")]));
        crate::test_support::edit_swaps(&mut s, false, |f| f.upsert(new_line()));
        assert!(s.clone().merge_with_disk(FileKind::EntrySwaps, b"2\nBanker,Bank,Talk-to\nAltar,Pray-at\nZz game,Use\n").is_some_and(|m| m.clean()));
        assert_eq!(s.clone().merge_with_disk(FileKind::EntrySwaps, b"3\nBanker,Bank,Talk-to\nAltar,Pray-at\n"), None);
        assert_eq!(s.clone().merge_with_disk(FileKind::EntrySwaps, b"1\nBanker,Bank,Talk-to\n"), None);
        assert_eq!(s.version_clash(FileKind::EntrySwaps, b"3\nA,x\n"), Some(("2".into(), "3".into())));
        assert_eq!(s.version_clash(FileKind::EntrySwaps, b"2\nA,x\n"), None);
        // A known version edited, the game's now another.
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        s.set_versions(&accepted(&[(Format::Prefs, "6")]));
        edit_ground(&mut s, "Zz mine");
        assert_eq!(s.clone().merge_with_disk(FileKind::Preferences2, &prefs_v6()), None);
        assert_eq!(s.version_clash(FileKind::Preferences2, &prefs_v6()), Some(("5".into(), "6".into())));
        // A damaged or empty file on disk is no version; "05" is 5.
        assert_eq!(s.version_clash(FileKind::Preferences2, b""), None);
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, SWAPS)]);
        let s = Session::load(&fs, &l, game());
        assert_eq!(s.version_clash(FileKind::EntrySwaps, b"\xef\xbb\xbf1\nA,x\n"), None, "a BOM");
        assert_eq!(s.version_clash(FileKind::EntrySwaps, b"01\nA,x\n"), None);
    }

    /// "01" is version 1 (versions compare as numbers): not read only, and a save keeps
    /// the file's own header bytes, also when it merges with a file the game rewrote
    /// as "01".
    #[test]
    fn a_number_written_another_way_is_the_same_version() {
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, b"01\nAltar,Pray-at\n")]);
        let mut s = Session::load(&fs, &l, game());
        assert_eq!(s.read_only(FileKind::EntrySwaps), None);
        crate::test_support::edit_swaps(&mut s, false, |f| f.upsert(new_line()));
        let out = s.encode().unwrap();
        assert!(out[0].1.starts_with(b"01\n"), "{:?}", String::from_utf8_lossy(&out[0].1));
        // Edits on "1"; the game's file is "01" now: merged, saved as "01".
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, b"1\nAltar,Pray-at\n")]);
        let mut s = Session::load(&fs, &l, game());
        crate::test_support::edit_swaps(&mut s, false, |f| f.upsert(new_line()));
        assert!(s.merge_with_disk(FileKind::EntrySwaps, b"01\nAltar,Pray-at\nBanker,Bank\n").is_some_and(|m| m.clean()));
        let out = s.encode().unwrap();
        assert!(out[0].1.starts_with(b"01\n"), "{:?}", String::from_utf8_lossy(&out[0].1));
    }

    /// An edit refused because its file is read only is noted once, for the screen to
    /// say so; a tap on an edit control of it too (`tried_read_only`).
    #[test]
    fn a_refused_read_only_edit_is_noted() {
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, SWAPS_V2)]);
        let mut s = Session::load(&fs, &l, game());
        crate::test_support::edit_swaps(&mut s, false, |f| f.upsert(new_line()));
        assert_eq!(s.take_tried(), Some(FileKind::EntrySwaps));
        assert_eq!(s.take_tried(), None, "once");
        assert!(s.tried_read_only(FileKind::EntrySwaps));
        assert_eq!(s.take_tried(), Some(FileKind::EntrySwaps));
        assert!(!s.tried_read_only(FileKind::Preferences2), "not read only");
        assert_eq!(s.take_tried(), None);
    }

    /// A draft's bytes go in only in the version of the file read now, and never into a
    /// read-only file.
    #[test]
    fn apply_edits_needs_the_same_version_and_an_editable_file() {
        use crate::versions::Format;
        let (fs, l) = seeded(PREFS);
        let mut s = Session::load(&fs, &l, game());
        assert_eq!(s.apply_edits([(FileKind::EntrySwaps, SWAPS_V2)]), vec![FileKind::EntrySwaps], "another version than the file's");
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, SWAPS_V2)]);
        let mut s = Session::load(&fs, &l, game());
        let edited = b"2\nBanker,Bank,Talk-to\nAltar,Pray-at\nZz,Use\n";
        assert_eq!(s.apply_edits([(FileKind::EntrySwaps, &edited[..])]), vec![FileKind::EntrySwaps], "read only");
        s.set_versions(&accepted(&[(Format::Swaps, "2")]));
        assert!(s.apply_edits([(FileKind::EntrySwaps, &edited[..])]).is_empty());
        assert_eq!(s.dirty(), vec![FileKind::EntrySwaps]);
        // A missing file may take a draft in a version accepted, not in one that isn't.
        assert_eq!(s.apply_edits([(FileKind::EntrySwapsAlt, &b"3\nA,x\n"[..])]), vec![FileKind::EntrySwapsAlt]);
        assert!(s.apply_edits([(FileKind::EntrySwapsAlt, &b"2\nA,x\n"[..])]).is_empty());
    }

    /// What the session lets be edited is what osrs-sync lets be written: a file is
    /// editable (neither read only nor locked) exactly when `Versions::check` passes it.
    #[test]
    fn session_and_sync_agree_on_what_is_editable() {
        use crate::versions::{Format, Versions};
        let mut yes = Versions::default();
        yes.insert(Format::Swaps, "2");
        yes.insert(Format::Prefs, "6");
        let none = Versions::default();
        let prefs = |v: u8, extra: &[u8]| {
            let mut b = PREFS.to_vec();
            b[0] = v;
            b.extend_from_slice(extra);
            b
        };
        let swaps: Vec<(Vec<u8>, &Versions)> = vec![
            (b"1\nAltar,Pray-at\n".to_vec(), &none),
            (b"01\nAltar,Pray-at\n".to_vec(), &none),
            (b"2\nAltar,Pray-at\n".to_vec(), &yes),
            (b"2\nAltar,Pray-at\n".to_vec(), &none),
            (b"3\r\nAltar,Pray-at\r\n".to_vec(), &yes),
        ];
        let prefs_cases: Vec<(Vec<u8>, &Versions)> =
            vec![(prefs(5, &[]), &none), (prefs(6, &[]), &yes), (prefs(6, &[]), &none), (prefs(7, &[0, 1]), &yes)];
        let cases = [FileKind::EntrySwaps, FileKind::EntrySwapsAlt]
            .into_iter()
            .flat_map(|k| swaps.iter().map(move |(b, v)| (k, b.clone(), *v)))
            .chain(prefs_cases.iter().map(|(b, v)| (FileKind::Preferences2, b.clone(), *v)));
        for (k, bytes, versions) in cases {
            let (fs, l) = seeded_with(&[(k, &bytes)]);
            let mut s = Session::load(&fs, &l, game());
            s.set_versions(versions);
            let editable = s.read_only(k).is_none() && s.locked_reason(k).is_none();
            assert_eq!(editable, versions.check(k, &bytes).is_ok(), "{k:?} {:?} {versions:?}", String::from_utf8_lossy(&bytes[..2]));
        }
    }

    /// An empty swap file is locked as empty, not as a version "".
    #[test]
    fn an_empty_swap_file_is_locked_as_empty() {
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, b"")]);
        let s = Session::load(&fs, &l, game());
        assert_eq!(s.locked_reason(FileKind::EntrySwaps), Some("it is empty"));
    }

    /// A swap file starting with a byte-order mark is locked as one whose first line is
    /// not a version number, without the mark's mojibake.
    #[test]
    fn a_bom_swap_file_is_locked_as_not_a_version_number() {
        let (fs, l) = seeded_with(&[(FileKind::EntrySwapsAlt, b"\xef\xbb\xbf1\nAltar,Pray-at\n")]);
        let mut s = Session::load(&fs, &l, game());
        for _ in 0..2 {
            let why = s.locked_reason(FileKind::EntrySwapsAlt).expect("locked").to_string();
            assert!(why.contains("its first line is not a version number"), "{why}");
            assert!(!why.contains('\u{ef}'), "{why}");
            // Read again, the same.
            s.reload_kinds(&fs, &l, &[FileKind::EntrySwapsAlt]);
        }
        // A file that only lacks its final newline is read, not locked.
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, b"1\nAltar,Pray-at")]);
        assert_eq!(Session::load(&fs, &l, game()).locked_reason(FileKind::EntrySwaps), None);
    }

    /// A file on disk in another version that only lacks its final newline (saved by
    /// hand; the save runs with the game closed) is a clash, never merged with nor
    /// written over.
    #[test]
    fn a_clash_counts_a_file_without_a_final_newline() {
        let (fs, l) = seeded_with(&[(FileKind::EntrySwaps, SWAPS)]);
        let s = Session::load(&fs, &l, game());
        assert_eq!(s.version_clash(FileKind::EntrySwaps, b"2\nAltar,Pray-at"), Some(("1".into(), "2".into())));
        assert_eq!(s.version_clash(FileKind::EntrySwaps, b""), None, "empty is damage");
    }

    /// A session put in place of the one it was checked from (a disk check of its
    /// snapshot) takes over its undo and redo, without the steps of the files read again.
    #[test]
    fn keep_history_from_moves_the_steps_of_unchanged_files() {
        let (fs, l) = seeded(PREFS);
        let mut old = Session::load(&fs, &l, game());
        undoable_ground(&mut old, "Zz one");
        crate::test_support::edit_swaps(&mut old, false, |f| f.upsert(new_line()));
        let mut new = old.snapshot();
        assert!(!new.can_undo(), "a snapshot has no history");
        game_changes_prefs(&fs, &l, |p| p.hidden_ground_items_mut().push("From the game".into()));
        new.reload_kinds(&fs, &l, &[FileKind::Preferences2]);
        new.keep_history_from(&old);
        assert_eq!(new.undo(), Some(FileKind::EntrySwaps), "the swaps step came over");
        assert_eq!(new.undo(), None, "the reloaded file's step did not");
        assert_eq!(new.changes(), 0);
        // A fresh read of the same files is another reading: nothing comes over.
        let mut fresh = Session::load(&fs, &l, game());
        fresh.keep_history_from(&old);
        assert!(!fresh.can_undo());
    }

    /// A redo step comes over too, and its counts of the files read again are the new
    /// session's: redone after the check, then edited again, the file read again counts
    /// only the new edit, not the one dropped with its old reading.
    #[test]
    fn keep_history_from_carries_redo_with_the_new_counts() {
        let (fs, l) = seeded(PREFS);
        let mut old = Session::load(&fs, &l, game());
        undoable_ground(&mut old, "Zz one");
        crate::test_support::edit_swaps(&mut old, false, |f| f.upsert(new_line()));
        assert_eq!(old.changes(), 2);
        assert_eq!(old.undo(), Some(FileKind::EntrySwaps));
        let mut new = old.snapshot();
        game_changes_prefs(&fs, &l, |p| p.hidden_ground_items_mut().push("From the game".into()));
        new.reload_kinds(&fs, &l, &[FileKind::Preferences2]);
        new.keep_history_from(&old);
        assert!(new.can_redo(), "the swaps redo came over");
        assert_eq!(new.redo(), Some(FileKind::EntrySwaps));
        assert_eq!(new.changes(), 1, "the swaps edit is back");
        undoable_ground(&mut new, "Zz two");
        assert_eq!(new.changes(), 2, "one swaps edit and the one new ground edit: {:?}", new.changes_by_area());
        assert_eq!(new.undo(), Some(FileKind::Preferences2));
        assert_eq!(new.undo(), Some(FileKind::EntrySwaps));
        assert_eq!(new.undo(), None, "the reloaded file's old step did not come over");
        assert_eq!(new.changes(), 0);
    }
}
