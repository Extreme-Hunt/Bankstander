//! The Accounts home: one card per account, tapped to edit it live, with "Copy settings
//! to accounts…", "Backups…", "Remove from list" and "Delete…" behind its ⋯; plus the
//! jobs behind them, saving, and the Results log (shown in Settings).
//!
//! Every file operation runs on a background thread (root commands and disk access
//! can be slow); one at a time, with the buttons disabled meanwhile. That includes
//! finding the Jagex accounts and reading their names.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui::{self, vec2, RichText};
use osrs_sync::removed::{self, BringBack};
use osrs_sync::retention::{self, Keep};
use osrs_sync::{rel_to, AccountId, BackupSet, DeleteParts, DeletePlan, End, EntryKind, FileKind, Fs, Layout, Place, PushSource, Refused, Report, SaveTarget, StatusRow, Subject};

// What a check before a copy found (`drafts::Found` is the start-up draft's).
use osrs_sync::Found as Checked;
use crate::background::{spawn, Repaint};
use crate::drafts::{self, Found, Keeper, Stored};
use crate::fonts;
use crate::herb_labels::LabelSettings;
use crate::session::{self, Session, Workspace};
use crate::ui::layout::{self, Room};
use crate::ui::session_bar::{Toast, ToastAction, ToastKind};
use crate::ui::theme::{self, RsFonts, DANGER as FAIL, SUCCESS as OK};
use osrs_fonts::Face;
use crate::ui::widgets;

mod dialogs;
#[cfg(test)]
pub(crate) use dialogs::{set_time_calls, set_time_calls_reset};
mod report;

use dialogs::{backups_part, delete_row, set_time, BackupsDialog, CopyDialog, DeleteDialog, DeletePart, RetentionAsk};
pub(crate) use report::line_text;
use report::refusal_line;

/// Runs kept in the log, newest first.
const LOG_LEN: usize = 12;

/// File operations running now (each job counts from its start until its thread ends).
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// How many file operations run now; a restart waits for them (see `restart`).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn jobs_running() -> usize {
    RUNNING.load(Ordering::SeqCst)
}

/// Counts one running job while it lives (dropped when the job's thread ends, panic or not).
struct Running;

impl Running {
    fn start() -> Running {
        RUNNING.fetch_add(1, Ordering::SeqCst);
        Running
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Makes the `Fs` for a background job: root access on Android, plain files elsewhere.
#[derive(Clone)]
pub struct FsMaker {
    /// App-writable scratch dir that root writes are staged in (Android).
    pub tmp_dir: PathBuf,
    /// Hands every job this one `Fs` instead (the UI tests' in-memory folders).
    #[cfg(test)]
    shared: Option<Arc<dyn Fs + Send + Sync>>,
}

impl std::fmt::Debug for FsMaker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FsMaker").field("tmp_dir", &self.tmp_dir).finish_non_exhaustive()
    }
}

impl FsMaker {
    pub fn new(tmp_dir: PathBuf) -> FsMaker {
        FsMaker {
            tmp_dir,
            #[cfg(test)]
            shared: None,
        }
    }

    pub fn make(&self) -> Box<dyn Fs> {
        #[cfg(test)]
        if let Some(fs) = &self.shared {
            return Box::new(fs.clone());
        }
        #[cfg(target_os = "android")]
        {
            Box::new(osrs_sync::RootFs::new(self.tmp_dir.clone()))
        }
        #[cfg(not(target_os = "android"))]
        {
            Box::new(osrs_sync::LocalFs)
        }
    }
}

/// A card's "Last saved 21:40 · backed up" for a save (its newest backup set) `at`, in
/// zone `tz`: the time when it was today (as of `now`), else the day ("12 Dec").
fn last_saved<Tz: chrono::TimeZone>(at: chrono::DateTime<chrono::Utc>, now: chrono::DateTime<chrono::Utc>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let at = at.with_timezone(tz);
    let when = if at.date_naive() == now.with_timezone(tz).date_naive() { at.format("%H:%M") } else { at.format("%-d %b") };
    format!("Last saved {when} · backed up")
}

/// The instant an operation runs at: backups are named in UTC, to the second, so the
/// instant is too (a save's `at` finds its own backups again, see `restore_save`).
fn now() -> chrono::DateTime<chrono::Utc> {
    use chrono::SubsecRound;
    chrono::Utc::now().trunc_subsecs(0)
}

/// What [`sync_op`] runs, on its own or after a save.
#[derive(Debug, Clone)]
enum SyncOp {
    /// "Copy settings to accounts…": `from`'s copy refreshed from its game files, then
    /// pushed to exactly the accounts `to` the confirm listed (of `from`'s side).
    Copy { from: AccountId, to: Vec<AccountId> },
}

/// What a confirmed dialog (or a button without one) runs.
#[derive(Debug, Clone)]
enum Action {
    Sync(SyncOp),
    /// Drop the open session's unsaved changes (writes nothing), then read its files
    /// again: a run may have written them since they were loaded.
    Discard,
    /// Save the open session, then (only if every write succeeded) run the copy
    /// ("Save and copy").
    SaveThen(SyncOp),
    /// A copy target is open with unsaved edits: save them, then (if that went through)
    /// go on to the copy's confirm.
    SaveThenCheckCopy(CopyDialog),
    /// A copy target is open with unsaved edits: drop them, then go on to the confirm.
    DiscardThenCheckCopy(CopyDialog),
    Open(SaveTarget, Layout),
    /// Restore the backups `set` into `account`'s game files (its copy follows for those
    /// kinds only).
    Restore { account: AccountId, set: BackupSet },
    /// Save the open session, then (only if every write succeeded) the same restore.
    SaveThenRestore { account: AccountId, set: BackupSet },
    /// Save the open session, then (only if every write succeeded) open that.
    SaveThenOpen(SaveTarget, Layout),
    /// The conflict dialog's answer for the first file of `resolve`: keep my edits
    /// (`keep`) or use the game's version.
    Conflict { keep: bool, resolve: Resolve },
}

/// Before a save: the files the game changed that also have unsaved edits and couldn't be
/// merged cleanly with the game's version, asked about one dialog at a time.
#[derive(Debug, Clone)]
struct Resolve {
    /// Still to ask about, the one asked now first.
    left: Vec<Conflict>,
    /// Answered "Use the game's": read again (their edits dropped) before the save.
    use_game: Vec<FileKind>,
    /// Answered "Keep my edits" where the game's version can be merged with, and the
    /// clashes asked about: merged (the user's version of what clashed) before the save,
    /// or asked about again if the game's version has changed what clashes.
    keep: Vec<(FileKind, Vec<String>)>,
    /// What "Save first" goes on with after the save; Cancel drops it.
    then: Option<Then>,
}

/// A file the game changed that has unsaved edits, before a save: what the user and the
/// game both changed (see `Session::merge_with_disk`), or `None` when the game's version
/// can't be merged with (it doesn't read, say, or is `gone`: deleted).
#[derive(Debug, Clone)]
struct Conflict {
    kind: FileKind,
    clashes: Option<Vec<String>>,
    gone: bool,
}

impl Conflict {
    /// `kind` merged with the game's version on a copy of `s`: the merged copy when it is
    /// clean, or when its clashes are `asked` (already answered "Keep my edits"); else
    /// what to ask about.
    fn merge(s: &Session, fs: &dyn Fs, l: &Layout, kind: FileKind, asked: Option<&[String]>) -> Result<Session, Conflict> {
        let mut trial = s.clone();
        match trial.merge_from_disk(fs, l, kind) {
            Some(m) if m.clean() || asked == Some(m.clashes.as_slice()) => Ok(trial),
            m => {
                let gone = session::file_path(l, &s.source, kind).is_some_and(|p| matches!(fs.info(&p), Ok(None)));
                Err(Conflict { kind, clashes: m.map(|m| m.clashes), gone })
            }
        }
    }
}

/// The accounts this screen knows, how they are shown, and what the last account read
/// found about them.
struct Accounts {
    /// Game folders found on this side (the phone's u0 and u10, or the PC client's).
    found: Vec<AccountId>,
    /// Accounts with working copies in the sync folder, from any side.
    copies: Vec<AccountId>,
    /// Accounts with backups the app can restore, in `osrs_backups/<key>/`.
    backups: Vec<AccountId>,
    /// The time of each of their newest backup set: when it was last saved (every save
    /// backs up first).
    last_backup: HashMap<AccountId, chrono::DateTime<chrono::Utc>>,
    /// Accounts removed from the app (`removed-accounts.txt`), by place and then id. They
    /// are in none of the lists above.
    removed: Vec<AccountId>,
    /// The removed accounts with a game folder on this side (so a profile whose every
    /// account is removed says so, not that it has none).
    removed_found: Vec<AccountId>,
    /// The names read at the last refresh; kept until the next one.
    names: HashMap<AccountId, Option<String>>,
    /// What each account is called on screen, without where it is (`osrs_sync::short_names`).
    labels: HashMap<AccountId, String>,
    /// An account read has finished, so a side without accounts really has none.
    read: bool,
    /// What the last read couldn't read: a users folder that couldn't be listed, a
    /// removed-accounts.txt that couldn't be read. Accounts may be missing from the lists.
    problems: Vec<String>,
    /// The files of the accounts found, as the last read found them.
    status: Vec<StatusRow>,
    /// The last account read found that root access is missing or refused (Android).
    no_root: bool,
    /// The last account read found the game running (the open account's card says so).
    game_running: bool,
    /// The last account read found the PC client's users folder (desktop).
    pc_client: bool,
}

impl Default for Accounts {
    fn default() -> Accounts {
        Accounts {
            found: Vec::new(),
            copies: Vec::new(),
            backups: Vec::new(),
            last_backup: HashMap::new(),
            removed: Vec::new(),
            removed_found: Vec::new(),
            names: HashMap::new(),
            labels: HashMap::new(),
            read: false,
            problems: Vec::new(),
            status: Vec::new(),
            no_root: false,
            game_running: false,
            // Until read, the PC client counts as there (no "No PC client" note).
            pc_client: true,
        }
    }
}

impl Accounts {
    /// Every known account, game folder or copy, by place and then id.
    fn all(&self) -> Vec<AccountId> {
        let mut v = self.found.clone();
        v.extend(self.copies.iter().filter(|a| !self.found.contains(a)).cloned());
        v.sort_by(|a, b| a.order_key().cmp(&b.order_key()));
        v
    }

    /// [`Self::all`] and the accounts with only backups left, by place and then id.
    fn listed(&self) -> Vec<AccountId> {
        let mut v = self.all();
        v.extend(self.backups.iter().filter(|a| !v.contains(a)).cloned().collect::<Vec<_>>());
        v.sort_by(|a, b| a.order_key().cmp(&b.order_key()));
        v
    }

    /// Has backups, but neither a game folder on this side nor a copy.
    fn backups_only(&self, a: &AccountId) -> bool {
        self.backups.contains(a) && !self.found.contains(a) && !self.copies.contains(a)
    }

    fn relabel(&mut self) {
        let mut all = self.listed();
        all.extend(self.removed.iter().filter(|a| !all.contains(a)).cloned().collect::<Vec<_>>());
        let named: Vec<(AccountId, Option<String>)> =
            all.iter().map(|a| (a.clone(), self.names.get(a).cloned().flatten())).collect();
        let old = std::mem::replace(&mut self.labels, all.into_iter().zip(osrs_sync::short_names(&named)).collect());
        // An account that is gone (its folder deleted) keeps its name in Results.
        for (a, l) in old {
            self.labels.entry(a).or_insert(l);
        }
    }

    /// "Test Main", "Test Main 6789" when names clash, or "… 5555" without a known name.
    fn short(&self, a: &AccountId) -> String {
        self.labels.get(a).cloned().unwrap_or_else(|| osrs_sync::short_names(&[(a.clone(), None)]).remove(0))
    }

    /// "Test Main · Personal", or "… 5555 · Personal" for an account without a known name.
    fn label(&self, a: &AccountId) -> String {
        format!("{} · {}", self.short(a), place_label(a.place))
    }
}

/// A game file in words, as a card's "Missing …" line names it.
fn file_words(k: FileKind) -> &'static str {
    match k {
        FileKind::EntrySwaps => "swaps file",
        FileKind::EntrySwapsAlt => "shift-click swaps file",
        FileKind::Preferences2 => "settings file",
    }
}

/// Where an account is, in plain words: the phone's two profiles are "Personal" (u0) and
/// "Work" (u10).
pub(crate) fn place_label(p: Place) -> &'static str {
    match p {
        Place::U0 => "Personal",
        Place::U10 => "Work",
        Place::Pc => "PC",
    }
}

/// The start-up question's note when the draft's source changed since it was written.
pub(crate) const DRAFT_CHANGED: &str =
    "Its files changed since then: Restore puts these edits over the newer files, and Save backs those up as usual.";
/// Said of a draft that can't be restored over other unsaved edits.
pub(crate) const DRAFT_BUSY: &str = "Other unsaved edits are open. Save or discard them first; Cancel keeps this draft for the next start.";
/// Said of the old single draft file when its source has a newer draft of its own.
pub(crate) const DRAFT_OLDER: &str = "A newer draft of this source is also kept. Discard this older one, or Cancel to keep both for the next start.";
/// The start-up question's last line when none of the draft's files can be restored.
pub(crate) const DRAFT_NOTHING: &str = "None of them can be restored.";
/// After a restore, when the session open in the editor was edited while it ran.
const NOT_RELOADED: &str = "your open session was edited while it restored and was not reloaded; Discard to see the restored files.";
/// After a copy wrote files of the open session, which has unsaved edits.
const NOT_RELOADED_RUN: &str =
    "open with unsaved edits, so it was not reloaded; Discard to see the new files. Saving writes your open version over them.";
/// After a save, when the session was edited while it ran (on another screen).
const EDITED_WHILE_SAVING: &str = "edits made while saving are kept and not saved yet; Save again to write them.";
/// Over the Backups list of an account with no game folder.
const NO_GAME_FOLDER: &str = "This account is not in the game on this device, so these can't be restored.";
/// In the confirms of a restore and of a copy.
const BACKS_UP: &str = "The game's current files are backed up first.";

const DELETE_WARNING: &str =
    "This can't be undone. The game makes a new folder with default settings the next time this account logs in here.";
/// The warning when the game folder is not part of the delete.
const DELETE_UNDONE: &str = "This can't be undone.";
const DELETE_BACKUPS: &str = "Its backups in osrs_backups/ are deleted too, so nothing can be restored afterwards.";
const DELETE_UNLISTED: &str = "It is taken off Removed accounts.";
const FORCE_BUTTON: &str = "Force close game";
const FORCE_TITLE: &str = "Force close Old School RuneScape?";
const FORCE_WARNING: &str = "This stops the game on every profile (Personal and Work), like Force stop in Android's app info. If you are still logged in, the game may lose settings it hasn't saved yet.";
const DELETE_TICK: &str = "I understand this can't be undone";

/// While Copy checks that the game is closed.
const CHECKING_CLOSED: &str = "Checking that the game is closed…";
/// While Copy checks what changed in the targets since the last copy.
const CHECKING: &str = "Checking for changes since the last copy…";

/// Under "Keep backups": what the Custom number counts.
const KEEP_NOTE: &str = "Counted per account and per file (entryswaps, entryswapsalt, preferences2). With Custom, Save, Copy settings and Restore keep this many and delete older ones.";
/// The most digits the Custom number takes: up to 9999 backups, well within what
/// `retention` parses (a `u32`).
const KEEP_DIGITS: usize = 4;
/// The Results title of a change to "Keep backups".
const KEEP_TITLE: &str = "Keep backups";

/// "Keep backups" as it is being changed: "Custom" (`last`: keep the last `n`) or
/// "Forever", and the number as typed (digits only).
#[derive(Debug, Clone, PartialEq, Eq)]
struct KeepEdit {
    last: bool,
    n: String,
}

impl KeepEdit {
    /// The saved setting, as the controls show it (Forever offers Custom at its default).
    fn of(k: Keep) -> KeepEdit {
        match k {
            Keep::Forever => KeepEdit { last: false, n: retention::DEFAULT_LAST.to_string() },
            Keep::Last(n) => KeepEdit { last: true, n: n.to_string() },
        }
    }

    /// The setting chosen, if it is one: Custom's number must be at least 5.
    fn keep(&self) -> Option<Keep> {
        if !self.last {
            return Some(Keep::Forever);
        }
        self.n.parse().ok().and_then(Keep::last)
    }
}

/// Why a run did nothing: osrs-sync refused, or the editor itself did.
enum Refusal {
    Sync(Refused),
    /// The account (named so) is open in the editor with unsaved changes.
    Unsaved(String),
    /// The account (named so) has no game folder, copy, backups or removed line left to
    /// delete.
    NothingToDelete(String),
    /// Removing the account (named so) while it is open with unsaved changes.
    UnsavedRemove(String),
    /// The open session (named so) was edited while an open ran, so it was kept.
    EditedMeanwhile(String),
}

impl From<Refused> for Refusal {
    fn from(r: Refused) -> Refusal {
        Refusal::Sync(r)
    }
}

/// Accounts on the desktop when the PC client's users folder isn't there.
const NO_PC_CLIENT: &str = "No PC client found on this computer. To edit a folder of game files, use Open folder… in Settings.";

/// At the top of Accounts when `su` is missing, refused or fails (Android).
const NO_ROOT_NOTE: &str = "No root access. The game keeps these files in its private app storage, so this app needs root (Magisk or KernelSU), and it must be allowed in your root manager.";

