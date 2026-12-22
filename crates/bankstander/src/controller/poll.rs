//! Taking in finished jobs: one handler per kind of job, and putting a session read
//! again in place of the open one.

use super::*;

/// What [`Controller::replace`] says when it kept the open session: `shown`, for
/// Results, names the account by its label; `logged` doesn't (the label holds the
/// in-game name).
pub(super) struct Kept {
    pub(super) shown: String,
    pub(super) logged: String,
}

impl Controller {
    /// Applies a finished job, if there is one. The app calls this every frame on every
    /// screen, so a job never stays "busy" while another screen is shown.
    pub(crate) fn poll(&mut self, ws: &mut Option<Workspace>) -> Outcome {
        let mut out = Outcome::default();
        self.poll_job(ws, &mut out);
        if self.idle() && std::mem::take(&mut self.due.fonts) {
            self.refresh_fonts();
        }
        if self.idle() {
            if let Some(action) = self.due.toast.take() {
                self.toast_action(ws, action);
            }
        }
        if self.idle() && std::mem::take(&mut self.due.accounts) {
            self.refresh_accounts();
        }
        if self.idle() && std::mem::take(&mut self.due.close) {
            // A session edited since it was asked (on another screen) stays open.
            if ws.as_ref().is_some_and(|w| w.session.dirty().is_empty()) {
                self.close(ws, &mut out);
            }
        }
        if self.due.disk_check && self.idle() {
            self.due.disk_check = false;
            self.check_disk(ws, false);
        }
        out.toasts.append(&mut self.toasts);
        out
    }

