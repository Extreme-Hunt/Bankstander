//! The hidden ground items view: the names the game hides on the ground, as a
//! searchable A-Z list with a remove button per row, and "+ Hide items…", which opens the add dialog
//! (the matching items, then the typed name exactly and every name containing it). Only
//! the tail of `preferences2.dat` changes.
//!
//! The game matches these by name (wildcards such as `*` included), in any case, so a
//! typed name is never refused for not being an item; with the game menus loaded, one
//! that is no item, NPC or object is flagged. Edits are
//! tried on a copy of the prefs and only applied through `Session::commit` (which
//! is the one edit path) when the file really changes.

use eframe::egui::{self, vec2, Align, Frame, Layout, Margin, RichText, Sense, Ui, UiBuilder, WidgetInfo, WidgetType};
use osrs_items::ItemDb;
use osrs_menus::MenuIndex;
use osrs_sync::FileKind;

use crate::add_dialog::{AddDialog, AddEvent, AddRow};
use crate::app::count_label;
use crate::icons::Icons;
use crate::ground_state::Op;
use crate::session::{Parsed, Session};
use crate::text_input;
use crate::ui::layout::{self, Room, READABLE_W};
use crate::ui::picker::{first_matches, ItemSearch};
use crate::ui::{session_bar, theme};
use crate::ui::widgets::{self, MenuEntry};

const NO_SESSION: &str = "No account open";
/// The add dialog's title.
pub(crate) const ADD_TITLE: &str = "Hide items";
/// The add dialog's hint with an empty box, in the platform's word.
pub(crate) fn add_hint() -> String {
    format!("Type a name (* for any text). {} a result to hide it.", widgets::tap_word())
}

#[derive(Default)]
pub struct GroundView {
    filter: String,
    /// The add dialog, while open.
    add: AddDialog,
    /// Its item matches.
    add_search: ItemSearch,
    /// Why the last add was refused (shown under "+ Hide items…").
    error: Option<String>,
    /// Ctrl+F: the search field takes keyboard focus on its next draw.
    pub(crate) focus_search: bool,
    /// The name just added: scrolled into view on the next frame and drawn selected.
    reveal: Option<String>,
    /// When its selected fill ends (`None` until it has been scrolled to).
    reveal_until: Option<f64>,
}

impl GroundView {
    /// Another file (or account) was opened: an open add dialog goes, as if dropped.
    pub fn reset(&mut self) {
        self.add = AddDialog::default();
        self.error = None;
        self.reveal = None;
    }

    /// Back (or Escape): this screen has no mode of its own to close (its add dialog is
    /// a modal, closed before this is asked), so always false.
    pub fn back(&mut self) -> bool {
        false
    }

