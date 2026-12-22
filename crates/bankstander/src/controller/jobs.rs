//! The job runner: one job at a time (and the quiet disk read beside it), each on its own
//! thread with the files (`FsMaker`); what jobs send back (`Job`), the work they do, and
//! the Results log they end in.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::background::{panic_for_log, PANIC_TEXT_LOGGED};

/// Each save's session revision, and whether its workspace came with undo steps (EC-8:
/// a save's job gets a snapshot, never the whole history). Revisions are unique in the
/// process, so tests running side by side each find their own.
#[cfg(test)]
pub(crate) static SAVED_WITH_UNDO: std::sync::Mutex<Vec<(u64, bool)>> = std::sync::Mutex::new(Vec::new());

/// File operations running now (each job counts from its start until its thread ends).
pub(super) static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// How many file operations run now; a restart waits for them (see `restart`).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn jobs_running() -> usize {
    RUNNING.load(Ordering::SeqCst)
}

/// Counts one running job while it lives (dropped when the job's thread ends, panic or not).
struct Running;

impl Running {
    pub(super) fn start() -> Running {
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
pub(crate) struct FsMaker {
    /// App-writable scratch dir that root writes are staged in (Android).
    pub tmp_dir: PathBuf,
    /// Hands every job this one `Fs` instead (the UI tests' in-memory folders).
    #[cfg(test)]
    pub(super) shared: Option<Arc<dyn Fs + Send + Sync>>,
    /// How many `Fs` were made: on the phone each is a root shell (one `su`).
    #[cfg(test)]
    pub(super) made: Arc<AtomicUsize>,
}

impl std::fmt::Debug for FsMaker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FsMaker").field("tmp_dir", &self.tmp_dir).finish_non_exhaustive()
    }
}