    /// Takes in the finished job, if there is one (else the quiet disk read's result), and
    /// hands it to its handler. Most jobs change files, so the accounts are read again
    /// after them; the handlers of those that don't (or that go on with another job) say
    /// so.
    pub(super) fn poll_job(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome) {
        // A settings change that couldn't be written says so (once per failed write).
        if let Some(e) = self.prefs.writer().take_failure() {
            let text = format!("Kept until the app closes: {} could not be saved ({e})", osrs_sync::settings::FILE);
            self.toasts.push(Toast::new(text, ToastKind::Failed, Vec::new()));
        }
        let job = match self.jobs.job.as_ref().map(|(_, rx)| rx.try_recv()) {
            Some(Ok(job)) => job,
            // The thread ended without sending: never leave the screen busy.
            Some(Err(TryRecvError::Disconnected)) => {
                let label = &self.jobs.job.as_ref().unwrap().0;
                Job::Ran(failed_run(label, "Stopped without a result.".into()), None)
            }
            Some(Err(TryRecvError::Empty)) => return,
            None => return self.poll_quiet(ws, out),
        };
        self.jobs.job = None;
        // Whatever ended, the Backups list's own "Back up now" no longer runs.
        if let Some(d) = self.prompts.backups.as_mut() {
            d.running = false;
        }
        // A job that read the status it changed: taken in, and no account read after it.
        let (job, patch) = match job {
            Job::WithStatus(job, patch) => (*job, Some(patch)),
            job => (job, None),
        };
        if let Some(p) = patch.as_ref() {
            self.apply_patch(p);
        }
        // An account read that was to look for the game folder and stopped without a
        // result (a panic, or no answer).
        #[cfg(not(target_os = "android"))]
        let lookup_lost = std::mem::take(&mut self.looking) && !matches!(job, Job::Status(_));
        let refresh = match job {
            Job::Status(data) => self.on_status(ws, out, data),
            Job::Ran(run, reread) => self.on_ran(ws, out, run, reread),
            Job::Copied { run, reread, n } => self.on_copied(ws, out, run, reread, n),
            Job::Deleted(run, a) => self.on_deleted(ws, out, run, a),
            Job::Saved(saved) => self.on_saved(ws, out, saved),
            Job::Opened { ws: new, revision, title, edit } => self.on_opened(ws, out, *new, revision, title, edit),
            Job::Fonts(run, built) => self.on_fonts(out, run, built),
            Job::BackupsListed { account, folder, sets: Ok(sets) } => {
                self.prompts.backups = Some(BackupsDialog::new(account, folder, sets, &|a| self.accounts.label(a)));
                false
            }
            Job::BackupsListed { account, sets: Err(why), .. } => {
                let title = format!("Backups of {}", self.accounts.label(&account));
                self.finish_run(failed_run(&title, why));
                false
            }
            Job::BackedUp { run, account, listed } => {
                let toast = self.backup_toast(&run);
                let open = self.prompts.backups.as_mut().filter(|d| d.account == account);
                match (listed, open) {
                    // From the open list: it says how it went, and shows the sets afresh.
                    (Some((folder, sets)), Some(d)) => {
                        let failed = toast.kind != ToastKind::Ok;
                        // The toast's Force close (game running, phone), under the note.
                        let force_close = toast.actions.iter().any(|(_, a)| *a == ToastAction::ForceClose);
                        let note = match sets {
                            Ok(sets) => {
                                *d = BackupsDialog::new(account, folder, sets, &|a| self.accounts.label(a));
                                (toast.text, failed)
                            }
                            Err(why) => (why, true),
                        };
                        d.note = Some(note);
                        d.force_close = force_close;
                        self.results.push(run, false);
                    }
                    // From ⋯, or the list was closed meanwhile: a toast.
                    _ => self.finish_run_toasted(out, run, toast),
                }
                true
            }
            Job::Restored { run, account, at, reloaded, revision } => self.on_restored(ws, out, run, account, at, reloaded, revision),
            Job::SaveBackupListed { account, backups, sets: Ok(sets) } => self.on_save_backup_listed(ws, out, account, backups, sets),
            Job::SaveBackupListed { account, sets: Err(why), .. } => {
                let title = format!("Restore {}", self.accounts.label(&account));
                self.finish_run(failed_run(&title, why));
                false
            }
            Job::Removed(run, a, removed) => self.on_removed(ws, out, run, a, removed),
            Job::RetentionAsk { keep, doomed, back } => {
                self.prompts.retention = Some(RetentionAsk { keep, doomed, back });
                false
            }
            Job::CopyClosed { dialog, closed, found } => {
                match closed {
                    Err(Refused::GameRunning) => out.toasts.push(self.close_game_toast()),
                    // Without root the run itself writes nothing and says so.
                    _ => self.copy_checked_closed(ws, dialog, found),
                }
                false
            }
            Job::CopyChecked { dialog, found } => self.on_copy_checked(ws, dialog, found),
            Job::CopySource { from, files } => {
                self.copy_source_read(from, files);
                false
            }
            Job::DraftChecked { stored, ws: mut read, settings } => {
                if let Some(doc) = settings {
                    self.settings_read(ws, out, doc);
                }
                read.session.set_versions(self.accepted.versions());
                let found = drafts::check(&stored.draft, &read.session);
                self.prompts.draft = Some(DraftAsk { stored, ws: read, found });
                // The accounts are read once the question is answered.
                false
            }
            job @ Job::DiskChecked { .. } => {
                self.disk_checked(ws, out, job);
                false
            }
            Job::DeleteAsk { account, plan } => self.on_delete_ask(account, plan),
            Job::WithStatus(..) => unreachable!("taken apart above"),
        };
        // A start folder waiting for the game-folder lookup, which stopped without a
        // result: it opens now, plain (a folder shaped like a client account's still needs
        // the game closed, see `SaveTarget::needs_game_closed`); the accounts are read after.
        #[cfg(not(target_os = "android"))]
        if lookup_lost {
            if let Some(dir) = self.start_after_look.take() {
                self.open_start_folder(ws, &dir);
                if self.busy() {
                    self.due.accounts = true;
                    return;
                }
            }
        }
        if refresh && patch.is_some() {
            // Its names, when asked for, came with it.
            self.names_next = false;
        } else if refresh {
            let names = std::mem::take(&mut self.names_next);
            self.read_accounts(names, false);
        }
    }

