//! The side (wide) or bottom (narrow) panel: the item picker (tag icons) and the bank
//! swaps panel; the add dialog of "+ Add items…"; and at Expanded the inspector, whose
//! tabs are an inline add list and the bank swaps panel.

use eframe::egui::{self, RichText, Sense, Ui};
use osrs_formats::{BankTag, SwapLine};
use osrs_sync::FileKind;

use super::grid::error_label;
use super::{BankView, Drag, InspectorTab, Op, PickFor, Side, Source};
use crate::add_dialog::{self, AddEvent, AddRow};
use crate::bank_state::{BankState, Refusal, FULL};
use crate::session::{Parsed, Session};
use crate::swaps_state as st;
use crate::text_input;
use crate::ui::picker::{first_matches, items_missing, Items};
use crate::swaps_state::{apply_edit, Edit};
use crate::ui::theme::{self, label_style};
use crate::ui::widgets::{self, ChipKind, DragGesture};

/// A swap line shown in the bank swaps panel: a withdraw or deposit menu (also when
/// its options are hidden), by the same rule as one bank swap per kind.
fn is_bank_line(l: &SwapLine) -> bool {
    st::bank_kind(&l.options).is_some()
}

/// The add dialog's hint, with an empty box.
fn add_hint() -> String {
    format!("Type a name. {} a result to add it.", widgets::tap_word())
}

/// The add dialog's title and hint for `tag` with `free` cells left, its picks aimed at
/// cell `at` (column, row) if any: a full tag says so up front.
pub(super) fn add_heading(tag: &BankTag, free: usize, at: Option<(i32, i32)>) -> (String, String) {
    let name = tag.name.trim_end();
    let title = match at {
        Some((c, r)) => format!("Add to row {}, col {} of {name} \u{b7} {free} free", r + 1, c + 1),
        None => format!("Add items to {name} \u{b7} {free} free"),
    };
    (title, if free == 0 { FULL.to_owned() } else { add_hint() })
}

/// The inspector's Add items hint, with an empty box.
fn find_hint() -> String {
    format!("Type a name. {} a result to add it, or drag it onto the grid.", widgets::tap_word())
}

/// The bank menus "+ New bank swap" makes a line for.
const BANK_KINDS: [st::OptionsKind; 2] = [st::OptionsKind::BankWithdraw, st::OptionsKind::BankDeposit];

/// Whether `tag` holds item `id` (the add list's ✓).
fn in_tag(tag: &BankTag, id: i32) -> bool {
    tag.items.iter().any(|it| it.id == id)
}

