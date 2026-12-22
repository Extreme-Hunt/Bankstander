//! Backup retention: keep every backup ("Forever", the default) or only the last N
//! backups of each account. A backup is a snapshot set: one folder, the files of one
//! instant and round (`backup::BackupSet`), of whatever kinds; a set is kept or deleted
//! whole, never split. Besides the last N, the newest set holding each file kind is always kept, so
//! one-file backups never push out the last backup of another file. The choice is the `keep_backups` line of the settings file in the sync folder
//! (`settings`), so the phone and the PC share it.
//!
//! Pruning deletes only the game files of a set's folder (`backup::parse_backup_path`)
//! directly in an account's `osrs_backups/<key>/` folder, then that folder once it is
//! empty: never another name, a temporary folder, the old flat files, or anything
//! elsewhere. A set holding a backup the running
//! operation made or named is never deleted, and when such a set is not among the newest
//! N (a clock set back) none of its account's backups are. Removed accounts (`removed`)
//! are left alone: their backups are neither counted nor deleted while they are removed.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::fs::{Entry, EntryKind, Fs};
use crate::layout::{AccountId, FileKind, Layout};
use crate::report::{log_safe, why, Refused, Report, ReportLine, Subject};
use crate::settings;

/// The fewest backups "The last N" keeps.
pub const MIN_KEEP: u32 = 5;
/// What "The last N" starts at.
pub const DEFAULT_LAST: u32 = 20;

/// The setting's key in the settings file.
pub const KEY: &str = "keep_backups";

/// How many backups (snapshot sets) of each account are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Keep {
    /// Every backup (the default).
    #[default]
    Forever,
    /// The newest N (at least [`MIN_KEEP`]).
    Last(u32),
}

impl Keep {
    /// The last `n`, or `None` below [`MIN_KEEP`].
    pub fn last(n: u32) -> Option<Keep> {
        (n >= MIN_KEEP).then_some(Keep::Last(n))
    }

    /// What the setting says: `forever`, or `last <N>` with N at least [`MIN_KEEP`]. Case,
    /// surrounding blanks and a byte order mark don't matter; anything else is `None`.
    pub fn parse(text: &str) -> Option<Keep> {
        let t = text.trim_start_matches('\u{feff}').trim().to_ascii_lowercase();
        if t == "forever" {
            return Some(Keep::Forever);
        }
        let n = t.strip_prefix("last")?.trim();
        if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Keep::last(n.parse().ok()?)
    }

    /// The setting's text: `forever` or `last <N>`.
    pub fn text(&self) -> String {
        match self {
            Keep::Forever => "forever".into(),
            Keep::Last(n) => format!("last {n}"),
        }
    }
}

/// Why [`try_read`] refuses a file that doesn't say a valid setting.
pub(crate) fn not_a_setting() -> String {
    format!("it doesn't say \"forever\" or \"last <number>\" ({MIN_KEEP} or more)")
}

/// The setting, strictly: none saved (or no sync folder) is Forever, but a settings file
/// that can't be read or a value that isn't a valid setting (an N below [`MIN_KEEP`]
/// included) is an error ([`not_a_setting`] for the latter). For a step that must not go
/// ahead on a guess, such as bringing back a removed account, whose confirm depends on it.
pub fn try_read(fs: &dyn Fs, l: &Layout) -> io::Result<Keep> {
    match settings::read(fs, l)?.get(KEY) {
        None => Ok(Keep::Forever),
        Some(v) => Keep::parse(v).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, not_a_setting())),
    }
}

/// The setting. None saved is Forever. So is a settings file that can't be read or a
/// value that isn't a valid setting (an N below [`MIN_KEEP`] included): that is logged,
/// and nothing is pruned until a valid setting is saved.
pub fn read(fs: &dyn Fs, l: &Layout) -> Keep {
    match try_read(fs, l) {
        Ok(keep) => keep,
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            log::warn!("{}", log_safe(&format!("{}: {KEY} isn't a valid setting; keeping every backup", settings::FILE)));
            Keep::Forever
        }
        Err(e) => {
            log::warn!("{}", log_safe(&format!("{} could not be read ({e}); keeping every backup", settings::FILE)));
            Keep::Forever
        }
    }
}

/// Saves `keep` in the settings file (atomically, as every write). Refused below
/// [`MIN_KEEP`], and without a sync folder.
pub(crate) fn write(fs: &dyn Fs, l: &Layout, keep: Keep) -> io::Result<()> {
    if let Keep::Last(n) = keep {
        if n < MIN_KEEP {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("at least {MIN_KEEP} backups are kept")));
        }
    }
    settings::update(fs, l, |d| d.set(KEY, &[keep.text()])).map(|_| ())
}

/// One backup file: whose, of which file, when (and its `_N` round), where, and the
/// names of its set's origin markers (which go with the set).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub account: AccountId,
    pub kind: FileKind,
    pub at: DateTime<Utc>,
    pub round: u32,
    pub path: PathBuf,
    pub markers: Vec<String>,
}

/// The backups of `accounts`: every file of a set in their `osrs_backups/<key>/` (see
/// `backup::list_backups`).
pub(crate) fn list(fs: &dyn Fs, l: &Layout, accounts: &[AccountId]) -> Vec<Backup> {
    let mut out = Vec::new();
    for a in accounts {
        for set in crate::backup::list_backups(fs, l, a) {
            for (kind, path, _) in set.files {
                out.push(Backup { account: a.clone(), kind, at: set.at, round: set.round, path, markers: set.markers.clone() });
            }
        }
    }
    out
}

fn kind_order(k: FileKind) -> usize {
    FileKind::ALL.iter().position(|x| *x == k).unwrap_or(usize::MAX)
}

/// One account's backups in sets: by instant and round, oldest first, each set's files
/// in `FileKind::ALL` order (then path), without repeats.
type Sets<'a> = BTreeMap<(DateTime<Utc>, u32), Vec<&'a Backup>>;

/// `backups` by account key, each account's in sets (see [`Sets`]).
fn sets_by_account(backups: &[Backup]) -> BTreeMap<String, Sets<'_>> {
    let mut out: BTreeMap<String, Sets> = BTreeMap::new();
    for b in backups {
        out.entry(b.account.key()).or_default().entry((b.at, b.round)).or_default().push(b);
    }
    for sets in out.values_mut() {
        for files in sets.values_mut() {
            files.sort_by(|x, y| (kind_order(x.kind), &x.path).cmp(&(kind_order(y.kind), &y.path)));
            files.dedup_by(|x, y| x.path == y.path);
        }
    }
    out
}

