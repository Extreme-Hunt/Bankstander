//! Entry swaps / alt swaps editor. Renders from the read accessors; an edit is worked
//! out while drawing, tried on a copy, and only applied through the session's `_mut`
//! accessor (which marks the file changed) when it really changes something.
//!
//! On the phone (Compact) a line is one read row: its name, then its options in one line
//! (tap opens the line's editor, hold for the line's menu). On Medium it shows its options
//! as chips (tap opens the editor, drag reorders, hold for the menu); at Expanded as one
//! dense row each. The line's editor has one framed row
//! per option (drag handle, name, hide-in-the-game's-menu eye, remove) and the menu's unused
//! options below it ([`OptionList`], also used by "+ New swap…" and the bank swaps panel).
//! On the phone (and Medium below 840) the editor is a full-screen page; from 840 a pane
//! beside the list.

use std::collections::HashMap;

use eframe::egui::{self, vec2, Align2, Margin, Pos2, Rect, RichText, Sense, Stroke};
use osrs_formats::{SwapFile, SwapLine};
use osrs_items::ItemDb;
use osrs_menus::MenuIndex;
use osrs_sync::FileKind;

use crate::add_dialog::{AddDialog, AddEvent, AddRow};
use crate::icons::Icons;
use crate::session::{Parsed, Session};
use crate::swaps_state::{self as st, apply_edit, Edit, LineFilter, OptEdit, OptionsKind, SwapsState};
use crate::text_input;
use crate::ui::layout::{self, Room, EDITOR_W};
use crate::ui::picker::{first_matches, LIMIT};
use crate::ui::theme;
use crate::ui::widgets::{self, ChipKind, DragGesture, MenuEntry};

pub(crate) const CATEGORIES: [(Option<LineFilter>, &str); 8] = [
    (None, "All"),
    (Some(LineFilter::Item), LineFilter::Item.word()),
    (Some(LineFilter::Worn), LineFilter::Worn.word()),
    (Some(LineFilter::Withdraw), LineFilter::Withdraw.word()),
    (Some(LineFilter::Deposit), LineFilter::Deposit.word()),
    (Some(LineFilter::Buy), LineFilter::Buy.word()),
    (Some(LineFilter::Sell), LineFilter::Sell.word()),
    (Some(LineFilter::NpcObject), LineFilter::NpcObject.word()),
];

const TABS: [(bool, &str); 2] = [(false, "Swaps"), (true, "Shift-click swaps")];

/// The tabs of the "+ New swap…" form: the filters' words, in their order.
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

/// The menus "+ New swap…" makes a line for.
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

/// The Choose Option entries of a line: Edit, one hide/show toggle per option (the
/// `-`), Delete line.
fn line_menu(l: &SwapLine) -> Vec<(LineAction, MenuEntry)> {
    let name = Some(l.name.as_str());
    let mut out = vec![(LineAction::Edit, MenuEntry::new("Edit", name))];
    for (o, text) in l.options.iter().enumerate() {
        let entry = match text.strip_prefix('-') {
            Some(shown) => MenuEntry::new("Show", Some(shown)),
            None => MenuEntry::new("Hide", Some(text)),
        };
        out.push((LineAction::Dash(o), entry));
    }
    out.push((LineAction::Delete, MenuEntry::new("Delete line", name)));
    out
}

/// What a dense row is read out as: "{name}, {context}: {left-click} first, then {n}
/// more" (`n` the other options shown in the game's menu), "{name}, {context}:
/// {left-click}" when it is the only one, and "… all options hidden" when none is shown.
/// A mixed bank line names the left-click of each menu: "Deposit-All and Withdraw-14 first".
pub(crate) fn row_name(l: &SwapLine, context: &str) -> String {
    let shown: Vec<usize> = (0..l.options.len()).filter(|&o| chip_kind(&l.options, o) != ChipKind::Hidden).collect();
    let mut firsts: Vec<usize> = shown.iter().copied().filter(|&o| chip_kind(&l.options, o) == ChipKind::LeftClick).collect();
    if firsts.is_empty() {
        // A mixed line showing only options of neither menu: the first of them.
        firsts.extend(shown.first());
    }
    if shown.is_empty() {
        return format!("{}, {context}: all options hidden", l.name);
    }
    let first = firsts.iter().map(|&o| l.options[o].as_str()).collect::<Vec<_>>().join(" and ");
    match shown.len() - firsts.len() {
        0 => format!("{}, {context}: {first}", l.name),
        more => format!("{}, {context}: {first} first, then {more} more", l.name),
    }
}

/// The Choose Option menu of option `o` of `options` in edit mode: "Move up", "Move
/// down" and "Make left-click", each only where it changes the order (a hidden option
/// first would still not be the left-click, so it has no "Make left-click"). On a mixed
/// bank line "Make left-click" moves an option to its menu's left-click's place (the
/// other menu's options stay put); an option of neither menu has none.
fn option_menu(options: &[String], o: usize) -> Vec<(OptEdit, MenuEntry)> {
    let name = options[o].strip_prefix('-').unwrap_or(&options[o]);
    let mut out = Vec::new();
    if o > 0 {
        out.push((OptEdit::Move { from: o, to: o - 1 }, MenuEntry::new("Move up", Some(name))));
    }
    if o + 1 < options.len() {
        out.push((OptEdit::Move { from: o, to: o + 1 }, MenuEntry::new("Move down", Some(name))));
    }
    let to = if st::is_mixed_bank(options) {
        st::bank_group(&options[o]).and_then(|g| (0..o).find(|&t| chip_kind(options, t) == ChipKind::LeftClick && st::bank_group(&options[t]) == Some(g)))
    } else {
        Some(0)
    };
    if let Some(to) = to.filter(|_| chip_kind(options, o) == ChipKind::Normal) {
        out.push((OptEdit::Move { from: o, to }, MenuEntry::new("Make left-click", Some(name))));
    }
    out
}

/// How option `o` of `options` (with any `-`) is shown: a `-` option is hidden from the
/// game's menu; the left-click is the first one that isn't. A mixed bank line
/// ([`st::is_mixed_bank`]) has one per menu: the first shown option of each group.
pub(crate) fn chip_kind(options: &[String], o: usize) -> ChipKind {
    let shown = |t: &&String| !t.starts_with('-');
    if !shown(&&options[o]) {
        return ChipKind::Hidden;
    }
    let first = if st::is_mixed_bank(options) {
        st::bank_group(&options[o]).and_then(|g| options.iter().position(|t| shown(&t) && st::bank_group(t) == Some(g)))
    } else {
        options.iter().position(|t| shown(&t))
    };
    if first == Some(o) {
        ChipKind::LeftClick
    } else {
        ChipKind::Normal
    }
}

