//! The Accounts home: one card per account, tapped to edit it live, with "Copy settings
//! to accounts", "Back up now", "Backups", "Remove from list" and "Delete" behind its ⋯; and the
//! dialogs the controller's questions are asked in (on every screen). What these start
//! runs in the [`Controller`].

use eframe::egui::{self, vec2, RichText};
use osrs_sync::{AccountId, FileKind, SaveTarget, StatusRow};

use crate::controller::{place_label, Controller, Outcome};
use crate::session::Workspace;
use crate::ui::layout::{self, Room};
use crate::ui::theme::{self, DANGER as FAIL};
use crate::ui::widgets;

mod dialogs;

use dialogs::delete_row;

/// The start-up question's note when the draft's source changed since it was written.
pub(crate) const DRAFT_CHANGED: &str =
    "Its files changed since then: Restore puts these changes over the newer files, and Save backs those up as usual.";

/// The start-up question's note for a file the game changed since the draft, merged
/// without a clash.
pub(crate) fn draft_merged(kind: osrs_sync::FileKind) -> String {
    format!("The game changed {} since then: Restore puts your changes over its newer version, keeping its other changes.", kind.file_name())
}

/// Said of a draft that can't be restored over other unsaved edits.
pub(crate) const DRAFT_BUSY: &str = "Other unsaved changes are open. Save or discard them first; Cancel keeps this draft for the next start.";

/// Said of the old single draft file when its source has a newer draft of its own.
pub(crate) const DRAFT_OLDER: &str = "A newer draft of this source is also kept. Discard this older one, or Cancel to keep both for the next start.";

/// The start-up question's last line when none of the draft's files can be restored.
pub(crate) const DRAFT_NOTHING: &str = "None of them can be restored.";

/// Over the Backups list of an account with no game folder.
const NO_GAME_FOLDER: &str = "This account is not in the game on this device, so these can't be restored.";

const DELETE_WARNING: &str =
    "This can't be undone. The game makes a new folder with default settings the next time this account logs in here.";

/// The warning when the game folder is not part of the delete.
const DELETE_UNDONE: &str = "This can't be undone.";

const DELETE_BACKUPS: &str = "Its backups in osrs_backups/ are deleted too, so nothing can be restored afterwards.";

const DELETE_UNLISTED: &str = "It is taken off Removed accounts.";

const FORCE_TITLE: &str = "Force close Old School RuneScape?";

const FORCE_WARNING: &str = "This stops the game on every profile (Personal and Work), like Force stop in Android's app info. If you are still logged in, the game may lose settings it hasn't saved yet.";

const DELETE_TICK: &str = "I understand this can't be undone";

/// Accounts on the desktop when the PC client's users folder isn't there.
const NO_PC_CLIENT: &str = "No PC client found on this computer. Choose its folder under Game folder in Settings, or use Open folder… there to edit a folder of game files.";

/// At the top of Accounts when `su` is missing, refused or fails (Android).
const NO_ROOT_NOTE: &str = "No root access. The game keeps these files in its private app storage, so this app needs root (Magisk or KernelSU), and it must be allowed in your root manager.";

/// A card's "Last backup 17 Dec 21:40" for its newest backup set, made `at` (by a save, a
/// copy, a restore or Back up now: R3-UI-2), in zone `tz` (`when_stamp`: the year too
/// when it isn't this year's, as of `now`).
fn last_backup<Tz: chrono::TimeZone>(at: chrono::DateTime<chrono::Utc>, now: chrono::DateTime<chrono::Utc>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    format!("Last backup {}", crate::controller::when_stamp(at, now, tz, false))
}

/// What a tap on an account card asks for.
#[derive(Debug, Clone, Copy)]
enum CardTap {
    /// The card: open the account.
    Open,
    /// An entry of its ⋯ menu.
    More(More),
}

/// The entries of a card's ⋯ menu.
#[derive(Debug, Clone, Copy)]
enum More {
    Copy,
    BackUp,
    Backups,
    Remove,
    Delete,
}