/// What keeping `keep` deletes of `backups` (pure: nothing is read or written). For each
/// account, the newest N sets stay (by time, then round) and each older set goes whole,
/// unless a file of it is in `protected` (the backups the running operation made or
/// named), or it is the newest set holding a file kind (preferences2, entryswaps, …): that
/// set stays whole. So a run of one-file backups (a copy edit's) never removes the last
/// backup of another file (I-1). Forever deletes none. The result is by account key, then
/// set, newest first, each set's files in `FileKind::ALL` order.
pub(crate) fn plan(backups: &[Backup], keep: Keep, protected: &BTreeSet<PathBuf>) -> Vec<Backup> {
    let Keep::Last(n) = keep else { return Vec::new() };
    // Never below the minimum, whatever the caller built.
    let n = n.max(MIN_KEEP) as usize;
    let mut doomed = Vec::new();
    for sets in sets_by_account(backups).into_values() {
        // The kinds a newer set holds (newest first, so the first set to hold a kind is
        // its newest backup).
        let mut held: BTreeSet<usize> = BTreeSet::new();
        for (i, files) in sets.into_values().rev().enumerate() {
            let last_of_a_kind = files.iter().any(|b| !held.contains(&kind_order(b.kind)));
            held.extend(files.iter().map(|b| kind_order(b.kind)));
            if i >= n && !last_of_a_kind && !files.iter().any(|b| protected.contains(&b.path)) {
                doomed.extend(files.into_iter().cloned());
            }
        }
    }
    doomed
}

/// Whether `b` may be deleted: a file in a set's folder directly in its account's
/// `osrs_backups/<key>/`, in a known sync folder, whose path parses as exactly this
/// backup.
fn deletable(l: &Layout, b: &Backup) -> bool {
    if !l.has_sync_dir() {
        return false;
    }
    let dir = l.backup_dir_for(&b.account);
    b.path.parent().and_then(Path::parent) == Some(dir.as_path())
        && dir.parent() == Some(l.backups_root().as_path())
        && crate::backup::parse_backup_path(&b.path) == Some((b.kind, b.at, b.round))
}

/// Deletes `doomed` (each checked again: see `deletable`; `Fs::remove_file` itself
/// refuses anything but a plain file, so a folder or a link is never deleted) and the
/// completion marks and origin markers of their sets, then the
/// folder of each set of which every doomed file went (`Fs::remove_empty_dirs`: only an
/// empty one), and says so in `rep`: a line per account with how many backups (sets)
/// were deleted, counting only sets of which every doomed file went (one deleted in part
/// is still there), and a failed line per file or folder that could not be (counted in
/// `prune_failures` too, so that it never makes the operation before the prune fail).
pub(crate) fn delete(fs: &dyn Fs, l: &Layout, doomed: &[Backup], rep: &mut Report) {
    // Per account and set: how many of its files are doomed, and how many went.
    let mut sets: BTreeMap<(AccountId, DateTime<Utc>, u32), (usize, usize)> = BTreeMap::new();
    let mut go: Vec<&Backup> = Vec::new();
    for b in doomed {
        sets.entry((b.account.clone(), b.at, b.round)).or_default().0 += 1;
        if deletable(l, b) {
            go.push(b);
        } else {
            rep.fail_prune(format!("Could not delete the old backup {}: it is not a backup file", b.path.display()));
        }
    }
    // All in one batch: on the phone a few bounded root commands, however many (P3-2).
    // With them each set's completion mark (`fs::SET_COMPLETE`) and origin markers
    // (`fs::ORIGIN_PREFIX`, whether their token parses or not; an older set may have
    // neither), so its folder can go: what becomes of a mark is not said.
    let mut paths: Vec<PathBuf> = go.iter().map(|b| b.path.clone()).collect();
    let mut marks: Vec<PathBuf> =
        go.iter().filter_map(|b| b.path.parent().map(|d| std::iter::once(crate::fs::SET_COMPLETE).chain(b.markers.iter().map(String::as_str)).map(|m| d.join(m)).collect::<Vec<_>>())).flatten().collect();
    marks.sort();
    marks.dedup();
    paths.extend(marks);
    for (b, r) in go.into_iter().zip(fs.remove_files(&paths)) {
        match r {
            Ok(()) => sets.entry((b.account.clone(), b.at, b.round)).or_default().1 += 1,
            Err(e) => rep.fail_prune(format!("Could not delete the old backup {}: {}", b.path.display(), why(&e))),
        }
    }
    // The folders of the sets whose files all went, in one batch too.
    let whole = |b: &&Backup| sets.get(&(b.account.clone(), b.at, b.round)).is_some_and(|(d, w)| *w > 0 && w == d);
    let mut folders: Vec<PathBuf> = doomed.iter().filter(whole).filter(|b| deletable(l, b)).filter_map(|b| b.path.parent().map(Path::to_path_buf)).collect();
    folders.sort();
    folders.dedup();
    for (dir, r) in folders.iter().zip(fs.remove_empty_dirs(&folders)) {
        if let Err(e) = r {
            rep.fail_prune(format!("Could not delete the old backup folder {}: {}", dir.display(), why(&e)));
        }
    }
    // Per account: the sets that went whole (oldest first), and their files.
    let mut gone: Vec<(AccountId, Vec<DateTime<Utc>>, usize)> = Vec::new();
    for ((account, at, _), (doomed, went)) in sets {
        if went == 0 || went < doomed {
            continue;
        }
        match gone.iter_mut().find(|g| g.0 == account) {
            Some(g) => {
                g.1.push(at);
                g.2 += went;
            }
            None => gone.push((account, vec![at], went)),
        }
    }
    for (account, ats, files) in gone {
        let (Some(&oldest), Some(&newest)) = (ats.first(), ats.last()) else { continue };
        // One log line per account, not one per file.
        let dir = l.backup_dir_for(&account);
        let (n, first, last) = (ats.len(), crate::backup::shown_time(oldest), crate::backup::shown_time(newest));
        log::info!("{}", log_safe(&format!("deleted {n} old backups ({files} files) in {}, {first} … {last}", dir.display())));
        let subject = Subject::Pruned { account, count: n, oldest, newest };
        rep.lines.push(ReportLine::about(true, subject, &l.sync_dir));
    }
}

/// The account whose backup folder `dir` is (`osrs_backups/<key>`), if it is one.
fn account_of(l: &Layout, dir: &Path) -> Option<AccountId> {
    if dir.parent() != Some(l.backups_root().as_path()) {
        return None;
    }
    let a = AccountId::from_key(&dir.file_name()?.to_string_lossy())?;
    (l.backup_dir_for(&a) == dir).then_some(a)
}

/// After an operation that reported `rep`: if it made backups and the setting is "The
/// last N", deletes the oldest sets beyond N of each account it backed up (removed ones
/// left alone), never a set holding one it made or named, and adds what it deleted to
/// `rep`. An account in which a set it made is not among the newest N by the instant its
/// name says (a clock set back) is left alone, with a note in `rep`.
pub(crate) fn after(fs: &dyn Fs, l: &Layout, rep: &mut Report) {
    after_keeping(fs, l, rep, &[]);
}

