//! Backups of an account's files, in `osrs_backups/<key>/`.
//!
//! A backup's name says when it was made. Since 2026-12-10 that is UTC, marked with a
//! `Z` (`entryswaps_20261025_013000Z.dat`), so the hour that comes twice when clocks go
//! back can't make a later backup sort as older. Older names (no `Z`) hold the device's
//! local time and still read: as local time, converted to UTC ([`local_to_utc`]).
//! Everything that orders or compares backups uses that UTC instant; what the user sees
//! is local time ([`shown_time`]).

use crate::fs::{EntryKind, Fs};
use crate::layout::{AccountId, FileKind, Layout};
use chrono::{DateTime, Duration, Local, LocalResult, NaiveDateTime, Offset, TimeZone, Timelike, Utc};
use std::io;
use std::path::{Path, PathBuf};

/// The name `file` gets backed up as at `now` in round `n`:
/// `<stem>_<YYYYmmdd_HHMMSS>Z[_N].<ext>`, the time in UTC (no `_N` for round 1).
fn backup_name(file: &Path, now: DateTime<Utc>, n: u32) -> String {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let ts = now.format("%Y%m%d_%H%M%SZ");
    if n == 1 {
        format!("{stem}_{ts}{ext}")
    } else {
        format!("{stem}_{ts}_{n}{ext}")
    }
}

/// `now` to the second, as a backup's name holds it.
fn to_the_second(now: DateTime<Utc>) -> DateTime<Utc> {
    now.with_nanosecond(0).unwrap_or(now)
}

/// Where one operation's backups go: the folder, and the round (the `_N` suffix, 1 for
/// none) every file it backs up shares, so that a set listed by [`list_backups`] is
/// always from one operation. Made with [`BackupTo::free`].
#[derive(Debug, Clone, Copy)]
pub struct BackupTo<'a> {
    pub dir: &'a Path,
    pub round: u32,
}

impl<'a> BackupTo<'a> {
    /// The first round, at least `from`, whose names at `now` are free in `dir` for
    /// every one of `files` (the files an operation may back up there), and that no
    /// backup of any kind in `dir`, UTC or old local-time (it names the same instant
    /// under another name), has for the same instant: two operations in one second never
    /// share a round, so a set always comes from one operation.
    pub fn free(fs: &dyn Fs, dir: &'a Path, files: &[PathBuf], now: DateTime<Utc>, from: u32) -> io::Result<BackupTo<'a>> {
        let second = to_the_second(now);
        // One listing: a missing folder has nothing taken, one that can't be read is an error.
        let names: Vec<String> = match fs.list_entries(dir) {
            Ok(entries) => entries.into_iter().map(|e| e.name).collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let taken: Vec<u32> = names.iter().filter_map(|n| parse(n)).filter(|p| p.at == second).map(|p| p.round).collect();
        let mut round = from.max(1);
        loop {
            let free = !taken.contains(&round)
                && !files.iter().any(|f| {
                    let name = backup_name(f, now, round);
                    names.contains(&name)
                });
            if free {
                return Ok(BackupTo { dir, round });
            }
            round += 1;
        }
    }
}

/// Where a file's backup is, and whether it was made just now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backed {
    pub path: PathBuf,
    /// `false`: the newest backup of the file already held the same bytes, so none was
    /// written and `path` is that one.
    pub made: bool,
}

/// Copies `file` into `to.dir` as `<stem>_<YYYYmmdd_HHMMSS>Z[_N].<ext>` (UTC), `N` being
/// `to.round`, and returns where. Never overwrites an existing backup: fails if that name
/// is taken. When the newest backup of that file in `to.dir` already holds the same bytes,
/// nothing is written and that backup is returned (not `made`). Returns `None` if `file`
/// is missing.
pub fn backup_to(fs: &dyn Fs, file: &Path, to: BackupTo, now: DateTime<Utc>) -> io::Result<Option<Backed>> {
    // A read says a missing file is missing (never for a read that failed otherwise).
    let data = match fs.read(file) {
        Ok(d) => d,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let kind = FileKind::ALL.into_iter().find(|k| file.file_name().is_some_and(|n| n == k.file_name()));
    if let Some(newest) = kind.and_then(|k| newest_first(fs, to.dir, k).into_iter().next()) {
        // One that can't be read (or is a folder so named) is no copy: back up anew.
        if fs.read(&newest).is_ok_and(|d| d == data) {
            return Ok(Some(Backed { path: newest, made: false }));
        }
    }
    fs.create_dir_all(to.dir)?;
    let dest = to.dir.join(backup_name(file, now, to.round));
    if fs.info(&dest)?.is_some() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("backup {} already exists", dest.display())));
    }
    fs.write(&dest, &data)?;
    Ok(Some(Backed { path: dest, made: true }))
}

/// Copies `file` into `dest_dir` as `<stem>_<YYYYmmdd_HHMMSS>Z[_N].<ext>`, with the first
/// free `N`, and returns where. Never overwrites an existing backup. Returns `None` if
/// `file` is missing.
#[cfg(test)]
pub fn backup(fs: &dyn Fs, file: &Path, dest_dir: &Path, now: DateTime<Utc>) -> io::Result<Option<PathBuf>> {
    let to = BackupTo::free(fs, dest_dir, &[file.to_path_buf()], now, 1)?;
    Ok(backup_to(fs, file, to, now)?.map(|b| b.path))
}

