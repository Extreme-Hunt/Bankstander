//! The app's controller: the accounts, their files and the jobs on them, apart from how
//! the screens draw them. It finds the accounts, opens, saves (asking first when the game
//! changed a file that has edits), copies, restores, removes and deletes; keeps the
//! Results log and "Keep backups"; asks about drafts at start-up; and holds the questions
//! (the dialogs' contents) its flows ask, which the Accounts screen draws and answers.
//! [`Controller::poll`] takes in what finished; the app hands the [`Outcome`] on.
//!
//! Every file operation runs on a background thread (root commands and disk access
//! can be slow); one at a time, with the buttons disabled meanwhile. That includes
//! finding the Jagex accounts and reading their names. Nothing here draws: a finished
//! job asks for a frame through [`Repaint`].

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use osrs_fonts::Face;
use osrs_sync::removed::{self, BringBack};
use osrs_sync::retention::{self, Keep};
use osrs_sync::{rel_to, AccountId, BackupSet, DeleteParts, DeletePlan, End, EntryKind, FileKind, Fs, Layout, Place, PushSource, Refused, Report, SaveTarget, StatusRow, Subject};
// What a check before a copy found (`drafts::Found` is the start-up draft's).
use osrs_sync::Found as Checked;

use crate::background::{spawn, Repaint};
use crate::drafts::{self, Found, Keeper, Stored};
use crate::fonts;
use crate::session::{self, Area, Session, Workspace};
use crate::fonts::RsFonts;

mod accounts;
mod jobs;
mod ops;
mod poll;
mod prompts;
pub(crate) mod report;
mod save;
#[cfg(test)]
mod test_hooks;
mod toasts;
mod versions;

use accounts::*;
use jobs::*;
use prompts::*;
use report::{line_text, refusal_line};

pub(crate) use accounts::{place_label, Accounts};
#[cfg_attr(not(target_os = "android"), allow(unused_imports))]
pub(crate) use jobs::jobs_running;
pub(crate) use toasts::{running_text, when_stamp, FORCE_CLOSE};
#[cfg(test)]
pub(crate) use prompts::size_text;
pub(crate) use jobs::{FsMaker, Refusal, Run};
pub(crate) use prompts::{area_list, copy_source_line, copy_words, retention_rows, BackupsDialog, Confirm, CopyDialog, DeleteDialog, DraftAnswer, DraftAsk, DraftBlock, Prompts, RetentionAsk};
pub(crate) use toasts::{Toast, ToastAction, ToastKind};
pub(crate) use versions::VersionAsk;
#[cfg(test)]
pub(crate) use prompts::{set_time_calls, set_time_calls_reset};

/// The open session as the account chip shows it.
#[derive(Debug, Clone)]
pub(crate) struct ChipLabel {
    /// Line 1, cut when there is no room: the account, a copy's "Copy 17 Dec 12:58", a
    /// folder's name ("mine/"), or "No account open".
    pub name: String,
    /// Line 2's start, before [`Self::place`]: the account a copy is of. Empty for every
    /// other session.
    pub owner: String,
    /// Line 2 (after the owner): the profile, or "Folder" for a folder that is no
    /// account's. Empty: the chip has one line.
    pub place: String,
    /// The open session is the game's own files (true too with nothing open). Else line 2
    /// ends in [`NOT_LIVE`], in the warning colour, and the chip's menu offers "Back to the
    /// live game".
    pub live: bool,
}

/// The end of line 2 of a session that is not the game's own files.
const NOT_LIVE: &str = "not the live game";

impl ChipLabel {
    /// A chip of one line, live: `name`.
    pub(crate) fn one_line(name: String) -> ChipLabel {
        ChipLabel { name, owner: String::new(), place: String::new(), live: true }
    }

    /// Line 2's parts, in order: the owner, the place, and [`NOT_LIVE`] when not live.
    pub(crate) fn line2_parts(&self) -> Vec<&str> {
        let not_live = (!self.live).then_some(NOT_LIVE);
        [self.owner.as_str(), self.place.as_str()].into_iter().filter(|s| !s.is_empty()).chain(not_live).collect()
    }

    /// Line 2 whole: its parts, " · " between them.
    pub(crate) fn line2(&self) -> String {
        self.line2_parts().join(" · ")
    }

    /// The chip on one line: its accessible name, and how dialogs name the session.
    pub(crate) fn read_as(&self) -> String {
        let line2 = self.line2();
        if line2.is_empty() {
            self.name.clone()
        } else {
            format!("{} · {line2}", self.name)
        }
    }
}

/// Runs kept in the log, newest first.
const LOG_LEN: usize = 12;

/// After a restore, when the session open in the editor was edited while it ran.
const NOT_RELOADED: &str = "your open session was edited while it restored and was not reloaded; Discard to see the restored files.";

/// After a copy wrote files of the open session, which has unsaved edits.
const NOT_RELOADED_RUN: &str =
    "open with unsaved changes, so it was not reloaded; Discard to see the new files. Saving writes your open version over them.";

/// After a save, when the session was edited while it ran (on another screen).
const EDITED_WHILE_SAVING: &str = "changes made while saving are kept and not saved yet; Save again to write them.";

