use crate::backup::BackupSet;
use crate::delete::copy_dir_to_delete;
use crate::fs::Fs;
use crate::layout::{AccountId, Layout};
use crate::ops::{backup_round, check_closed, current_label, ensure_current, push, unchanged, PushSource};
use crate::report::{shown, why, End, Refused, Report, ReportLine, Subject, NO_ROOT};
use chrono::{DateTime, Utc};
use std::path::PathBuf;

/// Checks that `set` is a set of `a`'s own backups: each file directly in
/// `osrs_backups/<key>/`, named `<stem>_<timestamp>[_N].dat` for its kind and the set's
/// time and round, one per kind, at least one.
fn check_set(l: &Layout, a: &AccountId, set: &BackupSet) -> Result<(), Refused> {
    let dir = l.backup_dir_for(a);
    if set.files.is_empty() {
        return Err(Refused::BadPath(dir));
    }
    for (i, (kind, path, _)) in set.files.iter().enumerate() {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let parsed = crate::backup::parse_backup_name(&name);
        let ok = path.parent() == Some(dir.as_path())
            && parsed == Some((*kind, set.at, set.round))
            && !set.files[..i].iter().any(|f| f.0 == *kind);
        if !ok {
            return Err(Refused::BadPath(path.clone()));
        }
    }
    Ok(())
}

/// Restores `set`, backups of `a`'s files, into its copy, `current/<key>/` (made if
/// missing), under the game's file names. It never writes into a game folder, so the
/// game may run; pushing puts the files in the game.
///
/// Strictly in this order, and stopping at the first failure:
/// 1. every backup in `set` is read;
/// 2. every copy file it will overwrite is backed up into `osrs_backups/<key>/` with the
///    usual naming, all in one round (`_N`) free for every one of them, so never over an
///    existing backup; a file the copy doesn't have needs none;
/// 3. only then are the files written; the first failed write stops it, and its summary
///    (`Subject::RestoreStopped`) names what was written and the backups, and says not
///    to push.
///
/// So a failed read or backup writes nothing. Refused, with nothing done, when `set` isn't
/// `a`'s own backups (see `check_set`) or the copy folder isn't exactly
/// `<sync folder>/current/<key>`. Whether the copy is open with unsaved changes is the
/// editor's check. Backup retention prunes afterwards (see `retention::after`).
pub fn restore(fs: &dyn Fs, l: &Layout, a: &AccountId, set: &BackupSet, now: DateTime<Utc>) -> Result<Report, Refused> {
    let mut rep = restore_files(fs, l, a, set, now)?;
    // The set it restored from is kept, however old.
    let source: Vec<PathBuf> = set.files.iter().map(|f| f.1.clone()).collect();
    crate::retention::after_keeping(fs, l, &mut rep, &source);
    Ok(rep)
}

/// Restores `set` into `a`'s copy (see [`restore`]) and then pushes the copy to `a`'s game
/// files, which are backed up first. Refused before anything is written while the game
/// runs (or without root), and for an account with no game folder (`UnknownAccount`:
/// there is nothing to restore into). If the restore fails, the push is not run. One
/// report: the restore's lines, then the push's. Without `restore`'s closing "Push to put
/// them in the game" line, which would be wrong here.
pub fn restore_to_game(fs: &dyn Fs, l: &Layout, a: &AccountId, set: &BackupSet, now: DateTime<Utc>) -> Result<Report, Refused> {
    check_closed(fs)?;
    if !crate::accounts::discover(fs, l).accounts.contains(a) {
        return Err(Refused::UnknownAccount(a.key()));
    }
    let mut rep = restore(fs, l, a, set, now)?;
    rep.lines.retain(|x| !matches!(x.subject, Some(Subject::Restored { .. })));
    if rep.op_failures() > 0 {
        return Ok(rep);
    }
    let pushed = push(fs, l, &PushSource::From(a.clone()), std::slice::from_ref(a), now)?;
    rep.lines.extend(pushed.lines);
    rep.failures += pushed.failures;
    rep.prune_failures += pushed.prune_failures;
    rep.record_failures += pushed.record_failures;
    Ok(rep)
}