/// The UTC instant that `local`, a time on a clock in zone `tz`, was. A time that came
/// twice (the hour repeated when clocks go back) is the earlier instant; a time the
/// clock skipped (when it goes forward) is moved on by the gap, as if read with the
/// offset from before it (02:30 in a 02:00 to 03:00 gap is 03:30).
pub fn local_to_utc<Tz: TimeZone>(local: NaiveDateTime, tz: &Tz) -> DateTime<Utc> {
    match tz.from_local_datetime(&local) {
        LocalResult::Single(t) => t.with_timezone(&Utc),
        LocalResult::Ambiguous(x, y) => x.with_timezone(&Utc).min(y.with_timezone(&Utc)),
        LocalResult::None => {
            // The offset a day before is the one before the gap (a zone changes offset
            // far less often than daily).
            let before = tz.offset_from_utc_datetime(&(local - Duration::days(1))).fix();
            (local - Duration::seconds(before.local_minus_utc().into())).and_utc()
        }
    }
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

/// A parsed backup name. `utc`: the name is in UTC (`Z`), not an old local-time one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Parsed {
    kind: FileKind,
    at: DateTime<Utc>,
    round: u32,
    utc: bool,
}

/// `name` parsed, old names read in the device's zone.
fn parse(name: &str) -> Option<Parsed> {
    #[cfg(test)]
    if test_zone::on() {
        return parse_in(name, &test_zone::Cet2026);
    }
    parse_in(name, &Local)
}

/// `name` parsed, old names read in zone `tz`.
fn parse_in<Tz: TimeZone>(name: &str, tz: &Tz) -> Option<Parsed> {
    fn digits(s: &str, n: usize) -> bool {
        s.len() == n && s.bytes().all(|b| b.is_ascii_digit())
    }
    /// The time: `HHMMSS` (local) or `HHMMSSZ` (UTC), and whether it is UTC.
    fn time(s: &str) -> Option<(&str, bool)> {
        match s.strip_suffix('Z') {
            Some(t) => digits(t, 6).then_some((t, true)),
            None => digits(s, 6).then_some((s, false)),
        }
    }
    let rest = name.strip_suffix(".dat")?;
    let mut parts: Vec<&str> = rest.split('_').collect();
    let round = match parts.as_slice() {
        [.., d, t, n] if digits(d, 8) && time(t).is_some() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
            let n: u32 = n.parse().ok()?;
            // Canonical rounds only: 2 and up, no leading zero (`_02`).
            let canonical = n >= 2 && !parts.last().is_some_and(|t| t.starts_with('0'));
            parts.pop();
            canonical.then_some(n)?
        }
        _ => 1,
    };
    let [stem, d, t] = parts.as_slice() else { return None };
    let (t, utc) = time(t)?;
    // chrono reads second 60 as a leap second; a name never has one.
    if !digits(d, 8) || t[4..] >= *"60" {
        return None;
    }
    let kind = FileKind::ALL.into_iter().find(|k| k.file_name().strip_suffix(".dat") == Some(*stem))?;
    let naive = NaiveDateTime::parse_from_str(&format!("{d}{t}"), "%Y%m%d%H%M%S").ok()?;
    let at = if utc { naive.and_utc() } else { local_to_utc(naive, tz) };
    Some(Parsed { kind, at, round, utc })
}

/// What a backup's file name says: which file, when (a UTC instant), and its `_N`
/// suffix (1 without one). `None` unless the name is exactly
/// `<known stem>_<YYYYmmdd>_<HHMMSS>[Z][_N].dat`, the names [`backup_to`] gives the three
/// game files: with `Z` the time is UTC (names made since 2026-12-10), without it the
/// device's local time (older names), converted with [`local_to_utc`].
pub fn parse_backup_name(name: &str) -> Option<(FileKind, DateTime<Utc>, u32)> {
    parse(name).map(|p| (p.kind, p.at, p.round))
}

/// [`parse_backup_name`], old local-time names read in zone `tz`.
#[cfg(test)]
pub fn parse_backup_name_in<Tz: TimeZone>(name: &str, tz: &Tz) -> Option<(FileKind, DateTime<Utc>, u32)> {
    parse_in(name, tz).map(|p| (p.kind, p.at, p.round))
}

/// Backups of an account's files made in one go: the same second and `_N` suffix
/// (`round`, 1 without one), at most one file of each kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSet {
    /// When, as a UTC instant ([`shown_time`] shows it in local time).
    pub at: DateTime<Utc>,
    /// The `_N` suffix the set's names share: 1 for none. Two saves in the same second
    /// (a game save backs up the game file and its copy) make rounds 1 and 2.
    pub round: u32,
    /// Each file: what it is a backup of, where it is, its size in bytes. In
    /// `FileKind::ALL` order.
    pub files: Vec<(FileKind, PathBuf, u64)>,
}

