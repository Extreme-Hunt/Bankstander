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
    /// Backup retention deleted `count` old backups of `account`'s `kind` file from
    /// `osrs_backups/<key>/` (see `retention`), the oldest made `oldest`, the newest
    /// `newest`. Their names are in the log, not in the report.
    Pruned { account: AccountId, kind: FileKind, count: usize, oldest: DateTime<Utc>, newest: DateTime<Utc> },
    /// Backup retention deleted none of `account`'s `kind` backups: the one this
    /// operation made is not among the newest N by the instants their names say, so the
    /// clock looks set back (pruning would delete it next time).
    PruneSkipped { account: AccountId, kind: FileKind },
    /// `account` was removed from the app (`removed-accounts.txt`, see `removed`).
    Removed { account: AccountId },
    /// The removed `account` was brought back.
    BroughtBack { account: AccountId },
    /// Bringing back `account` was refused: `why` (a setting or a check that failed), and
    /// it stays removed.
    StillRemoved { account: AccountId, why: String },
}

impl Subject {
    /// The line in Results: the one wording of every subject. Accounts are named by
    /// `label` (the editor: `Test Main · u0`; logs and tests: the account key), paths
    /// relative to `base` (the sync folder, see [`rel_to`]):
    /// - a pull: `Test Main · u0: entryswaps.dat -> current/<key>/` (the folder of its copy);
    /// - a push: `Test Main · u0's settings -> Test Alt · u10: entryswaps.dat`, with
    ///   ` (new file)` when the game folder didn't have it;
    /// - a skip: `Test Alt · u10: no entryswapsalt.dat (skipped)`;
    /// - any other copy `<source> -> <target>`.
    pub fn text(&self, base: &Path, label: &dyn Fn(&AccountId) -> String) -> String {
        let copy = |from: &End, to: &End| match (from, to) {
            (End::Game { account, name }, End::Copy { path, .. }) => {
                let dir = path.parent().map(|d| format!("{}/", rel_to(base, d))).unwrap_or_default();
                format!("{}: {name} -> {dir}", label(account))
            }
            (End::Copy { account, .. }, to @ End::Game { .. }) => format!("{}'s settings -> {}", label(account), end_text(to, base, label)),
            _ => format!("{} -> {}", end_text(from, base, label), end_text(to, base, label)),
        };
        match self {
            Subject::Copied { from, to } => copy(from, to),
            Subject::Created { from, to } => format!("{} (new file)", copy(from, to)),
            Subject::Skipped { account, name } => format!("{}: no {name} (skipped)", label(account)),
            Subject::Backup(p) => format!("Backup: {}", rel_to(base, p)),
            Subject::BackupThere(p) => format!("Backup already there: {}", rel_to(base, p)),
            Subject::Deleted { account: a, game, copy, backups, .. } => {
                let mut parts = Vec::new();
                if *game {
                    parts.push(format!("users/{}/", a.id));
                }
                if *copy {
                    parts.push(format!("current/{}/", a.key()));
                }
                if *backups {
                    parts.push(format!("osrs_backups/{}/", a.key()));
                }
                if parts.is_empty() {
                    format!("{}: taken off the removed accounts", label(a))
                } else {
                    format!("{}: deleted {}", label(a), and_list(&parts))
                }
            }
            Subject::Pruned { account, kind, count, oldest, newest } => {
                // The names of the files are in the log (`retention::delete`), not here.
                let s = if *count == 1 { "" } else { "s" };
                format!(
                    "{}: deleted {count} old backup{s} of {}, {} … {}",
                    label(account),
                    kind.file_name(),
                    crate::shown_time(*oldest),
                    crate::shown_time(*newest)
                )
            }
            Subject::PruneSkipped { account, kind } => format!(
                "{}: no old backups of {} deleted: the backup just made is older than the ones kept (is the clock right?)",
                label(account),
                kind.file_name()
            ),
            Subject::Removed { account } => format!("{} is removed. Nothing was deleted.", label(account)),
            Subject::BroughtBack { account } => format!("{} is back.", label(account)),
            Subject::StillRemoved { account, why } => format!("{why}; {} is still removed", label(account)),
        }
    }
}

/// `p` relative to `base` with `/` separators; `p` unchanged if it is not under `base`.
pub fn rel_to(base: &Path, p: &Path) -> String {
    match p.strip_prefix(base) {
        Ok(rel) if !rel.as_os_str().is_empty() => {
            rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
        }
        _ => p.display().to_string(),
    }
}

