use crate::accounts::discover;
use crate::fs::Fs;
use crate::layout::{is_account_id, AccountId, Layout};
use crate::ops::{current_label, ensure_closed};
use crate::report::{shown, why, Refused, Report, ReportLine, Subject};
use std::path::{Path, PathBuf};

/// Whether `root` is a folder path without `.` or `..` names (and not empty).
fn plain_root(root: &Path) -> bool {
    let s = root.to_string_lossy().replace('\\', "/");
    !s.is_empty() && !s.split('/').any(|n| n == "." || n == "..")
}

/// `a`'s game folder, `users/<id>/`, if `l` has that place; refused unless it is exactly
/// `<users root>/<decimal id>`.
fn game_dir_to_delete(l: &Layout, a: &AccountId) -> Result<Option<PathBuf>, Refused> {
    let Some(root) = l.users_root(a.place) else { return Ok(None) };
    let dir = root.join(&a.id);
    let exact = dir.parent() == Some(root) && dir.file_name() == Some(a.id.as_ref());
    if !is_account_id(&a.id) || !plain_root(root) || !exact {
        return Err(Refused::BadPath(dir));
    }
    Ok(Some(dir))
}

/// `a`'s folder `dir` in the sync folder (`current/<key>` or `osrs_backups/<key>`), if a
/// sync folder is set; refused unless it is exactly `<sync folder>/<parent>/<key>` with a
/// valid key (never the parent itself).
fn sync_dir_to_delete(l: &Layout, a: &AccountId, parent: &Path, dir: PathBuf) -> Result<Option<PathBuf>, Refused> {
    if !l.has_sync_dir() {
        return Ok(None);
    }
    let key = a.key();
    let exact = dir.parent() == Some(parent)
        && parent.parent() == Some(l.sync_dir.as_path())
        && dir.file_name() == Some(key.as_ref())
        && AccountId::from_key(&key).as_ref() == Some(a);
    if !plain_root(&l.sync_dir) || !exact {
        return Err(Refused::BadPath(dir));
    }
    Ok(Some(dir))
}

/// `a`'s working copies, `current/<key>/`; see [`sync_dir_to_delete`].
pub(crate) fn copy_dir_to_delete(l: &Layout, a: &AccountId) -> Result<Option<PathBuf>, Refused> {
    sync_dir_to_delete(l, a, &l.current_dir(), l.current_copies(a))
}

/// `a`'s backups, `osrs_backups/<key>/`; see [`sync_dir_to_delete`].
fn backups_dir_to_delete(l: &Layout, a: &AccountId) -> Result<Option<PathBuf>, Refused> {
    sync_dir_to_delete(l, a, &l.backups_root(), l.backup_dir_for(a))
}

/// Which of an account's folders a delete may remove: what the user confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeleteParts {
    /// The game folder, `users/<id>/`.
    pub game: bool,
    /// The working copies, `current/<key>/`.
    pub copy: bool,
    /// The backups, `osrs_backups/<key>/`.
    pub backups: bool,
}

#[cfg(any(test, feature = "testing"))]
impl DeleteParts {
    pub const ALL: DeleteParts = DeleteParts { game: true, copy: true, backups: true };
    pub const BOTH: DeleteParts = DeleteParts { game: true, copy: true, backups: false };
    pub const GAME: DeleteParts = DeleteParts { game: true, copy: false, backups: false };
    pub const COPY: DeleteParts = DeleteParts { game: false, copy: true, backups: false };
}

/// `a`'s folders among `parts` (game folder, copy, backups), each checked to be exactly
/// one of an account's folders (see the `*_to_delete` functions); `None` for a part not
/// asked for, or (copy and backups) without a sync folder. A game folder asked for on a
/// machine without that place is `NoPcClient`.
fn folders_to_delete(l: &Layout, a: &AccountId, parts: DeleteParts) -> Result<[Option<PathBuf>; 3], Refused> {
    let game = if parts.game { Some(game_dir_to_delete(l, a)?.ok_or(Refused::NoPcClient)?) } else { None };
    let copy = if parts.copy { copy_dir_to_delete(l, a)? } else { None };
    let backups = if parts.backups { backups_dir_to_delete(l, a)? } else { None };
    Ok([game, copy, backups])
}

