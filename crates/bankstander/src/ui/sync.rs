//! The Sync screen: status, pull, push and PC pull/push for every account,
//! plus opening files for editing and saving them.
//!
//! Every file operation runs on a background thread (root commands and disk access
//! can be slow); one at a time, with the buttons disabled meanwhile. That includes
//! finding the Jagex accounts and reading their names.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui::{self, vec2, RichText};
use osrs_sync::{AccountId, BackupSet, DeleteParts, DeletePlan, End, FileKind, Fs, Layout, Place, PushSource, Refused, Report, ReportLine, SaveTarget, StatusRow, Subject};

use crate::app::spawn;
use crate::fonts;
use crate::herb_labels::{LabelLength, LabelSettings};
use crate::session::{file_path, Session};
use crate::ui::theme::{self, RsFonts, DANGER as FAIL, SUCCESS as OK};
use osrs_fonts::Face;
use crate::ui::widgets;

/// Runs kept in the log, newest first.
const LOG_LEN: usize = 12;

/// An open session and the layout its save uses (where `current/` and the backups are).
#[derive(Debug, Clone)]
pub struct Workspace {
    pub session: Session,
    pub layout: Layout,
}

/// Makes the `Fs` for a background job: root access on Android, plain files elsewhere.
#[derive(Clone)]
pub struct FsMaker {
    /// App-writable scratch dir that root writes are staged in (Android).
    pub tmp_dir: PathBuf,
    /// Hands every job this one `Fs` instead (the UI tests' in-memory folders).
    shared: Option<Arc<dyn Fs + Send + Sync>>,
}

impl std::fmt::Debug for FsMaker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FsMaker").field("tmp_dir", &self.tmp_dir).field("shared", &self.shared.is_some()).finish()
    }
}

impl FsMaker {
    pub fn new(tmp_dir: PathBuf) -> FsMaker {
        FsMaker { tmp_dir, shared: None }
    }