/// One end of a copy as shown: a game file reads `<account>: <file>` (`Test Main ·
/// u0: entryswaps.dat`), a path under `base` (the sync folder) is shown relative to it.
fn end_text(e: &End, base: &Path, label: &dyn Fn(&AccountId) -> String) -> String {
    match e {
        End::Game { account, name } => format!("{}: {name}", label(account)),
        End::File(p) | End::Copy { path: p, .. } => rel_to(base, p),
        End::Edited(name) => format!("edited {name}"),
    }
}

/// "a", "a and b", "a, b and c".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// One line of a [`Report`]. A line with a `subject` is worded from it by
/// [`Subject::text`]: its `text` names accounts by key, for logs and tests, and a UI
/// words the subject again with its own labels. A line without one shows its `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportLine {
    pub ok: bool,
    pub text: String,
    pub subject: Option<Subject>,
}

impl ReportLine {
    /// The line about `subject`, its `text` worded with account keys and paths relative
    /// to `base` (the sync folder).
    pub(crate) fn about(ok: bool, subject: Subject, base: &Path) -> ReportLine {
        ReportLine { ok, text: subject.text(base, &|a| a.key()), subject: Some(subject) }
    }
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
    /// A line that went fine.
    pub fn ok(&mut self, text: impl Into<String>) {
        self.lines.push(ReportLine { ok: true, text: text.into(), subject: None });
    }
    /// Adds `other`'s lines and counters after this one's.
    pub fn append(&mut self, other: Report) {
        // Every field named: a new counter can't be left out.
        let Report { lines, failures, prune_failures, record_failures } = other;
        self.lines.extend(lines);
        self.failures += failures;
        self.prune_failures += prune_failures;
        self.record_failures += record_failures;
    }
    /// A failed item; it is logged too (see [`log_safe`]).
    pub fn fail(&mut self, text: String) {
        log::warn!("{}", log_safe(&text));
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
    /// A failed item about `subject` (see [`ReportLine::about`]); it is logged too.
    pub(crate) fn fail_about(&mut self, subject: Subject, base: &Path) {
        let line = ReportLine::about(false, subject, base);
        log::warn!("{}", log_safe(&line.text));
        self.failures += 1;
        self.lines.push(line);
    }
    /// A failed item whose text holds what the user typed: `logged`, without it, is
    /// logged instead (see [`log_safe`]).
    pub fn fail_private(&mut self, text: String, logged: &str) {
        log::warn!("{}", log_safe(logged));
        self.failures += 1;
        self.lines.push(ReportLine { ok: false, text, subject: None });
    }
    /// The line of backup `b`; `base` is the sync folder.
    pub(crate) fn backup(&mut self, b: crate::backup::Backed, base: &Path) {
        let subject = if b.made { Subject::Backup(b.path) } else { Subject::BackupThere(b.path) };
        self.lines.push(ReportLine::about(true, subject, base));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    GameRunning,
    /// Root access (`su`) is missing, refused or failed: on the phone nothing can be
    /// checked or written ([`NO_ROOT`]). Every operation that needs root says so this one
    /// way: `save_profile` to a game folder, `restore_to_game`, `delete_plan`,
    /// `delete_account`, `copy_conflicts`, `pull_account`, `push`, `push_pc`,
    /// `retention::apply`, `removed::remove` and `removed::bring_back`.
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
                write!(f, "Account {key} is not in the game on this device; log in with it once first")
            }
            Refused::BadPath(p) => write!(f, "{} is not one of an account's folders; nothing was deleted", shown(p)),
            Refused::CheckFailed(why) => write!(f, "{why}"),
        }
    }
}

/// What [`Refused::NoRoot`] says.
pub const NO_ROOT: &str = "No root access";