/// The editor's note on which option is the left-click, for a line with `options`: a
/// mixed bank line has one per menu only while each menu has a shown option.
fn left_click_note(options: &[String]) -> &'static str {
    let shown: Vec<&String> = options.iter().filter(|o| !o.starts_with('-')).collect();
    match options.iter().position(|o| !o.starts_with('-')) {
        None => "All options are hidden.",
        Some(_) if st::is_mixed_bank(&shown) => "This line orders both bank menus; each has its own left-click.",
        Some(0) => "The first is the left-click.",
        Some(_) => "The first shown option is the left-click.",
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

pub struct SwapsView {
    alt: bool,
    state: SwapsState,
    /// Never expands a line in the list: its editor is a page, a pane or the Expanded
    /// central panel.
    lines: LineEditor,
    new_swap: NewSwap,
    /// The file shown is read only (see `Session::read_only`): "+ New swap…" is off.
    read_only: bool,
    /// Ctrl+F: the search field takes keyboard focus on its next draw.
    pub(crate) focus_search: bool,
    /// At Expanded: the row the arrow keys move through (a line of the file).
    selected: Option<usize>,
    /// That line as it was last frame, to find it again when an undo or reload moves
    /// lines under it, and the file's line count then (the same count: no line moved).
    selected_line: Option<SwapLine>,
    selected_of: usize,
    /// Scroll the selected row into view on its next draw (it was moved to by a key).
    reveal: bool,
    /// The rows shown last frame, in order (where Delete's selection goes next).
    shown: Vec<usize>,
    /// The Expanded list pane's width once its edge was dragged (else it follows the
    /// window, see [`list_width`]), and the width it was last given.
    list_w: Option<f32>,
    list_given: Option<f32>,
    /// Where the scrolling list was drawn last frame (tests aim at it).
    #[cfg(test)]
    list_rect: Option<Rect>,
    /// The Expanded list pane, and the editor's pane beside the list (Medium from 840,
    /// Expanded), last frame.
    #[cfg(test)]
    list_pane: Option<Rect>,
    #[cfg(test)]
    pane_rect: Option<Rect>,
}

impl Default for SwapsView {
    fn default() -> SwapsView {
        SwapsView {
            alt: false,
            state: SwapsState::default(),
            lines: LineEditor::detached(egui::Id::new("swap-lines")),
            new_swap: NewSwap::default(),
            read_only: false,
            focus_search: false,
            selected: None,
            selected_line: None,
            selected_of: 0,
            reveal: false,
            shown: Vec::new(),
            list_w: None,
            list_given: None,
            #[cfg(test)]
            list_rect: None,
            #[cfg(test)]
            list_pane: None,
            #[cfg(test)]
            pane_rect: None,
        }
    }
}

/// The Expanded list pane: the least it gets when dragged, and the most (a share of
/// the screen). Until dragged it follows the window ([`list_width`]).
const LIST_MIN: f32 = 320.0;
const LIST_MAX: f32 = 0.6;
/// The list pane's share of the window until its edge is dragged, and its least and
/// most width then.
const LIST_SHARE: f32 = 0.4;
const LIST_AUTO_MIN: f32 = 440.0;
const LIST_AUTO_MAX: f32 = 720.0;

/// The Expanded list pane's width in a screen `w` wide, until its edge is dragged: 40 %,
/// from 440 to 720 pt (more of each line's options before the "…" on a wide window).
fn list_width(w: f32) -> f32 {
    (LIST_SHARE * w).clamp(LIST_AUTO_MIN, LIST_AUTO_MAX)
}
/// The editor's pane on Medium from 840: this wide, at most half the screen.
const PANE_W: f32 = 420.0;

/// Where the line editor is drawn this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Compact and Medium below 840 while a line is open: the editor replaces the list.
    Page,
    /// The list: read rows on Compact, chip cards on Medium (from 840 the editor or New
    /// swap is a pane at its right).
    Chips,
    /// Expanded: the dense list in a resizable left pane, the editor beside it.
    Dense,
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
    /// see [`LineEditor::undone`]. The search, the tab and "+ New swap…" stay; the selected
    /// row is found again by its text on the next frame.
    pub fn undone(&mut self, lines_moved: bool) {
        self.lines.undone(lines_moved);
    }

    /// Back (or Escape): closes the innermost mode, as its own Done or Close would: the
    /// line's editor (the page on the phone), else the "+ New swap…" panel; else at
    /// Expanded, where the selected row shows, it clears the selection (as the bank's
    /// Back does). False if there was none of them.
    pub fn back(&mut self, room: &Room) -> bool {
        if self.lines.back() {
            return true;
        }
        if self.new_swap.open {
            self.new_swap = NewSwap::default();
            return true;
        }
        room.size.expanded() && self.selected.take().is_some()
    }

    /// `menus`: the game's menus, for the options a line can use (`None`: not built).
    /// `db`: the item list, for name suggestions in "+ New swap…".
    pub fn ui(&mut self, ui: &mut egui::Ui, room: &Room, session: &mut Session, menus: Option<&MenuIndex>, db: &ItemDb, icons: &mut Icons) {
        self.lines.base = egui::Id::new(("swap-lines", self.alt));
        let kind = if self.alt { FileKind::EntrySwapsAlt } else { FileKind::EntrySwaps };
        self.read_only = session.read_only(kind).is_some();
        self.lines.set_read_only(self.read_only);
        let parsed = if self.alt { session.swaps_alt() } else { session.swaps() };
        let file = match parsed {
            Parsed::Ok(f) => f,
            Parsed::Locked(reason) => {
                let name = kind.file_name();
                let text = format!("{name}: not understood ({reason}). It is left exactly as it is.");
                self.problem(ui, room, RichText::new(text).color(theme::DANGER));
                return;
            }
            Parsed::Missing if self.alt => {
                let start = session.can_start_swaps_alt();
                if self.no_alt(ui, room, start) && session.start_swaps_alt() {
                    self.new_swap.begin(self.state.category);
                }
                return;
            }
            Parsed::Missing => {
                self.problem(ui, room, RichText::new(format!("{} is missing.", kind.file_name())).color(theme::MUTED));
                return;
            }
        };
        let e = self.view(ui, room, file, menus, db, icons);
        if self.lines.take_tried() {
            session.tried_read_only(kind);
        }
        let Some(e) = e else { return };
        let shifted = apply_edit(session, self.alt, &e);
        if shifted {
            self.lines.reset();
        }
        let Some(f) = (if self.alt { session.swaps_alt() } else { session.swaps() }).ok() else { return };
        match e {
            Edit::Delete(d) if shifted => self.after_delete(f, d),
            // Lines added: the selected one is found again by its text.
            _ if shifted => {}
            // The same lines at the same places: the selected one may have new options.
            _ => self.keep_selected(f),
        }
    }

    /// Line `d` was deleted: a selection below it moves up with it; the deleted line's
    /// own goes to the next row shown, or the one above when it was the last.
    fn after_delete(&mut self, f: &SwapFile, d: usize) {
        let Some(s) = self.selected else { return };
        let up = |x: usize| if x > d { x - 1 } else { x };
        self.selected = if s != d {
            Some(up(s))
        } else {
            let p = self.shown.iter().position(|&x| x == d);
            let next = p.and_then(|p| self.shown.get(p + 1).or_else(|| self.shown.get(p.checked_sub(1)?)));
            next.map(|&x| up(x))
        };
        self.keep_selected(f);
    }

    /// Selects line `i` (a row shown).
    fn select(&mut self, f: &SwapFile, i: usize) {
        self.selected = Some(i);
        self.keep_selected(f);
    }

    /// The rows `visible` this frame: an open line that is no longer among them closes
    /// (as it always did), and the selection follows its line when lines moved under it
    /// (an undo, a reload), or goes when it is no longer shown. With as many lines as
    /// before, none moved: the selection stays where it is, whatever its line's options
    /// became (an undo of an option edit, an edit in the bank panel).
    fn settle(&mut self, f: &SwapFile, visible: &[usize]) {
        if self.lines.editing().is_some_and(|i| !visible.contains(&i)) {
            self.lines.edit(None);
        }
        if let Some(s) = self.selected.filter(|_| f.lines.len() != self.selected_of) {
            let want = self.selected_line.as_ref();
            if f.lines.get(s) != want {
                self.selected = want.and_then(|w| (0..f.lines.len()).filter(|&j| &f.lines[j] == w).min_by_key(|&j| j.abs_diff(s)));
            }
        }
        if self.selected.is_some_and(|s| !visible.contains(&s)) {
            self.selected = None;
        }
        self.keep_selected(f);
    }

    /// Notes the selected line's text and the file's line count, to follow it by.
    fn keep_selected(&mut self, f: &SwapFile) {
        let now = self.selected.and_then(|s| f.lines.get(s));
        if self.selected_line.as_ref() != now {
            self.selected_line = now.cloned();
        }
        self.selected_of = f.lines.len();
    }

    /// The tabs and a message in place of the editor.
    fn problem(&mut self, ui: &mut egui::Ui, room: &Room, text: RichText) {
        crate::ui::session_bar::job_strip(ui, room);
        egui::Frame::new().inner_margin(Self::margin()).show(ui, |ui| self.tabs(ui));
        widgets::note(ui, text);
    }

    /// The Shift-click swaps tab of an account without that file; `start` offers to start
    /// one. True when that was tapped.
    fn no_alt(&mut self, ui: &mut egui::Ui, room: &Room, start: bool) -> bool {
        const NONE_YET: &str = "This account has no Shift-click swaps yet.";
        let text = if start { NONE_YET.to_owned() } else { format!("{NONE_YET} Set one in the game first, then come back.") };
        self.problem(ui, room, RichText::new(text).color(theme::MUTED));
        start && egui::Frame::new().inner_margin(Self::margin()).show(ui, |ui| widgets::primary_button(ui, "Start Shift-click swaps").clicked()).inner
    }

    #[cfg(test)]
    pub(crate) fn alt_for_test(&self) -> bool {
        self.alt
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let mut alt = self.alt;
        if widgets::underline_tabs_named(ui, &mut alt, &TABS, |l| format!("{l} file")) {
            self.show_file(alt);
        }
    }

    /// Shows the Shift-click swaps file (`alt`) or the Swaps file, as its tab does; the
    /// one shown already stays as it is.
    pub(crate) fn show_file(&mut self, alt: bool) {
        if alt == self.alt {
            return;
        }
        self.alt = alt;
        self.lines.reset();
        self.selected = None;
        // The other file's names.
        self.new_swap.suggested_for = None;
    }

    fn view(&mut self, ui: &mut egui::Ui, room: &Room, f: &SwapFile, menus: Option<&MenuIndex>, db: &ItemDb, icons: &mut Icons) -> Option<Edit> {
        let size = room.size;
        let mut visible = self.state.visible(f, menus);
        self.settle(f, &visible);
        let was = self.lines.editing();
        let mode = if size.expanded() {
            Mode::Dense
        } else if was.is_some() && !size.swaps_pane() {
            Mode::Page
        } else {
            Mode::Chips
        };
        #[cfg(test)]
        {
            self.list_pane = None;
            self.pane_rect = None;
        }
        // Only the chip list on Medium draws chips: a drag of one ends when they go (else
        // the dragged option would follow the pointer, its release unseen).
        if mode != Mode::Chips || size.compact() {
            self.lines.drop_drag();
        }
        let mut sprites = widgets::RowIcons { db, icons: &mut *icons };
        let edit = match mode {
            Mode::Page => self.page(ui, room, f, menus, &mut sprites),
            Mode::Chips => self.chips(ui, room, f, menus, &mut sprites, &mut visible),
            Mode::Dense => self.dense(ui, room, f, menus, &mut sprites, &mut visible),
        };
        // The New swap refusal's "edit it": that line, open in place of the form (shown
        // again if the search or filter hid it).
        if let Some(i) = self.new_swap.goto.take().filter(|&i| i < f.lines.len()) {
            self.new_swap = NewSwap::default();
            if !visible.contains(&i) {
                self.state.filter.clear();
                self.state.category = None;
                visible = self.state.visible(f, menus);
            }
            self.lines.edit(Some(i));
            self.reveal = true;
        }
        // A line opened from its menu, its chips or a row becomes the selected one.
        if let Some(i) = self.lines.editing().filter(|&i| was != Some(i) && i < f.lines.len()) {
            self.select(f, i);
        }
        self.shown = visible;
        self.lines.overlay(ui, f);
        self.new_swap.add_dialog(ui.ctx(), f, db, icons);
        // A name picked in its dialog opens the New swap form: on the pane it takes the
        // editor's place.
        if self.new_swap.open && !self.new_swap.was_open && mode != Mode::Page && size.swaps_pane() {
            self.lines.edit(None);
        }
        self.new_swap.was_open = self.new_swap.open;
        edit
    }

    /// "+ New swap…" in an action bar, hidden while the form is open (it has its own
    /// controls, and a second way in is clutter): then only the job strip, if a job runs.
    fn new_swap_bar(&mut self, ui: &mut egui::Ui, room: &Room) {
        if self.new_swap.open {
            crate::ui::session_bar::job_strip(ui, room);
            return;
        }
        let enabled = !self.read_only;
        widgets::action_bar(ui, room, "swaps-actions", |ui| {
            if ui.add_enabled(enabled, |ui: &mut egui::Ui| widgets::action_button(ui, NEW_SWAP)).clicked() {
                self.new_swap.begin(self.state.category);
            }
        });
    }

    fn margin() -> Margin {
        Margin { left: theme::SCREEN_GUTTER as i8, right: theme::SCREEN_GUTTER as i8, top: theme::SPACE_XS as i8, bottom: 0 }
    }

    /// The phone's page for the open line: ← and its name on top, the editor scrolling
    /// below (with room to scroll a field above the keyboard), "Done" in the action bar.
    fn page(&mut self, ui: &mut egui::Ui, room: &Room, f: &SwapFile, menus: Option<&MenuIndex>, sprites: &mut widgets::RowIcons) -> Option<Edit> {
        let i = self.lines.editing()?;
        widgets::action_bar(ui, room, "swaps-actions", |ui| {
            if widgets::action_button(ui, "Done").clicked() {
                self.lines.edit(None);
            }
        });
        let mut edit = None;
        egui::Frame::new().inner_margin(Self::margin()).show(ui, |ui| {
            ui.horizontal(|ui| {
                if widgets::back_button(ui, "Back to swaps").clicked() {
                    self.lines.edit(None);
                }
                let l = &f.lines[i];
                let context = RichText::new(st::line_context(l, menus)).small().color(theme::MUTED);
                let context_w = egui::WidgetText::from(context.clone()).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Small).size().x;
                let gap = ui.spacing().item_spacing.x;
                // The name's room first (what is left of the row by the ⋯); the context
                // has the rest: cut, or dropped when not even a few letters fit.
                let room = (ui.available_width() - widgets::more_width(ui) - gap).max(widgets::min_touch());
                let name = RichText::new(&l.name).text_style(egui::TextStyle::Body).color(theme::HEADING);
                let whole = egui::WidgetText::from(name.clone()).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().x;
                // Truncated, the whole name is in its tooltip.
                let centred = egui::Layout::left_to_right(egui::Align::Center);
                let name_w = whole.min(room);
                ui.allocate_ui_with_layout(vec2(name_w, widgets::min_touch()), centred, |ui| ui.add(egui::Label::new(name).truncate()));
                let rest = room - name_w - gap;
                if rest >= widgets::min_touch() {
                    ui.allocate_ui_with_layout(vec2(context_w.min(rest), widgets::min_touch()), centred, |ui| ui.add(egui::Label::new(context).truncate()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(e) = self.lines.more(ui, l, i) {
                        edit = Some(e);
                    }
                });
            });
            ui.separator();
            let _shown = egui::ScrollArea::vertical().id_salt("swaps-page").auto_shrink([false, false]).show(ui, |ui| {
                if let Some(e) = self.lines.editing().and_then(|_| self.lines.editor_with(ui, f, i, menus, Some(&mut *sprites), Head::Page)) {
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
        edit
    }

    /// The list: read rows on Compact, chip cards on Medium; from 840 the open line's
    /// editor or the New swap form is a pane at its right, else New swap is inline at the
    /// list's top.
    fn chips(&mut self, ui: &mut egui::Ui, room: &Room, f: &SwapFile, menus: Option<&MenuIndex>, sprites: &mut widgets::RowIcons, visible: &mut Vec<usize>) -> Option<Edit> {
        let size = room.size;
        let mut edit = None;
        // First, so the list and the pane are laid out above it, never under it.
        self.new_swap_bar(ui, room);
        let pane = size.swaps_pane() && (self.lines.editing().is_some() || self.new_swap.open);
        if pane {
            let w = (ui.available_width() * 0.5).min(PANE_W);
            let _r = egui::Panel::right("swaps-editor").exact_size(w).resizable(false).frame(pane_frame()).show(ui, |ui| {
                if let Some(e) = self.pane(ui, f, menus, sprites.db, "swaps-pane") {
                    edit = Some(e);
                }
            });
            #[cfg(test)]
            {
                self.pane_rect = Some(_r.response.rect);
            }
        }
        egui::Frame::new().inner_margin(Self::margin()).show(ui, |ui| {
            // Search and filters side by side when the list has the width for them.
            let stacked = size.compact() || pane;
            // Short (a phone in landscape): the header scrolls away with the list, so the
            // list keeps the room.
            if !size.short {
                self.header(ui, stacked, true, f, menus, visible);
            }
            let _shown = widgets::hold_bars(ui, crate::herb_labels::current(ui.ctx()).swaps_drag_hold, |ui| egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if size.short {
                    self.header(ui, stacked, true, f, menus, visible);
                }
                if self.new_swap.open && !size.swaps_pane() {
                    if let Some(e) = self.new_swap.ui(ui, f, menus, sprites.db) {
                        edit = Some(e);
                    }
                }
                // The phone: one read row per line, its chips in the editor; Medium: cards.
                let e = if size.compact() { self.read_rows(ui, f, visible, menus, sprites) } else { self.lines.show(ui, f, visible, menus, Some(&mut *sprites)) };
                if let Some(e) = e {
                    edit = Some(e);
                }
                if visible.is_empty() {
                    self.nothing_shown(ui, f);
                }
                // Room to scroll an option field up above the phone's keyboard while typing.
                ui.add_space(text_input::keyboard_room(ui.ctx()));
            }));
            #[cfg(test)]
            {
                self.list_rect = Some(_shown.inner_rect);
            }
        });
        edit
    }

    /// The open line's editor, else the New swap form, scrolling in a pane.
    fn pane(&mut self, ui: &mut egui::Ui, f: &SwapFile, menus: Option<&MenuIndex>, db: &ItemDb, salt: &str) -> Option<Edit> {
        egui::ScrollArea::vertical()
            .id_salt(salt)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let edit = if let Some(i) = self.lines.editing() {
                    self.lines.editor(ui, f, i, menus)
                } else if self.new_swap.open {
                    self.new_swap.ui(ui, f, menus, db)
                } else {
                    None
                };
                ui.add_space(text_input::keyboard_room(ui.ctx()));
                edit
            })
            .inner
    }

    /// Expanded: the dense list in a resizable pane at the left (with its own "+ New
    /// swap" bar), the open line's editor or the New swap form beside it.
    fn dense(&mut self, ui: &mut egui::Ui, room: &Room, f: &SwapFile, menus: Option<&MenuIndex>, sprites: &mut widgets::RowIcons, visible: &mut Vec<usize>) -> Option<Edit> {
        let size = room.size;
        let mut edit = None;
        let w = ui.available_width();
        let range = LIST_MIN..=(w * LIST_MAX).max(LIST_MIN);
        let id = egui::Id::new("swaps-list");
        // egui keeps the pane's width; one other than what it was given last frame was
        // dragged by the user, and stays theirs. Else the pane follows the window.
        let kept = egui::containers::panel::PanelState::load(ui.ctx(), id).map(|s| s.size().x);
        if let (Some(k), Some(given)) = (kept, self.list_given) {
            if (k - given).abs() > 0.5 {
                self.list_w = Some(k);
            }
        }
        let want = self.list_w.unwrap_or_else(|| list_width(w)).clamp(*range.start(), *range.end());
        if kept.is_some_and(|k| (k - want).abs() > 0.5) {
            let outer_rect = Rect::from_min_size(ui.available_rect_before_wrap().min, vec2(want, ui.available_height()));
            ui.data_mut(|d| d.insert_persisted(id, egui::containers::panel::PanelState { outer_rect }));
        }
        self.list_given = Some(want);
        let _list = egui::Panel::left(id)
            .resizable(true)
            .default_size(want)
            .size_range(range)
            .frame(egui::Frame::new().fill(theme::BG))
            .show(ui, |ui| {
                self.new_swap_bar(ui, room);
                egui::Frame::new().inner_margin(Self::margin()).show(ui, |ui| {
                    if !size.short {
                        self.header(ui, true, false, f, menus, visible);
                    }
                    let _shown = egui::ScrollArea::vertical().id_salt("swaps-dense").auto_shrink([false, false]).show(ui, |ui| {
                        if size.short {
                            self.header(ui, true, false, f, menus, visible);
                        }
                        if let Some(e) = self.keys(ui, f, visible) {
                            edit = Some(e);
                        }
                        if let Some(e) = self.dense_rows(ui, f, visible, menus, sprites) {
                            edit = Some(e);
                        }
                        if visible.is_empty() {
                            self.nothing_shown(ui, f);
                        }
                    });
                    #[cfg(test)]
                    {
                        self.list_rect = Some(_shown.inner_rect);
                    }
                });
            });
        #[cfg(test)]
        {
            self.list_pane = Some(_list.response.rect);
        }
        let frame = egui::Frame::new().fill(theme::BG).inner_margin(Margin::same(theme::SPACE_M as i8));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            // At most the editor column, beside the list: on a wide window its header's
            // ⋯ and Done stay next to what they act on, ending where the option rows end.
            layout::left_column(ui, EDITOR_W, |ui| {
                #[cfg(test)]
                {
                    self.pane_rect = Some(ui.max_rect());
                }
                if self.lines.editing().is_none() && !self.new_swap.open {
                    // Nothing open: what to do, and the way to start one, near the top.
                    ui.add_space(theme::SPACE_S);
                    ui.label(RichText::new("Pick a line, or start a new one.").text_style(egui::TextStyle::Body).color(theme::LABEL));
                    ui.add_space(theme::SPACE_S);
                    if ui.add_enabled(!self.read_only, |ui: &mut egui::Ui| widgets::button(ui, NEW_SWAP)).clicked() {
                        self.new_swap.begin(self.state.category);
                    }
                    return;
                }
                if let Some(e) = self.pane(ui, f, menus, sprites.db, "swaps-pane") {
                    edit = Some(e);
                }
            });
        });
        edit
    }

    /// One row per line shown, `row_min` high (only those in view are built).
    fn dense_rows(&mut self, ui: &mut egui::Ui, f: &SwapFile, visible: &[usize], menus: Option<&MenuIndex>, sprites: &mut widgets::RowIcons) -> Option<Edit> {
        let mut edit = None;
        let h = widgets::row_min();
        ui.spacing_mut().item_spacing.y = 0.0;
        let reveal = std::mem::take(&mut self.reveal);
        for &i in visible {
            let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), h));
            if reveal && self.selected == Some(i) {
                ui.scroll_to_rect(rect, None);
            }
            if !ui.is_rect_visible(rect) {
                ui.allocate_space(rect.size());
                continue;
            }
            let (resp, e) = self.lines.dense_row(ui, f, i, self.selected == Some(i), menus, Some(&mut *sprites));
            if e.is_some() {
                edit = e;
            }
            if widgets::tapped(&resp) {
                // A row focused with Tab and then clicked lets go, so the keys work on.
                resp.surrender_focus();
                self.select(f, i);
                self.lines.edit(Some(i));
            }
        }
        edit
    }

    /// Compact: one read row per line shown ([`LineEditor::read_row`]; only those in view
    /// are built). A tap opens the line's editor page.
    fn read_rows(&mut self, ui: &mut egui::Ui, f: &SwapFile, visible: &[usize], menus: Option<&MenuIndex>, sprites: &mut widgets::RowIcons) -> Option<Edit> {
        let mut edit = None;
        let size = vec2(ui.available_width().min(layout::READABLE_W), read_row_h(ui));
        let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
        for &i in visible {
            if !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, size)) {
                ui.allocate_space(size);
                continue;
            }
            let (resp, e) = self.lines.read_row(ui, &f.lines[i], i, menus, sprites);
            if e.is_some() {
                edit = e;
            }
            if widgets::tapped(&resp) {
                self.lines.edit(Some(i));
            }
        }
        ui.spacing_mut().item_spacing.y = spacing;
        edit
    }

    /// The keys at Expanded: ↓ and ↑ move the selection through the rows shown (into
    /// view), and the open line with it, if one is; Enter opens the selected line, Delete deletes it (with its Undo snack, as
    /// the menu's Delete line). Not while a field or any widget has the keyboard focus,
    /// nor under a dialog or menu (as Ctrl+Z).
    fn keys(&mut self, ui: &egui::Ui, f: &SwapFile, visible: &[usize]) -> Option<Edit> {
        use egui::{Key, Modifiers};
        let ctx = ui.ctx();
        let blocked = ctx.memory(|m| m.focused().is_some() || m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ctx);
        if blocked || visible.is_empty() {
            return None;
        }
        let (down, up, enter, delete) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Delete),
            )
        });
        let at = self.selected.and_then(|s| visible.iter().position(|&x| x == s));
        let last = visible.len() - 1;
        let to = match (down, up, at) {
            (true, _, Some(p)) => Some((p + 1).min(last)),
            (true, _, None) => Some(0),
            (_, true, Some(p)) => Some(p.saturating_sub(1)),
            (_, true, None) => Some(last),
            _ => None,
        };
        if let Some(p) = to {
            self.select(f, visible[p]);
            // An open line goes with the selection: the editor never shows another line.
            if self.lines.editing().is_some() {
                self.lines.edit(Some(visible[p]));
            }
            self.reveal = true;
        }
        if enter {
            if let Some(s) = self.selected {
                self.lines.edit(Some(s));
            }
        }
        if delete {
            self.selected.map(Edit::Delete)
        } else {
            None
        }
    }

    /// The Entry/Alt tabs, search and category filter, and while they narrow the list
    /// how many lines it shows. `stacked`: the search above the filters, else side by
    /// side. The filters fold behind one button at the end of the search's row, which
    /// reads the filter in use; `fold`: folded unless shown (Compact and Medium), where
    /// picking one folds them again; else shown unless folded. Whether they are shown is
    /// kept in egui's memory, per `fold`. A changed search or filter makes `visible`
    /// again (and settles the open line and the selection on it).
    #[allow(clippy::too_many_arguments)]
    fn header(&mut self, ui: &mut egui::Ui, stacked: bool, fold: bool, f: &SwapFile, menus: Option<&MenuIndex>, visible: &mut Vec<usize>) {
        self.tabs(ui);
        ui.add_space(theme::SPACE_XS);
        let before = (self.state.filter.clone(), self.state.category);
        let open_id = egui::Id::new(("swaps-filters-open", fold));
        let mut open = ui.ctx().data_mut(|d| *d.get_persisted_mut_or(open_id, !fold));
        let current = CATEGORIES.iter().find(|(v, _)| *v == self.state.category).map_or("All", |(_, l)| l);
        let text = format!("{current} \u{23f7}");
        let name = format!("Filter: {current}");
        let button_w = widgets::fold_button_width(ui, &text);
        let pills = |ui: &mut egui::Ui, category: &mut Option<LineFilter>| widgets::filter_pills(ui, category, &CATEGORIES, |l| format!("Show {l}"));
        let mut picked = false;
        ui.horizontal(|ui| {
            // Stacked, the search spans the width the button leaves; beside the filters,
            // at most 320.
            let room = ui.available_width() - button_w - ui.spacing().item_spacing.x;
            let width = if stacked { room } else { room.min(320.0) };
            let r = text_input::field(ui, "swaps-search", &mut self.state.filter, "Search names", width.max(0.0));
            if std::mem::take(&mut self.focus_search) {
                r.request_focus();
            }
            if widgets::fold_button(ui, &text, &name, open, r.rect.height()).clicked() {
                open = !open;
            }
            if open && !stacked {
                picked = pills(ui, &mut self.state.category);
            }
        });
        if open && stacked {
            ui.add_space(theme::SPACE_XS);
            picked = pills(ui, &mut self.state.category);
        }
        if picked && fold {
            open = false;
        }
        ui.ctx().data_mut(|d| d.insert_persisted(open_id, open));
        if (&self.state.filter, self.state.category) != (&before.0, before.1) {
            *visible = self.state.visible(f, menus);
            self.settle(f, visible);
        }
        if !self.state.filter.trim().is_empty() || self.state.category.is_some() {
            widgets::muted(ui, format!("{} of {} lines", visible.len(), f.lines.len()));
        }
        ui.separator();
    }

    /// In place of the lines when none is shown: why, and the ways on. Clearing the
    /// search (or else the filter), and a new swap for the name searched for; in a file
    /// with no lines, just a new swap. The New swap buttons go while its form is open.
    fn nothing_shown(&mut self, ui: &mut egui::Ui, f: &SwapFile) {
        let empty = f.lines.is_empty();
        let query = self.state.filter.trim().to_owned();
        let text = if empty { "No swaps yet.".to_owned() } else { st::no_match_text(&query, self.state.category) };
        ui.add_space(theme::SPACE_S);
        ui.label(RichText::new(text).text_style(egui::TextStyle::Body).color(theme::LABEL));
        ui.add_space(theme::SPACE_S);
        let can_add = !self.read_only;
        let offer = !self.new_swap.open && (empty || !query.is_empty());
        ui.horizontal_wrapped(|ui| {
            if !empty {
                if !query.is_empty() {
                    if widgets::button(ui, "Clear search").clicked() {
                        self.state.filter.clear();
                    }
                } else if widgets::button(ui, "Show all").clicked() {
                    self.state.category = None;
                }
            }
            if !offer {
                return;
            }
            if empty {
                if ui.add_enabled(can_add, |ui: &mut egui::Ui| widgets::button(ui, NEW_SWAP)).clicked() {
                    self.new_swap.begin(self.state.category);
                }
                return;
            }
            // A long name is cut on the button, so it stays on the screen; its
            // accessible name says it whole.
            let label = |name: &str| format!("+ New swap for \"{name}\"\u{2026}");
            let whole = label(&query);
            let mut shown = whole.clone();
            let mut cut = query.chars();
            while widgets::button_width(ui, &shown) > ui.max_rect().width() && cut.next_back().is_some() {
                shown = label(&format!("{}\u{2026}", cut.as_str().trim_end()));
            }
            if ui.add_enabled(can_add, |ui: &mut egui::Ui| widgets::button_named(ui, &shown, &whole)).clicked() {
                self.new_swap.open_for(query.clone(), self.state.category);
            }
        });
    }

    /// Each swap card's kept height, by line.
    #[cfg(test)]
    pub(crate) fn heights_for_test(&self) -> std::collections::BTreeMap<usize, f32> {
        self.lines.heights.iter().map(|(&i, &(_, h))| (i, h)).collect()
    }

    /// Forgets the kept heights, so the next frame measures every card.
    #[cfg(test)]
    pub(crate) fn forget_heights_for_test(&mut self) {
        self.lines.heights.clear();
    }

    /// How many swap cards took their kept height, undrawn, last frame.
    #[cfg(test)]
    pub(crate) fn cached_rows_for_test(&self) -> usize {
        self.lines.cached
    }

    /// The visible parts of last frame's option rows (edit mode and "+ New swap…") and chips.
    #[cfg(test)]
    pub(crate) fn rows_for_test(&self) -> Vec<Rect> {
        let chips = self.lines.chips.values().copied();
        self.lines.list.shown.iter().chain(&self.new_swap.list.shown).copied().chain(chips).collect()
    }

    #[cfg(test)]
    pub(crate) fn list_rect_for_test(&self) -> Rect {
        self.list_rect.unwrap_or(Rect::NOTHING)
    }

    #[cfg(test)]
    pub(crate) fn editing_for_test(&self) -> Option<usize> {
        self.lines.editing
    }

    #[cfg(test)]
    pub(crate) fn selected_for_test(&self) -> Option<usize> {
        self.selected
    }

    /// Is a chip being dragged?
    #[cfg(test)]
    pub(crate) fn dragging_for_test(&self) -> bool {
        self.lines.drag.is_some()
    }

    #[cfg(test)]
    pub(crate) fn list_pane_for_test(&self) -> Rect {
        self.list_pane.unwrap_or(Rect::NOTHING)
    }

    #[cfg(test)]
    pub(crate) fn pane_rect_for_test(&self) -> Option<Rect> {
        self.pane_rect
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

    /// Opens the New swap form (as a name picked in its dialog does).
    #[cfg(test)]
    pub(crate) fn open_new_swap_for_test(&mut self) {
        self.new_swap.open = true;
    }
}