impl FsMaker {
    pub(crate) fn new(tmp_dir: PathBuf) -> FsMaker {
        FsMaker {
            tmp_dir,
            #[cfg(test)]
            shared: None,
            #[cfg(test)]
            made: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Hands every job (and the settings writer) `fs` instead of the platform's.
    #[cfg(test)]
    pub(crate) fn use_for_test(&mut self, fs: Arc<osrs_sync::MemFs>) {
        self.shared = Some(fs);
    }

    /// [`FsMaker::use_for_test`] with any `Fs` (one that holds its writes, say).
    #[cfg(test)]
    pub(crate) fn use_any_for_test(&mut self, fs: Arc<dyn Fs + Send + Sync>) {
        self.shared = Some(fs);
    }

    /// Files that remember nothing they read (no `CachedFs`): the settings writer keeps
    /// one for a while (one root shell for many writes), and must read its file afresh
    /// each time.
    pub(crate) fn make_uncached(&self) -> Box<dyn Fs + Send> {
        #[cfg(test)]
        self.made.fetch_add(1, Ordering::SeqCst);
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

    /// How many `Fs` this maker (and its clones) made so far, as a function.
    #[cfg(test)]
    pub(crate) fn made_for_test(&self) -> impl Fn() -> usize {
        let made = self.made.clone();
        move || made.load(Ordering::SeqCst)
    }

    /// One job's files, remembering what the job read (`CachedFs`: on the phone each
    /// file operation is a root command, and a job checks the same files many times).
    pub(crate) fn make(&self) -> Box<dyn Fs + Send> {
        #[cfg(test)]
        self.made.fetch_add(1, Ordering::SeqCst);
        #[cfg(test)]
        if let Some(fs) = &self.shared {
            return Box::new(osrs_sync::CachedFs::new(fs.clone()));
        }
        #[cfg(target_os = "android")]
        {
            Box::new(osrs_sync::CachedFs::new(osrs_sync::RootFs::new(self.tmp_dir.clone())))
        }
        #[cfg(not(target_os = "android"))]
        {
            Box::new(osrs_sync::CachedFs::new(osrs_sync::LocalFs))
        }
    }
}

/// Why a run did nothing: osrs-sync refused, or the editor itself did.
pub(crate) enum Refusal {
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
    /// The account (named so) is open with a file read only: it is in a version
    /// bankstander doesn't know, not accepted (see `crate::versions`).
    ReadOnly { name: String, file: &'static str, version: String },
}

impl From<Refused> for Refusal {
    fn from(r: Refused) -> Refusal {
        Refusal::Sync(r)
    }
}

pub(crate) struct Run {
    pub(crate) title: String,
    pub(crate) at: String,
    /// The sync folder: paths under it are shown relative to it.
    pub(crate) base: PathBuf,
    pub(crate) result: Result<Report, Refusal>,
}

/// What an account read found: the accounts found on this side and their files, the
/// accounts with copies, and (when asked for) every one's name; `root` is whether root
/// access works (nothing is read without it).
pub(crate) struct StatusData {
    pub(crate) found: Vec<AccountId>,
    pub(crate) rows: Vec<StatusRow>,
    pub(crate) copies: Vec<AccountId>,
    /// The accounts with backups to restore.
    pub(crate) backups: Vec<AccountId>,
    /// The time of each one's newest backup set.
    pub(crate) last_backup: Vec<(AccountId, chrono::DateTime<chrono::Utc>)>,
    /// The accounts removed from the app (left out of the lists above).
    pub(crate) removed: Vec<AccountId>,
    /// The removed accounts with a game folder on this side.
    pub(crate) removed_found: Vec<AccountId>,
    pub(crate) names: Option<Vec<(AccountId, Option<String>)>>,
    pub(crate) root: bool,
    /// "Keep backups" as saved in the sync folder (`None`: no sync folder, or no root).
    pub(crate) keep: Option<Keep>,
    /// What couldn't be read (a failed check is shown, never read as "nothing there").
    pub(crate) problems: Vec<String>,
    /// The game was running (an unreadable process list is not).
    pub(crate) running: bool,
    /// The PC client's users folder is there (a failed check counts as there).
    pub(crate) pc_client: bool,
    /// The sync folder's settings file as read (`None`: not read, or no sync folder).
    pub(crate) settings: Option<osrs_sync::settings::Doc>,
    /// The PC client's folder as this read looked for it (desktop; `None`: not looked for).
    pub(crate) game: Option<crate::game_folder::GameFolder>,
}

/// A save, the session read back from disk if every write succeeded, the copy run
/// after it ("Save and copy", with its number of targets), the saved session's
/// revision and source, and the instant the save ran at (its backups are named by it).
/// `then`: what "Save first" asked for, run once the save has gone through (it travels
/// with the save job, so a save that ends without a result drops it).
pub(crate) struct Saved {
    pub(crate) run: Run,
    pub(crate) reloaded: Option<Box<Workspace>>,
    pub(crate) copied: Option<(Run, usize)>,
    pub(crate) revision: u64,
    pub(crate) source: SaveTarget,
    pub(crate) at: chrono::DateTime<chrono::Utc>,
    pub(crate) then: Option<Then>,
    /// What a save that failed on some files did write, by kind (see `save_run`).
    pub(crate) written: Vec<(FileKind, Vec<u8>)>,
}

pub(crate) enum Job {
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
    /// An account's backup sets, listed afresh for the Backups list (with which files are
    /// the same as the game's now), or why they couldn't be (see `list_for_backups`).
    BackupsListed { account: AccountId, folder: String, sets: Result<ListedSets, String> },
    /// A restore of a backup (made `at`, as shown) into this account's game files: its
    /// run, and the open session of the account read again (`reloaded`, when the restore
    /// went through) if it is still at `revision`, the one it was at when the restore began.
    Restored { run: Run, account: AccountId, at: String, reloaded: Option<Box<Workspace>>, revision: u64 },
    /// "Back up now" of this account: its run, and its Backups list read again when it
    /// was started from there (the folder as shown, and the sets or why not).
    BackedUp { run: Run, account: AccountId, listed: Option<(String, Result<ListedSets, String>)> },
    /// The backups of a save's account, listed to find `backups`, the ones the save made
    /// of the game files it wrote over (its restore point), or why they couldn't be.
    SaveBackupListed { account: AccountId, backups: Vec<PathBuf>, sets: Result<Vec<BackupSet>, String> },
    /// Removing this account from the app (or bringing it back): its run, and whether
    /// it is now removed (the removal was written).
    Removed(Run, AccountId, bool),
    /// The draft found at start-up, and its source read afresh.
    /// `settings`: the sync folder's settings file, read first when it wasn't read yet (the
    /// phone at start), so the draft check knows the "Continue" answers.
    DraftChecked { stored: Box<Stored>, ws: Box<Workspace>, settings: Option<osrs_sync::settings::Doc> },
    /// "Copy settings…" of an account with no game folder on this device: its copy's
    /// files as checked (for the Copy dialog: which there are, and when last written).
    CopySource { from: AccountId, files: Vec<(FileKind, std::io::Result<Option<osrs_sync::FileInfo>>)> },
    /// The Copy dialog's choice, whether the game is closed (`check_closed`), and, unless
    /// it runs, the change check of `CopyChecked` made in the same job.
    CopyClosed { dialog: CopyDialog, closed: Result<(), Refused>, found: Option<Result<Checked, Refused>> },
    /// The Copy dialog's choice, and the game files it would replace although they
    /// changed since the last copy, and those that couldn't be checked (or why nothing
    /// could be).
    CopyChecked { dialog: CopyDialog, found: Result<Checked, Refused> },
    /// A job that changed some accounts' files (`job`), and what an account read finds
    /// about those accounts now, read in the same job (see [`StatusPatch`]): it is taken
    /// in instead of reading every account again.
    WithStatus(Box<Job>, StatusPatch),
    /// The open session (at `revision` when the job began) checked against its files on
    /// disk: `ws` is it with the changed files that had no edits read again (`reloaded`).
    /// Before a save, the changed files with edits are merged with the game's version
    /// where nothing clashed (`merged`); `conflicts` are the others (on a return check,
    /// every changed file with edits). `check` says what follows.
    DiskChecked { ws: Box<Workspace>, revision: u64, reloaded: Vec<FileKind>, merged: Vec<FileKind>, conflicts: Vec<Conflict>, check: Check },
}

/// What an account read finds about some accounts, read at the end of a job that
/// changed only their files (a save, a copy, a restore): their files, whether they have a
/// copy and backups, their newest backup, their names (when asked), and whether the game
/// runs. Taken in by [`Controller::apply_patch`].
pub(crate) struct StatusPatch {
    pub(crate) accounts: Vec<AccountId>,
    pub(crate) rows: Vec<StatusRow>,
    pub(crate) copies: Vec<AccountId>,
    pub(crate) backups: Vec<AccountId>,
    pub(crate) last_backup: Vec<(AccountId, chrono::DateTime<chrono::Utc>)>,
    pub(crate) names: Option<Vec<(AccountId, Option<String>)>>,
    pub(crate) running: bool,
}

/// `job`, with what an account read finds about `accounts` now (see [`StatusPatch`]), read
/// with the job's own files: most of it is already known to them, so it costs a few root
/// commands, not a job and a whole read of its own. Without root, or with no accounts,
/// `job` alone (the accounts are then read again as before). `names`: their names too.
pub(super) fn with_status(fs: &dyn Fs, l: &Layout, job: Job, accounts: &[AccountId], names: bool) -> Job {
    if accounts.is_empty() || !fs.root_ok() {
        return job;
    }
    let mut accounts: Vec<AccountId> = accounts.to_vec();
    accounts.sort_by(|a, b| a.order_key().cmp(&b.order_key()));
    accounts.dedup();
    let rows = osrs_sync::status_for(fs, l, &accounts);
    let files: Vec<PathBuf> = accounts.iter().flat_map(|a| FileKind::ALL.map(|k| l.current_path(a, k))).collect();
    let checked = fs.stat_many(&files);
    let n = FileKind::ALL.len();
    let copies = accounts.iter().enumerate().filter(|(i, _)| checked[i * n..(i + 1) * n].iter().any(|c| matches!(c, Ok(Some(_))))).map(|(_, a)| a.clone()).collect();
    let last: Vec<(AccountId, Option<chrono::DateTime<chrono::Utc>>)> = accounts.iter().map(|a| (a.clone(), osrs_sync::last_backup_at(fs, l, a))).collect();
    let backups = last.iter().filter(|(_, at)| at.is_some()).map(|(a, _)| a.clone()).collect();
    let last_backup = last.iter().filter_map(|(a, at)| Some((a.clone(), (*at)?))).collect();
    let names = names.then(|| osrs_sync::read_names(fs, l, &accounts));
    let running = matches!(fs.game_running(), Ok(true));
    Job::WithStatus(Box::new(job), StatusPatch { accounts, rows, copies, backups, last_backup, names, running })
}

/// The open session after a run that wrote some of its files.
pub(crate) struct Reread {
    /// Its revision when the run started.
    pub(crate) revision: u64,
    /// Its files read again, if it had no unsaved changes then.
    pub(crate) ws: Option<Box<Workspace>>,
}

/// The open session as a copy starts, to read it again afterwards if the run
/// writes its files.
pub(crate) struct OpenAtStart {
    pub(crate) source: SaveTarget,
    pub(crate) layout: Layout,
    pub(crate) revision: u64,
    pub(crate) clean: bool,
}

impl OpenAtStart {
    pub(super) fn of(ws: &Option<Workspace>) -> Option<OpenAtStart> {
        let w = ws.as_ref()?;
        let s = &w.session;
        Some(OpenAtStart { source: s.source.clone(), layout: w.layout.clone(), revision: s.revision(), clean: s.dirty().is_empty() })
    }

    /// After the run: `None` if it wrote none of the session's files.
    pub(super) fn after(self, fs: &dyn Fs, result: &Result<Report, Refusal>) -> Option<Reread> {
        if !result.as_ref().is_ok_and(|r| wrote_to(r, &self.source, &self.layout)) {
            return None;
        }
        let ws = self.clean.then(|| Box::new(Workspace::load(fs, self.layout, self.source)));
        Some(Reread { revision: self.revision, ws })
    }
}

/// Whether `rep` says it wrote a file of `source`: its game folder, or the folder
/// (such as a copy in `current/`) it was opened from.
pub(super) fn wrote_to(rep: &Report, source: &SaveTarget, l: &Layout) -> bool {
    rep.lines.iter().any(|x| wrote_line_to(x, source, l))
}

/// Whether the line `x` says a file of `source` was written (see [`wrote_to`]).
pub(super) fn wrote_line_to(x: &osrs_sync::ReportLine, source: &SaveTarget, l: &Layout) -> bool {
    let Some(Subject::Copied { to, .. } | Subject::Created { to, .. }) = &x.subject else { return false };
    match (to, source) {
        (End::Game { account, .. }, SaveTarget::Game(g)) => account == g,
        (End::Game { account, .. }, SaveTarget::Folder { dir, .. }) => account.base(l).as_deref() == Some(dir.as_path()),
        (End::Copy { path, .. } | End::File(path), SaveTarget::Folder { dir, .. }) => path.parent() == Some(dir.as_path()),
        _ => false,
    }
}

/// Adds the failed line of `kept` to `run`'s report (logged without the account's name).
pub(super) fn fail_in(run: &mut Run, kept: super::poll::Kept) {
    if let Ok(rep) = &mut run.result {
        rep.fail_private(kept.shown, &kept.logged);
    }
}

/// A run that failed without a report of its own (the job panicked or vanished, or a
/// backup listing failed). `label` is the job's busy label, e.g. "Saving…", or a title.
pub(super) fn failed_run(label: &str, text: String) -> Run {
    let mut report = Report::default();
    report.fail(text);
    run_of(label, report)
}

/// [`failed_run`] whose `text` may hold what the user typed: `logged` is logged instead.
fn failed_run_private(label: &str, text: String, logged: &str) -> Run {
    let mut report = Report::default();
    report.fail_private(text, logged);
    run_of(label, report)
}

fn run_of(label: &str, report: Report) -> Run {
    let title = label.trim_end_matches('…').to_string();
    Run { title, at: stamp(), base: PathBuf::new(), result: Ok(report) }
}

/// When a run finished, as Results shows it: local time, "17 Dec 12:58:04" (`when_stamp`,
/// with the seconds: runs a moment apart stay apart).
pub(super) fn stamp() -> String {
    let now = chrono::Utc::now();
    when_stamp(now, now, &chrono::Local, true)
}

/// `w`'s files read again from disk.
pub(super) fn reread(fs: &dyn Fs, w: &Workspace) -> Box<Workspace> {
    Box::new(Workspace::load(fs, w.layout.clone(), w.session.source.clone()))
}

/// Saves `w`, and reads it back from disk if every write succeeded (an old backup that
/// retention could not delete afterwards is a failed line, not a failed save). Then its
/// edits are on disk, so their draft goes (here, so it goes even if the app never sees
/// the result). `at` is the instant it runs at (its backups are named by it). A save that
/// failed on some files gives the bytes of those it did write, by kind.
pub(super) fn save_run(fs: &dyn Fs, w: &Workspace, title: String, drafts: &Keeper, at: chrono::DateTime<chrono::Utc>) -> SaveRun {
    #[cfg(test)]
    SAVED_WITH_UNDO.lock().unwrap_or_else(|e| e.into_inner()).push((w.session.revision(), w.session.can_undo()));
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
pub(crate) struct SaveRun {
    pub(crate) run: Run,
    pub(crate) reloaded: Option<Box<Workspace>>,
    pub(crate) written: Vec<(FileKind, Vec<u8>)>,
}

/// The kinds `rep`, a save's report, says it wrote to `source`'s own files.
pub(super) fn written_kinds(rep: &Report, source: &SaveTarget, l: &Layout) -> Vec<FileKind> {
    rep.lines
        .iter()
        .filter(|x| wrote_line_to(x, source, l))
        .filter_map(|x| match &x.subject {
            Some(Subject::Copied { to, .. } | Subject::Created { to, .. }) => FileKind::ALL.into_iter().find(|k| k.file_name() == to.name()),
            _ => None,
        })
        .collect()
}

/// The backups a save made of the game files it wrote over (its restore point): of its
/// snapshot (every game file of the account), the backups of the kinds it wrote to the
/// game. The others stay as the game has them.
pub(super) fn game_backups(rep: &Report) -> Vec<PathBuf> {
    let written: Vec<String> = rep
        .lines
        .iter()
        .filter_map(|x| match &x.subject {
            Some(Subject::Copied { to: to @ End::Game { .. }, .. }) => Some(to.name()),
            _ => None,
        })
        .collect();
    let kind_of = |p: &PathBuf| osrs_sync::parse_backup_path(p).map(|b| b.0);
    rep.lines
        .iter()
        .filter_map(|x| match &x.subject {
            Some(Subject::Backup(p) | Subject::BackupThere(p)) if kind_of(p).is_some_and(|k| written.iter().any(|w| w == k.file_name())) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

/// Runs "Copy settings to other accounts": refused while the game runs; `from`'s copy
/// refreshed from its game files (`pull_account`; not for a source with no game folder
/// on this device, `from_copy`, whose copy is pushed as it is), and only if that went
/// through, its files of `kinds` written to `to` (the PC client's accounts for PC
/// targets). One report for both steps; a refusal or a failure of the first stops it there. A game file in a version
/// bankstander doesn't know is read or written over only when `ok` allows it (see
/// `osrs_sync::Versions::check`).
pub(super) fn sync_op(fs: &dyn Fs, l: &Layout, op: SyncOp, at: chrono::DateTime<chrono::Utc>, ok: &osrs_sync::Versions) -> Result<Report, Refused> {
    let SyncOp::Copy { from, to, kinds, from_copy } = op;
    // Without root the steps refuse themselves (`NoRoot`).
    if let Err(Refused::GameRunning) = osrs_sync::check_closed(fs) {
        return Err(Refused::GameRunning);
    }
    let mut rep = if from_copy { Report::default() } else { osrs_sync::pull_account(fs, l, &from, at)? };
    if rep.op_failures() > 0 {
        return Ok(rep);
    }
    let src = PushSource::From(from.clone());
    // The targets are this device's accounts: the PC client's, or the phone's.
    let pc = to.first().map_or(from.place, |t| t.place) == Place::Pc;
    let pushed = if pc { osrs_sync::push_pc(fs, l, &src, &to, &kinds, at, ok) } else { osrs_sync::push(fs, l, &src, &to, &kinds, at, ok) }?;
    rep.append(pushed);
    Ok(rep)
}

/// The finished "Refresh fonts" run: one line per built face, or the error.
pub(super) fn fonts_job(dir: PathBuf, result: Result<Vec<(Face, Vec<u8>)>, fonts::RefreshError>) -> Job {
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

/// The one job slot, and the quiet disk read beside it.
#[derive(Default)]
pub(crate) struct JobSlot {
    /// The running job and its busy label ("Saving…").
    pub(crate) job: Option<(String, Receiver<Job>)>,
    /// The quiet disk read on coming back (see [`Controller::check_disk`]): beside
    /// `job`, not counted as busy (no strip; Save stays ready). Any job that starts drops
    /// it.
    pub(crate) quiet: Option<Receiver<Job>>,
}

/// The Results log: the last runs, newest first.
#[derive(Default)]
pub(crate) struct Results {
    pub(crate) runs: Vec<Run>,
    /// A run just finished: scroll its result into view.
    pub(crate) scroll: bool,
    /// What failed in runs added since Results was last shown open (a refusal counts
    /// one): its closed header says so, whether or not the run was scrolled to.
    pub(crate) unseen: usize,
}

impl Results {
    /// Adds `run` as the newest (the oldest beyond [`LOG_LEN`] go); `scroll` brings it into
    /// view.
    pub(super) fn push(&mut self, run: Run, scroll: bool) {
        // One line per finished run: what it wrote (V-6).
        log::info!("{}", super::report::run_log_line(&run));
        self.unseen += match &run.result {
            Ok(rep) => rep.failures,
            Err(_) => 1,
        };
        self.runs.insert(0, run);
        self.runs.truncate(LOG_LEN);
        self.scroll |= scroll;
    }
}

impl Controller {
    /// Runs `f` as the one job. Only when none runs: a job started over another
    /// would drop that one's result. It drops the quiet disk read, if one runs.
    pub(super) fn start(&mut self, label: &str, f: impl FnOnce(&dyn Fs) -> Job + Send + 'static) {
        debug_assert!(self.jobs.job.is_none(), "a job started over {:?}", self.jobs.job.as_ref().map(|j| &j.0));
        self.error = None;
        #[cfg(not(target_os = "android"))]
        {
            self.sync_dir_note = None;
        }
        let rx = self.spawn_job(label, f);
        self.set_job(label, rx);
    }

    /// Fills the one job slot with `rx`, labelled `label`, dropping the quiet disk read:
    /// any job that starts, Save included, runs its own check.
    pub(super) fn set_job(&mut self, label: &str, rx: Receiver<Job>) {
        self.jobs.quiet = None;
        self.jobs.job = Some((label.to_string(), rx));
    }

    /// Runs `f` on a thread with the controller's files, counted as a running file operation;
    /// a panic is a failed run titled `label`.
    pub(super) fn spawn_job(&self, label: &str, f: impl FnOnce(&dyn Fs) -> Job + Send + 'static) -> Receiver<Job> {
        let maker = self.fs.clone();
        let title = label.to_string();
        // Results shows the message; the log doesn't (it may quote the user's text).
        let on_panic = move |m: String| {
            Job::Ran(failed_run_private(&title, format!("Stopped with an error: {m}"), &panic_for_log(&m, PANIC_TEXT_LOGGED)), None)
        };
        let running = Running::start();
        let job = move || {
            let _running = running;
            let fs = maker.make();
            let job = f(fs.as_ref());
            // Ending the root shell (it may take up to half a second) is not the job's:
            // the result goes first.
            std::thread::spawn(move || drop(fs));
            job
        };
        spawn(&self.repaint, job, on_panic)
    }
}