/// In the confirms of a restore and of a copy.
const BACKS_UP: &str = "The game's current files are backed up first.";

/// While Copy checks that the game is closed.
const CHECKING_CLOSED: &str = "Checking that the game is closed…";

/// While Copy checks what changed in the targets since the last copy.
const CHECKING: &str = "Checking for changes since the last copy…";

/// The Results title of a change to "Keep backups".
const KEEP_TITLE: &str = "Keep backups";

/// What a running "Refresh fonts" says it is doing (the job strip, and Settings' Fonts row).
pub(crate) const FONTS_JOB: &str = "Downloading the RuneScape fonts…";

/// Where an operation gets its instant: backups are named in UTC, to the second, so the
/// instant is too (a save's `at` finds its own backups again, see `restore_save`). Tests
/// move it on instead of waiting for the next second.
#[derive(Clone, Default)]
struct Clock {
    #[cfg(test)]
    skew: Arc<std::sync::atomic::AtomicI64>,
}

impl Clock {
    fn now(&self) -> chrono::DateTime<chrono::Utc> {
        use chrono::SubsecRound;
        let now = chrono::Utc::now().trunc_subsecs(0);
        #[cfg(test)]
        let now = now + chrono::Duration::seconds(self.skew.load(std::sync::atomic::Ordering::SeqCst));
        now
    }

    /// Moves the clock `secs` on, so the next operation has a second of its own.
    #[cfg(test)]
    fn advance(&self, secs: i64) {
        self.skew.fetch_add(secs, std::sync::atomic::Ordering::SeqCst);
    }
}

/// What [`sync_op`] runs, on its own or after a save.
#[derive(Debug, Clone)]
enum SyncOp {
    /// "Copy settings to accounts…": `from`'s copy refreshed from its game files, then
    /// its files of `kinds` (the Copy dialog's ticks) pushed to exactly the accounts `to`
    /// the confirm listed (this device's). `from_copy`: `from` has no game folder on this
    /// device (the phone's copy on the desktop, the PC's on the phone): its copy is
    /// pushed as it is, never refreshed or written.
    Copy { from: AccountId, to: Vec<AccountId>, kinds: Vec<FileKind>, from_copy: bool },
}

impl SyncOp {
    /// The accounts whose files it may change: the source's copy, the targets' game files.
    fn accounts(&self) -> Vec<AccountId> {
        let SyncOp::Copy { from, to, .. } = self;
        std::iter::once(from).chain(to).cloned().collect()
    }
}

/// What a confirmed dialog (or a button without one) runs.
#[derive(Debug, Clone)]
enum Action {
    Sync(SyncOp),
    /// Save the open session, then (only if every write succeeded) run the copy
    /// ("Save and copy").
    SaveThen(SyncOp),
    /// A copy target is open with unsaved edits: save them, then (if that went through)
    /// go on to the copy's confirm.
    SaveThenCheckCopy(CopyDialog),
    /// A copy target is open with unsaved edits: drop them, then go on to the confirm.
    DiscardThenCheckCopy(CopyDialog),
    Open(SaveTarget, Layout),
    /// Restore the files of the backups `set` of the kinds `only` into `account`'s game
    /// files (its copy follows for those kinds only); the whole set is kept by the prune.
    /// `time`: the set's time as the dialog showed it, for the toast.
    Restore { account: AccountId, set: BackupSet, only: Vec<FileKind>, time: String },
    /// Save the open session, then (only if every write succeeded) the same restore.
    SaveThenRestore { account: AccountId, set: BackupSet, only: Vec<FileKind>, time: String },
    /// Save the open session, then (only if every write succeeded) open that.
    SaveThenOpen(SaveTarget, Layout),
    /// Close the open session (nothing open after it), its unsaved changes dropped.
    Close,
    /// Save the open session, then (only if every write succeeded) close it.
    SaveThenClose,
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
    /// Answered "Keep my changes" where the game's version can be merged with, and the
    /// clashes asked about: merged (the user's version of what clashed) before the save,
    /// or asked about again if the game's version has changed what clashes.
    keep: Vec<(FileKind, Vec<String>)>,
    /// What "Save first" goes on with after the save; Cancel drops it.
    then: Option<Then>,
}

/// A file the game changed that has unsaved edits, before a save: what the user and the
/// game both changed (see `Session::merge_with_disk`), or `None` when the game's version
/// can't be merged with (it doesn't read, say, or is `gone`: deleted). `versions`: the
/// game's file is now in another version than the one read (mine, the game's): it is
/// never merged with or written over.
#[derive(Debug, Clone)]
struct Conflict {
    kind: FileKind,
    clashes: Option<Vec<String>>,
    gone: bool,
    versions: Option<(String, String)>,
}