/// "+ New swap…": a name (picked in the add dialog "+ New swap…" opens), then that name's whole menu in the game's
/// order, to reorder or trim before it is added.
#[derive(Default)]
struct NewSwap {
    open: bool,
    /// `open` last frame (a name picked this frame opens it).
    was_open: bool,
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
    /// The line the refusal's "edit it" was tapped for: the screen opens it in place of
    /// the form.
    goto: Option<usize>,
}

impl NewSwap {
    /// "+ New swap…": opens the add dialog. With the panel closed, the menu the list is
    /// filtered to is the one preselected.
    fn begin(&mut self, category: Option<LineFilter>) {
        // A tapped row picks and closes it: its button only cancels.
        self.add.open("swaps-add", ADD_TITLE, &add_hint(), "Cancel");
        if !self.open {
            self.kind = category.map_or(NewKind::Item, NewKind::of);
        }
    }

    /// Opens the form for `name`, already picked. As [`Self::begin`], the menu the list
    /// is filtered to is the one preselected.
    fn open_for(&mut self, name: String, category: Option<LineFilter>) {
        *self = NewSwap { open: true, reveal: true, name, kind: category.map_or(NewKind::Item, NewKind::of), ..NewSwap::default() };
    }

    fn ui(&mut self, ui: &mut egui::Ui, f: &SwapFile, menus: Option<&MenuIndex>, db: &ItemDb) -> Option<Edit> {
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
            let name = self.name.trim().to_owned();
            // Only with the menus: without them every NPC or object name would be flagged.
            if !name.is_empty() && menus.is_some() && !st::known_name(menus, db, &name) {
                ui.label(RichText::new(st::UNKNOWN_NAME).small().color(theme::WARNING));
            }
            ui.add_space(theme::SPACE_XS);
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
                let text = format!("{name} already has a {} swap:", st::bank_word(k));
                ui.label(RichText::new(text).small().color(theme::DANGER));
                // The fix: that line, opened.
                if widgets::link_row(ui, "edit it").clicked() {
                    self.goto = st::bank_line_of(f, &name, k);
                }
            } else if existing > 0 {
                let lines = if existing == 1 { "1 line".to_owned() } else { format!("{existing} lines") };
                let text = format!(
                    "{name} already has {lines}. A line with the same options is replaced; a different set is added as another line."
                );
                ui.label(RichText::new(text).small().color(theme::WARNING));
            }
            let hint = if self.order.is_empty() {
                format!("{} options in the order you want; the first is the left-click.", widgets::tap_word())
            } else {
                "Its menu in the game's order. The first is the left-click.".to_owned()
            };
            ui.add_space(theme::SPACE_XS);
            widgets::muted(ui, hint);
            let available = unused(self.menu.clone(), &self.order);
            if let Some(e) = self.list.show(ui, egui::Id::new("swaps-new-options"), "swaps-new-custom", &self.order, &available, &|_| None) {
                e.apply_to(&mut self.order);
            }
            ui.add_space(theme::SPACE_S);
            // A comma would split the name in the file.
            let note = if name.contains(',') { Some(COMMA_NOTE.to_owned()) } else { st::unencodable_note(&name) };
            show_note(ui, note.as_deref());
            let ok = note.is_none() && !self.order.is_empty() && taken.is_none();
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
            rows.push(AddRow { label: format!("Use “{typed}”"), id: None, icon: None, ticked: false, note: None });
            names.push(typed.clone());
        }
        let (found, cut) = first_matches(&self.suggested);
        for (n, id) in found {
            let icon = id.and_then(|id| icons.file(ctx, db, id));
            rows.push(AddRow { label: n.clone(), id: *id, icon, ticked: false, note: None });
            names.push(n.clone());
        }
        let mut picked = None;
        for e in self.add.show(ctx, &rows, cut, &mut |id| icons.texture(ctx, db, id)) {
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

/// The add dialog's title.
pub(crate) const ADD_TITLE: &str = "New swap";

/// Why a name with a comma (the file's separator) can't be added.
const COMMA_NOTE: &str = "A name can't contain \",\".";

/// The add dialog's hint with an empty box, in the platform's word.
fn add_hint() -> String {
    format!("Type an item, NPC or object. {} a result to use it.", widgets::tap_word())
}

/// "+ New swap…": it opens the add dialog that picks the name.
pub(crate) const NEW_SWAP: &str = "+ New swap\u{2026}";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ListDrag {
    opt: usize,
    /// Last pointer position seen (see [`Dragging::pos`]).
    pos: Option<Pos2>,
}

/// Where the options that are not in a list go, under its rows.
const UNLISTED_NOTE: &str = "Options not listed keep the game's order, after these.";

/// An option list in edit mode: one framed row per option (drag handle, name,
/// hide-in-the-game's-menu eye, remove; a mixed bank line's under "Deposit" and
/// "Withdraw" labels), then "Not listed (game's order)" (tap to append) and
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
        // On the phone the rows' touch slots abut, what they paint leaving the gaps; on the
        // desktop a row is painted as big as its slot, so SPACE_XS parts them.
        let row_gap = if widgets::finger_sized() { 0.0 } else { theme::SPACE_XS };
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = row_gap;
            // A mixed bank line's options under the menu they order: "Deposit", "Withdraw".
            let mixed = st::is_mixed_bank(options);
            let mut group = None;
            for (o, text) in options.iter().enumerate() {
                let g = st::bank_group(text).filter(|_| mixed);
                if g.is_some() && g != group {
                    widgets::muted(ui, if g == Some(OptionsKind::BankDeposit) { "Deposit" } else { "Withdraw" });
                }
                group = g.or(group);
                let lifted = self.drag.is_some_and(|d| d.opt == o);
                let bare = text.strip_prefix('-').unwrap_or(text);
                let r = widgets::option_row(ui, id.with(o), bare, chip_kind(options, o), lifted);
                rows.push(r.rect);
                let vis = r.rect.intersect(ui.clip_rect());
                if vis.is_positive() {
                    shown.push(vis);
                }
                // The handle's menu reorders without a drag (a keyboard, a screen reader).
                if let Some(k) = widgets::choose_option_on_release(&r.handle, || option_menu(options, o).into_iter().map(|(_, e)| e).collect()) {
                    edit = option_menu(options, o).into_iter().nth(k).map(|(e, _)| e);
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
        // Where a dragged row would go: a 2 px line at the target's edge on the side it
        // comes in from (below it when moving down, above it when moving up), midway in
        // the gap to the next row.
        if let (Some(d), Some(t)) = (self.drag, target.filter(|&t| self.drag.is_some_and(|d| d.opt != t))) {
            if let Some(r) = rows.get(t) {
                let y = if t > d.opt { r.bottom() + row_gap / 2.0 } else { r.top() - row_gap / 2.0 };
                ui.painter().hline(r.x_range(), y, Stroke::new(2.0, theme::GOLD));
            }
        }
        self.rows = rows;
        self.shown = shown;
        if !options.is_empty() {
            ui.add_space(theme::SPACE_XS);
            widgets::muted(ui, UNLISTED_NOTE);
        }
        ui.add_space(theme::SPACE_S);
        widgets::muted(ui, "Not listed (game's order)");
        ui.horizontal_wrapped(|ui| {
            for s in available {
                if widgets::chip(ui, s, ChipKind::Normal, false).clicked() {
                    edit = Some(OptEdit::Add(s.clone()));
                }
            }
            if widgets::chip(ui, "+ custom", ChipKind::Add, self.custom).clicked() {
                self.custom = !self.custom;
                self.text.clear();
            }
        });
        if self.custom {
            let mut note = None;
            ui.horizontal_wrapped(|ui| {
                let w = ui.available_width().min(220.0);
                let field = text_input::field(ui, salt, &mut self.text, "Option name", w);
                // Enter (which ends typing) adds too.
                let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let text = self.text.trim();
                note = st::unencodable_note(&self.text);
                if note.is_none() && !text.is_empty() {
                    note = refuse(text);
                }
                let ok = !text.is_empty() && !text.contains(',') && note.is_none();
                if ui.add_enabled(ok, |ui: &mut egui::Ui| widgets::button(ui, "Add")).clicked() || (ok && entered) {
                    edit = Some(OptEdit::Add(text.to_owned()));
                    self.text.clear();
                    self.custom = false;
                }
            });
            show_note(ui, note.as_deref());
        }
        if let Some(text) = self.drag.and_then(|d| options.get(d.opt)) {
            if let Some(p) = ui.ctx().input(|i| i.pointer.latest_pos()).or(self.drag.and_then(|d| d.pos)) {
                drag_label(ui, text, p, widgets::finger_sized());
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

/// The dragged option, following the finger/pointer on top of everything, as its row
/// shows it (a hidden option's "-" is its strike-through there, so it goes). It is kept
/// off what it would drop on: above and left of the pointer, or on `touch` wholly above
/// the finger (a touch target's height over it), centred across.
fn drag_label(ui: &egui::Ui, text: &str, p: Pos2, touch: bool) {
    let text = text.strip_prefix('-').unwrap_or(text);
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("swap-drag")));
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), theme::GOLD_INK);
    let size = galley.size() + vec2(24.0, 16.0);
    let rect = if touch {
        Rect::from_min_size(egui::pos2(p.x - size.x / 2.0, p.y - widgets::min_touch() - size.y), size)
    } else {
        Rect::from_min_size(p - size - vec2(theme::SPACE_S, theme::SPACE_S), size)
    };
    painter.rect(rect, theme::RADIUS, theme::SELECTED_FILL, Stroke::new(1.0, theme::GOLD), egui::StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, theme::GOLD_INK);
}

/// How [`LineEditor::editor_with`] heads the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Head {
    /// In the list (the bank panel): the name row as the line's own, with its sprite.
    Inline,
    /// In a pane: the name row with the ⋯ (Delete line) and "Done".
    Pane,
    /// On the phone's page, whose top row has the name, the context and the ⋯, and whose
    /// action bar has "Done": no head row.
    Page,
}