    /// A finished run that has no toast of its own: in Results, scrolled into view, and a
    /// Failed toast if it was refused or something in it failed.
    pub(super) fn finish_run(&mut self, run: Run) {
        self.toast_failure(&run);
        self.results.push(run, true);
    }

    /// A finished run that says how it went in a toast of its own (`toast`; Details
    /// brings Results into view): in Results, not scrolled to.
    pub(super) fn finish_run_toasted(&mut self, out: &mut Outcome, run: Run, toast: Toast) {
        out.toasts.push(toast);
        self.results.push(run, false);
    }

    /// What an account read found (`Job::Status`); the start's reopen, and a remove's
    /// Undo's, follow it.
    pub(super) fn on_status(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, mut data: StatusData) -> bool {
        let root = data.root;
        if let Some(doc) = data.settings.take() {
            self.settings_read(ws, out, doc);
        }
        self.apply_status(data);
        #[cfg(not(target_os = "android"))]
        self.follow_game_setting();
        // The start folder, now that the game folder was looked for (or can't be: the
        // folders are not readable; a folder shaped like an account's still needs the game
        // closed, see `SaveTarget::needs_game_closed`).
        #[cfg(not(target_os = "android"))]
        if self.game.looked || !root {
            if let Some(dir) = self.start_after_look.take() {
                self.open_start_folder(ws, &dir);
            }
        }
        if std::mem::take(&mut self.reopen.due) {
            self.reopen_last(ws, root);
        }
        if let Some(c) = self.remove_undo.take_reopen() {
            if ws.is_none() && self.accounts.all().contains(&c.account) {
                self.run(ws, Action::Open(c.source, c.layout));
            }
        }
        false
    }

    /// Settings › Game folder as the settings file now says (another run on this OS changed
    /// it, or its line went, which is Auto): when it differs from the one in use, it is
    /// said in Results and the accounts are read again with it, so no card stays listed
    /// from the folder no longer used.
    #[cfg(not(target_os = "android"))]
    fn follow_game_setting(&mut self) {
        let want = crate::game_folder::chosen_in(self.prefs.doc());
        if self.phone || want == self.game.chosen {
            return;
        }
        let file = osrs_sync::settings::FILE;
        let text = match &want {
            Some(d) => format!("Game folder is now {} (changed in {file}); the accounts are read again.", d.display()),
            None => format!("Game folder is now Auto (its line is gone from {file}); the accounts are read again."),
        };
        let mut report = Report::default();
        report.ok(text);
        self.add_result("Game folder", report, false);
        self.game = crate::game_folder::GameFolder { chosen: want, ..Default::default() };
        self.due.accounts = true;
    }