/// A [`widgets::button`], enabled only if `enabled`: whether it was clicked.
/// Opens `a` live, as its card's tap does: already open, nothing to do (true: show it);
/// else read through the controller, which asks first about unsaved edits.
pub(crate) fn open_account(ctl: &mut Controller, ws: &Option<Workspace>, a: AccountId) -> bool {
    // Already open live (edited or not): nothing to read again, nothing to ask.
    if Controller::live_for(ws, &a) {
        return true;
    }
    if let Some(l) = ctl.sync_layout() {
        ctl.request_open(ws, SaveTarget::Game(a), l);
    }
    false
}

/// "Back to the live game", for a session that is not the game's own files: a copy's
/// account is opened live when its game folder is here (as its card's tap does, asking
/// first about unsaved changes); else the session closes (asking first too).
pub(crate) fn back_to_live(ctl: &mut Controller, ws: &Option<Workspace>) {
    match ctl.copy_of(ws).filter(|a| ctl.accounts.found.contains(a)) {
        Some(a) => {
            open_account(ctl, ws, a);
        }
        None => ctl.request_close(ws),
    }
}

/// The accounts whose card a tap opens (a game folder here), listed as on the Accounts
/// screen, but the one open live.
pub(crate) fn openable(ctl: &Controller, ws: &Option<Workspace>) -> Vec<AccountId> {
    ctl.accounts.listed().into_iter().filter(|a| ctl.accounts.found.contains(a) && !Controller::live_for(ws, a)).collect()
}

pub(crate) fn button_if(ui: &mut egui::Ui, enabled: bool, text: &str) -> bool {
    ui.add_enabled(enabled, |ui: &mut egui::Ui| widgets::button(ui, text)).clicked()
}

/// [`button_if`] with a fuller accessible name than its text.
fn named_button_if(ui: &mut egui::Ui, enabled: bool, text: &str, name: &str) -> bool {
    ui.add_enabled(enabled, |ui: &mut egui::Ui| widgets::button_named(ui, text, name)).clicked()
}

/// The mark on the card of the account whose copy in `current/` is open.
const COPY_OPEN: &str = "copy open";

/// Space between sections.
const GAP: f32 = theme::SPACE_S;

/// The widest the cards' column gets beside the details (Expanded).
const CARDS_W: f32 = 560.0;

/// The Accounts home. It keeps nothing of its own: the accounts, the jobs and the
/// dialogs' contents are the controller's.
#[derive(Default)]
pub struct AccountsScreen;

impl AccountsScreen {
    /// The Accounts home: the list (see [`Self::list`]) in one readable column; at
    /// Expanded, beside it, the open account's details. `edit` when the open account's own
    /// card was tapped (the app then shows its swaps; nothing is opened again).
    pub fn ui(&mut self, ui: &mut egui::Ui, room: &Room, ctl: &mut Controller, ws: &mut Option<Workspace>) -> Outcome {
        let idle = ctl.idle();
        let mut out = Outcome::default();
        let scroll = || egui::ScrollArea::vertical().auto_shrink([false, false]);
        if !room.size.expanded() {
            scroll().show(ui, |ui| layout::readable(ui, layout::READABLE_W, |ui| self.list(ui, ctl, ws, idle, &mut out)));
            return out;
        }
        layout::readable(ui, layout::TWO_COLUMN_W, |ui| {
            let cards = egui::Frame::new().inner_margin(egui::Margin { right: theme::SPACE_M as i8, ..Default::default() });
            egui::Panel::left("accounts-cards").exact_size(CARDS_W).resizable(false).frame(cards).show(ui, |ui| {
                scroll().show(ui, |ui| self.list(ui, ctl, ws, idle, &mut out));
            });
            let details = egui::Frame::new().inner_margin(egui::Margin { left: theme::SPACE_M as i8, ..Default::default() });
            egui::CentralPanel::default().frame(details).show(ui, |ui| {
                scroll().show(ui, |ui| self.details(ui, ctl, ws, idle));
            });
        });
        out
    }

