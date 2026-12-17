//! Accounts removed from the app (reversible): the `removed_account` lines of the
//! settings file (`settings`), one account key each. Pull, Push and the status leave them
//! out; nothing of theirs is deleted. The file lives in the sync folder, so the choice
//! survives a reinstall.
//!
//! Adding or taking out one account ([`set_removed`]) writes the list with its keys
//! sorted, then every value that isn't an account key (a newer format's) as it was, in
//! order: the file is shared between the phone and the PC.
//!
//! [`remove`] and [`bring_back`] are the Accounts screen's "Remove from list" and "Bring back".

use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;

use crate::fs::Fs;
use crate::layout::{AccountId, Layout};
use crate::report::{why, Refused, Report, ReportLine, Subject};
use crate::retention::{self, Backup, Keep, Scope};
use crate::settings::{self, Doc};

/// The settings key of a removed account (one line each).
pub const KEY: &str = "removed_account";

/// The removed accounts. None when the list is empty or no sync folder is known (the
/// desktop before one is chosen); values that aren't account keys are ignored. A
/// settings file that can't be read is an error, never "none": only a file that is not
/// there counts as no list.
pub fn try_read(fs: &dyn Fs, l: &Layout) -> io::Result<BTreeSet<AccountId>> {
    settings::read(fs, l).map(|d| split(&d).0)
}

/// The removed accounts in `d`, and its other values of the key, in order.
fn split(d: &Doc) -> (BTreeSet<AccountId>, Vec<String>) {
    let (mut keys, mut other) = (BTreeSet::new(), Vec::new());
    for v in d.values(KEY) {
        match AccountId::from_key(v) {
            Some(a) => {
                keys.insert(a);
            }
            None => other.push(v.to_string()),
        }
    }
    (keys, other)
}

/// The removed accounts; none if the file is missing or can't be read.
pub fn read(fs: &dyn Fs, l: &Layout) -> BTreeSet<AccountId> {
    try_read(fs, l).unwrap_or_default()
}

/// The list's values: the keys of `set` sorted, then `other`.
fn values(set: &BTreeSet<AccountId>, other: &[String]) -> Vec<String> {
    let mut keys: Vec<String> = set.iter().map(AccountId::key).collect();
    keys.sort();
    keys.into_iter().chain(other.iter().cloned()).collect()
}

/// Writes `set` as the removed accounts (their keys sorted), and nothing else of the
/// list. Refused without a sync folder.
pub fn write(fs: &dyn Fs, l: &Layout, set: &BTreeSet<AccountId>) -> io::Result<()> {
    settings::update(fs, l, |d| d.set(KEY, &values(set, &[]))).map(|_| ())
}

/// Adds (`removed`) or takes out `a` in the list, keeping the others, and the values
/// that aren't account keys after them. Refused, with the file as it was, if it can't be
/// read or written.
pub fn set_removed(fs: &dyn Fs, l: &Layout, a: &AccountId, removed: bool) -> io::Result<()> {
    settings::update(fs, l, |d| {
        let (mut set, other) = split(d);
        if removed {
            set.insert(a.clone());
        } else {
            set.remove(a);
        }
        d.set(KEY, &values(&set, &other));
    })
    .map(|_| ())
}

