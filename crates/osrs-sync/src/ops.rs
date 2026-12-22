use crate::accounts::{discover, with_name_of};
use crate::backup::Origin;
use crate::versions::{same_version, version_of, Unusable, VersionRule, Versions};
use crate::fs::{FileInfo, Fs};
use crate::layout::{is_account_id, AccountId, FileKind, Layout, Place};
use crate::synced::{content_hash, Conflict, Found, Side, Unchecked};
use chrono::{DateTime, Utc};
use std::io;
use std::path::{Path, PathBuf};
use crate::report::{shown, why, End, Refused, Report, ReportLine, Subject};

/// Whose working copies a push writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushSource {
    /// Each target account gets its own working copies ("each to itself").
    Each,
    /// Every target account gets this account's working copies.
    From(AccountId),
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

/// Why a folder was not opened (`SaveTarget::for_folder`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotOpened {
    /// Its backups need the sync folder, and none is chosen.
    NoSyncDir,
    /// It is a backups folder or inside one (a backup set holds files under the game's
    /// names): a save would write over a backup in place, so it is never opened.
    Backup,
}

impl std::fmt::Display for NotOpened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NotOpened::NoSyncDir => "Choose the Backups folder first: backups of this folder go there.",
            NotOpened::Backup => "This is a backup folder. Use Backups › Restore to bring a backup back.",
        })
    }
}

/// Whether `dir` is a backups folder (`osrs_backups`, any case) or inside one, wherever
/// it is: the sync folder's, or a copy of it elsewhere. Both as written and where it
/// really is (`canonicalize`: links, `.`/`..`, a relative path, short names; else the
/// absolute path, for one that isn't there), so `.` given from inside a set folder, or a
/// link into one, is one too. The resolved path is only looked at, never kept.
fn in_backups(dir: &Path) -> bool {
    let named = |p: &Path| p.components().any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case("osrs_backups"));
    named(dir) || std::fs::canonicalize(dir).or_else(|_| std::path::absolute(dir)).is_ok_and(|real| named(&real))
}

/// Whether `dir` is shaped like a game account folder: `users/<decimal id>` (any case).
fn account_shaped(dir: &Path) -> bool {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    crate::layout::is_account_id(&name(dir)) && dir.parent().is_some_and(|p| name(p).eq_ignore_ascii_case("users"))
}

impl SaveTarget {
    /// The account's working copies, `current/<key>/`.
    pub fn current(l: &Layout, a: &AccountId) -> SaveTarget {
        SaveTarget::Folder { dir: l.current_copies(a), backup_dir: l.backup_dir_for(a) }
    }

    /// Whether a save to it must find the game closed: the game's folder, and a PC client
    /// account folder (the client writes those on exit, over anything saved there): the
    /// known client's, and any folder shaped like one (`users/<id>`), as the client's
    /// folder may not be known yet, or be another install's.
    pub fn needs_game_closed(&self, l: &Layout) -> bool {
        match self {
            SaveTarget::Game(_) => true,
            SaveTarget::Folder { dir, .. } => l.is_pc_account_dir(dir) || account_shaped(dir),
        }
    }

    /// Whether this is `a`'s working copies.
    pub fn is_current_of(&self, l: &Layout, a: &AccountId) -> bool {
        matches!(self, SaveTarget::Folder { dir, .. } if *dir == l.current_copies(a))
    }

    /// How a folder opened on the desktop is saved, always with the game's file names,
    /// and the layout it belongs to:
    /// - a PC client account folder (`users/<id>` in the client's own folder, see
    ///   `Layout::is_pc_account_dir`) is that account: `SaveTarget::Game` (needs `sync_dir`);
    /// - `current/<key>/` backs up into `osrs_backups/<key>/` beside it;
    /// - any other folder into the sync folder `sync_dir`'s `osrs_backups/pc-<id>/`
    ///   when it is named like an account (`users/<id>`); a folder named like an account key
    ///   (`u0-<id>`) elsewhere goes into `osrs_backups/folder-<name>/`; else
    ///   `osrs_backups/<folder name>/` (`None` without a `sync_dir`).
    ///
    /// `pc_users` is the PC client's `users/` folder in use, if any (see `pc_client`).
    ///
    /// Refused ([`NotOpened::Backup`]) for a backups folder or any folder inside one: a
    /// backup set folder holds files under the game's names, and a save there would write
    /// over that backup in place.
    pub fn for_folder(dir: &Path, sync_dir: Option<&Path>, pc_users: Option<&Path>) -> Result<(SaveTarget, Layout), NotOpened> {
        SaveTarget::for_folder_with(dir, sync_dir, |s| Layout::desktop(s, pc_users.map(Path::to_path_buf)))
    }

    /// [`SaveTarget::for_folder`], with `layout` making the layout of a sync folder (the
    /// PC client's folder injected in tests).
    pub(crate) fn for_folder_with(dir: &Path, sync_dir: Option<&Path>, layout: impl Fn(PathBuf) -> Layout) -> Result<(SaveTarget, Layout), NotOpened> {
        if in_backups(dir) {
            return Err(NotOpened::Backup);
        }
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let account = AccountId::from_key(&name(dir));
        if let (Some(a), Some(cur)) = (&account, dir.parent().filter(|p| name(p) == "current")) {
            let l = layout(cur.parent().ok_or(NotOpened::NoSyncDir)?.to_path_buf());
            let target = SaveTarget::Folder { dir: dir.to_path_buf(), backup_dir: l.backup_dir_for(a) };
            return Ok((target, l));
        }
        let sync = sync_dir.ok_or(NotOpened::NoSyncDir)?;
        Ok(SaveTarget::folder_in(dir, layout(sync.to_path_buf())))
    }

