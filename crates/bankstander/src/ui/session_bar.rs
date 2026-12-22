//! The session bar under the screen tabs (the open account, Undo, its change count and
//! Save), the change sheet behind the count, the job strip and toasts.

use std::sync::Arc;

use eframe::egui::accesskit::Live;
use eframe::egui::{self, pos2, vec2, Align, Align2, Frame, Galley, Id, Margin, RichText, Stroke};

pub(crate) use crate::controller::ChipLabel;
use crate::controller::{Toast, ToastAction, ToastKind};
use crate::session::Area;
use crate::ui::layout::Room;
use crate::ui::{theme, widgets};

/// What a tap on the session bar asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarTap {
    /// The account chip with nothing open: go to the accounts.
    Account,
    /// The account chip's menu: open [`Bar::others`]`[i]`.
    Switch(usize),
    /// The account chip's menu, for a session that is not the game's own files: back to
    /// them (the copy's account, or nothing open after a plain folder).
    BackToLive,
    /// The change count: open the change sheet.
    Changes,
    Save,
    Undo,
}

/// What the bar shows.
pub(crate) struct Bar<'a> {
    /// The open account.
    pub account: &'a ChipLabel,
    /// An account is open: the chip opens the account menu (else it goes to the accounts).
    pub open: bool,
    /// The other accounts the menu offers to open, as described.
    pub others: &'a [String],
    /// Edits not saved yet.
    pub changes: usize,
    /// Why Save is disabled, if it is.
    pub blocker: Option<&'a str>,
    /// There is an edit to undo: Undo shows.
    pub undo: bool,
    /// A job runs: Undo is disabled, as Save is.
    pub busy: bool,
    /// The chip's menu may offer "Back to the live game" (for a session that is not the
    /// game's own files): only while nothing runs, as it offers [`Bar::others`].
    pub back: bool,
}

/// Whether `name` is a [`change_count`] (the pill's accessible name).
#[cfg(test)]
pub(crate) fn is_change_count(name: &str) -> bool {
    name.strip_prefix("• ").and_then(|w| w.split_once(' ')).and_then(|(n, _)| n.parse::<usize>().ok()).is_some_and(|n| change_count(n) == name)
}

/// "• 1 change", "• 3 changes".
pub(crate) fn change_count(n: usize) -> String {
    format!("• {}", change_words(n))
}

/// "1 change", "3 changes".
pub(crate) fn change_words(n: usize) -> String {
    format!("{n} change{}", if n == 1 { "" } else { "s" })
}

/// The one unsaved-changes look: "• n changes" in amber on [`theme::UNSAVED_FILL`], a pill
/// at least `h` tall (disabled: the disabled fill, a half-strength edge, the disabled
/// ink). The
/// session bar taps it; the open account's card shows it as a marker (`Sense::hover`, read out as "Unsaved: n changes").
pub(crate) fn unsaved_pill(enabled: bool, n: usize, h: f32) -> egui::Button<'static> {
    let (ink, fill, edge) = if enabled {
        (theme::WARNING, theme::UNSAVED_FILL, theme::WARNING)
    } else {
        (theme::DISABLED_INK, theme::DISABLED_FILL, theme::WARNING.gamma_multiply(0.5))
    };
    egui::Button::new(RichText::new(change_count(n)).color(ink))
        .fill(fill)
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(h / 2.0)
        .min_size(vec2(0.0, h))
}

/// The chip menu's first entry for a session that is not the game's own files, and the
/// Accounts details' button for it.
pub(crate) const BACK_TO_LIVE: &str = "Back to the live game";

/// What follows the account on the chip.
const ARROW: &str = " ⏷";

/// The session bar's unsaved pill: the [`unsaved_pill`] look, painted [`theme::CONTROL_S`]
/// tall in a touch-sized slot, read out as [`change_count`].
pub(crate) fn changes_pill(ui: &mut egui::Ui, n: usize) -> egui::Response {
    let enabled = ui.is_enabled();
    let (ink, fill, edge) = if enabled {
        (theme::WARNING, theme::UNSAVED_FILL, theme::WARNING)
    } else {
        (theme::DISABLED_INK, theme::DISABLED_FILL, theme::WARNING.gamma_multiply(0.5))
    };
    let name = change_count(n);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let g = ui.painter().layout_no_wrap(name.clone(), font, ink);
    let size = vec2(g.size().x + 2.0 * theme::SPACE_M, widgets::painted_h(theme::CONTROL_S, g.size().y));
    let (rect, resp) = widgets::touch_slot(ui, size, egui::Sense::click());
    widgets::note_painted(ui, &name, rect);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &name));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(rect, rect.height() / 2.0, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
        p.galley(rect.center() - g.size() / 2.0, g, ink);
        widgets::focus_ring_rounded(ui, &resp, rect, (rect.height() / 2.0) as u8);
    }
    resp
}

/// The account chip's two lines, laid out: the account (or what else is open) and its
/// arrow, and under them line 2: the profile, after the account a copy is of, and "not the
/// live game" for a session that is not the game's own files, in the warning colour (none
/// with nothing open).
struct ChipText {
    name: Arc<Galley>,
    place: Option<Arc<Galley>>,
}

