//! The hidden ground items view: the names the game hides on the ground, as a
//! searchable list with a remove button per row, and an add field with item-name
//! suggestions. Only the tail of `preferences2.dat` changes.
//!
//! The game matches these by name (wildcards such as `*` included), so a typed name is
//! never checked against the item list; the list only offers suggestions. Edits are
//! tried on a copy of the prefs and only written through `Session::prefs_mut` (which
//! marks the file changed) when the file really changes.

use eframe::egui::{self, vec2, Align, Frame, Layout, Margin, RichText, Sense, Ui, UiBuilder, WidgetInfo, WidgetType};
use osrs_formats::Prefs;
use osrs_items::ItemDb;
use osrs_sync::FileKind;

use crate::app::count_label;
use crate::icons::Icons;
use crate::session::{Parsed, Session};
use crate::text_input;
use crate::ui::theme;
use crate::ui::widgets::{self, ChipKind, MenuEntry};

const NO_SESSION: &str = "Open game files or a folder on the Sync screen.";
/// Most item-name suggestions shown under the add field.
const SUGGESTIONS: usize = 5;

/// Hides `name`. Refused if it is empty, already hidden (case-sensitive) or can't be
/// written as Windows-1252; `p` is left as it was then.
pub fn add_ground_item(p: &mut Prefs, name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Type a name first.".into());
    }
    if p.hidden_ground_items().iter().any(|n| n == name) {
        return Err(format!("{name} is already hidden."));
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
    new_name: String,
    /// Why the last add was refused (the typed text stays).
    error: Option<String>,
}

enum Op {
    Add(String),
    Remove(usize),
}

