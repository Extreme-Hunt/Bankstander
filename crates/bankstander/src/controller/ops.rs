//! The account operations the screens start: open, copy, restore, back up, remove,
//! delete and "Keep backups", each checked first and run as a job.

use super::*;

impl Controller {
    /// Opens `target`. If `ws` has unsaved changes, asks first: "Save first" (then open),
    /// "Discard and open" (red) or Cancel.
    pub(crate) fn request_open(&mut self, ws: &Option<Workspace>, target: SaveTarget, layout: Layout) {
        match ws.as_ref().filter(|w| !w.session.dirty().is_empty()) {
            None => self.run(ws, Action::Open(target, layout)),
            Some(w) => {
                let doing = format!("Opening {}", self.describe(&target, &layout, true));
                let save = Action::SaveThenOpen(target.clone(), layout.clone());
                self.unsaved_question(ws, w, &doing, save, ("Discard and open", Action::Open(target, layout)));
            }
        }
    }

    /// Closes the open session: nothing is open after it. If it has unsaved changes, asks
    /// first: "Save first" (then close), "Discard and close" (red) or Cancel.
    pub(crate) fn request_close(&mut self, ws: &Option<Workspace>) {
        let Some(w) = ws.as_ref() else { return };
        if w.session.dirty().is_empty() {
            // Closing needs the session itself: `poll` does it.
            self.due.close = true;
            return;
        }
        self.unsaved_question(ws, w, "Closing it", Action::SaveThenClose, ("Discard and close", Action::Close));
    }

    /// The question before `doing` ("Opening Test Alt · Work") drops the unsaved changes
    /// of `w`, the open session: "Save first" (`save`), `discard` (red) or Cancel. It names
    /// the session as the chip does (a copy or a folder is not taken for the live game)
    /// and the changes by area; the files are folded.
    fn unsaved_question(&mut self, ws: &Option<Workspace>, w: &Workspace, doing: &str, save: Action, discard: (&'static str, Action)) {
        let shown = self.open_label(ws);
        self.prompts.confirm = Some(Confirm {
            title: format!("{shown} has unsaved changes"),
            lines: vec![format!("Unsaved changes in {}.", unsaved_areas(&w.session)), format!("{doing} discards them unless you save first.")],
            folded: w.session.dirty().iter().map(|k| k.file_name().to_string()).collect(),
            button: "Save first",
            action: save,
            alt: Some(discard),
            can_confirm: true,
            danger: false,
            red_alt: true,
        });
    }

    /// Closes the open session now, its unsaved changes (if any) and their draft dropped.
    pub(super) fn close(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome) {
        if let Some(w) = ws.take() {
            if !w.session.dirty().is_empty() {
                self.drafts.discarded(&w.session.source, w.session.revision());
            }
            out.opened = true;
        }
    }

    pub(super) fn run(&mut self, ws: &Option<Workspace>, action: Action) {
        match action {
            Action::Open(target, layout) => {
                let shown = self.describe(&target, &layout, true);
                self.start_open(ws, target, layout, &format!("Opening {shown}…"), format!("Open {shown}"), true);
            }
            // Need the workspace itself: `confirm_answered` does them.
            Action::Close => {}
            Action::Restore { account, set, only, time } => self.start_restore(ws, account, set, only, time),
            // "Save first": the save checks the game's files first, as Save does.
            Action::SaveThenRestore { account, set, only, time } => self.check_disk_for(ws, Check::Save(Some(Then::Restore(account, Box::new(set), only, time)))),
            Action::SaveThenCheckCopy(d) => self.check_disk_for(ws, Check::Save(Some(Then::CheckCopy(d)))),
            Action::SaveThenOpen(target, layout) => self.check_disk_for(ws, Check::Save(Some(Then::Open(target, layout)))),
            Action::SaveThenClose => self.check_disk_for(ws, Check::Save(Some(Then::Close))),
            Action::SaveThen(next) => self.check_disk_for(ws, Check::Save(Some(Then::Copy(next)))),
            // `confirm_dialog` drops the edits (it has the workspace); then the check.
            Action::DiscardThenCheckCopy(d) => self.check_copy(d),
            Action::Conflict { keep, resolve } => self.resolve_conflict(ws, keep, resolve),
            Action::Sync(op) => {
                let Some(l) = self.known_layout() else { return };
                let (label, title, n) = self.op_titles(&op);
                if let Some(why) = self.read_only_refusal(ws, &op.accounts()) {
                    return self.refuse(title, why);
                }
                // A copy writes the source's copy and the targets' game folders: the open
                // session's files may be among them.
                let open = OpenAtStart::of(ws);
                let (clock, ok) = (self.clock.clone(), self.accepted.versions().clone());
                self.start(label, move |fs| {
                    let changed = op.accounts();
                    let result = sync_op(fs, &l, op, clock.now(), &ok).map_err(Refusal::from);
                    let reread = open.and_then(|o| o.after(fs, &result));
                    let job = Job::Copied { run: Run { title, at: stamp(), base: l.sync_dir.clone(), result }, reread, n };
                    with_status(fs, &l, job, &changed, false)
                });
            }
        }
    }

    /// Reads `target` in a job (`label` while it runs). It replaces the open session
    /// only if that has not been edited since (else Results says so, under `title`).
    /// `edit`: an open the user asked for, after which the app shows its swaps; a re-read
    /// (Discard's) leaves the screen as it is.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_open(&mut self, ws: &Option<Workspace>, target: SaveTarget, layout: Layout, label: &str, title: String, edit: bool) {
        let revision = ws.as_ref().map(|w| w.session.revision());
        self.start(label, move |fs| {
            let ws = Box::new(Workspace::load(fs, layout, target));
            Job::Opened { ws, revision, title, edit }
        });
    }

