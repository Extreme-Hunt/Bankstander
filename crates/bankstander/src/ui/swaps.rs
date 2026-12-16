//! Entry swaps / alt swaps editor. Renders from the read accessors; an edit is worked
//! out while drawing, tried on a copy, and only applied through the session's `_mut`
//! accessor (which marks the file changed) when it really changes something.
//!
//! A line shows its options as chips (tap opens the line's editor, drag reorders, hold for the
//! line's menu). In edit mode it becomes a list with one framed row per option (drag
//! handle, name, deprioritise toggle, remove) and the menu's unused options below it
//! ([`OptionList`], also used by "+ New swap" and the bank swaps panel).

use std::collections::HashMap;

use eframe::egui::{self, vec2, Align2, Margin, Pos2, Rect, RichText, Sense, Stroke};
use osrs_formats::{SwapFile, SwapLine};
use osrs_items::ItemDb;
use osrs_menus::MenuIndex;
use osrs_sync::FileKind;

use crate::add_dialog::{AddDialog, AddEvent, AddRow};
use crate::icons::Icons;
use crate::session::{Area, Parsed, Session};
use crate::swaps_state::{self as st, LineFilter, OptionsKind, SwapsState};
use crate::text_input;
use crate::ui::layout::{Room, Size};
use crate::ui::picker::{first_matches, LIMIT};
use crate::ui::theme;
use crate::ui::widgets::{self, ChipKind, DragGesture, MenuEntry};

/// One change the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Move { line: usize, from: usize, to: usize },
    Dash { line: usize, opt: usize },
    Remove { line: usize, opt: usize },
    Add { line: usize, opt: String },
    Delete(usize),
    AddLine { name: String, options: Vec<String> },
}

impl Edit {
    pub fn apply(&self, f: &mut SwapFile) {
        match self {
            Edit::Move { line, from, to } => st::move_option(f, *line, *from, *to),
            Edit::Dash { line, opt } => st::toggle_dash(f, *line, *opt),
            Edit::Remove { line, opt } => st::remove_option(f, *line, *opt),
            Edit::Add { line, opt } => st::add_option(f, *line, opt.clone()),
            Edit::Delete(line) => st::delete_line(f, *line),
            Edit::AddLine { name, options } => st::add_short_line(f, name, options.clone()),
        }
    }

    /// The Undo toast's text for this edit to `f` (before it is made): a remove or a
    /// reorder names what went or moved; an add, or putting an option back, has none.
    fn snack(&self, f: &SwapFile) -> Option<String> {
        let opt = |line: usize, o: usize| f.lines.get(line)?.options.get(o).cloned();
        let bare = |o: String| o.strip_prefix('-').map(str::to_owned).unwrap_or(o);
        match self {
            Edit::Delete(line) => f.lines.get(*line).map(|l| format!("Removed \"{}\"", l.name)),
            Edit::Remove { line, opt: o } => opt(*line, *o).map(|o| format!("Removed \"{}\"", bare(o))),
            Edit::Dash { line, opt: o } => opt(*line, *o).filter(|o| !o.starts_with('-')).map(|o| format!("Moved \"{o}\" to the bottom")),
            Edit::Move { line, from, .. } => opt(*line, *from).map(|o| format!("Moved \"{}\"", bare(o))),
            Edit::Add { .. } | Edit::AddLine { .. } => None,
        }
    }
}

/// One change to a list of options: a line's in edit mode, or the new swap's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptEdit {
    Move { from: usize, to: usize },
    Dash(usize),
    Remove(usize),
    Add(String),
}

impl OptEdit {
    /// The same change to line `line` of a file.
    pub fn on_line(self, line: usize) -> Edit {
        match self {
            OptEdit::Move { from, to } => Edit::Move { line, from, to },
            OptEdit::Dash(opt) => Edit::Dash { line, opt },
            OptEdit::Remove(opt) => Edit::Remove { line, opt },
            OptEdit::Add(opt) => Edit::Add { line, opt },
        }
    }

    /// Applies it to options that are not in a file yet, by a file line's rules.
    pub fn apply_to(self, options: &mut Vec<String>) {
        let line = SwapLine { name: String::new(), options: std::mem::take(options) };
        let mut f = SwapFile { header: "1".into(), lines: vec![line] };
        self.on_line(0).apply(&mut f);
        *options = f.lines.pop().map(|l| l.options).unwrap_or_default();
    }
}

pub(crate) const CATEGORIES: [(Option<LineFilter>, &str); 8] = [
    (None, "All"),
    (Some(LineFilter::Item), "Item"),
    (Some(LineFilter::Worn), "Worn"),
    (Some(LineFilter::Withdraw), "Withdraw"),
    (Some(LineFilter::Deposit), "Deposit"),
    (Some(LineFilter::Buy), "Buy"),
    (Some(LineFilter::Sell), "Sell"),
    (Some(LineFilter::NpcObject), "NPC/object"),
];

const TABS: [(bool, &str); 2] = [(false, "Swaps"), (true, "Shift-click swaps")];

/// The tabs of the "+ New swap" form: the filters' words, in their order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum NewKind {
    #[default]
    Item,
    Worn,
    Withdraw,
    Deposit,
    Buy,
    Sell,
    NpcObject,
}

impl NewKind {
    fn options_kind(self) -> OptionsKind {
        match self {
            NewKind::Item | NewKind::NpcObject => OptionsKind::Any,
            NewKind::Worn => OptionsKind::Worn,
            NewKind::Withdraw => OptionsKind::BankWithdraw,
            NewKind::Deposit => OptionsKind::BankDeposit,
            NewKind::Buy => OptionsKind::ShopBuy,
            NewKind::Sell => OptionsKind::ShopSell,
        }
    }

    fn of(f: LineFilter) -> NewKind {
        match f {
            LineFilter::Item => NewKind::Item,
            LineFilter::Worn => NewKind::Worn,
            LineFilter::Withdraw => NewKind::Withdraw,
            LineFilter::Deposit => NewKind::Deposit,
            LineFilter::Buy => NewKind::Buy,
            LineFilter::Sell => NewKind::Sell,
            LineFilter::NpcObject => NewKind::NpcObject,
        }
    }
}

/// The menus "+ New swap" makes a line for.
/// "Worn" is only offered for an item with worn options.
pub(crate) const KINDS: [(NewKind, &str); 7] = [
    (NewKind::Item, "Item"),
    (NewKind::Worn, "Worn"),
    (NewKind::Withdraw, "Withdraw"),
    (NewKind::Deposit, "Deposit"),
    (NewKind::Buy, "Buy"),
    (NewKind::Sell, "Sell"),
    (NewKind::NpcObject, "NPC/object"),
];