impl Conflict {
    /// `kind` merged with the game's version on a copy of `s`: the merged copy when it is
    /// clean, or when its clashes are `asked` (already answered "Keep my changes"); else
    /// what to ask about.
    fn merge(s: &Session, fs: &dyn Fs, l: &Layout, kind: FileKind, asked: Option<&[String]>) -> Result<Session, Conflict> {
        let mut trial = s.clone();
        match trial.merge_from_disk(fs, l, kind) {
            Some(m) if m.clean() || asked == Some(m.clashes.as_slice()) => Ok(trial),
            m => {
                let path = session::file_path(l, &s.source, kind);
                let gone = path.as_ref().is_some_and(|p| matches!(fs.info(p), Ok(None)));
                let versions = path.and_then(|p| fs.read(&p).ok()).and_then(|disk| s.version_clash(kind, &disk));
                Err(Conflict { kind, clashes: m.map(|m| m.clashes), gone, versions })
            }
        }
    }
}

/// What "Save first" goes on with once the save has gone through.
#[derive(Debug, Clone)]
enum Then {
    /// That restore (the set's time as shown last).
    Restore(AccountId, Box<BackupSet>, Vec<FileKind>, String),
    /// The copy's change check and confirm.
    CheckCopy(CopyDialog),
    /// Opening that.
    Open(SaveTarget, Layout),
    /// Closing the session.
    Close,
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
            Then::Close => "Not closed",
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

/// What changed this frame, for the rest of the app.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    /// A new session replaced the old one.
    pub opened: bool,
    /// The open session's files of these kinds were read again (the game changed them):
    /// only the views of those files start afresh.
    pub reloaded: Vec<FileKind>,
    /// An account (or folder) was opened as asked: show its swaps.
    pub edit: bool,
    /// Show Settings at Game folder (desktop without the PC client).
    pub settings: bool,
    pub refresh_items: bool,
    /// Freshly built RuneScape fonts to install.
    pub fonts: Option<RsFonts>,
    /// "Refresh menus" was pressed.
    pub refresh_menus: bool,
    /// The Display settings were changed.
    pub display: Option<crate::settings::DisplaySettings>,
    /// The Display settings as the settings file was just read (with this run's changes
    /// on top): put in use, not saved.
    pub display_read: Option<crate::settings::DisplaySettings>,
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

/// What waits for no job to run and no dialog to be open (see `poll`).
#[derive(Default)]
struct Deferred {
    /// The app came back to the foreground meanwhile: the disk check follows.
    disk_check: bool,
    /// A toast's button pressed meanwhile: done then.
    toast: Option<ToastAction>,
    /// The first start's Build pressed meanwhile: the fonts' refresh, kept apart from
    /// `toast` so a later button can't drop it (the offer isn't made again).
    fonts: bool,
    /// The game folder changed in the settings file: the accounts are read again.
    accounts: bool,
    /// A close asked for (with nothing to save, or "Save first" saved): the session
    /// closes, unless it has unsaved changes by then (edited meanwhile).
    close: bool,
}

/// The app's controller (see the module doc). The app owns it and hands it the open
/// session (`ws`) for each call; the screens draw from it and call it.
pub(crate) struct Controller {
    fs: FsMaker,
    /// Asks for a frame when a job finishes.
    repaint: Repaint,
    /// The sync folder (holds `current/` and `osrs_backups/`), desktop only.
    #[cfg(not(target_os = "android"))]
    pub(crate) sync_dir: Option<PathBuf>,
    /// Said when the picked folder was inside the sync folder and its parent was used.
    #[cfg(not(target_os = "android"))]
    sync_dir_note: Option<String>,
    /// Used instead of opening the folder dialog (UI tests).
    #[cfg(all(test, not(target_os = "android")))]
    picked_for_test: Option<PathBuf>,
    /// Settings > Game folder: the PC client's folder in use, desktop only.
    #[cfg(not(target_os = "android"))]
    game: crate::game_folder::GameFolder,
    /// How Auto finds the PC client's folders (tests give their own).
    #[cfg(not(target_os = "android"))]
    find_clients: crate::game_folder::Find,
    /// Used instead of opening the game folder dialog (UI tests).
    #[cfg(all(test, not(target_os = "android")))]
    picked_game_for_test: Option<PathBuf>,
    /// The start folder, opened once the first account read has looked for the game
    /// folder (so a PC client account folder opens as that account).
    #[cfg(not(target_os = "android"))]
    start_after_look: Option<PathBuf>,
    /// The running job is an account read that looks for the game folder.
    #[cfg(not(target_os = "android"))]
    looking: bool,
    /// The accounts, and what the last account read found.
    pub(crate) accounts: Accounts,
    /// Read the names again when the running job is done (a restore).
    names_next: bool,
    /// Used instead of the platform's layout (the UI tests' in-memory folders).
    #[cfg(test)]
    layout_override: Option<Layout>,
    clock: Clock,
    jobs: JobSlot,
    results: Results,
    /// The questions asked now (the dialogs open), which the Accounts screen draws.
    pub(crate) prompts: Prompts,
    /// Why the last button did nothing, if it didn't.
    error: Option<String>,
    /// Where "Refresh fonts" saves the built fonts.
    fonts_dir: PathBuf,
    /// Where "Refresh fonts" gets the faces: the game cache on OpenRS2 (tests swap in
    /// their own).
    pub(crate) fonts_fetch: fonts::Fetch,
    /// The settings (`crate::settings`): as the app uses them, and their saving.
    prefs: crate::settings::Prefs,
    /// The app's own settings folder: the desktop's settings while no sync folder is
    /// chosen.
    settings_dir: PathBuf,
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
    /// The folder to open once the start-up question is answered (desktop). Written on
    /// Android too (`begin`, a draft's restore), but read only on the desktop.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    start_dir: Option<PathBuf>,
    /// The start's reopening of the account opened live last.
    reopen: StartReopen,
    /// The Undo of the last "Remove from list".
    remove_undo: RemoveUndo,
    /// What waits for no job to run and no dialog to be open.
    due: Deferred,
    /// The file versions bankstander doesn't know that the user said to edit anyway
    /// ("Continue"), kept in the settings file.
    accepted: crate::versions::Accepted,
    /// The versions answered "Not now" in this run, per format: not asked about again
    /// until "Edit anyway…".
    declined: Vec<(crate::versions::Format, String)>,
}

impl Controller {
    /// `repaint` asks for a frame when a job finishes. The settings are read from
    /// `settings` (the app's private paths) and the sync folder (see
    /// `settings::Prefs::new`).
    pub(crate) fn new(
        fs: FsMaker,
        repaint: Repaint,
        #[cfg_attr(target_os = "android", allow(unused_variables))] sync_dir: Option<PathBuf>,
        fonts_dir: PathBuf,
        settings: crate::settings::LocalPaths,
        drafts: Arc<Keeper>,
    ) -> Controller {
        #[cfg(target_os = "android")]
        let sync = Some(Layout::android_default().sync_dir);
        #[cfg(not(target_os = "android"))]
        let sync = sync_dir.clone();
        let settings_dir = settings.dir.clone();
        let target = match sync {
            Some(dir) => crate::settings::Target::Sync { fs: fs.clone(), dir },
            None => crate::settings::Target::Local(settings_dir.clone()),
        };
        let wait = crate::settings::write_after(&target, crate::settings::phone());
        let prefs = crate::settings::Prefs::new(settings, &target, wait);
        prefs.writer().set_repaint(repaint.clone());
        let accepted = crate::versions::Accepted::from_doc(prefs.doc());
        let last_account = crate::settings::last_account(prefs.doc());
        #[cfg(not(target_os = "android"))]
        let find_clients = crate::game_folder::find_here();
        // Looked for by the first account read, off the UI thread.
        #[cfg(not(target_os = "android"))]
        let game = crate::game_folder::GameFolder::unlooked(prefs.doc());
        Controller {
            fs,
            repaint,
            #[cfg(not(target_os = "android"))]
            sync_dir,
            #[cfg(not(target_os = "android"))]
            sync_dir_note: None,
            #[cfg(all(test, not(target_os = "android")))]
            picked_for_test: None,
            #[cfg(not(target_os = "android"))]
            game,
            #[cfg(not(target_os = "android"))]
            find_clients,
            #[cfg(all(test, not(target_os = "android")))]
            picked_game_for_test: None,
            #[cfg(not(target_os = "android"))]
            start_after_look: None,
            #[cfg(not(target_os = "android"))]
            looking: false,
            accounts: Accounts::default(),
            names_next: true,
            #[cfg(test)]
            layout_override: None,
            clock: Clock::default(),
            jobs: JobSlot::default(),
            results: Results::default(),
            prompts: Prompts::default(),
            error: None,
            toasts: Vec::new(),
            saved_at: Vec::new(),
            phone: cfg!(target_os = "android"),
            drafts,
            draft_queue: VecDeque::new(),
            keep: None,
            start_dir: None,
            reopen: StartReopen { last: last_account, ..StartReopen::default() },
            fonts_dir,
            fonts_fetch: osrs_fonts::fetch_fonts,
            settings_dir,
            prefs,
            remove_undo: RemoveUndo::Idle,
            due: Deferred::default(),
            accepted,
            declined: Vec::new(),
        }
    }