    /// The busy label, the Results title and the number of targets of a copy: "Copy
    /// Test Main · Personal to 3 accounts".
    pub(super) fn op_titles(&self, op: &SyncOp) -> (&'static str, String, usize) {
        let SyncOp::Copy { from, to, .. } = op;
        let n = to.len();
        let s = if n == 1 { "" } else { "s" };
        ("Copying…", format!("Copy {} to {n} account{s}", self.accounts.label(from)), n)
    }

    /// "Copy settings…" on `from`'s row: the Copy dialog, every file ticked, with the other
    /// accounts on this device as targets, none ticked. A source with no game folder on
    /// this device (Task 8: the phone's copy on the desktop) is copied from its copy: which
    /// files it has and when they were last written are checked first, in a job (see
    /// `copy_source_read`).
    pub(crate) fn open_copy(&mut self, from: AccountId) {
        if self.accounts.found.contains(&from) {
            let targets = self.copy_targets(&from);
            self.prompts.copy = Some(CopyDialog { from, from_copy: None, targets, files: FileKind::ALL.map(|k| (k, true)).to_vec() });
            return;
        }
        let Some(l) = self.known_layout() else { return };
        let label = format!("Reading the copy of {}…", self.accounts.label(&from));
        self.start(&label, move |fs| {
            let paths: Vec<PathBuf> = FileKind::ALL.iter().map(|k| l.current_path(&from, *k)).collect();
            let files = FileKind::ALL.into_iter().zip(fs.stat_many(&paths)).collect();
            Job::CopySource { from, files }
        });
    }

    /// The Copy dialog's targets for `from`: this device's accounts but `from`, none ticked.
    /// The PC entry of the phone account copied from is one (another account here).
    fn copy_targets(&self, from: &AccountId) -> Vec<(AccountId, bool)> {
        self.accounts.found.iter().filter(|a| *a != from).map(|a| (a.clone(), false)).collect()
    }

    /// The copy of `from` (no game folder on this device) as checked (`Job::CopySource`):
    /// the Copy dialog with a tick for each file it has, all ticked, and the line saying
    /// where the files come from and how fresh. A file whose check failed is offered: the
    /// copy then says why it can't be read.
    ///
    /// Ruling (Task 8): "last synced" is the newest time the copy's files were written,
    /// not `synced.txt`: the record holds no time, isn't rewritten by every write of the
    /// copy (a Save to the copy's folder leaves it) and may be missing or moved aside as
    /// damaged; the files are what is copied, and a sync tool keeps their times. Cost: a
    /// tool that doesn't keep them shows when they arrived.
    pub(super) fn copy_source_read(&mut self, from: AccountId, files: Vec<(FileKind, std::io::Result<Option<osrs_sync::FileInfo>>)>) {
        let kinds = files.iter().filter(|(_, i)| !matches!(i, Ok(None))).map(|(k, _)| (*k, true)).collect();
        let at = files.iter().filter_map(|(_, i)| i.as_ref().ok()?.as_ref()?.modified).max().map(chrono::DateTime::<chrono::Utc>::from);
        let line = copy_source_line(from.place, at, chrono::Utc::now(), &chrono::Local);
        let targets = self.copy_targets(&from);
        self.prompts.copy = Some(CopyDialog { from, from_copy: Some(line), targets, files: kinds });
    }