/// What a Choose Option entry of a line does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineAction {
    /// Edit mode for this line (or back to the chips).
    Edit,
    Dash(usize),
    Delete,
}

/// The Choose Option entries of a line: Edit, one move-to-bottom toggle per option,
/// Delete line.
fn line_menu(l: &SwapLine) -> Vec<(LineAction, MenuEntry)> {
    let name = Some(l.name.as_str());
    let mut out = vec![(LineAction::Edit, MenuEntry::new("Edit", name))];
    for (o, text) in l.options.iter().enumerate() {
        let entry = match text.strip_prefix('-') {
            Some(shown) => MenuEntry::new("Restore", Some(shown)),
            None => MenuEntry::new("Move to bottom", Some(text)),
        };
        out.push((LineAction::Dash(o), entry));
    }
    out.push((LineAction::Delete, MenuEntry::new("Delete line", name)));
    out
}

/// How option `o` (`text`, with any `-`) is shown.
fn chip_kind(o: usize, text: &str) -> ChipKind {
    match (o, text.starts_with('-')) {
        (_, true) => ChipKind::Deprioritised,
        (0, false) => ChipKind::LeftClick,
        _ => ChipKind::Normal,
    }
}

/// The options of `menu` that `used` doesn't have yet (with or without a `-`).
fn unused(menu: Vec<String>, used: &[String]) -> Vec<String> {
    let bare = |o: &str| o.strip_prefix('-').unwrap_or(o).to_owned();
    menu.into_iter().filter(|m| !used.iter().any(|u| bare(u) == *m)).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Dragging {
    line: usize,
    opt: usize,
    /// Last pointer position seen while dragging: on touch the pointer is gone on the
    /// release frame, so the drop uses this.
    pos: Option<Pos2>,
}

/// Applies `e` to the session's entryswaps (`alt`: entryswapsalt) if it changes the
/// file; only then is the file taken through its `_mut` accessor (which marks it
/// changed). An edit that would make a second withdraw or deposit line of a name is
/// not applied (the screens don't offer one; see `st::second_bank_line`). Returns true
/// if line numbers may have moved (lines added or removed).
pub fn apply_edit(session: &mut Session, alt: bool, e: &Edit) -> bool {
    let file = if alt { session.swaps_alt() } else { session.swaps() };
    let Some(file) = file.ok() else { return false };
    let mut trial = file.clone();
    e.apply(&mut trial);
    if &trial == file || st::adds_second_bank_line(file, &trial) {
        return false;
    }
    let shifted = trial.lines.len() != file.lines.len();
    let (kind, area) = if alt { (FileKind::EntrySwapsAlt, Area::ShiftSwaps) } else { (FileKind::EntrySwaps, Area::Swaps) };
    let snack = e.snack(file);
    session.push_undo(kind, area, snack);
    let target = if alt { session.swaps_alt_mut() } else { session.swaps_mut() };
    if let Some(f) = target {
        *f = trial;
    }
    session.note_edit(area);
    shifted
}

#[derive(Default)]
pub struct SwapsView {
    alt: bool,
    state: SwapsState,
    lines: LineEditor,
    new_swap: NewSwap,
    /// Ctrl+F: the search field takes keyboard focus on its next draw.
    pub(crate) focus_search: bool,
    /// Where the scrolling list was drawn last frame (tests aim at it).
    #[cfg(test)]
    list_rect: Option<Rect>,
}

impl SwapsView {
    /// Forgets per-line state, as after a reload (the session's lines may have changed).
    /// An open add dialog goes, as if dropped.
    pub fn reset(&mut self) {
        self.lines.reset();
        self.new_swap.list.reset();
        self.new_swap.add = AddDialog::default();
        self.new_swap.suggested_for = None;
    }

    /// An undo or redo changed a swaps file (`lines_moved`: lines were added or removed);
    /// see [`LineEditor::undone`]. The search, the tab and "+ New swap" stay.
    pub fn undone(&mut self, lines_moved: bool) {
        self.lines.undone(lines_moved);
    }

    /// Back (or Escape): closes the innermost mode, as its own Done or Close would: the
    /// line's editor, else the "+ New swap" panel. False if neither is open.
    pub fn back(&mut self) -> bool {
        if self.lines.back() {
            return true;
        }
        if self.new_swap.open {
            self.new_swap = NewSwap::default();
            return true;
        }
        false
    }

    /// `menus`: the game's menus, for the options a line can use (`None`: not built).
    /// `db`: the item list, for name suggestions in "+ New swap".
    pub fn ui(&mut self, ui: &mut egui::Ui, room: &Room, session: &mut Session, menus: Option<&MenuIndex>, db: &ItemDb, icons: &mut Icons) {
        self.lines.base = egui::Id::new(("swap-lines", self.alt));
        let kind = if self.alt { FileKind::EntrySwapsAlt } else { FileKind::EntrySwaps };
        let parsed = if self.alt { session.swaps_alt() } else { session.swaps() };
        let file = match parsed {
            Parsed::Ok(f) => f,
            Parsed::Locked(reason) => {
                let name = kind.file_name();
                let text = format!("{name}: not understood ({reason}). It is left exactly as it is.");
                self.problem(ui, RichText::new(text).color(theme::DANGER));
                return;
            }
            Parsed::Missing => {
                self.problem(ui, RichText::new(format!("{} is missing.", kind.file_name())).color(theme::MUTED));
                return;
            }
        };
        if let Some(e) = self.view(ui, room.size, file, menus, db, icons) {
            if apply_edit(session, self.alt, &e) {
                self.lines.reset();
            }
        }
    }

    /// The tabs and a message in place of the editor.
    fn problem(&mut self, ui: &mut egui::Ui, text: RichText) {
        egui::Frame::new().inner_margin(Margin { left: theme::SPACE_M as i8, right: theme::SPACE_M as i8, top: theme::SPACE_XS as i8, bottom: 0 }).show(ui, |ui| self.tabs(ui));
        widgets::note(ui, text);
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let mut alt = self.alt;
        if widgets::underline_tabs_named(ui, &mut alt, &TABS, |l| format!("{l} file")) {
            self.alt = alt;
            self.lines.reset();
            // The other file's names.
            self.new_swap.suggested_for = None;
        }
    }

    fn view(&mut self, ui: &mut egui::Ui, size: Size, f: &SwapFile, menus: Option<&MenuIndex>, db: &ItemDb, icons: &mut Icons) -> Option<Edit> {
        let mut edit = None;
        // First, so the list is laid out above it, never under it.
        // Not while the panel is open: it has its own controls, and a second way in is clutter.
        if !self.new_swap.open {
            widgets::action_bar(ui, "swaps-actions", |ui| {
                let w = ui.available_width();
                if widgets::primary_button_wide(ui, "+ New swap", w).clicked() {
                    self.new_swap.begin(self.state.category);
                }
            });
        }
        let margin = Margin { left: theme::SPACE_M as i8, right: theme::SPACE_M as i8, top: theme::SPACE_XS as i8, bottom: 0 };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            // Short (a phone in landscape): the header scrolls away with the list, so the
            // list keeps the room.
            let mut visible = (!size.short).then(|| self.header(ui, size, f, menus));
            let _shown = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let visible = visible.take().unwrap_or_else(|| self.header(ui, size, f, menus));
                if self.new_swap.open {
                    if let Some(e) = self.new_swap.ui(ui, f, menus) {
                        edit = Some(e);
                    }
                }
                if let Some(e) = self.lines.show(ui, f, &visible, menus, Some(&mut widgets::RowIcons { db, icons: &mut *icons })) {
                    edit = Some(e);
                }
                // Room to scroll an option field up above the phone's keyboard while typing.
                ui.add_space(text_input::keyboard_room(ui.ctx()));
            });
            #[cfg(test)]
            {
                self.list_rect = Some(_shown.inner_rect);
            }
        });
        self.lines.overlay(ui, f);
        self.new_swap.add_dialog(ui.ctx(), f, db, icons);
        edit
    }

    /// The Entry/Alt tabs, search, category filter and hint; returns the lines to show.
    fn header(&mut self, ui: &mut egui::Ui, size: Size, f: &SwapFile, menus: Option<&MenuIndex>) -> Vec<usize> {
        self.tabs(ui);
        ui.add_space(theme::SPACE_XS);
        // Side by side when there is room (not Compact), saving a row for the lines.
        let search = |ui: &mut egui::Ui, filter: &mut String, focus: &mut bool| {
            let r = text_input::field(ui, "swaps-search", filter, "Search swaps", ui.available_width().min(320.0));
            if std::mem::take(focus) {
                r.request_focus();
            }
        };
        if !size.compact() {
            ui.horizontal(|ui| {
                search(ui, &mut self.state.filter, &mut self.focus_search);
                widgets::filter_pills(ui, &mut self.state.category, &CATEGORIES, |l| format!("Show {l}"));
            });
        } else {
            search(ui, &mut self.state.filter, &mut self.focus_search);
            ui.add_space(theme::SPACE_XS);
            widgets::filter_pills(ui, &mut self.state.category, &CATEGORIES, |l| format!("Show {l}"));
        }
        let visible = self.state.visible(f, menus);
        ui.label(
            RichText::new(format!(
                "{} of {} lines. Tap a swap to edit its line; hold or right-click for more.",
                visible.len(),
                f.lines.len()
            ))
            .small()
            .color(theme::MUTED),
        );
        ui.separator();
        visible
    }

    /// The visible parts of last frame's option rows (edit mode and "+ New swap") and chips.
    #[cfg(test)]
    pub(crate) fn rows_for_test(&self) -> Vec<Rect> {
        let chips = self.lines.chips.values().copied();
        self.lines.list.shown.iter().chain(&self.new_swap.list.shown).copied().chain(chips).collect()
    }

    #[cfg(test)]
    pub(crate) fn list_rect_for_test(&self) -> Rect {
        self.list_rect.unwrap_or(Rect::NOTHING)
    }

    /// Whether the add dialog's suggestions are kept for a query.
    #[cfg(test)]
    pub(crate) fn suggestions_cached_for_test(&self) -> bool {
        self.new_swap.suggested_for.is_some()
    }

    #[cfg(test)]
    pub(crate) fn filter_for_test(&self) -> &str {
        &self.state.filter
    }
}

