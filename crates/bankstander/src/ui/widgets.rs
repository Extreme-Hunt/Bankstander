//! Shared styled components (Scim.GG recipes, see `ui::theme`) used by every screen.
//! Each is a thin painter over egui.

use std::sync::Arc;

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, pos2, vec2, Color32, FontId, Frame, Galley, Id, Margin, Painter, Popup, PopupAnchor, PopupCloseBehavior, Pos2, Rect, Response,
    RectAlign, Sense, SetOpenCommand, Shadow,
    Shape, Stroke, StrokeKind, TextFormat, TextStyle, Ui, WidgetInfo, WidgetType,
};

use crate::icons::Icons;
use crate::settings::DragHold;
use crate::ui::layout::{Room, ACTION_MAX_W};
use crate::ui::session_bar;
use crate::ui::theme::{self, game_style, label_style};
use osrs_items::ItemDb;

/// The smallest tappable size: [`theme::TOUCH`] on Android, 28 on desktop.
pub fn min_touch() -> f32 {
    if cfg!(target_os = "android") || phone_touch() {
        theme::TOUCH
    } else {
        28.0
    }
}

#[cfg(test)]
thread_local! {
    static PHONE_TOUCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tests: draw with the phone's touch size on this thread (see [`phone_touch_for_test`]).
#[cfg(test)]
fn phone_touch() -> bool {
    PHONE_TOUCH.with(|p| p.get())
}

#[cfg(not(test))]
fn phone_touch() -> bool {
    false
}

/// Tests: until the guard drops, this thread's [`min_touch`] is the phone's 48, as on
/// Android; dropping it restores what it was.
#[cfg(test)]
#[must_use = "the phone's touch size lasts only while the guard is held"]
pub fn phone_touch_for_test() -> PhoneTouch {
    PhoneTouch(PHONE_TOUCH.with(|p| p.replace(true)))
}

/// See [`phone_touch_for_test`].
#[cfg(test)]
pub struct PhoneTouch(bool);

#[cfg(test)]
impl Drop for PhoneTouch {
    fn drop(&mut self) {
        PHONE_TOUCH.with(|p| p.set(self.0));
    }
}

/// Android, or a test drawing as on Android (see [`phone_touch_for_test`]): what differs
/// by platform beyond the touch size (Interface size's steps, Settings' wording).
pub(crate) fn android_like() -> bool {
    cfg!(target_os = "android") || phone_touch()
}

/// The height of the hit slots in a wrapped row of chips or filter pills, and of a swap
/// card's name band: [`theme::TOUCH_ROW`] on the phone, [`min_touch`] on the desktop. The
/// slots fill the band and never overlap; isolated controls keep [`min_touch`].
pub fn row_touch() -> f32 {
    min_touch().min(theme::TOUCH_ROW)
}

/// Tests: files the hit slot `slot` of `name` as one [`row_touch`] high (a chip, a filter
/// pill), which the touch sweep lets be [`theme::TOUCH_ROW`] rather than [`min_touch`].
/// Does nothing outside tests.
#[cfg_attr(not(test), allow(unused_variables))]
pub(crate) fn note_row_slot(ui: &Ui, name: &str, slot: Rect) {
    #[cfg(test)]
    {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.ctx().data_mut(|d| {
            let (at, slots) = d.get_temp_mut_or_default::<(u64, Vec<(String, Rect)>)>(Id::new("widgets-row-slots"));
            if *at != pass {
                *at = pass;
                slots.clear();
            }
            slots.push((name.to_owned(), slot));
        });
    }
}

/// Tests: the slots [`note_row_slot`] filed in the last pass that filed any, by name.
#[cfg(test)]
pub(crate) fn row_slots_for_test(ctx: &egui::Context) -> Vec<(String, Rect)> {
    ctx.data(|d| d.get_temp::<(u64, Vec<(String, Rect)>)>(Id::new("widgets-row-slots"))).map(|(_, n)| n).unwrap_or_default()
}

/// The least height of a list row that is a tap target (a ground or picker row): the
/// touch size on the phone, 40 on desktop (where `min_touch` is smaller).
pub fn row_min() -> f32 {
    min_touch().max(theme::SPACE_XXL + theme::SPACE_S)
}

/// The painted height of a compact control sized `token` (a `theme::CONTROL_*`) showing
/// text `text_h` tall: the token, but never taller than the touch size (so on the desktop
/// a control is painted as big as its hit area, as before) nor shorter than its text.
pub fn painted_h(token: f32, text_h: f32) -> f32 {
    (text_h + 2.0 * theme::SPACE_XS).max(token.min(min_touch()))
}

/// Whether controls are sized for a finger (the phone): their hit slots are larger than
/// what is painted, so the painted padding can be tighter than on the desktop.
pub(crate) fn finger_sized() -> bool {
    min_touch() >= theme::TOUCH
}

/// Allocates a hit slot for a control painted `visual` big: `visual` grown to
/// [`min_touch`] in each axis. Returns the painted rect, centred in the slot, and the
/// response, which covers the whole slot.
pub fn touch_slot(ui: &mut Ui, visual: egui::Vec2, sense: Sense) -> (Rect, Response) {
    let (slot, resp) = ui.allocate_exact_size(visual.max(egui::Vec2::splat(min_touch())), sense);
    (Rect::from_center_size(slot.center(), visual), resp)
}

/// The hit area of a hand-placed control painted at `visual`: grown to [`min_touch`]
/// about its centre, within `room`.
pub fn touch_rect(visual: Rect, room: Rect) -> Rect {
    Rect::from_center_size(visual.center(), visual.size().max(egui::Vec2::splat(min_touch()))).intersect(room)
}

#[cfg(test)]
fn painted_id() -> Id {
    Id::new("widgets-painted")
}

/// Tests: files the painted box of the compact control read out as `name` (see
/// [`painted_for_test`]). Does nothing outside tests.
#[cfg_attr(not(test), allow(unused_variables))]
pub(crate) fn note_painted(ui: &Ui, name: &str, visual: Rect) {
    #[cfg(test)]
    {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.ctx().data_mut(|d| {
            let (at, boxes) = d.get_temp_mut_or_default::<(u64, Vec<(String, Rect)>)>(painted_id());
            if *at != pass {
                *at = pass;
                boxes.clear();
            }
            boxes.push((name.to_owned(), visual));
        });
    }
}

/// Tests: the painted boxes of the compact controls of the last pass that drew any, each
/// with its accessible name.
#[cfg(test)]
pub(crate) fn painted_for_test(ctx: &egui::Context) -> Vec<(String, Rect)> {
    ctx.data(|d| d.get_temp::<(u64, Vec<(String, Rect)>)>(painted_id())).map(|(_, b)| b).unwrap_or_default()
}

/// The font of `style`; the default proportional font if `install_fonts` hasn't run.
fn font(ui: &Ui, style: TextStyle) -> FontId {
    ui.style().text_styles.get(&style).cloned().unwrap_or_else(|| FontId::proportional(theme::BODY_SIZE))
}

fn edge(c: Color32) -> Stroke {
    Stroke::new(1.0, c)
}

/// One line of text, coloured when painted (`painter.galley(pos, g, colour)`).
fn galley(ui: &Ui, text: &str, font: FontId, letter_spacing: f32) -> Arc<Galley> {
    let format = TextFormat { font_id: font, color: Color32::PLACEHOLDER, extra_letter_spacing: letter_spacing, ..Default::default() };
    ui.painter().layout_job(LayoutJob::single_section(text.to_owned(), format))
}

/// Text wrapped to `width` (a word longer than that is broken), coloured when painted.
fn wrapped_galley(ui: &Ui, text: &str, font: FontId, width: f32) -> Arc<Galley> {
    let format = TextFormat { font_id: font, color: Color32::PLACEHOLDER, ..Default::default() };
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    job.wrap.max_width = width.max(1.0);
    ui.painter().layout_job(job)
}

fn safe_rect_id() -> Id {
    Id::new("widgets-safe-rect")
}

/// Sets this frame's safe area: the screen less the status bar, display cutout and
/// navigation bar. Dialogs, menus and tooltips stay within it. The bottom chrome's edge
/// starts again at its bottom (see [`bottom_chrome`]).
pub fn set_safe_rect(ctx: &egui::Context, rect: Rect) {
    ctx.data_mut(|d| {
        d.insert_temp(safe_rect_id(), rect);
        d.insert_temp(bottom_chrome_id(), rect.bottom());
    });
}

fn bottom_chrome_id() -> Id {
    Id::new("widgets-bottom-chrome")
}

/// Tests: files `ui` (the content of a bottom panel: the navigation, an action bar, the
/// job strip, the bank's panel below the grid) as the bottom chrome's own, so the overlap
/// sweep can tell its controls from list content scrolled under it. Does nothing outside
/// tests.
#[cfg_attr(not(test), allow(unused_variables))]
pub(crate) fn note_chrome(ui: &Ui) {
    #[cfg(test)]
    {
        let pass = ui.ctx().cumulative_pass_nr();
        let id = ui.unique_id();
        ui.ctx().data_mut(|d| {
            let (at, ids) = d.get_temp_mut_or_default::<(u64, Vec<Id>)>(Id::new("widgets-chrome"));
            if *at != pass {
                *at = pass;
                ids.clear();
            }
            ids.push(id);
        });
    }
}

/// Tests: the `Ui`s [`note_chrome`] filed in the last pass that filed any.
#[cfg(test)]
pub(crate) fn chrome_for_test(ctx: &egui::Context) -> Vec<Id> {
    ctx.data(|d| d.get_temp::<(u64, Vec<Id>)>(Id::new("widgets-chrome"))).map(|(_, n)| n).unwrap_or_default()
}

/// The navigation, an action bar or the job strip drawn this frame reaches up to `top`.
pub fn claim_bottom(ctx: &egui::Context, top: f32) {
    let edge = bottom_chrome(ctx).min(top);
    ctx.data_mut(|d| d.insert_temp(bottom_chrome_id(), edge));
}

/// The top of the bottom chrome drawn so far this frame (see [`claim_bottom`]): what
/// floats over the screen (the toasts) stays above it. The safe area's bottom if none.
pub fn bottom_chrome(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(bottom_chrome_id())).unwrap_or_else(|| safe_rect(ctx).bottom())
}

/// The safe area (see [`set_safe_rect`]); the whole screen if none was set.
pub fn safe_rect(ctx: &egui::Context) -> Rect {
    let screen = ctx.content_rect();
    ctx.data(|d| d.get_temp::<Rect>(safe_rect_id())).map_or(screen, |r| r.intersect(screen))
}

/// The widest a popup (menu, tooltip) gets: the safe area less a small gap on each side.
fn popup_max_width(ctx: &egui::Context) -> f32 {
    (safe_rect(ctx).width() - 16.0).max(80.0)
}

/// Where a popup of `size` (last frame's; `None` before its first frame) goes beside
/// `anchor` so that it is within `safe`: the first of the menu placements that fits,
/// else the first one, moved inside. Returns the anchor to use and the placement.
fn place_popup(safe: Rect, anchor: Rect, gap: f32, size: Option<egui::Vec2>) -> (Rect, RectAlign) {
    let Some(size) = size else { return (anchor, RectAlign::BOTTOM_START) };
    let tries = std::iter::once(RectAlign::BOTTOM_START).chain(RectAlign::MENU_ALIGNS);
    let align = RectAlign::find_best_align(tries, safe, anchor, gap, size).unwrap_or(RectAlign::BOTTOM_START);
    let r = align.align_rect(&anchor, size, gap);
    // Nowhere fits: shift it in (the top-left edge wins when it is bigger than `safe`).
    let dx = (safe.right() - r.right()).min(0.0).max(safe.left() - r.left());
    let dy = (safe.bottom() - r.bottom()).min(0.0).max(safe.top() - r.top());
    (anchor.translate(vec2(dx, dy)), align)
}

fn centred(rect: Rect, g: &Galley) -> Pos2 {
    rect.center() - g.size() / 2.0
}

/// A section title: `label` style, as written (sentence case).
fn section_title(ui: &mut Ui, text: &str, color: Color32) {
    let g = galley(ui, text, font(ui, label_style()), 0.0);
    let (rect, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(rect.min, g, color);
}

/// A framed section: PANEL fill, 1px BORDER, optional title.
pub fn panel(ui: &mut Ui, title: Option<&str>, add: impl FnOnce(&mut Ui)) -> Response {
    Frame::new()
        .fill(theme::PANEL)
        .stroke(edge(theme::BORDER))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::symmetric(theme::SPACE_M as i8, theme::SPACE_S as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(t) = title {
                section_title(ui, t, theme::LABEL);
                ui.add_space(theme::SPACE_XS);
            }
            add(ui);
        })
        .response
}

/// Paints a slot square: inset, hover, or selected (gold border with a soft glow).
pub fn paint_slot(painter: &Painter, rect: Rect, hovered: bool, selected: bool) {
    let (fill, border) = if selected {
        (theme::SELECTED_FILL, theme::GOLD)
    } else if hovered {
        (theme::HOVER_FILL, theme::HOVER_EDGE)
    } else {
        (theme::INSET, theme::BORDER)
    };
    if selected {
        painter.add(Shadow { offset: [0, 0], blur: 10, spread: 1, color: theme::GLOW }.as_shape(rect, 0));
    }
    painter.rect(rect, 0.0, fill, edge(border), StrokeKind::Inside);
}

/// An item slot: an inset square (at least [`min_touch`]); `paint` draws the content
/// into it. Only tests place one this way; the app's slots go through
/// [`paint_item_slot`].
#[cfg(test)]
pub fn item_slot(ui: &mut Ui, size: f32, selected: bool, paint: impl FnOnce(&Painter, Rect)) -> Response {
    let side = size.max(min_touch());
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), ""));
    paint_item_slot(ui, rect, resp.hovered(), selected, paint);
    resp
}

/// Between a slot's edge and what is painted in it: 3 pt, kept off the scale (it is the
/// sprite's breathing room in a 36 pt slot, as in the bank grid's cells).
pub const SLOT_INSET: f32 = 3.0;

/// Paints an [`item_slot`] into `rect` (for slots placed by the caller, such as the
/// cells of a grid whose hit areas touch, so each may be under [`min_touch`]).
pub fn paint_item_slot(ui: &Ui, rect: Rect, hovered: bool, selected: bool, paint: impl FnOnce(&Painter, Rect)) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    paint_slot(&painter, rect, hovered, selected);
    paint(&painter, rect.shrink(SLOT_INSET));
}

/// A sunken cell, as in RS3's bank: [`theme::SLOT_FILL`] with a 1 px
/// [`theme::SLOT_SHADE`] edge along the top and left and a 1 px [`theme::SLOT_LIGHT`]
/// edge along the bottom and right, on whole pixels.
pub fn paint_sunken(painter: &Painter, rect: Rect) {
    let ppp = painter.pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let r = Rect::from_min_max(egui::pos2(snap(rect.left()), snap(rect.top())), egui::pos2(snap(rect.right()), snap(rect.bottom())));
    let px = 1.0 / ppp;
    painter.rect_filled(r, 0.0, theme::SLOT_FILL);
    let strip = |x0: f32, y0: f32, x1: f32, y1: f32, c| painter.rect_filled(Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1)), 0.0, c);
    strip(r.left(), r.top(), r.right(), r.top() + px, theme::SLOT_SHADE);
    strip(r.left(), r.top(), r.left() + px, r.bottom(), theme::SLOT_SHADE);
    strip(r.left(), r.bottom() - px, r.right(), r.bottom(), theme::SLOT_LIGHT);
    strip(r.right() - px, r.top(), r.right(), r.bottom(), theme::SLOT_LIGHT);
}

/// A bank cell or tag tab: a sunken cell, with a box on top while `hovered` (or the drop
/// target) or `selected`; `paint` draws the item into the whole cell (room for a sprite
/// at 2x in a 72 px cell).
pub fn paint_bank_cell(ui: &Ui, rect: Rect, hovered: bool, selected: bool, paint: impl FnOnce(&Painter, Rect)) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    paint_sunken(&painter, rect);
    if hovered || selected {
        paint_slot(&painter, rect, hovered, selected);
    }
    paint(&painter, rect);
}

/// A 1 px dashed edge just inside `rect` (a hidden chip, the bank's new-tag slot).
pub fn dashed_edge(painter: &Painter, rect: Rect, color: Color32) {
    let r = rect.shrink(0.5);
    let ring = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    painter.extend(Shape::dashed_line(&ring, edge(color), 3.0, 3.0));
}

