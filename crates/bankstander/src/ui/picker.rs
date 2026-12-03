//! Item search over the Wiki item list: tap a result to pick it, or drag its icon
//! (into the bank grid). Used to add items to a tag, for "Change icon" and for the
//! icon of a new tag. Also the shared item painting (icon, or a placeholder box with
//! the id when there is no icon).

use eframe::egui::{self, pos2, vec2, Align2, Color32, Painter, Rect, RichText, Sense, Ui, WidgetInfo, WidgetType};
use osrs_items::ItemDb;
use osrs_menus::MenuIndex;

use crate::herb_labels;
use crate::icons::Icons;
use crate::text_input;
use crate::ui::theme::{self, label_style};
use crate::ui::widgets;

const LIMIT: usize = 50;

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

    /// Paints item `id` into `rect`: its icon, or (unknown or still loading) a
    /// placeholder box with its number. An item is never left out.
    pub fn paint(&mut self, ctx: &egui::Context, painter: &Painter, rect: Rect, id: i32) {
        match self.icons.texture(ctx, self.db, id) {
            Some(tex) => {
                let size = tex.size_vec2();
                // Whole-pixel scaling keeps the pixel art sharp when it fits.
                let fit = (rect.width() / size.x).min(rect.height() / size.y);
                let scale = if fit >= 1.0 { fit.floor() } else { fit };
                let r = Rect::from_center_size(rect.center(), size * scale);
                painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let r = rect.shrink(2.0);
                painter.rect_stroke(r, theme::RADIUS, egui::Stroke::new(1.0, theme::BORDER), egui::StrokeKind::Inside);
                let font = egui::TextStyle::Small.resolve(&ctx.global_style());
                painter.text(r.center(), Align2::CENTER_CENTER, id.to_string(), font, theme::MUTED);
            }
        }
        if let Some(name) = self.name(id) {
            herb_labels::paint(ctx, painter, rect, name);
        }
    }
}

/// What happened in the picker this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picked {
    Tapped(i32),
    /// A result's icon started being dragged; the drag ends when the pointer is released.
    DragStarted(i32),
}

#[derive(Default)]
pub struct Picker {
    pub query: String,
    results: Vec<i32>,
    /// The query and item count `results` were found for.
    results_for: Option<(String, usize)>,
    /// Focus the search field next frame (desktop only).
    pub focus: bool,
}

/// The id of result row `id`'s icon (the part that drags).
pub fn icon_id(id: i32) -> egui::Id {
    egui::Id::new(("picker-icon", id))
}

impl Picker {
    fn refresh(&mut self, db: &ItemDb) {
        let key = (self.query.trim().to_lowercase(), db.len());
        if self.results_for.as_ref() == Some(&key) {
            return;
        }
        self.results = if key.0.is_empty() { Vec::new() } else { db.search(&key.0, LIMIT).iter().map(|i| i.id).collect() };
        self.results_for = Some(key);
    }

    /// The search field and the results. `draggable`: result icons can be dragged.
    pub fn ui(&mut self, ui: &mut Ui, items: &mut Items, draggable: bool) -> Option<Picked> {
        let w = ui.available_width();
        let search = text_input::field(ui, "picker-search", "Search items", &mut self.query, "Search items", w);
        if std::mem::take(&mut self.focus) && !text_input::uses_dialog() {
            search.request_focus();
        }
        if items.db.is_empty() {
            let (text, color) = match (items.loading, items.error) {
                (true, _) => ("The item list is still loading…".to_owned(), theme::MUTED),
                (false, Some(e)) => (format!("The item list isn't loaded ({e}). Refresh it on the Sync screen."), theme::DANGER),
                (false, None) => ("The item list isn't loaded. Refresh it on the Sync screen.".to_owned(), theme::MUTED),
            };
            ui.label(RichText::new(text).color(color));
            return None;
        }
        self.refresh(items.db);
        if self.query.trim().is_empty() {
            let hint = if draggable { "Type a name. Tap a result to add it, or drag its icon into the grid." } else { "Type a name, then tap a result." };
            ui.label(RichText::new(hint).small().color(theme::MUTED));
            return None;
        }
        ui.label(RichText::new(format!("{} results", self.results.len())).small().color(theme::MUTED));
        let mut out = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for id in self.results.clone() {
                if let Some(p) = row(ui, items, id, draggable) {
                    out = Some(p);
                }
            }
        });
        out
    }
}

/// One result: the icon slot (drags), then the name and id (tap anywhere).
fn row(ui: &mut Ui, items: &mut Items, id: i32, draggable: bool) -> Option<Picked> {
    let h = widgets::min_touch().max(40.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let name = items.label(id);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
    let slot = Rect::from_min_size(rect.min, vec2(h, h)).shrink(2.0);
    let sense = if draggable { Sense::click_and_drag() } else { Sense::click() };
    let icon = ui.interact(slot, icon_id(id), sense);
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let hovered = resp.hovered() || icon.hovered();
    if hovered {
        ui.painter().rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
    }
    widgets::paint_item_slot(ui, slot, hovered, None, false, |p, r| items.paint(ui.ctx(), p, r, id));
    let small = egui::TextStyle::Small.resolve(ui.style());
    let id_rect = ui.painter().text(pos2(rect.right() - 6.0, rect.center().y), Align2::RIGHT_CENTER, id.to_string(), small, theme::MUTED);
    // A long name is cut off before the id rather than running under it.
    let font = label_style().resolve(ui.style());
    let text_x = slot.right() + 10.0;
    let g = ui.painter().layout_no_wrap(name, font, theme::TEXT);
    let pos = pos2(text_x, rect.center().y - g.size().y / 2.0);
    let clip = Rect::from_min_max(pos2(text_x, rect.top()), pos2(id_rect.left() - 8.0, rect.bottom()));
    let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
    painter.galley(pos + vec2(1.0, 1.0), g.clone(), theme::SHADOW);
    painter.galley(pos, g, theme::TEXT);
    if icon.drag_started() {
        Some(Picked::DragStarted(id))
    } else if resp.clicked() || icon.clicked() {
        Some(Picked::Tapped(id))
    } else {
        None
    }
}