    pub fn ui(&mut self, ui: &mut Ui, room: &Room, session: Option<&mut Session>, menus: Option<&MenuIndex>, db: &ItemDb, icons: &mut Icons) {
        let mut sprites = widgets::RowIcons { db, icons };
        // No action bar: the job strip on its own.
        let problem = |ui: &mut Ui, text: RichText| {
            session_bar::job_strip(ui, room);
            widgets::note(ui, text)
        };
        let Some(session) = session else { return problem(ui, RichText::new(NO_SESSION).color(theme::MUTED)) };
        let name = FileKind::Preferences2.file_name();
        let prefs = match session.prefs() {
            Parsed::Ok(p) => p,
            Parsed::Locked(r) => {
                let text = format!("{name} is not understood, so its hidden ground items can't be shown ({r}). Copy settings still copies it as it is.");
                return problem(ui, RichText::new(text).color(theme::DANGER));
            }
            Parsed::Missing => return problem(ui, RichText::new(format!("{name} is missing.")).color(theme::MUTED)),
        };
        let mut op = None;
        let hidden = prefs.hidden_ground_items();
        // Read only (see `Session::read_only`): nothing to add to.
        let enabled = session.read_only(FileKind::Preferences2).is_none();
        // In the top bar's slot there is no room for why an add was refused: it goes
        // under the search field.
        let on_top = room.top_slot.is_some();
        widgets::action_bar(ui, room, "ground-actions", |ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                if !on_top {
                    self.add_error(ui);
                }
                ui.add_enabled_ui(enabled, |ui| self.add_bar(ui));
            });
        });
        let margin = Margin { left: theme::SPACE_M as i8, right: theme::SPACE_M as i8, top: theme::SPACE_S as i8, bottom: 0 };
        // Columns of names on the desktop; one readable column below. The list scrolls
        // from the window's edge (its scroll bar there), the names in that column.
        let cols = columns(room);
        let now = ui.input(|i| i.time);
        if self.reveal_until.is_some_and(|t| now >= t) {
            self.reveal = None;
        }
        // File index of the name just added.
        let new = self.reveal.as_ref().and_then(|n| hidden.iter().rposition(|h| h == n));
        let max_w = if cols > 1 { f32::INFINITY } else { READABLE_W };
        let shown = layout::readable(ui, max_w, |ui| Frame::new().inner_margin(margin).show(ui, |ui| {
            let r = text_input::field(ui, "ground-search", &mut self.filter, "Search hidden items", ui.available_width().min(320.0));
            if std::mem::take(&mut self.focus_search) {
                r.request_focus();
            }
            if on_top {
                self.add_error(ui);
            }
            let needle = self.filter.trim().to_lowercase();
            let mut shown = display_order(hidden);
            shown.retain(|&i| needle.is_empty() || hidden[i].to_lowercase().contains(&needle));
            let summary = if needle.is_empty() {
                count_label(hidden.len(), "hidden name")
            } else {
                format!("{} of {}", shown.len(), count_label(hidden.len(), "hidden name"))
            };
            widgets::muted(ui, format!("{summary}. {} a name to remove it.", widgets::capitalised(widgets::more_word())));
            ui.separator();
            if shown.is_empty() {
                let text = if hidden.is_empty() { "Nothing is hidden yet." } else { "No hidden name matches." };
                ui.label(RichText::new(text).color(theme::MUTED));
            }
            shown
        }).inner);
        let sides = Margin { top: 0, ..margin };
        // The columns are read top to bottom: row `r` holds every `rows`th name from `r`.
        let rows = shown.len().div_ceil(cols);
        // The row to scroll to, once, for a name just added.
        let scroll_to = new.filter(|_| self.reveal_until.is_none()).and_then(|i| shown.iter().position(|&s| s == i)).map(|p| p % rows);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_height(), rows, |ui, range| {
            layout::readable(ui, max_w, |ui| Frame::new().inner_margin(sides).show(ui, |ui| {
                if let Some(r) = scroll_to {
                    // The row may not be drawn: its place follows from the first one that is.
                    let pitch = row_height() + ui.spacing().item_spacing.y;
                    let top = ui.max_rect().top() + (r as f32 - range.start as f32) * pitch;
                    let rect = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=top + row_height());
                    ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
                }
                for r in range {
                    let mut cells = (0..cols).filter_map(|c| shown.get(c * rows + r).copied());
                    if cols == 1 {
                        if let Some(i) = cells.next() {
                            if let Some(o) = row(ui, i, &hidden[i], &mut sprites, false, !enabled, new == Some(i)) {
                                op = Some(o);
                            }
                        }
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = theme::SPACE_M;
                        let w = (ui.available_width() - theme::SPACE_M * (cols - 1) as f32) / cols as f32;
                        for i in cells {
                            if let Some(o) = ui.allocate_ui(vec2(w, row_height()), |ui| row(ui, i, &hidden[i], &mut sprites, true, !enabled, new == Some(i))).inner {
                                op = Some(o);
                            }
                        }
                    });
                }
            }));
        });
        if new.is_some() {
            // The fill's time starts with the scroll; wake up when it ends.
            let until = *self.reveal_until.get_or_insert(now + REVEAL_SECS);
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((until - now).max(0.0)));
        }
        if let Some(o) = self.add_dialog(ui.ctx(), hidden, menus, db, icons) {
            op = Some(o);
        }
        if let Some(op) = op {
            self.commit(session, op);
            // An add is scrolled to on the next frame.
            ui.ctx().request_repaint();
        }
    }

    /// Why the last add was refused, if it was.
    fn add_error(&self, ui: &mut Ui) {
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).small().color(theme::DANGER));
        }
    }

    /// "+ Hide items…" (its add dialog).
    fn add_bar(&mut self, ui: &mut Ui) {
        if widgets::action_button(ui, "+ Hide items\u{2026}").clicked() {
            self.add.open("ground-add", ADD_TITLE, &add_hint(), crate::add_dialog::DONE);
            self.error = None;
        }
    }

    /// The add dialog, while it is open: the matching items, then `Hide exactly "<typed>"`
    /// (while no item has that name, any case; flagged when the game menus are loaded and
    /// don't know it) and `Hide all containing "<typed>" (*<typed>*)`; typed text with a
    /// `*` is already a pattern, one row `Hide "<typed>"`. A ✓ on each name already
    /// hidden (any case). A tapped row hides its name (a ✓ row does nothing); the dialog
    /// stays open.
    fn add_dialog(&mut self, ctx: &egui::Context, hidden: &[String], menus: Option<&MenuIndex>, db: &ItemDb, icons: &mut Icons) -> Option<Op> {
        if !self.add.is_open() {
            return None;
        }
        let is_hidden = |n: &str| crate::ground_state::hidden_as(hidden, n).is_some();
        let typed = self.add.query().trim().to_owned();
        let mut names = Vec::new();
        let mut rows = Vec::new();
        let (found, cut) = first_matches(self.add_search.ids(db, &typed));
        for &id in found {
            let Some(item) = db.get(id) else { continue };
            rows.push(AddRow { label: item.name.clone(), id: Some(id), icon: icons.file(ctx, db, id), ticked: is_hidden(&item.name), note: None });
            names.push(item.name.clone());
        }
        // An item listed by that very name (any case) is the exact row already.
        let item_named = names.iter().any(|n: &String| n.to_lowercase() == typed.to_lowercase());
        let mut typed_row = |label: String, name: String, note: Option<String>| {
            rows.push(AddRow { label, id: None, icon: None, ticked: is_hidden(&name), note });
            names.push(name);
        };
        if typed.contains('*') {
            typed_row(format!("Hide \"{typed}\""), typed.clone(), None);
        } else if !typed.is_empty() {
            if !item_named {
                // Only with the menus: without them every NPC or object name would be flagged.
                let unknown = menus.is_some() && !crate::swaps_state::known_name(menus, db, &typed);
                typed_row(format!("Hide exactly \"{typed}\""), typed.clone(), unknown.then(|| crate::swaps_state::UNKNOWN_NAME.to_owned()));
            }
            typed_row(format!("Hide all containing \"{typed}\" (*{typed}*)"), format!("*{typed}*"), None);
        }
        let mut op = None;
        for e in self.add.show(ctx, &rows, cut, &mut |id| icons.texture(ctx, db, id)) {
            if let AddEvent::Tapped(i) = e {
                if rows.get(i).is_some_and(|r| !r.ticked) {
                    op = Some(Op::Add(names[i].clone()));
                }
            }
        }
        op
    }

    /// Applies `op` to the prefs through [`Session::commit`]: only a real change is an edit.
    pub(crate) fn commit(&mut self, session: &mut Session, op: Op) {
        if session.prefs().ok().is_none() {
            return;
        }
        let done = crate::ground_state::commit(session, &op);
        if let (Op::Add(name), Ok(true)) = (op, &done) {
            // A search that would hide the new name goes.
            if !name.to_lowercase().contains(&self.filter.trim().to_lowercase()) {
                self.filter.clear();
            }
            self.reveal = Some(name);
            self.reveal_until = None;
        }
        self.error = done.err();
    }
}