/// The side of the inventory sprite shown left of a name in a list row.
pub const ROW_ICON: f32 = theme::SPACE_XXL;
/// The gap between a row's sprite slot and its name.
pub const ROW_ICON_GAP: f32 = theme::SPACE_S;

/// Item sprites for list rows (hidden ground items, swap lines): the same icons as the
/// bank grid, looked up by name. Display only.
pub struct RowIcons<'a> {
    pub db: &'a ItemDb,
    pub icons: &'a mut Icons,
}

impl RowIcons<'_> {
    /// Paints the sprite of the item `name` (ignoring case and surrounding spaces) into
    /// the [`ROW_ICON`] square `rect`, if the name is `wanted` and is an item: its icon,
    /// or (not loaded, or none) its first letters with the id in a tooltip. Otherwise
    /// the square stays empty. Never blocks.
    pub fn paint(&mut self, ui: &mut Ui, rect: Rect, name: &str, wanted: bool) {
        if !wanted || name.contains('*') || !ui.is_rect_visible(rect) {
            return;
        }
        let Some(id) = self.db.id_for_name_folded(name) else { return };
        let tex = self.icons.texture(ui.ctx(), self.db, id);
        // The letters' tooltip (the id) shows on a hold on touch, which needs a click
        // sense; without FOCUSABLE, so the slot is no button and no focus stop.
        let sense = if tex.is_some() { Sense::hover() } else { Sense::CLICK };
        let resp = ui.interact(rect, Id::new(("row-icon", name, rect.min.y.to_bits())), sense);
        match tex {
            Some(tex) => {
                resp.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, format!("{} sprite", name.trim())));
                let r = crate::ui::picker::sprite_rect(rect, tex.size_vec2(), ui.ctx().pixels_per_point());
                ui.painter().image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let item = self.db.get(id).map_or(name.trim(), |i| i.name.as_str());
                crate::ui::picker::paint_letters(ui.ctx(), ui.painter(), rect, &crate::ui::picker::fallback_letters(item));
                item_tooltip(resp, item, &format!("Item {id}"));
            }
        }
    }

    /// A [`ROW_ICON`] square in the layout, with the sprite in it (see [`RowIcons::paint`]).
    pub fn slot(&mut self, ui: &mut Ui, name: &str, wanted: bool) -> Rect {
        let (rect, _) = ui.allocate_exact_size(vec2(ROW_ICON, ROW_ICON), Sense::hover());
        self.paint(ui, rect, name, wanted);
        rect
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipKind {
    Normal,
    /// The option a left-click picks: gold ink and a gold bar.
    LeftClick,
    /// A `-` option, hidden from the game's menu: muted ink struck through, dashed edge.
    Hidden,
    /// Adds something ("+ custom"): muted ink, dashed edge, read out as its text.
    Add,
}

/// What assistive tech (and the UI tests) read for a chip: its state is in its name.
pub(crate) fn chip_name(text: &str, kind: ChipKind) -> String {
    match kind {
        ChipKind::Normal | ChipKind::Add => text.to_string(),
        ChipKind::LeftClick => format!("{text}, left-click"),
        ChipKind::Hidden => format!("{text}, hidden"),
    }
}

/// A 2 px gold ring just outside `visual`, the painted box of a focused widget (a
/// compact control's hit slot is larger); returns whether it painted.
pub(crate) fn focus_ring(ui: &Ui, resp: &Response, visual: Rect) -> bool {
    focus_ring_rounded(ui, resp, visual, theme::RADIUS)
}

/// [`focus_ring`] with corners of `radius`, for a control rounder than the rest (a pill).
pub(crate) fn focus_ring_rounded(ui: &Ui, resp: &Response, visual: Rect, radius: u8) -> bool {
    if !resp.has_focus() {
        return false;
    }
    ui.painter().rect_stroke(visual, radius, Stroke::new(2.0, theme::GOLD), StrokeKind::Outside);
    true
}

/// `text` in `font`, struck through in its own ink when `struck` (a hidden option).
fn option_galley(ui: &Ui, text: &str, font_id: FontId, struck: bool) -> Arc<Galley> {
    let mut format = TextFormat { font_id, color: Color32::PLACEHOLDER, ..Default::default() };
    if struck {
        format.strikethrough = Stroke::new(1.0, Color32::PLACEHOLDER);
    }
    ui.painter().layout_job(LayoutJob::single_section(text.to_owned(), format))
}

/// A swap option (click, and drag with [`drag_gesture`]).
pub fn chip(ui: &mut Ui, text: &str, kind: ChipKind, selected: bool) -> Response {
    let g = option_galley(ui, text, font(ui, game_style()), kind == ChipKind::Hidden);
    let pad = vec2(if finger_sized() { theme::SPACE_S } else { theme::SPACE_M }, theme::SPACE_XS);
    let bar = if kind == ChipKind::LeftClick { theme::SPACE_XS } else { 0.0 };
    let size = vec2(g.size().x + pad.x * 2.0 + bar, painted_h(theme::CONTROL_S, g.size().y));
    // Chips wrap: their rows are bands [`row_touch`] high.
    let (slot, resp) = ui.allocate_exact_size(size.max(vec2(min_touch(), row_touch())), drag_sense(ui, Sense::click_and_drag()));
    let rect = Rect::from_center_size(slot.center(), size);
    let name = chip_name(text, kind);
    note_painted(ui, &name, rect);
    note_row_slot(ui, &name, slot);
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Button, ui.is_enabled(), selected, &name));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hovered = resp.hovered();
    focus_ring(ui, &resp, rect);
    let (fill, border, ink) = match kind {
        _ if selected => (theme::SELECTED_FILL, theme::GOLD, theme::GOLD_INK),
        _ if hovered => (theme::HOVER_FILL, theme::LABEL, theme::TEXT),
        ChipKind::LeftClick => (theme::BG, theme::EDGE_CONTROL, theme::GOLD_INK),
        ChipKind::Hidden => (theme::INSET, theme::EDGE_CONTROL, theme::MUTED),
        ChipKind::Add => (theme::BG, theme::EDGE_CONTROL, theme::MUTED),
        ChipKind::Normal => (theme::BG, theme::EDGE_CONTROL, theme::LABEL),
    };
    let p = ui.painter();
    p.rect_filled(rect, theme::RADIUS, fill);
    if matches!(kind, ChipKind::Hidden | ChipKind::Add) && !selected && !hovered {
        dashed_edge(p, rect, border);
    } else {
        p.rect_stroke(rect, theme::RADIUS, edge(border), StrokeKind::Inside);
    }
    if bar > 0.0 {
        p.rect_filled(Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(3.0, rect.height() - 2.0)), 0.0, theme::GOLD);
    }
    let pos = pos2(rect.left() + bar + pad.x, rect.center().y - g.size().y / 2.0);
    p.galley(pos, g, ink);
    resp
}

/// The parts of an [`option_row`] the user can act on.
pub struct OptionRow {
    pub rect: Rect,
    /// Drag to reorder (with [`drag_gesture`]).
    pub handle: Response,
    /// The eye: hide in the game's menu / show again (the `-`).
    pub dash: Response,
    pub remove: Response,
}

/// `job` on one row at most `max_w` wide, cut with "…" when it is longer. The mark is in
/// the sans, at the size and colour of the text it follows: the RuneScape plain face has
/// another glyph at U+2026. Returns the galley and whether the text was cut.
pub fn one_row(ui: &Ui, mut job: LayoutJob, max_w: f32) -> (Arc<Galley>, bool) {
    let layout = |job: &LayoutJob, w: f32| {
        let mut job = job.clone();
        job.wrap = egui::text::TextWrapping { max_width: w.max(0.0), max_rows: 1, break_anywhere: true, overflow_character: None };
        ui.painter().layout_job(job)
    };
    let whole = layout(&job, max_w);
    if !whole.elided {
        return (whole, false);
    }
    let Some(last) = job.sections.last() else { return (whole, false) };
    let mut mark = last.format.clone();
    mark.font_id.family = egui::TextStyle::Body.resolve(ui.style()).family;
    let mark_w = ui.painter().layout_job(LayoutJob::single_section("\u{2026}".into(), mark.clone())).size().x;
    let kept = layout(&job, max_w - mark_w).rows.first().map_or(0, |r| r.char_count_excluding_newline().0);
    let end = job.text.char_indices().nth(kept).map_or(job.text.len(), |(b, _)| b);
    // Not on a space or a " · " between options.
    let end = job.text[..end].trim_end_matches(|c: char| c.is_whitespace() || c == '\u{b7}').len();
    job.text.truncate(end);
    job.sections.retain(|s| s.byte_range.start.0 < end);
    if let Some(s) = job.sections.last_mut() {
        s.byte_range.end = s.byte_range.end.min(egui::epaint::text::ByteIndex(end));
        mark.color = s.format.color;
    }
    job.append("\u{2026}", 0.0, mark);
    (layout(&job, f32::INFINITY), true)
}

/// One swap option in edit mode, as a full-width framed row: a drag handle (≡), the
/// name, an eye (hide in the game's menu; crossed out while hidden) and a remove (✕),
/// plain glyphs inside the row so it
/// is clear which option they act on. `kind` styles it as a chip would be; `target`: a
/// dragged row would drop here; `lifted`: this row is the one being dragged. Painted
/// [`theme::CONTROL_L`] tall on the phone (as tall as its text needs on the desktop) in
/// a slot [`min_touch`] tall; each glyph's hit is [`min_touch`] square within the slot.
/// `rect` is the slot; the row's Label node is the painted box.
pub fn option_row(ui: &mut Ui, id: Id, text: &str, kind: ChipKind, target: bool, lifted: bool) -> OptionRow {
    let t = min_touch();
    let mut format = TextFormat { font_id: font(ui, game_style()), color: Color32::PLACEHOLDER, ..Default::default() };
    if kind == ChipKind::Hidden {
        format.strikethrough = Stroke::new(1.0, Color32::PLACEHOLDER);
    }
    let job = LayoutJob::single_section(text.to_owned(), format);
    // Capped on a wide screen, so the controls stay close to the name.
    let w = ui.available_width().min(crate::ui::layout::EDITOR_W);
    let (g, _) = one_row(ui, job, (w - 3.0 * t - theme::SPACE_M).max(1.0));
    let painted_h = (g.size().y + theme::SPACE_M).max(theme::CONTROL_L.min(t));
    let (_, slot) = ui.allocate_space(vec2(w, painted_h.max(t)));
    let rect = Rect::from_center_size(slot.center(), vec2(w, painted_h));
    let row = ui.interact(rect, id.with("row"), Sense::hover());
    row.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    // A column of the painted row, `t` wide from `x` (its focus ring), grown to a touch target.
    let column = |x: f32| Rect::from_x_y_ranges(x..=x + t, rect.y_range());
    let (handle_v, dash_v, remove_v) = (column(slot.left()), column(slot.right() - 2.0 * t), column(slot.right() - t));
    let (handle_r, dash_r, remove_r) = (touch_rect(handle_v, slot), touch_rect(dash_v, slot), touch_rect(remove_v, slot));
    // Click too: a secondary click (or Shift+F10) opens its menu of moves.
    let handle = ui.interact(handle_r, id.with("handle"), drag_sense(ui, Sense::click_and_drag()));
    let dash = ui.interact(dash_r, id.with("dash"), Sense::click());
    let remove = ui.interact(remove_r, id.with("remove"), Sense::click());
    let hidden = kind == ChipKind::Hidden;
    handle.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Move {text}")));
    let (verb, hover) = if hidden { ("Show", "Show in the game's menu") } else { ("Hide", "Hide in the game's menu") };
    let dash_label = format!("{verb} {text} in the game's menu");
    dash.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, hidden, &dash_label));
    let dash = dash.on_hover_text(hover);
    remove.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Remove {text}")));
    if !ui.is_rect_visible(slot) {
        return OptionRow { rect: slot, handle, dash, remove };
    }
    use theme::*;
    let (fill, border) = match kind {
        _ if target => (SELECTED_FILL, GOLD),
        _ if lifted => (INSET, BORDER),
        ChipKind::Hidden => (INSET, EDGE_CONTROL),
        _ => (BG, EDGE_CONTROL),
    };
    let p = ui.painter();
    p.rect(rect, RADIUS, fill, edge(border), StrokeKind::Inside);
    if kind == ChipKind::LeftClick && !lifted {
        p.rect_filled(Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(3.0, rect.height() - 2.0)), 0.0, GOLD);
    }
    // ≡: three bars.
    let c = handle_r.center();
    let ink = if handle.hovered() || handle.dragged() { LABEL } else { MUTED };
    for dy in [-5.0, 0.0, 5.0] {
        p.hline((c.x - 7.0)..=(c.x + 7.0), c.y + dy, Stroke::new(2.0, ink));
    }
    // The eye, crossed out while the option is hidden.
    let ink = if dash.hovered() { LABEL } else { MUTED };
    paint_eye(p, dash_r.center(), ink, hidden);
    // ✕.
    let c = remove_r.center();
    let s = Stroke::new(2.0, if remove.hovered() { DANGER } else { MUTED });
    p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], s);
    p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], s);
    let ink = match kind {
        _ if lifted => muted_on(target),
        ChipKind::LeftClick => GOLD_INK,
        ChipKind::Hidden => muted_on(target),
        ChipKind::Add => MUTED,
        ChipKind::Normal => TEXT,
    };
    p.galley(pos2(handle_r.right() + theme::SPACE_XS, rect.center().y - g.size().y / 2.0), g, ink);
    for (resp, visual) in [(&handle, handle_v), (&dash, dash_v), (&remove, remove_v)] {
        focus_ring(ui, resp, visual);
    }
    OptionRow { rect: slot, handle, dash, remove }
}

/// An eye 16 wide about `c` (an almond and its pupil), with a slash through it when
/// `crossed`: painted shapes, no font glyph.
fn paint_eye(p: &egui::Painter, c: Pos2, ink: Color32, crossed: bool) {
    let s = Stroke::new(1.5, ink);
    let (w, h) = (8.0_f32, 5.0_f32);
    let arc = |sign: f32| -> Vec<Pos2> {
        (0..=12)
            .map(|k| {
                let t = -1.0 + 2.0 * k as f32 / 12.0;
                c + vec2(t * w, sign * h * (1.0 - t * t))
            })
            .collect()
    };
    p.add(egui::Shape::line(arc(-1.0), s));
    p.add(egui::Shape::line(arc(1.0), s));
    p.circle_filled(c, 2.5, ink);
    if crossed {
        p.line_segment([c + vec2(-7.0, 6.0), c + vec2(7.0, -6.0)], Stroke::new(2.0, ink));
    }
}

/// The painted size of a text button showing `g`.
fn button_visual(g: &Galley, min_width: f32) -> egui::Vec2 {
    vec2((g.size().x + theme::SPACE_L * 2.0).max(min_width), painted_h(theme::CONTROL_L, g.size().y))
}

/// The size of a button showing `g`: its hit slot (see [`touch_slot`]).
fn button_size(g: &Galley, min_width: f32) -> egui::Vec2 {
    button_visual(g, min_width).max(egui::Vec2::splat(min_touch()))
}

/// The height of a button (of one line of text).
pub(crate) fn button_height(ui: &Ui) -> f32 {
    button_size(&galley(ui, "0", font(ui, label_style()), 0.0), 0.0).y
}

/// The height of a wrapped row of buttons labelled `labels` in `width`.
pub(crate) fn button_row_height(ui: &Ui, labels: &[&str], width: f32) -> f32 {
    let gap = ui.spacing().item_spacing;
    let (mut x, mut rows, mut h) = (0.0, 1.0, 0.0f32);
    for l in labels {
        let s = button_size(&galley(ui, l, font(ui, label_style()), 0.0), 0.0);
        if x > 0.0 && x + s.x > width {
            rows += 1.0;
            x = 0.0;
        }
        x += s.x + gap.x;
        h = h.max(s.y);
    }
    rows * h + (rows - 1.0) * gap.y
}

/// How a button looks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Plain,
    /// The one main action of a view.
    Primary,
    /// Destroys something for good: red.
    Danger,
}

/// The ui's painter, but without the fade `Ui::disable` puts on everything: a disabled
/// widget paints its own disabled colours (see [`disabled_look`]), and a faded copy of
/// them would be darker than the palette says. An enabled ui's painter is kept as it
/// is, so a fading toast fades its buttons with it. (A disabled ui may be faded more
/// than once, so its fade can't be divided out: it goes whole; toasts hold no disabled
/// buttons.)
fn paint_as_is(ui: &Ui) -> egui::Painter {
    let mut p = ui.painter().clone();
    if !ui.is_enabled() {
        p.set_opacity(1.0);
    }
    p
}