    pub fn make(&self) -> Box<dyn Fs> {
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

fn now() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

/// What a confirmed dialog (or a button without one) runs.
#[derive(Debug, Clone)]
enum Action {
    Pull,
    /// Push `src` to exactly the accounts `to` the confirm listed: phone accounts, or
    /// with `pc` the PC client's.
    Push { pc: bool, src: PushSource, to: Vec<AccountId> },
    #[cfg_attr(target_os = "android", allow(dead_code))]
    PullPc,
    Save,
    /// Drop the open session's unsaved changes (writes nothing), then read its files
    /// again: a run may have written them since they were loaded.
    Discard,
    /// Save the open session, then (only if every write succeeded) run the push.
    SaveThen(Box<Action>),
    Open(SaveTarget, Layout),
    /// Restore the backups `set` into `account`'s copy in `current/`.
    Restore { account: AccountId, set: BackupSet },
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
}

impl Accounts {
    /// Every known account, game folder or copy, by place and then id.
    fn all(&self) -> Vec<AccountId> {
        let mut v = self.found.clone();
        v.extend(self.copies.iter().filter(|a| !self.found.contains(a)).cloned());
        v.sort_by(|a, b| (a.place, a.id.len(), &a.id).cmp(&(b.place, b.id.len(), &b.id)));
        v
    }

    /// [`Self::all`] and the accounts with only backups left, by place and then id.
    fn listed(&self) -> Vec<AccountId> {
        let mut v = self.all();
        v.extend(self.backups.iter().filter(|a| !v.contains(a)).cloned().collect::<Vec<_>>());
        v.sort_by(|a, b| (a.place, a.id.len(), &a.id).cmp(&(b.place, b.id.len(), &b.id)));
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

/// The open push dialog: whose copies, and which accounts get them.
struct PushDialog {
    /// Pushing to the PC client's accounts (else the phone's).
    pc: bool,
    /// `None`: each account gets its own copy.
    source: Option<AccountId>,
    sources: Vec<AccountId>,
    targets: Vec<(AccountId, bool)>,
}

/// One folder a delete removes: where, and what is in it.
struct DeletePart {
    /// The folder's full path, as shown.
    path: String,
    /// Its names (a folder's ending in `/`), or why they couldn't be listed.
    files: Result<Vec<String>, String>,
}

/// The open delete dialog: whose folders (the game folder, the copy in `current/`, the
/// backups in `osrs_backups/`, those that exist: osrs-sync's `delete_plan`), and the tick.
/// Exactly the folders shown are what a confirm deletes (`parts`); its line in
/// `removed-accounts.txt` goes too.
struct DeleteDialog {
    account: AccountId,
    /// The plan's folders, which a confirm deletes.
    parts: DeleteParts,
    game: Option<DeletePart>,
    copy: Option<DeletePart>,
    backups: Option<DeletePart>,
    /// It has a line in `removed-accounts.txt`.
    listed: bool,
    /// A copy-only account of the other side: where its game folder is ("PC", "phone"),
    /// which the delete doesn't touch.
    elsewhere: Option<&'static str>,
    /// "I understand this can't be undone" is ticked.
    understood: bool,
}

/// The open Backups list: one account's backup sets, newest first.
struct BackupsDialog {
    account: AccountId,
    /// The backup folder, as shown.
    folder: String,
    sets: Vec<BackupSet>,
}

/// When a backup set was made, as shown: "2026-12-07 18:52:04", with " (2)" for a second
/// set in the same second.
fn set_time(s: &BackupSet) -> String {
    let at = s.at.format("%Y-%m-%d %H:%M:%S");
    if s.round > 1 {
        format!("{at} ({})", s.round)
    } else {
        at.to_string()
    }
}

/// A backup's file as listed: "entryswaps.dat (1234 B)".
fn set_file(kind: FileKind, size: u64) -> String {
    format!("{} ({size} B)", kind.file_name())
}

/// After a restore, when the copy open in the editor was edited while it ran.
const NOT_RELOADED: &str = "your open copy has unsaved edits and was not reloaded; Discard to see the restored files.";
/// After a pull or push wrote files of the open session, which has unsaved edits.
const NOT_RELOADED_RUN: &str =
    "open with unsaved edits, so it was not reloaded; Discard to see the new files. Saving writes your open version over them.";
/// After a save, when the session was edited while it ran (on another screen).
const EDITED_WHILE_SAVING: &str = "edits made while saving are kept and not saved yet; Save again to write them.";
const RESTORE_BACKS_UP: &str = "The copy's current files are backed up first.";
const RESTORE_NOT_GAME: &str = "Nothing is written to the game: push afterwards to put them there.";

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
    },
    /// A run, and the open session read again if the run wrote its files.
    Ran(Run, Option<Reread>),
    /// A delete of this account's folders: its run (refused, failed or done).
    Deleted(Run, AccountId),
    /// A save, the session read back from disk if every write succeeded, the push run
    /// after it ("Save and push"), and the saved session's revision.
    Saved { run: Run, reloaded: Option<Box<Workspace>>, pushed: Option<Run>, revision: u64 },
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
    /// A restore into this account's copy: its run, and its open copy read again (when
    /// it was open with no unsaved changes and the restore wrote something).
    Restored(Run, AccountId, Option<Box<Workspace>>),
    /// Removing this account from the app (or bringing it back): its run, and whether
    /// it is now removed (the removal was written).
    Removed(Run, AccountId, bool),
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
    status: Vec<StatusRow>,
    accounts: Accounts,
    /// Read the names again when the running job is done (a Pull).
    names_next: bool,
    /// Used instead of the platform's layout (the UI tests' in-memory folders).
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
}

/// A folder, e.g. "current/u0-1/": relative to `base` (the sync folder) when it is
/// under it, else the full path.
fn describe_folder(dir: &Path, base: Option<&Path>) -> String {
    match base {
        Some(b) if dir.starts_with(b) && dir != b => format!("{}/", rel_to(b, dir)),
        _ => dir.display().to_string(),
    }
}

/// How a desktop folder is saved, always with the game's file names:
/// - `current/<key>/` backs up into `osrs_backups/<key>/` beside it;
/// - any other folder into the configured sync folder's `osrs_backups/pc-<id>/`
///   when it is named like an account (`users/<id>`), else `osrs_backups/<folder name>/`
///   (`None` if the sync folder isn't set).
#[cfg_attr(target_os = "android", allow(dead_code))]
pub fn folder_target(dir: &Path, sync_dir: Option<&Path>) -> Option<(SaveTarget, Layout)> {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let account = AccountId::from_key(&name(dir));
    if let (Some(a), Some(cur)) = (&account, dir.parent().filter(|p| name(p) == "current")) {
        let l = Layout::windows_default(cur.parent()?.to_path_buf());
        let target = SaveTarget::Folder { dir: dir.to_path_buf(), backup_dir: l.backup_dir_for(a) };
        return Some((target, l));
    }
    let l = Layout::windows_default(sync_dir?.to_path_buf());
    let backup_dir = match name(dir) {
        id if osrs_sync::is_account_id(&id) => l.backup_dir_for(&AccountId::new(Place::Pc, &id)),
        n if n.is_empty() => l.sync_dir.join("osrs_backups").join("folder"),
        n => l.sync_dir.join("osrs_backups").join(n),
    };
    Some((SaveTarget::Folder { dir: dir.to_path_buf(), backup_dir }, l))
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

/// When a run finished, as Results shows it.
fn stamp() -> String {
    now().format("%H:%M:%S").to_string()
}

/// `w`'s files read again from disk.
fn reread(fs: &dyn Fs, w: &Workspace) -> Box<Workspace> {
    Box::new(Workspace { session: Session::load(fs, &w.layout, w.session.source.clone()), layout: w.layout.clone() })
}

/// Saves `w`, and reads it back from disk if every write succeeded.
fn save_run(fs: &dyn Fs, w: &Workspace, title: String) -> (Run, Option<Box<Workspace>>) {
    let result = w.session.save(fs, &w.layout, now()).map_err(Refusal::from);
    let reloaded = match &result {
        Ok(r) if r.failures == 0 => Some(reread(fs, w)),
        _ => None,
    };
    (Run { title, at: stamp(), base: w.layout.sync_dir.clone(), result }, reloaded)
}

/// Runs a pull or push.
fn sync_op(fs: &dyn Fs, l: &Layout, a: Action) -> Result<Report, Refused> {
    match a {
        Action::Pull => osrs_sync::pull(fs, l, now()),
        Action::Push { pc: false, src, to } => osrs_sync::push(fs, l, &src, &to, now()),
        Action::Push { pc: true, src, to } => osrs_sync::push_pc(fs, l, &src, &to, now()),
        Action::PullPc => osrs_sync::pull_pc(fs, l, now()),
        Action::Save | Action::Discard | Action::SaveThen(_) | Action::Open(..) | Action::Restore { .. } | Action::Remove(_) => {
            unreachable!("not a pull or push")
        }
    }
}


/// The finished "Refresh fonts" run: one line per built face, or the error.
fn fonts_job(dir: PathBuf, result: Result<Vec<(Face, Vec<u8>)>, fonts::RefreshError>) -> Job {
    let mut report = Report::default();
    match &result {
        Ok(built) => {
            for (face, ttf) in built {
                let text = format!("Built {}.ttf ({} KB)", face.file_stem(), ttf.len().div_ceil(1024));
                report.lines.push(ReportLine { ok: true, text, subject: None });
            }
        }
        Err(e) => {
            report.fail(e.message.clone());
            let after = if e.kept {
                "The current fonts are kept."
            } else {
                "Some font files were already replaced; the fonts in use are unchanged until a restart. Refresh again."
            };
            report.lines.push(ReportLine { ok: true, text: after.into(), subject: None });
        }
    }
    let at = now().format("%H:%M:%S").to_string();
    Job::Fonts(Run { title: "Refresh fonts".into(), at, base: dir, result: Ok(report) }, result.ok())
}

fn big(ui: &mut egui::Ui, enabled: bool, text: &str) -> bool {
    ui.add_enabled(enabled, |ui: &mut egui::Ui| widgets::button(ui, text)).clicked()
}

/// `big` with a fuller accessible name than its text.
fn button_named(ui: &mut egui::Ui, enabled: bool, text: &str, name: &str) -> bool {
    ui.add_enabled(enabled, |ui: &mut egui::Ui| widgets::button_named(ui, text, name)).clicked()
}

/// An enabled `big` with a fuller accessible name (inside a dialog, which is never busy).
fn big_named(ui: &mut egui::Ui, text: &str, name: &str) -> bool {
    widgets::button_named(ui, text, name).clicked()
}

fn primary(ui: &mut egui::Ui, enabled: bool, text: &str) -> bool {
    ui.add_enabled(enabled, |ui: &mut egui::Ui| widgets::primary_button(ui, text)).clicked()
}

fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).small().color(theme::MUTED));
}

/// Space between sections.
const GAP: f32 = 8.0;

fn modified(row: &StatusRow) -> String {
    match row.info.as_ref().and_then(|i| i.modified) {
        Some(t) => chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M:%S").to_string(),
        None => String::new(),
    }
}

impl SyncScreen {
    pub fn new(
        fs: FsMaker,
        #[cfg_attr(target_os = "android", allow(unused_variables))] sync_dir: Option<PathBuf>,
        fonts_dir: PathBuf,
    ) -> SyncScreen {
        SyncScreen {
            fs,
            #[cfg(not(target_os = "android"))]
            sync_dir,
            status: Vec::new(),
            accounts: Accounts::default(),
            names_next: true,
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
        }
    }