impl ChipText {
    /// Laid out in `room` points for the whole chip, in the inks of an `enabled` chip. Line
    /// 2 is laid out first, and its width is kept for line 1 (the name may be as wide as
    /// it): a live session's profile is never cut; on a copy's or a folder's line 2 the
    /// copy's account is cut first, then the profile, and "not the live game" only when
    /// nothing else is left (see [`fit_line2`]). Then the name is cut, with "…": the arrow
    /// says the chip opens something, so it stays. No `arrow` (nothing is open: the chip
    /// goes to Accounts, it opens no menu), none.
    fn new(ui: &egui::Ui, label: &ChipLabel, enabled: bool, room: f32, arrow: bool) -> ChipText {
        let ink = if enabled { theme::TEXT } else { theme::DISABLED_INK };
        let font = egui::TextStyle::Body.resolve(ui.style());
        let small = egui::TextStyle::Small.resolve(ui.style());
        let inner = room - 2.0 * theme::SPACE_S;
        let place = match label.line2_parts() {
            parts if parts.is_empty() => None,
            parts if label.live => Some(ui.painter().layout_no_wrap(parts.join(SEP), small, ink)),
            parts => Some(fit_line2(ui, &parts, small, if enabled { theme::WARNING } else { ink }, inner)),
        };
        let mark = if arrow { ARROW } else { "" };
        let arrow = egui::text::TextFormat::simple(font.clone(), ink);
        let arrow_w = ui.painter().layout_no_wrap(mark.to_owned(), font.clone(), ink).size().x;
        let reserved = place.as_ref().map_or(0.0, |g| g.size().x);
        let name_room = inner.max(reserved) - arrow_w;
        let (name, _) = widgets::one_row(ui, egui::text::LayoutJob::simple_singleline(label.name.clone(), font, ink), name_room.max(0.0));
        let mut job = (*name.job).clone();
        job.wrap = egui::text::TextWrapping::no_max_width();
        job.append(mark, 0.0, arrow);
        ChipText { name: ui.painter().layout_job(job), place }
    }

    /// The painted box.
    fn size(&self) -> egui::Vec2 {
        let place = self.place.as_ref().map_or(egui::Vec2::ZERO, |g| g.size());
        let name = self.name.size();
        vec2(name.x.max(place.x) + 2.0 * theme::SPACE_S, widgets::painted_h(theme::CONTROL_S, name.y + place.y))
    }
}

/// Between the parts of the chip's line 2.
const SEP: &str = " \u{b7} ";

/// `parts` on one line in `room` points, " · " between them: whole when they fit; else the
/// first is cut with "…", and left out when not even one letter and "…" fit (then the next
/// is cut, and so on); the last is cut only when it is all that is left, and never to less
/// than a letter and "…".
fn fit_line2(ui: &egui::Ui, parts: &[&str], font: egui::FontId, ink: egui::Color32, room: f32) -> Arc<Galley> {
    let layout = |t: String| ui.painter().layout_no_wrap(t, font.clone(), ink);
    for (i, part) in parts.iter().enumerate() {
        let rest: String = parts[i + 1..].iter().map(|p| format!("{SEP}{p}")).collect();
        let rest_w = layout(rest.clone()).size().x;
        let job = egui::text::LayoutJob::simple_singleline((*part).to_owned(), font.clone(), ink);
        let left = (room - rest_w).max(0.0);
        // Cut, it keeps at least a letter, and can come out wider than asked (its "…" is
        // measured apart): cut again by the excess, while that leaves more than a letter.
        let (mut cut, mut ask) = (widgets::one_row(ui, job.clone(), left).0, left);
        while cut.size().x > left && ask > 0.0 {
            ask = (ask - (cut.size().x - left).max(1.0)).max(0.0);
            cut = widgets::one_row(ui, job.clone(), ask).0;
        }
        if cut.size().x <= left || i + 1 == parts.len() {
            let mut job = (*cut.job).clone();
            job.wrap = egui::text::TextWrapping::no_max_width();
            job.append(&rest, 0.0, egui::text::TextFormat::simple(font.clone(), ink));
            return ui.painter().layout_job(job);
        }
    }
    layout(String::new())
}

/// The height of the chip's touch slot, which the bar's row is at least: two lines are
/// taller than a desktop control.
pub(crate) fn chip_slot_h(ui: &egui::Ui, label: &ChipLabel) -> f32 {
    if label.place.is_empty() {
        return widgets::min_touch();
    }
    let row = |style: egui::TextStyle| {
        let font = style.resolve(ui.style());
        ui.fonts_mut(|f| f.row_height(&font))
    };
    widgets::painted_h(theme::CONTROL_S, row(egui::TextStyle::Body) + row(egui::TextStyle::Small)).max(widgets::min_touch())
}

/// The account as unboxed text and (`arrow`: it opens a menu) a down arrow over its
/// profile, in a touch-sized slot (a hover fill, a focus ring). Read out as
/// [`ChipLabel::read_as`].
fn account_chip(ui: &mut egui::Ui, label: &ChipLabel, arrow: bool) -> egui::Response {
    let ink = if ui.is_enabled() { theme::TEXT } else { theme::DISABLED_INK };
    let text = ChipText::new(ui, label, ui.is_enabled(), ui.available_width(), arrow);
    let (rect, resp) = widgets::touch_slot(ui, text.size(), egui::Sense::click());
    // Read by its account and profile, not its arrow.
    let name = label.read_as();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &name));
    if ui.is_rect_visible(rect) {
        if resp.hovered() && ui.is_enabled() {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
        }
        let height = text.name.size().y + text.place.as_ref().map_or(0.0, |g| g.size().y);
        let top = rect.center() - vec2(rect.width() / 2.0 - theme::SPACE_S, height / 2.0);
        let under = top + vec2(0.0, text.name.size().y);
        ui.painter().galley(top, text.name, ink);
        if let Some(place) = text.place {
            ui.painter().galley(under, place, ink);
        }
        widgets::focus_ring(ui, &resp, rect);
    }
    resp
}