    /// The layout for copies, backups and status, if one is known.
    pub(crate) fn layout(&self) -> Option<Layout> {
        #[cfg(test)]
        if let Some(l) = &self.layout_override {
            return Some(l.clone());
        }
        // The phone's controls (Android, or its layout in desktop tests).
        if self.phone {
            return Some(Layout::android_default());
        }
        #[cfg(not(target_os = "android"))]
        let l = self.sync_dir.clone().map(|s| Layout::desktop(s, self.pc_users()));
        #[cfg(target_os = "android")]
        let l = None;
        l
    }

    /// The PC client's `users/` folder in use (Settings > Game folder), if any.
    pub(crate) fn pc_users(&self) -> Option<PathBuf> {
        #[cfg(not(target_os = "android"))]
        let users = self.game.users();
        #[cfg(target_os = "android")]
        let users = None;
        users
    }

    /// The layout without a sync folder (the desktop before one is chosen): the game
    /// folders only.
    pub(crate) fn game_layout(&self) -> Layout {
        self.layout().unwrap_or_else(|| Layout::desktop(PathBuf::new(), self.pc_users()))
    }

    /// Where the settings are written: the sync folder, else (the desktop before one is
    /// chosen) the app's own settings folder.
    pub(crate) fn settings_target(&self) -> crate::settings::Target {
        match self.layout().filter(Layout::has_sync_dir) {
            Some(l) => crate::settings::Target::Sync { fs: self.fs.clone(), dir: l.sync_dir },
            None => crate::settings::Target::Local(self.settings_dir.clone()),
        }
    }

