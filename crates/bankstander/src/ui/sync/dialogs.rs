//! The Sync screen's dialogs: Push, Delete, Backups, Keep backups, Licences, Force close
//! and the confirmations.

use super::*;

/// The open push dialog: whose copies, and which accounts get them.
pub(super) struct PushDialog {
    /// Pushing to the PC client's accounts (else the phone's).
    pub(super) pc: bool,
    /// `None`: each account gets its own copy.
    pub(super) source: Option<AccountId>,
    pub(super) sources: Vec<AccountId>,
    pub(super) targets: Vec<(AccountId, bool)>,
}

/// One folder a delete removes: where, and what is in it.
pub(super) struct DeletePart {
    /// The folder's full path, as shown.
    pub(super) path: String,
    /// Its names (a folder's ending in `/`), or why they couldn't be listed.
    pub(super) files: Result<Vec<String>, String>,
}

/// The open delete dialog: whose folders (the game folder, the copy in `current/`, the
/// backups in `osrs_backups/`, those that exist: osrs-sync's `delete_plan`), and the tick.
/// Exactly the folders shown are what a confirm deletes (`parts`); its line in
/// `removed-accounts.txt` goes too.
pub(super) struct DeleteDialog {
    pub(super) account: AccountId,
    /// The plan's folders, which a confirm deletes.
    pub(super) parts: DeleteParts,
    pub(super) game: Option<DeletePart>,
    pub(super) copy: Option<DeletePart>,
    pub(super) backups: Option<DeletePart>,
    /// It has a line in `removed-accounts.txt`.
    pub(super) listed: bool,
    /// A copy-only account of the other side: where its game folder is ("PC", "phone"),
    /// which the delete doesn't touch.
    pub(super) elsewhere: Option<&'static str>,
    /// "I understand this can't be undone" is ticked.
    pub(super) understood: bool,
}

/// The open Backups list: one account's backup sets, newest first.
pub(super) struct BackupsDialog {
    pub(super) account: AccountId,
    /// The backup folder, as shown.
    pub(super) folder: String,
    pub(super) sets: Vec<BackupSet>,
}

/// The confirm before backups are deleted for the setting: the setting, the backups it
/// would delete (what a confirm deletes, at most), and the removed account being brought
/// back, if that is what asks.
pub(super) struct RetentionAsk {
    pub(super) keep: Keep,
    pub(super) doomed: Vec<retention::Backup>,
    pub(super) back: Option<AccountId>,
}

/// What would be deleted, as the confirm lists it: a line per account and file kind,
/// "<account>, <file>: <n> files, from <date> and older" (the date of the newest of
/// them, in local time), in the order planned.
pub(super) fn retention_rows(doomed: &[retention::Backup], label: &dyn Fn(&AccountId) -> String) -> Vec<String> {
    let mut groups: Vec<(&AccountId, FileKind, usize, chrono::DateTime<chrono::Utc>)> = Vec::new();
    for b in doomed {
        match groups.iter_mut().find(|g| *g.0 == b.account && g.1 == b.kind) {
            Some(g) => {
                g.2 += 1;
                g.3 = g.3.max(b.at);
            }
            None => groups.push((&b.account, b.kind, 1, b.at)),
        }
    }
    groups
        .into_iter()
        .map(|(a, k, n, newest)| {
            let s = if n == 1 { "" } else { "s" };
            format!("{}, {}: {n} file{s}, from {} and older", label(a), k.file_name(), osrs_sync::shown_time(newest))
        })
        .collect()
}

/// When a backup set was made, as shown: in local time, "2026-12-07 18:52:04", with
/// " (2)" for a second set in the same second.
pub(super) fn set_time(s: &BackupSet) -> String {
    let at = osrs_sync::shown_time(s.at);
    if s.round > 1 {
        format!("{at} ({})", s.round)
    } else {
        at
    }
}

/// A backup's file as listed: "entryswaps.dat (1234 B)".
pub(super) fn set_file(kind: FileKind, size: u64) -> String {
    format!("{} ({size} B)", kind.file_name())
}

