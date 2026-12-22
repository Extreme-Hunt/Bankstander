//! Save: the disk check first (merging with the game's changes, asking where both
//! changed the same thing), then the save, and what "Save first" goes on with.

use super::*;

impl Controller {
    /// Save (the session bar, Ctrl+S, a toast's Retry): saves the open session with no
    /// confirm (each file is backed up first), once [`Self::check_disk`] found no file the
    /// game changed that also has edits (else it asks). Does nothing when
    /// [`Self::save_blocker`] says why not.
    pub(crate) fn save_now(&mut self, ws: &mut Option<Workspace>) {
        if self.save_blocker(ws).is_none() {
            self.check_disk(ws, true);
        }
    }

    /// Reads the open session's files again in a job, to find those the game changed
    /// since they were read (see `Job::DiskChecked`). Changed files without edits are
    /// read again quietly, and a toast says so. Changed files with edits are left alone;
    /// `before_save`, each is merged with the game's version (the user's edits over the
    /// game's other changes, and a toast says so) unless both changed the same thing or
    /// it can't be merged: the conflict dialog asks about those. The save follows. While a
    /// job runs or a dialog is open, a check that isn't for a save waits for
    /// that to end. That check (coming back) is quiet: it runs beside the job slot, so
    /// nothing shows it and Save stays ready; any job that starts drops it (a save checks
    /// for itself).
    pub(crate) fn check_disk(&mut self, ws: &mut Option<Workspace>, before_save: bool) {
        self.check_disk_for(ws, if before_save { Check::Save(None) } else { Check::Return });
    }

    /// [`Self::check_disk`], for a save that `Check::Save` may say what follows of. A
    /// save to a target the game writes (see `SaveTarget::needs_game_closed`) checks
    /// that the game is closed first: while it runs, nothing is read or merged, and the
    /// save is refused as the save itself would refuse it.
    pub(super) fn check_disk_for(&mut self, ws: &Option<Workspace>, check: Check) {
        // The session without its undo history (the job doesn't need it); put back in
        // place, the new session takes it over (see `replace`).
        let Some(mut w) = snapshot(ws) else { return };
        // A check for coming back waits for a running job, and for a dialog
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
        // A save whose check finds nothing changed on disk goes on in the same job (one
        // root shell, not two): the save `save_then` would start, of the same session.
        let title = format!("Save to {}", self.describe(&w.session.source, &w.layout, true));
        let (drafts, clock) = (self.drafts.clone(), self.clock.clone());
        let read = move |fs: &dyn Fs| {
            let revision = w.session.revision();
            if let Check::Save(then) = &check {
                if w.session.source.needs_game_closed(&w.layout) {
                    if let Err(r) = osrs_sync::check_closed(fs) {
                        return refused_save(fs, &w, title, clock.now(), then.clone(), r);
                    }
                }
            }
            let dirty = w.session.dirty();
            let (edited, reloaded): (Vec<FileKind>, Vec<FileKind>) =
                w.session.changed_on_disk(fs, &w.layout).into_iter().partition(|k| dirty.contains(k));
            if !reloaded.is_empty() {
                w.session.reload_kinds(fs, &w.layout, &reloaded);
            }
            let (mut merged, mut conflicts) = (Vec::new(), Vec::new());
            for kind in edited {
                if quiet {
                    conflicts.push(Conflict { kind, clashes: None, gone: false, versions: None });
                    continue;
                }
                // A merge with clashes is only tried here: the session takes it once
                // "Keep my changes" is the answer, so Cancel leaves the edits as they were.
                match Conflict::merge(&w.session, fs, &w.layout, kind, None) {
                    Ok(s) => {
                        w.session = s;
                        merged.push(kind);
                    }
                    Err(c) => conflicts.push(c),
                }
            }
            if let Check::Save(then) = &check {
                let unchanged = reloaded.is_empty() && merged.is_empty() && conflicts.is_empty();
                let saves = w.session.changes() > 0 && (then.is_some() || w.session.save_error().is_none());
                if unchanged && saves && !matches!(then, Some(Then::Copy(_))) {
                    let then = then.clone();
                    return save_job(fs, &w, title, &drafts, clock.now(), then);
                }
            }
            Job::DiskChecked { ws: Box::new(w), revision, reloaded, merged, conflicts, check }
        };
        if quiet {
            self.jobs.quiet = Some(self.spawn_job("Checking the game's files…", read));
        } else {
            self.start("Saving…", read);
        }
    }

