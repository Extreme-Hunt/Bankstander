//! Dialogs: the modal, its sizes and the confirm, ask, list and danger dialogs.

use eframe::egui::{self, vec2, Color32, Frame, Id, Margin, Rect, Sense, Ui, WidgetInfo, WidgetType};

use crate::ui::theme::{self, label_style};

use super::*;

/// Space kept clear around a dialog, and its inner margin.
pub(crate) const DIALOG_GAP: f32 = theme::SPACE_M;
const DIALOG_MARGIN: i8 = theme::SPACE_L as i8;

/// The widest a [`confirm_choice`] dialog's content gets on a screen `screen_w` wide: the
/// screen minus a gap on both sides and the frame's margins, at most 528.
pub fn dialog_width(screen_w: f32) -> f32 {
    (screen_w - 2.0 * (DIALOG_GAP + DIALOG_MARGIN as f32)).clamp(0.0, 528.0)
}

/// The whole dialog's width (content and margins) on a screen `screen_w` wide: the
/// screen less the side gap, as wide as a [`confirm_choice`] dialog gets.
pub fn dialog_panel_width(screen_w: f32) -> f32 {
    dialog_width(screen_w) + 2.0 * DIALOG_MARGIN as f32
}

/// A dialog's inner margin.
pub const DIALOG_PAD: f32 = DIALOG_MARGIN as f32;

/// A modal with `lines`, a primary button for `actions[0]` and plain ones for the
/// rest, before Cancel. `Some(Some(i))` when `actions[i]` is pressed, `Some(None)`
/// when cancelled or dismissed, `None` while open.
///
/// It fits the screen: the title and lines wrap, and when the lines are taller than
/// the room left they scroll while the title and buttons stay in view.
#[cfg(test)]
pub fn confirm_choice(ctx: &egui::Context, title: &str, lines: &[String], actions: &[&str]) -> Option<Option<usize>> {
    confirm_choice_with(ctx, title, lines, None, actions, true, false, None)
}

/// [`confirm_choice`] with `folded` (a [`collapsible`] with that title and lines, closed at
/// first, after `lines`), `can_confirm` (greys every action), `danger` (`actions[0]`
/// red, Cancel the default so Enter cancels; see [`danger_dialog`]) and `red` (the index
/// of one more action drawn red, with Cancel left as it is).
#[allow(clippy::too_many_arguments)]
pub fn confirm_choice_with(
    ctx: &egui::Context,
    title: &str,
    lines: &[String],
    folded: Option<(&str, &[String])>,
    actions: &[&str],
    can_confirm: bool,
    danger: bool,
    red: Option<usize>,
) -> Option<Option<usize>> {
    dialog_choice(
        ctx,
        "widgets-confirm",
        title,
        actions,
        can_confirm,
        danger,
        red,
        Backdrop::Cancels,
        scrolled(|ui| {
            for l in lines {
                ui.label(egui::RichText::new(l).color(theme::TEXT));
            }
            if let Some((title, folded)) = folded {
                collapsible(ui, "widgets-confirm-folded", title, false, |ui| {
                    for l in folded {
                        ui.label(egui::RichText::new(l).color(theme::TEXT));
                    }
                });
            }
        }),
    )
}

/// A modal with a title, `body` (scrolled when taller than the screen allows), a
/// primary `confirm_label` button (greyed unless `can_confirm`) and Cancel; as
/// [`confirm_choice`]. `id` tells dialogs apart; `backdrop` says what a tap outside it does.
pub fn dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    confirm_label: &str,
    can_confirm: bool,
    backdrop: Backdrop,
    body: impl FnOnce(&mut Ui),
) -> Option<bool> {
    dialog_choice(ctx, id, title, &[confirm_label], can_confirm, false, None, backdrop, scrolled(body)).map(|c| c == Some(0))
}

