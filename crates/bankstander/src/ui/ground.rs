//! The hidden ground items view: the names the game hides on the ground, as a
//! searchable list with a remove button per row, and "+ Hide items", which opens the add dialog
//! (the typed name, then the matching items). Only the tail of `preferences2.dat` changes.
//!
//! The game matches these by name (wildcards such as `*` included), so a typed name is
//! never checked against the item list; the list only offers suggestions. Edits are
//! tried on a copy of the prefs and only applied through `Session::commit` (which
//! is the one edit path) when the file really changes.

use eframe::egui::{self, vec2, Align, Frame, Layout, Margin, RichText, Sense, Ui, UiBuilder, WidgetInfo, WidgetType};
use osrs_formats::Prefs;
use osrs_items::ItemDb;
use osrs_sync::FileKind;

use crate::add_dialog::{AddDialog, AddEvent, AddRow};
use crate::app::count_label;
use crate::icons::Icons;
use crate::session::{Area, Parsed, Session};
use crate::text_input;
use crate::ui::layout::{self, Room, READABLE_W};
use crate::ui::picker::{first_matches, ItemSearch};
use crate::ui::{session_bar, theme};
use crate::ui::widgets::{self, MenuEntry};

const NO_SESSION: &str = "No account open";
/// The add dialog's title and its hint with an empty box.
pub(crate) const ADD_TITLE: &str = "Hide items";
pub(crate) const ADD_HINT: &str = "Type a name (* for any text). Tap a result to hide it.";

/// Hides `name`. Refused if it is empty, already hidden (case-sensitive) or has a
/// character the game can't store (see `swaps_state::unencodable_note`); `p` is left as
/// it was then.
pub fn add_ground_item(p: &mut Prefs, name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Type a name first.".into());
    }
    if p.hidden_ground_items().iter().any(|n| n == name) {
        return Err(format!("{name} is already hidden."));
    }
    if let Some(note) = crate::swaps_state::unencodable_note(name) {
        return Err(note);
    }
    // A fresh account has no hidden-items section yet; the first name adds it.
    let tail = p.tail.clone();
    p.hidden_ground_items_mut().push(name.to_owned());
    // The file's own encoder decides what can be written.
    if let Err(e) = p.to_bytes() {
        p.tail = tail;
        return Err(format!("Not added: {e}"));
    }
    Ok(())
}

/// Stops hiding the name at `idx` (a position past the end does nothing).
pub fn remove_ground_item(p: &mut Prefs, idx: usize) {
    if idx < p.hidden_ground_items().len() {
        p.hidden_ground_items_mut().remove(idx);
    }
}

#[derive(Default)]
pub struct GroundView {
    filter: String,
    /// The add dialog, while open.
    add: AddDialog,
    /// Its item matches.
    add_search: ItemSearch,
    /// Why the last add was refused (shown under "+ Hide items").
    error: Option<String>,
    /// Ctrl+F: the search field takes keyboard focus on its next draw.
    pub(crate) focus_search: bool,
}

pub(crate) enum Op {
    Add(String),
    Remove(usize),
}

impl GroundView {
    /// Another file (or account) was opened: an open add dialog goes, as if dropped.
    pub fn reset(&mut self) {
        self.add = AddDialog::default();
        self.error = None;
    }

    /// Back (or Escape): this screen has no mode of its own to close (its add dialog is
    /// a modal, closed before this is asked), so always false.
    pub fn back(&mut self) -> bool {
        false
    }

    pub fn ui(&mut self, ui: &mut Ui, room: &Room, session: Option<&mut Session>, db: &ItemDb, icons: &mut Icons) {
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
            let shown: Vec<usize> =
                (0..hidden.len()).filter(|&i| needle.is_empty() || hidden[i].to_lowercase().contains(&needle)).collect();
            let summary = if needle.is_empty() {
                count_label(hidden.len(), "hidden name")
            } else {
                format!("{} of {}", shown.len(), count_label(hidden.len(), "hidden name"))
            };
            widgets::muted(ui, format!("{summary}. Hold or right-click a name to remove it."));
            ui.separator();
            if shown.is_empty() {
                let text = if hidden.is_empty() { "Nothing is hidden yet." } else { "No hidden name matches." };
                ui.label(RichText::new(text).color(theme::MUTED));
            }
            shown
        }).inner);
        let sides = Margin { top: 0, ..margin };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_height(), shown.len().div_ceil(cols), |ui, range| {
            layout::readable(ui, max_w, |ui| Frame::new().inner_margin(sides).show(ui, |ui| {
                for r in range {
                    let cells = &shown[r * cols..shown.len().min((r + 1) * cols)];
                    if cols == 1 {
                        if let Some(o) = row(ui, cells[0], &hidden[cells[0]], &mut sprites, false, !enabled) {
                            op = Some(o);
                        }
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = theme::SPACE_M;
                        let w = (ui.available_width() - theme::SPACE_M * (cols - 1) as f32) / cols as f32;
                        for &i in cells {
                            if let Some(o) = ui.allocate_ui(vec2(w, row_height()), |ui| row(ui, i, &hidden[i], &mut sprites, true, !enabled)).inner {
                                op = Some(o);
                            }
                        }
                    });
                }
            }));
        });
        if let Some(o) = self.add_dialog(ui.ctx(), hidden, db, icons) {
            op = Some(o);
        }
        if let Some(op) = op {
            self.commit(session, op);
        }
    }

    /// Why the last add was refused, if it was.
    fn add_error(&self, ui: &mut Ui) {
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).small().color(theme::DANGER));
        }
    }

    /// "+ Hide items".
    fn add_bar(&mut self, ui: &mut Ui) {
        if widgets::action_button(ui, "+ Hide items").clicked() {
            self.add.open("ground-add", ADD_TITLE, ADD_HINT);
            self.error = None;
        }
    }

    /// The add dialog, while it is open: "Hide “<typed text>”", then the matching items,
    /// a ✓ on each name already hidden. A tapped row hides its name (a ✓ row does
    /// nothing); the dialog stays open.
    fn add_dialog(&mut self, ctx: &egui::Context, hidden: &[String], db: &ItemDb, icons: &mut Icons) -> Option<Op> {
        if !self.add.is_open() {
            return None;
        }
        let is_hidden = |n: &str| hidden.iter().any(|h| h == n);
        let typed = self.add.query().trim().to_owned();
        let mut names = Vec::new();
        let mut rows = Vec::new();
        if !typed.is_empty() {
            rows.push(AddRow { label: format!("Hide “{typed}”"), id: None, icon: None, ticked: is_hidden(&typed) });
            names.push(typed.clone());
        }
        let (found, cut) = first_matches(self.add_search.ids(db, &typed));
        for &id in found {
            let Some(item) = db.get(id) else { continue };
            rows.push(AddRow { label: item.name.clone(), id: Some(id), icon: icons.file(ctx, db, id), ticked: is_hidden(&item.name) });
            names.push(item.name.clone());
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
        let committed = session.commit(Area::GroundItems, |p: &Prefs, trial: &mut Prefs| match &op {
            Op::Add(name) => add_ground_item(trial, name).map(|()| None),
            Op::Remove(i) => {
                remove_ground_item(trial, *i);
                Ok(p.hidden_ground_items().get(*i).map(|n| format!("Removed \"{n}\"")))
            }
        });
        self.error = committed.err();
    }
}