/// The width a chip of a session that is not the game's own files needs for both its
/// lines to read whole (only a copy's account may be cut, C8): its name and arrow, and
/// line 2 without that account. `None` for a live chip (it is cut where it is).
fn whole_w(ui: &egui::Ui, label: &ChipLabel) -> Option<f32> {
    if label.live {
        return None;
    }
    let short = ChipLabel { owner: String::new(), ..label.clone() };
    Some(ChipText::new(ui, &short, ui.is_enabled(), f32::INFINITY, true).size().x)
}

/// `[account ⏷ / profile]  [↶]  • n changes  [Save]`: Save at the right end, the chip shortened to
/// the room left. The count shows only when there are changes, Undo only when there is an
/// edit to undo. A copy's or a folder's chip that can't read whole beside them (beside
/// Undo on a phone) has a full-width row of its own under them, cut only when even that
/// is too narrow.
pub(crate) fn bar(ui: &mut egui::Ui, b: &Bar) -> Option<BarTap> {
    let mut tap = None;
    let gap = ui.spacing().item_spacing.x;
    let whole = whole_w(ui, b.account);
    let mut own_row = false;
    ui.vertical(|ui| {
        // The buttons first: the room they leave decides where the chip goes.
        let h = chip_slot_h(ui, b.account);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), h), egui::Layout::right_to_left(Align::Center), |ui| {
            widgets::disabled_look(ui);
            let save = ui.add_enabled(b.blocker.is_none(), |ui: &mut egui::Ui| widgets::primary_button(ui, "Save"));
            let save = match b.blocker {
                Some(why) => save.on_disabled_hover_text(why),
                None => widgets::shortcut_tip(save, "Save", "Ctrl+S"),
            };
            if save.clicked() {
                tap = Some(BarTap::Save);
            }
            if b.changes > 0 && changes_pill(ui, b.changes).clicked() {
                tap = Some(BarTap::Changes);
            }
            if b.undo && ui.add_enabled_ui(!b.busy, |ui| widgets::shortcut_tip(widgets::undo_button(ui, "Undo"), "Undo", "Ctrl+Z")).inner.clicked() {
                tap = Some(BarTap::Undo);
            }
            // What the top bar fits beside its tabs: these buttons, and the chip's slot uncut
            // and at its narrowest (a copy's or a folder's: whole but a copy's account, so the
            // top bar gives it a row of its own rather than cut it).
            let chip_w = |room: f32| ChipText::new(ui, b.account, ui.is_enabled(), room, b.open).size().x.max(widgets::min_touch());
            let least = whole.unwrap_or_else(|| chip_w(0.0));
            crate::ui::layout::note_session_bar(ui.ctx(), ui.min_rect().width(), chip_w(f32::INFINITY), least);
            own_row = whole.is_some_and(|need| ui.available_width() - gap < need);
            if !own_row {
                ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| chip_and_menu(ui, b, &mut tap));
            }
        });
        if own_row {
            let h = chip_slot_h(ui, b.account);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), h), egui::Layout::left_to_right(Align::Center), |ui| {
                widgets::disabled_look(ui);
                chip_and_menu(ui, b, &mut tap);
            });
        }
    });
    tap
}

/// The account chip, and its menu, headed by the open session as the chip reads it (it is
/// no game object, so not "Choose Option"): "Back to the live game" first when the session
/// is not the game's own files, then the other accounts (none but Cancel when there are no
/// others; the Accounts tab lists them all). With nothing open the chip goes to the
/// accounts.
fn chip_and_menu(ui: &mut egui::Ui, b: &Bar, tap: &mut Option<BarTap>) {
    let chip = account_chip(ui, b.account, b.open);
    if !b.open {
        if chip.clicked() {
            *tap = Some(BarTap::Account);
        }
        return;
    }
    let back = usize::from(b.back && !b.account.live);
    let entries = || {
        let mut v = Vec::new();
        if back == 1 {
            v.push(widgets::MenuEntry::new(BACK_TO_LIVE, None));
        }
        v.extend(b.others.iter().map(|o| widgets::MenuEntry::new(o, None)));
        v
    };
    match widgets::dropdown_menu(&chip, Some(&b.account.read_as()), entries) {
        Some(0) if back == 1 => *tap = Some(BarTap::BackToLive),
        Some(i) => *tap = Some(BarTap::Switch(i - back)),
        None => {}
    }
}

/// What Swaps, Bank and Ground items show with no account open: one line and "Choose
/// account". Whether that was pressed (the app then shows Accounts).
pub(crate) fn no_account(ui: &mut egui::Ui) -> bool {
    ui.label(RichText::new("No account open").color(theme::MUTED));
    ui.add_space(theme::SPACE_S);
    widgets::primary_button(ui, "Choose account").clicked()
}

/// What was tapped in the change sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SheetTap {
    Save,
    /// Discard the changes: the sheet was the confirmation.
    Discard,
    /// An area's line: show its screen.
    Go(Area),
    Close,
}