/// Which of `folders` (see [`folders_to_delete`]) are there: the game folder if `a` is a
/// discovered account, the others if they are folders. A check that fails is an error
/// (what couldn't be checked, and why), never "not there": a part wrongly skipped would
/// leave the account half deleted.
fn existing(fs: &dyn Fs, l: &Layout, a: &AccountId, [game, copy, backups]: [Option<PathBuf>; 3]) -> Result<[Option<PathBuf>; 3], String> {
    let game = match game {
        Some(g) => {
            let d = discover(fs, l);
            match d.failed.iter().find(|(p, _)| *p == a.place) {
                Some((place, e)) => return Err(format!("Could not read the accounts on {}: {e}", place.label())),
                None => d.accounts.contains(a).then_some(g),
            }
        }
        None => None,
    };
    let there = |dir: Option<PathBuf>| match dir {
        Some(d) => match fs.is_dir(&d) {
            Ok(true) => Ok(Some(d)),
            Ok(false) => Ok(None),
            Err(e) => Err(format!("Could not check {}: {}", shown(&d), why(&e))),
        },
        None => Ok(None),
    };
    Ok([game, there(copy)?, there(backups)?])
}

/// What deleting an account would remove, found afresh by [`delete_plan`]: each of its
/// folders that is there. The delete dialog lists these, and a confirm deletes exactly
/// these ([`DeletePlan::parts`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletePlan {
    pub account: AccountId,
    /// Its game folder, `users/<id>/`.
    pub game: Option<PathBuf>,
    /// Its working copies, `current/<key>/`.
    pub copy: Option<PathBuf>,
    /// Its backups, `osrs_backups/<key>/`.
    pub backups: Option<PathBuf>,
    /// It is in the removed list (`removed`), which the delete takes it out of.
    pub listed: bool,
}

impl DeletePlan {
    /// The parts to hand [`delete_account`]: the folders listed.
    pub fn parts(&self) -> DeleteParts {
        DeleteParts { game: self.game.is_some(), copy: self.copy.is_some(), backups: self.backups.is_some() }
    }

    /// Nothing to delete: no folder and no removed line.
    pub fn is_empty(&self) -> bool {
        self.parts() == DeleteParts { game: false, copy: false, backups: false } && !self.listed
    }
}

/// The folders of `a` a delete would remove (see [`DeletePlan`]): its game folder, if it is
/// on this machine (`phone`: this is the phone, else the PC) and discovered; its copy and
/// its backups, if they are there. Refused as [`delete_account`] is for a folder that isn't
/// exactly an account's, and without root.
pub fn delete_plan(fs: &dyn Fs, l: &Layout, a: &AccountId, phone: bool) -> Result<DeletePlan, Refused> {
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    let here = a.place.is_phone() == phone && l.users_root(a.place).is_some();
    let folders = folders_to_delete(l, a, DeleteParts { game: here, copy: true, backups: true })?;
    let [game, copy, backups] = existing(fs, l, a, folders).map_err(Refused::CheckFailed)?;
    let listed = crate::removed::try_read(fs, l)
        .map_err(|e| Refused::CheckFailed(crate::removed::unread(&e)))?
        .contains(a);
    Ok(DeletePlan { account: a.clone(), game, copy, backups, listed })
}