    /// The list: the no-root note, a card per account, Refresh (not without root), and the removed accounts,
    /// folded.
    fn list(&mut self, ui: &mut egui::Ui, ctl: &mut Controller, ws: &mut Option<Workspace>, idle: bool, out: &mut Outcome) {
        error_line(ui, ctl);
        // Only the phone needs root; the desktop never says it is missing.
        if ctl.phone() && ctl.accounts.no_root {
            if widgets::danger_note(ui, NO_ROOT_NOTE, "Check again", idle) {
                ctl.check_root_again();
            }
            ui.add_space(GAP);
        }
        // A failed read isn't "no accounts": some may be missing below.
        for problem in &ctl.accounts.problems {
            ui.label(RichText::new(problem).color(FAIL));
        }
        if let Some(note) = ctl.reopen_note() {
            widgets::muted(ui, note);
            ui.add_space(GAP);
        }
        self.cards(ui, ctl, ws, idle, out);
        ui.add_space(GAP);
        // Without root nothing can be read: the note's "Check again" is the one way on.
        if !(ctl.phone() && ctl.accounts.no_root) && button_if(ui, idle, "Refresh") {
            ctl.refresh_accounts();
        }
        self.removed_section(ui, ctl, ws, idle);
    }

    /// The open account's details (Expanded, beside the cards): its short name (the full
    /// one is the chip's), where it is, its status lines and its unsaved changes per area,
    /// then the card's ⋯ actions that act on it as a whole: "Copy settings to accounts…",
    /// "Back up now" and "Backups…" (Remove and Delete stay in ⋯). With nothing open, says
    /// so and how to open one (click a card on the desktop, tap one on the phone); with a
    /// copy or a folder open, says so, with "Back to the live game".
    fn details(&mut self, ui: &mut egui::Ui, ctl: &mut Controller, ws: &Option<Workspace>, idle: bool) {
        let Some(a) = ctl.accounts.listed().into_iter().find(|a| Controller::live_for(ws, a)) else {
            let chip = ctl.open_chip(ws);
            if ws.is_none() || chip.live {
                ui.label(RichText::new("No account open.").color(theme::TEXT));
                let how = format!("{} an account to edit it.", widgets::tap_word());
                widgets::muted(ui, how);
                return;
            }
            ui.label(RichText::new(format!("Open: {} (not the live game).", chip.name)).color(theme::TEXT));
            ui.add_space(GAP);
            if button_if(ui, idle, crate::ui::session_bar::BACK_TO_LIVE) {
                back_to_live(ctl, ws);
            }
            return;
        };
        let found = ctl.accounts.found.contains(&a);
        ui.label(RichText::new(ctl.accounts.short(&a)).color(theme::HEADING));
        widgets::muted(ui, place_label(a.place));
        if let Some((line, color)) = self.card_status(ctl, &a, true, found) {
            ui.label(RichText::new(line).color(color));
        }
        if let Some(&at) = ctl.accounts.last_backup.get(&a) {
            widgets::muted(ui, last_backup(at, chrono::Utc::now(), &chrono::Local));
        }
        for (area, n) in ws.as_ref().map(|w| w.session.changes_by_area()).unwrap_or_default() {
            ui.label(RichText::new(format!("{}: {n}", area.label())).color(theme::TEXT));
        }
        ui.add_space(GAP);
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            // The ⋯ entries, named as there: the same actions.
            for (m, entry) in self.more_entries(found, copy_source(ctl, &a), ctl.accounts.backups.contains(&a)) {
                if matches!(m, More::Remove | More::Delete) {
                    continue;
                }
                if button_if(ui, idle, &entry.verb) {
                    picked = Some(m);
                }
            }
        });
        if let Some(m) = picked {
            self.more(ctl, ws, a, m);
        }
    }

    /// The dialogs of Accounts and Settings: the app draws them on every screen.
    pub fn dialogs(&mut self, ctx: &egui::Context, ctl: &mut Controller, ws: &Option<Workspace>) {
        self.copy_dialog(ctx, ctl);
        self.delete_dialog(ctx, ctl, ws);
        self.retention_dialog(ctx, ctl);
    }

    /// One card per listed account (by place, so the phone's two profiles each together),
    /// or why there are none. A tapped card opens its account live (the app then shows
    /// its swaps); its ⋯ holds the rarer actions. `out.edit` when the open account's own
    /// card was tapped: it is already open, so only the screen changes. On the desktop
    /// without the PC client it says so and points to "Open folder…" in Settings.
    fn cards(&mut self, ui: &mut egui::Ui, ctl: &mut Controller, ws: &mut Option<Workspace>, idle: bool, out: &mut Outcome) {
        let all = ctl.accounts.listed();
        if all.is_empty() {
            // The no-root note above already says why none are found.
            if ctl.phone() && ctl.accounts.no_root {
                return;
            }
            let text = if !ctl.accounts.read {
                "Reading accounts…"
            } else if !ctl.accounts.removed_found.is_empty() {
                // This side has accounts, every one removed.
                "All accounts are removed (see Removed accounts)."
            } else if !ctl.phone() && !ctl.accounts.pc_client {
                widgets::muted(ui, NO_PC_CLIENT);
                out.settings |= widgets::button(ui, "Open Settings").clicked();
                return;
            } else {
                "No accounts found yet: log in to the game once, then Refresh."
            };
            widgets::muted(ui, text);
            return;
        }
        let mut tap = None;
        for (i, a) in all.into_iter().enumerate() {
            if i > 0 {
                ui.add_space(GAP);
            }
            if let Some(t) = self.card(ui, ctl, ws, &a, idle) {
                tap = Some((a, t));
            }
        }
        match tap {
            Some((a, CardTap::Open)) => out.edit |= open_account(ctl, ws, a),
            Some((a, CardTap::More(m))) => self.more(ctl, ws, a, m),
            None => {}
        }
    }

    /// Does `m` (a ⋯ entry, or its button in the details) for `a`.
    fn more(&mut self, ctl: &mut Controller, ws: &Option<Workspace>, a: AccountId, m: More) {
        match m {
            More::Copy => ctl.open_copy(a),
            More::BackUp => ctl.back_up_now(a, false),
            More::Backups => ctl.ask_backups(a),
            // Asks nothing (it can be put back): refused only with unsaved edits.
            More::Remove => ctl.start_removal(ws, a, true, None),
            More::Delete => ctl.ask_delete(ws, a),
        }
    }

    /// `a`'s card: its name, where it is, "editing" (and a gold edge) when it is open
    /// ("copy open", muted, when its copy in `current/` is), and
    /// a status line when one is due; ⋯ at the right end. Only an account with its game
    /// folder here can be tapped (opened).
    fn card(&self, ui: &mut egui::Ui, ctl: &Controller, ws: &Option<Workspace>, a: &AccountId, idle: bool) -> Option<CardTap> {
        let label = ctl.accounts.label(a);
        let open = Controller::live_for(ws, a);
        // Its copy in `current/` is open: marked, but not as the account being edited.
        let copy_open = !open && ctl.copy_of(ws).as_ref() == Some(a);
        let found = ctl.accounts.found.contains(a);
        let status = self.card_status(ctl, a, open, found);
        let saved = ctl.accounts.last_backup.get(a).map(|&at| last_backup(at, chrono::Utc::now(), &chrono::Local));
        let more = self.more_entries(found, copy_source(ctl, a), ctl.accounts.backups.contains(a));
        let mut picked = None;
        let builder = egui::UiBuilder::new().id_salt(("account-card", a.key())).sense(if found { egui::Sense::click() } else { egui::Sense::hover() });
        let card = ui.scope_builder(builder, |ui| {
            let edge = if open { theme::GOLD } else { theme::BORDER };
            egui::Frame::new()
                .fill(theme::PANEL)
                .stroke(egui::Stroke::new(1.0, edge))
                .corner_radius(theme::RADIUS)
                .inner_margin(egui::Margin::symmetric(theme::SPACE_M as i8, theme::SPACE_S as i8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // Text never takes a tap: the card under it does.
                    let text = |ui: &mut egui::Ui, t: RichText| ui.add(egui::Label::new(t).selectable(false).truncate());
                    let changes = if open { ws.as_ref().map_or(0, |w| w.session.changes()) } else { 0 };
                    // "editing" and the change pill (the open card's): after the name and place
                    // when they all fit, else on a row of their own under them, so the name is
                    // never cut for them (a phone).
                    // Shown as "• n changes  editing", in a row's own direction.
                    let (mark, mark_ink) = if open { ("editing", theme::GOLD_INK) } else { (COPY_OPEN, theme::MUTED) };
                    let marked = open || copy_open;
                    let marks = |ui: &mut egui::Ui, rtl: bool| {
                        let editing = |ui: &mut egui::Ui| text(ui, RichText::new(mark).color(mark_ink));
                        if rtl {
                            editing(ui);
                        }
                        // The same pill as the session bar's, as a marker: the tap is the card's.
                        if changes > 0 {
                            let pill = ui.add(crate::ui::session_bar::unsaved_pill(true, changes, widgets::min_touch()).sense(egui::Sense::hover()));
                            // Not a second "• n changes" button: the bar's is the one to tap.
                            pill.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("Unsaved: {}", crate::ui::session_bar::change_words(changes))));
                        }
                        if !rtl {
                            editing(ui);
                        }
                    };
                    let name = ctl.accounts.short(a);
                    let place = place_label(a.place);
                    let marks_inline = marked && {
                        let font = egui::TextStyle::Body.resolve(ui.style());
                        let w = |t: &str| ui.painter().layout_no_wrap(t.to_owned(), font.clone(), theme::TEXT).size().x;
                        let gap = ui.spacing().item_spacing.x;
                        let pill = if changes > 0 { w(&crate::ui::session_bar::change_count(changes)) + 2.0 * ui.spacing().button_padding.x + gap } else { 0.0 };
                        let need = w(&name) + w(place) + w(mark) + pill + widgets::min_touch() + 3.0 * gap;
                        need <= ui.available_width()
                    };
                    let row = egui::vec2(ui.available_width(), widgets::min_touch());
                    ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let more_name = format!("More for {label}");
                        let b = ui.add_enabled(idle, |ui: &mut egui::Ui| widgets::more_button(ui, &more_name));
                        let entries = || more.iter().map(|(_, e)| e.clone()).collect();
                        // Headed by the account it acts on: it is no game object.
                        picked = widgets::more_menu(&b, Some(&label), entries).map(|i| more[i].0);
                        widgets::shortcut_tip(b, &more_name, "");
                        if marks_inline {
                            marks(ui, true);
                        }
                        text(ui, RichText::new(place).color(theme::MUTED));
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            text(ui, RichText::new(name).color(theme::HEADING));
                        });
                    });
                    if marked && !marks_inline {
                        ui.horizontal(|ui| marks(ui, false));
                    }
                    if let Some((line, color)) = status {
                        ui.add(egui::Label::new(RichText::new(line).color(color)).selectable(false).wrap());
                    }
                    if let Some(line) = saved {
                        ui.add(egui::Label::new(RichText::new(line).small().color(theme::MUTED)).selectable(false).wrap());
                    }
                });
        });
        let card = card.response;
        if found {
            card.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, idle, format!("Open {label}")));
        }
        if let Some(m) = picked {
            return Some(CardTap::More(m));
        }
        (found && idle && card.clicked()).then_some(CardTap::Open)
    }

    /// The ⋯ entries of `a`'s card, with what each does: Copy settings for an account with
    /// its game folder here or a copy to copy from (`has_copy`, see [`copy_source`]; Task
    /// 8: the phone's copy on the desktop is copied to the PC's accounts); Back up now only with its game folder here; Backups only
    /// when it has some; Delete last, in red.
    /// Those that open a dialog end in "…" (Copy, Backups, Delete), in the menu as on
    /// the details' buttons.
    fn more_entries(&self, found: bool, has_copy: bool, has_backups: bool) -> Vec<(More, widgets::MenuEntry)> {
        let mut v = Vec::new();
        if found || has_copy {
            v.push((More::Copy, widgets::MenuEntry::new("Copy settings to accounts\u{2026}", None)));
        }
        if found {
            v.push((More::BackUp, widgets::MenuEntry::new("Back up now", None)));
        }
        if has_backups {
            v.push((More::Backups, widgets::MenuEntry::new("Backups\u{2026}", None)));
        }
        v.push((More::Remove, widgets::MenuEntry::new("Remove from list", None)));
        v.push((More::Delete, widgets::MenuEntry::danger("Delete\u{2026}")));
        v
    }

    /// The line under a card's name, if one is due: no game folder here, the game running
    /// (on the open account's card: saving would be refused), files that couldn't be
    /// checked, or missing ones (not entryswapsalt.dat, which only an account with
    /// Shift-click swaps has).
    fn card_status(&self, ctl: &Controller, a: &AccountId, open: bool, found: bool) -> Option<(String, egui::Color32)> {
        if !found {
            let text = if ctl.accounts.backups_only(a) { "Backups only" } else { "Not found in the game on this device" };
            return Some((text.into(), theme::MUTED));
        }
        if open && ctl.accounts.game_running {
            return Some(("Game running: close it to save".into(), theme::WARNING));
        }
        let rows: Vec<&StatusRow> = ctl.accounts.status.iter().filter(|r| r.account == *a).collect();
        if rows.iter().any(|r| r.info.is_err()) {
            return Some(("Files unreadable".into(), FAIL));
        }
        // An account that never set a Shift-click swap has no entryswapsalt.dat: normal,
        // not said. The files the game always writes are.
        let missing: Vec<&str> = rows.iter().filter(|r| matches!(r.info, Ok(None)) && r.kind != FileKind::EntrySwapsAlt).map(|r| r.kind.file_name()).collect();
        (!missing.is_empty()).then(|| (format!("Missing {}", missing.join(", ")), theme::MUTED))
    }

    /// "Removed accounts (N)", folded, at the bottom: each removed account by name with
    /// "Bring back" and "Delete…". Absent when none are removed.
    fn removed_section(&mut self, ui: &mut egui::Ui, ctl: &mut Controller, ws: &Option<Workspace>, idle: bool) {
        if ctl.accounts.removed.is_empty() {
            return;
        }
        ui.add_space(GAP);
        let (mut back, mut delete) = (None, None);
        let title = format!("Removed accounts ({})", ctl.accounts.removed.len());
        widgets::panel(ui, None, |ui| {
            widgets::collapsible(ui, "sync-removed", &title, false, |ui| {
                for a in &ctl.accounts.removed {
                    let label = ctl.accounts.label(a);
                    ui.add_space(theme::SPACE_XS);
                    ui.label(RichText::new(&label).color(theme::TEXT));
                    ui.horizontal_wrapped(|ui| {
                        if named_button_if(ui, idle, "Bring back", &format!("Bring back {label}")) {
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
            ctl.start_removal(ws, a, false, None);
        } else if let Some(a) = delete {
            ctl.ask_delete(ws, a);
        }
    }
}

/// Why the last button did nothing, if it didn't (on Accounts and Settings alike).
pub(crate) fn error_line(ui: &mut egui::Ui, ctl: &Controller) {
    if let Some(e) = ctl.error() {
        ui.label(RichText::new(e).color(FAIL));
        ui.add_space(GAP);
    }
}

/// Whether `a`'s copy can be copied from: it has one, and this device has accounts to copy
/// it to (final review M-4).
fn copy_source(ctl: &Controller, a: &AccountId) -> bool {
    ctl.accounts.copies.contains(a) && !ctl.accounts.found.is_empty()
}

#[cfg(test)]
mod last_backup_tests {
    use super::last_backup;
    use chrono::{FixedOffset, TimeZone, Utc};

    /// The day and the time, today's too, in the zone (the one form every time takes).
    #[test]
    fn last_backup_says_the_day_and_the_time() {
        let cet = FixedOffset::east_opt(3600).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 12, 16, 22, 30, 0).unwrap();
        assert_eq!(last_backup(Utc.with_ymd_and_hms(2026, 12, 16, 20, 40, 0).unwrap(), now, &cet), "Last backup 16 Dec 21:40");
        assert_eq!(last_backup(Utc.with_ymd_and_hms(2026, 12, 12, 20, 40, 0).unwrap(), now, &cet), "Last backup 12 Dec 21:40");
        // In the zone, not in UTC: 23:30 UTC on the 16th is the 17th's 00:30 there.
        assert_eq!(last_backup(Utc.with_ymd_and_hms(2026, 12, 16, 23, 30, 0).unwrap(), now, &cet), "Last backup 17 Dec 00:30");
    }

    /// A save in another year says the year (U12).
    #[test]
    fn last_backup_shows_the_year_when_not_this_year() {
        let cet = FixedOffset::east_opt(3600).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 12, 17, 12, 0, 0).unwrap();
        assert_eq!(last_backup(Utc.with_ymd_and_hms(2025, 12, 12, 20, 40, 0).unwrap(), now, &cet), "Last backup 12 Dec 2025 21:40");
        // The year in the zone: 23:30 UTC on 31 Dec 2025 is already 2026 there.
        let new_year = Utc.with_ymd_and_hms(2025, 12, 31, 23, 30, 0).unwrap();
        assert_eq!(last_backup(new_year, now, &cet), "Last backup 1 Jan 00:30");
    }
}