/// [`dialog`] with several actions before Cancel (`actions[0]` the primary one, `red` the
/// index of one drawn red), all greyed unless `can_confirm`: `Some(Some(i))` when
/// `actions[i]` is pressed, `Some(None)` when cancelled or dismissed, `None` while open.
#[allow(clippy::too_many_arguments)]
pub fn choice_dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    actions: &[&str],
    can_confirm: bool,
    red: Option<usize>,
    backdrop: Backdrop,
    body: impl FnOnce(&mut Ui),
) -> Option<Option<usize>> {
    dialog_choice(ctx, id, title, actions, can_confirm, false, red, backdrop, scrolled(body))
}

/// A modal that only shows a long list of `count` rows of the same height `row_h`, whose
/// own buttons act; its one button, Close (it asks nothing to cancel), closes it. `header`
/// stays above, and only the rows in view are laid out (`ScrollArea::show_rows`), so a
/// list of thousands costs no more per frame than a screenful. `row` shows row `i` and
/// must take exactly `row_h` (worked out with the dialog's `Ui`) of height (the gap between rows is added). `true` once
/// closed or dismissed.
pub fn rows_dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    header: impl FnOnce(&mut Ui),
    count: usize,
    row_h: impl FnOnce(&Ui) -> f32,
    mut row: impl FnMut(&mut Ui, usize),
) -> bool {
    let body = move |ui: &mut Ui, width: f32, max_h: f32| {
        ui.set_max_width(width);
        let row_h = row_h(ui);
        let top = ui.cursor().top();
        header(ui);
        let used = ui.cursor().top() - top;
        egui::ScrollArea::vertical().max_height((max_h - used).max(48.0)).show_rows(ui, row_h, count, |ui, range| {
            ui.set_max_width(width);
            for i in range {
                row(ui, i);
            }
        });
    };
    dialog_choice_named(ctx, id, title, &[], "Close", true, false, None, Backdrop::Cancels, body).is_some()
}

/// A modal that only shows a long text, its one button Close (like [`rows_dialog`]):
/// `header` above, then `paras` (paragraphs of small wrapped text, in `ink`) scrolled, of
/// which only those in view are laid out: each one's height at the width is measured once
/// (again when the width, the text size or the faces change) and kept, so a text of
/// thousands of paragraphs costs no more per frame than a screenful. `true` once closed
/// or dismissed.
pub fn paragraphs_dialog(ctx: &egui::Context, id: &str, title: &str, header: impl FnOnce(&mut Ui), paras: &[String], ink: Color32) -> bool {
    let tops_id = Id::new(id).with("paragraph-tops");
    let body = move |ui: &mut Ui, width: f32, max_h: f32| {
        ui.set_max_width(width);
        let top = ui.cursor().top();
        header(ui);
        let used = ui.cursor().top() - top;
        egui::ScrollArea::vertical().max_height((max_h - used).max(48.0)).show_viewport(ui, |ui, view| {
            ui.set_max_width(width);
            let w = ui.available_width();
            let font = egui::TextStyle::Small.resolve(ui.style());
            let gap = ui.spacing().item_spacing.y;
            let tops = paragraph_tops(ui, tops_id, paras, &font, w, gap);
            ui.set_height(tops.last().copied().unwrap_or(0.0));
            // The paragraphs that reach into the view: from the last one starting above it
            // to the last one starting in it.
            let first = tops.partition_point(|&t| t <= view.min.y).saturating_sub(1);
            let end = tops.partition_point(|&t| t < view.max.y).min(paras.len());
            if first >= end {
                return;
            }
            let at = ui.max_rect().top();
            let rect = Rect::from_x_y_ranges(ui.max_rect().x_range(), at + tops[first]..=at + tops[end]);
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                for p in &paras[first..end] {
                    ui.label(egui::RichText::new(p).small().color(ink));
                }
            });
        });
    };
    dialog_choice_named(ctx, id, title, &[], "Close", true, false, None, Backdrop::Cancels, body).is_some()
}