/// Makes the egui widgets added to a disabled `ui` look like a disabled [`button`]: no
/// fill, the control edge at half strength, the disabled ink, and no fade on top. egui
/// disables a ui by halving the opacity of everything and still draws its widgets in
/// their usual (`inactive`) colours, so those are set here, and the fade is switched
/// off. Does nothing in an enabled ui.
pub fn disabled_look(ui: &mut Ui) {
    if ui.is_enabled() {
        return;
    }
    ui.set_opacity(1.0);
    let w = &mut ui.visuals_mut().widgets;
    for v in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active] {
        v.bg_fill = Color32::TRANSPARENT;
        v.weak_bg_fill = Color32::TRANSPARENT;
        v.bg_stroke = edge(theme::EDGE_CONTROL.gamma_multiply(0.5));
        v.fg_stroke = edge(theme::DISABLED_INK);
    }
}

/// How big a button is painted.
#[derive(Clone, Copy, PartialEq)]
enum Size {
    /// A text button: [`theme::CONTROL_L`] tall, in a touch-sized slot.
    Text,
    /// A boxed icon button: square, [`theme::CONTROL_M`], in a touch-sized slot.
    Icon,
    /// As big as its slot ([`action_button`]): the thumb's main action.
    Full,
}

/// Plain, primary and danger buttons; `min_width` widens it (text stays centred). `name`
/// is what assistive tech (and the UI tests) read; usually `text`.
fn any_button(ui: &mut Ui, text: &str, name: &str, look: Look, min_width: f32) -> Response {
    sized_button(ui, text, name, look, min_width, Size::Text).1
}

/// [`any_button`] painted `size` big; returns the painted rect too.
fn sized_button(ui: &mut Ui, text: &str, name: &str, look: Look, min_width: f32, size: Size) -> (Rect, Response) {
    let g = galley(ui, text, font(ui, label_style()), 0.0);
    let (rect, resp) = match size {
        Size::Full => ui.allocate_exact_size(button_size(&g, min_width), Sense::click()),
        Size::Text => touch_slot(ui, button_visual(&g, min_width), Sense::click()),
        Size::Icon => touch_slot(ui, egui::Vec2::splat(painted_h(theme::CONTROL_M, g.size().y)), Sense::click()),
    };
    if size != Size::Full {
        note_painted(ui, name, rect);
    }
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    if !ui.is_rect_visible(rect) {
        return (rect, resp);
    }
    let pressed = resp.is_pointer_button_down_on();
    let hovered = resp.hovered();
    focus_ring(ui, &resp, rect);
    use theme::*;
    let primary = look == Look::Primary;
    let enabled = ui.is_enabled();
    // A disabled button's edge at full strength: a primary's gold is for selection and
    // focus only, so a disabled primary gets the plain control edge.
    let disabled_edge = match look {
        Look::Plain | Look::Primary => EDGE_CONTROL,
        Look::Danger => DANGER,
    };
    let (fill, border, ink) = match (enabled, look) {
        // Disabled, whatever the look: no fill, the edge at half strength, the disabled
        // ink.
        (false, _) => (Color32::TRANSPARENT, disabled_edge.gamma_multiply(0.5), DISABLED_INK),
        (true, Look::Danger) if pressed => (INSET, DANGER, DANGER),
        (true, Look::Danger) if hovered => (DANGER_HOVER, DANGER, HEADING),
        (true, Look::Danger) => (DANGER_FILL, DANGER, HEADING),
        (true, _) if pressed => (INSET, LABEL, if primary { HEADING } else { GOLD_INK }),
        (true, Look::Primary) if hovered => (PRIMARY_HOVER, LABEL, HEADING),
        (true, Look::Primary) => (PRIMARY_FILL, PRIMARY_EDGE, HEADING),
        (true, Look::Plain) if hovered => (HOVER_FILL, LABEL, GOLD_INK),
        (true, Look::Plain) => (BG, EDGE_CONTROL, LABEL),
    };
    let p = paint_as_is(ui);
    p.rect(rect, RADIUS, fill, edge(border), StrokeKind::Inside);
    if primary && enabled && !pressed {
        p.hline(rect.x_range().shrink(1.0), rect.top() + 0.5, edge(PRIMARY_TOP));
    }
    p.galley(centred(rect, &g), g, ink);
    (rect, resp)
}

pub fn button(ui: &mut Ui, text: &str) -> Response {
    any_button(ui, text, text, Look::Plain, 0.0)
}

/// The one main action of a view.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    any_button(ui, text, text, Look::Primary, 0.0)
}

/// An action bar's main action: a primary button as wide as the bar, at most
/// [`ACTION_MAX_W`], centred in it.
pub fn action_button(ui: &mut Ui, text: &str) -> Response {
    let width = ui.available_width().min(ACTION_MAX_W);
    ui.vertical_centered(|ui| sized_button(ui, text, text, Look::Primary, width, Size::Full).1).inner
}

/// A button whose accessible name says more than its short `text`, e.g. "Game" read
/// as "Open Test Main · u0 game folder" in a list of accounts.
pub fn button_named(ui: &mut Ui, text: &str, name: &str) -> Response {
    any_button(ui, text, name, Look::Plain, 0.0)
}

/// The pencil button's text: room for the painted pencil.
const PENCIL_TEXT: &str = "    ";

/// How wide [`pencil_button`] is, so a row can keep room for it: its touch slot.
pub fn pencil_width() -> f32 {
    min_touch()
}

/// How wide a [`more_button`]'s slot is, so a row can place it before drawing it.
pub fn more_width(ui: &Ui) -> f32 {
    painted_h(theme::CONTROL_M, galley(ui, PENCIL_TEXT, font(ui, label_style()), 0.0).size().y).max(min_touch())
}

/// How wide a plain button reading `text` is, so a row can place it before drawing it.
pub fn button_width(ui: &Ui, text: &str) -> f32 {
    button_size(&galley(ui, text, font(ui, label_style()), 0.0), 0.0).x
}

/// The painted size of a [`pencil_button`].
fn pencil_visual() -> egui::Vec2 {
    egui::Vec2::splat(theme::CONTROL_M.min(min_touch()))
}

/// A pencil button (edit) at the right end of `band`, read out as `name`: the pencil
/// alone, with no box, on the band's centre line; on hover or press a fill behind it,
/// [`theme::CONTROL_M`] square. Its touch slot is [`min_touch`] square: centred on the
/// band, or in a band lower than that, ending with it and reaching up (so it stays off
/// the row below). The pencil is painted: not every font has "\u{270e}".
pub fn pencil_button(ui: &mut Ui, band: Rect, id: Id, name: &str) -> Response {
    let w = pencil_width();
    let top = (band.center().y - w / 2.0).min(band.bottom() - w);
    let slot = Rect::from_min_size(pos2(band.right() - w, top), egui::Vec2::splat(w));
    let rect = Rect::from_center_size(pos2(slot.center().x, band.center().y), pencil_visual());
    let resp = ui.interact(slot, id, Sense::click());
    paint_pencil(ui, rect, resp, name)
}

/// How far a [`pencil_button`]'s slot reaches above a band `band_h` high: what the band's
/// container must leave free above it.
pub fn pencil_reach(band_h: f32) -> f32 {
    (pencil_width() - band_h).max(0.0)
}

/// Paints the pencil into `rect` (with its hover fill and focus ring) and names `resp`.
fn paint_pencil(ui: &Ui, rect: Rect, resp: Response, name: &str) -> Response {
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let ink = if ui.is_enabled() { theme::TEXT } else { theme::DISABLED_INK };
    let c = rect.center();
    let p = paint_as_is(ui);
    if ui.is_enabled() && (resp.hovered() || resp.is_pointer_button_down_on()) {
        p.rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
    }
    focus_ring(ui, &resp, rect);
    // The body runs from the lower left to the upper right; a short stroke is the tip's base.
    p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], Stroke::new(3.0, ink));
    p.line_segment([c + vec2(-6.5, 6.5), c + vec2(-5.0, 5.0)], Stroke::new(1.5, ink));
    p.line_segment([c + vec2(-7.0, 7.0), c + vec2(-3.0, 7.0)], Stroke::new(1.0, ink));
    resp
}

/// A back button ("←"), read out as `name`. The arrow is painted, as the pencil is.
pub fn back_button(ui: &mut Ui, name: &str) -> Response {
    let (rect, resp) = sized_button(ui, PENCIL_TEXT, name, Look::Plain, 0.0, Size::Icon);
    let ink = if ui.is_enabled() { theme::TEXT } else { theme::DISABLED_INK };
    let c = rect.center();
    let p = paint_as_is(ui);
    let tip = c + vec2(-6.0, 0.0);
    let stroke = Stroke::new(2.0, ink);
    p.line_segment([tip, c + vec2(6.0, 0.0)], stroke);
    p.line_segment([tip, c + vec2(-1.0, -5.0)], stroke);
    p.line_segment([tip, c + vec2(-1.0, 5.0)], stroke);
    resp
}

/// An undo button ("↶"), read out as `name`. The arrow is painted: the fonts have no "↶".
pub fn undo_button(ui: &mut Ui, name: &str) -> Response {
    let (rect, resp) = sized_button(ui, PENCIL_TEXT, name, Look::Plain, 0.0, Size::Icon);
    let ink = if ui.is_enabled() { theme::TEXT } else { theme::DISABLED_INK };
    let c = rect.center() + vec2(0.0, 1.0);
    let r = 6.0;
    // An arc over the top from the right, ending at the left in an arrowhead pointing down.
    let arc = (0..=12)
        .map(|k| {
            let a = std::f32::consts::PI * k as f32 / 12.0;
            c + vec2(r * a.cos(), -r * a.sin())
        })
        .collect();
    let p = paint_as_is(ui);
    p.add(egui::Shape::line(arc, Stroke::new(2.0, ink)));
    let end = c + vec2(-r, 0.0);
    p.add(egui::Shape::convex_polygon(vec![end + vec2(-4.0, -1.0), end + vec2(4.0, -1.0), end + vec2(0.0, 5.0)], ink, Stroke::NONE));
    resp
}

/// A "⋯" button (for a [`more_menu`]), read out as `name`. The dots are painted: the
/// fonts have no "⋯".
pub fn more_button(ui: &mut Ui, name: &str) -> Response {
    let (rect, resp) = sized_button(ui, PENCIL_TEXT, name, Look::Plain, 0.0, Size::Icon);
    let ink = if ui.is_enabled() { theme::TEXT } else { theme::DISABLED_INK };
    let c = rect.center();
    for dx in [-6.0, 0.0, 6.0] {
        paint_as_is(ui).circle_filled(c + vec2(dx, 0.0), 1.8, ink);
    }
    resp
}

/// A red button for an action that destroys something for good.
pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    any_button(ui, text, text, Look::Danger, 0.0)
}

/// [`danger_button`] with a fuller accessible name, as [`button_named`].
pub fn danger_button_named(ui: &mut Ui, text: &str, name: &str) -> Response {
    any_button(ui, text, name, Look::Danger, 0.0)
}

/// A framed note in the danger colour: `text` wrapped to the room there is, then a plain
/// `button` (enabled when `enabled`) below it. Returns whether the button was pressed.
pub fn danger_note(ui: &mut Ui, text: &str, button_text: &str, enabled: bool) -> bool {
    let mut pressed = false;
    Frame::new()
        .fill(theme::DANGER_FILL)
        .stroke(edge(theme::DANGER))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::symmetric(theme::SPACE_M as i8, theme::SPACE_S as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(egui::RichText::new(text).color(theme::DANGER)).wrap());
            ui.add_space(theme::SPACE_XS);
            pressed = ui.add_enabled(enabled, |ui: &mut Ui| button(ui, button_text)).clicked();
        });
    pressed
}

/// A 16 px inset mark and a label that wraps to the
/// room left; the whole row is the tap target. Paints the mark's state with `mark`.
fn tick_row(ui: &mut Ui, on: bool, text: &str, kind: WidgetType, mark: impl FnOnce(&Painter, Rect, bool)) -> Response {
    let gap = theme::SPACE_S;
    let g = wrapped_galley(ui, text, font(ui, TextStyle::Body), ui.available_width() - 16.0 - gap);
    let size = vec2(16.0 + gap + g.size().x, g.size().y.max(min_touch()));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::selected(kind, ui.is_enabled(), on, text));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hovered = resp.hovered();
    focus_ring(ui, &resp, rect);
    let b = Rect::from_min_size(pos2(rect.left(), rect.center().y - 8.0), vec2(16.0, 16.0));
    mark(ui.painter(), b, hovered);
    let ink = if hovered { theme::TEXT } else { theme::LABEL };
    ui.painter().galley(pos2(b.right() + gap, rect.center().y - g.size().y / 2.0), g, ink);
    resp
}

fn mark_border(on: bool, hovered: bool) -> Color32 {
    if on {
        theme::GOLD
    } else if hovered {
        theme::HOVER_EDGE
    } else {
        theme::BORDER
    }
}

/// A 16 px inset box with a gold tick, and a label (wrapped if long).
pub fn checkbox(ui: &mut Ui, value: &mut bool, text: &str) -> Response {
    let on = *value;
    let mut resp = tick_row(ui, on, text, WidgetType::Checkbox, |p, b, hovered| {
        p.rect(b, theme::RADIUS, theme::INSET, edge(mark_border(on, hovered)), StrokeKind::Inside);
        if on {
            let tick = [b.min + vec2(3.5, 8.0), b.min + vec2(6.5, 11.0), b.min + vec2(12.5, 4.5)];
            p.add(Shape::line(tick.to_vec(), Stroke::new(2.0, theme::GOLD)));
        }
    });
    if resp.clicked() {
        *value = !on;
        resp.mark_changed();
    }
    resp
}

fn segment_id(base: Id, i: usize) -> Id {
    base.with(("segment", i))
}

/// Splits segments of widths `widths` into rows no wider than `room` (a segment wider
/// than `room` gets a row of its own); returns the index ranges of the rows.
fn segment_rows(widths: &[f32], room: f32) -> Vec<std::ops::Range<usize>> {
    let mut rows = Vec::new();
    let (mut start, mut w) = (0, 0.0);
    for (i, &sw) in widths.iter().enumerate() {
        if i > start && w + sw > room {
            rows.push(start..i);
            (start, w) = (i, 0.0);
        }
        w += sw;
    }
    rows.push(start..widths.len());
    rows
}

/// A row of joined segments in the pixel face (screens, and choices); the active one has
/// a gold border, gold ink and the selected fill. Returns true if the value changed. On
/// a narrow screen the padding shrinks first; if they still don't fit they wrap onto
/// more rows, each stretched to the same width.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    segmented_named(ui, value, options, str::to_owned)
}

/// [`segmented`] whose segments are read out as `name(label)`.
pub fn segmented_named<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)], name: impl Fn(&str) -> String) -> bool {
    let base = ui.next_auto_id();
    let f = font(ui, label_style());
    let galleys: Vec<_> = options.iter().map(|(_, l)| galley(ui, l, f.clone(), 0.0)).collect();
    let text_w: f32 = galleys.iter().map(|g| g.size().x).sum();
    let n = options.len().max(1) as f32;
    let room = ui.available_width();
    let pad = ((room - text_w) / (2.0 * n)).clamp(theme::SPACE_XS, theme::SPACE_M);
    let h = min_touch().max(theme::SPACE_XXL);
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + pad * 2.0).collect();
    let rows = segment_rows(&widths, room);
    let row_w = |r: &std::ops::Range<usize>| widths[r.clone()].iter().sum::<f32>();
    let total = rows.iter().map(row_w).fold(0.0, f32::max);
    let (rect, _) = ui.allocate_exact_size(vec2(total, h * rows.len() as f32), Sense::hover());
    ui.painter().rect(rect, theme::RADIUS, theme::BG, edge(theme::EDGE_CONTROL), StrokeKind::Inside);
    let mut cells = Vec::with_capacity(options.len());
    for (k, r) in rows.iter().enumerate() {
        let extra = (total - row_w(r)) / r.len().max(1) as f32;
        let top = rect.top() + k as f32 * h;
        if k > 0 {
            ui.painter().hline(rect.x_range(), top, edge(theme::BORDER));
        }
        let mut x = rect.left();
        for i in r.clone() {
            cells.push(Rect::from_min_size(pos2(x, top), vec2(widths[i] + extra, h)));
            x += widths[i] + extra;
        }
    }
    let mut changed = false;
    let mut rings = Vec::with_capacity(cells.len());
    for (i, (((v, _), g), r)) in options.iter().zip(galleys).zip(cells).enumerate() {
        let resp = ui.interact(r, segment_id(base, i), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, *value == *v, name(options[i].1)));
        if resp.clicked() && *value != *v {
            *value = *v;
            changed = true;
        }
        let (fill, border, ink) = if *value == *v {
            (theme::SELECTED_FILL, Some(theme::GOLD), theme::GOLD_INK)
        } else if resp.hovered() {
            (theme::HOVER_FILL, Some(theme::HOVER_EDGE), theme::TEXT)
        } else {
            (Color32::TRANSPARENT, None, theme::LABEL)
        };
        let p = ui.painter();
        p.rect_filled(r, 0.0, fill);
        if let Some(b) = border {
            p.rect_stroke(r, 0.0, edge(b), StrokeKind::Inside);
        }
        p.galley(centred(r, &g), g, ink);
        rings.push(resp);
    }
    // After every cell: a later cell's fill would cover an earlier cell's outside ring.
    for resp in &rings {
        focus_ring(ui, resp, resp.rect);
    }
    changed
}

