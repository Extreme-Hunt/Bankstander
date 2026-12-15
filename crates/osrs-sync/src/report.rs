use crate::layout::{AccountId, FileKind};
use chrono::{DateTime, Utc};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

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
    pub(crate) fn backup(&mut self, b: crate::backup::Backed) {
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

/// The failure line of a pull or push when `su` is missing, refused or fails.
pub const NO_ROOT: &str = "No root access";

pub(crate) fn shown(p: &Path) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
