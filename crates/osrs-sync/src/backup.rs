//! Backups of an account's files, in `osrs_backups/<key>/`, one folder per backup:
//! `osrs_backups/<key>/<YYYY-MM-DD_HH-MM-SSZ>[_N]/<game file name>`. A backup (a set) is
//! exactly one folder, holding the files one operation backed up under the game's own
//! names (`preferences2.dat`, `entryswaps.dat`, `entryswapsalt.dat`).
//!
//! A folder's name says when the set was made, in UTC, marked with a `Z`
//! (`2026-10-25_01-30-00Z`), so the hour that comes twice when clocks go back can't make a
//! later backup sort as older. A second set in the same second gets `_2`, then `_3`, …
//! (which shouldn't happen; it guards against a future bug). A name in any other shape is
//! not a backup: the flat files of the old layout (`entryswaps_20261025_013000Z.dat`) are
//! never read, listed, pruned or deleted (Delete… too keeps them: [`own_folder`], [`set_file`]). Everything that orders or compares backups uses
//! the UTC instant; what the user sees is local time ([`shown_time`]).
//!
//! A set is written whole or not at all: its files go into a hidden temporary folder in
//! the account's folder (`.<name>.osrs-tmp`), which is then renamed to its name in one
//! step, which first marks it complete ([`SET_COMPLETE`]) and is flushed before it is
//! reported done. One left by a crash is in no listing; once it is [`STALE_TMP_AGE`] old
//! the next backup into that account finishes it when it is marked complete (its rename
//! was lost, and it may hold the only backup of a file written over after it) and
//! removes it when it is not (an interrupted set never becomes one).
//!
//! A set says what made it ([`Origin`]): an empty file `.origin-<token>` in its folder
//! ([`ORIGIN_PREFIX`]), made in the same step as its completion mark. An older set without
//! one says nothing.

use crate::fs::{Entry, EntryKind, Fs, ORIGIN_PREFIX, SET_COMPLETE, TMP_SUFFIX};
use crate::layout::{AccountId, FileKind, Layout};
use crate::report::log_safe;
use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How old a set's leftover temporary folder must be before a backup settles it: a backup
/// in progress finishes (or removes its own) well within this.
pub(crate) const STALE_TMP_AGE: Duration = Duration::from_secs(10 * 60);

/// The name of the folder of a set made at `now` in round `n`: `YYYY-MM-DD_HH-MM-SSZ`,
/// the time in UTC, with `_N` for a round after the first.
fn folder_name(now: DateTime<Utc>, n: u32) -> String {
    let ts = now.format("%Y-%m-%d_%H-%M-%SZ");
    if n == 1 {
        ts.to_string()
    } else {
        format!("{ts}_{n}")
    }
}

/// What made a backup set: the operation that backed up the files it was about to write
/// over. Recorded in the set's folder as an empty file `.origin-<token>`
/// ([`ORIGIN_PREFIX`], [`Origin::token`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Save (the game files, a folder's or edited copies, before they were saved over).
    Save,
    /// "Back up now".
    BackUpNow,
    /// Copy from this account (the account's files before they were copied over; the
    /// source's own edited copies before they were refreshed from its game files).
    CopyFrom(AccountId),
    /// Restore of the set made at this instant (the game files before it).
    Restore(DateTime<Utc>),
}

impl Origin {
    /// The token of the marker's name: `save`, `back-up-now`, `copy-from-<account key>`
    /// or `restore-<YYYY-MM-DD_HH-MM-SSZ>` (the restored set's time, in UTC). Only
    /// `[A-Za-z0-9_-]`, at most 64 bytes.
    pub fn token(&self) -> String {
        let t = match self {
            Origin::Save => "save".to_string(),
            Origin::BackUpNow => "back-up-now".to_string(),
            Origin::CopyFrom(a) => format!("copy-from-{}", a.key()),
            Origin::Restore(at) => format!("restore-{}", folder_name(*at, 1)),
        };
        assert!(t.len() <= 64 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'), "origin token {t:?}");
        t
    }

    /// The origin `token` says ([`Origin::token`]); `None` for anything else.
    pub fn parse(token: &str) -> Option<Origin> {
        match token {
            "save" => Some(Origin::Save),
            "back-up-now" => Some(Origin::BackUpNow),
            _ => {
                if let Some(key) = token.strip_prefix("copy-from-") {
                    return AccountId::from_key(key).map(Origin::CopyFrom);
                }
                let (at, round) = parse_backup_folder(token.strip_prefix("restore-")?)?;
                (round == 1).then_some(Origin::Restore(at))
            }
        }
    }

    /// The origin a file named `name` in a set's folder records, if it is a marker whose
    /// token parses.
    fn of_marker(name: &str) -> Option<Origin> {
        Origin::parse(name.strip_prefix(ORIGIN_PREFIX)?)
    }
}

/// Whether a file named `name` is a set's origin marker (`.origin-…`), parsed or not.
fn is_origin_marker(name: &str) -> bool {
    name.starts_with(ORIGIN_PREFIX)
}

/// The hidden temporary folder a set named `folder` is written in.
fn temp_name(folder: &str) -> String {
    format!(".{folder}{TMP_SUFFIX}")
}

/// The set folder a temporary folder `name` is for, if it is one ([`temp_name`]).
fn temp_of(name: &str) -> Option<&str> {
    name.strip_prefix('.')?.strip_suffix(TMP_SUFFIX).filter(|f| parse_backup_folder(f).is_some())
}

/// What a backup folder's name says: when (a UTC instant) and its `_N` suffix (1 without
/// one). `None` unless the name is exactly `YYYY-MM-DD_HH-MM-SSZ[_N]` with N from 2, no
/// leading zero, as [`folder_name`] makes them.
pub fn parse_backup_folder(name: &str) -> Option<(DateTime<Utc>, u32)> {
    fn digits(s: &str) -> bool {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
    }
    let (stamp, round) = match name.get(20..) {
        Some("") => (name, 1),
        Some(rest) => {
            let n = rest.strip_prefix('_').filter(|n| digits(n) && !n.starts_with('0'))?;
            (&name[..20], n.parse::<u32>().ok().filter(|n| *n >= 2)?)
        }
        None => return None,
    };
    // `YYYY-MM-DD_HH-MM-SSZ`: digits where the format has them, its marks elsewhere.
    let shape = "dddd-dd-dd_dd-dd-ddZ";
    let fits = stamp.len() == shape.len() && stamp.bytes().zip(shape.bytes()).all(|(c, f)| if f == b'd' { c.is_ascii_digit() } else { c == f });
    // chrono reads second 60 as a leap second; a name never has one.
    if !fits || &stamp[17..19] >= "60" {
        return None;
    }
    let naive = NaiveDateTime::parse_from_str(&stamp[..19], "%Y-%m-%d_%H-%M-%S").ok()?;
    Some((naive.and_utc(), round))
}

/// The kind of game file named exactly `name`.
fn kind_named(name: &str) -> Option<FileKind> {
    FileKind::ALL.into_iter().find(|k| k.file_name() == name)
}

/// Whether a file named `name` in a set's folder is the app's: a game file, the set's
/// completion mark ([`SET_COMPLETE`]) or its origin marker ([`ORIGIN_PREFIX`]). Delete…
/// removes only these from a set's folder.
pub(crate) fn set_file(name: &str) -> bool {
    kind_named(name).is_some() || name == SET_COMPLETE || is_origin_marker(name)
}

/// Whether `e` is a set's temporary folder ([`temp_name`]), all of which is the app's.
pub(crate) fn is_temp(e: &Entry) -> bool {
    e.kind == EntryKind::Dir && temp_of(&e.name).is_some()
}

/// Whether `e`, an entry directly in an account's backups folder, with its entries
/// `kids`, is one of the app's own folders, which Delete… empties of the app's files: a
/// set's folder (named as a set, holding a game file; only its [`set_file`]s go) or a
/// set's temporary folder ([`temp_name`]; all of it goes), either holding nothing but
/// files. Anything else there is not the app's, and is kept.
pub(crate) fn own_folder(e: &Entry, kids: &[Entry]) -> bool {
    let set = || parse_backup_folder(&e.name).is_some() && kids.iter().any(|k| k.kind == EntryKind::File && kind_named(&k.name).is_some());
    e.kind == EntryKind::Dir && kids.iter().all(|k| k.kind == EntryKind::File) && (temp_of(&e.name).is_some() || set())
}

/// What a backup's path says: which file (its name, the game's own), and when and in
/// which round its set was made (its folder's name, see [`parse_backup_folder`]).
pub fn parse_backup_path(p: &Path) -> Option<(FileKind, DateTime<Utc>, u32)> {
    let kind = kind_named(&p.file_name()?.to_string_lossy())?;
    let (at, round) = parse_backup_folder(&p.parent()?.file_name()?.to_string_lossy())?;
    Some((kind, at, round))
}

/// Where a file's backup is, and whether it was made just now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backed {
    pub path: PathBuf,
    /// `false`: the newest backup of the file already held the same bytes, so none was
    /// written and `path` is that one.
    pub made: bool,
}