/// `text` as a log gets it: each account key (`u0-<id>`, `u10-<id>`, `pc-<id>`) and each
/// game folder `users/<id>` (or `users\<id>`, as the desktop shows a PC path) whose id is
/// longer than 4 digits is shortened to its last 4 (`u0-…6789`), so a shared log doesn't
/// name the account. Results keeps the full text.
pub fn log_safe(text: &str) -> String {
    const PREFIXES: [&str; 5] = ["u0-", "u10-", "pc-", "users/", "users\\"];
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    // `text[..copied]` is in `out` already.
    let mut copied = 0;
    let mut at = 0;
    while at < b.len() {
        let word_start = at == 0 || !b[at - 1].is_ascii_alphanumeric();
        if let Some(p) = PREFIXES.iter().find(|p| word_start && b[at..].starts_with(p.as_bytes())) {
            let start = at + p.len();
            let end = start + b[start..].iter().take_while(|c| c.is_ascii_digit()).count();
            let word_end = end == b.len() || !b[end].is_ascii_alphanumeric();
            if end - start > 4 && word_end {
                // Every index here is next to an ASCII byte: a char boundary.
                out.push_str(&text[copied..start]);
                out.push('\u{2026}');
                out.push_str(&text[end - 4..end]);
                copied = end;
                at = end;
                continue;
            }
        }
        at += 1;
    }
    out.push_str(&text[copied..]);
    out
}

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

    /// An account the game doesn't have here is said in plain words, not as a folder.
    #[test]
    fn unknown_account_is_said_plainly() {
        let r = Refused::UnknownAccount("u0-42".into());
        assert_eq!(r.to_string(), "Account u0-42 is not in the game on this device; log in with it once first");
    }

    /// Merging a report keeps every line and every counter.
    #[test]
    fn report_append_keeps_every_counter() {
        let mut r = Report::default();
        r.ok("first");
        let mut other = Report { failures: 1, prune_failures: 1, record_failures: 1, ..Report::default() };
        other.lines.push(ReportLine { ok: false, text: "second".into(), subject: None });
        r.append(other);
        assert_eq!((r.failures, r.prune_failures, r.record_failures), (1, 1, 1));
        assert_eq!(r.lines.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["first", "second"]);
    }

    /// The log names an account by the last 4 digits of its id; Results keeps the key.
    #[test]
    fn logged_lines_shorten_account_keys() {
        assert_eq!(log_safe("u0-1234567890123456789: x"), "u0-\u{2026}6789: x");
        assert_eq!(log_safe("osrs_backups/u10-1234567890123456789/a.dat"), "osrs_backups/u10-\u{2026}6789/a.dat");
        assert_eq!(log_safe("pc-98765, users/1234567890123456789/x"), "pc-\u{2026}8765, users/\u{2026}6789/x");
        assert_eq!(
            log_safe(r"C:\Old School Runescape\users\123456789012\entryswaps.dat"),
            "C:\\Old School Runescape\\users\\\u{2026}9012\\entryswaps.dat",
            "a PC game path as the desktop shows it"
        );
        assert_eq!(log_safe("u0-12 and u0-1234"), "u0-12 and u0-1234", "nothing to hide");
        assert_eq!(log_safe("menu-12345 xu0-12345 u0-12345a u1-12345"), "menu-12345 xu0-12345 u0-12345a u1-12345", "not keys");
        crate::ops::tests::capture_logs();
        let key = format!("u0-{}", crate::accounts::tests::B_ID);
        let mut rep = Report::default();
        rep.fail(format!("{key}: logged_lines_shorten_account_keys"));
        rep.fail_private(format!("{key}: typed"), &format!("{key}: logged_lines_shorten_account_keys private"));
        assert!(rep.lines.iter().all(|x| x.text.contains(&key)), "Results keeps the key");
        let logged = crate::ops::tests::LOGGED.lock().unwrap().clone();
        let mine: Vec<&String> = logged.iter().filter(|x| x.contains("logged_lines_shorten_account_keys")).collect();
        assert_eq!(mine.len(), 2, "{logged:?}");
        let long_run = |t: &str| t.as_bytes().windows(19).any(|w| w.iter().all(u8::is_ascii_digit));
        assert!(mine.iter().all(|t| !long_run(t) && t.starts_with("u0-\u{2026}6789: ")), "{mine:?}");
    }

    #[test]
    fn rel_to_strips_sync_dir() {
        const SYNC: &str = "/storage/emulated/0/Documents/bankstander";
        let b = Path::new(SYNC);
        let p = Path::new(SYNC).join("osrs_backups/u10/entryswaps_u10_20261202_224505.dat");
        assert_eq!(rel_to(b, &p), "osrs_backups/u10/entryswaps_u10_20261202_224505.dat");
        let outside = Path::new("/data/user/10/com.jagex.oldscape.android/files/entryswaps.dat");
        assert_eq!(rel_to(b, outside), outside.display().to_string());
        assert_eq!(rel_to(b, Path::new("/storage/emulated/0/Documents/bankstander2/x.dat")), "/storage/emulated/0/Documents/bankstander2/x.dat");
    }
}
