//! The dialogs the controller's questions are asked in: Copy settings, Delete, Backups,
//! Keep backups, Force close, the confirmations and the start-up draft question.

use super::*;
use osrs_sync::retention::Keep;

use crate::controller::{area_list, retention_rows, DraftAnswer, DraftBlock, VersionAsk};
use crate::session::Area;
use crate::drafts::Found;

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

/// When a draft (`at`, local time as it was written) was made, as every time is shown
/// (`when_stamp`, in zone `tz` as of `now`): "17 Dec 12:58".
fn draft_time<Tz: chrono::TimeZone>(at: chrono::NaiveDateTime, now: chrono::DateTime<chrono::Utc>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    // A local time a clock change skipped is taken as UTC (it can't be told apart).
    let utc = tz.from_local_datetime(&at).earliest().map_or_else(|| at.and_utc(), |t| t.with_timezone(&chrono::Utc));
    crate::controller::when_stamp(utc, now, tz, false)
}


/// Under the Copy dialog's accounts while none is ticked (Next is off).
const NONE_TICKED: &str = "Tick at least one account.";

impl AccountsScreen {
    /// The Copy dialog: a tick per file (all at first), and a tick per target; Next (with one ticked) checks
    /// that the game is closed, then goes on (see `check_copy_closed`).
    pub(super) fn copy_dialog(&mut self, ctx: &egui::Context, ctl: &mut Controller) {
        let (Some(d), accounts) = (&mut ctl.prompts.copy, &ctl.accounts) else { return };
        let title = format!("Copy {}'s settings", accounts.label(&d.from));
        let any = d.targets.iter().any(|t| t.1) && d.files.iter().any(|f| f.1);
        let choice = widgets::dialog(ctx, "sync-copy", &title, "Next", any, widgets::Backdrop::Keeps, |ui| {
            // A source with no game folder here: where its files come from, and how fresh.
            if let Some(line) = &d.from_copy {
                widgets::muted(ui, line);
                ui.add_space(theme::SPACE_S);
            }
            ui.label(RichText::new("Copy:").color(theme::TEXT));
            if d.files.is_empty() {
                widgets::muted(ui, "Its copy has no files left.");
            }
            for (k, on) in &mut d.files {
                widgets::checkbox(ui, on, crate::controller::copy_words(*k));
            }
            ui.add_space(theme::SPACE_S);
            ui.label(RichText::new("To:").color(theme::TEXT));
            if d.targets.is_empty() {
                widgets::muted(ui, if d.from_copy.is_some() { "No accounts on this device." } else { "No other accounts on this device." });
            }
            for (t, on) in &mut d.targets {
                widgets::checkbox(ui, on, &accounts.label(t));
            }
            // Why Next is off.
            if !d.targets.is_empty() && !d.targets.iter().any(|t| t.1) {
                widgets::muted(ui, NONE_TICKED);
            }
        });
        match choice {
            Some(true) => ctl.copy_next(),
            Some(false) => ctl.prompts.copy = None,
            None => {}
        }
    }