struct Confirm {
    title: String,
    lines: Vec<String>,
    /// Lines folded under "Files" (a copy's per-file list), after `lines`.
    folded: Vec<String>,
    button: &'static str,
    action: Action,
    /// A second way to go on, shown after the main button (before Cancel).
    alt: Option<(&'static str, Action)>,
    /// False greys every button but Cancel (nothing to confirm).
    can_confirm: bool,
    /// The main button is red and Cancel the default (Enter cancels).
    danger: bool,
    /// The `alt` button is red (it throws something away), Cancel not the default.
    red_alt: bool,
}

struct Run {
    title: String,
    at: String,
    /// The sync folder: paths under it are shown relative to it.
    base: PathBuf,
    result: Result<Report, Refusal>,
}

/// What an account read found: the accounts found on this side and their files, the
/// accounts with copies, and (when asked for) every one's name; `root` is whether root
/// access works (nothing is read without it).
struct StatusData {
    found: Vec<AccountId>,
    rows: Vec<StatusRow>,
    copies: Vec<AccountId>,
    /// The accounts with backups to restore.
    backups: Vec<AccountId>,
    /// The time of each one's newest backup set.
    last_backup: Vec<(AccountId, chrono::DateTime<chrono::Utc>)>,
    /// The accounts removed from the app (left out of the lists above).
    removed: Vec<AccountId>,
    /// The removed accounts with a game folder on this side.
    removed_found: Vec<AccountId>,
    names: Option<Vec<(AccountId, Option<String>)>>,
    root: bool,
    /// "Keep backups" as saved in the sync folder (`None`: no sync folder, or no root).
    keep: Option<Keep>,
    /// What couldn't be read (a failed check is shown, never read as "nothing there").
    problems: Vec<String>,
    /// The game was running (an unreadable process list is not).
    running: bool,
    /// The PC client's users folder is there (a failed check counts as there).
    pc_client: bool,
}

/// A save, the session read back from disk if every write succeeded, the copy run
/// after it ("Save and copy", with its number of targets), the saved session's
/// revision and source, and the instant the save ran at (its backups are named by it).
/// `then`: what "Save first" asked for, run once the save has gone through (it travels
/// with the save job, so a save that ends without a result drops it).
struct Saved {
    run: Run,
    reloaded: Option<Box<Workspace>>,
    copied: Option<(Run, usize)>,
    revision: u64,
    source: SaveTarget,
    at: chrono::DateTime<chrono::Utc>,
    then: Option<Then>,
    /// What a save that failed on some files did write, by kind (see `save_run`).
    written: Vec<(FileKind, Vec<u8>)>,
}

enum Job {
    /// What an account read found (see [`StatusData`]).
    Status(StatusData),
    /// A smaller N, or bringing back the removed account `back`, would delete these
    /// backups: the confirm asks first.
    RetentionAsk { keep: Keep, doomed: Vec<retention::Backup>, back: Option<AccountId> },
    /// A run, and the open session read again if the run wrote its files.
    Ran(Run, Option<Reread>),
    /// A copy to `n` accounts: its run, and the open session read again if it wrote its files.
    Copied { run: Run, reread: Option<Reread>, n: usize },
    /// A delete of this account's folders: its run (refused, failed or done).
    Deleted(Run, AccountId),
    /// A finished save (see [`Saved`]).
    Saved(Saved),
    /// A session read: the open session's revision when the read started (`None`: none
    /// was open), the run's title, should it not replace that session, and whether it is
    /// an open the user asked for (`edit`: the app then shows its swaps), not a re-read.
    Opened { ws: Box<Workspace>, revision: Option<u64>, title: String, edit: bool },
    /// "Refresh fonts": the run, and the fonts if they were built and saved.
    Fonts(Run, Option<Vec<(Face, Vec<u8>)>>),
    /// What deleting an account would remove, found afresh (or why it is refused), with
    /// the files of each folder listed for the delete dialog: game folder, copy, backups.
    DeleteAsk { account: AccountId, plan: Result<(DeletePlan, [Option<DeletePart>; 3]), Refused> },
    /// An account's backup sets, listed afresh for the Backups list.
    BackupsListed { account: AccountId, folder: String, sets: Vec<BackupSet> },
    /// A restore of a backup (made `at`, as shown) into this account's game files: its
    /// run, and the open session of the account read again (`reloaded`, when the restore
    /// went through) if it is still at `revision`, the one it was at when the restore began.
    Restored { run: Run, account: AccountId, at: String, reloaded: Option<Box<Workspace>>, revision: u64 },
    /// The backups of a save's account, listed to find `backups`, the ones the save made
    /// of the game files it wrote over (its restore point).
    SaveBackupListed { account: AccountId, backups: Vec<PathBuf>, sets: Vec<BackupSet> },
    /// Removing this account from the app (or bringing it back): its run, and whether
    /// it is now removed (the removal was written).
    Removed(Run, AccountId, bool),
    /// The draft found at start-up, and its source read afresh.
    DraftChecked { stored: Box<Stored>, ws: Box<Workspace> },
    /// The Copy dialog's choice, and whether the game is closed (`check_closed`).
    CopyClosed { dialog: CopyDialog, closed: Result<(), Refused> },
    /// The Copy dialog's choice, and the game files it would replace although they
    /// changed since the last copy, and those that couldn't be checked (or why nothing
    /// could be).
    CopyChecked { dialog: CopyDialog, found: Result<Checked, Refused> },
    /// The open session (at `revision` when the job began) checked against its files on
    /// disk: `ws` is it with the changed files that had no edits read again (`reloaded`).
    /// Before a save, the changed files with edits are merged with the game's version
    /// where nothing clashed (`merged`); `conflicts` are the others (on a return check,
    /// every changed file with edits). `check` says what follows.
    DiskChecked { ws: Box<Workspace>, revision: u64, reloaded: Vec<FileKind>, merged: Vec<FileKind>, conflicts: Vec<Conflict>, check: Check },
}

/// What "Save first" goes on with once the save has gone through.
#[derive(Debug, Clone)]
enum Then {
    /// That restore.
    Restore(AccountId, BackupSet),
    /// The copy's change check and confirm.
    CheckCopy(CopyDialog),
    /// Opening that.
    Open(SaveTarget, Layout),
    /// That copy ("Save and copy"): saved and copied in one job (see `start_save_then_copy`).
    Copy(SyncOp),
}

impl Then {
    /// What a toast and Results say when it doesn't follow a save: "Not restored".
    fn not_done(&self) -> &'static str {
        match self {
            Then::Restore(..) => "Not restored",
            Then::CheckCopy(_) | Then::Copy(_) => "Not copied",
            Then::Open(..) => "Not opened",
        }
    }
}

/// What a check of the open session's files on disk is for (see `check_disk`).
#[derive(Debug, Clone)]
enum Check {
    /// The app came back to the foreground: changed files without edits are read again.
    Return,
    /// A save (and what "Save first" goes on with): changed files with edits are asked
    /// about first.
    Save(Option<Then>),
}

/// The start-up question about a draft: the draft, its source as read now, and what
/// that holds.
struct DraftAsk {
    stored: Box<Stored>,
    ws: Box<Workspace>,
    found: Found,
}

/// The open session after a run that wrote some of its files.
struct Reread {
    /// Its revision when the run started.
    revision: u64,
    /// Its files read again, if it had no unsaved changes then.
    ws: Option<Box<Workspace>>,
}

/// The open session as a copy starts, to read it again afterwards if the run
/// writes its files.
struct OpenAtStart {
    source: SaveTarget,
    layout: Layout,
    revision: u64,
    clean: bool,
}

impl OpenAtStart {
    fn of(ws: &Option<Workspace>) -> Option<OpenAtStart> {
        let w = ws.as_ref()?;
        let s = &w.session;
        Some(OpenAtStart { source: s.source.clone(), layout: w.layout.clone(), revision: s.revision(), clean: s.dirty().is_empty() })
    }

    /// After the run: `None` if it wrote none of the session's files.
    fn after(self, fs: &dyn Fs, result: &Result<Report, Refusal>) -> Option<Reread> {
        if !result.as_ref().is_ok_and(|r| wrote_to(r, &self.source, &self.layout)) {
            return None;
        }
        let ws = self.clean.then(|| Box::new(Workspace { session: Session::load(fs, &self.layout, self.source), layout: self.layout }));
        Some(Reread { revision: self.revision, ws })
    }
}

/// Whether `rep` says it wrote a file of `source`: its game folder, or the folder
/// (such as a copy in `current/`) it was opened from.
fn wrote_to(rep: &Report, source: &SaveTarget, l: &Layout) -> bool {
    rep.lines.iter().any(|x| wrote_line_to(x, source, l))
}

/// Whether the line `x` says a file of `source` was written (see [`wrote_to`]).
fn wrote_line_to(x: &osrs_sync::ReportLine, source: &SaveTarget, l: &Layout) -> bool {
    let Some(Subject::Copied { to, .. } | Subject::Created { to, .. }) = &x.subject else { return false };
    match (to, source) {
        (End::Game { account, .. }, SaveTarget::Game(g)) => account == g,
        (End::Game { account, .. }, SaveTarget::Folder { dir, .. }) => account.base(l).as_deref() == Some(dir.as_path()),
        (End::Copy { path, .. } | End::File(path), SaveTarget::Folder { dir, .. }) => path.parent() == Some(dir.as_path()),
        _ => false,
    }
}

/// What a tap on an account card asks for.
#[derive(Debug, Clone, Copy)]
enum CardTap {
    /// The card: open the account.
    Open,
    /// An entry of its ⋯ menu.
    More(More),
}

/// The entries of a card's ⋯ menu.
#[derive(Debug, Clone, Copy)]
enum More {
    Copy,
    Backups,
    Remove,
    Delete,
}

/// What changed this frame, for the rest of the app.
#[derive(Debug, Default)]
pub struct Outcome {
    /// A new session replaced the old one.
    pub opened: bool,
    /// The open session's files of these kinds were read again (the game changed them):
    /// only the views of those files start afresh.
    pub reloaded: Vec<FileKind>,
    /// An account (or folder) was opened as asked: show its swaps.
    pub edit: bool,
    /// Show Settings (desktop without the PC client: "Open folder…" is there).
    pub settings: bool,
    pub refresh_items: bool,
    /// Freshly built RuneScape fonts to install.
    pub fonts: Option<RsFonts>,
    /// "Refresh menus" was pressed.
    pub refresh_menus: bool,
    /// The Display switches were changed.
    pub labels: Option<LabelSettings>,
    /// Toasts to show (a save, a restore or a copy finished).
    pub toasts: Vec<Toast>,
}

/// The start's reopening of the account opened live last.
#[derive(Default)]
struct StartReopen {
    /// The account opened live last (also in an earlier run): the start opens it again.
    last: Option<AccountId>,
    /// The start's account read is still to come: it opens `last`.
    due: bool,
    /// Why the start opened nothing ("… is no longer here"), until something is opened.
    note: Option<String>,
}

/// A session "Remove from list" closed: the account, and its session's files.
#[derive(Debug, Clone)]
struct Closed {
    account: AccountId,
    source: SaveTarget,
    layout: Layout,
}

/// The Undo of "Remove from list", one step at a time: the remove closed a session, its
/// toast's Undo puts the account back, then the session opens again once the accounts
/// are read again. Each remove notes what it closed (maybe nothing), so its Undo never
/// opens what an earlier one closed.
#[derive(Debug, Default)]
enum RemoveUndo {
    #[default]
    Idle,
    /// The last remove closed this session: its toast's Undo opens it again.
    Closed(Closed),
    /// The Undo is putting its account back (the job runs, or the retention confirm asks).
    PuttingBack(Closed),
    /// Its account is back: the session opens once the accounts are read again.
    Reopen(Closed),
}

impl RemoveUndo {
    /// The session to open again now that its account is back, if one is due (the state
    /// is left as it is otherwise).
    fn take_reopen(&mut self) -> Option<Closed> {
        match std::mem::take(self) {
            RemoveUndo::Reopen(c) => Some(c),
            other => {
                *self = other;
                None
            }
        }
    }
}

/// The one job slot, and the quiet disk read beside it.
#[derive(Default)]
struct JobSlot {
    /// The running job and its busy label ("Saving…").
    job: Option<(String, Receiver<Job>)>,
    /// The quiet disk read on coming back (see [`AccountsScreen::check_disk`]): beside
    /// `job`, not counted as busy (no strip; Save stays ready). Any job that starts drops
    /// it.
    quiet: Option<Receiver<Job>>,
}

/// What waits for no job to run and no dialog of this screen to be open (see `poll`).
#[derive(Default)]
struct Deferred {
    /// The app came back to the foreground meanwhile: the disk check follows.
    disk_check: bool,
    /// A toast's button pressed meanwhile: done then.
    toast: Option<ToastAction>,
}

/// The Results log: the last runs, newest first.
#[derive(Default)]
struct Results {
    runs: Vec<Run>,
    /// A run just finished: scroll its result into view.
    scroll: bool,
}

impl Results {
    /// Adds `run` as the newest (the oldest beyond [`LOG_LEN`] go); `scroll` brings it into
    /// view.
    fn push(&mut self, run: Run, scroll: bool) {
        self.runs.insert(0, run);
        self.runs.truncate(LOG_LEN);
        self.scroll |= scroll;
    }
}

/// The dialogs of Accounts and Settings, open while set: what a job found to ask about,
/// or what a button opened.
#[derive(Default)]
struct Prompts {
    copy: Option<CopyDialog>,
    delete: Option<DeleteDialog>,
    backups: Option<BackupsDialog>,
    confirm: Option<Confirm>,
    /// The "Force close Old School RuneScape?" dialog is open (phone).
    force_close: bool,
    /// The start-up question about a draft, while it is asked.
    draft: Option<DraftAsk>,
    /// The confirm before a smaller N deletes backups.
    retention: Option<RetentionAsk>,
}

impl Prompts {
    /// Whether one of them is open.
    fn open(&self) -> bool {
        self.copy.is_some()
            || self.delete.is_some()
            || self.backups.is_some()
            || self.confirm.is_some()
            || self.force_close
            || self.draft.is_some()
            || self.retention.is_some()
    }
}

pub struct AccountsScreen {
    fs: FsMaker,
    /// The sync folder (holds `current/` and `osrs_backups/`), desktop only.
    #[cfg(not(target_os = "android"))]
    pub sync_dir: Option<PathBuf>,
    /// Said when the picked folder was inside the sync folder and its parent was used.
    #[cfg(not(target_os = "android"))]
    sync_dir_note: Option<String>,
    /// Used instead of opening the folder dialog (UI tests).
    #[cfg(all(test, not(target_os = "android")))]
    picked_for_test: Option<PathBuf>,
    /// The accounts, and what the last account read found.
    accounts: Accounts,
    /// Read the names again when the running job is done (a restore).
    names_next: bool,
    /// Used instead of the platform's layout (the UI tests' in-memory folders).
    #[cfg(test)]
    layout_override: Option<Layout>,
    jobs: JobSlot,
    results: Results,
    /// The dialogs open (or due), which questions and answers are asked in.
    prompts: Prompts,
    error: Option<String>,
    /// Where "Refresh fonts" saves the built fonts.
    fonts_dir: PathBuf,
    /// Failed toasts not handed to the app yet (see `poll`).
    toasts: Vec<Toast>,
    /// For each source saved, the revision of its session the last save of it went
    /// through for (see `saved_since`).
    saved_at: Vec<(SaveTarget, u64)>,
    /// Show the phone's controls (game profiles, root): on Android, and in
    /// desktop tests of the phone layout.
    phone: bool,
    /// The draft of unsaved edits.
    drafts: Arc<Keeper>,
    /// The drafts still to ask about, after the one asked about (`prompts.draft`), oldest
    /// first.
    draft_queue: VecDeque<Stored>,
    /// "Keep backups" as last read (`None`: not read, or no sync folder).
    keep: Option<Keep>,
    /// "Keep backups" being changed, when it differs from `keep`.
    keep_edit: Option<KeepEdit>,
    /// The folder to open once the start-up question is answered (desktop).
    #[cfg_attr(target_os = "android", allow(dead_code))]
    start_dir: Option<PathBuf>,
    /// The start's reopening of the account opened live last.
    reopen: StartReopen,
    /// The Undo of the last "Remove from list".
    remove_undo: RemoveUndo,
    /// What waits for no job to run and no dialog to be open.
    due: Deferred,
}

/// A folder, e.g. "current/u0-1/": relative to `base` (the sync folder) when it is
/// under it, else the full path.
fn describe_folder(dir: &Path, base: Option<&Path>) -> String {
    match base {
        Some(b) if dir.starts_with(b) && dir != b => format!("{}/", rel_to(b, dir)),
        _ => dir.display().to_string(),
    }
}

/// Adds the failed line `text` to `run`'s report.
fn fail_in(run: &mut Run, text: String) {
    if let Ok(rep) = &mut run.result {
        rep.fail(text);
    }
}

/// A run that failed without a report of its own (the job panicked or vanished).
/// `label` is the job's busy label, e.g. "Saving…".
fn failed_run(label: &str, text: String) -> Run {
    let mut report = Report::default();
    report.fail(text);
    let title = label.trim_end_matches('…').to_string();
    Run { title, at: stamp(), base: PathBuf::new(), result: Ok(report) }
}

/// When a run finished, as Results shows it: local time.
fn stamp() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