/// Tabs with the active one in gold ink over a 2px gold underline (sub-tabs).
/// Read out as `name(label)`.
pub fn underline_tabs_named<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)], name: impl Fn(&str) -> String) -> bool {
    let base = ui.next_auto_id();
    let f = font(ui, label_style());
    let galleys: Vec<_> = options.iter().map(|(_, l)| galley(ui, l, f.clone(), 0.0)).collect();
    let h = min_touch().max(theme::SPACE_XXL);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, edge(theme::BORDER));
    let mut changed = false;
    let mut x = rect.left();
    for (i, ((v, _), g)) in options.iter().zip(galleys).enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2((g.size().x + 2.0 * theme::SPACE_M).max(min_touch()), h));
        x = r.right();
        let resp = ui.interact(r, segment_id(base, i), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, *value == *v, name(options[i].1)));
        if resp.clicked() && *value != *v {
            *value = *v;
            changed = true;
        }
        let active = *value == *v;
        let ink = if active {
            theme::GOLD_INK
        } else if resp.hovered() {
            theme::TEXT
        } else {
            theme::LABEL
        };
        let p = ui.painter();
        if active {
            let line = Rect::from_min_max(pos2(r.left() + 6.0, r.bottom() - 2.0), pos2(r.right() - 6.0, r.bottom()));
            p.rect_filled(line, 0.0, theme::GOLD);
        }
        p.galley(centred(r, &g), g, ink);
        focus_ring(ui, &resp, r);
    }
    changed
}

/// The width [`fold_button`] takes for `text`.
pub fn fold_button_width(ui: &Ui, text: &str) -> f32 {
    (galley(ui, text, font(ui, TextStyle::Body), 0.0).size().x + 2.0 * theme::SPACE_M).max(min_touch())
}

/// A button that shows or folds what it names (the swaps filters): `text` in a box
/// painted `height` tall (the height of the field beside it) in a touch-sized slot, filled
/// while `open`. Read out as `name`, its expanded state with it.
pub fn fold_button(ui: &mut Ui, text: &str, name: &str, open: bool, height: f32) -> Response {
    let g = galley(ui, text, font(ui, TextStyle::Body), 0.0);
    let visual = vec2(fold_button_width(ui, text), height);
    let (rect, resp) = touch_slot(ui, visual, Sense::click());
    note_painted(ui, name, rect);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_expanded(open));
    if ui.is_rect_visible(rect) {
        let (fill, line, ink) = if open {
            (theme::SELECTED_FILL, theme::EDGE_CONTROL, theme::HEADING)
        } else if resp.hovered() {
            (theme::HOVER_FILL, theme::LABEL, theme::TEXT)
        } else {
            (theme::BG, theme::EDGE_CONTROL, theme::LABEL)
        };
        ui.painter().rect(rect, theme::RADIUS, fill, edge(line), StrokeKind::Inside);
        ui.painter().galley(centred(rect, &g), g, ink);
        focus_ring(ui, &resp, rect);
    }
    resp
}

/// Filters (the lightest tab level): separate small pills in the sans, wrapping onto more
/// rows when they don't fit. The selected one is filled; no pill has a gold edge. Read out
/// as `name(label)`. Returns true if the value changed.
pub fn filter_pills<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)], name: impl Fn(&str) -> String) -> bool {
    let base = ui.next_auto_id();
    let f = font(ui, TextStyle::Body);
    let galleys: Vec<_> = options.iter().map(|(_, l)| galley(ui, l, f.clone(), 0.0)).collect();
    let room = ui.available_width();
    // Painted compact, each in a touch-sized hit slot; the slots sit side by side.
    let h = painted_h(theme::CONTROL_S, galleys.iter().map(|g| g.size().y).fold(0.0, f32::max));
    // Wrapped rows: bands [`row_touch`] high.
    let slot_h = h.max(row_touch());
    // Rows a slot apart, and at least a gap between the painted pills.
    let pitch = slot_h.max(h + theme::SPACE_S);
    let pad = if finger_sized() { theme::SPACE_M } else { theme::SPACE_L };
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + pad * 2.0).collect();
    // Place each pill's slot after the last, on a new row when it would pass `room`.
    let (mut x, mut y, mut right) = (0.0_f32, 0.0_f32, 0.0_f32);
    let mut places = Vec::with_capacity(widths.len());
    for &w in &widths {
        let w = w.max(min_touch());
        if x > 0.0 && x + w > room {
            (x, y) = (0.0, y + pitch);
        }
        places.push(vec2(x, y));
        x += w + theme::SPACE_S;
        right = right.max(x - theme::SPACE_S);
    }
    let (area, _) = ui.allocate_exact_size(vec2(right, y + slot_h), Sense::hover());
    let radius = (h / 2.0) as u8;
    let mut changed = false;
    let mut rings = Vec::new();
    for (i, (((v, _), g), (at, w))) in options.iter().zip(galleys).zip(places.into_iter().zip(widths)).enumerate() {
        let cell = Rect::from_min_size(area.min + at, vec2(w.max(min_touch()), slot_h));
        // A pill narrower than its slot is widened to it: pills stay SPACE_S apart.
        let r = Rect::from_center_size(cell.center(), vec2(cell.width(), h));
        let slot = touch_rect(r, cell);
        let resp = ui.interact(slot, segment_id(base, i), Sense::click());
        let label = name(options[i].1);
        note_painted(ui, &label, r);
        note_row_slot(ui, &label, slot);
        resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, *value == *v, &label));
        if resp.clicked() && *value != *v {
            *value = *v;
            changed = true;
        }
        let (fill, line, ink) = if *value == *v {
            (theme::SELECTED_FILL, theme::EDGE_CONTROL, theme::HEADING)
        } else if resp.hovered() {
            (Color32::TRANSPARENT, theme::LABEL, theme::TEXT)
        } else {
            (Color32::TRANSPARENT, theme::EDGE_CONTROL, theme::LABEL)
        };
        let p = ui.painter();
        p.rect(r, radius, fill, edge(line), StrokeKind::Inside);
        p.galley(centred(r, &g), g, ink);
        rings.push((resp, r));
    }
    // After every pill, so none paints over another's ring.
    for (resp, r) in &rings {
        focus_ring_rounded(ui, resp, *r, radius);
    }
    changed
}

/// A full-width header that opens and closes `add`; when open the title and
/// chevron are gold.
pub fn collapsible(ui: &mut Ui, id_salt: &str, title: &str, default_open: bool, add: impl FnOnce(&mut Ui)) -> Response {
    let id = ui.make_persistent_id(id_salt);
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(default_open);
    let h = min_touch().max(theme::SPACE_XXL);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, title));
    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    let hovered = resp.hovered();
    focus_ring(ui, &resp, rect);
    let (chevron, ink) = match (open, hovered) {
        (true, _) => (theme::GOLD, theme::GOLD),
        (false, true) => (theme::LABEL, theme::GOLD_INK),
        (false, false) => (theme::MUTED, theme::LABEL),
    };
    let g = galley(ui, title, font(ui, label_style()), 0.0);
    let p = ui.painter();
    if hovered {
        p.rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
    }
    let line = if open || hovered { theme::HOVER_EDGE } else { theme::BORDER };
    p.hline(rect.x_range(), rect.bottom() - 0.5, edge(line));
    let c = pos2(rect.left() + theme::SPACE_M, rect.center().y);
    let pts = if open {
        vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)]
    } else {
        vec![c + vec2(-2.0, -4.0), c + vec2(2.0, 0.0), c + vec2(-2.0, 4.0)]
    };
    p.add(Shape::line(pts, Stroke::new(2.0, chevron)));
    p.galley(pos2(rect.left() + theme::SPACE_XL, rect.center().y - g.size().y / 2.0), g, ink);
    if open {
        ui.add_space(theme::SPACE_S);
        add(ui);
        ui.add_space(theme::SPACE_XS);
    }
    resp
}

/// The screen's action: in the top bar's slot when `room` has one (`add` gets a `Ui` of
/// that rect), else in a bottom bar in BAR colour (inside `ui`, so it respects the safe
/// area). Then the job strip, if a job runs: directly above the bar.
pub fn action_bar(ui: &mut Ui, room: &Room, id: &str, add: impl FnOnce(&mut Ui)) {
    if let Some(slot) = room.top_slot {
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(slot).layout(egui::Layout::left_to_right(egui::Align::Center)));
        // Room for the focus ring; never over the screen below.
        child.set_clip_rect(slot.expand(2.0));
        add(&mut child);
    } else {
        let r = egui::Panel::bottom(Id::new(id))
            .frame(Frame::new().fill(theme::BAR).inner_margin(Margin::symmetric(theme::SPACE_M as i8, theme::SPACE_S as i8)))
            .resizable(false)
            .show(ui, |ui| {
                note_chrome(ui);
                ui.horizontal(add);
            });
        claim_bottom(ui.ctx(), r.response.rect.top());
    }
    session_bar::job_strip(ui, room);
}

/// The height of [`bottom_nav`].
pub fn bottom_nav_height() -> f32 {
    min_touch() + theme::SPACE_S
}

/// The phone's bottom navigation: equal cells, `min_touch() + SPACE_S` tall, each showing
/// its short text in the small sans (the pixel face's "Accounts" outgrows a 360 pt phone's
/// cell) and read out by its name. The shown one has gold ink
/// and a 2 pt gold line on top. Returns true if the value changed.
pub fn bottom_nav<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str, &str)]) -> bool {
    note_chrome(ui);
    let base = ui.next_auto_id();
    let h = bottom_nav_height();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let w = rect.width() / items.len().max(1) as f32;
    let f = font(ui, TextStyle::Small);
    let mut changed = false;
    let mut rings = Vec::with_capacity(items.len());
    for (i, (v, shown, name)) in items.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top()), vec2(w, h));
        let resp = ui.interact(r, segment_id(base, i), Sense::click());
        let selected = *value == *v;
        resp.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, selected, *name));
        if resp.clicked() && !selected {
            *value = *v;
            changed = true;
        }
        let ink = if selected {
            theme::GOLD_INK
        } else if resp.hovered() {
            theme::TEXT
        } else {
            theme::LABEL
        };
        let p = ui.painter();
        if resp.hovered() && !selected {
            p.rect_filled(r, 0.0, theme::HOVER_FILL);
        }
        if selected {
            p.rect_filled(Rect::from_min_size(r.min, vec2(w, 2.0)), 0.0, theme::GOLD);
        }
        let g = galley(ui, shown, f.clone(), 0.0);
        p.galley(centred(r, &g), g, ink);
        rings.push(resp);
    }
    // After every cell: a later cell's hover fill would cover an earlier cell's ring.
    for resp in &rings {
        focus_ring(ui, resp, resp.rect);
    }
    changed
}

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

/// A modal that only shows `body` (scrolled when taller than the screen allows), whose
/// own buttons act; its one button, Cancel, closes it. `true` once closed or dismissed.
pub fn list_dialog(ctx: &egui::Context, id: &str, title: &str, body: impl FnOnce(&mut Ui)) -> bool {
    dialog_choice(ctx, id, title, &[], true, false, None, Backdrop::Cancels, scrolled(body)).is_some()
}

/// [`list_dialog`] for a long list of `count` rows of the same height `row_h`: `header`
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
    dialog_choice(ctx, id, title, &[], true, false, None, Backdrop::Cancels, body).is_some()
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

/// [`dialog`] whose action is red but asks again before anything goes, so Cancel stays
/// a plain button and nothing is the default.
pub fn red_dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    red_label: &str,
    can_confirm: bool,
    backdrop: Backdrop,
    body: impl FnOnce(&mut Ui),
) -> Option<bool> {
    dialog_choice(ctx, id, title, &[red_label], can_confirm, false, Some(0), backdrop, scrolled(body)).map(|c| c == Some(0))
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

/// One Choose Option line: a white verb (red when it destroys something) and a gold target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub verb: String,
    pub target: Option<String>,
    /// The verb is in danger ink ("Delete").
    pub danger: bool,
    /// The one in use (the open account): gold on the selection fill, and not pickable.
    pub selected: bool,
}

impl MenuEntry {
    /// `verb` has no "…": the game's own menus never use one.
    pub fn new(verb: &str, target: Option<&str>) -> MenuEntry {
        debug_assert!(!verb.ends_with('\u{2026}'), "a Choose Option entry with a \"…\": {verb:?}");
        MenuEntry { verb: verb.to_owned(), target: target.map(str::to_owned), danger: false, selected: false }
    }

    /// An entry that destroys something: its verb is red.
    pub fn danger(verb: &str) -> MenuEntry {
        MenuEntry { danger: true, ..MenuEntry::new(verb, None) }
    }

    /// The entry for what is in use now: marked, and not pickable.
    pub fn selected(verb: &str) -> MenuEntry {
        MenuEntry { selected: true, ..MenuEntry::new(verb, None) }
    }

    /// "Verb target", as read out.
    pub fn label(&self) -> String {
        match &self.target {
            Some(t) => format!("{} {t}", self.verb),
            None => self.verb.clone(),
        }
    }
}

/// A tooltip's widest box on a wide screen, and the room its text leaves for the box's
/// padding (4 pt a side) and margins.
const TOOLTIP_MAX_W: f32 = 360.0;
const TOOLTIP_PAD: f32 = 16.0;

/// The near-black box of menus and tooltips.
fn dark_box() -> Frame {
    Frame::new()
        .fill(theme::MENU_FILL)
        .stroke(edge(theme::BORDER))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::same(theme::SPACE_XS as i8))
        .shadow(Shadow { offset: [0, 4], blur: 8, spread: 0, color: Color32::from_black_alpha(140) })
}

fn menu_row_id(popup: Id, i: usize) -> Id {
    popup.with(("row", i))
}

/// Where the menu of `popup` opens (stored when it is opened).
fn menu_pos_id(popup: Id) -> Id {
    popup.with("at")
}

/// Set while the press that opened `resp`'s menu by holding is still down or is
/// being released, so that release is not also a click.
fn hold_id(resp: &Response) -> Id {
    resp.id.with("held")
}

/// The pass in which a click on `resp` closed its open menu (that click is no tap).
fn closed_by_click_id(resp: &Response) -> Id {
    resp.id.with("menu-closed-by-click")
}

/// Is a touch on `resp` being held still for at least [`theme::LONG_PRESS`]? Asks
/// for a repaint while it might become one, so it fires without other input.
fn held_still(resp: &Response) -> bool {
    if !resp.is_pointer_button_down_on() {
        return false;
    }
    let slop = resp.ctx.options(|o| o.input_options.max_click_dist);
    let (touch, held, still) = resp.ctx.input(|i| {
        let p = &i.pointer;
        let held = p.press_start_time().map_or(0.0, |t| i.time - t);
        let still = match (p.press_origin(), p.latest_pos()) {
            (Some(a), Some(b)) => a.distance(b) <= slop,
            _ => false,
        };
        (i.any_touches(), held, still)
    });
    if !touch || !still {
        return false;
    }
    if held < theme::LONG_PRESS {
        resp.ctx.request_repaint_after_secs((theme::LONG_PRESS - held) as f32);
        return false;
    }
    true
}

/// Is the pointer here a finger? On the phone always (so the first touch counts too),
/// elsewhere once a touch screen has been used.
pub(crate) fn touch_screen(ctx: &egui::Context) -> bool {
    ctx.os() == egui::os::OperatingSystem::Android || ctx.input(|i| i.has_touch_screen())
}