    /// The settings as the app uses them (see `settings::Prefs`).
    pub(crate) fn settings(&self) -> &osrs_sync::settings::Doc {
        self.prefs.doc()
    }

    /// Whether the settings were read from where they are kept (on the phone: once the
    /// first account read is in).
    pub(crate) fn settings_known(&self) -> bool {
        self.prefs.known()
    }

    /// Changes the settings now, and saves them soon (off the UI thread).
    pub(crate) fn save_settings(&mut self, edits: crate::settings::Edits) {
        let target = self.settings_target();
        self.prefs.set(target, edits);
    }

    /// Writes the settings changes not written yet, and waits for it.
    #[cfg(test)]
    pub(crate) fn flush_settings(&self) {
        self.prefs.writer().flush();
    }

    /// The app exits: writes the settings changes not written yet (the desktop waits for
    /// it; the phone never waits for root, see `settings::Writer::finish`).
    pub(crate) fn finish_settings(&self) {
        self.prefs.writer().finish();
    }

    /// Makes the settings writer the one the Android lifecycle hook kicks.
    pub(crate) fn install_settings_writer(&self) {
        self.prefs.writer().install();
    }

    /// Takes in the settings file as an account read found it: the file versions to edit,
    /// the account opened last and (for the app) the Display settings follow it, with
    /// this run's changes on top.
    fn settings_read(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, doc: osrs_sync::settings::Doc) {
        let target = self.settings_target();
        self.prefs.read(&target, doc);
        let accepted = crate::versions::Accepted::from_doc(self.prefs.doc());
        if accepted != self.accepted {
            self.accepted = accepted;
            if let Some(w) = ws {
                w.session.set_versions(self.accepted.versions());
            }
            self.apply_held(ws, out);
        }
        if let Some(a) = crate::settings::last_account(self.prefs.doc()) {
            self.reopen.last = Some(a);
        }
        out.display_read = Some(crate::settings::DisplaySettings::from_doc(self.prefs.doc()));
    }

    /// Keeps `a` as the account opened live last: the next start opens it again.
    fn remember_last(&mut self, a: &AccountId) {
        if self.reopen.last.as_ref() != Some(a) {
            self.save_settings(crate::settings::last_account_edit(a));
            self.reopen.last = Some(a.clone());
        }
    }