/// Removes `a` from the app: adds it to the removed list and nothing else (no file
/// of its own is deleted). If the list can't be read or written, a failed line says so
/// and nothing changes. Refused without root (`NoRoot`).
pub fn remove(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Result<Report, Refused> {
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    let mut r = Report::default();
    if let Err(e) = set_removed(fs, l, a, true) {
        r.fail(unwritten(&e));
    } else {
        r.lines.push(ReportLine::about(true, Subject::Removed { account: a.clone() }, &l.sync_dir));
    }
    Ok(r)
}

/// What bringing back a removed account came to.
#[derive(Debug)]
pub enum BringBack {
    /// "Keep backups" is `keep`, which would delete `doomed`, backups of the account's
    /// own: ask first. Nothing was changed. Confirmed, call [`bring_back`] again with
    /// their paths.
    Ask { keep: Keep, doomed: Vec<Backup> },
    /// It ran: the account is back (with the backups pruned, if any), or a failed line
    /// says why it stays removed.
    Done(Report),
}

/// Brings back the removed account `a`: takes it out of the removed list, then
/// keeps "Keep backups" for its backups, which it was left out of while removed.
///
/// The setting is read strictly ([`retention::try_read`]): one that can't be read or
/// says nothing valid is no reason to skip the confirm (the next run might read it and
/// prune), so `a` stays removed and a failed line says why. Unconfirmed (`confirmed`
/// `None`), the account's backups are checked first: if the setting would delete some,
/// it [`BringBack::Ask`]s, and a check that fails leaves `a` removed too. Confirmed, it
/// deletes only those of `confirmed` (what the confirm showed) that the setting still
/// deletes now. Refused without root (`NoRoot`), with nothing changed.
pub fn bring_back(fs: &dyn Fs, l: &Layout, a: &AccountId, confirmed: Option<&[PathBuf]>) -> Result<BringBack, Refused> {
    let mut r = Report::default();
    let still_removed = |why: String| {
        let mut r = Report::default();
        r.fail_about(Subject::StillRemoved { account: a.clone(), why }, &l.sync_dir);
        Ok(BringBack::Done(r))
    };
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    let keep = match retention::try_read(fs, l) {
        Ok(keep) => keep,
        Err(e) => return still_removed(format!("Could not read {}: {e}", settings::FILE)),
    };
    if confirmed.is_none() {
        match retention::preview_in(fs, l, keep, Scope::Account(a)) {
            Ok(doomed) if doomed.is_empty() => {}
            Ok(doomed) => return Ok(BringBack::Ask { keep, doomed }),
            Err(e) => return still_removed(e),
        }
    }
    if let Err(e) = set_removed(fs, l, a, false) {
        r.fail(unwritten(&e));
        return Ok(BringBack::Done(r));
    }
    r.lines.push(ReportLine::about(true, Subject::BroughtBack { account: a.clone() }, &l.sync_dir));
    retention::delete_listed(fs, l, keep, Scope::Account(a), confirmed.unwrap_or_default(), &mut r);
    Ok(BringBack::Done(r))
}

/// The line for a removed list that couldn't be read: "Could not read settings.txt:
/// <why>".
pub fn unread(e: &io::Error) -> String {
    format!("Could not read {}: {}", settings::FILE, why(e))
}

/// The failed line of a removed list that couldn't be read or written.
fn unwritten(e: &io::Error) -> String {
    format!("Could not write {}: {e}", settings::FILE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::tests::{a, b, c, layout, norm, pc_a};
    use crate::fs::MemFs;

    fn path(l: &Layout) -> String {
        norm(&l.sync_dir.join(settings::FILE))
    }

    /// The settings file holding `lines` (each a removed account's value).
    fn put_list(fs: &MemFs, l: &Layout, lines: &[&str]) {
        fs.put(&path(l), lines.iter().map(|v| format!("{KEY}={v}\n")).collect::<String>().as_bytes());
    }

    /// The list's values as written.
    fn listed(fs: &MemFs, l: &Layout) -> Vec<String> {
        Doc::parse(&String::from_utf8(fs.get(&path(l)).unwrap()).unwrap()).values(KEY).into_iter().map(str::to_string).collect()
    }

    /// A list that can't be read says why as every report line does: a phone that didn't
    /// answer in time says so plainly.
    #[test]
    fn unread_says_why_plainly() {
        let e = io::Error::new(io::ErrorKind::TimedOut, "su did not answer within 30 s");
        assert_eq!(unread(&e), "Could not read settings.txt: root access did not answer in time; tap Check again");
        let e = io::Error::new(io::ErrorKind::PermissionDenied, "blocked");
        assert_eq!(unread(&e), "Could not read settings.txt: blocked");
    }

    #[test]
    fn removed_round_trip_ignores_junk() {
        let fs = MemFs::new();
        let l = layout();
        assert!(read(&fs, &l).is_empty(), "a missing file: none removed");
        let (ck, bk) = (c().key(), b().key());
        put_list(&fs, &l, &["junk", &ck, &format!("  {bk}  "), "u1-12", "u0-"]);
        assert_eq!(read(&fs, &l), BTreeSet::from([b(), c()]));
        // Written back sorted by key, one per line; the junk is dropped.
        let set = BTreeSet::from([pc_a(), c(), a()]);
        write(&fs, &l, &set).unwrap();
        let mut keys = [a().key(), c().key(), pc_a().key()];
        keys.sort();
        assert_eq!(listed(&fs, &l), keys);
        assert_eq!(read(&fs, &l), set);
        // Adding and taking out one keeps the rest.
        set_removed(&fs, &l, &b(), true).unwrap();
        set_removed(&fs, &l, &c(), false).unwrap();
        assert_eq!(read(&fs, &l), BTreeSet::from([a(), b(), pc_a()]));
        // None left: no line.
        write(&fs, &l, &BTreeSet::new()).unwrap();
        assert!(listed(&fs, &l).is_empty());
        assert!(read(&fs, &l).is_empty());
    }

    /// Values that aren't account keys (a newer build's) are kept, as they are and in
    /// order, after the keys: the file is shared with other installs.
    #[test]
    fn set_removed_keeps_values_it_cannot_read() {
        let fs = MemFs::new();
        let l = layout();
        put_list(&fs, &l, &["u0-1", "zz-new-place-9", "x y"]);
        set_removed(&fs, &l, &c(), true).unwrap();
        let mut keys = ["u0-1".to_string(), c().key()];
        keys.sort();
        assert_eq!(listed(&fs, &l), [keys[0].as_str(), &keys[1], "zz-new-place-9", "x y"]);
        set_removed(&fs, &l, &AccountId::from_key("u0-1").unwrap(), false).unwrap();
        assert_eq!(listed(&fs, &l), [c().key().as_str(), "zz-new-place-9", "x y"]);
    }

    /// A file saved by an editor that writes a UTF-8 byte order mark keeps its first line.
    #[test]
    fn removed_ignores_a_bom() {
        let fs = MemFs::new();
        let l = layout();
        fs.put(&path(&l), format!("\u{feff}{KEY}={}\r\n{KEY}={}\r\n", a().key(), b().key()).as_bytes());
        assert_eq!(read(&fs, &l), BTreeSet::from([a(), b()]));
    }

    #[test]
    fn write_fails_and_changes_nothing() {
        let fs = MemFs::new();
        let l = layout();
        put_list(&fs, &l, &[&a().key()]);
        fs.fail_writes_under(&norm(&l.sync_dir));
        assert!(set_removed(&fs, &l, &b(), true).is_err());
        assert_eq!(read(&fs, &l), BTreeSet::from([a()]));
        // No sync folder known: none removed, and nothing can be written.
        let mut none = layout();
        none.sync_dir = PathBuf::new();
        assert!(read(&fs, &none).is_empty());
        assert!(write(&fs, &none, &BTreeSet::from([a()])).is_err());
    }

    /// A read that fails (root refused, say) is not a missing file: the removed set is
    /// unknown, so nothing is written over it.
    #[test]
    fn failed_read_is_not_missing() {
        let fs = MemFs::new();
        let l = layout();
        put_list(&fs, &l, &[&a().key()]);
        let before = fs.get(&path(&l)).unwrap();
        // As under su: the stat fails too, and that is an error, not a missing file.
        fs.fail_reads_under(&norm(&l.sync_dir));
        assert!(fs.info(&l.sync_dir.join(settings::FILE)).is_err());
        assert!(try_read(&fs, &l).is_err());
        assert!(set_removed(&fs, &l, &b(), true).is_err());
        assert!(set_removed(&fs, &l, &a(), false).is_err());
        assert_eq!(fs.get(&path(&l)).unwrap(), before, "not written");
    }

    /// `n` backups of `acct`'s entryswaps.dat, one a day from 1 November 2026, put in `fs`.
    fn seed(fs: &MemFs, l: &Layout, acct: &AccountId, n: u32) -> Vec<PathBuf> {
        (1..=n)
            .map(|d| {
                let p = l.backup_dir_for(acct).join(format!("entryswaps_202611{d:02}_100000Z.dat"));
                fs.put(&norm(&p), format!("{d}").as_bytes());
                p
            })
            .collect()
    }

    fn kept(fs: &MemFs, paths: &[PathBuf]) -> usize {
        paths.iter().filter(|p| fs.get(&norm(p)).is_some()).count()
    }

    /// "Keep backups" saved as `text` in the settings file, the other settings kept.
    fn put_setting(fs: &MemFs, l: &Layout, text: &str) {
        settings::update(fs, l, |d| d.set(retention::KEY, &[text.trim()])).unwrap();
    }

    /// Each line as shown with `X` for the account.
    fn shown(r: &Report, l: &Layout) -> Vec<String> {
        r.lines.iter().map(|x| x.subject.as_ref().map_or(x.text.clone(), |s| s.text(&l.sync_dir, &|_| "X".into()))).collect()
    }

    fn done(b: Result<BringBack, Refused>) -> Report {
        match b.unwrap() {
            BringBack::Done(r) => r,
            BringBack::Ask { doomed, .. } => panic!("asked about {doomed:?}"),
        }
    }

    /// A removed account in a sync folder that keeps the last 5, with 9 backups of its own
    /// and 9 of another account.
    fn removed_with_backups() -> (MemFs, Layout, Vec<PathBuf>, Vec<PathBuf>) {
        let fs = MemFs::new();
        let l = layout();
        let own = seed(&fs, &l, &b(), 9);
        let other = seed(&fs, &l, &a(), 9);
        set_removed(&fs, &l, &b(), true).unwrap();
        put_setting(&fs, &l, "last 5\n");
        (fs, l, own, other)
    }

    /// Remove writes only the removed list, and says nothing was deleted.
    #[test]
    fn remove_lists_the_account_and_deletes_nothing() {
        let fs = MemFs::new();
        let l = layout();
        let own = seed(&fs, &l, &b(), 9);
        put_setting(&fs, &l, "last 5\n");
        let r = remove(&fs, &l, &b()).unwrap();
        assert_eq!(shown(&r, &l), ["X is removed. Nothing was deleted."]);
        assert_eq!(r.failures, 0);
        assert_eq!(read(&fs, &l), BTreeSet::from([b()]));
        assert_eq!(kept(&fs, &own), 9);
        // A list that can't be written: a failed line, nothing removed.
        fs.fail_writes_under(&norm(&l.sync_dir));
        let r = remove(&fs, &l, &a()).unwrap();
        assert_eq!(r.failures, 1);
        assert!(shown(&r, &l)[0].starts_with("Could not write settings.txt: "), "{:?}", shown(&r, &l));
        assert_eq!(read(&fs, &l), BTreeSet::from([b()]));
    }

    /// Without root, Remove and Bring back write nothing and are refused (`NoRoot`).
    #[test]
    fn no_root_is_refused() {
        let (fs, l, own, _) = removed_with_backups();
        fs.set_root(false);
        assert_eq!(remove(&fs, &l, &a()), Err(Refused::NoRoot));
        assert!(matches!(bring_back(&fs, &l, &b(), None), Err(Refused::NoRoot)));
        assert!(matches!(bring_back(&fs, &l, &b(), Some(&own)), Err(Refused::NoRoot)));
        fs.set_root(true);
        assert_eq!(read(&fs, &l), BTreeSet::from([b()]));
        assert_eq!(kept(&fs, &own), 9);
    }

    /// Bringing back reads the setting strictly, before the confirm and at it: a setting
    /// that can't be read or says nothing valid is no "Forever" (the next run might read
    /// it and prune unasked). The account stays removed, with every backup.
    #[test]
    fn bring_back_reads_the_setting_strictly() {
        let (fs, l, own, _) = removed_with_backups();
        put_setting(&fs, &l, "last 3\n");
        let garbled = "Could not read settings.txt: it doesn't say \"forever\" or \"last <number>\" (5 or more); X is still removed";
        for confirmed in [None, Some(&own[..4])] {
            let r = done(bring_back(&fs, &l, &b(), confirmed));
            assert_eq!((shown(&r, &l), r.failures), (vec![garbled.to_string()], 1));
        }
        put_setting(&fs, &l, "last 5\n");
        fs.fail_reads_under(&norm(&l.sync_dir.join(settings::FILE)));
        let r = done(bring_back(&fs, &l, &b(), None));
        assert_eq!(shown(&r, &l), ["Could not read settings.txt: MemFs: reads blocked; X is still removed"]);
        fs.clear_failures();
        assert_eq!(try_read(&fs, &l).unwrap(), BTreeSet::from([b()]), "still removed");
        assert_eq!(kept(&fs, &own), 9);
    }

    /// A failed check of the account's backups never brings it back unasked (to be
    /// pruned by the next run).
    #[test]
    fn a_failed_check_stays_removed() {
        let (fs, l, own, _) = removed_with_backups();
        fs.fail_reads_under(&norm(&l.backup_dir_for(&b())));
        let r = done(bring_back(&fs, &l, &b(), None));
        assert_eq!(shown(&r, &l), ["Could not read the backups: MemFs: listing blocked; X is still removed"]);
        assert_eq!(r.failures, 1);
        assert_eq!(try_read(&fs, &l).unwrap(), BTreeSet::from([b()]), "still removed");
        assert_eq!(kept(&fs, &own), 9);
    }

    /// Under "The last N" bringing back asks first about the account's own backups that
    /// N would delete; the confirm deletes only what it showed, of that account only.
    /// Under Forever it comes back at once, nothing deleted.
    #[test]
    fn the_confirm_deletes_only_what_it_showed() {
        let (fs, l, own, other) = removed_with_backups();
        let Ok(BringBack::Ask { keep, doomed }) = bring_back(&fs, &l, &b(), None) else { panic!("no ask") };
        assert_eq!(keep, Keep::Last(5));
        let mut asked: Vec<PathBuf> = doomed.into_iter().map(|d| d.path).collect();
        asked.sort();
        assert_eq!(asked, own[..4], "the 4 oldest, its own only");
        assert_eq!(try_read(&fs, &l).unwrap(), BTreeSet::from([b()]), "asking writes nothing");
        assert_eq!(kept(&fs, &own), 9);
        // Shown only 3 of them (a backup came after the confirm): those 3 go.
        let r = done(bring_back(&fs, &l, &b(), Some(&asked[1..])));
        assert_eq!(shown(&r, &l)[0], "X is back.");
        assert!(shown(&r, &l)[1].starts_with("X: deleted 3 old backups of entryswaps.dat, "), "{:?}", shown(&r, &l));
        assert_eq!(r.failures, 0);
        assert!(try_read(&fs, &l).unwrap().is_empty(), "back");
        assert!(fs.get(&norm(&asked[0])).is_some(), "not shown: kept");
        assert_eq!((kept(&fs, &own), kept(&fs, &other)), (6, 9));
        // Forever: back at once, nothing deleted.
        set_removed(&fs, &l, &b(), true).unwrap();
        put_setting(&fs, &l, "forever\n");
        let r = done(bring_back(&fs, &l, &b(), None));
        assert_eq!(shown(&r, &l), ["X is back."]);
        assert!(try_read(&fs, &l).unwrap().is_empty());
        assert_eq!(kept(&fs, &own), 6);
    }
}
