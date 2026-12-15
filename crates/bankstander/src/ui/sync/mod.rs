//! The Sync screen: status, pull, push and PC pull/push for every account,
//! plus opening files for editing and saving them.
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

// What a check before Pull or Push found (`drafts::Found` is the start-up draft's).
use osrs_sync::Found as Checked;
use crate::app::spawn;
use crate::drafts::{self, Found, Keeper, Stored};
use crate::fonts;
use crate::herb_labels::{LabelLength, LabelSettings};
use crate::session::{self, Session, Workspace};
use crate::ui::session_bar::{Toast, ToastAction, ToastKind};
use crate::ui::theme::{self, RsFonts, DANGER as FAIL, SUCCESS as OK};
use osrs_fonts::Face;
use crate::ui::widgets;

mod dialogs;
#[cfg(test)]
pub(crate) use dialogs::{set_time_calls, set_time_calls_reset};
mod report;

use dialogs::{backups_part, delete_row, set_time, BackupsDialog, DeleteDialog, DeletePart, PushDialog, RetentionAsk};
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

/// The instant an operation runs at: backups are named in UTC, to the second, so the
/// instant is too (a save's `at` finds its own backups again, see `restore_save`).
fn now() -> chrono::DateTime<chrono::Utc> {
    use chrono::SubsecRound;
    chrono::Utc::now().trunc_subsecs(0)
}

/// A pull or a push: what [`sync_op`] runs, on its own or after a save.
#[derive(Debug, Clone)]
enum SyncOp {
    Pull,
    /// Push `src` to exactly the accounts `to` the confirm listed: phone accounts, or
    /// with `pc` the PC client's.
    Push { pc: bool, src: PushSource, to: Vec<AccountId> },
    #[cfg_attr(target_os = "android", allow(dead_code))]
    PullPc,
}

/// What a confirmed dialog (or a button without one) runs.
#[derive(Debug, Clone)]
enum Action {
    Sync(SyncOp),
    Save,
    /// Drop the open session's unsaved changes (writes nothing), then read its files
    /// again: a run may have written them since they were loaded.
    Discard,
    /// Save the open session, then (only if every write succeeded) run the pull or push
    /// ("Save and push").
    SaveThen(SyncOp),
    Open(SaveTarget, Layout),
    /// Restore the backups `set` into `account`'s copy and then into its game files.
    Restore { account: AccountId, set: BackupSet },
    /// Save the open session, then (only if every write succeeded) the same restore.
    SaveThenRestore { account: AccountId, set: BackupSet },
    /// Remove the account from the app (`removed-accounts.txt`); nothing is deleted.
    Remove(AccountId),
}