    /// The conflict dialog was answered for the first file of `resolve`: the next one is
    /// asked about; after the last, in a job, the files answered "Use the game's" are read
    /// again and those answered "Keep my changes" are merged with the game's version (the
    /// user's taken where both changed; one that can't be merged is saved whole), and the
    /// save runs if edits remain.
    pub(super) fn resolve_conflict(&mut self, ws: &Option<Workspace>, keep: bool, mut resolve: Resolve) {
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
            self.save_then(ws, resolve.then);
            return;
        }
        let Some(mut w) = snapshot(ws) else { return };
        let title = format!("Save to {}", self.describe(&w.session.source, &w.layout, true));
        let clock = self.clock.clone();
        let (use_game, keep, then) = (resolve.use_game, resolve.keep, resolve.then);
        self.start("Saving…", move |fs| {
            let revision = w.session.revision();
            // EC-3: as the disk check before it: while the game runs nothing is read or
            // merged (it may be writing these files), and the save is refused.
            if w.session.source.needs_game_closed(&w.layout) {
                if let Err(r) = osrs_sync::check_closed(fs) {
                    return refused_save(fs, &w, title, clock.now(), then, r);
                }
            }
            let check = Check::Save(then);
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

    /// Saves the open session once its disk check has passed, then goes on with `then`
    /// ("Save first"). With no edits left (the user chose the game's files) nothing is
    /// saved, and `then` goes on at once; a plain Save does nothing then.
    pub(super) fn save_then(&mut self, ws: &Option<Workspace>, then: Option<Then>) {
        if ws.as_ref().is_none_or(|w| w.session.changes() == 0) {
            if let Some(t) = then {
                self.go_on(ws, t);
            }
            return;
        }
        match then {
            Some(Then::Copy(op)) => self.start_save_then_copy(ws, op),
            then if then.is_some() || self.save_blocker(ws).is_none() => self.start_save(ws, then),
            _ => {}
        }
    }

    /// What "Save first" was for, once the save went through (or there was nothing to save).
    pub(super) fn go_on(&mut self, ws: &Option<Workspace>, then: Then) {
        match then {
            Then::Restore(a, set, only, time) => self.start_restore(ws, a, *set, only, time),
            Then::CheckCopy(d) => self.check_copy(d),
            Then::Open(target, layout) => self.run(ws, Action::Open(target, layout)),
            // Closing needs the session itself: `poll` does it (if no edit came meanwhile).
            Then::Close => self.due.close = true,
            Then::Copy(op) => self.run(ws, Action::Sync(op)),
        }
    }

    /// "Save and copy": saves the open session, then (only if every write succeeded) runs
    /// the copy `next`, in one job.
    pub(super) fn start_save_then_copy(&mut self, ws: &Option<Workspace>, next: SyncOp) {
        // EC-8: the session without its undo steps (each a whole model): the job never
        // uses them.
        let (Some(w), Some(l)) = (snapshot(ws), self.known_layout()) else { return };
        let title = format!("Save to {}", self.describe(&w.session.source, &w.layout, true));
        let (_, next_title, n) = self.op_titles(&next);
        if let Some(why) = self.read_only_refusal(ws, &next.accounts()) {
            return self.refuse(next_title, why);
        }
        let next_accounts = next.accounts();
        let (drafts, clock, ok) = (self.drafts.clone(), self.clock.clone(), self.accepted.versions().clone());
        self.start("Saving, then copying…", move |fs| {
            let (revision, source, at) = (w.session.revision(), w.session.source.clone(), clock.now());
            let SaveRun { mut run, reloaded, written } = save_run(fs, &w, title, &drafts, at);
            if reloaded.is_none() {
                run.title.push_str("; nothing copied");
                return Job::Saved(Saved { run, reloaded: None, copied: None, revision, source, at, then: None, written });
            }
            let result = sync_op(fs, &l, next, clock.now(), &ok).map_err(Refusal::from);
            // The copy may write the saved session's files.
            let rewritten = result.as_ref().is_ok_and(|r| wrote_to(r, &w.session.source, &w.layout));
            let reloaded = if rewritten { Some(reread(fs, &w)) } else { reloaded };
            let copied = Run { title: next_title, at: stamp(), base: l.sync_dir.clone(), result };
            let mut changed = saved_accounts(&w);
            changed.extend(next_accounts);
            let job = Job::Saved(Saved { run, reloaded, copied: Some((copied, n)), revision, source, at, then: None, written: Vec::new() });
            with_status(fs, &l, job, &changed, false)
        });
    }

    /// Saves the open session in a job; with `then`, "Save first": that follows if the
    /// save went through.
    pub(super) fn start_save(&mut self, ws: &Option<Workspace>, then: Option<Then>) {
        let Some(w) = snapshot(ws) else { return };
        let title = format!("Save to {}", self.describe(&w.session.source, &w.layout, true));
        let (drafts, clock) = (self.drafts.clone(), self.clock.clone());
        self.start("Saving…", move |fs| save_job(fs, &w, title, &drafts, clock.now(), then));
    }

    /// The change sheet's Discard (the sheet was its confirmation): drops the open
    /// session's unsaved changes (writing nothing) and their draft, then reads its files
    /// again: a run may have written them since they were loaded. Nothing while a job
    /// runs.
    pub(crate) fn discard(&mut self, ws: &mut Option<Workspace>, out: &mut Outcome) {
        if self.jobs.job.is_some() {
            return;
        }
        let Some(w) = ws else { return };
        self.drafts.discarded(&w.session.source, w.session.revision());
        w.session.discard();
        out.opened = true;
        let (target, layout) = (w.session.source.clone(), w.layout.clone());
        let shown = self.describe(&target, &layout, true);
        let label = format!("Reading {shown} again…");
        self.start_open(ws, target, layout, &label, format!("Discard changes to {shown}"), false);
    }
}

/// The open workspace for a job that reads it again: its session's snapshot (no undo
/// history; see `Session::snapshot`).
fn snapshot(ws: &Option<Workspace>) -> Option<Workspace> {
    ws.as_ref().map(|w| w.snapshot())
}

/// The save of `w` refused before it read anything (`r`: the game runs, or no root), as
/// [`save_job`] gives a refused save: nothing written, nothing merged.
fn refused_save(fs: &dyn Fs, w: &Workspace, title: String, at: chrono::DateTime<chrono::Utc>, then: Option<Then>, r: Refused) -> Job {
    let run = Run { title, at: stamp(), base: w.layout.sync_dir.clone(), result: Err(Refusal::from(r)) };
    let source = w.session.source.clone();
    let job = Job::Saved(Saved { run, reloaded: None, copied: None, revision: w.session.revision(), source, at, then, written: Vec::new() });
    with_status(fs, &w.layout, job, &saved_accounts(w), false)
}

/// Saves `w` at `at` (see `save_run`), with what an account read finds about its account
/// now (see `with_status`); `then` follows a save that went through.
fn save_job(fs: &dyn Fs, w: &Workspace, title: String, drafts: &Keeper, at: chrono::DateTime<chrono::Utc>, then: Option<Then>) -> Job {
    let SaveRun { run, reloaded, written } = save_run(fs, w, title, drafts, at);
    let source = w.session.source.clone();
    let job = Job::Saved(Saved { run, reloaded, copied: None, revision: w.session.revision(), source, at, then, written });
    with_status(fs, &w.layout, job, &saved_accounts(w), false)
}

/// The account whose files a save of `w` writes: its game folder's, or the one whose
/// copy in `current/` it is. None for another folder (the accounts are then read again).
fn saved_accounts(w: &Workspace) -> Vec<AccountId> {
    match &w.session.source {
        SaveTarget::Game(a) => vec![a.clone()],
        t @ SaveTarget::Folder { dir, .. } => {
            let key = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            AccountId::from_key(&key).filter(|a| t.is_current_of(&w.layout, a)).into_iter().collect()
        }
    }
}
