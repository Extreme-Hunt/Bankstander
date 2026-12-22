//! Item search over the Wiki item list: tap a result to pick it. Used for "Change icon"
//! and for the icon of a new tag (adding items goes through the add dialog). Also the
//! shared item painting (icon, or the name's first letters when there is no icon)
//! and the cached item search the add dialogs use.

use eframe::egui::{self, pos2, vec2, Align2, Color32, Painter, Rect, RichText, Sense, Ui, Vec2, WidgetInfo, WidgetType};
use osrs_items::ItemDb;
use osrs_menus::MenuIndex;

use crate::herb_labels;
use crate::icons::Icons;
use crate::text_input;
use crate::ui::theme;
use crate::ui::widgets;

/// Between a row's icon slot and its sprite: 2 pt, off the scale so a 36 pt sprite still
/// shows whole in a 40 pt row.
pub(crate) const ICON_INSET: f32 = 2.0;

/// Most results a search shows (the add dialog's limit too).
pub const LIMIT: usize = 50;
/// Shown under a result list whose matches were cut at [`LIMIT`], so it isn't taken for all of them.
pub const LIMIT_NOTE: &str = "Showing the first 50 matches. Type more to narrow them down.";

/// The item list and icons, as far as they have loaded.
pub struct Items<'a> {
    pub db: &'a ItemDb,
    pub icons: &'a mut Icons,
    /// The item list is still loading.
    pub loading: bool,
    /// Why loading the item list failed.
    pub error: Option<&'a str>,
    /// The game's menus, for the options a bank swap can use (`None`: not built).
    pub menus: Option<&'a MenuIndex>,
}

impl Items<'_> {
    /// The Wiki name of `id`, if the item list knows it.
    pub fn name(&self, id: i32) -> Option<&str> {
        self.db.get(id).map(|i| i.name.as_str())
    }

    /// The name, or "Item 1234" for an id the item list doesn't know.
    pub fn label(&self, id: i32) -> String {
        self.name(id).map_or_else(|| format!("Item {id}"), str::to_owned)
    }

    /// Paints item `id` into `rect`: its icon, or (unknown or still loading) its
    /// [`fallback_letters`]. An item is never left out.
    pub fn paint(&mut self, ctx: &egui::Context, painter: &Painter, rect: Rect, id: i32) {
        match self.icons.texture(ctx, self.db, id) {
            Some(tex) => {
                let r = sprite_rect(rect, tex.size_vec2(), ctx.pixels_per_point());
                painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            // The id is in the item's tooltip.
            None => paint_letters(ctx, painter, rect, &fallback_letters(self.name(id).unwrap_or(""))),
        }
        if let Some(name) = self.name(id) {
            // 1 pt in: its 1 px shadow stays inside, and the ink clears a box's edge.
            herb_labels::paint(ctx, painter, rect.shrink(1.0), name);
        }
    }
}

/// Where a sprite of `size` texels goes in `rect` (points) on a screen of `ppp` pixels
/// per point: centred, at whole-pixel scale when it fits.
pub(crate) fn sprite_rect(rect: Rect, size: Vec2, ppp: f32) -> Rect {
    // Physical pixels per texel: whole when the sprite fits at 1 px per texel or more.
    let fit = (rect.width() * ppp / size.x).min(rect.height() * ppp / size.y);
    let per_texel = if fit >= 1.0 { fit.floor() } else { fit };
    let shown = size * per_texel / ppp;
    let min = rect.center() - shown / 2.0;
    // On a whole pixel, so no texel is split between two.
    Rect::from_min_size(pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp), shown)
}

/// What stands in for an item without a sprite: the first letters of up to two words of
/// its `name` ("Rune arrow" → "Ra", "Coal" → "Co"), or "?" for an unknown (blank) name.
pub(crate) fn fallback_letters(name: &str) -> String {
    let mut words = name.split_whitespace();
    let Some(first) = words.next() else { return "?".to_owned() };
    let mut chars = first.chars();
    let mut out: String = chars.next().into_iter().flat_map(char::to_uppercase).collect();
    out.extend(words.next().map_or_else(|| chars.next(), |w| w.chars().next()));
    out
}

