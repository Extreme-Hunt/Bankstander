//! The side (wide) or bottom (narrow) panel: the item picker (tag icons) and the bank
//! swaps panel; and the add dialog of "+ Add items".

use eframe::egui::{self, RichText, Ui};
use osrs_formats::SwapLine;
use osrs_sync::FileKind;

use super::{BankView, Op, PickFor, Side};
use crate::add_dialog::{AddEvent, AddRow};
use crate::bank_state::BankState;
use crate::session::{Parsed, Session};
use crate::swaps_state as st;
use crate::text_input;
use crate::ui::picker::Items;
use crate::ui::swaps::{apply_edit, Edit};
use crate::ui::theme::{self, label_style};
use crate::ui::widgets::{self, ChipKind};

/// A swap line shown in the bank swaps panel: a withdraw or deposit menu (also when
/// its options are deprioritised), by the same rule as one bank swap per kind.
fn is_bank_line(l: &SwapLine) -> bool {
    st::bank_kind(&l.options).is_some()
}

/// The add dialog's hint, with an empty box.
pub(super) const ADD_HINT: &str = "Type a name. Tap a result to add it.";

/// The bank menus "+ New bank swap" makes a line for.
const BANK_KINDS: [st::OptionsKind; 2] = [st::OptionsKind::BankWithdraw, st::OptionsKind::BankDeposit];

/// Why "Other option" text (trimmed, not empty) can't be added for an item that has no
/// line yet of the `free` kinds: it must be a bank amount (`Withdraw-14`) of one of
/// them. `None` when it can (or when nothing is typed).
fn other_option_note(text: &str, free: &[st::OptionsKind]) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    // A leading "-" would add the option deprioritised: not a left-click.
    let kind = if text.starts_with('-') { None } else { st::bank_kind(&[text]) };
    match kind {
        Some(k) if free.contains(&k) => None,
        Some(k) => Some(format!("This item already has a {} swap: edit it above.", st::bank_word(k))),
        None => Some(match free {
            [k] => {
                let prefix = if *k == st::OptionsKind::BankDeposit { "Deposit-" } else { "Withdraw-" };
                format!("Start with {prefix} and an amount, e.g. {prefix}14.")
            }
            _ => "Start with Withdraw- or Deposit- and an amount, e.g. Withdraw-14.".to_owned(),
        }),
    }
}

impl BankView {
    // ---- Side panel: picker and bank swaps -------------------------------------------

    pub(super) fn side_ui(&mut self, ui: &mut Ui, session: &mut Session, items: &mut Items, st: &BankState) -> Option<Op> {
        match self.side {
            Side::None => None,
            Side::Picker(f) => self.picker_ui(ui, items, st, f),
            Side::Swaps(id) => {
                self.swaps_ui(ui, session, items, id);
                None
            }
        }
    }