/// Why "Other option" text (trimmed, not empty) can't be added for an item that has no
/// line yet of the `free` kinds: it must be a bank amount (`Withdraw-14`) of one of
/// them. `None` when it can (or when nothing is typed).
fn other_option_note(text: &str, free: &[st::OptionsKind]) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    // A leading "-" would add the option hidden: not a left-click.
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
                self.swaps_ui(ui, session, items, id, true);
                None
            }
        }
    }

    // ---- Inspector (Expanded) ---------------------------------------------------------

    /// The inspector: a picker when one is open (with its Close), else the "Add items"
    /// and "Bank swaps" tabs. It never closes.
    pub(super) fn inspector_ui(&mut self, ui: &mut Ui, session: &mut Session, items: &mut Items, st: &BankState) -> Option<Op> {
        if let Side::Picker(f) = self.side {
            // Ctrl+F finds in the picker that is open.
            if std::mem::take(&mut self.focus_search) {
                self.picker.focus = true;
            }
            return self.picker_ui(ui, items, st, f);
        }
        let was = self.tab;
        if self.focus_search {
            self.tab = InspectorTab::AddItems;
        }
        let tabs = [(InspectorTab::AddItems, "Add items"), (InspectorTab::BankSwaps, "Bank swaps")];
        widgets::underline_tabs_named(ui, &mut self.tab, &tabs, str::to_owned);
        if was == InspectorTab::BankSwaps && self.tab != was {
            // Its line editor and chooser go with it: nothing hidden for Back to close.
            self.lines.reset();
            self.new_swap = false;
            self.swap_text.clear();
        }
        if self.tab != InspectorTab::AddItems {
            // The aim of a clicked empty cell is the Add items tab's: it goes with it.
            self.add_at = None;
        }
        ui.add_space(theme::SPACE_S);
        match self.tab {
            InspectorTab::AddItems => self.find_ui(ui, items, st),
            InspectorTab::BankSwaps => {
                match self.side {
                    Side::Swaps(id) => self.swaps_ui(ui, session, items, id, false),
                    _ => widgets::muted(ui, format!("{} an item to see its bank swaps.", widgets::tap_word())),
                }
                None
            }
        }
    }

    /// The Add items tab: "Search items to add" (aimed at a clicked empty cell, said under
    /// it), the matches (✓ on those already in the open tag) and the limit note. A tap on
    /// a row adds it where [`BankView::pick`] puts it (on a ✓ row, another copy); a row
    /// dragged onto a cell is added there. Read only, the search
    /// is off and the rows look inactive (a tap or drag on one says why).
    fn find_ui(&mut self, ui: &mut Ui, items: &mut Items, st: &BankState) -> Option<Op> {
        let w = ui.available_width();
        let read_only = self.read_only;
        let was = self.find.clone();
        let field = ui.add_enabled_ui(!read_only, |ui| text_input::field(ui, "bank-find", &mut self.find, "Search items to add", w)).inner;
        if self.find != was {
            self.error = None;
        }
        if std::mem::take(&mut self.focus_search) && !text_input::uses_native() {
            field.request_focus();
        }
        // A clicked empty cell: where the next pick goes, as the add dialog's title says it.
        if let (Some(at), Some(t)) = (self.add_at, st.open_tag()) {
            ui.label(RichText::new(add_heading(t, st.room(), Some(at)).0).color(theme::GOLD_INK));
        }
        if let Some(e) = self.error.as_ref().filter(|e| **e == Refusal::Full) {
            error_label(ui, e);
        }
        if items_missing(ui, items) {
            return None;
        }
        let Some(tag) = st.open_tag() else {
            widgets::muted(ui, format!("No tag to add to. {} + in the strip to add one.", widgets::tap_word()));
            return None;
        };
        if self.find.trim().is_empty() {
            // The tab's only instruction: at Body size, as the grid's.
            ui.label(RichText::new(find_hint()).text_style(egui::TextStyle::Body).color(theme::MUTED));
            return None;
        }
        let (ids, cut) = first_matches(self.find_search.ids(items.db, &self.find));
        let ids = ids.to_vec();
        let mut op = None;
        widgets::hold_bars(ui, crate::herb_labels::current(ui.ctx()).bank_drag_hold, |ui| egui::ScrollArea::vertical().id_salt("bank-find-list").auto_shrink([false, false]).show(ui, |ui| {
            if read_only {
                ui.multiply_opacity(ui.visuals().disabled_alpha());
            }
            for id in ids {
                let icon = items.icons.file(ui.ctx(), items.db, id);
                let row = AddRow { label: items.label(id), id: Some(id), icon, ticked: in_tag(tag, id), note: None };
                let ctx = ui.ctx().clone();
                let sense = widgets::drag_sense(ui, Sense::click_and_drag());
                let resp = add_dialog::result_row(ui, &mut |id| items.icons.texture(&ctx, items.db, id), &row, sense);
                let hold = crate::herb_labels::current(ui.ctx()).bank_drag_hold;
                // A finger held long enough to arm a drag, then lifted in place, is no
                // tap. (A mouse on a touch screen arms at once: its click still adds.)
                let touch_press = resp.id.with("touch-press");
                let (now, pressed, touch) = ui.input(|i| (i.time, i.pointer.any_pressed(), i.any_touches()));
                if pressed {
                    ui.data_mut(|d| {
                        if resp.is_pointer_button_down_on() && touch {
                            d.insert_temp(touch_press, now);
                        } else {
                            d.remove::<f64>(touch_press);
                        }
                    });
                }
                if widgets::drag_gesture_held(ui, &resp, hold) == DragGesture::Started && self.may_edit() {
                    self.drag = Some(Drag { src: Source::New(id), pos: resp.interact_pointer_pos() });
                }
                if resp.clicked() {
                    // With a hold of 0 a tap in place is a tap.
                    let wait = hold.secs();
                    let held = ui.data_mut(|d| d.remove_temp::<f64>(touch_press)).is_some_and(|t| wait > 0.0 && now - t >= wait);
                    if !held {
                        op = Some(self.pick(st, id));
                    }
                }
            }
            if let Some(note) = add_dialog::limit_note(cut) {
                widgets::muted(ui, note);
            }
        }));
        op
    }

    /// The panel's title line, with a Close button when `closable`; true if Close was
    /// clicked.
    pub(super) fn head(&mut self, ui: &mut Ui, title: &str, target: Option<&str>, closable: bool) -> bool {
        let mut close = false;
        // Close first (from the right), so a long name is cut off before it, not pushed out.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = closable && widgets::button(ui, "Close").clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(title).text_style(label_style()).color(theme::LABEL)).wrap_mode(egui::TextWrapMode::Extend));
                    if let Some(t) = target {
                        ui.add(egui::Label::new(RichText::new(t).text_style(label_style()).color(theme::GOLD_INK)).wrap_mode(egui::TextWrapMode::Truncate));
                    }
                });
            });
        });
        if close {
            self.set_side(Side::None);
        }
        close
    }

    /// The picker panel, scrolled as a whole: on the phone the keyboard can cover the
    /// lower half of the screen, where the panel's fields are in portrait, so it ends
    /// with room to scroll them up above the keyboard while typing.
    pub(super) fn picker_ui(&mut self, ui: &mut Ui, items: &mut Items, st: &BankState, f: PickFor) -> Option<Op> {
        let out = egui::ScrollArea::vertical()
            .id_salt("bank-picker-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let op = self.picker_content(ui, items, st, f);
                ui.add_space(text_input::keyboard_room(ui.ctx()));
                op
            });
        self.side_overflow = Some(out.content_size.y - out.inner_rect.height());
        out.inner
    }

    fn picker_content(&mut self, ui: &mut Ui, items: &mut Items, st: &BankState, f: PickFor) -> Option<Op> {
        let icon_of = match f {
            PickFor::Icon(i) => st.tags.get(i).map(|t| t.name.trim_end().to_owned()),
            _ => None,
        };
        let closed = match f {
            PickFor::Icon(_) => self.head(ui, "Icon for", icon_of.as_deref(), true),
            PickFor::NewTag => self.head(ui, "New tag", None, true),
        };
        if closed {
            return None;
        }
        if f == PickFor::NewTag {
            let w = ui.available_width();
            text_input::field(ui, "bank-new-tag", &mut self.new_tag_name, "Tag name", w);
            widgets::muted(ui, format!("Then {} an item for the tag's icon.", widgets::tap_word().to_lowercase()));
            if let Some(e) = &self.error {
                error_label(ui, e);
            }
        }
        let id = self.picker.ui(ui, items)?;
        match f {
            PickFor::Icon(i) => {
                self.set_side(Side::None);
                Some(Op::SetIcon(i, id))
            }
            PickFor::NewTag if self.new_tag_name.trim().is_empty() => {
                self.error = Some(Refusal::Other("Type a name for the new tag first.".into()));
                None
            }
            // The panel closes in `commit` once the tag is added.
            PickFor::NewTag => Some(Op::AddTag(self.new_tag_name.clone(), id)),
        }
    }

    /// The add dialog of "+ Add items…" or of a tapped empty cell (titled by
    /// [`add_heading`]), while it is open: the items matching what is typed, a ✓ on those
    /// already in the open tag. A tapped row is added to the tag (on a ✓ row, another
    /// copy), where [`BankView::pick`] puts it.
    pub(super) fn add_dialog(&mut self, ctx: &egui::Context, items: &mut Items, st: &BankState) -> Option<Op> {
        if !self.add.is_open() {
            return None;
        }
        // Counted again each frame: it stays open over one add after another.
        let tag = st.open_tag();
        if let Some(t) = tag {
            let (title, hint) = add_heading(t, st.room(), self.add_at);
            self.add.set_heading(&title, &hint);
        }
        let (ids, cut) = first_matches(self.add_search.ids(items.db, self.add.query()));
        let rows: Vec<AddRow> = ids
            .iter()
            .map(|&id| AddRow { label: items.label(id), id: Some(id), icon: items.icons.file(ctx, items.db, id), ticked: tag.is_some_and(|t| in_tag(t, id)), note: None })
            .collect();
        let mut op = None;
        for e in self.add.show(ctx, &rows, cut, &mut |id| items.icons.texture(ctx, items.db, id)) {
            match e {
                AddEvent::Query(_) => self.error = None,
                AddEvent::Tapped(i) => {
                    if let Some(AddRow { id: Some(id), .. }) = rows.get(i) {
                        op = Some(self.pick(st, *id));
                    }
                }
                // Its aim goes with it: "+ Add items…" adds at the first free cell again.
                AddEvent::Closed => self.add_at = None,
            }
        }
        op
    }

    /// The bank swaps of item `id`; with a Close in its head when `closable` (not in the
    /// inspector, which stays). Its line editor and its New bank swap chooser are one at
    /// a time, and opening either closes the tag rename.
    pub(super) fn swaps_ui(&mut self, ui: &mut Ui, session: &mut Session, items: &mut Items, id: i32, closable: bool) {
        let name = items.name(id).map(str::to_owned);
        let label = items.label(id);
        if self.head(ui, "Bank swaps", Some(&label), closable) {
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
        let read_only = session.read_only(FileKind::EntrySwaps).is_some();
        self.lines.set_read_only(read_only);
        if read_only {
            self.new_swap = false;
        }
        let out = widgets::hold_bars(ui, crate::herb_labels::current(ui.ctx()).swaps_drag_hold, |ui| egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // A mouse drags at once; a finger holds first.
            let how = if widgets::finger_sized() { "hold to drag" } else { "drag to reorder" };
            let hint = if rows.is_empty() {
                format!("No bank swaps for {name} yet.")
            } else if self.lines.editing().is_some() {
                // The open editor's own note says which option is the left-click.
                format!("{} a swap to edit it; {how}.", widgets::tap_word())
            } else {
                format!("{} a swap to edit it; {how}. The first shown option is the left-click.", widgets::tap_word())
            };
            widgets::muted(ui, hint);
            ui.separator();
            let was_editing = self.lines.editing().is_some();
            if let Some(e) = self.lines.show(ui, f, &rows, items.menus, None) {
                edit = Some(e);
            }
            if !was_editing && self.lines.editing().is_some() {
                self.new_swap = false;
                self.swap_text.clear();
                self.drop_rename();
            }
            // One line per kind: only the kinds the item has no line of yet can be added.
            let taken = st::bank_kinds(f, &name, None);
            let free: Vec<st::OptionsKind> = BANK_KINDS.into_iter().filter(|k| !taken.contains(k)).collect();
            if free.is_empty() {
                self.new_swap = false;
            } else {
                let label = if self.new_swap { "Cancel" } else { "+ New bank swap" };
                if ui.add_enabled_ui(!read_only, |ui| widgets::button(ui, label)).inner.clicked() {
                    self.new_swap = !self.new_swap;
                    self.swap_text.clear();
                    if self.new_swap {
                        self.lines.back();
                        self.drop_rename();
                    }
                }
            }
            if self.new_swap {
                widgets::muted(ui, format!("{} the option that should come first:", widgets::tap_word()));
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
        }));
        self.side_overflow = Some(out.content_size.y - out.inner_rect.height());
        self.lines.overlay(ui, f);
        if self.lines.take_tried() {
            session.tried_read_only(FileKind::EntrySwaps);
        }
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
    pub(super) fn bank_lines_include_hidden_ones() {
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