/// Paints [`fallback_letters`] centred in `rect`: muted, in the overlay face.
pub(crate) fn paint_letters(ctx: &egui::Context, painter: &Painter, rect: Rect, letters: &str) {
    let font = theme::overlay_style().resolve(&ctx.global_style());
    painter.text(rect.center(), Align2::CENTER_CENTER, letters, font, theme::MUTED);
}

/// `ItemDb::search` for a query, kept until the query or the item list changes (a
/// search walks the whole list, too slow for every frame on a phone).
#[derive(Default)]
pub struct ItemSearch {
    ids: Vec<i32>,
    /// The query and item count `ids` were found for.
    found_for: Option<(String, usize)>,
}

impl ItemSearch {
    /// The ids of the items matching `query` (trimmed, any case), at most [`LIMIT`] + 1
    /// (so [`first_matches`] can tell a cut list from one of exactly [`LIMIT`]); none
    /// for a blank query.
    pub fn ids(&mut self, db: &ItemDb, query: &str) -> &[i32] {
        let key = (query.trim().to_lowercase(), db.len());
        if self.found_for.as_ref() != Some(&key) {
            self.ids = if key.0.is_empty() { Vec::new() } else { db.search(&key.0, LIMIT + 1).iter().map(|i| i.id).collect() };
            self.found_for = Some(key);
        }
        &self.ids
    }
}

/// The first [`LIMIT`] of `found` (searched for [`LIMIT`] + 1), and whether some were
/// cut (then [`LIMIT_NOTE`] goes under them).
pub fn first_matches<T>(found: &[T]) -> (&[T], bool) {
    (&found[..found.len().min(LIMIT)], found.len() > LIMIT)
}

/// When the item list isn't there (loading, failed or empty), says so and returns true.
pub fn items_missing(ui: &mut Ui, items: &Items) -> bool {
    if !items.db.is_empty() {
        return false;
    }
    let (text, color) = match (items.loading, items.error) {
        (true, _) => ("The item list is still loading…".to_owned(), theme::MUTED),
        (false, Some(e)) => (format!("The item list isn't loaded ({e}). Refresh it in Settings."), theme::DANGER),
        (false, None) => ("The item list isn't loaded. Refresh it in Settings.".to_owned(), theme::MUTED),
    };
    ui.label(RichText::new(text).color(color));
    true
}

#[derive(Default)]
pub struct Picker {
    pub query: String,
    search: ItemSearch,
    /// Focus the search field next frame (desktop only).
    pub focus: bool,
}

impl Picker {
    /// The search field and the results (in the caller's scroll area); returns the
    /// tapped item's id.
    pub fn ui(&mut self, ui: &mut Ui, items: &mut Items) -> Option<i32> {
        let w = ui.available_width();
        let search = text_input::field(ui, "picker-search", &mut self.query, "Search items", w);
        if std::mem::take(&mut self.focus) && !text_input::uses_native() {
            search.request_focus();
        }
        if items_missing(ui, items) {
            return None;
        }
        if self.query.trim().is_empty() {
            widgets::muted(ui, format!("Type a name, then {} a result.", widgets::tap_word().to_lowercase()));
            return None;
        }
        let (results, cut) = first_matches(self.search.ids(items.db, &self.query));
        let results = results.to_vec();
        widgets::muted(ui, format!("{} results", results.len()));
        // The rows scroll with the panel around them (see `BankView::picker_ui`).
        let mut out = None;
        for id in results {
            if row(ui, items, id) {
                out = Some(id);
            }
        }
        if cut {
            widgets::muted(ui, LIMIT_NOTE);
        }
        out
    }
}