    /// The Backups list: each set, newest first: when and what made it, its files (each
    /// the game has now, byte for byte, says "same as now"), and its "Restore…", which
    /// asks to restore it to the game. The app draws it on every screen.
    pub(crate) fn backups_dialog(&mut self, ctx: &egui::Context, ctl: &mut Controller, ws: &Option<Workspace>) {
        // Its own dialog is open: only a running job turns its buttons off.
        let idle = !ctl.busy();
        let Some(d) = &ctl.prompts.backups else { return };
        let label = ctl.accounts.label(&d.account);
        let title = format!("Backups of {label}");
        let (mut chosen, mut back_up, mut force_close) = (None, false, false);
        // An account with no game folder can't be restored into: its list is only shown.
        let read_only = ctl.accounts.read && !ctl.accounts.found.contains(&d.account);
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
                // Only an account with its game folder here has files to back up.
                if !read_only {
                    ui.horizontal(|ui| {
                        back_up = named_button_if(ui, idle && !d.running, "Back up now", &format!("Back up {label} now"));
                        if d.running && !idle {
                            ui.add(egui::Spinner::new());
                            ui.label(RichText::new("Backing up…").color(theme::MUTED));
                        }
                    });
                    if let Some((note, failed)) = &d.note {
                        ui.label(RichText::new(note).color(if *failed { FAIL } else { theme::TEXT }));
                        // Refused while the game runs: Force close, as the toast offers it.
                        if d.force_close {
                            force_close = button_if(ui, idle, crate::controller::FORCE_CLOSE);
                        }
                    }
                    ui.add_space(theme::SPACE_XS);
                }
                widgets::muted(ui, &d.folder);
                if d.sets.is_empty() {
                    widgets::muted(ui, "No backups found.");
                }
                if read_only {
                    widgets::muted(ui, NO_GAME_FOLDER);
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
                    // When and what made it, cut to fit, with its Restore… at the right.
                    let head = match &r.origin {
                        Some(o) => format!("{} · {o}", r.time),
                        None => r.time.clone(),
                    };
                    let line = vec2(ui.available_width(), widgets::button_height(ui));
                    ui.allocate_ui_with_layout(line, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let restore = |ui: &mut egui::Ui| widgets::button_named(ui, "Restore…", &format!("Restore from {}…", r.time));
                        if ui.add_enabled(!read_only, restore).clicked() {
                            chosen = Some(i);
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(head).color(theme::TEXT)).truncate());
                        });
                    });
                    for (f, same) in r.files.iter().zip(r.same.iter().chain(std::iter::repeat(&false))) {
                        let text = if *same { format!("{f} · same as now") } else { f.clone() };
                        ui.label(RichText::new(text).color(theme::TEXT));
                    }
                });
            },
        );
        if let Some(i) = chosen {
            ctl.backup_chosen(ws, i);
        } else if force_close {
            ctl.backups_force_close();
        } else if back_up {
            // The list stays open: it shows the new set and says how it went.
            let a = d.account.clone();
            ctl.back_up_now(a, true);
        } else if closed {
            ctl.prompts.backups = None;
        }
    }

    /// The restore of a backup set: a tick per file of the set (all ticked at first), what
    /// a restore does, and Restore (or, with unsaved edits in the account, "Save first"
    /// and "Discard and restore"), off with nothing ticked or while a job runs. Only the
    /// ticked files are restored. The app draws it on every screen.
    pub(crate) fn restore_dialog(&mut self, ctx: &egui::Context, ctl: &mut Controller, ws: &Option<Workspace>) {
        // Its own dialog is open: only a running job turns its buttons off.
        let idle = !ctl.busy();
        let Some(d) = &mut ctl.prompts.restore else { return };
        let can = idle && d.ticks.iter().any(|t| t.1);
        let red = d.dirty().then_some(1);
        let actions = d.actions();
        let choice = widgets::choice_dialog(ctx, "sync-restore", &d.title.clone(), actions, can, red, widgets::Backdrop::Keeps, |ui| {
            for (file, on) in &mut d.ticks {
                widgets::checkbox(ui, on, file);
            }
            ui.add_space(theme::SPACE_XS);
            for l in d.shown_lines() {
                ui.label(RichText::new(l).color(theme::TEXT));
            }
        });
        if let Some(choice) = choice {
            ctl.restore_answered(ws, choice);
        }
    }

    /// The confirm before a smaller N deletes backups: per account how many backups
    /// (snapshot sets, each deleted whole), and from when. "Delete old backups" saves the setting and deletes them;
    /// Cancel keeps the old setting and every backup.
    pub(super) fn retention_dialog(&mut self, ctx: &egui::Context, ctl: &mut Controller) {
        let Some(ask) = &ctl.prompts.retention else { return };
        let n = match ask.keep {
            Keep::Last(n) => n,
            Keep::Forever => {
                ctl.prompts.retention = None;
                return;
            }
        };
        let accounts = &ctl.accounts;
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
        if let Some(go) = choice {
            ctl.retention_answered(go);
        }
    }

    /// The delete dialog: each folder (the game folder, the copy, the backups) with its
    /// files, the warnings and the tick. "Delete for good" is refused if the account is
    /// open with unsaved changes; else it deletes, and only once that is done is the
    /// account's session closed (see `poll`).
    pub(super) fn delete_dialog(&mut self, ctx: &egui::Context, ctl: &mut Controller, ws: &Option<Workspace>) {
        let (Some(d), accounts) = (&mut ctl.prompts.delete, &ctl.accounts) else { return };
        let title = format!("Delete {} permanently", accounts.label(&d.account));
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
            Some(true) => ctl.delete_confirmed(ws),
            Some(false) => ctl.prompts.delete = None,
            None => {}
        }
    }

    /// Confirms, then force-stops the game in a job. Only the result is shown; the
    /// refused action is not retried. The app draws it on every screen (a save's toast
    /// asks for it).
    pub(crate) fn force_close_dialog(&mut self, ctx: &egui::Context, ctl: &mut Controller) {
        if !ctl.prompts.force_close {
            return;
        }
        let choice = widgets::danger_dialog(ctx, "sync-force-close", FORCE_TITLE, "Force close", true, widgets::Backdrop::Cancels, |ui| {
            ui.label(RichText::new(FORCE_WARNING).color(theme::TEXT));
        });
        if let Some(go) = choice {
            ctl.force_close_answered(go);
        }
    }

    /// The question about a file of the open session read in a version bankstander doesn't
    /// know (on any screen, once nothing runs and no other dialog is open): "Continue"
    /// edits it, "Not now" (or Back) leaves it read only.
    pub(crate) fn version_dialog(&mut self, ctx: &egui::Context, ctl: &mut Controller, ws: &mut Option<Workspace>) -> Outcome {
        let mut out = Outcome::default();
        if !ctl.idle() {
            return out;
        }
        let Some(ask) = ctl.version_ask(ws) else { return out };
        if let Some(edit) = widgets::ask(ctx, "version-ask", VersionAsk::TITLE, &ask.lines(), "Continue", "Not now") {
            ctl.version_answered(ws, ask, edit, &mut out);
        }
        out
    }

    pub(crate) fn confirm_dialog(&mut self, ctx: &egui::Context, ctl: &mut Controller, ws: &mut Option<Workspace>) -> Outcome {
        let mut out = Outcome::default();
        let Some(c) = &ctl.prompts.confirm else { return out };
        let actions: Vec<&str> = std::iter::once(c.button).chain(c.alt_label()).collect();
        let folded = (!c.folded.is_empty()).then_some(("Files", c.folded.as_slice()));
        if let Some(choice) = widgets::confirm_choice_with(ctx, &c.title, &c.lines, folded, &actions, c.can_confirm, c.danger, c.red_alt.then_some(1)) {
            ctl.confirm_answered(ws, choice, &mut out);
        }
        out
    }

    /// The start-up question about a draft of unsaved changes (on any screen): "Restore",
    /// "Discard draft", or Cancel, which keeps this draft and the ones still to ask
    /// about. A source that is gone or can't be read is said so, and offers only
    /// "Discard draft"; so does a draft whose restore would replace other unsaved edits.
    /// Each answer but Cancel goes on to the next draft.
    pub(crate) fn draft_dialog(&mut self, ctx: &egui::Context, ctl: &mut Controller, ws: &mut Option<Workspace>) -> Outcome {
        let mut out = Outcome::default();
        let Some(ask) = &ctl.prompts.draft else { return out };
        let d = &ask.stored.draft;
        let at = draft_time(d.at, chrono::Utc::now(), &chrono::Local);
        // By area, as the change sheet names them; the files folded.
        let areas: Vec<Area> = d.files.iter().flat_map(|f| crate::session::areas_changed(f.kind, &f.bytes, f.opened.as_deref())).collect();
        let areas: Vec<Area> = Area::ALL.into_iter().filter(|a| areas.contains(a)).collect();
        let files: Vec<String> = d.files.iter().map(|f| f.kind.file_name().to_string()).collect();
        let mut lines = vec![format!("Unsaved: {}", area_list(&areas))];
        let shown = ctl.draft_name(d);
        let block = ctl.draft_block(ws);
        let (title, actions): (String, &[&str]) = match &ask.found {
            Found::Ready { .. } if block.is_some() => {
                lines.push(if block == Some(DraftBlock::Busy) { DRAFT_BUSY } else { DRAFT_OLDER }.into());
                (format!("Unsaved changes to {shown} from {at}"), &["Discard draft"])
            }
            Found::Ready { changed, skip, merged, .. } => {
                if *changed {
                    lines.push(DRAFT_CHANGED.into());
                }
                // As Keep my changes asks: what both changed, and what each answer does.
                let clashing: Vec<&str> = merged.iter().filter(|(_, c)| !c.is_empty()).map(|(k, _)| k.file_name()).collect();
                for (kind, clashes) in merged {
                    if clashes.is_empty() {
                        lines.push(draft_merged(*kind));
                    } else {
                        lines.push(format!("The game changed {} since then.", kind.file_name()));
                        lines.push("You both changed:".into());
                        lines.extend(clashes.iter().map(|c| format!("  {c}")));
                    }
                }
                lines.extend(skip.iter().map(|(k, why)| why.line(*k)));
                let title = format!("Restore unsaved changes to {shown} from {at}?");
                if clashing.is_empty() {
                    (title, &["Restore", "Discard draft"])
                } else {
                    lines.push("Keep my changes: yours of these are restored, with the game's other changes.".into());
                    lines.push(format!("Use the game's: your draft's changes to {} are dropped.", clashing.join(", ")));
                    (title, &["Keep my changes", "Use the game's", "Discard draft"])
                }
            }
            Found::Nothing(skip) => {
                lines.extend(skip.iter().map(|(k, why)| why.line(*k)));
                lines.push(DRAFT_NOTHING.into());
                (format!("Unsaved changes to {shown} from {at}"), &["Discard draft"])
            }
            Found::Gone => {
                lines.push(format!("{shown} is no longer there, so they can't be restored."));
                (format!("Unsaved changes to {shown} from {at}"), &["Discard draft"])
            }
            Found::Unreadable(why) => {
                lines.push(format!("{shown} could not be read ({why}), so they can't be restored now. Cancel keeps them for later."));
                (format!("Unsaved changes to {shown} from {at}"), &["Discard draft"])
            }
        };
        let Some(choice) = widgets::confirm_choice_with(ctx, &title, &lines, Some(("Files", &files)), actions, true, false, None) else { return out };
        let answer = match choice.map(|i| actions[i]) {
            Some("Restore" | "Keep my changes") => DraftAnswer::Restore,
            Some("Use the game's") => DraftAnswer::UseTheirs,
            Some(_) => DraftAnswer::Discard,
            None => DraftAnswer::Cancel,
        };
        ctl.draft_answered(ws, answer, &mut out);
        out
    }
}
