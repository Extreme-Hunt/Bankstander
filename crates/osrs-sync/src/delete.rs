use crate::accounts::discover;
use crate::fs::{EntryKind, Fs};
use crate::layout::{is_account_id, AccountId, Layout};
use crate::ops::{current_label, ensure_closed};
use crate::report::{shown, why, Refused, Report, ReportLine, Subject};
use chrono::{DateTime, Utc};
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

/// What Delete… does in an account's backups folder, `osrs_backups/<key>/`: only the
/// app's own folders go (`backup::own_folder`: each set's folder, and a set's leftover
/// temporary one, with the files in them; from a set's folder only its game files and
/// mark, `backup::set_file`: one holding anything else stays, counted as kept); every
/// other file and folder in it is kept (a user's folder of old flat backups, say), and the
/// folder itself goes only once nothing else is in it. The delete dialog says what goes and what stays from this.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BackupsToDelete {
    /// When each set that goes was made, oldest first.
    pub sets: Vec<DateTime<Utc>>,
    /// How many other files directly in it are kept.
    pub kept_files: usize,
    /// How many other folders directly in it are kept.
    pub kept_folders: usize,
    /// The files in the app's folders, which go first.
    files: Vec<PathBuf>,
    /// The app's folders, which go once empty.
    folders: Vec<PathBuf>,
}

impl BackupsToDelete {
    /// How many other files and folders are kept, worded: "1 other folder", "2 other
    /// files", "3 other files and folders"; `None` for none.
    pub fn kept_words(&self) -> Option<String> {
        let n = self.kept_files + self.kept_folders;
        let what = match (self.kept_files, self.kept_folders) {
            (0, 0) => return None,
            (1, 0) => "file",
            (0, 1) => "folder",
            (_, 0) => "files",
            (0, _) => "folders",
            _ => "files and folders",
        };
        Some(format!("{n} other {what}"))
    }
}