/// The tops of `paras` (and, last, the end of the last) laid out `w` wide in `font`, `gap`
/// apart, kept under `id` for that width, font, faces and count.
fn paragraph_tops(ui: &Ui, id: Id, paras: &[String], font: &egui::FontId, w: f32, gap: f32) -> std::sync::Arc<Vec<f32>> {
    /// The faces `font`'s family is drawn in: their names and data (a font built or
    /// installed while the dialog is open is new data under the same name).
    type Faces = Vec<(String, usize)>;
    type Kept = (f32, egui::FontId, Faces, usize, std::sync::Arc<Vec<f32>>);
    let faces: Faces = ui.ctx().fonts(|f| {
        let d = f.definitions();
        let data = |n: &String| d.font_data.get(n).map_or(0, |a| std::sync::Arc::as_ptr(a) as usize);
        d.families.get(&font.family).map(|names| names.iter().map(|n| (n.clone(), data(n))).collect()).unwrap_or_default()
    });
    let kept: Option<Kept> = ui.data(|d| d.get_temp(id));
    if let Some((kw, kf, kfaces, n, tops)) = kept {
        if kw == w && kf == *font && kfaces == faces && n == paras.len() {
            return tops;
        }
    }
    let mut tops = Vec::with_capacity(paras.len() + 1);
    let mut y = 0.0;
    ui.fonts_mut(|f| {
        for p in paras {
            tops.push(y);
            y += f.layout(p.clone(), font.clone(), Color32::WHITE, w).size().y + gap;
        }
    });
    tops.push(y);
    let tops = std::sync::Arc::new(tops);
    ui.data_mut(|d| d.insert_temp::<Kept>(id, (w, font.clone(), faces, paras.len(), tops.clone())));
    tops
}

/// A dialog body that scrolls when taller than the room: `body` in a vertical
/// `ScrollArea` of at most that height.
fn scrolled(body: impl FnOnce(&mut Ui)) -> impl FnOnce(&mut Ui, f32, f32) {
    move |ui, width, max_h| {
        egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
            ui.set_max_width(width);
            body(ui);
        });
    }
}

/// What was pressed in a [`review_dialog`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reviewed {
    /// Its main (primary) action.
    Main,
    /// Its red action.
    Red,
    /// Cancel, or dismissed (Escape, Back, a tap beside it).
    Cancel,
}

/// A dialog that reviews something before acting on it, `body` over a row at its right
/// edge: Cancel, the red `red` and the primary `main`, last (each enabled by its flag;
/// the row wraps on a narrow screen). Nothing is the default: the red action is
/// deliberate here, so it acts at once (the review was its confirmation). `None` while
/// open.
pub fn review_dialog(ctx: &egui::Context, id: &str, title: &str, red: (&str, bool), main: (&str, bool), body: impl FnOnce(&mut Ui)) -> Option<Reviewed> {
    let mut choice = None;
    let modal = modal(ctx, Id::new(id), false, |ui, screen| {
        let width = dialog_width(screen.width());
        ui.set_max_width(width);
        let title_h = dialog_title(ui, title, width);
        ui.add_space(theme::SPACE_S);
        let buttons = button_row_height(ui, &[main.0, red.0, "Cancel"], width);
        let chrome = 2.0 * (DIALOG_GAP + DIALOG_MARGIN as f32) + title_h + theme::SPACE_S + theme::SPACE_M + buttons;
        let max_h = (screen.height() - chrome).max(48.0);
        let room = Rect::from_min_size(ui.cursor().min, vec2(width, max_h));
        ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| scrolled(body)(ui, width, max_h));
        ui.add_space(theme::SPACE_M);
        // Right to left: the main action at the edge, Cancel furthest from it.
        ui.allocate_ui_with_layout(vec2(width, 0.0), egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true), |ui| {
            if ui.add_enabled(main.1, |ui: &mut Ui| primary_button(ui, main.0)).clicked() {
                choice = Some(Reviewed::Main);
            }
            if ui.add_enabled(red.1, |ui: &mut Ui| danger_button(ui, red.0)).clicked() {
                choice = Some(Reviewed::Red);
            }
            if button(ui, "Cancel").clicked() {
                choice = Some(Reviewed::Cancel);
            }
        });
    });
    if closes(&modal, Backdrop::Cancels) && choice.is_none() {
        choice = Some(Reviewed::Cancel);
    }
    choice
}