/// "+ New swap": a name (picked in the add dialog "+ New swap" opens), then that name's whole menu in the game's
/// order, to reorder or trim before it is added.
#[derive(Default)]
struct NewSwap {
    open: bool,
    /// Scroll the panel into view on its next frame (set when a name is picked).
    reveal: bool,
    name: String,
    /// The add dialog that picks the name, while open.
    add: AddDialog,
    /// Its name suggestions and their item ids, and the query, item count and line
    /// count they were found for.
    suggested: Vec<(String, Option<i32>)>,
    suggested_for: Option<(String, usize, usize)>,
    kind: NewKind,
    /// The name (as the index keys it), menu and game menus (their cache, `None`
    /// without them) that `menu` and `order` are for: menus that arrive later (they load
    /// in the background) or change make them again.
    made_for: Option<(String, NewKind, Option<u32>)>,
    /// Every option of that menu.
    menu: Vec<String>,
    /// The line being made.
    order: Vec<String>,
    list: OptionList,
}

impl NewSwap {
    /// "+ New swap": opens the add dialog. With the panel closed, the menu the list is
    /// filtered to is the one preselected.
    fn begin(&mut self, category: Option<LineFilter>) {
        self.add.open("swaps-add", ADD_TITLE, ADD_HINT);
        if !self.open {
            self.kind = category.map_or(NewKind::Item, NewKind::of);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, f: &SwapFile, menus: Option<&MenuIndex>) -> Option<Edit> {
        let mut edit = None;
        let mut close = false;
        ui.add_space(theme::SPACE_S);
        let panel = widgets::panel(ui, Some("New swap"), |ui| {
            ui.horizontal(|ui| {
                if widgets::button(ui, "Close").clicked() {
                    close = true;
                }
                if !self.name.is_empty() {
                    let name = RichText::new(&self.name).color(theme::GOLD_INK);
                    ui.add(egui::Label::new(name).truncate());
                }
            });
            ui.add_space(theme::SPACE_XS);
            let name = self.name.trim().to_owned();
            let worn = st::default_menu(menus, &name, OptionsKind::Worn).is_some();
            if self.kind == NewKind::Worn && !worn {
                self.kind = NewKind::Item;
            }
            let kinds: Vec<_> = KINDS.into_iter().filter(|(k, _)| *k != NewKind::Worn || worn).collect();
            widgets::filter_pills(ui, &mut self.kind, &kinds, |l| format!("New swap: {l}"));
            if name.is_empty() {
                return;
            }
            let kind = self.kind.options_kind();
            let key = (st::name_key(&name), self.kind, menus.map(|m| m.cache_id));
            if self.made_for.as_ref() != Some(&key) {
                self.menu = st::options_for(menus, f, &name, kind);
                // Only the game's own menu, when known. Examine, sub-options and the
                // file's extras stay available, not preselected.
                self.order = st::default_menu(menus, &name, kind).unwrap_or_default();
                if self.kind == NewKind::NpcObject {
                    // The NPC's and object's options lead, even for a name that is an item too.
                    if let Some(own) = st::npc_object_menu(menus, &name) {
                        self.menu = own.iter().cloned().chain(self.menu.iter().filter(|o| !own.contains(o)).cloned()).collect();
                        self.order = own;
                    }
                }
                self.made_for = Some(key);
                self.list.reset();
            }
            let existing = st::lines_named(f, &name);
            let taken = st::second_bank_line(f, &name, &self.order, None);
            if let Some(k) = taken {
                let text = format!("{name} already has a {} swap: edit it in the list.", st::bank_word(k));
                ui.label(RichText::new(text).small().color(theme::DANGER));
            } else if existing > 0 {
                let lines = if existing == 1 { "1 line".to_owned() } else { format!("{existing} lines") };
                let text = format!(
                    "{name} already has {lines}. A line with the same options is replaced; a different set is added as another line."
                );
                ui.label(RichText::new(text).small().color(theme::WARNING));
            }
            let hint = if self.order.is_empty() {
                "Tap options in the order you want; the first is the left-click."
            } else {
                "Its menu in the game's order. The first is the left-click; options you remove keep the game's order after these."
            };
            ui.add_space(theme::SPACE_XS);
            widgets::muted(ui, hint);
            let available = unused(self.menu.clone(), &self.order);
            if let Some(e) = self.list.show(ui, egui::Id::new("swaps-new-options"), "swaps-new-custom", &self.order, &available, &|_| None) {
                e.apply_to(&mut self.order);
            }
            ui.add_space(theme::SPACE_S);
            let note = st::unencodable_note(&name);
            show_note(ui, note.as_deref());
            let ok = !name.contains(',') && note.is_none() && !self.order.is_empty() && taken.is_none();
            if ui.add_enabled(ok, |ui: &mut egui::Ui| widgets::primary_button(ui, "Add swap")).clicked() {
                edit = Some(Edit::AddLine { name, options: self.order.clone() });
                *self = NewSwap::default();
            }
        });
        // Once, on the frame it opens: it may have opened above where the list was scrolled to.
        if std::mem::take(&mut self.reveal) {
            ui.scroll_to_rect(panel.rect, Some(egui::Align::TOP));
        }
        if close {
            *self = NewSwap::default();
        }
        ui.add_space(theme::SPACE_S);
        edit
    }

    /// The add dialog, while it is open: "Use “<typed text>”", then the name
    /// suggestions (with the item's sprite when the name is an item). A tapped row
    /// becomes the name and the dialog closes.
    fn add_dialog(&mut self, ctx: &egui::Context, f: &SwapFile, db: &ItemDb, icons: &mut Icons) {
        if !self.add.is_open() {
            return;
        }
        let typed = self.add.query().trim().to_owned();
        let key = (typed.clone(), db.len(), f.lines.len());
        if self.suggested_for.as_ref() != Some(&key) {
            let names = st::name_suggestions(f, db, &typed, LIMIT + 1);
            self.suggested = names
                .into_iter()
                .map(|n| {
                    let id = db.id_for_name_folded(&n);
                    (n, id)
                })
                .collect();
            self.suggested_for = Some(key);
        }
        let mut names = Vec::new();
        let mut rows = Vec::new();
        if !typed.is_empty() {
            rows.push(AddRow { label: format!("Use “{typed}”"), id: None, icon: None, ticked: false });
            names.push(typed.clone());
        }
        let (found, cut) = first_matches(&self.suggested);
        for (n, id) in found {
            let icon = id.and_then(|id| icons.file(ctx, db, id));
            rows.push(AddRow { label: n.clone(), id: *id, icon, ticked: false });
            names.push(n.clone());
        }
        let mut picked = None;
        for e in self.add.show(ctx, &rows, cut) {
            if let AddEvent::Tapped(i) = e {
                picked = names.get(i).cloned();
            }
        }
        if let Some(name) = picked {
            // Dropping the dialog closes it.
            self.add = AddDialog::default();
            self.name = name;
            self.open = true;
            self.reveal = true;
        }
    }
}

/// The add dialog's title and its hint with an empty box.
pub(crate) const ADD_TITLE: &str = "New swap";
const ADD_HINT: &str = "Type an item, NPC or object. Tap a result to use it.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ListDrag {
    opt: usize,
    /// Last pointer position seen (see [`Dragging::pos`]).
    pos: Option<Pos2>,
}