fn row_height() -> f32 {
    widgets::row_min()
}

/// The width a column of names takes at Expanded (see [`columns`]).
const GROUND_COLUMN_W: f32 = 360.0;

/// How long a name just added keeps the selected fill.
const REVEAL_SECS: f64 = 1.5;

/// How many columns of names: `clamp(floor(w / GROUND_COLUMN_W), 2, 3)` at Expanded, else one.
fn columns(room: &Room) -> usize {
    if room.size.expanded() {
        ((room.size.width / GROUND_COLUMN_W).floor() as usize).clamp(2, 3)
    } else {
        1
    }
}

/// One hidden name and its Remove button, at the row's right end or, `beside`, right
/// after the name (a column's cell: the name and its button read together); the name
/// also opens a Choose Option menu. A `new` name has the selected fill.
fn row(ui: &mut Ui, i: usize, name: &str, sprites: &mut widgets::RowIcons, beside: bool, read_only: bool, new: bool) -> Option<Op> {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_height()), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, name));
    let mut op = None;
    if let Some(0) = widgets::choose_option(&resp, || vec![MenuEntry::new("Remove", Some(name))]) {
        op = Some(Op::Remove(i));
    }
    if !ui.is_rect_visible(rect) {
        return op;
    }
    if new {
        ui.painter().rect_filled(rect, theme::RADIUS, theme::SELECTED_FILL);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
    }
    widgets::focus_ring(ui, &resp, rect);
    // The sprite slot is always reserved, so names line up with or without one.
    let slot = egui::Rect::from_min_size(
        egui::pos2(rect.left() + theme::SPACE_S, rect.center().y - widgets::ROW_ICON / 2.0),
        vec2(widgets::ROW_ICON, widgets::ROW_ICON),
    );
    sprites.paint(ui, slot, name, true);
    // The plain body face: names in a list read as text, not as labels.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let g = ui.painter().layout_no_wrap(name.to_owned(), font, theme::TEXT);
    let pos = egui::pos2(slot.right() + widgets::ROW_ICON_GAP, rect.center().y - g.size().y / 2.0);
    let right = if beside { (pos.x + g.size().x + theme::SPACE_S + widgets::button_width(ui, "Remove")).min(rect.right()) } else { rect.right() };
    let room = egui::Rect::from_min_max(rect.min, egui::pos2(right, rect.max.y));
    let button = ui.scope_builder(UiBuilder::new().max_rect(room).layout(Layout::right_to_left(Align::Center)), |ui| {
        // Read only it looks inactive; a tap on it says why (see `GroundView::commit`).
        if read_only {
            ui.multiply_opacity(ui.visuals().disabled_alpha());
        }
        widgets::button_named(ui, "Remove", &format!("Remove {name}"))
    });
    let clip = egui::Rect::from_min_max(rect.min, egui::pos2(button.inner.rect.left() - theme::SPACE_S, rect.max.y));
    let painter = ui.painter().with_clip_rect(clip);
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("ground-name-x", i)), pos.x));
    painter.galley(pos, g, theme::TEXT);
    if button.inner.clicked() {
        op = Some(Op::Remove(i));
    }
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, theme::BORDER));
    op
}

/// The order the names are listed in, as file indices: A-Z without case, then as
/// spelled. Only the list is sorted; the file keeps its order.
fn display_order(hidden: &[String]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..hidden.len()).collect();
    order.sort_by_cached_key(|&i| (hidden[i].to_lowercase(), hidden[i].as_str()));
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_order_is_a_to_z() {
        let names: Vec<String> = ["bones", "Zzz", "Ashes", "Bones", "*ranarr*", "bones"].map(str::to_owned).to_vec();
        // Without case, then as spelled ("Bones" before "bones"); equal names in file order.
        assert_eq!(display_order(&names), [4, 2, 3, 0, 5, 1]);
        assert!(display_order(&[]).is_empty());
    }
}