/// `w`'s files read again from disk.
fn reread(fs: &dyn Fs, w: &Workspace) -> Box<Workspace> {
    Box::new(Workspace { session: Session::load(fs, &w.layout, w.session.source.clone()), layout: w.layout.clone() })
}

/// Saves `w`, and reads it back from disk if every write succeeded (an old backup that
/// retention could not delete afterwards is a failed line, not a failed save). Then its
/// edits are on disk, so their draft goes (here, so it goes even if the app never sees
/// the result). `at` is the instant it runs at (its backups are named by it). A save that
/// failed on some files gives the bytes of those it did write, by kind.
fn save_run(fs: &dyn Fs, w: &Workspace, title: String, drafts: &Keeper, at: chrono::DateTime<chrono::Utc>) -> SaveRun {
    let result = w.session.save(fs, &w.layout, at).map_err(Refusal::from);
    let (reloaded, written) = match &result {
        Ok(r) if r.op_failures() == 0 => {
            drafts.saved(&w.session.source, w.session.revision());
            (Some(reread(fs, w)), Vec::new())
        }
        Ok(r) => {
            let kinds = written_kinds(r, &w.session.source, &w.layout);
            let files = w.session.encode().unwrap_or_default();
            (None, files.into_iter().filter(|(k, _)| kinds.contains(k)).collect())
        }
        Err(_) => (None, Vec::new()),
    };
    SaveRun { run: Run { title, at: stamp(), base: w.layout.sync_dir.clone(), result }, reloaded, written }
}

/// What [`save_run`] did: its run, the session read back (every write succeeded), and the
/// files written by a save that failed on others.
struct SaveRun {
    run: Run,
    reloaded: Option<Box<Workspace>>,
    written: Vec<(FileKind, Vec<u8>)>,
}

/// The kinds `rep`, a save's report, says it wrote to `source`'s own files.
fn written_kinds(rep: &Report, source: &SaveTarget, l: &Layout) -> Vec<FileKind> {
    rep.lines
        .iter()
        .filter(|x| wrote_line_to(x, source, l))
        .filter_map(|x| match &x.subject {
            Some(Subject::Copied { to, .. } | Subject::Created { to, .. }) => FileKind::ALL.into_iter().find(|k| k.file_name() == to.name()),
            _ => None,
        })
        .collect()
}