/// Deletes, for good, the parts of `a` the user confirmed: its game folder
/// (`users/<id>/`), its working copies (`current/<key>/`) and its backups
/// (`osrs_backups/<key>/`), and everything in them. Only those: a part that appeared since
/// is left alone, and a confirmed part that is gone by now is skipped and reported as not
/// found. Once every confirmed part is gone, `a`'s line in the removed list (if it
/// has one) is taken out too. The report's `Subject::Deleted` says what was removed.
///
/// Refused, with nothing deleted, without root (`NoRoot`); when a confirmed folder is not exactly `<users
/// root>/<decimal id>`, `<sync folder>/current/<key>` or `<sync folder>/osrs_backups/<key>`;
/// while the game runs (on the PC, the PC client) when the game folder is confirmed; or
/// when no confirmed part exists and `a` has no removed line (`UnknownAccount`, or
/// `NoPcClient` for a game folder on a machine without the PC client). The parts go in
/// that order, game folder first; if one fails, the rest (and the removed line) are kept.
/// Whether the account is open in the editor is the editor's check.
pub fn delete_account(fs: &dyn Fs, l: &Layout, a: &AccountId, parts: DeleteParts) -> Result<Report, Refused> {
    // Without root nothing can be checked (on the phone, nothing at all).
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    // The same rules as `delete_plan`, for the parts confirmed.
    let folders = folders_to_delete(l, a, parts)?;
    if folders[0].is_some() {
        ensure_closed(fs)?;
    }
    let mut rep = Report::default();
    let [game, copy, backups] = match existing(fs, l, a, folders.clone()) {
        Ok(found) => found,
        Err(e) => {
            // Nothing is deleted, and the removed line stays.
            rep.fail(format!("{e}; nothing was deleted"));
            return Ok(rep);
        }
    };
    let (game, copy, backups) = (game.as_ref(), copy.as_ref(), backups.as_ref());
    let game_dir = &folders[0];
    // Whether `a` is in the removed list (an error if that can't be read).
    let listed = crate::removed::try_read(fs, l).map(|set| set.contains(a));
    if game.is_none() && copy.is_none() && backups.is_none() && !matches!(listed, Ok(true)) {
        return Err(Refused::UnknownAccount(a.key()));
    }
    let not_found = |what: String, rep: &mut Report| rep.ok(format!("{}: {what} not found, skipped", a.key()));
    if game_dir.is_some() && game.is_none() {
        not_found(format!("users/{}/", a.id), &mut rep);
    }
    if parts.copy && copy.is_none() {
        not_found(current_label(a), &mut rep);
    }
    if parts.backups && backups.is_none() {
        not_found(format!("osrs_backups/{}/", a.key()), &mut rep);
    }
    let remove = |dir: &Path, rep: &mut Report| match fs.remove_dir_all(dir) {
        Ok(()) => match fs.is_dir(dir) {
            Ok(false) => true,
            Ok(true) => {
                rep.fail(format!("Could not delete {}: it is still there", shown(dir)));
                false
            }
            Err(e) => {
                rep.fail(format!("Could not check that {} is gone: {}", shown(dir), why(&e)));
                false
            }
        },
        Err(e) => {
            rep.fail(format!("Could not delete {}: {}", shown(dir), why(&e)));
            false
        }
    };
    // In order; the first that fails stops the rest.
    let mut gone = [false; 3];
    let mut failed = false;
    for (i, dir) in [game, copy, backups].into_iter().enumerate() {
        let Some(dir) = dir else { continue };
        if !remove(dir, &mut rep) {
            failed = true;
            break;
        }
        gone[i] = true;
    }
    let [game_gone, copy_gone, backups_gone] = gone;
    let unlisted = !failed
        && match listed {
            Ok(true) => match crate::removed::set_removed(fs, l, a, false) {
                Ok(()) => true,
                Err(e) => {
                    rep.fail(format!("Could not take {} out of the removed accounts in {}: {}", a.key(), crate::settings::FILE, why(&e)));
                    false
                }
            },
            Ok(false) => false,
            // Whether it had a line is unknown: say so, write nothing.
            Err(_) => {
                rep.ok(format!("Couldn't check {}; if {} is listed under Removed accounts, delete again.", crate::settings::FILE, a.key()));
                false
            }
        };
    if game_gone || copy_gone || backups_gone || unlisted {
        let subject = Subject::Deleted { account: a.clone(), game: game_gone, copy: copy_gone, backups: backups_gone, unlisted };
        rep.lines.insert(0, ReportLine::about(true, subject, &l.sync_dir));
    }
    Ok(rep)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::accounts::tests::{a, b, bytes, c, cur_file, game_file, norm, pc_a, seed_current, seeded};
    use crate::fs::MemFs;
    use crate::layout::{FileKind, Place};
    use crate::ops::tests::*;

    /// `seeded` plus working copies, backups, and more in `a`'s game folder than the
    /// three files (a sub-folder too).
    pub(crate) fn seeded_for_delete() -> (MemFs, Layout) {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        for acct in [a(), pc_a()] {
            fs.put(&format!("{}2026-12-01_12-00-00Z/entryswaps.dat", backups(&acct)), b"bk");
        }
        let base = norm(&a().base(&l).unwrap());
        fs.put(&format!("{base}/other.dat"), b"o");
        fs.put(&format!("{base}/sub/deep.dat"), b"d");
        (fs, l)
    }

    pub(crate) fn under(fs: &MemFs, dir: &str) -> Vec<String> {
        fs.paths().into_iter().filter(|p| p.starts_with(&format!("{dir}/"))).collect()
    }

    pub(crate) fn deleted_line(a: &AccountId, game: bool, copy: bool, text: &str) -> ReportLine {
        let subject = Subject::Deleted { account: a.clone(), game, copy, backups: false, unlisted: false };
        ReportLine { ok: true, text: text.into(), subject: Some(subject) }
    }

    /// M2: `delete_plan` is the one answer to "which folders does a delete remove": each of
    /// the account's folders that exists, the game folder only on its own side. A delete of
    /// the plan's parts removes exactly the folders it lists.
    #[test]
    fn delete_plan_is_what_a_delete_removes() {
        let (fs, l) = seeded_for_delete();
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([a()])).unwrap();
        let plan = delete_plan(&fs, &l, &a(), true).unwrap();
        assert_eq!(plan.account, a());
        assert_eq!(plan.game, a().base(&l));
        assert_eq!(plan.copy, Some(l.current_copies(&a())));
        assert_eq!(plan.backups, Some(l.backup_dir_for(&a())));
        assert!(plan.listed && !plan.is_empty());
        assert_eq!(plan.parts(), DeleteParts::ALL);
        // From the PC, a phone account's game folder is not this side's: copy and backups only.
        let from_pc = delete_plan(&fs, &l, &a(), false).unwrap();
        assert_eq!((from_pc.game.clone(), from_pc.parts()), (None, DeleteParts { game: false, copy: true, backups: true }));
        // Only what exists: without its copy, c has just its game folder (no backups).
        let fs2 = without(&fs, &cur_file(&l, &c(), FileKind::EntrySwaps));
        let fs2 = without(&fs2, &cur_file(&l, &c(), FileKind::EntrySwapsAlt));
        let fs2 = without(&fs2, &cur_file(&l, &c(), FileKind::Preferences2));
        let only_game = delete_plan(&fs2, &l, &c(), true).unwrap();
        assert_eq!(only_game.parts(), DeleteParts::GAME);
        assert!(!only_game.listed);
        // The delete of the plan's parts removes those folders, and nothing else.
        let rep = delete_account(&fs, &l, &a(), from_pc.parts()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(under(&fs, &norm(&l.current_copies(&a()))).is_empty() && under(&fs, backups(&a()).trim_end_matches('/')).is_empty());
        assert!(!under(&fs, &norm(&a().base(&l).unwrap())).is_empty(), "the game folder stays");
        // Refused as a delete is: a bad path, no root.
        let mut odd = l.clone();
        odd.sync_dir = PathBuf::from("/s/../x");
        assert!(matches!(delete_plan(&fs, &odd, &a(), false), Err(Refused::BadPath(_))));
        fs.set_root(false);
        assert_eq!(delete_plan(&fs, &l, &a(), true), Err(Refused::NoRoot));
        // Nothing at all: an empty plan.
        fs.set_root(true);
        let ghost = AccountId::new(Place::U0, "42");
        assert!(delete_plan(&fs, &l, &ghost, true).unwrap().is_empty());
    }

    /// Through the job's memory (`CachedFs`, as in the app), a folder that is still there
    /// after its removal "worked" is reported, not taken for deleted.
    #[test]
    fn delete_through_cached_fs_reports_a_folder_still_there() {
        let (fs, l) = seeded_for_delete();
        let dir = l.current_copies(&a());
        fs.keep_dirs_on_remove(&norm(&dir));
        let cached = crate::cache::CachedFs::new(fs);
        let rep = delete_account(&cached, &l, &a(), DeleteParts { game: false, copy: true, backups: false }).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(fail_texts(&rep).iter().any(|t| t.contains("it is still there")), "{:#?}", rep.lines);
        assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Deleted { .. }))), "{:#?}", rep.lines);
    }

    #[test]
    fn delete_removes_game_folder_and_copy_keeps_backups() {
        let (fs, l) = seeded_for_delete();
        let base = norm(&a().base(&l).unwrap());
        let copy = norm(&l.current_copies(&a()));
        fs.put(&format!("{copy}/notes.txt"), b"n");
        let before = snapshot(&fs);
        let rep = delete_account(&fs, &l, &a(), DeleteParts::BOTH).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let text = format!("{}: deleted users/{}/ and current/{}/", a().key(), a().id, a().key());
        assert_eq!(rep.lines, vec![deleted_line(&a(), true, true, &text)]);
        // users/<id>/ and current/<key>/ and everything in them are gone.
        for dir in [&base, &copy] {
            assert!(under(&fs, dir).is_empty(), "{:?}", under(&fs, dir));
            assert!(!fs.is_dir(Path::new(dir)).unwrap(), "{dir}");
        }
        // Everything else is as it was: the backups, the PC account with the same id
        // (game folder and copy), the other accounts.
        let gone = |p: &str| p.starts_with(&format!("{base}/")) || p.starts_with(&format!("{copy}/"));
        let kept: Vec<_> = before.into_iter().filter(|(p, _)| !gone(p)).collect();
        assert_eq!(snapshot(&fs), kept);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&game_file(&l, &pc_a(), k)).unwrap(), bytes("game", &pc_a(), k));
            assert_eq!(fs.get(&cur_file(&l, &pc_a(), k)).unwrap(), bytes("cur", &pc_a(), k));
            assert_eq!(fs.get(&cur_file(&l, &b(), k)).unwrap(), bytes("cur", &b(), k));
        }
        assert_eq!(fs.get(&format!("{}2026-12-01_12-00-00Z/entryswaps.dat", backups(&a()))).unwrap(), b"bk", "osrs_backups/<key>/ kept");
        assert!(fs.is_dir(Path::new(&norm(&l.u0_users))).unwrap(), "the users root stays");
        assert!(fs.is_dir(&l.current_dir()).unwrap(), "current/ stays");
        assert_eq!(discover(&fs, &l).accounts, vec![b(), c(), pc_a()]);
        assert_eq!(crate::accounts::accounts_with_copies(&fs, &l), vec![b(), c(), pc_a()]);
        // Deleting the PC account leaves the phone's alone; its backups stay.
        let rep = delete_account(&fs, &l, &pc_a(), DeleteParts::BOTH).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(discover(&fs, &l).accounts, vec![b(), c()]);
        assert_eq!(crate::accounts::accounts_with_copies(&fs, &l), vec![b(), c()]);
        assert_eq!(fs.get(&format!("{}2026-12-01_12-00-00Z/entryswaps.dat", backups(&pc_a()))).unwrap(), b"bk");
        // Only a game folder (no copy): just that part, and said so.
        let fs = MemFs::new();
        for k in FileKind::ALL {
            fs.put(&game_file(&l, &c(), k), &bytes("game", &c(), k));
        }
        let rep = delete_account(&fs, &l, &c(), DeleteParts::GAME).unwrap();
        let text = format!("{}: deleted users/{}/", c().key(), c().id);
        assert_eq!(rep.lines, vec![deleted_line(&c(), true, false, &text)]);
    }

    #[test]
    fn delete_copy_only_skips_game_running_check() {
        let (fs, l) = seeded_for_delete();
        // a's game folder is gone already; its copy is left.
        fs.remove_dir_all(&a().base(&l).unwrap()).unwrap();
        fs.set_running(true);
        let copy = norm(&l.current_copies(&a()));
        let rep = delete_account(&fs, &l, &a(), DeleteParts::COPY).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let text = format!("{}: deleted current/{}/", a().key(), a().key());
        assert_eq!(rep.lines, vec![deleted_line(&a(), false, true, &text)]);
        assert!(under(&fs, &copy).is_empty() && !fs.is_dir(Path::new(&copy)).unwrap());
        assert_eq!(fs.get(&format!("{}2026-12-01_12-00-00Z/entryswaps.dat", backups(&a()))).unwrap(), b"bk");
        // While the game runs, an account with a game folder is still refused, copy and all.
        let before = snapshot(&fs);
        assert_eq!(delete_account(&fs, &l, &b(), DeleteParts::BOTH), Err(Refused::GameRunning));
        assert_eq!(before, snapshot(&fs));
        // A PC account's copy on a phone (no PC client here): only its copy goes.
        fs.set_running(false);
        let mut phone = l.clone();
        phone.pc_users = None;
        let rep = delete_account(&fs, &phone, &pc_a(), DeleteParts::COPY).unwrap();
        let text = format!("{}: deleted current/{}/", pc_a().key(), pc_a().key());
        assert_eq!(rep.lines, vec![deleted_line(&pc_a(), false, true, &text)]);
        assert!(fs.get(&game_file(&l, &pc_a(), FileKind::EntrySwaps)).is_some(), "the PC game folder is not the phone's to delete");
        // Nothing left of a's: nothing to delete.
        assert_eq!(delete_account(&fs, &l, &a(), DeleteParts::COPY), Err(Refused::UnknownAccount(a().key())));
    }

    #[test]
    fn delete_copy_path_validated() {
        let (fs, l) = seeded_for_delete();
        fs.remove_dir_all(&a().base(&l).unwrap()).unwrap();
        let before = snapshot(&fs);
        // A sync folder that isn't a plain path: the copy would not be exactly
        // <sync>/current/<key>, so nothing is deleted.
        for sync in ["/storage/emulated/0/Documents/../Documents/bankstander", "./bankstander", "/storage/./bankstander"] {
            let mut odd = l.clone();
            odd.sync_dir = PathBuf::from(sync);
            let r = delete_account(&fs, &odd, &a(), DeleteParts::COPY);
            assert_eq!(r, Err(Refused::BadPath(odd.current_copies(&a()))), "{sync:?}");
        }
        // An id that isn't one: the key would not be valid.
        for id in ["", "12a", "..", "1/2"] {
            let bad = AccountId::new(Place::U10, id);
            assert!(matches!(delete_account(&fs, &l, &bad, DeleteParts::COPY), Err(Refused::BadPath(_))), "{id:?}");
        }
        assert_eq!(before, snapshot(&fs));
        assert!(fs.is_dir(&l.current_dir()).unwrap(), "current/ itself is never deleted");
        // No sync folder chosen (the desktop before it is set): there is no copy to delete.
        let mut none = l.clone();
        none.sync_dir = PathBuf::new();
        assert_eq!(delete_account(&fs, &none, &a(), DeleteParts::COPY), Err(Refused::UnknownAccount(a().key())));
        assert_eq!(before, snapshot(&fs));
        // The plain path is deleted.
        assert_eq!(delete_account(&fs, &l, &a(), DeleteParts::COPY).unwrap().failures, 0);
        assert!(!fs.is_dir(&l.current_copies(&a())).unwrap());
    }

    #[test]
    fn delete_only_confirmed_parts() {
        let (fs, l) = seeded_for_delete();
        let base = norm(&a().base(&l).unwrap());
        let copy = norm(&l.current_copies(&a()));
        // Shown as copy-only, then the account logs in and the game makes its folder again.
        fs.remove_dir_all(&a().base(&l).unwrap()).unwrap();
        fs.put(&format!("{base}/preferences2.dat"), b"new");
        let rep = delete_account(&fs, &l, &a(), DeleteParts::COPY).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let text = format!("{}: deleted current/{}/", a().key(), a().key());
        assert_eq!(rep.lines, vec![deleted_line(&a(), false, true, &text)]);
        assert_eq!(fs.get(&format!("{base}/preferences2.dat")).unwrap(), b"new", "the new game folder survives");
        assert!(!fs.is_dir(Path::new(&copy)).unwrap());
        // Only the game folder confirmed: a copy that appeared since is left alone.
        fs.put(&format!("{copy}/entryswaps.dat"), b"c");
        let rep = delete_account(&fs, &l, &a(), DeleteParts::GAME).unwrap();
        let text = format!("{}: deleted users/{}/", a().key(), a().id);
        assert_eq!(rep.lines, vec![deleted_line(&a(), true, false, &text)]);
        assert_eq!(fs.get(&format!("{copy}/entryswaps.dat")).unwrap(), b"c");
        // Both confirmed, but the game folder is gone by now: skipped, said so; the copy goes.
        let rep = delete_account(&fs, &l, &a(), DeleteParts::BOTH).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let text = format!("{}: deleted current/{}/", a().key(), a().key());
        assert_eq!(rep.lines[0], deleted_line(&a(), false, true, &text));
        assert_eq!(rep.lines[1].text, format!("{}: users/{}/ not found, skipped", a().key(), a().id));
        assert!(rep.lines[1].ok && rep.lines.len() == 2);
        // The game-running check still applies when the game folder is confirmed.
        fs.set_running(true);
        let before = snapshot(&fs);
        assert_eq!(delete_account(&fs, &l, &b(), DeleteParts::GAME), Err(Refused::GameRunning));
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn delete_copy_failure_is_reported() {
        let (fs, l) = seeded_for_delete();
        let copy = norm(&l.current_copies(&a()));
        fs.fail_writes_under(&copy);
        let rep = delete_account(&fs, &l, &a(), DeleteParts::BOTH).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        let text = format!("{}: deleted users/{}/", a().key(), a().id);
        assert_eq!(rep.lines[0], deleted_line(&a(), true, false, &text));
        assert!(rep.lines[1].text.replace('\\', "/").starts_with(&format!("Could not delete {copy}")), "{:#?}", rep.lines);
        assert!(fs.is_dir(Path::new(&copy)).unwrap());
        // The game folder failing: the copy is kept, so the account stays whole enough to push back.
        let (fs, l) = seeded_for_delete();
        let base = norm(&a().base(&l).unwrap());
        fs.fail_writes_under(&base);
        let rep = delete_account(&fs, &l, &a(), DeleteParts::BOTH).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(!rep.lines.iter().any(|x| x.subject.is_some()), "{:#?}", rep.lines);
        assert!(fs.is_dir(&l.current_copies(&a())).unwrap(), "the copy is kept");
    }

    #[test]
    fn delete_refused_while_game_runs() {
        let (fs, l) = seeded_for_delete();
        fs.set_running(true);
        let before = snapshot(&fs);
        assert_eq!(delete_account(&fs, &l, &a(), DeleteParts::BOTH), Err(Refused::GameRunning));
        assert_eq!(delete_account(&fs, &l, &pc_a(), DeleteParts::BOTH), Err(Refused::GameRunning), "the PC client's guard too");
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn delete_refused_undiscovered() {
        let (fs, l) = seeded_for_delete();
        let before = snapshot(&fs);
        // An empty folder (not an account the game made), a made-up id, files that aren't ours.
        for bad in [AccountId::new(Place::U0, "555"), AccountId::new(Place::U10, "999"), AccountId::new(Place::U10, "777")] {
            assert_eq!(delete_account(&fs, &l, &bad, DeleteParts::BOTH), Err(Refused::UnknownAccount(bad.key())));
        }
        assert!(fs.is_dir(Path::new(&format!("{}/555", norm(&l.u0_users)))).unwrap(), "the empty folder stays");
        // No PC client on this machine, and no copy either.
        let mut phone = l.clone();
        phone.pc_users = None;
        assert_eq!(delete_account(&fs, &phone, &AccountId::new(Place::Pc, "42"), DeleteParts::BOTH), Err(Refused::NoPcClient));
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn delete_refused_bad_path() {
        let (fs, l) = seeded_for_delete();
        let before = snapshot(&fs);
        for id in ["", "12a", "../5555555555555555555", "5555555555555555555/..", "1/2", ".", "123456789012345678901"] {
            let bad = AccountId::new(Place::U0, id);
            assert!(matches!(delete_account(&fs, &l, &bad, DeleteParts::BOTH), Err(Refused::BadPath(_))), "{id:?}");
        }
        // A users root that isn't a plain folder path: refused before anything runs.
        for root in ["", "/data/user/0/../0/com.jagex.oldscape.android/files/Old School Runescape/users", "./users"] {
            let mut odd = l.clone();
            odd.u0_users = PathBuf::from(root);
            let r = delete_account(&fs, &odd, &a(), DeleteParts::BOTH);
            assert_eq!(r, Err(Refused::BadPath(odd.u0_users.join(&a().id))), "{root:?}");
        }
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn delete_removes_backups_too() {
        let (fs, l) = seeded_for_delete();
        let bk = norm(&l.backup_dir_for(&a()));
        fs.put(&format!("{bk}/sub/notes.txt"), b"n");
        let before = snapshot(&fs);
        let rep = delete_account(&fs, &l, &a(), DeleteParts::ALL).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let text = format!("{}: deleted users/{}/, current/{}/ and osrs_backups/{}/", a().key(), a().id, a().key(), a().key());
        let line = ReportLine {
            ok: true,
            text,
            subject: Some(Subject::Deleted { account: a(), game: true, copy: true, backups: true, unlisted: false }),
        };
        assert_eq!(rep.lines, vec![line]);
        assert!(under(&fs, &bk).is_empty() && !fs.is_dir(Path::new(&bk)).unwrap(), "osrs_backups/<key>/ is gone");
        assert!(fs.is_dir(&l.sync_dir.join("osrs_backups")).unwrap(), "osrs_backups/ itself stays");
        // Everything else is as it was: the PC account with the same id keeps its backups.
        let base = norm(&a().base(&l).unwrap());
        let copy = norm(&l.current_copies(&a()));
        let gone = |p: &str| [&base, &copy, &bk].iter().any(|d| p.starts_with(&format!("{d}/")));
        let kept: Vec<_> = before.into_iter().filter(|(p, _)| !gone(p)).collect();
        assert_eq!(snapshot(&fs), kept);
        assert_eq!(fs.get(&format!("{}2026-12-01_12-00-00Z/entryswaps.dat", backups(&pc_a()))).unwrap(), b"bk");
        // Only the backups confirmed: only they go, and the game may run.
        fs.set_running(true);
        let rep = delete_account(&fs, &l, &pc_a(), DeleteParts { game: false, copy: false, backups: true }).unwrap();
        let text = format!("{}: deleted osrs_backups/{}/", pc_a().key(), pc_a().key());
        assert_eq!(rep.lines[0].text, text);
        assert!(!fs.is_dir(&l.backup_dir_for(&pc_a())).unwrap());
        // The copy failing: the backups are kept.
        let (fs, l) = seeded_for_delete();
        fs.fail_writes_under(&norm(&l.current_copies(&a())));
        let rep = delete_account(&fs, &l, &a(), DeleteParts::ALL).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(fs.is_dir(&l.backup_dir_for(&a())).unwrap(), "the backups are kept");
    }

    #[test]
    fn delete_rejects_wrong_backup_path() {
        let (fs, l) = seeded_for_delete();
        let before = snapshot(&fs);
        let only = DeleteParts { game: false, copy: false, backups: true };
        for sync in ["/storage/emulated/0/Documents/../Documents/bankstander", "./bankstander", "/storage/./bankstander"] {
            let mut odd = l.clone();
            odd.sync_dir = PathBuf::from(sync);
            assert_eq!(delete_account(&fs, &odd, &a(), only), Err(Refused::BadPath(odd.backup_dir_for(&a()))), "{sync:?}");
        }
        for id in ["", "12a", "..", "1/2"] {
            let bad = AccountId::new(Place::U10, id);
            assert!(matches!(delete_account(&fs, &l, &bad, only), Err(Refused::BadPath(_))), "{id:?}");
        }
        assert_eq!(before, snapshot(&fs));
        assert!(fs.is_dir(&l.sync_dir.join("osrs_backups")).unwrap(), "osrs_backups/ itself is never deleted");
        // No sync folder chosen: there are no backups to delete.
        let mut none = l.clone();
        none.sync_dir = PathBuf::new();
        assert_eq!(delete_account(&fs, &none, &a(), only), Err(Refused::UnknownAccount(a().key())));
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn delete_drops_removed_line() {
        let (fs, l) = seeded_for_delete();
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([a(), b()])).unwrap();
        let rep = delete_account(&fs, &l, &a(), DeleteParts::ALL).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(rep.lines.len(), 1, "{:#?}", rep.lines);
        assert!(matches!(rep.lines[0].subject, Some(Subject::Deleted { unlisted: true, .. })), "{:#?}", rep.lines);
        assert_eq!(crate::removed::read(&fs, &l), std::collections::BTreeSet::from([b()]), "only a's line goes");
        // A removed account with nothing left but its line: the line goes.
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([a(), b()])).unwrap();
        let rep = delete_account(&fs, &l, &a(), DeleteParts::ALL).unwrap();
        let line = ReportLine {
            ok: true,
            text: format!("{}: taken off the removed accounts", a().key()),
            subject: Some(Subject::Deleted { account: a(), game: false, copy: false, backups: false, unlisted: true }),
        };
        assert_eq!(rep.lines[0], line, "{:#?}", rep.lines);
        assert_eq!(crate::removed::read(&fs, &l), std::collections::BTreeSet::from([b()]));
        // A folder delete fails: the line stays.
        let (fs, l) = seeded_for_delete();
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([a()])).unwrap();
        fs.fail_writes_under(&norm(&l.backup_dir_for(&a())));
        let rep = delete_account(&fs, &l, &a(), DeleteParts::ALL).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(crate::removed::read(&fs, &l).contains(&a()), "the line is kept");
        // Not removed: the file is not touched.
        let (fs, l) = seeded_for_delete();
        delete_account(&fs, &l, &a(), DeleteParts::ALL).unwrap();
        assert!(fs.get(&norm(&l.sync_dir.join(crate::settings::FILE))).is_none());
        // The file can't be read: the folders go, a plain note (not a failure), nothing written.
        let (fs, l) = seeded_for_delete();
        let file = norm(&l.sync_dir.join(crate::settings::FILE));
        fs.put(&file, format!("removed_account={}\n", a().key()).as_bytes());
        fs.fail_reads_under(&file);
        let rep = delete_account(&fs, &l, &a(), DeleteParts::ALL).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(matches!(rep.lines[0].subject, Some(Subject::Deleted { game: true, copy: true, backups: true, unlisted: false, .. })));
        let note = format!("Couldn't check settings.txt; if {} is listed under Removed accounts, delete again.", a().key());
        assert_eq!(rep.lines.last().unwrap().text, note);
        assert!(rep.lines.last().unwrap().ok);
        assert_eq!(fs.get(&file).unwrap(), format!("removed_account={}\n", a().key()).as_bytes(), "not written");
        assert!(!fs.is_dir(&l.backup_dir_for(&a())).unwrap());
    }
}