    /// [`SaveTarget::for_folder`] of a folder outside `current/`, in layout `l`.
    pub(crate) fn folder_in(dir: &Path, l: Layout) -> (SaveTarget, Layout) {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // The PC client's own account folder is that account (SC-4): saved as from its
        // card, with the account's snapshot and its copy in `current/` brought in line.
        if is_account_id(&name) && l.is_pc_account_dir(dir) {
            return (SaveTarget::Game(AccountId::new(Place::Pc, &name)), l);
        }
        let backup_dir = match name {
            id if is_account_id(&id) => l.backup_dir_for(&AccountId::new(Place::Pc, &id)),
            // Named like an account but not one of ours: apart, so it is never taken for
            // that account's backups (`folder-…` is not an account key).
            n if AccountId::from_key(&n).is_some() => l.backups_root().join(format!("folder-{n}")),
            n if n.is_empty() => l.backups_root().join("folder"),
            n => l.backups_root().join(n),
        };
        (SaveTarget::Folder { dir: dir.to_path_buf(), backup_dir }, l)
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

/// Refused without root (the game check couldn't run), and while the game runs. A check
/// that can't tell (an unreadable process list, a sandbox that can't see the game) is
/// refused too, saying why (`CheckFailed`), never taken as "closed".
pub(crate) fn ensure_closed(fs: &dyn Fs) -> Result<(), Refused> {
    check_closed(fs)
}

/// [`ensure_closed`] for callers outside the crate: refused without root, while the game
/// runs, and when whether it runs can't be told.
pub fn check_closed(fs: &dyn Fs) -> Result<(), Refused> {
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    match fs.game_running() {
        Ok(false) => Ok(()),
        Ok(true) => Err(Refused::GameRunning),
        Err(e) => Err(Refused::CheckFailed(format!("Whether the game is running can't be told ({e}), so nothing was written to the game"))),
    }
}

/// What is backed up before a write (see `write_target`).
pub(crate) enum Before<'s, 'a> {
    /// Nothing: the app's own copy in `current/`, which is never backed up, or a file
    /// already backed up by the operation.
    Nothing,
    /// The edited copies of the account (see `CopyEdits`), as one set, before the first
    /// write to any of them.
    Edits(&'s mut CopyEdits<'a>),
    /// Every game file of the account, as one set, before the first write to any of them.
    Snapshot(&'s mut GameSnapshot),
}

/// The snapshot of one account's game files (see `backup::take_snapshot`), taken just
/// before an operation's first write to them, so nothing is backed up when nothing is
/// written. Once it failed, no game file of the account is written.
pub(crate) struct GameSnapshot {
    base: PathBuf,
    dir: PathBuf,
    key: String,
    /// What the set records as having made it.
    origin: Origin,
    /// Whether it was taken (`Some(true)`), or failed.
    taken: Option<bool>,
}

impl GameSnapshot {
    /// `a`'s, into `osrs_backups/<key>/`, made by `origin`; `None` without a game folder.
    pub(crate) fn of(l: &Layout, a: &AccountId, origin: Origin) -> Option<GameSnapshot> {
        Some(GameSnapshot { base: a.base(l)?, dir: l.backup_dir_for(a), key: a.key(), origin, taken: None })
    }

    /// Takes the snapshot if not taken yet (its lines go into `rep`; `base` is the sync
    /// folder); whether the game files may now be written.
    fn ready(&mut self, fs: &dyn Fs, now: DateTime<Utc>, base: &Path, rep: &mut Report) -> bool {
        let (game, dir, key, origin) = (&self.base, &self.dir, &self.key, &self.origin);
        *self.taken.get_or_insert_with(|| match crate::backup::take_snapshot(fs, game, dir, now, origin) {
            Ok(backs) => {
                backs.into_iter().for_each(|b| rep.backup(b, base));
                true
            }
            Err(e) => {
                rep.fail(format!("Could not back up the game files of {key}, so none was written: {}", why(&e)));
                false
            }
        })
    }
}

/// Backs up as `before` says (the account's edited copies, or its game snapshot), and
/// writes `data` over `dst` (owner, mode and context set by the write itself). Problems are recorded in `rep` rather than aborting. Returns
/// whether the write happened. `from` names the source and `to` names `dst`; `label` is
/// `dst` for people; `base` is the sync folder (see `Subject::text`).
#[allow(clippy::too_many_arguments)]
fn write_target(
    fs: &dyn Fs,
    from: End,
    to: End,
    dst: &Path,
    data: &[u8],
    label: &str,
    base: &Path,
    before: Before,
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
                        format!("{}: {name} not written: its folder {} is gone from the game; log in with it once first", account.key(), shown(dir))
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
    match before {
        Before::Nothing => {}
        Before::Edits(edits) => {
            if !edits.ready(fs, now, base, rep) {
                return false;
            }
        }
        Before::Snapshot(snap) => {
            if !snap.ready(fs, now, base, rep) {
                return false;
            }
        }
    }
    // The write gives a game file its owner, mode (600) and SELinux context before it is
    // renamed into place (see `rootfs::write_script_with`): no second command after it.
    if let Err(e) = fs.write(dst, data) {
        rep.fail(format!("Could not copy {name} -> {label}: {}", why(&e)));
        return false;
    }
    rep.lines.push(ReportLine::about(true, Subject::Copied { from, to }, base));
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
/// a version number (by the parser's rule: a CRLF `1\r` is, a BOM before it or a space
/// after it is not; another number is a version the parser may not know) or its bytes
/// don't end in a newline (cut short; a CRLF file ends in one too); the parser itself
/// stays lenient about the end. The missing final newline is a sign of a write in
/// progress only while the game may be writing: see [`looks_damaged_at_rest`].
pub fn looks_damaged(kind: FileKind, data: &[u8]) -> Option<String> {
    damage(kind, data, false)
}

/// [`looks_damaged`] without the "cut short" test of a swap file's final newline, for a
/// file nothing may be writing: a copy, a backup, or a game file read with the game
/// closed. A file saved by hand (Notepad) may well end without one.
pub fn looks_damaged_at_rest(kind: FileKind, data: &[u8]) -> Option<String> {
    damage(kind, data, true)
}

/// Why `data` looks damaged (see [`looks_damaged`]); `at_rest`: a missing final newline
/// is no damage.
fn damage(kind: FileKind, data: &[u8], at_rest: bool) -> Option<String> {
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
            // As `SwapFile::parse` reads it: up to the first `\n`, without trailing `\r`s.
            let mut first = data.split(|b| *b == b'\n').next().unwrap_or_default();
            while let Some(rest) = first.strip_suffix(b"\r") {
                first = rest;
            }
            if first.is_empty() || !first.iter().all(u8::is_ascii_digit) {
                Some("its first line is not a version number".into())
            } else if !at_rest && !data.ends_with(b"\n") {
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
fn put(fs: &dyn Fs, (from, to): (End, End), dst: &Path, data: &[u8], label: &str, base: &Path, before: Before, now: DateTime<Utc>, rep: &mut Report, created: bool) -> bool {
    let name = to.name();
    if !created && unchanged(fs, dst, data) {
        rep.ok(format!("Unchanged: {name} in {label}"));
        return true;
    }
    if !write_target(fs, from, to, dst, data, label, base, before, now, rep) {
        return false;
    }
    if created {
        let line = rep.lines.last_mut().expect("a written copy reports a line");
        if let Some(Subject::Copied { from, to }) = line.subject.take() {
            *line = ReportLine::about(true, Subject::Created { from, to }, base);
        }
    }
    true
}

/// One file synced by a pull, push or save to the game: its kind, the hash of the game
/// file now, and of the copy now (`None`: keep what the record says, a push from another
/// account's copy).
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
    // other files' lines would be lost. A damaged one (read, but not understood) is moved
    // aside once as `synced.txt.damaged` (a copy, written before the record is replaced;
    // an older one there is replaced) and a fresh record started, so the account isn't
    // left without one for good (SC-3); one line says so.
    let mut record = match crate::synced::read_strict(fs, l, a) {
        Ok(r) => r,
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            let path = crate::synced::record_path(l, a);
            let aside = crate::synced::damaged_path(l, a);
            if fs.read(&path).and_then(|b| fs.write(&aside, &b)).is_err() {
                return rep.fail_record(format!("Could not record the sync state of {}: {} can't be read and could not be moved aside; kept as is", a.key(), shown(&path)));
            }
            let name = aside.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            rep.fail_record(format!("{}: {} was damaged: moved aside as {name}; a new record is started", a.key(), shown(&path)));
            crate::synced::Record::new()
        }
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

/// What comes before overwriting a file of `a`'s copy in `current/<key>/`. The copy is the
/// app's own and not backed up, unless it holds what its sync record says it was not
/// (edits saved into `current/<key>/` with Open folder…, which exist nowhere else): such
/// files are backed up first into `osrs_backups/<key>/`, every one of the kinds the
/// operation may write in one set (see `backup::back_up`), made before the first of them
/// is overwritten. A copy without a record line is taken as the app's own. Every doubt
/// leans toward a backup: a record that can't be read or is damaged counts every copy
/// file as edited, and so does a copy file that can't be read (the set then fails, so no
/// edited copy is overwritten).
pub(crate) struct CopyEdits<'a> {
    /// `None` when the record couldn't be read or is damaged.
    record: Option<std::collections::HashMap<FileKind, crate::synced::Synced>>,
    dir: &'a Path,
    /// What the set records as having made it.
    origin: Origin,
    /// The copies of the kinds the operation may write.
    copies: Vec<(FileKind, PathBuf)>,
    /// Whether the set was taken (`Some(true)`), or failed.
    taken: Option<bool>,
}

impl<'a> CopyEdits<'a> {
    /// `dir` is `a`'s backup folder (`Layout::backup_dir_for`); `kinds` those the
    /// operation may write; `origin` the operation.
    pub(crate) fn of(fs: &dyn Fs, l: &Layout, a: &AccountId, dir: &'a Path, kinds: &[FileKind], origin: Origin) -> Self {
        let copies = kinds.iter().map(|k| (*k, l.current_path(a, *k))).collect();
        CopyEdits { record: crate::synced::read_strict(fs, l, a).ok(), dir, origin, copies, taken: None }
    }

    /// The bytes of `copy`, the copy of `kind`, if it is edited (see [`CopyEdits`]): `None`
    /// when it isn't, an error when it is but can't be read.
    fn edited(&self, fs: &dyn Fs, kind: FileKind, copy: &Path) -> io::Result<Option<Vec<u8>>> {
        // `None`: no record line with a copy hash, so the app's own copy.
        let synced = match &self.record {
            Some(r) => r.get(&kind).and_then(|r| r.copy).map(Some),
            None => Some(None),
        };
        let Some(h) = synced else { return Ok(None) };
        match fs.read(copy) {
            Ok(d) => Ok(h.is_none_or(|h| content_hash(&d) != h).then_some(d)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The `Before` for overwriting `copy`, the copy of `kind`: the set of edited copies
    /// when it is one of them (or can't be read), else nothing.
    pub(crate) fn before<'s>(&'s mut self, fs: &dyn Fs, kind: FileKind, copy: &Path) -> Option<Before<'s, 'a>> {
        match self.edited(fs, kind, copy) {
            Ok(None) => Some(Before::Nothing),
            _ => Some(Before::Edits(self)),
        }
    }

    /// Takes the set of edited copies if not taken yet (its lines go into `rep`; `base`
    /// is the sync folder); whether an edited copy may now be written.
    fn ready(&mut self, fs: &dyn Fs, now: DateTime<Utc>, base: &Path, rep: &mut Report) -> bool {
        if let Some(t) = self.taken {
            return t;
        }
        let mut files: Vec<(FileKind, Vec<u8>)> = Vec::new();
        let mut ok = true;
        for (kind, copy) in &self.copies {
            match self.edited(fs, *kind, copy) {
                Ok(Some(d)) => files.push((*kind, d)),
                Ok(None) => {}
                Err(e) => {
                    rep.fail(format!("Could not back up {}, so no edited copy was overwritten: {}", shown(copy), why(&e)));
                    ok = false;
                }
            }
        }
        if ok {
            let set: Vec<(FileKind, &[u8])> = files.iter().map(|(k, d)| (*k, d.as_slice())).collect();
            match crate::backup::back_up(fs, self.dir, &set, now, &self.origin) {
                Ok(backs) => backs.into_iter().for_each(|b| rep.backup(b, base)),
                Err(e) => {
                    rep.fail(format!("Could not back up the edited copies into {}, so none was overwritten: {}", shown(self.dir), why(&e)));
                    ok = false;
                }
            }
        }
        self.taken = Some(ok);
        ok
    }
}

/// How report texts name `a`'s working-copy folder: `current/<key>/`.
pub(crate) fn current_label(a: &AccountId) -> String {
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
    let subject = Subject::Skipped { account: a.clone(), name: kind.file_name().to_string() };
    // A skip names no path: no sync folder needed.
    rep.lines.push(ReportLine::about(true, subject, Path::new("")));
}


/// Makes the folder holding `a`'s working copies; false (and reported) if it can't be made.
pub(crate) fn ensure_current(fs: &dyn Fs, l: &Layout, a: &AccountId, rep: &mut Report) -> bool {
    let cur = l.current_copies(a);
    if let Err(e) = fs.create_dir_all(&cur) {
        rep.fail(format!("Could not create {}: {}", shown(&cur), why(&e)));
        return false;
    }
    true
}

pub(crate) fn unchanged(fs: &dyn Fs, dst: &Path, data: &[u8]) -> bool {
    matches!(fs.read(dst), Ok(d) if d == data)
}

/// The three files of every discovered account, except removed ones. An unreadable
/// the settings file (`removed`) is an error, not "none removed". The editor does this itself
/// (it lists removed accounts apart); tests use it.
#[cfg(test)]
pub fn status(fs: &dyn Fs, l: &Layout) -> io::Result<Vec<StatusRow>> {
    let removed = crate::removed::try_read(fs, l)?;
    let kept: Vec<AccountId> = discover(fs, l).accounts.into_iter().filter(|a| !removed.contains(a)).collect();
    Ok(status_for(fs, l, &kept))
}

/// The three files of each of `accts` (already discovered).
/// All of them checked in one batch ([`Fs::stat_many`]).
pub fn status_for(fs: &dyn Fs, l: &Layout, accts: &[AccountId]) -> Vec<StatusRow> {
    let files: Vec<(AccountId, FileKind, PathBuf)> = accts
        .iter()
        .filter_map(|a| Some((a, a.base(l)?)))
        .flat_map(|(a, base)| FileKind::ALL.map(|k| (a.clone(), k, base.join(k.file_name()))))
        .collect();
    let paths: Vec<PathBuf> = files.iter().map(|f| f.2.clone()).collect();
    files
        .into_iter()
        .zip(fs.stat_many(&paths))
        .map(|((account, kind, _), info)| StatusRow { account, kind, info: info.map_err(|e| why(&e)) })
        .collect()
}

/// Copies `a`'s game files to its working copy (`Layout::current_path`), over the old
/// copy, backing up a copy file edited since its sync first (see `CopyEdits`). A file the account doesn't have is skipped, and so is one that looks
/// damaged (see `looks_damaged`): the game may run and be writing it, and only then does the
/// line say to close it; with the game closed, only what [`looks_damaged_at_rest`] calls
/// damage is. `running` caches the game check, asked only once a game file looks damaged
/// (a failed check counts as running). The sync record is brought in line
/// with the files it now has as pulled (see `record_synced`).
fn pull_one(fs: &dyn Fs, l: &Layout, a: &AccountId, now: DateTime<Utc>, running: &mut Option<bool>, rep: &mut Report) {
    let Some(base) = a.base(l) else { return };
    if !ensure_current(fs, l, a, rep) {
        return;
    }
    let label = current_label(a);
    let mut done: Vec<SyncedNow> = Vec::new();
    let backup_dir = l.backup_dir_for(a);
    // A pull is the first step of a Copy from `a` (its copy refreshed before it is copied).
    let mut edits = CopyEdits::of(fs, l, a, &backup_dir, &FileKind::ALL, Origin::CopyFrom(a.clone()));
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
        // The game may run during a pull, and be writing this file right now. With the
        // game closed, a swap file's missing final newline is no damage (see
        // `looks_damaged_at_rest`).
        if let Some(how) = looks_damaged(kind, &data) {
            let name = kind.file_name();
            if *running.get_or_insert_with(|| fs.game_running().unwrap_or(true)) {
                rep.fail(format!("{}: {name} not copied: the game file looked mid-write ({how}). Try again after closing the game.", a.key()));
                continue;
            }
            if let Some(how) = looks_damaged_at_rest(kind, &data) {
                rep.fail(format!("{}: {name} not copied: the game file is damaged ({how}). Your copy is kept as it was.", a.key()));
                continue;
            }
        }
        let ends = (End::Game { account: a.clone(), name: kind.file_name().into() }, End::Copy { account: a.clone(), path: dst.clone() });
        let Some(before) = edits.before(fs, kind, &dst) else { continue };
        if put(fs, ends, &dst, &data, &label, &l.sync_dir, before, now, rep, false) {
            let h = content_hash(&data);
            done.push((kind, h, Some(h)));
        }
    }
    record_synced(fs, l, a, &done, rep);
}

/// Pulls one account's game files to its working copy (see `pull_one`).
/// Refused without root (`NoRoot`), and when the account is removed or not discovered
/// (`UnknownAccount`); an unreadable removed list, or accounts that couldn't be listed
/// where it would be, is a failed line. Backup retention runs afterwards.
pub fn pull_account(fs: &dyn Fs, l: &Layout, a: &AccountId, now: DateTime<Utc>) -> Result<Report, Refused> {
    let mut rep = Report::default();
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    match crate::removed::try_read(fs, l) {
        Ok(removed) if removed.contains(a) => return Err(Refused::UnknownAccount(a.key())),
        Ok(_) => {}
        Err(e) => {
            rep.fail(format!("Could not read {}, nothing was copied: {}", crate::settings::FILE, why(&e)));
            return Ok(rep);
        }
    }
    if let Err(why) = discovered_or_why(&discover(fs, l), a, "copied")? {
        rep.fail(why);
        return Ok(rep);
    }
    pull_one(fs, l, a, now, &mut None, &mut rep);
    crate::retention::after(fs, l, &mut rep);
    Ok(rep)
}

/// Whether `a` is among the accounts `d` found: `Ok(Ok(()))`; `Ok(Err(line))` when it
/// isn't but its place couldn't be fully listed (the line says so, and that nothing was
/// `done`); else `UnknownAccount`.
pub(crate) fn discovered_or_why(d: &crate::accounts::Discovered, a: &AccountId, done: &str) -> Result<Result<(), String>, Refused> {
    if d.accounts.contains(a) {
        return Ok(Ok(()));
    }
    match d.failed.iter().find(|(p, _)| *p == a.place) {
        Some((place, e)) => Ok(Err(format!("Could not read the accounts on {}, nothing was {done}: {e}", place.label()))),
        None => Err(Refused::UnknownAccount(a.key())),
    }
}

/// Writes the `kinds` of working copies into the game folders of `to`. Refused as a
/// whole, with nothing written, without root, while the game runs or if a target isn't a
/// discovered account
/// (of a place `allowed` accepts), so no account folder is ever made. A file the
/// target's folder doesn't have is created there from the copy (through the same
/// write, permissions and SELinux fix as any other), or skipped if there is no copy
/// either; a missing copy of a file the target has is a failure for that file. A copy
/// that can't be read or looks damaged (see `looks_damaged`) stops its target: nothing of that
/// account is written, and the line names the file and why. A file that would get its own bytes is left
/// alone ("Unchanged"). A removed target is skipped without a word (the editor doesn't
/// offer it). Each target's sync record is brought in line with the files it now has as
/// pushed (see `record_synced`). The game is checked again before each target after the
/// first: once it runs (or the check fails), no further target is written, and a failed
/// line says so.
#[allow(clippy::too_many_arguments)]
fn push_to(
    fs: &dyn Fs,
    l: &Layout,
    src: &PushSource,
    to: &[AccountId],
    kinds: &[FileKind],
    allowed: fn(Place) -> bool,
    now: DateTime<Utc>,
    ok: &Versions,
) -> Result<Report, Refused> {
    // Without root nothing below can be read (the game check would say "running").
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    ensure_closed(fs)?;
    let mut rep = Report::default();
    let removed = match crate::removed::try_read(fs, l) {
        Ok(r) => r,
        Err(e) => {
            rep.fail(format!("Could not read {}, nothing was copied: {}", crate::settings::FILE, why(&e)));
            return Ok(rep);
        }
    };
    let discovered = discover(fs, l);
    // A target on a place that couldn't be listed isn't "unknown": it couldn't be checked.
    for t in to.iter().filter(|t| !removed.contains(t)) {
        if let Some((place, e)) = discovered.failed.iter().find(|(p, _)| *p == t.place) {
            rep.fail(format!("Could not read the accounts on {}, nothing was copied: {e}", place.label()));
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
    let mut shared = None;
    for (i, &t) in targets.iter().enumerate() {
        // The user may start the game during a copy to several accounts: this target and
        // every one after it are not copied, each with its own line.
        if i > 0 {
            if let Err(r) = ensure_closed(fs) {
                let why = match r {
                    Refused::GameRunning => "the game is running".to_string(),
                    r => r.to_string(),
                };
                targets[i..].iter().for_each(|t| rep.fail(format!("{}: not copied: {why}", t.key())));
                break;
            }
        }
        let from = match src {
            PushSource::Each => t,
            PushSource::From(a) => a,
        };
        let base = t.base(l).expect("discovered accounts have a base");
        let label = format!("{} client", t.key());
        let own;
        let srcs: &Copies = match src {
            PushSource::From(_) => shared.get_or_insert_with(|| read_copies(fs, l, from, kinds)),
            PushSource::Each => {
                own = read_copies(fs, l, from, kinds);
                &own
            }
        };
        let srcs = match push_data(fs, &base, t, from, srcs, ok) {
            Ok((srcs, refused)) => {
                refused.into_iter().for_each(|line| rep.fail(line));
                srcs
            }
            Err(line) => {
                rep.fail(line);
                continue;
            }
        };
        let mut snap = GameSnapshot::of(l, t, Origin::CopyFrom(from.clone())).expect("discovered accounts have a base");
        let mut done: Vec<SyncedNow> = Vec::new();
        for (kind, src, data) in srcs {
            let dst = base.join(kind.file_name());
            // Only a target that is surely missing is created; one whose check failed is
            // written over, if at all, only after a backup, which then fails first.
            let missing = matches!(fs.info(&dst), Ok(None));
            let data = match data {
                Some(d) => d,
                None if missing => {
                    skipped(&mut rep, t, kind);
                    continue;
                }
                None => {
                    rep.fail(format!(
                        "{}: {} not copied: there is no copy {} to copy from, so the game's own is kept",
                        t.key(),
                        kind.file_name(),
                        shown(&src)
                    ));
                    continue;
                }
            };
            let ends = (End::Copy { account: from.clone(), path: src.clone() }, End::Game { account: t.clone(), name: kind.file_name().into() });
            if put(fs, ends, &dst, &data, &label, &l.sync_dir, Before::Snapshot(&mut snap), now, &mut rep, missing) {
                // Another account's copy leaves this account's own copy as it was.
                let h = content_hash(&data);
                done.push((kind, h, (from == t).then_some(h)));
            }
        }
        record_synced(fs, l, t, &done, &mut rep);
    }
    Ok(rep)
}

/// One account's copies, read: each kind, its path and its bytes.
type Copies = Vec<(FileKind, PathBuf, Bytes)>;

/// `from`'s copies of `kinds` (in `FileKind::ALL` order), read.
fn read_copies(fs: &dyn Fs, l: &Layout, from: &AccountId, kinds: &[FileKind]) -> Copies {
    FileKind::ALL
        .iter()
        .filter(|k| kinds.contains(k))
        .map(|k| {
            let p = l.current_path(from, *k);
            let d = read_if_there(fs, &p);
            (*k, p, d)
        })
        .collect()
}

/// Each file a push writes: its kind, its copy's path and the bytes (`None`: no copy).
type PushData = Vec<(FileKind, PathBuf, Option<Vec<u8>>)>;

/// What a file in a version bankstander doesn't know lacks to be used, as a line says it.
pub(crate) fn unusable_text(u: &Unusable) -> String {
    if u.clean {
        format!("is version {}, not accepted for editing yet", u.version)
    } else {
        format!("is version {} and doesn't read cleanly", u.version)
    }
}

/// What a push of `srcs`, `from`'s copies, writes to `t`'s game folder `base`: each kind,
/// its copy's path, and the bytes (`None`: no copy), another account's preferences2.dat
/// with `t`'s own name; and the failed line of each file it leaves out. `Err` is the
/// failed line of a target that gets nothing: a copy that can't be read, looks damaged,
/// or is in a version `ok` doesn't allow (see `Versions::check`), or an account name that
/// can't be kept. A game file is never written over when it is in a version `ok` doesn't
/// allow, or in another version than its copy (a push never changes an account's file
/// version): that file is left out. Worked out before anything is written; the conflict
/// check uses it too (see `copy_conflicts`).
fn push_data(fs: &dyn Fs, base: &Path, t: &AccountId, from: &AccountId, srcs: &Copies, ok: &Versions) -> Result<(PushData, Vec<String>), String> {
    let mut out = Vec::new();
    for (k, p, d) in srcs {
        let data = match d {
            Err(e) => return Err(format!("{}: nothing copied: the copy {} could not be read: {}", t.key(), shown(p), why(e))),
            Ok(Some(d)) => match looks_damaged_at_rest(*k, d) {
                Some(how) => return Err(format!("{}: nothing copied: the copy {} looks damaged ({how})", t.key(), shown(p))),
                None => match ok.check(*k, d) {
                    Err(u) => return Err(format!("{}: nothing copied: the copy {} {}", t.key(), shown(p), unusable_text(&u))),
                    Ok(()) => Some(d.clone()),
                },
            },
            Ok(None) => None,
        };
        out.push((*k, p.clone(), data));
    }
    // A game file the copy would write over: one in a version it may not be read in, or
    // in another version than the copy, is left out.
    let mut refused = Vec::new();
    let mut targets = Vec::new();
    for (k, _, data) in &out {
        let dst = base.join(k.file_name());
        let game = match fs.read(&dst) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) if *k == FileKind::Preferences2 && from != t && data.is_some() => {
                return Err(format!("{}: nothing copied: could not read {} for its account name: {}", t.key(), shown(&dst), why(&e)))
            }
            // Written over, if at all, only after a backup, which then fails first.
            Err(_) => None,
        };
        if let (Some(data), Some(on_disk)) = (data, &game) {
            // A damaged game file has no version: the copy mends it. A push runs with the
            // game closed (see `looks_damaged_at_rest`).
            if looks_damaged_at_rest(*k, on_disk).is_none() {
                let (copy_v, game_v) = (version_of(*k, data), version_of(*k, on_disk));
                let why = match ok.check(*k, on_disk) {
                    // Another account's preferences2.dat takes this one's name from it.
                    Err(u) if !u.clean && *k == FileKind::Preferences2 && from != t => {
                        return Err(format!("{}: nothing copied: could not keep the account name of {}: it {}", t.key(), shown(&dst), unusable_text(&u)))
                    }
                    Err(u) => Some(format!("the game's {}", unusable_text(&u))),
                    Ok(()) if !same_version(&copy_v, &game_v) => Some(format!("the game's is version {game_v}; the copy is version {copy_v}")),
                    Ok(()) => None,
                };
                if let Some(why) = why {
                    refused.push((*k, format!("{}: {} not copied: {why}", t.key(), k.file_name())));
                }
            }
        }
        targets.push(game);
    }
    let mut kept = Vec::new();
    let mut prefs_target = None;
    for ((k, p, data), game) in out.into_iter().zip(targets) {
        if refused.iter().any(|(r, _)| *r == k) {
            continue;
        }
        if k == FileKind::Preferences2 {
            prefs_target = Some(game);
        }
        kept.push((k, p, data));
    }
    let refused = refused.into_iter().map(|(_, line)| line).collect();
    // Another account's preferences2.dat keeps this account's own name, so a name that
    // can't be read stops the whole account.
    if from == t {
        return Ok((kept, refused));
    }
    if let Some((_, p, Some(data))) = kept.iter_mut().find(|(k, _, _)| *k == FileKind::Preferences2) {
        let dst = base.join(FileKind::Preferences2.file_name());
        let target = prefs_target.flatten();
        *data = with_name_of(data, target.as_deref(), ok)
            .map_err(|e| format!("{}: nothing copied: could not keep the account name of {} or {}: {e}", t.key(), shown(&dst), shown(p)))?;
    }
    Ok((kept, refused))
}

/// Pushes working copies to the phone accounts `to` (see `PushSource`).
pub fn push(fs: &dyn Fs, l: &Layout, src: &PushSource, to: &[AccountId], kinds: &[FileKind], now: DateTime<Utc>, ok: &Versions) -> Result<Report, Refused> {
    with_retention(fs, l, push_to(fs, l, src, to, kinds, |p| p.is_phone(), now, ok))
}

/// `result`, after backup retention pruned what its backups put beyond the setting
/// (see `retention::after`).
fn with_retention(fs: &dyn Fs, l: &Layout, result: Result<Report, Refused>) -> Result<Report, Refused> {
    let mut rep = result?;
    crate::retention::after(fs, l, &mut rep);
    Ok(rep)
}

/// Pushes working copies to the PC accounts `to`.
pub fn push_pc(fs: &dyn Fs, l: &Layout, src: &PushSource, to: &[AccountId], kinds: &[FileKind], now: DateTime<Utc>, ok: &Versions) -> Result<Report, Refused> {
    l.pc_users.as_deref().ok_or(Refused::NoPcClient)?;
    with_retention(fs, l, push_to(fs, l, src, to, kinds, |p| p == Place::Pc, now, ok))
}

/// The bytes of `p` for a conflict check (`None`: missing). A read that fails is never
/// "missing": it goes into `found` as a file that could not be checked, and `Err(())`
/// tells the caller to go on with the next file.
fn read_checked(fs: &dyn Fs, p: &Path, a: &AccountId, kind: FileKind, found: &mut Found) -> Result<Option<Vec<u8>>, ()> {
    read_if_there(fs, p).map_err(|e| found.unchecked.push(Unchecked { account: a.clone(), kind, why: why(&e) }))
}

/// The game files of `targets` a copy of `from`'s settings would replace although they
/// changed since the last sync: each whose game file differs from its recorded game hash
/// and from what the copy would write (see `synced`). A file without a record line, an
/// account with no usable record, a file the copy would not write, and every file of a
/// target the push refuses as a whole (see `push_data`) are never flagged. A game file
/// that can't be read is listed as not checked (`Found::unchecked`). Reads only; refused
/// without root.
///
/// A copy is `pull_account` of `from`, then a push of its copy: what the push writes is what that pull leaves in the
/// copy, so each file is compared with `from`'s game file, or, where the pull keeps the
/// copy as it is (the game file missing or damaged), with the copy. A game file of `from`
/// that can't be read stops the copy before the push, so nothing is flagged for it.
/// Only `kinds` are looked at: the files the push is given (see [`push`]).
///
/// A copy from a copy (`from_copy`: a source with no game folder on this device, a phone
/// account's copy on the desktop, a PC account's on the phone) pushes the copy as it is,
/// without a pull: each file is compared with the copy, the same flag the run is given.
pub fn copy_conflicts(fs: &dyn Fs, l: &Layout, from: &AccountId, targets: &[AccountId], kinds: &[FileKind], ok: &Versions, from_copy: bool) -> Result<Found, Refused> {
    if !fs.root_ok() {
        return Err(Refused::NoRoot);
    }
    let copies = read_copies(fs, l, from, kinds);
    // Copied from the copy (the run pushes it as it is): compared with it, whatever game
    // folder of the source is here.
    let srcs: Copies = match from.base(l).filter(|_| !from_copy) {
        None => copies,
        Some(base) => copies
            .into_iter()
            .map(|(k, p, d)| match read_if_there(fs, &base.join(k.file_name())) {
                Ok(Some(game)) if looks_damaged_at_rest(k, &game).is_none() => (k, p, Ok(Some(game))),
                Ok(_) => (k, p, d),
                Err(e) => (k, p, Err(e)),
            })
            .collect(),
    };
    let mut found = Found::default();
    for t in distinct(targets) {
        target_conflicts(fs, l, t, from, &srcs, ok, &mut found);
    }
    Ok(found)
}

/// `targets` without repeats, in order.
fn distinct(targets: &[AccountId]) -> Vec<&AccountId> {
    let mut seen: Vec<&AccountId> = Vec::new();
    for t in targets {
        if !seen.contains(&t) {
            seen.push(t);
        }
    }
    seen
}

/// Adds to `found` the game files of `t` a push of `srcs` (`from`'s) would replace
/// although they changed since the last sync (see `copy_conflicts`).
fn target_conflicts(fs: &dyn Fs, l: &Layout, t: &AccountId, from: &AccountId, srcs: &Copies, ok: &Versions, found: &mut Found) {
    let Some(base) = t.base(l) else { return };
    let record = crate::synced::read(fs, l, t);
    if record.is_empty() {
        return;
    }
    let Ok((data, _)) = push_data(fs, &base, t, from, srcs, ok) else { return };
    for (kind, _, data) in data {
        let Some(was) = record.get(&kind) else { continue };
        let Some(data) = data else { continue };
        let Ok(Some(game)) = read_checked(fs, &base.join(kind.file_name()), t, kind, found) else { continue };
        if content_hash(&game) == was.game {
            continue;
        }
        if data != game {
            found.conflicts.push(Conflict { account: t.clone(), kind, side: Side::Game });
        }
    }
}

/// Writes the edited `files` to `target`, backing up each file it overwrites; a file that
/// already holds its bytes is left alone ("Unchanged"). A game target also brings its
/// copy in `current/<key>/` in line, and each file whose game file and copy both end up
/// holding the saved bytes gets its sync record line (see `synced`); a save to a folder
/// leaves the record alone. Refused, with nothing written, without root
/// (`NoRoot`) and while the game runs (`GameRunning`) for a game target or a folder that
/// is a PC client account folder (see `Layout::is_pc_account_dir`). A file is never
/// written in a version `ok` doesn't allow, nor over a file now in another version (see
/// `VersionRule::Keep`): checked at the write, whatever happened since the editor's own
/// check, and the line says why. Backup retention prunes afterwards (see
/// `retention::after`).
pub fn save_profile(
    fs: &dyn Fs,
    l: &Layout,
    target: &SaveTarget,
    files: &[(FileKind, Vec<u8>)],
    now: DateTime<Utc>,
    ok: &Versions,
) -> Result<Report, Refused> {
    with_retention(fs, l, save_files(fs, l, target, files, now, ok))
}

/// [`save_profile`]'s writes.
fn save_files(
    fs: &dyn Fs,
    l: &Layout,
    target: &SaveTarget,
    files: &[(FileKind, Vec<u8>)],
    now: DateTime<Utc>,
    ok: &Versions,
) -> Result<Report, Refused> {
    let mut rep = Report::default();
    match target {
        SaveTarget::Folder { dir, backup_dir } => {
            // The PC client writes its account folders on exit, over anything saved there.
            if target.needs_game_closed(l) {
                ensure_closed(fs)?;
            }
            // Each file to write, and what it overwrites: those backed up as one set first.
            let mut writes: Vec<(&Vec<u8>, PathBuf, String)> = Vec::new();
            let mut over: Vec<(FileKind, Vec<u8>)> = Vec::new();
            for (kind, data) in files {
                let name = kind.file_name().to_string();
                let dst = dir.join(&name);
                let Some(disk) = checked_disk(fs, &dst, *kind, data, VersionRule::Keep(ok), &mut rep, "") else { continue };
                if disk.as_deref() == Some(data.as_slice()) {
                    rep.ok(format!("Unchanged: {name}"));
                    continue;
                }
                over.extend(disk.map(|d| (*kind, d)));
                writes.push((data, dst, name));
            }
            let set: Vec<(FileKind, &[u8])> = over.iter().map(|(k, d)| (*k, d.as_slice())).collect();
            match crate::backup::back_up(fs, backup_dir, &set, now, &Origin::Save) {
                Ok(backs) => backs.into_iter().for_each(|b| rep.backup(b, &l.sync_dir)),
                Err(e) => {
                    rep.fail(format!("Could not back up the files into {}, so none was written: {}", shown(backup_dir), why(&e)));
                    return Ok(rep);
                }
            }
            for (data, dst, name) in writes {
                write_target(fs, End::Edited(name), End::File(dst.clone()), &dst, data, "folder", &l.sync_dir, Before::Nothing, now, &mut rep);
            }
        }
        SaveTarget::Game(a) => {
            let files: Vec<GameFile> = files.iter().map(|(k, d)| (*k, End::Edited(k.file_name().into()), d.as_slice())).collect();
            write_to_game(fs, l, a, &files, now, VersionRule::Keep(ok), &Origin::Save, &mut rep)?;
        }
    }
    Ok(rep)
}

/// What is on disk at `dst` before `data`, a `kind` file, is written over it (`None`:
/// missing), when `rule` allows that write (see `versions::version_guard`). Otherwise, or
/// if `dst` can't be read, a failed line (its text after `prefix`) says why and it is
/// `None`: nothing is backed up or written.
fn checked_disk(fs: &dyn Fs, dst: &Path, kind: FileKind, data: &[u8], rule: VersionRule, rep: &mut Report, prefix: &str) -> Option<Option<Vec<u8>>> {
    // A read says a missing file is missing (never for a read that failed otherwise).
    let disk = match fs.read(dst) {
        Ok(d) => Some(d),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => {
            rep.fail(format!("{prefix}Could not read {}, not overwriting it: {}", shown(dst), why(&e)));
            return None;
        }
    };
    match crate::versions::version_guard(rule, kind, disk.as_deref(), data) {
        Ok(()) => Some(disk),
        Err(line) => {
            rep.fail(format!("{prefix}{line}"));
            None
        }
    }
}

/// One file written to a game folder: its kind, where its bytes come from (for the
/// report) and the bytes.
pub(crate) type GameFile<'a> = (FileKind, End, &'a [u8]);

/// Writes `files` to `a`'s game folder, backing up each game file it overwrites (one
/// set), and brings `a`'s copy in `current/<key>/` in line for those kinds only (a copy
/// file edited since its sync backed up first, see `CopyEdits`): the copy mirrors only the kinds last written through it, so
/// no other kind of it is read or written. A game file that already holds its bytes is
/// left alone ("Unchanged"), and only its copy brought in line (an account with copies).
/// Each file whose game file and copy both end up holding the bytes gets its sync record
/// line. A file `rule` doesn't let be written over is left alone, its copy too, and a
/// failed line says why (see `versions::version_guard`); the game file is read once for
/// that and for "unchanged", before its backup. Refused, with nothing written, without
/// root and while the game runs, and for a PC account without the PC client
/// (`NoPcClient`). Its backup sets record `origin` (the Save or Restore writing).
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_to_game(fs: &dyn Fs, l: &Layout, a: &AccountId, files: &[GameFile], now: DateTime<Utc>, rule: VersionRule, origin: &Origin, rep: &mut Report) -> Result<(), Refused> {
    let base = a.base(l).ok_or(Refused::NoPcClient)?;
    ensure_closed(fs)?;
    let label = format!("{} client", a.key());
    // Every game file of the account is backed up, as one set, before the first write;
    // the copy only for edits of its own.
    let mut snap = GameSnapshot::of(l, a, origin.clone()).ok_or(Refused::NoPcClient)?;
    let backup_dir = l.backup_dir_for(a);
    let kinds: Vec<FileKind> = files.iter().map(|f| f.0).collect();
    let mut edits = CopyEdits::of(fs, l, a, &backup_dir, &kinds, origin.clone());
    let mut cur_ready = None;
    let mirror_label = current_label(a);
    // The files whose game file and copy both hold what was written.
    let mut done: Vec<SyncedNow> = Vec::new();
    let both = |kind: &FileKind, data: &[u8]| {
        let h = content_hash(data);
        (*kind, h, Some(h))
    };
    for (kind, from, data) in files {
        let dst = base.join(kind.file_name());
        let mirror = l.current_path(a, *kind);
        let to_mirror = End::Copy { account: a.clone(), path: mirror.clone() };
        // The game file is read once: the version rule and "unchanged" both use it.
        let Some(disk) = checked_disk(fs, &dst, *kind, data, rule, rep, &format!("{}: ", a.key())) else { continue };
        if disk.as_deref() == Some(*data) {
            rep.ok(format!("Unchanged: {}", kind.file_name()));
            // An earlier write may have reached the game file but not the copy: an
            // account with copies gets this one brought in line.
            match fs.is_dir(&l.current_copies(a)) {
                Ok(true) => {
                    let brought = unchanged(fs, &mirror, data)
                        || edits.before(fs, *kind, &mirror).is_some_and(|before| write_target(fs, from.clone(), to_mirror, &mirror, data, &mirror_label, &l.sync_dir, before, now, rep));
                    if brought {
                        done.push(both(kind, data));
                    }
                }
                Ok(false) => {}
                Err(e) => rep.fail(format!("Could not check {}, so its copy was not brought in line: {}", shown(&l.current_copies(a)), why(&e))),
            }
            continue;
        }
        let to = End::Game { account: a.clone(), name: kind.file_name().into() };
        if !write_target(fs, from.clone(), to, &dst, data, &label, &l.sync_dir, Before::Snapshot(&mut snap), now, rep) {
            continue;
        }
        if !*cur_ready.get_or_insert_with(|| ensure_current(fs, l, a, rep)) {
            continue;
        }
        let Some(before) = edits.before(fs, *kind, &mirror) else { continue };
        if write_target(fs, from.clone(), to_mirror, &mirror, data, &mirror_label, &l.sync_dir, before, now, rep) {
            done.push(both(kind, data));
        }
    }
    record_synced(fs, l, a, &done, rep);
    Ok(())
}

/// "Back up now": backs up every game file of `a` as it is, as one set, unless the newest
/// set already holds the same kinds with the same bytes: then none is made, and the
/// report names that set's files (`Subject::BackupThere`; see `backup::take_snapshot`), so
/// tapping it while nothing changes never pushes older backups out. Refused without root,
/// while the game runs and for an account with no game folder here (`UnknownAccount`; a
/// failed line when its place couldn't be listed). An account without any of the files
/// is a failed line. Backup retention prunes afterwards.
pub fn back_up_now(fs: &dyn Fs, l: &Layout, a: &AccountId, now: DateTime<Utc>) -> Result<Report, Refused> {
    ensure_closed(fs)?;
    let mut rep = Report::default();
    if let Err(why) = discovered_or_why(&discover(fs, l), a, "backed up")? {
        rep.fail(why);
        return Ok(rep);
    }
    let base = a.base(l).ok_or(Refused::NoPcClient)?;
    match crate::backup::take_snapshot(fs, &base, &l.backup_dir_for(a), now, &Origin::BackUpNow) {
        Ok(backs) if backs.is_empty() => rep.fail(format!("{}: none of its game files is there to back up", a.key())),
        Ok(backs) => backs.into_iter().for_each(|b| rep.backup(b, &l.sync_dir)),
        Err(e) => rep.fail(format!("Could not back up the game files of {}: {}", a.key(), why(&e))),
    }
    crate::retention::after(fs, l, &mut rep);
    Ok(rep)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::accounts::tests::{a, b, bytes, c, cur_file, game_file, layout, norm, now, pc_a, seed_current, seeded, SYNC};
    use crate::delete::tests::*;
    use crate::delete::{delete_account, delete_plan, DeleteParts};
    use crate::fs::MemFs;
    use std::io;

    /// Every discovered account of one side (`pc`: the PC's, else the phone's), except
    /// removed ones, pulled with `pull_account`, in one report: the setup many tests
    /// start from (copies and sync records as a sync leaves them).
    pub(crate) fn pull_side(fs: &dyn Fs, l: &Layout, now: DateTime<Utc>, pc: bool) -> Result<Report, Refused> {
        let removed = crate::removed::try_read(fs, l).unwrap_or_default();
        let mut rep = Report::default();
        for acct in discover(fs, l).accounts.into_iter().filter(|x| (x.place == Place::Pc) == pc && !removed.contains(x)) {
            rep.append(pull_account(fs, l, &acct, now)?);
        }
        Ok(rep)
    }

    /// [`pull_side`] of the phone.
    pub(crate) fn pull_all(fs: &dyn Fs, l: &Layout, now: DateTime<Utc>) -> Result<Report, Refused> {
        pull_side(fs, l, now, false)
    }

    /// [`pull_side`] of the PC.
    pub(crate) fn pull_all_pc(fs: &dyn Fs, l: &Layout, now: DateTime<Utc>) -> Result<Report, Refused> {
        pull_side(fs, l, now, true)
    }

    #[test]
    fn folder_named_like_an_account_backs_up_apart() {
        let sync = Some(Path::new("/s"));
        let backup_of = |dir: &str| match SaveTarget::for_folder(Path::new(dir), sync, None).unwrap().0 {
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
            let (t, l) = SaveTarget::for_folder(Path::new(dir), Some(Path::new("/s")), None).unwrap();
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
        let (t, l) = SaveTarget::for_folder(&dir, None, None).unwrap();
        let SaveTarget::Folder { dir: d, backup_dir } = &t else { panic!() };
        assert_eq!(d, &dir);
        assert_eq!(backup_dir, &Path::new("/x/bankstander").join("osrs_backups").join(ALT));
        assert_eq!(l.sync_dir, Path::new("/x/bankstander"));
    }

    /// Final review I1: a backup set folder holds files under the game's own names, so
    /// opening it would let a Save write over that backup in place. Any folder at or under
    /// a backups folder (`osrs_backups`, however spelled, with or without a sync folder
    /// known) is refused; a folder merely named like it is not.
    #[test]
    fn a_folder_in_the_backups_is_refused() {
        let s = Path::new("/s");
        for dir in [
            "/s/osrs_backups/pc-1/2026-10-01_10-00-00Z",
            "/s/osrs_backups/pc-1",
            "/s/osrs_backups",
            "/s/OSRS_Backups/u0-1/2026-10-01_10-00-00Z_2",
            "/elsewhere/old/osrs_backups/u0-1/2026-10-01_10-00-00Z",
            "/s/osrs_backups/x/current/u0-123",
        ] {
            for sync in [Some(s), None] {
                assert_eq!(SaveTarget::for_folder(Path::new(dir), sync, None).err(), Some(NotOpened::Backup), "{dir} {sync:?}");
            }
        }
        assert!(SaveTarget::for_folder(Path::new("/s/osrs_backups_old/pc-1"), Some(s), None).is_ok(), "only that name");
        assert!(NotOpened::Backup.to_string().contains("Backups › Restore"));
    }

    #[test]
    fn other_folder_backs_up_to_sync_dir() {
        assert_eq!(SaveTarget::for_folder(Path::new("/game/users/1"), None, None).err(), Some(NotOpened::NoSyncDir), "needs the sync dir");
        assert_eq!(SaveTarget::for_folder(Path::new("/x/bankstander/current"), None, None).err(), Some(NotOpened::NoSyncDir), "needs the sync dir");
        let (t, _) = SaveTarget::for_folder(Path::new("/game/users/1"), Some(Path::new("/s")), None).unwrap();
        let SaveTarget::Folder { backup_dir, .. } = t else { panic!() };
        assert_eq!(backup_dir, Path::new("/s").join("osrs_backups").join("pc-1"));
    }

    /// SC-4: a folder opened on a PC client account folder is that account: its Save
    /// takes the account's snapshot (every game file, one set) and brings its copy in
    /// `current/pc-<id>/` and the sync record in line, as a save from its card does. A
    /// folder of that name elsewhere stays a folder.
    #[test]
    fn a_pc_client_account_folder_saves_as_that_account() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let dir = pc_a().base(&l).unwrap();
        let (t, tl) = SaveTarget::folder_in(&dir, l.clone());
        assert_eq!(t, SaveTarget::Game(pc_a()));
        assert_eq!(tl.sync_dir, l.sync_dir);
        let elsewhere = Path::new("/home/me/Desktop").join(&pc_a().id);
        assert!(matches!(SaveTarget::folder_in(&elsewhere, l.clone()).0, SaveTarget::Folder { .. }), "not the client's");
        let k = FileKind::EntrySwaps;
        let saved = b"1\nsaved\n".to_vec();
        let rep = save_profile(&fs, &tl, &t, &[(k, saved.clone())], now(), &Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let sets = crate::backup::list_backups(&fs, &l, &pc_a());
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].files.len(), FileKind::ALL.len(), "the whole snapshot: {:?}", sets[0].files);
        assert_eq!(fs.get(&cur_file(&l, &pc_a(), k)).unwrap(), saved, "its copy brought in line");
        assert_eq!(recorded(&fs, &l, &pc_a(), k), Some((hex(&saved), hex(&saved))));
    }

    /// Task 1 review M3: a folder opened on the desktop (`for_folder`, as Open folder…
    /// asks) that is the PC client's own account folder, under the game folder in use,
    /// is saved as that account; a folder of that name elsewhere, or in the client's folder
    /// but not named like an account, stays a folder; without a sync folder, neither.
    #[test]
    fn opening_a_pc_client_account_folder_saves_as_that_account() {
        let local = Path::new(r"C:\Users\me\AppData\Local");
        let users = local.join("Jagex").join("Old School Runescape").join("users");
        let layout = |s: PathBuf| Layout::desktop(s, Some(users.clone()));
        let sync = Path::new(r"D:\bankstander");
        let id = "123456789";
        let (t, l) = SaveTarget::for_folder_with(&users.join(id), Some(sync), layout).unwrap();
        assert_eq!(t, SaveTarget::Game(AccountId::new(Place::Pc, id)));
        assert_eq!((l.sync_dir.as_path(), l.pc_users.as_deref()), (sync, Some(users.as_path())));
        let (t, _) = SaveTarget::for_folder_with(&local.join("Desktop").join(id), Some(sync), layout).unwrap();
        assert!(matches!(t, SaveTarget::Folder { .. }), "not the client's: {t:?}");
        let (t, _) = SaveTarget::for_folder_with(&users.join("notes"), Some(sync), layout).unwrap();
        assert!(matches!(t, SaveTarget::Folder { .. }), "not an account: {t:?}");
        assert_eq!(SaveTarget::for_folder_with(&users.join(id), None, layout).err(), Some(NotOpened::NoSyncDir), "needs the sync dir");
        // `for_folder` uses the game folder it is given.
        let (t, _) = SaveTarget::for_folder(&users.join(id), Some(sync), Some(&users)).unwrap();
        assert_eq!(t, SaveTarget::Game(AccountId::new(Place::Pc, id)));
        let (t, _) = SaveTarget::for_folder(&users.join(id), Some(sync), None).unwrap();
        assert!(matches!(t, SaveTarget::Folder { .. }), "no game folder known: {t:?}");
    }

    /// The `src_tag` copy of `from`'s preferences2.dat as pushed over `to`'s `target_tag` one.
    pub(crate) fn moved(src_tag: &str, from: &AccountId, target_tag: &str, to: &AccountId) -> Vec<u8> {
        let target = bytes(target_tag, to, FileKind::Preferences2);
        with_name_of(&bytes(src_tag, from, FileKind::Preferences2), Some(&target), &crate::Versions::default()).unwrap()
    }

    pub(crate) fn name_of(b: &[u8]) -> Option<String> {
        osrs_formats::Prefs::read_str(b, crate::accounts::NAME_KEY)
    }

    #[test]
    fn push_to_other_account_keeps_target_name() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let got = fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap();
        assert_eq!(name_of(&got), Some(format!("game:{}", a().key())));
        // Everything but the name is the source's, and the old file is backed up first.
        let (mut x, mut y) = (osrs_formats::Prefs::parse(&got).unwrap(), osrs_formats::Prefs::parse(&bytes("cur", &b(), FileKind::Preferences2)).unwrap());
        x.remove(crate::accounts::NAME_KEY);
        y.remove(crate::accounts::NAME_KEY);
        assert_eq!(x, y);
        // The test preferences2.dat files differ only by the name, which is kept: that
        // file is unchanged and not written, but the snapshot holds all three.
        assert_eq!(count_under(&fs, &backups(&a())), 3);
        // The PC keeps its own name too.
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(name_of(&fs.get(&game_file(&l, &pc_a(), FileKind::Preferences2)).unwrap()), Some(format!("game:{}", pc_a().key())));
    }

    /// A game file whose `stat` fails (su refused for that one call) is not missing: Push
    /// neither creates it fresh nor writes over it without a backup. The account's
    /// snapshot can't be whole, so none of its files is written.
    #[test]
    fn push_never_treats_a_failed_stat_as_missing() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let dst = game_file(&l, &a(), FileKind::EntrySwaps);
        fs.fail_reads_under(&dst);
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert_eq!(fs.get(&dst).unwrap(), bytes("game", &a(), FileKind::EntrySwaps), "not overwritten");
        assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Created { .. }))), "{:#?}", rep.lines);
        assert!(fail_texts(&rep)[0].starts_with("Could not back up the game files of"), "{:#?}", rep.lines);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), bytes("game", &a(), k), "{k:?} not written either");
        }
        assert_eq!(count_under(&fs, &backups(&a())), 0, "no partial snapshot");
    }

    /// A source whose `stat` fails is a failed read, not a missing or skipped file.
    #[test]
    fn a_failed_stat_of_a_source_is_a_failed_read() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let src = game_file(&l, &a(), FileKind::EntrySwaps);
        fs.fail_reads_under(&src);
        let rep = pull_all(&fs, &l, now()).unwrap();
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
        let rep = push(&fs, &l, &PushSource::Each, std::slice::from_ref(&d), &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert!(fs.get(&game_file(&l, &d, FileKind::EntrySwaps)).is_none(), "nothing created");
        let bad: Vec<&str> = rep.lines.iter().filter(|x| !x.ok).map(|x| x.text.as_str()).collect();
        assert!(bad.iter().any(|t| t.contains("nothing copied") && t.contains("could not be read") && t.contains("entryswaps.dat")), "{:#?}", rep.lines);
        let skipped = |r: &ReportLine| matches!(&r.subject, Some(Subject::Skipped { name, .. }) if name == "entryswaps.dat");
        assert!(!rep.lines.iter().any(skipped), "{:#?}", rep.lines);
    }

    /// Every log line, from any test, once [`capture_logs`] has run.
    pub(crate) static LOGGED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    pub(crate) struct Capture;

    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, r: &log::Record) {
            LOGGED.lock().unwrap().push(r.args().to_string());
        }
        fn flush(&self) {}
    }

    pub(crate) fn capture_logs() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            log::set_logger(&Capture).unwrap();
            log::set_max_level(log::LevelFilter::Trace);
        });
    }

    pub(crate) fn fail_texts(rep: &Report) -> Vec<String> {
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
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        let bad = fail_texts(&rep);
        let has = |start: &str, why: &str| bad.iter().any(|t| t.starts_with(start) && t.contains(why));
        assert!(has("Could not copy entryswaps.dat", ": MemFs: writes blocked"), "{bad:#?}");
        assert!(has("Could not back up", ": MemFs: writes blocked"), "{bad:#?}");
        assert!(has(&format!("{}: nothing copied: the copy", b().key()), "could not be read: MemFs: stat blocked"), "{bad:#?}");
        let logged = LOGGED.lock().unwrap().clone();
        for t in &bad {
            assert!(logged.contains(&crate::report::log_safe(t)), "not logged: {t}");
        }
    }

    /// `a`'s `tag` preferences2.dat without its last 3 bytes: a file cut short.
    pub(crate) fn short_prefs(tag: &str, a: &AccountId) -> Vec<u8> {
        let p = bytes(tag, a, FileKind::Preferences2);
        p[..p.len() - 3].to_vec()
    }

    pub(crate) fn game_and_backups(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<(String, Option<Vec<u8>>)> {
        let game = norm(&a.base(l).unwrap());
        snapshot(fs).into_iter().filter(|(p, _)| p.starts_with(&format!("{game}/")) || (p.starts_with(&backups(a)) && !is_mark(p))).collect()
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
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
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
        let rep = push(&fs, &l, &PushSource::From(a()), &[b()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert_eq!(game_and_backups(&fs, &l, &b()), before_b);
        // A swap file with no swaps is valid.
        fs.put(&cur_file(&l, &a(), FileKind::EntrySwapsAlt), b"1\n");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwapsAlt)).unwrap(), b"1\n");
    }

    /// T5: a target folder that is gone is named with what to do, not as a bare path.
    #[test]
    fn a_game_folder_gone_says_to_log_in_once() {
        let (fs, l) = seeded();
        fs.remove_dir_all(&a().base(&l).unwrap()).unwrap();
        let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &[(FileKind::EntrySwaps, b"1\nx\n".to_vec())], now(), &crate::Versions::default()).unwrap();
        let dir = shown(&a().base(&l).unwrap());
        assert_eq!(fail_texts(&rep), [format!("{}: entryswaps.dat not written: its folder {dir} is gone from the game; log in with it once first", a().key())]);
        // A folder that isn't an account's says only what happened.
        let other = "/elsewhere/gone";
        let rep = save_profile(&fs, &l, &SaveTarget::Folder { dir: other.into(), backup_dir: "/elsewhere/bk".into() }, &[(FileKind::EntrySwaps, b"1\nx\n".to_vec())], now(), &crate::Versions::default()).unwrap();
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
        let rep = pull_all(&fs, &l, now()).unwrap();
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
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(
            fail_texts(&rep),
            [format!(
                "{}: entryswapsalt.dat not copied: there is no copy {} to copy from, so the game's own is kept",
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
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(fail_texts(&rep), [format!("{}: nothing copied: the copy {} could not be read: MemFs: stat blocked", a().key(), shown(&l.current_path(&a(), FileKind::EntrySwapsAlt)))]);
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
        let rep = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 2, "{:#?}", rep.lines);
        for t in fail_texts(&rep) {
            assert!(t.contains(&a().key()) && t.contains("looked mid-write") && t.contains("after closing the game"), "{t}");
        }
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("old", &a(), FileKind::Preferences2));
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("old", &a(), FileKind::EntrySwaps));
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwapsAlt)).unwrap(), bytes("game", &a(), FileKind::EntrySwapsAlt));
        assert_eq!(fs.get(&cur_file(&l, &b(), FileKind::Preferences2)).unwrap(), bytes("game", &b(), FileKind::Preferences2));
    }

    /// A swap file with CRLF line endings (hand-edited on Windows) reads fine in the
    /// editor, so it isn't damaged: a pull takes it. Cut short, or with a BOM (which the
    /// parser refuses too), it is.
    #[test]
    fn crlf_swap_file_is_not_damaged() {
        for kind in [FileKind::EntrySwaps, FileKind::EntrySwapsAlt] {
            assert_eq!(looks_damaged(kind, b"1\r\nA,x\r\nB,y\r\n"), None);
            assert_eq!(looks_damaged(kind, b"1\r\n"), None);
            assert!(looks_damaged(kind, b"1\r\nA,x").is_some(), "cut short");
            assert!(looks_damaged(kind, b"\xef\xbb\xbf1\nA,x\n").is_some(), "a BOM");
            assert!(looks_damaged(kind, b"1 \r\nA,x\r\n").is_some());
        }
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"1\r\nA,x\r\n");
        let rep = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), b"1\r\nA,x\r\n");
    }

    /// A swap file whose first line is another number is another version, not damage: a
    /// pull takes it as it is (the editor decides whether it can edit it). Cut short, or a
    /// first line that is no number, it is damaged.
    #[test]
    fn a_swap_file_of_another_version_is_not_damaged() {
        for kind in [FileKind::EntrySwaps, FileKind::EntrySwapsAlt] {
            assert_eq!(looks_damaged(kind, b"2\nA,x\n"), None);
            assert_eq!(looks_damaged(kind, b"10\r\nA,x\r\n"), None);
            assert!(looks_damaged(kind, b"2\nA,x").is_some(), "cut short");
            assert!(looks_damaged(kind, b"v2\nA,x\n").is_some());
            assert!(looks_damaged(kind, b"\nA,x\n").is_some());
        }
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"2\nA,x\n");
        let rep = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), b"2\nA,x\n");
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
        let rep = pull_all(&fs, &l, now()).unwrap();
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
    pub(crate) struct FlakyRead {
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
        fn create_dir(&self, p: &Path) -> io::Result<()> { self.fs.create_dir(p) }
        fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> { self.fs.rename_dir(from, to, origin) }
        fn remove_empty_dirs(&self, paths: &[PathBuf]) -> Vec<io::Result<()>> { self.fs.remove_empty_dirs(paths) }
    }

    /// C7: a cross-account push that can't read the target's preferences2.dat (for its
    /// name) fails that account; it never writes it with the name blanked.
    #[test]
    fn push_never_blanks_a_name_it_could_not_read() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let dst = game_file(&l, &a(), FileKind::Preferences2);
        let fs = FlakyRead { fs, path: dst.clone(), failed: Default::default() };
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(fail_texts(&rep)[0].contains("transient failure"), "{:#?}", rep.lines);
        assert_eq!(fs.fs.get(&dst).unwrap(), bytes("game", &a(), FileKind::Preferences2), "not written");
        assert_eq!(fs.fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("game", &a(), FileKind::EntrySwaps), "the whole account waits");
    }

    /// Q5: a swap copy that is empty or whose header is no version number is refused for
    /// its account: nothing is written and the line names the file. (One without a final
    /// newline is whole: see `a_copy_without_a_final_newline_is_pushed`.)
    #[test]
    fn push_refuses_a_cut_short_swap_copy() {
        for bad in [&b"v2\nBank,Withdraw-1\n"[..], b""] {
            let (fs, l) = seeded();
            seed_current(&fs, &l, "cur");
            fs.put(&cur_file(&l, &a(), FileKind::EntrySwaps), bad);
            let before = game_and_backups(&fs, &l, &a());
            let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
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
        let rep = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        let t = &fail_texts(&rep)[0];
        assert!(t.contains(&a().key()) && t.contains("looked mid-write") && t.contains("after closing the game"), "{t}");
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("old", &a(), FileKind::EntrySwaps));
    }

    /// Q4: a source preferences2.dat that can't be parsed stops the whole target before
    /// any write, swap files included (here: an unknown file version that doesn't read
    /// cleanly with the known layout).
    #[test]
    fn push_from_other_account_is_all_or_nothing_on_unknown_prefs() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        // An unknown version is not damage (it moves as is), but it has no name to keep.
        let mut p = bytes("cur", &b(), FileKind::Preferences2);
        p[0] = 6;
        p.extend_from_slice(&[0, 1]);
        fs.put(&cur_file(&l, &b(), FileKind::Preferences2), &p);
        let before = game_and_backups(&fs, &l, &a());
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(fail_texts(&rep)[0].contains("nothing copied") && fail_texts(&rep)[0].contains(&a().key()));
        assert_eq!(game_and_backups(&fs, &l, &a()), before, "neither swap file is written");
    }

    /// `x` with its version byte (or line) made `v`.
    fn in_version(k: FileKind, x: &[u8], v: &str) -> Vec<u8> {
        match k {
            FileKind::Preferences2 => [&[v.parse::<u8>().unwrap()][..], &x[1..]].concat(),
            _ => [v.as_bytes(), &x[x.iter().position(|&c| c == b'\n').unwrap()..]].concat(),
        }
    }

    fn accepting(pairs: &[(crate::Format, &str)]) -> crate::Versions {
        let mut v = crate::Versions::default();
        pairs.iter().for_each(|(f, x)| v.insert(*f, x));
        v
    }

    /// A copy from an account whose preferences2.dat is in a version bankstander doesn't
    /// know: refused, with nothing written, until that version is accepted; then it goes
    /// only where the game's file is that version too (it never changes a file's version),
    /// or where there is none.
    #[test]
    fn copy_from_an_unknown_version_needs_it_accepted_and_one_version() {
        let k = FileKind::Preferences2;
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let p6 = in_version(k, &bytes("cur", &b(), k), "6");
        fs.put(&cur_file(&l, &b(), k), &p6);
        // Not accepted: nothing of a's is written.
        let before = game_and_backups(&fs, &l, &a());
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(fail_texts(&rep), [format!("{}: nothing copied: the copy {} is version 6, not accepted for editing yet", a().key(), shown(&l.current_path(&b(), k)))]);
        assert_eq!(game_and_backups(&fs, &l, &a()), before);
        // Accepted, a's file version 5: preferences2.dat stays as it is; the rest goes.
        let six = accepting(&[(crate::Format::Prefs, "6")]);
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now(), &six).unwrap();
        assert_eq!(fail_texts(&rep), [format!("{}: preferences2.dat not copied: the game's is version 5; the copy is version 6", a().key())]);
        assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), bytes("game", &a(), k));
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("cur", &b(), FileKind::EntrySwaps));
        // a's file version 6 too: it goes, with a's name, as version 6.
        let a6 = in_version(k, &bytes("game", &a(), k), "6");
        fs.put(&game_file(&l, &a(), k), &a6);
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now() + chrono::Duration::minutes(1), &six).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let got = fs.get(&game_file(&l, &a(), k)).unwrap();
        assert_eq!(got, with_name_of(&p6, Some(&a6), &six).unwrap());
        assert_eq!(got[0], 6);
        // No file there: made from the copy, as version 6.
        fs.remove(&game_file(&l, &c(), k));
        let rep = push(&fs, &l, &PushSource::From(b()), &[c()], &FileKind::ALL, now() + chrono::Duration::minutes(2), &six).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &c(), k)).unwrap()[0], 6);
    }

    /// A copy into an account whose game file is in a version bankstander doesn't know
    /// leaves that file as it is: until the version is accepted, and after it when the
    /// copy is another version. The account's other files are copied.
    #[test]
    fn copy_into_an_unknown_version_leaves_that_file() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        for (k, v, f) in [(FileKind::Preferences2, "6", crate::Format::Prefs), (FileKind::EntrySwaps, "2", crate::Format::Swaps)] {
            let theirs = in_version(k, &bytes("game", &a(), k), v);
            fs.put(&game_file(&l, &a(), k), &theirs);
            let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
            let line = format!("{}: {} not copied: the game's is version {v}, not accepted for editing yet", a().key(), k.file_name());
            assert_eq!(fail_texts(&rep), [line], "{k:?}");
            assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), theirs, "{k:?}");
            let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now() + chrono::Duration::minutes(1), &accepting(&[(f, v)])).unwrap();
            let known = f.known();
            assert_eq!(fail_texts(&rep), [format!("{}: {} not copied: the game's is version {v}; the copy is version {known}", a().key(), k.file_name())]);
            assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), theirs, "{k:?}: never another version");
            fs.put(&game_file(&l, &a(), k), &bytes("game", &a(), k));
        }
        // Pushed to itself the same: an account's own older copy never goes back over
        // the game's newer version.
        let theirs = in_version(FileKind::EntrySwaps, &bytes("game", &a(), FileKind::EntrySwaps), "2");
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), &theirs);
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now() + chrono::Duration::minutes(2), &accepting(&[(crate::Format::Swaps, "2")])).unwrap();
        assert_eq!(fail_texts(&rep), [format!("{}: entryswaps.dat not copied: the game's is version 2; the copy is version 1", a().key())]);
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), theirs);
    }

    #[test]
    fn push_each_to_itself_unchanged() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for t in [a(), b(), c()] {
            assert_eq!(fs.get(&game_file(&l, &t, FileKind::Preferences2)).unwrap(), bytes("cur", &t, FileKind::Preferences2));
        }
        // From(itself) is the same.
        push(&fs, &l, &PushSource::From(a()), &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("cur", &a(), FileKind::Preferences2));
    }

    #[test]
    fn unparseable_source_prefs_fails_the_whole_account() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.put(&cur_file(&l, &b(), FileKind::Preferences2), b"\x09garbage");
        let before = snapshot(&fs);
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert!(rep.lines.iter().any(|x| !x.ok && x.text.contains("preferences2.dat")));
        assert_eq!(before, snapshot(&fs), "nothing written or backed up");
    }

    /// The files under `prefix`, but for sets' completion and origin marks.
    pub(crate) fn count_under(fs: &MemFs, prefix: &str) -> usize {
        fs.paths().iter().filter(|p| p.starts_with(prefix) && !is_mark(p)).count()
    }

    /// Whether `p` is a backup set's completion mark (`fs::SET_COMPLETE`) or origin marker
    /// (`fs::ORIGIN_PREFIX`).
    pub(crate) fn is_mark(p: &str) -> bool {
        p.ends_with(&format!("/{}", crate::fs::SET_COMPLETE)) || p.rsplit('/').next().is_some_and(|n| n.starts_with(crate::fs::ORIGIN_PREFIX))
    }

    pub(crate) fn snapshot(fs: &MemFs) -> Vec<(String, Option<Vec<u8>>)> {
        fs.paths().into_iter().map(|p| { let d = fs.get(&p); (p, d) }).collect()
    }

    pub(crate) fn backups(a: &AccountId) -> String {
        format!("{}/", norm(&layout().backup_dir_for(a)))
    }

    /// Rebuilds `fs` without the file `missing` (MemFs has no delete).
    pub(crate) fn without(fs: &MemFs, missing: &str) -> MemFs {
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
        let rep = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for acct in [a(), b(), c()] {
            for k in FileKind::ALL {
                assert_eq!(fs.get(&cur_file(&l, &acct, k)).unwrap(), bytes("game", &acct, k));
            }
            assert_eq!(count_under(&fs, &backups(&acct)), 0, "the old copies are not backed up");
        }
        // The PC is pulled on its own.
        assert_eq!(fs.get(&cur_file(&l, &pc_a(), FileKind::EntrySwaps)).unwrap(), bytes("old", &pc_a(), FileKind::EntrySwaps));
        let dst = l.current_path(&b(), FileKind::EntrySwaps);
        assert!(rep.lines.iter().any(|x| x.text == format!("{0}: entryswaps.dat -> current/{0}/", b().key())
            && x.subject
                == Some(Subject::Copied {
                    from: End::Game { account: b(), name: "entryswaps.dat".into() },
                    to: End::Copy { account: b(), path: dst.clone() },
                })));
        assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Backup(_) | Subject::BackupThere(_)))), "no backup lines");
    }

    #[test]
    fn pull_account_copies_only_that_account() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let rep = pull_account(&fs, &l, &a(), now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("game", &a(), k));
            assert_eq!(fs.get(&cur_file(&l, &b(), k)).unwrap(), bytes("old", &b(), k), "{k:?}: b untouched");
        }
        assert_eq!(count_under(&fs, &backups(&a())), 0, "the previous copy is not backed up");
        assert_eq!(count_under(&fs, &backups(&b())), 0);
        // Without a previous copy: files only, no backups.
        let (fs, l) = seeded();
        assert_eq!(pull_account(&fs, &l, &a(), now()).unwrap().failures, 0);
        assert!(fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).is_some());
        assert!(fs.get(&cur_file(&l, &b(), FileKind::EntrySwaps)).is_none());
        assert_eq!(count_under(&fs, &backups(&a())), 0);
    }

    #[test]
    fn pull_account_refuses_unknown_and_removed() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([b()])).unwrap();
        let before = snapshot(&fs);
        let nobody = AccountId::new(Place::U0, "999");
        assert_eq!(pull_account(&fs, &l, &b(), now()), Err(Refused::UnknownAccount(b().key())));
        assert_eq!(pull_account(&fs, &l, &nobody, now()), Err(Refused::UnknownAccount(nobody.key())));
        assert_eq!(before, snapshot(&fs));
    }

    /// Game files whose newest set already holds all of them get no new set, and the
    /// lines say those backups were already there rather than naming them as just made.
    #[test]
    fn push_names_a_backup_already_there() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        for k in FileKind::ALL {
            let stem = k.file_name().trim_end_matches(".dat");
            fs.put(&format!("{}2026-12-01_12-00-00Z/{stem}.dat", backups(&a())), &bytes("game", &a(), k));
        }
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let there = l.backup_dir_for(&a()).join("2026-12-01_12-00-00Z/entryswaps.dat");
        let line = rep.lines.iter().find(|x| x.subject == Some(Subject::BackupThere(there.clone()))).expect("named");
        assert!(line.text.starts_with("Backup already there: "), "{}", line.text);
        assert!(!fs.paths().iter().any(|p| p.contains("_20261203_100000Z") && p.contains(&a().key())), "no new backup");
        assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Backup(_)))), "{:#?}", rep.lines);
    }

    /// C9: a Pull or Push that would write a file's own bytes over it writes nothing and
    /// backs nothing up; it says "Unchanged".
    #[test]
    fn repeated_pull_and_push_add_no_backups() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let after_first = snapshot(&fs);
        let later = now() + chrono::Duration::minutes(5);
        let rep = pull_all(&fs, &l, later).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(snapshot(&fs), after_first, "nothing written, nothing backed up");
        let unchanged = format!("Unchanged: entryswaps.dat in current/{}/", a().key());
        assert!(rep.lines.iter().any(|x| x.ok && x.text == unchanged), "{:#?}", rep.lines);
        // The copies are the game's: pushing them back writes nothing either.
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], &FileKind::ALL, later, &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(snapshot(&fs), after_first);
        assert!(rep.lines.iter().any(|x| x.text == format!("Unchanged: entryswaps.dat in {} client", a().key())), "{:#?}", rep.lines);
    }

    /// Removed accounts (b on u0, the PC's a) are left out of pulls and the status,
    /// and Push skips them as targets, saying nothing about them; nothing of theirs is
    /// written. A removed account is still removed after the game writes its folder again.
    #[test]
    fn pull_and_push_skip_removed() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        crate::removed::write(&fs, &l, &std::collections::BTreeSet::from([b(), pc_a()])).unwrap();
        let mentions = |rep: &Report, x: &AccountId| rep.lines.iter().any(|r| r.text.contains(&x.key()) || r.text.contains(&x.id));
        let rep = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("game", &a(), k));
            assert_eq!(fs.get(&cur_file(&l, &b(), k)).unwrap(), bytes("old", &b(), k), "b is not pulled");
        }
        assert!(!mentions(&rep, &b()), "{:#?}", rep.lines);
        assert_eq!(count_under(&fs, &backups(&b())), 0);
        // A removed account is not pulled.
        assert_eq!(pull_account(&fs, &l, &pc_a(), now()), Err(Refused::UnknownAccount(pc_a().key())));
        assert_eq!(fs.get(&cur_file(&l, &pc_a(), FileKind::EntrySwaps)).unwrap(), bytes("old", &pc_a(), FileKind::EntrySwaps));
        // The status leaves it out.
        let accts: Vec<AccountId> = status(&fs, &l).unwrap().into_iter().map(|r| r.account).collect();
        assert!(accts.contains(&a()) && accts.contains(&c()));
        assert!(!accts.contains(&b()) && !accts.contains(&pc_a()));
        // Push: the removed target is skipped without a word; the others get their copies.
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(!mentions(&rep, &b()), "{:#?}", rep.lines);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&game_file(&l, &b(), k)).unwrap(), bytes("game", &b(), k), "b's game folder untouched");
        }
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), fs.get(&cur_file(&l, &a(), FileKind::EntrySwaps)).unwrap());
        let before = snapshot(&fs);
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert!(!mentions(&rep, &pc_a()), "{:#?}", rep.lines);
        assert_eq!(before, snapshot(&fs), "nothing written to the removed PC account");
        // The game writes b's folder again: still removed.
        fs.put(&game_file(&l, &b(), FileKind::EntrySwaps), b"new");
        assert!(!status(&fs, &l).unwrap().iter().any(|r| r.account == b()));
        assert!(crate::removed::read(&fs, &l).contains(&b()));
    }

    /// A `MemFs` whose `is_dir` of one path fails, as a timed-out `su` does.
    pub(crate) struct DirCheckFails<'a>(&'a MemFs, PathBuf);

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
        fn create_dir(&self, p: &Path) -> io::Result<()> { self.0.create_dir(p) }
        fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> { self.0.rename_dir(from, to, origin) }
        fn remove_empty_dirs(&self, paths: &[PathBuf]) -> Vec<io::Result<()>> { self.0.remove_empty_dirs(paths) }
    }

    pub(crate) fn failed_texts(rep: &Report) -> Vec<String> {
        rep.lines.iter().filter(|x| !x.ok).map(|x| x.text.clone()).collect()
    }

    pub(crate) fn removed_file(l: &Layout) -> String {
        norm(&l.sync_dir.join(crate::settings::FILE))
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
        assert!(matches!(delete_plan(&fs, &l, &a(), true), Err(Refused::CheckFailed(m)) if m.contains("settings.txt")));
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
        // The strict listing: a settings file that can't be read is an error.
        fs2.put(&removed_file(&l), b"");
        fs2.fail_reads_under(&removed_file(&l));
        assert!(status(&fs2, &l).is_err());
    }

    #[test]
    fn push_reports_a_profile_whose_listing_failed() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.fail_reads_under(&norm(l.users_root(Place::U10).unwrap()));
        let before = snapshot(&fs);
        // Not "no game folder for it": the profile couldn't be read.
        let rep = push(&fs, &l, &PushSource::Each, &[a(), c()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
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
        for acct in [a(), pc_a()] {
            let rep = pull_account(&fs, &l, &acct, now()).unwrap();
            let failed = failed_texts(&rep);
            assert_eq!(failed.len(), 1, "{:#?}", rep.lines);
            assert!(failed[0].starts_with("Could not read settings.txt, nothing was copied"), "{failed:?}");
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
            push(&fs, &l, &PushSource::Each, &[a(), c()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap(),
            push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap(),
        ] {
            let failed = failed_texts(&rep);
            assert_eq!(failed.len(), 1, "{:#?}", rep.lines);
            assert!(failed[0].starts_with("Could not read settings.txt, nothing was copied"), "{failed:?}");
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
        let rep = push(&flaky, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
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
        assert_eq!(pull_account(&fs, &l, &a(), now()), Err(Refused::NoRoot));
        assert_eq!(push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()), Err(Refused::NoRoot));
        assert_eq!(before, snapshot(&fs), "nothing written without root");
        assert_eq!(Refused::NoRoot.to_string(), "No root access");
        // Root came back ("Check again"): the pull works.
        fs.set_root(true);
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
    }

    #[test]
    fn pull_copies_unparseable_file() {
        let (fs, l) = seeded();
        fs.put(&game_file(&l, &a(), FileKind::Preferences2), b"\x09garbage");
        let rep = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:?}", rep.lines);
        assert_eq!(fs.get(&cur_file(&l, &a(), FileKind::Preferences2)).unwrap(), b"\x09garbage");
    }

    #[test]
    fn push_to_ticked_targets_only() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::From(b()), &[a(), c()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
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
        // A snapshot of the three files each (preferences2.dat, which keeps its name and
        // so is unchanged, included).
        assert_eq!(count_under(&fs, &backups(&a())), 3);
        assert_eq!(count_under(&fs, &backups(&c())), 3);
        assert_eq!(count_under(&fs, &backups(&b())), 0);
        assert!(rep.lines.iter().any(|x| x.text == format!("{}'s settings -> u10-12222222222222222222: entryswaps.dat", b().key())));
    }

    /// Counts reads and stats of paths under `prefix`.
    pub(crate) struct CountUnder {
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
        fn create_dir(&self, p: &Path) -> io::Result<()> { self.fs.create_dir(p) }
        fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> { self.fs.rename_dir(from, to, origin) }
        fn remove_empty_dirs(&self, paths: &[PathBuf]) -> Vec<io::Result<()>> { self.fs.remove_empty_dirs(paths) }
    }

    /// One source pushed to several targets: its copies are read once (an info and a read
    /// per file), not once per target.
    #[test]
    fn push_from_one_source_reads_its_copies_once() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let prefix = format!("{}/", norm(&l.current_copies(&b())));
        let fs = CountUnder { fs, prefix, n: Default::default() };
        let rep = push(&fs, &l, &PushSource::From(b()), &[a(), c()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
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
            let r = push(&fs, &l, &PushSource::Each, &[a(), bad.clone()], &FileKind::ALL, now(), &crate::Versions::default());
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
        let r = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], &FileKind::ALL, now(), &crate::Versions::default());
        assert_eq!(r, Err(Refused::GameRunning));
        assert_eq!(before, snapshot(&fs));
        let r = push_pc(&fs, &l, &PushSource::Each, &[pc_a()], &FileKind::ALL, now(), &crate::Versions::default());
        assert_eq!(r, Err(Refused::GameRunning));
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn each_to_itself() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c(), a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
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
        let rep = push(&fs2, &l, &PushSource::Each, &[a(), c()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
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
        let rep = push(&fs, &l, &PushSource::Each, &[a(), c()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 1, "one line for the account's snapshot: {:?}", rep.lines);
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
        let rep = pull_all_pc(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            assert_eq!(fs.get(&cur_file(&l, &pc_a(), k)).unwrap(), bytes("game", &pc_a(), k));
            // The phone copy of the same id is its own.
            assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("old", &a(), k));
        }
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            let want = if k == FileKind::Preferences2 { moved("old", &a(), "game", &pc_a()) } else { bytes("old", &a(), k) };
            assert_eq!(fs.get(&game_file(&l, &pc_a(), k)).unwrap(), want);
            assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), bytes("game", &a(), k));
        }
        assert_eq!(push_pc(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()), Err(Refused::UnknownAccount(a().key())));
    }

    #[test]
    fn pc_ops_refused_without_pc_users() {
        let fs = MemFs::new();
        let l = Layout::android_default();
        assert!(l.pc_users.is_none());
        assert_eq!(push_pc(&fs, &l, &PushSource::Each, &[pc_a()], &FileKind::ALL, now(), &crate::Versions::default()), Err(Refused::NoPcClient));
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
        let rep = save_profile(&fs, &l, &SaveTarget::Game(b()), &files, now(), &crate::Versions::default()).unwrap();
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
        // A snapshot of the three game files; the copy gets none.
        assert_eq!(count_under(&fs, &backups(&b())), 3);
    }

    /// C2: a game save whose write to the copy failed left the copy stale. The next save
    /// finds the game file unchanged but still brings the copy in line (without a backup of
    /// it), so a later push can't put the old file back. Without copies, none are made.
    #[test]
    fn save_game_updates_a_stale_copy_of_an_unchanged_game_file() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let k = FileKind::EntrySwaps;
        let new = bytes("new", &b(), k);
        // The earlier save wrote the game file only.
        fs.put(&game_file(&l, &b(), k), &new);
        let rep = save_profile(&fs, &l, &SaveTarget::Game(b()), &[(k, new.clone())], now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&cur_file(&l, &b(), k)).unwrap(), new, "the copy is brought in line");
        let mirror = Subject::Copied { from: End::Edited(k.file_name().into()), to: End::Copy { account: b(), path: l.current_path(&b(), k) } };
        assert!(rep.lines.iter().any(|x| x.subject == Some(mirror.clone())), "{:#?}", rep.lines);
        assert_eq!(count_under(&fs, &backups(&b())), 0, "the old copy is not backed up");
        // In line already: nothing written.
        let before = snapshot(&fs);
        save_profile(&fs, &l, &SaveTarget::Game(b()), &[(k, new.clone())], now(), &crate::Versions::default()).unwrap();
        assert_eq!(snapshot(&fs), before);
        // An account without copies gets none.
        fs.put(&game_file(&l, &c(), k), &new);
        let fs = without(&fs, &cur_file(&l, &c(), k));
        let fs = without(&fs, &cur_file(&l, &c(), FileKind::EntrySwapsAlt));
        let fs = without(&fs, &cur_file(&l, &c(), FileKind::Preferences2));
        let rep = save_profile(&fs, &l, &SaveTarget::Game(c()), &[(k, new)], now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(!fs.is_dir(&l.current_copies(&c())).unwrap());
    }

    /// I1: a job that read the game files before its game check (the editor's disk check,
    /// then the save, in one job's memory) never backs up or compares those bytes: the
    /// game may have written the file as it exited, between the read and the check. The
    /// backup holds the bytes the save overwrites, and a save of the stale bytes is no
    /// "Unchanged".
    #[test]
    fn a_save_backs_up_what_the_game_wrote_before_its_check() {
        let (mem, l) = seeded();
        let mem = std::sync::Arc::new(mem);
        let k = FileKind::EntrySwaps;
        let dst = game_file(&l, &c(), k);
        let fs = crate::cache::CachedFs::new(mem.clone());
        let stale = fs.read(Path::new(&dst)).unwrap();
        // The game writes its file as it exits, then the save's game check says closed.
        mem.put(&dst, b"written on exit");
        let rep = save_profile(&fs, &l, &SaveTarget::Game(c()), &[(k, b"1\nsaved\n".to_vec())], now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(mem.get(&dst).unwrap(), b"1\nsaved\n");
        let backed: Vec<Vec<u8>> = snapshot(&mem).into_iter().filter(|(p, _)| p.starts_with(&backups(&c())) && !is_mark(p)).filter_map(|(_, d)| d).collect();
        assert!(backed.iter().any(|d| d == b"written on exit"), "the overwritten bytes are backed up");
        assert!(!backed.contains(&stale), "never the bytes read before the check");
        // Saving the stale bytes writes them: the game file no longer holds them.
        let fs = crate::cache::CachedFs::new(mem.clone());
        fs.read(Path::new(&dst)).unwrap();
        mem.put(&dst, b"written on exit again");
        let rep = save_profile(&fs, &l, &SaveTarget::Game(c()), &[(k, b"1\nsaved\n".to_vec())], now(), &crate::Versions::default()).unwrap();
        assert!(!rep.lines.iter().any(|x| x.text.starts_with("Unchanged")), "{:#?}", rep.lines);
        assert_eq!(mem.get(&dst).unwrap(), b"1\nsaved\n");
    }

    #[test]
    fn save_game_never_creates_an_account_folder() {
        let (fs, l) = seeded();
        let ghost = AccountId::new(Place::U0, "42");
        let rep = save_profile(&fs, &l, &SaveTarget::Game(ghost.clone()), &[(FileKind::EntrySwaps, b"1\nx\n".to_vec())], now(), &crate::Versions::default()).unwrap();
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
            fn create_dir(&self, p: &Path) -> io::Result<()> { self.0.create_dir(p) }
            fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> { self.0.rename_dir(from, to, origin) }
            fn remove_empty_dirs(&self, paths: &[PathBuf]) -> Vec<io::Result<()>> { self.0.remove_empty_dirs(paths) }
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
        let files = vec![(FileKind::EntrySwaps, b"1\nzzz\n".to_vec())];
        assert_eq!(save_profile(&fs, &l, &SaveTarget::Game(c()), &files, now(), &crate::Versions::default()), Err(Refused::NoRoot));
        assert_eq!(delete_account(&fs, &l, &a(), DeleteParts::ALL), Err(Refused::NoRoot));
        assert_eq!(delete_account(&fs, &l, &a(), DeleteParts::COPY), Err(Refused::NoRoot));
        assert_eq!(before, snapshot(&fs));
        assert_eq!(Refused::NoRoot.to_string(), crate::NO_ROOT);
    }

    /// M3: saving into a PC client account folder (`<pc users>/<id>`, however spelled) is
    /// refused while the client runs, whoever calls it; any other folder is not.
    #[test]
    fn save_into_a_pc_account_folder_is_refused_while_the_game_runs() {
        let (fs, l) = seeded();
        fs.set_running(true);
        let before = snapshot(&fs);
        let files = vec![(FileKind::EntrySwaps, b"1\nzzz\n".to_vec())];
        let dir = pc_a().base(&l).unwrap();
        let spelled = PathBuf::from(format!("{}/", norm(&dir).to_uppercase()));
        for dir in [dir, spelled] {
            let target = SaveTarget::Folder { dir: dir.clone(), backup_dir: l.backup_dir_for(&pc_a()) };
            assert_eq!(save_profile(&fs, &l, &target, &files, now(), &crate::Versions::default()), Err(Refused::GameRunning), "{dir:?}");
        }
        assert_eq!(before, snapshot(&fs));
        fs.mkdir("/out");
        let other = SaveTarget::Folder { dir: PathBuf::from("/out"), backup_dir: PathBuf::from("/bk") };
        assert_eq!(save_profile(&fs, &l, &other, &files, now(), &crate::Versions::default()).unwrap().failures, 0);
        assert!(save_profile(&fs, &l, &SaveTarget::current(&l, &pc_a()), &files, now(), &crate::Versions::default()).is_ok(), "its copy is not the game's");
    }

    #[test]
    fn save_refused_when_game_running() {
        let (fs, l) = seeded();
        fs.set_running(true);
        let before = snapshot(&fs);
        let files = vec![(FileKind::EntrySwaps, b"1\nzzz\n".to_vec())];
        let r = save_profile(&fs, &l, &SaveTarget::Game(c()), &files, now(), &crate::Versions::default());
        assert_eq!(r.unwrap_err(), Refused::GameRunning);
        assert_eq!(before, snapshot(&fs));
    }

    #[test]
    fn save_to_folder_with_game_names_and_status_rows() {
        let (fs, l) = seeded();
        fs.mkdir("/out");
        let files = vec![(FileKind::EntrySwaps, b"1\nabc\n".to_vec())];
        fs.put("/out/entryswaps.dat", b"1\nold\n");
        let target = SaveTarget::Folder { dir: PathBuf::from("/out"), backup_dir: PathBuf::from("/bk") };
        let rep = save_profile(&fs, &l, &target, &files, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0);
        assert_eq!(fs.get("/out/entryswaps.dat").unwrap(), b"1\nabc\n");
        assert_eq!(fs.get("/bk/2026-12-03_10-00-00Z/entryswaps.dat").unwrap(), b"1\nold\n");
        // current/<key>/ with game names.
        let cur = SaveTarget::current(&l, &b());
        fs.mkdir(&norm(&l.current_copies(&b())));
        save_profile(&fs, &l, &cur, &files, now(), &crate::Versions::default()).unwrap();
        assert_eq!(fs.get(&cur_file(&l, &b(), FileKind::EntrySwaps)).unwrap(), b"1\nabc\n");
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
        let rep = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        // The original u0/u10 accounts as any other: current/<key>/ with game names.
        for (acct, key) in [(a(), "u0-5555555555555555555"), (c(), "u10-12222222222222222222"), (b(), &format!("u0-{}", b().id) as &str)] {
            let copy = format!("{SYNC}/current/{key}/entryswaps.dat");
            assert_eq!(fs.get(&copy).unwrap(), bytes("game", &acct, FileKind::EntrySwaps));
            assert!(rep.lines.iter().any(|x| x.text == format!("{key}: entryswaps.dat -> current/{key}/")), "{key}");
        }
        assert!(!fs.paths().iter().any(|p| p.strip_prefix(&format!("{SYNC}/current/")).is_some_and(|r| !r.contains('/'))), "no flat copies");
        // Push the original u0 copy to the other u0 account and back.
        let rep = push(&fs, &l, &PushSource::From(a()), &[b()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &b(), FileKind::EntrySwaps)).unwrap(), bytes("game", &a(), FileKind::EntrySwaps));
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("game", &a(), FileKind::Preferences2));
        // Backups: osrs_backups/<key> for each.
        // A snapshot of the three files each.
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
            snapshot(fs).into_iter().filter(|(p, _)| [a(), b(), c()].iter().any(|x| p.contains(&format!("/{}/", x.key())))).collect()
        };
        let before = phone(&fs);
        assert_eq!(before.len(), 9);
        let rep = pull_all_pc(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let rep = push_pc(&fs, &l, &PushSource::Each, &[pc_a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(phone(&fs), before);
        let pc_copy = format!("{SYNC}/current/pc-5555555555555555555/entryswaps.dat");
        assert_eq!(fs.get(&pc_copy).unwrap(), bytes("game", &pc_a(), FileKind::EntrySwaps));
        // Only an explicit From(u0) push reads the u0 copy into the PC.
        push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(fs.get(&game_file(&l, &pc_a(), FileKind::EntrySwaps)).unwrap(), bytes("cur", &a(), FileKind::EntrySwaps));
        assert_eq!(phone(&fs), before);
    }

    #[test]
    fn missing_account_file_is_a_neutral_skip() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let fs = without(&fs, &game_file(&l, &b(), FileKind::EntrySwapsAlt));
        let skip = format!("u0-{}: no entryswapsalt.dat (skipped)", b().id);
        let rep = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let skipped = Subject::Skipped { account: b(), name: "entryswapsalt.dat".into() };
        assert!(rep.lines.iter().any(|x| x.ok && x.text == skip && x.subject == Some(skipped.clone())), "{:#?}", rep.lines);
        assert_eq!(fs.get(&cur_file(&l, &b(), FileKind::EntrySwapsAlt)).unwrap(), bytes("cur", &b(), FileKind::EntrySwapsAlt));
        // Push with no copy of the file either: skipped, nothing made in the game folder.
        let fs = without(&fs, &cur_file(&l, &b(), FileKind::EntrySwapsAlt));
        let rep = push(&fs, &l, &PushSource::Each, &[b()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(rep.lines.iter().any(|x| x.ok && x.subject == Some(skipped.clone())), "{:#?}", rep.lines);
        assert!(fs.get(&game_file(&l, &b(), FileKind::EntrySwapsAlt)).is_none(), "nothing to create it from");
        // A missing source copy for a file the account has is still a failure.
        let fs = without(&fs, &cur_file(&l, &b(), FileKind::EntrySwaps));
        let rep = push(&fs, &l, &PushSource::Each, &[b()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &b(), FileKind::EntrySwaps)).unwrap(), bytes("game", &b(), FileKind::EntrySwaps));
    }

    /// Copying the main account's swaps to an alt that never saved any: the file is
    /// created in the alt's (discovered) game folder through the normal write path.
    #[test]
    fn push_creates_a_file_the_target_lacks() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let fs = without(&fs, &game_file(&l, &b(), FileKind::EntrySwaps));
        let rep = push(&fs, &l, &PushSource::From(a()), &[b()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &b(), FileKind::EntrySwaps)).unwrap(), bytes("cur", &a(), FileKind::EntrySwaps));
        let created = rep.lines.iter().find(|x| x.text == format!("{}'s settings -> {}: entryswaps.dat (new file)", a().key(), b().key())).expect("a created line");
        let from = End::Copy { account: a(), path: l.current_path(&a(), FileKind::EntrySwaps) };
        let to = End::Game { account: b(), name: "entryswaps.dat".into() };
        assert_eq!(created.subject, Some(Subject::Created { from, to }));
        // Nothing to back up for the new file; the snapshot holds the two it had.
        assert_eq!(count_under(&fs, &backups(&b())), 2);
        // The same on the PC, and the account folder itself is never made.
        let fs = without(&fs, &game_file(&l, &pc_a(), FileKind::Preferences2));
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        // A created preferences2.dat has no name to keep: it is empty.
        let made = fs.get(&game_file(&l, &pc_a(), FileKind::Preferences2)).unwrap();
        assert_eq!(made, with_name_of(&bytes("cur", &a(), FileKind::Preferences2), None, &crate::Versions::default()).unwrap());
        assert_eq!(osrs_formats::Prefs::read_str(&made, crate::accounts::NAME_KEY).as_deref(), Some(""));
        let ghost = AccountId::new(Place::U10, "999");
        assert_eq!(push(&fs, &l, &PushSource::From(a()), std::slice::from_ref(&ghost), &FileKind::ALL, now(), &crate::Versions::default()), Err(Refused::UnknownAccount(ghost.key())));
        assert!(!fs.is_dir(&ghost.base(&l).unwrap()).unwrap());
    }

    #[test]
    fn one_operation_shares_one_round() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        // A set of now() is there: the next operation's set in the same second is `_2`,
        // so each listed set is one operation's.
        let ts = "2026-12-03_10-00-00Z";
        fs.put(&format!("{}{ts}/entryswaps.dat", backups(&a())), b"earlier");
        // A pull backs up nothing: it writes only the copy.
        let rep = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(crate::backup::list_backups(&fs, &l, &a()).len(), 1);
        // A push into the game (of changed copies), then a restore to the game, in the
        // same second: rounds 2 and 3, each whole.
        seed_current(&fs, &l, "next");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let shape: Vec<(u32, usize)> = crate::backup::list_backups(&fs, &l, &a()).iter().map(|s| (s.round, s.files.len())).collect();
        assert_eq!(shape, [(2, 3), (1, 1)]);
        let set = crate::backup::list_backups(&fs, &l, &a()).into_iter().find(|s| s.round == 2).unwrap();
        crate::restore_to_game(&fs, &l, &a(), &set, now(), &crate::Versions::default()).unwrap();
        let shape: Vec<(u32, usize)> = crate::backup::list_backups(&fs, &l, &a()).iter().map(|s| (s.round, s.files.len())).collect();
        assert_eq!(shape, [(3, 3), (2, 3), (1, 1)]);
        // A game save: the game files' snapshot is one whole round, and b's copies, edited
        // since their pull ("next"), share the next one.
        let files: Vec<(FileKind, Vec<u8>)> = FileKind::ALL.iter().map(|k| (*k, bytes("new", &b(), *k))).collect();
        save_profile(&fs, &l, &SaveTarget::Game(b()), &files, now(), &crate::Versions::default()).unwrap();
        let sets = crate::backup::list_backups(&fs, &l, &b());
        let shape: Vec<(u32, usize)> = sets.iter().map(|s| (s.round, s.files.len())).collect();
        assert_eq!(shape, [(2, 3), (1, 3)]);
        assert_eq!(fs.get(&norm(&sets[1].files[0].1)).unwrap(), bytes("game", &b(), FileKind::EntrySwaps), "the game's");
        assert_eq!(fs.get(&norm(&sets[0].files[0].1)).unwrap(), bytes("next", &b(), FileKind::EntrySwaps), "the copy's");
    }

    /// `n` old backups of `a`'s entryswaps.dat, one a day from 1 November 2026 (10:00).
    pub(crate) fn old_backups(fs: &MemFs, acct: &AccountId, n: u32) -> Vec<String> {
        (1..=n)
            .map(|d| {
                let p = format!("{}2026-11-{d:02}_10-00-00Z/entryswaps.dat", backups(acct));
                fs.put(&p, format!("1\nold {d}\n").as_bytes());
                p
            })
            .collect()
    }

    /// `acct`'s entryswaps.dat backups, oldest first.
    pub(crate) fn swaps_backups(fs: &MemFs, acct: &AccountId) -> Vec<String> {
        fs.paths().into_iter().filter(|p| p.starts_with(&backups(acct)) && p.ends_with("/entryswaps.dat")).collect()
    }

    /// What each prune line says went: account, how many sets, and the range of times.
    pub(crate) type PrunedLine = (AccountId, usize, DateTime<Utc>, DateTime<Utc>);
    pub(crate) fn pruned(rep: &Report) -> Vec<PrunedLine> {
        rep.lines
            .iter()
            .filter_map(|x| match &x.subject {
                Some(Subject::Pruned { account, count, oldest, newest }) => Some((account.clone(), *count, *oldest, *newest)),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn keep_last(fs: &MemFs, l: &Layout, n: u32) {
        crate::retention::write(fs, l, crate::retention::Keep::Last(n)).unwrap();
    }

    /// After a push, a save and a restore, each account they backed up keeps
    /// only the newest N backups (snapshot sets); the run's own backups stay, and its report
    /// lists what was deleted. Other accounts are not touched.
    #[test]
    fn every_operation_that_backs_up_prunes_to_the_setting() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let old = old_backups(&fs, &a(), 6);
        let b_old = old_backups(&fs, &b(), 7);
        keep_last(&fs, &l, 5);
        // Push: every copy differs from its game file, so every account gets a backup;
        // a and b each have more entryswaps.dat backups than N.
        let rep = push(&fs, &l, &PushSource::Each, &[a(), b(), c()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let made = format!("{}2026-12-03_10-00-00Z/entryswaps.dat", backups(&a()));
        assert_eq!(swaps_backups(&fs, &a()), [&old[2..], std::slice::from_ref(&made)].concat(), "the 2 oldest went");
        assert_eq!(swaps_backups(&fs, &b()).len(), 5);
        let at = |p: &String| crate::backup::parse_backup_path(Path::new(p)).unwrap().1;
        let got = pruned(&rep);
        assert!(got.contains(&(a(), 2, at(&old[0]), at(&old[1]))), "{got:#?}");
        assert!(got.contains(&(b(), 3, at(&b_old[0]), at(&b_old[2]))), "{got:#?}");
        let said = rep.lines.iter().filter(|l| l.text.contains("deleted")).map(|l| l.text.clone()).collect::<Vec<_>>();
        assert!(!said.iter().any(|t| t.contains("Z/entryswaps")), "names go to the log, not the report: {said:#?}");
        // Push (changed copies): a gets a game backup in the same second, round 2.
        seed_current(&fs, &l, "next");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(swaps_backups(&fs, &a()).len(), 5);
        assert!(!fs.paths().contains(&old[2]), "the oldest went");
        assert_eq!(pruned(&rep), [(a(), 1, at(&old[2]), at(&old[2]))]);
        // A game save backs up the game file: one more, the oldest goes.
        let files = vec![(FileKind::EntrySwaps, b"1\nsaved\n".to_vec())];
        let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &files, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let left = swaps_backups(&fs, &a());
        assert_eq!(left.len(), 5);
        assert_eq!(pruned(&rep), [(a(), 1, at(&old[3]), at(&old[3]))]);
        // A restore backs up the game file first: one more, the oldest goes.
        let set = crate::backup::list_backups(&fs, &l, &a()).into_iter().find(|s| s.round == 1).unwrap();
        let rep = crate::restore_to_game(&fs, &l, &a(), &set, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(swaps_backups(&fs, &a()).len(), 5);
        assert_eq!(pruned(&rep), [(a(), 1, at(&old[4]), at(&old[4]))]);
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
            let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
            assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
            assert_eq!(swaps_backups(&fs, &a()).len(), 31);
            assert!(pruned(&rep).is_empty());
        }
    }

    /// A backup the running operation made is never deleted, even when its name is the
    /// oldest (a clock set back). Nor is any other of its account: pruning them would make
    /// the next run delete the fresh one, so that account is left alone and Results says so.
    #[test]
    fn a_backup_just_made_is_never_pruned() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let later: Vec<String> = (1..=6)
            .map(|d| {
                let p = format!("{}2027-01-{d:02}_10-00-00Z/entryswaps.dat", backups(&a()));
                fs.put(&p, b"later");
                p
            })
            .collect();
        keep_last(&fs, &l, 5);
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let made = format!("{}2026-12-03_10-00-00Z/entryswaps.dat", backups(&a()));
        assert_eq!(swaps_backups(&fs, &a()), [&[made][..], &later[..]].concat(), "none deleted");
        let skipped: Vec<&ReportLine> = rep.lines.iter().filter(|x| matches!(x.subject, Some(Subject::PruneSkipped { .. }))).collect();
        assert_eq!(skipped.len(), 1, "{:#?}", rep.lines);
        assert_eq!(skipped[0].subject, Some(Subject::PruneSkipped { account: a() }));
        assert!(skipped[0].ok);
        assert!(!rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Pruned { .. }))), "{:#?}", rep.lines);
        // With the clock right again, the next run's backup is the newest: the oldest go.
        seed_current(&fs, &l, "newer");
        let later_now = chrono::NaiveDate::from_ymd_opt(2027, 2, 1).unwrap().and_hms_opt(9, 0, 0).unwrap().and_utc();
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, later_now, &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(swaps_backups(&fs, &a()).len(), 5);
        assert!(!swaps_backups(&fs, &a()).contains(&later[0]));
    }

    /// A set is whole: a file whose newest backup already holds its bytes is in the
    /// run's snapshot all the same, and restoring that set puts back every file.
    #[test]
    fn a_set_holds_every_file_even_one_backed_up_before() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        // entryswaps.dat's newest backup is the game file as it is.
        fs.put(&format!("{}2026-12-01_12-00-00Z/entryswaps.dat", backups(&a())), &bytes("game", &a(), FileKind::EntrySwaps));
        assert_eq!(push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap().failures, 0);
        let sets = crate::backup::list_backups(&fs, &l, &a());
        let kinds: Vec<FileKind> = sets[0].files.iter().map(|f| f.0).collect();
        assert_eq!(kinds, FileKind::ALL, "the push's set");
        let rep = crate::restore_to_game(&fs, &l, &a(), &sets[0], now() + chrono::Duration::minutes(1), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwapsAlt)).unwrap(), bytes("game", &a(), FileKind::EntrySwapsAlt));
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("game", &a(), FileKind::Preferences2));
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("game", &a(), FileKind::EntrySwaps), "in the set too");
    }

    /// A restore keeps the set it restored from, however old, through the prune of the
    /// same run.
    #[test]
    fn restore_keeps_its_own_set() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "old");
        let old = old_backups(&fs, &a(), 6);
        keep_last(&fs, &l, 5);
        let oldest = crate::backup::list_backups(&fs, &l, &a()).pop().unwrap();
        assert_eq!(norm(&oldest.files[0].1), old[0]);
        let rep = crate::restore_to_game(&fs, &l, &a(), &oldest, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert!(fs.get(&old[0]).is_some(), "its own set stays");
        // The game's backup made it 7: the newest 5 stay, and that set, beyond them,
        // too; only the one between goes.
        assert_eq!(swaps_backups(&fs, &a()).len(), 6);
        assert!(!fs.paths().contains(&old[1]));
    }

    // The sync record (I1): `current/<key>/synced.txt`, and the warnings it gives.

    pub(crate) fn conflict(a: AccountId, kind: FileKind, side: Side) -> Conflict {
        Conflict { account: a, kind, side }
    }

    pub(crate) fn record_of(fs: &MemFs, l: &Layout, a: &AccountId) -> Option<String> {
        fs.get(&norm(&crate::synced::record_path(l, a))).map(|b| String::from_utf8(b).unwrap())
    }

    /// `a`'s record line for `kind`: (game hash, copy hash or `-`).
    pub(crate) fn recorded(fs: &MemFs, l: &Layout, a: &AccountId, kind: FileKind) -> Option<(String, String)> {
        let text = record_of(fs, l, a)?;
        let line = text.lines().find(|x| x.starts_with(&format!("{} ", kind.file_name())))?;
        let parts: Vec<&str> = line.split(' ').collect();
        Some((parts[1].to_string(), parts[2].to_string()))
    }

    pub(crate) fn hex(b: &[u8]) -> String {
        format!("{:016x}", content_hash(b))
    }

    #[test]
    fn pull_then_game_edit_flags_a_copy() {
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let prefs = game_file(&l, &a(), FileKind::Preferences2);
        // Played since: the game changed its preferences2.dat (only its name record, here).
        // b's differs from it only in the name, which a copy keeps: nothing is lost.
        fs.put(&prefs, &bytes("played", &a(), FileKind::Preferences2));
        assert!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts.is_empty());
        // A ground item hidden in the game is.
        let mut played = osrs_formats::Prefs::parse(&bytes("played", &a(), FileKind::Preferences2)).unwrap();
        played.hidden_ground_items_mut().push("Played item".into());
        fs.put(&prefs, &played.to_bytes().unwrap());
        assert_eq!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts, vec![conflict(a(), FileKind::Preferences2, Side::Game)]);
    }

    /// A copy of some kinds only (the Copy dialog's ticks) warns only about those: a file
    /// it won't write is never named.
    #[test]
    fn copy_conflicts_look_only_at_the_kinds_copied() {
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let mut played = osrs_formats::Prefs::parse(&bytes("played", &a(), FileKind::Preferences2)).unwrap();
        played.hidden_ground_items_mut().push("Played item".into());
        fs.put(&game_file(&l, &a(), FileKind::Preferences2), &played.to_bytes().unwrap());
        let swaps = [FileKind::EntrySwaps, FileKind::EntrySwapsAlt];
        assert!(copy_conflicts(&fs, &l, &b(), &[a()], &swaps, &crate::Versions::default(), false).unwrap().conflicts.is_empty(), "preferences2.dat isn't copied");
        assert_eq!(copy_conflicts(&fs, &l, &b(), &[a()], &[FileKind::Preferences2], &crate::Versions::default(), false).unwrap().conflicts, vec![conflict(a(), FileKind::Preferences2, Side::Game)]);
    }

    /// A copy's check compares with the source's game files, which the copy writes (its
    /// first step pulls them into the copy), not with the copy as it is: a source without
    /// a copy, or with a stale one, still gets its target's changes named.
    #[test]
    fn copy_conflicts_compare_with_the_sources_game_files() {
        let k = FileKind::EntrySwaps;
        let (fs, l) = seeded();
        // a synced once; b never was, so it has no copy.
        assert_eq!(pull_account(&fs, &l, &a(), now()).unwrap().failures, 0);
        assert!(fs.get(&cur_file(&l, &b(), k)).is_none());
        fs.put(&game_file(&l, &a(), k), b"1\nplayed\n");
        let want = vec![conflict(a(), k, Side::Game)];
        assert_eq!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts, want);
        // A stale copy of b's that holds what a's game has now: b's game file is what goes.
        fs.put(&cur_file(&l, &b(), k), b"1\nplayed\n");
        assert_eq!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts, want);
        // b's game file holding it too: nothing is lost.
        fs.put(&game_file(&l, &b(), k), b"1\nplayed\n");
        assert!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().is_empty());
        // A damaged game file of b's is not pulled: its copy is what goes.
        fs.put(&game_file(&l, &b(), k), b"cut sh\n");
        assert!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().is_empty(), "the copy holds a's bytes");
        fs.put(&cur_file(&l, &b(), k), &bytes("copy", &b(), k));
        assert_eq!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts, want);
        // Without root nothing is checked.
        fs.set_root(false);
        assert_eq!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false), Err(Refused::NoRoot));
    }

    /// Task 8 Minor 1: copied from the copy (`from_copy`, as the run decides), the check
    /// compares with the copy even when the source's game folder is there too: one
    /// source of truth with the push.
    #[test]
    fn copy_conflicts_take_the_runs_from_copy_flag() {
        let k = FileKind::EntrySwaps;
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        fs.put(&game_file(&l, &a(), k), b"1\nplayed\n");
        // b's game file holds a's new bytes, its copy doesn't: from the game, nothing is
        // lost; from the copy, a's change is.
        fs.put(&game_file(&l, &b(), k), b"1\nplayed\n");
        let ok = crate::Versions::default();
        assert!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &ok, false).unwrap().is_empty());
        assert_eq!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &ok, true).unwrap().conflicts, vec![conflict(a(), k, Side::Game)]);
    }

    /// A target the copy's push refuses as a whole (a name that can't be kept) gets
    /// nothing written, so the check names none of its files either; the other targets
    /// are still checked.
    #[test]
    fn copy_conflicts_skip_a_target_push_refuses() {
        let k = FileKind::EntrySwaps;
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        fs.put(&game_file(&l, &a(), k), b"1\nplayed\n");
        let want = vec![conflict(a(), k, Side::Game)];
        assert_eq!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts, want);
        // Another account's preferences2.dat can't keep this account's name: its own
        // preferences2.dat is not in the known format.
        fs.put(&game_file(&l, &a(), FileKind::Preferences2), b"junk");
        assert!(push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now() + chrono::Duration::minutes(1), &crate::Versions::default()).unwrap().op_failures() > 0);
        assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), b"1\nplayed\n", "refused: nothing written");
        assert!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().is_empty());
        fs.put(&game_file(&l, &c(), k), b"1\nplayed\n");
        assert_eq!(copy_conflicts(&fs, &l, &b(), &[a(), c()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts, vec![conflict(c(), k, Side::Game)]);
    }

    #[test]
    fn no_record_no_conflict() {
        let (fs, l) = seeded();
        // Game files that differ from the source's, but no sync was ever recorded.
        seed_current(&fs, &l, "cur");
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"1\nplayed\n");
        assert!(copy_conflicts(&fs, &l, &b(), &[a(), c()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts.is_empty());
        // The check writes nothing.
        assert_eq!(record_of(&fs, &l, &a()), None);
    }

    #[test]
    fn push_updates_record() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            let h = hex(&bytes("cur", &a(), k));
            assert_eq!(recorded(&fs, &l, &a(), k), Some((h.clone(), h)), "{k:?}");
        }
        // The copy is edited again and pushed: its line follows.
        fs.put(&cur_file(&l, &a(), FileKind::EntrySwaps), b"1\nedited again\n");
        assert_eq!(push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now() + chrono::Duration::minutes(1), &crate::Versions::default()).unwrap().failures, 0);
        // An unchanged file refreshes its line too.
        fs.put(&crate::synced::record_path(&l, &a()).to_string_lossy().replace('\\', "/"), b"");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now() + chrono::Duration::minutes(2), &crate::Versions::default()).unwrap();
        assert!(rep.lines.iter().all(|x| x.text.starts_with("Unchanged")), "{:#?}", rep.lines);
        let h = hex(b"1\nedited again\n");
        assert_eq!(recorded(&fs, &l, &a(), FileKind::EntrySwaps), Some((h.clone(), h)));
        // Only the accounts pushed to get a record.
        assert_eq!(record_of(&fs, &l, &b()), None);
    }

    #[test]
    fn cross_account_push_updates_only_target_game_hash() {
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let (before_a, before_b) = (record_of(&fs, &l, &a()).unwrap(), record_of(&fs, &l, &b()).unwrap());
        // b's copy is edited, then pushed to a.
        fs.put(&cur_file(&l, &b(), FileKind::EntrySwaps), b"1\nfrom b\n");
        let rep = push(&fs, &l, &PushSource::From(b()), &[a()], &FileKind::ALL, now() + chrono::Duration::minutes(1), &crate::Versions::default()).unwrap();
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
        let rep = push_pc(&fs, &l, &PushSource::From(b()), &[pc_a()], &FileKind::ALL, now() + chrono::Duration::minutes(2), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let swaps = fs.get(&game_file(&l, &pc_a(), FileKind::EntrySwaps)).unwrap();
        assert_eq!(recorded(&fs, &l, &pc_a(), FileKind::EntrySwaps), Some((hex(&swaps), "-".into())));
        // A target without a copy folder gets no record, and no folder.
        fs.remove(&norm(&crate::synced::record_path(&l, &c())));
        let mut no_copy = l.clone();
        no_copy.sync_dir = "/elsewhere/bankstander".into();
        let rep = push(&fs, &no_copy, &PushSource::From(b()), &[c()], &FileKind::ALL, now() + chrono::Duration::minutes(3), &crate::Versions::default()).unwrap();
        assert!(!rep.lines.iter().any(|x| x.text.contains("sync state")), "{:#?}", rep.lines);
        assert!(!fs.is_dir(&no_copy.current_copies(&c())).unwrap());
    }

    #[test]
    fn damaged_record_is_kept_and_reported() {
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let record = norm(&crate::synced::record_path(&l, &a()));
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"1\nplayed\n");
        assert!(!copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts.is_empty(), "a good record warns");
        for junk in [&b"entryswaps.dat 12 34\n"[..], b"garbage", &[0xff, 0x00]] {
            fs.put(&record, junk);
            assert!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts.is_empty(), "{junk:?}");
        }
        // Unreadable counts as none too.
        fs.fail_reads_under(&record);
        assert!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts.is_empty());
        // SC-3: the first run that records moves it aside, once, as synced.txt.damaged
        // (its lines may still be read by hand), starts a fresh record with its own lines
        // and says so in one line that doesn't fail the run; the next run has no word to say.
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let record = norm(&crate::synced::record_path(&l, &a()));
        let aside = format!("{record}.damaged");
        fs.put(&record, b"garbage");
        let pushed = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!((pushed.failures, pushed.record_failures), (1, 1), "{:#?}", pushed.lines);
        let said = fail_texts(&pushed);
        assert!(said.iter().any(|t| t.ends_with("synced.txt was damaged: moved aside as synced.txt.damaged; a new record is started")), "{said:#?}");
        assert_eq!(fs.get(&aside).unwrap(), b"garbage", "kept aside");
        assert!(crate::synced::read_strict(&fs, &l, &a()).is_ok_and(|r| !r.is_empty()), "a fresh record with this run's lines");
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("cur", &a(), FileKind::EntrySwaps), "the files went");
        let pulled = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(pulled.failures, 0, "said once: {:#?}", pulled.lines);
        // Damaged again later: the older copy aside is replaced by the newer.
        fs.put(&record, b"junk 2");
        let pulled = pull_all(&fs, &l, now()).unwrap();
        assert_eq!(pulled.record_failures, 1, "{:#?}", pulled.lines);
        assert_eq!(fs.get(&aside).unwrap(), b"junk 2");
        // One that can't be moved aside stays as it is, and says so.
        fs.put(&record, b"junk 3");
        fs.fail_writes_under(&aside);
        let pulled = pull_all(&fs, &l, now()).unwrap();
        assert!(fail_texts(&pulled).iter().any(|t| t.contains("synced.txt can't be read and could not be moved aside")), "{:#?}", pulled.lines);
        assert_eq!(fs.get(&record).unwrap(), b"junk 3");
    }

    /// A file that can't be read is listed as not checked, never taken for unchanged; the
    /// other files and accounts are still checked.
    #[test]
    fn a_failed_check_is_listed_not_taken_for_no_conflict() {
        let unchecked = |found: &Found| found.unchecked.iter().map(|u| (u.account.clone(), u.kind)).collect::<Vec<_>>();
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        fs.put(&game_file(&l, &b(), FileKind::EntrySwaps), b"1\nplayed\n");
        fs.fail_reads_under(&game_file(&l, &a(), FileKind::EntrySwapsAlt));
        let found = copy_conflicts(&fs, &l, &c(), &[a(), b()], &FileKind::ALL, &crate::Versions::default(), false).unwrap();
        assert_eq!(unchecked(&found), [(a(), FileKind::EntrySwapsAlt)]);
        assert!(found.unchecked[0].why.contains("blocked"), "{:?}", found.unchecked);
        assert_eq!(found.conflicts, [conflict(b(), FileKind::EntrySwaps, Side::Game)]);
    }

    /// The record follows what was written: a copy that couldn't be written keeps its old
    /// line, so the next pull still warns about it.
    #[test]
    fn a_failed_pull_write_keeps_the_old_record_line() {
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let before = recorded(&fs, &l, &a(), FileKind::EntrySwaps).unwrap();
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"1\nplayed\n");
        fs.put(&game_file(&l, &a(), FileKind::Preferences2), &bytes("played", &a(), FileKind::Preferences2));
        fs.fail_writes_under(&cur_file(&l, &a(), FileKind::EntrySwaps));
        let rep = pull_all(&fs, &l, now() + chrono::Duration::minutes(1)).unwrap();
        assert_eq!(rep.op_failures(), 1, "{:#?}", rep.lines);
        assert_eq!(recorded(&fs, &l, &a(), FileKind::EntrySwaps).unwrap(), before, "not written: its line stays");
        let h = hex(&bytes("played", &a(), FileKind::Preferences2));
        assert_eq!(recorded(&fs, &l, &a(), FileKind::Preferences2), Some((h.clone(), h)), "written: its line follows");
    }

    /// A Save to the game leaves the game file and its copy both holding the saved bytes:
    /// their line says so, so a game that writes the file again after the save is no reason
    /// for Pull to warn (the copy is as saved), but is for Push (the game changed since).
    #[test]
    fn save_to_the_game_records_the_sync() {
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let k = FileKind::EntrySwaps;
        let saved = b"1\nsaved\n".to_vec();
        let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &[(k, saved.clone())], now() + chrono::Duration::minutes(1), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(recorded(&fs, &l, &a(), k), Some((hex(&saved), hex(&saved))));
        let alt = hex(&bytes("game", &a(), FileKind::EntrySwapsAlt));
        assert_eq!(recorded(&fs, &l, &a(), FileKind::EntrySwapsAlt), Some((alt.clone(), alt)), "files not saved keep their line");
        // The game writes the file again after the save: a copy over it warns.
        fs.put(&game_file(&l, &a(), k), b"1\nplayed\n");
        assert_eq!(copy_conflicts(&fs, &l, &b(), &[a()], &FileKind::ALL, &crate::Versions::default(), false).unwrap().conflicts, vec![conflict(a(), k, Side::Game)]);
        // An unchanged game file whose copy is brought in line gets its line too.
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        fs.put(&game_file(&l, &a(), k), &saved);
        let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &[(k, saved.clone())], now() + chrono::Duration::minutes(1), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(recorded(&fs, &l, &a(), k), Some((hex(&saved), hex(&saved))));
    }

    /// A Save to the game backs up only the game's files (its snapshot): the copy in `current/` is brought
    /// in line without a backup of its own, and the sync record follows.
    #[test]
    fn a_save_backs_up_only_the_game_files() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let k = FileKind::EntrySwaps;
        let new = bytes("new", &b(), k);
        let rep = save_profile(&fs, &l, &SaveTarget::Game(b()), &[(k, new.clone())], now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let made: Vec<String> = fs.paths().into_iter().filter(|p| p.starts_with(&backups(&b())) && !is_mark(p)).collect();
        assert_eq!(made.len(), 3, "the game's three files, nothing of the copy: {made:?}");
        for p in &made {
            assert!(FileKind::ALL.iter().any(|k| fs.get(p).unwrap() == bytes("game", &b(), *k)), "{p}: a game file");
        }
        assert_eq!(fs.get(&game_file(&l, &b(), k)).unwrap(), new);
        assert_eq!(fs.get(&cur_file(&l, &b(), k)).unwrap(), new, "the copy in line");
        assert_eq!(recorded(&fs, &l, &b(), k), Some((hex(&new), hex(&new))));
        let lines = rep.lines.iter().filter(|x| matches!(x.subject, Some(Subject::Backup(_)))).count();
        assert_eq!(lines, 3, "one backup line per game file: {:#?}", rep.lines);
    }

    /// Each operation's backup set records what made it: Save (to the game and to a
    /// folder), Back up now, Copy from (each target's set, and the source's edited copies
    /// before its pull), Restore (the restored set's time).
    #[test]
    fn each_operation_records_its_origin() {
        use crate::backup::{list_backups, Origin};
        use crate::restore::tests::{put_set, set_at};
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let k = FileKind::EntrySwaps;
        let newest = |a: &AccountId| list_backups(&fs, &l, a).first().map(|s| s.origin.clone()).unwrap();
        let t = |m: i64| now() + chrono::Duration::minutes(m);
        save_profile(&fs, &l, &SaveTarget::Game(b()), &[(k, bytes("new", &b(), k))], t(1), &crate::Versions::default()).unwrap();
        assert_eq!(newest(&b()), Some(Origin::Save));
        let (dir, backup_dir) = (PathBuf::from("/folder"), PathBuf::from("/folder-backups"));
        fs.put(&norm(&dir.join(k.file_name())), b"1\nold\n");
        save_profile(&fs, &l, &SaveTarget::Folder { dir, backup_dir: backup_dir.clone() }, &[(k, b"1\nnew\n".to_vec())], t(2), &crate::Versions::default()).unwrap();
        let set = crate::backup::grouped(&backup_dir, fs.list_entries_deep(&backup_dir).unwrap());
        assert_eq!(set.iter().map(|s| s.origin.clone()).collect::<Vec<_>>(), [Some(Origin::Save)]);
        back_up_now(&fs, &l, &a(), t(3)).unwrap();
        assert_eq!(newest(&a()), Some(Origin::BackUpNow));
        // The source's copy edited since its sync: backed up before the pull (a Copy's
        // first step) refreshes it.
        assert_eq!(pull_account(&fs, &l, &a(), t(4)).unwrap().failures, 0);
        fs.put(&cur_file(&l, &a(), k), b"1\nedited\n");
        assert_eq!(pull_account(&fs, &l, &a(), t(5)).unwrap().failures, 0);
        assert_eq!(newest(&a()), Some(Origin::CopyFrom(a())));
        push(&fs, &l, &PushSource::From(a()), &[c()], &[k], t(6), &crate::Versions::default()).unwrap();
        assert_eq!(newest(&c()), Some(Origin::CopyFrom(a())));
        put_set(&fs, &b(), "2026-12-01_12-00-00Z", "bk");
        let from = set_at(&fs, &l, &b(), "2026-12-01_12-00-00Z");
        crate::restore::restore_to_game(&fs, &l, &b(), &from, t(7), &crate::Versions::default()).unwrap();
        assert_eq!(newest(&b()), Some(Origin::Restore(from.at)));
    }

    /// A Save whose game file or copy couldn't be written keeps that file's old line, and a
    /// Save to a folder of copies (the editor's own edits) leaves the record alone.
    #[test]
    fn a_save_that_did_not_reach_both_keeps_the_old_record_line() {
        let k = FileKind::EntrySwaps;
        let saved = b"1\nsaved\n".to_vec();
        for blocked in [true, false] {
            let (fs, l) = seeded();
            assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
            let before = record_of(&fs, &l, &a()).unwrap();
            let fail = if blocked { game_file(&l, &a(), k) } else { cur_file(&l, &a(), k) };
            fs.fail_writes_under(&fail);
            let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &[(k, saved.clone())], now() + chrono::Duration::minutes(1), &crate::Versions::default()).unwrap();
            assert_eq!(rep.op_failures(), 1, "{:#?}", rep.lines);
            assert_eq!(record_of(&fs, &l, &a()).unwrap(), before, "game written: {}", !blocked);
        }
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let before = record_of(&fs, &l, &a()).unwrap();
        let rep = save_profile(&fs, &l, &SaveTarget::current(&l, &a()), &[(k, saved.clone())], now() + chrono::Duration::minutes(1), &crate::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), saved);
        assert_eq!(record_of(&fs, &l, &a()).unwrap(), before, "a save to the copies is an edit the warnings protect");
    }

    /// A record that can't be read is not written over with one run's lines: it stays,
    /// and Results says the state was not recorded.
    #[test]
    fn an_unreadable_record_is_not_written_over() {
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let record = norm(&crate::synced::record_path(&l, &a()));
        let before = fs.get(&record).unwrap();
        fs.put(&game_file(&l, &a(), FileKind::EntrySwaps), b"1\nplayed\n");
        fs.fail_reads_under(&record);
        let rep = pull_all(&fs, &l, now() + chrono::Duration::minutes(1)).unwrap();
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
        let rep = pull_all(&fs, &l, now()).unwrap();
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
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        assert!(record_of(&fs, &l, &a()).is_some());
        let rep = delete_account(&fs, &l, &a(), DeleteParts::COPY).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(record_of(&fs, &l, &a()), None);
    }

    // ---- The version rule at the write (S2-1), the game check per target (W-9) ----

    const SWAPS_V1: &[u8] = b"1\nBank,Withdraw-1\n";
    const SWAPS_V2: &[u8] = b"2\nBank,Withdraw-1\n";

    /// Where `target` keeps its `k` file.
    fn target_file(l: &Layout, target: &SaveTarget, k: FileKind) -> String {
        match target {
            SaveTarget::Game(x) => game_file(l, x, k),
            SaveTarget::Folder { dir, .. } => norm(&dir.join(k.file_name())),
        }
    }

    /// A save never writes over a file that is now in another version than the edits,
    /// whatever happened since its disk check, nor backs it up: the line says why. In the
    /// game and in a folder of copies; accepting the other version changes nothing.
    #[test]
    fn save_never_writes_over_another_version() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let k = FileKind::EntrySwaps;
        for ok in [Versions::default(), accepting(&[(crate::Format::Swaps, "2")])] {
            for target in [SaveTarget::Game(a()), SaveTarget::current(&l, &a())] {
                let dst = target_file(&l, &target, k);
                fs.put(&dst, SWAPS_V2);
                let rep = save_profile(&fs, &l, &target, &[(k, SWAPS_V1.to_vec())], now(), &ok).unwrap();
                assert_eq!(rep.op_failures(), 1, "{:#?}", rep.lines);
                let line = "entryswaps.dat is version 2 on disk and the changes are version 1; it was not written over";
                assert!(fail_texts(&rep).iter().any(|t| t.contains(line)), "{:#?}", rep.lines);
                assert_eq!(fs.get(&dst).unwrap(), SWAPS_V2);
                assert_eq!(count_under(&fs, &backups(&a())), 0, "no backup");
            }
        }
        // The game's copy is not brought in line with a file that wasn't written.
        assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), SWAPS_V2);
    }

    /// A damaged file on disk has no version: a save mends it, after a backup. A file that
    /// only lacks its final newline is whole once the game is closed (see W-3).
    #[test]
    fn save_writes_over_a_damaged_file() {
        let k = FileKind::EntrySwaps;
        for disk in [&b"1\nWithdraw"[..], b"Withdraw\n", b""] {
            let (fs, l) = seeded();
            fs.put(&game_file(&l, &a(), k), disk);
            let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &[(k, SWAPS_V1.to_vec())], now(), &Versions::default()).unwrap();
            assert_eq!(rep.failures, 0, "{disk:?}: {:#?}", rep.lines);
            assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), SWAPS_V1);
            let backup = format!("{}2026-12-03_10-00-00Z/entryswaps.dat", backups(&a()));
            assert_eq!(fs.get(&backup).as_deref(), Some(disk), "backed up first");
        }
    }

    /// Edits in a version that isn't accepted are never written, the file on disk in the
    /// same version or not.
    #[test]
    fn save_refuses_an_unaccepted_version_it_would_write() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let k = FileKind::EntrySwaps;
        let edited = b"2\nBank,Withdraw-All\n".to_vec();
        for target in [SaveTarget::Game(a()), SaveTarget::current(&l, &a())] {
            let dst = target_file(&l, &target, k);
            fs.put(&dst, SWAPS_V2);
            let rep = save_profile(&fs, &l, &target, &[(k, edited.clone())], now(), &Versions::default()).unwrap();
            assert_eq!(rep.op_failures(), 1, "{:#?}", rep.lines);
            assert!(fail_texts(&rep).iter().any(|t| t.contains("entryswaps.dat is version 2, not accepted for editing yet; it was not written")), "{:#?}", rep.lines);
            assert_eq!(fs.get(&dst).unwrap(), SWAPS_V2);
            // Accepted, it is written.
            let rep = save_profile(&fs, &l, &target, &[(k, edited.clone())], now(), &accepting(&[(crate::Format::Swaps, "2")])).unwrap();
            assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
            assert_eq!(fs.get(&dst).unwrap(), edited);
        }
    }

    /// A copy to several accounts checks the game before each: once the user starts it,
    /// no further account is written, and each of them has a line that says why.
    #[test]
    fn push_checks_the_game_before_each_target() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let (before_c, before_b) = (game_and_backups(&fs, &l, &c()), game_and_backups(&fs, &l, &b()));
        // The game starts as soon as the first account's files are being written.
        fs.set_running_after_writes(1);
        let rep = push(&fs, &l, &PushSource::Each, &[a(), c(), b()], &FileKind::ALL, now(), &Versions::default()).unwrap();
        for k in FileKind::ALL {
            assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), bytes("cur", &a(), k), "the first account is written");
        }
        assert_eq!(game_and_backups(&fs, &l, &c()), before_c, "the second is not");
        assert_eq!(game_and_backups(&fs, &l, &b()), before_b, "nor the third");
        assert_eq!(
            fail_texts(&rep),
            [format!("{}: not copied: the game is running", c().key()), format!("{}: not copied: the game is running", b().key())]
        );
    }

    /// A push writes only the kinds asked for; the others are left as they are.
    #[test]
    fn push_writes_only_the_kinds_asked() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &[FileKind::EntrySwapsAlt], now(), &Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for k in FileKind::ALL {
            let tag = if k == FileKind::EntrySwapsAlt { "cur" } else { "game" };
            assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), bytes(tag, &a(), k), "{k:?}");
        }
    }

    /// A copy without a final newline (saved by Notepad, say) is whole: nothing writes
    /// copies while a push runs, so it is pushed (W-3).
    #[test]
    fn a_copy_without_a_final_newline_is_pushed() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.put(&cur_file(&l, &a(), FileKind::EntrySwaps), b"1\nBank,Withdraw-1");
        let rep = push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), b"1\nBank,Withdraw-1");
    }

    /// A game file without a final newline may be mid-write only while the game runs: then
    /// a pull leaves it ("cut short"); with the game closed it is pulled.
    #[test]
    fn a_game_file_without_a_final_newline_is_cut_short_while_the_game_runs() {
        let k = FileKind::EntrySwaps;
        for running in [true, false] {
            let (fs, l) = seeded();
            seed_current(&fs, &l, "old");
            fs.put(&game_file(&l, &a(), k), b"1\nBank,Withdraw-1");
            let mut rep = Report::default();
            pull_one(&fs, &l, &a(), now(), &mut Some(running), &mut rep);
            if running {
                assert_eq!(rep.failures, 1, "{:#?}", rep.lines);
                assert!(fail_texts(&rep)[0].contains("it is cut short"), "{:#?}", rep.lines);
                assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("old", &a(), k));
            } else {
                assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
                assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), b"1\nBank,Withdraw-1");
            }
        }
    }

    #[test]
    fn looks_damaged_at_rest_ignores_only_the_final_newline() {
        for kind in [FileKind::EntrySwaps, FileKind::EntrySwapsAlt] {
            assert!(looks_damaged(kind, b"1\nA,x").is_some());
            assert_eq!(looks_damaged_at_rest(kind, b"1\nA,x"), None);
            assert_eq!(looks_damaged_at_rest(kind, b"1"), None);
            assert!(looks_damaged_at_rest(kind, b"").is_some());
            assert!(looks_damaged_at_rest(kind, b"v1\nA,x\n").is_some());
        }
        assert!(looks_damaged_at_rest(FileKind::Preferences2, &short_prefs("x", &a())).is_some());
    }

    /// Save checks the game (and refuses while it runs) for the game and for a PC
    /// client's account folder only.
    #[test]
    fn needs_game_closed_for_the_game_and_pc_account_folders() {
        let l = layout();
        assert!(SaveTarget::Game(a()).needs_game_closed(&l));
        assert!(!SaveTarget::current(&l, &a()).needs_game_closed(&l));
        let pc = SaveTarget::Folder { dir: pc_a().base(&l).unwrap(), backup_dir: "/bk".into() };
        assert!(pc.needs_game_closed(&l));
        assert!(!SaveTarget::Folder { dir: "/elsewhere".into(), backup_dir: "/bk".into() }.needs_game_closed(&l));
        // Shaped like a client account folder (`users/<id>`): closed too, whether or not
        // the client's folder is known (a start folder opens before it is looked for).
        let none = Layout::desktop("/s".into(), None);
        for dir in ["/x/Old School Runescape/users/123", "/y/Users/42"] {
            assert!(SaveTarget::Folder { dir: dir.into(), backup_dir: "/bk".into() }.needs_game_closed(&none), "{dir}");
        }
        for dir in ["/x/users/notes", "/x/backup/123", "/s/current/pc-123"] {
            assert!(!SaveTarget::Folder { dir: dir.into(), backup_dir: "/bk".into() }.needs_game_closed(&none), "{dir}");
        }
    }

    /// A pull whose account listing failed says so: logging in is not the problem.
    #[test]
    fn pull_reports_a_failed_listing_not_log_in_first() {
        let (fs, l) = seeded();
        fs.fail_reads_under(&norm(&l.u0_users));
        let rep = pull_account(&fs, &l, &a(), now()).unwrap();
        let bad = fail_texts(&rep);
        assert_eq!(bad.len(), 1, "{bad:#?}");
        assert!(bad[0].starts_with("Could not read the accounts on") && bad[0].contains("nothing was copied") && !bad[0].contains("log in"), "{bad:#?}");
    }

    /// Without root every operation is refused the one way: `Err(NoRoot)`.
    #[test]
    fn no_root_is_refused_by_every_op() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        fs.set_root(false);
        let none = Versions::default();
        assert_eq!(pull_account(&fs, &l, &a(), now()), Err(Refused::NoRoot));
        assert_eq!(push(&fs, &l, &PushSource::Each, &[a()], &FileKind::ALL, now(), &none), Err(Refused::NoRoot));
        assert_eq!(push_pc(&fs, &l, &PushSource::Each, &[pc_a()], &FileKind::ALL, now(), &none), Err(Refused::NoRoot));
        assert_eq!(crate::retention::apply(&fs, &l, crate::retention::Keep::Forever, &[]), Err(Refused::NoRoot));
        assert_eq!(crate::removed::remove(&fs, &l, &a()), Err(Refused::NoRoot));
        assert!(matches!(crate::removed::bring_back(&fs, &l, &a(), None), Err(Refused::NoRoot)));
    }

    // ---- Snapshots: every game file of the account, one set, before each write ----

    /// The sets in `a`'s backups, newest first: each as its files' kinds and bytes.
    fn sets_of(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<Vec<(FileKind, Vec<u8>)>> {
        crate::backup::list_backups(fs, l, a)
            .into_iter()
            .map(|s| s.files.iter().map(|(k, p, _)| (*k, fs.get(&norm(p)).unwrap())).collect())
            .collect()
    }

    /// `a`'s game files as they are: each kind it has, with its bytes.
    fn game_now(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<(FileKind, Vec<u8>)> {
        FileKind::ALL.into_iter().filter_map(|k| fs.get(&game_file(l, a, k)).map(|d| (k, d))).collect()
    }

    /// A save of one file backs up all of the account's game files, as one set.
    #[test]
    fn a_save_snapshots_every_game_file() {
        let (fs, l) = seeded();
        let before = game_now(&fs, &l, &b());
        let k = FileKind::EntrySwaps;
        let rep = save_profile(&fs, &l, &SaveTarget::Game(b()), &[(k, bytes("new", &b(), k))], now(), &Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(sets_of(&fs, &l, &b()), vec![before], "one set of the three files as they were");
    }

    /// A push of one kind backs up every game file of each target it writes.
    #[test]
    fn a_push_snapshots_every_game_file_of_each_target() {
        let (fs, l) = seeded();
        seed_current(&fs, &l, "cur");
        let before = game_now(&fs, &l, &b());
        let rep = push(&fs, &l, &PushSource::From(a()), &[b()], &[FileKind::EntrySwapsAlt], now(), &Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(sets_of(&fs, &l, &b()), vec![before]);
        assert!(sets_of(&fs, &l, &a()).is_empty(), "the source is not written");
    }

    /// A restore of one file backs up every game file first.
    #[test]
    fn a_restore_snapshots_every_game_file() {
        let (fs, l) = seeded();
        let before = game_now(&fs, &l, &a());
        crate::restore::tests::put_set(&fs, &a(), "2026-12-01_12-00-00Z", "bk");
        let mut set = crate::restore::tests::set_at(&fs, &l, &a(), "2026-12-01_12-00-00Z");
        set.files.retain(|f| f.0 == FileKind::EntrySwaps);
        let rep = crate::restore::restore_to_game(&fs, &l, &a(), &set, now(), &Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::EntrySwaps)).unwrap(), bytes("bk", &a(), FileKind::EntrySwaps));
        assert_eq!(fs.get(&game_file(&l, &a(), FileKind::Preferences2)).unwrap(), bytes("game", &a(), FileKind::Preferences2), "only the ticked file");
        assert_eq!(sets_of(&fs, &l, &a())[0], before, "the newest set: the game's three files");
    }

    /// A file the account lacks is left out of its snapshot.
    #[test]
    fn a_snapshot_leaves_out_missing_files() {
        let (fs, l) = seeded();
        fs.remove(&game_file(&l, &b(), FileKind::EntrySwapsAlt));
        let before = game_now(&fs, &l, &b());
        assert_eq!(before.len(), 2);
        let k = FileKind::EntrySwaps;
        let rep = save_profile(&fs, &l, &SaveTarget::Game(b()), &[(k, bytes("new", &b(), k))], now(), &Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(sets_of(&fs, &l, &b()), vec![before]);
    }

    /// Dedupe is per snapshot: no new set when every file equals the newest set (the same
    /// files); one changed file, or a newest set of other files, makes a whole new set.
    #[test]
    fn a_snapshot_like_the_newest_set_makes_none() {
        let k = FileKind::EntrySwaps;
        let save = |fs: &MemFs, l: &Layout, tag: &str, secs: i64| {
            let rep = save_profile(fs, l, &SaveTarget::Game(b()), &[(k, bytes(tag, &b(), k))], now() + chrono::Duration::seconds(secs), &Versions::default()).unwrap();
            assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
            rep
        };
        let (fs, l) = seeded();
        save(&fs, &l, "one", 0);
        // The game file goes back as it was (the game wrote it): the same three files.
        fs.put(&game_file(&l, &b(), k), &bytes("game", &b(), k));
        let rep = save(&fs, &l, "two", 1);
        assert_eq!(sets_of(&fs, &l, &b()).len(), 1, "no new set");
        let there = rep.lines.iter().filter(|x| matches!(x.subject, Some(Subject::BackupThere(_)))).count();
        assert_eq!(there, 3, "the newest set named: {:#?}", rep.lines);
        // Now the game holds "two": one file differs, so all three are backed up anew.
        let now_game = game_now(&fs, &l, &b());
        save(&fs, &l, "three", 2);
        let sets = sets_of(&fs, &l, &b());
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0], now_game);
        // A newest set of fewer files is not the same snapshot.
        let (fs, l) = seeded();
        let dir = backups(&b());
        fs.put(&format!("{dir}2026-12-01_12-00-00Z/entryswaps.dat"), &bytes("game", &b(), k));
        save(&fs, &l, "one", 0);
        assert_eq!(sets_of(&fs, &l, &b()).len(), 2, "a full set beside the one-file set");
        assert_eq!(sets_of(&fs, &l, &b())[0].len(), 3);
    }

    /// Back up now makes a set of every game file, unless the newest set holds the same
    /// kinds with the same bytes: then none, and the report names that set's files
    /// (`BackupThere`). Refused while the game runs and without root.
    #[test]
    fn back_up_now_makes_a_snapshot_unless_the_newest_is_the_same() {
        let (fs, l) = seeded();
        fs.remove(&game_file(&l, &b(), FileKind::Preferences2));
        let before = game_now(&fs, &l, &b());
        let rep = back_up_now(&fs, &l, &b(), now()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let made = |rep: &Report| rep.lines.iter().filter(|x| matches!(x.subject, Some(Subject::Backup(_)))).count();
        let there = |rep: &Report| rep.lines.iter().filter(|x| matches!(x.subject, Some(Subject::BackupThere(_)))).count();
        assert_eq!((made(&rep), there(&rep)), (2, 0), "{:#?}", rep.lines);
        let rep = back_up_now(&fs, &l, &b(), now() + chrono::Duration::minutes(1)).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!((made(&rep), there(&rep)), (0, 2), "the same: none made: {:#?}", rep.lines);
        assert_eq!(sets_of(&fs, &l, &b()), vec![before.clone()], "one set");
        // A changed file: a new set.
        fs.put(&game_file(&l, &b(), FileKind::EntrySwaps), &bytes("played", &b(), FileKind::EntrySwaps));
        let rep = back_up_now(&fs, &l, &b(), now() + chrono::Duration::minutes(2)).unwrap();
        assert_eq!((made(&rep), there(&rep)), (2, 0), "{:#?}", rep.lines);
        let all = snapshot(&fs);
        fs.set_running(true);
        assert_eq!(back_up_now(&fs, &l, &b(), now()), Err(Refused::GameRunning));
        fs.set_running(false);
        fs.set_root(false);
        assert_eq!(back_up_now(&fs, &l, &b(), now()), Err(Refused::NoRoot));
        assert_eq!(snapshot(&fs), all, "nothing written");
    }

    /// M-2: a running check that can't tell (a Flatpak that can't see the game, `ps`
    /// failing) is refused with its reason, not as "The game is running", and nothing is
    /// written.
    #[test]
    fn a_running_check_that_cannot_tell_says_why() {
        let (fs, l) = seeded();
        let all = snapshot(&fs);
        fs.set_running_unknown(Some("the app runs in a Flatpak, which can't see the game"));
        let want = Refused::CheckFailed("Whether the game is running can't be told (the app runs in a Flatpak, which can't see the game), so nothing was written to the game".into());
        assert_eq!(check_closed(&fs), Err(want.clone()));
        assert_eq!(back_up_now(&fs, &l, &b(), now()), Err(want));
        assert_eq!(snapshot(&fs), all, "nothing written");
        fs.set_running_unknown(None);
        assert_eq!(check_closed(&fs), Ok(()));
    }

    /// I1: tapping Back up now again and again while nothing changes never pushes older,
    /// different backups out under "The last N": no set is made, so nothing is pruned.
    #[test]
    fn repeated_back_up_now_never_prunes_distinct_backups() {
        let (fs, l) = seeded();
        let old = old_backups(&fs, &b(), 5);
        keep_last(&fs, &l, 5);
        let first = back_up_now(&fs, &l, &b(), now()).unwrap();
        assert_eq!(pruned(&first).len(), 1, "the new set pushes the oldest out: {:#?}", first.lines);
        for i in 1..=5 {
            let rep = back_up_now(&fs, &l, &b(), now() + chrono::Duration::minutes(i)).unwrap();
            assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
            assert!(pruned(&rep).is_empty(), "{:#?}", rep.lines);
        }
        assert!(old[1..].iter().all(|p| fs.get(p).is_some()), "the 4 other old backups stay");
    }

    /// A pull (a Copy's refresh of its source) backs up a working copy before writing over
    /// it only when the copy holds what its sync record says it was not: edits saved into
    /// `current/<key>/`, which exist nowhere else. A copy as the last sync left it gets
    /// no backup.
    #[test]
    fn a_pull_backs_up_only_a_copy_edited_since_its_sync() {
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let k = FileKind::EntrySwaps;
        // The game changes; the copy is as synced: no backup.
        fs.put(&game_file(&l, &a(), k), &bytes("played", &a(), k));
        let rep = pull_account(&fs, &l, &a(), now() + chrono::Duration::seconds(1)).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(count_under(&fs, &backups(&a())), 0, "a copy as synced is not backed up");
        // The user saves into current/<key>/: the next pull backs that up first.
        fs.put(&cur_file(&l, &a(), k), &bytes("mine", &a(), k));
        fs.put(&game_file(&l, &a(), k), &bytes("played again", &a(), k));
        let rep = pull_account(&fs, &l, &a(), now() + chrono::Duration::seconds(2)).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        let made: Vec<String> = fs.paths().into_iter().filter(|p| p.starts_with(&backups(&a())) && !is_mark(p)).collect();
        assert_eq!(made.len(), 1, "only the edited copy: {made:?}");
        assert_eq!(fs.get(&made[0]).unwrap(), bytes("mine", &a(), k));
        assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("played again", &a(), k), "then refreshed");
        assert!(rep.lines.iter().any(|x| matches!(x.subject, Some(Subject::Backup(_)))), "{:#?}", rep.lines);
    }

    /// Save and Restore also bring the copy in `current/<key>/` in line: a copy file edited
    /// since its sync (saved there with Open folder…) is backed up first, as a pull does;
    /// so is one whose game file already held the bytes (the copy's catch-up). A copy as
    /// synced gets no backup.
    #[test]
    fn save_and_restore_back_up_a_copy_edited_since_its_sync() {
        let k = FileKind::EntrySwaps;
        let copy_backups = |fs: &MemFs, mine: &[u8]| fs.paths().into_iter().filter(|p| p.starts_with(&backups(&a())) && fs.get(p).as_deref() == Some(mine)).count();
        for how in ["save", "restore", "catch-up"] {
            let (fs, l) = seeded();
            assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
            crate::restore::tests::put_set(&fs, &a(), "2026-12-01_12-00-00Z", "bk");
            let mine = bytes("mine", &a(), k);
            fs.put(&cur_file(&l, &a(), k), &mine);
            let later = now() + chrono::Duration::seconds(5);
            let rep = match how {
                "save" => save_profile(&fs, &l, &SaveTarget::Game(a()), &[(k, bytes("new", &a(), k))], later, &Versions::default()).unwrap(),
                "restore" => {
                    let set = crate::restore::tests::set_at(&fs, &l, &a(), "2026-12-01_12-00-00Z");
                    crate::restore::restore_to_game(&fs, &l, &a(), &set, later, &Versions::default()).unwrap()
                }
                _ => save_profile(&fs, &l, &SaveTarget::Game(a()), &[(k, bytes("game", &a(), k))], later, &Versions::default()).unwrap(),
            };
            assert_eq!(rep.failures, 0, "{how}: {:#?}", rep.lines);
            assert_eq!(copy_backups(&fs, &mine), 1, "{how}: the edited copy is backed up");
            assert_ne!(fs.get(&cur_file(&l, &a(), k)).unwrap(), mine, "{how}: then brought in line");
        }
        // A copy as synced: nothing of it is backed up.
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &[(k, bytes("new", &a(), k))], now() + chrono::Duration::seconds(5), &Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        assert_eq!(count_under(&fs, &backups(&a())), 3, "the snapshot only");
    }

    /// A restore of some files of a set keeps the whole set through the prune of the same
    /// run: the files it left unticked are not deleted, even from the oldest set kept.
    #[test]
    fn a_partial_restore_keeps_its_whole_set() {
        let (fs, l) = seeded();
        crate::retention::write(&fs, &l, crate::retention::Keep::Last(5)).unwrap();
        let days = ["2026-11-26_12-00-00Z", "2026-11-27_12-00-00Z", "2026-11-28_12-00-00Z", "2026-11-29_12-00-00Z", "2026-11-30_12-00-00Z"];
        for d in days {
            for kind in FileKind::ALL {
                fs.put(&format!("{}{d}/{}", backups(&a()), kind.file_name()), &bytes(d, &a(), kind));
            }
        }
        let set = crate::restore::tests::set_at(&fs, &l, &a(), days[0]);
        let rep = crate::restore::restore_kinds_to_game(&fs, &l, &a(), &set, &[FileKind::EntrySwaps], now(), &Versions::default()).unwrap();
        let to_game = rep.lines.iter().filter(|r| matches!(&r.subject, Some(Subject::Copied { to: End::Game { .. }, .. }))).count();
        assert_eq!(to_game, 1, "only the ticked file: {:#?}", rep.lines);
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        for kind in FileKind::ALL {
            assert!(fs.get(&format!("{}{}/{}", backups(&a()), days[0], kind.file_name())).is_some(), "{kind:?} of the restored set is kept");
        }
    }

    /// The edit check leans toward a backup: a sync record that can't be read or is
    /// damaged counts every copy file as edited, and so does a copy file that can't be
    /// read (whose backup then fails, so it is not overwritten).
    #[test]
    fn the_copy_edit_check_leans_toward_a_backup() {
        let k = FileKind::EntrySwaps;
        let stem = |p: &String| p.starts_with(&backups(&a())) && p.ends_with("/entryswaps.dat");
        for how in ["damaged record", "unreadable record"] {
            let (fs, l) = seeded();
            assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
            // A copy unlike the game's, so its backup is not the snapshot's ("already there").
            fs.put(&cur_file(&l, &a(), k), &bytes("mine", &a(), k));
            let record = crate::synced::record_path(&l, &a()).to_string_lossy().replace('\\', "/");
            if how == "damaged record" {
                fs.put(&record, b"not a record");
            } else {
                fs.fail_reads_under(&record);
            }
            let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &[(k, bytes("new", &a(), k))], now() + chrono::Duration::seconds(5), &Versions::default()).unwrap();
            assert_eq!(fs.paths().iter().filter(|p| stem(p)).count(), 2, "{how}: the snapshot's and the copy's: {:#?}", rep.lines);
            assert_eq!(fs.get(&cur_file(&l, &a(), k)).unwrap(), bytes("new", &a(), k), "{how}: then brought in line");
        }
        let (fs, l) = seeded();
        assert_eq!(pull_all(&fs, &l, now()).unwrap().failures, 0);
        let copy = cur_file(&l, &a(), k);
        fs.fail_reads_under(&copy);
        let rep = save_profile(&fs, &l, &SaveTarget::Game(a()), &[(k, bytes("new", &a(), k))], now() + chrono::Duration::seconds(5), &Versions::default()).unwrap();
        assert!(rep.failures > 0, "an unreadable copy is not overwritten: {:#?}", rep.lines);
        fs.clear_failures();
        assert_ne!(fs.get(&copy).unwrap(), bytes("new", &a(), k), "the copy is left as it was");
    }

    // Task 8: a copy whose account has no game folder on this device (the phone's copy on
    // the desktop, the PC's on the phone) copied to this device's accounts.

    /// The phone account's copy only, and the PC client's account of the same game
    /// account (same id): nothing of the phone's game folder is there.
    fn phone_copy_and_pc() -> (MemFs, Layout) {
        let fs = MemFs::new();
        let l = layout();
        for k in FileKind::ALL {
            fs.put(&game_file(&l, &pc_a(), k), &bytes("game", &pc_a(), k));
            fs.put(&cur_file(&l, &a(), k), &bytes("phone", &a(), k));
        }
        fs.put(&norm(&crate::synced::record_path(&l, &a())), b"phone's record");
        (fs, l)
    }

    /// Everything under `a`'s copy folder, as it is.
    fn copy_folder(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<(String, Option<Vec<u8>>)> {
        let dir = format!("{}/", norm(&l.current_copies(a)));
        snapshot(fs).into_iter().filter(|(p, _)| p.starts_with(&dir)).collect()
    }

    /// The phone's copy goes to the PC entry of the same game account: its files are the
    /// copy's, its preferences2.dat keeps the PC's name, the PC's files are backed up
    /// whole first, and the phone's copy and its record are left exactly as they were.
    #[test]
    fn push_pc_from_a_phone_copy_to_the_same_account() {
        let (fs, l) = phone_copy_and_pc();
        let before = copy_folder(&fs, &l, &a());
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], &FileKind::ALL, now(), &crate::Versions::default()).unwrap();
        assert_eq!(rep.op_failures(), 0, "{:#?}", rep.lines);
        for k in [FileKind::EntrySwaps, FileKind::EntrySwapsAlt] {
            assert_eq!(fs.get(&game_file(&l, &pc_a(), k)).unwrap(), bytes("phone", &a(), k), "{k:?}");
        }
        assert_eq!(fs.get(&game_file(&l, &pc_a(), FileKind::Preferences2)).unwrap(), moved("phone", &a(), "game", &pc_a()));
        assert_eq!(name_of(&fs.get(&game_file(&l, &pc_a(), FileKind::Preferences2)).unwrap()), Some(format!("game:{}", pc_a().key())));
        assert_eq!(count_under(&fs, &backups(&pc_a())), 3, "a full snapshot of the PC's files first");
        assert_eq!(count_under(&fs, &backups(&a())), 0, "the source is not backed up: nothing of it is written");
        assert_eq!(copy_folder(&fs, &l, &a()), before, "the phone's copy and its synced.txt are untouched");
    }

    /// A file of the PC's in another version than the phone's copy is left as it is
    /// (accepted or not); the other files are copied.
    #[test]
    fn push_pc_from_a_phone_copy_keeps_the_version_rule() {
        let (fs, l) = phone_copy_and_pc();
        let theirs = in_version(FileKind::EntrySwaps, &bytes("game", &pc_a(), FileKind::EntrySwaps), "2");
        fs.put(&game_file(&l, &pc_a(), FileKind::EntrySwaps), &theirs);
        let rep = push_pc(&fs, &l, &PushSource::From(a()), &[pc_a()], &FileKind::ALL, now(), &accepting(&[(crate::Format::Swaps, "2")])).unwrap();
        assert_eq!(fail_texts(&rep), [format!("{}: entryswaps.dat not copied: the game's is version 2; the copy is version 1", pc_a().key())]);
        assert_eq!(fs.get(&game_file(&l, &pc_a(), FileKind::EntrySwaps)).unwrap(), theirs);
        assert_eq!(fs.get(&game_file(&l, &pc_a(), FileKind::EntrySwapsAlt)).unwrap(), bytes("phone", &a(), FileKind::EntrySwapsAlt));
    }

    /// The change check of a copy from a copy compares with the copy, which is what the
    /// push writes: on the phone (no PC client) the PC's copy against a phone account
    /// changed since its last sync, and the phone's copy on the desktop.
    #[test]
    fn copy_conflicts_from_a_copy_compare_with_the_copy() {
        let k = FileKind::EntrySwaps;
        let (fs, mut l) = seeded();
        seed_current(&fs, &l, "cur");
        assert_eq!(pull_account(&fs, &l, &a(), now()).unwrap().failures, 0);
        fs.put(&game_file(&l, &a(), k), b"1\nplayed\n");
        // The phone: no PC client, the PC account's copy is the source.
        l.pc_users = None;
        let want = vec![conflict(a(), k, Side::Game)];
        assert_eq!(copy_conflicts(&fs, &l, &pc_a(), &[a()], &FileKind::ALL, &crate::Versions::default(), true).unwrap().conflicts, want);
        // The copy holding what the game has now: nothing is lost.
        fs.put(&cur_file(&l, &pc_a(), k), b"1\nplayed\n");
        assert!(copy_conflicts(&fs, &l, &pc_a(), &[a()], &FileKind::ALL, &crate::Versions::default(), true).unwrap().is_empty());
        // The push from it is the same push.
        fs.put(&game_file(&l, &a(), k), b"1\nplayed again\n");
        let rep = push(&fs, &l, &PushSource::From(pc_a()), &[a()], &[k], now() + chrono::Duration::minutes(1), &crate::Versions::default()).unwrap();
        assert_eq!(rep.op_failures(), 0, "{:#?}", rep.lines);
        assert_eq!(fs.get(&game_file(&l, &a(), k)).unwrap(), b"1\nplayed\n");
    }
}