/// [`after`], keeping `also` too (a restore's own source set).
pub(crate) fn after_keeping(fs: &dyn Fs, l: &Layout, rep: &mut Report, also: &[PathBuf]) {
    let mut made = Vec::new();
    let mut protected: BTreeSet<PathBuf> = also.iter().cloned().collect();
    for line in &rep.lines {
        match &line.subject {
            Some(Subject::Backup(p)) => {
                made.push(p.clone());
                protected.insert(p.clone());
            }
            Some(Subject::BackupThere(p)) => {
                protected.insert(p.clone());
            }
            _ => {}
        }
    }
    if made.is_empty() {
        return;
    }
    let keep = read(fs, l);
    if keep == Keep::Forever {
        return;
    }
    let removed = match crate::removed::try_read(fs, l) {
        Ok(r) => r,
        Err(e) => {
            log::warn!("{}", log_safe(&format!("{} could not be read ({e}); no old backups deleted", settings::FILE)));
            return;
        }
    };
    let mut touched: Vec<AccountId> = Vec::new();
    for a in made.iter().filter_map(|p| p.parent().and_then(Path::parent).and_then(|d| account_of(l, d))) {
        if !removed.contains(&a) && !touched.contains(&a) {
            touched.push(a);
        }
    }
    let backups = list(fs, l, &touched);
    let mut doomed = plan(&backups, keep, &protected);
    // A clock set back names a fresh backup older than the ones kept: pruning its group
    // would make the next run delete it. Such a group is left alone, and Results says so.
    let set_back = made_but_not_newest(&backups, keep, &made);
    doomed.retain(|b| !set_back.contains(&b.account));
    for account in set_back {
        let line = ReportLine::about(true, Subject::PruneSkipped { account }, &l.sync_dir);
        log::warn!("{}", log_safe(&line.text));
        rep.lines.push(line);
    }
    delete(fs, l, &doomed, rep);
}

/// The accounts of `backups` in which a set holding a backup in `made` (the running
/// operation's) is not among the newest N sets by the instant its name says: the device
/// clock must be set back. For Forever, none.
fn made_but_not_newest(backups: &[Backup], keep: Keep, made: &[PathBuf]) -> Vec<AccountId> {
    let Keep::Last(n) = keep else { return Vec::new() };
    let n = n.max(MIN_KEEP) as usize;
    let mut out: Vec<AccountId> = Vec::new();
    for sets in sets_by_account(backups).into_values() {
        for files in sets.into_values().rev().skip(n) {
            if let Some(m) = files.iter().find(|b| made.contains(&b.path)) {
                if !out.contains(&m.account) {
                    out.push(m.account.clone());
                }
            }
        }
    }
    out
}

/// Whose backups a preview lists.
#[derive(Debug, Clone, Copy)]
pub enum Scope<'a> {
    /// Every account that isn't removed.
    All,
    /// This one account, removed or not (it is being brought back).
    Account(&'a AccountId),
}

/// The entries of folder `dir` ([`Fs::list_entries`], strict): none when it is surely
/// missing (`NotFound`, which `list_entries` says only then); a listing or a check that
/// fails, or `dir` not a folder, is an error.
fn entries_strict(fs: &dyn Fs, dir: &Path) -> io::Result<Vec<Entry>> {
    match fs.list_entries(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        r => r,
    }
}

/// [`entries_strict`] of both levels ([`Fs::list_entries_deep`]).
fn entries_deep_strict(fs: &dyn Fs, dir: &Path) -> io::Result<Vec<(Entry, Vec<Entry>)>> {
    match fs.list_entries_deep(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        r => r,
    }
}

/// The backups of `scope`, like [`list`] but strict: a listing or a check that fails is
/// an error ("Could not read …: <why>"), never "nothing there", so a preview can't
/// miss backups it would then delete unasked. A missing `osrs_backups/` or account
/// folder has none; an account's key there that isn't a folder is an error. One listing
/// of `osrs_backups/` (for every account) and one per account (both levels).
fn list_strict(fs: &dyn Fs, l: &Layout, scope: Scope) -> Result<Vec<Backup>, String> {
    let unreadable = |e: io::Error| format!("Could not read the backups: {}", why(&e));
    let accounts = match scope {
        Scope::All => {
            let removed = crate::removed::try_read(fs, l).map_err(|e| crate::removed::unread(&e))?;
            let mut accounts = Vec::new();
            for e in entries_strict(fs, &l.backups_root()).map_err(unreadable)? {
                let Some(a) = AccountId::from_key(&e.name) else { continue };
                if removed.contains(&a) {
                    continue;
                }
                if e.kind != EntryKind::Dir {
                    return Err(unreadable(io::Error::other(format!("{} is not a folder", l.backup_dir_for(&a).display()))));
                }
                accounts.push(a);
            }
            accounts
        }
        Scope::Account(a) => vec![a.clone()],
    };
    let mut out = Vec::new();
    for a in accounts {
        let dir = l.backup_dir_for(&a);
        for set in crate::backup::grouped(&dir, entries_deep_strict(fs, &dir).map_err(unreadable)?) {
            for (kind, path, _) in set.files {
                out.push(Backup { account: a.clone(), kind, at: set.at, round: set.round, path, markers: set.markers.clone() });
            }
        }
    }
    Ok(out)
}

/// What keeping `keep` would delete now, across every account that counts (removed ones
/// left out); nothing for Forever. An error says what could not be read: then nothing
/// may be saved or deleted on its word.
pub fn preview(fs: &dyn Fs, l: &Layout, keep: Keep) -> Result<Vec<Backup>, String> {
    preview_in(fs, l, keep, Scope::All)
}

/// [`preview`] of `scope` only.
pub fn preview_in(fs: &dyn Fs, l: &Layout, keep: Keep, scope: Scope) -> Result<Vec<Backup>, String> {
    if keep == Keep::Forever {
        return Ok(Vec::new());
    }
    Ok(plan(&list_strict(fs, l, scope)?, keep, &BTreeSet::new()))
}

/// Deletes the sets in `shown` (the files a confirm listed) that keeping `keep` still
/// deletes in `scope` now, and says so in `rep`: never a file the user wasn't shown, and
/// a set only when every file of it now was shown (one that gained a file meanwhile
/// stays whole).
pub fn delete_listed(fs: &dyn Fs, l: &Layout, keep: Keep, scope: Scope, shown: &[PathBuf], rep: &mut Report) {
    if shown.is_empty() {
        return;
    }
    match preview_in(fs, l, keep, scope) {
        Ok(now) => {
            let shown: HashSet<&Path> = shown.iter().map(PathBuf::as_path).collect();
            let mut doomed: Vec<Backup> = Vec::new();
            for sets in sets_by_account(&now).into_values() {
                for files in sets.into_values().rev() {
                    if files.iter().all(|b| shown.contains(b.path.as_path())) {
                        doomed.extend(files.into_iter().cloned());
                    }
                }
            }
            delete(fs, l, &doomed, rep);
        }
        Err(e) => rep.fail(format!("{e}; no old backups deleted")),
    }
}