/// An option list in edit mode: one framed row per option (drag handle, name,
/// deprioritise toggle, remove), then "Available options" (tap to append) and
/// "+ custom" for free text.
#[derive(Default)]
pub struct OptionList {
    drag: Option<ListDrag>,
    /// Each row's rect last frame, to find the drop target.
    rows: Vec<Rect>,
    /// The rows' visible parts last frame.
    shown: Vec<Rect>,
    /// The "+ custom" field is open.
    custom: bool,
    text: String,
}

impl OptionList {
    pub fn reset(&mut self) {
        self.drag = None;
        self.custom = false;
        self.text.clear();
    }

    /// Draws `options` (with any `-`) and the `available` ones to add. `id` keys the
    /// rows, `salt` the free-text field. `refuse` says why typed text can't be added
    /// (`None`: it can).
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        id: egui::Id,
        salt: &str,
        options: &[String],
        available: &[String],
        refuse: &dyn Fn(&str) -> Option<String>,
    ) -> Option<OptEdit> {
        if self.drag.is_some_and(|d| d.opt >= options.len()) || widgets::escape_cancels_drag(ui.ctx(), self.drag.is_some()) {
            self.drag = None;
        }
        if let Some(d) = self.drag.as_mut() {
            if let Some(p) = ui.ctx().input(|i| i.pointer.latest_pos()) {
                d.pos = Some(p);
            }
        }
        let target = self.drag.and_then(|_| self.drop_target(ui));
        let mut edit = None;
        let (mut rows, mut shown) = (Vec::new(), Vec::new());
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = theme::SPACE_XS;
            for (o, text) in options.iter().enumerate() {
                let lifted = self.drag.is_some_and(|d| d.opt == o);
                let bare = text.strip_prefix('-').unwrap_or(text);
                let r = widgets::option_row(ui, id.with(o), bare, chip_kind(o, text), target == Some(o) && !lifted, lifted);
                rows.push(r.rect);
                let vis = r.rect.intersect(ui.clip_rect());
                if vis.is_positive() {
                    shown.push(vis);
                }
                let g = widgets::drag_gesture(ui, &r.handle);
                if g == DragGesture::Started {
                    self.drag = Some(ListDrag { opt: o, pos: r.handle.interact_pointer_pos() });
                }
                if g == DragGesture::Released && lifted {
                    let to = self.drop_target(ui);
                    self.drag = None;
                    if let Some(to) = to.filter(|&t| t != o) {
                        edit = Some(OptEdit::Move { from: o, to });
                    }
                }
                if r.dash.clicked() {
                    edit = Some(OptEdit::Dash(o));
                }
                if r.remove.clicked() {
                    edit = Some(OptEdit::Remove(o));
                }
            }
        });
        self.rows = rows;
        self.shown = shown;
        ui.add_space(theme::SPACE_S);
        widgets::muted(ui, "Available options");
        ui.horizontal_wrapped(|ui| {
            for s in available {
                if widgets::chip(ui, s, ChipKind::Normal, false).clicked() {
                    edit = Some(OptEdit::Add(s.clone()));
                }
            }
            if widgets::chip(ui, "+ custom", ChipKind::Normal, self.custom).clicked() {
                self.custom = !self.custom;
                self.text.clear();
            }
        });
        if self.custom {
            let mut note = None;
            ui.horizontal_wrapped(|ui| {
                let w = ui.available_width().min(220.0);
                text_input::field(ui, salt, &mut self.text, "Option name", w);
                let text = self.text.trim();
                note = st::unencodable_note(&self.text);
                if note.is_none() && !text.is_empty() {
                    note = refuse(text);
                }
                let ok = !text.is_empty() && !text.contains(',') && note.is_none();
                if ui.add_enabled(ok, |ui: &mut egui::Ui| widgets::button(ui, "Add")).clicked() {
                    edit = Some(OptEdit::Add(text.to_owned()));
                    self.text.clear();
                    self.custom = false;
                }
            });
            show_note(ui, note.as_deref());
        }
        if let Some(text) = self.drag.and_then(|d| options.get(d.opt)) {
            if let Some(p) = ui.ctx().input(|i| i.pointer.latest_pos()).or(self.drag.and_then(|d| d.pos)) {
                drag_label(ui, text, p);
            }
        }
        edit
    }

    /// The row a dragged one would drop on (from last frame's layout): the one under
    /// the pointer's height, or the first/last above/below the list.
    fn drop_target(&self, ui: &egui::Ui) -> Option<usize> {
        let p = ui.ctx().input(|i| i.pointer.latest_pos()).or(self.drag?.pos)?;
        let last = self.rows.len().checked_sub(1)?;
        Some(self.rows.iter().position(|r| p.y < r.bottom() + 2.0).unwrap_or(last))
    }
}

