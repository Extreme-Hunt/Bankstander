//! The session bar under the screen tabs (the open account, its change count and Save),
//! the change sheet behind the count, the job strip and toasts.

use eframe::egui::{self, pos2, vec2, Align, Align2, Frame, Id, Margin, RichText, Stroke};
use osrs_sync::AccountId;

use crate::ui::{theme, widgets};

/// What a tap on the session bar asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarTap {
    /// The account chip: go to the accounts.
    Account,
    /// The change count: open the change sheet.
    Changes,
    Save,
}

/// What the bar shows.
pub(crate) struct Bar<'a> {
    /// The open account as described, or "No account open".
    pub account: &'a str,
    /// Edits not saved yet.
    pub changes: usize,
    /// Why Save is disabled, if it is.
    pub blocker: Option<&'a str>,
}

/// "● 1 change", "● 3 changes".
pub(crate) fn change_count(n: usize) -> String {
    format!("● {n} change{}", if n == 1 { "" } else { "s" })
}

/// `[account ▾]  ● n changes  [Save]`: Save at the right end, the chip shortened to the
/// room left. The count shows only when there are changes.
pub(crate) fn bar(ui: &mut egui::Ui, b: &Bar) -> Option<BarTap> {
    let mut tap = None;
    let h = widgets::min_touch();
    ui.allocate_ui_with_layout(vec2(ui.available_width(), h), egui::Layout::right_to_left(Align::Center), |ui| {
        let save = ui.add_enabled(b.blocker.is_none(), |ui: &mut egui::Ui| widgets::primary_button(ui, "Save"));
        let save = match b.blocker {
            Some(why) => save.on_disabled_hover_text(why),
            None => save,
        };
        if save.clicked() {
            tap = Some(BarTap::Save);
        }
        if b.changes > 0 {
            let text = RichText::new(change_count(b.changes)).color(theme::WARNING);
            let pill = egui::Button::new(text)
                .fill(theme::BG)
                .stroke(Stroke::new(1.0, theme::WARNING))
                .corner_radius(h / 2.0)
                .min_size(vec2(0.0, h));
            if ui.add(pill).clicked() {
                tap = Some(BarTap::Changes);
            }
        }
        ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
            let text = RichText::new(format!("{} ▾", b.account)).color(theme::TEXT);
            let chip = ui.add(egui::Button::new(text).truncate().min_size(vec2(0.0, h)));
            // Read by its account, not its arrow.
            chip.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, b.account));
            if chip.clicked() {
                tap = Some(BarTap::Account);
            }
        });
    });
    tap
}

/// What Swaps, Bank and Ground items show with no account open: one line and "Choose
/// account". Whether that was pressed (the app then shows Accounts).
pub(crate) fn no_account(ui: &mut egui::Ui) -> bool {
    ui.label(RichText::new("No account open").color(theme::MUTED));
    ui.add_space(8.0);
    widgets::primary_button(ui, "Choose account").clicked()
}

/// The change sheet: the changes per area, why Save is disabled (if it is), and a red
/// Discard (enabled with `can_discard`). `Some(true)` when Discard is pressed,
/// `Some(false)` once closed, `None` while open.
pub(crate) fn change_sheet(ctx: &egui::Context, lines: &[String], blocker: Option<&str>, can_discard: bool) -> Option<bool> {
    let mut discard = false;
    let closed = widgets::list_dialog(ctx, "session-changes", "Unsaved changes", |ui| {
        for l in lines {
            ui.label(RichText::new(l).color(theme::TEXT));
        }
        if let Some(why) = blocker {
            ui.add_space(4.0);
            ui.label(RichText::new(why).color(theme::DANGER));
        }
        ui.add_space(8.0);
        discard = ui.add_enabled(can_discard, |ui: &mut egui::Ui| widgets::danger_button(ui, "Discard")).clicked();
    });
    if discard {
        Some(true)
    } else {
        closed.then_some(false)
    }
}

/// The job strip: a spinner and what the running job does, on one line (Android adds
/// that a root prompt may need granting).
pub(crate) fn job_strip(ui: &mut egui::Ui, label: &str) {
    egui::Panel::bottom(Id::new("job-strip"))
        .frame(Frame::new().fill(theme::BAR).inner_margin(Margin::symmetric(8, 6)))
        .resizable(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add(egui::Label::new(RichText::new(label).color(theme::TEXT)).truncate());
                if cfg!(target_os = "android") {
                    widgets::muted(ui, "(grant the root prompt if asked)");
                }
            });
        });
}