/// Saves `keep` and then deletes the backups it no longer keeps, but only those in
/// `shown` (what the confirm listed) that it still would delete now: never one the user
/// wasn't shown. Nothing is deleted if the setting can't be saved. Refused without root
/// (`NoRoot`).
pub fn apply(fs: &dyn Fs, l: &Layout, keep: Keep, shown: &[PathBuf]) -> Result<Report, Refused> {
    let mut rep = Report::default();
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    if let Err(e) = write(fs, l, keep) {
        rep.fail(format!("Could not save the setting: {}; nothing deleted", why(&e)));
        return Ok(rep);
    }
    rep.ok(match keep {
        Keep::Forever => "Keep backups: Forever".into(),
        Keep::Last(n) => format!("Keep backups: the last {n}"),
    });
    delete_listed(fs, l, keep, Scope::All, shown, &mut rep);
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::tests::{a, b, c, layout, norm};
    use crate::fs::MemFs;
    use chrono::NaiveDate;

    fn at(day: u32, h: u32) -> DateTime<Utc> {
        NaiveDate::from_ymd_opt(2026, 11, day).unwrap().and_hms_opt(h, 0, 0).unwrap().and_utc()
    }

    /// Where a backup of `kind` made at `t` in `round` is: `<set folder>/<file name>`.
    fn name(kind: FileKind, t: DateTime<Utc>, round: u32) -> String {
        let r = if round > 1 { format!("_{round}") } else { String::new() };
        format!("{}{r}/{}", t.format("%Y-%m-%d_%H-%M-%SZ"), kind.file_name())
    }

    fn backup(l: &Layout, acct: &AccountId, kind: FileKind, t: DateTime<Utc>, round: u32) -> Backup {
        let (folder, file) = name(kind, t, round).split_once('/').map(|(a, b)| (a.to_string(), b.to_string())).unwrap();
        Backup { account: acct.clone(), kind, at: t, round, path: l.backup_dir_for(acct).join(folder).join(file), markers: Vec::new() }
    }

    /// `n` backups of `kind` for `acct`, one a day from 1 November, put in `fs`.
    fn seed(fs: &MemFs, l: &Layout, acct: &AccountId, kind: FileKind, n: u32) -> Vec<Backup> {
        (1..=n)
            .map(|d| {
                let b = backup(l, acct, kind, at(d, 10), 1);
                fs.put(&norm(&b.path), format!("{d}").as_bytes());
                b
            })
            .collect()
    }

    /// "Keep backups" saved as `text`, as the settings file's only line.
    fn put_setting(fs: &MemFs, l: &Layout, text: &str) {
        fs.put(&norm(&l.sync_dir.join(settings::FILE)), format!("{KEY}={text}\n").as_bytes());
    }

    #[test]
    fn the_setting_reads_and_writes_with_a_minimum_of_5() {
        assert_eq!(Keep::parse("forever"), Some(Keep::Forever));
        assert_eq!(Keep::parse("\u{feff}  Last 20 \r\n"), Some(Keep::Last(20)));
        assert_eq!(Keep::parse("last 5"), Some(Keep::Last(5)));
        for bad in ["last 4", "last 0", "last", "last -6", "last 5x", "20", "", "keep all", "last 99999999999"] {
            assert_eq!(Keep::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Keep::last(4), None);
        assert_eq!(Keep::last(5), Some(Keep::Last(5)));
        assert_eq!(Keep::Last(20).text(), "last 20");
        let fs = MemFs::new();
        let l = layout();
        assert_eq!(read(&fs, &l), Keep::Forever, "missing: Forever");
        write(&fs, &l, Keep::Last(7)).unwrap();
        assert!(String::from_utf8(fs.get(&norm(&l.sync_dir.join(settings::FILE))).unwrap()).unwrap().ends_with("\nkeep_backups=last 7\n"));
        assert_eq!(read(&fs, &l), Keep::Last(7));
        // Below 5 is refused, and the file stays as it was.
        assert_eq!(write(&fs, &l, Keep::Last(4)).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(read(&fs, &l), Keep::Last(7));
        write(&fs, &l, Keep::Forever).unwrap();
        assert_eq!(read(&fs, &l), Keep::Forever);
        // No sync folder: Forever, and nothing can be saved.
        let none = Layout::desktop(PathBuf::new(), None);
        assert_eq!(read(&fs, &none), Keep::Forever);
        assert!(write(&fs, &none, Keep::Last(9)).is_err());
    }

    /// A file that says nothing valid (a hand edit to 3, junk) or can't be read is
    /// Forever, so nothing is pruned on its word.
    #[test]
    fn a_corrupt_or_unreadable_setting_is_forever() {
        let fs = MemFs::new();
        let l = layout();
        for junk in ["last 3", "keep 20", "\u{0}\u{1}"] {
            put_setting(&fs, &l, junk);
            assert_eq!(read(&fs, &l), Keep::Forever, "{junk:?}");
            // Read strictly, it is an error, never a guess.
            let e = try_read(&fs, &l).unwrap_err();
            assert_eq!((e.kind(), e.to_string()), (io::ErrorKind::InvalidData, not_a_setting()), "{junk:?}");
        }
        assert_eq!(not_a_setting(), "it doesn't say \"forever\" or \"last <number>\" (5 or more)");
        seed(&fs, &l, &a(), FileKind::EntrySwaps, 9);
        put_setting(&fs, &l, "last 3");
        let mut rep = Report::default();
        rep.lines.push(ReportLine { ok: true, text: String::new(), subject: Some(Subject::Backup(l.backup_dir_for(&a()).join("x"))) });
        after(&fs, &l, &mut rep);
        assert_eq!(list(&fs, &l, &[a()]).len(), 9, "nothing deleted");
        put_setting(&fs, &l, "last 5");
        assert_eq!(try_read(&fs, &l).unwrap(), Keep::Last(5));
        fs.fail_reads_under(&norm(&l.sync_dir.join(settings::FILE)));
        assert_eq!(read(&fs, &l), Keep::Forever);
        assert!(try_read(&fs, &l).is_err(), "unreadable: an error");
        // Missing, or no sync folder: Forever either way.
        assert_eq!(try_read(&MemFs::new(), &l).unwrap(), Keep::Forever);
        assert_eq!(try_read(&fs, &Layout::desktop(PathBuf::new(), None)).unwrap(), Keep::Forever);
    }

    /// A prune deletes a set's files and then its folder; the old flat files, a temporary
    /// folder and other names stay. A set's folder holding another file too loses its
    /// backups (the set is gone) but stays, with a failed line saying so.
    #[test]
    fn a_prune_deletes_each_set_folder_and_nothing_else() {
        let fs = MemFs::new();
        let l = layout();
        put_setting(&fs, &l, "last 5");
        let swaps = seed(&fs, &l, &a(), FileKind::EntrySwaps, 7);
        let dir = norm(&l.backup_dir_for(&a()));
        let others = [
            format!("{dir}/entryswaps_20261001_100000Z.dat"),
            format!("{dir}/preferences2_20261001_100000Z_2.dat"),
            format!("{dir}/.2026-10-01_10-00-00Z.osrs-tmp/entryswaps.dat"),
            format!("{dir}/notes.txt"),
        ];
        for o in &others {
            fs.put(o, b"keep me");
        }
        let set_dir = |b: &Backup| norm(b.path.parent().unwrap());
        fs.put(&format!("{}/notes.txt", set_dir(&swaps[1])), b"mine");
        // Sets are marked complete (the newer ones too): the mark goes with its set.
        for b in &swaps[..3] {
            fs.put(&format!("{}/{}", set_dir(b), crate::fs::SET_COMPLETE), b"");
        }
        let mut rep = Report::default();
        rep.lines.push(ReportLine { ok: true, text: String::new(), subject: Some(Subject::Backup(swaps[6].path.clone())) });
        after(&fs, &l, &mut rep);
        assert!(!fs.is_dir(Path::new(&set_dir(&swaps[0]))).unwrap(), "the oldest set's folder is gone");
        assert!(fs.get(&norm(&swaps[1].path)).is_none(), "its backup went");
        assert_eq!(fs.get(&format!("{}/notes.txt", set_dir(&swaps[1]))).unwrap(), b"mine", "another file stays");
        assert!(others.iter().all(|o| fs.get(o).is_some_and(|d| d == b"keep me")), "old flat files and the rest stay");
        assert_eq!(list(&fs, &l, &[a()]).len(), 5);
        assert!(fs.get(&format!("{}/{}", set_dir(&swaps[2]), crate::fs::SET_COMPLETE)).is_some(), "a kept set keeps its mark");
        assert_eq!(rep.prune_failures, 1, "{:?}", rep.lines);
        assert!(rep.lines.iter().any(|x| !x.ok && x.text.starts_with(&format!("Could not delete the old backup folder {}: ", swaps[1].path.parent().unwrap().display()))), "{:?}", rep.lines);
        assert!(rep.lines.iter().any(|x| x.subject == Some(Subject::Pruned { account: a(), count: 2, oldest: at(1, 10), newest: at(2, 10) })), "{:?}", rep.lines);
    }

    /// A set's origin marker goes with it, as its completion mark does: Keep backups
    /// removes the folder of each older set whole, with no failed line, and Delete…
    /// removes what is left, counting no marker's folder as "kept".
    #[test]
    fn retention_and_delete_remove_the_origin_marker() {
        let fs = MemFs::new();
        let l = layout();
        put_setting(&fs, &l, "last 5");
        let swaps = seed(&fs, &l, &a(), FileKind::EntrySwaps, 7);
        let set_dir = |b: &Backup| norm(b.path.parent().unwrap());
        let origins = [".origin-save", ".origin-back-up-now", ".origin-copy-from-u10-12222222222222222222", ".origin-restore-2026-11-01_10-00-00Z"];
        for (b, o) in swaps.iter().zip(origins.iter().cycle()) {
            fs.put(&format!("{}/{}", set_dir(b), crate::fs::SET_COMPLETE), b"");
            fs.put(&format!("{}/{o}", set_dir(b)), b"");
        }
        assert!(crate::backup::list_backups(&fs, &l, &a()).iter().all(|s| s.origin.is_some()));
        let mut rep = Report::default();
        rep.lines.push(ReportLine { ok: true, text: String::new(), subject: Some(Subject::Backup(swaps[6].path.clone())) });
        after(&fs, &l, &mut rep);
        assert_eq!(rep.prune_failures, 0, "{:?}", rep.lines);
        for b in &swaps[..2] {
            assert!(!fs.is_dir(Path::new(&set_dir(b))).unwrap(), "{} is gone", set_dir(b));
        }
        assert!(fs.get(&format!("{}/{}", set_dir(&swaps[2]), origins[2])).is_some(), "a kept set keeps its marker");
        let dir = l.backup_dir_for(&a());
        let plan = crate::delete::backups_to_delete(&fs, &dir).unwrap();
        assert_eq!((plan.kept_files, plan.kept_folders, plan.sets.len()), (0, 0, 5), "{plan:?}");
        let rep = crate::delete::delete_account(&fs, &l, &a(), crate::delete::DeleteParts { game: false, copy: false, backups: true }).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        assert!(!fs.is_dir(&dir).unwrap(), "the backups folder went whole");
    }

    /// A marker whose token doesn't parse (`.origin-x`) is still a marker: Keep backups
    /// removes it with its set, so it never keeps the folder alive.
    #[test]
    fn retention_removes_an_unparseable_origin_marker() {
        let fs = MemFs::new();
        let l = layout();
        put_setting(&fs, &l, "last 5");
        let swaps = seed(&fs, &l, &a(), FileKind::EntrySwaps, 6);
        let set_dir = |b: &Backup| norm(b.path.parent().unwrap());
        for b in &swaps {
            fs.put(&format!("{}/{}", set_dir(b), crate::fs::SET_COMPLETE), b"");
            fs.put(&format!("{}/.origin-x", set_dir(b)), b"");
        }
        assert!(crate::backup::list_backups(&fs, &l, &a()).iter().all(|s| s.origin.is_none()), "x is no origin");
        let mut rep = Report::default();
        rep.lines.push(ReportLine { ok: true, text: String::new(), subject: Some(Subject::Backup(swaps[5].path.clone())) });
        after(&fs, &l, &mut rep);
        assert_eq!(rep.prune_failures, 0, "{:?}", rep.lines);
        assert!(!fs.is_dir(Path::new(&set_dir(&swaps[0]))).unwrap(), "{} is gone", set_dir(&swaps[0]));
        assert!(fs.get(&format!("{}/.origin-x", set_dir(&swaps[1]))).is_some(), "a kept set keeps its marker");
    }

    /// N counts snapshot sets per account (the backups of one instant and round, of any
    /// kinds): the newest N sets stay whole and each older set goes whole.
    #[test]
    fn plan_counts_whole_sets_per_account() {
        let fs = MemFs::new();
        let l = layout();
        let a_swaps = seed(&fs, &l, &a(), FileKind::EntrySwaps, 8);
        let a_prefs = seed(&fs, &l, &a(), FileKind::Preferences2, 5);
        let b_swaps = seed(&fs, &l, &b(), FileKind::EntrySwaps, 6);
        let c_alt = seed(&fs, &l, &c(), FileKind::EntrySwapsAlt, 3);
        let all = list(&fs, &l, &[a(), b(), c()]);
        assert_eq!(all.len(), 8 + 5 + 6 + 3);
        let doomed = plan(&all, Keep::Last(5), &BTreeSet::new());
        // b's key sorts before a's ("u0-1…" before "u0-8…"): its oldest set; then a's 8
        // sets (days 1–5 with both files, 6–8 entryswaps only): the 3 oldest, whole,
        // newest first, each in `FileKind::ALL` order.
        let want = vec![
            b_swaps[0].clone(),
            a_swaps[2].clone(),
            a_prefs[2].clone(),
            a_swaps[1].clone(),
            a_prefs[1].clone(),
            a_swaps[0].clone(),
            a_prefs[0].clone(),
        ];
        assert_eq!(doomed, want);
        assert!(!doomed.iter().any(|d| c_alt.contains(d)));
        assert!(plan(&all, Keep::Forever, &BTreeSet::new()).is_empty(), "Forever deletes none");
        assert!(plan(&all, Keep::Last(8), &BTreeSet::new()).is_empty());
        // A Last below the minimum from a caller still keeps 5.
        assert_eq!(plan(&all, Keep::Last(1), &BTreeSet::new()), want);
        // The same answer in any input order.
        let mut shuffled = all.clone();
        shuffled.reverse();
        assert_eq!(plan(&shuffled, Keep::Last(5), &BTreeSet::new()), want);
    }

    /// I1/SC-2: sets of different kinds never split. Five whole snapshots, then two
    /// one-file backups (a copy edit's): the two oldest snapshots go whole, and every set
    /// left holds all the files it had.
    #[test]
    fn plan_never_splits_a_set() {
        let fs = MemFs::new();
        let l = layout();
        let mut sets: Vec<Vec<Backup>> = (1..=5).map(|d| FileKind::ALL.iter().map(|k| backup(&l, &a(), *k, at(d, 10), 1)).collect()).collect();
        sets.extend((6..=7).map(|d| vec![backup(&l, &a(), FileKind::EntrySwaps, at(d, 10), 1)]));
        for b in sets.iter().flatten() {
            fs.put(&norm(&b.path), b"x");
        }
        let doomed = plan(&list(&fs, &l, &[a()]), Keep::Last(5), &BTreeSet::new());
        assert_eq!(doomed, [sets[1].clone(), sets[0].clone()].concat());
        // A set in which the run made or named one file is kept whole.
        let protected = BTreeSet::from([sets[0][2].path.clone()]);
        let doomed = plan(&list(&fs, &l, &[a()]), Keep::Last(5), &protected);
        assert_eq!(doomed, sets[1]);
    }

    /// I-1: a run of one-file saves never removes the last backup of another file. A
    /// full snapshot, then ten one-file backups (a copy edit's, entryswaps only), keeping
    /// 5: the newest 5 sets stay, and so does the snapshot, the newest backup that holds
    /// preferences2 and entryswapsalt; the 5 one-file sets in between go. The Settings
    /// preview and the prune after a run plan the same.
    #[test]
    fn the_newest_backup_of_each_file_kind_is_always_kept() {
        let fs = MemFs::new();
        let l = layout();
        let snapshot: Vec<Backup> = FileKind::ALL.iter().map(|k| backup(&l, &a(), *k, at(1, 10), 1)).collect();
        let saves: Vec<Backup> = (2..=11).map(|d| backup(&l, &a(), FileKind::EntrySwaps, at(d, 10), 1)).collect();
        for b in snapshot.iter().chain(&saves) {
            fs.put(&norm(&b.path), b"x");
        }
        let want: Vec<Backup> = saves[..5].iter().rev().cloned().collect();
        let doomed = plan(&list(&fs, &l, &[a()]), Keep::Last(5), &BTreeSet::new());
        assert_eq!(doomed, want, "the 5 one-file sets older than the newest 5, not the snapshot");
        put_setting(&fs, &l, "last 5");
        assert_eq!(preview(&fs, &l, Keep::Last(5)).unwrap(), want, "the Settings preview says the same");
        // A newer snapshot holding every kind lets the old one go.
        let newer: Vec<Backup> = FileKind::ALL.iter().map(|k| backup(&l, &a(), *k, at(12, 10), 1)).collect();
        for b in &newer {
            fs.put(&norm(&b.path), b"x");
        }
        let doomed = plan(&list(&fs, &l, &[a()]), Keep::Last(5), &BTreeSet::new());
        let mut want: Vec<Backup> = saves[..6].iter().rev().cloned().collect();
        want.extend(snapshot.iter().cloned());
        assert_eq!(doomed, want);
        // The prune after a run keeps it too: another one-file save, pruned.
        for b in &newer {
            fs.remove_file(&b.path).unwrap();
        }
        let made = backup(&l, &a(), FileKind::EntrySwaps, at(13, 10), 1);
        fs.put(&norm(&made.path), b"x");
        let mut rep = Report::default();
        rep.lines.push(ReportLine { ok: true, text: String::new(), subject: Some(Subject::Backup(made.path.clone())) });
        after(&fs, &l, &mut rep);
        let left = list(&fs, &l, &[a()]);
        assert!(snapshot.iter().all(|b| left.contains(b)), "the snapshot is still there: {left:?}");
        assert_eq!(left.len(), FileKind::ALL.len() + 5, "{left:?}");
    }

    /// Two backups in the same second: the round decides (round 2 is newer).
    #[test]
    fn plan_breaks_ties_by_round() {
        let l = layout();
        let mut all: Vec<Backup> = (1..=5).map(|d| backup(&l, &a(), FileKind::EntrySwaps, at(d + 1, 10), 1)).collect();
        all.push(backup(&l, &a(), FileKind::EntrySwaps, at(1, 10), 2));
        all.push(backup(&l, &a(), FileKind::EntrySwaps, at(1, 10), 1));
        let doomed = plan(&all, Keep::Last(6), &BTreeSet::new());
        assert_eq!(doomed, vec![backup(&l, &a(), FileKind::EntrySwaps, at(1, 10), 1)]);
    }

    /// A backup in `protected` (made or named by the running operation) is never
    /// deleted, even when it is among the oldest.
    #[test]
    fn plan_never_deletes_a_protected_backup() {
        let fs = MemFs::new();
        let l = layout();
        let swaps = seed(&fs, &l, &a(), FileKind::EntrySwaps, 7);
        let protected = BTreeSet::from([swaps[0].path.clone()]);
        let doomed = plan(&list(&fs, &l, &[a()]), Keep::Last(5), &protected);
        assert_eq!(doomed, vec![swaps[1].clone()]);
    }

    /// Only names that parse as backups count, and only they are deleted: other names (a
    /// name without the `Z` too), temporary files, folders named like backups and other
    /// folders stay.
    #[test]
    fn only_parsed_backup_files_count_or_go() {
        let fs = MemFs::new();
        let l = layout();
        let swaps = seed(&fs, &l, &a(), FileKind::EntrySwaps, 6);
        let dir = norm(&l.backup_dir_for(&a()));
        let others = [
            format!("{dir}/notes.txt"),
            format!("{dir}/entryswaps_20261001_100000Z.dat"),
            format!("{dir}/.2026-10-01_10-00-00Z.osrs-tmp/entryswaps.dat"),
            format!("{dir}/entryswaps.dat"),
            format!("{}/osrs_backups/stuff/2026-10-01_10-00-00Z/entryswaps.dat", norm(&l.sync_dir)),
            format!("{}/2026-10-01_10-00-00Z/entryswaps.dat", norm(&l.backups_root())),
            format!("{dir}/2026-10-01_10-00-00/entryswaps.dat"),
            format!("{dir}/2026-10-01_10-00-00Z/notes.dat"),
        ];
        for o in &others {
            fs.put(o, b"keep me");
        }
        fs.mkdir(&format!("{dir}/2026-10-02_10-00-00Z/entryswaps.dat"));
        put_setting(&fs, &l, "last 5");
        let shown: Vec<PathBuf> = preview(&fs, &l, Keep::Last(5)).unwrap().into_iter().map(|b| b.path).collect();
        assert_eq!(shown, vec![swaps[0].path.clone()], "6 parsed files: only the oldest");
        let rep = apply(&fs, &l, Keep::Last(5), &shown).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(fs.get(&norm(&swaps[0].path)).is_none());
        for o in &others {
            assert_eq!(fs.get(o).unwrap(), b"keep me", "{o}");
        }
        assert!(fs.is_dir(Path::new(&format!("{dir}/2026-10-02_10-00-00Z/entryswaps.dat"))).unwrap());
        assert!(!fs.is_dir(swaps[0].path.parent().unwrap()).unwrap(), "the deleted set's folder went");
        // A path that isn't in an account's own folder is refused even if asked.
        let stray = Backup { path: PathBuf::from(&others[4]), ..swaps[1].clone() };
        let mut rep = Report::default();
        delete(&fs, &l, &[stray], &mut rep);
        assert_eq!(rep.failures, 1);
        assert_eq!(fs.get(&others[4]).unwrap(), b"keep me");
        // So is a folder named without the `Z`, in the account's own folder.
        let unparsed = Backup { path: PathBuf::from(&others[6]), ..swaps[1].clone() };
        let mut rep = Report::default();
        delete(&fs, &l, &[unparsed], &mut rep);
        assert_eq!(rep.failures, 1);
        assert_eq!(fs.get(&others[6]).unwrap(), b"keep me");
    }

    /// Applying a smaller N saves it first, then deletes only what the confirm listed and
    /// is still to go; removed accounts are left alone.
    #[test]
    fn apply_saves_then_deletes_only_what_was_shown() {
        let fs = MemFs::new();
        let l = layout();
        let a_swaps = seed(&fs, &l, &a(), FileKind::EntrySwaps, 8);
        let c_swaps = seed(&fs, &l, &c(), FileKind::EntrySwaps, 9);
        crate::removed::set_removed(&fs, &l, &c(), true).unwrap();
        let doomed = preview(&fs, &l, Keep::Last(5)).unwrap();
        assert_eq!(doomed, vec![a_swaps[2].clone(), a_swaps[1].clone(), a_swaps[0].clone()], "removed account not counted");
        // Only two of them were shown.
        let shown = vec![a_swaps[2].path.clone(), a_swaps[1].path.clone()];
        let rep = apply(&fs, &l, Keep::Last(5), &shown).unwrap();
        assert_eq!(read(&fs, &l), Keep::Last(5));
        assert!(fs.get(&norm(&a_swaps[0].path)).is_some(), "not shown: kept");
        assert!(fs.get(&norm(&a_swaps[1].path)).is_none() && fs.get(&norm(&a_swaps[2].path)).is_none());
        assert!(c_swaps.iter().all(|x| fs.get(&norm(&x.path)).is_some()), "removed account untouched");
        assert_eq!(
            rep.lines.last().unwrap().subject,
            Some(Subject::Pruned { account: a(), count: 2, oldest: at(2, 10), newest: at(3, 10) })
        );
        // The setting can't be saved: nothing deleted.
        fs.fail_writes_under(&norm(&l.sync_dir.join(settings::FILE)));
        let rep = apply(&fs, &l, Keep::Last(6), &[a_swaps[0].path.clone()]).unwrap();
        assert_eq!(rep.failures, 1);
        assert!(rep.lines[0].text.starts_with("Could not save the setting: "), "{:?}", rep.lines);
        assert!(fs.get(&norm(&a_swaps[0].path)).is_some());
        // Without root nothing is done.
        fs.set_root(false);
        assert_eq!(apply(&fs, &l, Keep::Forever, &[]), Err(Refused::NoRoot));
    }

    /// A file that won't go is a failed line; the others still go.
    #[test]
    fn a_failed_delete_is_reported() {
        let fs = MemFs::new();
        let l = layout();
        let swaps = seed(&fs, &l, &a(), FileKind::EntrySwaps, 7);
        fs.fail_writes_under(&norm(&swaps[0].path));
        let mut rep = Report::default();
        delete(&fs, &l, &plan(&list(&fs, &l, &[a()]), Keep::Last(5), &BTreeSet::new()), &mut rep);
        assert_eq!(rep.failures, 1);
        assert_eq!((rep.prune_failures, rep.op_failures()), (1, 0), "a prune failure, not the operation's");
        assert!(rep.lines[0].text.starts_with(&format!("Could not delete the old backup {}: ", swaps[0].path.display())));
        assert!(fs.get(&norm(&swaps[0].path)).is_some() && fs.get(&norm(&swaps[1].path)).is_none());
    }

    /// Task 1 review M1: a set of which a file could not be deleted is not counted as
    /// removed (it is still on disk, in part); the sets that went whole are.
    #[test]
    fn a_set_deleted_in_part_is_not_counted() {
        let fs = MemFs::new();
        let l = layout();
        let sets: Vec<Vec<Backup>> = (1..=7).map(|d| FileKind::ALL.iter().map(|k| backup(&l, &a(), *k, at(d, 10), 1)).collect()).collect();
        for b in sets.iter().flatten() {
            fs.put(&norm(&b.path), b"x");
        }
        fs.fail_writes_under(&norm(&sets[0][1].path));
        let mut rep = Report::default();
        delete(&fs, &l, &plan(&list(&fs, &l, &[a()]), Keep::Last(5), &BTreeSet::new()), &mut rep);
        assert_eq!(rep.prune_failures, 1, "{:?}", rep.lines);
        let pruned: Vec<&Subject> = rep.lines.iter().filter_map(|x| x.subject.as_ref()).collect();
        assert_eq!(pruned, [&Subject::Pruned { account: a(), count: 1, oldest: at(2, 10), newest: at(2, 10) }]);
    }

    /// A preview never reads a failed listing or check as "no backups": the backups
    /// folder, an account's folder or one file's check failing is an error, and `apply`
    /// with a listed backup then deletes nothing.
    #[test]
    fn a_preview_reports_what_it_could_not_read() {
        let l = layout();
        let blocked = |prefix: &str| {
            let fs = MemFs::new();
            seed(&fs, &l, &a(), FileKind::EntrySwaps, 8);
            fs.fail_reads_under(prefix);
            preview(&fs, &l, Keep::Last(5))
        };
        let dir = norm(&l.backup_dir_for(&a()));
        let file = format!("{dir}/{}", name(FileKind::EntrySwaps, at(4, 10), 1));
        for prefix in [norm(&l.backups_root()), dir.clone(), file] {
            let e = blocked(&prefix).unwrap_err();
            assert!(e.starts_with("Could not read the backups: MemFs: "), "{prefix}: {e}");
        }
        // Nothing there at all is no error.
        assert_eq!(preview(&MemFs::new(), &l, Keep::Last(5)), Ok(Vec::new()));
        // A bring-back preview sees the removed account, and only it.
        let fs = MemFs::new();
        let a_swaps = seed(&fs, &l, &a(), FileKind::EntrySwaps, 7);
        seed(&fs, &l, &c(), FileKind::EntrySwaps, 7);
        crate::removed::set_removed(&fs, &l, &a(), true).unwrap();
        let only_a = preview_in(&fs, &l, Keep::Last(5), Scope::Account(&a())).unwrap();
        assert_eq!(only_a, vec![a_swaps[1].clone(), a_swaps[0].clone()]);
        // A listing that fails between the confirm and the delete deletes nothing.
        fs.fail_reads_under(&dir);
        let mut rep = Report::default();
        delete_listed(&fs, &l, Keep::Last(5), Scope::Account(&a()), &[a_swaps[0].path.clone()], &mut rep);
        assert_eq!(rep.failures, 1);
        assert!(rep.lines[0].text.ends_with("; no old backups deleted"), "{:?}", rep.lines);
        assert!(fs.get(&norm(&a_swaps[0].path)).is_some());
    }

    /// A `MemFs` that answers as `RootFs` does: a missing folder's listing fails as a
    /// plain error (su's), not `NotFound`; and every command on `flaky` fails (`info`,
    /// `is_dir` and its listing), as a refused or timed-out `su` does.
    struct RootLike {
        fs: MemFs,
        flaky: Option<PathBuf>,
    }

    impl Fs for RootLike {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            self.fs.read(p)
        }
        fn write(&self, p: &Path, d: &[u8]) -> io::Result<()> {
            self.fs.write(p, d)
        }
        fn info(&self, p: &Path) -> io::Result<Option<crate::FileInfo>> {
            if self.flaky.as_deref() == Some(p) {
                return Err(io::Error::other("su: timed out"));
            }
            self.fs.info(p)
        }
        fn is_dir(&self, p: &Path) -> io::Result<bool> {
            if self.flaky.as_deref() == Some(p) {
                return Err(io::Error::other("su: timed out"));
            }
            self.fs.is_dir(p)
        }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> {
            self.fs.create_dir_all(p)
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
            if self.flaky.as_deref() == Some(p) {
                return Err(io::Error::other("su: timed out"));
            }
            self.fs.list_dir(p).map_err(|e| if e.kind() == io::ErrorKind::NotFound { io::Error::other("su command failed: ls: No such file or directory") } else { e })
        }
        fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
            self.fs.remove_dir_all(p)
        }
        fn remove_file(&self, p: &Path) -> io::Result<()> {
            self.fs.remove_file(p)
        }
        fn remove_empty_dirs(&self, paths: &[PathBuf]) -> Vec<io::Result<()>> {
            self.fs.remove_empty_dirs(paths)
        }
    }

    /// No `osrs_backups/` yet (on the phone its listing fails as a plain error): no
    /// backups, so "The last N" can be saved.
    #[test]
    fn a_missing_backups_folder_is_no_backups_on_the_phone_too() {
        let l = layout();
        let fs = RootLike { fs: MemFs::new(), flaky: None };
        assert!(fs.list_dir(&l.backups_root()).is_err_and(|e| e.kind() != io::ErrorKind::NotFound), "as RootFs");
        assert_eq!(preview(&fs, &l, Keep::Last(5)), Ok(Vec::new()));
        let rep = apply(&fs, &l, Keep::Last(5), &[]).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        assert_eq!(read(&fs, &l), Keep::Last(5));
        assert_eq!(preview_in(&fs, &l, Keep::Last(5), Scope::Account(&a())), Ok(Vec::new()));
    }

    /// An account folder whose check fails is an error, never "no folder": the account
    /// isn't left out of the confirm (and pruned later unasked), and nothing is deleted.
    #[test]
    fn a_failed_check_of_an_account_folder_is_an_error() {
        let l = layout();
        let mem = MemFs::new();
        let a_swaps = seed(&mem, &l, &a(), FileKind::EntrySwaps, 8);
        seed(&mem, &l, &c(), FileKind::EntrySwaps, 8);
        let fs = RootLike { fs: mem, flaky: Some(l.backup_dir_for(&c())) };
        let e = preview(&fs, &l, Keep::Last(5)).unwrap_err();
        assert!(e.starts_with("Could not read the backups: su: timed out"), "{e}");
        assert!(preview_in(&fs, &l, Keep::Last(5), Scope::Account(&c())).is_err(), "bring-back too");
        // The account checked fine still previews alone.
        assert_eq!(preview_in(&fs, &l, Keep::Last(5), Scope::Account(&a())).unwrap().len(), 3);
        let rep = apply(&fs, &l, Keep::Last(5), &[a_swaps[0].path.clone()]).unwrap();
        assert!(rep.lines.iter().any(|x| !x.ok && x.text.ends_with("; no old backups deleted")), "{:?}", rep.lines);
        assert!(fs.fs.get(&norm(&a_swaps[0].path)).is_some(), "nothing deleted");
    }

    /// A preview lists each folder once, however many backups there are, and applying
    /// it deletes them all in one batch (P3-2: one root command, not one per file).
    #[test]
    fn preview_and_apply_make_constant_root_calls() {
        use crate::fs::counting::Counting;
        let mem = MemFs::new();
        let l = layout();
        for k in FileKind::ALL {
            seed(&mem, &l, &a(), k, 25);
        }
        for i in 0..225 {
            let b = backup(&l, &a(), FileKind::EntrySwaps, at(1, 10) - chrono::Duration::hours(i + 1), 1);
            mem.put(&norm(&b.path), b"old");
        }
        seed(&mem, &l, &c(), FileKind::EntrySwaps, 3);
        let fs = Counting::new(mem);
        let doomed = preview(&fs, &l, Keep::Last(20)).unwrap();
        assert_eq!(doomed.len(), 5 * 3 + 225);
        // settings.txt (and a check for the old files), osrs_backups/, and each account's folder.
        assert!(fs.total() <= 5, "{:?}", fs.calls());
        fs.reset();
        let shown: Vec<PathBuf> = doomed.iter().map(|b| b.path.clone()).collect();
        let rep = apply(&fs, &l, Keep::Last(20), &shown).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        assert_eq!((fs.of("remove_file"), fs.of("remove_files"), fs.of("remove_empty_dirs")), (0, 1, 1), "{:?}", fs.calls());
        // The setting (its read, the old files' check, folder and file), the preview
        // again, the files' deletes and their sets' folders' (one each: a set is a folder).
        assert!(fs.total() <= 4 + 4 + 1 + 1, "{:?}", fs.calls());
        assert_eq!(list(&fs.inner, &l, &[a()]).len(), 60);
    }

    /// Deleting doesn't check each backup first: `remove_file` itself refuses anything
    /// but a plain file, so a folder named like a backup still stays.
    #[test]
    fn retention_delete_does_not_check_is_dir() {
        use crate::fs::counting::Counting;
        let mem = MemFs::new();
        let l = layout();
        let swaps = seed(&mem, &l, &a(), FileKind::EntrySwaps, 3);
        let folder = backup(&l, &a(), FileKind::EntrySwaps, at(20, 10), 1);
        mem.mkdir(&norm(&folder.path));
        let fs = Counting::new(mem);
        let mut rep = Report::default();
        delete(&fs, &l, &[swaps[0].clone(), swaps[1].clone(), folder.clone()], &mut rep);
        assert_eq!(fs.of("is_dir"), 0, "{:?}", fs.calls());
        assert_eq!((fs.of("remove_files"), fs.of("remove_empty_dirs")), (1, 1), "{:?}", fs.calls());
        assert!(fs.inner.get(&norm(&swaps[0].path)).is_none() && fs.inner.get(&norm(&swaps[1].path)).is_none());
        assert!(!fs.inner.is_dir(swaps[0].path.parent().unwrap()).unwrap(), "the set's folder went too");
        assert!(fs.inner.is_dir(&folder.path).unwrap(), "a folder is never deleted");
        assert_eq!((rep.failures, rep.prune_failures), (1, 1), "{:?}", rep.lines);
        assert!(rep.lines.iter().any(|x| !x.ok && x.text.starts_with(&format!("Could not delete the old backup {}: ", folder.path.display()))));
    }
}