/// The height of a phone read row ([`LineEditor::read_row`]): a touch high, or its two
/// lines (the name, then the options) with SPACE_XS between them and the row's edges if
/// they need more (a larger Interface size).
fn read_row_h(ui: &egui::Ui) -> f32 {
    let line = |s: egui::TextStyle| ui.fonts_mut(|f| f.row_height(&s.resolve(ui.style())));
    widgets::min_touch().max(line(egui::TextStyle::Body) + line(theme::game_style()) + theme::SPACE_XS)
}

/// A line's `options` as text in the game's face, " · " between them: the left-click(s)
/// in gold ink, the others in `muted`, hidden ones struck through (a dense row, a read row).
fn options_job(ui: &egui::Ui, options: &[String], muted: egui::Color32) -> egui::text::LayoutJob {
    let game = theme::game_style().resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    for (o, text) in options.iter().enumerate() {
        if o > 0 {
            job.append(" \u{b7} ", 0.0, egui::TextFormat::simple(game.clone(), muted));
        }
        let kind = chip_kind(options, o);
        let ink = if kind == ChipKind::LeftClick { theme::GOLD_INK } else { muted };
        let mut format = egui::TextFormat::simple(game.clone(), ink);
        if kind == ChipKind::Hidden {
            format.strikethrough = Stroke::new(1.0, ink);
        }
        job.append(text.strip_prefix('-').unwrap_or(text), 0.0, format);
    }
    job
}