    /// The layout for copies and opening, asking for the desktop sync folder if it isn't
    /// chosen yet; `None` (and said so) if there still is none.
    pub(crate) fn sync_layout(&mut self) -> Option<Layout> {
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

    pub(crate) fn busy(&self) -> bool {
        self.jobs.job.is_some()
    }

    /// What the running job says it is doing ("Copying…"), if one runs: the job strip
    /// and the desktop's held close show it.
    pub(crate) fn job_label_any(&self) -> Option<&str> {
        self.jobs.job.as_ref().map(|(label, _)| label.as_str())
    }

    /// The open session as one line ("Test Main · Personal"), or "No account open".
    pub(crate) fn open_label(&self, ws: &Option<Workspace>) -> String {
        self.open_chip(ws).read_as()
    }

    /// The open session as the session bar's account chip shows it: the account and its
    /// profile; a copy of an account in `current/` as "Copy 17 Dec 12:58" over "Test Main ·
    /// Personal · not the live game" (when its files were last written, if known); another
    /// folder by its name over "Folder · not the live game"; or "No account open".
    pub(crate) fn open_chip(&self, ws: &Option<Workspace>) -> ChipLabel {
        let Some(w) = ws else { return ChipLabel::one_line("No account open".into()) };
        let live = |a: &AccountId| ChipLabel { name: self.accounts.short(a), owner: String::new(), place: place_label(a.place).into(), live: true };
        let dir = match &w.session.source {
            SaveTarget::Game(a) => return live(a),
            SaveTarget::Folder { dir, .. } => dir,
        };
        // A folder that is an account's game folder is that account, live.
        if let Some(a) = self.accounts.all().into_iter().find(|a| Self::is_game_of(w, a)) {
            return live(&a);
        }
        match self.copy_of(ws) {
            Some(a) => {
                let name = match w.copy_at {
                    Some(at) => format!("Copy {}", when_stamp(at, chrono::Utc::now(), &chrono::Local, false)),
                    None => "Copy".into(),
                };
                ChipLabel { name, owner: self.accounts.short(&a), place: place_label(a.place).into(), live: false }
            }
            None => ChipLabel { name: folder_name(dir), owner: String::new(), place: "Folder".into(), live: false },
        }
    }

    /// Why Save can't run now, if it can't: nothing to save, a job running, or an edit
    /// that can't be written (named, with its text and where it is: it's the user's own). A file not
    /// understood doesn't stop it: it is simply not written.
    pub(crate) fn save_blocker(&self, ws: &Option<Workspace>) -> Option<String> {
        let Some(w) = ws.as_ref().filter(|w| w.session.changes() > 0) else {
            return Some("Nothing to save".into());
        };
        if let Some(job) = self.job_label_any() {
            return Some(format!("Busy: {job}"));
        }
        w.session.save_error()
    }

    /// The account opened live last, which the next start opens again.
    #[cfg(test)]
    pub(crate) fn last_account(&self) -> Option<&AccountId> {
        self.reopen.last.as_ref()
    }

    /// Whether a save of `source` went through since its session was at `revision`: an
    /// edit made then is saved, and is not undone. Another source's save doesn't count.
    pub(crate) fn saved_since(&self, source: &SaveTarget, revision: u64) -> bool {
        self.saved_at.iter().any(|(s, saved)| s == source && *saved >= revision)
    }

    /// Scrolls Results into view the next time Settings is shown (a toast's Details).
    pub(crate) fn show_results(&mut self) {
        self.results.scroll = true;
    }

    /// A toast's button: done now if nothing runs and no dialog is open, else kept and done
    /// once that is so (see `poll`), so a tap while the read after a save runs is not lost.
    pub(crate) fn toast_action(&mut self, ws: &mut Option<Workspace>, action: ToastAction) {
        if !self.idle() {
            match action {
                ToastAction::BuildGameData => self.due.fonts = true,
                _ => self.due.toast = Some(action),
            }
            return;
        }
        match action {
            ToastAction::RestoreSave { account, backups } => self.restore_save(account, backups),
            ToastAction::ForceClose => self.prompts.force_close = true,
            ToastAction::RetrySave => self.save_now(ws),
            ToastAction::ShowResults => self.show_results(),
            ToastAction::PutBack(a) => {
                // Undo: the session the remove closed opens again (Bring back doesn't).
                self.remove_undo = match std::mem::take(&mut self.remove_undo) {
                    RemoveUndo::Closed(c) if c.account == a => RemoveUndo::PuttingBack(c),
                    _ => RemoveUndo::Idle,
                };
                self.start_removal(ws, a, false, None)
            }
            ToastAction::EditAnyway(ask) => self.ask_version_again(&ask),
            // The fonts' half of the first start's Build (the app builds the menus).
            ToastAction::BuildGameData => self.refresh_fonts(),
            // The open session's: the app does it.
            ToastAction::Undo(..) | ToastAction::BuildLater => {}
        }
    }

    /// The start: the drafts of unsaved edits are asked about one after another before
    /// anything else (each source is read first, to tell whether it changed or is gone);
    /// then `start_dir` (desktop: a folder from the command line) is opened, and the
    /// accounts read.
    pub(crate) fn begin(&mut self, ws: &Option<Workspace>, start_dir: Option<PathBuf>) {
        self.start_dir = start_dir;
        self.draft_queue = self.drafts.load().into();
        self.next_draft(ws);
    }

    /// Starts reading the source of the next draft to ask about; with none left, goes on
    /// with the start.
    fn next_draft(&mut self, ws: &Option<Workspace>) {
        match self.draft_queue.pop_front() {
            Some(stored) => {
                let stored = Box::new(stored);
                // I2: the phone reads its settings file with root, so not at start: it is
                // read here first, or a file in a version answered "Continue" would be
                // called read only and its edits skipped.
                let target = self.settings_target();
                let settings_dir = match &target {
                    crate::settings::Target::Sync { dir, .. } if !self.prefs.read_before(&target) => Some(dir.clone()),
                    _ => None,
                };
                self.start("Checking the unsaved changes…", move |fs| {
                    let settings = settings_dir.and_then(|dir| osrs_sync::settings::read_in(fs, &dir).map_err(|e| log::warn!("reading the settings failed: {e}")).ok());
                    let d = &stored.draft;
                    let ws = Box::new(Workspace::load(fs, d.layout.clone(), d.restore_target()));
                    Job::DraftChecked { stored, ws, settings }
                });
            }
            None => self.after_draft(ws),
        }
    }

    /// What the start does once there is no draft question (left): open the start
    /// folder, and read the accounts.
    #[cfg_attr(target_os = "android", allow(unused_variables))]
    fn after_draft(&mut self, ws: &Option<Workspace>) {
        // The account read opens the last account, if nothing else is open by then.
        self.reopen.due = true;
        #[cfg(not(target_os = "android"))]
        if let Some(dir) = self.start_dir.take() {
            if self.game.looked || self.phone {
                self.open_start_folder(ws, &dir);
            } else {
                // Opened by the account read once it has looked for the game folder: it
                // is opened instead of the last account.
                self.start_after_look = Some(dir);
                self.reopen.due = false;
                if self.busy() {
                    self.due.accounts = true;
                }
            }
        }
        if !self.busy() {
            self.refresh_accounts();
        }
    }

    /// How a draft of `w` names its source: its account ("Test Main · Personal"), or the
    /// folder's path.
    pub(crate) fn draft_title(&self, w: &Workspace) -> String {
        self.describe(&w.session.source, &w.layout, false)
    }

    /// How the start-up question names a draft's source: its account, as the accounts
    /// read name it, or (before they are read) by the account name the draft was written
    /// with and its place; else the folder's path.
    pub(crate) fn draft_name(&self, d: &drafts::Draft) -> String {
        let Some(a) = d.account() else { return d.shown.clone() };
        if self.accounts.labels.contains_key(&a) {
            return self.accounts.label(&a);
        }
        let short = d.shown.split_once(" · ").map_or_else(|| self.accounts.short(&a), |(name, _)| name.to_string());
        format!("{short} · {}", place_label(a.place))
    }

    /// Finds the accounts again and reads their files; the names stay as last read.
    #[cfg(test)]
    pub(crate) fn refresh_status(&mut self) {
        self.read_accounts(false, false);
    }

    /// Finds the accounts again, reads their files and their names (start-up, the
    /// Refresh button).
    pub(crate) fn refresh_accounts(&mut self) {
        self.read_accounts(true, false);
    }

    /// "Check again": asks for root again, then reads the accounts and their names.
    pub(crate) fn check_root_again(&mut self) {
        self.read_accounts(true, true);
    }

    fn read_accounts(&mut self, names: bool, recheck_root: bool) {
        // The game folders don't need the sync folder, so desktop works before it is set;
        // only the copies in it do.
        let has_sync_dir = self.layout().is_some();
        let mut l = self.game_layout();
        // Desktop: the PC client's folder is looked for again with the names (the client
        // may have been installed or moved meanwhile), in the job: a search can be slow.
        #[cfg(not(target_os = "android"))]
        let look = (names && !self.phone).then(|| (self.game.chosen.clone(), self.find_clients.clone()));
        #[cfg(target_os = "android")]
        let look: Option<(Option<PathBuf>, crate::game_folder::Find)> = None;
        // A test's own layout names its PC folder itself.
        #[cfg(test)]
        let look = look.filter(|_| self.layout_override.is_none());
        self.names_next &= !names;
        #[cfg(not(target_os = "android"))]
        {
            self.looking = look.is_some();
        }
        let phone = self.phone;
        let label = if names { "Reading accounts…" } else { "Reading status…" };
        self.start(label, move |fs| {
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
                    settings: None,
                    game: None,
                });
            }
            let game = look.map(|(chosen, find)| crate::game_folder::GameFolder::looked_for(chosen, &find));
            if let Some(g) = &game {
                l.pc_users = g.users();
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
            let last_backup = backups.iter().filter_map(|a| Some((a.clone(), osrs_sync::last_backup_at(fs, &l, a)?))).collect();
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
            // Read with the removed accounts and "Keep backups" (remembered: one read).
            let settings = has_sync_dir.then(|| osrs_sync::settings::read(fs, &l)).and_then(|r| r.map_err(|e| log::warn!("reading the settings failed: {e}")).ok());
            let running = matches!(fs.game_running(), Ok(true));
            let pc_client = l.pc_users.as_deref().is_some_and(|p| !matches!(fs.is_dir(p), Ok(false)));
            Job::Status(StatusData { found, rows, copies, backups, last_backup, removed, removed_found, names, root: true, keep, problems, running, pc_client, settings, game })
        });
    }