    /// Next in the Copy dialog: first checks that the game is closed (a running game is a
    /// toast, and nothing else happens), and in the same job which game files the copy
    /// would replace although they changed (see `check_copy`); see `Job::CopyClosed`.
    pub(super) fn check_copy_closed(&mut self, d: CopyDialog) {
        let Some(l) = self.sync_layout() else { return };
        let ok = self.accepted.versions().clone();
        self.start(CHECKING_CLOSED, move |fs| {
            let closed = osrs_sync::check_closed(fs);
            let found = (closed != Err(Refused::GameRunning)).then(|| osrs_sync::copy_conflicts(fs, &l, &d.from, &d.ticked(), &d.kinds(), &ok, d.from_copy.is_some()));
            Job::CopyClosed { closed, found, dialog: d }
        });
    }

    /// The open session, if it is the game folder of a target ticked in `d` and has
    /// unsaved edits in the files copied. Edits only in other files stay: the copy leaves
    /// those files alone, and a dirty session is not read again after it.
    fn unsaved_target<'w>(ws: &'w Option<Workspace>, d: &CopyDialog) -> Option<&'w Workspace> {
        let kinds = d.kinds();
        ws.as_ref().filter(|w| w.session.dirty().iter().any(|k| kinds.contains(k)) && d.ticked().iter().any(|t| Self::is_game_of(w, t)))
    }

    /// The game is closed and the change check made (`found`): its confirm, unless a target
    /// is open with unsaved edits (asked about first, see `ask_copy_target`).
    pub(super) fn copy_checked_closed(&mut self, ws: &mut Option<Workspace>, d: CopyDialog, found: Option<Result<Checked, Refused>>) {
        match found {
            Some(found) if Self::unsaved_target(ws, &d).is_none() => {
                self.on_copy_checked(ws, d, found);
            }
            _ => self.ask_copy_target(ws, d),
        }
    }

    /// The game is closed: if a target is open with unsaved changes, asks to save or discard
    /// them first; else goes on to the change check.
    pub(super) fn ask_copy_target(&mut self, ws: &Option<Workspace>, d: CopyDialog) {
        let Some(w) = Self::unsaved_target(ws, &d) else {
            self.check_copy(d);
            return;
        };
        let shown = self.describe(&w.session.source, &w.layout, true);
        self.prompts.confirm = Some(Confirm {
            title: format!("{shown} has unsaved changes"),
            lines: vec![
                format!("Unsaved changes in {}.", unsaved_areas(&w.session)),
                "Copying replaces its files. Save first writes your changes to the game (its backup keeps them); Discard drops them.".into(),
            ],
            folded: w.session.dirty().iter().map(|k| k.file_name().to_string()).collect(),
            button: "Save first",
            action: Action::SaveThenCheckCopy(d.clone()),
            alt: Some(("Discard", Action::DiscardThenCheckCopy(d))),
            can_confirm: true,
            danger: false,
            red_alt: true,
        });
    }

    /// Whether `w` is `a`'s game folder (as an account, or opened as a folder).
    pub(super) fn is_game_of(w: &Workspace, a: &AccountId) -> bool {
        match &w.session.source {
            SaveTarget::Game(g) => g == a,
            SaveTarget::Folder { dir, .. } => a.base(&w.layout).as_deref() == Some(dir.as_path()),
        }
    }

    /// Whether `a`'s game folder is open (live). An old copy of it in `current/` is not:
    /// its card opens the game folder.
    pub(crate) fn live_for(ws: &Option<Workspace>, a: &AccountId) -> bool {
        ws.as_ref().is_some_and(|w| Self::is_game_of(w, a))
    }

    /// Checks which game files the copy would replace although they changed since the
    /// last copy, then shows the confirm.
    pub(super) fn check_copy(&mut self, d: CopyDialog) {
        let Some(l) = self.known_layout() else { return };
        let (to, kinds, ok) = (d.ticked(), d.kinds(), self.accepted.versions().clone());
        self.start(CHECKING, move |fs| {
            // Against what the copy writes: the source's game files, or its copy as it is
            // when copied from it (see `sync_op`).
            let found = osrs_sync::copy_conflicts(fs, &l, &d.from, &to, &kinds, &ok, d.from_copy.is_some());
            Job::CopyChecked { dialog: d, found }
        });
    }

    /// "Delete Test Main · Personal": the Results title of a delete.
    pub(super) fn delete_title(&self, a: &AccountId) -> String {
        format!("Delete {}", self.accounts.label(a))
    }

    /// The account whose copy in `current/` is the open session, if one's is.
    pub(crate) fn copy_of(&self, ws: &Option<Workspace>) -> Option<AccountId> {
        let w = ws.as_ref()?;
        self.accounts.all().into_iter().find(|a| w.session.source.is_current_of(&w.layout, a))
    }

    /// The open session if it is `a`'s: its game folder, or its copy in `current/`.
    pub(super) fn open_for<'w>(ws: &'w Option<Workspace>, a: &AccountId) -> Option<&'w Workspace> {
        ws.as_ref().filter(|w| match &w.session.source {
            SaveTarget::Game(g) => g == a,
            t @ SaveTarget::Folder { .. } => t.is_current_of(&w.layout, a),
        })
    }

    /// The layout a delete uses. It needs only the game folders, not the sync
    /// folder, so on the desktop it works before that folder is chosen (as reading the
    /// accounts does); there is always one.
    pub(super) fn delete_layout(&self) -> Layout {
        self.game_layout()
    }

    /// Shows in Results that deleting `a`'s folders was refused.
    pub(super) fn refuse_delete(&mut self, a: &AccountId, why: Refusal) {
        self.refuse(self.delete_title(a), why);
    }

    /// Shows in Results that the run `title` was refused, and says so in a toast (Results
    /// is in Settings, not where the button was).
    pub(super) fn refuse(&mut self, title: String, why: Refusal) {
        let base = self.delete_layout().sync_dir;
        self.finish_run(Run { title, at: stamp(), base, result: Err(why) });
    }

    /// "Backups…": lists `a`'s backup sets afresh, then opens the Backups list.
    pub(crate) fn ask_backups(&mut self, a: AccountId) {
        let Some(l) = self.known_layout() else { return };
        let folder = self.backups_folder(&l, &a);
        let label = format!("Reading the backups of {}…", self.accounts.label(&a));
        self.start(&label, move |fs| {
            // Strict: a listing that fails is said, never shown as no backups.
            let sets = list_for_backups(fs, &l, &a);
            Job::BackupsListed { account: a, folder, sets }
        });
    }

    /// `a`'s backup folder as the Backups list shows it.
    fn backups_folder(&self, l: &Layout, a: &AccountId) -> String {
        let dir = l.backup_dir_for(a);
        if self.phone { format!("{}/", dir.to_string_lossy().replace('\\', "/")) } else { format!("{}/", dir.display()) }
    }

    /// "Back up now": every game file of `a` backed up as it is, as one set, in a job (see
    /// `osrs_sync::back_up_now`: read straight from the game, refused while it runs; no
    /// new set when the newest holds the same files). A toast says how it went, and how
    /// many older backups Keep backups deleted. `relist`: started from
    /// the open Backups list, which stays open (its button off while it runs), is listed
    /// afresh in the same job and says how it went itself (no toast).
    pub(crate) fn back_up_now(&mut self, a: AccountId, relist: bool) {
        let Some(l) = self.known_layout() else { return };
        if let Some(d) = self.prompts.backups.as_mut().filter(|_| relist) {
            d.running = true;
            d.note = None;
        }
        let title = format!("Back up {}", self.accounts.label(&a));
        let folder = relist.then(|| self.backups_folder(&l, &a));
        let clock = self.clock.clone();
        self.names_next = false;
        self.start("Backing up…", move |fs| {
            let result = osrs_sync::back_up_now(fs, &l, &a, clock.now()).map_err(Refusal::from);
            let listed = folder.map(|f| (f, list_for_backups(fs, &l, &a)));
            let run = Run { title, at: stamp(), base: l.sync_dir.clone(), result };
            let changed = [a.clone()];
            with_status(fs, &l, Job::BackedUp { run, account: a, listed }, &changed, false)
        });
    }

    /// A toast's Restore: finds `backups`, the save's own backups of the game files it
    /// wrote over, and asks to restore them (see `ask_restore_to_game`).
    pub(super) fn restore_save(&mut self, a: AccountId, backups: Vec<PathBuf>) {
        let Some(l) = self.known_layout() else { return };
        let label = format!("Reading the backups of {}…", self.accounts.label(&a));
        self.start(&label, move |fs| {
            // Strict: a listing that fails is not "no longer kept".
            let sets = osrs_sync::list_backups_strict(fs, &l, &a);
            Job::SaveBackupListed { account: a, backups, sets }
        });
    }

    /// Restores the files of `set` of the kinds `only` into `a`'s game files, in a job (see
    /// `osrs_sync::restore_kinds_to_game`: only those kinds are written, the game's files
    /// backed up first, the whole set kept by the prune; refused while the game runs). The open session of `a` is read
    /// again afterwards, unless it was edited meanwhile; its unsaved edits, if it had
    /// any (the confirm asked), are discarded with it.
    /// `at`: the set's time as shown (the toast says it).
    pub(super) fn start_restore(&mut self, ws: &Option<Workspace>, a: AccountId, set: BackupSet, only: Vec<FileKind>, at: String) {
        let title = format!("Restore {}", self.accounts.label(&a));
        if let Some(why) = self.read_only_refusal(ws, std::slice::from_ref(&a)) {
            return self.refuse(title, why);
        }
        let open = Self::open_for(ws, &a);
        let revision = open.map(|w| w.session.revision()).unwrap_or_default();
        // R3-UI-6: only the restored files are read again (their edits, if any, were
        // asked about); the others keep theirs.
        let reload = open.map(|w| w.snapshot());
        let Some(l) = self.known_layout() else { return };
        // The name may come from the restored preferences2.dat.
        self.names_next = true;
        let (clock, ok) = (self.clock.clone(), self.accepted.versions().clone());
        self.start("Restoring…", move |fs| {
            let result = osrs_sync::restore_kinds_to_game(fs, &l, &a, &set, &only, clock.now(), &ok).map_err(Refusal::from);
            // Read again only once the restore went through: one that failed keeps the
            // edits the user expected it to replace.
            let went_through = result.as_ref().is_ok_and(|r| r.op_failures() == 0);
            let reloaded = reload.filter(|_| went_through).map(|mut w| {
                w.session.reload_kinds(fs, &w.layout, &only);
                Box::new(w)
            });
            let run = Run { title, at: stamp(), base: l.sync_dir.clone(), result };
            let changed = [a.clone()];
            // The name may come from the restored preferences2.dat.
            with_status(fs, &l, Job::Restored { run, account: a, at, reloaded, revision }, &changed, true)
        });
    }

    /// Refuses the delete in Results if `a` is open with unsaved changes; true if so.
    pub(super) fn refuse_if_unsaved(&mut self, ws: &Option<Workspace>, a: &AccountId) -> bool {
        let dirty = Self::open_for(ws, a).is_some_and(|w| !w.session.dirty().is_empty());
        if dirty {
            self.refuse_delete(a, Refusal::Unsaved(self.accounts.label(a)));
        }
        dirty
    }

    /// Deletes `a`'s folders in a job, then its line in the removed list (osrs-sync
    /// refuses while the game runs if the game folder is part of it, and for an account or
    /// path that isn't right). Every outcome is shown in Results; the accounts and the
    /// removed ones are read again afterwards, so a deleted account leaves every list and
    /// the Copy dialog at once. Only `parts`, the folders the dialog showed, are deleted.
    pub(super) fn start_delete(&mut self, a: AccountId, parts: DeleteParts) {
        let l = self.delete_layout();
        let title = self.delete_title(&a);
        self.names_next = false;
        self.start("Deleting…", move |fs| {
            let result = osrs_sync::delete_account(fs, &l, &a, parts).map_err(Refusal::from);
            Job::Deleted(Run { title, at: stamp(), base: l.sync_dir.clone(), result }, a)
        });
    }

    /// "Delete…": refused while `a` is open with unsaved changes; else finds afresh (not
    /// from the account list, which may be out of date) what a delete would remove
    /// (osrs-sync's `delete_plan`: its game folder on this side, its copy in `current/`,
    /// its backups and its removed line), lists their files, then opens the delete dialog.
    pub(crate) fn ask_delete(&mut self, ws: &Option<Workspace>, a: AccountId) {
        if self.refuse_if_unsaved(ws, &a) {
            return;
        }
        let l = self.delete_layout();
        let phone = self.phone;
        // Phone paths read with `/` (the game folder's always; the sync folder's on the
        // phone side, which the desktop's tests of the phone layout show too).
        let (game_slash, copy_slash) = (a.place.is_phone(), self.phone);
        let label = format!("Reading {}…", self.accounts.label(&a));
        self.start(&label, move |fs| {
            let shown = |dir: &Path, slash: bool| if slash { dir.to_string_lossy().replace('\\', "/") } else { dir.display().to_string() };
            let part = |dir: PathBuf, slash: bool| {
                let path = shown(&dir, slash);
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
                    p.backups.clone().map(|d| backups_part(fs, &d, shown(&d, copy_slash), &a)),
                ];
                (p, listed)
            });
            Job::DeleteAsk { account: a, plan }
        });
    }

    /// Refuses removing `a` in Results if it is open with unsaved changes; true if so.
    pub(super) fn refuse_remove_if_unsaved(&mut self, ws: &Option<Workspace>, a: &AccountId) -> bool {
        let dirty = Self::open_for(ws, a).is_some_and(|w| !w.session.dirty().is_empty());
        if dirty {
            let name = self.accounts.label(a);
            self.refuse(format!("Remove {name}"), Refusal::UnsavedRemove(name));
        }
        dirty
    }

    /// Removes `a` from the app (`remove`) or brings it back, in a job
    /// (`osrs_sync::removed::{remove, bring_back}`): only `settings.txt` in the
    /// sync folder is written (through root on the phone). Every outcome is shown in
    /// Results and the accounts are read again; a clean open session on a removed account
    /// is closed (see `poll`).
    ///
    /// Bringing one back under Custom may ask first: the retention confirm
    /// (`RetentionAsk` with `back`), and only its "Delete old backups" brings it back,
    /// with `confirmed` the backups it listed. Cancel leaves it removed.
    pub(crate) fn start_removal(&mut self, ws: &Option<Workspace>, a: AccountId, remove: bool, confirmed: Option<Vec<PathBuf>>) {
        if remove && self.refuse_remove_if_unsaved(ws, &a) {
            return;
        }
        let Some(l) = self.sync_layout() else { return };
        let name = self.accounts.label(&a);
        let (verb, busy) = if remove { ("Remove", "Removing…") } else { ("Bring back", "Bringing back…") };
        let title = format!("{verb} {name}");
        self.names_next = false;
        self.start(busy, move |fs| {
            let run = |result: Result<Report, Refused>| Run { title, at: stamp(), base: l.sync_dir.clone(), result: result.map_err(Refusal::from) };
            if remove {
                let result = removed::remove(fs, &l, &a);
                let now_removed = result.as_ref().is_ok_and(|r| r.op_failures() == 0);
                return Job::Removed(run(result), a, now_removed);
            }
            match removed::bring_back(fs, &l, &a, confirmed.as_deref()) {
                Ok(BringBack::Ask { keep, doomed }) => Job::RetentionAsk { keep, doomed, back: Some(a) },
                Ok(BringBack::Done(report)) => Job::Removed(run(Ok(report)), a, false),
                Err(r) => Job::Removed(run(Err(r)), a, false),
            }
        });
    }

    /// Saves `keep` as "Keep backups" in a job. If it would delete backups now, it asks
    /// first (`RetentionAsk`); else it is saved at once. Results shows the outcome. False
    /// (and said so) without a sync folder: nothing started.
    pub(crate) fn ask_retention(&mut self, keep: Keep) -> bool {
        let Some(l) = self.known_layout() else { return false };
        self.names_next = false;
        self.start("Checking the backups…", move |fs| {
            let run = |result: Result<Report, Refused>| Job::Ran(Run { title: KEEP_TITLE.into(), at: stamp(), base: l.sync_dir.clone(), result: result.map_err(Refusal::from) }, None);
            if !fs.root_ok() {
                return run(Err(Refused::NoRoot));
            }
            match retention::preview(fs, &l, keep) {
                Ok(doomed) if doomed.is_empty() => run(retention::apply(fs, &l, keep, &[])),
                Ok(doomed) => Job::RetentionAsk { keep, doomed, back: None },
                Err(e) => {
                    let mut rep = Report::default();
                    rep.fail(format!("{e}; the setting is not changed"));
                    run(Ok(rep))
                }
            }
        });
        true
    }

    /// Saves `keep` and deletes the backups the confirm listed (`shown`), in a job.
    pub(super) fn start_retention(&mut self, keep: Keep, shown: Vec<PathBuf>) {
        let Some(l) = self.known_layout() else { return };
        self.names_next = false;
        self.start("Deleting old backups…", move |fs| {
            let result = retention::apply(fs, &l, keep, &shown).map_err(Refusal::from);
            Job::Ran(Run { title: KEEP_TITLE.into(), at: stamp(), base: l.sync_dir.clone(), result }, None)
        });
    }
}