/// The red "Delete…" of the account `label` (accessible name "Delete <label>"), on a row of
/// its own, left-aligned, a gap below the buttons above it, so it can't be tapped by
/// mistake; whether it was clicked.
pub(super) fn delete_row(ui: &mut egui::Ui, idle: bool, label: &str) -> bool {
    ui.add_space(ui.spacing().item_spacing.y);
    let row = vec2(ui.available_width(), widgets::min_touch());
    let name = format!("Delete {label}");
    ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.add_enabled(idle, |ui: &mut egui::Ui| widgets::danger_button_named(ui, "Delete…", &name)).clicked()
    })
    .inner
}

impl SyncScreen {
    /// The push dialog: whose copies, which accounts; Next checks what changed since the
    /// last sync, then goes to the confirm.
    pub(super) fn push_dialog(&mut self, ctx: &egui::Context) {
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
                self.check_push(ctx, d);
            }
            Some(false) => self.push = None,
            None => {}
        }
    }

    /// "Licences": the third-party notices the app carries (`crate::notices`).
    pub(super) fn licences_dialog(&mut self, ctx: &egui::Context) {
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

    /// The Backups list: each set, newest first, with its files; tapping one asks to
    /// restore it.
    pub(super) fn backups_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.backups else { return };
        let title = format!("Backups of {}", self.accounts.label(&d.account));
        let mut chosen = None;
        let closed = widgets::list_dialog(ctx, "sync-backups", &title, |ui| {
            widgets::muted(ui, &d.folder);
            if d.sets.is_empty() {
                widgets::muted(ui, "No backups found.");
            }
            widgets::muted(ui, "Tap a time to restore its files to the copy in current/.");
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

    /// The confirm before a smaller N deletes backups: per account and file kind how many
    /// files, and from when. "Delete old backups" saves the setting and deletes them;
    /// Cancel keeps the old setting and every backup.
    pub(super) fn retention_dialog(&mut self, ctx: &egui::Context) {
        let Some(ask) = &self.retention_ask else { return };
        let n = match ask.keep {
            Keep::Last(n) => n,
            Keep::Forever => {
                self.retention_ask = None;
                return;
            }
        };
        let accounts = &self.accounts;
        let rows = retention_rows(&ask.doomed, &|a| accounts.label(a));
        let (title, intro) = match &ask.back {
            Some(a) => (
                format!("Bring back {}?", accounts.label(a)),
                format!("Keep backups is the last {n}: bringing it back deletes these backups."),
            ),
            None => (format!("Keep only the last {n} backups?"), "Backups that will be deleted:".to_string()),
        };
        let back = ask.back.is_some();
        let choice = widgets::danger_dialog(ctx, "sync-retention", &title, "Delete old backups", true, |ui| {
            if back {
                ui.label(RichText::new(&intro).color(FAIL));
            } else {
                widgets::muted(ui, &intro);
            }
            for r in &rows {
                ui.label(RichText::new(r).color(theme::TEXT));
            }
        });
        match choice {
            Some(true) => {
                let ask = self.retention_ask.take().unwrap();
                let shown = ask.doomed.into_iter().map(|b| b.path).collect();
                match ask.back {
                    Some(a) => self.start_removal(ctx, &None, a, false, Some(shown)),
                    None => self.start_retention(ctx, ask.keep, shown),
                }
            }
            Some(false) => self.retention_ask = None,
            None => {}
        }
    }

    /// The delete dialog: each folder (the game folder, the copy, the backups) with its
    /// files, the warnings and the tick. "Delete for good" is refused if the account is
    /// open with unsaved changes; else it deletes, and only once that is done is the
    /// account's session closed (see `poll`).
    pub(super) fn delete_dialog(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        let Some(d) = &mut self.delete else { return };
        let title = format!("Delete {} permanently", self.accounts.label(&d.account));
        let understood = d.understood;
        let choice = widgets::danger_dialog(ctx, "sync-delete", &title, "Delete for good", understood, |ui| {
            for part in [&d.game, &d.copy, &d.backups].into_iter().flatten() {
                ui.label(RichText::new(&part.path).color(theme::TEXT));
                match &part.files {
                    Ok(files) => {
                        widgets::muted(ui, "Files that will be deleted:");
                        if files.is_empty() {
                            widgets::muted(ui, "  (none)");
                        }
                        for f in files {
                            ui.label(RichText::new(format!("  {f}")).color(theme::TEXT));
                        }
                    }
                    Err(e) => {
                        ui.label(RichText::new(format!("Could not list its files: {e}")).color(FAIL));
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

    /// Confirms, then force-stops the game in a job. Only the result is shown; the
    /// refused action is not retried.
    pub(super) fn force_close_dialog(&mut self, ctx: &egui::Context) {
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

    pub(super) fn confirm_dialog(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>, out: &mut Outcome) {
        let Some(c) = &self.confirm else { return };
        let actions: Vec<&str> = std::iter::once(c.button).chain(c.alt.as_ref().map(|a| a.0)).collect();
        if let Some(choice) = widgets::confirm_choice(ctx, &c.title, &c.lines, &actions) {
            let c = self.confirm.take().unwrap();
            match choice {
                Some(0) if matches!(c.action, Action::Discard) => {
                    if let Some(w) = ws {
                        self.drafts.discarded(&w.session.source, w.session.revision());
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

    /// The start-up question about a draft of unsaved edits (on any screen): "Restore",
    /// "Discard draft", or Cancel, which keeps this draft and the ones still to ask
    /// about. A source that is gone or can't be read is said so, and offers only
    /// "Discard draft"; so does a draft whose restore would replace other unsaved edits.
    /// Each answer but Cancel goes on to the next draft.
    pub(crate) fn draft_dialog(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>) -> Outcome {
        let mut out = Outcome::default();
        let Some(ask) = &self.draft_ask else { return out };
        let d = &ask.stored.draft;
        let at = d.at.format("%Y-%m-%d %H:%M");
        let names: Vec<&str> = d.files.iter().map(|f| f.kind.file_name()).collect();
        let mut lines = vec![format!("Unsaved: {}", names.join(", "))];
        let busy = ws.as_ref().is_some_and(|w| !w.session.dirty().is_empty() && w.session.source != d.source);
        let (title, actions): (String, &[&str]) = match &ask.found {
            Found::Ready { .. } if busy || (ask.stored.legacy && self.drafts.has_named(&d.source)) => {
                lines.push(if busy { DRAFT_BUSY } else { DRAFT_OLDER }.into());
                (format!("Unsaved edits to {} from {at}", d.shown), &["Discard draft"])
            }
            Found::Ready { changed, skip, .. } => {
                if *changed {
                    lines.push(DRAFT_CHANGED.into());
                }
                lines.extend(skip.iter().map(|(k, why)| why.line(*k)));
                (format!("Restore unsaved edits to {} from {at}?", d.shown), &["Restore", "Discard draft"])
            }
            Found::Nothing(skip) => {
                lines.extend(skip.iter().map(|(k, why)| why.line(*k)));
                lines.push(DRAFT_NOTHING.into());
                (format!("Unsaved edits to {} from {at}", d.shown), &["Discard draft"])
            }
            Found::Gone => {
                lines.push(format!("{} is no longer there, so they can't be restored.", d.shown));
                (format!("Unsaved edits to {} from {at}", d.shown), &["Discard draft"])
            }
            Found::Unreadable(why) => {
                lines.push(format!("{} could not be read ({why}), so they can't be restored now. Cancel keeps them for later.", d.shown));
                (format!("Unsaved edits to {} from {at}", d.shown), &["Discard draft"])
            }
        };
        let Some(choice) = widgets::confirm_choice(ctx, &title, &lines, actions) else { return out };
        let ask = self.draft_ask.take().unwrap();
        match choice.map(|i| actions[i]) {
            Some("Restore") => {
                let Found::Ready { apply, .. } = &ask.found else { unreachable!("Restore is offered only when ready") };
                let mut new = *ask.ws;
                let files = ask.stored.draft.files.iter().filter(|f| apply.contains(&f.kind));
                let bad = new.session.apply_edits(files.map(|f| (f.kind, f.bytes.as_slice())));
                for k in bad {
                    log::warn!("draft: {} could not be read back, so it was left as it is", k.file_name());
                }
                self.drafts.adopt(&ask.stored, new.session.revision());
                if let Some(note) = self.replace(ws, new, &mut out) {
                    self.error = Some(note);
                }
                self.start_dir = None;
                self.next_draft(ctx, ws);
            }
            Some(_) => {
                self.drafts.remove(&ask.stored);
                self.next_draft(ctx, ws);
            }
            None => {
                // Cancel: this draft and the rest stay for the next start.
                self.draft_queue.clear();
                self.after_draft(ctx, ws);
            }
        }
        out
    }
}
