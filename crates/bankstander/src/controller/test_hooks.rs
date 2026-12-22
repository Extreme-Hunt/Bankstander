//! Test hooks: what the UI tests set up or read on the controller.

use super::*;

impl Controller {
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
        self.set_job(super::FONTS_JOB, rx);
    }

    /// A "Refresh fonts" run that stays running until the returned guard (its sender) is
    /// dropped.
    pub(crate) fn hold_fonts_job_for_test(&mut self) -> Box<dyn std::any::Any> {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        self.set_job(super::FONTS_JOB, rx);
        Box::new(tx)
    }

    /// Starts a job that panics with `message`.
    pub(crate) fn start_panicking_job_for_test(&mut self, message: &'static str) {
        self.start("Testing…", move |_| panic!("{message}"));
    }

    /// A job whose thread is gone without sending anything.
    pub(crate) fn start_vanished_job_for_test(&mut self) {
        let (_, rx) = std::sync::mpsc::channel();
        self.set_job("Vanishing…", rx);
    }

    /// Moves the operations' clock two seconds on: the next backups get a second of their
    /// own, with no waiting.
    pub(crate) fn next_second_for_test(&self) {
        self.clock.advance(2);
    }

    /// The open Backups list's "Back up now" of `a`, as pressed, but its job held until
    /// the returned handle is dropped (it then ends without a result).
    pub(crate) fn hold_list_backup_for_test(&mut self, a: AccountId) -> Box<dyn std::any::Any> {
        if let Some(d) = self.prompts.backups.as_mut().filter(|d| d.account == a) {
            d.running = true;
        }
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        self.set_job("Backing up…", rx);
        Box::new(tx)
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
    pub(crate) fn save_for_test(&mut self, ws: &Option<Workspace>) {
        self.start_save(ws, None);
    }

    /// Starts "Save first, then open `target`" as its confirm does once the disk check has
    /// passed (the job's result is taken in by a later frame).
    pub(crate) fn save_then_open_for_test(&mut self, ws: &Option<Workspace>, target: SaveTarget, layout: Layout) {
        self.start_save(ws, Some(Then::Open(target, layout)));
    }

    /// Runs a copy of `from` to `to` as its confirm does.
    pub(crate) fn copy_for_test(&mut self, ws: &Option<Workspace>, from: AccountId, to: Vec<AccountId>) {
        self.run(ws, Action::Sync(SyncOp::Copy { from, to, kinds: FileKind::ALL.to_vec(), from_copy: false }));
    }

    /// Starts restoring `set` into `a`'s game files as its confirm does.
    pub(crate) fn restore_for_test(&mut self, ws: &Option<Workspace>, a: AccountId, set: BackupSet) {
        let only = set.files.iter().map(|f| f.0).collect();
        let time = set_time(&set);
        self.start_restore(ws, a, set, only, time);
    }

    /// Starts opening `target` as an Open button does (with no unsaved changes to ask about).
    pub(crate) fn open_for_test(&mut self, ws: &Option<Workspace>, target: SaveTarget, layout: Layout) {
        self.run(ws, Action::Open(target, layout));
    }

    /// Auto's search finds what `find` says, from the next account read on (which looks
    /// in its job).
    pub(crate) fn find_clients_for_test(&mut self, find: crate::game_folder::Find) {
        self.find_clients = find;
    }

    /// The next game folder pick answers `dir` instead of opening the dialog.
    pub(crate) fn pick_game_folder_for_test(&mut self, dir: PathBuf) {
        self.picked_game_for_test = Some(dir);
    }

    /// The PC `users/` folder the layout uses (with or without a sync folder).
    pub(crate) fn layout_pc_users_for_test(&self) -> Option<PathBuf> {
        self.game_layout().pc_users
    }

    /// The next folder pick answers `dir` instead of opening the dialog.
    pub(crate) fn pick_sync_dir_for_test(&mut self, dir: PathBuf) {
        self.picked_for_test = Some(dir);
    }

    /// The desktop sync folder in use.
    pub(crate) fn sync_dir_for_test(&self) -> Option<&Path> {
        self.sync_dir.as_deref()
    }

    /// The settings file where the settings are written, once the writer has written
    /// every change asked for (empty: none).
    pub(crate) fn saved_settings_for_test(&self) -> String {
        self.flush_settings();
        let target = self.settings_target();
        let fs = target.fs();
        fs.read(&target.dir().join(osrs_sync::settings::FILE)).map(|b| String::from_utf8(b).unwrap()).unwrap_or_default()
    }

    /// The account opened live last, as if remembered from an earlier run.
    pub(crate) fn set_last_account_for_test(&mut self, a: Option<AccountId>) {
        self.reopen.last = a;
    }

    /// The edit-version answers in use.
    pub(crate) fn accepted_for_test(&self) -> &osrs_sync::Versions {
        self.accepted.versions()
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

    /// Every job uses `fs` (one that counts its calls, say), and copies and status use `l`.
    pub(crate) fn use_shared_fs_for_test(&mut self, fs: Arc<dyn Fs + Send + Sync>, l: Layout) {
        self.fs.shared = Some(fs);
        self.layout_override = Some(l);
    }

    /// How many jobs have made their files (`Fs`) so far: on the phone, root shells.
    /// Whether the last save of the open session's source got its undo steps (see
    /// `jobs::SAVED_WITH_UNDO`); `None` if none was saved.
    pub(crate) fn last_save_had_undo_for_test(&self, ws: &Option<Workspace>) -> Option<bool> {
        let source = &ws.as_ref()?.session.source;
        let rev = self.saved_at.iter().find(|(s, _)| s == source)?.1;
        super::jobs::SAVED_WITH_UNDO.lock().unwrap().iter().find(|(r, _)| *r == rev).map(|(_, u)| *u)
    }

    pub(crate) fn jobs_made_for_test(&self) -> usize {
        self.fs.made.load(std::sync::atomic::Ordering::SeqCst)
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

    /// The title of run `n` in Results (0 is the newest).
    pub(crate) fn run_title_for_test(&self, n: usize) -> String {
        self.results.runs[n].title.clone()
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