/// An area's line in the change sheet: "Bank tags: 2 changes (farming, pvm)".
pub(crate) fn sheet_line(area: Area, n: usize, names: &[String]) -> String {
    let head = format!("{}: {}", area.label(), change_words(n));
    if names.is_empty() {
        head
    } else {
        format!("{head} ({})", names.join(", "))
    }
}

/// The change sheet, "3 unsaved changes": a line per area naming what changed (see
/// `Session::changes_named_by_area`), each a link to its screen; why Save is off (if it
/// is), in red; then Cancel, a red Discard (with `can_discard`) and Save (with
/// `can_save`) at the right. `None` while open.
pub(crate) fn change_sheet(ctx: &egui::Context, areas: &[(Area, usize, Vec<String>)], blocker: Option<&str>, can_save: bool, can_discard: bool) -> Option<SheetTap> {
    let n: usize = areas.iter().map(|(_, n, _)| n).sum();
    let title = format!("{n} unsaved change{}", if n == 1 { "" } else { "s" });
    let mut go = None;
    let tap = widgets::review_dialog(ctx, "session-changes", &title, ("Discard", can_discard), ("Save", can_save), |ui| {
        for (area, n, names) in areas {
            if widgets::link_row(ui, &sheet_line(*area, *n, names)).clicked() {
                go = Some(*area);
            }
        }
        if let Some(why) = blocker {
            ui.add_space(theme::SPACE_XS);
            ui.label(RichText::new(why).color(theme::DANGER));
        }
    });
    if let Some(a) = go {
        return Some(SheetTap::Go(a));
    }
    tap.map(|t| match t {
        widgets::Reviewed::Main => SheetTap::Save,
        widgets::Reviewed::Red => SheetTap::Discard,
        widgets::Reviewed::Cancel => SheetTap::Close,
    })
}

/// The job strip while a job runs (`room.job`): a spinner and what the job does, on one
/// line (Android adds that a root prompt may need granting), at the bottom of `ui`: above
/// what is already at its bottom. The action bar draws it ([`widgets::action_bar`]); a
/// screen without one draws it itself, first.
pub(crate) fn job_strip(ui: &mut egui::Ui, room: &Room) {
    let Some(label) = &room.job else { return };
    let r = egui::Panel::bottom(Id::new("job-strip"))
        .frame(Frame::new().fill(theme::BAR).inner_margin(Margin::symmetric(theme::SPACE_S as i8, theme::SPACE_S as i8)))
        .resizable(false)
        .show(ui, |ui| {
            widgets::note_chrome(ui);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add(egui::Label::new(RichText::new(label).color(theme::TEXT)).truncate());
                if cfg!(target_os = "android") {
                    widgets::muted(ui, "(grant the root prompt if asked)");
                }
            });
        });
    widgets::claim_bottom(ui.ctx(), r.response.rect.top());
}

/// The strip under the top bar while a file the screen shows is read only (in a version
/// bankstander doesn't know, not accepted): what it says, and "Edit anyway…", which asks
/// again. True when that is tapped.
pub(crate) fn read_only_strip(ui: &mut egui::Ui, text: &str) -> bool {
    let mut again = false;
    egui::Panel::top(Id::new("read-only-strip"))
        .frame(Frame::new().fill(theme::BAR).inner_margin(Margin::symmetric(theme::SPACE_M as i8, theme::SPACE_S as i8)))
        .resizable(false)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(text).color(theme::TEXT));
                again = widgets::button(ui, "Edit anyway…").clicked();
            });
        });
    again
}

/// A toast's own Area: each has its own, so its size is its own and stays put.
fn toast_area(t: &Toast) -> Id {
    Id::new(("toast", t.id))
}

/// What a toast's close button is called to assistive tech.
const CLOSE_NAME: &str = "Dismiss notification";
const FADE: f64 = 0.5;
/// Toasts kept at once (the oldest Ok one goes first, a Failed one only if all are).
const MOST: usize = 3;

struct Shown {
    toast: Toast,
    /// The frame time it was first shown at.
    since: Option<f64>,
    /// Drawn in this run: its Area's state is its own. Before, that state may be an old
    /// run's (ids start at 1 each run, and egui keeps Areas in app.ron).
    drawn: bool,
}

/// The toasts shown over every screen, newest at the bottom.
#[derive(Default)]
pub(crate) struct Toasts {
    shown: Vec<Shown>,
    /// The time of the last frame [`Toasts::ui`] ran in.
    last: Option<f64>,
    /// The last toast id given.
    ids: u64,
}

impl Toasts {
    /// Shows `t`; a snack replaces an older one still showing (its Undo would undo the
    /// newer edit). Returns its id (see [`Toasts::remove`]).
    pub(crate) fn push(&mut self, mut t: Toast) -> u64 {
        debug_assert!(t.actions.len() <= 2, "a toast has at most two actions");
        self.ids += 1;
        t.id = self.ids;
        if t.is_snack() {
            self.shown.retain(|s| !s.toast.is_snack());
        }
        // A read-only toast again (a second tap on a read-only control) replaces the first.
        if t.actions.iter().any(|(_, a)| matches!(a, ToastAction::EditAnyway(_))) {
            self.shown.retain(|s| s.toast.text != t.text);
        }
        self.shown.push(Shown { toast: t, since: None, drawn: false });
        if self.shown.len() > MOST {
            // A failure stays until dismissed: the oldest Ok toast goes first.
            let i = self.shown.iter().position(|s| s.toast.kind == ToastKind::Ok).unwrap_or(0);
            self.shown.remove(i);
        }
        self.ids
    }