/// The frame of the Swaps editor's pane on Medium from 840.
fn pane_frame() -> egui::Frame {
    egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0, theme::BORDER)).inner_margin(Margin::same(theme::SPACE_M as i8))
}

/// The height of a swap card's name band: a chip row's, or the sprite's if taller.
fn card_band() -> f32 {
    widgets::row_touch().max(widgets::ROW_ICON)
}

/// A swap line's card: PANEL with a 1 px BORDER edge, its rows SPACE_S in from the
/// sides; `open` (its editor is open elsewhere), SELECTED_FILL with a GOLD edge. On the
/// phone the rows' touch slots leave air above and below what they paint; on the
/// desktop, where a control is painted as big as its slot, SPACE_XS does.
fn line_card(open: bool) -> egui::Frame {
    let (fill, edge) = if open { (theme::SELECTED_FILL, theme::GOLD) } else { (theme::PANEL, theme::BORDER) };
    // On the phone the rows' slots meet the edges, the name band's ✎ reaching up into
    // the top margin (so it stays in the card); on the desktop SPACE_XS above and below.
    let (top, bottom) = if widgets::finger_sized() { (widgets::pencil_reach(card_band()), 0.0) } else { (theme::SPACE_XS, theme::SPACE_XS) };
    // The ✎'s slot reaches this far above the name band, and must stay inside the card.
    debug_assert!(top >= widgets::pencil_reach(card_band()), "the card's top margin {top} holds the ✎'s reach");
    let x = theme::SPACE_S as i8;
    egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, edge)).corner_radius(theme::RADIUS).inner_margin(Margin { left: x, right: x, top: top as i8, bottom: bottom as i8 })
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
    /// A line in edit mode expands in the list (the bank panel); else its editor is
    /// drawn elsewhere ([`LineEditor::editor`]) and the list keeps its chips.
    inline: bool,
    drag: Option<Dragging>,
    /// Where each chip was drawn last frame, to find the drop target.
    chips: HashMap<(usize, usize), Rect>,
    /// Each line's height when last drawn, with the [`line_key`] it was drawn for: a
    /// line out of view with an unchanged key takes that much room, undrawn.
    heights: HashMap<usize, (u64, f32)>,
    /// How many lines took their kept height, undrawn, last frame.
    #[cfg(test)]
    cached: usize,
    /// The file is read only (see `Session::read_only`): the ✎ and the chips look
    /// inactive, and opening a line or dragging a chip is only noted (`tried`).
    read_only: bool,
    /// An edit was tried while read only, until taken.
    tried: bool,
}