/// Why typed swap text can't be added (see [`st::unencodable_note`]), if it can't.
pub(crate) fn show_note(ui: &mut egui::Ui, note: Option<&str>) {
    if let Some(n) = note {
        ui.label(RichText::new(n).small().color(theme::DANGER));
    }
}

/// The dragged option, following the finger/pointer on top of everything.
fn drag_label(ui: &egui::Ui, text: &str, p: Pos2) {
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("swap-drag")));
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), theme::GOLD_INK);
    let rect = Rect::from_center_size(p, galley.size() + vec2(24.0, 16.0));
    painter.rect(rect, theme::RADIUS, theme::SELECTED_FILL, Stroke::new(1.0, theme::GOLD), egui::StrokeKind::Inside);
    painter.text(p, Align2::CENTER_CENTER, text, font, theme::GOLD_INK);
}

/// Draws and edits swap lines: option chips (tap opens the line's editor, drag reorders), the
/// line's Choose Option menu, and one line at a time in edit mode ([`OptionList`]).
/// Shared by the swaps view and the bank swaps panel, which edit the same `SwapFile`.
pub struct LineEditor {
    /// Ids of this editor's widgets derive from it (one per place it is shown).
    pub base: egui::Id,
    /// The line in edit mode.
    editing: Option<usize>,
    /// Its option list.
    list: OptionList,
    drag: Option<Dragging>,
    /// Where each chip was drawn last frame, to find the drop target.
    chips: HashMap<(usize, usize), Rect>,
    /// Each line's height when last drawn, with the [`line_key`] it was drawn for: a
    /// line out of view with an unchanged key takes that much room, undrawn.
    heights: HashMap<usize, (u64, f32)>,
}

impl Default for LineEditor {
    fn default() -> LineEditor {
        LineEditor::new(egui::Id::new("swap-lines"))
    }
}

/// What a line's height depends on: its text, the width and scale it is drawn at,
/// whether it has a sprite slot and whether it is in edit mode.
fn line_key(l: &SwapLine, width: f32, ppp: f32, sprites: bool, editing: bool) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&l.name, &l.options, width.to_bits(), ppp.to_bits(), sprites, editing).hash(&mut h);
    h.finish()
}

impl LineEditor {
    pub fn new(base: egui::Id) -> LineEditor {
        LineEditor { base, editing: None, list: OptionList::default(), drag: None, chips: HashMap::new(), heights: HashMap::new() }
    }

    /// Forgets per-line state; call when line numbers may have moved.
    pub fn reset(&mut self) {
        self.editing = None;
        self.drag = None;
        self.list.reset();
        self.heights.clear();
    }

    /// An undo or redo changed the file: a drag (by option position in the file as it
    /// was) goes; with `lines_moved` (lines added or removed) all per-line state goes,
    /// else the line in edit mode stays (the same line at the same position).
    pub fn undone(&mut self, lines_moved: bool) {
        if lines_moved {
            return self.reset();
        }
        self.drag = None;
        self.list.drag = None;
    }

    /// Back (or Escape): closes the line in edit mode, as its Done does; false if none is.
    pub fn back(&mut self) -> bool {
        if self.editing.is_none() {
            return false;
        }
        self.set_editing(None);
        true
    }