/// `a`'s backups in `osrs_backups/<key>/`, newest first, grouped by time and round.
/// Only plain files whose names [`parse_backup_name`] understands are listed; anything
/// else there is left out. One listing ([`Fs::list_entries`]), however many backups.
/// Lenient on purpose: a folder that is missing or can't be listed in full lists none,
/// and offering fewer backups loses nothing. An old local-time name and a UTC name are
/// never one set, even for the same instant and round.
pub fn list_backups(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Vec<BackupSet> {
    grouped(&l.backup_dir_for(a), fs.list_entries(&l.backup_dir_for(a)).unwrap_or_default())
}

/// [`list_backups`], strict: a folder that is missing has none, but one that can't be
/// listed is an error ("Could not read the backups in <folder>: <why>"), never "no
/// backups". For what the user picks a backup from.
pub fn list_backups_strict(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Result<Vec<BackupSet>, String> {
    let dir = l.backup_dir_for(a);
    match fs.list_entries(&dir) {
        Ok(entries) => Ok(grouped(&dir, entries)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Could not read the backups in {}: {}", dir.display(), crate::report::why(&e))),
    }
}

/// The backups among `entries`, the listing of `dir`, in sets (see [`list_backups`]).
fn grouped(dir: &Path, entries: Vec<crate::fs::Entry>) -> Vec<BackupSet> {
    // Each set's files, keyed by instant, round and whether the name is UTC: newest last.
    type Files = Vec<(FileKind, PathBuf, u64)>;
    let mut sets: std::collections::BTreeMap<(DateTime<Utc>, u32, bool), Files> = Default::default();
    for e in entries {
        if e.kind != EntryKind::File {
            continue;
        }
        let Some(Parsed { kind, at, round, utc }) = parse(&e.name) else { continue };
        sets.entry((at, round, utc)).or_default().push((kind, dir.join(&e.name), e.size));
    }
    let order = |k: &FileKind| FileKind::ALL.iter().position(|x| x == k);
    sets.into_iter()
        .rev()
        .map(|((at, round, _), mut files)| {
            files.sort_by_key(|f| order(&f.0));
            BackupSet { at, round, files }
        })
        .collect()
}

/// When `a`'s newest backup was made: the newest instant a backup name in
/// `osrs_backups/<key>/` says (plain files only), as [`list_backups`]'s first set; `None`
/// without one. One listing; nothing is grouped.
pub fn last_backup_at(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Option<DateTime<Utc>> {
    let entries = fs.list_entries(&l.backup_dir_for(a)).unwrap_or_default();
    entries.iter().filter(|e| e.kind == EntryKind::File).filter_map(|e| parse(&e.name)).map(|p| p.at).max()
}

/// `a`'s backups of its `kind` file, newest first, by the instants their names say: plain
/// files only, in one listing. Lenient like [`list_backups`].
#[cfg(test)]
pub fn backups_newest_first(fs: &dyn Fs, l: &Layout, a: &AccountId, kind: FileKind) -> Vec<PathBuf> {
    let dir = l.backup_dir_for(a);
    let files = fs.list_entries(&dir).unwrap_or_default().into_iter().filter(|e| e.kind == EntryKind::File).map(|e| e.name);
    sorted_newest_first(&dir, files.collect(), kind)
}

/// The backups of `kind` in `dir`, newest first, by the instants their names say (then
/// round, then name), a folder so named included: one `list_dir`, nothing checked. A
/// missing or unreadable folder has none.
pub(crate) fn newest_first(fs: &dyn Fs, dir: &Path, kind: FileKind) -> Vec<PathBuf> {
    sorted_newest_first(dir, fs.list_dir(dir).unwrap_or_default(), kind)
}

/// The `names` in `dir` that are backups of `kind`, newest first (see [`newest_first`]).
fn sorted_newest_first(dir: &Path, names: Vec<String>, kind: FileKind) -> Vec<PathBuf> {
    let mut found: Vec<((DateTime<Utc>, u32), &String)> =
        names.iter().filter_map(|n| parse(n).filter(|p| p.kind == kind).map(|p| ((p.at, p.round), n))).collect();
    found.sort();
    found.into_iter().rev().map(|(_, n)| dir.join(n)).collect()
}

/// A zone for tests, so that they don't depend on the machine's: Central European
/// Time in 2026, +01:00, with summer time (+02:00) from 29 March 01:00 UTC to 25 October
/// 01:00 UTC. On 25 October 02:00 to 03:00 local comes twice; on 29 March it never comes.
#[cfg(test)]
pub(crate) mod test_zone {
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

    /// Runs `f` with old names read, and times shown, in [`Cet2026`] instead of the
    /// device's zone (on this thread: each test has its own).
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

    #[test]
    fn backup_name_and_suffix() {
        let fs = MemFs::new();
        let mut made = Vec::new();
        for d in ["x", "y", "z"] {
            fs.put("/c/entryswaps.dat", d.as_bytes());
            made.push(backup(&fs, "/c/entryswaps.dat".as_ref(), "/b".as_ref(), now()).unwrap().unwrap());
        }
        let [a, b, c] = made.try_into().unwrap();
        assert_eq!(norm(&a), "/b/entryswaps_20261202_195432Z.dat");
        assert_eq!(norm(&b), "/b/entryswaps_20261202_195432Z_2.dat");
        assert_eq!(norm(&c), "/b/entryswaps_20261202_195432Z_3.dat");
        assert_eq!(fs.get("/b/entryswaps_20261202_195432Z_2.dat").unwrap(), b"y");
    }

    #[test]
    fn backup_of_missing_file_is_none() {
        let fs = MemFs::new();
        assert!(backup(&fs, "/c/nope.dat".as_ref(), "/b".as_ref(), now()).unwrap().is_none());
        assert!(fs.paths().is_empty());
    }

    #[test]
    fn backup_creates_dest_dir_and_propagates_write_failure() {
        let fs = MemFs::new();
        fs.put("/c/a.dat", b"1");
        backup(&fs, "/c/a.dat".as_ref(), "/new/dir".as_ref(), now()).unwrap();
        assert!(fs.is_dir("/new/dir".as_ref()).unwrap());
        fs.fail_writes_under("/ro");
        assert!(backup(&fs, "/c/a.dat".as_ref(), "/ro".as_ref(), now()).is_err());
    }

    /// A temporary file left by an interrupted write (`<name>.osrs-tmp`) is in no listing:
    /// not a backup, not an account's file, not an account with copies.
    #[test]
    fn temporary_files_are_never_listed() {
        use crate::accounts::tests::{a, layout};
        let fs = MemFs::new();
        let l = layout();
        let tmp = |p: PathBuf| norm(&crate::fs::tmp_path(&p));
        let bk = l.backup_dir_for(&a());
        fs.put(&tmp(bk.join("entryswaps_20261202_195432.dat")), b"half");
        assert!(list_backups(&fs, &l, &a()).is_empty());
        assert!(backups_newest_first(&fs, &l, &a(), FileKind::EntrySwaps).is_empty());
        assert!(crate::accounts::accounts_with_backups(&fs, &l).is_empty());
        fs.put(&tmp(a().base(&l).unwrap().join("entryswaps.dat")), b"half");
        assert!(crate::accounts::discover(&fs, &l).accounts.is_empty());
        fs.put(&tmp(l.current_path(&a(), FileKind::EntrySwaps)), b"half");
        assert!(crate::accounts::accounts_with_copies(&fs, &l).is_empty());
    }

    #[test]
    fn parse_rejects_leading_zero_round_and_second_60() {
        for bad in [
            "entryswaps_20261207_185204Z_02.dat",
            "entryswaps_20261207_185204Z_0.dat",
            "entryswaps_20261207_185204_02.dat",
            "entryswaps_20261207_185260Z.dat",
            "entryswaps_20261207_185260.dat",
        ] {
            assert_eq!(parse_backup_name(bad), None, "{bad}");
        }
        assert!(parse_backup_name("entryswaps_20261207_185259Z_10.dat").is_some());
    }

    /// M7: two operations in one second that back up different files must not share a
    /// round, or their files would list as one set.
    #[test]
    fn two_saves_in_one_second_get_different_rounds() {
        let fs = MemFs::new();
        fs.put("/c/entryswaps.dat", b"x");
        fs.put("/c/preferences2.dat", b"y");
        let first = BackupTo::free(&fs, "/b".as_ref(), &["/c/entryswaps.dat".into()], now(), 1).unwrap();
        backup_to(&fs, "/c/entryswaps.dat".as_ref(), first, now()).unwrap();
        let second = BackupTo::free(&fs, "/b".as_ref(), &["/c/preferences2.dat".into()], now(), 1).unwrap();
        assert_eq!((first.round, second.round), (1, 2));
    }

    #[test]
    fn parse_backup_names() {
        let at = |s: &str| NaiveDateTime::parse_from_str(s, "%Y%m%d%H%M%S").unwrap().and_utc();
        // UTC names.
        assert_eq!(parse_backup_name("entryswaps_20261207_185204Z.dat"), Some((FileKind::EntrySwaps, at("20261207185204"), 1)));
        assert_eq!(parse_backup_name("entryswapsalt_20261207_185204Z_3.dat"), Some((FileKind::EntrySwapsAlt, at("20261207185204"), 3)));
        // Old names: local time (here +01:00).
        in_cet(|| {
            assert_eq!(parse_backup_name("entryswaps_20261207_185204.dat"), Some((FileKind::EntrySwaps, at("20261207175204"), 1)));
            assert_eq!(parse_backup_name("entryswapsalt_20261207_185204_3.dat"), Some((FileKind::EntrySwapsAlt, at("20261207175204"), 3)));
            assert_eq!(parse_backup_name("preferences2_20261207_185204.dat"), Some((FileKind::Preferences2, at("20261207175204"), 1)));
        });
        for bad in [
            "entryswaps_u10_20261202_224505.dat",
            "notes_20261207_185204.dat",
            "entryswaps_20261207_185204.txt",
            "entryswaps_20261307_185204.dat",
            "entryswaps_2026120_185204.dat",
            "entryswaps_20261207_185204_1.dat",
            "entryswaps_20261207_185204_.dat",
            "entryswaps.dat",
            "entryswaps_20261207_185204_2_2.dat",
        ] {
            assert_eq!(parse_backup_name(bad), None, "{bad}");
        }
        // Every name `backup` makes parses back.
        let fs = MemFs::new();
        for k in FileKind::ALL {
            fs.put(&format!("/c/{}", k.file_name()), b"x");
            for _ in 0..2 {
                let p = backup(&fs, format!("/c/{}", k.file_name()).as_ref(), "/b".as_ref(), now()).unwrap().unwrap();
                assert!(parse_backup_name(&p.file_name().unwrap().to_string_lossy()).is_some_and(|x| x.0 == k && x.1 == now()));
            }
        }
    }

    #[test]
    fn list_backups_groups_by_timestamp_newest_first() {
        let fs = MemFs::new();
        let l = crate::accounts::tests::layout();
        let a = crate::accounts::tests::a();
        let dir = norm(&l.backup_dir_for(&a));
        let put = |n: &str, d: &[u8]| fs.put(&format!("{dir}/{n}"), d);
        put("entryswaps_20261206_100000.dat", b"1");
        put("preferences2_20261207_185204.dat", b"22");
        put("entryswaps_20261207_185204.dat", b"333");
        put("entryswaps_20261207_185204_2.dat", b"4444");
        // Not offered: other names, legacy names, another account's folder.
        put("notes.txt", b"x");
        put("entryswaps_u0_20261202_224505.dat", b"x");
        fs.mkdir(&format!("{dir}/entryswapsalt_20261207_185204.dat"));
        fs.put(&format!("{}/entryswaps_20261208_000000.dat", norm(&l.backup_dir_for(&crate::accounts::tests::c()))), b"x");
        let sets = list_backups(&fs, &l, &a);
        type Shown = (String, u32, Vec<(FileKind, String, u64)>);
        let shown: Vec<Shown> = sets
            .iter()
            .map(|s| {
                let files = s.files.iter().map(|(k, p, n)| (*k, p.file_name().unwrap().to_string_lossy().into_owned(), *n)).collect();
                (shown_time(s.at), s.round, files)
            })
            .collect();
        assert_eq!(
            shown,
            vec![
                ("2026-12-07 18:52:04".into(), 2, vec![(FileKind::EntrySwaps, "entryswaps_20261207_185204_2.dat".into(), 4)]),
                (
                    "2026-12-07 18:52:04".into(),
                    1,
                    vec![
                        (FileKind::EntrySwaps, "entryswaps_20261207_185204.dat".into(), 3),
                        (FileKind::Preferences2, "preferences2_20261207_185204.dat".into(), 2),
                    ]
                ),
                ("2026-12-06 10:00:00".into(), 1, vec![(FileKind::EntrySwaps, "entryswaps_20261206_100000.dat".into(), 1)]),
            ]
        );
        assert_eq!(sets[1].files[0].1, l.backup_dir_for(&a).join("entryswaps_20261207_185204.dat"));
        assert!(list_backups(&fs, &l, &crate::accounts::tests::b()).is_empty(), "no folder");
        let newest: Vec<String> = backups_newest_first(&fs, &l, &a, FileKind::EntrySwaps)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(newest, ["entryswaps_20261207_185204_2.dat", "entryswaps_20261207_185204.dat", "entryswaps_20261206_100000.dat"]);
        assert!(backups_newest_first(&fs, &l, &a, FileKind::EntrySwapsAlt).is_empty(), "only a folder so named");
    }

    /// C9: a file whose newest backup already holds its bytes is not backed up again; that
    /// backup is named instead. Only the newest counts: an older identical one doesn't.
    #[test]
    fn backup_to_skips_a_copy_of_the_newest_backup() {
        let fs = MemFs::new();
        let at = |h: u32| NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(h, 0, 0).unwrap().and_utc();
        let to = |h: u32| BackupTo::free(&fs, "/b".as_ref(), &["/c/entryswaps.dat".into()], at(h), 1).unwrap();
        let f: &Path = "/c/entryswaps.dat".as_ref();
        fs.put("/c/entryswaps.dat", b"one");
        let first = backup_to(&fs, f, to(10), at(10)).unwrap().unwrap();
        assert!(first.made);
        assert_eq!(backup_to(&fs, f, to(11), at(11)).unwrap(), Some(Backed { made: false, ..first }), "same bytes: the newest backup");
        assert_eq!(fs.paths().len(), 2, "no new backup");
        // Changed: backed up again; changed back: the newest (two) differs, so again.
        fs.put("/c/entryswaps.dat", b"two");
        assert_eq!(norm(&backup_to(&fs, f, to(12), at(12)).unwrap().unwrap().path), "/b/entryswaps_20261202_120000Z.dat");
        fs.put("/c/entryswaps.dat", b"one");
        assert_eq!(norm(&backup_to(&fs, f, to(13), at(13)).unwrap().unwrap().path), "/b/entryswaps_20261202_130000Z.dat");
        // Another file's backups don't count as its newest, but the same second is taken:
        // it gets round 2, so the two never list as one set.
        fs.put("/c/entryswapsalt.dat", b"one");
        let alt = backup(&fs, "/c/entryswapsalt.dat".as_ref(), "/b".as_ref(), at(13)).unwrap().unwrap();
        assert_eq!(norm(&alt), "/b/entryswapsalt_20261202_130000Z_2.dat");
        assert_eq!(fs.paths().len(), 6);
    }

    #[test]
    fn backup_to_shares_a_free_round_and_never_overwrites() {
        let fs = MemFs::new();
        for f in ["a", "b", "c"] {
            fs.put(&format!("/c/{f}.dat"), f.as_bytes());
        }
        // b's round-1 and a's round-2 names are taken: round 3 is the first free for all.
        fs.put(&format!("/b/b_{}.dat", now().format("%Y%m%d_%H%M%SZ")), b"old");
        fs.put(&format!("/b/a_{}_2.dat", now().format("%Y%m%d_%H%M%SZ")), b"old");
        let files: Vec<PathBuf> = ["a", "b", "c"].iter().map(|f| PathBuf::from(format!("/c/{f}.dat"))).collect();
        let to = BackupTo::free(&fs, "/b".as_ref(), &files, now(), 1).unwrap();
        assert_eq!(to.round, 3);
        assert_eq!(BackupTo::free(&fs, "/b".as_ref(), &files, now(), 5).unwrap().round, 5, "from");
        for f in &files {
            let p = backup_to(&fs, f, to, now()).unwrap().unwrap().path;
            assert!(norm(&p).ends_with("_20261202_195432Z_3.dat"), "{p:?}");
        }
        // Taken since: refused, nothing overwritten.
        fs.put("/c/a.dat", b"new");
        assert!(backup_to(&fs, "/c/a.dat".as_ref(), to, now()).is_err());
        assert_eq!(fs.get("/b/a_20261202_195432Z_3.dat").unwrap(), b"a");
        assert_eq!(fs.get("/b/b_20261202_195432Z.dat").unwrap(), b"old");
    }

    // ---- UTC names (P10: the repeated hour when clocks go back) ----

    use super::test_zone::{in_cet, Cet2026};
    use crate::retention::{self, Keep};

    fn utc(m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(h, min, 0).unwrap().and_utc()
    }

    fn names(paths: &[PathBuf]) -> Vec<String> {
        paths.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    /// Every name `backup_name` makes parses back to its instant and round, in any zone.
    #[test]
    fn utc_names_round_trip() {
        let t = utc(10, 25, 1, 30) + chrono::Duration::seconds(7);
        for k in FileKind::ALL {
            for n in 1..=3 {
                let name = backup_name(k.file_name().as_ref(), t, n);
                assert!(name.contains("_20261025_013007Z"), "{name}");
                assert_eq!(parse_backup_name(&name), Some((k, t, n)), "{name}");
                assert_eq!(in_cet(|| parse_backup_name(&name)), Some((k, t, n)), "{name}");
                assert_eq!(parse_backup_name_in(&name, &chrono::FixedOffset::east_opt(-7 * 3600).unwrap()), Some((k, t, n)));
            }
        }
        assert_eq!(backup_name("/c/preferences2.dat".as_ref(), utc(10, 25, 1, 30), 1), "preferences2_20261025_013000Z.dat");
        assert_eq!(backup_name("/c/entryswaps.dat".as_ref(), utc(10, 25, 1, 30), 2), "entryswaps_20261025_013000Z_2.dat");
        // Sub-second parts are not in the name.
        let fine = utc(10, 25, 1, 30) + chrono::Duration::milliseconds(900);
        assert_eq!(parse_backup_name(&backup_name("/c/entryswaps.dat".as_ref(), fine, 1)).unwrap().1, utc(10, 25, 1, 30));
        for bad in ["entryswaps_20261025_013000z.dat", "entryswaps_20261025_013000ZZ.dat", "entryswaps_20261025Z_013000.dat", "entryswaps_20261025_013000Z_1.dat", "entryswaps_20261025_01300Z.dat"] {
            assert_eq!(parse_backup_name(bad), None, "{bad}");
        }
    }

    /// Old names (no `Z`) are the device's local time: the repeated hour takes its
    /// earlier instant, a time the clock skipped is moved on by the gap.
    #[test]
    fn old_local_names_resolve_to_utc() {
        let naive = |m: u32, d: u32, h: u32, min: u32| NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(h, min, 0).unwrap();
        // The resolver itself.
        assert_eq!(local_to_utc(naive(12, 7, 18, 0), &Cet2026), utc(12, 7, 17, 0), "winter");
        assert_eq!(local_to_utc(naive(7, 1, 12, 0), &Cet2026), utc(7, 1, 10, 0), "summer");
        assert_eq!(local_to_utc(naive(10, 25, 2, 30), &Cet2026), utc(10, 25, 0, 30), "repeated hour: the earlier");
        assert_eq!(local_to_utc(naive(10, 25, 3, 0), &Cet2026), utc(10, 25, 2, 0), "after the repeat");
        assert_eq!(local_to_utc(naive(3, 29, 2, 30), &Cet2026), utc(3, 29, 1, 30), "skipped: 03:30 summer time");
        assert_eq!(local_to_utc(naive(3, 29, 1, 59), &Cet2026), utc(3, 29, 0, 59), "just before the gap");
        let ist = chrono::FixedOffset::east_opt(5 * 3600 + 1800).unwrap();
        assert_eq!(local_to_utc(naive(12, 7, 18, 0), &ist), utc(12, 7, 12, 30), "a fixed offset");
        // Through the names.
        let at = |n: &str| parse_backup_name_in(n, &Cet2026).map(|p| p.1);
        assert_eq!(at("entryswaps_20261207_185204.dat"), Some(utc(12, 7, 17, 52) + chrono::Duration::seconds(4)));
        assert_eq!(at("entryswaps_20261025_023000.dat"), Some(utc(10, 25, 0, 30)));
        assert_eq!(at("entryswaps_20260329_023000_2.dat"), Some(utc(3, 29, 1, 30)));
        assert_eq!(in_cet(|| parse_backup_name("preferences2_20261025_023000.dat")), Some((FileKind::Preferences2, utc(10, 25, 0, 30), 1)));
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
            let f: &Path = "/c/entryswaps.dat".as_ref();
            let back = |data: &[u8], t: DateTime<Utc>| {
                fs.put("/c/entryswaps.dat", data);
                let to = BackupTo::free(&fs, &dir, &[f.to_path_buf()], t, 1).unwrap();
                backup_to(&fs, f, to, t).unwrap().unwrap()
            };
            // Four older ones, a day apart.
            for d in 20..24 {
                back(format!("old {d}").as_bytes(), utc(10, d, 12, 0));
            }
            let first = back(b"first", utc(10, 25, 0, 50));
            let second = back(b"second", utc(10, 25, 1, 30));
            assert_eq!(names(&[first.path.clone(), second.path.clone()]), ["entryswaps_20261025_005000Z.dat", "entryswaps_20261025_013000Z.dat"]);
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
            assert_eq!(names(&doomed), ["entryswaps_20261020_120000Z.dat"]);
            // Four newer ones: of the pair, the earlier goes and the later stays.
            for d in 26..30 {
                back(format!("new {d}").as_bytes(), utc(10, d, 12, 0));
            }
            let all = retention::list(&fs, &l, std::slice::from_ref(&a));
            let doomed: Vec<PathBuf> = retention::plan(&all, Keep::Last(5), &Default::default()).into_iter().map(|b| b.path).collect();
            assert_eq!(names(&doomed), ["entryswaps_20261025_005000Z.dat", "entryswaps_20261023_120000Z.dat", "entryswaps_20261022_120000Z.dat", "entryswaps_20261021_120000Z.dat", "entryswaps_20261020_120000Z.dat"]);
        });
    }

    /// Old local names and new UTC names in one folder sort by the instant they name.
    #[test]
    fn old_and_new_names_sort_by_instant() {
        in_cet(|| {
            let fs = MemFs::new();
            let l = crate::accounts::tests::layout();
            let a = crate::accounts::tests::a();
            let dir = norm(&l.backup_dir_for(&a));
            for n in [
                "entryswaps_20261025_025000.dat",  // 00:50 UTC (the repeated hour: the earlier)
                "entryswaps_20261025_013000Z.dat", // 01:30 UTC
                "entryswaps_20261025_021000.dat",  // 00:10 UTC
                "entryswaps_20261024_220000Z.dat", // 22:00 UTC
                "entryswaps_20261024_235000.dat",  // 21:50 UTC (summer time)
            ] {
                fs.put(&format!("{dir}/{n}"), n.as_bytes());
            }
            let want = [
                "entryswaps_20261025_013000Z.dat",
                "entryswaps_20261025_025000.dat",
                "entryswaps_20261025_021000.dat",
                "entryswaps_20261024_220000Z.dat",
                "entryswaps_20261024_235000.dat",
            ];
            assert_eq!(names(&backups_newest_first(&fs, &l, &a, FileKind::EntrySwaps)), want);
            let listed: Vec<String> = list_backups(&fs, &l, &a).iter().map(|s| names(&[s.files[0].1.clone()]).remove(0)).collect();
            assert_eq!(listed, want);
            let shown: Vec<String> = list_backups(&fs, &l, &a).iter().map(|s| shown_time(s.at)).collect();
            assert_eq!(shown, ["2026-10-25 02:30:00", "2026-10-25 02:50:00", "2026-10-25 02:10:00", "2026-10-25 00:00:00", "2026-10-24 23:50:00"]);
            // Dedupe compares with the newest by instant: the UTC one.
            fs.put("/c/entryswaps.dat", b"entryswaps_20261025_013000Z.dat");
            let bk = l.backup_dir_for(&a);
            let to = BackupTo::free(&fs, &bk, &["/c/entryswaps.dat".into()], utc(10, 26, 9, 0), 1).unwrap();
            let b = backup_to(&fs, "/c/entryswaps.dat".as_ref(), to, utc(10, 26, 9, 0)).unwrap().unwrap();
            assert!(!b.made && norm(&b.path).ends_with("/entryswaps_20261025_013000Z.dat"), "{b:?}");
        });
    }

    /// An old local name and a new UTC name for the same second are different backups:
    /// a new backup takes the next round, and the two are never one set.
    #[test]
    fn an_old_and_a_new_name_in_the_same_second_stay_apart() {
        in_cet(|| {
            let fs = MemFs::new();
            let l = crate::accounts::tests::layout();
            let a = crate::accounts::tests::a();
            let bk = l.backup_dir_for(&a);
            let dir = norm(&bk);
            let t = utc(12, 7, 17, 52) + chrono::Duration::seconds(4); // 18:52:04 local
            fs.put(&format!("{dir}/entryswaps_20261207_185204.dat"), b"old");
            let files: Vec<PathBuf> = ["/c/entryswaps.dat", "/c/preferences2.dat"].iter().map(PathBuf::from).collect();
            let to = BackupTo::free(&fs, &bk, &files, t, 1).unwrap();
            assert_eq!(to.round, 2, "round 1 of that second is taken by the old name");
            fs.put("/c/preferences2.dat", b"new");
            let p = backup_to(&fs, "/c/preferences2.dat".as_ref(), to, t).unwrap().unwrap().path;
            assert!(norm(&p).ends_with("/preferences2_20261207_175204Z_2.dat"), "{p:?}");
            let sets = list_backups(&fs, &l, &a);
            let shown: Vec<(u32, Vec<String>)> = sets.iter().map(|s| (s.round, names(&s.files.iter().map(|f| f.1.clone()).collect::<Vec<_>>()))).collect();
            assert_eq!(shown, [(2, vec!["preferences2_20261207_175204Z_2.dat".to_string()]), (1, vec!["entryswaps_20261207_185204.dat".to_string()])]);
            // Made in the same second and round by something else (an old app): still two sets.
            fs.put(&format!("{dir}/preferences2_20261207_175204Z.dat"), b"x");
            let sets = list_backups(&fs, &l, &a);
            assert_eq!(sets.len(), 3, "{sets:#?}");
            assert!(sets.iter().all(|s| s.files.len() == 1), "{sets:#?}");
            assert_eq!(sets.iter().map(|s| (s.at, s.round)).collect::<Vec<_>>(), [(t, 2), (t, 1), (t, 1)]);
        });
    }

    /// The newest backup's instant, without grouping: what the first listed set says,
    /// old local-time names included. None without backups.
    #[test]
    fn last_backup_at_matches_list_backups_first() {
        in_cet(|| {
            let fs = MemFs::new();
            let l = crate::accounts::tests::layout();
            let a = crate::accounts::tests::a();
            let dir = norm(&l.backup_dir_for(&a));
            assert_eq!(last_backup_at(&fs, &l, &a), None, "no folder");
            for n in ["entryswaps_20261025_013000Z.dat", "preferences2_20261025_025000.dat", "entryswaps_20261025_025000_2.dat", "notes.txt"] {
                fs.put(&format!("{dir}/{n}"), b"x");
            }
            assert_eq!(list_backups(&fs, &l, &a).len(), 3);
            assert_eq!(last_backup_at(&fs, &l, &a), Some(list_backups(&fs, &l, &a)[0].at));
            assert_eq!(last_backup_at(&fs, &l, &a), Some(utc(10, 25, 1, 30)));
            // A newer old-style name wins by its instant.
            fs.put(&format!("{dir}/entryswaps_20261026_090000.dat"), b"x");
            assert_eq!(last_backup_at(&fs, &l, &a), Some(list_backups(&fs, &l, &a)[0].at));
            assert_eq!(last_backup_at(&fs, &l, &a), Some(utc(10, 26, 8, 0)));
        });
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
        fs.put(&format!("{dir}/entryswaps_20261206_100000Z.dat"), b"1");
        assert_eq!(list_backups_strict(&fs, &l, &a), Ok(list_backups(&fs, &l, &a)));
        fs.fail_reads_under(&dir);
        let e = list_backups_strict(&fs, &l, &a).unwrap_err();
        assert_eq!(e, format!("Could not read the backups in {}: MemFs: listing blocked", l.backup_dir_for(&a).display()));
        assert!(list_backups(&fs, &l, &a).is_empty(), "the lenient one lists none");
    }

    /// Listing an account's backups is one listing, however many there are (on the phone
    /// each `Fs` call is a root command): not two checks per file.
    #[test]
    fn list_backups_makes_constant_root_calls() {
        use crate::accounts::tests::{a, layout};
        let mem = MemFs::new();
        let l = layout();
        let dir = norm(&l.backup_dir_for(&a()));
        for d in 0..100 {
            for k in FileKind::ALL {
                let stem = k.file_name().strip_suffix(".dat").unwrap();
                mem.put(&format!("{dir}/{stem}_202611{:02}_{:02}0000Z.dat", d % 28 + 1, d / 28), b"x");
            }
        }
        let fs = crate::fs::counting::Counting::new(mem);
        let sets = list_backups(&fs, &l, &a());
        assert_eq!(sets.iter().map(|s| s.files.len()).sum::<usize>(), 300);
        assert!(fs.total() <= 2, "{:?}", fs.calls());
        fs.reset();
        assert_eq!(backups_newest_first(&fs, &l, &a(), FileKind::EntrySwaps).len(), 100);
        assert!(fs.total() <= 2, "{:?}", fs.calls());
    }
}