fn row_height() -> f32 {
    widgets::row_min()
}

/// The width a column of names takes at Expanded (see [`columns`]).
const GROUND_COLUMN_W: f32 = 360.0;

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
/// also opens a Choose Option menu.
fn row(ui: &mut Ui, i: usize, name: &str, sprites: &mut widgets::RowIcons, beside: bool, read_only: bool) -> Option<Op> {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_height()), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, name));
    let mut op = None;
    if let Some(0) = widgets::choose_option(&resp, || vec![MenuEntry::new("Remove", Some(name))]) {
        op = Some(Op::Remove(i));
    }
    if !ui.is_rect_visible(rect) {
        return op;
    }
    if resp.hovered() {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn prefs() -> Prefs {
        Prefs::parse(include_bytes!("../../../osrs-formats/tests/fixtures/prefs_u0.dat")).unwrap()
    }

    #[test]
    fn add_rejects_duplicate() {
        let mut p = prefs();
        let before = p.clone();
        let e = add_ground_item(&mut p, "Gold ring").unwrap_err();
        assert!(e.contains("already"), "{e}");
        assert_eq!(p, before, "refused: unchanged");
        assert!(add_ground_item(&mut p, "gold ring").is_ok(), "case-sensitive");
        assert_ne!(p, before);
        assert!(add_ground_item(&mut p, "").is_err());
    }

    #[test]
    fn add_rejects_unencodable() {
        let mut p = prefs();
        let before = p.clone();
        let e = add_ground_item(&mut p, "Bone \u{1f356}").unwrap_err();
        assert_eq!(Some(e), crate::swaps_state::unencodable_note("Bone \u{1f356}"), "the same words as Swaps");
        assert!(add_ground_item(&mut p, "a\0b").is_err());
        assert_eq!(p, before, "refused: unchanged");
        assert!(add_ground_item(&mut p, "Caf\u{e9} *").is_ok(), "cp1252 letters and wildcards are fine");
        assert_eq!(Prefs::parse(&p.to_bytes().unwrap()).unwrap().hidden_ground_items().last().unwrap(), "Caf\u{e9} *");
    }

    /// A fresh account: one record and a tail with no sections.
    fn fresh() -> Prefs {
        let mut b = vec![5, 0, 1, 0x02, 0x34, 2];
        b.extend_from_slice(b"Alt\0\0\0");
        Prefs::parse(&b).unwrap()
    }

    #[test]
    fn first_item_on_fresh_file() {
        let mut p = fresh();
        let before = p.clone();
        remove_ground_item(&mut p, 0);
        assert!(add_ground_item(&mut p, "Bone \u{1f356}").is_err());
        assert_eq!(p, before, "nothing to remove, refused add: no section added");
        add_ground_item(&mut p, "Bones").unwrap();
        let again = Prefs::parse(&p.to_bytes().unwrap()).unwrap();
        assert_eq!(again.hidden_ground_items(), ["Bones".to_string()]);
        assert_eq!(again.records, before.records);
    }

    #[test]
    fn remove_then_roundtrip_count() {
        let mut p = prefs();
        assert_eq!(p.hidden_ground_items().len(), 96);
        let gone = p.hidden_ground_items()[3].clone();
        remove_ground_item(&mut p, 3);
        remove_ground_item(&mut p, 999); // out of range: nothing
        let again = Prefs::parse(&p.to_bytes().unwrap()).unwrap();
        assert_eq!(again.hidden_ground_items().len(), 95);
        assert!(!again.hidden_ground_items().contains(&gone));
        let orig = prefs();
        assert_eq!((again.records, again.tail.len()), (orig.records, orig.tail.len()));
    }
}