impl Default for LineEditor {
    fn default() -> LineEditor {
        LineEditor::new(egui::Id::new("swap-lines"))
    }
}

/// The layout lines are drawn in, for [`line_key`]. The height cache lives in memory
/// only, so this matters only to a hot reload: bump it when the layout changes.
const LINE_LAYOUT: u32 = 3;

/// What a line's height depends on: its text, the width and scale it is drawn at, the
/// fonts (`fonts`: [`theme::fonts_revision`] and the Font setting), whether it has a
/// sprite slot and whether it is in edit mode (and [`LINE_LAYOUT`]).
fn line_key(l: &SwapLine, width: f32, ppp: f32, fonts: (u64, crate::settings::FontChoice), sprites: bool, open: bool, inline: bool) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (LINE_LAYOUT, &l.name, &l.options, width.to_bits(), ppp.to_bits(), fonts, sprites, open, inline).hash(&mut h);
    h.finish()
}

impl LineEditor {
    pub fn new(base: egui::Id) -> LineEditor {
        LineEditor {
            base,
            editing: None,
            list: OptionList::default(),
            inline: true,
            drag: None,
            chips: HashMap::new(),
            heights: HashMap::new(),
            #[cfg(test)]
            cached: 0,
            read_only: false,
            tried: false,
        }
    }

    /// A line editor that never expands a line in the list: the caller draws the open
    /// line's [`LineEditor::editor`] where it wants it.
    pub fn detached(base: egui::Id) -> LineEditor {
        LineEditor { inline: false, ..LineEditor::new(base) }
    }

    /// The line in edit mode.
    pub fn editing(&self) -> Option<usize> {
        self.editing
    }

    /// Whether the file shown is read only: an open line closes, a drag ends.
    pub fn set_read_only(&mut self, read_only: bool) {
        if read_only && !self.read_only {
            self.edit(None);
            self.drag = None;
        }
        self.read_only = read_only;
    }

    /// Whether an edit was tried while read only (once).
    pub fn take_tried(&mut self) -> bool {
        std::mem::take(&mut self.tried)
    }

    /// Opens line `line`'s editor (`None`: closes it). Read only, none opens: the try is
    /// noted.
    pub fn edit(&mut self, line: Option<usize>) {
        if self.read_only && line.is_some() {
            self.tried = true;
            return;
        }
        if self.editing != line {
            self.list.reset();
        }
        self.editing = line;
    }

    /// Ends a chip drag, as if let go nowhere.
    pub fn drop_drag(&mut self) {
        self.drag = None;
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
        self.edit(None);
        true
    }

    /// The hit area of line `i`'s name, which opens the line's menu.
    fn name_id(&self, i: usize) -> egui::Id {
        self.base.with(("name", i))
    }

    /// The name's hit area in the editor's head: in a pane the list beside it shows the
    /// same line's name, under [`LineEditor::name_id`].
    fn head_name_id(&self, i: usize, head: Head) -> egui::Id {
        match head {
            Head::Pane => self.base.with(("pane-name", i)),
            _ => self.name_id(i),
        }
    }