/// The sense of something [`drag_gesture`] drags: `mouse` (its drag sense) with a mouse;
/// click only on a touch screen, so a swipe that starts on it goes to the enclosing
/// `ScrollArea` until a hold hands the drag over.
pub fn drag_sense(ui: &Ui, mouse: Sense) -> Sense {
    if touch_screen(ui.ctx()) {
        Sense::click()
    } else {
        mouse
    }
}

/// What a draggable's press is doing this frame (see [`drag_gesture`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragGesture {
    None,
    /// Held long enough: a move now drags it (painted lifted).
    Armed,
    /// The drag begins (one frame).
    Started,
    Dragging,
    /// The drag ends: drop it (one frame).
    Released,
}

/// Where a press on a draggable is, kept between frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    Waiting,
    Armed,
    Dragging,
    /// Moved too soon, or its menu opened: no drag this press.
    Off,
}

/// The scroll bar of a scroll area whose draggables drag at once (a hold of 0, touch):
/// shown at rest, slim at the content's edge, taking no width from it, so the layout is
/// the same whatever the hold. Ruling: its hit area is narrower than a finger (48 dp);
/// it is a second way to scroll, the first being a swipe that starts off the draggables
/// (an empty slot, a gap, the padding).
pub fn zero_hold_scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        floating: true,
        bar_width: 8.0,
        floating_allocated_width: 0.0,
        floating_width: 5.0,
        handle_min_length: 32.0,
        bar_inner_margin: 0.0,
        bar_outer_margin: 0.0,
        foreground_color: false,
        dormant_background_opacity: 0.0,
        dormant_handle_opacity: 1.0,
        active_background_opacity: 0.0,
        active_handle_opacity: 1.0,
        interact_background_opacity: 0.0,
        interact_handle_opacity: 1.0,
        ..egui::style::ScrollStyle::solid()
    }
}

#[cfg(test)]
fn bars_id() -> Id {
    Id::new("widgets-bars-shown")
}

/// Runs `add` (which shows one scroll area) with the scroll bar its draggables' `hold`
/// calls for: at 0 on a touch screen, [`zero_hold_scroll_style`]; otherwise egui's own.
pub fn hold_bars<R>(ui: &mut Ui, hold: DragHold, add: impl FnOnce(&mut Ui) -> R) -> R {
    let zero = touch_screen(ui.ctx()) && hold == DragHold::OFF;
    ui.scope(|ui| {
        if zero {
            ui.spacing_mut().scroll = zero_hold_scroll_style();
            #[cfg(test)]
            {
                let pass = ui.ctx().cumulative_pass_nr();
                ui.ctx().data_mut(|d| {
                    let (at, n) = d.get_temp_mut_or_default::<(u64, usize)>(bars_id());
                    if *at != pass {
                        *at = pass;
                        *n = 0;
                    }
                    *n += 1;
                });
            }
        }
        add(ui)
    })
    .inner
}

/// Tests: how many scroll areas showed [`zero_hold_scroll_style`] bars in the last pass.
#[cfg(test)]
pub(crate) fn bars_shown_for_test(ctx: &egui::Context) -> usize {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(u64, usize)>(bars_id())).filter(|(at, _)| *at + 1 >= pass).map(|(_, n)| n).unwrap_or_default()
}

/// Escape (or Back, which becomes one) while one of this caller's drags is in progress
/// (`dragging`): true, and the key is taken, so that press cancels the drag and nothing
/// else (no closing of a mode; see `App::back_fallback`). The caller drops its drag.
pub fn escape_cancels_drag(ctx: &egui::Context, dragging: bool) -> bool {
    dragging && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// [`drag_gesture_held`] with the default hold ([`DragHold::DEFAULT_MS`]): for what no
/// setting covers (the editor's ≡ handles).
pub fn drag_gesture(ui: &Ui, resp: &Response) -> DragGesture {
    drag_gesture_held(ui, resp, DragHold::default())
}

/// The one drag gesture for everything that can be dragged (sensed with [`drag_sense`]).
/// With a mouse it is egui's own drag. On a touch screen a press must be held still for
/// `hold` (the screen's "hold before dragging" setting) first: then it is `Armed` (taking the drag from the scroll area)
/// and the first move beyond the touch slop starts the drag. A move before that leaves
/// the touch to the scroll area. Armed, it stays armed until the release: a
/// [`choose_option_on_release`] menu opens only then, if it never moved. (A
/// [`choose_option`] menu opening while held, at [`theme::LONG_PRESS`], disarms it.)
/// Call it after the widget's menu.
pub fn drag_gesture_held(ui: &Ui, resp: &Response, hold_for: DragHold) -> DragGesture {
    let ctx = ui.ctx();
    if !touch_screen(ctx) {
        // A drag after a right-click opened the menu is no drag.
        return if resp.drag_started() && !menu_open(resp) {
            DragGesture::Started
        } else if resp.drag_stopped() {
            DragGesture::Released
        } else if resp.dragged() {
            DragGesture::Dragging
        } else {
            DragGesture::None
        };
    }
    let key = resp.id.with("drag-hold");
    let slop = ctx.options(|o| o.input_options.max_click_dist);
    let (pressed, touch, primary, held, moved) = ctx.input(|i| {
        let p = &i.pointer;
        let held = p.press_start_time().map_or(0.0, |t| i.time - t);
        let moved = match (p.press_origin(), p.latest_pos()) {
            (Some(a), Some(b)) => a.distance(b) > slop,
            _ => false,
        };
        (p.any_pressed(), i.any_touches(), p.primary_down(), held, moved)
    });
    // A new press starts over (state from an earlier one may linger).
    let hold = if pressed { None } else { ctx.data(|d| d.get_temp::<Hold>(key)) };
    // egui's own long touch (a still hold of 0.8 s) lets go of an armed press: take it
    // back, so a long hold still drags when it moves.
    let retaken = hold == Some(Hold::Armed) && primary && resp.long_touched();
    if retaken {
        ctx.set_dragged_id(resp.id);
    }
    if resp.drag_stopped() && !retaken {
        ctx.data_mut(|d| d.remove::<Hold>(key));
        return if hold == Some(Hold::Dragging) { DragGesture::Released } else { DragGesture::None };
    }
    if !resp.is_pointer_button_down_on() && !retaken {
        ctx.data_mut(|d| d.remove::<Hold>(key));
        return DragGesture::None;
    }
    let (next, gesture) = match hold.unwrap_or(Hold::Waiting) {
        Hold::Off => (Hold::Off, DragGesture::None),
        Hold::Dragging => (Hold::Dragging, DragGesture::Dragging),
        _ if menu_open(resp) => {
            if ctx.dragged_id() == Some(resp.id) {
                ctx.stop_dragging();
            }
            (Hold::Off, DragGesture::None)
        }
        Hold::Armed if moved => (Hold::Dragging, DragGesture::Started),
        Hold::Armed => (Hold::Armed, DragGesture::Armed),
        Hold::Waiting if moved => (Hold::Off, DragGesture::None),
        Hold::Waiting => {
            // A mouse on a touch screen needs no hold.
            let wait = if touch { hold_for.secs() } else { 0.0 };
            if !primary {
                // Only the primary button drags (a hybrid device's secondary press is a menu's).
                (Hold::Off, DragGesture::None)
            } else if held >= wait {
                // From the scroll area, which has had the press so far.
                ctx.set_dragged_id(resp.id);
                (Hold::Armed, DragGesture::Armed)
            } else {
                ctx.request_repaint_after_secs((wait - held) as f32);
                (Hold::Waiting, DragGesture::None)
            }
        }
    };
    ctx.data_mut(|d| d.insert_temp(key, next));
    if gesture == DragGesture::Armed {
        // Lifted: a gold ring says a move now drags it.
        ui.painter().rect_stroke(resp.rect, theme::RADIUS, Stroke::new(2.0, theme::GOLD), StrokeKind::Inside);
        // Painted lifted until the menu's hold time, when it may disarm; after that a
        // finger resting on a handle (no menu) needs no repaints.
        if held < theme::LONG_PRESS {
            ctx.request_repaint_after_secs((theme::LONG_PRESS - held) as f32);
        }
    }
    gesture
}

/// Is `resp`'s [`choose_option`] menu open? (A hold that opened it may turn into a
/// drag later; callers ignore that drag.)
pub fn menu_open(resp: &Response) -> bool {
    Popup::is_id_open(&resp.ctx, Popup::default_response_id(resp))
}

/// Was `resp` tapped/clicked, not counting the release of a hold that opened its
/// menu, nor a click that closed its open menu? Use it for the primary action of
/// anything that has a [`choose_option`] (call that first).
pub fn tapped(resp: &Response) -> bool {
    let pass = resp.ctx.cumulative_pass_nr();
    resp.clicked()
        && !resp.ctx.data(|d| d.get_temp::<bool>(hold_id(resp))).unwrap_or(false)
        && resp.ctx.data(|d| d.get_temp::<u64>(closed_by_click_id(resp))) != Some(pass)
}

/// The "Choose Option" menu of `resp`: opens at the pointer on a secondary click
/// (desktop), on [`menu_key`] under it, or when a touch is held still for [`theme::LONG_PRESS`]; releasing
/// that hold is not a click (see [`tapped`]). Returns the picked entry's index on
/// the frame it is clicked. "Cancel" is appended; it, a click on `resp` and a click
/// anywhere else close the menu. `entries` is only called while the menu is open.
pub fn choose_option(resp: &Response, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    menu(resp, MenuOpen::WhileHeld, entries)
}

/// [`choose_option`] for something [`drag_gesture`] drags. A secondary click opens it
/// at once, as there. On touch it never opens while the finger is down: it opens on
/// the release, at the press, if the press stayed within the touch slop and lasted
/// [`theme::LONG_PRESS`] (that release is not a tap). So a hold that moves drags.
pub fn choose_option_on_release(resp: &Response, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    menu(resp, MenuOpen::OnRelease, entries)
}

/// [`choose_option`] for a "⋯" button, which has no other action: a tap opens (and
/// closes) the menu too.
pub fn more_menu(resp: &Response, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    menu(resp, MenuOpen::Tap, entries)
}

/// [`more_menu`] for a dropdown (the session bar's account chip): it opens under `resp`,
/// at its left edge, whatever opened it (a tap, a click, Enter or Space).
pub fn dropdown_menu(resp: &Response, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    menu(resp, MenuOpen::Dropdown, entries)
}

/// How a touch opens a [`menu`] (a secondary click always does).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuOpen {
    /// [`MenuOpen::Tap`], opening under the widget.
    Dropdown,
    /// A still hold of [`theme::LONG_PRESS`], while the finger is down.
    WhileHeld,
    /// The release of such a hold (see [`choose_option_on_release`]).
    OnRelease,
    /// A tap toggles it, and a hold opens it while held.
    Tap,
}

/// A touch press on something whose menu opens on release, kept while the finger is
/// down: where and when it began, and whether it has left the touch slop.
#[derive(Debug, Clone, Copy)]
struct ReleaseHold {
    origin: Pos2,
    start: f64,
    moved: bool,
}

fn release_hold_id(resp: &Response) -> Id {
    resp.id.with("release-hold")
}

/// Under [`MenuOpen::OnRelease`]: follows a touch press on `resp`, and on its release
/// returns where to open the menu if the press was a still hold of [`theme::LONG_PRESS`].
fn released_still(resp: &Response) -> Option<Pos2> {
    let ctx = &resp.ctx;
    let key = release_hold_id(resp);
    let slop = ctx.options(|o| o.input_options.max_click_dist);
    let (pressed, released, down, touch, now, origin, latest, start) = ctx.input(|i| {
        let p = &i.pointer;
        (p.any_pressed(), p.any_released(), p.any_down(), i.any_touches(), i.time, p.press_origin(), p.latest_pos(), p.press_start_time())
    });
    // A new press starts over (state from an earlier one may linger).
    let mut hold = if pressed { None } else { ctx.data(|d| d.get_temp::<ReleaseHold>(key)) };
    // egui's own long touch (0.8 s) lets go of `resp`; the press is followed from its start.
    if hold.is_none() && touch && resp.is_pointer_button_down_on() {
        hold = origin.map(|origin| ReleaseHold { origin, start: start.unwrap_or(now), moved: false });
    }
    let mut hold = hold?;
    if down {
        if latest.is_some_and(|p| p.distance(hold.origin) > slop) {
            hold.moved = true;
        }
        ctx.data_mut(|d| d.insert_temp(key, hold));
        return None;
    }
    ctx.data_mut(|d| d.remove::<ReleaseHold>(key));
    (released && !hold.moved && now - hold.start >= theme::LONG_PRESS).then_some(hold.origin)
}

/// Shift+F10 pressed while `resp` has the focus: the keyboard's way to open its
/// [`choose_option`] menu (consumed, so it opens one menu). egui 0.35 has no key for the
/// keyboard's Menu key, so that key can't be read.
pub fn menu_key(resp: &Response) -> bool {
    resp.has_focus() && resp.ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10))
}

/// The Choose Option menu of `resp`, opened by a touch as `open` says.
fn menu(resp: &Response, open: MenuOpen, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    let ctx = &resp.ctx;
    let popup = Popup::default_response_id(resp);
    let hold = hold_id(resp);
    let tap_opens = matches!(open, MenuOpen::Tap | MenuOpen::Dropdown);
    let (down, pressed, released) = ctx.input(|i| (i.pointer.any_down(), i.pointer.any_pressed(), i.pointer.any_released()));
    // A new press starts over, in case no frame ran between the hold's release and it.
    let holding = !pressed && ctx.data(|d| d.get_temp::<bool>(hold)).unwrap_or(false);
    let on_release = if open == MenuOpen::OnRelease { released_still(resp) } else { None };
    let mut open_at = None;
    let mut started = false;
    let mut cmd = None;
    if let Some(at) = on_release.filter(|_| !holding) {
        // The release of a still hold: its menu, at the press, and no tap.
        ctx.data_mut(|d| d.insert_temp(hold, true));
        started = true;
        open_at = Some(at);
        cmd = Some(SetOpenCommand::Bool(true));
    } else if open != MenuOpen::OnRelease && !holding && held_still(resp) {
        ctx.data_mut(|d| d.insert_temp(hold, true));
        started = true;
        open_at = ctx.input(|i| i.pointer.press_origin());
        cmd = Some(SetOpenCommand::Bool(true));
    } else if open == MenuOpen::OnRelease && resp.long_touched() {
        // egui's own long touch, while the finger is down: the release decides.
    } else if menu_key(resp) {
        // The keyboard: under the widget, as a dropdown opens.
        open_at = Some(resp.rect.left_bottom());
        cmd = Some(SetOpenCommand::Bool(true));
    } else if resp.secondary_clicked() {
        // Also egui's own long-touch, which comes later than ours: keep the spot.
        if !holding {
            open_at = resp.interact_pointer_pos();
        }
        cmd = Some(SetOpenCommand::Bool(true));
    } else if resp.clicked() && !holding {
        if Popup::is_id_open(ctx, popup) {
            let pass = ctx.cumulative_pass_nr();
            ctx.data_mut(|d| d.insert_temp(closed_by_click_id(resp), pass));
        }
        if tap_opens {
            open_at = resp.interact_pointer_pos();
        }
        cmd = Some(if tap_opens { SetOpenCommand::Toggle } else { SetOpenCommand::Bool(false) });
    }
    if open == MenuOpen::Dropdown && cmd.is_some() {
        open_at = Some(resp.rect.left_bottom());
    }
    if let Some(at) = open_at {
        ctx.data_mut(|d| d.insert_temp(menu_pos_id(popup), at));
    }
    // The release of the hold must not close the menu it opened.
    let close = if (holding || started) && released { PopupCloseBehavior::IgnoreClicks } else { PopupCloseBehavior::CloseOnClick };
    if (holding || started) && released {
        ctx.request_repaint(); // so the next pass clears the flag
    } else if !(holding || started) || !down {
        ctx.data_mut(|d| d.remove::<bool>(hold));
    }
    let at = ctx.data(|d| d.get_temp(menu_pos_id(popup))).unwrap_or(resp.rect.center());
    let size = ctx.memory(|m| m.area_rect(popup)).map(|r| r.size());
    let (at, align) = place_popup(safe_rect(ctx), Rect::from_min_size(at, egui::Vec2::ZERO), 0.0, size);
    let mut picked = None;
    let menu = Popup::menu(resp)
        .open_memory(cmd)
        .close_behavior(close)
        .anchor(PopupAnchor::Position(at.min))
        .align(align)
        .align_alternatives(&[])
        .frame(dark_box());
    menu.show(|ui| {
        let mut rows = entries();
        let n = rows.len();
        rows.push(MenuEntry::new("Cancel", None));
        let f = font(ui, game_style());
        let pad = theme::SPACE_S;
        // A long entry wraps rather than running off the screen (the box's margin too).
        let text_max = popup_max_width(ctx) - 2.0 * (pad + theme::SPACE_XS);
        let galleys: Vec<_> = rows
            .iter()
            .map(|e| {
                let mut job = LayoutJob::default();
                let fmt = |color| TextFormat { font_id: f.clone(), color, ..Default::default() };
                let verb = if e.danger {
                    theme::DANGER
                } else if e.selected {
                    theme::GOLD_INK
                } else {
                    theme::MENU_VERB
                };
                job.append(&e.verb, 0.0, fmt(verb));
                if let Some(t) = &e.target {
                    job.append(t, 6.0, fmt(theme::GOLD_INK));
                }
                job.wrap.max_width = text_max;
                ui.painter().layout_job(job)
            })
            .collect();
        let head = galley(ui, "Choose Option", font(ui, label_style()), 0.0);
        let width = galleys.iter().map(|g| g.size().x).fold(head.size().x, f32::max) + pad * 2.0;
        let (hr, hresp) = ui.allocate_exact_size(vec2(width, head.size().y + theme::SPACE_M), Sense::hover());
        hresp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, "Choose Option"));
        ui.painter().galley(pos2(hr.left() + pad, hr.center().y - head.size().y / 2.0), head, theme::LABEL);
        ui.painter().hline(hr.x_range(), hr.bottom() - 0.5, edge(theme::BORDER));
        for (i, g) in galleys.into_iter().enumerate() {
            let h = min_touch().max(theme::SPACE_XXL).max(g.size().y + theme::SPACE_S);
            let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
            let selected = rows[i].selected;
            let row = ui.interact(rect, menu_row_id(popup, i), if selected { Sense::hover() } else { Sense::click() });
            if selected {
                row.widget_info(|| WidgetInfo::selected(WidgetType::Label, true, true, rows[i].label()));
                ui.painter().rect_filled(rect, 0.0, theme::SELECTED_FILL);
            } else {
                row.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, rows[i].label()));
            }
            if row.hovered() && !selected {
                ui.painter().rect_filled(rect, 0.0, theme::HOVER_FILL);
            }
            let pos = pos2(rect.left() + pad, rect.center().y - g.size().y / 2.0);
            ui.painter().galley(pos, g, theme::TEXT);
            if row.clicked() && i < n && !selected {
                picked = Some(i);
            }
        }
    });
    picked
}

