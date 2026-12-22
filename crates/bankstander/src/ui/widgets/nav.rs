//! Getting around: the safe area and the bottom chrome, segmented choices, tabs,
//! pills, folding sections, the action bar and the bottom navigation.

use eframe::egui::{
    self, pos2, vec2, Color32, Frame, Id, Margin, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui,
    WidgetInfo, WidgetType,
};

use crate::ui::layout::Room;
use crate::ui::session_bar;
use crate::ui::theme::{self, label_style};

use super::*;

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
    file_for_test(ui.ctx(), "widgets-chrome", ui.unique_id());
}

/// Tests: the `Ui`s [`note_chrome`] filed in the last pass that filed any.
#[cfg(test)]
pub(crate) fn chrome_for_test(ctx: &egui::Context) -> Vec<Id> {
    filed_for_test(ctx, "widgets-chrome")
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

pub(super) fn segment_id(base: Id, i: usize) -> Id {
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
    let before = *value;
    segmented_tapped(ui, value, options, name).is_some_and(|v| v != before)
}

/// [`segmented_named`], returning the segment tapped, the selected one too (a choice
/// shown in place of another can then be picked as it is).
pub fn segmented_tapped<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)], name: impl Fn(&str) -> String) -> Option<T> {
    segments(ui, value, options, name, &[])
}

/// [`segmented_named`] whose segments say their keyboard shortcut when hovered on the
/// desktop (`keys[i]` for segment `i`, see [`shortcut_tip`]): the screen tabs.
pub fn segmented_keys<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)], name: impl Fn(&str) -> String, keys: &[&str]) -> bool {
    let before = *value;
    segments(ui, value, options, name, keys).is_some_and(|v| v != before)
}

/// [`segmented_tapped`], segment `i` with the shortcut `keys[i]` if there is one.
fn segments<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)], name: impl Fn(&str) -> String, keys: &[&str]) -> Option<T> {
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
    let mut tapped = None;
    let mut rings = Vec::with_capacity(cells.len());
    for (i, (((v, _), g), r)) in options.iter().zip(galleys).zip(cells).enumerate() {
        let resp = ui.interact(r, segment_id(base, i), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, *value == *v, name(options[i].1)));
        let resp = match keys.get(i) {
            Some(k) => shortcut_tip(resp, &name(options[i].1), k),
            None => resp,
        };
        if resp.clicked() {
            *value = *v;
            tapped = Some(*v);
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
    tapped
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
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_expanded(open));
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

/// Opens the [`collapsible`] salted `id_salt`: call it in the same `Ui`, before it.
pub fn open_collapsible(ui: &mut Ui, id_salt: &str) {
    let id = ui.make_persistent_id(id_salt);
    ui.data_mut(|d| d.insert_temp(id, true));
}

/// The screen's action: in the top bar's slot when `room` has one (`add` gets a `Ui` of
/// that rect), else in a bottom bar in BAR colour (inside `ui`, so it respects the safe
/// area). Then the job strip, if a job runs: directly above the bar.
pub fn action_bar(ui: &mut Ui, room: &Room, id: &str, add: impl FnOnce(&mut Ui)) {
    if let Some(slot) = room.top_slot {
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(slot).layout(egui::Layout::left_to_right(egui::Align::Center)));
        // Room for the focus ring; never over the screen below.
        child.set_clip_rect(slot.expand(FOCUS_REACH));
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