/// What a toast's button does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToastAction {
    /// Restore `backups`, a save's own backups of the game files it wrote over (asks
    /// first).
    RestoreSave { account: AccountId, backups: Vec<std::path::PathBuf> },
    ForceClose,
    RetrySave,
    /// Show the Results log.
    ShowResults,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    /// Fades after [`SHOWN_FOR`].
    Ok,
    /// Stays until dismissed.
    Failed,
}

#[derive(Debug, Clone)]
pub(crate) struct Toast {
    pub text: String,
    pub kind: ToastKind,
    /// At most two buttons, after the text.
    pub actions: Vec<(&'static str, ToastAction)>,
}

/// How long an `Ok` toast stays, in seconds; it fades out over the last [`FADE`].
const SHOWN_FOR: f64 = 4.0;
const FADE: f64 = 0.5;
/// Toasts kept at once (the oldest Ok one goes first, a Failed one only if all are).
const MOST: usize = 3;
/// Room left under the toasts for a screen's action bar.
const LIFT: f32 = 72.0;

struct Shown {
    toast: Toast,
    /// The frame time it was first shown at.
    since: Option<f64>,
}

/// The toasts shown over every screen, newest at the bottom.
#[derive(Default)]
pub(crate) struct Toasts {
    shown: Vec<Shown>,
}

impl Toasts {
    pub(crate) fn push(&mut self, t: Toast) {
        debug_assert!(t.actions.len() <= 2, "a toast has at most two actions");
        self.shown.push(Shown { toast: t, since: None });
        if self.shown.len() > MOST {
            // A failure stays until dismissed: the oldest Ok toast goes first.
            let i = self.shown.iter().position(|s| s.toast.kind == ToastKind::Ok).unwrap_or(0);
            self.shown.remove(i);
        }
    }

    /// Shows the toasts; the action whose button was pressed (that toast goes). While a
    /// dialog is open a toast's action button does nothing (the toast stays).
    pub(crate) fn ui(&mut self, ctx: &egui::Context) -> Option<ToastAction> {
        let now = ctx.input(|i| i.time);
        for s in &mut self.shown {
            s.since.get_or_insert(now);
        }
        let age = |s: &Shown| now - s.since.unwrap_or(now);
        self.shown.retain(|s| s.toast.kind == ToastKind::Failed || age(s) < SHOWN_FOR);
        // Frames for the fade, and for the end of the wait before it.
        let next = self
            .shown
            .iter()
            .filter(|s| s.toast.kind == ToastKind::Ok)
            .map(|s| (SHOWN_FOR - FADE - age(s)).max(1.0 / 30.0))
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
        egui::Area::new(Id::new("toasts"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(safe.center().x, safe.bottom() - LIFT))
            .show(ctx, |ui| {
                ui.set_width(width);
                for (i, s) in self.shown.iter().enumerate() {
                    let t = &s.toast;
                    let opacity = match t.kind {
                        ToastKind::Ok => ((SHOWN_FOR - age(s)) / FADE).clamp(0.0, 1.0) as f32,
                        ToastKind::Failed => 1.0,
                    };
                    let edge = match t.kind {
                        ToastKind::Ok => theme::SUCCESS,
                        ToastKind::Failed => theme::DANGER,
                    };
                    ui.scope(|ui| {
                        ui.multiply_opacity(opacity);
                        Frame::new()
                            .fill(theme::PANEL)
                            .stroke(Stroke::new(1.0, edge))
                            .corner_radius(theme::RADIUS)
                            .inner_margin(Margin::symmetric(12, 8))
                            .shadow(ctx.global_style().visuals.window_shadow)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(egui::Label::new(RichText::new(&t.text).color(theme::TEXT)).wrap());
                                ui.horizontal_wrapped(|ui| {
                                    for (name, action) in &t.actions {
                                        if widgets::button(ui, name).clicked() {
                                            pressed = Some((i, Some(action.clone())));
                                        }
                                    }
                                    if t.kind == ToastKind::Failed && widgets::button_named(ui, "×", "Dismiss").clicked() {
                                        pressed = Some((i, None));
                                    }
                                });
                            });
                    });
                    ui.add_space(6.0);
                }
            });
        let (i, action) = pressed?;
        if action.is_some() && ctx.memory(|m| m.top_modal_layer().is_some()) {
            return None;
        }
        self.shown.remove(i);
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toast(text: &str, kind: ToastKind) -> Toast {
        Toast { text: text.into(), kind, actions: Vec::new() }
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
}