    /// Takes down toast `id`, if it still shows.
    pub(crate) fn remove(&mut self, id: u64) {
        self.shown.retain(|s| s.toast.id != id);
    }

    /// Shows the toasts; the action whose button was pressed (that toast goes). While a
    /// dialog is open (call this after the dialogs) they are not drawn and their time
    /// stands still: they come back as they were when it closes.
    pub(crate) fn ui(&mut self, ctx: &egui::Context) -> Option<ToastAction> {
        let now = ctx.input(|i| i.time);
        let since_last = now - self.last.replace(now).unwrap_or(now);
        if widgets::modal_this_frame(ctx) {
            // A toast not shown yet starts its time when it first is.
            for since in self.shown.iter_mut().filter_map(|s| s.since.as_mut()) {
                *since += since_last;
            }
            return None;
        }
        for s in &mut self.shown {
            s.since.get_or_insert(now);
        }
        let age = |s: &Shown| now - s.since.unwrap_or(now);
        let lasts = |s: &Shown| f64::from(s.toast.lasts);
        self.shown.retain(|s| s.toast.kind != ToastKind::Ok || age(s) < lasts(s));
        // Frames for the fade, and for the end of the wait before it.
        let next = self
            .shown
            .iter()
            .filter(|s| s.toast.kind == ToastKind::Ok)
            .map(|s| (lasts(s) - FADE - age(s)).max(1.0 / 30.0))
            .fold(f64::INFINITY, f64::min);
        if next.is_finite() {
            ctx.request_repaint_after_secs(next as f32);
        }
        if self.shown.is_empty() {
            return None;
        }
        let safe = widgets::safe_rect(ctx);
        let width = widgets::dialog_panel_width(safe.width());
        let mut pressed: Option<(usize, Option<ToastAction>)> = None;
        // Stacked from the bottom, newest first: a gap above the navigation, action bar or
        // job strip, whichever is highest. Each toast is placed by the heights of the newer
        // ones, as each last measured itself, so one going above moves none below it. A
        // toast not drawn yet takes no room, and is measured afresh (unseen) on its first
        // frame, whatever an old run left under its id.
        let mut bottom = widgets::bottom_chrome(ctx) - theme::SPACE_S;
        for (i, s) in self.shown.iter().enumerate().rev() {
            let t = &s.toast;
            let opacity = match t.kind {
                ToastKind::Ok => ((lasts(s) - age(s)) / FADE).clamp(0.0, 1.0) as f32,
                ToastKind::Failed | ToastKind::Info => 1.0,
            };
            let edge = match t.kind {
                ToastKind::Ok => theme::SUCCESS,
                ToastKind::Failed => theme::DANGER,
                ToastKind::Info => theme::GOLD,
            };
            let measured = if s.drawn { ctx.memory(|m| m.area_rect(toast_area(t))) } else { None };
            egui::Area::new(toast_area(t))
                .sizing_pass(!s.drawn)
                .order(egui::Order::Foreground)
                .pivot(Align2::CENTER_BOTTOM)
                .fixed_pos(pos2(safe.center().x, bottom))
                .show(ctx, |ui| {
                    ui.set_width(width);
                    ui.multiply_opacity(opacity);
                    Frame::new()
                        .fill(theme::PANEL)
                        .stroke(Stroke::new(1.0, edge))
                        .corner_radius(theme::RADIUS)
                        .inner_margin(Margin::symmetric(theme::SPACE_M as i8, theme::SPACE_S as i8))
                        .shadow(ctx.global_style().visuals.window_shadow)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            // The text and buttons on the left; every toast has a close
                            // button at the top right, level with the first line, which
                            // closes it and does nothing else. It takes no room, so a toast
                            // is as high as its text and buttons.
                            let first = ui.cursor().top() + ui.text_style_height(&egui::TextStyle::Body) / 2.0;
                            let right = ui.max_rect().right();
                            let text_w = ui.available_width() - widgets::close_width() - theme::SPACE_S;
                            ui.vertical(|ui| {
                                ui.set_width(text_w);
                                let text = ui.add(egui::Label::new(RichText::new(&t.text).color(theme::TEXT)).wrap());
                                // A live region: a screen reader says it as it shows, the
                                // focus left where it is; a failure at once, the rest when
                                // the reader is idle.
                                let live = if t.kind == ToastKind::Failed { Live::Assertive } else { Live::Polite };
                                ctx.accesskit_node_builder(text.id, |n| n.set_live(live));
                                // No row for no buttons: an empty one still takes a line.
                                if t.actions.is_empty() {
                                    return;
                                }
                                ui.horizontal_wrapped(|ui| {
                                    for (name, action) in &t.actions {
                                        // Undo is read out with what it undoes, apart from the bar's.
                                        let named = match *name {
                                            "Undo" => format!("Undo {}", t.text),
                                            _ => name.to_string(),
                                        };
                                        if widgets::button_named(ui, name, &named).clicked() {
                                            pressed = Some((i, Some(action.clone())));
                                        }
                                    }
                                });
                            });
                            let at = pos2(right - widgets::close_width() / 2.0, first);
                            if widgets::close_button(ui, at, CLOSE_NAME).clicked() {
                                pressed = Some((i, None));
                            }
                        });
                });
            if let Some(r) = measured {
                bottom -= r.height() + theme::SPACE_S;
            }
        }
        for s in &mut self.shown {
            s.drawn = true;
        }
        let (i, action) = pressed?;
        self.shown.remove(i);
        action
    }

    /// Takes down the Failed toasts (they stay until dismissed).
    #[cfg(test)]
    pub(crate) fn remove_failed_for_test(&mut self) {
        self.shown.retain(|s| s.toast.kind != ToastKind::Failed);
    }

    /// Takes down every toast (one could cover what a test taps next).
    #[cfg(test)]
    pub(crate) fn remove_all_for_test(&mut self) {
        self.shown.clear();
    }

    /// The Areas of the toasts shown, oldest first.
    #[cfg(test)]
    pub(crate) fn area_ids_for_test(&self) -> Vec<Id> {
        self.shown.iter().map(|s| toast_area(&s.toast)).collect()
    }

    /// The texts of the toasts kept to show, oldest first: those drawn, those not drawn
    /// yet, and those held while a dialog is open.
    #[cfg(test)]
    pub(crate) fn texts_for_test(&self) -> Vec<String> {
        self.shown.iter().map(|s| s.toast.text.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With nothing open the chip goes to Accounts and opens no menu: no arrow then (ACC-L10).
    #[test]
    fn chip_shows_its_arrow_only_with_a_menu() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx, &crate::fonts::RsFonts::default(), crate::ui::theme::FontChoice::RuneScape);
        let label = ChipLabel::one_line("No account open".into());
        let mut texts = Vec::new();
        let _ = ctx.run_ui(Default::default(), |ui| {
            for arrow in [false, true] {
                texts.push(ChipText::new(ui, &label, true, 400.0, arrow).name.text().to_owned());
            }
        });
        assert_eq!(texts, ["No account open".to_owned(), format!("No account open{ARROW}")]);
    }

    /// The bar's own symbols (the pill's dot, the chip's arrow) are in the sans it is
    /// written in, so neither shows as an empty box.
    #[test]
    fn bar_symbols_have_glyphs() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx, &crate::fonts::RsFonts::default(), crate::ui::theme::FontChoice::RuneScape);
        let _ = ctx.run_ui(Default::default(), |_| {});
        let body = egui::TextStyle::Body.resolve(&ctx.global_style());
        for s in [change_count(2), format!("Test Main{ARROW}")] {
            let missing: String = s.chars().filter(|&c| !ctx.fonts_mut(|f| f.has_glyph(&body, c))).collect();
            assert!(missing.is_empty(), "{s:?}: no glyph for {missing:?}");
        }
    }

    fn toast(text: &str, kind: ToastKind) -> Toast {
        Toast::new(text.into(), kind, Vec::new())
    }

    /// A read-only toast again (a second tap) replaces the first; other toasts with the
    /// same text each stay (two runs that failed alike are two failures).
    #[test]
    fn only_a_read_only_toast_replaces_its_twin() {
        let mut t = Toasts::default();
        t.push(toast("Not saved", ToastKind::Failed));
        t.push(toast("Not saved", ToastKind::Failed));
        assert_eq!(texts(&t), ["Not saved", "Not saved"]);
        let ask = crate::controller::VersionAsk { kind: osrs_sync::FileKind::EntrySwaps, format: crate::versions::Format::Swaps, version: "2".into(), account: "Test Main · Personal".into() };
        let ro = || Toast::new("Read only: entryswaps.dat is version 2.".into(), ToastKind::Ok, vec![("Edit anyway…", ToastAction::EditAnyway(ask.clone()))]);
        t.push(ro());
        t.push(ro());
        assert_eq!(texts(&t), ["Not saved", "Not saved", "Read only: entryswaps.dat is version 2."]);
    }

    fn texts(t: &Toasts) -> Vec<&str> {
        t.shown.iter().map(|s| s.toast.text.as_str()).collect()
    }

    /// Past the most, the oldest Ok toast goes first; a Failed one only when all are Failed.
    #[test]
    fn eviction_keeps_failed_toasts() {
        let mut t = Toasts::default();
        t.push(toast("failed 1", ToastKind::Failed));
        t.push(toast("ok 1", ToastKind::Ok));
        t.push(toast("ok 2", ToastKind::Ok));
        t.push(toast("failed 2", ToastKind::Failed));
        assert_eq!(texts(&t), ["failed 1", "ok 2", "failed 2"], "the oldest Ok toast went");
        t.push(toast("ok 3", ToastKind::Ok));
        assert_eq!(texts(&t), ["failed 1", "failed 2", "ok 3"]);
        t.push(toast("failed 3", ToastKind::Failed));
        t.push(toast("failed 4", ToastKind::Failed));
        assert_eq!(texts(&t), ["failed 2", "failed 3", "failed 4"], "all Failed: the oldest goes");
    }

    /// While a dialog is open the toasts are not drawn and their time stands still: a
    /// 4 s toast shown for 1 s, then under a dialog for 10 s, is back for 3 s more.
    #[test]
    fn toasts_hidden_under_modal() {
        let ctx = egui::Context::default();
        let mut t = Toasts::default();
        let frame = |t: &mut Toasts, time: f64, modal: bool| {
            let raw = egui::RawInput { time: Some(time), ..Default::default() };
            let _ = ctx.run_ui(raw, |ui| {
                if modal {
                    widgets::modal(ui.ctx(), Id::new("toasts-hidden-test"), false, |ui, _| ui.label("A dialog"));
                }
                t.ui(ui.ctx());
            });
            // Drawn this frame (the frame just ended is now the "last").
            let ids = t.area_ids_for_test();
            !ids.is_empty() && ids.iter().all(|&id| ctx.memory(|m| m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Foreground, id))))
        };
        t.push(toast("Saved", ToastKind::Ok));
        assert!(frame(&mut t, 0.0, false), "shown");
        frame(&mut t, 1.0, false);
        for s in 2..=11 {
            assert!(!frame(&mut t, s as f64, true), "hidden under the dialog at {s} s");
        }
        t.push(toast("Pushed under it", ToastKind::Ok));
        frame(&mut t, 12.0, true);
        assert!(frame(&mut t, 13.0, false), "back once it closed");
        assert_eq!(texts(&t), ["Saved", "Pushed under it"], "neither ran out under the dialog");
        frame(&mut t, 15.5, false);
        assert_eq!(texts(&t), ["Pushed under it"], "the first ran out 3 s after it came back");
        frame(&mut t, 16.9, false);
        assert_eq!(texts(&t), ["Pushed under it"], "the second's 4 s began when it was first drawn");
        frame(&mut t, 17.1, false);
        assert!(texts(&t).is_empty());
    }

    /// The newest toast is at the bottom, a gap above the bottom chrome; a new one moves
    /// the older ones up by its height (and the gap), never down, and leaves them as they
    /// are otherwise. On its first frame it is measured, unseen.
    #[test]
    fn a_new_toast_pushes_older_ones_up_only() {
        let ctx = egui::Context::default();
        let mut t = Toasts::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(412.0, 915.0));
        let mut time = 0.0;
        let mut frame = |t: &mut Toasts| {
            time += 0.1;
            let raw = egui::RawInput { time: Some(time), screen_rect: Some(screen), ..Default::default() };
            let _ = ctx.run_ui(raw, |ui| {
                t.ui(ui.ctx());
            });
        };
        let rect = |id: Id| ctx.memory(|m| m.area_rect(id)).expect("measured");
        let shown = |id: Id| ctx.memory(|m| m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Foreground, id)));
        let base = screen.bottom() - theme::SPACE_S;
        t.push(toast("Older", ToastKind::Ok));
        for _ in 0..3 {
            frame(&mut t);
        }
        let a = t.area_ids_for_test()[0];
        let before = rect(a);
        assert!((before.bottom() - base).abs() < 0.5, "alone, at the bottom: {before:?}");
        t.push(Toast::new("Newer, and with a longer text that wraps onto a second line at this width".into(), ToastKind::Failed, Vec::new()));
        let b = t.area_ids_for_test()[1];
        let mut last = before;
        for f in 0..4 {
            frame(&mut t);
            let now = rect(a);
            assert!(now.top() <= last.top() + 0.01, "frame {f}: the older one moved down: {last:?} → {now:?}");
            assert_eq!((now.width(), now.height(), now.center().x), (before.width(), before.height(), before.center().x), "frame {f}: only moved");
            if shown(b) {
                assert!(rect(b).bottom() <= base + 0.5, "frame {f}: the new one never below the base: {:?}", rect(b));
            }
            last = now;
        }
        let newer = rect(b);
        assert!((newer.bottom() - base).abs() < 0.5, "the newest at the bottom: {newer:?}");
        assert!(shown(b), "and shown");
        let moved = before.top() - rect(a).top();
        assert!((moved - (newer.height() + theme::SPACE_S)).abs() < 0.5, "moved up by its height and the gap: {moved} vs {}", newer.height());
    }

    /// Toast ids start again at 1 each run, and egui keeps each Area's state across runs
    /// (in app.ron): a toast whose id an old run's toast had is measured afresh, unseen on
    /// its first frame, and the older toasts are never placed by the old run's height.
    #[test]
    fn a_toast_ignores_an_old_runs_area_of_its_id() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx, &crate::fonts::RsFonts::default(), crate::ui::theme::FontChoice::RuneScape);
        let _ = ctx.run_ui(Default::default(), |_| {});
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(412.0, 915.0));
        let mut time = 0.0;
        // A frame; whether `text` was painted in it.
        let mut frame = |t: &mut Toasts, text: &str| {
            time += 0.1;
            let raw = egui::RawInput { time: Some(time), screen_rect: Some(screen), ..Default::default() };
            let out = ctx.run_ui(raw, |ui| {
                t.ui(ui.ctx());
            });
            fn walk(s: &egui::Shape, text: &str) -> bool {
                match s {
                    egui::Shape::Text(t) => t.galley.text() == text,
                    egui::Shape::Vec(v) => v.iter().any(|s| walk(s, text)),
                    _ => false,
                }
            }
            out.shapes.iter().any(|c| walk(&c.shape, text))
        };
        let rect = |id: Id| ctx.memory(|m| m.area_rect(id)).expect("measured");
        // The last run: a short toast, then a tall one (ids 1 and 2).
        let mut old = Toasts::default();
        old.push(toast("Short", ToastKind::Failed));
        old.push(toast("A long text that wraps onto many lines at this width, and then onto more lines, and more, and more again", ToastKind::Failed));
        for _ in 0..3 {
            frame(&mut old, "");
        }
        let tall = rect(old.area_ids_for_test()[1]).height();
        // This run: the same ids again.
        let mut t = Toasts::default();
        t.push(toast("Older", ToastKind::Ok));
        for _ in 0..3 {
            frame(&mut t, "");
        }
        let a = t.area_ids_for_test()[0];
        let before = rect(a);
        t.push(toast("Newer", ToastKind::Ok));
        let b = t.area_ids_for_test()[1];
        assert_eq!(b, old.area_ids_for_test()[1], "the old run's id");
        assert!(!frame(&mut t, "Newer"), "unseen on its first frame");
        let mut last = before;
        for f in 0..3 {
            assert!(frame(&mut t, "Newer"), "frame {f}: seen");
            let now = rect(a);
            assert!(now.top() <= last.top() + 0.01, "frame {f}: the older one moved down: {last:?} → {now:?}");
            last = now;
        }
        let newer = rect(b);
        assert!(newer.height() < tall / 2.0, "measured afresh: {newer:?}, the old one {tall}");
        let moved = before.top() - rect(a).top();
        assert!((moved - (newer.height() + theme::SPACE_S)).abs() < 0.5, "moved up by its height and the gap: {moved} vs {}", newer.height());
    }

    /// Task 4 review Minors 1 and 3: on the phone the close button's touch slot reaches
    /// past a one-line toast, above and below it, but by less than the gap the toasts keep
    /// (to each other and to the bottom chrome), in either font; a tap on that strip
    /// closes the toast and reaches nothing behind it (a button filling the screen).
    #[test]
    fn a_tap_on_the_close_slot_past_the_toast_closes_it_and_nothing_behind() {
        use egui_kittest::kittest::Queryable;
        use std::cell::Cell;
        let _phone = widgets::phone_touch_for_test();
        for font in [crate::ui::theme::FontChoice::RuneScape, crate::ui::theme::FontChoice::NotoSans] {
            let behind = Cell::new(0);
            let closed = Cell::new(false);
            let mut toasts = Toasts::default();
            toasts.push(toast("Saved", ToastKind::Failed));
            let area = toast_area(&toasts.shown[0].toast);
            let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(412.0, 915.0)).build_ui_state(
                |ui, t: &mut Toasts| {
                    if ui.add_sized(ui.available_size(), egui::Button::new("Behind")).clicked() {
                        behind.set(behind.get() + 1);
                    }
                    t.ui(ui.ctx());
                    closed.set(t.shown.is_empty());
                },
                toasts,
            );
            theme::apply(&h.ctx);
            theme::install_fonts(&h.ctx, &crate::fonts::RsFonts::default(), font);
            h.run_steps(4);
            let slot = h.get_by_label(CLOSE_NAME).rect();
            let ppp = h.ctx.pixels_per_point();
            let slot = egui::Rect::from_min_max((slot.min.to_vec2() / ppp).to_pos2(), (slot.max.to_vec2() / ppp).to_pos2());
            let drawn = h.ctx.memory(|m| m.area_rect(area)).expect("drawn");
            let (above, below) = (drawn.top() - slot.top(), slot.bottom() - drawn.bottom());
            assert!(above > 1.0, "{font:?}: the slot reaches above the toast: {slot:?} {drawn:?}");
            assert!(above < theme::SPACE_S && below < theme::SPACE_S, "{font:?}: within the gap: {above} {below}");
            let tap = |h: &mut egui_kittest::Harness<'_, Toasts>, pos: egui::Pos2| {
                h.hover_at(pos);
                for pressed in [true, false] {
                    h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
                }
                h.run_steps(3);
            };
            // Just past the slot, the button behind takes a tap; the toast stays.
            tap(&mut h, egui::pos2(slot.center().x, slot.top() - 2.0));
            assert_eq!((behind.get(), closed.get()), (1, false), "{font:?}: behind, outside the slot");
            behind.set(0);
            for y in [slot.top() + above / 2.0, slot.bottom() - below / 2.0] {
                assert!(!closed.get(), "{font:?}");
                tap(&mut h, egui::pos2(slot.center().x, y));
                assert!(closed.get(), "{font:?}: the tap at {y} closed it");
                assert_eq!(behind.get(), 0, "{font:?}: nothing behind got it");
                h.state_mut().push(toast("Saved", ToastKind::Failed));
                h.run_steps(4);
                closed.set(false);
            }
        }
    }

    /// A new snack replaces an older one; other toasts stay.
    #[test]
    fn a_new_snack_replaces_the_old() {
        let mut t = Toasts::default();
        t.push(Toast::snack("Removed \"A\"".into(), 1, osrs_sync::SaveTarget::Game(osrs_sync::AccountId::fixture(osrs_sync::Place::U0))));
        t.push(toast("Saved", ToastKind::Ok));
        t.push(Toast::snack("Removed \"B\"".into(), 2, osrs_sync::SaveTarget::Game(osrs_sync::AccountId::fixture(osrs_sync::Place::U0))));
        assert_eq!(texts(&t), ["Saved", "Removed \"B\""]);
        assert_eq!(t.shown[1].toast.lasts, 5.0);
        assert_eq!(t.shown[0].toast.lasts, 4.0);
    }
}