/// The backups a save made of the game files it wrote over (its restore point): each
/// backup line just before a write to the game.
fn game_backups(rep: &Report) -> Vec<PathBuf> {
    rep.lines
        .windows(2)
        .filter_map(|w| match (&w[0].subject, &w[1].subject) {
            (Some(Subject::Backup(p) | Subject::BackupThere(p)), Some(Subject::Copied { to: End::Game { .. }, .. })) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

/// Runs a copy: refused while the game runs; `from`'s copy refreshed from its game files
/// (`pull_account`), and only if that went through, pushed to `to` (the PC client's
/// accounts for a PC source). One report for both steps; a refusal or a failure of the
/// first stops it there.
fn sync_op(fs: &dyn Fs, l: &Layout, op: SyncOp) -> Result<Report, Refused> {
    let SyncOp::Copy { from, to } = op;
    // Without root the steps say so themselves.
    if let Err(Refused::GameRunning) = osrs_sync::check_closed(fs) {
        return Err(Refused::GameRunning);
    }
    let at = now();
    let mut rep = osrs_sync::pull_account(fs, l, &from, at)?;
    if rep.op_failures() > 0 {
        return Ok(rep);
    }
    let src = PushSource::From(from.clone());
    let pushed = if from.place == Place::Pc { osrs_sync::push_pc(fs, l, &src, &to, at) } else { osrs_sync::push(fs, l, &src, &to, at) }?;
    rep.lines.extend(pushed.lines);
    rep.failures += pushed.failures;
    rep.prune_failures += pushed.prune_failures;
    rep.record_failures += pushed.record_failures;
    Ok(rep)
}

/// The finished "Refresh fonts" run: one line per built face, or the error.
fn fonts_job(dir: PathBuf, result: Result<Vec<(Face, Vec<u8>)>, fonts::RefreshError>) -> Job {
    let mut report = Report::default();
    match &result {
        Ok(built) => {
            for (face, ttf) in built {
                let text = format!("Built {}.ttf ({} KB)", face.file_stem(), ttf.len().div_ceil(1024));
                report.ok(text);
            }
        }
        Err(e) => {
            report.fail(e.message.clone());
            let after = if e.kept {
                "The current fonts are kept; Refresh fonts tries again."
            } else {
                "Some font files were already replaced; the fonts in use are unchanged until a restart. Refresh again."
            };
            report.ok(after);
        }
    }
    Job::Fonts(Run { title: "Refresh fonts".into(), at: stamp(), base: dir, result: Ok(report) }, result.ok())
}

/// A [`widgets::button`], enabled only if `enabled`: whether it was clicked.
pub(crate) fn button_if(ui: &mut egui::Ui, enabled: bool, text: &str) -> bool {
    ui.add_enabled(enabled, |ui: &mut egui::Ui| widgets::button(ui, text)).clicked()
}

/// [`button_if`] with a fuller accessible name than its text.
fn named_button_if(ui: &mut egui::Ui, enabled: bool, text: &str, name: &str) -> bool {
    ui.add_enabled(enabled, |ui: &mut egui::Ui| widgets::button_named(ui, text, name)).clicked()
}

/// Space between sections.
const GAP: f32 = theme::SPACE_S;
/// The widest the cards' column gets beside the details (Expanded).
const CARDS_W: f32 = 560.0;

impl AccountsScreen {
    pub fn new(
        fs: FsMaker,
        #[cfg_attr(target_os = "android", allow(unused_variables))] sync_dir: Option<PathBuf>,
        fonts_dir: PathBuf,
        drafts: Arc<Keeper>,
        last_account: Option<AccountId>,
    ) -> AccountsScreen {
        AccountsScreen {
            fs,
            #[cfg(not(target_os = "android"))]
            sync_dir,
            #[cfg(not(target_os = "android"))]
            sync_dir_note: None,
            #[cfg(all(test, not(target_os = "android")))]
            picked_for_test: None,
            accounts: Accounts::default(),
            names_next: true,
            #[cfg(test)]
            layout_override: None,
            jobs: JobSlot::default(),
            results: Results::default(),
            prompts: Prompts::default(),
            error: None,
            toasts: Vec::new(),
            saved_at: Vec::new(),
            fonts_dir,
            phone: cfg!(target_os = "android"),
            drafts,
            draft_queue: VecDeque::new(),
            keep: None,
            keep_edit: None,
            start_dir: None,
            reopen: StartReopen { last: last_account, ..StartReopen::default() },
            remove_undo: RemoveUndo::Idle,
            due: Deferred::default(),
        }
    }

    /// The layout for copies, backups and status, if one is known.
    fn layout(&self) -> Option<Layout> {
        #[cfg(test)]
        if let Some(l) = &self.layout_override {
            return Some(l.clone());
        }
        // The phone's controls (Android, or its layout in desktop tests).
        if self.phone {
            return Some(Layout::android_default());
        }
        #[cfg(not(target_os = "android"))]
        let l = self.sync_dir.clone().map(Layout::windows_default);
        #[cfg(target_os = "android")]
        let l = None;
        l
    }

    /// The layout for copies and opening, asking for the desktop sync folder if it isn't
    /// chosen yet; `None` (and said so) if there still is none.
    fn sync_layout(&mut self) -> Option<Layout> {
        #[cfg(not(target_os = "android"))]
        if self.layout().is_none() {
            self.ask_sync_dir();
        }
        self.known_layout()
    }

    /// [`Self::layout`], or `None` and said so.
    fn known_layout(&mut self) -> Option<Layout> {
        let l = self.layout();
        if l.is_none() {
            self.error = Some("Choose the Backups folder first.".into());
        }
        l
    }

    /// The account only, "Test Main · Personal" (its game files, or its old copy in
    /// `current/`), or a folder's path (relative to the sync folder when `rel`).
    fn describe(&self, t: &SaveTarget, l: &Layout, rel: bool) -> String {
        match t {
            SaveTarget::Game(a) => self.accounts.label(a),
            SaveTarget::Folder { dir, .. } => {
                match self.accounts.all().iter().find(|a| t.is_current_of(l, a)) {
                    Some(a) => self.accounts.label(a),
                    None => describe_folder(dir, rel.then_some(l.sync_dir.as_path())),
                }
            }
        }
    }

    pub fn busy(&self) -> bool {
        self.jobs.job.is_some()
    }

    /// What the running job says it is doing ("Copying…"), if one runs: the job strip
    /// and the desktop's held close show it.
    pub fn job_label_any(&self) -> Option<&str> {
        self.jobs.job.as_ref().map(|(label, _)| label.as_str())
    }

    /// The open session as the session bar names it ("Test Main · Personal"), or "No
    /// account open".
    pub(crate) fn open_label(&self, ws: &Option<Workspace>) -> String {
        match ws {
            Some(w) => self.describe(&w.session.source, &w.layout, false),
            None => "No account open".into(),
        }
    }

    /// Why Save can't run now, if it can't: nothing to save, a job running, or an edit
    /// that can't be written (said by kind: the text itself may be private). A file not
    /// understood doesn't stop it: it is simply not written.
    pub(crate) fn save_blocker(&self, ws: &Option<Workspace>) -> Option<String> {
        let Some(w) = ws.as_ref().filter(|w| w.session.changes() > 0) else {
            return Some("Nothing to save".into());
        };
        if let Some(job) = self.job_label_any() {
            return Some(format!("Busy: {job}"));
        }
        match w.session.encode() {
            Err(e) => Some(format!("Can't save: {}", session::error_kind(&e))),
            Ok(_) => None,
        }
    }

    /// Save (the session bar, Ctrl+S, a toast's Retry): saves the open session with no
    /// confirm (each file is backed up first), once [`Self::check_disk`] found no file the
    /// game changed that also has edits (else it asks). Does nothing when
    /// [`Self::save_blocker`] says why not.
    pub(crate) fn save_now(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>) {
        if self.save_blocker(ws).is_none() {
            self.check_disk(ctx, ws, true);
        }
    }

    /// The account opened live last, which the next start opens again.
    pub(crate) fn last_account(&self) -> Option<&AccountId> {
        self.reopen.last.as_ref()
    }

    /// Reads the open session's files again in a job, to find those the game changed
    /// since they were read (see `Job::DiskChecked`). Changed files without edits are
    /// read again quietly, and a toast says so. Changed files with edits are left alone;
    /// `before_save`, each is merged with the game's version (the user's edits over the
    /// game's other changes, and a toast says so) unless both changed the same thing or
    /// it can't be merged: the conflict dialog asks about those. The save follows. While a
    /// job runs or a dialog of this screen is open, a check that isn't for a save waits for
    /// that to end. That check (coming back) is quiet: it runs beside the job slot, so
    /// nothing shows it and Save stays ready; any job that starts drops it (a save checks
    /// for itself).
    pub(crate) fn check_disk(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>, before_save: bool) {
        self.check_disk_for(ctx, ws, if before_save { Check::Save(None) } else { Check::Return });
    }

    /// [`Self::check_disk`], for a save that `Check::Save` may say what follows of.
    fn check_disk_for(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, check: Check) {
        let Some(mut w) = ws.clone() else { return };
        // A check for coming back waits for a running job, and for a dialog of this screen
        // (its answer starts a job of its own).
        let wait = match check {
            Check::Return => !self.idle(),
            Check::Save(_) => self.busy(),
        };
        if wait {
            self.due.disk_check |= matches!(check, Check::Return);
            return;
        }
        let quiet = matches!(check, Check::Return);
        let read = move |fs: &dyn Fs| {
            let revision = w.session.revision();
            let dirty = w.session.dirty();
            let (edited, reloaded): (Vec<FileKind>, Vec<FileKind>) =
                w.session.changed_on_disk(fs, &w.layout).into_iter().partition(|k| dirty.contains(k));
            if !reloaded.is_empty() {
                w.session.reload_kinds(fs, &w.layout, &reloaded);
            }
            let (mut merged, mut conflicts) = (Vec::new(), Vec::new());
            for kind in edited {
                if quiet {
                    conflicts.push(Conflict { kind, clashes: None, gone: false });
                    continue;
                }
                // A merge with clashes is only tried here: the session takes it once
                // "Keep my edits" is the answer, so Cancel leaves the edits as they were.
                match Conflict::merge(&w.session, fs, &w.layout, kind, None) {
                    Ok(s) => {
                        w.session = s;
                        merged.push(kind);
                    }
                    Err(c) => conflicts.push(c),
                }
            }
            Job::DiskChecked { ws: Box::new(w), revision, reloaded, merged, conflicts, check }
        };
        if quiet {
            self.jobs.quiet = Some(self.spawn_job(ctx, "Checking the game's files…", read));
        } else {
            self.start(ctx, "Saving…", read);
        }
    }

    /// The conflict dialog about the first file of `resolve`: the game changed it, and it
    /// has unsaved edits (listed by area); what both changed, and what each answer does.
    fn conflict_confirm(&mut self, ws: &Option<Workspace>, resolve: Resolve) {
        let (Some(w), Some(Conflict { kind, clashes, gone })) = (ws.as_ref(), resolve.left.first()) else { return };
        let kind = *kind;
        let mut lines = vec!["Your unsaved edits in it:".to_string()];
        lines.extend(w.session.changes_by_area().into_iter().filter(|(a, _)| a.file() == kind).map(|(a, n)| format!("  {}: {n}", a.label())));
        match clashes {
            Some(clashes) => {
                lines.push("You both changed:".into());
                lines.extend(clashes.iter().map(|c| format!("  {c}")));
                lines.push("Keep my edits: yours of these are saved, with the game's other changes.".into());
            }
            None if *gone => {
                lines.push("The game's file is gone: it was deleted since you opened it.".into());
                lines.push("Keep my edits: your whole file is saved again.".into());
            }
            None => {
                lines.push("The game's version can't be read to merge with yours.".into());
                lines.push("Keep my edits: your whole file is saved; the game's version goes into a backup.".into());
            }
        }
        lines.push("Use the game's: your edits to this file are dropped.".into());
        self.prompts.confirm = Some(Confirm {
            title: format!("The game changed {} since you opened it", kind.file_name()),
            lines,
            folded: Vec::new(),
            button: "Keep my edits",
            action: Action::Conflict { keep: true, resolve: resolve.clone() },
            alt: Some(("Use the game's", Action::Conflict { keep: false, resolve })),
            can_confirm: true,
            danger: false,
            red_alt: true,
        });
    }

    /// The conflict dialog was answered for the first file of `resolve`: the next one is
    /// asked about; after the last, in a job, the files answered "Use the game's" are read
    /// again and those answered "Keep my edits" are merged with the game's version (the
    /// user's taken where both changed; one that can't be merged is saved whole), and the
    /// save runs if edits remain.
    fn resolve_conflict(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, keep: bool, mut resolve: Resolve) {
        let c = resolve.left.remove(0);
        match (keep, c.clashes) {
            (false, _) => resolve.use_game.push(c.kind),
            (true, Some(clashes)) => resolve.keep.push((c.kind, clashes)),
            (true, None) => {}
        }
        if !resolve.left.is_empty() {
            self.conflict_confirm(ws, resolve);
            return;
        }
        if resolve.use_game.is_empty() && resolve.keep.is_empty() {
            self.save_then(ctx, ws, resolve.then);
            return;
        }
        let Some(mut w) = ws.clone() else { return };
        let (use_game, keep, check) = (resolve.use_game, resolve.keep, Check::Save(resolve.then));
        self.start(ctx, "Saving…", move |fs| {
            let revision = w.session.revision();
            w.session.reload_kinds(fs, &w.layout, &use_game);
            // Read again since it was asked about: if the game has written it since, so
            // that what clashes (or whether it can be merged) is not what was asked, it is
            // asked about again; the save waits for that.
            let mut conflicts = Vec::new();
            for (k, asked) in keep {
                match Conflict::merge(&w.session, fs, &w.layout, k, Some(&asked)) {
                    Ok(s) => w.session = s,
                    Err(c) => conflicts.push(c),
                }
            }
            Job::DiskChecked { ws: Box::new(w), revision, reloaded: Vec::new(), merged: Vec::new(), conflicts, check }
        });
    }

    /// "The game changed preferences2.dat too. Your edits are kept; …": `kinds`, merged
    /// with the game's version before a save.
    fn merged_toast(kinds: &[FileKind]) -> Toast {
        let names: Vec<&str> = kinds.iter().map(|k| k.file_name()).collect();
        let shown = match names.split_last() {
            Some((last, [])) => last.to_string(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
            None => String::new(),
        };
        Toast::new(format!("The game changed {shown} too. Your edits are kept; the game's other changes are kept as well."), ToastKind::Ok, Vec::new())
    }

    /// Saves the open session once its disk check has passed, then goes on with `then`
    /// ("Save first"). With no edits left (the user chose the game's files) nothing is
    /// saved, and `then` goes on at once; a plain Save does nothing then.
    fn save_then(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, then: Option<Then>) {
        if ws.as_ref().is_none_or(|w| w.session.changes() == 0) {
            if let Some(t) = then {
                self.go_on(ctx, ws, t);
            }
            return;
        }
        match then {
            Some(Then::Copy(op)) => self.start_save_then_copy(ctx, ws, op),
            then if then.is_some() || self.save_blocker(ws).is_none() => self.start_save(ctx, ws, then),
            _ => {}
        }
    }

    /// What "Save first" was for, once the save went through (or there was nothing to save).
    fn go_on(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, then: Then) {
        match then {
            Then::Restore(a, set) => self.start_restore(ctx, ws, a, set),
            Then::CheckCopy(d) => self.check_copy(ctx, d),
            Then::Open(target, layout) => self.run(ctx, ws, Action::Open(target, layout)),
            Then::Copy(op) => self.run(ctx, ws, Action::Sync(op)),
        }
    }

    /// "Reloaded bank tags and ground items: the game changed them": the areas of `kinds`.
    fn reloaded_toast(kinds: &[FileKind]) -> Toast {
        let areas: Vec<String> = session::Area::ALL.into_iter().filter(|a| kinds.contains(&a.file())).map(|a| a.label().to_lowercase()).collect();
        let shown = match areas.split_last() {
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
            None => String::new(),
        };
        Toast::new(format!("Reloaded {shown}: the game changed them"), ToastKind::Ok, Vec::new())
    }

    /// The change sheet's Discard: asks first (a danger confirm), if there are changes
    /// and nothing runs.
    pub(crate) fn ask_discard(&mut self, ws: &Option<Workspace>) {
        if let (None, Some(w)) = (&self.jobs.job, ws) {
            let w = w.clone();
            self.discard_confirm(&w);
        }
    }

    /// A toast's Restore: finds `backups`, the save's own backups of the game files it
    /// wrote over, and asks to restore them (see `ask_restore_to_game`).
    fn restore_save(&mut self, ctx: &egui::Context, a: AccountId, backups: Vec<PathBuf>) {
        let Some(l) = self.known_layout() else { return };
        let label = format!("Reading the backups of {}…", self.accounts.label(&a));
        self.start(ctx, &label, move |fs| {
            let sets = osrs_sync::list_backups(fs, &l, &a);
            Job::SaveBackupListed { account: a, backups, sets }
        });
    }

    /// A toast's button: done now if nothing runs and no dialog is open, else kept and done
    /// once that is so (see `poll`), so a tap while the read after a save runs is not lost.
    pub(crate) fn toast_action(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>, action: ToastAction) {
        if !self.idle() {
            self.due.toast = Some(action);
            return;
        }
        match action {
            ToastAction::RestoreSave { account, backups } => self.restore_save(ctx, account, backups),
            ToastAction::ForceClose => self.prompts.force_close = true,
            ToastAction::RetrySave => self.save_now(ctx, ws),
            ToastAction::ShowResults => self.show_results(),
            ToastAction::PutBack(a) => {
                // Undo: the session the remove closed opens again (Bring back doesn't).
                self.remove_undo = match std::mem::take(&mut self.remove_undo) {
                    RemoveUndo::Closed(c) if c.account == a => RemoveUndo::PuttingBack(c),
                    _ => RemoveUndo::Idle,
                };
                self.start_removal(ctx, ws, a, false, None)
            }
            // The open session's: the app does it.
            ToastAction::Undo(..) => {}
        }
    }

    /// Whether a save of `source` went through since its session was at `revision`: an
    /// edit made then is saved, and is not undone. Another source's save doesn't count.
    pub(crate) fn saved_since(&self, source: &SaveTarget, revision: u64) -> bool {
        self.saved_at.iter().any(|(s, saved)| s == source && *saved >= revision)
    }

    /// Scrolls Results into view the next time this screen is shown (a toast's Details).
    pub(crate) fn show_results(&mut self) {
        self.results.scroll = true;
    }

    /// The toast for a finished save of `source` made `at`: what it saved (with the
    /// backup's time, and for a game folder a Restore of that backup), or why it failed.
    fn save_toast(&self, run: &Run, source: &SaveTarget, at: chrono::DateTime<chrono::Utc>) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast::new(text, ToastKind::Failed, actions);
        let rep = match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => {
                let mut actions = vec![("Retry", ToastAction::RetrySave)];
                // Only the phone can stop the game (root).
                if self.phone {
                    actions.insert(0, ("Force close", ToastAction::ForceClose));
                }
                return failed("Not saved: the game is running".into(), actions);
            }
            Err(r) => return failed(refusal_line(r, &label), vec![("Details", ToastAction::ShowResults)]),
            Ok(rep) => rep,
        };
        if rep.op_failures() > 0 {
            let first = rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default();
            return failed(first, vec![("Details", ToastAction::ShowResults)]);
        }
        let backed_up = rep.lines.iter().any(|l| matches!(l.subject, Some(Subject::Backup(_) | Subject::BackupThere(_))));
        let saved = match source {
            SaveTarget::Game(_) => "Saved to the game",
            SaveTarget::Folder { .. } => "Saved",
        };
        let (text, actions) = match (backed_up, source) {
            (false, _) => (saved.to_string(), Vec::new()),
            (true, s) => {
                let hhmm = chrono::DateTime::<chrono::Local>::from(at).format("%H:%M");
                // Restore puts back what the game had: the save's own backups of it.
                let backups = game_backups(rep);
                let actions = match s {
                    SaveTarget::Game(a) if !backups.is_empty() => vec![("Restore", ToastAction::RestoreSave { account: a.clone(), backups })],
                    _ => Vec::new(),
                };
                (format!("{saved} · backup {hhmm}"), actions)
            }
        };
        Toast::new(text, ToastKind::Ok, actions)
    }

    /// The start: the drafts of unsaved edits are asked about one after another before
    /// anything else (each source is read first, to tell whether it changed or is gone);
    /// then `start_dir` (desktop: a folder from the command line) is opened, and the
    /// accounts read.
    pub fn begin(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, start_dir: Option<PathBuf>) {
        self.start_dir = start_dir;
        self.draft_queue = self.drafts.load().into();
        self.next_draft(ctx, ws);
    }

    /// Starts reading the source of the next draft to ask about; with none left, goes on
    /// with the start.
    fn next_draft(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        match self.draft_queue.pop_front() {
            Some(stored) => {
                let stored = Box::new(stored);
                self.start(ctx, "Checking the unsaved edits…", move |fs| {
                    let d = &stored.draft;
                    let ws = Box::new(Workspace { session: Session::load(fs, &d.layout, d.restore_target()), layout: d.layout.clone() });
                    Job::DraftChecked { stored, ws }
                });
            }
            None => self.after_draft(ctx, ws),
        }
    }

    /// What the start does once there is no draft question (left): open the start
    /// folder, and read the accounts.
    #[cfg_attr(target_os = "android", allow(unused_variables))]
    fn after_draft(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        #[cfg(not(target_os = "android"))]
        if let Some(dir) = self.start_dir.take() {
            self.open_folder(ctx, ws, &dir);
        }
        // The account read opens the last account, if nothing else is open by then.
        self.reopen.due = true;
        if !self.busy() {
            self.refresh_accounts(ctx);
        }
    }

    /// How a draft of `w` names its source: its account ("Test Main · Personal"), or the
    /// folder's path.
    pub fn draft_title(&self, w: &Workspace) -> String {
        self.describe(&w.session.source, &w.layout, false)
    }

    /// How the start-up question names a draft's source: its account, as the accounts
    /// read name it, or (before they are read) by the name the draft was written with;
    /// else the folder's path. An older version's "… game folder" or "… copy" is not
    /// repeated.
    pub(crate) fn draft_name(&self, d: &drafts::Draft) -> String {
        let Some(a) = d.account() else { return d.shown.clone() };
        if self.accounts.labels.contains_key(&a) {
            return self.accounts.label(&a);
        }
        let short = d.shown.split_once(" · ").map_or_else(|| self.accounts.short(&a), |(name, _)| name.to_string());
        format!("{short} · {}", place_label(a.place))
    }

    /// Runs `f` as this screen's one job. Only when none runs: a job started over another
    /// would drop that one's result. It drops the quiet disk read, if one runs.
    fn start(&mut self, ctx: &egui::Context, label: &str, f: impl FnOnce(&dyn Fs) -> Job + Send + 'static) {
        debug_assert!(self.jobs.job.is_none(), "a job started over {:?}", self.jobs.job.as_ref().map(|j| &j.0));
        self.error = None;
        #[cfg(not(target_os = "android"))]
        {
            self.sync_dir_note = None;
        }
        let rx = self.spawn_job(ctx, label, f);
        self.set_job(label, rx);
    }

    /// Fills the one job slot with `rx`, labelled `label`, dropping the quiet disk read:
    /// any job that starts, Save included, runs its own check.
    fn set_job(&mut self, label: &str, rx: Receiver<Job>) {
        self.jobs.quiet = None;
        self.jobs.job = Some((label.to_string(), rx));
    }

    /// Runs `f` on a thread with this screen's files, counted as a running file operation;
    /// a panic is a failed run titled `label`.
    fn spawn_job(&self, ctx: &egui::Context, label: &str, f: impl FnOnce(&dyn Fs) -> Job + Send + 'static) -> Receiver<Job> {
        let maker = self.fs.clone();
        let title = label.to_string();
        let on_panic = move |m: String| Job::Ran(failed_run(&title, format!("Stopped with an error: {m}")), None);
        let running = Running::start();
        let job = move || {
            let _running = running;
            f(maker.make().as_ref())
        };
        spawn(&Repaint::of(ctx), job, on_panic)
    }

    /// Finds the accounts again and reads their files; the names stay as last read.
    #[cfg(test)]
    pub fn refresh_status(&mut self, ctx: &egui::Context) {
        self.read_accounts(ctx, false, false);
    }

    /// Finds the accounts again, reads their files and their names (start-up, the
    /// Refresh button).
    pub fn refresh_accounts(&mut self, ctx: &egui::Context) {
        self.read_accounts(ctx, true, false);
    }

    /// "Check again": asks for root again, then reads the accounts and their names.
    fn check_root_again(&mut self, ctx: &egui::Context) {
        self.read_accounts(ctx, true, true);
    }

    fn read_accounts(&mut self, ctx: &egui::Context, names: bool, recheck_root: bool) {
        // The game folders don't need the sync folder, so desktop works before it is set;
        // only the copies in it do.
        let l = self.layout();
        let has_sync_dir = l.is_some();
        let l = l.unwrap_or_else(|| Layout::windows_default(PathBuf::new()));
        self.names_next &= !names;
        let phone = self.phone;
        let label = if names { "Reading accounts…" } else { "Reading status…" };
        self.start(ctx, label, move |fs| {
            if recheck_root {
                fs.recheck_root();
            }
            if !fs.root_ok() {
                return Job::Status(StatusData {
                    found: Vec::new(),
                    rows: Vec::new(),
                    copies: Vec::new(),
                    backups: Vec::new(),
                    last_backup: Vec::new(),
                    removed: Vec::new(),
                    removed_found: Vec::new(),
                    names: None,
                    root: false,
                    keep: None,
                    problems: Vec::new(),
                    running: false,
                    pc_client: true,
                });
            }
            // Removed accounts are left out of every list, and read again with them.
            let mut problems = Vec::new();
            let removed_set = if has_sync_dir {
                removed::try_read(fs, &l).unwrap_or_else(|e| {
                    // Shown, and every account is listed meanwhile; Copy refuses to run.
                    problems.push(removed::unread(&e));
                    Default::default()
                })
            } else {
                Default::default()
            };
            let kept = |v: Vec<AccountId>| -> Vec<AccountId> { v.into_iter().filter(|a| !removed_set.contains(a)).collect() };
            let d = osrs_sync::discover(fs, &l);
            problems.extend(d.failed.iter().filter(|(p, _)| p.is_phone() == phone).map(|(p, e)| format!("Could not read the accounts on {}: {e}", place_label(*p))));
            let discovered: Vec<AccountId> = d.accounts.into_iter().filter(|a| a.place.is_phone() == phone).collect();
            let removed_found = discovered.iter().filter(|a| removed_set.contains(a)).cloned().collect();
            let found = kept(discovered);
            let rows = osrs_sync::status_for(fs, &l, &found);
            let copies = if has_sync_dir { kept(osrs_sync::accounts_with_copies(fs, &l)) } else { Vec::new() };
            let backups = if has_sync_dir { kept(osrs_sync::accounts_with_backups(fs, &l)) } else { Vec::new() };
            let last_backup = backups.iter().filter_map(|a| Some((a.clone(), osrs_sync::list_backups(fs, &l, a).first()?.at))).collect();
            let mut removed: Vec<AccountId> = removed_set.iter().cloned().collect();
            removed.sort_by(|a, b| a.order_key().cmp(&b.order_key()));
            let names = names.then(|| {
                let mut all = found.clone();
                for a in copies.iter().chain(&backups).chain(&removed) {
                    if !all.contains(a) {
                        all.push(a.clone());
                    }
                }
                osrs_sync::read_names(fs, &l, &all)
            });
            let keep = has_sync_dir.then(|| retention::read(fs, &l));
            let running = matches!(fs.game_running(), Ok(true));
            let pc_client = l.pc_users.as_deref().is_some_and(|p| !matches!(fs.is_dir(p), Ok(false)));
            Job::Status(StatusData { found, rows, copies, backups, last_backup, removed, removed_found, names, root: true, keep, problems, running, pc_client })
        });
    }

    /// Downloads and builds the RuneScape fonts, then saves them. A failure is shown in
    /// Results and leaves the saved and installed fonts as they were.
    pub(crate) fn refresh_fonts(&mut self, ctx: &egui::Context) {
        let dir = self.fonts_dir.clone();
        self.start(ctx, "Downloading the RuneScape fonts…", move |_fs| {
            fonts_job(dir.clone(), fonts::refresh(&dir, osrs_fonts::fetch_fonts))
        });
    }

    /// Adds a finished run from elsewhere in the app (the game menus) to Results;
    /// `scroll` brings it into view.
    pub fn add_result(&mut self, title: &str, report: Report, scroll: bool) {
        self.results.push(Run { title: title.into(), at: stamp(), base: PathBuf::new(), result: Ok(report) }, scroll);
    }

    /// Opens `target`. If `ws` has unsaved changes, asks first: "Save first" (then open),
    /// "Discard and open" (red) or Cancel.
    pub fn request_open(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, target: SaveTarget, layout: Layout) {
        let dirty = ws.as_ref().map(|w| w.session.dirty()).unwrap_or_default();
        if dirty.is_empty() {
            self.run(ctx, ws, Action::Open(target, layout));
        } else {
            let w = ws.as_ref().unwrap();
            let shown = self.describe(&w.session.source, &w.layout, true);
            let mut lines = vec![format!("Unsaved changes in {shown}:")];
            lines.extend(dirty.iter().map(|k| format!("  {}", k.file_name())));
            lines.push(format!("Opening {} discards them unless you save first.", self.describe(&target, &layout, true)));
            self.prompts.confirm = Some(Confirm {
                title: format!("{shown} has unsaved edits"),
                lines,
                folded: Vec::new(),
                button: "Save first",
                action: Action::SaveThenOpen(target.clone(), layout.clone()),
                alt: Some(("Discard and open", Action::Open(target, layout))),
                can_confirm: true,
                danger: false,
                red_alt: true,
            });
        }
    }

    fn run(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, action: Action) {
        match action {
            Action::Open(target, layout) => {
                let shown = self.describe(&target, &layout, true);
                self.start_open(ctx, ws, target, layout, &format!("Opening {shown}…"), format!("Open {shown}"), true);
            }
            // Needs the workspace itself: `confirm_dialog` does it.
            Action::Discard => {}
            Action::Restore { account, set } => self.start_restore(ctx, ws, account, set),
            // "Save first": the save checks the game's files first, as Save does.
            Action::SaveThenRestore { account, set } => self.check_disk_for(ctx, ws, Check::Save(Some(Then::Restore(account, set)))),
            Action::SaveThenCheckCopy(d) => self.check_disk_for(ctx, ws, Check::Save(Some(Then::CheckCopy(d)))),
            Action::SaveThenOpen(target, layout) => self.check_disk_for(ctx, ws, Check::Save(Some(Then::Open(target, layout)))),
            Action::SaveThen(next) => self.check_disk_for(ctx, ws, Check::Save(Some(Then::Copy(next)))),
            // `confirm_dialog` drops the edits (it has the workspace); then the check.
            Action::DiscardThenCheckCopy(d) => self.check_copy(ctx, d),
            Action::Conflict { keep, resolve } => self.resolve_conflict(ctx, ws, keep, resolve),
            Action::Sync(op) => {
                let Some(l) = self.known_layout() else { return };
                let (label, title, n) = self.op_titles(&op);
                // A copy writes the source's copy and the targets' game folders: the open
                // session's files may be among them.
                let open = OpenAtStart::of(ws);
                self.start(ctx, label, move |fs| {
                    let result = sync_op(fs, &l, op).map_err(Refusal::from);
                    let reread = open.and_then(|o| o.after(fs, &result));
                    Job::Copied { run: Run { title, at: stamp(), base: l.sync_dir.clone(), result }, reread, n }
                });
            }
        }
    }

    /// "Save and copy": saves the open session, then (only if every write succeeded) runs
    /// the copy `next`, in one job.
    fn start_save_then_copy(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, next: SyncOp) {
        let (Some(w), Some(l)) = (ws.clone(), self.known_layout()) else { return };
        let title = format!("Save to {}", self.describe(&w.session.source, &w.layout, true));
        let (_, next_title, n) = self.op_titles(&next);
        let drafts = self.drafts.clone();
        self.start(ctx, "Saving, then copying…", move |fs| {
            let (revision, source, at) = (w.session.revision(), w.session.source.clone(), now());
            let SaveRun { mut run, reloaded, written } = save_run(fs, &w, title, &drafts, at);
            if reloaded.is_none() {
                run.title.push_str("; nothing copied");
                return Job::Saved(Saved { run, reloaded: None, copied: None, revision, source, at, then: None, written });
            }
            let result = sync_op(fs, &l, next).map_err(Refusal::from);
            // The copy may write the saved session's files.
            let rewritten = result.as_ref().is_ok_and(|r| wrote_to(r, &w.session.source, &w.layout));
            let reloaded = if rewritten { Some(reread(fs, &w)) } else { reloaded };
            let copied = Run { title: next_title, at: stamp(), base: l.sync_dir.clone(), result };
            Job::Saved(Saved { run, reloaded, copied: Some((copied, n)), revision, source, at, then: None, written: Vec::new() })
        });
    }

    /// Saves the open session in a job; with `then`, "Save first": that follows if the
    /// save went through.
    fn start_save(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, then: Option<Then>) {
        let Some(w) = ws.clone() else { return };
        let title = format!("Save to {}", self.describe(&w.session.source, &w.layout, true));
        let drafts = self.drafts.clone();
        self.start(ctx, "Saving…", move |fs| {
            let at = now();
            let SaveRun { run, reloaded, written } = save_run(fs, &w, title, &drafts, at);
            let source = w.session.source.clone();
            Job::Saved(Saved { run, reloaded, copied: None, revision: w.session.revision(), source, at, then, written })
        });
    }

    /// Reads `target` in a job (`label` while it runs). It replaces the open session
    /// only if that has not been edited since (else Results says so, under `title`).
    /// `edit`: an open the user asked for, after which the app shows its swaps; a re-read
    /// (Discard's) leaves the screen as it is.
    #[allow(clippy::too_many_arguments)]
    fn start_open(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, target: SaveTarget, layout: Layout, label: &str, title: String, edit: bool) {
        let revision = ws.as_ref().map(|w| w.session.revision());
        self.start(ctx, label, move |fs| {
            let ws = Box::new(Workspace { session: Session::load(fs, &layout, target), layout });
            Job::Opened { ws, revision, title, edit }
        });
    }

    /// The busy label, the Results title and the number of targets of a copy: "Copy
    /// Test Main · Personal to 3 accounts".
    fn op_titles(&self, op: &SyncOp) -> (&'static str, String, usize) {
        let SyncOp::Copy { from, to } = op;
        let n = to.len();
        let s = if n == 1 { "" } else { "s" };
        ("Copying…", format!("Copy {} to {n} account{s}", self.accounts.label(from)), n)
    }

    /// "Copy settings…" on `from`'s row: the Copy dialog, with the other accounts on this
    /// device as targets, none ticked.
    pub(crate) fn open_copy(&mut self, from: AccountId) {
        let targets = self.accounts.found.iter().filter(|a| **a != from).map(|a| (a.clone(), false)).collect();
        self.prompts.copy = Some(CopyDialog { from, targets });
    }

    /// Next in the Copy dialog: first checks that the game is closed (a running game is a
    /// toast, and nothing else happens); see `Job::CopyClosed`.
    fn check_copy_closed(&mut self, ctx: &egui::Context, d: CopyDialog) {
        if self.sync_layout().is_none() {
            return;
        }
        self.start(ctx, CHECKING_CLOSED, move |fs| Job::CopyClosed { closed: osrs_sync::check_closed(fs), dialog: d });
    }

    /// The game is closed: if a target is open with unsaved edits, asks to save or discard
    /// them first; else goes on to the change check.
    fn ask_copy_target(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, d: CopyDialog) {
        let open = ws.as_ref().filter(|w| !w.session.dirty().is_empty() && d.ticked().iter().any(|t| Self::is_game_of(w, t)));
        let Some(w) = open else {
            self.check_copy(ctx, d);
            return;
        };
        let shown = self.describe(&w.session.source, &w.layout, true);
        self.prompts.confirm = Some(Confirm {
            title: format!("{shown} has unsaved edits"),
            lines: vec!["Copying replaces its files. Save first writes your edits to the game (its backup keeps them); Discard drops them.".into()],
            folded: Vec::new(),
            button: "Save first",
            action: Action::SaveThenCheckCopy(d.clone()),
            alt: Some(("Discard", Action::DiscardThenCheckCopy(d))),
            can_confirm: true,
            danger: false,
            red_alt: true,
        });
    }

    /// Whether `w` is `a`'s game folder (as an account, or opened as a folder).
    fn is_game_of(w: &Workspace, a: &AccountId) -> bool {
        match &w.session.source {
            SaveTarget::Game(g) => g == a,
            SaveTarget::Folder { dir, .. } => a.base(&w.layout).as_deref() == Some(dir.as_path()),
        }
    }

    /// Whether `a`'s game folder is open (live). An old copy of it in `current/` is not:
    /// its card opens the game folder.
    fn live_for(ws: &Option<Workspace>, a: &AccountId) -> bool {
        ws.as_ref().is_some_and(|w| Self::is_game_of(w, a))
    }

    /// Checks which game files the copy would replace although they changed since the
    /// last copy, then shows the confirm.
    fn check_copy(&mut self, ctx: &egui::Context, d: CopyDialog) {
        let Some(l) = self.known_layout() else { return };
        let to = d.ticked();
        self.start(ctx, CHECKING, move |fs| {
            // Against the source's game files: what the copy writes (see `sync_op`).
            let found = osrs_sync::copy_conflicts(fs, &l, &d.from, &to);
            Job::CopyChecked { dialog: d, found }
        });
    }

    /// The confirm lines for the files a check `found` couldn't check: "<account>: <file>
    /// could not be checked: <why>".
    fn unchecked_lines(&self, found: &Checked) -> Vec<String> {
        let line = |u: &osrs_sync::Unchecked| format!("{}: {} could not be checked: {}", self.accounts.label(&u.account), u.kind.file_name(), u.why);
        found.unchecked.iter().map(line).collect()
    }

    /// The confirm of a copy: the game files it replaces although they changed since the
    /// last copy, and those that could not be checked (`found`), first; the files, folded.
    /// When the source is open with unsaved edits, it says they are not included, and
    /// offers to save them first ("Save and copy").
    fn copy_confirm(&mut self, d: CopyDialog, ws: &Option<Workspace>, found: &Checked) {
        let to = d.ticked();
        let from = self.accounts.label(&d.from);
        let names: Vec<String> = to.iter().map(|t| self.accounts.label(t)).collect();
        let title = format!("Copy {from} to {}?", names.join(", "));
        let mut lines: Vec<String> = found
            .conflicts
            .iter()
            .map(|c| format!("{}: {} changed in the game since the last copy; copying replaces those changes", self.accounts.label(&c.account), c.kind.file_name()))
            .collect();
        lines.extend(self.unchecked_lines(found));
        let unsaved = ws.as_ref().filter(|w| !w.session.dirty().is_empty() && Self::is_game_of(w, &d.from));
        let unsaved = unsaved.map(|w| self.describe(&w.session.source, &w.layout, true));
        if let Some(open) = &unsaved {
            lines.push(format!("Unsaved changes in {open} are not included."));
        }
        lines.push(BACKS_UP.into());
        let folded = names.iter().flat_map(|t| FileKind::ALL.map(|k| format!("{from} -> {t}: {}", k.file_name()))).collect();
        let op = SyncOp::Copy { from: d.from, to };
        let (button, action, alt) = match unsaved {
            Some(_) => ("Save and copy", Action::SaveThen(op.clone()), Some(("Copy without them", Action::Sync(op)))),
            None => ("Copy", Action::Sync(op), None),
        };
        self.prompts.confirm = Some(Confirm { title, lines, folded, button, action, alt, can_confirm: true, danger: false, red_alt: false });
    }

    /// A toast's Force close, on the phone only (it stops the game through root).
    fn force_close_action(&self) -> Vec<(&'static str, ToastAction)> {
        if self.phone { vec![("Force close", ToastAction::ForceClose)] } else { Vec::new() }
    }

    /// The toast when Copy's Next finds the game running.
    fn close_game_toast(&self) -> Toast {
        Toast::new("Close the game first".into(), ToastKind::Failed, self.force_close_action())
    }

    /// The toast for a finished copy to `n` accounts.
    fn copy_toast(&self, run: &Run, n: usize) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast::new(text, ToastKind::Failed, actions);
        match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => failed("Not copied: the game is running".into(), self.force_close_action()),
            Err(r) => failed(refusal_line(r, &label), vec![("Details", ToastAction::ShowResults)]),
            Ok(rep) if rep.op_failures() > 0 => {
                let first = rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default();
                failed(first, vec![("Details", ToastAction::ShowResults)])
            }
            Ok(_) => {
                let s = if n == 1 { "" } else { "s" };
                Toast::new(format!("Copied to {n} account{s}"), ToastKind::Ok, Vec::new())
            }
        }
    }

    /// "Delete Test Main · Personal": the Results title of a delete.
    fn delete_title(&self, a: &AccountId) -> String {
        format!("Delete {}", self.accounts.label(a))
    }

    /// The open session if it is `a`'s: its game folder, or its copy in `current/`.
    fn open_for<'w>(ws: &'w Option<Workspace>, a: &AccountId) -> Option<&'w Workspace> {
        ws.as_ref().filter(|w| match &w.session.source {
            SaveTarget::Game(g) => g == a,
            t @ SaveTarget::Folder { .. } => t.is_current_of(&w.layout, a),
        })
    }

    /// The layout a delete uses. It needs only the game folders, not the sync
    /// folder, so on the desktop it works before that folder is chosen (as reading the
    /// accounts does); there is always one.
    fn delete_layout(&self) -> Layout {
        self.layout().unwrap_or_else(|| Layout::windows_default(PathBuf::new()))
    }

    /// Shows in Results that deleting `a`'s folders was refused.
    fn refuse_delete(&mut self, a: &AccountId, why: Refusal) {
        self.refuse(self.delete_title(a), why);
    }

    /// Shows in Results that the run `title` was refused, and says so in a toast (Results
    /// is in Settings, not where the button was).
    fn refuse(&mut self, title: String, why: Refusal) {
        let base = self.delete_layout().sync_dir;
        self.finish_run(Run { title, at: stamp(), base, result: Err(why) });
    }

    /// A Failed toast for `run` (with Details) if it was refused or something in it failed;
    /// for the runs that have no toast of their own.
    fn toast_failure(&mut self, run: &Run) {
        let label = |a: &AccountId| self.accounts.label(a);
        let text = match &run.result {
            Err(r) => refusal_line(r, &label),
            Ok(rep) if rep.op_failures() > 0 => rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default(),
            Ok(_) => return,
        };
        let mut actions = match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => self.force_close_action(),
            _ => Vec::new(),
        };
        actions.push(("Details", ToastAction::ShowResults));
        self.toasts.push(Toast::new(text, ToastKind::Failed, actions));
    }

    /// "Backups…": lists `a`'s backup sets afresh, then opens the Backups list.
    fn ask_backups(&mut self, ctx: &egui::Context, a: AccountId) {
        let Some(l) = self.known_layout() else { return };
        let dir = l.backup_dir_for(&a);
        let folder = if self.phone { format!("{}/", dir.to_string_lossy().replace('\\', "/")) } else { format!("{}/", dir.display()) };
        let label = format!("Reading the backups of {}…", self.accounts.label(&a));
        self.start(ctx, &label, move |fs| {
            let sets = dialogs::collapse_same_state(fs, osrs_sync::list_backups(fs, &l, &a));
            Job::BackupsListed { account: a, folder, sets }
        });
    }

    /// Restores `set` into `a`'s game files, in a job (see `osrs_sync::restore_to_game`:
    /// only the set's kinds are written, the game's files backed up first; refused while
    /// the game runs). The open session of `a` is read
    /// again afterwards, unless it was edited meanwhile; its unsaved edits, if it had
    /// any (the confirm asked), are discarded with it.
    fn start_restore(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, a: AccountId, set: BackupSet) {
        let title = format!("Restore {}", self.accounts.label(&a));
        let (at, open) = (set_time(&set), Self::open_for(ws, &a));
        let revision = open.map(|w| w.session.revision()).unwrap_or_default();
        let reload = open.map(|w| (w.session.source.clone(), w.layout.clone()));
        let Some(l) = self.known_layout() else { return };
        // The name may come from the restored preferences2.dat.
        self.names_next = true;
        self.start(ctx, "Restoring…", move |fs| {
            let result = osrs_sync::restore_to_game(fs, &l, &a, &set, now()).map_err(Refusal::from);
            // Read again only once the restore went through: one that failed keeps the
            // edits the user expected it to replace.
            let went_through = result.as_ref().is_ok_and(|r| r.op_failures() == 0);
            let reloaded = reload.filter(|_| went_through).map(|(t, wl)| Box::new(Workspace { session: Session::load(fs, &wl, t), layout: wl }));
            let run = Run { title, at: stamp(), base: l.sync_dir.clone(), result };
            Job::Restored { run, account: a, at, reloaded, revision }
        });
    }

    /// The toast for a finished restore of `name`'s backup of `at`.
    fn restore_toast(&self, run: &Run, name: &str, at: &str) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast::new(text, ToastKind::Failed, actions);
        match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => {
                // Only the phone can stop the game (root).
                let actions = if self.phone { vec![("Force close", ToastAction::ForceClose)] } else { Vec::new() };
                failed("Not restored: the game is running".into(), actions)
            }
            Err(r) => failed(refusal_line(r, &label), vec![("Details", ToastAction::ShowResults)]),
            Ok(rep) if rep.op_failures() > 0 => {
                let first = rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default();
                failed(first, vec![("Details", ToastAction::ShowResults)])
            }
            Ok(_) => Toast::new(format!("Restored {name} from {at}"), ToastKind::Ok, Vec::new()),
        }
    }

    /// Refuses the delete in Results if `a` is open with unsaved changes; true if so.
    fn refuse_if_unsaved(&mut self, ws: &Option<Workspace>, a: &AccountId) -> bool {
        let dirty = Self::open_for(ws, a).is_some_and(|w| !w.session.dirty().is_empty());
        if dirty {
            self.refuse_delete(a, Refusal::Unsaved(self.accounts.label(a)));
        }
        dirty
    }

    /// Deletes `a`'s folders in a job, then its line in `removed-accounts.txt` (osrs-sync
    /// refuses while the game runs if the game folder is part of it, and for an account or
    /// path that isn't right). Every outcome is shown in Results; the accounts and the
    /// removed ones are read again afterwards, so a deleted account leaves every list and
    /// the Copy dialog at once. Only `parts`, the folders the dialog showed, are deleted.
    fn start_delete(&mut self, ctx: &egui::Context, a: AccountId, parts: DeleteParts) {
        let l = self.delete_layout();
        let title = self.delete_title(&a);
        self.names_next = false;
        self.start(ctx, "Deleting…", move |fs| {
            let result = osrs_sync::delete_account(fs, &l, &a, parts).map_err(Refusal::from);
            Job::Deleted(Run { title, at: stamp(), base: l.sync_dir.clone(), result }, a)
        });
    }

    /// "Delete…": refused while `a` is open with unsaved changes; else finds afresh (not
    /// from the account list, which may be out of date) what a delete would remove
    /// (osrs-sync's `delete_plan`: its game folder on this side, its copy in `current/`,
    /// its backups and its removed line), lists their files, then opens the delete dialog.
    fn ask_delete(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, a: AccountId) {
        if self.refuse_if_unsaved(ws, &a) {
            return;
        }
        let l = self.delete_layout();
        let phone = self.phone;
        // Phone paths read with `/` (the game folder's always; the sync folder's on the
        // phone side, which the desktop's tests of the phone layout show too).
        let (game_slash, copy_slash) = (a.place.is_phone(), self.phone);
        let label = format!("Reading {}…", self.accounts.label(&a));
        self.start(ctx, &label, move |fs| {
            let part = |dir: PathBuf, slash: bool| {
                let path = if slash { dir.to_string_lossy().replace('\\', "/") } else { dir.display().to_string() };
                // One listing, strict: an entry that can't be checked fails it.
                let files = fs
                    .list_entries(&dir)
                    .map(|mut entries| {
                        entries.sort_by(|x, y| x.name.cmp(&y.name));
                        entries.into_iter().map(|e| if e.kind == EntryKind::Dir { format!("{}/", e.name) } else { e.name }).collect()
                    })
                    .map_err(|e| e.to_string());
                DeletePart { path, files, summary: None }
            };
            let plan = osrs_sync::delete_plan(fs, &l, &a, phone).map(|p| {
                let listed = [
                    p.game.clone().map(|d| part(d, game_slash)),
                    p.copy.clone().map(|d| part(d, copy_slash)),
                    p.backups.clone().map(|d| backups_part(part(d, copy_slash), &a)),
                ];
                (p, listed)
            });
            Job::DeleteAsk { account: a, plan }
        });
    }

    /// Refuses removing `a` in Results if it is open with unsaved changes; true if so.
    fn refuse_remove_if_unsaved(&mut self, ws: &Option<Workspace>, a: &AccountId) -> bool {
        let dirty = Self::open_for(ws, a).is_some_and(|w| !w.session.dirty().is_empty());
        if dirty {
            let name = self.accounts.label(a);
            self.refuse(format!("Remove {name}"), Refusal::UnsavedRemove(name));
        }
        dirty
    }

    /// Removes `a` from the app (`remove`) or brings it back, in a job
    /// (`osrs_sync::removed::{remove, bring_back}`): only `removed-accounts.txt` in the
    /// sync folder is written (through root on the phone). Every outcome is shown in
    /// Results and the accounts are read again; a clean open session on a removed account
    /// is closed (see `poll`).
    ///
    /// Bringing one back under Custom may ask first: the retention confirm
    /// (`RetentionAsk` with `back`), and only its "Delete old backups" brings it back,
    /// with `confirmed` the backups it listed. Cancel leaves it removed.
    fn start_removal(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, a: AccountId, remove: bool, confirmed: Option<Vec<PathBuf>>) {
        if remove && self.refuse_remove_if_unsaved(ws, &a) {
            return;
        }
        let Some(l) = self.sync_layout() else { return };
        let name = self.accounts.label(&a);
        let (verb, busy) = if remove { ("Remove", "Removing…") } else { ("Bring back", "Bringing back…") };
        let title = format!("{verb} {name}");
        self.names_next = false;
        self.start(ctx, busy, move |fs| {
            let run = |report: Report| Run { title, at: stamp(), base: l.sync_dir.clone(), result: Ok(report) };
            if remove {
                let report = removed::remove(fs, &l, &a);
                let now_removed = report.op_failures() == 0;
                return Job::Removed(run(report), a, now_removed);
            }
            match removed::bring_back(fs, &l, &a, confirmed.as_deref()) {
                BringBack::Ask { keep, doomed } => Job::RetentionAsk { keep, doomed, back: Some(a) },
                BringBack::Done(report) => Job::Removed(run(report), a, false),
            }
        });
    }

    fn discard_confirm(&mut self, w: &Workspace) {
        let s = &w.session;
        let lines = s.dirty().iter().map(|k| k.file_name().to_string()).collect();
        self.prompts.confirm = Some(Confirm {
            title: format!("Discard unsaved changes to {}?", self.describe(&s.source, &w.layout, true)),
            lines,
            folded: Vec::new(),
            button: "Discard",
            action: Action::Discard,
            alt: None,
            can_confirm: true,
            danger: true,
            red_alt: false,
        });
    }

    /// Takes in the finished job, if there is one (else the quiet disk read's result), and
    /// hands it to its handler. Most jobs change files, so the accounts are read again
    /// after them; the handlers of those that don't (or that go on with another job) say
    /// so.
    fn poll_job(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>, out: &mut Outcome) {
        let job = match self.jobs.job.as_ref().map(|(_, rx)| rx.try_recv()) {
            Some(Ok(job)) => job,
            // The thread ended without sending: never leave the screen busy.
            Some(Err(TryRecvError::Disconnected)) => {
                let label = &self.jobs.job.as_ref().unwrap().0;
                Job::Ran(failed_run(label, "Stopped without a result.".into()), None)
            }
            Some(Err(TryRecvError::Empty)) => return,
            None => return self.poll_quiet(ctx, ws, out),
        };
        self.jobs.job = None;
        let refresh = match job {
            Job::Status(data) => self.on_status(ctx, ws, data),
            Job::Ran(run, reread) => self.on_ran(ws, out, run, reread),
            Job::Copied { run, reread, n } => self.on_copied(ws, out, run, reread, n),
            Job::Deleted(run, a) => self.on_deleted(ws, out, run, a),
            Job::Saved(saved) => self.on_saved(ctx, ws, out, saved),
            Job::Opened { ws: new, revision, title, edit } => self.on_opened(ws, out, *new, revision, title, edit),
            Job::Fonts(run, built) => self.on_fonts(out, run, built),
            Job::BackupsListed { account, folder, sets } => {
                self.prompts.backups = Some(BackupsDialog::new(account, folder, sets));
                false
            }
            Job::Restored { run, account, at, reloaded, revision } => self.on_restored(ws, out, run, account, at, reloaded, revision),
            Job::SaveBackupListed { account, backups, sets } => self.on_save_backup_listed(ws, out, account, backups, sets),
            Job::Removed(run, a, removed) => self.on_removed(ws, out, run, a, removed),
            Job::RetentionAsk { keep, doomed, back } => {
                self.prompts.retention = Some(RetentionAsk { keep, doomed, back });
                false
            }
            Job::CopyClosed { dialog, closed } => {
                match closed {
                    Err(Refused::GameRunning) => out.toasts.push(self.close_game_toast()),
                    // Without root the run itself writes nothing and says so.
                    _ => self.ask_copy_target(ctx, ws, dialog),
                }
                false
            }
            Job::CopyChecked { dialog, found } => self.on_copy_checked(ws, dialog, found),
            Job::DraftChecked { stored, ws: read } => {
                let found = drafts::check(&stored.draft, &read.session);
                self.prompts.draft = Some(DraftAsk { stored, ws: read, found });
                // The accounts are read once the question is answered.
                false
            }
            job @ Job::DiskChecked { .. } => {
                self.disk_checked(ctx, ws, out, job);
                false
            }
            Job::DeleteAsk { account, plan } => self.on_delete_ask(account, plan),
        };
        if refresh {
            let names = std::mem::take(&mut self.names_next);
            self.read_accounts(ctx, names, false);
        }
    }

    /// A finished run that has no toast of its own: in Results, scrolled into view, and a
    /// Failed toast if it was refused or something in it failed.
    fn finish_run(&mut self, run: Run) {
        self.toast_failure(&run);
        self.results.push(run, true);
    }

    /// A finished run that says how it went in a toast of its own (`toast`; Details
    /// brings Results into view): in Results, not scrolled to.
    fn finish_run_toasted(&mut self, out: &mut Outcome, run: Run, toast: Toast) {
        out.toasts.push(toast);
        self.results.push(run, false);
    }

    /// What an account read found (`Job::Status`); the start's reopen, and a remove's
    /// Undo's, follow it.
    fn on_status(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>, data: StatusData) -> bool {
        let root = data.root;
        self.apply_status(data);
        if std::mem::take(&mut self.reopen.due) {
            self.reopen_last(ctx, ws, root);
        }
        if let Some(c) = self.remove_undo.take_reopen() {
            if ws.is_none() && self.accounts.all().contains(&c.account) {
                self.run(ctx, ws, Action::Open(c.source, c.layout));
            }
        }
        false
    }

    /// Takes in what an account read found. Every field is named, so a new one can't be
    /// left out.
    fn apply_status(&mut self, data: StatusData) {
        let StatusData { found, rows, copies, backups, last_backup, removed, removed_found, names, root, keep, problems, running, pc_client } = data;
        self.accounts.no_root = !root;
        self.accounts.game_running = running;
        self.accounts.pc_client = pc_client;
        self.keep = keep;
        self.accounts.status = rows;
        self.accounts.found = found;
        self.accounts.copies = copies;
        self.accounts.backups = backups;
        self.accounts.last_backup = last_backup.into_iter().collect();
        self.accounts.removed = removed;
        self.accounts.removed_found = removed_found;
        self.accounts.problems = problems;
        if let Some(names) = names {
            self.accounts.names = names.into_iter().collect();
        }
        self.accounts.read = true;
        self.accounts.relabel();
    }

    /// A run (`Job::Ran`), and the open session read again if it wrote its files.
    fn on_ran(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, mut run: Run, reread: Option<Reread>) -> bool {
        if let Some(r) = reread {
            self.apply_reread(ws, out, &mut run, r);
        }
        self.finish_run(run);
        true
    }

    /// A copy to `n` accounts: it says how it went in a toast (Details brings Results into
    /// view).
    fn on_copied(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, mut run: Run, reread: Option<Reread>, n: usize) -> bool {
        if let Some(r) = reread {
            self.apply_reread(ws, out, &mut run, r);
        }
        let toast = self.copy_toast(&run, n);
        self.finish_run_toasted(out, run, toast);
        true
    }

    /// A delete of `a`'s folders: the open session is closed if its folder is gone.
    fn on_deleted(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, run: Run, a: AccountId) -> bool {
        // Which of its folders are gone.
        let (game, copy) = run
            .result
            .as_ref()
            .ok()
            .and_then(|r| r.lines.iter().find_map(|l| match &l.subject {
                Some(Subject::Deleted { account, game, copy, .. }) if *account == a => Some((*game, *copy)),
                _ => None,
            }))
            .unwrap_or_default();
        // The open session's folder is gone: close it, unless it was edited
        // meanwhile (on another screen), which keeps the edits.
        let close = Self::open_for(ws, &a).is_some_and(|w| {
            let gone = match &w.session.source {
                SaveTarget::Game(_) => game,
                SaveTarget::Folder { .. } => copy,
            };
            gone && w.session.dirty().is_empty()
        });
        if close {
            *ws = None;
            out.opened = true;
        }
        self.finish_run(run);
        true
    }

    /// A finished save (and the copy after it, "Save and copy"); "Save first" goes on with
    /// what it was for.
    fn on_saved(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>, out: &mut Outcome, saved: Saved) -> bool {
        let Saved { mut run, reloaded, copied, revision, source, at, then, written } = saved;
        let then = then.filter(|_| reloaded.is_some());
        out.toasts.push(self.save_toast(&run, &source, at));
        // A save that failed on some files: those it wrote are what is on disk now,
        // so the next check doesn't take them for the game's changes.
        if let Some(w) = ws.as_mut().filter(|w| w.session.source == source) {
            for (kind, bytes) in written {
                w.session.note_written(kind, bytes);
            }
        }
        if let Some(new) = reloaded {
            self.saved_at.retain(|(s, _)| *s != source);
            self.saved_at.push((source.clone(), revision));
            match ws.as_mut() {
                // Edited while it saved (on another screen): the edits stay, and
                // only the files edited since the snapshot are still unsaved.
                Some(w) if w.session.revision() != revision => {
                    w.session.adopt_saved(&new.session);
                    if !w.session.dirty().is_empty() {
                        // Its draft holds the hashes of the files before the save.
                        self.drafts.refresh();
                        let text = format!("{}: {EDITED_WHILE_SAVING}", self.describe(&w.session.source, &w.layout, true));
                        if let Ok(rep) = &mut run.result {
                            rep.ok(text);
                        }
                    }
                }
                _ => {
                    if let Some(note) = self.replace(ws, *new, out) {
                        fail_in(&mut run, note);
                    }
                }
            }
        }
        // "Save first": what it was for follows a save that went through, unless the
        // session was edited again meanwhile (those edits are not asked about); then
        // a toast and Results say it didn't.
        let edited = ws.as_ref().is_some_and(|w| !w.session.dirty().is_empty());
        let next = match then {
            Some(t) if edited => {
                let text = format!("{}: edits were made while saving", t.not_done());
                if let Ok(rep) = &mut run.result {
                    rep.ok(text.clone());
                }
                out.toasts.push(Toast::new(text, ToastKind::Failed, Vec::new()));
                None
            }
            t => t,
        };
        self.results.push(run, false);
        // A save says how it went in a toast, and so does the copy after it.
        if let Some((c, n)) = copied {
            let toast = self.copy_toast(&c, n);
            self.finish_run_toasted(out, c, toast);
        }
        match next {
            Some(next) => {
                self.go_on(ctx, ws, next);
                false
            }
            None => true,
        }
    }

    /// A session read (`Job::Opened`): it replaces the open session unless that was edited
    /// meanwhile.
    #[allow(clippy::too_many_arguments)]
    fn on_opened(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, new: Workspace, revision: Option<u64>, title: String, edit: bool) -> bool {
        match ws.as_ref() {
            // Edited while it was read (on another screen): the edits stay.
            Some(w) if Some(w.session.revision()) != revision => {
                let name = self.describe(&w.session.source, &w.layout, true);
                self.refuse(title, Refusal::EditedMeanwhile(name));
            }
            _ => {
                // Unsaved edits it replaces were discarded (the user confirmed it):
                // their draft goes, once they are really gone.
                let dropped = ws.as_ref().filter(|w| !w.session.dirty().is_empty()).map(|w| (w.session.source.clone(), w.session.revision()));
                let note = self.replace(ws, new, out);
                if let (None, Some((source, revision))) = (&note, dropped) {
                    self.drafts.discarded(&source, revision);
                }
                out.edit |= edit && note.is_none();
                if note.is_none() {
                    self.reopen.note = None;
                    if let Some(SaveTarget::Game(a)) = ws.as_ref().map(|w| &w.session.source) {
                        self.reopen.last = Some(a.clone());
                    }
                }
                if let Some(note) = note {
                    let mut report = Report::default();
                    report.fail(note);
                    let base = self.delete_layout().sync_dir;
                    self.finish_run(Run { title, at: stamp(), base, result: Ok(report) });
                }
            }
        }
        true
    }

    /// "Refresh fonts": its run, and the fonts to install if they were built.
    fn on_fonts(&mut self, out: &mut Outcome, run: Run, built: Option<Vec<(Face, Vec<u8>)>>) -> bool {
        self.finish_run(run);
        out.fonts = built.map(fonts::to_rs_fonts);
        false
    }

    /// A restore of `a`'s backup of `at`: the open session of `a` is read again if it is
    /// still at `revision`, as it was when the restore began.
    #[allow(clippy::too_many_arguments)]
    fn on_restored(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, mut run: Run, a: AccountId, at: String, reloaded: Option<Box<Workspace>>, revision: u64) -> bool {
        let toast = self.restore_toast(&run, &self.accounts.label(&a), &at);
        // Read again only if it is still that session, as it was when the restore began.
        let open = Self::open_for(ws, &a);
        match reloaded {
            Some(w) if open.is_some_and(|o| o.session.revision() == revision && o.session.source == w.session.source) => {
                let source = w.session.source.clone();
                match self.replace(ws, *w, out) {
                    // Unsaved edits it replaced were discarded (the confirm asked).
                    None => self.drafts.discarded(&source, revision),
                    Some(note) => fail_in(&mut run, note),
                }
            }
            // Edited while the restore ran: the edits stay, and Results says so.
            Some(_) if open.is_some() => {
                if let Ok(rep) = &mut run.result {
                    let text = format!("{}: {NOT_RELOADED}", self.accounts.label(&a));
                    rep.ok(text);
                }
            }
            _ => {}
        }
        self.finish_run_toasted(out, run, toast);
        true
    }

    /// A save's own backups (`backups`) found among `account`'s sets: the confirm to
    /// restore them, or a toast that they are gone.
    fn on_save_backup_listed(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, account: AccountId, backups: Vec<PathBuf>, sets: Vec<BackupSet>) -> bool {
        // Each backup from whichever set holds it (one "already there" is older than
        // those the save made), as one set named by the newest of them.
        let files: Vec<_> = backups.iter().filter_map(|p| sets.iter().flat_map(|s| &s.files).find(|f| f.1 == *p).cloned()).collect();
        let newest = sets.into_iter().filter(|s| s.files.iter().any(|f| backups.contains(&f.1))).max_by_key(|s| (s.at, s.round));
        let set = newest.filter(|_| files.len() == backups.len()).map(|mut s| {
            s.files = files;
            s.files.sort_by_key(|f| FileKind::ALL.iter().position(|k| *k == f.0));
            s
        });
        match set {
            Some(set) => self.ask_restore_to_game(ws, account, set),
            // Pruned by "Keep backups" since.
            None => out.toasts.push(Toast::new("That backup is no longer kept".into(), ToastKind::Failed, Vec::new())),
        }
        false
    }

    /// Removing `a` from the app (`removed`: it is now removed) or bringing it back.
    fn on_removed(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, run: Run, a: AccountId, removed: bool) -> bool {
        if removed {
            // A clean open session on a removed account is closed; one edited meanwhile
            // keeps its edits. Each remove notes what it closed (maybe nothing), so its
            // Undo never opens what an earlier one closed.
            self.remove_undo = RemoveUndo::Idle;
            if Self::open_for(ws, &a).is_some_and(|w| w.session.dirty().is_empty()) {
                let w = ws.take().expect("open");
                self.remove_undo = RemoveUndo::Closed(Closed { account: a.clone(), source: w.session.source, layout: w.layout });
                out.opened = true;
            }
            // Removed without asking: it can be put back at once.
            let text = format!("Removed {} from the list", self.accounts.label(&a));
            out.toasts.push(Toast::undoable(text, ToastAction::PutBack(a.clone())));
        } else if matches!(self.remove_undo, RemoveUndo::PuttingBack(_)) {
            // Put back by the toast's Undo: the session the remove closed opens again
            // once the read below lists the account. (A plain Bring back leaves what
            // an earlier remove closed to its own Undo.)
            let ok = run.result.as_ref().is_ok_and(|r| r.op_failures() == 0);
            if let RemoveUndo::PuttingBack(c) = std::mem::take(&mut self.remove_undo) {
                if c.account == a && ok {
                    self.remove_undo = RemoveUndo::Reopen(c);
                }
            }
        }
        self.finish_run(run);
        true
    }

    /// The copy's change check (`Job::CopyChecked`): its confirm, or why it can't go on.
    fn on_copy_checked(&mut self, ws: &mut Option<Workspace>, dialog: CopyDialog, found: Result<Checked, Refused>) -> bool {
        // Without root the run itself writes nothing and says so: nothing to warn about.
        match found.or_else(|r| if r == Refused::NoRoot { Ok(Checked::default()) } else { Err(r) }) {
            Ok(f) => self.copy_confirm(dialog, ws, &f),
            Err(r) => {
                let (_, title, _) = self.op_titles(&SyncOp::Copy { to: dialog.ticked(), from: dialog.from });
                self.refuse(title, Refusal::Sync(r));
            }
        }
        false
    }

    /// What deleting `account` would remove: the delete dialog, or why it is refused.
    fn on_delete_ask(&mut self, account: AccountId, plan: Result<(DeletePlan, [Option<DeletePart>; 3]), Refused>) -> bool {
        match plan {
            Err(r) => self.refuse_delete(&account, Refusal::Sync(r)),
            Ok((plan, _)) if plan.is_empty() => {
                let name = self.accounts.label(&account);
                self.refuse_delete(&account, Refusal::NothingToDelete(name));
            }
            Ok((plan, [game, copy, backups])) => {
                let other_side = account.place.is_phone() != self.phone;
                let side = if account.place.is_phone() { "phone" } else { "PC" };
                let elsewhere = (game.is_none() && other_side).then_some(side);
                let (parts, listed) = (plan.parts(), plan.listed);
                self.prompts.delete = Some(DeleteDialog { account, parts, game, copy, backups, listed, elsewhere, understood: false });
            }
        }
        false
    }

    /// The quiet disk read's result, once it is in (only while no job runs: one that
    /// started dropped it). It is applied as any disk check's is, with its revision guard;
    /// a read that failed is only logged (a save checks anyway).
    fn poll_quiet(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>, out: &mut Outcome) {
        let job = match self.jobs.quiet.as_ref().map(Receiver::try_recv) {
            Some(Ok(job)) => job,
            Some(Err(TryRecvError::Disconnected)) => {
                self.jobs.quiet = None;
                log::warn!("the quiet disk check stopped without a result");
                return;
            }
            _ => return,
        };
        self.jobs.quiet = None;
        if matches!(job, Job::DiskChecked { .. }) {
            self.disk_checked(ctx, ws, out, job);
        } else {
            // Its thread panicked (the failed run `spawn_job` makes of it).
            log::warn!("the quiet disk check stopped with an error");
        }
    }

    /// A disk check's result, `Job::DiskChecked` (see [`Self::check_disk`]): its `ws` is
    /// the open session as it was at its `revision`, with the unedited files the game
    /// changed read again.
    fn disk_checked(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>, out: &mut Outcome, job: Job) {
        let Job::DiskChecked { ws: new, revision, reloaded, merged, conflicts, check } = job else { return };
        match (ws.as_ref(), check) {
            (Some(w), check) if w.session.revision() == revision => {
                if let Some(note) = self.replace_kinds(ws, *new, out) {
                    log::warn!("{note}");
                } else {
                    if !reloaded.is_empty() {
                        out.toasts.push(Self::reloaded_toast(&reloaded));
                    }
                    if !merged.is_empty() {
                        out.toasts.push(Self::merged_toast(&merged));
                    }
                }
                match check {
                    Check::Return => {}
                    // Only if edits remain ("Use the game's" may have dropped them all).
                    Check::Save(then) if conflicts.is_empty() => self.save_then(ctx, ws, then),
                    Check::Save(then) => self.conflict_confirm(ws, Resolve { left: conflicts, use_game: Vec::new(), keep: Vec::new(), then }),
                }
            }
            // Edited while it checked (on another screen): a save checks again; a
            // check for coming back is dropped (Save checks anyway).
            (Some(_), check @ Check::Save(_)) => self.check_disk_for(ctx, ws, check),
            _ => {}
        }
    }

    /// Puts `new` in place of the open session. The other screens keep their view state
    /// (an open dialog, typing in progress) when it is the same source and reads the
    /// same; otherwise they start afresh (`out.opened`). A reading of the open source in
    /// which every read failed is not used: the open session stays, and the returned
    /// line says so.
    fn replace(&self, ws: &mut Option<Workspace>, new: Workspace, out: &mut Outcome) -> Option<String> {
        if let Some(w) = ws.as_ref().filter(|w| w.session.source == new.session.source && new.session.nothing_read()) {
            let why = FileKind::ALL.into_iter().find_map(|k| new.session.locked_reason(k)).unwrap_or_default();
            let name = self.describe(&w.session.source, &w.layout, true);
            return Some(format!("{name}: its files could not be read again, so what is open is kept ({why})"));
        }
        let same = ws.as_ref().is_some_and(|w| w.session.same_as(&new.session));
        *ws = Some(new);
        out.opened |= !same;
        None
    }

    /// [`Self::replace`] for `new`, the open session with some of its files read again (a
    /// disk check): only the views of the files that read differently start afresh
    /// (`out.reloaded`), so work in progress on the other screens stays.
    fn replace_kinds(&self, ws: &mut Option<Workspace>, new: Workspace, out: &mut Outcome) -> Option<String> {
        let changed = match ws.as_ref() {
            Some(w) if w.session.source == new.session.source => w.session.kinds_differing(&new.session),
            _ => return self.replace(ws, new, out),
        };
        let note = self.replace(ws, new, &mut Outcome::default());
        if note.is_none() {
            out.reloaded.extend(changed);
        }
        note
    }

    /// After a run wrote files of the open session: it is replaced by them if it has
    /// not been edited since the run started; else its edits stay and `run` says so.
    fn apply_reread(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, run: &mut Run, r: Reread) {
        let Some(w) = ws.as_ref() else { return };
        match r.ws {
            Some(new) if w.session.revision() == r.revision => {
                if let Some(note) = self.replace(ws, *new, out) {
                    fail_in(run, note);
                }
            }
            _ => {
                if let Ok(rep) = &mut run.result {
                    let text = format!("{}: {NOT_RELOADED_RUN}", self.describe(&w.session.source, &w.layout, true));
                    rep.ok(text);
                }
            }
        }
    }

    /// Applies a finished job, if there is one. The app calls this every frame on every
    /// screen, so a job never stays "busy" while another screen is shown.
    pub fn poll(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>) -> Outcome {
        let mut out = Outcome::default();
        self.poll_job(ctx, ws, &mut out);
        if self.idle() {
            if let Some(action) = self.due.toast.take() {
                self.toast_action(ctx, ws, action);
            }
        }
        if self.due.disk_check && self.idle() {
            self.due.disk_check = false;
            self.check_disk(ctx, ws, false);
        }
        out.toasts.append(&mut self.toasts);
        out
    }

    /// The start's account read is done: opens the last account live, if nothing is open
    /// yet, root works and the account is still here; if it is gone, the Accounts home says
    /// so. Without root nothing is opened (the root note says why).
    fn reopen_last(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, root: bool) {
        let Some(a) = self.reopen.last.clone() else { return };
        if ws.is_some() || !root {
            return;
        }
        if !self.accounts.found.contains(&a) {
            self.reopen.note = Some(format!("{} is no longer here, so nothing was opened.", self.accounts.label(&a)));
            return;
        }
        if let Some(l) = self.layout() {
            self.run(ctx, ws, Action::Open(SaveTarget::Game(a), l));
        }
    }

    /// Whether nothing runs and none of this screen's dialogs is open: its buttons work.
    pub(crate) fn idle(&self) -> bool {
        self.jobs.job.is_none() && !self.prompts.open()
    }

    /// Why the last button did nothing, if it didn't (on Accounts and Settings alike).
    pub(crate) fn error_line(&self, ui: &mut egui::Ui) {
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).color(FAIL));
            ui.add_space(GAP);
        }
    }

    /// The Accounts home: the list (see [`Self::list`]) in one readable column; at
    /// Expanded, beside it, the open account's details. `edit` when the open account's own
    /// card was tapped (the app then shows its swaps; nothing is opened again).
    pub fn ui(&mut self, ui: &mut egui::Ui, room: &Room, ws: &mut Option<Workspace>) -> Outcome {
        let idle = self.idle();
        let mut out = Outcome::default();
        let scroll = || egui::ScrollArea::vertical().auto_shrink([false, false]);
        if !room.size.expanded() {
            scroll().show(ui, |ui| layout::readable(ui, layout::READABLE_W, |ui| self.list(ui, ws, idle, &mut out)));
            return out;
        }
        layout::readable(ui, layout::TWO_COLUMN_W, |ui| {
            let cards = egui::Frame::new().inner_margin(egui::Margin { right: theme::SPACE_M as i8, ..Default::default() });
            egui::Panel::left("accounts-cards").exact_size(CARDS_W).resizable(false).frame(cards).show(ui, |ui| {
                scroll().show(ui, |ui| self.list(ui, ws, idle, &mut out));
            });
            let details = egui::Frame::new().inner_margin(egui::Margin { left: theme::SPACE_M as i8, ..Default::default() });
            egui::CentralPanel::default().frame(details).show(ui, |ui| {
                scroll().show(ui, |ui| self.details(ui, ws, idle));
            });
        });
        out
    }

    /// The list: the no-root note, a card per account, Refresh, and the removed accounts,
    /// folded.
    fn list(&mut self, ui: &mut egui::Ui, ws: &mut Option<Workspace>, idle: bool, out: &mut Outcome) {
        let ctx = ui.ctx().clone();
        self.error_line(ui);
        // Only the phone needs root; the desktop never says it is missing.
        if self.phone && self.accounts.no_root {
            if widgets::danger_note(ui, NO_ROOT_NOTE, "Check again", idle) {
                self.check_root_again(&ctx);
            }
            ui.add_space(GAP);
        }
        // A failed read isn't "no accounts": some may be missing below.
        for problem in &self.accounts.problems {
            ui.label(RichText::new(problem).color(FAIL));
        }
        if let Some(note) = &self.reopen.note {
            widgets::muted(ui, note);
            ui.add_space(GAP);
        }
        self.cards(ui, ws, idle, out);
        ui.add_space(GAP);
        if button_if(ui, idle, "Refresh") {
            self.refresh_accounts(&ctx);
        }
        self.removed_section(ui, ws, idle);
    }

    /// The open account's details (Expanded, beside the cards): its short name (the full
    /// one is the chip's), where it is, its status lines and its unsaved changes per area,
    /// then the card's ⋯ actions that act on it as a whole: "Copy settings to accounts…"
    /// and "Backups…" (Remove and Delete stay in ⋯). With nothing open, says how to open
    /// one.
    fn details(&mut self, ui: &mut egui::Ui, ws: &Option<Workspace>, idle: bool) {
        let Some(a) = self.accounts.listed().into_iter().find(|a| Self::live_for(ws, a)) else {
            widgets::muted(ui, "No account open. Tap an account to edit it.");
            return;
        };
        let found = self.accounts.found.contains(&a);
        ui.label(RichText::new(self.accounts.short(&a)).color(theme::HEADING));
        widgets::muted(ui, place_label(a.place));
        if let Some((line, color)) = self.card_status(&a, true, found) {
            ui.label(RichText::new(line).color(color));
        }
        if let Some(&at) = self.accounts.last_backup.get(&a) {
            widgets::muted(ui, last_saved(at, chrono::Utc::now(), &chrono::Local));
        }
        for (area, n) in ws.as_ref().map(|w| w.session.changes_by_area()).unwrap_or_default() {
            ui.label(RichText::new(format!("{}: {n}", area.label())).color(theme::TEXT));
        }
        ui.add_space(GAP);
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            // The same names as the ⋯ entries: the same actions.
            for (m, entry) in self.more_entries(found, self.accounts.backups.contains(&a)) {
                if matches!(m, More::Copy | More::Backups) && button_if(ui, idle, &entry.verb) {
                    picked = Some(m);
                }
            }
        });
        if let Some(m) = picked {
            self.more(ui.ctx(), ws, a, m);
        }
    }

    /// The dialogs of Accounts and Settings: the app draws them on every screen.
    pub fn dialogs(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        self.copy_dialog(ctx);
        self.delete_dialog(ctx, ws);
        self.retention_dialog(ctx);
    }

    /// One card per listed account (by place, so the phone's two profiles each together),
    /// or why there are none. A tapped card opens its account live (the app then shows
    /// its swaps); its ⋯ holds the rarer actions. `out.edit` when the open account's own
    /// card was tapped: it is already open, so only the screen changes. On the desktop
    /// without the PC client it says so and points to "Open folder…" in Settings.
    fn cards(&mut self, ui: &mut egui::Ui, ws: &mut Option<Workspace>, idle: bool, out: &mut Outcome) {
        let ctx = ui.ctx().clone();
        let all = self.accounts.listed();
        if all.is_empty() {
            // The no-root note above already says why none are found.
            if self.phone && self.accounts.no_root {
                return;
            }
            let text = if !self.accounts.read {
                "Reading accounts…"
            } else if !self.accounts.removed_found.is_empty() {
                // This side has accounts, every one removed.
                "All accounts are removed (see Removed accounts)."
            } else if !self.phone && !self.accounts.pc_client {
                widgets::muted(ui, NO_PC_CLIENT);
                out.settings |= widgets::button(ui, "Open Settings").clicked();
                return;
            } else {
                "No accounts found yet: log in to the game once, then Refresh."
            };
            widgets::muted(ui, text);
            return;
        }
        let mut tap = None;
        for (i, a) in all.into_iter().enumerate() {
            if i > 0 {
                ui.add_space(GAP);
            }
            if let Some(t) = self.card(ui, ws, &a, idle) {
                tap = Some((a, t));
            }
        }
        match tap {
            // Already open live (edited or not): nothing to read again, nothing to ask.
            Some((a, CardTap::Open)) if Self::live_for(ws, &a) => out.edit = true,
            Some((a, CardTap::Open)) => {
                if let Some(l) = self.sync_layout() {
                    self.request_open(&ctx, ws, SaveTarget::Game(a), l);
                }
            }
            Some((a, CardTap::More(m))) => self.more(&ctx, ws, a, m),
            None => {}
        }
    }

    /// Does `m` (a ⋯ entry, or its button in the details) for `a`.
    fn more(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, a: AccountId, m: More) {
        match m {
            More::Copy => self.open_copy(a),
            More::Backups => self.ask_backups(ctx, a),
            // Asks nothing (it can be put back): refused only with unsaved edits.
            More::Remove => self.start_removal(ctx, ws, a, true, None),
            More::Delete => self.ask_delete(ctx, ws, a),
        }
    }

    /// `a`'s card: its name, where it is, "editing" (and a gold edge) when it is open, and
    /// a status line when one is due; ⋯ at the right end. Only an account with its game
    /// folder here can be tapped (opened).
    fn card(&self, ui: &mut egui::Ui, ws: &Option<Workspace>, a: &AccountId, idle: bool) -> Option<CardTap> {
        let label = self.accounts.label(a);
        let open = Self::live_for(ws, a);
        let found = self.accounts.found.contains(a);
        let status = self.card_status(a, open, found);
        let saved = self.accounts.last_backup.get(a).map(|&at| last_saved(at, chrono::Utc::now(), &chrono::Local));
        let more = self.more_entries(found, self.accounts.backups.contains(a));
        let mut picked = None;
        let builder = egui::UiBuilder::new().id_salt(("account-card", a.key())).sense(if found { egui::Sense::click() } else { egui::Sense::hover() });
        let card = ui.scope_builder(builder, |ui| {
            let edge = if open { theme::GOLD } else { theme::BORDER };
            egui::Frame::new()
                .fill(theme::PANEL)
                .stroke(egui::Stroke::new(1.0, edge))
                .corner_radius(theme::RADIUS)
                .inner_margin(egui::Margin::symmetric(theme::SPACE_M as i8, theme::SPACE_S as i8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // Text never takes a tap: the card under it does.
                    let text = |ui: &mut egui::Ui, t: RichText| ui.add(egui::Label::new(t).selectable(false).truncate());
                    let row = egui::vec2(ui.available_width(), widgets::min_touch());
                    ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let b = ui.add_enabled(idle, |ui: &mut egui::Ui| widgets::more_button(ui, &format!("More for {label}")));
                        let entries = || more.iter().map(|(_, e)| e.clone()).collect();
                        picked = widgets::more_menu(&b, entries).map(|i| more[i].0);
                        if open {
                            text(ui, RichText::new("editing").color(theme::GOLD_INK));
                            // The same pill as the session bar's, as a marker: the tap is the card's.
                            let changes = ws.as_ref().map_or(0, |w| w.session.changes());
                            if changes > 0 {
                                let pill = ui.add(crate::ui::session_bar::unsaved_pill(true, changes, widgets::min_touch()).sense(egui::Sense::hover()));
                                // Not a second "• n changes" button: the bar's is the one to tap.
                                pill.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("Unsaved: {}", crate::ui::session_bar::change_words(changes))));
                            }
                        }
                        text(ui, RichText::new(place_label(a.place)).color(theme::MUTED));
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            text(ui, RichText::new(self.accounts.short(a)).color(theme::HEADING));
                        });
                    });
                    if let Some((line, color)) = status {
                        ui.add(egui::Label::new(RichText::new(line).color(color)).selectable(false).wrap());
                    }
                    if let Some(line) = saved {
                        ui.add(egui::Label::new(RichText::new(line).small().color(theme::MUTED)).selectable(false).wrap());
                    }
                });
        });
        let card = card.response;
        if found {
            card.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, idle, format!("Open {label}")));
        }
        if let Some(m) = picked {
            return Some(CardTap::More(m));
        }
        (found && idle && card.clicked()).then_some(CardTap::Open)
    }

    /// The ⋯ entries of `a`'s card, with what each does: Copy settings only from an
    /// account with its game folder here; Backups only when it has some; Delete last, in red.
    fn more_entries(&self, found: bool, has_backups: bool) -> Vec<(More, widgets::MenuEntry)> {
        let mut v = Vec::new();
        if found {
            v.push((More::Copy, widgets::MenuEntry::new("Copy settings to accounts…", None)));
        }
        if has_backups {
            v.push((More::Backups, widgets::MenuEntry::new("Backups…", None)));
        }
        v.push((More::Remove, widgets::MenuEntry::new("Remove from list", None)));
        v.push((More::Delete, widgets::MenuEntry::danger("Delete…")));
        v
    }

    /// The line under a card's name, if one is due: no game folder here, the game running
    /// (on the open account's card: saving would be refused), files that couldn't be
    /// checked, or missing ones.
    fn card_status(&self, a: &AccountId, open: bool, found: bool) -> Option<(String, egui::Color32)> {
        if !found {
            let text = if self.accounts.backups_only(a) { "Backups only" } else { "Not found in the game on this device" };
            return Some((text.into(), theme::MUTED));
        }
        if open && self.accounts.game_running {
            return Some(("Game running: close it to save".into(), theme::WARNING));
        }
        let rows: Vec<&StatusRow> = self.accounts.status.iter().filter(|r| r.account == *a).collect();
        if rows.iter().any(|r| r.info.is_err()) {
            return Some(("Files unreadable".into(), FAIL));
        }
        let missing: Vec<&str> = rows.iter().filter(|r| matches!(r.info, Ok(None))).map(|r| file_words(r.kind)).collect();
        (!missing.is_empty()).then(|| (format!("Missing {}", missing.join(", ")), theme::MUTED))
    }

    /// "Removed accounts (N)", folded, at the bottom: each removed account by name with
    /// "Bring back" and "Delete…". Absent when none are removed.
    fn removed_section(&mut self, ui: &mut egui::Ui, ws: &Option<Workspace>, idle: bool) {
        if self.accounts.removed.is_empty() {
            return;
        }
        ui.add_space(GAP);
        let ctx = ui.ctx().clone();
        let (mut back, mut delete) = (None, None);
        let title = format!("Removed accounts ({})", self.accounts.removed.len());
        widgets::panel(ui, None, |ui| {
            widgets::collapsible(ui, "sync-removed", &title, false, |ui| {
                for a in &self.accounts.removed {
                    let label = self.accounts.label(a);
                    ui.add_space(theme::SPACE_XS);
                    ui.label(RichText::new(&label).color(theme::TEXT));
                    ui.horizontal_wrapped(|ui| {
                        if named_button_if(ui, idle, "Bring back", &format!("Bring back {label}")) {
                            back = Some(a.clone());
                        }
                    });
                    if delete_row(ui, idle, &label) {
                        delete = Some(a.clone());
                    }
                }
            });
        });
        if let Some(a) = back {
            self.start_removal(&ctx, ws, a, false, None);
        } else if let Some(a) = delete {
            self.ask_delete(&ctx, ws, a);
        }
    }

    #[cfg(not(target_os = "android"))]
    fn ask_sync_dir(&mut self) -> bool {
        #[cfg(test)]
        let picked = self.picked_for_test.take();
        #[cfg(not(test))]
        let picked = rfd::FileDialog::new()
            .set_title("Choose the Backups folder")
            .pick_folder();
        if let Some(d) = picked {
            // current/ or osrs_backups/ picked: the folder holding them is the sync folder.
            let root = osrs_sync::sync_root_for(&d);
            self.sync_dir_note = (root != d).then(|| format!("Using {}: {} is inside the sync folder.", root.display(), d.display()));
            self.sync_dir = Some(root);
        }
        self.sync_dir.is_some()
    }

    #[cfg(not(target_os = "android"))]
    fn open_folder_dialog(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        let Some(dir) = rfd::FileDialog::new().set_title("Open a folder of game files").pick_folder() else {
            return;
        };
        self.open_folder(ctx, ws, &dir);
    }

    /// Opens `dir` (desktop).
    #[cfg(not(target_os = "android"))]
    pub fn open_folder(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, dir: &Path) {
        let mut found = SaveTarget::for_folder(dir, self.sync_dir.as_deref());
        if found.is_none() && self.ask_sync_dir() {
            found = SaveTarget::for_folder(dir, self.sync_dir.as_deref());
        }
        match found {
            Some((t, l)) => self.request_open(ctx, ws, t, l),
            None => self.error = Some("Choose the Backups folder first: backups of this folder go there.".into()),
        }
    }

    /// Desktop: the folder holding the backups (and the copies), "Backups folder", with its
    /// "Choose…"; and "Open folder…", to edit any folder holding the three files.
    #[cfg(not(target_os = "android"))]
    pub(crate) fn folders_section(&mut self, ui: &mut egui::Ui, ws: &Option<Workspace>) {
        if self.phone {
            return;
        }
        let ctx = ui.ctx().clone();
        let idle = self.idle();
        widgets::panel(ui, Some("Backups folder"), |ui| {
            if let Some(n) = &self.sync_dir_note {
                widgets::muted(ui, n);
            }
            ui.horizontal_wrapped(|ui| {
                match &self.sync_dir {
                    Some(d) => ui.label(RichText::new(d.display().to_string()).color(theme::TEXT)),
                    None => ui.label(RichText::new("not chosen").color(FAIL)),
                };
                if button_if(ui, idle, "Choose…") && self.ask_sync_dir() {
                    // Its copies and backups are listed. The note outlives this refresh only.
                    let note = self.sync_dir_note.take();
                    self.refresh_accounts(&ctx);
                    self.sync_dir_note = note;
                }
            });
            ui.separator();
            widgets::muted(ui, "Advanced: edit any folder holding the three files.");
            if button_if(ui, idle, "Open folder…") {
                self.open_folder_dialog(&ctx, ws);
            }
        });
        ui.add_space(GAP);
    }

    /// "Keep backups": "Forever" or "Custom" (keep that many, at least 5), and Apply. A
    /// setting that would delete backups asks first (see `ask_retention`).
    pub(crate) fn retention_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let idle = self.idle();
        let no_folder = self.layout().is_none();
        let mut apply = None;
        widgets::panel(ui, None, |ui| {
            widgets::collapsible(ui, "sync-retention", "Keep backups", true, |ui| {
                let Some(saved) = self.keep else {
                    let text = if no_folder {
                        "Choose the Backups folder first: the setting is kept there."
                    } else {
                        "Not read yet: Refresh reads it."
                    };
                    widgets::muted(ui, text);
                    return;
                };
                widgets::muted(ui, KEEP_NOTE);
                let mut edit = self.keep_edit.clone().unwrap_or_else(|| KeepEdit::of(saved));
                widgets::segmented(ui, &mut edit.last, &[(false, "Forever"), (true, "Custom")]);
                if edit.last {
                    let hint = format!("{} or more", retention::MIN_KEEP);
                    crate::text_input::number_field(ui, "sync-keep-n", &mut edit.n, &hint, 90.0, KEEP_DIGITS);
                    if edit.keep().is_none() {
                        ui.label(RichText::new(format!("Keep at least {} backups.", retention::MIN_KEEP)).color(FAIL));
                    }
                }
                let chosen = edit.keep();
                if button_if(ui, idle && chosen.is_some_and(|k| k != saved), "Apply") {
                    apply = chosen;
                }
                self.keep_edit = (edit != KeepEdit::of(saved)).then_some(edit);
            });
        });
        if let Some(k) = apply {
            self.ask_retention(&ctx, k);
        }
    }

    /// Saves `keep` as "Keep backups" in a job. If it would delete backups now, it asks
    /// first (`RetentionAsk`); else it is saved at once. Results shows the outcome.
    fn ask_retention(&mut self, ctx: &egui::Context, keep: Keep) {
        let Some(l) = self.known_layout() else { return };
        self.keep_edit = None;
        self.names_next = false;
        self.start(ctx, "Checking the backups…", move |fs| {
            let run = |result: Report| Job::Ran(Run { title: KEEP_TITLE.into(), at: stamp(), base: l.sync_dir.clone(), result: Ok(result) }, None);
            let mut rep = Report::default();
            if !fs.root_ok() {
                rep.fail(osrs_sync::NO_ROOT.into());
                return run(rep);
            }
            match retention::preview(fs, &l, keep) {
                Ok(doomed) if doomed.is_empty() => run(retention::apply(fs, &l, keep, &[])),
                Ok(doomed) => Job::RetentionAsk { keep, doomed, back: None },
                Err(e) => {
                    rep.fail(format!("{e}; the setting is not changed"));
                    run(rep)
                }
            }
        });
    }

    /// Saves `keep` and deletes the backups the confirm listed (`shown`), in a job.
    fn start_retention(&mut self, ctx: &egui::Context, keep: Keep, shown: Vec<PathBuf>) {
        let Some(l) = self.known_layout() else { return };
        self.names_next = false;
        self.start(ctx, "Deleting old backups…", move |fs| {
            let result = Ok(retention::apply(fs, &l, keep, &shown));
            Job::Ran(Run { title: KEEP_TITLE.into(), at: stamp(), base: l.sync_dir.clone(), result }, None)
        });
    }

    /// "Results": the last runs, newest first (absent before the first). A finished run
    /// (or a toast's Details) scrolls it into view.
    pub(crate) fn log_section(&mut self, ui: &mut egui::Ui) {
        if self.results.runs.is_empty() {
            return;
        }
        ui.add_space(GAP);
        let accounts = &self.accounts;
        let label = |a: &AccountId| accounts.label(a);
        // The game's process is often still cached after the user left it: offer to stop it.
        let (phone, idle) = (self.phone, self.jobs.job.is_none() && !self.prompts.force_close);
        let mut ask_force = false;
        let r = widgets::panel(ui, Some("Results"), |ui| {
            for (n, run) in self.results.runs.iter().enumerate() {
                if n > 0 {
                    ui.separator();
                }
                ui.label(RichText::new(format!("{}  {}", run.at, run.title)).text_style(theme::label_style()).color(theme::GOLD_INK));
                match &run.result {
                    Err(r) => {
                        ui.label(RichText::new(refusal_line(r, &label)).color(FAIL));
                        if phone && matches!(r, Refusal::Sync(Refused::GameRunning)) && button_if(ui, idle, FORCE_BUTTON) {
                            ask_force = true;
                        }
                    }
                    Ok(rep) => {
                        for l in &rep.lines {
                            // Backups and skips are the quieter lines; copies and failures stand out.
                            let color = match (&l.subject, l.ok) {
                                (_, false) => FAIL,
                                (Some(Subject::Backup(_) | Subject::BackupThere(_) | Subject::Skipped { .. }), true) => theme::MUTED,
                                _ => theme::TEXT,
                            };
                            ui.label(RichText::new(line_text(l, &run.base, &label)).color(color));
                        }
                        if rep.failures > 0 {
                            ui.label(RichText::new(format!("{} failed or missing", rep.failures)).color(FAIL));
                        } else {
                            ui.label(RichText::new("Done").color(OK));
                        }
                    }
                }
            }
        });
        self.prompts.force_close |= ask_force;
        if std::mem::take(&mut self.results.scroll) {
            r.scroll_to_me(Some(egui::Align::TOP));
        }
    }

}