    /// Downloads and builds the RuneScape fonts, then saves them. A failure is shown in
    /// Results and leaves the saved and installed fonts as they were.
    pub(crate) fn refresh_fonts(&mut self) {
        let (dir, fetch) = (self.fonts_dir.clone(), self.fonts_fetch);
        self.start(FONTS_JOB, move |_fs| {
            fonts_job(dir.clone(), fonts::refresh(&dir, fetch))
        });
    }

    /// Adds a finished run from elsewhere in the app (the game menus) to Results;
    /// `scroll` brings it into view.
    pub(crate) fn add_result(&mut self, title: &str, report: Report, scroll: bool) {
        self.results.push(Run { title: title.into(), at: stamp(), base: PathBuf::new(), result: Ok(report) }, scroll);
    }

    /// Whether nothing runs and none of the controller's dialogs is open: the buttons that
    /// start jobs work.
    pub(crate) fn idle(&self) -> bool {
        self.jobs.job.is_none() && !self.prompts.open()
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

    /// Opens `dir` (desktop); false if it can't be (no Backups folder chosen, or it is a
    /// backup folder: see `osrs_sync::NotOpened`), saying why.
    #[cfg(not(target_os = "android"))]
    pub(crate) fn open_folder(&mut self, ws: &Option<Workspace>, dir: &Path) -> bool {
        let users = self.pc_users();
        let mut found = SaveTarget::for_folder(dir, self.sync_dir.as_deref(), users.as_deref());
        if matches!(found, Err(osrs_sync::NotOpened::NoSyncDir)) && self.ask_sync_dir() {
            found = SaveTarget::for_folder(dir, self.sync_dir.as_deref(), users.as_deref());
        }
        match found {
            Ok((t, l)) => {
                self.request_open(ws, t, l);
                true
            }
            Err(why) => {
                self.error = Some(why.to_string());
                false
            }
        }
    }

    /// Opens the start folder `dir`; if it can't be opened, the last account is opened
    /// again instead, as at a start without one.
    #[cfg(not(target_os = "android"))]
    fn open_start_folder(&mut self, ws: &Option<Workspace>, dir: &Path) {
        if !self.open_folder(ws, dir) {
            self.reopen.due = true;
        }
    }

    /// Whether the phone's controls show (game profiles, root): on Android, and in
    /// desktop tests of the phone layout.
    pub(crate) fn phone(&self) -> bool {
        self.phone
    }

    /// Why the last button did nothing, if it didn't (on Accounts and Settings alike).
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Why the start opened nothing ("… is no longer here"), until something is opened.
    pub(crate) fn reopen_note(&self) -> Option<&str> {
        self.reopen.note.as_deref()
    }

    /// The Results log: the last runs, newest first.
    pub(crate) fn results(&self) -> &[Run] {
        &self.results.runs
    }

    /// Whether Results is to scroll into view (a run just finished, or a toast's
    /// Details), once: asking takes it.
    pub(crate) fn take_scroll(&mut self) -> bool {
        std::mem::take(&mut self.results.scroll)
    }

    /// How many failures runs added since Results was last shown open hold (see
    /// [`Controller::results_seen`]).
    pub(crate) fn unseen_failures(&self) -> usize {
        self.results.unseen
    }

    /// Results was shown open: what failed in it has been seen.
    pub(crate) fn results_seen(&mut self) {
        self.results.unseen = 0;
    }

    /// "Keep backups" as last read (`None`: not read, or no sync folder).
    pub(crate) fn keep(&self) -> Option<Keep> {
        self.keep
    }

    /// Said when the picked folder was inside the sync folder and its parent was used.
    #[cfg(not(target_os = "android"))]
    pub(crate) fn sync_dir_note(&self) -> Option<&str> {
        self.sync_dir_note.as_deref()
    }

    /// Settings > Game folder as the app uses it.
    #[cfg(not(target_os = "android"))]
    pub(crate) fn game_folder(&self) -> &crate::game_folder::GameFolder {
        &self.game
    }

    /// "Choose game folder…": asks for the folder, checks it (a folder that isn't the
    /// game's is refused and changes nothing), keeps it in the settings and reads the
    /// accounts again.
    #[cfg(not(target_os = "android"))]
    pub(crate) fn choose_game_folder(&mut self) {
        #[cfg(test)]
        let picked = self.picked_game_for_test.take();
        #[cfg(not(test))]
        let picked = rfd::FileDialog::new().set_title("Choose the game's folder (Old School Runescape, holding users)").pick_folder();
        let Some(dir) = picked else { return };
        let client = match osrs_sync::pc_client::check_game_folder(&osrs_sync::LocalFs, &dir) {
            Ok(c) => c,
            Err(e) => {
                self.game.refused = Some(e.to_string());
                return;
            }
        };
        let Some(edit) = crate::game_folder::edit(Some(&client.dir)) else {
            self.game.refused = Some(format!("{}: this folder's name can't be kept in the settings; move or rename it.", client.dir.display()));
            return;
        };
        self.save_settings(edit);
        self.game = crate::game_folder::GameFolder { chosen: Some(client.dir.clone()), checked: Some(Ok(client)), looked: true, ..Default::default() };
        self.refresh_accounts();
    }

    /// "Use Auto": the game folder is looked for again, the choice taken out of the
    /// settings; then the accounts are read again.
    #[cfg(not(target_os = "android"))]
    pub(crate) fn auto_game_folder(&mut self) {
        if let Some(edit) = crate::game_folder::edit(None) {
            self.save_settings(edit);
        }
        self.game = crate::game_folder::GameFolder::default();
        self.refresh_accounts();
    }

    /// "Choose…" beside the Backups folder: asks for it, then lists its copies and
    /// backups.
    #[cfg(not(target_os = "android"))]
    pub(crate) fn choose_sync_dir(&mut self) {
        if self.ask_sync_dir() {
            // Its copies and backups are listed. The note outlives this refresh only.
            let note = self.sync_dir_note.take();
            self.refresh_accounts();
            self.sync_dir_note = note;
        }
    }
}

#[cfg(test)]
mod layering_tests {
    /// The controller, the fonts and the settings are data and jobs: they build without the
    /// UI modules (nothing in them names the `ui` module by its crate path).
    #[test]
    fn controller_builds_without_ui() {
        let needle = concat!("crate::", "ui");
        let files = [
            ("controller/mod.rs", include_str!("mod.rs")),
            ("controller/accounts.rs", include_str!("accounts.rs")),
            ("controller/jobs.rs", include_str!("jobs.rs")),
            ("controller/ops.rs", include_str!("ops.rs")),
            ("controller/poll.rs", include_str!("poll.rs")),
            ("controller/prompts.rs", include_str!("prompts.rs")),
            ("controller/report.rs", include_str!("report.rs")),
            ("controller/save.rs", include_str!("save.rs")),
            ("controller/test_hooks.rs", include_str!("test_hooks.rs")),
            ("controller/toasts.rs", include_str!("toasts.rs")),
            ("controller/versions.rs", include_str!("versions.rs")),
            ("fonts.rs", include_str!("../fonts.rs")),
            ("settings.rs", include_str!("../settings.rs")),
            ("versions.rs", include_str!("../versions.rs")),
        ];
        let found: Vec<&str> = files.iter().filter(|(_, text)| text.contains(needle)).map(|(name, _)| *name).collect();
        assert!(found.is_empty(), "these name the UI: {found:?}");
    }
}