/// [`dialog`] for an action that destroys something for good: `danger_label` is a red
/// button, and Cancel is the default (the primary button, focused when the dialog
/// opens, so Enter cancels). `backdrop` as for [`dialog`].
pub fn danger_dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    danger_label: &str,
    can_confirm: bool,
    backdrop: Backdrop,
    body: impl FnOnce(&mut Ui),
) -> Option<bool> {
    dialog_choice(ctx, id, title, &[danger_label], can_confirm, true, None, backdrop, scrolled(body)).map(|c| c == Some(0))
}

/// A question with two answers: `yes` (the main button) and `no`, in Cancel's place.
/// Dismissed (Escape, Back) it is `no`; a tap beside it doesn't answer. `true` for `yes`.
pub fn ask(ctx: &egui::Context, id: &str, title: &str, lines: &[String], yes: &str, no: &str) -> Option<bool> {
    let body = scrolled(|ui| {
        for l in lines {
            ui.label(egui::RichText::new(l).color(theme::TEXT));
        }
    });
    dialog_choice_named(ctx, id, title, &[yes], no, true, false, None, Backdrop::Keeps, body).map(|c| c == Some(0))
}

/// [`dialog`] with several actions, as [`confirm_choice`]; `can_confirm` greys them all.
/// `body` gets the dialog's width and the most height it may use (see [`scrolled`]).
/// With `danger`, `actions[0]` is red and Cancel is the default (see [`danger_dialog`]).
/// `red` is the index of one more red action (Cancel is not the default for it).
#[allow(clippy::too_many_arguments)]
fn dialog_choice(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    actions: &[&str],
    can_confirm: bool,
    danger: bool,
    red: Option<usize>,
    backdrop: Backdrop,
    body: impl FnOnce(&mut Ui, f32, f32),
) -> Option<Option<usize>> {
    dialog_choice_named(ctx, id, title, actions, "Cancel", can_confirm, danger, red, backdrop, body)
}

/// [`dialog_choice`] with its Cancel button called `cancel`.
#[allow(clippy::too_many_arguments)]
fn dialog_choice_named(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    actions: &[&str],
    cancel: &str,
    can_confirm: bool,
    danger: bool,
    red: Option<usize>,
    backdrop: Backdrop,
    body: impl FnOnce(&mut Ui, f32, f32),
) -> Option<Option<usize>> {
    let mut choice = None;
    let modal = modal(ctx, Id::new(id), false, |ui, screen| {
        let width = dialog_width(screen.width());
        ui.set_max_width(width);
        let title_h = dialog_title(ui, title, width);
        ui.add_space(theme::SPACE_S);
        // What the body may use: the screen less the gaps, margins, title and buttons.
        let labels: Vec<&str> = actions.iter().copied().chain([cancel]).collect();
        let buttons = button_row_height(ui, &labels, width);
        let chrome = 2.0 * (DIALOG_GAP + DIALOG_MARGIN as f32) + title_h + theme::SPACE_S + theme::SPACE_M + buttons;
        let max_h = (screen.height() - chrome).max(48.0);
        // The modal's own Ui is only as big as last frame's dialog: give the body all the
        // height it may use, so a tall dialog has its size at once instead of growing
        // over several frames (with its buttons moving under the finger).
        let room = Rect::from_min_size(ui.cursor().min, vec2(width, max_h));
        ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
            body(ui, width, max_h);
        });
        ui.add_space(theme::SPACE_M);
        ui.horizontal_wrapped(|ui| {
            for (i, a) in actions.iter().enumerate() {
                let add = |ui: &mut Ui| match (i, danger) {
                    (0, true) => danger_button(ui, a),
                    _ if red == Some(i) => danger_button(ui, a),
                    (0, false) => primary_button(ui, a),
                    _ => button(ui, a),
                };
                if ui.add_enabled(can_confirm, add).clicked() {
                    choice = Some(Some(i));
                }
            }
            let cancel = if danger { primary_button(ui, cancel) } else { button(ui, cancel) };
            if danger {
                // Focus Cancel on the dialog's first pass (it wasn't shown the pass before).
                let key = Id::new(id).with("cancel-focus");
                let pass = ui.ctx().cumulative_pass_nr();
                let last: Option<u64> = ui.data(|d| d.get_temp(key));
                if last.is_none_or(|p| p + 1 < pass) {
                    cancel.request_focus();
                }
                ui.data_mut(|d| d.insert_temp(key, pass));
            }
            if cancel.clicked() {
                choice = Some(None);
            }
        });
    });
    if closes(&modal, backdrop) && choice.is_none() {
        choice = Some(None);
    }
    choice
}