/// The listing of an account's backups folder `dir`, both levels: none when it is surely
/// missing; one that can't be read is an error.
fn listing(fs: &dyn Fs, dir: &Path) -> io::Result<Vec<(Entry, Vec<Entry>)>> {
    match fs.list_entries_deep(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        r => r,
    }
}

/// Backs up `files` (each the bytes of a game file of that kind, about to be written
/// over) into `dir`, as one set: a file whose newest backup in `dir` already holds its
/// bytes is not backed up again (that backup is returned, not `made`); the others go into
/// one new set (see [`write_set`]), recording `origin`. In the order of `files`. Fails,
/// with nothing made, if `dir` can't be read or the set can't be written.
pub(crate) fn back_up(fs: &dyn Fs, dir: &Path, files: &[(FileKind, &[u8])], now: DateTime<Utc>, origin: &Origin) -> io::Result<Vec<Backed>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let listed = listing(fs, dir)?;
    let sets = grouped(dir, listed.clone());
    let mut out: Vec<Option<Backed>> = Vec::new();
    let mut new: Vec<(FileKind, &[u8])> = Vec::new();
    for (kind, data) in files {
        // The newest backup of this kind; one that can't be read is no copy.
        let newest = sets.iter().find_map(|s| s.files.iter().find(|f| f.0 == *kind).map(|f| f.1.clone()));
        match newest.filter(|p| fs.read(p).is_ok_and(|d| d == *data)) {
            Some(path) => out.push(Some(Backed { path, made: false })),
            None => {
                out.push(None);
                new.push((*kind, data));
            }
        }
    }
    let made = if new.is_empty() { None } else { Some(write_set(fs, dir, &listed, &new, now, origin)?) };
    Ok(out
        .into_iter()
        .zip(files)
        .map(|(b, (kind, _))| b.unwrap_or_else(|| Backed { path: made.as_deref().unwrap_or(dir).join(kind.file_name()), made: true }))
        .collect())
}

/// Backs up every game file the folder `base` holds (each of `FileKind::ALL` that is
/// there; a missing one is left out) into `dir` as one set, recording `origin`. No set is
/// made when the newest set in `dir` holds the same files (the same kinds, the same
/// bytes): that set's files are returned, not `made` (and it keeps its own origin). Empty when `base` holds none of the files. A game file
/// that can't be read (other than missing), a backups folder that can't be read, or a set
/// that can't be written is an error, and nothing of the set is left: the caller then
/// writes nothing to the game.
pub(crate) fn take_snapshot(fs: &dyn Fs, base: &Path, dir: &Path, now: DateTime<Utc>, origin: &Origin) -> io::Result<Vec<Backed>> {
    let mut files: Vec<(FileKind, Vec<u8>)> = Vec::new();
    for kind in FileKind::ALL {
        match fs.read(&base.join(kind.file_name())) {
            Ok(d) => files.push((kind, d)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let listed = listing(fs, dir)?;
    // The newest set, if it holds exactly these files: one that can't be read is no copy.
    if let Some(set) = grouped(dir, listed.clone()).into_iter().next().filter(|s| s.files.len() == files.len()) {
        let same = set.files.iter().zip(&files).all(|((k, p, _), (kind, data))| k == kind && fs.read(p).is_ok_and(|d| d == *data));
        if same {
            return Ok(set.files.into_iter().map(|(_, path, _)| Backed { path, made: false }).collect());
        }
    }
    let new: Vec<(FileKind, &[u8])> = files.iter().map(|(k, d)| (*k, d.as_slice())).collect();
    let folder = write_set(fs, dir, &listed, &new, now, origin)?;
    Ok(files.iter().map(|(k, _)| Backed { path: folder.join(k.file_name()), made: true }).collect())
}

/// How many names `write_set` tries in one second before it gives up (a guard: the
/// second's names are `_2`, `_3`, … and a clash shouldn't happen at all).
const MAX_ROUNDS: u32 = 1000;

/// Writes `files` as one new set in `dir`, whose listing is `listed`, and returns its
/// folder: named for `now` in the first round whose name (and temporary name) nothing in
/// `dir` has, never over anything. The set claims its hidden temporary folder
/// ([`Fs::create_dir`], which fails when anything is there: another writer's is never
/// shared, and the next round is tried), writes its files into it, then renames it to
/// the set's name in one step ([`Fs::rename_dir`], which also records `origin`), so a
/// set is whole or not there. On a
/// failure what was written is removed (best effort; a write that failed after its file
/// landed, as a root write timing out after its rename, included) and the error
/// returned. Before, a temporary folder a crash left in `dir` is finished or removed
/// once it is [`STALE_TMP_AGE`] old ([`settle_stale_temps`]).
fn write_set(fs: &dyn Fs, dir: &Path, listed: &[(Entry, Vec<Entry>)], files: &[(FileKind, &[u8])], now: DateTime<Utc>, origin: &Origin) -> io::Result<PathBuf> {
    let mut taken: std::collections::HashSet<String> = listed.iter().map(|(e, _)| e.name.clone()).collect();
    taken.extend(settle_stale_temps(fs, dir, listed, &taken, now.into()));
    if listed.is_empty() {
        // No listing: the account's folder may be missing (its first backup).
        fs.create_dir_all(dir)?;
    }
    let mut round = 1;
    let (name, temp) = loop {
        let name = (round..=MAX_ROUNDS).find(|n| !taken.contains(&folder_name(now, *n)) && !taken.contains(&temp_name(&folder_name(now, *n))));
        let Some(n) = name else {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("no free backup name for {} in {}", folder_name(now, 1), dir.display())));
        };
        let name = folder_name(now, n);
        let temp = dir.join(temp_name(&name));
        match fs.create_dir(&temp) {
            Ok(()) => break (name, temp),
            // Another writer has it: the next round.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                taken.insert(temp_name(&name));
                round = n + 1;
            }
            Err(e) => return Err(e),
        }
    };
    let folder = dir.join(&name);
    let mut written: Vec<PathBuf> = Vec::new();
    let mut result = Ok(());
    for (kind, data) in files {
        let p = temp.join(kind.file_name());
        written.push(p.clone());
        result = fs.write(&p, data);
        if result.is_err() {
            break;
        }
    }
    let token = origin.token();
    if result.is_ok() {
        result = fs.rename_dir(&temp, &folder, Some(&token));
    }
    if let Err(e) = result {
        // A set is whole or not there: what this one wrote goes (its completion and origin
        // marks too, after a rename refused), then its folder. (After a rename that landed
        // and then failed, neither is there any more: the set stays whole under its name,
        // an extra backup.)
        written.push(temp.join(SET_COMPLETE));
        written.push(temp.join(format!("{ORIGIN_PREFIX}{token}")));
        fs.remove_files(&written);
        fs.remove_empty_dirs(std::slice::from_ref(&temp));
        return Err(e);
    }
    Ok(folder)
}