    /// Draws `rows` (line indices of `f`), each a card ([`line_card`]), SPACE_S apart. A
    /// line out of view only takes its room (its height from when it was last drawn),
    /// unless it is in edit mode or has the dragged chip.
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
            self.edit(None);
        }
        let mut chips = HashMap::new();
        let mut edit = None;
        let (width, ppp, clip) = (ui.available_width(), ui.ctx().pixels_per_point(), ui.clip_rect());
        let fonts = (theme::fonts_revision(ui.ctx()), crate::herb_labels::current(ui.ctx()).font);
        let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, theme::SPACE_S);
        #[cfg(test)]
        {
            self.cached = 0;
        }
        for &i in rows {
            let open = self.editing == Some(i);
            let key = line_key(&f.lines[i], width, ppp, fonts, sprites.is_some(), open, self.inline);
            let live = (self.inline && open) || self.drag.is_some_and(|d| d.line == i);
            let known = self.heights.get(&i).filter(|(k, _)| *k == key).map(|&(_, h)| h);
            let top = ui.cursor().top();
            match known.filter(|&h| !live && (top > clip.bottom() || top + h < clip.top())) {
                Some(h) => {
                    ui.allocate_space(vec2(width, h));
                    #[cfg(test)]
                    {
                        self.cached += 1;
                    }
                }
                None => {
                    let card = line_card(open && !self.inline).show(ui, |ui| self.line(ui, f, i, &mut chips, menus, sprites.as_deref_mut()));
                    if let Some(e) = card.inner {
                        edit = Some(e);
                    }
                    self.heights.insert(i, (key, card.response.rect.height()));
                }
            }
        }
        ui.spacing_mut().item_spacing.y = spacing;
        if self.editing.is_none() {
            self.list.shown.clear();
        }
        self.chips = chips;
        edit
    }

    /// Runs the line's Choose Option menu on `resp`; `on_release` for a chip, which is
    /// dragged (see [`widgets::choose_option_on_release`]).
    fn menu(&mut self, resp: &egui::Response, l: &SwapLine, i: usize, on_release: bool) -> Option<Edit> {
        let entries = || line_menu(l).into_iter().map(|(_, e)| e).collect();
        let picked = if on_release { widgets::choose_option_on_release(resp, entries) } else { widgets::choose_option(resp, entries) }?;
        match line_menu(l).get(picked)?.0 {
            LineAction::Edit => {
                self.edit(if self.editing == Some(i) { None } else { Some(i) });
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
        if self.inline && self.editing == Some(i) {
            return self.editor_with(ui, f, i, menus, sprites, Head::Inline);
        }
        let l = &f.lines[i];
        let mut edit = None;
        // The rows' touch slots abut: no gap between them.
        ui.spacing_mut().item_spacing.y = 0.0;
        // Row 1, one band a chip row high: the sprite, the name and context, the ✎ at the
        // end (its touch slot grows upwards into the card's top margin).
        let band_h = card_band();
        let (band, _) = ui.allocate_exact_size(vec2(ui.available_width(), band_h), Sense::hover());
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(band).layout(egui::Layout::left_to_right(egui::Align::Center)));
        // Item lines show their sprite; other lines keep the empty slot, so names align.
        if let Some(s) = sprites {
            s.slot(&mut row, &l.name, st::names_item(l, menus));
        }
        let pencil_w = widgets::pencil_width() + row.spacing().item_spacing.x;
        if let Some(e) = self.name_row(&mut row, l, i, self.name_id(i), menus, pencil_w) {
            edit = Some(e);
        }
        // Read only, the edit controls look inactive; a tap on one says why.
        let faded = ui.visuals().disabled_alpha();
        if self.read_only {
            row.multiply_opacity(faded);
        }
        let name = format!("Edit {}", l.name);
        let pencil = widgets::shortcut_tip(widgets::pencil_button(&mut row, band, self.name_id(i).with("pencil"), &name), &name, "");
        if pencil.clicked() {
            self.edit(Some(i));
        }
        let hover = self.drag.filter(|d| d.line == i).and_then(|_| self.drop_target(ui, i));
        ui.horizontal_wrapped(|ui| {
            // Each chip row a touch slot high, the next right under it.
            ui.spacing_mut().item_spacing = vec2(theme::SPACE_S, 0.0);
            if self.read_only {
                ui.multiply_opacity(faded);
            }
            for (o, text) in l.options.iter().enumerate() {
                let kind = chip_kind(&l.options, o);
                let dragging = self.is_dragging(i, o);
                let resp = widgets::chip(ui, text.strip_prefix('-').unwrap_or(text), kind, hover == Some(o) && !dragging);
                if dragging {
                    ui.painter().rect_filled(resp.rect, theme::RADIUS, theme::BG.gamma_multiply(0.7));
                }
                let visible = resp.rect.intersect(ui.clip_rect());
                if visible.is_positive() {
                    chips.insert((i, o), visible);
                }
                if let Some(e) = self.menu(&resp, l, i, true) {
                    edit = Some(e);
                }
                let resp = match kind {
                    ChipKind::LeftClick => widgets::tooltip(resp, "Left-click", "A left-click picks this option."),
                    ChipKind::Hidden => widgets::tooltip(resp, "Hidden", "Not shown in the game's menu."),
                    ChipKind::Normal | ChipKind::Add => resp,
                };
                let g = widgets::drag_gesture_held(ui, &resp, crate::herb_labels::current(ui.ctx()).swaps_drag_hold);
                if g == DragGesture::Started && self.read_only {
                    self.tried = true;
                } else if g == DragGesture::Started {
                    self.drag = Some(Dragging { line: i, opt: o, pos: resp.interact_pointer_pos() });
                }
                if g == DragGesture::Released && self.is_dragging(i, o) {
                    let to = self.drop_target(ui, i);
                    self.drag = None;
                    if let Some(to) = to.filter(|&t| t != o) {
                        edit = Some(Edit::Move { line: i, from: o, to });
                    }
                } else if widgets::tapped(&resp) {
                    self.edit(Some(i));
                }
            }
        });
        edit
    }

    /// The line's name (a hold or right-click opens its menu; a long one ends in "…",
    /// whole in its tooltip) and its context, keeping `after` of the row for what
    /// follows them. `id`: its hit area's.
    fn name_row(&mut self, ui: &mut egui::Ui, l: &SwapLine, i: usize, id: egui::Id, menus: Option<&MenuIndex>, after: f32) -> Option<Edit> {
        // The band the row is: a card's is a chip row high, a head's a touch high.
        let band = ui.max_rect().height().min(widgets::min_touch());
        // Where the line applies, as the filters and "+ New swap…" word it.
        let context = RichText::new(st::line_context(l, menus)).small().color(theme::MUTED);
        let gap = ui.spacing().item_spacing.x;
        let context_w = egui::WidgetText::from(context.clone()).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Small).size().x;
        // What is left of this row (a wrapping layout's available width is a new row's).
        let left = ui.max_rect().right() - ui.cursor().left();
        let room = (left - context_w - gap - after).max(widgets::min_touch());
        let text = RichText::new(&l.name).text_style(egui::TextStyle::Body).color(theme::HEADING);
        let whole = egui::WidgetText::from(text.clone()).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().x;
        let name = egui::Label::new(text).selectable(false).truncate();
        let centred = egui::Layout::left_to_right(egui::Align::Center);
        let shown = ui.allocate_ui_with_layout(vec2(room, band), centred, |ui| ui.add(name)).inner.rect;
        // The text stays as drawn; only its hit area grows to fill the `band` it is in.
        let hit = Rect::from_center_size(shown.center(), vec2(shown.width(), shown.height().max(band)));
        let resp = ui.interact(hit, id, Sense::click());
        let edit = self.menu(&resp, l, i, false);
        // After the menu: egui's own tooltip would close it (see `widgets::tooltip`).
        if whole > room {
            widgets::item_tooltip(resp, &l.name, "");
        }
        ui.label(context);
        edit
    }

    /// The editor's ⋯ for line `i`, read out as "More for {name}": its menu holds
    /// "Delete line", which deletes the line.
    pub(crate) fn more(&mut self, ui: &mut egui::Ui, l: &SwapLine, i: usize) -> Option<Edit> {
        let name = format!("More for {}", l.name);
        let b = widgets::more_button(ui, &name);
        let picked = widgets::more_menu(&b, None, || vec![MenuEntry { danger: true, ..MenuEntry::new("Delete line", Some(&l.name)) }]).map(|_| Edit::Delete(i));
        // After the menu: a tooltip shown first would close it (see `widgets::tooltip`).
        widgets::shortcut_tip(b, &name, "");
        picked
    }

    /// Line `i`'s editor: its name row (name, context, ⋯, "Done") and its option rows
    /// with the options it can add.
    pub fn editor(&mut self, ui: &mut egui::Ui, f: &SwapFile, i: usize, menus: Option<&MenuIndex>) -> Option<Edit> {
        self.editor_with(ui, f, i, menus, None, Head::Pane)
    }

    /// [`LineEditor::editor`] with the sprite slot (in the list, so names align) and the
    /// name row `head` asks for.
    fn editor_with(&mut self, ui: &mut egui::Ui, f: &SwapFile, i: usize, menus: Option<&MenuIndex>, sprites: Option<&mut widgets::RowIcons>, head: Head) -> Option<Edit> {
        let l = f.lines.get(i)?;
        let mut edit = None;
        if head != Head::Page {
            // One touch-high band: the sprite, the name and context, then the ⋯ and Done.
            let band_h = widgets::min_touch().max(if sprites.is_some() { widgets::ROW_ICON } else { 0.0 });
            let (band, _) = ui.allocate_exact_size(vec2(ui.available_width(), band_h), Sense::hover());
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(band).layout(egui::Layout::left_to_right(egui::Align::Center)));
            if let Some(s) = sprites {
                s.slot(&mut row, &l.name, st::names_item(l, menus));
            }
            let gap = row.spacing().item_spacing.x;
            let after = widgets::more_width(&row) + widgets::button_width(&row, "Done") + 2.0 * gap;
            if let Some(e) = self.name_row(&mut row, l, i, self.head_name_id(i, head), menus, after) {
                edit = Some(e);
            }
            // ⋯ then Done, left to right as painted, so Tab goes the same way (a
            // right-to-left layout would add Done first): a slot as wide as the two.
            let end = Rect::from_min_max(egui::pos2(band.right() - after + gap, band.top()), band.right_bottom());
            let mut end = row.new_child(egui::UiBuilder::new().max_rect(end).layout(egui::Layout::left_to_right(egui::Align::Center)));
            if let Some(e) = self.more(&mut end, l, i) {
                edit = Some(e);
            }
            if widgets::button(&mut end, "Done").clicked() {
                self.edit(None);
            }
        }
        widgets::muted(ui, left_click_note(&l.options));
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
        edit
    }

    /// Line `i` as one dense row, `row_min` high: the sprite, the name, its options as
    /// text (the left-click in gold ink, the rest muted, cut with "…") and the context at
    /// the right; `selected` filled with a gold edge; focused, a focus ring. A hold or right-click opens the
    /// line's menu; the caller takes the tap. Read out as [`row_name`] says, selected or not.
    pub fn dense_row(
        &mut self,
        ui: &mut egui::Ui,
        f: &SwapFile,
        i: usize,
        selected: bool,
        menus: Option<&MenuIndex>,
        sprites: Option<&mut widgets::RowIcons>,
    ) -> (egui::Response, Option<Edit>) {
        let l = &f.lines[i];
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), widgets::row_min()), Sense::click());
        let context = st::line_context(l, menus);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, row_name(l, context)));
        let edit = self.menu(&resp, l, i, false);
        if !ui.is_rect_visible(rect) {
            return (resp, edit);
        }
        if selected {
            ui.painter().rect(rect, theme::RADIUS, theme::SELECTED_FILL, Stroke::new(1.0, theme::GOLD), egui::StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
        }
        // Over the fill: Tab reaches the row, and the list's keys wait while it has the focus.
        widgets::focus_ring(ui, &resp, rect);
        let pad = theme::SPACE_S;
        let slot = Rect::from_min_size(egui::pos2(rect.left() + pad, rect.center().y - widgets::ROW_ICON / 2.0), vec2(widgets::ROW_ICON, widgets::ROW_ICON));
        if let Some(s) = sprites {
            s.paint(ui, slot, &l.name, st::names_item(l, menus));
        }
        let small = egui::TextStyle::Small.resolve(ui.style());
        let context = ui.painter().layout_no_wrap(context.to_owned(), small, theme::MUTED);
        let context_x = rect.right() - pad - context.size().x;
        let left = slot.right() + widgets::ROW_ICON_GAP;
        let room = (context_x - theme::SPACE_M - left).max(0.0);
        let job = options_job(ui, &l.options, theme::MUTED);
        let body = egui::TextStyle::Body.resolve(ui.style());
        let name_whole = ui.painter().layout_no_wrap(l.name.clone(), body.clone(), theme::HEADING).size().x;
        let options_whole = ui.painter().layout_job(job.clone()).size().x;
        // The name takes what the options leave, and at least half when both are long.
        let name_w = name_whole.min(room - options_whole - theme::SPACE_M).max(name_whole.min(room * 0.5));
        let (name, name_cut) = widgets::one_row(ui, egui::text::LayoutJob::simple_singleline(l.name.clone(), body, theme::HEADING), name_w);
        let (options, options_cut) = widgets::one_row(ui, job, room - name.size().x - theme::SPACE_M);
        let p = ui.painter();
        let mid = |g: &std::sync::Arc<egui::Galley>| rect.center().y - g.size().y / 2.0;
        let cut = name_cut || options_cut;
        p.galley(egui::pos2(left, mid(&name)), name.clone(), theme::HEADING);
        p.galley(egui::pos2(left + name.size().x + theme::SPACE_M, mid(&options)), options.clone(), theme::MUTED);
        p.galley(egui::pos2(context_x, mid(&context)), context, theme::MUTED);
        p.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, theme::BORDER));
        // After the menu: egui's own tooltip would close it (see `widgets::tooltip`).
        let resp = if cut {
            let shown: Vec<&str> = l.options.iter().map(|o| o.strip_prefix('-').unwrap_or(o)).collect();
            widgets::item_tooltip(resp, &l.name, &shown.join(" \u{b7} "))
        } else {
            resp
        };
        (resp, edit)
    }

    /// Line `i` (`l`) as one read row on the phone, [`read_row_h`] high: the sprite, the
    /// name and its context (the name kept first, the context cut, then dropped), and under
    /// them the options in the game's face (the left-click(s) in gold ink, the rest muted,
    /// hidden ones struck through, cut with "…"). The row is one button read out as
    /// [`row_name`]; a hold or right-click opens the line's menu, the caller takes the tap.
    /// No chip is dragged here: the options are reordered in the line's editor.
    pub fn read_row(&mut self, ui: &mut egui::Ui, l: &SwapLine, i: usize, menus: Option<&MenuIndex>, sprites: &mut widgets::RowIcons) -> (egui::Response, Option<Edit>) {
        let w = ui.available_width().min(layout::READABLE_W);
        let (rect, resp) = ui.allocate_exact_size(vec2(w, read_row_h(ui)), Sense::click());
        let context = st::line_context(l, menus);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, row_name(l, context)));
        let edit = self.menu(&resp, l, i, false);
        if !ui.is_rect_visible(rect) {
            return (resp, edit);
        }
        let hot = resp.hovered() || resp.is_pointer_button_down_on();
        if hot {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
        }
        widgets::focus_ring(ui, &resp, rect);
        let muted = theme::muted_on(hot);
        let pad = theme::SPACE_S;
        let slot = Rect::from_min_size(egui::pos2(rect.left() + pad, rect.center().y - widgets::ROW_ICON / 2.0), vec2(widgets::ROW_ICON, widgets::ROW_ICON));
        sprites.paint(ui, slot, &l.name, st::names_item(l, menus));
        let left = slot.right() + widgets::ROW_ICON_GAP;
        let room = (rect.right() - pad - left).max(0.0);
        // Line 1: the name first; the context gets what is left, cut, or none when too
        // little is left to read.
        let body = egui::TextStyle::Body.resolve(ui.style());
        let (name, name_cut) = widgets::one_row(ui, egui::text::LayoutJob::simple_singleline(l.name.clone(), body, theme::HEADING), room);
        let small = egui::TextStyle::Small.resolve(ui.style());
        let context_room = room - name.size().x - theme::SPACE_S;
        let context_least = ui.painter().layout_no_wrap("Item\u{2026}".into(), small.clone(), muted).size().x;
        let context = (context_room >= context_least).then(|| widgets::one_row(ui, egui::text::LayoutJob::simple_singleline(context.to_owned(), small, muted), context_room));
        // Line 2: the options.
        let (options, options_cut) = widgets::one_row(ui, options_job(ui, &l.options, muted), room);
        // The two lines as one block, centred in the row.
        let top = rect.center().y - (name.size().y + options.size().y) / 2.0;
        let p = ui.painter();
        p.galley(egui::pos2(left, top), name.clone(), theme::HEADING);
        let mut cut = name_cut || options_cut || context.is_none();
        if let Some((context, context_cut)) = context {
            cut |= context_cut;
            let y = top + name.size().y / 2.0 - context.size().y / 2.0;
            p.galley(egui::pos2(left + name.size().x + theme::SPACE_S, y), context, muted);
        }
        p.galley(egui::pos2(left, top + name.size().y), options, muted);
        p.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, theme::BORDER));
        // After the menu: egui's own tooltip would close it (see `widgets::tooltip`).
        let resp = if cut {
            let shown: Vec<&str> = l.options.iter().map(|o| o.strip_prefix('-').unwrap_or(o)).collect();
            widgets::item_tooltip(resp, &l.name, &shown.join(" \u{b7} "))
        } else {
            resp
        };
        (resp, edit)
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
        drag_label(ui, text, p, widgets::finger_sized());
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
        e.edit(Some(3));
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
        theme::install_fonts(&ctx, &crate::fonts::RsFonts::default(), crate::ui::theme::FontChoice::RuneScape);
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

    #[test]
    fn locked_and_missing_files_draw_without_an_editor() {
        let mut s = session(b"9\r\nnot a swap file\r\n");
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

    fn owned(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// A line with deposit and withdraw options has a left-click in each bank menu: the
    /// first shown option of each group; the read-out names both.
    #[test]
    fn mixed_line_marks_one_left_click_per_group() {
        let opts = owned(&["Deposit-All", "Deposit-1", "Withdraw-14", "Withdraw-All"]);
        let kinds: Vec<ChipKind> = (0..opts.len()).map(|o| chip_kind(&opts, o)).collect();
        assert_eq!(kinds, [ChipKind::LeftClick, ChipKind::Normal, ChipKind::LeftClick, ChipKind::Normal]);
        let make = |opts: &[String], o| option_menu(opts, o).into_iter().find(|(_, e)| e.verb == "Make left-click").map(|(m, _)| m);
        assert!(make(&opts, 2).is_none(), "already its menu's left-click");
        assert!(matches!(make(&opts, 3), Some(OptEdit::Move { from: 3, to: 2 })), "to Withdraw-14's place, after the deposit options");
        assert!(matches!(make(&opts, 1), Some(OptEdit::Move { from: 1, to: 0 })));
        let odd = owned(&["Deposit-All", "Withdraw-14", "Placeholder"]);
        assert!(make(&odd, 2).is_none(), "an option of neither menu");
        let l = SwapLine { name: "Bird nest".into(), options: opts };
        assert_eq!(row_name(&l, "Bank \u{b7} Deposit + Withdraw"), "Bird nest, Bank \u{b7} Deposit + Withdraw: Deposit-All and Withdraw-14 first, then 2 more");
        // Any other line: unchanged.
        let w = owned(&["Withdraw-1", "Placeholder"]);
        assert_eq!((chip_kind(&w, 0), chip_kind(&w, 1)), (ChipKind::LeftClick, ChipKind::Normal));
    }

    /// Every option of one group hidden: that group has no left-click, the other keeps
    /// its own, and a hidden option is offered no "Make left-click".
    #[test]
    fn mixed_line_with_a_hidden_group_marks_only_the_other() {
        let opts = owned(&["-Deposit-All", "-Deposit-1", "Withdraw-14"]);
        let kinds: Vec<ChipKind> = (0..opts.len()).map(|o| chip_kind(&opts, o)).collect();
        assert_eq!(kinds, [ChipKind::Hidden, ChipKind::Hidden, ChipKind::LeftClick]);
        assert!(option_menu(&opts, 0).iter().all(|(_, e)| e.verb != "Make left-click"));
        let l = SwapLine { name: "Bird nest".into(), options: opts };
        assert_eq!(row_name(&l, "Bank \u{b7} Deposit + Withdraw"), "Bird nest, Bank \u{b7} Deposit + Withdraw: Withdraw-14");
    }

    /// The editor's note says "each has its own left-click" only when both bank menus
    /// have a shown option; with one group all hidden it names the other's as any line's.
    #[test]
    fn mixed_note_only_when_both_groups_are_shown() {
        assert_eq!(left_click_note(&owned(&["Deposit-All", "Deposit-1", "Withdraw-14"])), "This line orders both bank menus; each has its own left-click.");
        assert_eq!(left_click_note(&owned(&["-Deposit-All", "-Deposit-1", "Withdraw-14"])), "The first shown option is the left-click.");
        assert_eq!(left_click_note(&owned(&["Withdraw-14", "-Deposit-All"])), "The first is the left-click.");
        assert_eq!(left_click_note(&owned(&["-Withdraw-14", "-Deposit-All"])), "All options are hidden.");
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

    /// Frame time of the swaps view with 2000 lines: as cards (800 x 600, Medium) and as
    /// the phone's read rows (412 x 915, Compact) (run with
    /// `cargo test --release -p bankstander bench_ -- --ignored --nocapture`).
    #[test]
    #[ignore = "needs a release build to mean anything; run with --ignored --nocapture"]
    fn bench_swaps_frame_2000_lines() {
        let lines = (0..2000).map(|n| SwapLine { name: format!("Item {n:04}"), options: vec!["Use".into(), "-Drop".into(), "Eat".into()] }).collect();
        let bytes = SwapFile { header: "1".into(), lines }.to_bytes().unwrap();
        for (what, size) in [("cards", vec2(800.0, 600.0)), ("phone rows", vec2(412.0, 915.0))] {
            let mut s = session(&bytes);
            let mut view = SwapsView::default();
            let ctx = themed();
            let db = ItemDb::default();
            let mut icons = Icons::new(&std::env::temp_dir().join("bankstander-swaps-bench"), crate::icons::offline);
            let mut t = 0.0;
            let mut run = |view: &mut SwapsView, s: &mut Session| {
                t += 1.0;
                let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..raw(vec![], t) };
                let _ = ctx.run_ui(raw, |ui| view.ui(ui, &Room::of(ui.max_rect().size()), s, None, &db, &mut icons));
            };
            for _ in 0..3 {
                run(&mut view, &mut s);
            }
            let n = 20;
            let start = std::time::Instant::now();
            for _ in 0..n {
                run(&mut view, &mut s);
            }
            eprintln!("swaps view, 2000 lines, {what}: {:.2} ms/frame", start.elapsed().as_secs_f64() * 1000.0 / n as f64);
        }
    }
}