#[cfg(test)]
impl AccountsScreen {
    /// Shows these status rows and a finished run, as if read and run (UI tests).
    pub(crate) fn show_for_test(&mut self, status: Vec<StatusRow>, title: &str, at: &str, base: PathBuf, report: Report) {
        let mut found: Vec<AccountId> = Vec::new();
        for r in &status {
            if !found.contains(&r.account) {
                found.push(r.account.clone());
            }
        }
        self.accounts.found = found;
        self.accounts.read = true;
        self.accounts.relabel();
        self.accounts.status = status;
        self.results.runs.insert(0, Run { title: title.into(), at: at.into(), base, result: Ok(report) });
    }

    /// Finishes a "Refresh fonts" run with `result`, as the background job would.
    pub(crate) fn finish_fonts_for_test(&mut self, result: Result<Vec<(Face, Vec<u8>)>, fonts::RefreshError>) {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(fonts_job(self.fonts_dir.clone(), result)).unwrap();
        self.set_job("Downloading the RuneScape fonts…", rx);
    }

    /// Starts a job that panics with `message`.
    pub(crate) fn start_panicking_job_for_test(&mut self, ctx: &egui::Context, message: &'static str) {
        self.start(ctx, "Testing…", move |_| panic!("{message}"));
    }

    /// A job whose thread is gone without sending anything.
    pub(crate) fn start_vanished_job_for_test(&mut self) {
        let (_, rx) = std::sync::mpsc::channel();
        self.set_job("Vanishing…", rx);
    }

