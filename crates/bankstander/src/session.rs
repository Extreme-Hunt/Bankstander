//! An open set of game files: what was read, what parsed, and what changed.
//!
//! Only files that parsed (`Parsed::Ok`) can be edited or saved. A file the formats
//! crate doesn't understand is `Locked` and left exactly as it is; pull and push still
//! move it, since they copy bytes.

use std::collections::HashMap;
use std::io;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::NaiveDateTime;
use osrs_formats::{FormatError, Prefs, SwapFile};
use osrs_sync::{save_profile, FileKind, Fs, Layout, Refused, Report, ReportLine, SaveTarget};

use crate::swaps_state::sort_lines;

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
        let mut s = Session {
            swaps: parse(&reads[&FileKind::EntrySwaps], parse_sorted),
            swaps_alt: parse(&reads[&FileKind::EntrySwapsAlt], parse_sorted),
            prefs: parse(&reads[&FileKind::Preferences2], Prefs::parse),
            source,
            original,
            baseline: HashMap::new(),
            changed: HashSet::new(),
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

    /// Records that `kind`'s parsed model was edited. This is the one way to mark a
    /// file changed: `dirty()` is a cheap lookup of these marks (it runs every frame),
    /// so anything that mutates a model must go through `swaps_mut` / `swaps_alt_mut` /
    /// `prefs_mut` (which call this) or call this itself. Saving or reloading builds a
    /// new `Session`, which clears the marks.
    pub fn mark_changed(&mut self, kind: FileKind) {
        self.changed.insert(kind);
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
        self.changed.insert(FileKind::EntrySwaps);
        self.swaps.ok_mut()
    }

    /// The entryswapsalt model for editing; marks it changed. Call only when editing.
    pub fn swaps_alt_mut(&mut self) -> Option<&mut SwapFile> {
        self.changed.insert(FileKind::EntrySwapsAlt);
        self.swaps_alt.ok_mut()
    }

    /// The preferences2 model for editing; marks it changed. Call only when editing.
    pub fn prefs_mut(&mut self) -> Option<&mut Prefs> {
        self.changed.insert(FileKind::Preferences2);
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
    /// updates `current/`). Locked and missing files are never written. Saving into
    /// the PC client's folder is refused while the game runs.
    pub fn save(&self, fs: &dyn Fs, l: &Layout, now: NaiveDateTime) -> Result<Report, Refused> {
        let files = match self.encode() {
            Ok(f) => f,
            Err(e) => {
                return Ok(Report {
                    lines: vec![ReportLine { ok: false, text: format!("Nothing saved: {e}"), subject: None }],
                    failures: 1,
                })
            }
        };
        if let SaveTarget::Folder { dir, .. } = &self.source {
            if in_pc_users(l, dir) && fs.game_running().unwrap_or(true) {
                return Err(Refused::GameRunning);
            }
        }
        let mut rep = if files.is_empty() { Report::default() } else { save_profile(fs, l, &self.source, &files, now)? };
        for kind in FileKind::ALL {
            let name = kind.file_name();
            let text = if let Some(reason) = self.locked_reason(kind) {
                format!("Left as is (not understood): {name}: {reason}")
            } else if !self.original.contains_key(&kind) {
                format!("Missing, not written: {name}")
            } else if files.iter().any(|(k, _)| *k == kind) {
                continue;
            } else {
                format!("Unchanged: {name}")
            };
            rep.lines.push(ReportLine { ok: true, text, subject: None });
        }
        Ok(rep)
    }
}

/// Whether `dir` is a PC client account folder (`<pc users>/<id>`).
fn in_pc_users(l: &Layout, dir: &Path) -> bool {
    let users = l.pc_users.as_deref();
    users.is_some_and(|u| dir.parent().is_some_and(|parent| same_dir(u, parent)))
}

/// Lexical form of a directory path for comparison: no verbatim prefix, `/` separators,
/// no trailing separator, lower case (the PC client's folder is on a case-insensitive
/// filesystem).
fn norm_dir(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    s.trim_end_matches('/').to_lowercase()
}

/// Whether two paths name the same folder, however they were spelled: canonical
/// paths when both exist, otherwise the normalised spelling.
fn same_dir(a: &Path, b: &Path) -> bool {
    if let (Ok(x), Ok(y)) = (a.canonicalize(), b.canonicalize()) {
        if x == y {
            return true;
        }
    }
    norm_dir(a) == norm_dir(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use osrs_formats::SwapLine;
    use osrs_sync::{AccountId, MemFs, Place};

    const PREFS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat");
    const SWAPS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swaps_u0.dat");
    const SWAPS_ALT: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swapsalt_u0.dat");
    const SYNC: &str = "/storage/emulated/0/Documents/bankstander";

    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(20, 15, 0).unwrap()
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
        assert!(texts.contains(&"Copied entryswaps.dat -> u0-5555555555555555555 client"), "{texts:?}");
        assert!(texts.contains(&"Copied entryswaps.dat -> current/u0-5555555555555555555/"), "{texts:?}");
        assert!(!texts.iter().any(|t| t.starts_with("Copied entryswapsalt") || t.starts_with("Copied preferences2")), "{texts:?}");
        assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), expected);
        assert_eq!(fs.get(&cur_file(FileKind::EntrySwaps)).unwrap(), expected);
        assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwapsAlt)).unwrap(), SWAPS_ALT);
        assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), PREFS);
        assert_eq!(fs.get(&cur_file(FileKind::Preferences2)).unwrap(), PREFS);
        // One backup of the game file, one of the current/ copy.
        let backups = fs.paths().iter().filter(|p| p.starts_with(&format!("{SYNC}/osrs_backups/u0-5555555555555555555/"))).count();
        assert_eq!(backups, 2);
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
    fn norm_dir_ignores_case_separators_and_verbatim_prefix() {
        let want = norm_dir(Path::new(r"C:\Users\Me\.runelite"));
        for p in [r"c:\users\me\.RuneLite\", r"\\?\C:\Users\Me\.runelite", "C:/Users/Me/.runelite/", r"\\?\c:\USERS\me\.runelite\"] {
            assert_eq!(norm_dir(Path::new(p)), want, "{p}");
        }
        assert_ne!(norm_dir(Path::new(r"C:\Users\Me\.runelite2")), want);
        assert!(same_dir(Path::new(r"C:\Nope\Missing\"), Path::new(r"\\?\c:\nope\missing")));
    }

    #[test]
    fn pc_folder_opened_with_another_spelling_is_guarded() {
        let fs = MemFs::new();
        let mut l = Layout::android_default();
        l.pc_users = Some(PathBuf::from(r"C:\Nope\Pc\Users"));
        let src = SaveTarget::Folder { dir: PathBuf::from(r"\\?\c:\nope\pc\users\123\"), backup_dir: PathBuf::from("/s/osrs_backups/pc-123") };
        let s = Session::load(&fs, &l, src);
        fs.set_running(true);
        assert!(matches!(s.save(&fs, &l, now()), Err(Refused::GameRunning)));
    }
}