/// Settles, in `dir` (listed as `listed`, with the names in `taken`), each temporary
/// folder of a set a crash left there ([`temp_name`]) last modified at least
/// [`STALE_TMP_AGE`] before `now`. One marked complete ([`SET_COMPLETE`], put there in
/// the rename's own step, after every file of the set) is finished: the rename was lost
/// (its flush failed, then the power), and it may hold the only backup of a game file
/// written over after it, so its other plain files (half written) are removed and it is
/// renamed to its set's name, in the first round nothing has; its origin marker, written
/// in the same step as the mark, stays (none is added). One without the mark was
/// interrupted, some of its files written or none: removed (its plain files, then the
/// folder), never a set. One whose age can't be told is kept, and so is anything that
/// can't be renamed or removed. Returns the names it gave. Only logged: they are in no
/// listing the user sees until finished.
fn settle_stale_temps(fs: &dyn Fs, dir: &Path, listed: &[(Entry, Vec<Entry>)], taken: &std::collections::HashSet<String>, now: SystemTime) -> Vec<String> {
    let mut given: Vec<String> = Vec::new();
    for (e, kids) in listed {
        let Some((at, _)) = (if e.kind == EntryKind::Dir { temp_of(&e.name).and_then(parse_backup_folder) } else { None }) else { continue };
        let path = dir.join(&e.name);
        let stale = match fs.info(&path) {
            Ok(Some(info)) => info.modified.and_then(|t| now.duration_since(t).ok()).is_some_and(|age| age >= STALE_TMP_AGE),
            _ => false,
        };
        if !stale {
            continue;
        }
        let plain = |k: &&Entry| k.kind == EntryKind::File;
        let complete = kids.iter().filter(plain).any(|k| k.name == SET_COMPLETE);
        let kept = |k: &&Entry| complete && set_file(&k.name);
        let rest: Vec<PathBuf> = kids.iter().filter(plain).filter(|k| !kept(k)).map(|k| path.join(&k.name)).collect();
        fs.remove_files(&rest);
        let shown = |p: &Path| log_safe(&p.display().to_string());
        if complete {
            let free = (1..=MAX_ROUNDS).map(|n| folder_name(at, n)).find(|f| !taken.contains(f) && !given.contains(f));
            let Some(name) = free else { continue };
            match fs.rename_dir(&path, &dir.join(&name), None) {
                Ok(()) => {
                    log::info!("finished the leftover backup folder {} as {name}", shown(&path));
                    given.push(name);
                }
                Err(e) => log::warn!("could not finish the leftover backup folder {}: {}", shown(&path), log_safe(&e.to_string())),
            }
        } else {
            match fs.remove_empty_dirs(std::slice::from_ref(&path)).pop() {
                Some(Ok(())) => log::info!("removed the leftover temporary folder {}", shown(&path)),
                Some(Err(e)) => log::warn!("could not remove the leftover temporary folder {}: {}", shown(&path), log_safe(&e.to_string())),
                None => {}
            }
        }
    }
    given
}

/// How a backup's time is shown: in the device's local time, "2026-12-07 18:52:04".
pub fn shown_time(at: DateTime<Utc>) -> String {
    #[cfg(test)]
    if test_zone::on() {
        return shown_time_in(at, &test_zone::Cet2026);
    }
    shown_time_in(at, &Local)
}

/// [`shown_time`] in zone `tz`.
pub fn shown_time_in<Tz: TimeZone>(at: DateTime<Utc>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    at.with_timezone(tz).format("%Y-%m-%d %H:%M:%S").to_string()
}

/// One backup: a set's folder and the files in it, made in one go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSet {
    /// When, as a UTC instant ([`shown_time`] shows it in local time).
    pub at: DateTime<Utc>,
    /// The folder's `_N` suffix: 1 for none. Two sets in the same second make rounds 1
    /// and 2.
    pub round: u32,
    /// The set's folder.
    pub dir: PathBuf,
    /// What made it, from its origin marker ([`Origin`]); `None` for a set without one
    /// (an older set) or whose marker doesn't parse.
    pub origin: Option<Origin>,
    /// The names of its origin markers (`.origin-…`), parsed or not: they go with it.
    pub markers: Vec<String>,
    /// Each file: what it is a backup of, where it is, its size in bytes. In
    /// `FileKind::ALL` order.
    pub files: Vec<(FileKind, PathBuf, u64)>,
}