/// What a delete of the backups folder `dir` would remove and keep (see
/// [`BackupsToDelete`]): one listing of it and its folders, strict (an entry that can't
/// be checked fails it).
pub fn backups_to_delete(fs: &dyn Fs, dir: &Path) -> std::io::Result<BackupsToDelete> {
    let mut out = BackupsToDelete::default();
    for (e, kids) in fs.list_entries_deep(dir)? {
        if !crate::backup::own_folder(&e, &kids) {
            match e.kind {
                EntryKind::Dir => out.kept_folders += 1,
                _ => out.kept_files += 1,
            }
            continue;
        }
        let folder = dir.join(&e.name);
        if crate::backup::is_temp(&e) {
            out.files.extend(kids.iter().map(|k| folder.join(&k.name)));
            out.folders.push(folder);
            continue;
        }
        // A set's folder: its own files go; another file in it (a flat backup not renamed
        // yet) keeps it, and it is counted as kept.
        if let Some((at, _)) = crate::backup::parse_backup_folder(&e.name) {
            out.sets.push(at);
        }
        out.files.extend(kids.iter().filter(|k| crate::backup::set_file(&k.name)).map(|k| folder.join(&k.name)));
        if kids.iter().all(|k| crate::backup::set_file(&k.name)) {
            out.folders.push(folder);
        } else {
            out.kept_folders += 1;
        }
    }
    out.sets.sort();
    Ok(out)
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
/// (`users/<id>/`) and its working copies (`current/<key>/`), and everything in them, and
/// its backups (`osrs_backups/<key>/`: the app's own folders in it, the folder itself only
/// when nothing else is in it; see [`BackupsToDelete`]). Only those: a part that appeared
/// since is left alone, and a confirmed part that is gone by now is skipped and reported as
/// not found. Once every confirmed part is gone (a backups folder kept for other things
/// counts as gone), `a`'s line in the removed list (if it has one) is taken out too. The
/// report's `Subject::Deleted` says which folders were removed; a line says what was kept.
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
    // Whether `dir`, just removed, is gone (a removal that "worked" may not have).
    let gone_now = |dir: &Path, rep: &mut Report| match fs.is_dir(dir) {
        Ok(false) => true,
        Ok(true) => {
            rep.fail(format!("Could not delete {}: it is still there", shown(dir)));
            false
        }
        Err(e) => {
            rep.fail(format!("Could not check that {} is gone: {}", shown(dir), why(&e)));
            false
        }
    };
    let remove = |dir: &Path, rep: &mut Report| match fs.remove_dir_all(dir) {
        Ok(()) => gone_now(dir, rep),
        Err(e) => {
            rep.fail(format!("Could not delete {}: {}", shown(dir), why(&e)));
            false
        }
    };
    // In order; the first that fails stops the rest. The backups folder keeps what is not
    // the app's (see `BackupsToDelete`): `Some(false)` when it stays for that.
    let mut gone = [false; 3];
    let mut failed = false;
    for (i, dir) in [game, copy, backups].into_iter().enumerate() {
        let Some(dir) = dir else { continue };
        let went = if i == 2 { delete_backups(fs, a, dir, &mut rep).map(|all| all && gone_now(dir, &mut rep)) } else { Some(remove(dir, &mut rep)) };
        match went {
            Some(true) => gone[i] = true,
            Some(false) if i == 2 && rep.failures == 0 => {}
            _ => {
                failed = true;
                break;
            }
        }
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

/// Deletes the app's own folders in `a`'s backups folder `dir` (see [`BackupsToDelete`]):
/// their files in one batch, then the folders, then `dir` itself if nothing else is in it.
/// `Some(true)` when `dir` was removed, `Some(false)` when it stays for the other files and
/// folders kept (a line says how many), `None` when something could not be deleted (said
/// in `rep`; what went is gone).
fn delete_backups(fs: &dyn Fs, a: &AccountId, dir: &Path, rep: &mut Report) -> Option<bool> {
    let plan = match backups_to_delete(fs, dir) {
        Ok(p) => p,
        Err(e) => {
            rep.fail(format!("Could not read {}: {}; no backups were deleted", shown(dir), why(&e)));
            return None;
        }
    };
    let mut ok = true;
    for (p, r) in plan.files.iter().zip(fs.remove_files(&plan.files)) {
        if let Err(e) = r {
            rep.fail(format!("Could not delete {}: {}", shown(p), why(&e)));
            ok = false;
        }
    }
    if ok {
        for (p, r) in plan.folders.iter().zip(fs.remove_empty_dirs(&plan.folders)) {
            if let Err(e) = r {
                rep.fail(format!("Could not delete {}: {}", shown(p), why(&e)));
                ok = false;
            }
        }
    }
    if !ok {
        return None;
    }
    let key = a.key();
    if let Some(kept) = plan.kept_words() {
        let verb = if plan.kept_files + plan.kept_folders == 1 { "is" } else { "are" };
        let went = match plan.sets.len() {
            0 => format!("no backups in osrs_backups/{key}/"),
            1 => format!("deleted 1 backup from osrs_backups/{key}/"),
            n => format!("deleted {n} backups from osrs_backups/{key}/"),
        };
        rep.ok(format!("{key}: {went}; {kept} there {verb} kept"));
        return Some(false);
    }
    match fs.remove_empty_dirs(&[dir.to_path_buf()]).pop() {
        Some(Ok(())) => Some(true),
        Some(Err(e)) => {
            rep.fail(format!("Could not delete {}: {}", shown(dir), why(&e)));
            None
        }
        None => None,
    }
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
        // The app's own: a set with its mark, and a set's leftover temporary folder.
        fs.put(&format!("{bk}/2026-12-02_12-00-00Z_2/preferences2.dat"), b"p");
        fs.put(&format!("{bk}/2026-12-02_12-00-00Z_2/{}", crate::fs::SET_COMPLETE), b"");
        fs.put(&format!("{bk}/.2026-12-03_12-00-00Z.osrs-tmp/entryswaps.dat"), b"t");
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

    /// Final review I2: Delete… removes only the app's own folders in the backups folder
    /// (each set's, and a set's leftover temporary one); everything else (a user's `old/`
    /// folder of flat backups, flat backups beside the sets, folders named like a set that
    /// hold no game file or hold a folder) is kept, said in the report, and the account's
    /// backups folder stays for them. Once nothing else is in it, it goes too.
    #[test]
    fn delete_keeps_what_is_not_the_apps_backups() {
        let (fs, l) = seeded_for_delete();
        let bk = norm(&l.backup_dir_for(&a()));
        fs.put(&format!("{bk}/2026-12-02_12-00-00Z/preferences2.dat"), b"p");
        fs.put(&format!("{bk}/.2026-12-03_12-00-00Z.osrs-tmp/entryswaps.dat"), b"t");
        let kept = [
            format!("{bk}/old/entryswaps_20261025_013000Z.dat"),
            format!("{bk}/old/preferences2_20261025_013000Z.dat"),
            format!("{bk}/preferences2_20261025_013000Z.dat"),
            format!("{bk}/2026-11-01_10-00-00Z/notes.txt"),
            format!("{bk}/2026-11-02_10-00-00Z/entryswaps.dat"),
            format!("{bk}/2026-11-02_10-00-00Z/mine/x.txt"),
        ];
        for k in &kept {
            fs.put(k, b"keep");
        }
        fs.mkdir(&format!("{bk}/2026-11-03_10-00-00Z"));
        let content = backups_to_delete(&fs, Path::new(&bk)).unwrap();
        let t = |n: &str| crate::backup::parse_backup_folder(n).unwrap().0;
        assert_eq!(content.sets, vec![t("2026-12-01_12-00-00Z"), t("2026-12-02_12-00-00Z")]);
        assert_eq!((content.kept_files, content.kept_folders), (1, 4), "{content:?}");
        let rep = delete_account(&fs, &l, &a(), DeleteParts { game: false, copy: false, backups: true }).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let text = format!("{}: deleted 2 backups from osrs_backups/{}/; 5 other files and folders there are kept", a().key(), a().key());
        assert_eq!(rep.lines.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), vec![text.as_str()]);
        assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Deleted { .. }))), "the folder is not deleted: {:#?}", rep.lines);
        for k in &kept {
            assert_eq!(fs.get(k).as_deref(), Some(&b"keep"[..]), "{k}");
        }
        assert!(fs.is_dir(Path::new(&format!("{bk}/2026-11-03_10-00-00Z"))).unwrap());
        let mut left: Vec<String> = under(&fs, &bk);
        left.sort();
        let mut want = kept.to_vec();
        want.sort();
        assert_eq!(left, want, "the sets and the temporary folder went");
        for gone in ["2026-12-01_12-00-00Z", "2026-12-02_12-00-00Z", ".2026-12-03_12-00-00Z.osrs-tmp"] {
            assert!(!fs.is_dir(Path::new(&format!("{bk}/{gone}"))).unwrap(), "{gone}");
        }
        // A set's folder that holds a folder is not one the app made: kept whole (counted
        // as another folder), so it is still listed.
        let listed: Vec<_> = crate::backup::list_backups(&fs, &l, &a()).into_iter().map(|s| s.at).collect();
        assert_eq!(listed, vec![t("2026-11-02_10-00-00Z")]);
        // The other things gone too (by hand): the next delete takes the folder itself.
        let fs2 = MemFs::new();
        fs2.put(&format!("{bk}/2026-12-01_12-00-00Z/entryswaps.dat"), b"bk");
        let rep = delete_account(&fs2, &l, &a(), DeleteParts { game: false, copy: false, backups: true }).unwrap();
        assert_eq!(rep.lines[0].text, format!("{}: deleted osrs_backups/{}/", a().key(), a().key()), "{:#?}", rep.lines);
        assert!(!fs2.is_dir(Path::new(&bk)).unwrap());
        // Nothing but others: the sets are none, the others stay.
        let fs3 = MemFs::new();
        fs3.put(&format!("{bk}/old/entryswaps_20261025_013000Z.dat"), b"keep");
        let rep = delete_account(&fs3, &l, &a(), DeleteParts { game: false, copy: false, backups: true }).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(rep.lines[0].text, format!("{}: no backups in osrs_backups/{}/; 1 other folder there is kept", a().key(), a().key()));
        assert_eq!(fs3.get(&format!("{bk}/old/entryswaps_20261025_013000Z.dat")).as_deref(), Some(&b"keep"[..]));
    }

    /// Final re-review N2: from a set's folder only the app's files go (its game files and
    /// its completion mark); another file there (a flat backup not renamed yet, halfway
    /// through moving it in) is kept, and so is the folder, counted as kept.
    #[test]
    fn delete_keeps_a_flat_file_in_a_set_folder() {
        let (fs, l) = seeded_for_delete();
        let bk = norm(&l.backup_dir_for(&a()));
        let set = format!("{bk}/2026-10-25_01-30-00Z");
        fs.put(&format!("{set}/entryswaps.dat"), b"e");
        fs.put(&format!("{set}/{}", crate::fs::SET_COMPLETE), b"");
        let flat = format!("{set}/preferences2_20261025_013000Z.dat");
        fs.put(&flat, b"flat");
        let content = backups_to_delete(&fs, Path::new(&bk)).unwrap();
        assert_eq!(content.sets.len(), 2, "both sets' backups go");
        assert_eq!((content.kept_files, content.kept_folders), (0, 1), "{content:?}");
        let rep = delete_account(&fs, &l, &a(), DeleteParts { game: false, copy: false, backups: true }).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(rep.lines[0].text, format!("{}: deleted 2 backups from osrs_backups/{}/; 1 other folder there is kept", a().key(), a().key()));
        assert_eq!(fs.get(&flat).as_deref(), Some(&b"flat"[..]), "the flat file survives");
        let mut left = under(&fs, &bk);
        left.sort();
        assert_eq!(left, vec![flat], "the set's own files went");
    }

    /// A set's origin marker (`.origin-<token>`, parsed or not) is the app's own file:
    /// Delete… removes it with the set, and the set's folder goes, not "kept".
    #[test]
    fn origin_marker_is_the_apps_own() {
        let (fs, l) = seeded_for_delete();
        let bk = norm(&l.backup_dir_for(&a()));
        let set = format!("{bk}/2026-10-25_01-30-00Z");
        fs.put(&format!("{set}/entryswaps.dat"), b"e");
        fs.put(&format!("{set}/{}", crate::fs::SET_COMPLETE), b"");
        fs.put(&format!("{set}/.origin-save"), b"");
        fs.put(&format!("{bk}/2026-10-26_01-30-00Z/entryswaps.dat"), b"e");
        fs.put(&format!("{bk}/2026-10-26_01-30-00Z/.origin-from-a-later-version"), b"");
        let content = backups_to_delete(&fs, Path::new(&bk)).unwrap();
        assert_eq!((content.kept_files, content.kept_folders), (0, 0), "{content:?}");
        assert!(content.files.iter().any(|p| norm(p) == format!("{set}/.origin-save")), "{content:?}");
        let rep = delete_account(&fs, &l, &a(), DeleteParts { game: false, copy: false, backups: true }).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(!rep.lines[0].text.contains("kept"), "{:#?}", rep.lines);
        assert!(under(&fs, &bk).is_empty() && !fs.is_dir(Path::new(&bk)).unwrap(), "osrs_backups/<key>/ is gone");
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
