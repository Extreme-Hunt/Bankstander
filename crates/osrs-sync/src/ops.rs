use crate::accounts::{discover, with_name_of};
use crate::fs::{FileInfo, Fs};
use crate::layout::{is_account_id, AccountId, FileKind, Layout, Place};
use chrono::NaiveDateTime;
use std::fmt;
use std::path::{Path, PathBuf};

/// Whose working copies a push writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushSource {
    /// Each target account gets its own working copies ("each to itself").
    Each,
    /// Every target account gets this account's working copies.
    From(AccountId),
}

/// One end of a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// `name` in `account`'s game folder.
    Game { account: AccountId, name: String },
    /// `account`'s working copy at `path` (see `Layout::current_path`).
    Copy { account: AccountId, path: PathBuf },
    /// Any other file outside the game, e.g. in a folder opened on the desktop.
    File(PathBuf),
    /// The editor's edited version of the file called `name`.
    Edited(String),
}

impl End {
    /// The file name at this end.
    pub fn name(&self) -> String {
        match self {
            End::Game { name, .. } | End::Edited(name) => name.clone(),
            End::File(p) | End::Copy { path: p, .. } => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        }
    }
}

/// What a report line is about, so a UI can word it its own way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    /// The source file `from` was copied over `to`. A pull copies a game file
    /// to its working copy; a push copies a working copy to a game folder.
    Copied { from: End, to: End },
    /// A push made `to`, a file the account's game folder didn't have, from `from`.
    Created { from: End, to: End },
    /// `account`'s game folder has no `name` (and a push had nothing to make it from),
    /// so it was left out. Not a failure: accounts need not have all three files.
    Skipped { account: AccountId, name: String },
    /// A backup was written here.
    Backup(PathBuf),
    /// `account`'s game folder, `users/<id>/`, was deleted.
    Deleted(AccountId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportLine {
    pub ok: bool,
    pub text: String,
    pub subject: Option<Subject>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<ReportLine>,
    /// Missing or failed items.
    pub failures: usize,
}

impl Report {
    pub(crate) fn ok(&mut self, text: String) {
        self.lines.push(ReportLine { ok: true, text, subject: None });
    }
    pub(crate) fn fail(&mut self, text: String) {
        self.failures += 1;
        self.lines.push(ReportLine { ok: false, text, subject: None });
    }
    fn backup(&mut self, path: PathBuf) {
        let text = format!("Backup: {}", shown(&path));
        self.lines.push(ReportLine { ok: true, text, subject: Some(Subject::Backup(path)) });
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    GameRunning,
    NoPcClient,
    /// A push target that isn't a discovered account folder (its key).
    UnknownAccount(String),
    /// A folder to delete that is not exactly `<users root>/<decimal id>`.
    BadPath(PathBuf),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::GameRunning => write!(f, "The game is running; close it first"),
            Refused::NoPcClient => write!(f, "No PC client was found on this machine"),
            Refused::UnknownAccount(key) => {
                write!(f, "No game folder for account {key}; log in with it there once first")
            }
            Refused::BadPath(p) => {
                write!(f, "{} is not an account's game folder (<users folder>/<decimal id>); nothing was deleted", shown(p))
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct StatusRow {
    pub account: AccountId,
    pub kind: FileKind,
    /// `None` when the file is missing.
    pub info: Option<FileInfo>,
    pub dir_found: bool,
}

#[derive(Debug, Clone)]
pub enum SaveTarget {
    /// The account's game folder; a save also updates its `current/<key>/` copy.
    Game(AccountId),
    /// A folder of copies, with the game's file names. Overwritten files are backed up
    /// to `backup_dir`.
    Folder { dir: PathBuf, backup_dir: PathBuf },
}

impl SaveTarget {
    /// The account's working copies, `current/<key>/`.
    pub fn current(l: &Layout, a: &AccountId) -> SaveTarget {
        SaveTarget::Folder { dir: l.current_copies(a), backup_dir: l.backup_dir_for(a) }
    }

    /// Whether this is `a`'s working copies.
    pub fn is_current_of(&self, l: &Layout, a: &AccountId) -> bool {
        matches!(self, SaveTarget::Folder { dir, .. } if *dir == l.current_copies(a))
    }
}

/// The failure line of a pull or push when `su` is missing, refused or fails.
pub const NO_ROOT: &str = "No root access";

fn shown(p: &Path) -> String {
    p.display().to_string()
}

/// The line of a force close that worked.
pub const GAME_CLOSED: &str = "Game closed.";
/// The failure line when the game is still found after a force close.
pub const GAME_STILL_RUNNING: &str = "The game is still running.";

/// Force-stops the game, then checks it is gone. Nothing is retried afterwards.
pub fn force_close_game(fs: &dyn Fs) -> Report {
    let mut rep = Report::default();
    match fs.stop_game() {
        Err(e) => rep.fail(e.to_string()),
        Ok(()) if matches!(fs.game_running(), Ok(false)) => rep.ok(GAME_CLOSED.to_string()),
        Ok(()) => rep.fail(GAME_STILL_RUNNING.to_string()),
    }
    rep
}

/// An unreadable process list is treated as "running", the safe answer.
fn ensure_closed(fs: &dyn Fs) -> Result<(), Refused> {
    if fs.game_running().unwrap_or(true) {
        Err(Refused::GameRunning)
    } else {
        Ok(())
    }
}

/// Backs up `dst`, writes `data` over it and fixes permissions. Problems are
/// recorded in `rep` rather than aborting. Returns whether the write happened.
/// `from` names the source and `to` names `dst`; `label` is `dst` for people.
#[allow(clippy::too_many_arguments)]
fn write_target(
    fs: &dyn Fs,
    from: End,
    to: End,
    dst: &Path,
    data: &[u8],
    label: &str,
    backup_dir: &Path,
    now: NaiveDateTime,
    rep: &mut Report,
) -> bool {
    let name = from.name();
    if let Some(dir) = dst.parent() {
        if !fs.is_dir(dir) {
            rep.fail(format!("Missing target dir: {}", shown(dir)));
            return false;
        }
    }
    match crate::backup::backup(fs, dst, backup_dir, now) {
        Ok(Some(b)) => rep.backup(b),
        Ok(None) => {}
        Err(_) => {
            rep.fail(format!("FAILED to back up {}, not overwriting it", shown(dst)));
            return false;
        }
    }
    if fs.write(dst, data).is_err() {
        rep.fail(format!("FAILED to copy {name} -> {label}"));
        return false;
    }
    match fs.fix_app_perms(dst) {
        Ok(Some(w)) => rep.ok(format!("Warning: {w}")),
        Ok(None) => {}
        Err(_) => rep.ok(format!("Warning: could not fix permissions on {}", shown(dst))),
    }
    rep.lines.push(ReportLine {
        ok: true,
        text: format!("Copied {name} -> {label}"),
        subject: Some(Subject::Copied { from, to }),
    });
    true
}

/// Rewrites a file's bytes between reading the source and writing the target.
type Rewrite<'a> = Option<&'a dyn Fn(&[u8]) -> Result<Vec<u8>, osrs_formats::FormatError>>;

/// Copies `src` over `dst`, backing up `dst` first. `from` names `src` and `to` names `dst`.
/// `rewrite`, if any, is applied to the source bytes; if it fails nothing is written.
#[allow(clippy::too_many_arguments)]
fn copy_file(
    fs: &dyn Fs,
    from: End,
    to: End,
    src: &Path,
    dst: &Path,
    label: &str,
    backup_dir: &Path,
    now: NaiveDateTime,
    rep: &mut Report,
    rewrite: Rewrite,
) -> bool {
    let data = match fs.info(src) {
        Ok(Some(_)) => match fs.read(src) {
            Ok(d) => d,
            Err(_) => {
                rep.fail(format!("FAILED to read {}", shown(src)));
                return false;
            }
        },
        _ => {
            rep.fail(format!("Missing: {}", shown(src)));
            return false;
        }
    };
    let data = match rewrite.map(|f| f(&data)) {
        Some(Ok(d)) => d,
        Some(Err(_)) => {
            rep.fail(format!("FAILED to read {} (not a valid preferences file), not copying it", shown(src)));
            return false;
        }
        None => data,
    };
    write_target(fs, from, to, dst, &data, label, backup_dir, now, rep)
}

/// `copy_file` for a `dst` that doesn't exist yet: reported as created.
#[allow(clippy::too_many_arguments)]
fn create_file(
    fs: &dyn Fs,
    (from, to): (End, End),
    src: &Path,
    dst: &Path,
    label: &str,
    backup_dir: &Path,
    now: NaiveDateTime,
    rep: &mut Report,
    rewrite: Rewrite,
) {
    let name = to.name();
    if !copy_file(fs, from, to, src, dst, label, backup_dir, now, rep, rewrite) {
        return;
    }
    let line = rep.lines.last_mut().expect("a written copy reports a line");
    if let Some(Subject::Copied { from, to }) = line.subject.take() {
        line.text = format!("Created {name} in {label}");
        line.subject = Some(Subject::Created { from, to });
    }
}

/// How report texts name `a`'s working-copy folder: `current/<key>/`.
fn current_label(a: &AccountId) -> String {
    format!("current/{}/", a.key())
}

/// Whether the game file exists. A missing one is reported as a neutral skip:
/// accounts need not have all three files.
fn game_has(fs: &dyn Fs, a: &AccountId, kind: FileKind, file: &Path, rep: &mut Report) -> bool {
    if matches!(fs.info(file), Ok(None)) {
        skipped(rep, a, kind);
        return false;
    }
    true
}

fn skipped(rep: &mut Report, a: &AccountId, kind: FileKind) {
    let name = kind.file_name().to_string();
    let text = format!("{}: no {name} (skipped)", a.key());
    rep.lines.push(ReportLine { ok: true, text, subject: Some(Subject::Skipped { account: a.clone(), name }) });
}

fn exists(fs: &dyn Fs, p: &Path) -> bool {
    matches!(fs.info(p), Ok(Some(_)))
}

/// Makes the folder holding `a`'s working copies; false (and reported) if it can't be made.
fn ensure_current(fs: &dyn Fs, l: &Layout, a: &AccountId, rep: &mut Report) -> bool {
    let cur = l.current_copies(a);
    if fs.create_dir_all(&cur).is_err() {
        rep.fail(format!("FAILED to create {}", shown(&cur)));
        return false;
    }
    true
}

fn unchanged(fs: &dyn Fs, dst: &Path, data: &[u8]) -> bool {
    matches!(fs.read(dst), Ok(d) if d == data)
}

/// The three files of every discovered account.
pub fn status(fs: &dyn Fs, l: &Layout) -> Vec<StatusRow> {
    status_for(fs, l, &discover(fs, l))
}

/// The three files of each of `accts` (already discovered).
pub fn status_for(fs: &dyn Fs, l: &Layout, accts: &[AccountId]) -> Vec<StatusRow> {
    let mut rows = Vec::new();
    for account in accts {
        let Some(base) = account.base(l) else { continue };
        let dir_found = fs.is_dir(&base);
        for kind in FileKind::ALL {
            let info = fs.info(&base.join(kind.file_name())).ok().flatten();
            rows.push(StatusRow { account: account.clone(), kind, info, dir_found });
        }
    }
    rows
}

/// Copies each of `accts`' game files to its working copy (`Layout::current_path`),
/// backing up the old copy. A file the account doesn't have is skipped.
fn pull_accounts(fs: &dyn Fs, l: &Layout, accts: &[AccountId], now: NaiveDateTime, rep: &mut Report) {
    if !fs.root_ok() {
        rep.fail(NO_ROOT.into());
        return;
    }
    if accts.is_empty() {
        rep.fail("No account folders found (log in to the game once first)".into());
    }
    for a in accts {
        let Some(base) = a.base(l) else { continue };
        if !ensure_current(fs, l, a, rep) {
            continue;
        }
        let label = current_label(a);
        for kind in FileKind::ALL {
            let dst = l.current_path(a, kind);
            if !game_has(fs, a, kind, &base.join(kind.file_name()), rep) {
                continue;
            }
            copy_file(
                fs,
                End::Game { account: a.clone(), name: kind.file_name().into() },
                End::Copy { account: a.clone(), path: dst.clone() },
                &base.join(kind.file_name()),
                &dst,
                &label,
                &l.backup_dir_for(a),
                now,
                rep,
                None,
            );
        }
    }
}

/// Pulls every discovered phone account (u0, u10) to its own working copies.
pub fn pull(fs: &dyn Fs, l: &Layout, now: NaiveDateTime) -> Result<Report, Refused> {
    let mut rep = Report::default();
    let accts: Vec<AccountId> = discover(fs, l).into_iter().filter(|a| a.place.is_phone()).collect();
    pull_accounts(fs, l, &accts, now, &mut rep);
    Ok(rep)
}

/// Pulls every discovered PC account to its own `current/<key>/`; nothing else in `current/` is touched.
pub fn pull_pc(fs: &dyn Fs, l: &Layout, now: NaiveDateTime) -> Result<Report, Refused> {
    l.pc_users.as_deref().ok_or(Refused::NoPcClient)?;
    let mut rep = Report::default();
    let accts: Vec<AccountId> = discover(fs, l).into_iter().filter(|a| a.place == Place::Pc).collect();
    pull_accounts(fs, l, &accts, now, &mut rep);
    Ok(rep)
}

/// Writes working copies into the game folders of `to`. Refused as a whole, with
/// nothing written, while the game runs or if a target isn't a discovered account
/// (of a place `allowed` accepts), so no account folder is ever made. A file the
/// target's folder doesn't have is created there from the copy (through the same
/// write, permissions and SELinux fix as any other), or skipped if there is no copy
/// either; a missing copy of a file the target has is a failure for that file.
fn push_to(
    fs: &dyn Fs,
    l: &Layout,
    src: &PushSource,
    to: &[AccountId],
    allowed: fn(Place) -> bool,
    now: NaiveDateTime,
) -> Result<Report, Refused> {
    // Without root nothing below can be read (the game check would say "running").
    if !fs.root_ok() {
        let mut rep = Report::default();
        rep.fail(NO_ROOT.into());
        return Ok(rep);
    }
    ensure_closed(fs)?;
    let known = discover(fs, l);
    let mut targets: Vec<&AccountId> = Vec::new();
    for t in to {
        if !allowed(t.place) || !known.contains(t) {
            return Err(Refused::UnknownAccount(t.key()));
        }
        if !targets.contains(&t) {
            targets.push(t);
        }
    }
    let mut rep = Report::default();
    if targets.is_empty() {
        rep.fail("No target accounts chosen".into());
    }
    for t in targets {
        let from = match src {
            PushSource::Each => t,
            PushSource::From(a) => a,
        };
        let base = t.base(l).expect("discovered accounts have a base");
        let label = format!("{} client", t.key());
        for kind in FileKind::ALL {
            let src = l.current_path(from, kind);
            let dst = base.join(kind.file_name());
            // Another account's preferences2.dat keeps this account's own name.
            let target_prefs = (kind == FileKind::Preferences2 && from != t).then(|| fs.read(&dst).ok());
            let keep_name = |b: &[u8]| with_name_of(b, target_prefs.as_ref().and_then(|t| t.as_deref()));
            let rewrite: Rewrite = target_prefs.is_some().then_some(&keep_name);
            let ends = || {
                let copy = End::Copy { account: from.clone(), path: src.clone() };
                (copy, End::Game { account: t.clone(), name: kind.file_name().into() })
            };
            if matches!(fs.info(&dst), Ok(None)) {
                if exists(fs, &src) {
                    create_file(fs, ends(), &src, &dst, &label, &l.backup_dir_for(t), now, &mut rep, rewrite);
                } else {
                    skipped(&mut rep, t, kind);
                }
                continue;
            }
            let (from_end, to_end) = ends();
            copy_file(fs, from_end, to_end, &src, &dst, &label, &l.backup_dir_for(t), now, &mut rep, rewrite);
        }
    }
    Ok(rep)
}

/// Pushes working copies to the phone accounts `to` (see `PushSource`).
pub fn push(fs: &dyn Fs, l: &Layout, src: &PushSource, to: &[AccountId], now: NaiveDateTime) -> Result<Report, Refused> {
    push_to(fs, l, src, to, |p| p.is_phone(), now)
}

/// Pushes working copies to the PC accounts `to`.
pub fn push_pc(fs: &dyn Fs, l: &Layout, src: &PushSource, to: &[AccountId], now: NaiveDateTime) -> Result<Report, Refused> {
    l.pc_users.as_deref().ok_or(Refused::NoPcClient)?;
    push_to(fs, l, src, to, |p| p == Place::Pc, now)
}

pub fn save_profile(
    fs: &dyn Fs,
    l: &Layout,
    target: &SaveTarget,
    files: &[(FileKind, Vec<u8>)],
    now: NaiveDateTime,
) -> Result<Report, Refused> {
    let mut rep = Report::default();
    match target {
        SaveTarget::Folder { dir, backup_dir } => {
            for (kind, data) in files {
                let name = kind.file_name().to_string();
                let dst = dir.join(&name);
                if unchanged(fs, &dst, data) {
                    rep.ok(format!("Unchanged: {name}"));
                    continue;
                }
                write_target(fs, End::Edited(name.clone()), End::File(dst.clone()), &dst, data, "folder", backup_dir, now, &mut rep);
            }
        }
        SaveTarget::Game(a) => {
            let base = a.base(l).ok_or(Refused::NoPcClient)?;
            ensure_closed(fs)?;
            let label = format!("{} client", a.key());
            let backup_dir = l.backup_dir_for(a);
            let mut cur_ready = None;
            for (kind, data) in files {
                let dst = base.join(kind.file_name());
                if unchanged(fs, &dst, data) {
                    rep.ok(format!("Unchanged: {}", kind.file_name()));
                    continue;
                }
                let edited = End::Edited(kind.file_name().into());
                let to = End::Game { account: a.clone(), name: kind.file_name().into() };
                if !write_target(fs, edited.clone(), to, &dst, data, &label, &backup_dir, now, &mut rep) {
                    continue;
                }
                if !*cur_ready.get_or_insert_with(|| ensure_current(fs, l, a, &mut rep)) {
                    continue;
                }
                let mirror = l.current_path(a, *kind);
                let mirror_label = current_label(a);
                write_target(fs, edited, End::Copy { account: a.clone(), path: mirror.clone() }, &mirror, data, &mirror_label, &backup_dir, now, &mut rep);
            }
        }
    }
    Ok(rep)
}

/// Whether `root` is a folder path without `.` or `..` names (and not empty).
fn plain_root(root: &Path) -> bool {
    let s = root.to_string_lossy().replace('\\', "/");
    !s.is_empty() && !s.split('/').any(|n| n == "." || n == "..")
}

/// Deletes `a`'s game folder, `users/<id>/`, and everything in it, for good. Its
/// working copies (`current/<key>/`) and backups (`osrs_backups/<key>/`) are kept.
/// Refused, with nothing deleted, when the folder is not exactly `<users root>/<decimal
/// id>`, while the game runs (on the PC, the PC client), or when `a` is not a
/// discovered account. Whether the account is open in the editor is the editor's check.
pub fn delete_account(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Result<Report, Refused> {
    let root = l.users_root(a.place).ok_or(Refused::NoPcClient)?;
    let dir = root.join(&a.id);
    let exact = dir.parent() == Some(root) && dir.file_name() == Some(a.id.as_ref());
    if !is_account_id(&a.id) || !plain_root(root) || !exact {
        return Err(Refused::BadPath(dir));
    }
    ensure_closed(fs)?;
    if !discover(fs, l).contains(a) {
        return Err(Refused::UnknownAccount(a.key()));
    }
    let mut rep = Report::default();
    match fs.remove_dir_all(&dir) {
        Ok(()) if !fs.is_dir(&dir) => {
            let text = format!("{}: deleted users/{}/", a.key(), a.id);
            rep.lines.push(ReportLine { ok: true, text, subject: Some(Subject::Deleted(a.clone())) });
        }
        Ok(()) => rep.fail(format!("FAILED to delete {}: it is still there", shown(&dir))),
        Err(e) => rep.fail(format!("FAILED to delete {}: {e}", shown(&dir))),
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::tests::{a, b, bytes, c, cur_file, game_file, layout, norm, now, pc_a, seed_current, seeded, SYNC};
    use crate::fs::MemFs;
    use std::io;

    /// The `src_tag` copy of `from`'s preferences2.dat as pushed over `to`'s `target_tag` one.
    fn moved(src_tag: &str, from: &AccountId, target_tag: &str, to: &AccountId) -> Vec<u8> {
        let target = bytes(target_tag, to, FileKind::Preferences2);
        with_name_of(&bytes(src_tag, from, FileKind::Preferences2), Some(&target)).unwrap()
    }

    fn name_of(b: &[u8]) -> Option<String> {
        osrs_formats::Prefs::read_str(b, crate::accounts::NAME_KEY)
    }

    #[test]
    fn push_to_other_account_keeps_target_name() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let got = fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap();
        assert_eq!(name_of(&got), Some(format!("game:{}", a().key())));
        // Everything but the name is the source's, and the old file is backed up first.
        let (mut x, mut y) = (osrs_formats::Prefs::parse(&got).unwrap(), osrs_formats::Prefs::parse(&bytes("cur", &b(), FileKind::Preferences2)).unwrap());
        x.remove(crate::accounts::NAME_KEY);
        y.remove(crate::accounts::NAME_KEY);
        assert_eq!(x, y);
        assert_eq!(count_under(&fs, &backups(&a())), 3);
        // The PC keeps its own name too.
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(name_of(&fs.get(&game_file(&l, &pc_a(), FileKind::Preferences2)).unwrap()), Some(format!("game:{}", pc_a().key())));
    }

    #[test]
    fn push_each_to_itself_unchanged() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for t in [a(), b(), c()] {
            assert_eq!(fs.get(&game_file(&l, &t, FileKind::Preferences2)).unwrap(), bytes("cur", &t, FileKind::Preferences2));
        }
        // From(itself) is the same.
        push(&fs, &l, &PushSource::From(a()), &[a()], now()).unwrap();
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("cur", &a(), FileKind::Preferences2));
    }

    #[test]
    fn unparseable_source_prefs_fails_that_file_only() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.put(&cur_file(&l, &b(), FileKind::Preferences2), b"\x09garbage");
        let before = snapshot(&fs);
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(rep.lines.iter().any(|x| !x.ok && x.text.contains("preferences2.dat")));
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("game", &a(), FileKind::Preferences2));
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("cur", &b(), FileKind::EntrySwaps));
        // No backup was made for the file that wasn't written.
        assert_eq!(count_under(&fs, &backups(&a())), 2);
        assert_ne!(before, snapshot(&fs));
    }

    fn count_under(fs: &MemFs, prefix: &str) -> usize {
        fs.paths().iter().filter(|p| p.starts_with(prefix)).count()
    }

    fn snapshot(fs: &MemFs) -> Vec<(String, Option<Vec<u8>>)> {
        fs.paths().into_iter().map(|p| { let d = fs.get(&p); (p, d) }).collect()
    }

    fn backups(a: &AccountId) -> String {
        format!("{}/", norm(&layout().backup_dir_for(a)))
    }

    /// Rebuilds `fs` without the file `missing` (MemFs has no delete).
    fn without(fs: &MemFs, missing: &str) -> MemFs {
        let fs2 = MemFs::new();
        for (p, d) in snapshot(fs) {
            if p != missing {
                fs2.put(&p, &d.unwrap());
            }
        }
        fs2
    }

    #[test]
    fn pull_copies_every_account() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for acct in [a(), b(), c()] {
            for k in FileKind::ALL {
                assert_eq!(fs.get(&cur_file(&l, &acct, k)).unwrap(), bytes("game", &acct, k));
            }
            assert_eq!(count_under(&fs, &backups(&acct)), 3);
        }
        // The PC is pull_pc's.
        assert_eq!(fs.get(&cur_file(&l, &pc_a(), FileKind::EntrySwaps)).unwrap(), bytes("old", &pc_a(), FileKind::EntrySwaps));
        let dst = l.current_path(&b(), FileKind::EntrySwaps);
        assert!(rep.lines.iter().any(|x| x.text == format!("Copied entryswaps.dat -> current/u0-{}/", b().id)
            && x.subject
                == Some(Subject::Copied {
                    from: End::Game { account: b(), name: "entryswaps.dat".into() },
                    to: End::Copy { account: b(), path: dst.clone() },
                })));
        let backup = l.backup_dir_for(&c()).join("entryswaps_20261203_100000.dat");
        assert!(rep.lines.iter().any(|x| x.subject == Some(Subject::Backup(backup.clone()))));
    }

    #[test]
    fn pull_with_no_accounts_fails_loudly() {
        let rep = pull(&MemFs::new(), &layout(), now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
    }

    #[test]
    fn no_root_reports_no_root_not_no_accounts() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.set_root(false);
        let before = snapshot(&fs);
        let fail_texts = |rep: &Report| rep.lines.iter().filter(|x| !x.ok).map(|x| x.text.clone()).collect::<Vec<_>>();
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(fail_texts(&rep), vec![NO_ROOT.to_string()], "{:#?}", rep.lines);
        assert_eq!(rep.failures, 1);
        let rep = push(&fs, &l, &PushSource::Each, &[a()], now()).unwrap();
        assert_eq!(fail_texts(&rep), vec![NO_ROOT.to_string()], "{:#?}", rep.lines);
        assert_eq!(before, snapshot(&fs), "nothing written without root");
        assert_eq!(NO_ROOT, "No root access");
        // With root and no account folder, the old line stays.
        let rep = pull(&MemFs::new(), &l, now()).unwrap();
        assert_eq!(fail_texts(&rep), vec!["No account folders found (log in to the game once first)".to_string()]);
        // Root came back ("Check again"): the pull works.
        fs.set_root(true);
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
    }

    #[test]
    fn pull_copies_unparseable_file() {
        let (fs, l) = seeded();
        fs.put(&game_file(&l, &a(), FileKind::Preferences2), b"\x09garbage");
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::Preferences2)).unwrap(), b"\x09garbage");
    }

    #[test]
    fn push_to_ticked_targets_only() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::From(b()), &[a(), c()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            for t in [a(), c()] {
                let want = if k == FileKind::Preferences2 { moved("cur", &b(), "game", &t) } else { bytes("cur", &b(), k) };
                assert_eq!(fs.get(&game_file(&l, &t, k)).unwrap(), want);
            }
            // Untouched: the source's own game folder and the PC.
            assert_eq!(fs.get(&game_file(&l, &b(), k)).unwrap(), bytes("game", &b(), k));
            assert_eq!(fs.get(&game_file(&l, &pc_a(), k)).unwrap(), bytes("game", &pc_a(), k));
        }
        // Backups per target.
        assert_eq!(count_under(&fs, &backups(&a())), 3);
        assert_eq!(count_under(&fs, &backups(&c())), 3);
        assert_eq!(count_under(&fs, &backups(&b())), 0);
        assert!(rep.lines.iter().any(|x| x.text == "Copied entryswaps.dat -> u10-12222222222222222222 client"));
    }

    #[test]
    fn push_refuses_undiscovered_target() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let before = snapshot(&fs);
        // An empty folder, a made-up id, and the PC (not a phone account).
        for bad in [AccountId::new(Place::U0, "555"), AccountId::new(Place::U10, "999"), pc_a()] {
            let r = push(&fs, &l, &PushSource::Each, &[a(), bad.clone()], now());
            assert_eq!(r, Err(Refused::UnknownAccount(bad.key())));
            assert_eq!(before, snapshot(&fs), "nothing written for {bad:?}");
        }
        assert!(!fs.is_dir(Path::new(&format!("{}/999", l.u10_users.display()))), "no users/<id> made");
    }

    #[test]
    fn push_refused_while_game_runs() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.set_running(true);
        let before = snapshot(&fs);
        let r = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], now());
        assert_eq!(r, Err(Refused::GameRunning));
        assert_eq!(before, snapshot(&fs));
        let r = push_pc(&fs, &l, &PushSource::Each, &[pc_a()], now());
        assert_eq!(r, Err(Refused::GameRunning));
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn each_to_itself() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c(), a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for acct in [a(), b(), c()] {
            for k in FileKind::ALL {
                assert_eq!(fs.get(&game_file(&l, &acct, k)).unwrap(), bytes("cur", &acct, k));
            }
            assert_eq!(count_under(&fs, &backups(&acct)), 3, "a repeated target is written once");
        }
    }

    #[test]
    fn push_continues_after_missing_source() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let missing = cur_file(&l, &c(), FileKind::EntrySwapsAlt);
        let fs2 = without(&fs, &missing);
        let rep = push(&fs2, &l, &PushSource::Each, &[a(), c()], now()).unwrap();
        assert_eq!(rep.failures, 1, "{:?}", rep.lines);
        assert!(rep.lines.iter().any(|x| !x.ok && x.text.contains("entryswapsalt.dat") && x.text.contains(&c().key())), "{:?}", rep.lines);
        let written = [a(), c()]
            .iter()
            .flat_map(|t| FileKind::ALL.iter().map(move |k| (t.clone(), *k)))
            .filter(|(t, k)| fs2.get(&game_file(&l, t, *k)) == Some(bytes("cur", t, *k)))
            .count();
        assert_eq!(written, 5);
    }

    #[test]
    fn backup_failure_blocks_overwrite() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.fail_writes_under(&backups(&a()));
        let rep = push(&fs, &l, &PushSource::Each, &[a(), c()], now()).unwrap();
        assert_eq!(rep.failures, 3, "{:?}", rep.lines);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), bytes("game", &a(), k));
            assert_eq!(fs.get(&game_file(&l, &c(), k)).unwrap(), bytes("cur", &c(), k));
        }
        assert!(rep.lines.iter().any(|x| x.text.starts_with("FAILED to back up")));
    }

    #[test]
    fn pc_ops_per_pc_account() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let rep = pull_pc(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&cur_file(&l, &pc_a(), k)).unwrap(), bytes("game", &pc_a(), k));
            // The phone copy of the same id is its own.
            assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("old", &a(), k));
        }
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            let want = if k == FileKind::Preferences2 { moved("old", &a(), "game", &pc_a()) } else { bytes("old", &a(), k) };
            assert_eq!(fs.get(&game_file(&l, &pc_a(), k)).unwrap(), want);
            assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), bytes("game", &a(), k));
        }
        assert_eq!(push_pc(&fs, &l, &PushSource::Each, &[a()], now()), Err(Refused::UnknownAccount(a().key())));
    }

    #[test]
    fn pc_ops_refused_without_pc_users() {
        let fs = MemFs::new();
        let l = Layout::android_default();
        assert!(l.pc_users.is_none());
        assert_eq!(pull_pc(&fs, &l, now()), Err(Refused::NoPcClient));
        assert_eq!(push_pc(&fs, &l, &PushSource::Each, &[pc_a()], now()), Err(Refused::NoPcClient));
    }

    #[test]
    fn save_game_mirrors_to_current_and_skips_unchanged() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let files: Vec<(FileKind, Vec<u8>)> = FileKind::ALL
            .iter()
            .map(|k| if *k == FileKind::EntrySwapsAlt { (*k, bytes("game", &b(), *k)) } else { (*k, bytes("new", &b(), *k)) })
            .collect();
        let rep = save_profile(&fs, &l, &SaveTarget::Game(b()), &files, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        for k in [FileKind::EntrySwaps, FileKind::Preferences2] {
            assert_eq!(fs.get(&game_file(&l, &b(), k)).unwrap(), bytes("new", &b(), k));
            assert_eq!(fs.get(&cur_file(&l, &b(), k)).unwrap(), bytes("new", &b(), k));
            assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), bytes("game", &a(), k), "other u0 account untouched");
        }
        let alt = FileKind::EntrySwapsAlt;
        assert_eq!(fs.get(&game_file(&l, &b(), alt)).unwrap(), bytes("game", &b(), alt));
        assert_eq!(fs.get(&cur_file(&l, &b(), alt)).unwrap(), bytes("old", &b(), alt));
        assert!(rep.lines.iter().any(|x| x.text == "Unchanged: entryswapsalt.dat"));
        // Two game backups and two mirror backups.
        assert_eq!(count_under(&fs, &backups(&b())), 4);
    }

    #[test]
    fn save_game_never_creates_an_account_folder() {
        let (fs, l) = seeded();
        let ghost = AccountId::new(Place::U0, "42");
        let rep = save_profile(&fs, &l, &SaveTarget::Game(ghost.clone()), &[(FileKind::EntrySwaps, b"x".to_vec())], now()).unwrap();
        assert_eq!(rep.failures, 1, "{:?}", rep.lines);
        assert!(!fs.is_dir(&ghost.base(&l).unwrap()));
    }

    #[test]
    fn force_close_stops_and_rechecks() {
        let fs = MemFs::new();
        fs.set_running(true);
        let rep = force_close_game(&fs);
        assert_eq!(fs.stops(), 1);
        assert_eq!(rep.failures, 0);
        assert_eq!(rep.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["Game closed."]);
        assert!(!fs.game_running().unwrap());
    }

    #[test]
    fn force_close_reports_still_running() {
        struct Stubborn(MemFs);
        impl Fs for Stubborn {
            fn read(&self, p: &Path) -> io::Result<Vec<u8>> { self.0.read(p) }
            fn write(&self, p: &Path, d: &[u8]) -> io::Result<()> { self.0.write(p, d) }
            fn info(&self, p: &Path) -> io::Result<Option<crate::FileInfo>> { self.0.info(p) }
            fn is_dir(&self, p: &Path) -> bool { self.0.is_dir(p) }
            fn create_dir_all(&self, p: &Path) -> io::Result<()> { self.0.create_dir_all(p) }
            fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> { self.0.fix_app_perms(p) }
            fn game_running(&self) -> io::Result<bool> { Ok(true) }
            fn stop_game(&self) -> io::Result<()> { self.0.stop_game() }
            fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> { self.0.list_dir(p) }
            fn remove_dir_all(&self, p: &Path) -> io::Result<()> { self.0.remove_dir_all(p) }
        }
        let rep = force_close_game(&Stubborn(MemFs::new()));
        assert_eq!(rep.failures, 1);
        assert_eq!(rep.lines[0].text, "The game is still running.");
        assert!(!rep.lines[0].ok);
    }

    #[test]
    fn save_refused_when_game_running() {
        let (fs, l) = seeded();
        fs.set_running(true);
        let before = snapshot(&fs);
        let files = vec![(FileKind::EntrySwaps, b"zzz".to_vec())];
        let r = save_profile(&fs, &l, &SaveTarget::Game(c()), &files, now());
        assert_eq!(r.unwrap_err(), Refused::GameRunning);
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn save_to_folder_with_game_names_and_status_rows() {
        let (fs, l) = seeded();
        fs.mkdir("/out");
        let files = vec![(FileKind::EntrySwaps, b"abc".to_vec())];
        fs.put("/out/entryswaps.dat", b"old");
        let target = SaveTarget::Folder { dir: PathBuf::from("/out"), backup_dir: PathBuf::from("/bk") };
        let rep = save_profile(&fs, &l, &target, &files, now()).unwrap();
        assert_eq!(rep.failures, 0);
        assert_eq!(fs.get("/out/entryswaps.dat").unwrap(), b"abc");
        assert_eq!(fs.get("/bk/entryswaps_20261203_100000.dat").unwrap(), b"old");
        // current/<key>/ with game names.
        let cur = SaveTarget::current(&l, &b());
        fs.mkdir(&norm(&l.current_copies(&b())));
        save_profile(&fs, &l, &cur, &files, now()).unwrap();
        assert_eq!(fs.get(&cur_file(&l, &b(), FileKind::EntrySwaps)).unwrap(), b"abc");
        assert!(cur.is_current_of(&l, &b()) && !cur.is_current_of(&l, &a()));
        assert!(!target.is_current_of(&l, &b()));
        // The original u0 account's working copies are a folder like any other's.
        let SaveTarget::Folder { dir, backup_dir } = SaveTarget::current(&l, &a()) else { panic!() };
        assert_eq!((dir, backup_dir), (l.current_dir().join(a().key()), l.backup_dir_for(&a())));

        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"x");
        let rows = status(&fs, &l);
        assert_eq!(rows.len(), 12, "four accounts");
        let r = rows.iter().find(|r| r.account == a() && r.kind == FileKind::EntrySwaps).unwrap();
        assert_eq!(r.info.as_ref().unwrap().size, 1);
        assert!(r.dir_found);
        assert!(rows.iter().any(|r| r.account == pc_a()));
    }

    #[test]
    fn every_account_uses_its_own_folder() {
        let (fs, l) = seeded();
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        // The original u0/u10 accounts as any other: current/<key>/ with game names.
        for (acct, key) in [(a(), "u0-5555555555555555555"), (c(), "u10-12222222222222222222"), (b(), &format!("u0-{}", b().id) as &str)] {
            let copy = format!("{SYNC}/current/{key}/entryswaps.dat");
            assert_eq!(fs.get(&copy).unwrap(), bytes("game", &acct, FileKind::EntrySwaps));
            assert!(rep.lines.iter().any(|x| x.text == format!("Copied entryswaps.dat -> current/{key}/")), "{key}");
        }
        assert!(!fs.paths().iter().any(|p| p.strip_prefix(&format!("{SYNC}/current/")).is_some_and(|r| !r.contains('/'))), "no flat copies");
        // Push the original u0 copy to the other u0 account and back.
        let rep = push(&fs, &l, &PushSource::From(a()), &[b()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &b(), FileKind::EntrySwaps)).unwrap(), bytes("game", &a(), FileKind::EntrySwaps));
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("game", &a(), FileKind::Preferences2));
        // Backups: osrs_backups/<key> for each.
        assert_eq!(count_under(&fs, &format!("{SYNC}/osrs_backups/{}/", a().key())), 3);
        assert_eq!(count_under(&fs, &format!("{SYNC}/osrs_backups/u0-{}/", b().id)), 3);
        assert!(!fs.paths().iter().any(|p| p.starts_with(&format!("{SYNC}/osrs_backups/u0/"))));
    }

    /// The PC flows touch only the PC accounts' copies, even the u0 account sharing the
    /// PC account's id.
    #[test]
    fn pc_flows_leave_the_phone_copies_alone() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let phone = |fs: &MemFs| -> Vec<(String, Option<Vec<u8>>)> {
            snapshot(fs).into_iter().filter(|(p, _)| [a(), b(), c()].iter().any(|x| p.contains(&x.key()))).collect()
        };
        let before = phone(&fs);
        assert_eq!(before.len(), 9);
        let rep = pull_pc(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let rep = push_pc(&fs, &l, &PushSource::Each, &[pc_a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(phone(&fs), before);
        let pc_copy = format!("{SYNC}/current/pc-5555555555555555555/entryswaps.dat");
        assert_eq!(fs.get(&pc_copy).unwrap(), bytes("game", &pc_a(), FileKind::EntrySwaps));
        // Only an explicit From(u0) push reads the u0 copy into the PC.
        push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], now()).unwrap();
        assert_eq!(fs.get(&game_file(&l, &pc_a(), FileKind::EntrySwaps)).unwrap(), bytes("cur", &a(), FileKind::EntrySwaps));
        assert_eq!(phone(&fs), before);
    }

    #[test]
    fn missing_account_file_is_a_neutral_skip() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let fs = without(&fs, &game_file(&l, &b(), FileKind::EntrySwapsAlt));
        let skip = format!("u0-{}: no entryswapsalt.dat (skipped)", b().id);
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let skipped = Subject::Skipped { account: b(), name: "entryswapsalt.dat".into() };
        assert!(rep.lines.iter().any(|x| x.ok && x.text == skip && x.subject == Some(skipped.clone())), "{:#?}", rep.lines);
        assert_eq!(fs.get(&cur_file(&l, &b(), FileKind::EntrySwapsAlt)).unwrap(), bytes("cur", &b(), FileKind::EntrySwapsAlt));
        // Push with no copy of the file either: skipped, nothing made in the game folder.
        let fs = without(&fs, &cur_file(&l, &b(), FileKind::EntrySwapsAlt));
        let rep = push(&fs, &l, &PushSource::Each, &[b()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(rep.lines.iter().any(|x| x.ok && x.subject == Some(skipped.clone())), "{:#?}", rep.lines);
        assert!(fs.get(&game_file(&l, &b(), FileKind::EntrySwapsAlt)).is_none(), "nothing to create it from");
        // A missing source copy for a file the account has is still a failure.
        let fs = without(&fs, &cur_file(&l, &b(), FileKind::EntrySwaps));
        let rep = push(&fs, &l, &PushSource::Each, &[b()], now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &b(), FileKind::EntrySwaps)).unwrap(), bytes("game", &b(), FileKind::EntrySwaps));
    }

    /// `seeded` plus working copies, backups, and more in `a`'s game folder than the
    /// three files (a sub-folder too).
    fn seeded_for_delete() -> (MemFs, Layout) {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        for acct in [a(), pc_a()] {
            fs.put(&format!("{}entryswaps_20261201_120000.dat", backups(&acct)), b"bk");
        }
        let base = norm(&a().base(&l).unwrap());
        fs.put(&format!("{base}/other.dat"), b"o");
        fs.put(&format!("{base}/sub/deep.dat"), b"d");
        (fs, l)
    }

    fn under(fs: &MemFs, dir: &str) -> Vec<String> {
        fs.paths().into_iter().filter(|p| p.starts_with(&format!("{dir}/"))).collect()
    }

    #[test]
    fn delete_removes_only_that_folder() {
        let (fs, l) = seeded_for_delete();
        let base = norm(&a().base(&l).unwrap());
        let before = snapshot(&fs);
        let rep = delete_account(&fs, &l, &a()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let text = format!("{}: deleted users/{}/", a().key(), a().id);
        assert_eq!(rep.lines, vec![ReportLine { ok: true, text, subject: Some(Subject::Deleted(a())) }]);
        // users/<id>/ and everything in it is gone.
        assert!(under(&fs, &base).is_empty(), "{:?}", under(&fs, &base));
        assert!(!fs.is_dir(Path::new(&base)));
        // Everything else is as it was: the working copies, the backups, the PC
        // account with the same id, the other accounts.
        let kept: Vec<_> = before.into_iter().filter(|(p, _)| !p.starts_with(&format!("{base}/"))).collect();
        assert_eq!(snapshot(&fs), kept);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("cur", &a(), k), "current/<key>/ kept");
            assert_eq!(fs.get(&game_file(&l, &pc_a(), k)).unwrap(), bytes("game", &pc_a(), k));
        }
        assert_eq!(fs.get(&format!("{}entryswaps_20261201_120000.dat", backups(&a()))).unwrap(), b"bk", "osrs_backups/<key>/ kept");
        assert!(fs.is_dir(Path::new(&norm(&l.u0_users))), "the users root stays");
        assert_eq!(discover(&fs, &l), vec![b(), c(), pc_a()]);
        // Deleting the PC account's folder leaves the phone's alone, and the PC's copies.
        let rep = delete_account(&fs, &l, &pc_a()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(discover(&fs, &l), vec![b(), c()]);
        assert_eq!(fs.get(&cur_file(&l, &pc_a(), FileKind::EntrySwaps)).unwrap(), bytes("cur", &pc_a(), FileKind::EntrySwaps));
        assert_eq!(fs.get(&format!("{}entryswaps_20261201_120000.dat", backups(&pc_a()))).unwrap(), b"bk");
    }

    #[test]
    fn delete_refused_while_game_runs() {
        let (fs, l) = seeded_for_delete();
        fs.set_running(true);
        let before = snapshot(&fs);
        assert_eq!(delete_account(&fs, &l, &a()), Err(Refused::GameRunning));
        assert_eq!(delete_account(&fs, &l, &pc_a()), Err(Refused::GameRunning), "the PC client's guard too");
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn delete_refused_undiscovered() {
        let (fs, l) = seeded_for_delete();
        let before = snapshot(&fs);
        // An empty folder (not an account the game made), a made-up id, files that aren't ours.
        for bad in [AccountId::new(Place::U0, "555"), AccountId::new(Place::U10, "999"), AccountId::new(Place::U10, "777")] {
            assert_eq!(delete_account(&fs, &l, &bad), Err(Refused::UnknownAccount(bad.key())));
        }
        assert!(fs.is_dir(Path::new(&format!("{}/555", norm(&l.u0_users)))), "the empty folder stays");
        // No PC client on this machine.
        let mut phone = l.clone();
        phone.pc_users = None;
        assert_eq!(delete_account(&fs, &phone, &pc_a()), Err(Refused::NoPcClient));
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn delete_refused_bad_path() {
        let (fs, l) = seeded_for_delete();
        let before = snapshot(&fs);
        for id in ["", "12a", "../5555555555555555555", "5555555555555555555/..", "1/2", ".", "123456789012345678901"] {
            let bad = AccountId::new(Place::U0, id);
            assert!(matches!(delete_account(&fs, &l, &bad), Err(Refused::BadPath(_))), "{id:?}");
        }
        // A users root that isn't a plain folder path: refused before anything runs.
        for root in ["", "/data/user/0/../0/com.jagex.oldscape.android/files/Old School Runescape/users", "./users"] {
            let mut odd = l.clone();
            odd.u0_users = PathBuf::from(root);
            let r = delete_account(&fs, &odd, &a());
            assert_eq!(r, Err(Refused::BadPath(odd.u0_users.join(&a().id))), "{root:?}");
        }
        assert_eq!(before, snapshot(&fs));
    }

    /// Copying the main account's swaps to an alt that never saved any: the file is
    /// created in the alt's (discovered) game folder through the normal write path.
    #[test]
    fn push_creates_a_file_the_target_lacks() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let fs = without(&fs, &game_file(&l, &b(), FileKind::EntrySwaps));
        let rep = push(&fs, &l, &PushSource::From(a()), &[b()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &b(), FileKind::EntrySwaps)).unwrap(), bytes("cur", &a(), FileKind::EntrySwaps));
        let created = rep.lines.iter().find(|x| x.text == format!("Created entryswaps.dat in u0-{} client", b().id)).expect("a created line");
        let from = End::Copy { account: a(), path: l.current_path(&a(), FileKind::EntrySwaps) };
        let to = End::Game { account: b(), name: "entryswaps.dat".into() };
        assert_eq!(created.subject, Some(Subject::Created { from, to }));
        // Nothing to back up for the new file; the other two are backed up as usual.
        assert_eq!(count_under(&fs, &backups(&b())), 2);
        // The same on the PC, and the account folder itself is never made.
        let fs = without(&fs, &game_file(&l, &pc_a(), FileKind::Preferences2));
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        // A created preferences2.dat has no name to keep: it is empty.
        let made = fs.get(&game_file(&l, &pc_a(), FileKind::Preferences2)).unwrap();
        assert_eq!(made, with_name_of(&bytes("cur", &a(), FileKind::Preferences2), None).unwrap());
        assert_eq!(osrs_formats::Prefs::read_str(&made, crate::accounts::NAME_KEY).as_deref(), Some(""));
        let ghost = AccountId::new(Place::U10, "999");
        assert_eq!(push(&fs, &l, &PushSource::From(a()), std::slice::from_ref(&ghost), now()), Err(Refused::UnknownAccount(ghost.key())));
        assert!(!fs.is_dir(&ghost.base(&l).unwrap()));
    }
}
