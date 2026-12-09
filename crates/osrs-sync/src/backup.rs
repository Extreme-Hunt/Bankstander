use crate::fs::Fs;
use crate::layout::{AccountId, FileKind, Layout};
use chrono::NaiveDateTime;
use std::io;
use std::path::{Path, PathBuf};

/// The name `file` gets backed up as at `now` in round `n`:
/// `<stem>_<YYYYmmdd_HHMMSS>[_N].<ext>` (no `_N` for round 1).
fn backup_name(file: &Path, now: NaiveDateTime, n: u32) -> String {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let ts = now.format("%Y%m%d_%H%M%S");
    if n == 1 {
        format!("{stem}_{ts}{ext}")
    } else {
        format!("{stem}_{ts}_{n}{ext}")
    }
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
    /// every one of `files` (the files an operation may back up there).
    pub fn free(fs: &dyn Fs, dir: &'a Path, files: &[PathBuf], now: NaiveDateTime, from: u32) -> io::Result<BackupTo<'a>> {
        let mut round = from.max(1);
        loop {
            let mut free = true;
            for f in files {
                if fs.info(&dir.join(backup_name(f, now, round)))?.is_some() {
                    free = false;
                    break;
                }
            }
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

/// Copies `file` into `to.dir` as `<stem>_<YYYYmmdd_HHMMSS>[_N].<ext>`, `N` being
/// `to.round`, and returns where. Never overwrites an existing backup: fails if that name
/// is taken. When the newest backup of that file in `to.dir` already holds the same bytes,
/// nothing is written and that backup is returned (not `made`). Returns `None` if `file`
/// is missing.
pub fn backup_to(fs: &dyn Fs, file: &Path, to: BackupTo, now: NaiveDateTime) -> io::Result<Option<Backed>> {
    if fs.info(file)?.is_none() {
        return Ok(None);
    }
    let data = fs.read(file)?;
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

/// Copies `file` into `dest_dir` as `<stem>_<YYYYmmdd_HHMMSS>[_N].<ext>`, with the first
/// free `N`, and returns where. Never overwrites an existing backup. Returns `None` if
/// `file` is missing.
#[cfg(any(test, feature = "testing"))]
pub fn backup(fs: &dyn Fs, file: &Path, dest_dir: &Path, now: NaiveDateTime) -> io::Result<Option<PathBuf>> {
    let to = BackupTo::free(fs, dest_dir, &[file.to_path_buf()], now, 1)?;
    Ok(backup_to(fs, file, to, now)?.map(|b| b.path))
}

/// What a backup's file name says: which file, when, and its `_N` suffix (1 without one).
/// `None` unless the name is exactly `<known stem>_<YYYYmmdd>_<HHMMSS>[_N].dat`, the
/// names [`backup`] gives the three game files.
pub fn parse_backup_name(name: &str) -> Option<(FileKind, NaiveDateTime, u32)> {
    let rest = name.strip_suffix(".dat")?;
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let mut parts: Vec<&str> = rest.split('_').collect();
    let n = match parts.as_slice() {
        [.., d, t, n] if digits(d, 8) && digits(t, 6) && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
            let n: u32 = n.parse().ok()?;
            parts.pop();
            (n >= 2).then_some(n)?
        }
        _ => 1,
    };
    let [stem, d, t] = parts.as_slice() else { return None };
    if !digits(d, 8) || !digits(t, 6) {
        return None;
    }
    let kind = FileKind::ALL.into_iter().find(|k| k.file_name().strip_suffix(".dat") == Some(*stem))?;
    let at = NaiveDateTime::parse_from_str(&format!("{d}{t}"), "%Y%m%d%H%M%S").ok()?;
    Some((kind, at, n))
}

/// Backups of an account's files made in one go: the same second and `_N` suffix
/// (`round`, 1 without one), at most one file of each kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSet {
    pub at: NaiveDateTime,
    /// The `_N` suffix the set's names share: 1 for none. Two saves in the same second
    /// (a game save backs up the game file and its copy) make rounds 1 and 2.
    pub round: u32,
    /// Each file: what it is a backup of, where it is, its size in bytes. In
    /// `FileKind::ALL` order.
    pub files: Vec<(FileKind, PathBuf, u64)>,
}

/// `a`'s backups in `osrs_backups/<key>/`, newest first, grouped by time and round.
/// Only names [`parse_backup_name`] understands are listed; anything else there is
/// left out. A missing or unreadable folder lists none.
pub fn list_backups(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Vec<BackupSet> {
    let dir = l.backup_dir_for(a);
    let names = fs.list_dir(&dir).unwrap_or_default();
    let mut sets: Vec<BackupSet> = Vec::new();
    for name in names {
        let Some((kind, at, round)) = parse_backup_name(&name) else { continue };
        let path = dir.join(&name);
        let Ok(Some(info)) = fs.info(&path) else { continue };
        if fs.is_dir(&path) {
            continue;
        }
        match sets.iter_mut().find(|s| s.at == at && s.round == round) {
            Some(s) => s.files.push((kind, path, info.size)),
            None => sets.push(BackupSet { at, round, files: vec![(kind, path, info.size)] }),
        }
    }
    let order = |k: &FileKind| FileKind::ALL.iter().position(|x| x == k);
    for s in &mut sets {
        s.files.sort_by_key(|f| order(&f.0));
    }
    sets.sort_by(|x, y| (y.at, y.round).cmp(&(x.at, x.round)));
    sets
}

/// `a`'s backups of its `kind` file, newest first, by their names (folders so named
/// are skipped).
pub fn backups_newest_first(fs: &dyn Fs, l: &Layout, a: &AccountId, kind: FileKind) -> Vec<PathBuf> {
    newest_first(fs, &l.backup_dir_for(a), kind).into_iter().filter(|p| !fs.is_dir(p)).collect()
}

/// The backups of `kind` in `dir`, newest first, by their names alone (a folder so named
/// included). A missing or unreadable folder has none.
fn newest_first(fs: &dyn Fs, dir: &Path, kind: FileKind) -> Vec<PathBuf> {
    let names = fs.list_dir(dir).unwrap_or_default();
    let mut found: Vec<((NaiveDateTime, u32), &String)> =
        names.iter().filter_map(|n| parse_backup_name(n).filter(|p| p.0 == kind).map(|(_, at, r)| ((at, r), n))).collect();
    found.sort();
    found.into_iter().rev().map(|(_, n)| dir.join(n)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::MemFs;
    use chrono::NaiveDate;

    fn norm(p: &Path) -> String {
        p.to_string_lossy().replace('\\', "/")
    }

    fn now() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(19, 54, 32).unwrap()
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
        assert_eq!(norm(&a), "/b/entryswaps_20261202_195432.dat");
        assert_eq!(norm(&b), "/b/entryswaps_20261202_195432_2.dat");
        assert_eq!(norm(&c), "/b/entryswaps_20261202_195432_3.dat");
        assert_eq!(fs.get("/b/entryswaps_20261202_195432_2.dat").unwrap(), b"y");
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
        assert!(fs.is_dir("/new/dir".as_ref()));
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
        assert!(crate::accounts::discover(&fs, &l).is_empty());
        fs.put(&tmp(l.current_path(&a(), FileKind::EntrySwaps)), b"half");
        assert!(crate::accounts::accounts_with_copies(&fs, &l).is_empty());
    }

    #[test]
    fn parse_backup_names() {
        let at = |s: &str| NaiveDateTime::parse_from_str(s, "%Y%m%d%H%M%S").unwrap();
        assert_eq!(parse_backup_name("entryswaps_20261207_185204.dat"), Some((FileKind::EntrySwaps, at("20261207185204"), 1)));
        assert_eq!(parse_backup_name("entryswapsalt_20261207_185204_3.dat"), Some((FileKind::EntrySwapsAlt, at("20261207185204"), 3)));
        assert_eq!(parse_backup_name("preferences2_20261207_185204.dat"), Some((FileKind::Preferences2, at("20261207185204"), 1)));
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
                (s.at.format("%Y-%m-%d %H:%M:%S").to_string(), s.round, files)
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
        let at = |h: u32| NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(h, 0, 0).unwrap();
        let to = |h: u32| BackupTo::free(&fs, "/b".as_ref(), &["/c/entryswaps.dat".into()], at(h), 1).unwrap();
        let f: &Path = "/c/entryswaps.dat".as_ref();
        fs.put("/c/entryswaps.dat", b"one");
        let first = backup_to(&fs, f, to(10), at(10)).unwrap().unwrap();
        assert!(first.made);
        assert_eq!(backup_to(&fs, f, to(11), at(11)).unwrap(), Some(Backed { made: false, ..first }), "same bytes: the newest backup");
        assert_eq!(fs.paths().len(), 2, "no new backup");
        // Changed: backed up again; changed back: the newest (two) differs, so again.
        fs.put("/c/entryswaps.dat", b"two");
        assert_eq!(norm(&backup_to(&fs, f, to(12), at(12)).unwrap().unwrap().path), "/b/entryswaps_20261202_120000.dat");
        fs.put("/c/entryswaps.dat", b"one");
        assert_eq!(norm(&backup_to(&fs, f, to(13), at(13)).unwrap().unwrap().path), "/b/entryswaps_20261202_130000.dat");
        // Another file's backups don't count.
        fs.put("/c/entryswapsalt.dat", b"one");
        let alt = backup(&fs, "/c/entryswapsalt.dat".as_ref(), "/b".as_ref(), at(13)).unwrap().unwrap();
        assert_eq!(norm(&alt), "/b/entryswapsalt_20261202_130000.dat");
        assert_eq!(fs.paths().len(), 6);
    }

    #[test]
    fn backup_to_shares_a_free_round_and_never_overwrites() {
        let fs = MemFs::new();
        for f in ["a", "b", "c"] {
            fs.put(&format!("/c/{f}.dat"), f.as_bytes());
        }
        // b's round-1 and a's round-2 names are taken: round 3 is the first free for all.
        fs.put(&format!("/b/b_{}.dat", now().format("%Y%m%d_%H%M%S")), b"old");
        fs.put(&format!("/b/a_{}_2.dat", now().format("%Y%m%d_%H%M%S")), b"old");
        let files: Vec<PathBuf> = ["a", "b", "c"].iter().map(|f| PathBuf::from(format!("/c/{f}.dat"))).collect();
        let to = BackupTo::free(&fs, "/b".as_ref(), &files, now(), 1).unwrap();
        assert_eq!(to.round, 3);
        assert_eq!(BackupTo::free(&fs, "/b".as_ref(), &files, now(), 5).unwrap().round, 5, "from");
        for f in &files {
            let p = backup_to(&fs, f, to, now()).unwrap().unwrap().path;
            assert!(norm(&p).ends_with("_20261202_195432_3.dat"), "{p:?}");
        }
        // Taken since: refused, nothing overwritten.
        fs.put("/c/a.dat", b"new");
        assert!(backup_to(&fs, "/c/a.dat".as_ref(), to, now()).is_err());
        assert_eq!(fs.get("/b/a_20261202_195432_3.dat").unwrap(), b"a");
        assert_eq!(fs.get("/b/b_20261202_195432.dat").unwrap(), b"old");
    }
}
