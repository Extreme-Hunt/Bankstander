use crate::accounts::{discover, with_name_of};
use crate::backup::{BackupSet, BackupTo};
use crate::fs::{FileInfo, Fs};
use crate::layout::{is_account_id, AccountId, FileKind, Layout, Place};
use crate::synced::{content_hash, Conflict, Found, Side, Unchecked};
use chrono::{DateTime, Utc};
use std::fmt;
use std::io;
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
    /// No backup was written: the newest one, here, already held the same bytes.
    BackupThere(PathBuf),
    /// A delete removed `account`'s game folder, `users/<id>/` (`game`), its working
    /// copies, `current/<key>/` (`copy`), its backups, `osrs_backups/<key>/` (`backups`),
    /// and took its line out of `removed-accounts.txt` (`unlisted`).
    Deleted { account: AccountId, game: bool, copy: bool, backups: bool, unlisted: bool },
    /// Before a restore wrote over it, the copy's `name` was backed up to `to` (`made`:
    /// just now; else `to`, its newest backup, already held the same bytes).
    BackedUp { name: String, to: PathBuf, made: bool },
    /// A restore wrote `files` (game file names) from `account`'s backups made `at` into
    /// its copy, `current/<key>/`.
    Restored { account: AccountId, files: Vec<String>, at: DateTime<Utc> },
    /// A restore into `account`'s copy stopped when writing `file` failed, after writing
    /// `done`; `backups` are the names of the backups it made of the copy's files first.
    RestoreStopped { account: AccountId, file: String, done: Vec<String>, backups: Vec<String> },
    /// Backup retention deleted `count` old backups of `account`'s `kind` file from
    /// `osrs_backups/<key>/` (see `retention`), the oldest made `oldest`, the newest
    /// `newest`. Their names are in the log, not in the report.
    Pruned { account: AccountId, kind: FileKind, count: usize, oldest: DateTime<Utc>, newest: DateTime<Utc> },
    /// Backup retention deleted none of `account`'s `kind` backups: the one this
    /// operation made is not among the newest N by the instants their names say, so the
    /// clock looks set back (pruning would delete it next time).
    PruneSkipped { account: AccountId, kind: FileKind },
}

/// One line of a [`Report`]. A line with a `subject` is worded by the UI from it (the
/// editor's Sync screen names accounts and paths its own way); its `text` is a plain
/// account-key wording for logs and tests. A line without one shows its `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportLine {
    pub ok: bool,
    pub text: String,
    pub subject: Option<Subject>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<ReportLine>,
    /// Missing or failed items. Old backups that
    /// backup retention could not delete are counted here too (they are failed lines),
    /// and also in `prune_failures`.
    pub failures: usize,
    /// How many of `failures` are old backups that retention could not delete after the
    /// operation. They don't make the operation itself fail (see [`Report::op_failures`]).
    pub prune_failures: usize,
    /// How many of `failures` are sync records (`current/<key>/synced.txt`, see `synced`)
    /// that could not be written after the files were. Like `prune_failures`, they don't
    /// make the operation fail.
    pub record_failures: usize,
}