/// The accounts this screen knows, and how they are shown.
#[derive(Default)]
struct Accounts {
    /// Game folders found on this side (the phone's u0 and u10, or the PC client's).
    found: Vec<AccountId>,
    /// Accounts with working copies in the sync folder, from any side.
    copies: Vec<AccountId>,
    /// Accounts with backups the app can restore, in `osrs_backups/<key>/`.
    backups: Vec<AccountId>,
    /// Accounts removed from the app (`removed-accounts.txt`), by place and then id. They
    /// are in none of the lists above.
    removed: Vec<AccountId>,
    /// The removed accounts with a game folder on this side (so a profile whose every
    /// account is removed says so, not that it has none).
    removed_found: Vec<AccountId>,
    /// The names read at the last refresh or Pull; kept until the next one.
    names: HashMap<AccountId, Option<String>>,
    /// What each account is called on screen (`osrs_sync::display_names`).
    labels: HashMap<AccountId, String>,
    /// An account read has finished, so a side without accounts really has none.
    read: bool,
    /// What the last read couldn't read: a users folder that couldn't be listed, a
    /// removed-accounts.txt that couldn't be read. Accounts may be missing from the lists.
    problems: Vec<String>,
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
        let old = std::mem::replace(&mut self.labels, all.into_iter().zip(osrs_sync::display_names(&named)).collect());
        // An account that is gone (its folder deleted) keeps its name in Results.
        for (a, l) in old {
            self.labels.entry(a).or_insert(l);
        }
    }

    /// "Test Main · u0", or "… 5555 · u0" for an account without a known name.
    fn label(&self, a: &AccountId) -> String {
        self.labels.get(a).cloned().unwrap_or_else(|| osrs_sync::display_names(&[(a.clone(), None)]).remove(0))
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
/// After a pull or push wrote files of the open session, which has unsaved edits.
const NOT_RELOADED_RUN: &str =
    "open with unsaved edits, so it was not reloaded; Discard to see the new files. Saving writes your open version over them.";
/// After a save, when the session was edited while it ran (on another screen).
const EDITED_WHILE_SAVING: &str = "edits made while saving are kept and not saved yet; Save again to write them.";
/// Over the Backups list of an account with no game folder.
const NO_GAME_FOLDER: &str = "There's no game folder for this account, so these can't be restored.";
const RESTORE_BACKS_UP: &str = "The game's current files are backed up first.";

const DELETE_WARNING: &str =
    "This can't be undone. The game makes a new folder with default settings the next time this account logs in here.";
/// The warning when the game folder is not part of the delete.
const DELETE_UNDONE: &str = "This can't be undone.";
const DELETE_BACKUPS: &str = "Its backups in osrs_backups/ are deleted too, so nothing can be restored afterwards.";
const DELETE_UNLISTED: &str = "It is taken off Removed accounts.";
const FORCE_BUTTON: &str = "Force close game";
const FORCE_TITLE: &str = "Force close Old School RuneScape?";
const FORCE_WARNING: &str = "This stops the game on every profile (u0 and u10), like Force stop in Android's app info. If you are still logged in, the game may lose settings it hasn't saved yet.";
const DELETE_TICK: &str = "I understand this can't be undone";
const REMOVE_HIDDEN: &str =
    "It is hidden from the app, and Pull and Push skip it. Nothing is deleted: its game folder, copy and backups stay as they are.";
const REMOVE_BACK: &str = "Bring it back under Removed accounts.";

/// While Push… or Pull checks what changed since the last sync.
const CHECKING: &str = "Checking for changes since the last sync…";
/// The title of the confirm before a pull replaces copies changed since the last sync.
const PULL_CONFLICT_TITLE: &str = "Replace copies changed since the last sync?";
/// Its title when it only has files that could not be checked.
const PULL_UNCHECKED_TITLE: &str = "Pull without checking every copy?";
/// Under that confirm's file lines.
const PULL_BACKS_UP: &str = "Each copy is backed up before it is replaced.";

/// Under "Keep backups": what the Custom number counts.
const KEEP_NOTE: &str = "Counted per account and per file (entryswaps, entryswapsalt, preferences2). With Custom, Pull, Push, Save and Restore keep this many and delete older ones.";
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

/// At the top of "Open for editing" when `su` is missing, refused or fails (Android).
const NO_ROOT_NOTE: &str = "No root access. The game keeps these files in its private app storage, so this app needs root (Magisk or KernelSU), and it must be allowed in your root manager.";

/// Said once on the Sync screen: what an "account" is here.
const PER_ACCOUNT: &str =
    "Settings are per Jagex account: each account that logs in has its own swaps, bank tags and ground items.";

struct Confirm {
    title: String,
    lines: Vec<String>,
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

enum Job {
    /// The accounts found on this side and their files, the accounts with copies, and
    /// (when asked for) every one's name; `root` is whether root access works (nothing
    /// is read without it).
    Status {
        found: Vec<AccountId>,
        rows: Vec<StatusRow>,
        copies: Vec<AccountId>,
        /// The accounts with backups to restore.
        backups: Vec<AccountId>,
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
    },
    /// A smaller N, or bringing back the removed account `back`, would delete these
    /// backups: the confirm asks first.
    RetentionAsk { keep: Keep, doomed: Vec<retention::Backup>, back: Option<AccountId> },
    /// A run, and the open session read again if the run wrote its files.
    Ran(Run, Option<Reread>),
    /// A delete of this account's folders: its run (refused, failed or done).
    Deleted(Run, AccountId),
    /// A save, the session read back from disk if every write succeeded, the push run
    /// after it ("Save and push"), the saved session's revision and source, and the
    /// instant the save ran at (its backups are named by it).
    /// `then_restore`: the restore "Save first" asked for, run once the save has gone through
    /// (it travels with the save job, so a save that ends without a result drops it).
    Saved {
        run: Run,
        reloaded: Option<Box<Workspace>>,
        pushed: Option<Run>,
        revision: u64,
        source: SaveTarget,
        at: chrono::DateTime<chrono::Utc>,
        then_restore: Option<(AccountId, BackupSet)>,
    },
    /// A session read: the open session's revision when the read started (`None`: none
    /// was open), and the run's title, should it not replace that session.
    Opened { ws: Box<Workspace>, revision: Option<u64>, title: String },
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
    /// The backups of a save's account, listed to find the one the save made at `at`.
    SaveBackupListed { account: AccountId, at: chrono::DateTime<chrono::Utc>, sets: Vec<BackupSet> },
    /// Removing this account from the app (or bringing it back): its run, and whether
    /// it is now removed (the removal was written).
    Removed(Run, AccountId, bool),
    /// The draft found at start-up, and its source read afresh.
    DraftChecked { stored: Box<Stored>, ws: Box<Workspace> },
    /// The push dialog's choice, and the game files it would replace although they
    /// changed since the last sync, and those that couldn't be checked (or why nothing
    /// could be).
    PushChecked { dialog: PushDialog, found: Result<Checked, Refused> },
    /// A pull (`SyncOp::Pull` or `SyncOp::PullPc`), and the copies it would replace
    /// although they changed since the last sync, and those that couldn't be checked (or
    /// why nothing could be).
    PullChecked { op: SyncOp, found: Result<Checked, Refused> },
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

/// The open session as a pull or push starts, to read it again afterwards if the run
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
    rep.lines.iter().any(|x| {
        let Some(Subject::Copied { to, .. } | Subject::Created { to, .. }) = &x.subject else { return false };
        match (to, source) {
            (End::Game { account, .. }, SaveTarget::Game(g)) => account == g,
            (End::Game { account, .. }, SaveTarget::Folder { dir, .. }) => account.base(l).as_deref() == Some(dir.as_path()),
            (End::Copy { path, .. } | End::File(path), SaveTarget::Folder { dir, .. }) => path.parent() == Some(dir.as_path()),
            _ => false,
        }
    })
}

/// What changed this frame, for the rest of the app.
#[derive(Debug, Default)]
pub struct Outcome {
    /// A new session replaced the old one.
    pub opened: bool,
    pub refresh_items: bool,
    /// Freshly built RuneScape fonts to install.
    pub fonts: Option<RsFonts>,
    /// "Refresh menus" was pressed.
    pub refresh_menus: bool,
    /// The Display switches were changed.
    pub labels: Option<LabelSettings>,
    /// Toasts to show (a save finished).
    pub toasts: Vec<Toast>,
}

/// The game menus' state shown on this screen.
pub struct MenusInfo {
    /// What the running check or refresh is doing, if one runs.
    pub busy: Option<&'static str>,
    /// What menus are in use.
    pub status: String,
    /// The start-up check couldn't reach the server.
    pub unchecked: bool,
    /// A newer cache is out (its id): offered beside an "Update menus" button.
    pub available: Option<u32>,
}

/// Item-list state shown on this screen.
pub struct ItemsInfo<'a> {
    pub count: usize,
    pub busy: bool,
    pub error: Option<&'a str>,
    /// RuneScape faces in use (of 4).
    pub fonts: usize,
    pub menus: MenusInfo,
    /// The herb label settings in use.
    pub labels: LabelSettings,
}

pub struct SyncScreen {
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
    status: Vec<StatusRow>,
    accounts: Accounts,
    /// Read the names again when the running job is done (a Pull).
    names_next: bool,
    /// Used instead of the platform's layout (the UI tests' in-memory folders).
    #[cfg(test)]
    layout_override: Option<Layout>,
    job: Option<(String, Receiver<Job>)>,
    log: Vec<Run>,
    push: Option<PushDialog>,
    delete: Option<DeleteDialog>,
    backups: Option<BackupsDialog>,
    confirm: Option<Confirm>,
    /// The "Force close Old School RuneScape?" dialog is open (phone).
    force_close: bool,
    /// The third-party notices are shown ("Licences").
    licences: bool,
    error: Option<String>,
    /// A run just finished: scroll its result into view.
    show_result: bool,
    /// Where "Refresh fonts" saves the built fonts.
    fonts_dir: PathBuf,
    /// Show the phone's controls (game profiles, Pull / Push): on Android, and in
    /// desktop tests of the phone layout.
    phone: bool,
    /// The last account read found that root access is missing or refused (Android).
    no_root: bool,
    /// The draft of unsaved edits.
    drafts: Arc<Keeper>,
    /// The start-up question about a draft, while it is asked.
    draft_ask: Option<DraftAsk>,
    /// The drafts still to ask about, after `draft_ask`, oldest first.
    draft_queue: VecDeque<Stored>,
    /// "Keep backups" as last read (`None`: not read, or no sync folder).
    keep: Option<Keep>,
    /// "Keep backups" being changed, when it differs from `keep`.
    keep_edit: Option<KeepEdit>,
    /// The confirm before a smaller N deletes backups.
    retention_ask: Option<RetentionAsk>,
    /// The folder to open once the start-up question is answered (desktop).
    #[cfg_attr(target_os = "android", allow(dead_code))]
    start_dir: Option<PathBuf>,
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
/// the result). `at` is the instant it runs at (its backups are named by it).
fn save_run(fs: &dyn Fs, w: &Workspace, title: String, drafts: &Keeper, at: chrono::DateTime<chrono::Utc>) -> (Run, Option<Box<Workspace>>) {
    let result = w.session.save(fs, &w.layout, at).map_err(Refusal::from);
    let reloaded = match &result {
        Ok(r) if r.op_failures() == 0 => {
            drafts.saved(&w.session.source, w.session.revision());
            Some(reread(fs, w))
        }
        _ => None,
    };
    (Run { title, at: stamp(), base: w.layout.sync_dir.clone(), result }, reloaded)
}

/// Runs a pull or push.
fn sync_op(fs: &dyn Fs, l: &Layout, op: SyncOp) -> Result<Report, Refused> {
    match op {
        SyncOp::Pull => osrs_sync::pull(fs, l, now()),
        SyncOp::Push { pc: false, src, to } => osrs_sync::push(fs, l, &src, &to, now()),
        SyncOp::Push { pc: true, src, to } => osrs_sync::push_pc(fs, l, &src, &to, now()),
        SyncOp::PullPc => osrs_sync::pull_pc(fs, l, now()),
    }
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
fn button_if(ui: &mut egui::Ui, enabled: bool, text: &str) -> bool {
    ui.add_enabled(enabled, |ui: &mut egui::Ui| widgets::button(ui, text)).clicked()
}

/// [`button_if`] with a fuller accessible name than its text.
fn named_button_if(ui: &mut egui::Ui, enabled: bool, text: &str, name: &str) -> bool {
    ui.add_enabled(enabled, |ui: &mut egui::Ui| widgets::button_named(ui, text, name)).clicked()
}

/// Space between sections.
const GAP: f32 = 8.0;

fn modified(row: &StatusRow) -> String {
    match row.info.as_ref().ok().and_then(Option::as_ref).and_then(|i| i.modified) {
        Some(t) => chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M:%S").to_string(),
        None => String::new(),
    }
}

impl SyncScreen {
    pub fn new(
        fs: FsMaker,
        #[cfg_attr(target_os = "android", allow(unused_variables))] sync_dir: Option<PathBuf>,
        fonts_dir: PathBuf,
        drafts: Arc<Keeper>,
    ) -> SyncScreen {
        SyncScreen {
            fs,
            #[cfg(not(target_os = "android"))]
            sync_dir,
            #[cfg(not(target_os = "android"))]
            sync_dir_note: None,
            #[cfg(all(test, not(target_os = "android")))]
            picked_for_test: None,
            status: Vec::new(),
            accounts: Accounts::default(),
            names_next: true,
            #[cfg(test)]
            layout_override: None,
            job: None,
            log: Vec::new(),
            push: None,
            delete: None,
            backups: None,
            confirm: None,
            force_close: false,
            licences: false,
            error: None,
            show_result: false,
            fonts_dir,
            phone: cfg!(target_os = "android"),
            no_root: false,
            drafts,
            draft_ask: None,
            draft_queue: VecDeque::new(),
            keep: None,
            keep_edit: None,
            retention_ask: None,
            start_dir: None,
        }
    }

    /// The layout for pull/push/status, if one is known.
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

    /// The layout for pull/push/open, asking for the desktop sync folder if it isn't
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
            self.error = Some("Choose the bankstander folder first.".into());
        }
        l
    }

    /// "Test Main · u0 game", "Test Main · u0 copy", or a folder's path (relative
    /// to the sync folder when `rel`).
    fn describe(&self, t: &SaveTarget, l: &Layout, rel: bool) -> String {
        match t {
            SaveTarget::Game(a) => format!("{} game", self.accounts.label(a)),
            SaveTarget::Folder { dir, .. } => {
                match self.accounts.all().iter().find(|a| t.is_current_of(l, a)) {
                    Some(a) => format!("{} copy", self.accounts.label(a)),
                    None => describe_folder(dir, rel.then_some(l.sync_dir.as_path())),
                }
            }
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// What the running job says it is doing ("Pulling…"), if one runs: the job strip
    /// and the desktop's held close show it.
    pub fn job_label_any(&self) -> Option<&str> {
        self.job.as_ref().map(|(label, _)| label.as_str())
    }

    /// The open session as the session bar names it ("Test Main · u0 game"), or "No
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

    /// Save (the session bar, Ctrl+S, a toast's Retry): starts saving the open session at
    /// once, with no confirm (each file is backed up first). Does nothing when
    /// [`Self::save_blocker`] says why not.
    pub(crate) fn save_now(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>) {
        if self.save_blocker(ws).is_none() {
            self.run(ctx, ws, Action::Save);
        }
    }

    /// The change sheet's Discard: asks first (a danger confirm), if there are changes
    /// and nothing runs.
    pub(crate) fn ask_discard(&mut self, ws: &Option<Workspace>) {
        if let (None, Some(w)) = (&self.job, ws) {
            let w = w.clone();
            self.discard_confirm(&w);
        }
    }

    /// A toast's Restore: finds the game files' backup of the save of `a` made `at` and
    /// asks to restore it (see `ask_restore_to_game`), if nothing runs.
    pub(crate) fn restore_save(&mut self, ctx: &egui::Context, a: AccountId, at: chrono::DateTime<chrono::Utc>) {
        let Some(l) = self.known_layout() else { return };
        if self.busy() {
            return;
        }
        let label = format!("Reading the backups of {}…", self.accounts.label(&a));
        self.start(ctx, &label, move |fs| {
            let sets = osrs_sync::list_backups(fs, &l, &a);
            Job::SaveBackupListed { account: a, at, sets }
        });
    }

    /// Asks to force close the game (a toast's Force close), if nothing runs.
    pub(crate) fn ask_force_close(&mut self) {
        if !self.busy() {
            self.force_close = true;
        }
    }

    /// Scrolls Results into view the next time this screen is shown (a toast's Details).
    pub(crate) fn show_results(&mut self) {
        self.show_result = true;
    }

    /// The toast for a finished save of `source` made `at`: what it saved (with the
    /// backup's time, and for a game folder a Restore of that backup), or why it failed.
    fn save_toast(&self, run: &Run, source: &SaveTarget, at: chrono::DateTime<chrono::Utc>) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast { text, kind: ToastKind::Failed, actions };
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
                let actions = match s {
                    SaveTarget::Game(a) => vec![("Restore", ToastAction::RestoreSave { account: a.clone(), at })],
                    SaveTarget::Folder { .. } => Vec::new(),
                };
                (format!("{saved} · backup {hhmm}"), actions)
            }
        };
        Toast { text, kind: ToastKind::Ok, actions }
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
                    let ws = Box::new(Workspace { session: Session::load(fs, &d.layout, d.source.clone()), layout: d.layout.clone() });
                    Job::DraftChecked { stored, ws }
                });
            }
            None => self.after_draft(ctx, ws),
        }
    }

    /// What the start does once there is no draft question (left): open the start
    /// folder, and read the accounts.
    fn after_draft(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        #[cfg(not(target_os = "android"))]
        if let Some(dir) = self.start_dir.take() {
            self.open_folder(ctx, ws, &dir);
        }
        let _ = ws;
        if !self.busy() {
            self.refresh_accounts(ctx);
        }
    }

    /// How a draft of `w` names its source: "<name>'s game folder", "<name>'s copy", or
    /// the folder's path.
    pub fn draft_title(&self, w: &Workspace) -> String {
        let t = &w.session.source;
        match t {
            SaveTarget::Game(a) => format!("{}'s game folder", self.accounts.label(a)),
            SaveTarget::Folder { dir, .. } => match self.accounts.all().iter().find(|a| t.is_current_of(&w.layout, a)) {
                Some(a) => format!("{}'s copy", self.accounts.label(a)),
                None => dir.display().to_string(),
            },
        }
    }

    fn start(&mut self, ctx: &egui::Context, label: &str, f: impl FnOnce(&dyn Fs) -> Job + Send + 'static) {
        let maker = self.fs.clone();
        self.error = None;
        #[cfg(not(target_os = "android"))]
        {
            self.sync_dir_note = None;
        }
        let title = label.to_string();
        let on_panic = move |m: String| Job::Ran(failed_run(&title, format!("Stopped with an error: {m}")), None);
        let running = Running::start();
        let job = move || {
            let _running = running;
            f(maker.make().as_ref())
        };
        self.job = Some((label.to_string(), spawn(ctx, job, on_panic)));
    }

    /// Finds the accounts again and reads their files; the names stay as last read.
    #[cfg(test)]
    pub fn refresh_status(&mut self, ctx: &egui::Context) {
        self.read_accounts(ctx, false, false);
    }

    /// Finds the accounts again, reads their files and their names (start-up, the
    /// Refresh button, after a Pull).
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
                return Job::Status {
                    found: Vec::new(),
                    rows: Vec::new(),
                    copies: Vec::new(),
                    backups: Vec::new(),
                    removed: Vec::new(),
                    removed_found: Vec::new(),
                    names: None,
                    root: false,
                    keep: None,
                    problems: Vec::new(),
                };
            }
            // Removed accounts are left out of every list, and read again with them.
            let mut problems = Vec::new();
            let removed_set = if has_sync_dir {
                removed::try_read(fs, &l).unwrap_or_else(|e| {
                    // Shown, and every account is listed meanwhile; Pull and Push refuse to run.
                    problems.push(removed::unread(&e));
                    Default::default()
                })
            } else {
                Default::default()
            };
            let kept = |v: Vec<AccountId>| -> Vec<AccountId> { v.into_iter().filter(|a| !removed_set.contains(a)).collect() };
            let d = osrs_sync::discover(fs, &l);
            problems.extend(d.failed.iter().filter(|(p, _)| p.is_phone() == phone).map(|(p, e)| format!("Could not read the accounts on {}: {e}", p.label())));
            let discovered: Vec<AccountId> = d.accounts.into_iter().filter(|a| a.place.is_phone() == phone).collect();
            let removed_found = discovered.iter().filter(|a| removed_set.contains(a)).cloned().collect();
            let found = kept(discovered);
            let rows = osrs_sync::status_for(fs, &l, &found);
            let copies = if has_sync_dir { kept(osrs_sync::accounts_with_copies(fs, &l)) } else { Vec::new() };
            let backups = if has_sync_dir { kept(osrs_sync::accounts_with_backups(fs, &l)) } else { Vec::new() };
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
            Job::Status { found, rows, copies, backups, removed, removed_found, names, root: true, keep, problems }
        });
    }

    /// Downloads and builds the RuneScape fonts, then saves them. A failure is shown in
    /// Results and leaves the saved and installed fonts as they were.
    fn refresh_fonts(&mut self, ctx: &egui::Context) {
        let dir = self.fonts_dir.clone();
        self.start(ctx, "Downloading the RuneScape fonts…", move |_fs| {
            fonts_job(dir.clone(), fonts::refresh(&dir, osrs_fonts::fetch_fonts))
        });
    }

    /// Adds a finished run from elsewhere in the app (the game menus) to Results;
    /// `scroll` brings it into view.
    pub fn add_result(&mut self, title: &str, report: Report, scroll: bool) {
        self.log.insert(0, Run { title: title.into(), at: stamp(), base: PathBuf::new(), result: Ok(report) });
        self.log.truncate(LOG_LEN);
        self.show_result |= scroll;
    }

    /// Opens `target`, asking first if `ws` has unsaved changes.
    pub fn request_open(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, target: SaveTarget, layout: Layout) {
        let dirty = ws.as_ref().map(|w| w.session.dirty()).unwrap_or_default();
        if dirty.is_empty() {
            self.run(ctx, ws, Action::Open(target, layout));
        } else {
            let w = ws.as_ref().unwrap();
            let mut lines = vec![format!("Unsaved changes in {}:", self.describe(&w.session.source, &w.layout, true))];
            lines.extend(dirty.iter().map(|k| format!("  {}", k.file_name())));
            lines.push(format!("Opening {} discards them.", self.describe(&target, &layout, true)));
            self.confirm = Some(Confirm {
                title: "Discard unsaved changes?".into(),
                lines,
                button: "Discard and open",
                action: Action::Open(target, layout),
                alt: None,
                can_confirm: true,
                danger: true,
                red_alt: false,
            });
        }
    }

    fn run(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, action: Action) {
        match action {
            Action::Open(target, layout) => {
                let shown = self.describe(&target, &layout, true);
                self.start_open(ctx, ws, target, layout, &format!("Opening {shown}…"), format!("Open {shown}"));
            }
            Action::Save => self.start_save(ctx, ws, None),
            // Needs the workspace itself: `confirm_dialog` does it.
            Action::Discard => {}
            Action::Restore { account, set } => self.start_restore(ctx, ws, account, set),
            Action::SaveThenRestore { account, set } => self.start_save(ctx, ws, Some((account, set))),
            Action::Remove(a) => self.start_removal(ctx, ws, a, true, None),
            Action::SaveThen(next) => {
                let (Some(w), Some(l)) = (ws.clone(), self.known_layout()) else { return };
                let title = format!("Save to {}", self.describe(&w.session.source, &w.layout, true));
                let (_, next_title) = self.op_titles(&next);
                let drafts = self.drafts.clone();
                self.start(ctx, "Saving, then pushing…", move |fs| {
                    let (revision, source, at) = (w.session.revision(), w.session.source.clone(), now());
                    let (mut run, reloaded) = save_run(fs, &w, title, &drafts, at);
                    if reloaded.is_none() {
                        run.title.push_str("; nothing pushed");
                        return Job::Saved { run, reloaded: None, pushed: None, revision, source, at, then_restore: None };
                    }
                    let result = sync_op(fs, &l, next).map_err(Refusal::from);
                    // The push may write the saved session's files (its game folder).
                    let rewritten = result.as_ref().is_ok_and(|r| wrote_to(r, &w.session.source, &w.layout));
                    let reloaded = if rewritten { Some(reread(fs, &w)) } else { reloaded };
                    let pushed = Run { title: next_title, at: stamp(), base: l.sync_dir.clone(), result };
                    Job::Saved { run, reloaded, pushed: Some(pushed), revision, source, at, then_restore: None }
                });
            }
            Action::Sync(op) => {
                let Some(l) = self.known_layout() else { return };
                let (label, title) = self.op_titles(&op);
                // A pull may bring new accounts and names: read the names again after it.
                self.names_next = matches!(op, SyncOp::Pull | SyncOp::PullPc);
                // A pull writes copies and a push game folders: the open session's files
                // may be among them.
                let open = OpenAtStart::of(ws);
                self.start(ctx, label, move |fs| {
                    let result = sync_op(fs, &l, op).map_err(Refusal::from);
                    let reread = open.and_then(|o| o.after(fs, &result));
                    Job::Ran(Run { title, at: stamp(), base: l.sync_dir.clone(), result }, reread)
                });
            }
        }
    }

    /// Saves the open session in a job; with `then_restore`, "Save first": that restore
    /// follows if the save went through.
    fn start_save(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, then_restore: Option<(AccountId, BackupSet)>) {
        let Some(w) = ws.clone() else { return };
        let title = format!("Save to {}", self.describe(&w.session.source, &w.layout, true));
        let drafts = self.drafts.clone();
        self.start(ctx, "Saving…", move |fs| {
            let at = now();
            let (run, reloaded) = save_run(fs, &w, title, &drafts, at);
            let source = w.session.source.clone();
            Job::Saved { run, reloaded, pushed: None, revision: w.session.revision(), source, at, then_restore }
        });
    }

    /// Reads `target` in a job (`label` while it runs). It replaces the open session
    /// only if that has not been edited since (else Results says so, under `title`).
    fn start_open(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, target: SaveTarget, layout: Layout, label: &str, title: String) {
        let revision = ws.as_ref().map(|w| w.session.revision());
        self.start(ctx, label, move |fs| {
            let ws = Box::new(Workspace { session: Session::load(fs, &layout, target), layout });
            Job::Opened { ws, revision, title }
        });
    }

    /// The busy label and the Results title of a pull or push.
    fn op_titles(&self, op: &SyncOp) -> (&'static str, String) {
        match op {
            SyncOp::Pull => ("Pulling…", "Pull".to_string()),
            SyncOp::Push { pc, src, to } => {
                let label = if *pc { "Pushing to the PC client…" } else { "Pushing…" };
                (label, format!("{}{}", if *pc { "PC: " } else { "" }, self.push_summary(src, to.len())))
            }
            SyncOp::PullPc => ("Pulling from the PC client…", "Pull PC".to_string()),
        }
    }

    /// "Push the Test Main · u0 copy to 3 accounts", "Push each account's own copy
    /// to 1 account".
    fn push_summary(&self, src: &PushSource, n: usize) -> String {
        let s = if n == 1 { "" } else { "s" };
        match src {
            PushSource::Each => format!("Push each account's own copy to {n} account{s}"),
            PushSource::From(a) => format!("Push the {} copy to {n} account{s}", self.accounts.label(a)),
        }
    }

    /// Opens the push dialog on "each account's own copy": the phone's accounts, or with `pc` the
    /// PC client's, each ticked; any account with copies can be the source.
    fn open_push(&mut self, pc: bool) {
        let targets: Vec<(AccountId, bool)> =
            self.accounts.found.iter().filter(|a| (a.place == Place::Pc) == pc).map(|a| (a.clone(), true)).collect();
        if targets.is_empty() {
            self.error = Some("No accounts were found to push to. Log in to the game once with each, then Refresh.".into());
            return;
        }
        self.push = Some(PushDialog { pc, source: None, sources: self.accounts.all(), targets });
    }

    /// What the push dialog chose: whose copies, and the ticked accounts.
    fn push_choice(d: &PushDialog) -> (PushSource, Vec<AccountId>) {
        let src = d.source.clone().map_or(PushSource::Each, PushSource::From);
        (src, d.targets.iter().filter(|t| t.1).map(|t| t.0.clone()).collect())
    }

    /// Next in the push dialog: checks which game files the push would replace although
    /// they changed since the last sync, then shows the confirm.
    fn check_push(&mut self, ctx: &egui::Context, d: PushDialog) {
        let Some(l) = self.known_layout() else { return };
        let (src, to) = Self::push_choice(&d);
        self.start(ctx, CHECKING, move |fs| {
            let found = osrs_sync::push_conflicts(fs, &l, &to, &src);
            Job::PushChecked { dialog: d, found }
        });
    }

    /// Pull or Pull PC: checks which copies of the accounts it pulls (found afresh, as the
    /// pull finds them) it would replace although they changed since the last sync; with
    /// nothing to say it pulls at once, else it asks first.
    fn ask_pull(&mut self, ctx: &egui::Context, op: SyncOp) {
        let Some(l) = self.known_layout() else { return };
        let pc = matches!(op, SyncOp::PullPc);
        self.start(ctx, CHECKING, move |fs| {
            let found = osrs_sync::pull_conflicts(fs, &l, pc);
            Job::PullChecked { op, found }
        });
    }

    /// The confirm lines for the files a check `found` couldn't check: "<account>: <file>
    /// could not be checked: <why>".
    fn unchecked_lines(&self, found: &Checked) -> Vec<String> {
        let line = |u: &osrs_sync::Unchecked| format!("{}: {} could not be checked: {}", self.accounts.label(&u.account), u.kind.file_name(), u.why);
        found.unchecked.iter().map(line).collect()
    }

    /// The confirm before a pull that replaces `found`'s copies changed since the last
    /// sync, or copies that could not be checked.
    fn pull_confirm(&mut self, op: SyncOp, found: &Checked) {
        let mut lines: Vec<String> = found
            .conflicts
            .iter()
            .map(|c| format!("{}: {} changed in its copy since the last sync; pulling replaces those changes", self.accounts.label(&c.account), c.kind.file_name()))
            .collect();
        lines.extend(self.unchecked_lines(found));
        lines.push(PULL_BACKS_UP.into());
        let title = if found.conflicts.is_empty() { PULL_UNCHECKED_TITLE } else { PULL_CONFLICT_TITLE };
        let button = if matches!(op, SyncOp::PullPc) { "Pull PC" } else { "Pull" };
        self.confirm = Some(Confirm { title: title.into(), lines, button, action: Action::Sync(op), alt: None, can_confirm: true, danger: false, red_alt: false });
    }

    /// The confirm for what the push dialog chose: every target and file, after the game
    /// files it replaces although they changed since the last sync, and those that could
    /// not be checked (`found`). When the open session has unsaved changes in a copy being
    /// pushed, it says first that they are not included, and offers to save them first.
    fn push_confirm(&mut self, d: PushDialog, ws: &Option<Workspace>, found: &Checked) {
        let (src, to) = Self::push_choice(&d);
        let from: Vec<&AccountId> = match &src {
            PushSource::Each => to.iter().collect(),
            PushSource::From(a) => vec![a],
        };
        let mut lines = Vec::new();
        let unsaved = self.unsaved_in(ws, &from);
        if let Some(open) = &unsaved {
            lines.push(format!("Unsaved changes in {open} are not included."));
        }
        for c in &found.conflicts {
            let (label, file) = (self.accounts.label(&c.account), c.kind.file_name());
            lines.push(format!("{label}: {file} changed in the game since the last sync; pushing replaces those changes"));
        }
        lines.extend(self.unchecked_lines(found));
        let close = if d.pc { "Close the PC client first." } else { "Close the game first." };
        lines.push(format!(
            "{close} Each game file is backed up before it is replaced; a file an account doesn't have yet is made from the copy."
        ));
        for t in &to {
            let from = match &src {
                PushSource::Each => t,
                PushSource::From(a) => a,
            };
            for k in FileKind::ALL {
                lines.push(format!("{} copy -> {}: {}", self.accounts.label(from), self.accounts.label(t), k.file_name()));
            }
        }
        let title = format!("{}?", self.push_summary(&src, to.len()));
        let push = SyncOp::Push { pc: d.pc, src, to };
        self.confirm = Some(match unsaved {
            Some(_) => Confirm {
                title,
                lines,
                button: "Save and push",
                action: Action::SaveThen(push.clone()),
                alt: Some(("Push without them", Action::Sync(push))),
                can_confirm: true,
                danger: false,
                red_alt: false,
            },
            None => Confirm { title, lines, button: "Push", action: Action::Sync(push), alt: None, can_confirm: true, danger: false, red_alt: false },
        });
    }

    /// How the open session is shown ("Test Main · u0 copy") if it has unsaved
    /// changes in one of `accounts`' copies: its copy, or its game folder (whose save
    /// also writes the copy).
    fn unsaved_in(&self, ws: &Option<Workspace>, accounts: &[&AccountId]) -> Option<String> {
        let w = ws.as_ref().filter(|w| !w.session.dirty().is_empty())?;
        let pushed = accounts.iter().any(|a| match &w.session.source {
            SaveTarget::Game(g) => g == *a,
            t @ SaveTarget::Folder { .. } => t.is_current_of(&w.layout, a),
        });
        pushed.then(|| self.describe(&w.session.source, &w.layout, true))
    }

    /// "Delete Test Main · u0": the Results title of a delete.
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

    /// Shows in Results that the run `title` was refused.
    fn refuse(&mut self, title: String, why: Refusal) {
        let base = self.delete_layout().sync_dir;
        self.log.insert(0, Run { title, at: stamp(), base, result: Err(why) });
        self.log.truncate(LOG_LEN);
        self.show_result = true;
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

    /// Restores `set` into `a`'s copy and then its game files, in a job (the game's files
    /// are backed up first; refused while the game runs). The open session of `a` is read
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
            let reloaded = reload.filter(|_| result.is_ok()).map(|(t, wl)| Box::new(Workspace { session: Session::load(fs, &wl, t), layout: wl }));
            let run = Run { title, at: stamp(), base: l.sync_dir.clone(), result };
            Job::Restored { run, account: a, at, reloaded, revision }
        });
    }

    /// The toast for a finished restore of `name`'s backup of `at`.
    fn restore_toast(&self, run: &Run, name: &str, at: &str) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast { text, kind: ToastKind::Failed, actions };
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
            Ok(_) => Toast { text: format!("Restored {name} from {at}"), kind: ToastKind::Ok, actions: Vec::new() },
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
    /// removed ones are read again afterwards, so a deleted account leaves every list, the
    /// Push dialog and Pull at once. Only `parts`, the folders the dialog showed, are deleted.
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

    /// "Remove…": refused while `a` is open with unsaved changes; else asks first.
    fn ask_remove(&mut self, ws: &Option<Workspace>, a: AccountId) {
        if self.refuse_remove_if_unsaved(ws, &a) {
            return;
        }
        let name = self.accounts.label(&a);
        self.confirm = Some(Confirm {
            title: format!("Remove {name}?"),
            lines: vec![REMOVE_HIDDEN.into(), REMOVE_BACK.into()],
            button: "Remove",
            action: Action::Remove(a),
            alt: None,
            can_confirm: true,
            danger: false,
            red_alt: false,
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
        self.confirm = Some(Confirm {
            title: format!("Discard unsaved changes to {}?", self.describe(&s.source, &w.layout, true)),
            lines,
            button: "Discard",
            action: Action::Discard,
            alt: None,
            can_confirm: true,
            danger: true,
            red_alt: false,
        });
    }

    fn poll_job(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>, out: &mut Outcome) {
        let job = match self.job.as_ref().map(|(_, rx)| rx.try_recv()) {
            Some(Ok(job)) => job,
            // The thread ended without sending: never leave the screen busy.
            Some(Err(TryRecvError::Disconnected)) => {
                let label = &self.job.as_ref().unwrap().0;
                Job::Ran(failed_run(label, "Stopped without a result.".into()), None)
            }
            _ => return,
        };
        self.job = None;
        let mut refresh = true;
        match job {
            Job::Status { found, rows, copies, backups, removed, removed_found, names, root, keep, problems } => {
                self.no_root = !root;
                self.keep = keep;
                self.status = rows;
                self.accounts.found = found;
                self.accounts.copies = copies;
                self.accounts.backups = backups;
                self.accounts.removed = removed;
                self.accounts.removed_found = removed_found;
                self.accounts.problems = problems;
                if let Some(names) = names {
                    self.accounts.names = names.into_iter().collect();
                }
                self.accounts.read = true;
                self.accounts.relabel();
                refresh = false;
            }
            Job::Ran(mut run, reread) => {
                if let Some(r) = reread {
                    self.apply_reread(ws, out, &mut run, r);
                }
                self.log.insert(0, run);
                self.show_result = true;
            }
            Job::Deleted(run, a) => {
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
                self.log.insert(0, run);
                self.show_result = true;
            }
            Job::Saved { mut run, reloaded, pushed, revision, source, at, then_restore } => {
                let restore_next = then_restore.filter(|_| reloaded.is_some());
                out.toasts.push(self.save_toast(&run, &source, at));
                if let Some(new) = reloaded {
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
                self.log.insert(0, run);
                // A save says how it went in a toast; Results come into view for a push.
                if let Some(p) = pushed {
                    self.log.insert(0, p);
                    self.show_result = true;
                }
                // "Save first": the restore follows a save that went through, unless the
                // session was edited again meanwhile (those edits are not asked about).
                if let Some((a, set)) = restore_next.filter(|_| ws.as_ref().is_none_or(|w| w.session.dirty().is_empty())) {
                    refresh = false;
                    self.start_restore(ctx, ws, a, set);
                }
            }
            Job::Opened { ws: new, revision, title } => match ws.as_ref() {
                // Edited while it was read (on another screen): the edits stay.
                Some(w) if Some(w.session.revision()) != revision => {
                    let name = self.describe(&w.session.source, &w.layout, true);
                    self.refuse(title, Refusal::EditedMeanwhile(name));
                }
                _ => {
                    // Unsaved edits it replaces were discarded (the user confirmed it):
                    // their draft goes, once they are really gone.
                    let dropped = ws.as_ref().filter(|w| !w.session.dirty().is_empty()).map(|w| (w.session.source.clone(), w.session.revision()));
                    let note = self.replace(ws, *new, out);
                    if let (None, Some((source, revision))) = (&note, dropped) {
                        self.drafts.discarded(&source, revision);
                    }
                    if let Some(note) = note {
                        let mut report = Report::default();
                        report.fail(note);
                        let base = self.delete_layout().sync_dir;
                        self.log.insert(0, Run { title, at: stamp(), base, result: Ok(report) });
                        self.show_result = true;
                    }
                }
            },
            Job::Fonts(run, built) => {
                self.log.insert(0, run);
                self.show_result = true;
                out.fonts = built.map(fonts::to_rs_fonts);
                refresh = false;
            }
            Job::BackupsListed { account, folder, sets } => {
                self.backups = Some(BackupsDialog::new(account, folder, sets));
                refresh = false;
            }
            Job::Restored { mut run, account: a, at, reloaded, revision } => {
                out.toasts.push(self.restore_toast(&run, &self.accounts.label(&a), &at));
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
                self.log.insert(0, run);
            }
            Job::SaveBackupListed { account, at, sets } => {
                match osrs_sync::game_set_of(&sets, at) {
                    Some(set) => self.ask_restore_to_game(ctx, ws, account, set.clone()),
                    // Pruned by "Keep backups" since.
                    None => out.toasts.push(Toast { text: "That backup is no longer kept".into(), kind: ToastKind::Failed, actions: Vec::new() }),
                }
                refresh = false;
            }
            Job::Removed(run, a, removed) => {
                // A clean open session on a removed account is closed; one edited
                // meanwhile keeps its edits.
                if removed && Self::open_for(ws, &a).is_some_and(|w| w.session.dirty().is_empty()) {
                    *ws = None;
                    out.opened = true;
                }
                self.log.insert(0, run);
                self.show_result = true;
            }
            Job::RetentionAsk { keep, doomed, back } => {
                self.retention_ask = Some(RetentionAsk { keep, doomed, back });
                refresh = false;
            }
            // Without root the run itself writes nothing and says so: nothing to warn about.
            Job::PushChecked { dialog, found } => {
                match found.or_else(|r| if r == Refused::NoRoot { Ok(Checked::default()) } else { Err(r) }) {
                    Ok(f) => self.push_confirm(dialog, ws, &f),
                    Err(r) => {
                        let (src, to) = Self::push_choice(&dialog);
                        let (_, title) = self.op_titles(&SyncOp::Push { pc: dialog.pc, src, to });
                        self.refuse(title, Refusal::Sync(r));
                    }
                }
                refresh = false;
            }
            Job::PullChecked { op, found } => {
                match found.or_else(|r| if r == Refused::NoRoot { Ok(Checked::default()) } else { Err(r) }) {
                    Ok(f) if f.is_empty() => self.run(ctx, ws, Action::Sync(op)),
                    Ok(f) => self.pull_confirm(op, &f),
                    Err(r) => {
                        let (_, title) = self.op_titles(&op);
                        self.refuse(title, Refusal::Sync(r));
                    }
                }
                refresh = false;
            }
            Job::DraftChecked { stored, ws: read } => {
                let found = drafts::check(&stored.draft, &read.session);
                self.draft_ask = Some(DraftAsk { stored, ws: read, found });
                // The accounts are read once the question is answered.
                refresh = false;
            }
            Job::DeleteAsk { account, plan } => {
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
                        self.delete = Some(DeleteDialog { account, parts, game, copy, backups, listed, elsewhere, understood: false });
                    }
                }
                refresh = false;
            }
        }
        self.log.truncate(LOG_LEN);
        if refresh {
            let names = std::mem::take(&mut self.names_next);
            self.read_accounts(ctx, names, false);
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
        out
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, ws: &mut Option<Workspace>, items: ItemsInfo) -> Outcome {
        let mut out = Outcome::default();
        let ctx = ui.ctx().clone();
        let idle = self.job.is_none()
            && self.draft_ask.is_none()
            && self.confirm.is_none()
            && self.push.is_none()
            && self.delete.is_none()
            && self.backups.is_none()
            && self.retention_ask.is_none()
            && !self.force_close;

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(FAIL));
                ui.add_space(GAP);
            }
            #[cfg(not(target_os = "android"))]
            if let Some(n) = &self.sync_dir_note {
                widgets::muted(ui, n);
                ui.add_space(GAP);
            }
            self.editing_section(ui, ws, idle);
            ui.add_space(GAP);
            self.actions_section(ui, idle);
            ui.add_space(GAP);
            self.status_section(ui, idle);
            ui.add_space(GAP);
            widgets::panel(ui, None, |ui| {
                widgets::collapsible(ui, "sync-items", "Item list, fonts and menus", true, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if items.busy {
                            ui.spinner();
                            ui.label(RichText::new("Downloading the item list…").color(theme::TEXT));
                        } else {
                            ui.label(RichText::new(crate::app::count_label(items.count, "item")).color(theme::TEXT));
                        }
                    });
                    if let Some(e) = items.error {
                        ui.label(RichText::new(format!("Item list: {e}")).color(FAIL));
                    }
                    let fonts = match items.fonts {
                        4 => "RuneScape fonts in use".to_string(),
                        0 => "RuneScape fonts not built yet; Refresh fonts builds them (until then, fallback fonts are used)".to_string(),
                        n => format!("{n} of 4 RuneScape fonts in use"),
                    };
                    ui.label(RichText::new(fonts).color(theme::TEXT));
                    ui.horizontal_wrapped(|ui| match items.menus.busy {
                        Some(label) => {
                            ui.spinner();
                            ui.label(RichText::new(label).color(theme::TEXT));
                        }
                        None => {
                            ui.label(RichText::new(&items.menus.status).color(theme::TEXT));
                        }
                    });
                    if items.menus.unchecked && items.menus.busy.is_none() {
                        widgets::muted(ui, "Couldn't check for newer menus");
                    }
                    if let Some(id) = items.menus.available.filter(|_| items.menus.busy.is_none()) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(crate::menus::offer(id)).color(theme::TEXT));
                            if button_if(ui, true, "Update menus") {
                                out.refresh_menus = true;
                            }
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        if button_if(ui, !items.busy, "Refresh item list") {
                            out.refresh_items = true;
                        }
                        if button_if(ui, idle, "Refresh fonts") {
                            self.refresh_fonts(&ctx);
                        }
                        if button_if(ui, items.menus.busy.is_none(), "Refresh menus") {
                            out.refresh_menus = true;
                        }
                    });
                    widgets::muted(ui, "Fonts and menus are built from the game cache on archive.openrs2.org.");
                });
            });
            ui.add_space(GAP);
            widgets::panel(ui, None, |ui| {
                widgets::collapsible(ui, "sync-display", "Display", true, |ui| {
                    let mut s = items.labels;
                    widgets::muted(ui, "Herb labels on item slots, like RuneLite's Item Identification.");
                    widgets::checkbox(ui, &mut s.seeds, "Herb seeds");
                    widgets::checkbox(ui, &mut s.herbs, "Herbs");
                    widgets::checkbox(ui, &mut s.grimy, "Grimy herbs");
                    widgets::segmented(ui, &mut s.length, &[(LabelLength::Short, "Short"), (LabelLength::Medium, "Medium")]);
                    if s != items.labels {
                        out.labels = Some(s);
                    }
                });
            });
            ui.add_space(GAP);
            self.retention_section(ui, idle);
            self.log_section(ui);
            self.removed_section(ui, ws, idle);
            ui.add_space(GAP);
            ui.horizontal_wrapped(|ui| {
                widgets::muted(ui, crate::BUILD_LABEL);
                if button_if(ui, true, "Licences") {
                    self.licences = true;
                }
            });
        });
        self.push_dialog(&ctx);
        self.delete_dialog(&ctx, ws);
        self.retention_dialog(&ctx);
        self.licences_dialog(&ctx);
        out
    }

    fn editing_section(&mut self, ui: &mut egui::Ui, ws: &mut Option<Workspace>, idle: bool) {
        let ctx = ui.ctx().clone();
        widgets::panel(ui, Some("Open for editing"), |ui| {
            // Only the phone needs root; the desktop never says it is missing.
            if self.phone && self.no_root {
                if widgets::danger_note(ui, NO_ROOT_NOTE, "Check again", idle) {
                    self.check_root_again(&ctx);
                }
                ui.add_space(GAP);
            }
            match ws.as_ref() {
                None => widgets::muted(ui, "Nothing open."),
                Some(w) => {
                    let s = &w.session;
                    ui.label(RichText::new(self.describe(&s.source, &w.layout, false)).color(theme::HEADING));
                    // Not a Grid or a plain horizontal: those never wrap their text, and
                    // a long status would widen the whole panel past the screen.
                    for k in FileKind::ALL {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(k.file_name()).color(theme::TEXT));
                            if let Some(r) = s.locked_reason(k) {
                                ui.label(RichText::new(format!("not understood, can't be edited ({r})")).color(FAIL));
                            } else if !s.original.contains_key(&k) {
                                ui.label(RichText::new("missing").color(theme::MUTED));
                            } else {
                                ui.label(RichText::new("OK").color(OK));
                            }
                        });
                    }
                }
            }
            ui.separator();
            widgets::muted(ui, PER_ACCOUNT);
            self.account_list(ui, &ctx, ws, idle);
            if self.phone {
                return;
            }
            #[cfg(not(target_os = "android"))]
            {
                ui.separator();
                if button_if(ui, idle, "Open folder…") {
                    self.open_folder_dialog(&ctx, ws);
                }
            }
        });
    }

    /// Every known account by name, with its game folder (if found on this side) and its
    /// working copy in `current/`.
    fn account_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, ws: &mut Option<Workspace>, idle: bool) {
        let all = self.accounts.listed();
        if all.is_empty() {
            // The no-root note above already says why none are found.
            if self.phone && self.no_root {
                return;
            }
            let text = if !self.accounts.read {
                "Reading accounts…"
            } else if !self.accounts.removed_found.is_empty() {
                // This side has accounts, every one removed.
                "All accounts are removed (see Removed accounts)."
            } else {
                "No accounts found yet: log in to the game once, then Refresh."
            };
            widgets::muted(ui, text);
            return;
        }
        for a in all {
            let label = self.accounts.label(&a);
            ui.add_space(2.0);
            let only_backups = self.accounts.backups_only(&a);
            let heading = if only_backups { format!("{label} (backups only)") } else { label.clone() };
            ui.label(RichText::new(heading).color(theme::TEXT));
            let (mut game, mut copy, mut backups, mut remove) = (false, false, false, false);
            let found = self.accounts.found.contains(&a);
            let has_backups = self.accounts.backups.contains(&a);
            ui.horizontal_wrapped(|ui| {
                if found {
                    game = named_button_if(ui, idle, "Game folder", &format!("Open {label} game folder"));
                }
                if !only_backups {
                    copy = named_button_if(ui, idle, "Copy in current/", &format!("Open {label} copy"));
                }
                if has_backups {
                    backups = named_button_if(ui, idle, "Backups…", &format!("Show backups of {label}"));
                }
                remove = named_button_if(ui, idle, "Remove…", &format!("Remove {label}"));
            });
            if backups {
                self.ask_backups(ctx, a);
                continue;
            }
            if remove {
                self.ask_remove(ws, a);
                continue;
            }
            // It deletes everything of the account's here, so every row has one.
            if delete_row(ui, idle, &label) {
                self.ask_delete(ctx, ws, a);
                continue;
            }
            if game || copy {
                let Some(l) = self.sync_layout() else { return };
                let target = if game { SaveTarget::Game(a) } else { SaveTarget::current(&l, &a) };
                self.request_open(ctx, ws, target, l);
            }
        }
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
                    ui.add_space(2.0);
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
            .set_title("Choose the bankstander folder (the one holding current/)")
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
        let Some(dir) = rfd::FileDialog::new().set_title("Open a current/ folder or a game folder").pick_folder() else {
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
            None => self.error = Some("Choose the bankstander folder first: backups of this folder go there.".into()),
        }
    }

    fn status_section(&mut self, ui: &mut egui::Ui, idle: bool) {
        widgets::panel(ui, None, |ui| {
            widgets::collapsible(ui, "sync-status", "Game files", true, |ui| {
                let sides: &[Place] = if self.phone { &[Place::U0, Place::U10] } else { &[Place::Pc] };
                for problem in &self.accounts.problems {
                    ui.label(RichText::new(problem).color(FAIL));
                }
                for p in sides {
                    // A failed read isn't "no accounts": the problem is shown above.
                    if self.accounts.read && self.accounts.problems.is_empty() && !self.accounts.found.iter().any(|a| a.place == *p) {
                        if self.accounts.removed_found.iter().any(|a| a.place == *p) {
                            widgets::muted(ui, format!("All accounts on {} are removed.", p.label()));
                        } else {
                            widgets::muted(ui, format!("No accounts found on {}", p.label()));
                        }
                    }
                }
                // Each account's name, then its files: the date under the file name, the
                // size beside it (more columns don't fit a phone).
                for a in &self.accounts.found {
                    ui.label(RichText::new(self.accounts.label(a)).text_style(theme::label_style()).color(theme::HEADING));
                    egui::Grid::new(("status", a.key())).striped(true).spacing(vec2(14.0, 6.0)).show(ui, |ui| {
                        for r in self.status.iter().filter(|r| r.account == *a) {
                            let (size, note) = match &r.info {
                                Ok(Some(i)) => (RichText::new(format!("{} B", i.size)).color(theme::TEXT), modified(r)),
                                Ok(None) => (RichText::new("missing").color(theme::MUTED), String::new()),
                                Err(e) => (RichText::new("couldn't check").color(FAIL), e.clone()),
                            };
                            ui.vertical(|ui| {
                                let line = |ui: &mut egui::Ui, t: RichText| ui.add(egui::Label::new(t).wrap_mode(egui::TextWrapMode::Extend));
                                line(ui, RichText::new(r.kind.file_name()).color(theme::TEXT));
                                if !note.is_empty() {
                                    line(ui, RichText::new(note).small().color(theme::MUTED));
                                }
                            });
                            ui.label(size);
                            ui.end_row();
                        }
                    });
                    ui.add_space(4.0);
                }
                if button_if(ui, idle, "Refresh") {
                    let ctx = ui.ctx().clone();
                    self.refresh_accounts(&ctx);
                }
            });
        });
    }

    fn actions_section(&mut self, ui: &mut egui::Ui, idle: bool) {
        let ctx = ui.ctx().clone();
        widgets::panel(ui, Some("Sync"), |ui| {
            if self.phone {
                self.phone_sync_buttons(ui, &ctx, idle);
                return;
            }
            #[cfg(not(target_os = "android"))]
            {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("bankstander folder").color(theme::LABEL));
                    match &self.sync_dir {
                        Some(d) => ui.label(RichText::new(d.display().to_string()).color(theme::TEXT)),
                        None => ui.label(RichText::new("not chosen").color(FAIL)),
                    };
                    if button_if(ui, idle, "Choose…") && self.ask_sync_dir() {
                        // Its copies are push sources. The note outlives this refresh only.
                        let note = self.sync_dir_note.take();
                        self.refresh_accounts(&ctx);
                        self.sync_dir_note = note;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if button_if(ui, idle, "Pull PC") && (self.sync_dir.is_some() || self.ask_sync_dir()) {
                        self.ask_pull(&ctx, SyncOp::PullPc);
                    }
                    if button_if(ui, idle, "Push PC…") && (self.sync_dir.is_some() || self.ask_sync_dir()) {
                        self.open_push(true);
                    }
                });
                widgets::muted(
                    ui,
                    "Pull PC: each PC account -> current/pc-<id>/. Push PC: choose a copy (a phone account's too) and the PC accounts to write it to.",
                );
            }
        });
    }

    /// Pull and Push… (the phone).
    fn phone_sync_buttons(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, idle: bool) {
        ui.horizontal_wrapped(|ui| {
            if button_if(ui, idle, "Pull") {
                self.ask_pull(ctx, SyncOp::Pull);
            }
            if button_if(ui, idle, "Push…") {
                self.open_push(false);
            }
        });
        widgets::muted(ui, "Pull: every account on both profiles -> its copy in current/. Push: choose a copy and the accounts to write it to (close the game first).");
    }

    /// "Keep backups": "Forever" or "Custom" (keep that many, at least 5), and Apply. A
    /// setting that would delete backups asks first (see `ask_retention`).
    fn retention_section(&mut self, ui: &mut egui::Ui, idle: bool) {
        let ctx = ui.ctx().clone();
        let no_folder = self.layout().is_none();
        let mut apply = None;
        widgets::panel(ui, None, |ui| {
            widgets::collapsible(ui, "sync-retention", "Keep backups", true, |ui| {
                let Some(saved) = self.keep else {
                    let text = if no_folder {
                        "Choose the bankstander folder first: the setting is kept there."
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

    fn log_section(&mut self, ui: &mut egui::Ui) {
        if self.log.is_empty() {
            return;
        }
        ui.add_space(GAP);
        let accounts = &self.accounts;
        let label = |a: &AccountId| accounts.label(a);
        // The game's process is often still cached after the user left it: offer to stop it.
        let (phone, idle) = (self.phone, self.job.is_none() && !self.force_close);
        let mut ask_force = false;
        let r = widgets::panel(ui, Some("Results"), |ui| {
            for (n, run) in self.log.iter().enumerate() {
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
                                (Some(Subject::Backup(_) | Subject::BackupThere(_) | Subject::BackedUp { .. } | Subject::Skipped { .. }), true) => theme::MUTED,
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
        self.force_close |= ask_force;
        if std::mem::take(&mut self.show_result) {
            r.scroll_to_me(Some(egui::Align::TOP));
        }
    }

}

/// The push dialog's source (`None`: each its own) and targets with their ticks.
#[cfg(test)]
pub(crate) type PushChoice = (Option<AccountId>, Vec<(AccountId, bool)>);

#[cfg(test)]
impl SyncScreen {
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
        self.status = status;
        self.log.insert(0, Run { title: title.into(), at: at.into(), base, result: Ok(report) });
    }

    /// Finishes a "Refresh fonts" run with `result`, as the background job would.
    pub(crate) fn finish_fonts_for_test(&mut self, result: Result<Vec<(Face, Vec<u8>)>, fonts::RefreshError>) {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(fonts_job(self.fonts_dir.clone(), result)).unwrap();
        self.job = Some(("Downloading the RuneScape fonts…".into(), rx));
    }

    /// Starts a job that panics with `message`.
    pub(crate) fn start_panicking_job_for_test(&mut self, ctx: &egui::Context, message: &'static str) {
        self.start(ctx, "Testing…", move |_| panic!("{message}"));
    }

    /// A job whose thread is gone without sending anything.
    pub(crate) fn start_vanished_job_for_test(&mut self) {
        let (_, rx) = std::sync::mpsc::channel();
        self.job = Some(("Vanishing…".into(), rx));
    }

    /// Starts a job that runs until the returned handle is dropped.
    pub(crate) fn start_held_job_for_test(&mut self) -> Box<dyn std::any::Any> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.job = Some(("Holding…".into(), rx));
        Box::new(tx)
    }

    /// Finishes a restore of `a` with `report`, as the background job would, having read
    /// the open session again; it was at `revision` when the restore began.
    pub(crate) fn finish_restore_for_test(&mut self, a: AccountId, report: Report, reloaded: Workspace, revision: u64) {
        let (tx, rx) = std::sync::mpsc::channel();
        let run = Run { title: format!("Restore {}", self.accounts.label(&a)), at: stamp(), base: reloaded.layout.sync_dir.clone(), result: Ok(report) };
        tx.send(Job::Restored { run, account: a, at: "2026-12-07 18:52:04".into(), reloaded: Some(Box::new(reloaded)), revision }).unwrap();
        self.job = Some(("Restoring…".into(), rx));
    }

    /// Starts saving `ws` as the confirm's Save does (the job's result is taken in by a
    /// later frame, so a test can edit the session meanwhile).
    pub(crate) fn save_for_test(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        self.run(ctx, ws, Action::Save);
    }

    /// Starts opening `target` as an Open button does (with no unsaved changes to ask about).
    pub(crate) fn open_for_test(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, target: SaveTarget, layout: Layout) {
        self.run(ctx, ws, Action::Open(target, layout));
    }

    /// Starts pushing `src` to the phone accounts `to`, as a confirmed push does.
    pub(crate) fn push_for_test(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, src: PushSource, to: Vec<AccountId>) {
        self.run(ctx, ws, Action::Sync(SyncOp::Push { pc: false, src, to }));
    }

    /// The next folder pick answers `dir` instead of opening the dialog.
    pub(crate) fn pick_sync_dir_for_test(&mut self, dir: PathBuf) {
        self.picked_for_test = Some(dir);
    }

    /// The desktop sync folder in use.
    pub(crate) fn sync_dir_for_test(&self) -> Option<&Path> {
        self.sync_dir.as_deref()
    }

    /// Shows the phone's controls (Android's) on desktop.
    pub(crate) fn set_phone_for_test(&mut self) {
        self.phone = true;
    }

    /// Runs in Results.
    pub(crate) fn log_len_for_test(&self) -> usize {
        self.log.len()
    }

    /// Every job uses `fs` instead of the platform's; the layout stays the platform's.
    pub(crate) fn use_fs_only_for_test(&mut self, fs: Arc<osrs_sync::MemFs>) {
        self.fs.shared = Some(fs);
    }

    /// Every job uses `fs`, and pull/push/status use `l`, instead of the platform's.
    pub(crate) fn use_fs_for_test(&mut self, fs: Arc<osrs_sync::MemFs>, l: Layout) {
        self.fs.shared = Some(fs);
        self.layout_override = Some(l);
    }

    /// Names for the accounts, as if read.
    pub(crate) fn set_names_for_test(&mut self, names: Vec<(AccountId, Option<String>)>) {
        self.accounts.names = names.into_iter().collect();
        self.accounts.relabel();
    }

    /// The push dialog's source and targets, if it is open.
    pub(crate) fn push_dialog_for_test(&self) -> Option<PushChoice> {
        self.push.as_ref().map(|d| (d.source.clone(), d.targets.clone()))
    }

    /// The line texts of run `n` in Results (0 is the newest), as shown.
    pub(crate) fn run_lines_for_test(&self, n: usize) -> Vec<String> {
        let run = &self.log[n];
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

    pub(crate) fn busy_for_test(&self) -> bool {
        self.job.is_some()
    }

    /// Scrolls the results into view on the next frame, as a finished run does.
    pub(crate) fn scroll_to_results_for_test(&mut self) {
        self.show_result = true;
    }
}