    /// Takes in what an account read found. Every field is named, so a new one can't be
    /// left out.
    pub(super) fn apply_status(&mut self, data: StatusData) {
        let StatusData { found, rows, copies, backups, last_backup, removed, removed_found, names, root, keep, problems, running, pc_client, settings: _, game } = data;
        #[cfg(not(target_os = "android"))]
        if let Some(g) = game {
            let refused = self.game.refused.take();
            self.game = crate::game_folder::GameFolder { refused, ..g };
        }
        #[cfg(target_os = "android")]
        let _ = game;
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

    /// Takes in what a job read about the accounts it changed (`Job::WithStatus`): their
    /// files, copies, backups and names; the other accounts stay as last read. A removed
    /// account stays out of the lists.
    pub(super) fn apply_patch(&mut self, p: &StatusPatch) {
        let acc = &mut self.accounts;
        let mut rows = Vec::with_capacity(acc.status.len());
        for a in &acc.found {
            let from = if p.accounts.contains(a) { &p.rows } else { &acc.status };
            rows.extend(from.iter().filter(|r| r.account == *a).cloned());
        }
        acc.status = rows;
        for a in p.accounts.iter().filter(|a| !acc.removed.contains(a)) {
            for (list, has) in [(&mut acc.copies, p.copies.contains(a)), (&mut acc.backups, p.backups.contains(a))] {
                list.retain(|x| x != a);
                if has {
                    list.push(a.clone());
                    list.sort_by(|x, y| x.order_key().cmp(&y.order_key()));
                }
            }
            match p.last_backup.iter().find(|(x, _)| x == a) {
                Some((_, at)) => acc.last_backup.insert(a.clone(), *at),
                None => acc.last_backup.remove(a),
            };
        }
        if let Some(names) = &p.names {
            acc.names.extend(names.iter().cloned());
        }
        acc.game_running = p.running;
        acc.relabel();
    }

    /// A run (`Job::Ran`), and the open session read again if it wrote its files.
    pub(super) fn on_ran(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, mut run: Run, reread: Option<Reread>) -> bool {
        if let Some(r) = reread {
            self.apply_reread(ws, out, &mut run, r);
        }
        self.finish_run(run);
        true
    }

    /// A copy to `n` accounts: it says how it went in a toast (Details brings Results into
    /// view).
    pub(super) fn on_copied(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, mut run: Run, reread: Option<Reread>, n: usize) -> bool {
        if let Some(r) = reread {
            self.apply_reread(ws, out, &mut run, r);
        }
        let toast = self.copy_toast(&run, n);
        self.finish_run_toasted(out, run, toast);
        true
    }

    /// A delete of `a`'s folders: the open session is closed if its folder is gone.
    pub(super) fn on_deleted(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, run: Run, a: AccountId) -> bool {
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
    pub(super) fn on_saved(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, saved: Saved) -> bool {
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
                let text = format!("{}: changes were made while saving", t.not_done());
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
            // Closing starts no job of its own: the accounts are read again now.
            Some(Then::Close) => {
                self.go_on(ws, Then::Close);
                true
            }
            Some(next) => {
                self.go_on(ws, next);
                false
            }
            None => true,
        }
    }

    /// A session read (`Job::Opened`): it replaces the open session unless that was edited
    /// meanwhile.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn on_opened(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, new: Workspace, revision: Option<u64>, title: String, edit: bool) -> bool {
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
                    if let Some(SaveTarget::Game(a)) = ws.as_ref().map(|w| w.session.source.clone()) {
                        self.remember_last(&a);
                    }
                }
                if let Some(note) = note {
                    let mut report = Report::default();
                    report.fail_private(note.shown, &note.logged);
                    let base = self.delete_layout().sync_dir;
                    self.finish_run(Run { title, at: stamp(), base, result: Ok(report) });
                }
            }
        }
        true
    }

    /// "Refresh fonts": its run, and the fonts to install if they were built.
    pub(super) fn on_fonts(&mut self, out: &mut Outcome, run: Run, built: Option<Vec<(Face, Vec<u8>)>>) -> bool {
        self.finish_run(run);
        out.fonts = built.map(fonts::to_rs_fonts);
        false
    }

    /// A restore of `a`'s backup of `at`: the open session of `a` is read again if it is
    /// still at `revision`, as it was when the restore began.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn on_restored(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, mut run: Run, a: AccountId, at: String, reloaded: Option<Box<Workspace>>, revision: u64) -> bool {
        let toast = self.restore_toast(&run, &self.accounts.label(&a), &at);
        // Read again only if it is still that session, as it was when the restore began.
        let open = Self::open_for(ws, &a);
        match reloaded {
            Some(w) if open.is_some_and(|o| o.session.revision() == revision && o.session.source == w.session.source) => {
                let source = w.session.source.clone();
                // Only the restored files were read again; the others keep their edits.
                let kept = !w.session.dirty().is_empty();
                match self.replace_kinds(ws, *w, out) {
                    // The rest are still unsaved: their draft is written again now,
                    // without the discarded edits.
                    None if kept => {
                        if let Some(w) = ws.as_ref() {
                            self.drafts.write_now(w, self.draft_title(w));
                        }
                    }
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

    /// A save's own backups (`backups`) found among `account`'s sets, listed in full: the
    /// confirm to restore them, or a toast that they are gone.
    pub(super) fn on_save_backup_listed(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, account: AccountId, backups: Vec<PathBuf>, sets: Vec<BackupSet>) -> bool {
        // Each backup from whichever set holds it (one "already there" is older than
        // those the save made), as one set named by the newest of them.
        let files: Vec<_> = backups.iter().filter_map(|p| sets.iter().flat_map(|s| &s.files).find(|f| f.1 == *p).cloned()).collect();
        let newest = sets.into_iter().filter(|s| s.files.iter().any(|f| backups.contains(&f.1))).max_by_key(|s| (s.at, s.round));
        let set = newest.filter(|_| files.len() == backups.len()).map(|whole| {
            let mut set = whole.clone();
            set.files = files;
            set.files.sort_by_key(|f| FileKind::ALL.iter().position(|k| *k == f.0));
            // A snapshot holds them all: it goes along whole, so the prune keeps all of it.
            // Backups from several sets go as they are.
            let all_in = set.files.iter().all(|f| whole.files.contains(f));
            let whole = if all_in { whole } else { set.clone() };
            (set, whole)
        });
        match set {
            Some((set, whole)) => {
                let time = set_time(&set);
                self.ask_restore_to_game(ws, account, set, whole, &time)
            }
            // Pruned by "Keep backups" since.
            None => out.toasts.push(Toast::new("That backup is no longer kept".into(), ToastKind::Failed, Vec::new())),
        }
        false
    }

    /// Removing `a` from the app (`removed`: it is now removed) or bringing it back.
    pub(super) fn on_removed(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, run: Run, a: AccountId, removed: bool) -> bool {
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
    pub(super) fn on_copy_checked(&mut self, ws: &mut Option<Workspace>, dialog: CopyDialog, found: Result<Checked, Refused>) -> bool {
        // Without root the run itself writes nothing and says so: nothing to warn about.
        match found.or_else(|r| if r == Refused::NoRoot { Ok(Checked::default()) } else { Err(r) }) {
            Ok(f) => self.copy_confirm(dialog, ws, &f),
            Err(r) => {
                let (_, title, _) = self.op_titles(&SyncOp::Copy { to: dialog.ticked(), kinds: dialog.kinds(), from_copy: dialog.from_copy.is_some(), from: dialog.from });
                self.refuse(title, Refusal::Sync(r));
            }
        }
        false
    }

    /// What deleting `account` would remove: the delete dialog, or why it is refused.
    pub(super) fn on_delete_ask(&mut self, account: AccountId, plan: Result<(DeletePlan, [Option<DeletePart>; 3]), Refused>) -> bool {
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
    pub(super) fn poll_quiet(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome) {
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
            self.disk_checked(ws, out, job);
        } else {
            // Its thread panicked (the failed run `spawn_job` makes of it).
            log::warn!("the quiet disk check stopped with an error");
        }
    }

    /// A disk check's result, `Job::DiskChecked` (see [`Self::check_disk`]): its `ws` is
    /// the open session as it was at its `revision`, with the unedited files the game
    /// changed read again.
    pub(super) fn disk_checked(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, job: Job) {
        let Job::DiskChecked { ws: new, revision, reloaded, merged, conflicts, check } = job else { return };
        match (ws.as_ref(), check) {
            (Some(w), check) if w.session.revision() == revision => {
                if let Some(note) = self.replace_kinds(ws, *new, out) {
                    log::warn!("{}", osrs_sync::log_safe(&note.logged));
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
                    Check::Save(then) if conflicts.is_empty() => self.save_then(ws, then),
                    Check::Save(then) => self.conflict_confirm(ws, Resolve { left: conflicts, use_game: Vec::new(), keep: Vec::new(), then }),
                }
            }
            // Edited while it checked (on another screen): a save checks again; a
            // check for coming back is dropped (Save checks anyway).
            (Some(_), check @ Check::Save(_)) => self.check_disk_for(ws, check),
            _ => {}
        }
    }

    /// Puts `new` in place of the open session. The other screens keep their view state
    /// (an open dialog, typing in progress) when it is the same source and reads the
    /// same; otherwise they start afresh (`out.opened`). A reading of the open source in
    /// which every read failed is not used: the open session stays, and the returned
    /// line says so. `new`, the open session read again in a job (a disk check), takes its
    /// undo history (see `Session::keep_history_from`).
    pub(super) fn replace(&self, ws: &mut Option<Workspace>, mut new: Workspace, out: &mut Outcome) -> Option<Kept> {
        // The versions the user said to edit anyway hold for every session put in place.
        new.session.set_versions(self.accepted.versions());
        if let Some(w) = ws.as_ref().filter(|w| w.session.source == new.session.source && new.session.nothing_read()) {
            let why = FileKind::ALL.into_iter().find_map(|k| new.session.locked_reason(k)).unwrap_or_default();
            let name = self.describe(&w.session.source, &w.layout, true);
            let says = |name: &str| format!("{name}: its files could not be read again, so what is open is kept ({why})");
            return Some(Kept { shown: says(&name), logged: says("the open account") });
        }
        let same = ws.as_ref().is_some_and(|w| w.session.same_as(&new.session));
        if let Some(w) = ws.as_ref() {
            new.session.keep_history_from(&w.session);
        }
        *ws = Some(new);
        out.opened |= !same;
        // Held drafted edits whose file can be edited now go in as it is put in place (I2:
        // opened again after its version was accepted elsewhere, or read again).
        self.apply_held(ws, out);
        None
    }

    /// [`Self::replace`] for `new`, the open session with some of its files read again (a
    /// disk check): only the views of the files that read differently start afresh
    /// (`out.reloaded`), so work in progress on the other screens stays.
    pub(super) fn replace_kinds(&self, ws: &mut Option<Workspace>, new: Workspace, out: &mut Outcome) -> Option<Kept> {
        let changed = match ws.as_ref() {
            Some(w) if w.session.source == new.session.source => w.session.kinds_differing(&new.session),
            _ => return self.replace(ws, new, out),
        };
        let mut inner = Outcome::default();
        let note = self.replace(ws, new, &mut inner);
        if note.is_none() {
            out.reloaded.extend(changed);
            // Held edits put in as it was put in place.
            out.reloaded.extend(inner.reloaded);
        }
        note
    }

    /// After a run wrote files of the open session: it is replaced by them if it has
    /// not been edited since the run started; else its edits stay and `run` says so.
    pub(super) fn apply_reread(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome, run: &mut Run, r: Reread) {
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

    /// The start's account read is done: opens the last account live, if nothing is open
    /// yet, root works and the account is still here; if it is gone, the Accounts home says
    /// so. Without root nothing is opened (the root note says why).
    pub(super) fn reopen_last(&mut self, ws: &Option<Workspace>, root: bool) {
        let Some(a) = self.reopen.last.clone() else { return };
        if ws.is_some() || !root {
            return;
        }
        if !self.accounts.found.contains(&a) {
            self.reopen.note = Some(format!("{} is no longer here, so nothing was opened.", self.accounts.label(&a)));
            return;
        }
        if let Some(l) = self.layout() {
            self.run(ws, Action::Open(SaveTarget::Game(a), l));
        }
    }
}