    /// The layout for pull/push/status, if one is known.
    fn layout(&self) -> Option<Layout> {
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

    fn start(&mut self, ctx: &egui::Context, label: &str, f: impl FnOnce(&dyn Fs) -> Job + Send + 'static) {
        let maker = self.fs.clone();
        self.error = None;
        let title = label.to_string();
        let on_panic = move |m: String| Job::Ran(failed_run(&title, format!("Stopped with an error: {m}")), None);
        self.job = Some((label.to_string(), spawn(ctx, move || f(maker.make().as_ref()), on_panic)));
    }

    /// Finds the accounts again and reads their files; the names stay as last read.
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
                };
            }
            // Removed accounts are left out of every list, and read again with them.
            let removed_set = if has_sync_dir { osrs_sync::removed::read(fs, &l) } else { Default::default() };
            let kept = |v: Vec<AccountId>| -> Vec<AccountId> { v.into_iter().filter(|a| !removed_set.contains(a)).collect() };
            let discovered: Vec<AccountId> = osrs_sync::discover(fs, &l).into_iter().filter(|a| a.place.is_phone() == phone).collect();
            let removed_found = discovered.iter().filter(|a| removed_set.contains(a)).cloned().collect();
            let found = kept(discovered);
            let rows = osrs_sync::status_for(fs, &l, &found);
            let copies = if has_sync_dir { kept(osrs_sync::accounts_with_copies(fs, &l)) } else { Vec::new() };
            let backups = if has_sync_dir { kept(osrs_sync::accounts_with_backups(fs, &l)) } else { Vec::new() };
            let mut removed: Vec<AccountId> = removed_set.iter().cloned().collect();
            removed.sort_by(|a, b| (a.place, a.id.len(), &a.id).cmp(&(b.place, b.id.len(), &b.id)));
            let names = names.then(|| {
                let mut all = found.clone();
                for a in copies.iter().chain(&backups).chain(&removed) {
                    if !all.contains(a) {
                        all.push(a.clone());
                    }
                }
                osrs_sync::read_names(fs, &l, &all)
            });
            Job::Status { found, rows, copies, backups, removed, removed_found, names, root: true }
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
        let at = now().format("%H:%M:%S").to_string();
        self.log.insert(0, Run { title: title.into(), at, base: PathBuf::new(), result: Ok(report) });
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
            });
        }
    }

    fn run(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, action: Action) {
        match action {
            Action::Open(target, layout) => {
                let shown = self.describe(&target, &layout, true);
                self.start_open(ctx, ws, target, layout, &format!("Opening {shown}…"), format!("Open {shown}"));
            }
            Action::Save => {
                let Some(w) = ws.clone() else { return };
                let title = format!("Save to {}", self.describe(&w.session.source, &w.layout, true));
                self.start(ctx, "Saving…", move |fs| {
                    let (run, reloaded) = save_run(fs, &w, title);
                    Job::Saved { run, reloaded, pushed: None, revision: w.session.revision() }
                });
            }
            // Needs the workspace itself: `confirm_dialog` does it.
            Action::Discard => {}
            Action::Restore { account, set } => self.start_restore(ctx, ws, account, set),
            Action::Remove(a) => self.start_removal(ctx, ws, a, true),
            Action::SaveThen(next) => {
                let (Some(w), Some(l)) = (ws.clone(), self.known_layout()) else { return };
                let title = format!("Save to {}", self.describe(&w.session.source, &w.layout, true));
                let (_, next_title) = self.op_titles(&next);
                self.start(ctx, "Saving, then pushing…", move |fs| {
                    let revision = w.session.revision();
                    let (mut run, reloaded) = save_run(fs, &w, title);
                    if reloaded.is_none() {
                        run.title.push_str("; nothing pushed");
                        return Job::Saved { run, reloaded: None, pushed: None, revision };
                    }
                    let result = sync_op(fs, &l, *next).map_err(Refusal::from);
                    // The push may write the saved session's files (its game folder).
                    let rewritten = result.as_ref().is_ok_and(|r| wrote_to(r, &w.session.source, &w.layout));
                    let reloaded = if rewritten { Some(reread(fs, &w)) } else { reloaded };
                    let pushed = Run { title: next_title, at: stamp(), base: l.sync_dir.clone(), result };
                    Job::Saved { run, reloaded, pushed: Some(pushed), revision }
                });
            }
            other => {
                let Some(l) = self.known_layout() else { return };
                let (label, title) = self.op_titles(&other);
                // A pull may bring new accounts and names: read the names again after it.
                self.names_next = matches!(other, Action::Pull | Action::PullPc);
                // A pull writes copies and a push game folders: the open session's files
                // may be among them.
                let open = OpenAtStart::of(ws);
                self.start(ctx, label, move |fs| {
                    let result = sync_op(fs, &l, other).map_err(Refusal::from);
                    let reread = open.and_then(|o| o.after(fs, &result));
                    Job::Ran(Run { title, at: stamp(), base: l.sync_dir.clone(), result }, reread)
                });
            }
        }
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
    fn op_titles(&self, a: &Action) -> (&'static str, String) {
        match a {
            Action::Pull => ("Pulling…", "Pull".to_string()),
            Action::Push { pc, src, to } => {
                let label = if *pc { "Pushing to the PC client…" } else { "Pushing…" };
                (label, format!("{}{}", if *pc { "PC: " } else { "" }, self.push_summary(src, to.len())))
            }
            Action::PullPc => ("Pulling from the PC client…", "Pull PC".to_string()),
            Action::Save | Action::Discard | Action::SaveThen(_) | Action::Open(..) | Action::Restore { .. } | Action::Remove(_) => {
                unreachable!("not a pull or push")
            }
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

    /// The confirm for what the push dialog chose: every target and file. When the open
    /// session has unsaved changes in a copy being pushed, it says they are not included
    /// and offers to save them first.
    fn push_confirm(&mut self, d: PushDialog, ws: &Option<Workspace>) {
        let src = d.source.map_or(PushSource::Each, PushSource::From);
        let to: Vec<AccountId> = d.targets.into_iter().filter(|t| t.1).map(|t| t.0).collect();
        let from: Vec<&AccountId> = match &src {
            PushSource::Each => to.iter().collect(),
            PushSource::From(a) => vec![a],
        };
        let mut lines = Vec::new();
        let unsaved = self.unsaved_in(ws, &from);
        if let Some(open) = &unsaved {
            lines.push(format!("Unsaved changes in {open} are not included."));
        }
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
        let push = Action::Push { pc: d.pc, src, to };
        self.confirm = Some(match unsaved {
            Some(_) => Confirm {
                title,
                lines,
                button: "Save and push",
                action: Action::SaveThen(Box::new(push.clone())),
                alt: Some(("Push without them", push)),
            },
            None => Confirm { title, lines, button: "Push", action: push, alt: None },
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

    /// The push dialog: whose copies, which accounts; Next goes to the confirm.
    fn push_dialog(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        let (Some(d), accounts) = (&mut self.push, &self.accounts) else { return };
        let title = if d.pc { "Push to the PC client" } else { "Push to the game" };
        let any = d.targets.iter().any(|t| t.1);
        let heading = |ui: &mut egui::Ui, text: &str| {
            ui.add_space(4.0);
            ui.label(RichText::new(text).text_style(theme::label_style()).color(theme::LABEL));
        };
        let choice = widgets::dialog(ctx, "sync-push", title, "Next", any, |ui| {
            heading(ui, "Copy from");
            if widgets::radio(ui, d.source.is_none(), "Each account's own copy").clicked() {
                d.source = None;
            }
            for s in &d.sources {
                if widgets::radio(ui, d.source.as_ref() == Some(s), &format!("{} copy", accounts.label(s))).clicked() {
                    d.source = Some(s.clone());
                }
            }
            heading(ui, "To these accounts");
            for (t, on) in &mut d.targets {
                widgets::checkbox(ui, on, &accounts.label(t));
            }
        });
        match choice {
            Some(true) => {
                let d = self.push.take().unwrap();
                self.push_confirm(d, ws);
            }
            Some(false) => self.push = None,
            None => {}
        }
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
            let sets = osrs_sync::list_backups(fs, &l, &a);
            Job::BackupsListed { account: a, folder, sets }
        });
    }

    /// The Backups list: each set, newest first, with its files; tapping one asks to
    /// restore it.
    /// "Licences": the third-party notices the app carries (`crate::notices`).
    fn licences_dialog(&mut self, ctx: &egui::Context) {
        if !self.licences {
            return;
        }
        let closed = widgets::list_dialog(ctx, "sync-licences", "Licences", |ui| {
            for p in crate::notices::paragraphs() {
                ui.label(RichText::new(p).small().color(theme::TEXT));
            }
        });
        if closed {
            self.licences = false;
        }
    }

    fn backups_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.backups else { return };
        let title = format!("Backups of {}", self.accounts.label(&d.account));
        let mut chosen = None;
        let closed = widgets::list_dialog(ctx, "sync-backups", &title, |ui| {
            muted(ui, &d.folder);
            if d.sets.is_empty() {
                muted(ui, "No backups found.");
            }
            muted(ui, "Tap a time to restore its files to the copy in current/.");
            for (i, s) in d.sets.iter().enumerate() {
                ui.add_space(4.0);
                let t = set_time(s);
                if big_named(ui, &t, &format!("Restore from {t}")) {
                    chosen = Some(i);
                }
                for (k, _, size) in &s.files {
                    ui.label(RichText::new(set_file(*k, *size)).color(theme::TEXT));
                }
            }
        });
        if let Some(i) = chosen {
            let d = self.backups.take().unwrap();
            let set = d.sets[i].clone();
            let name = self.accounts.label(&d.account);
            let mut lines = vec![format!("From {}:", set_time(&set))];
            lines.extend(set.files.iter().map(|(k, _, size)| set_file(*k, *size)));
            lines.push(RESTORE_BACKS_UP.into());
            lines.push(RESTORE_NOT_GAME.into());
            self.confirm = Some(Confirm {
                title: format!("Restore these files to {name}'s copy in current/?"),
                lines,
                button: "Restore",
                action: Action::Restore { account: d.account, set },
                alt: None,
            });
        } else if closed {
            self.backups = None;
        }
    }

    /// The open session if it is `a`'s copy in `current/`.
    fn open_copy_of<'w>(ws: &'w Option<Workspace>, a: &AccountId) -> Option<&'w Workspace> {
        ws.as_ref().filter(|w| w.session.source.is_current_of(&w.layout, a))
    }

    /// Restores `set` into `a`'s copy in a job; refused (in Results) while that copy is
    /// open with unsaved changes. A clean open copy is read again afterwards.
    fn start_restore(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, a: AccountId, set: BackupSet) {
        let title = format!("Restore {}", self.accounts.label(&a));
        let open = Self::open_copy_of(ws, &a);
        if open.is_some_and(|w| !w.session.dirty().is_empty()) {
            self.refuse(title, Refusal::Unsaved(self.accounts.label(&a)));
            return;
        }
        let reload = open.map(|w| (w.session.source.clone(), w.layout.clone()));
        let Some(l) = self.known_layout() else { return };
        // The name may come from the restored preferences2.dat.
        self.names_next = true;
        self.start(ctx, "Restoring…", move |fs| {
            let result = osrs_sync::restore(fs, &l, &a, &set, now()).map_err(Refusal::from);
            let wrote = matches!(&result, Ok(r) if r.lines.iter().any(|x| matches!(x.subject, Some(Subject::Copied { .. }))));
            let reloaded = reload.filter(|_| wrote).map(|(t, wl)| Box::new(Workspace { session: Session::load(fs, &wl, t), layout: wl }));
            Job::Restored(Run { title, at: stamp(), base: l.sync_dir.clone(), result }, a, reloaded)
        });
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
                let files = fs
                    .list_dir(&dir)
                    .map(|mut names| {
                        names.sort();
                        names.into_iter().map(|n| if fs.is_dir(&dir.join(&n)) { format!("{n}/") } else { n }).collect()
                    })
                    .map_err(|e| e.to_string());
                DeletePart { path, files }
            };
            let plan = osrs_sync::delete_plan(fs, &l, &a, phone).map(|p| {
                let listed = [
                    p.game.clone().map(|d| part(d, game_slash)),
                    p.copy.clone().map(|d| part(d, copy_slash)),
                    p.backups.clone().map(|d| part(d, copy_slash)),
                ];
                (p, listed)
            });
            Job::DeleteAsk { account: a, plan }
        });
    }

    /// The delete dialog: each folder (the game folder, the copy, the backups) with its
    /// files, the warnings and the tick. "Delete for good" is refused if the account is
    /// open with unsaved changes; else it deletes, and only once that is done is the
    /// account's session closed (see `poll`).
    fn delete_dialog(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        let Some(d) = &mut self.delete else { return };
        let title = format!("Delete {} permanently", self.accounts.label(&d.account));
        let understood = d.understood;
        let choice = widgets::danger_dialog(ctx, "sync-delete", &title, "Delete for good", understood, |ui| {
            for part in [&d.game, &d.copy, &d.backups].into_iter().flatten() {
                ui.label(RichText::new(&part.path).color(theme::TEXT));
                match &part.files {
                    Ok(files) => {
                        muted(ui, "Files that will be deleted:");
                        if files.is_empty() {
                            muted(ui, "  (none)");
                        }
                        for f in files {
                            ui.label(RichText::new(format!("  {f}")).color(theme::TEXT));
                        }
                    }
                    Err(e) => {
                        ui.label(RichText::new(format!("Couldn't list its files: {e}")).color(FAIL));
                    }
                }
                ui.add_space(4.0);
            }
            if let Some(side) = d.elsewhere {
                let note = format!("Its game folder on the {side} is not touched.");
                ui.label(RichText::new(note).color(theme::TEXT));
            }
            if d.listed {
                ui.label(RichText::new(DELETE_UNLISTED).color(theme::TEXT));
            }
            let warning = if d.game.is_some() { DELETE_WARNING } else { DELETE_UNDONE };
            ui.label(RichText::new(warning).color(FAIL));
            if d.backups.is_some() {
                ui.label(RichText::new(DELETE_BACKUPS).color(FAIL));
            }
            ui.add_space(4.0);
            widgets::checkbox(ui, &mut d.understood, DELETE_TICK);
        });
        match choice {
            Some(true) => {
                let d = self.delete.take().unwrap();
                if !self.refuse_if_unsaved(ws, &d.account) {
                    self.start_delete(ctx, d.account, d.parts);
                }
            }
            Some(false) => self.delete = None,
            None => {}
        }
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

    /// Removes `a` from the app (`remove`) or brings it back, in a job: only
    /// `removed-accounts.txt` in the sync folder is written (through root on the phone).
    /// Every outcome is shown in Results and the accounts are read again; a clean open
    /// session on a removed account is closed (see `poll`).
    fn start_removal(&mut self, ctx: &egui::Context, ws: &Option<Workspace>, a: AccountId, remove: bool) {
        if remove && self.refuse_remove_if_unsaved(ws, &a) {
            return;
        }
        let Some(l) = self.sync_layout() else { return };
        let name = self.accounts.label(&a);
        let (verb, busy) = if remove { ("Remove", "Removing…") } else { ("Bring back", "Bringing back…") };
        let title = format!("{verb} {name}");
        self.names_next = false;
        self.start(ctx, busy, move |fs| {
            let line = |ok: bool, text: String| ReportLine { ok, text, subject: None };
            let result = if !fs.root_ok() {
                Err(osrs_sync::NO_ROOT.to_string())
            } else {
                osrs_sync::removed::set_removed(fs, &l, &a, remove).map_err(|e| format!("FAILED to write removed-accounts.txt: {e}"))
            };
            let now_removed = remove && result.is_ok();
            let report = match result {
                Ok(()) if remove => Report { lines: vec![line(true, format!("{name} is removed. Nothing was deleted."))], failures: 0 },
                Ok(()) => Report { lines: vec![line(true, format!("{name} is back."))], failures: 0 },
                Err(text) => {
                    let mut r = Report::default();
                    r.fail(text);
                    r
                }
            };
            Job::Removed(Run { title, at: stamp(), base: l.sync_dir.clone(), result: Ok(report) }, a, now_removed)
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
        });
    }

    fn save_confirm(&mut self, w: &Workspace) {
        let s = &w.session;
        let mut lines = Vec::new();
        match s.encode() {
            Err(e) => lines.push(format!("Can't save: {e}")),
            Ok(files) if files.is_empty() => lines.push("Nothing has changed, so nothing will be written.".into()),
            Ok(files) => {
                lines.push("Each file is backed up before it is replaced.".into());
                for (k, _) in &files {
                    if let Some(p) = file_path(&w.layout, &s.source, *k) {
                        lines.push(format!("{} -> {}", k.file_name(), rel_to(&w.layout.sync_dir, &p)));
                    }
                    if let SaveTarget::Game(a) = &s.source {
                        let copy = w.layout.current_path(a, *k);
                        lines.push(format!("{} -> {}", k.file_name(), rel_to(&w.layout.sync_dir, &copy)));
                    }
                }
            }
        }
        for k in FileKind::ALL {
            if let Some(r) = s.locked_reason(k) {
                lines.push(format!("Not written (not understood): {}: {r}", k.file_name()));
            }
        }
        self.confirm = Some(Confirm {
            title: format!("Save to {}?", self.describe(&s.source, &w.layout, true)),
            lines,
            button: "Save",
            action: Action::Save,
            alt: None,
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
            Job::Status { found, rows, copies, backups, removed, removed_found, names, root } => {
                self.no_root = !root;
                self.status = rows;
                self.accounts.found = found;
                self.accounts.copies = copies;
                self.accounts.backups = backups;
                self.accounts.removed = removed;
                self.accounts.removed_found = removed_found;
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
            Job::Saved { mut run, reloaded, pushed, revision } => {
                if let Some(new) = reloaded {
                    match ws.as_mut() {
                        // Edited while it saved (on another screen): the edits stay, and
                        // only the files edited since the snapshot are still unsaved.
                        Some(w) if w.session.revision() != revision => {
                            w.session.adopt_saved(&new.session);
                            if !w.session.dirty().is_empty() {
                                let text = format!("{}: {EDITED_WHILE_SAVING}", self.describe(&w.session.source, &w.layout, true));
                                if let Ok(rep) = &mut run.result {
                                    rep.lines.push(ReportLine { ok: true, text, subject: None });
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
                if let Some(p) = pushed {
                    self.log.insert(0, p);
                }
                self.show_result = true;
            }
            Job::Opened { ws: new, revision, title } => match ws.as_ref() {
                // Edited while it was read (on another screen): the edits stay.
                Some(w) if Some(w.session.revision()) != revision => {
                    let name = self.describe(&w.session.source, &w.layout, true);
                    self.refuse(title, Refusal::EditedMeanwhile(name));
                }
                _ => {
                    if let Some(note) = self.replace(ws, *new, out) {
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
                self.backups = Some(BackupsDialog { account, folder, sets });
                refresh = false;
            }
            Job::Restored(mut run, a, reloaded) => {
                // Read again only if it is still that copy, still with no unsaved changes.
                let open = Self::open_copy_of(ws, &a);
                let still_clean = open.is_some_and(|w| w.session.dirty().is_empty());
                match reloaded {
                    Some(w) if still_clean => {
                        if let Some(note) = self.replace(ws, *w, out) {
                            fail_in(&mut run, note);
                        }
                    }
                    // Edited while the restore ran: the edits stay, and Results says so.
                    Some(_) if open.is_some() => {
                        if let Ok(rep) = &mut run.result {
                            let text = format!("{}: {NOT_RELOADED}", self.accounts.label(&a));
                            rep.lines.push(ReportLine { ok: true, text, subject: None });
                        }
                    }
                    _ => {}
                }
                self.log.insert(0, run);
                self.show_result = true;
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
                    rep.lines.push(ReportLine { ok: true, text, subject: None });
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
        let idle = self.job.is_none() && self.confirm.is_none() && self.push.is_none() && self.delete.is_none() && self.backups.is_none() && !self.force_close;

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if let Some((label, _)) = &self.job {
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(label.as_str()).color(theme::TEXT));
                    if cfg!(target_os = "android") {
                        muted(ui, "(grant the root prompt if asked)");
                    }
                });
                ui.add_space(GAP);
            }
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(FAIL));
                ui.add_space(GAP);
            }
            self.editing_section(ui, ws, idle);
            ui.add_space(GAP);
            self.actions_section(ui, ws, idle);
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
                        0 => "RuneScape fonts not built yet (fallback fonts in use)".to_string(),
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
                        muted(ui, "Couldn't check for newer menus");
                    }
                    if let Some(id) = items.menus.available.filter(|_| items.menus.busy.is_none()) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(crate::menus::offer(id)).color(theme::TEXT));
                            if big(ui, true, "Update menus") {
                                out.refresh_menus = true;
                            }
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        if big(ui, !items.busy, "Refresh item list") {
                            out.refresh_items = true;
                        }
                        if big(ui, idle, "Refresh fonts") {
                            self.refresh_fonts(&ctx);
                        }
                        if big(ui, items.menus.busy.is_none(), "Refresh menus") {
                            out.refresh_menus = true;
                        }
                    });
                    muted(ui, "Fonts and menus are built from the game cache on archive.openrs2.org.");
                });
            });
            ui.add_space(GAP);
            widgets::panel(ui, None, |ui| {
                widgets::collapsible(ui, "sync-display", "Display", true, |ui| {
                    let mut s = items.labels;
                    muted(ui, "Herb labels on item slots, like RuneLite's Item Identification.");
                    widgets::checkbox(ui, &mut s.seeds, "Herb seeds");
                    widgets::checkbox(ui, &mut s.herbs, "Herbs");
                    widgets::checkbox(ui, &mut s.grimy, "Grimy herbs");
                    widgets::segmented(ui, &mut s.length, &[(LabelLength::Short, "Short"), (LabelLength::Medium, "Medium")]);
                    if s != items.labels {
                        out.labels = Some(s);
                    }
                });
            });
            self.log_section(ui);
            self.removed_section(ui, ws, idle);
            ui.add_space(GAP);
            ui.horizontal_wrapped(|ui| {
                muted(ui, crate::BUILD_LABEL);
                if big(ui, true, "Licences") {
                    self.licences = true;
                }
            });
        });
        self.push_dialog(&ctx, ws);
        self.delete_dialog(&ctx, ws);
        self.backups_dialog(&ctx);
        self.licences_dialog(&ctx);
        self.force_close_dialog(&ctx);
        self.confirm_dialog(&ctx, ws, &mut out);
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
                None => muted(ui, "Nothing open."),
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
                    let dirty = s.dirty();
                    if dirty.is_empty() {
                        muted(ui, "No unsaved changes.");
                    } else {
                        let names: Vec<String> = dirty.iter().map(|k| k.file_name().to_string()).collect();
                        ui.label(RichText::new(format!("Unsaved: {}", names.join(", "))).color(theme::GOLD_INK));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if primary(ui, idle, "Save") {
                            let w = w.clone();
                            self.save_confirm(&w);
                        }
                        if big(ui, idle && !dirty.is_empty(), "Discard") {
                            let w = w.clone();
                            self.discard_confirm(&w);
                        }
                    });
                }
            }
            ui.separator();
            muted(ui, PER_ACCOUNT);
            self.account_list(ui, &ctx, ws, idle);
            if self.phone {
                return;
            }
            #[cfg(not(target_os = "android"))]
            {
                ui.separator();
                if big(ui, idle, "Open folder…") {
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
            muted(ui, text);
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
                    game = button_named(ui, idle, "Game folder", &format!("Open {label} game folder"));
                }
                if !only_backups {
                    copy = button_named(ui, idle, "Copy in current/", &format!("Open {label} copy"));
                }
                if has_backups {
                    backups = button_named(ui, idle, "Backups…", &format!("Show backups of {label}"));
                }
                remove = button_named(ui, idle, "Remove…", &format!("Remove {label}"));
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
                        if button_named(ui, idle, "Bring back", &format!("Bring back {label}")) {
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
            self.start_removal(&ctx, ws, a, false);
        } else if let Some(a) = delete {
            self.ask_delete(&ctx, ws, a);
        }
    }

    #[cfg(not(target_os = "android"))]
    fn ask_sync_dir(&mut self) -> bool {
        let picked = rfd::FileDialog::new()
            .set_title("Choose the bankstander folder (the one holding current/)")
            .pick_folder();
        if let Some(d) = picked {
            self.sync_dir = Some(d);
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
        let mut found = folder_target(dir, self.sync_dir.as_deref());
        if found.is_none() && self.ask_sync_dir() {
            found = folder_target(dir, self.sync_dir.as_deref());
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
                for p in sides {
                    if self.accounts.read && !self.accounts.found.iter().any(|a| a.place == *p) {
                        if self.accounts.removed_found.iter().any(|a| a.place == *p) {
                            muted(ui, format!("All accounts on {} are removed.", p.label()));
                        } else {
                            muted(ui, format!("No accounts found on {}", p.label()));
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
                                Some(i) => (RichText::new(format!("{} B", i.size)).color(theme::TEXT), modified(r)),
                                None => (RichText::new("missing").color(theme::MUTED), String::new()),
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
                if big(ui, idle, "Refresh") {
                    let ctx = ui.ctx().clone();
                    self.refresh_accounts(&ctx);
                }
            });
        });
    }

    fn actions_section(&mut self, ui: &mut egui::Ui, ws: &Option<Workspace>, idle: bool) {
        let ctx = ui.ctx().clone();
        widgets::panel(ui, Some("Sync"), |ui| {
            if self.phone {
                self.phone_sync_buttons(ui, &ctx, ws, idle);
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
                    if big(ui, idle, "Choose…") && self.ask_sync_dir() {
                        // Its copies are push sources.
                        self.refresh_accounts(&ctx);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if big(ui, idle, "Pull PC") && (self.sync_dir.is_some() || self.ask_sync_dir()) {
                        self.run(&ctx, ws, Action::PullPc);
                    }
                    if big(ui, idle, "Push PC…") && (self.sync_dir.is_some() || self.ask_sync_dir()) {
                        self.open_push(true);
                    }
                });
                muted(
                    ui,
                    "Pull PC: each PC account -> current/pc-<id>/. Push PC: choose a copy (a phone account's too) and the PC accounts to write it to.",
                );
            }
        });
    }

    /// Pull and Push… (the phone).
    fn phone_sync_buttons(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, ws: &Option<Workspace>, idle: bool) {
        ui.horizontal_wrapped(|ui| {
            if big(ui, idle, "Pull") {
                self.run(ctx, ws, Action::Pull);
            }
            if big(ui, idle, "Push…") {
                self.open_push(false);
            }
        });
        muted(ui, "Pull: every account on both profiles -> its copy in current/. Push: choose a copy and the accounts to write it to (close the game first).");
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
                        if phone && matches!(r, Refusal::Sync(Refused::GameRunning)) && big(ui, idle, FORCE_BUTTON) {
                            ask_force = true;
                        }
                    }
                    Ok(rep) => {
                        for l in &rep.lines {
                            // Backups and skips are the quieter lines; copies and failures stand out.
                            let color = match (&l.subject, l.ok) {
                                (_, false) => FAIL,
                                (Some(Subject::Backup(_) | Subject::BackedUp { .. } | Subject::Skipped { .. }), true) => theme::MUTED,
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

    /// Confirms, then force-stops the game in a job. Only the result is shown; the
    /// refused action is not retried.
    fn force_close_dialog(&mut self, ctx: &egui::Context) {
        if !self.force_close {
            return;
        }
        let choice = widgets::danger_dialog(ctx, "sync-force-close", FORCE_TITLE, "Force close", true, |ui| {
            ui.label(RichText::new(FORCE_WARNING).color(theme::TEXT));
        });
        let Some(go) = choice else { return };
        self.force_close = false;
        if go {
            self.names_next = false;
            self.start(ctx, "Closing the game…", |fs| {
                let report = osrs_sync::force_close_game(fs);
                Job::Ran(Run { title: "Force close game".into(), at: stamp(), base: PathBuf::new(), result: Ok(report) }, None)
            });
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>, out: &mut Outcome) {
        let Some(c) = &self.confirm else { return };
        let actions: Vec<&str> = std::iter::once(c.button).chain(c.alt.as_ref().map(|a| a.0)).collect();
        if let Some(choice) = widgets::confirm_choice(ctx, &c.title, &c.lines, &actions) {
            let c = self.confirm.take().unwrap();
            match choice {
                Some(0) if matches!(c.action, Action::Discard) => {
                    if let Some(w) = ws {
                        w.session.discard();
                        out.opened = true;
                        // A run may have written its files since they were loaded.
                        let (target, layout) = (w.session.source.clone(), w.layout.clone());
                        let shown = self.describe(&target, &layout, true);
                        let label = format!("Reading {shown} again…");
                        self.start_open(ctx, ws, target, layout, &label, format!("Discard changes to {shown}"));
                    }
                }
                Some(0) => self.run(ctx, ws, c.action),
                Some(_) => self.run(ctx, ws, c.alt.unwrap().1),
                None => {}
            }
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

    /// Finishes a restore of `a`'s copy with `report`, as the background job would,
    /// having read the open copy again (as it does when that copy was clean at the start).
    pub(crate) fn finish_restore_for_test(&mut self, a: AccountId, report: Report, reloaded: Workspace) {
        let (tx, rx) = std::sync::mpsc::channel();
        let run = Run { title: format!("Restore {}", self.accounts.label(&a)), at: stamp(), base: reloaded.layout.sync_dir.clone(), result: Ok(report) };
        tx.send(Job::Restored(run, a, Some(Box::new(reloaded)))).unwrap();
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
        self.run(ctx, ws, Action::Push { pc: false, src, to });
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

    pub(crate) fn busy_for_test(&self) -> bool {
        self.job.is_some()
    }

    /// Scrolls the results into view on the next frame, as a finished run does.
    pub(crate) fn scroll_to_results_for_test(&mut self) {
        self.show_result = true;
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

/// The red "Delete…" of the account `label` (accessible name "Delete <label>"), on a row of
/// its own, left-aligned, a gap below the buttons above it, so it can't be tapped by
/// mistake; whether it was clicked.
fn delete_row(ui: &mut egui::Ui, idle: bool, label: &str) -> bool {
    ui.add_space(ui.spacing().item_spacing.y);
    let row = vec2(ui.available_width(), widgets::min_touch());
    let name = format!("Delete {label}");
    ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.add_enabled(idle, |ui: &mut egui::Ui| widgets::danger_button_named(ui, "Delete…", &name)).clicked()
    })
    .inner
}

/// A refused run's line in Results: "Refused: <why>", or "<name>: nothing to delete".
fn refusal_line(r: &Refusal, label: &dyn Fn(&AccountId) -> String) -> String {
    match r {
        Refusal::NothingToDelete(_) | Refusal::UnsavedRemove(_) => refused_text(r, label),
        _ => format!("Refused: {}", refused_text(r, label)),
    }
}

/// Why a run was refused, naming an account by `label`.
fn refused_text(r: &Refusal, label: &dyn Fn(&AccountId) -> String) -> String {
    match r {
        Refusal::Sync(r) => sync_refused_text(r, label),
        Refusal::Unsaved(name) => format!("{name} is open with unsaved changes; Save or Discard them first"),
        Refusal::NothingToDelete(name) => format!("{name}: nothing to delete"),
        Refusal::UnsavedRemove(name) => format!("Save or discard {name}'s changes first."),
        Refusal::EditedMeanwhile(name) => {
            format!("{name} was edited meanwhile; its edits are kept. Save or Discard them, then try again")
        }
    }
}

/// Why osrs-sync refused a run, naming an account by `label`.
fn sync_refused_text(r: &Refused, label: &dyn Fn(&AccountId) -> String) -> String {
    match r {
        Refused::UnknownAccount(key) => match AccountId::from_key(key) {
            Some(a) => format!("No game folder for {}; log in with it there once first", label(&a)),
            None => r.to_string(),
        },
        _ => r.to_string(),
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

/// A result line as shown, accounts named by `label`:
/// - a pull: `Test Main · u0: entryswaps.dat -> current/` (the folder of its copy);
/// - a push: `Test Main · u0 copy -> Test Alt · u10: entryswaps.dat`, with
///   ` (new file)` when the game folder didn't have it;
/// - a skip: `Test Alt · u10: no entryswapsalt.dat (skipped)`;
/// - anything else `<source> -> <target>`, paths relative to `base` (the sync folder).
pub fn line_text(l: &ReportLine, base: &Path, label: &dyn Fn(&AccountId) -> String) -> String {
    let copy = |from: &End, to: &End| match (from, to) {
        (End::Game { account, name }, End::Copy { path, .. }) => {
            let dir = path.parent().map(|d| format!("{}/", rel_to(base, d))).unwrap_or_default();
            format!("{}: {name} -> {dir}", label(account))
        }
        (End::Copy { account, .. }, to @ End::Game { .. }) => format!("{} copy -> {}", label(account), end_text(to, base, label)),
        _ => format!("{} -> {}", end_text(from, base, label), end_text(to, base, label)),
    };
    match &l.subject {
        Some(Subject::Copied { from, to }) => copy(from, to),
        Some(Subject::Created { from, to }) => format!("{} (new file)", copy(from, to)),
        Some(Subject::Skipped { account, name }) => format!("{}: no {name} (skipped)", label(account)),
        Some(Subject::Backup(p)) => format!("Backup: {}", rel_to(base, p)),
        Some(Subject::Deleted { account: a, game, copy, backups, .. }) => {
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
            match parts.split_last() {
                None => format!("{}: taken off the removed accounts", label(a)),
                Some((last, [])) => format!("{}: deleted {last}", label(a)),
                Some((last, rest)) => format!("{}: deleted {} and {last}", label(a), rest.join(", ")),
            }
        }
        Some(Subject::RestoreStopped { account, file, done, backups }) => {
            osrs_sync::restore_stopped_text(&label(account), account, file, done, backups)
        }
        Some(Subject::BackedUp { name, to }) => format!("backed up {name} -> {}", rel_to(base, to)),
        Some(Subject::Restored { account, files, at }) => format!(
            "{}: restored {} from {} to current/{}/. Push to put them in the game.",
            label(account),
            files.join(", "),
            at.format("%Y-%m-%d %H:%M:%S"),
            account.key()
        ),
        None => l.text.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_sync::MemFs;

    const SYNC: &str = "/storage/emulated/0/Documents/bankstander";
    /// A second u0 account: its copies live in a folder of their own.
    const ALT: &str = "u0-1234567890123456789";

    #[test]
    fn rel_to_strips_sync_dir() {
        let b = Path::new(SYNC);
        let p = Path::new(SYNC).join("osrs_backups/u10/entryswaps_u10_20261202_224505.dat");
        assert_eq!(rel_to(b, &p), "osrs_backups/u10/entryswaps_u10_20261202_224505.dat");
        let outside = Path::new("/data/user/10/com.jagex.oldscape.android/files/entryswaps.dat");
        assert_eq!(rel_to(b, outside), outside.display().to_string());
        assert_eq!(rel_to(b, Path::new("/storage/emulated/0/Documents/bankstander2/x.dat")), "/storage/emulated/0/Documents/bankstander2/x.dat");
    }

    fn fixture() -> Vec<AccountId> {
        vec![AccountId::fixture(Place::U0), AccountId::fixture(Place::U10)]
    }

    const PREFS: &[u8] = include_bytes!("../../../osrs-formats/tests/fixtures/prefs_u0.dat");

    fn seeded() -> (MemFs, Layout) {
        let fs = MemFs::new();
        let l = Layout::android_default();
        for a in fixture() {
            for k in FileKind::ALL {
                let base = a.base(&l).unwrap().to_string_lossy().replace('\\', "/");
                let (game, copy): (&[u8], &[u8]) = if k == FileKind::Preferences2 { (PREFS, PREFS) } else { (b"data", b"old") };
                fs.put(&format!("{base}/{}", k.file_name()), game);
                fs.put(&l.current_path(&a, k).to_string_lossy(), copy);
            }
        }
        (fs, l)
    }

    fn at() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(22, 45, 5).unwrap()
    }

    /// Accounts without known names: "… 5555 · u0".
    fn nameless(a: &AccountId) -> String {
        osrs_sync::display_names(&[(a.clone(), None)]).remove(0)
    }

    fn texts(rep: &Report, l: &Layout) -> Vec<String> {
        rep.lines.iter().map(|x| line_text(x, &l.sync_dir, &nameless)).collect()
    }

    fn push_lines(src: PushSource) -> Vec<String> {
        let (fs, l) = seeded();
        let rep = osrs_sync::push(&fs, &l, &src, &fixture(), at()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        texts(&rep, &l)
    }

    #[test]
    fn push_each_line_names_source_then_target() {
        let lines = push_lines(PushSource::Each);
        assert!(lines.iter().any(|x| x == "… 2222 · u10 copy -> … 2222 · u10: entryswaps.dat"), "{lines:#?}");
        assert!(lines.iter().any(|x| x == "… 5555 · u0 copy -> … 5555 · u0: entryswaps.dat"), "{lines:#?}");
    }

    #[test]
    fn push_from_u0_line_names_u0_copy_going_to_u10() {
        let lines = push_lines(PushSource::From(AccountId::fixture(Place::U0)));
        assert!(lines.iter().any(|x| x == "… 5555 · u0 copy -> … 2222 · u10: entryswaps.dat"), "{lines:#?}");
        assert!(!lines.iter().any(|x| x.starts_with("… 2222 · u10 copy")), "{lines:#?}");
    }

    #[test]
    fn pull_line_names_account_and_target() {
        let (fs, l) = seeded();
        let rep = osrs_sync::pull(&fs, &l, at()).unwrap();
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 2222 · u10: entryswaps.dat -> current/u10-12222222222222222222/"), "{lines:#?}");
        let backup = "Backup: osrs_backups/u10-12222222222222222222/entryswaps_20261202_224505.dat";
        assert!(lines.iter().any(|x| x == backup), "{lines:#?}");
    }

    #[test]
    fn created_skipped_and_refused_lines_name_the_account() {
        let (fs, l) = seeded();
        let alt = AccountId::new(Place::U0, "1234567890123456789");
        let base = alt.base(&l).unwrap().to_string_lossy().replace('\\', "/");
        fs.put(&format!("{base}/preferences2.dat"), b"p");
        // Its own copy: it has none, so there is nothing to make entryswaps.dat from.
        let rep = osrs_sync::push(&fs, &l, &PushSource::Each, std::slice::from_ref(&alt), at()).unwrap();
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 6789 · u0: no entryswaps.dat (skipped)"), "{lines:#?}");
        let rep = osrs_sync::push(&fs, &l, &PushSource::From(AccountId::fixture(Place::U0)), std::slice::from_ref(&alt), at()).unwrap();
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 5555 · u0 copy -> … 6789 · u0: entryswaps.dat (new file)"), "{lines:#?}");
        let ghost = Refused::UnknownAccount(AccountId::new(Place::U10, "42").key());
        assert_eq!(refused_text(&ghost.into(), &nameless), "No game folder for … 42 · u10; log in with it there once first");
    }

    #[test]
    fn opened_folder_uses_game_names() {
        // Any folder outside current/<key>/, current/ itself included, is read and
        // saved with the game's names and backs up under its own name.
        for (dir, backup) in [("/elsewhere/stuff", "stuff"), ("/x/bankstander/current", "current")] {
            let (t, l) = folder_target(Path::new(dir), Some(Path::new("/s"))).unwrap();
            let SaveTarget::Folder { backup_dir, .. } = &t else { panic!() };
            assert_eq!(backup_dir, &Path::new("/s").join("osrs_backups").join(backup));
            for k in FileKind::ALL {
                assert_eq!(file_path(&l, &t, k).unwrap(), Path::new(dir).join(k.file_name()));
            }
        }
    }

    #[test]
    fn account_current_folder_uses_game_names_and_its_own_backups() {
        let dir = Path::new("/x/bankstander/current").join(ALT);
        let (t, l) = folder_target(&dir, None).unwrap();
        let SaveTarget::Folder { backup_dir, .. } = &t else { panic!() };
        assert_eq!(backup_dir, &Path::new("/x/bankstander").join("osrs_backups").join(ALT));
        assert_eq!(l.sync_dir, Path::new("/x/bankstander"));
        assert_eq!(file_path(&l, &t, FileKind::EntrySwaps).unwrap(), dir.join("entryswaps.dat"));
    }

    #[test]
    fn other_folder_backs_up_to_sync_dir() {
        assert!(folder_target(Path::new("/game/users/1"), None).is_none(), "needs the sync dir");
        assert!(folder_target(Path::new("/x/bankstander/current"), None).is_none(), "needs the sync dir");
        let (t, _) = folder_target(Path::new("/game/users/1"), Some(Path::new("/s"))).unwrap();
        let SaveTarget::Folder { backup_dir, .. } = t else { panic!() };
        assert_eq!(backup_dir, Path::new("/s").join("osrs_backups").join("pc-1"));
    }
}
