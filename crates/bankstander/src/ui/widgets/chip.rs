//! Option chips and option rows: a swap option as the game's menu shows it.

use std::sync::Arc;

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, pos2, vec2, Color32, FontId, Galley, Id, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextFormat, Ui,
    WidgetInfo, WidgetType,
};

use crate::ui::theme::{self, game_style};

use super::*;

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

/// How far outside a control's painted box its focus ring starts: a gap of the surface
/// keeps the ring apart from the control's own edge (gold on a selected or primary one).
const FOCUS_GAP: f32 = 2.0;
/// How far outside a control's painted box its focus ring reaches: the room to leave it.
pub(crate) const FOCUS_REACH: f32 = FOCUS_GAP + 2.0;

/// A 2 px [`theme::FOCUS`] ring [`FOCUS_GAP`] outside `visual`, the painted box of a
/// focused widget (a compact control's hit slot is larger); returns whether it painted.
pub(crate) fn focus_ring(ui: &Ui, resp: &Response, visual: Rect) -> bool {
    focus_ring_rounded(ui, resp, visual, theme::RADIUS)
}

/// [`focus_ring`] with corners of `radius`, for a control rounder than the rest (a pill).
pub(crate) fn focus_ring_rounded(ui: &Ui, resp: &Response, visual: Rect, radius: u8) -> bool {
    if !resp.has_focus() {
        return false;
    }
    paint_focus_ring(ui.painter(), visual, radius);
    true
}

/// The ring of [`focus_ring_rounded`] round `visual`, for a caller that paints it later
/// (after neighbours that would cover the part of it in the gap between them).
pub(crate) fn paint_focus_ring(p: &Painter, visual: Rect, radius: u8) {
    // Corners concentric with the control's.
    let radius = radius.saturating_add(FOCUS_GAP as u8);
    p.rect_stroke(visual.expand(FOCUS_GAP), radius, Stroke::new(2.0, theme::FOCUS), StrokeKind::Outside);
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
/// name, an eye (hide in the game's menu; crossed out while hidden) and a ✕ (back
/// to the game's order), plain glyphs inside the row so it is clear which option they act on. `kind` styles it as a chip would be; `target`: a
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
    remove.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Back to the game's order {text}")));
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