/// [`restore`]'s reads, backups and writes.
fn restore_files(fs: &dyn Fs, l: &Layout, a: &AccountId, set: &BackupSet, now: DateTime<Utc>) -> Result<Report, Refused> {
    let dir = copy_dir_to_delete(l, a)?.ok_or_else(|| Refused::BadPath(l.current_copies(a)))?;
    check_set(l, a, set)?;
    let mut rep = Report::default();
    if !fs.root_ok() {
        rep.fail(NO_ROOT.into());
        return Ok(rep);
    }
    let label = current_label(a);
    let mut files = Vec::new();
    for (kind, src, _) in &set.files {
        match fs.read(src) {
            Ok(d) => files.push((*kind, src, d)),
            Err(e) => {
                rep.fail(format!("Could not read {}: {}; nothing restored", shown(src), why(&e)));
                return Ok(rep);
            }
        }
    }
    if !ensure_current(fs, l, a, &mut rep) {
        return Ok(rep);
    }
    // A copy that already holds the set's bytes is left alone: no backup, no write.
    files.retain(|(kind, _, data)| {
        let same = unchanged(fs, &dir.join(kind.file_name()), data);
        if same {
            rep.ok(format!("Unchanged: {} in {label}", kind.file_name()));
        }
        !same
    });
    if files.is_empty() {
        return Ok(rep);
    }
    let backup_dir = l.backup_dir_for(a);
    let dsts: Vec<PathBuf> = files.iter().map(|(k, _, _)| dir.join(k.file_name())).collect();
    let Some(bk) = backup_round(fs, &backup_dir, &dsts, now, 1, &mut rep) else { return Ok(rep) };
    let mut backups = Vec::new();
    for (kind, _, _) in &files {
        let name = kind.file_name().to_string();
        match crate::backup::backup_to(fs, &dir.join(&name), bk, now) {
            Ok(Some(crate::backup::Backed { path: to, made })) => {
                backups.push(to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                rep.lines.push(ReportLine::about(true, Subject::BackedUp { name, to, made }, &l.sync_dir));
            }
            Ok(None) => {}
            Err(e) => {
                rep.fail(format!("Could not back up {label}{name} ({}); nothing restored", why(&e)));
                return Ok(rep);
            }
        }
    }
    let mut done = Vec::new();
    for (kind, src, data) in &files {
        let name = kind.file_name().to_string();
        let dst = dir.join(&name);
        if let Err(e) = fs.write(&dst, data) {
            rep.fail(format!("Could not restore {name} to {label}: {}", why(&e)));
            let subject = Subject::RestoreStopped { account: a.clone(), file: name, done, backups };
            rep.lines.push(ReportLine::about(false, subject, &l.sync_dir));
            return Ok(rep);
        }
        let (from, to) = (End::File(src.to_path_buf()), End::Copy { account: a.clone(), path: dst });
        rep.lines.push(ReportLine::about(true, Subject::Copied { from, to }, &l.sync_dir));
        done.push(name);
    }
    if !done.is_empty() {
        let subject = Subject::Restored { account: a.clone(), files: done, at: set.at };
        rep.lines.push(ReportLine::about(true, subject, &l.sync_dir));
    }
    Ok(rep)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::accounts::tests::{a, bytes, c, cur_file, game_file, now, seed_current, seeded, SYNC};
    use crate::fs::MemFs;
    use crate::layout::{FileKind, Place};
    use crate::ops::tests::*;
    use std::io;
    use std::path::Path;

    // ---- Restore an account's copy from its backups (Task 12s) ----

    /// The instant a backup name's time `s` says: `YYYYmmdd_HHMMSS` (old: local time) or
    /// `YYYYmmdd_HHMMSSZ` (UTC).
    pub(crate) fn at(s: &str) -> DateTime<Utc> {
        crate::backup::parse_backup_name(&format!("entryswaps_{s}.dat")).unwrap().1
    }

    /// `a`'s backups of entryswaps.dat and preferences2.dat made at `ts`.
    pub(crate) fn put_set(fs: &MemFs, a: &AccountId, ts: &str, tag: &str) {
        for k in [FileKind::EntrySwaps, FileKind::Preferences2] {
            let stem = k.file_name().trim_end_matches(".dat");
            fs.put(&format!("{}{stem}_{ts}.dat", backups(a)), &bytes(tag, a, k));
        }
    }

    pub(crate) fn set_at(fs: &MemFs, l: &Layout, a: &AccountId, ts: &str) -> crate::backup::BackupSet {
        crate::backup::list_backups(fs, l, a).into_iter().find(|s| s.at == at(ts) && s.round == 1).expect("the set")
    }

    #[test]
    fn restore_writes_copy_and_backs_up_old() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        put_set(&fs, &a(), "20261201_120000", "bk");
        let set = set_at(&fs, &l, &a(), "20261201_120000");
        let rep = restore(&fs, &l, &a(), &set, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in [FileKind::EntrySwaps, FileKind::Preferences2] {
            assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("bk", &a(), k), "{k:?}");
        }
        // A file not in the set is left alone.
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwapsAlt)).unwrap(), bytes("cur", &a(), FileKind::EntrySwapsAlt));
        let texts: Vec<&str> = rep.lines.iter().map(|x| x.text.as_str()).collect();
        let key = a().key();
        assert_eq!(
            texts,
            vec![
                format!("backed up entryswaps.dat -> osrs_backups/{key}/entryswaps_20261203_100000Z.dat"),
                format!("backed up preferences2.dat -> osrs_backups/{key}/preferences2_20261203_100000Z.dat"),
                format!("osrs_backups/{key}/entryswaps_20261201_120000.dat -> current/{key}/entryswaps.dat"),
                format!("osrs_backups/{key}/preferences2_20261201_120000.dat -> current/{key}/preferences2.dat"),
                format!("{key}: restored entryswaps.dat, preferences2.dat from 2026-12-01 12:00:00 to current/{key}/. Push to put them in the game."),
            ]
        );
        let last = rep.lines.last().unwrap();
        assert_eq!(
            last.subject,
            Some(Subject::Restored { account: a(), files: vec!["entryswaps.dat".into(), "preferences2.dat".into()], at: at("20261201_120000") })
        );
        assert_eq!(
            rep.lines[0].subject,
            Some(Subject::BackedUp { name: "entryswaps.dat".into(), to: l.backup_dir_for(&a()).join("entryswaps_20261203_100000Z.dat"), made: true })
        );
        // The restored set's own files are untouched.
        assert_eq!(fs.get(&format!("{}entryswaps_20261201_120000.dat", backups(&a()))).unwrap(), bytes("bk", &a(), FileKind::EntrySwaps));
    }

    /// M6: restoring what the copy already holds backs up and writes nothing.
    #[test]
    fn restore_twice_makes_no_duplicate_backup() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        put_set(&fs, &a(), "20261201_120000", "bk");
        let set = set_at(&fs, &l, &a(), "20261201_120000");
        let rep = restore(&fs, &l, &a(), &set, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let before = snapshot(&fs);
        let later = now() + chrono::Duration::seconds(5);
        let rep = restore(&fs, &l, &a(), &set, later).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let key = a().key();
        for f in ["entryswaps.dat", "preferences2.dat"] {
            assert!(rep.lines.iter().any(|x| x.text == format!("Unchanged: {f} in current/{key}/")), "{:#?}", rep.lines);
        }
        let wrote = |x: &ReportLine| matches!(x.subject, Some(Subject::BackedUp { .. } | Subject::Copied { .. } | Subject::Restored { .. }));
        assert!(!rep.lines.iter().any(wrote), "{:#?}", rep.lines);
        assert_eq!(before, snapshot(&fs), "nothing written");
    }

    #[test]
    fn restore_backs_up_current_before_writing() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        put_set(&fs, &a(), "20261201_120000", "bk");
        let set = set_at(&fs, &l, &a(), "20261201_120000");
        restore(&fs, &l, &a(), &set, now()).unwrap();
        for k in [FileKind::EntrySwaps, FileKind::Preferences2] {
            let stem = k.file_name().trim_end_matches(".dat");
            let new_backup = format!("{}{stem}_20261203_100000Z.dat", backups(&a()));
            assert_eq!(fs.get(&new_backup).unwrap(), bytes("cur", &a(), k), "the old copy is kept");
            assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("bk", &a(), k), "the copy is restored");
        }
        // A file the copy didn't have needs no backup: a copy-less account gets its
        // folder made and no backups.
        let gone = AccountId::new(Place::U10, "42");
        put_set(&fs, &gone, "20261201_120000", "bk");
        let before = count_under(&fs, &backups(&gone));
        let rep = restore(&fs, &l, &gone, &set_at(&fs, &l, &gone, "20261201_120000"), now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(count_under(&fs, &backups(&gone)), before);
        assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::BackedUp { .. }))));
        assert_eq!(fs.get(&cur_file(&l, &gone, FileKind::EntrySwaps)).unwrap(), bytes("bk", &gone, FileKind::EntrySwaps));
    }

    #[test]
    fn restore_aborts_when_backup_fails() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        put_set(&fs, &a(), "20261201_120000", "bk");
        let set = set_at(&fs, &l, &a(), "20261201_120000");
        // The second file's backup fails (the first one's works).
        struct FailSecond(MemFs, std::cell::Cell<usize>);
        impl Fs for FailSecond {
            fn read(&self, p: &Path) -> io::Result<Vec<u8>> { self.0.read(p) }
            fn write(&self, p: &Path, d: &[u8]) -> io::Result<()> {
                if p.to_string_lossy().contains("osrs_backups") {
                    self.1.set(self.1.get() + 1);
                    if self.1.get() == 2 {
                        return Err(io::Error::other("disk full"));
                    }
                }
                self.0.write(p, d)
            }
            fn info(&self, p: &Path) -> io::Result<Option<crate::FileInfo>> { self.0.info(p) }
            fn is_dir(&self, p: &Path) -> io::Result<bool> { self.0.is_dir(p) }
            fn create_dir_all(&self, p: &Path) -> io::Result<()> { self.0.create_dir_all(p) }
            fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> { self.0.fix_app_perms(p) }
            fn game_running(&self) -> io::Result<bool> { self.0.game_running() }
            fn stop_game(&self) -> io::Result<()> { self.0.stop_game() }
            fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> { self.0.list_dir(p) }
            fn remove_dir_all(&self, p: &Path) -> io::Result<()> { self.0.remove_dir_all(p) }
        }
        let f = FailSecond(fs, std::cell::Cell::new(0));
        let rep = restore(&f, &l, &a(), &set, now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        let fail = rep.lines.iter().find(|x| !x.ok).unwrap();
        assert!(fail.text.contains("preferences2.dat") && fail.text.contains("nothing restored"), "{}", fail.text);
        for k in FileKind::ALL {
            assert_eq!(f.0.get(&cur_file(&l, &a(), k)).unwrap(), bytes("cur", &a(), k), "{k:?}: copy unchanged");
        }
        assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Restored { .. } | Subject::Copied { .. }))));
        // Every backup is blocked: nothing written either.
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        put_set(&fs, &a(), "20261201_120000", "bk");
        let before = snapshot(&fs);
        fs.fail_writes_under(&backups(&a()));
        let rep = restore(&fs, &l, &a(), &set, now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn restore_backup_name_never_clobbers_existing_backup() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        // The set being restored was made in this very second (now()).
        put_set(&fs, &a(), "20261203_100000Z", "bk");
        let set = set_at(&fs, &l, &a(), "20261203_100000Z");
        let rep = restore(&fs, &l, &a(), &set, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let dir = backups(&a());
        for k in [FileKind::EntrySwaps, FileKind::Preferences2] {
            let stem = k.file_name().trim_end_matches(".dat");
            assert_eq!(fs.get(&format!("{dir}{stem}_20261203_100000Z.dat")).unwrap(), bytes("bk", &a(), k), "the set is kept");
            assert_eq!(fs.get(&format!("{dir}{stem}_20261203_100000Z_2.dat")).unwrap(), bytes("cur", &a(), k), "a name of its own");
            assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("bk", &a(), k));
        }
        // The copy changed, then restored again in the same second: _3, still nothing
        // overwritten.
        seed_current(&fs, &l, "cur3");
        restore(&fs, &l, &a(), &set, now()).unwrap();
        assert_eq!(fs.get(&format!("{dir}entryswaps_20261203_100000Z_3.dat")).unwrap(), bytes("cur3", &a(), FileKind::EntrySwaps));
        assert_eq!(fs.get(&format!("{dir}entryswaps_20261203_100000Z_2.dat")).unwrap(), bytes("cur", &a(), FileKind::EntrySwaps));
    }

    #[test]
    fn restore_never_touches_game_folder() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        put_set(&fs, &a(), "20261201_120000", "bk");
        let set = set_at(&fs, &l, &a(), "20261201_120000");
        let game = |fs: &MemFs| snapshot(fs).into_iter().filter(|(p, _)| !p.starts_with(SYNC)).collect::<Vec<_>>();
        let before = game(&fs);
        // Not even with the game running: only the copy is written.
        fs.set_running(true);
        let rep = restore(&fs, &l, &a(), &set, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(game(&fs), before);
        // An account with no game folder gets none.
        let gone = AccountId::new(Place::U0, "42");
        put_set(&fs, &gone, "20261201_120000", "bk");
        restore(&fs, &l, &gone, &set_at(&fs, &l, &gone, "20261201_120000"), now()).unwrap();
        assert!(!fs.is_dir(&gone.base(&l).unwrap()).unwrap());
        assert_eq!(game(&fs), before);
    }

    #[test]
    fn restore_refuses_files_from_elsewhere() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        put_set(&fs, &a(), "20261201_120000", "bk");
        let good = set_at(&fs, &l, &a(), "20261201_120000");
        let before = snapshot(&fs);
        let with = |p: PathBuf| {
            let mut s = good.clone();
            s.files[0].1 = p;
            s
        };
        let other = l.backup_dir_for(&c()).join("entryswaps_20261201_120000.dat");
        let renamed = l.backup_dir_for(&a()).join("notes.dat");
        let wrong_kind = l.backup_dir_for(&a()).join("entryswapsalt_20261201_120000.dat");
        let wrong_time = l.backup_dir_for(&a()).join("entryswaps_20261202_120000.dat");
        let game = PathBuf::from(game_file(&l, &a(), FileKind::EntrySwaps));
        for bad in [other, renamed, wrong_kind, wrong_time, game] {
            assert_eq!(restore(&fs, &l, &a(), &with(bad.clone()), now()), Err(Refused::BadPath(bad.clone())), "{bad:?}");
        }
        let mut twice = good.clone();
        twice.files.push(good.files[0].clone());
        assert!(matches!(restore(&fs, &l, &a(), &twice, now()), Err(Refused::BadPath(_))));
        let mut empty = good.clone();
        empty.files.clear();
        assert!(matches!(restore(&fs, &l, &a(), &empty, now()), Err(Refused::BadPath(_))));
        assert_eq!(before, snapshot(&fs));
        // No root: said so, nothing written.
        fs.set_root(false);
        let rep = restore(&fs, &l, &a(), &good, now()).unwrap();
        assert_eq!(rep.lines.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), [NO_ROOT]);
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn restore_to_game_refuses_while_running() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        put_set(&fs, &a(), "20261201_120000Z", "bk");
        let set = set_at(&fs, &l, &a(), "20261201_120000Z");
        let before = snapshot(&fs);
        fs.set_running(true);
        assert_eq!(restore_to_game(&fs, &l, &a(), &set, now()), Err(Refused::GameRunning));
        assert_eq!(before, snapshot(&fs), "nothing under current/ or the game folder changed");
    }

    #[test]
    fn restore_to_game_writes_the_backup_into_the_game() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        put_set(&fs, &a(), "20261201_120000Z", "bk");
        let set = set_at(&fs, &l, &a(), "20261201_120000Z");
        let rep = restore_to_game(&fs, &l, &a(), &set, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("bk", &a(), FileKind::EntrySwaps));
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("bk", &a(), FileKind::EntrySwaps));
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("bk", &a(), FileKind::Preferences2));
        // The game files as they were before are backed up: the copy's in round 1, the
        // game's in the round after it.
        let dir = backups(&a());
        assert_eq!(fs.get(&format!("{dir}entryswaps_20261203_100000Z.dat")).unwrap(), bytes("cur", &a(), FileKind::EntrySwaps));
        assert_eq!(fs.get(&format!("{dir}entryswaps_20261203_100000Z_2.dat")).unwrap(), bytes("game", &a(), FileKind::EntrySwaps));
        // Restore then push: in that order in one report.
        let pos = |f: &dyn Fn(&ReportLine) -> bool| rep.lines.iter().position(f).unwrap();
        let restored = pos(&|x| matches!(x.subject, Some(Subject::Copied { .. })));
        let pushed = pos(&|x| x.text.contains("entryswaps_20261203_100000Z_2.dat"));
        assert!(restored < pushed, "{:#?}", rep.lines);
        // `restore`'s "Push to put them in the game" hint is wrong after a push: it is left out.
        assert!(!rep.lines.iter().any(|x| x.text.contains("Push") || matches!(x.subject, Some(Subject::Restored { .. }))), "{:#?}", rep.lines);
    }

    /// An account with backups but no game folder is refused before anything is written.
    #[test]
    fn restore_to_game_refuses_an_account_without_a_game_folder() {
        let (fs, l) = seeded();
        let gone = AccountId::new(Place::U10, "42");
        put_set(&fs, &gone, "20261201_120000Z", "bk");
        let set = set_at(&fs, &l, &gone, "20261201_120000Z");
        let before = snapshot(&fs);
        assert_eq!(restore_to_game(&fs, &l, &gone, &set, now()), Err(Refused::UnknownAccount(gone.key())));
        assert_eq!(before, snapshot(&fs), "nothing written, not even a copy");
    }

    #[test]
    fn restore_to_game_does_not_push_after_a_failed_restore() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        put_set(&fs, &a(), "20261201_120000Z", "bk");
        let set = set_at(&fs, &l, &a(), "20261201_120000Z");
        fs.fail_writes_under(&backups(&a()));
        let game = |fs: &MemFs| snapshot(fs).into_iter().filter(|(p, _)| !p.starts_with(SYNC)).collect::<Vec<_>>();
        let before = game(&fs);
        let rep = restore_to_game(&fs, &l, &a(), &set, now()).unwrap();
        assert!(rep.op_failures() > 0, "{:#?}", rep.lines);
        assert_eq!(game(&fs), before, "the game is untouched");
    }

    #[test]
    fn game_set_of_picks_round_one() {
        let (fs, l) = seeded();
        // A save's game files (round 1) and its copy (round 2), and another time's set.
        put_set(&fs, &a(), "20261201_120000Z", "game");
        put_set(&fs, &a(), "20261201_120000Z_2", "copy");
        put_set(&fs, &a(), "20261202_120000Z", "other");
        let sets = crate::backup::list_backups(&fs, &l, &a());
        let got = crate::backup::game_set_of(&sets, at("20261201_120000Z")).expect("the set");
        assert_eq!((got.at, got.round), (at("20261201_120000Z"), 1));
        assert_eq!(fs.get(&got.files[0].1.to_string_lossy().replace('\\', "/")).unwrap(), bytes("game", &a(), got.files[0].0));
        assert!(crate::backup::game_set_of(&sets, at("20261203_120000Z")).is_none());
    }

    /// A MemFs whose `n`th write into `current/` fails.
    pub(crate) struct FailCopyWrite(MemFs, std::cell::Cell<usize>, usize);
    impl Fs for FailCopyWrite {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> { self.0.read(p) }
        fn write(&self, p: &Path, d: &[u8]) -> io::Result<()> {
            if p.to_string_lossy().replace('\\', "/").contains("/current/") {
                self.1.set(self.1.get() + 1);
                if self.1.get() == self.2 {
                    return Err(io::Error::other("disk full"));
                }
            }
            self.0.write(p, d)
        }
        fn info(&self, p: &Path) -> io::Result<Option<crate::FileInfo>> { self.0.info(p) }
        fn is_dir(&self, p: &Path) -> io::Result<bool> { self.0.is_dir(p) }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> { self.0.create_dir_all(p) }
        fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> { self.0.fix_app_perms(p) }
        fn game_running(&self) -> io::Result<bool> { self.0.game_running() }
        fn stop_game(&self) -> io::Result<()> { self.0.stop_game() }
        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> { self.0.list_dir(p) }
        fn remove_dir_all(&self, p: &Path) -> io::Result<()> { self.0.remove_dir_all(p) }
    }

    #[test]
    fn restore_stops_at_first_write_failure() {
        let key = a().key();
        let bk = |stem: &str| format!("{stem}_20261203_100000Z.dat");
        for (fail, done, stopped) in [(1, vec![], "entryswaps.dat"), (2, vec!["entryswaps.dat"], "entryswapsalt.dat")] {
            let (fs, l) = seeded();
            seed_current(&fs, &l, "cur");
            for k in FileKind::ALL {
                let stem = k.file_name().trim_end_matches(".dat");
                fs.put(&format!("{}{stem}_20261201_120000.dat", backups(&a())), &bytes("bk", &a(), k));
            }
            let set = set_at(&fs, &l, &a(), "20261201_120000");
            assert_eq!(set.files.len(), 3);
            let f = FailCopyWrite(fs, std::cell::Cell::new(0), fail);
            let rep = restore(&f, &l, &a(), &set, now()).unwrap();
            assert!(rep.failures >= 1, "the run failed: {:#?}", rep.lines);
            // Stopped: the failed file and every later one keep the old copy.
            for (i, k) in FileKind::ALL.iter().enumerate() {
                let want = if i + 1 < fail { bytes("bk", &a(), *k) } else { bytes("cur", &a(), *k) };
                assert_eq!(f.0.get(&cur_file(&l, &a(), *k)).unwrap(), want, "{fail}: {k:?}");
            }
            let last = rep.lines.last().unwrap();
            assert!(!last.ok);
            assert!(last.text.starts_with(&format!("{key}: restore stopped at {stopped}")), "{}", last.text);
            let names = [bk("entryswaps"), bk("entryswapsalt"), bk("preferences2")];
            let Some(Subject::RestoreStopped { account, file, done: written, backups: made }) = &last.subject else { panic!("{last:?}") };
            assert_eq!((account, file.as_str(), written, made.as_slice()), (&a(), stopped, &done.iter().map(|d| d.to_string()).collect::<Vec<_>>(), &names[..]));
            assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Restored { .. }))));
            // The backups it names hold the old copy.
            assert_eq!(f.0.get(&format!("{}{}", backups(&a()), bk("preferences2"))).unwrap(), bytes("cur", &a(), FileKind::Preferences2));
        }
    }
}