    /// Starts a job that runs until the returned handle is dropped.
    pub(crate) fn start_held_job_for_test(&mut self) -> Box<dyn std::any::Any> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.set_job("Holding…", rx);
        Box::new(tx)
    }

    /// Finishes a restore of `a` with `report`, as the background job would, having read
    /// the open session again; it was at `revision` when the restore began.
    pub(crate) fn finish_restore_for_test(&mut self, a: AccountId, report: Report, reloaded: Workspace, revision: u64) {
        let (tx, rx) = std::sync::mpsc::channel();
        let run = Run { title: format!("Restore {}", self.accounts.label(&a)), at: stamp(), base: reloaded.layout.sync_dir.clone(), result: Ok(report) };
        tx.send(Job::Restored { run, account: a, at: "2026-12-07 18:52:04".into(), reloaded: Some(Box::new(reloaded)), revision }).unwrap();
        self.set_job("Restoring…", rx);
    }

    /// Starts saving `ws` as Save does once its disk check has passed (the job's result is
    /// taken in by a later frame, so a test can edit the session meanwhile).
    pub(crate) fn save_for_test(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        self.start_save(ctx, ws, None);
    }

    /// Starts "Save first, then open `target`" as its confirm does once the disk check has
    /// passed (the job's result is taken in by a later frame).
    pub(crate) fn save_then_open_for_test(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, target: SaveTarget, layout: Layout) {
        self.start_save(ctx, ws, Some(Then::Open(target, layout)));
    }

    /// Starts opening `target` as an Open button does (with no unsaved changes to ask about).
    pub(crate) fn open_for_test(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, target: SaveTarget, layout: Layout) {
        self.run(ctx, ws, Action::Open(target, layout));
    }

    /// The next folder pick answers `dir` instead of opening the dialog.
    pub(crate) fn pick_sync_dir_for_test(&mut self, dir: PathBuf) {
        self.picked_for_test = Some(dir);
    }

    /// The desktop sync folder in use.
    pub(crate) fn sync_dir_for_test(&self) -> Option<&Path> {
        self.sync_dir.as_deref()
    }

    /// The account opened live last, as if remembered from an earlier run.
    pub(crate) fn set_last_account_for_test(&mut self, a: Option<AccountId>) {
        self.reopen.last = a;
    }

    /// Shows the phone's controls (Android's) on desktop.
    pub(crate) fn set_phone_for_test(&mut self) {
        self.phone = true;
    }

    /// Runs in Results.
    pub(crate) fn log_len_for_test(&self) -> usize {
        self.results.runs.len()
    }

    /// Every job uses `fs` instead of the platform's; the layout stays the platform's.
    pub(crate) fn use_fs_only_for_test(&mut self, fs: Arc<osrs_sync::MemFs>) {
        self.fs.shared = Some(fs);
    }

    /// Every job uses `fs`, and copies and status use `l`, instead of the platform's.
    pub(crate) fn use_fs_for_test(&mut self, fs: Arc<osrs_sync::MemFs>, l: Layout) {
        self.fs.shared = Some(fs);
        self.layout_override = Some(l);
    }

    /// Names for the accounts, as if read.
    pub(crate) fn set_names_for_test(&mut self, names: Vec<(AccountId, Option<String>)>) {
        self.accounts.names = names.into_iter().collect();
        self.accounts.relabel();
    }

    /// The line texts of run `n` in Results (0 is the newest), as shown.
    pub(crate) fn run_lines_for_test(&self, n: usize) -> Vec<String> {
        let run = &self.results.runs[n];
        let label = |a: &AccountId| self.accounts.label(a);
        match &run.result {
            Ok(rep) => rep.lines.iter().map(|l| line_text(l, &run.base, &label)).collect(),
            Err(r) => vec![refusal_line(r, &label)],
        }
    }

    /// "Keep backups" as last read.
    pub(crate) fn keep_for_test(&self) -> Option<Keep> {
        self.keep
    }

    /// The quiet disk read runs.
    #[cfg(test)]
    pub(crate) fn quiet_for_test(&self) -> bool {
        self.jobs.quiet.is_some()
    }

    /// A job or the quiet disk read runs (tests wait for both).
    pub(crate) fn busy_for_test(&self) -> bool {
        self.jobs.job.is_some() || self.jobs.quiet.is_some()
    }

    /// Scrolls the results into view on the next frame, as a finished run does.
    pub(crate) fn scroll_to_results_for_test(&mut self) {
        self.results.scroll = true;
    }
}

#[cfg(test)]
mod last_saved_tests {
    use super::last_saved;
    use chrono::{FixedOffset, TimeZone, Utc};

    /// Today's save by its local time, another day's by the day.
    #[test]
    fn last_saved_says_the_time_today_and_the_day_before() {
        let cet = FixedOffset::east_opt(3600).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 12, 16, 22, 30, 0).unwrap();
        assert_eq!(last_saved(Utc.with_ymd_and_hms(2026, 12, 16, 20, 40, 0).unwrap(), now, &cet), "Last saved 21:40 · backed up");
        assert_eq!(last_saved(Utc.with_ymd_and_hms(2026, 12, 12, 20, 40, 0).unwrap(), now, &cet), "Last saved 12 Dec · backed up");
        // Today in the zone, not in UTC: 23:30 local on the 16th is the 17th's 00:30 there.
        let late = Utc.with_ymd_and_hms(2026, 12, 16, 23, 30, 0).unwrap();
        assert_eq!(last_saved(Utc.with_ymd_and_hms(2026, 12, 16, 22, 50, 0).unwrap(), late, &cet), "Last saved 16 Dec · backed up");
    }
}
