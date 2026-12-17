//! Item slots: the game's inset squares, bank cells and the row icons.

use eframe::egui::{
    self, pos2, vec2, Color32, Id, Painter, Rect, Sense, Shadow, Shape, StrokeKind, Ui, WidgetInfo, WidgetType,
};

use crate::icons::Icons;
use crate::ui::theme;
use osrs_items::ItemDb;

#[cfg(test)]
use eframe::egui::Response;

use super::*;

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