impl GroundView {
    pub fn ui(&mut self, ui: &mut Ui, session: Option<&mut Session>, db: &ItemDb, icons: &mut Icons) {
        let mut sprites = widgets::RowIcons { db, icons };
        let Some(session) = session else { return note(ui, RichText::new(NO_SESSION).color(theme::MUTED)) };
        let name = FileKind::Preferences2.file_name();
        let prefs = match session.prefs() {
            Parsed::Ok(p) => p,
            Parsed::Locked(r) => {
                let text = format!("{name} is not understood, so its hidden ground items can't be shown ({r}). Pull and push still copy it.");
                return note(ui, RichText::new(text).color(theme::DANGER));
            }
            Parsed::Missing => return note(ui, RichText::new(format!("{name} is missing.")).color(theme::MUTED)),
        };
        let mut op = None;
        let hidden = prefs.hidden_ground_items();
        widgets::action_bar(ui, "ground-actions", |ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                if let Some(o) = self.add_bar(ui, hidden, db) {
                    op = Some(o);
                }
            });
        });
        let margin = Margin { left: 10, right: 10, top: 8, bottom: 0 };
        Frame::new().inner_margin(margin).show(ui, |ui| {
            text_input::field(ui, "ground-search", "Search hidden items", &mut self.filter, "Search hidden items", ui.available_width().min(320.0));
            let needle = self.filter.trim().to_lowercase();
            let shown: Vec<usize> =
                (0..hidden.len()).filter(|&i| needle.is_empty() || hidden[i].to_lowercase().contains(&needle)).collect();
            let summary = if needle.is_empty() {
                count_label(hidden.len(), "hidden name")
            } else {
                format!("{} of {}", shown.len(), count_label(hidden.len(), "hidden name"))
            };
            ui.label(RichText::new(format!("{summary}. Hold or right-click a name for more.")).small().color(theme::MUTED));
            ui.separator();
            if shown.is_empty() {
                let text = if hidden.is_empty() { "Nothing is hidden yet." } else { "No hidden name matches." };
                ui.label(RichText::new(text).color(theme::MUTED));
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_height(), shown.len(), |ui, range| {
                for &i in &shown[range] {
                    if let Some(o) = row(ui, i, &hidden[i], &mut sprites) {
                        op = Some(o);
                    }
                }
            });
        });
        if let Some(op) = op {
            self.commit(session, op);
        }
    }

    /// The add field with its button, and name suggestions above them.
    fn add_bar(&mut self, ui: &mut Ui, hidden: &[String], db: &ItemDb) -> Option<Op> {
        let q = self.new_name.trim();
        if !q.is_empty() && !db.is_empty() {
            let names: Vec<&str> = db
                .search(q, SUGGESTIONS + hidden.len().min(SUGGESTIONS))
                .into_iter()
                .map(|i| i.name.as_str())
                .filter(|n| *n != q && !hidden.iter().any(|h| h == n))
                .take(SUGGESTIONS)
                .collect();
            if !names.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for n in names {
                        if widgets::chip(ui, n, ChipKind::Normal, false).clicked() {
                            self.new_name = n.to_owned();
                            self.error = None;
                        }
                    }
                });
            }
        }
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).small().color(theme::DANGER));
        }
        let mut op = None;
        ui.horizontal(|ui| {
            let button = ui.available_width().min(96.0);
            let w = (ui.available_width() - button - ui.spacing().item_spacing.x).max(80.0);
            let field = text_input::field(ui, "ground-add", "Name to hide", &mut self.new_name, "Name to hide (item, or with *)", w);
            if field.changed() {
                self.error = None;
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ready = !self.new_name.trim().is_empty();
            let clicked = ui.add_enabled(ready, |ui: &mut egui::Ui| widgets::primary_button_wide(ui, "Hide", button)).clicked();
            if (clicked || enter) && ready {
                op = Some(Op::Add(self.new_name.trim().to_owned()));
            }
        });
        op
    }

    /// Applies `op` to a copy of the prefs; only a real change is written to the session.
    fn commit(&mut self, session: &mut Session, op: Op) {
        let Some(p) = session.prefs().ok() else { return };
        let mut trial = p.clone();
        match &op {
            Op::Add(name) => {
                if let Err(e) = add_ground_item(&mut trial, name) {
                    self.error = Some(e);
                    return;
                }
            }
            Op::Remove(i) => remove_ground_item(&mut trial, *i),
        }
        self.error = None;
        if &trial != p {
            if let Some(m) = session.prefs_mut() {
                *m = trial;
            }
            if matches!(op, Op::Add(_)) {
                self.new_name.clear();
            }
        }
    }
}

fn row_height() -> f32 {
    widgets::min_touch().max(40.0)
}

/// One hidden name and its Remove button; the name also opens a Choose Option menu.
fn row(ui: &mut Ui, i: usize, name: &str, sprites: &mut widgets::RowIcons) -> Option<Op> {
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
    let button = ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)), |ui| {
        widgets::button(ui, "Remove")
    });
    // The sprite slot is always reserved, so names line up with or without one.
    let slot = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 6.0, rect.center().y - widgets::ROW_ICON / 2.0),
        vec2(widgets::ROW_ICON, widgets::ROW_ICON),
    );
    sprites.paint(ui, slot, name, true);
    // The plain body face: names in a list read as text, not as labels.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let g = ui.painter().layout_no_wrap(name.to_owned(), font, theme::TEXT);
    let clip = egui::Rect::from_min_max(rect.min, egui::pos2(button.inner.rect.left() - 6.0, rect.max.y));
    let painter = ui.painter().with_clip_rect(clip);
    let pos = egui::pos2(slot.right() + widgets::ROW_ICON_GAP, rect.center().y - g.size().y / 2.0);
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("ground-name-x", i)), pos.x));
    painter.galley(pos, g, theme::TEXT);
    if button.inner.clicked() {
        op = Some(Op::Remove(i));
    }
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, theme::BORDER));
    op
}

/// A message in place of the editor.
fn note(ui: &mut Ui, text: RichText) {
    Frame::new().inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.label(text);
    });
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
        assert!(e.contains("Windows-1252"), "{e}");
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
