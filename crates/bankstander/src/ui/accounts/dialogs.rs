//! The Accounts screen's dialogs: Copy settings, Delete, Backups, Keep backups, Force close
//! and the confirmations.

use super::*;

/// The open Copy dialog: whose settings, and the other accounts on this device, each with
/// its tick (none ticked when it opens).
#[derive(Debug, Clone)]
pub(super) struct CopyDialog {
    pub(super) from: AccountId,
    pub(super) targets: Vec<(AccountId, bool)>,
}

impl CopyDialog {
    /// The ticked accounts.
    pub(super) fn ticked(&self) -> Vec<AccountId> {
        self.targets.iter().filter(|t| t.1).map(|t| t.0.clone()).collect()
    }
}

/// One folder a delete removes: where, and what is in it.
pub(super) struct DeletePart {
    /// The folder's full path, as shown.
    pub(super) path: String,
    /// Its names (a folder's ending in `/`), or why they couldn't be listed.
    pub(super) files: Result<Vec<String>, String>,
    /// For a folder too long to list (the backups): "<n> backup files, <oldest> … <newest>"
    /// instead of its names (`backups_summary`).
    pub(super) summary: Option<String>,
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

/// One backup set of the Backups list, worded once when the list is opened (a list of
/// thousands is not worded again every frame).
pub(super) struct BackupRow {
    /// When it was made, as shown (`set_time`).
    pub(super) time: String,
    /// Its files, each as `set_file` shows it.
    pub(super) files: Vec<String>,
}

/// The open Backups list: one account's backup sets, newest first.
pub(super) struct BackupsDialog {
    pub(super) account: AccountId,
    /// The backup folder, as shown.
    pub(super) folder: String,
    pub(super) sets: Vec<BackupSet>,
    /// `sets`, worded; the same order.
    pub(super) rows: Vec<BackupRow>,
}

impl BackupsDialog {
    pub(super) fn new(account: AccountId, folder: String, sets: Vec<BackupSet>) -> Self {
        let rows = sets
            .iter()
            .map(|s| BackupRow { time: set_time(s), files: s.files.iter().map(|(k, _, size)| set_file(*k, *size)).collect() })
            .collect();
        Self { account, folder, sets, rows }
    }
}

/// `sets` (newest first) with the sets taken in the same second that hold the same files
/// (same kinds, same bytes) as one, the lowest round kept: a save or a restore backs up the
/// game's files of the kinds it writes, then the copy's of those same kinds. The copy
/// mirrors only the kinds last written through it, so the two sets often hold the same
/// bytes, and are then one state to go back to; when they differ both stay. Sets that
/// can't be read stay as they are.
pub(super) fn collapse_same_state(fs: &dyn osrs_sync::Fs, sets: Vec<BackupSet>) -> Vec<BackupSet> {
    type Files = Vec<(FileKind, Vec<u8>)>;
    let content = |s: &BackupSet| -> Option<Files> {
        s.files.iter().map(|(k, p, _)| fs.read(p).ok().map(|d| (*k, d))).collect()
    };
    // Each kept set with its files' bytes (read only when another set shares its second).
    let mut kept: Vec<(BackupSet, Option<Files>)> = Vec::new();
    for s in sets {
        let same_second: Vec<usize> = (0..kept.len()).filter(|&i| kept[i].0.at == s.at).collect();
        if same_second.is_empty() {
            kept.push((s, None));
            continue;
        }
        let Some(mine) = content(&s) else {
            kept.push((s, None));
            continue;
        };
        let mut twin = None;
        for i in same_second {
            if kept[i].1.is_none() {
                kept[i].1 = content(&kept[i].0);
            }
            if kept[i].1.as_ref() == Some(&mine) {
                twin = Some(i);
                break;
            }
        }
        match twin {
            Some(i) if s.round < kept[i].0.round => kept[i].0 = s,
            Some(_) => {}
            None => kept.push((s, Some(mine))),
        }
    }
    kept.into_iter().map(|(s, _)| s).collect()
}

/// The folder line of the Delete dialog for a folder of `names` that is too long to list:
/// "<folder>: <n> backup files, <oldest> … <newest>", the times of those names that
/// are backup names. None (no line) for no names; with no time to show, just the count.
pub(super) fn backups_summary(folder: &str, names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let times = names.iter().filter_map(|n| osrs_sync::parse_backup_name(n)).map(|p| p.1);
    let range = times.clone().min().zip(times.max());
    let n = names.len();
    let s = if n == 1 { "" } else { "s" };
    Some(match range {
        Some((a, b)) => format!("{folder}: {n} backup file{s}, {} … {}", osrs_sync::shown_time(a), osrs_sync::shown_time(b)),
        None => format!("{folder}: {n} backup file{s}"),
    })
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

/// `part`, the backups folder of `a`, with its names replaced by their summary
/// (`backups_summary`), made once here (off the UI thread), not every frame.
pub(super) fn backups_part(mut part: DeletePart, a: &AccountId) -> DeletePart {
    if let Ok(files) = &mut part.files {
        part.summary = backups_summary(&format!("osrs_backups/{}/", a.key()), files);
        if part.summary.is_some() {
            files.clear();
        }
    }
    part
}

/// When a backup set was made, as shown: in local time, "2026-12-07 18:52:04", with
/// " (2)" for a second set in the same second.
pub(super) fn set_time(s: &BackupSet) -> String {
    #[cfg(test)]
    SET_TIME_CALLS.with(|c| c.set(c.get() + 1));
    let at = osrs_sync::shown_time(s.at);
    if s.round > 1 {
        format!("{at} ({})", s.round)
    } else {
        at
    }
}

#[cfg(test)]
thread_local! {
    /// How many times `set_time` ran on this thread, for the test that it is not once a frame.
    static SET_TIME_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn set_time_calls() -> usize {
    SET_TIME_CALLS.with(|c| c.get())
}

#[cfg(test)]
pub(crate) fn set_time_calls_reset() {
    SET_TIME_CALLS.with(|c| c.set(0));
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

impl AccountsScreen {
    /// The Copy dialog: what is copied, and a tick per target; Next (with one ticked) checks
    /// that the game is closed, then goes on (see `check_copy_closed`).
    pub(super) fn copy_dialog(&mut self, ctx: &egui::Context) {
        let (Some(d), accounts) = (&mut self.prompts.copy, &self.accounts) else { return };
        let title = format!("Copy {}'s settings", accounts.label(&d.from));
        let any = d.targets.iter().any(|t| t.1);
        let choice = widgets::dialog(ctx, "sync-copy", &title, "Next", any, widgets::Backdrop::Keeps, |ui| {
            ui.label(RichText::new("Swaps, shift-click swaps, bank tags and ground items (all three files) go to:").color(theme::TEXT));
            if d.targets.is_empty() {
                widgets::muted(ui, "No other accounts on this device.");
            }
            for (t, on) in &mut d.targets {
                widgets::checkbox(ui, on, &accounts.label(t));
            }
        });
        match choice {
            Some(true) => {
                let d = self.prompts.copy.take().unwrap();
                self.check_copy_closed(ctx, d);
            }
            Some(false) => self.prompts.copy = None,
            None => {}
        }
    }

    /// The Backups list: each set, newest first, with its files; tapping one asks to
    /// restore it to the game. The app draws it on every screen.
    pub(crate) fn backups_dialog(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        let Some(d) = &self.prompts.backups else { return };
        let title = format!("Backups of {}", self.accounts.label(&d.account));
        let mut chosen = None;
        // An account with no game folder can't be restored into: its list is only shown.
        let read_only = self.accounts.read && !self.accounts.found.contains(&d.account);
        let gap = theme::SPACE_XS;
        // Every row is as tall as one with all the kinds of file: the list is laid out by
        // row number, only the rows in view.
        let height = move |ui: &egui::Ui| {
            let line = ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y;
            gap + ui.spacing().item_spacing.y + widgets::button_height(ui) + FileKind::ALL.len() as f32 * line
        };
        let closed = widgets::rows_dialog(
            ctx,
            "sync-backups",
            &title,
            |ui| {
                widgets::muted(ui, &d.folder);
                if d.sets.is_empty() {
                    widgets::muted(ui, "No backups found.");
                }
                if read_only {
                    widgets::muted(ui, NO_GAME_FOLDER);
                } else {
                    widgets::muted(ui, "Tap a time to put those files back into the game.");
                }
            },
            d.rows.len(),
            height,
            |ui, i| {
                let r = &d.rows[i];
                // The row's room is taken whole, so the rows keep to the stride the list assumes
                // whatever their content measures.
                let (room, _) = ui.allocate_exact_size(vec2(ui.available_width(), height(ui)), egui::Sense::hover());
                let rows = egui::UiBuilder::new().max_rect(room).layout(egui::Layout::top_down(egui::Align::Min));
                ui.scope_builder(rows, |ui| {
                    ui.add_space(gap);
                    let time = |ui: &mut egui::Ui| widgets::button_named(ui, &r.time, &format!("Restore from {}", r.time));
                    if ui.add_enabled(!read_only, time).clicked() {
                        chosen = Some(i);
                    }
                    for f in &r.files {
                        ui.label(RichText::new(f).color(theme::TEXT));
                    }
                });
            },
        );
        if let Some(i) = chosen {
            let d = self.prompts.backups.take().unwrap();
            let set = d.sets[i].clone();
            self.ask_restore_to_game(ws, d.account, set);
        } else if closed {
            self.prompts.backups = None;
        }
    }

    /// The confirm before `set` (a backup of `a`'s game files) is put back into the game:
    /// the files it holds, and that the game's current files are backed up first. If `a`
    /// is open with unsaved edits, the choice is "Save first" (then restore), "Discard and
    /// restore" or Cancel.
    pub(crate) fn ask_restore_to_game(&mut self, ws: &Option<Workspace>, a: AccountId, set: BackupSet) {
        let name = self.accounts.label(&a);
        let mut lines: Vec<String> = set.files.iter().map(|(k, _, size)| set_file(*k, *size)).collect();
        lines.push(BACKS_UP.into());
        let title = format!("Restore {name}'s files from {} to the game?", set_time(&set));
        self.prompts.confirm = Some(match Self::open_for(ws, &a).filter(|w| !w.session.dirty().is_empty()) {
            Some(w) => {
                lines.push(format!("{} has unsaved edits: restoring discards them unless you save first.", self.describe(&w.session.source, &w.layout, true)));
                let (save, discard) = (Action::SaveThenRestore { account: a.clone(), set: set.clone() }, Action::Restore { account: a, set });
                Confirm { title, lines, folded: Vec::new(), button: "Save first", action: save, alt: Some(("Discard and restore", discard)), can_confirm: true, danger: false, red_alt: true }
            }
            None => Confirm { title, lines, folded: Vec::new(), button: "Restore", action: Action::Restore { account: a, set }, alt: None, can_confirm: true, danger: false, red_alt: false },
        });
    }

    /// The confirm before a smaller N deletes backups: per account and file kind how many
    /// files, and from when. "Delete old backups" saves the setting and deletes them;
    /// Cancel keeps the old setting and every backup.
    pub(super) fn retention_dialog(&mut self, ctx: &egui::Context) {
        let Some(ask) = &self.prompts.retention else { return };
        let n = match ask.keep {
            Keep::Last(n) => n,
            Keep::Forever => {
                self.prompts.retention = None;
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
        let choice = widgets::danger_dialog(ctx, "sync-retention", &title, "Delete old backups", true, widgets::Backdrop::Keeps, |ui| {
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
                let ask = self.prompts.retention.take().unwrap();
                let shown = ask.doomed.into_iter().map(|b| b.path).collect();
                match ask.back {
                    Some(a) => self.start_removal(ctx, &None, a, false, Some(shown)),
                    None => self.start_retention(ctx, ask.keep, shown),
                }
            }
            Some(false) => {
                // A remove's Undo that asked first and was cancelled: a later plain Bring
                // back must not open the session that remove closed.
                self.prompts.retention = None;
                if matches!(self.remove_undo, RemoveUndo::PuttingBack(_)) {
                    self.remove_undo = RemoveUndo::Idle;
                }
            }
            None => {}
        }
    }

    /// The delete dialog: each folder (the game folder, the copy, the backups) with its
    /// files, the warnings and the tick. "Delete for good" is refused if the account is
    /// open with unsaved changes; else it deletes, and only once that is done is the
    /// account's session closed (see `poll`).
    pub(super) fn delete_dialog(&mut self, ctx: &egui::Context, ws: &Option<Workspace>) {
        let Some(d) = &mut self.prompts.delete else { return };
        let title = format!("Delete {} permanently", self.accounts.label(&d.account));
        let understood = d.understood;
        let choice = widgets::danger_dialog(ctx, "sync-delete", &title, "Delete for good", understood, widgets::Backdrop::Keeps, |ui| {
            for part in [&d.game, &d.copy, &d.backups].into_iter().flatten() {
                ui.label(RichText::new(&part.path).color(theme::TEXT));
                match &part.files {
                    Ok(_) if part.summary.is_some() => {
                        widgets::muted(ui, "Files that will be deleted:");
                        ui.label(RichText::new(format!("  {}", part.summary.as_deref().unwrap_or_default())).color(theme::TEXT));
                    }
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
                ui.add_space(theme::SPACE_XS);
            }
            if let Some(side) = d.elsewhere {
                let note = format!("Its files in the game on the {side} are not touched.");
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
            ui.add_space(theme::SPACE_XS);
            widgets::checkbox(ui, &mut d.understood, DELETE_TICK);
        });
        match choice {
            Some(true) => {
                let d = self.prompts.delete.take().unwrap();
                if !self.refuse_if_unsaved(ws, &d.account) {
                    self.start_delete(ctx, d.account, d.parts);
                }
            }
            Some(false) => self.prompts.delete = None,
            None => {}
        }
    }

    /// Confirms, then force-stops the game in a job. Only the result is shown; the
    /// refused action is not retried. The app draws it on every screen (a save's toast
    /// asks for it).
    pub(crate) fn force_close_dialog(&mut self, ctx: &egui::Context) {
        if !self.prompts.force_close {
            return;
        }
        let choice = widgets::danger_dialog(ctx, "sync-force-close", FORCE_TITLE, "Force close", true, widgets::Backdrop::Cancels, |ui| {
            ui.label(RichText::new(FORCE_WARNING).color(theme::TEXT));
        });
        let Some(go) = choice else { return };
        self.prompts.force_close = false;
        if go {
            self.names_next = false;
            self.start(ctx, "Closing the game…", |fs| {
                let report = osrs_sync::force_close_game(fs);
                Job::Ran(Run { title: "Force close game".into(), at: stamp(), base: PathBuf::new(), result: Ok(report) }, None)
            });
        }
    }

    pub(crate) fn confirm_dialog(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>) -> Outcome {
        let mut out = Outcome::default();
        let Some(c) = &self.prompts.confirm else { return out };
        let actions: Vec<&str> = std::iter::once(c.button).chain(c.alt.as_ref().map(|a| a.0)).collect();
        let folded = (!c.folded.is_empty()).then_some(("Files", c.folded.as_slice()));
        if let Some(choice) = widgets::confirm_choice_with(ctx, &c.title, &c.lines, folded, &actions, c.can_confirm, c.danger, c.red_alt.then_some(1)) {
            let c = self.prompts.confirm.take().unwrap();
            let action = match choice {
                Some(0) => c.action,
                Some(_) => c.alt.unwrap().1,
                None => return out,
            };
            match action {
                Action::Discard => {
                    if let Some(w) = ws {
                        self.drafts.discarded(&w.session.source, w.session.revision());
                        w.session.discard();
                        out.opened = true;
                        // A run may have written its files since they were loaded.
                        let (target, layout) = (w.session.source.clone(), w.layout.clone());
                        let shown = self.describe(&target, &layout, true);
                        let label = format!("Reading {shown} again…");
                        self.start_open(ctx, ws, target, layout, &label, format!("Discard changes to {shown}"), false);
                    }
                }
                Action::DiscardThenCheckCopy(d) => {
                    // The edits go now; the copy reads the target again once it has run.
                    if let Some(w) = ws {
                        self.drafts.discarded(&w.session.source, w.session.revision());
                        w.session.discard();
                        out.opened = true;
                    }
                    self.check_copy(ctx, d);
                }
                a => self.run(ctx, ws, a),
            }
        }
        out
    }

    /// The start-up question about a draft of unsaved edits (on any screen): "Restore",
    /// "Discard draft", or Cancel, which keeps this draft and the ones still to ask
    /// about. A source that is gone or can't be read is said so, and offers only
    /// "Discard draft"; so does a draft whose restore would replace other unsaved edits.
    /// Each answer but Cancel goes on to the next draft.
    pub(crate) fn draft_dialog(&mut self, ctx: &egui::Context, ws: &mut Option<Workspace>) -> Outcome {
        let mut out = Outcome::default();
        let Some(ask) = &self.prompts.draft else { return out };
        let d = &ask.stored.draft;
        let at = d.at.format("%Y-%m-%d %H:%M");
        let names: Vec<&str> = d.files.iter().map(|f| f.kind.file_name()).collect();
        let mut lines = vec![format!("Unsaved: {}", names.join(", "))];
        let shown = self.draft_name(d);
        // An old copy's edits go into its account's game.
        let target = &ask.ws.session.source;
        let busy = ws.as_ref().is_some_and(|w| !w.session.dirty().is_empty() && w.session.source != *target);
        let moved = ask.stored.legacy || d.source != *target;
        let (title, actions): (String, &[&str]) = match &ask.found {
            Found::Ready { .. } if busy || (moved && self.drafts.has_named(target)) => {
                lines.push(if busy { DRAFT_BUSY } else { DRAFT_OLDER }.into());
                (format!("Unsaved edits to {shown} from {at}"), &["Discard draft"])
            }
            Found::Ready { changed, skip, .. } => {
                if *changed {
                    lines.push(DRAFT_CHANGED.into());
                }
                lines.extend(skip.iter().map(|(k, why)| why.line(*k)));
                (format!("Restore unsaved edits to {shown} from {at}?"), &["Restore", "Discard draft"])
            }
            Found::Nothing(skip) => {
                lines.extend(skip.iter().map(|(k, why)| why.line(*k)));
                lines.push(DRAFT_NOTHING.into());
                (format!("Unsaved edits to {shown} from {at}"), &["Discard draft"])
            }
            Found::Gone => {
                lines.push(format!("{shown} is no longer there, so they can't be restored."));
                (format!("Unsaved edits to {shown} from {at}"), &["Discard draft"])
            }
            Found::Unreadable(why) => {
                lines.push(format!("{shown} could not be read ({why}), so they can't be restored now. Cancel keeps them for later."));
                (format!("Unsaved edits to {shown} from {at}"), &["Discard draft"])
            }
        };
        let Some(choice) = widgets::confirm_choice(ctx, &title, &lines, actions) else { return out };
        let ask = self.prompts.draft.take().unwrap();
        match choice.map(|i| actions[i]) {
            Some("Restore") => {
                let Found::Ready { apply, .. } = &ask.found else { unreachable!("Restore is offered only when ready") };
                let mut new = *ask.ws;
                let files = ask.stored.draft.files.iter().filter(|f| apply.contains(&f.kind));
                let bad = new.session.apply_edits(files.map(|f| (f.kind, f.bytes.as_slice())));
                for k in bad {
                    log::warn!("draft: {} could not be read back, so it was left as it is", k.file_name());
                }
                self.drafts.adopt(&ask.stored, &new.session.source, new.session.revision());
                match self.replace(ws, new, &mut out) {
                    Some(note) => self.error = Some(note),
                    // Open now as an Open makes it: the next start opens it.
                    None => {
                        if let Some(SaveTarget::Game(a)) = ws.as_ref().map(|w| &w.session.source) {
                            self.reopen.last = Some(a.clone());
                        }
                    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// No names, no line; names none of which is a backup's, only the count; else the
    /// count and the oldest and newest times.
    #[test]
    fn backups_summary_wording() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(backups_summary("f/", &[]), None);
        assert_eq!(backups_summary("f/", &names(&["notes.txt", "x/"])).as_deref(), Some("f/: 2 backup files"));
        let t = |n: &str| osrs_sync::shown_time(osrs_sync::parse_backup_name(n).unwrap().1);
        let (a, b) = ("entryswaps_20261101_100000Z.dat", "entryswapsalt_20261205_100000Z.dat");
        let got = backups_summary("f/", &names(&[b, "notes.txt", a])).unwrap();
        assert_eq!(got, format!("f/: 3 backup files, {} … {}", t(a), t(b)));
        assert_eq!(backups_summary("f/", &names(&[a])).unwrap(), format!("f/: 1 backup file, {} … {}", t(a), t(a)));
    }

    /// Sets of one second with the same files are one row (the lowest round); different
    /// bytes, another second or another kind of file keep them apart.
    #[test]
    fn same_second_same_files_collapse() {
        let (l, a) = (Layout::android_default(), AccountId::fixture(osrs_sync::Place::U0));
        let fs = osrs_sync::MemFs::new();
        let dir = l.backup_dir_for(&a).to_string_lossy().replace('\\', "/");
        let put = |name: &str, bytes: &[u8]| fs.put(&format!("{dir}/{name}"), bytes);
        put("entryswaps_20261207_100000Z.dat", b"same");
        put("entryswaps_20261207_100000Z_2.dat", b"same");
        put("entryswaps_20261207_100001Z.dat", b"same");
        put("entryswaps_20261207_100002Z.dat", b"one");
        put("entryswaps_20261207_100002Z_2.dat", b"two");
        let rows = collapse_same_state(&fs, osrs_sync::list_backups(&fs, &l, &a));
        let got: Vec<(String, u32)> = rows.iter().map(|s| (osrs_sync::shown_time(s.at), s.round)).collect();
        assert_eq!(got.len(), 4, "{got:?}");
        assert_eq!(got.iter().filter(|(t, _)| t.ends_with(":00")).collect::<Vec<_>>().len(), 1, "{got:?}");
        assert!(got.iter().any(|(t, r)| t.ends_with(":00") && *r == 1), "{got:?}");
        assert_eq!(got.iter().filter(|(t, _)| t.ends_with(":02")).count(), 2, "different bytes stay: {got:?}");
    }
}