impl Report {
    pub(crate) fn ok(&mut self, text: String) {
        self.lines.push(ReportLine { ok: true, text, subject: None });
    }
    /// A failed item; it is logged too.
    pub fn fail(&mut self, text: String) {
        log::warn!("{text}");
        self.failures += 1;
        self.lines.push(ReportLine { ok: false, text, subject: None });
    }
    /// An old backup that retention could not delete: a failed line, but not a failure
    /// of the operation that ran before the prune (see [`Report::op_failures`]).
    pub(crate) fn fail_prune(&mut self, text: String) {
        self.fail(text);
        self.prune_failures += 1;
    }
    /// A sync record that could not be written: a failed line, but not a failure of the
    /// pull or push whose files were written (see [`Report::op_failures`]).
    pub(crate) fn fail_record(&mut self, text: String) {
        self.fail(text);
        self.record_failures += 1;
    }
    /// The operation's own failures: every failed item except old backups that
    /// retention could not delete afterwards and sync records that could not be written.
    /// Whether a Save, Pull, Push or Restore succeeded is decided by these alone.
    pub fn op_failures(&self) -> usize {
        self.failures - self.prune_failures - self.record_failures
    }
    /// A failed item whose text holds what the user typed: `logged`, without it, is
    /// logged instead.
    pub fn fail_private(&mut self, text: String, logged: &str) {
        log::warn!("{logged}");
        self.failures += 1;
        self.lines.push(ReportLine { ok: false, text, subject: None });
    }
    fn backup(&mut self, b: crate::backup::Backed) {
        let (text, subject) = if b.made {
            (format!("Backup: {}", shown(&b.path)), Subject::Backup(b.path))
        } else {
            (format!("Backup already there: {}", shown(&b.path)), Subject::BackupThere(b.path))
        };
        self.lines.push(ReportLine { ok: true, text, subject: Some(subject) });
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    GameRunning,
    /// Root access (`su`) is missing, refused or failed: on the phone nothing can be
    /// checked or written ([`NO_ROOT`]).
    NoRoot,
    NoPcClient,
    /// A push target that isn't a discovered account folder (its key).
    UnknownAccount(String),
    /// A folder to delete that is not exactly `<users root>/<decimal id>`,
    /// `<sync folder>/current/<key>` or `<sync folder>/osrs_backups/<key>`.
    BadPath(PathBuf),
    /// A check or read the run depends on failed (not "nothing there"): the message says
    /// which and why. Nothing was changed.
    CheckFailed(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::GameRunning => write!(f, "The game is running; close it first"),
            Refused::NoRoot => write!(f, "{NO_ROOT}"),
            Refused::NoPcClient => write!(f, "No PC client was found on this machine"),
            Refused::UnknownAccount(key) => {
                write!(f, "No game folder for account {key}; log in with it there once first")
            }
            Refused::BadPath(p) => write!(f, "{} is not one of an account's folders; nothing was deleted", shown(p)),
            Refused::CheckFailed(why) => write!(f, "{why}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct StatusRow {
    pub account: AccountId,
    pub kind: FileKind,
    /// `Ok(None)` when the file is missing; `Err` (why) when it couldn't be checked,
    /// which is not "missing".
    pub info: Result<Option<FileInfo>, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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

    /// How a folder opened on the desktop is saved, always with the game's file names,
    /// and the layout it belongs to:
    /// - `current/<key>/` backs up into `osrs_backups/<key>/` beside it;
    /// - any other folder into the sync folder `sync_dir`'s `osrs_backups/pc-<id>/`
    ///   when it is named like an account (`users/<id>`); a folder named like an account key
    ///   (`u0-<id>`) elsewhere goes into `osrs_backups/folder-<name>/`; else
    ///   `osrs_backups/<folder name>/` (`None` without a `sync_dir`).
    pub fn for_folder(dir: &Path, sync_dir: Option<&Path>) -> Option<(SaveTarget, Layout)> {
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let account = AccountId::from_key(&name(dir));
        if let (Some(a), Some(cur)) = (&account, dir.parent().filter(|p| name(p) == "current")) {
            let l = Layout::windows_default(cur.parent()?.to_path_buf());
            let target = SaveTarget::Folder { dir: dir.to_path_buf(), backup_dir: l.backup_dir_for(a) };
            return Some((target, l));
        }
        let l = Layout::windows_default(sync_dir?.to_path_buf());
        let backup_dir = match name(dir) {
            id if is_account_id(&id) => l.backup_dir_for(&AccountId::new(Place::Pc, &id)),
            // Named like an account but not one of ours: apart, so it is never taken for
            // that account's backups (`folder-…` is not an account key).
            n if AccountId::from_key(&n).is_some() => l.backups_root().join(format!("folder-{n}")),
            n if n.is_empty() => l.backups_root().join("folder"),
            n => l.backups_root().join(n),
        };
        Some((SaveTarget::Folder { dir: dir.to_path_buf(), backup_dir }, l))
    }
}

/// The failure line of a pull or push when `su` is missing, refused or fails.
pub const NO_ROOT: &str = "No root access";

fn shown(p: &Path) -> String {
    p.display().to_string()
}

/// Why an `Fs` call failed, for a report line: the error's own text (an OS error, or what
/// `su` said), except for the causes people can act on, said plainly.
pub(crate) fn why(e: &io::Error) -> String {
    let text = e.to_string();
    match e.kind() {
        io::ErrorKind::TimedOut => "root access did not answer in time; tap Check again".into(),
        io::ErrorKind::StorageFull => "the storage is full".into(),
        _ if text.contains("No space left on device") => "the storage is full".into(),
        _ => text,
    }
}

/// The line of a force close that worked.
pub const GAME_CLOSED: &str = "Game closed.";
/// The failure line when the game is still found after a force close.
pub const GAME_STILL_RUNNING: &str = "The game is still running.";

/// Force-stops the game, then checks it is gone. Nothing is retried afterwards.
pub fn force_close_game(fs: &dyn Fs) -> Report {
    let mut rep = Report::default();
    match fs.stop_game() {
        Err(e) => rep.fail(why(&e)),
        Ok(()) if matches!(fs.game_running(), Ok(false)) => rep.ok(GAME_CLOSED.to_string()),
        Ok(()) => rep.fail(GAME_STILL_RUNNING.to_string()),
    }
    rep
}

/// Refused without root (the game check couldn't run), and while the game runs. An
/// unreadable process list is treated as "running", the safe answer.
fn ensure_closed(fs: &dyn Fs) -> Result<(), Refused> {
    if !fs.root_ok() {
        Err(Refused::NoRoot)
    } else if fs.game_running().unwrap_or(true) {
        Err(Refused::GameRunning)
    } else {
        Ok(())
    }
}

/// Backs up `dst` (into `bk`'s folder, in the operation's round), writes `data` over it
/// and fixes permissions. Problems are recorded in `rep` rather than aborting. Returns
/// whether the write happened. `from` names the source and `to` names `dst`; `label` is
/// `dst` for people.
#[allow(clippy::too_many_arguments)]
fn write_target(
    fs: &dyn Fs,
    from: End,
    to: End,
    dst: &Path,
    data: &[u8],
    label: &str,
    bk: BackupTo,
    now: DateTime<Utc>,
    rep: &mut Report,
) -> bool {
    let name = from.name();
    if let Some(dir) = dst.parent() {
        match fs.is_dir(dir) {
            Ok(true) => {}
            Ok(false) => {
                rep.fail(match &to {
                    End::Game { account, .. } => {
                        format!("{}: {name} not written: its game folder {} is gone; log in with it there once first", account.key(), shown(dir))
                    }
                    _ => format!("{name} not written: the folder {} is gone", shown(dir)),
                });
                return false;
            }
            Err(e) => {
                rep.fail(format!("{name} not written: could not check the folder {}: {}", shown(dir), why(&e)));
                return false;
            }
        }
    }
    match crate::backup::backup_to(fs, dst, bk, now) {
        Ok(Some(b)) => rep.backup(b),
        Ok(None) => {}
        Err(e) => {
            rep.fail(format!("Could not back up {}, not overwriting it: {}", shown(dst), why(&e)));
            return false;
        }
    }
    if let Err(e) = fs.write(dst, data) {
        rep.fail(format!("Could not copy {name} -> {label}: {}", why(&e)));
        return false;
    }
    match fs.fix_app_perms(dst) {
        Ok(Some(w)) => rep.ok(format!("Warning: {w}")),
        Ok(None) => {}
        Err(e) => rep.ok(format!("Warning: couldn't set the owner and permissions of {}: {}", shown(dst), why(&e))),
    }
    rep.lines.push(ReportLine {
        ok: true,
        text: format!("Copied {name} -> {label}"),
        subject: Some(Subject::Copied { from, to }),
    });
    true
}

/// A file's bytes: `None` if it is missing.
type Bytes = io::Result<Option<Vec<u8>>>;

/// The bytes of `p`; `None` if it is missing, also when it goes between the check and
/// the read.
fn read_if_there(fs: &dyn Fs, p: &Path) -> Bytes {
    if fs.info(p)?.is_none() {
        return Ok(None);
    }
    match fs.read(p) {
        Ok(d) => Ok(Some(d)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Why `data`, a `kind` file, looks damaged, if it does: empty, or a preferences2.dat cut
/// short or not in the known format (malformed, or more bytes after its end). A version
/// or record type the parser doesn't know is not damage: such files still move (a game
/// update may write them). An entry swap file is also damaged when its first line isn't
/// `1` or its bytes don't end in a newline (cut short); the parser itself stays lenient.
fn damaged(kind: FileKind, data: &[u8]) -> Option<String> {
    use osrs_formats::FormatError;
    if data.is_empty() {
        return Some("it is empty".into());
    }
    match kind {
        FileKind::Preferences2 => match osrs_formats::Prefs::parse(data) {
            Err(e @ FormatError::Truncated { .. }) => Some(format!("it is cut short: {e}")),
            Err(e @ FormatError::Malformed { .. }) => Some(format!("it is not in the known format: {e}")),
            _ => None,
        },
        FileKind::EntrySwaps | FileKind::EntrySwapsAlt => {
            if data.split(|b| *b == b'\n').next() != Some(b"1") {
                Some("its first line is not 1".into())
            } else if !data.ends_with(b"\n") {
                Some("it is cut short: it does not end in a newline".into())
            } else {
                None
            }
        }
    }
}

/// Writes `data` over `dst` (see `write_target`), unless `dst` already holds exactly
/// that: then nothing is written or backed up, and it says "Unchanged". `created`: `dst`
/// was missing, and the line says it was created. `from` names the source, `to` names
/// `dst`. Returns whether `dst` now holds `data` (written, or unchanged).
#[allow(clippy::too_many_arguments)]
fn put(fs: &dyn Fs, (from, to): (End, End), dst: &Path, data: &[u8], label: &str, bk: BackupTo, now: DateTime<Utc>, rep: &mut Report, created: bool) -> bool {
    let name = to.name();
    if !created && unchanged(fs, dst, data) {
        rep.ok(format!("Unchanged: {name} in {label}"));
        return true;
    }
    if !write_target(fs, from, to, dst, data, label, bk, now, rep) {
        return false;
    }
    if created {
        let line = rep.lines.last_mut().expect("a written copy reports a line");
        if let Some(Subject::Copied { from, to }) = line.subject.take() {
            line.text = format!("Created {name} in {label}");
            line.subject = Some(Subject::Created { from, to });
        }
    }
    true
}

/// One file synced by a pull or push: its kind, the hash of the game file now, and of
/// the copy now (`None`: keep what the record says, a push from another account's copy).
type SyncedNow = (FileKind, u64, Option<u64>);

/// Brings `a`'s sync record in line with the files `done` synced, in one write. An account
/// without a copy folder gets none (no folder is made for it). A record that can't be
/// written is a failed line, but not a failure of the run (see `Report::fail_record`).
fn record_synced(fs: &dyn Fs, l: &Layout, a: &AccountId, done: &[SyncedNow], rep: &mut Report) {
    if done.is_empty() {
        return;
    }
    let failed = |rep: &mut Report, e: &io::Error| rep.fail_record(format!("Could not record the sync state of {}: {}", a.key(), why(e)));
    match fs.is_dir(&l.current_copies(a)) {
        Ok(true) => {}
        Ok(false) => return,
        Err(e) => return failed(rep, &e),
    }
    // A record that can't be read is not written over with this run's lines alone: the
    // other files' lines would be lost. It stays as it is, and the line says so.
    let mut record = match crate::synced::read_strict(fs, l, a) {
        Ok(r) => r,
        Err(e) => return failed(rep, &e),
    };
    for (kind, game, copy) in done {
        let copy = copy.or_else(|| record.get(kind).and_then(|s| s.copy));
        record.insert(*kind, crate::synced::Synced { game: *game, copy });
    }
    if let Err(e) = crate::synced::write(fs, l, a, &record) {
        failed(rep, &e);
    }
}

/// The round one operation's backups into `dir` share (see `BackupTo`), free for every
/// one of `files`, from round `from` on; `None` (and reported) if `dir` can't be read.
fn backup_round<'a>(fs: &dyn Fs, dir: &'a Path, files: &[PathBuf], now: DateTime<Utc>, from: u32, rep: &mut Report) -> Option<BackupTo<'a>> {
    match BackupTo::free(fs, dir, files, now, from) {
        Ok(bk) => Some(bk),
        Err(e) => {
            rep.fail(format!("Could not check the backups in {}: {}; nothing written there", shown(dir), why(&e)));
            None
        }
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


/// Makes the folder holding `a`'s working copies; false (and reported) if it can't be made.
fn ensure_current(fs: &dyn Fs, l: &Layout, a: &AccountId, rep: &mut Report) -> bool {
    let cur = l.current_copies(a);
    if let Err(e) = fs.create_dir_all(&cur) {
        rep.fail(format!("Could not create {}: {}", shown(&cur), why(&e)));
        return false;
    }
    true
}

fn unchanged(fs: &dyn Fs, dst: &Path, data: &[u8]) -> bool {
    matches!(fs.read(dst), Ok(d) if d == data)
}

/// The three files of every discovered account, except removed ones. An unreadable
/// `removed-accounts.txt` is an error, not "none removed".
pub fn status(fs: &dyn Fs, l: &Layout) -> io::Result<Vec<StatusRow>> {
    let removed = crate::removed::try_read(fs, l)?;
    let kept: Vec<AccountId> = discover(fs, l).accounts.into_iter().filter(|a| !removed.contains(a)).collect();
    Ok(status_for(fs, l, &kept))
}

/// The three files of each of `accts` (already discovered).
pub fn status_for(fs: &dyn Fs, l: &Layout, accts: &[AccountId]) -> Vec<StatusRow> {
    let mut rows = Vec::new();
    for account in accts {
        let Some(base) = account.base(l) else { continue };
        for kind in FileKind::ALL {
            let info = fs.info(&base.join(kind.file_name())).map_err(|e| why(&e));
            rows.push(StatusRow { account: account.clone(), kind, info });
        }
    }
    rows
}

/// Copies the game files of each account `mine` picks out (discovered, not removed) to its
/// working copy (`Layout::current_path`), backing up the old copy. A file the account
/// doesn't have is skipped, and so is one that looks damaged (see `damaged`): the game
/// may run and be writing it, and only then does the line say to close it. With none, it says why: none found, or all of them on
/// `side` ("this phone", "this PC") removed. A place whose accounts couldn't be listed
/// gets its own failed line. An unreadable `removed-accounts.txt` fails the whole run
/// with nothing pulled (it can't be told which accounts are removed). Each account's sync
/// record is brought in line with the files it now has as pulled (see `record_synced`).
fn pull_accounts(fs: &dyn Fs, l: &Layout, mine: impl Fn(Place) -> bool, side: &str, now: DateTime<Utc>, rep: &mut Report) {
    if !fs.root_ok() {
        rep.fail(NO_ROOT.into());
        return;
    }
    let removed = match crate::removed::try_read(fs, l) {
        Ok(r) => r,
        Err(e) => {
            rep.fail(format!("Could not read removed-accounts.txt, nothing was pulled: {}", why(&e)));
            return;
        }
    };
    let discovered = discover(fs, l);
    let found: Vec<AccountId> = discovered.accounts.into_iter().filter(|a| mine(a.place)).collect();
    let mut listing_failed = false;
    for (place, e) in discovered.failed.iter().filter(|(p, _)| mine(*p)) {
        listing_failed = true;
        rep.fail(format!("Could not read the accounts on {}: {e}", place.label()));
    }
    let accts: Vec<AccountId> = found.iter().filter(|a| !removed.contains(a)).cloned().collect();
    if found.is_empty() && listing_failed {
        // Said above: not that there are none.
    } else if found.is_empty() {
        rep.fail(fs.root_note().unwrap_or_else(|| "No account folders found (log in to the game once first)".into()));
    } else if accts.is_empty() {
        rep.ok(format!("All accounts on {side} are removed (see Removed accounts)."));
    }
    // Asked only once a game file looks damaged; a failed check counts as running.
    let mut running = None;
    for a in &accts {
        let Some(base) = a.base(l) else { continue };
        if !ensure_current(fs, l, a, rep) {
            continue;
        }
        let label = current_label(a);
        let backup_dir = l.backup_dir_for(a);
        let dsts: Vec<PathBuf> = FileKind::ALL.iter().map(|k| l.current_path(a, *k)).collect();
        let Some(bk) = backup_round(fs, &backup_dir, &dsts, now, 1, rep) else { continue };
        let mut done: Vec<SyncedNow> = Vec::new();
        for kind in FileKind::ALL {
            let (src, dst) = (base.join(kind.file_name()), l.current_path(a, kind));
            if !game_has(fs, a, kind, &src, rep) {
                continue;
            }
            let data = match read_if_there(fs, &src) {
                Ok(Some(d)) => d,
                Ok(None) => {
                    rep.fail(format!("{}: {} not copied: the game file {} went away while it was read", a.key(), kind.file_name(), shown(&src)));
                    continue;
                }
                Err(e) => {
                    rep.fail(format!("Could not read {}: {}", shown(&src), why(&e)));
                    continue;
                }
            };
            // The game may run during a pull, and be writing this file right now.
            if let Some(how) = damaged(kind, &data) {
                let name = kind.file_name();
                if *running.get_or_insert_with(|| fs.game_running().unwrap_or(true)) {
                    rep.fail(format!("{}: {name} not copied: the game file looked mid-write ({how}). Try again after closing the game.", a.key()));
                } else {
                    rep.fail(format!("{}: {name} not copied: the game file is damaged ({how}). Your copy is kept as it was.", a.key()));
                }
                continue;
            }
            let ends = (End::Game { account: a.clone(), name: kind.file_name().into() }, End::Copy { account: a.clone(), path: dst.clone() });
            if put(fs, ends, &dst, &data, &label, bk, now, rep, false) {
                let h = content_hash(&data);
                done.push((kind, h, Some(h)));
            }
        }
        record_synced(fs, l, a, &done, rep);
    }
}

/// Pulls every discovered phone account (u0, u10) to its own working copies, except
/// removed ones.
pub fn pull(fs: &dyn Fs, l: &Layout, now: DateTime<Utc>) -> Result<Report, Refused> {
    let mut rep = Report::default();
    pull_accounts(fs, l, |p| p.is_phone(), "this phone", now, &mut rep);
    crate::retention::after(fs, l, &mut rep);
    Ok(rep)
}

/// Pulls every discovered PC account (except removed ones) to its own `current/<key>/`;
/// nothing else in `current/` is touched.
pub fn pull_pc(fs: &dyn Fs, l: &Layout, now: DateTime<Utc>) -> Result<Report, Refused> {
    l.pc_users.as_deref().ok_or(Refused::NoPcClient)?;
    let mut rep = Report::default();
    pull_accounts(fs, l, |p| p == Place::Pc, "this PC", now, &mut rep);
    crate::retention::after(fs, l, &mut rep);
    Ok(rep)
}

/// Writes working copies into the game folders of `to`. Refused as a whole, with
/// nothing written, while the game runs or if a target isn't a discovered account
/// (of a place `allowed` accepts), so no account folder is ever made. A file the
/// target's folder doesn't have is created there from the copy (through the same
/// write, permissions and SELinux fix as any other), or skipped if there is no copy
/// either; a missing copy of a file the target has is a failure for that file. A copy
/// that can't be read or looks damaged (see `damaged`) stops its target: nothing of that
/// account is written, and the line names the file and why. A file that would get its own bytes is left
/// alone ("Unchanged"). A removed target is skipped without a word (the editor doesn't
/// offer it). Each target's sync record is brought in line with the files it now has as
/// pushed (see `record_synced`).
fn push_to(
    fs: &dyn Fs,
    l: &Layout,
    src: &PushSource,
    to: &[AccountId],
    allowed: fn(Place) -> bool,
    now: DateTime<Utc>,
) -> Result<Report, Refused> {
    // Without root nothing below can be read (the game check would say "running").
    if !fs.root_ok() {
        let mut rep = Report::default();
        rep.fail(NO_ROOT.into());
        return Ok(rep);
    }
    ensure_closed(fs)?;
    let mut rep = Report::default();
    let removed = match crate::removed::try_read(fs, l) {
        Ok(r) => r,
        Err(e) => {
            rep.fail(format!("Could not read removed-accounts.txt, nothing was pushed: {}", why(&e)));
            return Ok(rep);
        }
    };
    let discovered = discover(fs, l);
    // A target on a place that couldn't be listed isn't "unknown": it couldn't be checked.
    for t in to.iter().filter(|t| !removed.contains(t)) {
        if let Some((place, e)) = discovered.failed.iter().find(|(p, _)| *p == t.place) {
            rep.fail(format!("Could not read the accounts on {}, nothing was pushed: {e}", place.label()));
            return Ok(rep);
        }
    }
    let known = discovered.accounts;
    let mut targets: Vec<&AccountId> = Vec::new();
    for t in to.iter().filter(|t| !removed.contains(t)) {
        if !allowed(t.place) || !known.contains(t) {
            return Err(Refused::UnknownAccount(t.key()));
        }
        if !targets.contains(&t) {
            targets.push(t);
        }
    }
    if targets.is_empty() {
        rep.fail("No target accounts chosen".into());
    }
    // Every copy is read first: one that looks damaged stops its target before anything
    // of it is written. One source's copies are read once for all its targets.
    let read_copies = |from: &AccountId| -> Vec<(FileKind, PathBuf, Bytes)> {
        FileKind::ALL
            .iter()
            .map(|k| {
                let p = l.current_path(from, *k);
                let d = read_if_there(fs, &p);
                (*k, p, d)
            })
            .collect()
    };
    let mut shared = None;
    for t in targets {
        let from = match src {
            PushSource::Each => t,
            PushSource::From(a) => a,
        };
        let base = t.base(l).expect("discovered accounts have a base");
        let label = format!("{} client", t.key());
        let backup_dir = l.backup_dir_for(t);
        let own;
        let srcs: &Vec<(FileKind, PathBuf, Bytes)> = match src {
            PushSource::From(_) => shared.get_or_insert_with(|| read_copies(from)),
            PushSource::Each => {
                own = read_copies(from);
                &own
            }
        };
        // Every copy read and none damaged, or the first that isn't.
        let read: Result<Vec<_>, _> = srcs
            .iter()
            .map(|(k, p, d)| match d {
                Err(e) => Err((p, format!("could not be read: {}", why(e)))),
                Ok(Some(d)) => match damaged(*k, d) {
                    Some(how) => Err((p, format!("looks damaged ({how})"))),
                    None => Ok((*k, p, Some(d))),
                },
                Ok(None) => Ok((*k, p, None)),
            })
            .collect();
        let srcs = match read {
            Ok(srcs) => srcs,
            Err((p, how)) => {
                rep.fail(format!("{}: nothing pushed: the copy {} {how}", t.key(), shown(p)));
                continue;
            }
        };
        // Another account's preferences2.dat keeps this account's own name: worked out
        // before anything is written, so a name that can't be read stops the whole account.
        let mut renamed: Option<Vec<u8>> = None;
        let prefs_copy = srcs.iter().find(|(k, _, _)| *k == FileKind::Preferences2);
        if let (Some((_, p, Some(data))), true) = (prefs_copy, from != t) {
            let dst = base.join(FileKind::Preferences2.file_name());
            let target = match fs.read(&dst) {
                Ok(b) => Some(b),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => {
                    rep.fail(format!("{}: nothing pushed: could not read {} for its account name: {}", t.key(), shown(&dst), why(&e)));
                    continue;
                }
            };
            match with_name_of(data, target.as_deref()) {
                Ok(d) => renamed = Some(d),
                Err(e) => {
                    rep.fail(format!("{}: nothing pushed: could not keep the account name of {} or {}: {e}", t.key(), shown(&dst), shown(p)));
                    continue;
                }
            }
        }
        let dsts: Vec<PathBuf> = FileKind::ALL.iter().map(|k| base.join(k.file_name())).collect();
        let Some(bk) = backup_round(fs, &backup_dir, &dsts, now, 1, &mut rep) else { continue };
        let mut done: Vec<SyncedNow> = Vec::new();
        for (kind, src, data) in srcs {
            let src = src.clone();
            let dst = base.join(kind.file_name());
            // Only a target that is surely missing is created; one whose check failed is
            // written over, if at all, only after a backup, which then fails first.
            let missing = matches!(fs.info(&dst), Ok(None));
            let data = match data {
                Some(d) => d.clone(),
                None if missing => {
                    skipped(&mut rep, t, kind);
                    continue;
                }
                None => {
                    rep.fail(format!(
                        "{}: {} not pushed: its game folder has it but there is no copy {}; Pull first to make one",
                        t.key(),
                        kind.file_name(),
                        shown(&src)
                    ));
                    continue;
                }
            };
            let data = match (kind, &renamed) {
                (FileKind::Preferences2, Some(d)) => d.clone(),
                _ => data,
            };
            let ends = (End::Copy { account: from.clone(), path: src.clone() }, End::Game { account: t.clone(), name: kind.file_name().into() });
            if put(fs, ends, &dst, &data, &label, bk, now, &mut rep, missing) {
                // Another account's copy leaves this account's own copy as it was.
                let h = content_hash(&data);
                done.push((kind, h, (from == t).then_some(h)));
            }
        }
        record_synced(fs, l, t, &done, &mut rep);
    }
    Ok(rep)
}

/// Pushes working copies to the phone accounts `to` (see `PushSource`).
pub fn push(fs: &dyn Fs, l: &Layout, src: &PushSource, to: &[AccountId], now: DateTime<Utc>) -> Result<Report, Refused> {
    with_retention(fs, l, push_to(fs, l, src, to, |p| p.is_phone(), now))
}

/// `result`, after backup retention pruned what its backups put beyond the setting
/// (see `retention::after`).
fn with_retention(fs: &dyn Fs, l: &Layout, result: Result<Report, Refused>) -> Result<Report, Refused> {
    let mut rep = result?;
    crate::retention::after(fs, l, &mut rep);
    Ok(rep)
}

/// Pushes working copies to the PC accounts `to`.
pub fn push_pc(fs: &dyn Fs, l: &Layout, src: &PushSource, to: &[AccountId], now: DateTime<Utc>) -> Result<Report, Refused> {
    l.pc_users.as_deref().ok_or(Refused::NoPcClient)?;
    with_retention(fs, l, push_to(fs, l, src, to, |p| p == Place::Pc, now))
}

/// The bytes of `p` for a conflict check (`None`: missing). A read that fails is never
/// "missing": it goes into `found` as a file that could not be checked, and `Err(())`
/// tells the caller to go on with the next file.
fn read_checked(fs: &dyn Fs, p: &Path, a: &AccountId, kind: FileKind, found: &mut Found) -> Result<Option<Vec<u8>>, ()> {
    read_if_there(fs, p).map_err(|e| found.unchecked.push(Unchecked { account: a.clone(), kind, why: why(&e) }))
}

/// The game files a push of `src` to `targets` would replace although they changed since
/// the last sync: each whose game file differs from its recorded game hash and from what
/// the push would write (see `synced`). A file without a record line, an account with no
/// usable record, and a file the push would not write (no copy, or a copy it would refuse:
/// unreadable or damaged) are never flagged. A game file that can't be read is listed as
/// not checked (`Found::unchecked`). Reads only; refused without root.
pub fn push_conflicts(fs: &dyn Fs, l: &Layout, targets: &[AccountId], src: &PushSource) -> Result<Found, Refused> {
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    let mut found = Found::default();
    let mut seen: Vec<&AccountId> = Vec::new();
    for t in targets {
        if seen.contains(&t) {
            continue;
        }
        seen.push(t);
        let Some(base) = t.base(l) else { continue };
        let from = match src {
            PushSource::Each => t,
            PushSource::From(a) => a,
        };
        let record = crate::synced::read(fs, l, t);
        for kind in FileKind::ALL {
            let Some(was) = record.get(&kind) else { continue };
            let Ok(Some(game)) = read_checked(fs, &base.join(kind.file_name()), t, kind, &mut found) else { continue };
            if content_hash(&game) == was.game {
                continue;
            }
            let Ok(Some(copy)) = read_if_there(fs, &l.current_path(from, kind)) else { continue };
            if damaged(kind, &copy).is_some() {
                continue;
            }
            // Another account's preferences2.dat keeps this account's name (see `push_to`).
            let data = match (kind, from != t) {
                (FileKind::Preferences2, true) => match with_name_of(&copy, Some(&game)) {
                    Ok(d) => d,
                    Err(_) => continue,
                },
                _ => copy,
            };
            if data != game {
                found.conflicts.push(Conflict { account: t.clone(), kind, side: Side::Game });
            }
        }
    }
    Ok(found)
}

/// The copies a pull would replace although they changed since the last sync, of the
/// accounts that pull finds as it does (`pc`: Pull PC's, else the phone's; discovered,
/// not removed): each copy that differs from its recorded copy hash and from the game
/// file. A file without a record line or with an unknown copy hash, an account with no
/// usable record, and a game file the pull would not copy (missing or damaged) are never
/// flagged. A file that can't be read is listed as not checked (`Found::unchecked`).
/// Reads only; refused without root, and when `removed-accounts.txt` can't be read
/// (`CheckFailed`: the pull itself would then write nothing). A place whose accounts
/// can't be listed has none checked: the pull doesn't write them either.
pub fn pull_conflicts(fs: &dyn Fs, l: &Layout, pc: bool) -> Result<Found, Refused> {
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    let removed = crate::removed::try_read(fs, l).map_err(|e| Refused::CheckFailed(format!("Could not read removed-accounts.txt: {}", why(&e))))?;
    let accounts = discover(fs, l).accounts.into_iter().filter(|a| (a.place == Place::Pc) == pc && !removed.contains(a));
    let mut found = Found::default();
    for a in accounts {
        let Some(base) = a.base(l) else { continue };
        let record = crate::synced::read(fs, l, &a);
        for kind in FileKind::ALL {
            let Some(was) = record.get(&kind).and_then(|s| s.copy) else { continue };
            let Ok(Some(copy)) = read_checked(fs, &l.current_path(&a, kind), &a, kind, &mut found) else { continue };
            if content_hash(&copy) == was {
                continue;
            }
            let Ok(Some(game)) = read_checked(fs, &base.join(kind.file_name()), &a, kind, &mut found) else { continue };
            if damaged(kind, &game).is_none() && game != copy {
                found.conflicts.push(Conflict { account: a.clone(), kind, side: Side::Copy });
            }
        }
    }
    Ok(found)
}

/// Writes the edited `files` to `target`, backing up each file it overwrites; a file that
/// already holds its bytes is left alone ("Unchanged"). A game target also brings its
/// copy in `current/<key>/` in line. Refused, with nothing written, without root
/// (`NoRoot`) and while the game runs (`GameRunning`) for a game target or a folder that
/// is a PC client account folder (see `Layout::is_pc_account_dir`). Backup retention
/// prunes afterwards (see `retention::after`).
pub fn save_profile(
    fs: &dyn Fs,
    l: &Layout,
    target: &SaveTarget,
    files: &[(FileKind, Vec<u8>)],
    now: DateTime<Utc>,
) -> Result<Report, Refused> {
    with_retention(fs, l, save_files(fs, l, target, files, now))
}

/// [`save_profile`]'s writes.
fn save_files(
    fs: &dyn Fs,
    l: &Layout,
    target: &SaveTarget,
    files: &[(FileKind, Vec<u8>)],
    now: DateTime<Utc>,
) -> Result<Report, Refused> {
    let mut rep = Report::default();
    match target {
        SaveTarget::Folder { dir, backup_dir } => {
            // The PC client writes its account folders on exit, over anything saved there.
            if l.is_pc_account_dir(dir) {
                ensure_closed(fs)?;
            }
            let dsts: Vec<PathBuf> = files.iter().map(|(k, _)| dir.join(k.file_name())).collect();
            let Some(bk) = backup_round(fs, backup_dir, &dsts, now, 1, &mut rep) else { return Ok(rep) };
            for (kind, data) in files {
                let name = kind.file_name().to_string();
                let dst = dir.join(&name);
                if unchanged(fs, &dst, data) {
                    rep.ok(format!("Unchanged: {name}"));
                    continue;
                }
                write_target(fs, End::Edited(name.clone()), End::File(dst.clone()), &dst, data, "folder", bk, now, &mut rep);
            }
        }
        SaveTarget::Game(a) => {
            let base = a.base(l).ok_or(Refused::NoPcClient)?;
            ensure_closed(fs)?;
            let label = format!("{} client", a.key());
            let backup_dir = l.backup_dir_for(a);
            // The game files' backups are one set, the copy's the next round's.
            let games: Vec<PathBuf> = files.iter().map(|(k, _)| base.join(k.file_name())).collect();
            let copies: Vec<PathBuf> = files.iter().map(|(k, _)| l.current_path(a, *k)).collect();
            let Some(bk) = backup_round(fs, &backup_dir, &games, now, 1, &mut rep) else { return Ok(rep) };
            let Some(bk_copy) = backup_round(fs, &backup_dir, &copies, now, bk.round + 1, &mut rep) else { return Ok(rep) };
            let mut cur_ready = None;
            let mirror_label = current_label(a);
            for (kind, data) in files {
                let dst = base.join(kind.file_name());
                let mirror = l.current_path(a, *kind);
                let edited = End::Edited(kind.file_name().into());
                let to_mirror = End::Copy { account: a.clone(), path: mirror.clone() };
                if unchanged(fs, &dst, data) {
                    rep.ok(format!("Unchanged: {}", kind.file_name()));
                    // An earlier save may have written the game file but not the copy: an
                    // account with copies gets this one brought in line.
                    match fs.is_dir(&l.current_copies(a)) {
                        Ok(true) if !unchanged(fs, &mirror, data) => {
                            write_target(fs, edited, to_mirror, &mirror, data, &mirror_label, bk_copy, now, &mut rep);
                        }
                        Ok(_) => {}
                        Err(e) => rep.fail(format!("Could not check {}, so its copy was not brought in line: {}", shown(&l.current_copies(a)), why(&e))),
                    }
                    continue;
                }
                let to = End::Game { account: a.clone(), name: kind.file_name().into() };
                if !write_target(fs, edited.clone(), to, &dst, data, &label, bk, now, &mut rep) {
                    continue;
                }
                if !*cur_ready.get_or_insert_with(|| ensure_current(fs, l, a, &mut rep)) {
                    continue;
                }
                write_target(fs, edited, to_mirror, &mirror, data, &mirror_label, bk_copy, now, &mut rep);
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
    if l.sync_dir.as_os_str().is_empty() {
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
fn copy_dir_to_delete(l: &Layout, a: &AccountId) -> Result<Option<PathBuf>, Refused> {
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
    /// It has a line in `removed-accounts.txt`, which the delete takes out.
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
        .map_err(|e| Refused::CheckFailed(format!("Could not read removed-accounts.txt: {}", why(&e))))?
        .contains(a);
    Ok(DeletePlan { account: a.clone(), game, copy, backups, listed })
}

/// "a", "a and b", "a, b and c".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Deletes, for good, the parts of `a` the user confirmed: its game folder
/// (`users/<id>/`), its working copies (`current/<key>/`) and its backups
/// (`osrs_backups/<key>/`), and everything in them. Only those: a part that appeared since
/// is left alone, and a confirmed part that is gone by now is skipped and reported as not
/// found. Once every confirmed part is gone, `a`'s line in `removed-accounts.txt` (if it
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
    // Whether `a` has a line in removed-accounts.txt (an error if that can't be read).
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
                    rep.fail(format!("Could not take {} out of removed-accounts.txt: {}", a.key(), why(&e)));
                    false
                }
            },
            Ok(false) => false,
            // Whether it had a line is unknown: say so, write nothing.
            Err(_) => {
                rep.ok(format!("Couldn't check removed-accounts.txt; if {} is listed under Removed accounts, delete again.", a.key()));
                false
            }
        };
    if game_gone || copy_gone || backups_gone || unlisted {
        let mut done = Vec::new();
        if game_gone {
            done.push(format!("users/{}/", a.id));
        }
        if copy_gone {
            done.push(current_label(a));
        }
        if backups_gone {
            done.push(format!("osrs_backups/{}/", a.key()));
        }
        let text = if done.is_empty() {
            format!("{}: taken off the removed accounts", a.key())
        } else {
            format!("{}: deleted {}", a.key(), and_list(&done))
        };
        let subject = Subject::Deleted { account: a.clone(), game: game_gone, copy: copy_gone, backups: backups_gone, unlisted };
        rep.lines.insert(0, ReportLine { ok: true, text, subject: Some(subject) });
    }
    Ok(rep)
}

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
    let rel = |p: &Path| p.strip_prefix(&l.sync_dir).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| shown(p));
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
                let text = if made { format!("backed up {name} -> {}", rel(&to)) } else { format!("{name} already backed up: {}", rel(&to)) };
                backups.push(to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                rep.lines.push(ReportLine { ok: true, text, subject: Some(Subject::BackedUp { name, to, made }) });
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
            let text = format!("{}: restore stopped at {name}", a.key());
            let subject = Subject::RestoreStopped { account: a.clone(), file: name, done, backups };
            rep.lines.push(ReportLine { ok: false, text, subject: Some(subject) });
            return Ok(rep);
        }
        let (from, to) = (End::File(src.to_path_buf()), End::Copy { account: a.clone(), path: dst });
        rep.lines.push(ReportLine { ok: true, text: format!("Restored {name} to {label}"), subject: Some(Subject::Copied { from, to }) });
        done.push(name);
    }
    if !done.is_empty() {
        let text = format!(
            "{}: restored {} from {} to {label}. Push to put them in the game.",
            a.key(),
            done.join(", "),
            crate::backup::shown_time(set.at)
        );
        let subject = Subject::Restored { account: a.clone(), files: done, at: set.at };
        rep.lines.push(ReportLine { ok: true, text, subject: Some(subject) });
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::tests::{a, b, bytes, c, cur_file, game_file, layout, norm, now, pc_a, seed_current, seeded, SYNC};
    use crate::fs::MemFs;
    use std::io;

    #[test]
    fn folder_named_like_an_account_backs_up_apart() {
        let sync = Some(Path::new("/s"));
        let backup_of = |dir: &str| match SaveTarget::for_folder(Path::new(dir), sync).unwrap().0 {
            SaveTarget::Folder { backup_dir, .. } => backup_dir,
            t => panic!("{t:?}"),
        };
        let root = Path::new("/s").join("osrs_backups");
        assert_eq!(backup_of("/home/Desktop/u0-123"), root.join("folder-u0-123"));
        assert_eq!(backup_of("/x/current/other/u0-123"), root.join("folder-u0-123"));
        assert_eq!(backup_of("/x/users/123"), root.join("pc-123"), "the PC game folder");
        assert!(AccountId::from_key("folder-u0-123").is_none(), "never an account's backups");
    }

    #[test]
    fn opened_folder_backs_up_under_its_own_name() {
        // Any folder outside current/<key>/, current/ itself included, is saved as it is
        // (the game's names) and backs up under its own name.
        for (dir, backup) in [("/elsewhere/stuff", "stuff"), ("/x/bankstander/current", "current")] {
            let (t, l) = SaveTarget::for_folder(Path::new(dir), Some(Path::new("/s"))).unwrap();
            let SaveTarget::Folder { dir: d, backup_dir } = &t else { panic!() };
            assert_eq!(d, Path::new(dir));
            assert_eq!(backup_dir, &Path::new("/s").join("osrs_backups").join(backup));
            assert_eq!(l.sync_dir, Path::new("/s"));
        }
    }

    #[test]
    fn account_current_folder_uses_its_own_backups() {
        const ALT: &str = "u0-1234567890123456789";
        let dir = Path::new("/x/bankstander/current").join(ALT);
        let (t, l) = SaveTarget::for_folder(&dir, None).unwrap();
        let SaveTarget::Folder { dir: d, backup_dir } = &t else { panic!() };
        assert_eq!(d, &dir);
        assert_eq!(backup_dir, &Path::new("/x/bankstander").join("osrs_backups").join(ALT));
        assert_eq!(l.sync_dir, Path::new("/x/bankstander"));
    }

    #[test]
    fn other_folder_backs_up_to_sync_dir() {
        assert!(SaveTarget::for_folder(Path::new("/game/users/1"), None).is_none(), "needs the sync dir");
        assert!(SaveTarget::for_folder(Path::new("/x/bankstander/current"), None).is_none(), "needs the sync dir");
        let (t, _) = SaveTarget::for_folder(Path::new("/game/users/1"), Some(Path::new("/s"))).unwrap();
        let SaveTarget::Folder { backup_dir, .. } = t else { panic!() };
        assert_eq!(backup_dir, Path::new("/s").join("osrs_backups").join("pc-1"));
    }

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
        // The test preferences2.dat files differ only by the name, which is kept: that
        // file is unchanged, so it is neither written nor backed up.
        assert_eq!(count_under(&fs, &backups(&a())), 2);
        // The PC keeps its own name too.
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(name_of(&fs.get(&game_file(&l, &pc_a(), FileKind::Preferences2)).unwrap()), Some(format!("game:{}", pc_a().key())));
    }

    /// A game file whose `stat` fails (su refused for that one call) is not missing: Push
    /// neither creates it fresh nor writes over it without a backup.
    #[test]
    fn push_never_treats_a_failed_stat_as_missing() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let dst = game_file(&l, &a(), FileKind::EntrySwaps);
        fs.fail_reads_under(&dst);
        let rep = push(&fs, &l, &PushSource::Each, &[a()], now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert_eq!(fs.get(&dst).unwrap(), bytes("game", &a(), FileKind::EntrySwaps), "not overwritten");
        assert!(!rep.lines.iter().any(|x| x.text.starts_with("Created")), "{:#?}", rep.lines);
        // The other files go as usual.
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("cur", &a(), FileKind::Preferences2));
    }

    /// A source whose `stat` fails is a failed read, not a missing or skipped file.
    #[test]
    fn a_failed_stat_of_a_source_is_a_failed_read() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let src = game_file(&l, &a(), FileKind::EntrySwaps);
        fs.fail_reads_under(&src);
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        let bad: Vec<&str> = rep.lines.iter().filter(|x| !x.ok).map(|x| x.text.as_str()).collect();
        assert!(bad[0].starts_with("Could not read ") && bad[0].contains("entryswaps.dat"), "{bad:?}");
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("cur", &a(), FileKind::EntrySwaps));
        // Push to a game file the account lacks, from a copy whose stat fails: a
        // failure, not a skip, and nothing created.
        let d = AccountId::new(Place::U10, "42");
        fs.put(&game_file(&l, &d, FileKind::Preferences2), b"p");
        fs.put(&cur_file(&l, &d, FileKind::EntrySwaps), b"swaps");
        fs.fail_reads_under(&cur_file(&l, &d, FileKind::EntrySwaps));
        let rep = push(&fs, &l, &PushSource::Each, std::slice::from_ref(&d), now()).unwrap();
        assert!(fs.get(&game_file(&l, &d, FileKind::EntrySwaps)).is_none(), "nothing created");
        let bad: Vec<&str> = rep.lines.iter().filter(|x| !x.ok).map(|x| x.text.as_str()).collect();
        assert!(bad.iter().any(|t| t.contains("nothing pushed") && t.contains("could not be read") && t.contains("entryswaps.dat")), "{:#?}", rep.lines);
        let skipped = |r: &ReportLine| matches!(&r.subject, Some(Subject::Skipped { name, .. }) if name == "entryswaps.dat");
        assert!(!rep.lines.iter().any(skipped), "{:#?}", rep.lines);
    }

    /// Every log line, from any test, once [`capture_logs`] has run.
    static LOGGED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    struct Capture;

    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, r: &log::Record) {
            LOGGED.lock().unwrap().push(r.args().to_string());
        }
        fn flush(&self) {}
    }

    fn capture_logs() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            log::set_logger(&Capture).unwrap();
            log::set_max_level(log::LevelFilter::Trace);
        });
    }

    fn fail_texts(rep: &Report) -> Vec<String> {
        rep.lines.iter().filter(|x| !x.ok).map(|x| x.text.clone()).collect()
    }

    /// T1: a failed write, backup or read says why, and every failure is logged.
    #[test]
    fn failures_say_why_and_are_logged() {
        capture_logs();
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.fail_writes_under(&norm(&a().base(&l).unwrap()));
        fs.fail_writes_under(backups(&c()).trim_end_matches('/'));
        fs.fail_reads_under(&cur_file(&l, &b(), FileKind::EntrySwaps));
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], now()).unwrap();
        let bad = fail_texts(&rep);
        let has = |start: &str, why: &str| bad.iter().any(|t| t.starts_with(start) && t.contains(why));
        assert!(has("Could not copy entryswaps.dat", ": MemFs: writes blocked"), "{bad:#?}");
        assert!(has("Could not back up", ": MemFs: writes blocked"), "{bad:#?}");
        assert!(has(&format!("{}: nothing pushed: the copy", b().key()), "could not be read: MemFs: stat blocked"), "{bad:#?}");
        let logged = LOGGED.lock().unwrap().clone();
        for t in &bad {
            assert!(logged.contains(t), "not logged: {t}");
        }
    }

    /// T1: the reasons people can act on are said plainly.
    #[test]
    fn reasons_people_can_act_on() {
        let timed_out = io::Error::new(io::ErrorKind::TimedOut, "su did not answer within 30 s");
        assert_eq!(why(&timed_out), "root access did not answer in time; tap Check again");
        assert_eq!(why(&io::Error::from(io::ErrorKind::StorageFull)), "the storage is full");
        assert_eq!(why(&io::Error::other("write: No space left on device")), "the storage is full");
        let link = crate::rootfs::su_failure("write", b"", crate::rootfs::SYMLINK);
        assert_eq!(why(&link), "refusing to follow a symlink in the game or sync folder");
        assert_eq!(why(&io::Error::other("Read-only file system")), "Read-only file system");
    }

    /// `a`'s `tag` preferences2.dat without its last 3 bytes: a file cut short.
    fn short_prefs(tag: &str, a: &AccountId) -> Vec<u8> {
        let p = bytes(tag, a, FileKind::Preferences2);
        p[..p.len() - 3].to_vec()
    }

    fn game_and_backups(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<(String, Option<Vec<u8>>)> {
        let game = norm(&a.base(l).unwrap());
        snapshot(fs).into_iter().filter(|(p, _)| p.starts_with(&format!("{game}/")) || p.starts_with(&backups(a))).collect()
    }

    /// C5: Push refuses a copy that is empty or a preferences file cut short. The file is
    /// named, nothing is written for that account (or any account it is the source of),
    /// and the others go on. A version the parser doesn't know still moves.
    #[test]
    fn push_refuses_a_damaged_copy() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.put(&cur_file(&l, &a(), FileKind::EntrySwapsAlt), b"");
        fs.put(&cur_file(&l, &c(), FileKind::Preferences2), &short_prefs("cur", &c()));
        let (before_a, before_c) = (game_and_backups(&fs, &l, &a()), game_and_backups(&fs, &l, &c()));
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], now()).unwrap();
        assert_eq!(rep.failures, 2, "{:#?}", rep.lines);
        let bad = fail_texts(&rep);
        let names = |t: &String, x: &AccountId, k: FileKind| t.contains(&x.key()) && t.contains(&shown(&l.current_path(x, k)));
        assert!(bad.iter().any(|t| names(t, &a(), FileKind::EntrySwapsAlt) && t.contains("empty")), "{bad:#?}");
        assert!(bad.iter().any(|t| names(t, &c(), FileKind::Preferences2)), "{bad:#?}");
        assert_eq!(game_and_backups(&fs, &l, &a()), before_a, "nothing written for a, not even its good files");
        assert_eq!(game_and_backups(&fs, &l, &c()), before_c);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&game_file(&l, &b(), k)).unwrap(), bytes("cur", &b(), k));
        }
        // a's copy is the source of b's push: refused for b too.
        let before_b = game_and_backups(&fs, &l, &b());
        let rep = push(&fs, &l, &PushSource::From(a()), &[b()], now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert_eq!(game_and_backups(&fs, &l, &b()), before_b);
        // A swap file with no swaps is valid.
        fs.put(&cur_file(&l, &a(), FileKind::EntrySwapsAlt), b"1\n");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwapsAlt)).unwrap(), b"1\n");
    }

    /// T5: a target folder that is gone is named with what to do, not as a bare path.
    #[test]
    fn a_game_folder_gone_says_to_log_in_once() {
        let (fs, l) = seeded();
        fs.remove_dir_all(&a().base(&l).unwrap()).unwrap();
        let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &[(FileKind::EntrySwaps, b"x".to_vec())], now()).unwrap();
        let dir = shown(&a().base(&l).unwrap());
        assert_eq!(fail_texts(&rep), [format!("{}: entryswaps.dat not written: its game folder {dir} is gone; log in with it there once first", a().key())]);
        // A folder that isn't an account's says only what happened.
        let other = "/elsewhere/gone";
        let rep = save_profile(&fs, &l, &SaveTarget::Folder { dir: other.into(), backup_dir: "/elsewhere/bk".into() }, &[(FileKind::EntrySwaps, b"x".to_vec())], now()).unwrap();
        assert_eq!(fail_texts(&rep), [format!("entryswaps.dat not written: the folder {} is gone", shown(Path::new(other)))]);
    }

    /// A game file that is listed but gone by the time it is read is named so, and its
    /// copy is left as it was.
    #[test]
    fn pull_names_a_game_file_that_went_away_while_read() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let src = a().base(&l).unwrap().join("entryswaps.dat");
        fs.vanish_on_read(&src.to_string_lossy());
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(
            fail_texts(&rep),
            [format!("{}: entryswaps.dat not copied: the game file {} went away while it was read", a().key(), shown(&src))]
        );
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("old", &a(), FileKind::EntrySwaps));
    }

    /// A game file with no copy to push over it: the account's other files still go, and
    /// the line says to pull first.
    #[test]
    fn push_names_a_missing_copy_and_says_to_pull_first() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let copy = l.current_path(&a(), FileKind::EntrySwapsAlt);
        fs.remove(&copy.to_string_lossy());
        let before = fs.get(&game_file(&l, &a(), FileKind::EntrySwapsAlt));
        let rep = push(&fs, &l, &PushSource::Each, &[a()], now()).unwrap();
        assert_eq!(
            fail_texts(&rep),
            [format!(
                "{}: entryswapsalt.dat not pushed: its game folder has it but there is no copy {}; Pull first to make one",
                a().key(),
                shown(&copy)
            )]
        );
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwapsAlt)), before, "left as it was");
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("cur", &a(), FileKind::EntrySwaps));
    }

    /// A copy that can't be read stops its account's push like a damaged one: none of
    /// that account's files is written, the line names the file and why, and the other
    /// accounts still push.
    #[test]
    fn push_refuses_an_account_whose_copy_cannot_be_read() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.fail_reads_under(&cur_file(&l, &a(), FileKind::EntrySwapsAlt));
        let before = game_and_backups(&fs, &l, &a());
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b()], now()).unwrap();
        assert_eq!(fail_texts(&rep), [format!("{}: nothing pushed: the copy {} could not be read: MemFs: stat blocked", a().key(), shown(&l.current_path(&a(), FileKind::EntrySwapsAlt)))]);
        assert_eq!(game_and_backups(&fs, &l, &a()), before, "nothing written for a, not even its readable files");
        for k in FileKind::ALL {
            assert_eq!(fs.get(&game_file(&l, &b(), k)).unwrap(), bytes("cur", &b(), k), "b still pushes");
        }
    }

    /// C5: Pull still runs with the game open, but a game file that is empty or a
    /// preferences file cut short (the game may be writing it) is not copied.
    #[test]
    fn pull_leaves_a_game_file_that_looks_mid_write() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        fs.set_running(true);
        fs.put(&game_file(&l, &a(), FileKind::Preferences2), &short_prefs("game", &a()));
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"");
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 2, "{:#?}", rep.lines);
        for t in fail_texts(&rep) {
            assert!(t.contains(&a().key()) && t.contains("looked mid-write") && t.contains("after closing the game"), "{t}");
        }
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("old", &a(), FileKind::Preferences2));
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("old", &a(), FileKind::EntrySwaps));
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwapsAlt)).unwrap(), bytes("game", &a(), FileKind::EntrySwapsAlt));
        assert_eq!(fs.get(&cur_file(&l, &b(), FileKind::Preferences2)).unwrap(), bytes("game", &b(), FileKind::Preferences2));
    }

    /// With the game closed, a damaged game file can't be mid-write: the line says it is
    /// damaged, and how, without asking to close the game. Bytes after the end of a
    /// preferences file are "not in the known format", not "cut short".
    #[test]
    fn pull_with_the_game_closed_calls_a_bad_game_file_damaged() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        fs.put(&game_file(&l, &a(), FileKind::Preferences2), &short_prefs("game", &a()));
        let mut long = bytes("game", &b(), FileKind::Preferences2);
        long.extend_from_slice(b"xyz");
        fs.put(&game_file(&l, &b(), FileKind::Preferences2), &long);
        let rep = pull(&fs, &l, now()).unwrap();
        let bad = fail_texts(&rep);
        assert_eq!(bad.len(), 2, "{bad:#?}");
        for t in &bad {
            assert!(t.contains("the game file is damaged") && t.contains("Your copy is kept") && !t.contains("closing the game"), "{t}");
        }
        let of = |x: &AccountId| bad.iter().find(|t| t.starts_with(&format!("{}:", x.key()))).unwrap();
        assert!(of(&a()).contains("it is cut short: "), "{}", of(&a()));
        assert!(of(&b()).contains("it is not in the known format: ") && of(&b()).contains("3 bytes after the end"), "{}", of(&b()));
        assert_eq!(fs.get(&cur_file(&l, &b(), FileKind::Preferences2)).unwrap(), bytes("old", &b(), FileKind::Preferences2));
    }

    /// An `Fs` whose first read of `path` fails (not as "not found"), as a refused `su` can.
    struct FlakyRead {
        fs: MemFs,
        path: String,
        failed: std::sync::atomic::AtomicBool,
    }

    impl Fs for FlakyRead {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            if norm(p) == self.path && !self.failed.swap(true, std::sync::atomic::Ordering::Relaxed) {
                return Err(io::Error::other("su: transient failure"));
            }
            self.fs.read(p)
        }
        fn write(&self, p: &Path, d: &[u8]) -> io::Result<()> { self.fs.write(p, d) }
        fn info(&self, p: &Path) -> io::Result<Option<crate::FileInfo>> { self.fs.info(p) }
        fn is_dir(&self, p: &Path) -> io::Result<bool> { self.fs.is_dir(p) }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> { self.fs.create_dir_all(p) }
        fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> { self.fs.fix_app_perms(p) }
        fn game_running(&self) -> io::Result<bool> { self.fs.game_running() }
        fn stop_game(&self) -> io::Result<()> { self.fs.stop_game() }
        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> { self.fs.list_dir(p) }
        fn remove_dir_all(&self, p: &Path) -> io::Result<()> { self.fs.remove_dir_all(p) }
    }

    /// C7: a cross-account push that can't read the target's preferences2.dat (for its
    /// name) fails that account; it never writes it with the name blanked.
    #[test]
    fn push_never_blanks_a_name_it_could_not_read() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let dst = game_file(&l, &a(), FileKind::Preferences2);
        let fs = FlakyRead { fs, path: dst.clone(), failed: Default::default() };
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(fail_texts(&rep)[0].contains("transient failure"), "{:#?}", rep.lines);
        assert_eq!(fs.fs.get(&dst).unwrap(), bytes("game", &a(), FileKind::Preferences2), "not written");
        assert_eq!(fs.fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("game", &a(), FileKind::EntrySwaps), "the whole account waits");
    }

    /// Q5: a swap copy with no final newline, or a header other than 1, is refused for its
    /// account: nothing is written and the line names the file.
    #[test]
    fn push_refuses_a_cut_short_swap_copy() {
        for bad in [&b"1\nBank,Withdraw-1"[..], &b"2\nBank,Withdraw-1\n"[..]] {
            let (fs, l) = seeded();
            seed_current(&fs, &l, "cur");
            fs.put(&cur_file(&l, &a(), FileKind::EntrySwaps), bad);
            let before = game_and_backups(&fs, &l, &a());
            let rep = push(&fs, &l, &PushSource::Each, &[a()], now()).unwrap();
            assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
            let t = &fail_texts(&rep)[0];
            assert!(t.contains(&a().key()) && t.contains(&shown(&l.current_path(&a(), FileKind::EntrySwaps))) && t.contains("looks damaged"), "{t}");
            assert_eq!(game_and_backups(&fs, &l, &a()), before);
        }
    }

    /// Q5: Pull doesn't copy a game swap file that is cut short; the game may be writing it.
    #[test]
    fn pull_skips_a_cut_short_game_swap_file() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        fs.set_running(true);
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"1\nBank,Withdraw-1");
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        let t = &fail_texts(&rep)[0];
        assert!(t.contains(&a().key()) && t.contains("looked mid-write") && t.contains("after closing the game"), "{t}");
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("old", &a(), FileKind::EntrySwaps));
    }

    /// Q4: a source preferences2.dat that can't be parsed stops the whole target before
    /// any write, swap files included (here: an unknown file version).
    #[test]
    fn push_from_other_account_is_all_or_nothing_on_unknown_prefs() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        // An unknown version is not damage (it moves as is), but it has no name to keep.
        let mut p = bytes("cur", &b(), FileKind::Preferences2);
        p[0] = 6;
        fs.put(&cur_file(&l, &b(), FileKind::Preferences2), &p);
        let before = game_and_backups(&fs, &l, &a());
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(fail_texts(&rep)[0].contains("nothing pushed") && fail_texts(&rep)[0].contains(&a().key()));
        assert_eq!(game_and_backups(&fs, &l, &a()), before, "neither swap file is written");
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
    fn unparseable_source_prefs_fails_the_whole_account() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.put(&cur_file(&l, &b(), FileKind::Preferences2), b"\x09garbage");
        let before = snapshot(&fs);
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(rep.lines.iter().any(|x| !x.ok && x.text.contains("preferences2.dat")));
        assert_eq!(before, snapshot(&fs), "nothing written or backed up");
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
        let backup = l.backup_dir_for(&c()).join("entryswaps_20261203_100000Z.dat");
        assert!(rep.lines.iter().any(|x| x.subject == Some(Subject::Backup(backup.clone()))));
    }

    /// A copy whose newest backup already holds its bytes gets no new backup, and its
    /// line says that one was already there rather than naming it as just made.
    #[test]
    fn pull_names_a_backup_already_there() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let old = format!("{}entryswaps_20261201_120000.dat", backups(&a()));
        fs.put(&old, &bytes("old", &a(), FileKind::EntrySwaps));
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let there = l.backup_dir_for(&a()).join("entryswaps_20261201_120000.dat");
        let line = rep.lines.iter().find(|x| x.subject == Some(Subject::BackupThere(there.clone()))).expect("named");
        assert!(line.text.starts_with("Backup already there: "), "{}", line.text);
        assert!(!fs.paths().iter().any(|p| p.ends_with("entryswaps_20261203_100000Z.dat") && p.contains(&a().key())), "no new backup");
        // The other files had none: they are backed up now.
        let made = l.backup_dir_for(&a()).join("entryswapsalt_20261203_100000Z.dat");
        assert!(rep.lines.iter().any(|x| x.subject == Some(Subject::Backup(made.clone()))));
    }

    /// C9: a Pull or Push that would write a file's own bytes over it writes nothing and
    /// backs nothing up; it says "Unchanged".
    #[test]
    fn repeated_pull_and_push_add_no_backups() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        let after_first = snapshot(&fs);
        let later = now() + chrono::Duration::minutes(5);
        let rep = pull(&fs, &l, later).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(snapshot(&fs), after_first, "nothing written, nothing backed up");
        let unchanged = format!("Unchanged: entryswaps.dat in current/{}/", a().key());
        assert!(rep.lines.iter().any(|x| x.ok && x.text == unchanged), "{:#?}", rep.lines);
        // The copies are the game's: pushing them back writes nothing either.
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], later).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(snapshot(&fs), after_first);
        assert!(rep.lines.iter().any(|x| x.text == format!("Unchanged: entryswaps.dat in {} client", a().key())), "{:#?}", rep.lines);
    }

    /// Removed accounts (b on u0, the PC's a) are left out of Pull, Pull PC and the status,
    /// and Push skips them as targets, saying nothing about them; nothing of theirs is
    /// written. A removed account is still removed after the game writes its folder again.
    #[test]
    fn pull_and_push_skip_removed() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([b(), pc_a()])).unwrap();
        let mentions = |rep: &Report, x: &AccountId| rep.lines.iter().any(|r| r.text.contains(&x.key()) || r.text.contains(&x.id));
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("game", &a(), k));
            assert_eq!(fs.get(&cur_file(&l, &b(), k)).unwrap(), bytes("old", &b(), k), "b is not pulled");
        }
        assert!(!mentions(&rep, &b()), "{:#?}", rep.lines);
        assert_eq!(count_under(&fs, &backups(&b())), 0);
        // Pull PC: its only account is removed.
        let rep = pull_pc(&fs, &l, now()).unwrap();
        assert!(!mentions(&rep, &pc_a()), "{:#?}", rep.lines);
        let texts: Vec<&str> = rep.lines.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["All accounts on this PC are removed (see Removed accounts)."]);
        assert_eq!(rep.failures, 0, "removing them was the user's choice");
        assert_eq!(fs.get(&cur_file(&l, &pc_a(), FileKind::EntrySwaps)).unwrap(), bytes("old", &pc_a(), FileKind::EntrySwaps));
        // The status leaves it out.
        let accts: Vec<AccountId> = status(&fs, &l).unwrap().into_iter().map(|r| r.account).collect();
        assert!(accts.contains(&a()) && accts.contains(&c()));
        assert!(!accts.contains(&b()) && !accts.contains(&pc_a()));
        // Push: the removed target is skipped without a word; the others get their copies.
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(!mentions(&rep, &b()), "{:#?}", rep.lines);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&game_file(&l, &b(), k)).unwrap(), bytes("game", &b(), k), "b's game folder untouched");
        }
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap());
        let before = snapshot(&fs);
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], now()).unwrap();
        assert!(!mentions(&rep, &pc_a()), "{:#?}", rep.lines);
        assert_eq!(before, snapshot(&fs), "nothing written to the removed PC account");
        // The game writes b's folder again: still removed.
        fs.put(&game_file(&l, &b(), FileKind::EntrySwaps), b"new");
        assert!(!status(&fs, &l).unwrap().iter().any(|r| r.account == b()));
        assert!(crate::removed::read(&fs, &l).contains(&b()));
        // Every phone account removed: Pull says so, not "No account folders found".
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([a(), b(), c()])).unwrap();
        let rep = pull(&fs, &l, now()).unwrap();
        let texts: Vec<&str> = rep.lines.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["All accounts on this phone are removed (see Removed accounts)."]);
    }

    /// Root works but can't see the game's data (su stays in the app's mount namespace):
    /// Pull finds no accounts and says why, not "log in to the game once first".
    #[test]
    fn pull_says_when_root_cannot_see_the_game() {
        let fs = MemFs::new();
        fs.set_root_note(Some(crate::rootfs::NAMESPACE_NOTE));
        let rep = pull(&fs, &layout(), now()).unwrap();
        let texts: Vec<&str> = rep.lines.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, [crate::rootfs::NAMESPACE_NOTE]);
        assert_eq!(rep.failures, 1);
    }

    #[test]
    fn pull_with_no_accounts_fails_loudly() {
        let rep = pull(&MemFs::new(), &layout(), now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
    }

    /// A `MemFs` whose `is_dir` of one path fails, as a timed-out `su` does.
    struct DirCheckFails<'a>(&'a MemFs, PathBuf);

    impl Fs for DirCheckFails<'_> {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> { self.0.read(p) }
        fn write(&self, p: &Path, d: &[u8]) -> io::Result<()> { self.0.write(p, d) }
        fn info(&self, p: &Path) -> io::Result<Option<crate::FileInfo>> { self.0.info(p) }
        fn is_dir(&self, p: &Path) -> io::Result<bool> {
            if p == self.1 {
                return Err(io::Error::other("su: timed out"));
            }
            self.0.is_dir(p)
        }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> { self.0.create_dir_all(p) }
        fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> { self.0.fix_app_perms(p) }
        fn game_running(&self) -> io::Result<bool> { self.0.game_running() }
        fn stop_game(&self) -> io::Result<()> { self.0.stop_game() }
        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> { self.0.list_dir(p) }
        fn remove_dir_all(&self, p: &Path) -> io::Result<()> { self.0.remove_dir_all(p) }
    }

    fn failed_texts(rep: &Report) -> Vec<String> {
        rep.lines.iter().filter(|x| !x.ok).map(|x| x.text.clone()).collect()
    }

    fn removed_file(l: &Layout) -> String {
        norm(&l.sync_dir.join("removed-accounts.txt"))
    }

    /// R1 gap: a check of the copy folder that fails is a failure, not "not found,
    /// skipped": nothing is deleted and the removed line is kept.
    #[test]
    fn delete_account_fails_when_the_copy_check_fails() {
        let (fs, l) = seeded_for_delete();
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([a()])).unwrap();
        let before = snapshot(&fs);
        fs.fail_reads_under(&norm(&l.current_copies(&a())));
        let rep = delete_account(&fs, &l, &a(), DeleteParts::BOTH).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(failed_texts(&rep)[0].contains("Could not check"), "{:#?}", rep.lines);
        assert!(!rep.lines.iter().any(|x| x.text.contains("not found, skipped")), "{:#?}", rep.lines);
        assert!(rep.lines.iter().all(|x| !matches!(x.subject, Some(Subject::Deleted { .. }))));
        assert_eq!(before, snapshot(&fs), "nothing deleted, the removed line kept");
        assert!(crate::removed::read(&fs, &l).contains(&a()));
        assert!(fs.is_dir(&a().base(&l).unwrap()).unwrap());
        // The plan the dialog shows refuses the same way.
        assert!(matches!(delete_plan(&fs, &l, &a(), true), Err(Refused::CheckFailed(m)) if m.contains("Could not check")));
        // Only the game folder's listing failing counts too: the account can't be told apart.
        let (fs, l) = seeded_for_delete();
        fs.fail_reads_under(&norm(l.users_root(a().place).unwrap()));
        let rep = delete_account(&fs, &l, &a(), DeleteParts::GAME).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
    }

    #[test]
    fn delete_plan_refuses_an_unreadable_removed_list() {
        let (fs, l) = seeded_for_delete();
        fs.put(&removed_file(&l), b"");
        fs.fail_reads_under(&removed_file(&l));
        assert!(matches!(delete_plan(&fs, &l, &a(), true), Err(Refused::CheckFailed(m)) if m.contains("removed-accounts.txt")));
    }

    #[test]
    fn status_shows_a_failed_check_not_missing() {
        let (fs, l) = seeded();
        // c has no preferences2.dat at all (missing); b's files can't be checked.
        let c_prefs = game_file(&l, &c(), FileKind::Preferences2);
        let kept: Vec<(String, Vec<u8>)> = fs.paths().into_iter().filter(|p| *p != c_prefs).map(|p| (p.clone(), fs.get(&p).unwrap())).collect();
        let fs2 = MemFs::new();
        for (p, d) in &kept {
            fs2.put(p, d);
        }
        fs2.fail_reads_under(&norm(&b().base(&l).unwrap()));
        let rows = status_for(&fs2, &l, &[b(), c()]);
        assert_eq!(rows.len(), 6);
        assert!(rows.iter().filter(|r| r.account == b()).all(|r| r.info.is_err()), "a failed check is an error");
        let prefs = rows.iter().find(|r| r.account == c() && r.kind == FileKind::Preferences2).unwrap();
        assert!(matches!(prefs.info, Ok(None)), "a really missing file is missing");
        let swaps = rows.iter().find(|r| r.account == c() && r.kind == FileKind::EntrySwaps).unwrap();
        assert!(matches!(swaps.info, Ok(Some(_))));
        // The strict listing: a removed-accounts.txt that can't be read is an error.
        fs2.put(&removed_file(&l), b"");
        fs2.fail_reads_under(&removed_file(&l));
        assert!(status(&fs2, &l).is_err());
    }

    #[test]
    fn pull_reports_a_profile_whose_listing_failed() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        fs.fail_reads_under(&norm(l.users_root(Place::U10).unwrap()));
        let rep = pull(&fs, &l, now()).unwrap();
        let failed = failed_texts(&rep);
        assert_eq!(failed.len(), 1, "{:#?}", rep.lines);
        assert!(failed[0].contains("Could not read the accounts on u10"), "{failed:?}");
        // The other profile is still pulled.
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("game", &a(), FileKind::EntrySwaps));
        // Both profiles failing says so, not "No account folders found".
        fs.fail_reads_under(&norm(l.users_root(Place::U0).unwrap()));
        let rep = pull(&fs, &l, now()).unwrap();
        let failed = failed_texts(&rep);
        assert_eq!(failed.len(), 2, "{:#?}", rep.lines);
        assert!(!failed.iter().any(|t| t.contains("No account folders")), "{failed:?}");
    }

    #[test]
    fn push_reports_a_profile_whose_listing_failed() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.fail_reads_under(&norm(l.users_root(Place::U10).unwrap()));
        let before = snapshot(&fs);
        // Not "no game folder for it": the profile couldn't be read.
        let rep = push(&fs, &l, &PushSource::Each, &[a(), c()], now()).unwrap();
        let failed = failed_texts(&rep);
        assert_eq!(failed.len(), 1, "{:#?}", rep.lines);
        assert!(failed[0].contains("Could not read the accounts on u10"), "{failed:?}");
        assert_eq!(before, snapshot(&fs), "nothing pushed");
    }

    #[test]
    fn pull_fails_when_removed_list_is_unreadable() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([b()])).unwrap();
        fs.fail_reads_under(&removed_file(&l));
        let before = snapshot(&fs);
        for rep in [pull(&fs, &l, now()).unwrap(), pull_pc(&fs, &l, now()).unwrap()] {
            let failed = failed_texts(&rep);
            assert_eq!(failed.len(), 1, "{:#?}", rep.lines);
            assert!(failed[0].starts_with("Could not read removed-accounts.txt, nothing was pulled"), "{failed:?}");
            assert_eq!(rep.lines.len(), 1, "{:#?}", rep.lines);
        }
        assert_eq!(before, snapshot(&fs), "nothing pulled, and no backups made");
    }

    #[test]
    fn push_fails_when_removed_list_is_unreadable() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([b()])).unwrap();
        fs.fail_reads_under(&removed_file(&l));
        let before = snapshot(&fs);
        for rep in [
            push(&fs, &l, &PushSource::Each, &[a(), c()], now()).unwrap(),
            push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], now()).unwrap(),
        ] {
            let failed = failed_texts(&rep);
            assert_eq!(failed.len(), 1, "{:#?}", rep.lines);
            assert!(failed[0].starts_with("Could not read removed-accounts.txt, nothing was pushed"), "{failed:?}");
            assert_eq!(rep.lines.len(), 1, "{:#?}", rep.lines);
        }
        assert_eq!(before, snapshot(&fs), "nothing pushed");
    }

    /// `write_target`'s check of the game folder: a failed check says so; it is not "its
    /// game folder is gone, log in once first".
    #[test]
    fn push_says_a_failed_folder_check_is_not_a_missing_folder() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let flaky = DirCheckFails(&fs, a().base(&l).unwrap());
        let before = snapshot(&fs);
        let rep = push(&flaky, &l, &PushSource::Each, &[a()], now()).unwrap();
        let failed = failed_texts(&rep);
        assert!(!failed.is_empty(), "{:#?}", rep.lines);
        assert!(failed.iter().all(|t| t.contains("could not check the folder") && !t.contains("is gone")), "{failed:?}");
        assert_eq!(before, snapshot(&fs));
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
        // The test preferences2.dat files differ only by the name, which is kept: that
        // file is unchanged, so it is neither written nor backed up.
        assert_eq!(count_under(&fs, &backups(&a())), 2);
        assert_eq!(count_under(&fs, &backups(&c())), 2);
        assert_eq!(count_under(&fs, &backups(&b())), 0);
        assert!(rep.lines.iter().any(|x| x.text == "Copied entryswaps.dat -> u10-12222222222222222222 client"));
    }

    /// Counts reads and stats of paths under `prefix`.
    struct CountUnder {
        fs: MemFs,
        prefix: String,
        n: std::sync::atomic::AtomicUsize,
    }

    impl CountUnder {
        fn see(&self, p: &Path) {
            if norm(p).starts_with(&self.prefix) {
                self.n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    impl Fs for CountUnder {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> { self.see(p); self.fs.read(p) }
        fn write(&self, p: &Path, d: &[u8]) -> io::Result<()> { self.fs.write(p, d) }
        fn info(&self, p: &Path) -> io::Result<Option<crate::FileInfo>> { self.see(p); self.fs.info(p) }
        fn is_dir(&self, p: &Path) -> io::Result<bool> { self.fs.is_dir(p) }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> { self.fs.create_dir_all(p) }
        fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> { self.fs.fix_app_perms(p) }
        fn game_running(&self) -> io::Result<bool> { self.fs.game_running() }
        fn stop_game(&self) -> io::Result<()> { self.fs.stop_game() }
        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> { self.fs.list_dir(p) }
        fn remove_dir_all(&self, p: &Path) -> io::Result<()> { self.fs.remove_dir_all(p) }
    }

    /// One source pushed to several targets: its copies are read once (an info and a read
    /// per file), not once per target.
    #[test]
    fn push_from_one_source_reads_its_copies_once() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let prefix = format!("{}/", norm(&l.current_copies(&b())));
        let fs = CountUnder { fs, prefix, n: Default::default() };
        let rep = push(&fs, &l, &PushSource::From(b()), &[a(), c()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.n.load(std::sync::atomic::Ordering::Relaxed), 2 * FileKind::ALL.len());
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
        assert!(!fs.is_dir(Path::new(&format!("{}/999", l.u10_users.display()))).unwrap(), "no users/<id> made");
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
        assert!(rep.lines.iter().any(|x| x.text.starts_with("Could not back up")));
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
        // entryswapsalt.dat is unchanged, in the game and in the copy.
        fs.put(&cur_file(&l, &b(), FileKind::EntrySwapsAlt), &bytes("game", &b(), FileKind::EntrySwapsAlt));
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
        assert_eq!(fs.get(&cur_file(&l, &b(), alt)).unwrap(), bytes("game", &b(), alt));
        assert!(rep.lines.iter().any(|x| x.text == "Unchanged: entryswapsalt.dat"));
        // Two game backups and two mirror backups.
        assert_eq!(count_under(&fs, &backups(&b())), 4);
    }

    /// C2: a game save whose write to the copy failed left the copy stale. The next save
    /// finds the game file unchanged but still brings the copy in line (backing it up), so
    /// a later push can't put the old file back. Without copies, none are made.
    #[test]
    fn save_game_updates_a_stale_copy_of_an_unchanged_game_file() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let k = FileKind::EntrySwaps;
        let new = bytes("new", &b(), k);
        // The earlier save wrote the game file only.
        fs.put(&game_file(&l, &b(), k), &new);
        let rep = save_profile(&fs, &l, &SaveTarget::Game(b()), &[(k, new.clone())], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&cur_file(&l, &b(), k)).unwrap(), new, "the copy is brought in line");
        let mirror = Subject::Copied { from: End::Edited(k.file_name().into()), to: End::Copy { account: b(), path: l.current_path(&b(), k) } };
        assert!(rep.lines.iter().any(|x| x.subject == Some(mirror.clone())), "{:#?}", rep.lines);
        assert_eq!(count_under(&fs, &backups(&b())), 1, "the old copy is backed up");
        // In line already: nothing written.
        let before = snapshot(&fs);
        save_profile(&fs, &l, &SaveTarget::Game(b()), &[(k, new.clone())], now()).unwrap();
        assert_eq!(snapshot(&fs), before);
        // An account without copies gets none.
        fs.put(&game_file(&l, &c(), k), &new);
        let fs = without(&fs, &cur_file(&l, &c(), k));
        let fs = without(&fs, &cur_file(&l, &c(), FileKind::EntrySwapsAlt));
        let fs = without(&fs, &cur_file(&l, &c(), FileKind::Preferences2));
        let rep = save_profile(&fs, &l, &SaveTarget::Game(c()), &[(k, new)], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(!fs.is_dir(&l.current_copies(&c())).unwrap());
    }

    #[test]
    fn save_game_never_creates_an_account_folder() {
        let (fs, l) = seeded();
        let ghost = AccountId::new(Place::U0, "42");
        let rep = save_profile(&fs, &l, &SaveTarget::Game(ghost.clone()), &[(FileKind::EntrySwaps, b"x".to_vec())], now()).unwrap();
        assert_eq!(rep.failures, 1, "{:?}", rep.lines);
        assert!(!fs.is_dir(&ghost.base(&l).unwrap()).unwrap());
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
            fn is_dir(&self, p: &Path) -> io::Result<bool> { self.0.is_dir(p) }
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

    /// C10: without root, a game save and a delete say so, not "the game is running" (an
    /// unanswered game check reads as running), and change nothing.
    #[test]
    fn save_and_delete_without_root_say_no_root() {
        let (fs, l) = seeded_for_delete();
        fs.set_root(false);
        let before = snapshot(&fs);
        let files = vec![(FileKind::EntrySwaps, b"zzz".to_vec())];
        assert_eq!(save_profile(&fs, &l, &SaveTarget::Game(c()), &files, now()), Err(Refused::NoRoot));
        assert_eq!(delete_account(&fs, &l, &a(), DeleteParts::ALL), Err(Refused::NoRoot));
        assert_eq!(delete_account(&fs, &l, &a(), DeleteParts::COPY), Err(Refused::NoRoot));
        assert_eq!(before, snapshot(&fs));
        assert_eq!(Refused::NoRoot.to_string(), NO_ROOT);
    }

    /// M3: saving into a PC client account folder (`<pc users>/<id>`, however spelled) is
    /// refused while the client runs, whoever calls it; any other folder is not.
    #[test]
    fn save_into_a_pc_account_folder_is_refused_while_the_game_runs() {
        let (fs, l) = seeded();
        fs.set_running(true);
        let before = snapshot(&fs);
        let files = vec![(FileKind::EntrySwaps, b"zzz".to_vec())];
        let dir = pc_a().base(&l).unwrap();
        let spelled = PathBuf::from(format!("{}/", norm(&dir).to_uppercase()));
        for dir in [dir, spelled] {
            let target = SaveTarget::Folder { dir: dir.clone(), backup_dir: l.backup_dir_for(&pc_a()) };
            assert_eq!(save_profile(&fs, &l, &target, &files, now()), Err(Refused::GameRunning), "{dir:?}");
        }
        assert_eq!(before, snapshot(&fs));
        fs.mkdir("/out");
        let other = SaveTarget::Folder { dir: PathBuf::from("/out"), backup_dir: PathBuf::from("/bk") };
        assert_eq!(save_profile(&fs, &l, &other, &files, now()).unwrap().failures, 0);
        assert!(save_profile(&fs, &l, &SaveTarget::current(&l, &pc_a()), &files, now()).is_ok(), "its copy is not the game's");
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
        assert_eq!(fs.get("/bk/entryswaps_20261203_100000Z.dat").unwrap(), b"old");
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
        let rows = status(&fs, &l).unwrap();
        assert_eq!(rows.len(), 12, "four accounts");
        let r = rows.iter().find(|r| r.account == a() && r.kind == FileKind::EntrySwaps).unwrap();
        assert_eq!(r.info.as_ref().unwrap().as_ref().unwrap().size, 1);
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
        // The test preferences2.dat files differ only by the name, which is kept: that
        // file is unchanged, so it is neither written nor backed up.
        assert_eq!(count_under(&fs, &format!("{SYNC}/osrs_backups/{}/", a().key())), 2);
        assert_eq!(count_under(&fs, &format!("{SYNC}/osrs_backups/u0-{}/", b().id)), 2);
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

    fn deleted_line(a: &AccountId, game: bool, copy: bool, text: &str) -> ReportLine {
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
        assert_eq!(fs.get(&format!("{}entryswaps_20261201_120000.dat", backups(&a()))).unwrap(), b"bk", "osrs_backups/<key>/ kept");
        assert!(fs.is_dir(Path::new(&norm(&l.u0_users))).unwrap(), "the users root stays");
        assert!(fs.is_dir(&l.current_dir()).unwrap(), "current/ stays");
        assert_eq!(discover(&fs, &l).accounts, vec![b(), c(), pc_a()]);
        assert_eq!(crate::accounts::accounts_with_copies(&fs, &l), vec![b(), c(), pc_a()]);
        // Deleting the PC account leaves the phone's alone; its backups stay.
        let rep = delete_account(&fs, &l, &pc_a(), DeleteParts::BOTH).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(discover(&fs, &l).accounts, vec![b(), c()]);
        assert_eq!(crate::accounts::accounts_with_copies(&fs, &l), vec![b(), c()]);
        assert_eq!(fs.get(&format!("{}entryswaps_20261201_120000.dat", backups(&pc_a()))).unwrap(), b"bk");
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
        assert_eq!(fs.get(&format!("{}entryswaps_20261201_120000.dat", backups(&a()))).unwrap(), b"bk");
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
        assert_eq!(fs.get(&format!("{}entryswaps_20261201_120000.dat", backups(&pc_a()))).unwrap(), b"bk");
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
        assert!(fs.get(&norm(&l.sync_dir.join("removed-accounts.txt"))).is_none());
        // The file can't be read: the folders go, a plain note (not a failure), nothing written.
        let (fs, l) = seeded_for_delete();
        let file = norm(&l.sync_dir.join("removed-accounts.txt"));
        fs.put(&file, format!("{}\n", a().key()).as_bytes());
        fs.fail_reads_under(&file);
        let rep = delete_account(&fs, &l, &a(), DeleteParts::ALL).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(matches!(rep.lines[0].subject, Some(Subject::Deleted { game: true, copy: true, backups: true, unlisted: false, .. })));
        let note = format!("Couldn't check removed-accounts.txt; if {} is listed under Removed accounts, delete again.", a().key());
        assert_eq!(rep.lines.last().unwrap().text, note);
        assert!(rep.lines.last().unwrap().ok);
        assert_eq!(fs.get(&file).unwrap(), format!("{}\n", a().key()).as_bytes(), "not written");
        assert!(!fs.is_dir(&l.backup_dir_for(&a())).unwrap());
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
        // Nothing to back up for the new file; entryswapsalt.dat is backed up as usual.
        // The test preferences2.dat files differ only by the name, which is kept: that
        // file is unchanged, so it is neither written nor backed up.
        assert_eq!(count_under(&fs, &backups(&b())), 1);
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
        assert!(!fs.is_dir(&ghost.base(&l).unwrap()).unwrap());
    }

    // ---- Restore an account's copy from its backups (Task 12s) ----

    /// The instant a backup name's time `s` says: `YYYYmmdd_HHMMSS` (old: local time) or
    /// `YYYYmmdd_HHMMSSZ` (UTC).
    fn at(s: &str) -> DateTime<Utc> {
        crate::backup::parse_backup_name(&format!("entryswaps_{s}.dat")).unwrap().1
    }

    /// `a`'s backups of entryswaps.dat and preferences2.dat made at `ts`.
    fn put_set(fs: &MemFs, a: &AccountId, ts: &str, tag: &str) {
        for k in [FileKind::EntrySwaps, FileKind::Preferences2] {
            let stem = k.file_name().trim_end_matches(".dat");
            fs.put(&format!("{}{stem}_{ts}.dat", backups(a)), &bytes(tag, a, k));
        }
    }

    fn set_at(fs: &MemFs, l: &Layout, a: &AccountId, ts: &str) -> crate::backup::BackupSet {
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
                format!("Restored entryswaps.dat to current/{key}/"),
                format!("Restored preferences2.dat to current/{key}/"),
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
        assert!(!rep.lines.iter().any(|x| x.text.starts_with("backed up") || x.text.starts_with("Restored")), "{:#?}", rep.lines);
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

    /// A MemFs whose `n`th write into `current/` fails.
    struct FailCopyWrite(MemFs, std::cell::Cell<usize>, usize);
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
            assert_eq!(last.text, format!("{key}: restore stopped at {stopped}"));
            let names = [bk("entryswaps"), bk("entryswapsalt"), bk("preferences2")];
            let Some(Subject::RestoreStopped { account, file, done: written, backups: made }) = &last.subject else { panic!("{last:?}") };
            assert_eq!((account, file.as_str(), written, made.as_slice()), (&a(), stopped, &done.iter().map(|d| d.to_string()).collect::<Vec<_>>(), &names[..]));
            assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Restored { .. }))));
            // The backups it names hold the old copy.
            assert_eq!(f.0.get(&format!("{}{}", backups(&a()), bk("preferences2"))).unwrap(), bytes("cur", &a(), FileKind::Preferences2));
        }
    }

    #[test]
    fn one_operation_shares_one_round() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        // Only one file's round-1 name is taken at now(): every file of the next
        // operation goes to round 2, so each listed set is one operation's.
        let ts = "20261203_100000Z";
        fs.put(&format!("{}entryswaps_{ts}.dat", backups(&a())), b"earlier");
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let sets = crate::backup::list_backups(&fs, &l, &a());
        let shape: Vec<(u32, usize)> = sets.iter().map(|s| (s.round, s.files.len())).collect();
        assert_eq!(shape, [(2, 3), (1, 1)]);
        // A push into the game (of changed copies), then a restore, in the same second:
        // rounds 3 and 4, each whole.
        seed_current(&fs, &l, "next");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let set = crate::backup::list_backups(&fs, &l, &a()).into_iter().find(|s| s.round == 2).unwrap();
        restore(&fs, &l, &a(), &set, now()).unwrap();
        let shape: Vec<(u32, usize)> = crate::backup::list_backups(&fs, &l, &a()).iter().map(|s| (s.round, s.files.len())).collect();
        assert_eq!(shape, [(4, 3), (3, 3), (2, 3), (1, 1)]);
        // A game save backs up the game files and the copy's: two whole rounds after the
        // pull's (round 1).
        let files: Vec<(FileKind, Vec<u8>)> = FileKind::ALL.iter().map(|k| (*k, bytes("new", &b(), *k))).collect();
        seed_current(&fs, &l, "cur");
        save_profile(&fs, &l, &SaveTarget::Game(b()), &files, now()).unwrap();
        let shape: Vec<(u32, usize)> = crate::backup::list_backups(&fs, &l, &b()).iter().map(|s| (s.round, s.files.len())).collect();
        assert_eq!(shape, [(3, 3), (2, 3), (1, 3)]);
        let set = |r: u32| crate::backup::list_backups(&fs, &l, &b()).into_iter().find(|s| s.round == r).unwrap();
        assert_eq!(fs.get(&norm(&set(2).files[0].1)).unwrap(), bytes("game", &b(), FileKind::EntrySwaps), "round 2: the game's");
        assert_eq!(fs.get(&norm(&set(3).files[0].1)).unwrap(), bytes("cur", &b(), FileKind::EntrySwaps), "round 3: the copy's");
    }

    /// `n` old backups of `a`'s entryswaps.dat, one a day from 1 November 2026 (10:00).
    fn old_backups(fs: &MemFs, acct: &AccountId, n: u32) -> Vec<String> {
        (1..=n)
            .map(|d| {
                let p = format!("{}entryswaps_202611{d:02}_100000.dat", backups(acct));
                fs.put(&p, format!("old {d}").as_bytes());
                p
            })
            .collect()
    }

    /// `acct`'s entryswaps.dat backups, oldest first.
    fn swaps_backups(fs: &MemFs, acct: &AccountId) -> Vec<String> {
        fs.paths().into_iter().filter(|p| p.starts_with(&backups(acct)) && p.contains("/entryswaps_")).collect()
    }

    /// What each prune line says went: account, kind, how many, and the range of times.
    type PrunedLine = (AccountId, FileKind, usize, DateTime<Utc>, DateTime<Utc>);
    fn pruned(rep: &Report) -> Vec<PrunedLine> {
        rep.lines
            .iter()
            .filter_map(|x| match &x.subject {
                Some(Subject::Pruned { account, kind, count, oldest, newest }) => Some((account.clone(), *kind, *count, *oldest, *newest)),
                _ => None,
            })
            .collect()
    }

    fn keep_last(fs: &MemFs, l: &Layout, n: u32) {
        crate::retention::write(fs, l, crate::retention::Keep::Last(n)).unwrap();
    }

    /// After a pull, a push, a save and a restore, each account they backed up keeps
    /// only the newest N backups of each file; the run's own backups stay, and its report
    /// lists what was deleted. Other accounts are not touched.
    #[test]
    fn every_operation_that_backs_up_prunes_to_the_setting() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let old = old_backups(&fs, &a(), 6);
        let b_old = old_backups(&fs, &b(), 7);
        keep_last(&fs, &l, 5);
        // Pull: every copy differs from its game file, so every account gets a backup;
        // a and b each have more entryswaps.dat backups than N.
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let made = format!("{}entryswaps_20261203_100000Z.dat", backups(&a()));
        assert_eq!(swaps_backups(&fs, &a()), [&old[2..], std::slice::from_ref(&made)].concat(), "the 2 oldest went");
        assert_eq!(swaps_backups(&fs, &b()).len(), 5);
        let name = |p: &String| p.rsplit('/').next().unwrap().to_string();
        let at = |p: &String| crate::backup::parse_backup_name(&name(p)).unwrap().1;
        let got = pruned(&rep);
        assert!(got.contains(&(a(), FileKind::EntrySwaps, 2, at(&old[0]), at(&old[1]))), "{got:#?}");
        assert!(got.contains(&(b(), FileKind::EntrySwaps, 3, at(&b_old[0]), at(&b_old[2]))), "{got:#?}");
        let said = rep.lines.iter().filter(|l| l.text.contains("deleted")).map(|l| l.text.clone()).collect::<Vec<_>>();
        assert!(!said.iter().any(|t| t.contains("entryswaps_2026")), "names go to the log, not the report: {said:#?}");
        // Push (changed copies): a gets a game backup in the same second, round 2.
        seed_current(&fs, &l, "next");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(swaps_backups(&fs, &a()).len(), 5);
        assert!(!fs.paths().contains(&old[2]), "the oldest went");
        assert_eq!(pruned(&rep), [(a(), FileKind::EntrySwaps, 1, at(&old[2]), at(&old[2]))]);
        // A game save backs up the game file; the copy holds the same bytes, so its
        // backup is that one (C9): one more, the oldest goes.
        let files = vec![(FileKind::EntrySwaps, b"saved".to_vec())];
        let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &files, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let left = swaps_backups(&fs, &a());
        assert_eq!(left.len(), 5);
        assert_eq!(pruned(&rep), [(a(), FileKind::EntrySwaps, 1, at(&old[3]), at(&old[3]))]);
        // A restore backs up the copy first: one more, the oldest goes.
        let set = crate::backup::list_backups(&fs, &l, &a()).into_iter().find(|s| s.round == 1).unwrap();
        let rep = restore(&fs, &l, &a(), &set, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(swaps_backups(&fs, &a()).len(), 5);
        assert_eq!(pruned(&rep), [(a(), FileKind::EntrySwaps, 1, at(&old[4]), at(&old[4]))]);
        // c had only its own new backups: nothing of it went.
        assert!(!rep.lines.iter().any(|x| matches!(&x.subject, Some(Subject::Pruned { account, .. }) if *account == c())));
    }

    /// Forever (the default, or no setting at all) never deletes a backup.
    #[test]
    fn forever_never_prunes() {
        for setting in [None, Some(crate::retention::Keep::Forever)] {
            let (fs, l) = seeded();
            seed_current(&fs, &l, "old");
            if let Some(k) = setting {
                crate::retention::write(&fs, &l, k).unwrap();
            }
            old_backups(&fs, &a(), 30);
            let rep = pull(&fs, &l, now()).unwrap();
            assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
            assert_eq!(swaps_backups(&fs, &a()).len(), 31);
            assert!(pruned(&rep).is_empty());
        }
    }

    /// A backup the running operation made is never deleted, even when its name is the
    /// oldest (a clock set back). Nor is any other of its kind: pruning them would make
    /// the next run delete the fresh one, so that kind is left alone and Results says so.
    #[test]
    fn a_backup_just_made_is_never_pruned() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let later: Vec<String> = (1..=6)
            .map(|d| {
                let p = format!("{}entryswaps_202701{d:02}_100000.dat", backups(&a()));
                fs.put(&p, b"later");
                p
            })
            .collect();
        keep_last(&fs, &l, 5);
        let rep = pull(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let made = format!("{}entryswaps_20261203_100000Z.dat", backups(&a()));
        assert_eq!(swaps_backups(&fs, &a()), [&[made][..], &later[..]].concat(), "none deleted");
        let skipped: Vec<&ReportLine> = rep.lines.iter().filter(|x| matches!(x.subject, Some(Subject::PruneSkipped { .. }))).collect();
        assert_eq!(skipped.len(), 1, "{:#?}", rep.lines);
        assert_eq!(skipped[0].subject, Some(Subject::PruneSkipped { account: a(), kind: FileKind::EntrySwaps }));
        assert!(skipped[0].ok);
        assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Pruned { .. }))), "{:#?}", rep.lines);
        // With the clock right again, the next run's backup is the newest: the oldest go.
        seed_current(&fs, &l, "newer");
        let rep = pull(&fs, &l, chrono::NaiveDate::from_ymd_opt(2027, 2, 1).unwrap().and_hms_opt(9, 0, 0).unwrap().and_utc()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(swaps_backups(&fs, &a()).len(), 5);
        assert!(!swaps_backups(&fs, &a()).contains(&later[0]));
    }

    /// C9 makes partial sets: a file whose newest backup already holds its bytes isn't
    /// backed up again, so that run's set lists only the files that changed, and
    /// restoring it restores only those.
    #[test]
    fn a_set_lists_only_the_files_that_changed() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        // entryswaps.dat's newest backup is the copy as it is.
        fs.put(&format!("{}entryswaps_20261201_120000.dat", backups(&a())), &bytes("old", &a(), FileKind::EntrySwaps));
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        let sets = crate::backup::list_backups(&fs, &l, &a());
        let kinds: Vec<FileKind> = sets[0].files.iter().map(|f| f.0).collect();
        assert_eq!(kinds, [FileKind::EntrySwapsAlt, FileKind::Preferences2], "the pull's set");
        seed_current(&fs, &l, "edited");
        let rep = restore(&fs, &l, &a(), &sets[0], now() + chrono::Duration::minutes(1)).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwapsAlt)).unwrap(), bytes("old", &a(), FileKind::EntrySwapsAlt));
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("old", &a(), FileKind::Preferences2));
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("edited", &a(), FileKind::EntrySwaps), "not in the set");
    }

    /// A restore keeps the set it restored from, however old, through the prune of the
    /// same run.
    #[test]
    fn restore_keeps_its_own_set() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let old = old_backups(&fs, &a(), 5);
        keep_last(&fs, &l, 5);
        let oldest = crate::backup::list_backups(&fs, &l, &a()).pop().unwrap();
        assert_eq!(norm(&oldest.files[0].1), old[0]);
        let rep = restore(&fs, &l, &a(), &oldest, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(fs.get(&old[0]).is_some(), "its own set stays");
        // The copy's backup made it 6; the one beyond 5 is that set, so none went.
        assert_eq!(swaps_backups(&fs, &a()).len(), 6);
        assert!(pruned(&rep).is_empty());
    }

    // The sync record (I1): `current/<key>/synced.txt`, and the warnings it gives.

    fn conflict(a: AccountId, kind: FileKind, side: Side) -> Conflict {
        Conflict { account: a, kind, side }
    }

    fn record_of(fs: &MemFs, l: &Layout, a: &AccountId) -> Option<String> {
        fs.get(&norm(&crate::synced::record_path(l, a))).map(|b| String::from_utf8(b).unwrap())
    }

    /// `a`'s record line for `kind`: (game hash, copy hash or `-`).
    fn recorded(fs: &MemFs, l: &Layout, a: &AccountId, kind: FileKind) -> Option<(String, String)> {
        let text = record_of(fs, l, a)?;
        let line = text.lines().find(|x| x.starts_with(&format!("{} ", kind.file_name())))?;
        let parts: Vec<&str> = line.split(' ').collect();
        Some((parts[1].to_string(), parts[2].to_string()))
    }

    fn hex(b: &[u8]) -> String {
        format!("{:016x}", content_hash(b))
    }

    #[test]
    fn pull_then_game_edit_flags_push() {
        let (fs, l) = seeded();
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        let prefs = game_file(&l, &a(), FileKind::Preferences2);
        // Played since: the game changed its preferences2.dat (only its name record, here).
        fs.put(&prefs, &bytes("played", &a(), FileKind::Preferences2));
        let want = vec![conflict(a(), FileKind::Preferences2, Side::Game)];
        assert_eq!(push_conflicts(&fs, &l, &[a(), b()], &PushSource::Each).unwrap().conflicts, want);
        // b's copy differs from it only in the name, which a push keeps: nothing is lost.
        assert!(push_conflicts(&fs, &l, &[a()], &PushSource::From(b())).unwrap().conflicts.is_empty());
        // A ground item hidden in the game is.
        let mut played = osrs_formats::Prefs::parse(&bytes("played", &a(), FileKind::Preferences2)).unwrap();
        played.hidden_ground_items_mut().push("Played item".into());
        fs.put(&prefs, &played.to_bytes().unwrap());
        assert_eq!(push_conflicts(&fs, &l, &[a()], &PushSource::From(b())).unwrap().conflicts, want);
        assert!(pull_conflicts(&fs, &l, false).unwrap().conflicts.is_empty(), "the copies are as pulled");
        // A game file that already holds what would be pushed loses nothing.
        fs.put(&prefs, &fs.get(&cur_file(&l, &a(), FileKind::Preferences2)).unwrap());
        assert!(push_conflicts(&fs, &l, &[a()], &PushSource::Each).unwrap().conflicts.is_empty());
        // Nor does one a push would not write: its copy is gone.
        fs.put(&prefs, &bytes("played", &a(), FileKind::Preferences2));
        fs.remove(&cur_file(&l, &a(), FileKind::Preferences2));
        assert!(push_conflicts(&fs, &l, &[a()], &PushSource::Each).unwrap().conflicts.is_empty());
    }

    #[test]
    fn pull_then_copy_save_flags_pull() {
        let (fs, l) = seeded();
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        // Edited and saved in the editor since.
        fs.put(&cur_file(&l, &a(), FileKind::EntrySwaps), b"1\nedited\n");
        let want = vec![conflict(a(), FileKind::EntrySwaps, Side::Copy)];
        assert_eq!(pull_conflicts(&fs, &l, false).unwrap().conflicts, want);
        assert!(push_conflicts(&fs, &l, &[a(), b(), c()], &PushSource::Each).unwrap().conflicts.is_empty(), "the game files are as pulled");
        // Pulling anyway brings the record in line: nothing more to warn about.
        assert_eq!(pull(&fs, &l, now() + chrono::Duration::minutes(1)).unwrap().failures, 0);
        assert!(pull_conflicts(&fs, &l, false).unwrap().conflicts.is_empty());
        // A game file Pull would not copy (damaged) replaces nothing.
        fs.put(&cur_file(&l, &a(), FileKind::EntrySwaps), b"1\nedited\n");
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"1\ncut sh");
        assert!(pull_conflicts(&fs, &l, false).unwrap().conflicts.is_empty());
        // Without root nothing can be checked.
        fs.set_root(false);
        assert_eq!(pull_conflicts(&fs, &l, false), Err(Refused::NoRoot));
        assert_eq!(push_conflicts(&fs, &l, &[a()], &PushSource::Each), Err(Refused::NoRoot));
    }

    #[test]
    fn no_record_no_conflict() {
        let (fs, l) = seeded();
        // Copies that differ from the game files, but no sync was ever recorded.
        seed_current(&fs, &l, "cur");
        assert!(pull_conflicts(&fs, &l, false).unwrap().conflicts.is_empty());
        assert!(push_conflicts(&fs, &l, &[a(), b(), c()], &PushSource::Each).unwrap().conflicts.is_empty());
        assert!(push_conflicts(&fs, &l, &[a(), c()], &PushSource::From(b())).unwrap().conflicts.is_empty());
        // Neither check writes anything.
        assert_eq!(record_of(&fs, &l, &a()), None);
    }

    #[test]
    fn push_updates_record_so_next_push_is_quiet() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            let h = hex(&bytes("cur", &a(), k));
            assert_eq!(recorded(&fs, &l, &a(), k), Some((h.clone(), h)), "{k:?}");
        }
        // The copy is edited and saved again: the game file is as pushed, so the next
        // push has nothing to warn about, but a pull would replace the edit.
        fs.put(&cur_file(&l, &a(), FileKind::EntrySwaps), b"1\nedited again\n");
        assert!(push_conflicts(&fs, &l, &[a()], &PushSource::Each).unwrap().conflicts.is_empty());
        assert_eq!(pull_conflicts(&fs, &l, false).unwrap().conflicts, vec![conflict(a(), FileKind::EntrySwaps, Side::Copy)]);
        assert_eq!(push(&fs, &l, &PushSource::Each, &[a()], now() + chrono::Duration::minutes(1)).unwrap().failures, 0);
        assert!(pull_conflicts(&fs, &l, false).unwrap().conflicts.is_empty());
        // An unchanged file refreshes its line too.
        fs.put(&crate::synced::record_path(&l, &a()).to_string_lossy().replace('\\', "/"), b"");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], now() + chrono::Duration::minutes(2)).unwrap();
        assert!(rep.lines.iter().all(|x| x.text.starts_with("Unchanged")), "{:#?}", rep.lines);
        let h = hex(b"1\nedited again\n");
        assert_eq!(recorded(&fs, &l, &a(), FileKind::EntrySwaps), Some((h.clone(), h)));
        // Only the accounts pushed to get a record.
        assert_eq!(record_of(&fs, &l, &b()), None);
    }

    #[test]
    fn cross_account_push_updates_only_target_game_hash() {
        let (fs, l) = seeded();
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        let (before_a, before_b) = (record_of(&fs, &l, &a()).unwrap(), record_of(&fs, &l, &b()).unwrap());
        // b's copy is edited, then pushed to a.
        fs.put(&cur_file(&l, &b(), FileKind::EntrySwaps), b"1\nfrom b\n");
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], now() + chrono::Duration::minutes(1)).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            let game = fs.get(&game_file(&l, &a(), k)).unwrap();
            let (g, copy) = recorded(&fs, &l, &a(), k).unwrap();
            assert_eq!(g, hex(&game), "{k:?}: a's game hash is what was pushed");
            assert_eq!(copy, hex(&bytes("game", &a(), k)), "{k:?}: a's copy hash is kept");
        }
        assert_ne!(record_of(&fs, &l, &a()).unwrap(), before_a);
        assert_eq!(record_of(&fs, &l, &b()).unwrap(), before_b, "the source's record is untouched");
        // A target without a line for a file gets the game hash and `-`: its copy's state
        // is not known.
        fs.mkdir(&norm(&l.current_copies(&pc_a())));
        let rep = push_pc(&fs, &l, &PushSource::From(b()), &[pc_a()], now() + chrono::Duration::minutes(2)).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let swaps = fs.get(&game_file(&l, &pc_a(), FileKind::EntrySwaps)).unwrap();
        assert_eq!(recorded(&fs, &l, &pc_a(), FileKind::EntrySwaps), Some((hex(&swaps), "-".into())));
        // An unknown copy hash never warns before a pull.
        fs.put(&cur_file(&l, &pc_a(), FileKind::EntrySwaps), b"1\nsomething\n");
        assert!(pull_conflicts(&fs, &l, true).unwrap().conflicts.is_empty());
        // A target without a copy folder gets no record, and no folder.
        fs.remove(&norm(&crate::synced::record_path(&l, &c())));
        let mut no_copy = l.clone();
        no_copy.sync_dir = "/elsewhere/bankstander".into();
        let rep = push(&fs, &no_copy, &PushSource::From(b()), &[c()], now() + chrono::Duration::minutes(3)).unwrap();
        assert!(!rep.lines.iter().any(|x| x.text.contains("sync state")), "{:#?}", rep.lines);
        assert!(!fs.is_dir(&no_copy.current_copies(&c())).unwrap());
    }

    #[test]
    fn damaged_record_is_ignored() {
        let (fs, l) = seeded();
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        let record = norm(&crate::synced::record_path(&l, &a()));
        fs.put(&game_file(&l, &a(), FileKind::Preferences2), &bytes("played", &a(), FileKind::Preferences2));
        fs.put(&cur_file(&l, &a(), FileKind::EntrySwaps), b"1\nedited\n");
        for junk in [&b"entryswaps.dat 12 34\n"[..], b"garbage", &[0xff, 0x00]] {
            fs.put(&record, junk);
            assert!(push_conflicts(&fs, &l, &[a()], &PushSource::Each).unwrap().conflicts.is_empty(), "{junk:?}");
            assert!(pull_conflicts(&fs, &l, false).unwrap().conflicts.is_empty(), "{junk:?}");
        }
        // Unreadable counts as none too.
        fs.fail_reads_under(&record);
        assert!(pull_conflicts(&fs, &l, false).unwrap().conflicts.is_empty());
        // A pull writes a good one again.
        let (fs, l) = seeded();
        fs.put(&norm(&crate::synced::record_path(&l, &a())), b"garbage");
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        let h = hex(&bytes("game", &a(), FileKind::EntrySwaps));
        assert_eq!(recorded(&fs, &l, &a(), FileKind::EntrySwaps), Some((h.clone(), h)));
    }

    /// A file that can't be read is listed as not checked, never taken for unchanged; the
    /// other files and accounts are still checked.
    #[test]
    fn a_failed_check_is_listed_not_taken_for_no_conflict() {
        let unchecked = |found: &Found| found.unchecked.iter().map(|u| (u.account.clone(), u.kind)).collect::<Vec<_>>();
        let (fs, l) = seeded();
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        fs.put(&game_file(&l, &b(), FileKind::EntrySwaps), b"1\nplayed\n");
        fs.fail_reads_under(&game_file(&l, &a(), FileKind::Preferences2));
        let found = push_conflicts(&fs, &l, &[a(), b()], &PushSource::Each).unwrap();
        assert_eq!(unchecked(&found), [(a(), FileKind::Preferences2)]);
        assert!(found.unchecked[0].why.contains("blocked"), "{:?}", found.unchecked);
        assert_eq!(found.conflicts, [conflict(b(), FileKind::EntrySwaps, Side::Game)]);
        let (fs, l) = seeded();
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        fs.put(&cur_file(&l, &b(), FileKind::EntrySwaps), b"1\nedited\n");
        fs.fail_reads_under(&cur_file(&l, &a(), FileKind::Preferences2));
        let found = pull_conflicts(&fs, &l, false).unwrap();
        assert_eq!(unchecked(&found), [(a(), FileKind::Preferences2)]);
        assert_eq!(found.conflicts, [conflict(b(), FileKind::EntrySwaps, Side::Copy)]);
        // A game file that can't be read, once the copy has changed, too.
        let (fs, l) = seeded();
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        fs.put(&cur_file(&l, &a(), FileKind::EntrySwaps), b"1\nedited\n");
        fs.fail_reads_under(&game_file(&l, &a(), FileKind::EntrySwaps));
        assert_eq!(unchecked(&pull_conflicts(&fs, &l, false).unwrap()), [(a(), FileKind::EntrySwaps)]);
    }

    /// Pull checks the accounts it would pull, found afresh: a new account, not a removed
    /// one, the PC's only for Pull PC.
    #[test]
    fn pull_conflicts_finds_the_accounts_pull_does() {
        let (fs, l) = seeded();
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        assert_eq!(pull_pc(&fs, &l, now()).unwrap().failures, 0);
        for acct in [a(), c(), pc_a()] {
            fs.put(&cur_file(&l, &acct, FileKind::EntrySwaps), b"1\nedited\n");
        }
        let accounts = |found: Found| found.conflicts.into_iter().map(|c| c.account).collect::<Vec<_>>();
        assert_eq!(accounts(pull_conflicts(&fs, &l, false).unwrap()), [a(), c()]);
        assert_eq!(accounts(pull_conflicts(&fs, &l, true).unwrap()), [pc_a()]);
        crate::removed::set_removed(&fs, &l, &c(), true).unwrap();
        assert_eq!(accounts(pull_conflicts(&fs, &l, false).unwrap()), [a()], "removed: not pulled, not checked");
        // removed-accounts.txt can't be read: the pull would write nothing, and says why.
        fs.fail_reads_under(&format!("{}/removed-accounts.txt", norm(&l.sync_dir)));
        assert!(matches!(pull_conflicts(&fs, &l, false), Err(Refused::CheckFailed(_))));
    }

    /// The record follows what was written: a copy that couldn't be written keeps its old
    /// line, so the next pull still warns about it.
    #[test]
    fn a_failed_pull_write_keeps_the_old_record_line() {
        let (fs, l) = seeded();
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        let before = recorded(&fs, &l, &a(), FileKind::EntrySwaps).unwrap();
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"1\nplayed\n");
        fs.put(&game_file(&l, &a(), FileKind::Preferences2), &bytes("played", &a(), FileKind::Preferences2));
        fs.fail_writes_under(&cur_file(&l, &a(), FileKind::EntrySwaps));
        let rep = pull(&fs, &l, now() + chrono::Duration::minutes(1)).unwrap();
        assert_eq!(rep.op_failures(), 1, "{:#?}", rep.lines);
        assert_eq!(recorded(&fs, &l, &a(), FileKind::EntrySwaps).unwrap(), before, "not written: its line stays");
        let h = hex(&bytes("played", &a(), FileKind::Preferences2));
        assert_eq!(recorded(&fs, &l, &a(), FileKind::Preferences2), Some((h.clone(), h)), "written: its line follows");
    }

    /// A record that can't be read is not written over with one run's lines: it stays,
    /// and Results says the state was not recorded.
    #[test]
    fn an_unreadable_record_is_not_written_over() {
        let (fs, l) = seeded();
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        let record = norm(&crate::synced::record_path(&l, &a()));
        let before = fs.get(&record).unwrap();
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"1\nplayed\n");
        fs.fail_reads_under(&record);
        let rep = pull(&fs, &l, now() + chrono::Duration::minutes(1)).unwrap();
        let line = format!("Could not record the sync state of {}: ", a().key());
        assert!(rep.lines.iter().any(|x| !x.ok && x.text.starts_with(&line)), "{:#?}", rep.lines);
        assert_eq!((rep.failures, rep.op_failures()), (1, 0));
        assert_eq!(fs.get(&record).unwrap(), before, "left as it was");
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), b"1\nplayed\n", "pulled");
    }

    #[test]
    fn record_write_failure_does_not_fail_the_run() {
        let (fs, l) = seeded();
        fs.fail_writes_under(&norm(&crate::synced::record_path(&l, &a())));
        let rep = pull(&fs, &l, now()).unwrap();
        let line = format!("Could not record the sync state of {}: ", a().key());
        assert!(rep.lines.iter().any(|x| !x.ok && x.text.starts_with(&line)), "{:#?}", rep.lines);
        assert_eq!((rep.failures, rep.op_failures()), (1, 0));
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("game", &a(), FileKind::EntrySwaps), "pulled");
    }

    #[test]
    fn synced_record_is_not_a_copy() {
        let (fs, l) = seeded();
        // A folder holding only a record is no account's copies.
        fs.put(&norm(&crate::synced::record_path(&l, &c())), b"");
        assert!(!crate::accounts::accounts_with_copies(&fs, &l).contains(&c()));
        // Deleting the copy folder takes the record with it.
        assert_eq!(pull(&fs, &l, now()).unwrap().failures, 0);
        assert!(record_of(&fs, &l, &a()).is_some());
        let rep = delete_account(&fs, &l, &a(), DeleteParts::COPY).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(record_of(&fs, &l, &a()), None);
    }
}