/// `a`'s backups in `osrs_backups/<key>/`, newest first: each folder whose name
/// [`parse_backup_folder`] understands, with the plain files in it named as a game file.
/// Anything else is left out (a folder holding none of them, other names, the old flat
/// files). One listing ([`Fs::list_entries_deep`]), however many backups. Lenient on
/// purpose: a folder that is missing or can't be listed in full lists none, and offering
/// fewer backups loses nothing.
pub fn list_backups(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Vec<BackupSet> {
    let dir = l.backup_dir_for(a);
    grouped(&dir, fs.list_entries_deep(&dir).unwrap_or_default())
}

/// [`list_backups`], strict: a folder that is missing has none, but one that can't be
/// listed is an error ("Could not read the backups in <folder>: <why>"), never "no
/// backups". For what the user picks a backup from.
pub fn list_backups_strict(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Result<Vec<BackupSet>, String> {
    let dir = l.backup_dir_for(a);
    match listing(fs, &dir) {
        Ok(entries) => Ok(grouped(&dir, entries)),
        Err(e) => Err(format!("Could not read the backups in {}: {}", dir.display(), crate::report::why(&e))),
    }
}

/// The sets in `listed`, the listing of `dir` (see [`list_backups`]), newest first.
pub(crate) fn grouped(dir: &Path, listed: Vec<(Entry, Vec<Entry>)>) -> Vec<BackupSet> {
    let order = |k: &FileKind| FileKind::ALL.iter().position(|x| x == k);
    let mut sets: Vec<BackupSet> = listed
        .into_iter()
        .filter(|(e, _)| e.kind == EntryKind::Dir)
        .filter_map(|(e, kids)| {
            let (at, round) = parse_backup_folder(&e.name)?;
            let folder = dir.join(&e.name);
            let mut files: Vec<(FileKind, PathBuf, u64)> =
                kids.iter().filter(|k| k.kind == EntryKind::File).filter_map(|k| Some((kind_named(&k.name)?, folder.join(&k.name), k.size))).collect();
            files.sort_by_key(|f| order(&f.0));
            let origin = kids.iter().filter(|k| k.kind == EntryKind::File).find_map(|k| Origin::of_marker(&k.name));
            let markers = kids.iter().filter(|k| k.kind == EntryKind::File && is_origin_marker(&k.name)).map(|k| k.name.clone()).collect();
            (!files.is_empty()).then_some(BackupSet { at, round, dir: folder, origin, markers, files })
        })
        .collect();
    sets.sort_by_key(|s| std::cmp::Reverse((s.at, s.round)));
    sets
}

/// When `a`'s newest backup was made: the newest instant a backup folder's name in
/// `osrs_backups/<key>/` says; `None` without one. Names only (one `list_dir`, nothing
/// inside a folder looked at: every refresh asks, P3-3), so an empty folder named like a
/// backup would count: this only fills a card's line.
pub fn last_backup_at(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Option<DateTime<Utc>> {
    let names = fs.list_dir(&l.backup_dir_for(a)).unwrap_or_default();
    names.iter().filter_map(|n| parse_backup_folder(n)).map(|p| p.0).max()
}

/// `a`'s backups of its `kind` file, newest first: plain files only, in one listing.
/// Lenient like [`list_backups`].
#[cfg(test)]
pub fn backups_newest_first(fs: &dyn Fs, l: &Layout, a: &AccountId, kind: FileKind) -> Vec<PathBuf> {
    list_backups(fs, l, a).into_iter().filter_map(|s| s.files.into_iter().find(|f| f.0 == kind).map(|f| f.1)).collect()
}

/// The backups of `kind` in `dir`, newest first: that file in each set that holds it (a
/// set without it is left out). One listing ([`Fs::list_entries_deep`]); a missing or
/// unreadable folder has none.
pub(crate) fn newest_first(fs: &dyn Fs, dir: &Path, kind: FileKind) -> Vec<PathBuf> {
    grouped(dir, fs.list_entries_deep(dir).unwrap_or_default()).into_iter().filter_map(|s| s.files.into_iter().find(|f| f.0 == kind).map(|f| f.1)).collect()
}

/// A zone for tests, so that they don't depend on the machine's: Central European
/// Time in 2026, +01:00, with summer time (+02:00) from 29 March 01:00 UTC to 25 October
/// 01:00 UTC. On 25 October 02:00 to 03:00 local comes twice; on 29 March it never comes.
#[cfg(test)]
pub(crate) mod test_zone {
    // Clippy 1.100 false positive on the `thread_local!` below, whose initializer is
    // already `const { … }` (lint attributes on the macro call are ignored).
    #![allow(clippy::missing_const_for_thread_local)]
    use chrono::{Duration, FixedOffset, LocalResult, NaiveDate, NaiveDateTime, TimeZone};
    use std::cell::Cell;

    #[derive(Debug, Clone, Copy)]
    pub struct Cet2026;

    fn utc(m: u32, d: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(1, 0, 0).unwrap()
    }

    fn hours(h: i32) -> FixedOffset {
        FixedOffset::east_opt(h * 3600).unwrap()
    }

    impl TimeZone for Cet2026 {
        type Offset = FixedOffset;
        fn from_offset(_: &FixedOffset) -> Self {
            Cet2026
        }
        fn offset_from_local_date(&self, local: &NaiveDate) -> LocalResult<FixedOffset> {
            self.offset_from_local_datetime(&local.and_hms_opt(0, 0, 0).unwrap())
        }
        fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<FixedOffset> {
            // Each offset that maps back to itself; summer time's (the earlier instant) first.
            let fits: Vec<FixedOffset> = [hours(2), hours(1)]
                .into_iter()
                .filter(|o| self.offset_from_utc_datetime(&(*local - Duration::seconds(o.local_minus_utc().into()))) == *o)
                .collect();
            match fits[..] {
                [o] => LocalResult::Single(o),
                [a, b] => LocalResult::Ambiguous(a, b),
                _ => LocalResult::None,
            }
        }
        fn offset_from_utc_date(&self, utc: &NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&utc.and_hms_opt(0, 0, 0).unwrap())
        }
        fn offset_from_utc_datetime(&self, at: &NaiveDateTime) -> FixedOffset {
            if (utc(3, 29)..utc(10, 25)).contains(at) {
                hours(2)
            } else {
                hours(1)
            }
        }
    }

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
    }

    /// Runs `f` with times shown in [`Cet2026`] instead of the device's zone (on this
    /// thread: each test has its own).
    pub fn in_cet<R>(f: impl FnOnce() -> R) -> R {
        ON.set(true);
        let r = f();
        ON.set(false);
        r
    }

    /// Whether [`in_cet`] is running.
    pub fn on() -> bool {
        ON.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::MemFs;
    use chrono::NaiveDate;

    fn norm(p: &Path) -> String {
        p.to_string_lossy().replace('\\', "/")
    }

    fn now() -> DateTime<Utc> {
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(19, 54, 32).unwrap().and_utc()
    }

    /// `/game` holding every game file, each `data` followed by its kind's index.
    fn game(fs: &MemFs, data: &str) {
        for (i, k) in FileKind::ALL.iter().enumerate() {
            fs.put(&format!("/game/{}", k.file_name()), format!("{data}{i}").as_bytes());
        }
    }

    fn snap(fs: &dyn Fs, at: DateTime<Utc>) -> Vec<String> {
        take_snapshot(fs, "/game".as_ref(), "/bk".as_ref(), at, &Origin::Save).unwrap().iter().map(|b| norm(&b.path)).collect()
    }

    /// Everything under `/bk/`, files and folders, sorted.
    fn under_bk(fs: &MemFs) -> Vec<String> {
        let mut out: Vec<String> = fs.paths().into_iter().filter(|p| p.starts_with("/bk/")).collect();
        for e in fs.list_dir("/bk".as_ref()).unwrap_or_default() {
            if fs.is_dir(&Path::new("/bk").join(&e)).unwrap() {
                out.push(format!("/bk/{e}/"));
            }
        }
        out.sort();
        out
    }

    /// A set is one folder named for its second in UTC (`YYYY-MM-DD_HH-MM-SSZ`), its files
    /// keeping the game's names; another set in the same second gets `_2`, then `_3`.
    #[test]
    fn a_set_is_one_folder_named_for_its_second() {
        let fs = MemFs::new();
        let mut made = Vec::new();
        for d in ["x", "y", "z"] {
            game(&fs, d);
            made.push(snap(&fs, now()));
        }
        let names = |f: &str| FileKind::ALL.iter().map(|k| format!("/bk/{f}/{}", k.file_name())).collect::<Vec<_>>();
        assert_eq!(made, [names("2026-12-02_19-54-32Z"), names("2026-12-02_19-54-32Z_2"), names("2026-12-02_19-54-32Z_3")]);
        let i = FileKind::ALL.iter().position(|k| *k == FileKind::EntrySwaps).unwrap();
        assert_eq!(fs.get("/bk/2026-12-02_19-54-32Z_2/entryswaps.dat").unwrap(), format!("y{i}").as_bytes());
        assert_eq!(folder_name(now() + chrono::Duration::milliseconds(900), 1), "2026-12-02_19-54-32Z", "no sub-second part");
    }

    #[test]
    fn folder_names_parse_back_and_nothing_else_does() {
        let t = NaiveDate::from_ymd_opt(2026, 10, 25).unwrap().and_hms_opt(1, 30, 7).unwrap().and_utc();
        for n in 1..=12 {
            assert_eq!(parse_backup_folder(&folder_name(t, n)), Some((t, n)), "{}", folder_name(t, n));
        }
        assert_eq!(parse_backup_folder("2026-12-18_18-15-47Z"), Some((NaiveDate::from_ymd_opt(2026, 12, 18).unwrap().and_hms_opt(18, 15, 47).unwrap().and_utc(), 1)));
        for bad in [
            "entryswaps_20261207_185204Z.dat",
            "entryswaps_20261207_185204Z",
            "2026-12-07_18-52-04",
            "2026-12-07_18-52-04z",
            "2026-12-07_18-52-04ZZ",
            "2026-12-07 18-52-04Z",
            "2026-12-07_18:52:04Z",
            "2026-12-07_18-52-04.123Z",
            "2026-12-07_18-52-04Z_1",
            "2026-12-07_18-52-04Z_0",
            "2026-12-07_18-52-04Z_02",
            "2026-12-07_18-52-04Z_",
            "2026-12-07_18-52-04Z_2_2",
            "2026-12-07_18-52-04Z (2)",
            "2026-12-07_18-52-60Z",
            "2026-13-07_18-52-04Z",
            "2026-12-7_18-52-04Z",
            ".2026-12-07_18-52-04Z.osrs-tmp",
            "",
        ] {
            assert_eq!(parse_backup_folder(bad), None, "{bad}");
        }
        let p = Path::new("/bk/2026-12-07_18-52-04Z_3/entryswapsalt.dat");
        assert_eq!(parse_backup_path(p).map(|b| (b.0, b.2)), Some((FileKind::EntrySwapsAlt, 3)));
        assert_eq!(parse_backup_path(Path::new("/bk/2026-12-07_18-52-04Z/notes.dat")), None);
        assert_eq!(parse_backup_path(Path::new("/bk/entryswaps_20261207_185204Z.dat")), None, "the old flat layout");
    }

    /// The set's files are written in a hidden temporary folder, renamed to the set's
    /// name in one step: none is left beside it, and the account's folder is made.
    #[test]
    fn a_set_is_written_in_a_temporary_folder_then_renamed() {
        let mem = MemFs::new();
        game(&mem, "x");
        let fs = crate::fs::counting::Counting::new(mem);
        snap(&fs, now());
        assert_eq!(fs.of("rename_dir"), 1, "{:?}", fs.calls());
        assert_eq!(fs.of("list_entries_deep"), 1, "{:?}", fs.calls());
        assert_eq!(fs.of("write"), 3, "{:?}", fs.calls());
        assert_eq!(fs.inner.list_dir("/bk".as_ref()).unwrap(), ["2026-12-02_19-54-32Z"]);
        assert_eq!(fs.inner.get(&format!("/bk/2026-12-02_19-54-32Z/{SET_COMPLETE}")).unwrap(), b"", "marked complete");
        assert_eq!(list_backups_in(&fs, "/bk".as_ref())[0].files.len(), 3, "the mark is no file of the set");
    }

    /// A set that fails partway leaves nothing: not its folder, not its temporary one.
    #[test]
    fn a_set_that_fails_partway_leaves_nothing() {
        let fs = MemFs::new();
        game(&fs, "x");
        fs.put("/bk/2026-12-01_10-00-00Z/entryswaps.dat", b"old");
        fs.fail_writes_under(&format!("/bk/.2026-12-02_19-54-32Z.osrs-tmp/{}", FileKind::ALL[1].file_name()));
        assert!(take_snapshot(&fs, "/game".as_ref(), "/bk".as_ref(), now(), &Origin::Save).is_err());
        assert_eq!(under_bk(&fs), ["/bk/2026-12-01_10-00-00Z/", "/bk/2026-12-01_10-00-00Z/entryswaps.dat"]);
    }

    /// A `MemFs` whose write of `landed` puts the file in place and then fails, as a root
    /// write that times out after its `mv` does; and whose renames fail when `no_rename`.
    #[derive(Default)]
    struct LandsThenFails {
        fs: MemFs,
        landed: PathBuf,
        no_rename: bool,
        /// The rename is done, then fails.
        rename_lands: bool,
        /// Another writer makes this folder right after each listing.
        raced: Option<&'static str>,
    }

    impl Fs for LandsThenFails {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            self.fs.read(p)
        }
        fn write(&self, p: &Path, d: &[u8]) -> io::Result<()> {
            self.fs.write(p, d)?;
            if p == self.landed {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "su: timed out"));
            }
            Ok(())
        }
        fn info(&self, p: &Path) -> io::Result<Option<crate::FileInfo>> {
            self.fs.info(p)
        }
        fn is_dir(&self, p: &Path) -> io::Result<bool> {
            self.fs.is_dir(p)
        }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> {
            self.fs.create_dir_all(p)
        }
        fn create_dir(&self, p: &Path) -> io::Result<()> {
            self.fs.create_dir(p)
        }
        fn list_entries_deep(&self, dir: &Path) -> io::Result<Vec<(Entry, Vec<Entry>)>> {
            let r = self.fs.list_entries_deep(dir);
            if let Some(d) = self.raced {
                self.fs.mkdir(d);
            }
            r
        }
        fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> {
            self.fs.fix_app_perms(p)
        }
        fn game_running(&self) -> io::Result<bool> {
            self.fs.game_running()
        }
        fn stop_game(&self) -> io::Result<()> {
            self.fs.stop_game()
        }
        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> {
            self.fs.list_dir(p)
        }
        fn list_entries(&self, p: &Path) -> io::Result<Vec<Entry>> {
            self.fs.list_entries(p)
        }
        fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
            self.fs.remove_dir_all(p)
        }
        fn remove_file(&self, p: &Path) -> io::Result<()> {
            self.fs.remove_file(p)
        }
        fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> {
            if self.no_rename {
                return Err(io::Error::other("su: mv failed"));
            }
            self.fs.rename_dir(from, to, origin)?;
            if self.rename_lands {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "su: timed out"));
            }
            Ok(())
        }
        fn remove_empty_dirs(&self, paths: &[PathBuf]) -> Vec<io::Result<()>> {
            self.fs.remove_empty_dirs(paths)
        }
    }

    /// SC-7: a write that fails after its file landed leaves no part of the set either,
    /// and nor does a rename that fails.
    #[test]
    fn a_set_whose_write_lands_then_fails_leaves_nothing() {
        for no_rename in [false, true] {
            let mem = MemFs::new();
            game(&mem, "x");
            mem.put("/bk/2026-12-01_10-00-00Z/entryswaps.dat", b"old");
            let landed = PathBuf::from(format!("/bk/.2026-12-02_19-54-32Z.osrs-tmp/{}", FileKind::ALL[1].file_name()));
            let fs = LandsThenFails { fs: mem, landed: if no_rename { PathBuf::new() } else { landed }, no_rename, ..LandsThenFails::default() };
            assert!(take_snapshot(&fs, "/game".as_ref(), "/bk".as_ref(), now(), &Origin::Save).is_err());
            assert_eq!(under_bk(&fs.fs), ["/bk/2026-12-01_10-00-00Z/", "/bk/2026-12-01_10-00-00Z/entryswaps.dat"], "no_rename {no_rename}");
        }
    }

    /// A temporary folder a crash left is in no listing. Once it is old enough, the next
    /// backup finishes one marked complete ([`SET_COMPLETE`], written last, just before
    /// the rename, in the same step): it may hold the only backup of a game file written
    /// over after it, so its half-written files go and it is renamed to its set's name
    /// (`_2` when that is taken). One without the mark is an interrupted set, some of its
    /// files or none: removed whole, never a set. A fresh one, or one of unknown age, is
    /// kept. Its name is never taken by a new set either.
    #[test]
    fn a_leftover_temporary_folder_is_finished_only_when_marked_complete() {
        use crate::accounts::tests::{a, layout};
        let fs = MemFs::new();
        let l = layout();
        let dir = norm(&l.backup_dir_for(&a()));
        let (done, some, half, fresh, unknown) = (
            ".2026-12-01_10-00-00Z.osrs-tmp",
            ".2026-12-01_11-00-00Z.osrs-tmp",
            ".2026-12-01_12-00-00Z.osrs-tmp",
            ".2026-12-02_19-50-00Z.osrs-tmp",
            ".2026-12-02_19-51-00Z.osrs-tmp",
        );
        for t in [done, some, fresh, unknown] {
            fs.put(&format!("{dir}/{t}/entryswaps.dat"), b"landed");
        }
        for t in [done, some, half, fresh, unknown] {
            fs.put(&format!("{dir}/{t}/preferences2.dat.osrs-tmp.123"), b"half");
        }
        fs.put(&format!("{dir}/{done}/{SET_COMPLETE}"), b"");
        fs.put(&format!("{dir}/2026-12-01_10-00-00Z/entryswaps.dat"), b"a set of that second");
        for t in [done, some, half] {
            fs.set_modified(&format!("{dir}/{t}"), SystemTime::from(now()) - STALE_TMP_AGE);
        }
        fs.set_modified(&format!("{dir}/{fresh}"), SystemTime::from(now()) - Duration::from_secs(60));
        let listed = |fs: &MemFs| list_backups(fs, &l, &a()).iter().map(|s| s.dir.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(listed(&fs), ["2026-12-01_10-00-00Z"]);
        // The temporary name of this second is taken too: the new set is `_2`.
        fs.mkdir(&format!("{dir}/.2026-12-02_19-54-32Z.osrs-tmp"));
        game(&fs, "x");
        let made = take_snapshot(&fs, "/game".as_ref(), &l.backup_dir_for(&a()), now(), &Origin::Save).unwrap();
        assert!(norm(&made[0].path).contains("/2026-12-02_19-54-32Z_2/"), "{made:?}");
        assert_eq!(listed(&fs), ["2026-12-02_19-54-32Z_2", "2026-12-01_10-00-00Z_2", "2026-12-01_10-00-00Z"]);
        assert_eq!(fs.get(&format!("{dir}/2026-12-01_10-00-00Z_2/entryswaps.dat")).unwrap(), b"landed", "finished, not deleted");
        let mut kept = fs.list_dir(&l.backup_dir_for(&a()).join("2026-12-01_10-00-00Z_2")).unwrap();
        kept.sort();
        assert_eq!(kept, [SET_COMPLETE, "entryswaps.dat"], "its half-written file gone");
        let mut left = fs.list_dir(&l.backup_dir_for(&a())).unwrap();
        left.sort();
        assert_eq!(
            left,
            [".2026-12-02_19-50-00Z.osrs-tmp", ".2026-12-02_19-51-00Z.osrs-tmp", ".2026-12-02_19-54-32Z.osrs-tmp", "2026-12-01_10-00-00Z", "2026-12-01_10-00-00Z_2", "2026-12-02_19-54-32Z_2"],
            "the unmarked ones removed whole (one with a file that landed too), the fresh and the unknown kept"
        );
    }

    /// A temporary folder another writer claims between the listing and this set's claim
    /// is never shared: this set takes the next name.
    #[test]
    fn a_set_never_shares_a_claimed_temporary_folder() {
        let mem = MemFs::new();
        game(&mem, "x");
        let fs = LandsThenFails { fs: mem, raced: Some("/bk/.2026-12-02_19-54-32Z.osrs-tmp"), ..LandsThenFails::default() };
        let made = snap(&fs, now());
        assert!(made[0].starts_with("/bk/2026-12-02_19-54-32Z_2/"), "{made:?}");
        assert!(fs.fs.list_dir("/bk/.2026-12-02_19-54-32Z.osrs-tmp".as_ref()).unwrap().is_empty(), "the other writer's folder untouched");
    }

    /// A rename that lands and then fails (a root `mv` that times out after it is done)
    /// refuses the write; the set is there whole under its name, nothing of it removed,
    /// and no temporary folder is left.
    #[test]
    fn a_rename_that_lands_then_fails_leaves_the_whole_set() {
        let mem = MemFs::new();
        game(&mem, "x");
        let fs = LandsThenFails { fs: mem, rename_lands: true, ..LandsThenFails::default() };
        assert!(take_snapshot(&fs, "/game".as_ref(), "/bk".as_ref(), now(), &Origin::Save).is_err());
        let names: Vec<String> = FileKind::ALL.iter().map(|k| format!("/bk/2026-12-02_19-54-32Z/{}", k.file_name())).collect();
        let mut want = vec!["/bk/2026-12-02_19-54-32Z/".to_string(), format!("/bk/2026-12-02_19-54-32Z/{SET_COMPLETE}"), "/bk/2026-12-02_19-54-32Z/.origin-save".to_string()];
        want.extend(names);
        want.sort();
        assert_eq!(under_bk(&fs.fs), want);
    }

    /// The backups of one kind, newest first, are those of the sets that hold it: a set
    /// without it (an edited copy's, an older single-file set) is not in the list.
    #[test]
    fn newest_first_skips_sets_without_the_kind() {
        let fs = MemFs::new();
        fs.put("/bk/2026-12-03_10-00-00Z/entryswaps.dat", b"s");
        fs.put("/bk/2026-12-02_10-00-00Z/preferences2.dat", b"p");
        fs.put("/bk/2026-12-01_10-00-00Z/preferences2.dat", b"p0");
        fs.mkdir("/bk/2026-12-04_10-00-00Z");
        let got: Vec<String> = newest_first(&fs, "/bk".as_ref(), FileKind::Preferences2).iter().map(|p| norm(p)).collect();
        assert_eq!(got, ["/bk/2026-12-02_10-00-00Z/preferences2.dat", "/bk/2026-12-01_10-00-00Z/preferences2.dat"]);
    }

    /// A temporary file left by an interrupted write (`<name>.osrs-tmp`) is in no listing:
    /// not an account's file, not an account with copies; nor is one in a set's folder.
    #[test]
    fn temporary_files_are_never_listed() {
        use crate::accounts::tests::{a, layout};
        let fs = MemFs::new();
        let l = layout();
        let tmp = |p: PathBuf| norm(&crate::fs::tmp_path(&p));
        let bk = l.backup_dir_for(&a());
        fs.put(&tmp(bk.join("2026-12-02_19-54-32Z").join("entryswaps.dat")), b"half");
        assert!(list_backups(&fs, &l, &a()).is_empty());
        assert!(backups_newest_first(&fs, &l, &a(), FileKind::EntrySwaps).is_empty());
        fs.put(&tmp(a().base(&l).unwrap().join("entryswaps.dat")), b"half");
        assert!(crate::accounts::discover(&fs, &l).accounts.is_empty());
        fs.put(&tmp(l.current_path(&a(), FileKind::EntrySwaps)), b"half");
        assert!(crate::accounts::accounts_with_copies(&fs, &l).is_empty());
    }

    /// The old flat backups (`<stem>_YYYYmmdd_HHMMSSZ[_N].dat`) are not backups any more:
    /// not listed, not the newest, never a copy to skip a backup for, left as they are.
    #[test]
    fn old_flat_backups_are_left_alone() {
        use crate::accounts::tests::{a, layout};
        let fs = MemFs::new();
        let l = layout();
        let dir = norm(&l.backup_dir_for(&a()));
        game(&fs, "x");
        for k in FileKind::ALL {
            let stem = k.file_name().strip_suffix(".dat").unwrap();
            let i = FileKind::ALL.iter().position(|x| *x == k).unwrap();
            fs.put(&format!("{dir}/{stem}_20261201_120000Z.dat"), format!("x{i}").as_bytes());
        }
        assert!(list_backups(&fs, &l, &a()).is_empty());
        assert_eq!(last_backup_at(&fs, &l, &a()), None);
        assert!(newest_first(&fs, &l.backup_dir_for(&a()), FileKind::EntrySwaps).is_empty());
        let made = take_snapshot(&fs, "/game".as_ref(), &l.backup_dir_for(&a()), now(), &Origin::Save).unwrap();
        assert!(made.iter().all(|b| b.made), "the same bytes in old files are no backup");
        let i = FileKind::ALL.iter().position(|k| *k == FileKind::EntrySwaps).unwrap();
        assert_eq!(fs.get(&format!("{dir}/entryswaps_20261201_120000Z.dat")).unwrap(), format!("x{i}").as_bytes(), "kept");
        assert_eq!(list_backups(&fs, &l, &a()).len(), 1);
    }

    /// C9: a set holding the same files as the newest set is not made again; that set is
    /// named instead. Only the newest counts.
    #[test]
    fn a_snapshot_of_the_newest_set_makes_none() {
        let fs = MemFs::new();
        let at = |h: u32| NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(h, 0, 0).unwrap().and_utc();
        game(&fs, "one");
        let first = take_snapshot(&fs, "/game".as_ref(), "/bk".as_ref(), at(10), &Origin::Save).unwrap();
        assert!(first.iter().all(|b| b.made));
        let again = take_snapshot(&fs, "/game".as_ref(), "/bk".as_ref(), at(11), &Origin::Save).unwrap();
        assert_eq!(again, first.iter().map(|b| Backed { made: false, ..b.clone() }).collect::<Vec<_>>());
        game(&fs, "two");
        assert!(snap(&fs, at(12))[0].contains("/2026-12-02_12-00-00Z/"));
        game(&fs, "one");
        assert!(snap(&fs, at(13))[0].contains("/2026-12-02_13-00-00Z/"), "the newest differs");
        // A set of fewer files is no copy either.
        fs.remove(&format!("/game/{}", FileKind::ALL[2].file_name()));
        assert_eq!(snap(&fs, at(14)).len(), 2);
    }

    /// `back_up`: each file whose newest backup holds its bytes is named, not backed up
    /// again; the rest go into one new set, in the order given.
    #[test]
    fn back_up_skips_copies_of_the_newest_and_makes_one_set_of_the_rest() {
        let fs = MemFs::new();
        let at = |h: u32| NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(h, 0, 0).unwrap().and_utc();
        let (p, s, alt) = (FileKind::Preferences2, FileKind::EntrySwaps, FileKind::EntrySwapsAlt);
        let dir = Path::new("/bk");
        let first = back_up(&fs, dir, &[(s, b"s1"), (p, b"p1")], at(10), &Origin::Save).unwrap();
        assert_eq!(first.iter().map(|b| (norm(&b.path), b.made)).collect::<Vec<_>>(), [("/bk/2026-12-02_10-00-00Z/entryswaps.dat".into(), true), ("/bk/2026-12-02_10-00-00Z/preferences2.dat".into(), true)]);
        let second = back_up(&fs, dir, &[(p, b"p1"), (s, b"s2"), (alt, b"a1")], at(11), &Origin::Save).unwrap();
        assert_eq!(
            second.iter().map(|b| (norm(&b.path), b.made)).collect::<Vec<_>>(),
            [
                ("/bk/2026-12-02_10-00-00Z/preferences2.dat".into(), false),
                ("/bk/2026-12-02_11-00-00Z/entryswaps.dat".into(), true),
                ("/bk/2026-12-02_11-00-00Z/entryswapsalt.dat".into(), true),
            ]
        );
        assert!(fs.info("/bk/2026-12-02_11-00-00Z/preferences2.dat".as_ref()).unwrap().is_none(), "only what changed");
        // Nothing new: no set.
        assert!(back_up(&fs, dir, &[(s, b"s2")], at(12), &Origin::Save).unwrap().iter().all(|b| !b.made));
        assert_eq!(list_backups_in(&fs, dir).len(), 2);
        fs.fail_reads_under("/bk");
        assert!(back_up(&fs, dir, &[(s, b"s3")], at(13), &Origin::Save).is_err(), "a folder that can't be read");
    }

    fn list_backups_in(fs: &dyn Fs, dir: &Path) -> Vec<BackupSet> {
        grouped(dir, fs.list_entries_deep(dir).unwrap_or_default())
    }

    #[test]
    fn list_backups_groups_by_folder_newest_first() {
        in_cet(list_backups_groups_by_folder);
    }

    /// [`list_backups_groups_by_folder_newest_first`], in [`Cet2026`] (+01:00).
    fn list_backups_groups_by_folder() {
        let fs = MemFs::new();
        let l = crate::accounts::tests::layout();
        let a = crate::accounts::tests::a();
        let dir = norm(&l.backup_dir_for(&a));
        let put = |n: &str, d: &[u8]| fs.put(&format!("{dir}/{n}"), d);
        put("2026-12-06_09-00-00Z/entryswaps.dat", b"1");
        put("2026-12-07_17-52-04Z/preferences2.dat", b"22");
        put("2026-12-07_17-52-04Z/entryswaps.dat", b"333");
        put("2026-12-07_17-52-04Z/notes.txt", b"x");
        put("2026-12-07_17-52-04Z_2/entryswaps.dat", b"4444");
        // Not offered: a folder of other names, an empty folder, a file named like a set,
        // a folder named like a game file in a set, the old flat files, other names,
        // another account's.
        put("2026-12-08_00-00-00Z/notes.txt", b"x");
        fs.mkdir(&format!("{dir}/2026-12-09_00-00-00Z"));
        put("2026-12-10_00-00-00Z", b"x");
        fs.mkdir(&format!("{dir}/2026-12-06_09-00-00Z/entryswapsalt.dat"));
        put("entryswaps_20261208_000000Z.dat", b"x");
        put("misc/entryswaps.dat", b"x");
        fs.put(&format!("{}/2026-12-11_00-00-00Z/entryswaps.dat", norm(&l.backup_dir_for(&crate::accounts::tests::c()))), b"x");
        let sets = list_backups(&fs, &l, &a);
        type Shown = (String, u32, String, Vec<(FileKind, String, u64)>);
        let shown: Vec<Shown> = sets
            .iter()
            .map(|s| {
                let files = s.files.iter().map(|(k, p, n)| (*k, p.file_name().unwrap().to_string_lossy().into_owned(), *n)).collect();
                (shown_time(s.at), s.round, s.dir.file_name().unwrap().to_string_lossy().into_owned(), files)
            })
            .collect();
        assert_eq!(
            shown,
            vec![
                ("2026-12-07 18:52:04".into(), 2, "2026-12-07_17-52-04Z_2".into(), vec![(FileKind::EntrySwaps, "entryswaps.dat".into(), 4)]),
                (
                    "2026-12-07 18:52:04".into(),
                    1,
                    "2026-12-07_17-52-04Z".into(),
                    vec![(FileKind::EntrySwaps, "entryswaps.dat".into(), 3), (FileKind::Preferences2, "preferences2.dat".into(), 2)]
                ),
                ("2026-12-06 10:00:00".into(), 1, "2026-12-06_09-00-00Z".into(), vec![(FileKind::EntrySwaps, "entryswaps.dat".into(), 1)]),
            ]
        );
        assert_eq!(sets[1].files[0].1, l.backup_dir_for(&a).join("2026-12-07_17-52-04Z").join("entryswaps.dat"));
        assert!(list_backups(&fs, &l, &crate::accounts::tests::b()).is_empty(), "no folder");
        let newest: Vec<String> = backups_newest_first(&fs, &l, &a, FileKind::EntrySwaps).iter().map(|p| norm(p)[dir.len() + 1..].to_string()).collect();
        assert_eq!(newest, ["2026-12-07_17-52-04Z_2/entryswaps.dat", "2026-12-07_17-52-04Z/entryswaps.dat", "2026-12-06_09-00-00Z/entryswaps.dat"]);
        assert!(backups_newest_first(&fs, &l, &a, FileKind::EntrySwapsAlt).is_empty(), "only a folder so named");
        // Only the sets holding that kind, newest first.
        let named: Vec<String> = newest_first(&fs, &l.backup_dir_for(&a), FileKind::Preferences2).iter().map(|p| norm(p)[dir.len() + 1..].to_string()).collect();
        assert_eq!(named, ["2026-12-07_17-52-04Z/preferences2.dat"]);
    }

    // ---- UTC names (P10: the repeated hour when clocks go back) ----

    use super::test_zone::{in_cet, Cet2026};
    use crate::retention::{self, Keep};

    fn utc(m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(h, min, 0).unwrap().and_utc()
    }

    /// Each path as `<folder>/<name>`.
    fn names(paths: &[PathBuf]) -> Vec<String> {
        paths.iter().map(|p| norm(p).rsplit('/').take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/")).collect()
    }

    /// Times are shown in the device's local time, as "2026-12-07 18:52:04".
    #[test]
    fn times_are_shown_in_local_time() {
        let t = utc(12, 7, 17, 52) + chrono::Duration::seconds(4);
        assert_eq!(shown_time_in(t, &Cet2026), "2026-12-07 18:52:04");
        assert_eq!(shown_time_in(utc(10, 25, 0, 30), &Cet2026), "2026-10-25 02:30:00");
        assert_eq!(shown_time_in(utc(10, 25, 1, 30), &Cet2026), "2026-10-25 02:30:00");
        assert_eq!(shown_time_in(t, &chrono::FixedOffset::east_opt(-5 * 3600).unwrap()), "2026-12-07 12:52:04");
        assert_eq!(in_cet(|| shown_time(t)), "2026-12-07 18:52:04");
        assert_eq!(shown_time(t), t.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S").to_string(), "the device's zone");
    }

    /// Two backups 40 minutes apart across the repeated hour (02:50 summer time, then
    /// 02:30 winter time): the later one is the newest everywhere.
    #[test]
    fn backups_across_the_repeated_hour_keep_their_order() {
        in_cet(|| {
            let fs = MemFs::new();
            let l = crate::accounts::tests::layout();
            let a = crate::accounts::tests::a();
            let dir = l.backup_dir_for(&a);
            let back = |data: &[u8], t: DateTime<Utc>| back_up(&fs, &dir, &[(FileKind::EntrySwaps, data)], t, &Origin::Save).unwrap().remove(0);
            // Four older ones, a day apart.
            for d in 20..24 {
                back(format!("old {d}").as_bytes(), utc(10, d, 12, 0));
            }
            let first = back(b"first", utc(10, 25, 0, 50));
            let second = back(b"second", utc(10, 25, 1, 30));
            assert_eq!(names(&[first.path.clone(), second.path.clone()]), ["2026-10-25_00-50-00Z/entryswaps.dat", "2026-10-25_01-30-00Z/entryswaps.dat"]);
            let newest = backups_newest_first(&fs, &l, &a, FileKind::EntrySwaps);
            assert_eq!(newest[..2], [second.path.clone(), first.path.clone()]);
            let sets = list_backups(&fs, &l, &a);
            assert_eq!(sets[0].at, utc(10, 25, 1, 30));
            assert_eq!(sets[1].at, utc(10, 25, 0, 50));
            // Both show as 02:30 / 02:50 local, the later one first.
            assert_eq!(shown_time(sets[0].at), "2026-10-25 02:30:00");
            assert_eq!(shown_time(sets[1].at), "2026-10-25 02:50:00");
            // Dedupe: the file still holds the second's bytes, so no new backup.
            let again = back(b"second", utc(10, 25, 1, 40));
            assert_eq!(again, Backed { path: second.path.clone(), made: false });
            // Retention: of six, the last 5 keep the second; the oldest goes.
            let all = retention::list(&fs, &l, std::slice::from_ref(&a));
            let doomed: Vec<PathBuf> = retention::plan(&all, Keep::Last(5), &Default::default()).into_iter().map(|b| b.path).collect();
            assert_eq!(names(&doomed), ["2026-10-20_12-00-00Z/entryswaps.dat"]);
            // Four newer ones: of the pair, the earlier goes and the later stays.
            for d in 26..30 {
                back(format!("new {d}").as_bytes(), utc(10, d, 12, 0));
            }
            let all = retention::list(&fs, &l, std::slice::from_ref(&a));
            let doomed: Vec<PathBuf> = retention::plan(&all, Keep::Last(5), &Default::default()).into_iter().map(|b| b.path).collect();
            assert_eq!(
                names(&doomed),
                ["2026-10-25_00-50-00Z/entryswaps.dat", "2026-10-23_12-00-00Z/entryswaps.dat", "2026-10-22_12-00-00Z/entryswaps.dat", "2026-10-21_12-00-00Z/entryswaps.dat", "2026-10-20_12-00-00Z/entryswaps.dat"]
            );
        });
    }

    /// The newest backup's instant, from folder names alone: what the first listed set
    /// says. None without backups.
    #[test]
    fn last_backup_at_matches_list_backups_first() {
        let fs = MemFs::new();
        let l = crate::accounts::tests::layout();
        let a = crate::accounts::tests::a();
        let dir = norm(&l.backup_dir_for(&a));
        assert_eq!(last_backup_at(&fs, &l, &a), None, "no folder");
        for n in ["2026-10-25_01-30-00Z/entryswaps.dat", "2026-10-25_00-50-00Z/preferences2.dat", "2026-10-25_00-50-00Z_2/entryswaps.dat", "notes.txt", "entryswaps_20261026_090000Z.dat"] {
            fs.put(&format!("{dir}/{n}"), b"x");
        }
        assert_eq!(list_backups(&fs, &l, &a).len(), 3);
        assert_eq!(last_backup_at(&fs, &l, &a), Some(list_backups(&fs, &l, &a)[0].at));
        assert_eq!(last_backup_at(&fs, &l, &a), Some(utc(10, 25, 1, 30)));
        // P3-3: names only (one `list_dir`), never a look inside every set.
        let counted = crate::fs::counting::Counting::new(fs);
        assert_eq!(last_backup_at(&counted, &l, &a), Some(utc(10, 25, 1, 30)));
        assert_eq!(counted.calls(), std::collections::BTreeMap::from([("list_dir", 1)]));
        assert!(crate::accounts::accounts_with_backups(&counted, &l).contains(&a));
        assert_eq!(counted.of("list_entries") + counted.of("list_entries_deep"), 0, "{:?}", counted.calls());
    }

    /// The strict listing: a missing folder has none; one that can't be listed is an
    /// error that says so, never "no backups".
    #[test]
    fn list_backups_strict_says_when_it_could_not_read() {
        let fs = MemFs::new();
        let l = crate::accounts::tests::layout();
        let a = crate::accounts::tests::a();
        assert_eq!(list_backups_strict(&fs, &l, &a), Ok(Vec::new()));
        let dir = norm(&l.backup_dir_for(&a));
        fs.put(&format!("{dir}/2026-12-06_10-00-00Z/entryswaps.dat"), b"1");
        assert_eq!(list_backups_strict(&fs, &l, &a), Ok(list_backups(&fs, &l, &a)));
        fs.fail_reads_under(&dir);
        let e = list_backups_strict(&fs, &l, &a).unwrap_err();
        assert_eq!(e, format!("Could not read the backups in {}: MemFs: listing blocked", l.backup_dir_for(&a).display()));
        assert!(list_backups(&fs, &l, &a).is_empty(), "the lenient one lists none");
    }

    /// Listing an account's backups is one call, however many there are (on the phone
    /// each `Fs` call is a root command): not one per folder.
    #[test]
    fn list_backups_makes_one_root_call() {
        use crate::accounts::tests::{a, layout};
        let mem = MemFs::new();
        let l = layout();
        let dir = norm(&l.backup_dir_for(&a()));
        for d in 0..100 {
            for k in FileKind::ALL {
                mem.put(&format!("{dir}/2026-11-{:02}_{:02}-00-00Z/{}", d % 28 + 1, d / 28, k.file_name()), b"x");
            }
        }
        let fs = crate::fs::counting::Counting::new(mem);
        let sets = list_backups(&fs, &l, &a());
        assert_eq!(sets.iter().map(|s| s.files.len()).sum::<usize>(), 300);
        assert_eq!(fs.calls(), std::collections::BTreeMap::from([("list_entries_deep", 1)]));
        fs.reset();
        assert_eq!(backups_newest_first(&fs, &l, &a(), FileKind::EntrySwaps).len(), 100);
        assert_eq!(fs.total(), 1, "{:?}", fs.calls());
    }

    /// Each origin has a token of `[A-Za-z0-9_-]` that parses back to it; nothing else
    /// parses.
    #[test]
    fn origin_tokens_round_trip() {
        use crate::accounts::tests::a;
        use crate::layout::Place;
        let at = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap().and_hms_opt(12, 58, 0).unwrap().and_utc();
        let all = [Origin::Save, Origin::BackUpNow, Origin::CopyFrom(a()), Origin::Restore(at)];
        let tokens: Vec<String> = all.iter().map(Origin::token).collect();
        assert_eq!(tokens, ["save".to_string(), "back-up-now".into(), format!("copy-from-{}", a().key()), "restore-2026-12-17_12-58-00Z".into()]);
        for o in &all {
            assert_eq!(Origin::parse(&o.token()), Some(o.clone()), "{o:?}");
        }
        assert_eq!(Origin::parse("copy-from-u0-5555555555555555555"), Some(Origin::CopyFrom(AccountId::new(Place::U0, "5555555555555555555"))));
        assert_eq!(Origin::parse("copy-from-pc-12222222222222222222"), Some(Origin::CopyFrom(AccountId::new(Place::Pc, "12222222222222222222"))));
        for bad in ["x y", "", "Save", "save ", "back-up-now-", "copy-from-", "copy-from-u0", "copy-from-u0-x", "copy-from-u0-5555 5", "restore-", "restore-2026-12-17", "restore-2026-12-17_12-58-00Z_2", "restore-.2026-12-17_12-58-00Z"] {
            assert_eq!(Origin::parse(bad), None, "{bad:?}");
        }
    }

    /// A set records what made it in an empty marker file (`.origin-<token>`), made in the
    /// same step as its completion mark: the listing says it, with no extra read. A set
    /// without one (an older set) lists none; neither is a file of the set.
    fn origin_case(fs: &dyn Fs, root: &Path) {
        let (game, bk) = (root.join("game"), root.join("bk"));
        fs.create_dir_all(&game).unwrap();
        fs.write(&game.join(FileKind::EntrySwaps.file_name()), b"s").unwrap();
        let old = bk.join("2026-12-01_10-00-00Z");
        fs.create_dir_all(&old).unwrap();
        fs.write(&old.join(FileKind::EntrySwaps.file_name()), b"old").unwrap();
        take_snapshot(fs, &game, &bk, now(), &Origin::Save).unwrap();
        let sets = list_backups_in(fs, &bk);
        assert_eq!(sets.iter().map(|s| (s.origin.clone(), s.files.len())).collect::<Vec<_>>(), [(Some(Origin::Save), 1), (None, 1)]);
        let mut names = fs.list_dir(&sets[0].dir).unwrap();
        names.sort();
        assert_eq!(names, [SET_COMPLETE, ".origin-save", "entryswaps.dat"]);
    }

    #[test]
    fn a_set_lists_its_origin() {
        let mem = MemFs::new();
        mem.mkdir("/r");
        origin_case(&mem, Path::new("/r"));
        let dir = std::env::temp_dir().join(format!("osrs-sync-backup-origin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        origin_case(&crate::fs::LocalFs, &dir);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A stale set marked complete holds the origin marker its lost rename wrote: finishing
    /// it keeps that marker (no second one) and the set lists it.
    #[test]
    fn a_finished_stale_set_keeps_its_origin() {
        let fs = MemFs::new();
        let t = ".2026-12-01_10-00-00Z.osrs-tmp";
        fs.put(&format!("/bk/{t}/entryswaps.dat"), b"landed");
        fs.put(&format!("/bk/{t}/{SET_COMPLETE}"), b"");
        fs.put(&format!("/bk/{t}/.origin-save"), b"");
        fs.set_modified(&format!("/bk/{t}"), SystemTime::from(now()) - STALE_TMP_AGE);
        game(&fs, "x");
        take_snapshot(&fs, "/game".as_ref(), "/bk".as_ref(), now(), &Origin::BackUpNow).unwrap();
        let sets = list_backups_in(&fs, "/bk".as_ref());
        let got: Vec<(String, Option<Origin>)> = sets.iter().map(|s| (s.dir.file_name().unwrap().to_string_lossy().into_owned(), s.origin.clone())).collect();
        assert_eq!(got, [("2026-12-02_19-54-32Z".to_string(), Some(Origin::BackUpNow)), ("2026-12-01_10-00-00Z".to_string(), Some(Origin::Save))]);
        let marks = fs.list_dir("/bk/2026-12-01_10-00-00Z".as_ref()).unwrap().into_iter().filter(|n| n.starts_with(crate::fs::ORIGIN_PREFIX)).collect::<Vec<_>>();
        assert_eq!(marks, [".origin-save"], "exactly one marker");
    }
}