/// A result row's text: `name` from `text_x` and `right` (the id) muted at the right
/// end (lighter on a `hovered` row), with a ✓ before it when `ticked`. A long name ends
/// in "…" before them rather than running under them.
pub(crate) fn paint_row_text(ui: &Ui, rect: Rect, text_x: f32, name: &str, right: &str, ticked: bool, hovered: bool) {
    let small = egui::TextStyle::Small.resolve(ui.style());
    let ink = theme::muted_on(hovered);
    let id_rect = ui.painter().text(pos2(rect.right() - theme::SPACE_S, rect.center().y), Align2::RIGHT_CENTER, right, small, ink);
    let mut end = if right.is_empty() { rect.right() - theme::SPACE_S } else { id_rect.left() - theme::SPACE_S };
    if ticked {
        // Painted, so it shows in any font.
        let c = pos2(end - 7.0, rect.center().y);
        let s = egui::Stroke::new(2.0, theme::SUCCESS);
        ui.painter().line_segment([c + vec2(-5.0, 0.0), c + vec2(-1.5, 4.0)], s);
        ui.painter().line_segment([c + vec2(-1.5, 4.0), c + vec2(5.0, -4.5)], s);
        end -= 20.0;
    }
    // The plain body face, as every list of names.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = egui::text::LayoutJob::single_section(name.to_owned(), egui::TextFormat::simple(font, theme::TEXT));
    job.wrap = egui::text::TextWrapping::truncate_at_width((end - text_x).max(1.0));
    let g = ui.painter().layout_job(job);
    let pos = pos2(text_x, rect.center().y - g.size().y / 2.0);
    ui.painter().galley(pos, g, theme::TEXT);
}

/// One result: the icon slot, then the name and id (tap anywhere); true if tapped.
fn row(ui: &mut Ui, items: &mut Items, id: i32) -> bool {
    let h = widgets::row_min();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let name = items.label(id);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
    let slot = Rect::from_min_size(rect.min, vec2(h, h)).shrink(ICON_INSET);
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        if hovered {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
        }
        widgets::focus_ring(ui, &resp, rect);
        widgets::paint_item_slot(ui, slot, hovered, false, |p, r| items.paint(ui.ctx(), p, r, id));
        paint_row_text(ui, rect, slot.right() + theme::SPACE_M, &name, &id.to_string(), false, hovered);
    }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_note_names_the_limit() {
        assert!(LIMIT_NOTE.contains(&LIMIT.to_string()));
    }

    #[test]
    fn fallback_letters_cases() {
        assert_eq!(fallback_letters("Rune arrow"), "Ra");
        assert_eq!(fallback_letters("Coal"), "Co");
        assert_eq!(fallback_letters("coal"), "Co", "the first letter capitalised");
        assert_eq!(fallback_letters("Dragon dagger(p++)"), "Dd", "up to two words");
        assert_eq!(fallback_letters("Ring of wealth (5)"), "Ro");
        assert_eq!(fallback_letters("  Rake "), "Ra");
        assert_eq!(fallback_letters("3rd age amulet"), "3a");
        assert_eq!(fallback_letters("X"), "X");
        assert_eq!(fallback_letters(""), "?", "an unknown name");
        assert_eq!(fallback_letters("   "), "?");
    }

    /// The 36x32 sprite doubles once the cell is 72 physical pixels wide (2 pt at 36
    /// points per sprite on a 2x screen), and is never scaled by a fraction of a pixel.
    #[test]
    fn sprites_double_at_72_physical_px() {
        let sprite = vec2(36.0, 32.0);
        let at = |side: f32, ppp: f32| sprite_rect(Rect::from_min_size(pos2(0.0, 0.0), vec2(side, side)), sprite, ppp).size();
        // Desktop (1 px per point): 2x from a 72 pt cell.
        assert_eq!(at(71.0, 1.0), sprite);
        assert_eq!(at(72.0, 1.0), sprite * 2.0);
        // A 2x screen: a 36 pt cell is 72 px, so 2 px per texel, 36 points.
        assert_eq!(at(36.0, 2.0), sprite);
        assert_eq!(at(35.5, 2.0), sprite / 2.0, "71 px: 1 px per texel");
        // A phone at 2.625: a 40 pt cell is 105 px, 2 px per texel.
        let s = at(40.0, 2.625);
        assert!((s.x * 2.625 - 72.0).abs() < 1e-3, "{s:?}");
        // Too small for 1 px per texel: shrunk to fit, as before.
        let s = at(18.0, 1.0);
        assert!((s.x - 18.0).abs() < 1e-3 && s.y <= 18.0, "{s:?}");
    }

    /// The sprite's corner sits on a whole physical pixel, so no texel is split.
    #[test]
    fn sprite_rect_is_pixel_aligned() {
        let r = sprite_rect(Rect::from_min_size(pos2(10.3, 4.1), vec2(41.0, 41.0)), vec2(36.0, 32.0), 2.625);
        for v in [r.min.x, r.min.y] {
            let px = v * 2.625;
            assert!((px - px.round()).abs() < 1e-3, "{r:?}");
        }
    }
}