/// A message in place of a screen's editor (nothing open, or the file can't be shown).
pub fn note(ui: &mut Ui, text: egui::RichText) {
    Frame::new().inner_margin(Margin::same(theme::SPACE_M as i8)).show(ui, |ui| {
        ui.label(text);
    });
}

/// Small muted text: a hint or a detail line.
pub fn muted(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).small().color(theme::MUTED));
}

/// A tooltip for `resp`: a dark box with a gold title and the body below. Shown on
/// hover with a mouse, and on press-and-hold on touch unless the hold opened a
/// menu (call [`choose_option`] for `resp` first), until the finger lets go or
/// moves off. On touch `resp` must sense clicks.
pub fn tooltip(resp: Response, title: &str, body: &str) -> Response {
    any_tooltip(resp, title, label_style(), body)
}

/// A [`tooltip`] whose title is data (an item's name): the readable sans.
pub fn item_tooltip(resp: Response, title: &str, body: &str) -> Response {
    any_tooltip(resp, title, TextStyle::Body, body)
}

/// A [`tooltip`] whose title is a game word (a tag name): the game face.
pub fn game_tooltip(resp: Response, title: &str, body: &str) -> Response {
    any_tooltip(resp, title, game_style(), body)
}

fn any_tooltip(resp: Response, title: &str, title_style: TextStyle, body: &str) -> Response {
    let ctx = resp.ctx.clone();
    let show = |t: egui::Tooltip| {
        let mut t = t;
        // egui gives a widget's tooltip the popup id of its menu; showing (or hiding)
        // the tooltip under that id would close a Choose Option menu just opened.
        t.popup = t.popup.id(resp.id.with("tooltip")).frame(dark_box());
        // Beside the widget, within the safe area where it fits.
        let size = ctx.memory(|m| m.area_rect(egui::Tooltip::tooltip_id(resp.id, 0))).map(|r| r.size());
        let (_, align) = place_popup(safe_rect(&ctx), resp.rect, theme::SPACE_XS, size);
        t.popup = t.popup.align(align).align_alternatives(&[]);
        t.show(|ui| {
            // Wraps within the screen (and stays compact on a wide one).
            let max = popup_max_width(ui.ctx()).min(TOOLTIP_MAX_W) - TOOLTIP_PAD;
            let g = wrapped_galley(ui, title, font(ui, title_style.clone()), max);
            let (r, t) = ui.allocate_exact_size(g.size() + vec2(8.0, 2.0), Sense::hover());
            t.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, title));
            ui.painter().galley(r.min + vec2(4.0, 1.0), g, theme::GOLD_INK);
            if !body.is_empty() {
                let g = wrapped_galley(ui, body, font(ui, TextStyle::Body), max);
                let (r, _) = ui.allocate_exact_size(g.size() + vec2(8.0, 2.0), Sense::hover());
                ui.painter().galley(r.min + vec2(4.0, 0.0), g, theme::TEXT);
            }
        });
    };
    if !ctx.input(|i| i.has_touch_screen()) {
        if !menu_open(&resp) {
            show(egui::Tooltip::for_enabled(&resp));
        }
        return resp;
    }
    let key = resp.id.with("held-tooltip");
    // Once the finger has left the slop the tooltip is off for the rest of the press,
    // though it comes back to where it began.
    let left = resp.id.with("tooltip-left");
    let down = ctx.input(|i| i.pointer.any_down());
    if !down {
        ctx.data_mut(|d| d.remove::<bool>(left));
    }
    let menu_open = Popup::is_id_open(&ctx, Popup::default_response_id(&resp));
    if held_still(&resp) && !menu_open && !ctx.data(|d| d.get_temp::<bool>(left)).unwrap_or(false) {
        ctx.data_mut(|d| d.insert_temp(key, true));
    }
    if ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) {
        // Until the finger lets go, or moves off (a held draggable then drags).
        let slop = ctx.options(|o| o.input_options.max_click_dist);
        let still = ctx.input(|i| match (i.pointer.press_origin(), i.pointer.latest_pos()) {
            (Some(a), Some(b)) => a.distance(b) <= slop,
            _ => true,
        });
        if down && still {
            show(egui::Tooltip::for_widget(&resp));
        } else {
            ctx.data_mut(|d| {
                d.remove::<bool>(key);
                if down {
                    d.insert_temp(left, true);
                }
            });
        }
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    use eframe::egui::{vec2, Event, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase};

    /// A headless egui with the theme applied and a clock.
    struct Harness {
        ctx: egui::Context,
        t: f64,
        size: egui::Vec2,
        /// The shapes of the last frame.
        shapes: Vec<egui::epaint::ClippedShape>,
        /// How soon the last frame asked to be repainted.
        repaint_in: std::time::Duration,
    }

    impl Harness {
        fn new() -> Harness {
            Harness::sized(vec2(400.0, 800.0))
        }

        fn sized(size: egui::Vec2) -> Harness {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            theme::install_fonts(&ctx, &crate::fonts::RsFonts::default(), crate::ui::theme::FontChoice::RuneScape);
            Harness { ctx, t: 0.0, size, shapes: Vec::new(), repaint_in: std::time::Duration::MAX }
        }

        fn run(&mut self, events: Vec<Event>, dt: f64, mut f: impl FnMut(&mut Ui)) {
            self.t += dt;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.t),
                events,
                ..Default::default()
            };
            let out = self.ctx.run_ui(raw, |ui| f(ui));
            self.repaint_in = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(std::time::Duration::MAX);
            self.shapes = out.shapes;
        }

        /// The texts of the last frame that reach past the screen's left or right edge.
        fn texts_off_screen(&self) -> Vec<String> {
            let mut out = Vec::new();
            for cs in &self.shapes {
                if let Shape::Text(t) = &cs.shape {
                    let r = t.visual_bounding_rect();
                    if r.left() < -0.5 || r.right() > self.size.x + 0.5 {
                        out.push(format!("{:?} at x {:.0}..{:.0}", t.galley.text(), r.left(), r.right()));
                    }
                }
            }
            out
        }

        fn rect(&self, id: egui::Id) -> Rect {
            self.ctx.read_response(id).unwrap_or_else(|| panic!("no widget {id:?}")).rect
        }

        /// Moves to `pos` and clicks `button` there, a frame per step; `f` draws each frame.
        fn click(&mut self, pos: Pos2, button: PointerButton, mut f: impl FnMut(&mut Ui)) {
            let b = |pressed| Event::PointerButton { pos, button, pressed, modifiers: Default::default() };
            self.run(vec![Event::PointerMoved(pos)], 0.05, &mut f);
            self.run(vec![b(true)], 0.05, &mut f);
            self.run(vec![b(false)], 0.05, &mut f);
        }
    }

    /// Text in the game's face that fits stays whole; too long, it is cut to the width
    /// with an ellipsis in the sans, in the colour of the text it follows.
    #[test]
    fn one_row_cuts_with_a_sans_ellipsis() {
        let mut h = Harness::new();
        h.run(vec![], 0.1, |ui| {
            let game = game_style().resolve(ui.style());
            let body = egui::TextStyle::Body.resolve(ui.style()).family;
            let mut job = LayoutJob::default();
            job.append("Deposit-All", 0.0, TextFormat::simple(game.clone(), theme::GOLD_INK));
            job.append(" \u{b7} Deposit-5 \u{b7} Deposit-10", 0.0, TextFormat::simple(game, theme::MUTED));
            let (whole, cut) = one_row(ui, job.clone(), 1000.0);
            assert!(!cut && whole.text() == job.text, "{:?}", whole.text());
            let (g, cut) = one_row(ui, job.clone(), 120.0);
            assert!(cut && g.size().x <= 120.0 + 0.5, "{:?} is {} wide", g.text(), g.size().x);
            assert!(g.text().ends_with(" \u{2026}") || g.text().ends_with('\u{2026}'), "{:?}", g.text());
            let last = g.job.sections.last().unwrap();
            assert_eq!(last.format.font_id.family, body, "the mark in the sans");
            assert_eq!(last.format.color, theme::MUTED, "in the colour of the text before it");
            assert!(job.text.starts_with(g.text().trim_end_matches('\u{2026}')), "{:?}", g.text());
        });
    }

    fn tabs_test(draw: fn(&mut Ui, &mut u8, &[(u8, &str)]) -> bool) {
        let opts = [(1u8, "One"), (2, "Two"), (3, "Three")];
        let mut h = Harness::new();
        let value = Cell::new(1u8);
        let changes = RefCell::new(Vec::new());
        let base = Cell::new(egui::Id::NULL);
        let frame = |ui: &mut Ui| {
            base.set(ui.next_auto_id());
            let mut v = value.get();
            changes.borrow_mut().push(draw(ui, &mut v, &opts));
            value.set(v);
        };
        h.run(vec![], 0.1, frame);
        let first = h.rect(segment_id(base.get(), 0)).center();
        let second = h.rect(segment_id(base.get(), 1)).center();
        changes.borrow_mut().clear();
        h.click(second, PointerButton::Primary, frame);
        assert_eq!(*changes.borrow(), [false, false, true]);
        assert_eq!(value.get(), 2);
        changes.borrow_mut().clear();
        h.click(second, PointerButton::Primary, frame);
        assert_eq!(*changes.borrow(), [false, false, false], "clicking the active one changes nothing");
        h.click(first, PointerButton::Primary, frame);
        assert_eq!(value.get(), 1);
    }

    #[test]
    fn segmented_click_changes_value() {
        tabs_test(segmented);
    }

    #[test]
    fn underline_tabs_click_changes_value() {
        tabs_test(|ui, v, o| underline_tabs_named(ui, v, o, |l| l.to_owned()));
    }

    fn entries() -> Vec<MenuEntry> {
        vec![
            MenuEntry::new("Remove", Some("Rune pouch")),
            MenuEntry::new("Examine", Some("Rune pouch")),
        ]
    }

    /// Draws a button with a Choose Option menu; records its id and what was picked.
    fn menu_frame<'a>(id: &'a mut egui::Id, picked: &'a mut Vec<Option<usize>>) -> impl FnMut(&mut Ui) + 'a {
        move |ui: &mut Ui| {
            ui.add_space(40.0);
            let r = ui.button("Rune pouch");
            *id = r.id;
            picked.push(choose_option(&r, entries));
        }
    }

    fn is_open(h: &Harness, id: egui::Id) -> bool {
        egui::Popup::is_id_open(&h.ctx, id.with("popup"))
    }

    #[test]
    fn choose_option_secondary_click_opens_and_picks() {
        let mut h = Harness::new();
        let (mut id, mut picked) = (egui::Id::NULL, Vec::new());
        h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
        let button = h.rect(id).center();
        h.click(button, PointerButton::Secondary, menu_frame(&mut id, &mut picked));
        h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
        assert!(is_open(&h, id), "secondary click opens the menu");
        let popup = id.with("popup");
        for i in 0..3 {
            assert!(h.ctx.read_response(menu_row_id(popup, i)).is_some(), "row {i} (2 entries + Cancel)");
        }
        let row1 = h.rect(menu_row_id(popup, 1)).center();
        picked.clear();
        h.click(row1, PointerButton::Primary, menu_frame(&mut id, &mut picked));
        assert_eq!(picked, [None, None, Some(1)]);
        h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
        assert!(!is_open(&h, id), "picking closes the menu");

        h.click(button, PointerButton::Secondary, menu_frame(&mut id, &mut picked));
        h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
        assert!(is_open(&h, id));
        let cancel = h.rect(menu_row_id(popup, 2)).center();
        picked.clear();
        h.click(cancel, PointerButton::Primary, menu_frame(&mut id, &mut picked));
        h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
        assert!(picked.iter().all(Option::is_none), "Cancel picks nothing: {picked:?}");
        assert!(!is_open(&h, id), "Cancel closes the menu");
    }

    #[test]
    fn choose_option_long_press_opens_on_touch() {
        let mut h = Harness::new();
        let (mut id, mut picked) = (egui::Id::NULL, Vec::new());
        h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
        let pos = h.rect(id).center();
        let touch = |phase| Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos,
            force: None,
        };
        let press = Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Default::default() };
        h.run(vec![touch(TouchPhase::Start), Event::PointerMoved(pos), press], 0.05, menu_frame(&mut id, &mut picked));
        for _ in 0..6 {
            h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
        }
        assert!(is_open(&h, id), "held 600 ms without moving opens the menu");
        assert!(picked.iter().all(Option::is_none));
    }

    /// What the two-button frame saw on one pass.
    #[derive(Default, Clone, Copy, Debug, PartialEq)]
    struct Seen {
        tapped: bool,
        other_clicked: bool,
    }

    /// A button with a Choose Option menu above a plain "Other" button.
    fn pair_frame<'a>(ids: &'a mut (egui::Id, egui::Id), seen: &'a mut Vec<Seen>) -> impl FnMut(&mut Ui) + 'a {
        move |ui: &mut Ui| {
            ui.add_space(40.0);
            let r = ui.button("Rune pouch");
            choose_option(&r, entries);
            let tapped = tapped(&r);
            ui.add_space(200.0);
            let o = ui.button("Other");
            *ids = (r.id, o.id);
            seen.push(Seen { tapped, other_clicked: o.clicked() });
        }
    }

    fn touch_at(pos: Pos2, phase: TouchPhase) -> Event {
        Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: None }
    }

    fn button_at(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }
    }

    /// Touches `pos`, holds it for `secs` (frames of 0.1 s) and lets go.
    fn touch_hold(h: &mut Harness, pos: Pos2, secs: f64, mut f: impl FnMut(&mut Ui)) {
        h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), button_at(pos, true)], 0.05, &mut f);
        for _ in 0..(secs / 0.1).round() as usize {
            h.run(vec![], 0.1, &mut f);
        }
        h.run(vec![touch_at(pos, TouchPhase::End), button_at(pos, false), Event::PointerGone], 0.05, &mut f);
        h.run(vec![], 0.1, &mut f);
    }

    /// A menu as a draggable runs it: [`choose_option_on_release`] or [`choose_option`].
    type MenuFn = fn(&Response, fn() -> Vec<MenuEntry>) -> Option<usize>;

    fn on_release(r: &Response, e: fn() -> Vec<MenuEntry>) -> Option<usize> {
        choose_option_on_release(r, e)
    }

    fn while_held(r: &Response, e: fn() -> Vec<MenuEntry>) -> Option<usize> {
        choose_option(r, e)
    }

    /// What the draggable square saw on one pass.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct DragSeen {
        gesture: DragGesture,
        tapped: bool,
        picked: Option<usize>,
        /// Its menu was open after the pass.
        open: bool,
    }

    /// A draggable square on a touch phone, with its menu run by `menu`; records its id
    /// and what each frame saw.
    fn menu_drag_frame<'a>(menu: MenuFn, id: &'a mut egui::Id, seen: &'a mut Vec<DragSeen>) -> impl FnMut(&mut Ui) + 'a {
        move |ui: &mut Ui| {
            ui.ctx().set_os(egui::os::OperatingSystem::Android);
            ui.add_space(40.0);
            let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), drag_sense(ui, Sense::click_and_drag()));
            *id = r.id;
            let picked = menu(&r, entries);
            let gesture = drag_gesture_held(ui, &r, test_hold(ui.ctx()));
            let tapped = tapped(&r);
            seen.push(DragSeen { gesture, tapped, picked, open: menu_open(&r) });
        }
    }

    /// A draggable square on a touch phone whose menu opens on release; records its id
    /// and each frame's gesture.
    fn drag_frame<'a>(id: &'a mut egui::Id, seen: &'a mut Vec<DragGesture>) -> impl FnMut(&mut Ui) + 'a {
        move |ui: &mut Ui| {
            ui.ctx().set_os(egui::os::OperatingSystem::Android);
            ui.add_space(40.0);
            let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), drag_sense(ui, Sense::click_and_drag()));
            *id = r.id;
            choose_option_on_release(&r, entries);
            seen.push(drag_gesture_held(ui, &r, test_hold(ui.ctx())));
        }
    }

    /// Touches the square, holds it still for `hold` s (frames of 0.05 s), then moves
    /// it down by each of `moves` (a frame each) and lets go where it is; returns what
    /// was seen from the touch on.
    fn touch_sequence(menu: MenuFn, hold: f64, moves: &[f32]) -> Vec<DragSeen> {
        touch_sequence_with(DragHold::default(), menu, hold, moves)
    }

    /// Makes `hold` the hold the test squares of `h`'s context drag with.
    fn set_hold(h: &Harness, hold: DragHold) {
        h.ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-hold"), hold));
    }

    /// The hold [`set_hold`] gave (Short unless set).
    fn test_hold(ctx: &egui::Context) -> DragHold {
        ctx.data(|d| d.get_temp(egui::Id::new("test-hold"))).unwrap_or_default()
    }

    /// [`touch_sequence`] with "Hold before dragging" set to `setting`.
    fn touch_sequence_with(setting: DragHold, menu: MenuFn, hold: f64, moves: &[f32]) -> Vec<DragSeen> {
        let mut h = Harness::new();
        set_hold(&h, setting);
        let (mut id, mut seen) = (egui::Id::NULL, Vec::new());
        h.run(vec![], 0.1, menu_drag_frame(menu, &mut id, &mut seen));
        let pos = h.rect(id).center();
        seen.clear();
        h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), button_at(pos, true)], 0.05, menu_drag_frame(menu, &mut id, &mut seen));
        for _ in 0..(hold / 0.05).round() as usize {
            h.run(vec![], 0.05, menu_drag_frame(menu, &mut id, &mut seen));
        }
        let mut end = pos;
        for &dy in moves {
            end = pos + vec2(0.0, dy);
            h.run(vec![touch_at(end, TouchPhase::Move), Event::PointerMoved(end)], 0.05, menu_drag_frame(menu, &mut id, &mut seen));
        }
        h.run(vec![touch_at(end, TouchPhase::End), button_at(end, false), Event::PointerGone], 0.05, menu_drag_frame(menu, &mut id, &mut seen));
        h.run(vec![], 0.1, menu_drag_frame(menu, &mut id, &mut seen));
        seen
    }

    /// Touches the square, holds it still for `hold` s (frames of 0.05 s), then moves
    /// 30 points over two frames; returns the gestures seen from the touch on.
    fn touch_drag_gestures(hold: f64) -> Vec<DragGesture> {
        touch_drag_gestures_with(DragHold::default(), hold)
    }

    /// [`touch_drag_gestures`] with "Hold before dragging" set to `setting`.
    fn touch_drag_gestures_with(setting: DragHold, hold: f64) -> Vec<DragGesture> {
        let mut h = Harness::new();
        set_hold(&h, setting);
        let (mut id, mut seen) = (egui::Id::NULL, Vec::new());
        h.run(vec![], 0.1, drag_frame(&mut id, &mut seen));
        let pos = h.rect(id).center();
        seen.clear();
        h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), button_at(pos, true)], 0.05, drag_frame(&mut id, &mut seen));
        for _ in 0..(hold / 0.05).round() as usize {
            h.run(vec![], 0.05, drag_frame(&mut id, &mut seen));
        }
        for dy in [15.0, 30.0] {
            let p = pos + vec2(0.0, dy);
            h.run(vec![touch_at(p, TouchPhase::Move), Event::PointerMoved(p)], 0.05, drag_frame(&mut id, &mut seen));
        }
        let end = pos + vec2(0.0, 30.0);
        h.run(vec![touch_at(end, TouchPhase::End), button_at(end, false), Event::PointerGone], 0.05, drag_frame(&mut id, &mut seen));
        seen
    }

    #[test]
    fn touch_drag_arms_after_a_250_ms_hold() {
        use DragGesture::*;
        let seen = touch_drag_gestures(0.3);
        // seen[k]: held k × 0.05 s, then two moves and the release.
        assert_eq!(seen[..5], [None; 5], "not armed before 0.25 s: {seen:?}");
        assert_eq!(seen[6..], [Armed, Started, Dragging, Released], "{seen:?}");
    }

    /// A draggable with no menu (a handle), on a touch phone.
    fn handle_frame<'a>(id: &'a mut egui::Id, seen: &'a mut Vec<DragGesture>) -> impl FnMut(&mut Ui) + 'a {
        move |ui: &mut Ui| {
            ui.ctx().set_os(egui::os::OperatingSystem::Android);
            ui.add_space(40.0);
            let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), drag_sense(ui, Sense::click_and_drag()));
            *id = r.id;
            seen.push(drag_gesture_held(ui, &r, test_hold(ui.ctx())));
        }
    }

    #[test]
    fn an_armed_handle_stops_asking_for_repaints_after_the_menu_time() {
        let mut h = Harness::new();
        let (mut id, mut seen) = (egui::Id::NULL, Vec::new());
        h.run(vec![], 0.1, handle_frame(&mut id, &mut seen));
        let pos = h.rect(id).center();
        h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), button_at(pos, true)], 0.05, handle_frame(&mut id, &mut seen));
        for _ in 0..6 {
            h.run(vec![], 0.05, handle_frame(&mut id, &mut seen));
        }
        assert_eq!(seen.last(), Some(&DragGesture::Armed), "{seen:?}");
        assert!(h.repaint_in < std::time::Duration::from_millis(300), "still waiting for the menu time: {:?}", h.repaint_in);
        for _ in 0..8 {
            h.run(vec![], 0.05, handle_frame(&mut id, &mut seen));
        }
        assert_eq!(seen.last(), Some(&DragGesture::Armed), "{seen:?}");
        // egui's own click timer may ask for a later repaint; ours was an immediate one.
        assert!(h.repaint_in >= std::time::Duration::from_millis(30), "a resting finger on a handle asks for no repaints of its own: {:?}", h.repaint_in);
    }

    #[test]
    fn a_secondary_press_never_arms() {
        let mut h = Harness::new();
        let (mut id, mut seen) = (egui::Id::NULL, Vec::new());
        h.run(vec![], 0.1, handle_frame(&mut id, &mut seen));
        let pos = h.rect(id).center();
        let secondary = |pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Default::default() };
        seen.clear();
        h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), secondary(true)], 0.05, handle_frame(&mut id, &mut seen));
        for _ in 0..8 {
            h.run(vec![], 0.05, handle_frame(&mut id, &mut seen));
        }
        assert!(seen.iter().all(|g| *g == DragGesture::None), "{seen:?}");
    }

    /// "Hold before dragging: Off": a move past the slop drags at once; a quick tap is
    /// still a tap, and a still hold still opens the menu on its release.
    #[test]
    fn hold_off_drags_at_once_and_keeps_taps_and_menus() {
        use DragGesture::*;
        let seen = touch_drag_gestures_with(DragHold::OFF, 0.0);
        assert!(seen.ends_with(&[Started, Dragging, Released]), "{seen:?}");
        let seen = touch_sequence_with(DragHold::OFF, on_release, 0.05, &[]);
        assert_eq!(seen.iter().filter(|s| s.tapped).count(), 1, "a tap: {seen:?}");
        assert!(seen.iter().all(|s| !s.open && s.gesture != Started), "{seen:?}");
        let seen = touch_sequence_with(DragHold::OFF, on_release, 0.6, &[]);
        assert!(seen.last().unwrap().open, "the menu on the release: {seen:?}");
        assert!(seen.iter().all(|s| !s.tapped && s.gesture != Started), "{seen:?}");
    }

    /// "Long": armed after 0.5 s, not at 0.25 s.
    #[test]
    fn hold_long_arms_after_500_ms() {
        use DragGesture::*;
        let seen = touch_drag_gestures_with(DragHold::from_ms(500).unwrap(), 0.3);
        assert!(seen.iter().all(|g| *g == None), "not armed at 0.3 s: {seen:?}");
        let seen = touch_drag_gestures_with(DragHold::from_ms(500).unwrap(), 0.55);
        assert!(seen.ends_with(&[Started, Dragging, Released]), "{seen:?}");
        assert_eq!(DragHold::default().ms(), 250);
        assert_eq!([DragHold::OFF.secs(), DragHold::default().secs(), DragHold::from_ms(500).unwrap().secs()], [0.0, 0.25, 0.5]);
        assert_eq!(DragHold::from_ms(1000).map(DragHold::ms), Some(1000));
        assert!(DragHold::from_ms(1001).is_none(), "0 to 1000 ms");
    }

    /// At 0 on a touch screen, swipes on items drag them: the scroll bar shows at rest,
    /// slim at the edge, takes no width from the items, and dragging it scrolls.
    #[test]
    fn hold_zero_scroll_bar_shows_and_scrolls_on_touch() {
        let mut h = Harness::new();
        let offset = Cell::new(0.0);
        let items = RefCell::new(Vec::new());
        let frame = |ui: &mut Ui| {
            ui.ctx().set_os(egui::os::OperatingSystem::Android);
            items.borrow_mut().clear();
            let out = hold_bars(ui, test_hold(ui.ctx()), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for _ in 0..40 {
                        let (_, r) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), drag_sense(ui, Sense::click_and_drag()));
                        drag_gesture_held(ui, &r, test_hold(ui.ctx()));
                        items.borrow_mut().push(r.rect);
                    }
                })
            });
            offset.set(out.state.offset.y);
        };
        h.run(vec![], 0.1, frame);
        let at_250 = items.borrow().clone();
        assert_eq!(bars_shown_for_test(&h.ctx), 0, "egui's own bar at 250");
        set_hold(&h, DragHold::OFF);
        h.run(vec![], 0.1, frame);
        h.run(vec![], 0.1, frame);
        assert_eq!(*items.borrow(), at_250, "the same width at 0");
        assert_eq!(bars_shown_for_test(&h.ctx), 1);
        let style = zero_hold_scroll_style();
        assert!(style.floating && style.floating_allocated_width == 0.0, "takes no width: {style:?}");
        assert!((4.0..=6.0).contains(&style.floating_width) && style.dormant_handle_opacity > 0.0, "slim, shown at rest: {style:?}");
        assert_eq!(h.ctx.global_style().spacing.scroll, egui::style::ScrollStyle::default(), "only that scroll area's style");
        // Down the bar at the very edge.
        let from = pos2(h.size.x - 2.0, 30.0);
        h.run(vec![touch_at(from, TouchPhase::Start), Event::PointerMoved(from), button_at(from, true)], 0.05, frame);
        for dy in [20.0, 60.0, 120.0] {
            let p = from + vec2(0.0, dy);
            h.run(vec![touch_at(p, TouchPhase::Move), Event::PointerMoved(p)], 0.05, frame);
        }
        let end = from + vec2(0.0, 120.0);
        h.run(vec![touch_at(end, TouchPhase::End), button_at(end, false), Event::PointerGone], 0.05, frame);
        h.run(vec![], 0.1, frame);
        assert!(offset.get() > 100.0, "the bar scrolled: {}", offset.get());
    }

    #[test]
    fn touch_moved_before_250_ms_is_no_drag() {
        let seen = touch_drag_gestures(0.1);
        assert!(seen.iter().all(|g| *g == DragGesture::None), "{seen:?}");
    }

    /// A draggable whose menu opens while held: the menu at 0.5 s disarms the hold.
    #[test]
    fn while_held_menu_disarms_at_500_ms() {
        let seen = touch_sequence(while_held, 0.6, &[15.0, 30.0]);
        assert!(seen.iter().all(|s| s.gesture != DragGesture::Started), "{seen:?}");
        assert!(seen.iter().any(|s| s.open), "the menu opened while held: {seen:?}");
    }

    /// Held still for 0.6 s and let go: the menu opens on the release, not before; the
    /// release is no tap and picks nothing.
    #[test]
    fn release_menu_opens_on_a_still_release_after_500_ms() {
        let seen = touch_sequence(on_release, 0.6, &[]);
        let (held, after) = seen.split_at(seen.len() - 2);
        assert!(held.iter().all(|s| !s.open), "not open while held: {seen:?}");
        assert!(after.iter().all(|s| s.open), "open after the release: {seen:?}");
        assert!(seen.iter().all(|s| !s.tapped && s.picked.is_none()), "{seen:?}");
        assert_eq!(held.last().map(|s| s.gesture), Some(DragGesture::Armed), "still armed at the release: {seen:?}");
    }

    /// Held for 0.6 s, then moved: it drags, and the menu never opens.
    #[test]
    fn release_menu_hold_then_move_drags() {
        use DragGesture::*;
        let seen = touch_drag_gestures(0.6);
        assert!(seen.ends_with(&[Started, Dragging, Released]), "{seen:?}");
        let seen = touch_sequence(on_release, 0.6, &[15.0, 30.0]);
        assert!(seen.iter().all(|s| !s.open && !s.tapped), "{seen:?}");
        assert_eq!(seen.iter().filter(|s| s.gesture == Started).count(), 1, "{seen:?}");
    }

    /// Past egui's own long-touch time (0.8 s) a held, armed square still drags.
    #[test]
    fn release_menu_hold_past_egui_long_touch_then_move_drags() {
        let seen = touch_sequence(on_release, 1.0, &[15.0, 30.0]);
        assert!(seen.iter().all(|s| !s.open), "{seen:?}");
        let g: Vec<_> = seen.iter().map(|s| s.gesture).collect();
        assert!(g.contains(&DragGesture::Started) && g.contains(&DragGesture::Released), "{g:?}");
        // And let go still after 1 s: the menu.
        let seen = touch_sequence(on_release, 1.0, &[]);
        assert!(seen.last().unwrap().open, "{seen:?}");
    }

    /// Let go after 0.3 s: a tap, and no menu.
    #[test]
    fn release_menu_short_hold_is_a_tap() {
        let seen = touch_sequence(on_release, 0.3, &[]);
        assert_eq!(seen.iter().filter(|s| s.tapped).count(), 1, "{seen:?}");
        assert!(seen.iter().all(|s| !s.open), "{seen:?}");
    }

    /// The touch slop is egui's click distance.
    fn slop() -> f32 {
        egui::InputOptions::default().max_click_dist
    }

    #[test]
    fn drift_within_slop_still_opens_the_menu_on_release() {
        let half = slop() / 2.0;
        // Drifts half the slop over the 0.6 s hold.
        let seen = touch_sequence(on_release, 0.3, &[half / 2.0, half, half, half, half, half]);
        assert!(seen[..seen.len() - 2].iter().all(|s| !s.open), "not while held: {seen:?}");
        assert!(seen.last().unwrap().open, "a drift within the slop: {seen:?}");
        assert!(seen.iter().all(|s| s.gesture != DragGesture::Started && !s.tapped), "{seen:?}");
        // Past the slop once armed: a drag.
        let seen = touch_sequence(on_release, 0.3, &[slop() + 2.0, slop() + 10.0]);
        assert!(seen.iter().any(|s| s.gesture == DragGesture::Started), "{seen:?}");
        assert!(seen.iter().all(|s| !s.open), "{seen:?}");
        // Past the slop before arming: neither (the scroll area's).
        let seen = touch_sequence(on_release, 0.1, &[slop() + 2.0, slop() + 10.0]);
        assert!(seen.iter().all(|s| s.gesture == DragGesture::None && !s.open && !s.tapped), "{seen:?}");
    }

    /// A draggable's tooltip shows while it is held still, and goes once the hold drags.
    #[test]
    fn a_held_tooltip_goes_when_the_hold_drags() {
        let mut h = Harness::new();
        let id = Cell::new(egui::Id::NULL);
        let frame = |ui: &mut Ui| {
            ui.ctx().set_os(egui::os::OperatingSystem::Android);
            ui.add_space(40.0);
            let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), drag_sense(ui, Sense::click_and_drag()));
            id.set(r.id);
            choose_option_on_release(&r, entries);
            let r = tooltip(r, "Left-click", "A left-click picks this option.");
            drag_gesture_held(ui, &r, test_hold(ui.ctx()));
        };
        let shown = |h: &Harness| h.shapes.iter().any(|cs| matches!(&cs.shape, Shape::Text(t) if t.galley.text() == "Left-click"));
        h.run(vec![], 0.1, frame);
        let pos = h.rect(id.get()).center();
        h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), button_at(pos, true)], 0.05, frame);
        for _ in 0..12 {
            h.run(vec![], 0.05, frame);
        }
        assert!(shown(&h), "shown while held still");
        for dy in [15.0, 30.0] {
            let p = pos + vec2(0.0, dy);
            h.run(vec![touch_at(p, TouchPhase::Move), Event::PointerMoved(p)], 0.05, frame);
        }
        assert!(!shown(&h), "gone while it drags");
        // Back at where it began, still down: it stays gone for the press.
        h.run(vec![touch_at(pos, TouchPhase::Move), Event::PointerMoved(pos)], 0.05, frame);
        for _ in 0..4 {
            h.run(vec![], 0.05, frame);
        }
        assert!(!shown(&h), "gone for the rest of the press");
    }

    #[test]
    fn release_menu_secondary_click_opens_at_once() {
        // A mouse on the desktop.
        let mut h = Harness::new();
        let (id, seen) = (Cell::new(egui::Id::NULL), RefCell::new(Vec::new()));
        let frame = |ui: &mut Ui| {
            ui.add_space(40.0);
            let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), drag_sense(ui, Sense::click_and_drag()));
            id.set(r.id);
            let picked = choose_option_on_release(&r, entries);
            let gesture = drag_gesture_held(ui, &r, test_hold(ui.ctx()));
            seen.borrow_mut().push(DragSeen { gesture, tapped: tapped(&r), picked, open: menu_open(&r) });
        };
        h.run(vec![], 0.1, frame);
        let pos = h.rect(id.get()).center();
        seen.borrow_mut().clear();
        h.click(pos, PointerButton::Secondary, frame);
        let seen = seen.into_inner();
        assert!(seen.last().unwrap().open, "open on the click's pass: {seen:?}");
        assert!(seen.iter().all(|s| !s.tapped), "{seen:?}");
    }

    #[test]
    fn releasing_a_hold_keeps_its_menu_open_and_is_not_a_tap() {
        let mut h = Harness::new();
        let (mut ids, mut seen) = ((egui::Id::NULL, egui::Id::NULL), Vec::new());
        h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
        let pos = h.rect(ids.0).center();
        seen.clear();
        // 0.6 s: past our long-press, still short of egui's 0.8 s click limit.
        touch_hold(&mut h, pos, 0.6, pair_frame(&mut ids, &mut seen));
        assert!(is_open(&h, ids.0), "the hold's release leaves its menu open");
        assert!(seen.iter().all(|s| !s.tapped), "{seen:?}");
    }

    #[test]
    fn quick_touch_tap_is_a_tap_and_opens_no_menu() {
        let mut h = Harness::new();
        let (mut ids, mut seen) = ((egui::Id::NULL, egui::Id::NULL), Vec::new());
        h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
        let pos = h.rect(ids.0).center();
        seen.clear();
        touch_hold(&mut h, pos, 0.1, pair_frame(&mut ids, &mut seen));
        assert_eq!(seen.iter().filter(|s| s.tapped).count(), 1, "{seen:?}");
        assert!(!is_open(&h, ids.0));
        // A second tap after a hold is a tap again.
        touch_hold(&mut h, pos, 0.6, pair_frame(&mut ids, &mut seen));
        h.click(h.rect(menu_row_id(ids.0.with("popup"), 2)).center(), PointerButton::Primary, pair_frame(&mut ids, &mut seen));
        h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen)); // the closed menu leaves the hit test
        assert!(!is_open(&h, ids.0), "Cancel closed it");
        seen.clear();
        touch_hold(&mut h, pos, 0.1, pair_frame(&mut ids, &mut seen));
        assert_eq!(seen.iter().filter(|s| s.tapped).count(), 1, "{seen:?}");
    }

    #[test]
    fn slow_desktop_click_on_a_button_still_clicks() {
        let mut h = Harness::new();
        let (mut ids, mut seen) = ((egui::Id::NULL, egui::Id::NULL), Vec::new());
        h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
        let pos = h.rect(ids.1).center();
        seen.clear();
        h.run(vec![Event::PointerMoved(pos), button_at(pos, true)], 0.05, pair_frame(&mut ids, &mut seen));
        for _ in 0..7 {
            h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
        }
        h.run(vec![button_at(pos, false)], 0.05, pair_frame(&mut ids, &mut seen));
        assert_eq!(seen.iter().filter(|s| s.other_clicked).count(), 1, "a 0.7 s mouse click is a click: {seen:?}");
    }

    /// A click outside closes the menu, and egui still delivers it to the widget
    /// under the pointer (the menu does not swallow it).
    #[test]
    fn outside_click_closes_menu_and_reaches_the_widget_below() {
        let mut h = Harness::new();
        let (mut ids, mut seen) = ((egui::Id::NULL, egui::Id::NULL), Vec::new());
        h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
        let (menu_btn, other) = (h.rect(ids.0).center(), h.rect(ids.1).center());
        h.click(menu_btn, PointerButton::Secondary, pair_frame(&mut ids, &mut seen));
        h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
        assert!(is_open(&h, ids.0));
        let menu = h.ctx.read_response(ids.0.with("popup")).unwrap().rect;
        assert!(!menu.contains(other), "the other button is outside the menu");
        seen.clear();
        h.click(other, PointerButton::Primary, pair_frame(&mut ids, &mut seen));
        h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
        assert!(!is_open(&h, ids.0), "an outside click closes the menu");
        assert_eq!(seen.iter().filter(|s| s.other_clicked).count(), 1, "{seen:?}");
    }

    #[test]
    fn slot_and_chip_meet_min_touch() {
        let mut h = Harness::new();
        let mut heights = Vec::new();
        h.run(vec![], 0.1, |ui| {
            heights.push(item_slot(ui, 10.0, false, |_, _| {}).rect.height());
            heights.push(chip(ui, "x", ChipKind::Normal, false).rect.height());
            heights.push(chip(ui, "x", ChipKind::Hidden, true).rect.height());
        });
        assert!(heights.iter().all(|&h| h >= min_touch()), "{heights:?} < {}", min_touch());
    }

    const LONG: &str = "Deprioritise every option of this very long swap name that runs on and on";

    #[test]
    fn segmented_wraps_its_segments_when_too_wide() {
        let opts = [(0u8, "All"), (1, "Withdraw-All-but-1"), (2, "Deposit-Inventory"), (3, "NPC/object"), (4, "Item")];
        let mut h = Harness::new();
        let base = Cell::new(egui::Id::NULL);
        let area = Rect::from_min_size(pos2(10.0, 10.0), vec2(240.0, 600.0));
        let frame = |ui: &mut Ui| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                base.set(ui.next_auto_id());
                let mut v = 1u8;
                segmented(ui, &mut v, &opts);
            });
        };
        h.run(vec![], 0.1, frame);
        h.run(vec![], 0.1, frame);
        for i in 0..opts.len() {
            let r = h.rect(segment_id(base.get(), i));
            assert!(r.left() >= area.left() - 0.5 && r.right() <= area.right() + 0.5, "segment {i} at {r:?}, room {area:?}");
            assert!(r.height() >= min_touch());
        }
        assert!(h.rect(segment_id(base.get(), 4)).top() > h.rect(segment_id(base.get(), 0)).top(), "wrapped onto a second row");
        assert!(h.texts_off_screen().is_empty(), "{:?}", h.texts_off_screen());
    }

    #[test]
    fn menu_with_long_entries_fits_a_narrow_screen() {
        let mut h = Harness::sized(vec2(320.0, 640.0));
        let id = Cell::new(egui::Id::NULL);
        let mut frame = |ui: &mut Ui| {
            ui.add_space(40.0);
            let r = ui.button("Rune pouch");
            id.set(r.id);
            choose_option(&r, || vec![MenuEntry::new("Deprioritise", Some(LONG)), MenuEntry::new("Examine", Some("Rune pouch"))]);
        };
        h.run(vec![], 0.1, &mut frame);
        let at = h.rect(id.get()).center();
        h.click(at, PointerButton::Secondary, &mut frame);
        h.run(vec![], 0.1, &mut frame);
        h.run(vec![], 0.1, &mut frame);
        let screen = Rect::from_min_size(Pos2::ZERO, h.size).expand(0.5);
        let popup = id.get().with("popup");
        assert!(is_open(&h, id.get()));
        for i in 0..3 {
            let r = h.rect(menu_row_id(popup, i));
            assert!(screen.contains_rect(r), "row {i} at {r:?}");
            assert!(r.height() >= min_touch());
        }
        assert!(h.texts_off_screen().is_empty(), "{:?}", h.texts_off_screen());
    }

    /// A menu opened just above the navigation bar opens upwards, within the safe area.
    #[test]
    fn menu_stays_within_the_safe_area() {
        let mut h = Harness::sized(vec2(400.0, 800.0));
        let safe = Rect::from_min_max(pos2(0.0, 24.0), pos2(400.0, 752.0));
        let id = Cell::new(egui::Id::NULL);
        let mut frame = |ui: &mut Ui| {
            set_safe_rect(ui.ctx(), safe);
            // Room below for the menu on the screen, not above the bar.
            ui.add_space(600.0);
            let r = ui.button("Rune pouch");
            id.set(r.id);
            choose_option(&r, entries);
        };
        h.run(vec![], 0.1, &mut frame);
        let at = h.rect(id.get()).center();
        assert!(at.y > 600.0, "{at:?}");
        h.click(at, PointerButton::Secondary, &mut frame);
        for _ in 0..3 {
            h.run(vec![], 0.1, &mut frame);
        }
        assert!(is_open(&h, id.get()));
        let menu = h.ctx.read_response(id.get().with("popup")).unwrap().rect;
        assert!(safe.expand(0.5).contains_rect(menu), "menu {menu:?} within {safe:?}");
        assert!(menu.bottom() <= at.y + 0.5, "opened upwards from the press: {menu:?}");
        assert!(at.y + menu.height() < 800.0, "it would fit below on the whole screen: {at:?} {menu:?}");
    }

    #[test]
    fn tooltip_with_a_long_body_fits_a_narrow_screen() {
        let mut h = Harness::sized(vec2(320.0, 640.0));
        let id = Cell::new(egui::Id::NULL);
        let mut frame = |ui: &mut Ui| {
            ui.add_space(40.0);
            let r = ui.button("Rune pouch");
            id.set(r.id);
            tooltip(r, "Rune pouch", LONG);
        };
        h.run(vec![], 0.1, &mut frame);
        let at = h.rect(id.get()).center();
        h.run(vec![Event::PointerMoved(at)], 0.1, &mut frame);
        for _ in 0..8 {
            h.run(vec![], 0.1, &mut frame);
        }
        assert!(h.shapes.iter().any(|cs| matches!(&cs.shape, Shape::Text(t) if t.galley.text().contains("very long"))), "tooltip shown");
        assert!(h.texts_off_screen().is_empty(), "{:?}", h.texts_off_screen());
    }

    #[test]
    fn confirm_with_a_long_title_fits_and_keeps_its_buttons_on_screen() {
        let mut h = Harness::sized(vec2(320.0, 400.0));
        let lines: Vec<String> = (0..40).map(|i| format!("current/file_{i}.dat -> u10 file_{i}.dat")).collect();
        let title = "Save to /storage/emulated/0/Documents/bankstander/a/very/deep/folder/current/u0-5555555555555555555/?";
        for _ in 0..4 {
            h.run(vec![], 0.1, |ui| {
                confirm_choice(ui.ctx(), title, &lines, &["Save"]);
            });
        }
        assert!(h.texts_off_screen().is_empty(), "{:?}", h.texts_off_screen());
        let screen = Rect::from_min_size(Pos2::ZERO, h.size).expand(0.5);
        let mut buttons = 0;
        for cs in &h.shapes {
            if let Shape::Text(t) = &cs.shape {
                if ["Save", "Cancel"].contains(&t.galley.text()) {
                    buttons += 1;
                    assert!(screen.contains_rect(t.visual_bounding_rect()), "{:?} at {:?}", t.galley.text(), t.visual_bounding_rect());
                }
            }
        }
        assert!(buttons >= 2, "both buttons drawn");
    }

    #[test]
    fn chip_name_carries_the_state() {
        assert_eq!(chip_name("Deposit-All", ChipKind::LeftClick), "Deposit-All, left-click");
        assert_eq!(chip_name("Trade", ChipKind::Hidden), "Trade, hidden");
        assert_eq!(chip_name("Wield", ChipKind::Normal), "Wield");
        assert_eq!(chip_name("+ custom", ChipKind::Add), "+ custom");
    }

    #[test]
    fn focus_ring_draws_only_when_focused() {
        let mut painted = [false; 2];
        for (k, focus) in [false, true].into_iter().enumerate() {
            let mut h = egui_kittest::Harness::new_ui(|ui| {
                let r = ui.button("Go");
                if focus {
                    r.request_focus();
                }
                painted[k] = focus_ring(ui, &r, r.rect);
            });
            h.run();
            h.run();
        }
        assert_eq!(painted, [false, true]);
    }

    /// A compact control is painted small, centred in a slot grown to the touch size.
    #[test]
    fn touch_slot_paints_small_and_hits_big() {
        let _phone = phone_touch_for_test();
        let got = RefCell::new(Vec::new());
        let mut h = egui_kittest::Harness::new_ui(|ui| {
            got.borrow_mut().clear();
            for size in [vec2(60.0, 28.0), vec2(20.0, 28.0)] {
                let (visual, resp) = touch_slot(ui, size, Sense::click());
                got.borrow_mut().push((visual, resp.rect));
            }
        });
        h.run();
        drop(h);
        let got = got.into_inner();
        let (visual, slot) = got[0];
        assert_eq!(slot.size(), vec2(60.0, 48.0));
        assert_eq!(visual.size(), vec2(60.0, 28.0));
        assert_eq!(visual.center(), slot.center());
        assert_eq!(got[1].1.width(), 48.0, "a narrow visual gets a touch-wide slot");
        assert_eq!(got[1].0.center(), got[1].1.center());
    }

    #[test]
    fn touch_rect_stays_in_its_room() {
        let _phone = phone_touch_for_test();
        let visual = Rect::from_min_size(pos2(100.0, 100.0), vec2(28.0, 28.0));
        let room = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0));
        let r = touch_rect(visual, room);
        assert_eq!(r.size(), vec2(48.0, 48.0));
        assert_eq!(r.center(), visual.center());
        let low = Rect::from_min_max(pos2(0.0, 94.0), pos2(400.0, 134.0));
        let r = touch_rect(visual, low);
        assert_eq!(r.height(), 40.0, "clipped by its room");
        assert_eq!(r.width(), 48.0);
    }

    #[test]
    fn painted_h_is_the_token_on_the_phone_and_the_slot_on_the_desktop() {
        {
            let _phone = phone_touch_for_test();
            assert_eq!(painted_h(theme::CONTROL_L, 18.0), 36.0);
        }
        assert_eq!(min_touch(), 28.0);
        assert_eq!(painted_h(theme::CONTROL_L, 18.0), 28.0);
        assert_eq!(painted_h(theme::CONTROL_S, 26.0), 34.0);
    }
}