/// What a tap on a dialog's backdrop does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    /// It cancels the dialog.
    Cancels,
    /// Nothing: the dialog holds choices (ticks, a number) a stray tap must not drop.
    /// Escape (Back) and Cancel still cancel it.
    Keeps,
}

/// Whether `modal` is dismissed this frame: [`egui::ModalResponse::should_close`], less
/// the backdrop tap when `backdrop` keeps the dialog.
fn closes<R>(modal: &egui::ModalResponse<R>, backdrop: Backdrop) -> bool {
    match backdrop {
        Backdrop::Cancels => modal.should_close(),
        Backdrop::Keeps => {
            let ctx = &modal.response.ctx;
            // As egui's: Escape is consumed only by the topmost modal, with no popup over it.
            let escape = || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            modal.response.should_close() || (modal.is_top_modal && !modal.any_popup_open && escape())
        }
    }
}

/// The modal every dialog is shown in: the panel's frame, placed within the safe area
/// (clear of the system bars; centred, or `at_top` a gap below its top), with the
/// whole screen dimmed by [`theme::BACKDROP`] so nothing behind it takes a tap. `add`
/// gets the safe area. egui's `should_close` says it closes on Escape (Back) and on a tap
/// on the backdrop; the dialogs here ask through [`Backdrop`] whether a backdrop tap counts.
pub(crate) fn modal<R>(ctx: &egui::Context, id: Id, at_top: bool, add: impl FnOnce(&mut Ui, Rect) -> R) -> egui::ModalResponse<R> {
    let frame = Frame::new()
        .fill(theme::PANEL)
        .stroke(edge(theme::BORDER))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::same(DIALOG_MARGIN))
        .shadow(ctx.global_style().visuals.window_shadow);
    let screen = safe_rect(ctx);
    let mut area = egui::Modal::default_area(id).constrain_to(screen);
    if at_top {
        area = area.anchor(egui::Align2::CENTER_TOP, vec2(0.0, DIALOG_GAP));
    }
    // The modal's own backdrop is clipped to that area: dim the whole screen instead.
    ctx.layer_painter(area.layer()).rect_filled(ctx.content_rect(), 0.0, theme::BACKDROP);
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(modal_pass_id(), pass));
    egui::Modal::new(id).area(area).backdrop_color(Color32::TRANSPARENT).frame(frame).show(ctx, |ui| add(ui, screen))
}

fn modal_pass_id() -> Id {
    Id::new("widgets-modal-pass")
}

/// Whether a [`modal`] was shown so far this frame (egui's `top_modal_layer` is last
/// frame's, so it lags a frame behind a dialog opening or closing).
pub(crate) fn modal_this_frame(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(modal_pass_id())) == Some(ctx.cumulative_pass_nr())
}

/// A dialog's title, wrapped to `width`, in the heading colour; returns its height.
pub(crate) fn dialog_title(ui: &mut Ui, title: &str, width: f32) -> f32 {
    let g = wrapped_galley(ui, title, font(ui, label_style()), width);
    let (r, resp) = ui.allocate_exact_size(g.size(), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, title));
    let h = g.size().y;
    ui.painter().galley(r.min, g, theme::HEADING);
    h
}