    /// The panel's title line with a Close button; true if Close was clicked.
    pub(super) fn head(&mut self, ui: &mut Ui, title: &str, target: Option<&str>) -> bool {
        let mut close = false;
        // Close first (from the right), so a long name is cut off before it, not pushed out.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = widgets::button(ui, "Close").clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(title).text_style(label_style()).color(theme::LABEL)).wrap_mode(egui::TextWrapMode::Extend));
                    if let Some(t) = target {
                        ui.add(egui::Label::new(RichText::new(t).text_style(label_style()).color(theme::GOLD_INK)).wrap_mode(egui::TextWrapMode::Truncate));
                    }
                });
            });
        });
        if close {
            self.side = Side::None;
        }
        close
    }

    /// The picker panel, scrolled as a whole: on the phone the keyboard can cover the
    /// lower half of the screen, where the panel's fields are in portrait, so it ends
    /// with room to scroll them up above the keyboard while typing.
    pub(super) fn picker_ui(&mut self, ui: &mut Ui, items: &mut Items, st: &BankState, f: PickFor) -> Option<Op> {
        egui::ScrollArea::vertical()
            .id_salt("bank-picker-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let op = self.picker_content(ui, items, st, f);
                ui.add_space(text_input::keyboard_room(ui.ctx()));
                op
            })
            .inner
    }

    fn picker_content(&mut self, ui: &mut Ui, items: &mut Items, st: &BankState, f: PickFor) -> Option<Op> {
        let icon_of = match f {
            PickFor::Icon(i) => st.tags.get(i).map(|t| t.name.trim_end().to_owned()),
            _ => None,
        };
        let closed = match f {
            PickFor::Icon(_) => self.head(ui, "Icon for", icon_of.as_deref()),
            PickFor::NewTag => self.head(ui, "New tag", None),
        };
        if closed {
            return None;
        }
        if f == PickFor::NewTag {
            let w = ui.available_width();
            text_input::field(ui, "bank-new-tag", &mut self.new_tag_name, "Tag name", w);
            widgets::muted(ui, "Then tap an item for the tag's icon.");
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(theme::DANGER));
            }
        }
        let id = self.picker.ui(ui, items)?;
        match f {
            PickFor::Icon(i) => {
                self.side = Side::None;
                Some(Op::SetIcon(i, id))
            }
            PickFor::NewTag if self.new_tag_name.trim().is_empty() => {
                self.error = Some("Type a name for the new tag first.".into());
                None
            }
            // The panel closes in `commit` once the tag is added.
            PickFor::NewTag => Some(Op::AddTag(self.new_tag_name.clone(), id)),
        }
    }

    /// The add dialog of "+ Add items" (titled "Add items to <tag>"), while it is open: the items matching what is
    /// typed, a ✓ on those added since it opened. A tapped row is added to the open tag
    /// (once: a ✓ row does nothing).
    pub(super) fn add_dialog(&mut self, ctx: &egui::Context, items: &mut Items) -> Option<Op> {
        if !self.add.is_open() {
            return None;
        }
        let ids = self.add_search.ids(items.db, self.add.query()).to_vec();
        let rows: Vec<AddRow> = ids
            .into_iter()
            .map(|id| AddRow { label: items.label(id), id: Some(id), icon: items.icons.file(ctx, items.db, id), ticked: self.added.contains(&id) })
            .collect();
        let mut op = None;
        for e in self.add.show(ctx, &rows) {
            if let AddEvent::Tapped(i) = e {
                if let Some(AddRow { id: Some(id), ticked: false, .. }) = rows.get(i) {
                    op = Some(Op::AddItem(*id));
                }
            }
        }
        op
    }

    pub(super) fn swaps_ui(&mut self, ui: &mut Ui, session: &mut Session, items: &mut Items, id: i32) {
        let name = items.name(id).map(str::to_owned);
        let label = items.label(id);
        if self.head(ui, "Bank swaps", Some(&label)) {
            return;
        }
        let Some(name) = name else {
            ui.label(RichText::new("No swap data: this item isn't in the item list, so its name is unknown.").color(theme::MUTED));
            return;
        };
        let file = FileKind::EntrySwaps.file_name();
        let f = match session.swaps() {
            Parsed::Ok(f) => f,
            Parsed::Locked(r) => {
                ui.label(RichText::new(format!("{file}: not understood ({r}). Tags can still be edited.")).color(theme::DANGER));
                return;
            }
            Parsed::Missing => {
                ui.label(RichText::new(format!("{file} is missing, so there are no swaps to edit.")).color(theme::MUTED));
                return;
            }
        };
        // Any case: a "magic secateurs" line is this item's too (as the one-per-kind
        // rule and the game's menus see it).
        let rows: Vec<usize> = st::indices_named(f, &name).into_iter().filter(|&i| is_bank_line(&f.lines[i])).collect();
        let mut edit = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let hint = if rows.is_empty() {
                format!("No bank swaps for {name} yet.")
            } else {
                "The first option is the left-click. Drag to reorder, tap to move to the bottom; hold or right-click for more.".to_owned()
            };
            widgets::muted(ui, hint);
            ui.separator();
            if let Some(e) = self.lines.show(ui, f, &rows, items.menus, None) {
                edit = Some(e);
            }
            // One line per kind: only the kinds the item has no line of yet can be added.
            let taken = st::bank_kinds(f, &name, None);
            let free: Vec<st::OptionsKind> = BANK_KINDS.into_iter().filter(|k| !taken.contains(k)).collect();
            if free.is_empty() {
                self.new_swap = false;
            } else {
                let label = if self.new_swap { "Cancel" } else { "+ New bank swap" };
                if widgets::button(ui, label).clicked() {
                    self.new_swap = !self.new_swap;
                    self.swap_text.clear();
                }
            }
            if self.new_swap {
                widgets::muted(ui, "Tap the option that should come first:");
                ui.horizontal_wrapped(|ui| {
                    for &k in &free {
                        let options = st::options_for(items.menus, f, &name, k);
                        for o in options.into_iter().filter(|o| st::bank_kind(std::slice::from_ref(o)) == Some(k)) {
                            if widgets::chip(ui, &o, ChipKind::Normal, false).clicked() {
                                edit = Some(Edit::AddLine { name: name.clone(), options: vec![o] });
                            }
                        }
                    }
                });
                let mut note = None;
                ui.horizontal_wrapped(|ui| {
                    text_input::field(ui, "bank-swap-text", &mut self.swap_text, "Other option", 160.0);
                    let text = self.swap_text.trim();
                    note = other_option_note(text, &free);
                    let ok = !text.is_empty() && note.is_none();
                    if ui.add_enabled(ok, |ui: &mut egui::Ui| widgets::button(ui, "Add")).clicked() {
                        edit = Some(Edit::AddLine { name: name.clone(), options: vec![text.to_owned()] });
                    }
                });
                crate::ui::swaps::show_note(ui, note.as_deref());
            }
            // Room to scroll "Other option" up above the phone's keyboard while typing.
            ui.add_space(text_input::keyboard_room(ui.ctx()));
        });
        self.lines.overlay(ui, f);
        if let Some(e) = edit {
            if matches!(e, Edit::AddLine { .. }) {
                self.new_swap = false;
                self.swap_text.clear();
            }
            if apply_edit(session, false, &e) {
                self.lines.reset();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    pub(super) fn bank_lines_include_deprioritised_ones() {
        let l = |s: &str| SwapLine::from_csv(s);
        assert!(is_bank_line(&l("Ranarr seed,Withdraw-All")));
        assert!(is_bank_line(&l("Ranarr seed,-Withdraw-1,Withdraw-All")));
        assert!(is_bank_line(&l("Avantoe,Deposit-All")));
        assert!(!is_bank_line(&l("Ranarr seed,Plant,Use")));
        assert!(!is_bank_line(&l("Bank deposit box,Deposit-box")), "not a bank amount");
        let both = [st::OptionsKind::BankWithdraw, st::OptionsKind::BankDeposit];
        assert_eq!(other_option_note("Withdraw-14", &both), None);
        assert!(other_option_note("-Withdraw-14", &both).is_some_and(|n| n.starts_with("Start with")));
    }
}