    /// Is a line in edit mode?
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// The hit area of line `i`'s name, which opens the line's menu.
    fn name_id(&self, i: usize) -> egui::Id {
        self.base.with(("name", i))
    }

    fn set_editing(&mut self, line: Option<usize>) {
        if self.editing != line {
            self.list.reset();
        }
        self.editing = line;
    }

    /// Draws `rows` (line indices of `f`), each followed by a separator. A line out of
    /// view only takes its room (its height from when it was last drawn), unless it is
    /// in edit mode or has the dragged chip.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        f: &SwapFile,
        rows: &[usize],
        menus: Option<&MenuIndex>,
        mut sprites: Option<&mut widgets::RowIcons>,
    ) -> Option<Edit> {
        if widgets::escape_cancels_drag(ui.ctx(), self.drag.is_some()) {
            self.drag = None;
        }
        if let Some(d) = self.drag.as_mut() {
            if let Some(p) = ui.ctx().input(|i| i.pointer.latest_pos()) {
                d.pos = Some(p);
            }
        }
        if self.editing.is_some_and(|i| !rows.contains(&i)) {
            self.set_editing(None);
        }
        let mut chips = HashMap::new();
        let mut edit = None;
        let (width, ppp, clip) = (ui.available_width(), ui.ctx().pixels_per_point(), ui.clip_rect());
        let gap = ui.spacing().item_spacing.y;
        for &i in rows {
            let key = line_key(&f.lines[i], width, ppp, sprites.is_some(), self.editing == Some(i));
            let live = self.editing == Some(i) || self.drag.is_some_and(|d| d.line == i);
            let known = self.heights.get(&i).filter(|(k, _)| *k == key).map(|&(_, h)| h);
            let top = ui.cursor().top();
            match known.filter(|&h| !live && (top > clip.bottom() || top + h < clip.top())) {
                Some(h) => {
                    ui.allocate_space(vec2(width, h));
                }
                None => {
                    if let Some(e) = self.line(ui, f, i, &mut chips, menus, sprites.as_deref_mut()) {
                        edit = Some(e);
                    }
                    // The cursor is one item gap below the line's last row.
                    self.heights.insert(i, (key, ui.cursor().top() - top - gap));
                }
            }
            ui.separator();
        }
        if self.editing.is_none() {
            self.list.shown.clear();
        }
        self.chips = chips;
        edit
    }

    /// Runs the line's Choose Option menu on `resp`.
    fn menu(&mut self, resp: &egui::Response, l: &SwapLine, i: usize) -> Option<Edit> {
        let picked = widgets::choose_option(resp, || line_menu(l).into_iter().map(|(_, e)| e).collect())?;
        match line_menu(l).get(picked)?.0 {
            LineAction::Edit => {
                self.set_editing(if self.editing == Some(i) { None } else { Some(i) });
                None
            }
            LineAction::Dash(opt) => Some(Edit::Dash { line: i, opt }),
            LineAction::Delete => Some(Edit::Delete(i)),
        }
    }

    fn line(
        &mut self,
        ui: &mut egui::Ui,
        f: &SwapFile,
        i: usize,
        chips: &mut HashMap<(usize, usize), Rect>,
        menus: Option<&MenuIndex>,
        sprites: Option<&mut widgets::RowIcons>,
    ) -> Option<Edit> {
        let l = &f.lines[i];
        let editing = self.editing == Some(i);
        let mut edit = None;
        ui.horizontal_wrapped(|ui| {
            // Item lines show their sprite; other lines keep the empty slot, so names align.
            if let Some(s) = sprites {
                s.slot(ui, &l.name, st::names_item(l, menus));
            }
            // Where the line applies, as the filters and "+ New swap" word it.
            let kind = OptionsKind::of_line(l, menus);
            let context = RichText::new(st::context_label(l.category(), Some(kind))).small().color(theme::MUTED);
            // A long name ends in "…" (the whole name in its tooltip), keeping room on its
            // row for the context and the ✎.
            let gap = ui.spacing().item_spacing.x;
            let context_w = egui::WidgetText::from(context.clone()).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Small).size().x;
            let pencil_w = if editing { 0.0 } else { widgets::pencil_width(ui) + gap };
            // What is left of this row (a wrapping layout's available width is a new row's).
            let left = ui.max_rect().right() - ui.cursor().left();
            let room = (left - context_w - gap - pencil_w).max(widgets::min_touch());
            let text = RichText::new(&l.name).text_style(egui::TextStyle::Body).color(theme::HEADING);
            let whole = egui::WidgetText::from(text.clone()).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().x;
            let name = egui::Label::new(text).selectable(false).truncate();
            let centred = egui::Layout::left_to_right(egui::Align::Center);
            let shown = ui.allocate_ui_with_layout(vec2(room, widgets::min_touch()), centred, |ui| ui.add(name)).inner.rect;
            // The text stays as drawn; only its hit area grows to a touch target.
            let hit = Rect::from_center_size(shown.center(), vec2(shown.width(), shown.height().max(widgets::min_touch())));
            let resp = ui.interact(hit, self.name_id(i), Sense::click());
            if let Some(e) = self.menu(&resp, l, i) {
                edit = Some(e);
            }
            // After the menu: egui's own tooltip would close it (see `widgets::tooltip`).
            if whole > room {
                widgets::item_tooltip(resp, &l.name, "");
            }
            ui.label(context);
            if !editing && widgets::pencil_button(ui, &format!("Edit {}", l.name)).clicked() {
                self.set_editing(Some(i));
            }
            if editing {
                if widgets::button_named(ui, "Delete line", &format!("Delete line {}", l.name)).clicked() {
                    edit = Some(Edit::Delete(i));
                }
                if widgets::button(ui, "Done").clicked() {
                    self.set_editing(None);
                }
            }
        });
        if editing {
            let menu = st::options_for(menus, f, &l.name, OptionsKind::of_line(l, menus));
            let available = unused(menu, &l.options);
            // Typed text may not make this line a second withdraw or deposit line.
            let refuse = |text: &str| {
                let options: Vec<String> = l.options.iter().cloned().chain([text.to_owned()]).collect();
                let k = st::second_bank_line(f, &l.name, &options, Some(i))?;
                Some(format!("This item already has a {} swap.", st::bank_word(k)))
            };
            if let Some(e) = self.list.show(ui, self.base.with(("edit", i)), "swaps-custom", &l.options, &available, &refuse) {
                // Removing the last option deletes the line: a name alone is no swap.
                edit = Some(match e {
                    OptEdit::Remove(_) if l.options.len() == 1 => Edit::Delete(i),
                    e => e.on_line(i),
                });
            }
            return edit;
        }
        let hover = self.drag.filter(|d| d.line == i).and_then(|_| self.drop_target(ui, i));
        ui.horizontal_wrapped(|ui| {
            for (o, text) in l.options.iter().enumerate() {
                let kind = chip_kind(o, text);
                let dragging = self.is_dragging(i, o);
                let resp = widgets::chip(ui, text.strip_prefix('-').unwrap_or(text), kind, hover == Some(o) && !dragging);
                if dragging {
                    ui.painter().rect_filled(resp.rect, theme::RADIUS, theme::BG.gamma_multiply(0.7));
                }
                let visible = resp.rect.intersect(ui.clip_rect());
                if visible.is_positive() {
                    chips.insert((i, o), visible);
                }
                if let Some(e) = self.menu(&resp, l, i) {
                    edit = Some(e);
                }
                let resp = match kind {
                    ChipKind::LeftClick => widgets::tooltip(resp, "Left-click", "A left-click picks this option."),
                    ChipKind::Deprioritised => widgets::tooltip(resp, "Deprioritised", "Listed after the other options."),
                    ChipKind::Normal => resp,
                };
                let g = widgets::drag_gesture(ui, &resp);
                if g == DragGesture::Started {
                    self.drag = Some(Dragging { line: i, opt: o, pos: resp.interact_pointer_pos() });
                }
                if g == DragGesture::Released && self.is_dragging(i, o) {
                    let to = self.drop_target(ui, i);
                    self.drag = None;
                    if let Some(to) = to.filter(|&t| t != o) {
                        edit = Some(Edit::Move { line: i, from: o, to });
                    }
                } else if widgets::tapped(&resp) {
                    self.set_editing(Some(i));
                }
            }
        });
        edit
    }

    fn is_dragging(&self, line: usize, opt: usize) -> bool {
        self.drag.is_some_and(|d| d.line == line && d.opt == opt)
    }

    /// The chip of line `i` under the pointer (from last frame's layout).
    fn drop_target(&self, ui: &egui::Ui, i: usize) -> Option<usize> {
        let p = ui.ctx().input(|inp| inp.pointer.latest_pos()).or(self.drag?.pos)?;
        self.chips.iter().find(|((l, _), r)| *l == i && r.expand(3.0).contains(p)).map(|((_, o), _)| *o)
    }

    /// A dragged chip follows the finger/pointer on top of everything.
    pub fn overlay(&self, ui: &egui::Ui, f: &SwapFile) {
        let Some(d) = self.drag else { return };
        let Some(text) = f.lines.get(d.line).and_then(|l| l.options.get(d.opt)) else { return };
        let Some(p) = ui.ctx().input(|i| i.pointer.latest_pos()).or(d.pos) else { return };
        drag_label(ui, text, p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::{session_with, SWAPS};

    fn session(swaps: &[u8]) -> Session {
        session_with(&[(FileKind::EntrySwaps, swaps)])
    }

    /// An undo or redo while a chip or a row is dragged: the drag (by option position in
    /// the file as it was) goes; the line in edit mode stays unless lines moved.
    #[test]
    fn undo_drops_drags_and_keeps_the_editor_unless_lines_moved() {
        let mut e = LineEditor::default();
        e.set_editing(Some(3));
        e.drag = Some(Dragging { line: 3, opt: 1, pos: None });
        e.list.drag = Some(ListDrag { opt: 1, pos: None });
        e.undone(false);
        assert_eq!((e.editing, e.drag, e.list.drag.is_none()), (Some(3), None, true));
        e.undone(true);
        assert_eq!(e.editing, None, "lines moved: per-line state goes");
    }

    fn themed() -> egui::Context {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        theme::install_fonts(&ctx, &theme::RsFonts::default());
        ctx
    }

    fn frame(view: &mut SwapsView, s: &mut Session) {
        let ctx = themed();
        let _ = ctx.run_ui(Default::default(), |ui| view.ui(ui, &Room::of(ui.max_rect().size()), s, None, &ItemDb::default(), &mut Icons::new(&std::env::temp_dir().join("bankstander-swaps-unit"), crate::icons::offline)));
    }

    #[test]
    fn drawing_does_not_mark_the_file_changed() {
        let mut s = session(SWAPS);
        let mut view = SwapsView::default();
        frame(&mut view, &mut s);
        view.new_swap.open = true;
        view.new_swap.name = "Zaff".into();
        view.lines.editing = Some(0);
        frame(&mut view, &mut s);
        assert!(s.dirty().is_empty());
    }

    /// No edit makes a second withdraw or deposit line of a name; lines a file already
    /// has several of stay editable.
    #[test]
    fn apply_edit_never_makes_a_second_bank_line_of_a_kind() {
        let mut s = session(b"1\nCoal,Withdraw-1\nCoal,Deposit-All\nIron ore,Withdraw-14\nIron ore,Withdraw-500\n");
        let add = |name: &str, o: &str| Edit::AddLine { name: name.into(), options: vec![o.into()] };
        assert!(!apply_edit(&mut s, false, &add("Coal", "Withdraw-5")));
        assert!(!apply_edit(&mut s, false, &Edit::Add { line: 1, opt: "Withdraw-5".into() }), "the deposit line would become withdraw");
        assert!(!apply_edit(&mut s, false, &add("Iron ore", "Withdraw-1")));
        assert!(s.dirty().is_empty(), "nothing applied");
        apply_edit(&mut s, false, &Edit::Add { line: 3, opt: "Placeholder".into() });
        apply_edit(&mut s, false, &add("Iron ore", "Deposit-All"));
        let lines: Vec<String> = s.swaps().ok().unwrap().lines.iter().map(|l| format!("{},{}", l.name, l.options.join(","))).collect();
        assert_eq!(lines, ["Coal,Withdraw-1", "Coal,Deposit-All", "Iron ore,Withdraw-14", "Iron ore,Withdraw-500,Placeholder", "Iron ore,Deposit-All"]);
    }

    #[test]
    fn locked_and_missing_files_draw_without_an_editor() {
        let mut s = session(b"9
not a swap file
");
        let mut view = SwapsView::default();
        frame(&mut view, &mut s);
        assert!(s.swaps().locked().is_some());
        view.alt = true; // the alt file was never put: missing
        frame(&mut view, &mut s);
        assert!(s.dirty().is_empty());
    }

    #[test]
    fn line_name_hit_area_is_a_touch_target() {
        let mut s = session(SWAPS);
        let mut view = SwapsView::default();
        let ctx = themed();
        for t in [0.1, 0.2] {
            let _ = ctx.run_ui(raw(vec![], t), |ui| view.ui(ui, &Room::of(ui.max_rect().size()), &mut s, None, &ItemDb::default(), &mut Icons::new(&std::env::temp_dir().join("bankstander-swaps-unit"), crate::icons::offline)));
        }
        let hit = ctx.read_response(view.lines.name_id(0)).expect("line 0's name is drawn").rect;
        assert!(hit.height() >= widgets::min_touch(), "{hit:?}");
    }

    #[test]
    fn edits_that_change_nothing_leave_the_file_equal() {
        let mut f = SwapFile::parse(SWAPS).unwrap();
        let before = f.clone();
        Edit::Move { line: 0, from: 0, to: 0 }.apply(&mut f);
        Edit::Add { line: 0, opt: f.lines[0].options[0].clone() }.apply(&mut f); // already there
        assert_eq!(f, before);
    }

    fn raw(events: Vec<egui::Event>, t: f64) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            time: Some(t),
            events,
            ..Default::default()
        }
    }

    /// Touch release: the pointer is already gone on the frame the drag stops.
    #[test]
    fn drop_works_when_release_frame_has_no_pointer_position() {
        let mut s = session(b"1
Zaff,Trade,Talk-to
");
        let mut view = SwapsView::default();
        let ctx = themed();
        let mut t = 0.0;
        let mut run = |view: &mut SwapsView, s: &mut Session, events| {
            t += 0.1;
            let _ = ctx.run_ui(raw(events, t), |ui| view.ui(ui, &Room::of(ui.max_rect().size()), s, None, &ItemDb::default(), &mut Icons::new(&std::env::temp_dir().join("bankstander-swaps-unit"), crate::icons::offline)));
        };
        run(&mut view, &mut s, vec![]);
        run(&mut view, &mut s, vec![]); // chips are laid out from the previous frame
        let from = view.lines.chips[&(0, 0)].center();
        let to = view.lines.chips[&(0, 1)].center();
        let btn = |pressed| egui::Event::PointerButton {
            pos: if pressed { from } else { to },
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(&mut view, &mut s, vec![egui::Event::PointerMoved(from)]);
        run(&mut view, &mut s, vec![btn(true)]);
        run(&mut view, &mut s, vec![egui::Event::PointerMoved(from + vec2(20.0, 0.0))]);
        run(&mut view, &mut s, vec![egui::Event::PointerMoved(to)]);
        run(&mut view, &mut s, vec![egui::Event::PointerMoved(to)]);
        assert!(view.lines.drag.is_some(), "drag started");
        run(&mut view, &mut s, vec![btn(false), egui::Event::PointerGone]);
        let f = s.swaps().ok().unwrap();
        assert_eq!(f.lines[0].options, ["Talk-to", "Trade"]);
        assert_eq!(s.dirty(), [FileKind::EntrySwaps]);
    }

    /// Lines out of view are not built once their height is known; scrolled into view,
    /// they are, and the list keeps its full height.
    #[test]
    fn only_lines_in_view_are_built() {
        let lines = (0..500).map(|n| SwapLine { name: format!("Item {n:03}"), options: vec!["Use".into(), "-Drop".into()] }).collect();
        let bytes = SwapFile { header: "1".into(), lines }.to_bytes().unwrap();
        let mut s = session(&bytes);
        let mut view = SwapsView::default();
        let ctx = themed();
        let db = ItemDb::default();
        let mut icons = Icons::new(&std::env::temp_dir().join("bankstander-swaps-unit"), crate::icons::offline);
        let mut t = 0.0;
        let mut run = |view: &mut SwapsView, s: &mut Session, events| {
            t += 0.1;
            let _ = ctx.run_ui(raw(events, t), |ui| view.ui(ui, &Room::of(ui.max_rect().size()), s, None, &db, &mut icons));
        };
        // The first frame measures every line; the next two build only those in view
        // (a widget is found in this frame's widgets or the one before's).
        for _ in 0..3 {
            run(&mut view, &mut s, vec![]);
        }
        let drawn = |view: &SwapsView, i| ctx.read_response(view.lines.name_id(i)).is_some();
        assert!(drawn(&view, 0) && !drawn(&view, 499) && !drawn(&view, 100), "only the lines in view");
        let list = view.list_rect_for_test().center();
        for _ in 0..30 {
            let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Page, delta: vec2(0.0, -10.0), phase: egui::TouchPhase::Move, modifiers: Default::default() };
            run(&mut view, &mut s, vec![egui::Event::PointerMoved(list), wheel]);
        }
        assert!(drawn(&view, 499) && !drawn(&view, 0), "scrolled to the end: the last line, not the first");
        assert!(view.lines.chips.contains_key(&(499, 1)), "its chips are there to drag");
    }

    /// Frame time of the swaps view with 2000 lines (run with
    /// `cargo test --release -p bankstander bench_ -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn bench_swaps_frame_2000_lines() {
        let lines = (0..2000).map(|n| SwapLine { name: format!("Item {n:04}"), options: vec!["Use".into(), "-Drop".into(), "Eat".into()] }).collect();
        let bytes = SwapFile { header: "1".into(), lines }.to_bytes().unwrap();
        let mut s = session(&bytes);
        let mut view = SwapsView::default();
        let ctx = themed();
        let db = ItemDb::default();
        let mut icons = Icons::new(&std::env::temp_dir().join("bankstander-swaps-bench"), crate::icons::offline);
        let mut t = 0.0;
        let mut run = |view: &mut SwapsView, s: &mut Session| {
            t += 1.0;
            let _ = ctx.run_ui(raw(vec![], t), |ui| view.ui(ui, &Room::of(ui.max_rect().size()), s, None, &db, &mut icons));
        };
        for _ in 0..3 {
            run(&mut view, &mut s);
        }
        let n = 20;
        let start = std::time::Instant::now();
        for _ in 0..n {
            run(&mut view, &mut s);
        }
        eprintln!("swaps view, 2000 lines: {:.2} ms/frame", start.elapsed().as_secs_f64() * 1000.0 / n as f64);
    }
}
