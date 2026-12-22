//! The bank editor: a vertical tag strip beside an 8-column grid of the open tag,
//! "+ Add items…" (the add dialog), the item picker (tag icons) and the bank swaps
//! panel of the tapped item. At Expanded the side panel is a persistent inspector
//! instead (tags | grid | inspector, the inspector right beside the grid): its "Add
//! items" tab adds by tap or by drag onto a cell, its "Bank swaps" tab shows the tapped
//! item's. On the desktop the cells are sized so the game's 10 rows fit the window's
//! height.
//!
//! `BankState` is view state derived from the session's prefs (see [`BankView::reload`]).
//! Drawing works out at most one [`Op`]; it is tried on copies and only applied through
//! `Session::commit` (the one edit path) when it really changes the file.

use eframe::egui::{self, vec2, Frame, Id, Margin, Pos2, Rect, RichText, Ui};
use osrs_formats::BankTag;
use osrs_sync::FileKind;

use crate::add_dialog::AddDialog;
use crate::bank_state::{BankState, Op, Refusal, GRID_COLS};
use crate::session::{Parsed, Session};
use crate::ui::layout::Room;
use crate::ui::picker::{items_missing, ItemSearch, Items, Picker};
use crate::ui::swaps::LineEditor;
use crate::ui::{session_bar, theme};
use crate::ui::widgets::{self, MenuEntry};

mod grid;
mod side;

/// How much of the narrow layout's bottom panel shows above the phone's keyboard while
/// typing in it, in points.
const KEYBOARD_GAP: f32 = 140.0;
/// Space between grid cells: 3 pt, off the scale (the game's slot spacing, which the 8-column
/// grid and its square cells are sized from).
const GAP: f32 = 3.0;
const NO_SESSION: &str = "No account open";
/// The side panel's width beside the grid (Medium, wide enough): narrower than the
/// inspector (360 to 480, [`inspector_width`]), since it sits beside an 8-column grid
/// whose cells must stay touch-sized.
const BANK_SIDE_W: f32 = 340.0;
/// Below the grid, the side panel's most share of the height (more while a swap line is
/// edited), its least height, and the least room it leaves above itself while the
/// keyboard is up.
const SIDE_SHARE: f32 = 0.45;
const SIDE_SHARE_EDITING: f32 = 0.6;
const SIDE_MIN_H: f32 = 200.0;
const ABOVE_KEYBOARD_MIN: f32 = 100.0;

/// The height of the side panel below the grid: its `content`, at least [`SIDE_MIN_H`]
/// and at most its share of the `available` height ([`SIDE_SHARE`], or
/// [`SIDE_SHARE_EDITING`] while the line editor is open).
fn side_panel_height(content: f32, available: f32, editing: bool) -> f32 {
    let share = if editing { SIDE_SHARE_EDITING } else { SIDE_SHARE };
    content.min(available * share).max(SIDE_MIN_H)
}

/// The bank tags of `s`'s prefs, or why there are none.
pub fn state_of(s: &Session) -> Result<BankState, String> {
    let name = FileKind::Preferences2.file_name();
    match s.prefs() {
        Parsed::Ok(p) => BankState::from_prefs(p).map_err(|e| format!("reading tags from {name}: {e}")),
        Parsed::Locked(r) => Err(format!("{name} is not understood, so its tags can't be shown ({r}). Copy settings still copies it as it is.")),
        Parsed::Missing => Err(format!("{name} is missing.")),
    }
}

/// What the picker is picking for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PickFor {
    Icon(usize),
    NewTag,
}

/// What the panel beside (wide) or below (narrow) the grid shows; at Expanded what the
/// inspector shows over its tabs (a picker) or in its Bank swaps tab (an item's swaps).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    None,
    Picker(PickFor),
    /// The bank swaps of this item id.
    Swaps(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Item index in the open tag.
    Item(usize),
    Tag(usize),
    /// An item id dragged from the inspector's Add items list.
    New(i32),
}

/// The inspector's sub-tab (Expanded).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum InspectorTab {
    #[default]
    AddItems,
    BankSwaps,
}

/// The inspector's width at a window `w` wide: 30 %, from 360 to 480 pt.
fn inspector_width(w: f32) -> f32 {
    (0.3 * w).clamp(360.0, 480.0)
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    src: Source,
    /// Last pointer position seen: a touch release can come without one.
    pos: Option<Pos2>,
}

/// How far a scroll area was scrolled last frame, and how far it could go.
#[derive(Debug, Clone, Copy, Default)]
struct Reach {
    offset: f32,
    max: f32,
}

impl Reach {
    fn of<R>(out: &egui::scroll_area::ScrollAreaOutput<R>) -> Reach {
        Reach { offset: out.state.offset.y, max: (out.content_size.y - out.inner_rect.height()).max(0.0) }
    }

    /// Can a scroll by `delta` (positive reveals what is above) still move it?
    fn can_move(&self, delta: f32) -> bool {
        if delta > 0.0 {
            self.offset > 0.0
        } else {
            delta < 0.0 && self.offset < self.max
        }
    }
}

/// Where the grid was drawn last frame.
#[derive(Debug, Clone, Copy)]
struct Grid {
    origin: Pos2,
    step: f32,
    cell: f32,
    rows: i32,
    /// The visible part (the grid scrolls).
    clip: Rect,
}

impl Grid {
    fn cell_rect(&self, c: i32, r: i32) -> Rect {
        Rect::from_min_size(self.origin + vec2(c as f32 * self.step, r as f32 * self.step), vec2(self.cell, self.cell))
    }

    /// The rows at least partly inside the clip rect.
    fn visible_rows(&self) -> std::ops::Range<i32> {
        let row = |y: f32| ((y - self.origin.y) / self.step).floor() as i32;
        row(self.clip.top()).max(0)..(row(self.clip.bottom()) + 1).min(self.rows)
    }

    fn cell_at(&self, p: Pos2) -> Option<(i32, i32)> {
        if !self.clip.contains(p) {
            return None;
        }
        let c = ((p.x - self.origin.x) / self.step).floor() as i32;
        let r = ((p.y - self.origin.y) / self.step).floor() as i32;
        ((0..GRID_COLS).contains(&c) && (0..self.rows).contains(&r)).then_some((c, r))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TagAction {
    Rename,
    Icon,
    /// To this place in the strip: the keyboard's (and a screen reader's) reorder.
    Move(usize),
    Delete,
}

/// The menu of tag `i` of `n`: "Move tag up"/"Move tag down" only where it can move.
fn tag_menu(t: &BankTag, i: usize, n: usize) -> Vec<(TagAction, MenuEntry)> {
    let name = t.name.trim_end();
    let mut out = vec![
        (TagAction::Rename, MenuEntry::new("Rename", Some(name))),
        (TagAction::Icon, MenuEntry::new("Change icon", Some(name))),
    ];
    if i > 0 {
        out.push((TagAction::Move(i - 1), MenuEntry::new("Move tag up", Some(name))));
    }
    if i + 1 < n {
        out.push((TagAction::Move(i + 1), MenuEntry::new("Move tag down", Some(name))));
    }
    out.push((TagAction::Delete, MenuEntry::new("Delete", Some(name))));
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemAction {
    Swaps,
    Icon,
    Duplicate,
    Remove,
}

fn item_menu(name: &str) -> Vec<(ItemAction, MenuEntry)> {
    vec![
        (ItemAction::Swaps, MenuEntry::new("Bank swaps", Some(name))),
        (ItemAction::Icon, MenuEntry::new("Use as tag icon", Some(name))),
        (ItemAction::Duplicate, MenuEntry::new("Duplicate", Some(name))),
        (ItemAction::Remove, MenuEntry::new("Remove", Some(name))),
    ]
}

pub struct BankView {
    state: Result<BankState, String>,
    side: Side,
    picker: Picker,
    /// The add dialog of "Add items to <tag>", while open.
    add: AddDialog,
    /// Its results.
    add_search: ItemSearch,
    /// "+ Add items…" was tapped with no item list: say why while there is none.
    items_note: bool,
    lines: LineEditor,
    /// The "+ New bank swap" chooser is open.
    new_swap: bool,
    swap_text: String,
    drag: Option<Drag>,
    grid: Option<Grid>,
    /// Where the list of the items below the game's rows was drawn last frame (its
    /// cells hold the items in list order), if it was.
    below: Option<Grid>,
    /// Each tag's row in the strip (its hit area) last frame.
    strip: Vec<Rect>,
    /// Each tag's painted slot in the strip, last frame.
    #[cfg(test)]
    strip_slots: Vec<Rect>,
    /// The grid's and the strip's scroll, last frame (a drag held at an edge scrolls
    /// them only while they can still move).
    grid_reach: Reach,
    /// The height left under the grid's header lines, last pass: on the desktop the cells
    /// are sized so the game's 10 rows fit it (see [`grid::cell_step`]).
    grid_room: Option<f32>,
    strip_reach: Reach,
    /// The height the side panel below the grid needs for all it shows, last pass (see
    /// [`side_panel_height`]); `None` until it has been drawn.
    side_content: Option<f32>,
    /// While the side panel is drawn: how much more (or, negative, less) its scrolled
    /// content needs than its scroll area shows.
    side_overflow: Option<f32>,
    /// The item (index in the open tag) shown gold in the grid. By index, since a
    /// tag can hold the same id more than once (the farming tag has 7409 three times).
    selected: Option<usize>,
    /// The focused cell's painted box, this pass: its ring is painted after every cell.
    ring: Option<Rect>,
    /// The cell (column, row) the next pick of the add dialog or the inspector's Add items
    /// goes to: a tapped empty cell, then the free cells after it (see [`BankView::pick`]).
    add_at: Option<(i32, i32)>,
    /// An item (index in the open tag) to scroll into view at the next draw: one just
    /// added or duplicated.
    reveal: Option<usize>,
    renaming: Option<(usize, String)>,
    /// The rename field's widget (drawn last frame), and one whose focus is to go
    /// (its row closed) at the next draw.
    rename_field: Option<Id>,
    unfocus: Option<Id>,
    /// The inspector's sub-tab (Expanded).
    tab: InspectorTab,
    /// The inspector's "Search items to add" text and results.
    find: String,
    find_search: ItemSearch,
    /// Ctrl+F: show Add items and focus its field (next drawn).
    pub focus_search: bool,
    /// An empty cell was clicked at Expanded: [`Self::focus_search`] at the next draw (the
    /// grid is drawn after the inspector, and a request not taken in its frame is dropped).
    focus_next: bool,
    new_tag_name: String,
    /// Why the last edit of the open tag was not made.
    error: Option<Refusal>,
    /// The inspector's search field is on screen this frame (Expanded, Add items tab).
    find_shown: bool,
    /// preferences2.dat is read only (see `Session::read_only`): edit controls look
    /// inactive, and starting a drag, a rename or a new tag is only noted (`tried`).
    read_only: bool,
    /// An edit was tried while read only, until the session is told.
    tried: bool,
    /// Tests: the strip's visible part, last frame.
    #[cfg(test)]
    strip_clip: Rect,
}

impl Default for BankView {
    fn default() -> BankView {
        BankView {
            state: Err(NO_SESSION.into()),
            side: Side::None,
            picker: Picker::default(),
            add: AddDialog::default(),
            add_search: ItemSearch::default(),
            items_note: false,
            lines: LineEditor::new(Id::new("bank-swap-lines")),
            new_swap: false,
            swap_text: String::new(),
            drag: None,
            grid: None,
            below: None,
            strip: Vec::new(),
            #[cfg(test)]
            strip_slots: Vec::new(),
            grid_reach: Reach::default(),
            grid_room: None,
            strip_reach: Reach::default(),
            side_content: None,
            side_overflow: None,
            selected: None,
            ring: None,
            add_at: None,
            reveal: None,
            renaming: None,
            rename_field: None,
            unfocus: None,
            tab: InspectorTab::default(),
            find: String::new(),
            find_search: ItemSearch::default(),
            focus_search: false,
            focus_next: false,
            new_tag_name: String::new(),
            error: None,
            find_shown: false,
            read_only: false,
            tried: false,
            #[cfg(test)]
            strip_clip: Rect::NOTHING,
        }
    }
}

impl BankView {
    /// Re-derives the tags after a session was opened, saved or reloaded. The open tag
    /// (by position) and the picker stay where they were; the selection and the bank
    /// swaps panel (both of an item that may not be there any more) are closed.
    pub fn reload(&mut self, session: Option<&Session>) {
        let open = self.state.as_ref().map_or(0, |s| s.open);
        self.state = match session {
            Some(s) => state_of(s).map(|mut st| {
                st.open = open.min(st.tags.len().saturating_sub(1));
                st
            }),
            None => Err(NO_SESSION.into()),
        };
        self.drag = None;
        self.renaming = None;
        self.error = None;
        self.selected = None;
        self.add_at = None;
        self.reveal = None;
        self.new_swap = false;
        self.lines.reset();
        // Another file (or account): an open add dialog goes, as if dropped.
        self.add = AddDialog::default();
        self.items_note = false;
        if matches!(self.side, Side::Picker(PickFor::Icon(_)) | Side::Swaps(_)) {
            self.set_side(Side::None);
        }
    }

    /// Re-derives the tags after an undo or redo changed the file. What is kept by tag
    /// position (the open tag, the rename row, the icon picker) follows its tag by name if
    /// it moved, or closes; the selection and the bank swaps panel stay while their item is
    /// still there. Nothing ends up on another tag or item than before.
    pub(crate) fn refresh(&mut self, session: &Session) {
        let Ok(old) = std::mem::replace(&mut self.state, state_of(session)) else { return self.reload(Some(session)) };
        self.drag = None;
        self.error = None;
        let Ok(st) = &mut self.state else { return };
        // Where the tag that was at `i` is now.
        let follow = |st: &BankState, i: usize| {
            let name = &old.tags.get(i)?.name;
            match st.tags.get(i) {
                Some(t) if t.name == *name => Some(i),
                _ => st.tags.iter().position(|t| t.name == *name),
            }
        };
        st.open = follow(st, old.open).unwrap_or(old.open).min(st.tags.len().saturating_sub(1));
        let same_tag = old.open_tag().map(|t| &t.name) == st.open_tag().map(|t| &t.name);
        let item = |s: &BankState, i: usize| s.open_tag().and_then(|t| t.items.get(i)).map(|it| it.id);
        if self.selected.is_some_and(|i| !same_tag || item(st, i).is_none() || item(st, i) != item(&old, i)) {
            self.selected = None;
        }
        // A cell aimed at stays on its tag (taken by now, the pick goes on to a free one).
        if !same_tag {
            self.add_at = None;
        }
        self.reveal = None;
        self.renaming = self.renaming.take().and_then(|(i, text)| Some((follow(st, i)?, text)));
        let side = match self.side {
            Side::Swaps(id) => st.open_tag().is_some_and(|t| t.items.iter().any(|it| it.id == id)).then_some(self.side),
            Side::Picker(PickFor::Icon(i)) => follow(st, i).map(|i| Side::Picker(PickFor::Icon(i))),
            Side::Picker(PickFor::NewTag) | Side::None => Some(self.side),
        };
        self.set_side(side.unwrap_or(Side::None));
    }

    /// An undo or redo changed the swaps file the bank swaps panel edits; see
    /// [`LineEditor::undone`].
    pub(crate) fn swaps_undone(&mut self, lines_moved: bool) {
        self.lines.undone(lines_moved);
    }

    #[cfg(test)]
    pub fn state(&self) -> Result<&BankState, &str> {
        self.state.as_ref().map_err(String::as_str)
    }

    pub fn ui(&mut self, ui: &mut Ui, room: &Room, session: Option<&mut Session>, items: &mut Items) {
        // No action bar: the job strip on its own.
        let problem = |ui: &mut Ui, text: RichText| {
            session_bar::job_strip(ui, room);
            widgets::note(ui, text)
        };
        let Some(session) = session else { return problem(ui, RichText::new(NO_SESSION).color(theme::MUTED)) };
        let st = match std::mem::replace(&mut self.state, Err(String::new())) {
            Ok(s) => s,
            Err(e) => {
                problem(ui, RichText::new(&e).color(theme::DANGER));
                self.state = Err(e);
                return;
            }
        };
        let (op, open) = self.draw(ui, room, session, items, &st);
        self.state = Ok(st);
        if let (Some(i), Ok(s)) = (open, self.state.as_mut()) {
            if s.open != i {
                s.open = i;
                self.selected = None;
                self.add_at = None;
                self.error = None;
                // Keep a rename just asked for from this tag's menu.
                if self.renaming.as_ref().is_some_and(|(r, _)| *r != i) {
                    self.renaming = None;
                }
                if matches!(self.side, Side::Swaps(_)) {
                    self.set_side(Side::None);
                }
            }
        }
        if let Some(op) = op {
            self.commit(session, op, &|id| items.label(id));
        }
        if std::mem::take(&mut self.tried) {
            session.tried_read_only(FileKind::Preferences2);
        }
    }

    /// A drag, rename or new tag was asked for: read only, it is only noted. Whether it
    /// may go on.
    pub(super) fn may_edit(&mut self) -> bool {
        self.tried |= self.read_only;
        !self.read_only
    }

    /// Applies `op` to a copy of the tags and writes them to a copy of the prefs; only
    /// if both work and the file really changes is it written to the session.
    /// `label`: an item's name, for the Undo toast.
    pub(crate) fn commit(&mut self, session: &mut Session, op: Op, label: &dyn Fn(i32) -> String) {
        let Ok(cur) = &self.state else { return };
        let next = cur.clone();
        let added = matches!(op, Op::AddItem(..) | Op::AddItemAt(..));
        // A pick into the cell aimed at: the next one goes on to the free cell after it.
        let aimed = match op {
            Op::AddItemAt(_, c, r) if self.target(cur) == Some((c, r)) => Some((c, r)),
            _ => None,
        };
        // The rename row and the new tag's panel stay open (text kept) if the name is refused.
        let renamed = matches!(op, Op::Rename(..));
        let new_tag = matches!(op, Op::AddTag(..));
        if matches!(op, Op::DeleteTag(_) | Op::MoveTag(..)) {
            // Tag positions move: forget what was kept by position.
            self.renaming = None;
            if matches!(self.side, Side::Picker(PickFor::Icon(_))) {
                self.set_side(Side::None);
            }
        }
        if matches!(op, Op::DeleteTag(_)) {
            self.selected = None;
            self.add_at = None;
            if matches!(self.side, Side::Swaps(_)) {
                self.set_side(Side::None);
            }
        }
        let next = match crate::bank_state::commit(session, next, op, label) {
            Ok(next) => next,
            Err(e) => {
                // A full tag: the add dialog closes, so the reason shows (on the phone the
                // dialog is native and covers the grid).
                if e == Refusal::Full {
                    self.add = AddDialog::default();
                    self.add_at = None;
                }
                self.error = Some(e);
                return;
            }
        };
        let Some(p) = session.prefs().ok() else { return };
        // Read back, so a new tag knows the slot it was written to.
        let open = next.open;
        self.state = BankState::from_prefs(p)
            .map(|mut s| {
                s.open = open.min(s.tags.len().saturating_sub(1));
                s
            })
            .map_err(|e| e.to_string());
        self.error = None;
        if renamed {
            self.renaming = None;
        }
        if new_tag {
            self.new_tag_name.clear();
            if self.side == Side::Picker(PickFor::NewTag) {
                self.set_side(Side::None);
            }
        }
        if added {
            // The new item is appended: show it gold, and scroll to it.
            self.selected = self.state.as_ref().ok().and_then(|s| s.open_tag()).and_then(|t| t.items.len().checked_sub(1));
            self.reveal = self.selected;
        }
        if let (Some((c, r)), Ok(s)) = (aimed, &self.state) {
            self.add_at = s.next_free_after(c, r);
        }
    }

    /// Draws everything; returns the edit and the tag to open, if any.
    fn draw(&mut self, ui: &mut Ui, room: &Room, session: &mut Session, items: &mut Items, st: &BankState) -> (Option<Op>, Option<usize>) {
        let mut op = None;
        let mut open = None;
        self.read_only = session.read_only(FileKind::Preferences2).is_some();
        if std::mem::take(&mut self.focus_next) {
            self.focus_search = true;
        }
        if self.read_only {
            self.drag = None;
            self.renaming = None;
        }
        if widgets::escape_cancels_drag(ui.ctx(), self.drag.is_some()) {
            self.drag = None;
        }
        // Before the grid, so it shows the selection or the edit the keys make.
        if let Some(o) = self.keys(ui.ctx(), st) {
            op = Some(o);
        }
        if let Some(id) = self.unfocus.take() {
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        self.find_shown = room.size.expanded() && self.tab == InspectorTab::AddItems && !matches!(self.side, Side::Picker(_));
        let frame = Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::BORDER)).inner_margin(Margin::same(theme::SPACE_M as i8));
        let expanded = room.size.expanded();
        if expanded {
            // The inspector, always there, beside the grid (drawn in the central panel);
            // its Add items tab adds (no add bar, so the job strip on its own).
            session_bar::job_strip(ui, room);
        } else {
            self.add_bar(ui, room, items, st, self.read_only);
            if self.side != Side::None {
                // Beside the grid when it leaves the grid touch-sized cells, else below it.
                let panel = if room.size.bank_side_beside() {
                    egui::Panel::right("bank-side").exact_size(BANK_SIDE_W)
                } else {
                    // As tall as what it shows, within its share (its share until that is
                    // known). While typing on the phone it reaches well above the
                    // keyboard, so its fields can be scrolled into view there.
                    let h = ui.available_height();
                    let content = side_panel_height(self.side_content.unwrap_or(f32::INFINITY), h, self.lines.editing().is_some());
                    let keyboard = crate::text_input::keyboard_room(ui.ctx());
                    let size = content.max((keyboard + KEYBOARD_GAP).min(h - ABOVE_KEYBOARD_MIN));
                    egui::Panel::bottom("bank-side").exact_size(size)
                };
                let below = !room.size.bank_side_beside();
                self.side_overflow = None;
                let r = panel.frame(frame).resizable(false).show(ui, |ui| {
                    if below {
                        widgets::note_chrome(ui);
                    }
                    if let Some(o) = self.side_ui(ui, session, items, st) {
                        op = Some(o);
                    }
                    // The room it took, and the room its scroll area had spare.
                    (ui.min_rect().height(), ui.max_rect().height())
                });
                // Below the grid it is bottom chrome: the toasts keep above it.
                if below {
                    widgets::claim_bottom(ui.ctx(), r.response.rect.top());
                    // What it needs: the panel as drawn, less the room it left unused, plus
                    // what its scroll area could not show.
                    let (used, had) = r.inner;
                    let need = r.response.rect.height() - had + used + self.side_overflow.unwrap_or(0.0);
                    if self.side_content.is_none_or(|c| (c - need).abs() > 0.5) {
                        self.side_content = Some(need);
                        ui.ctx().request_repaint();
                    }
                }
            }
        }
        // The tag rail and the grid share what is left (at Expanded, beside the inspector
        // and the SPACE_L before it): the rail's slots are the grid's cells (the phone's
        // at least 40), the rest goes to the grid. On the desktop the cells are also
        // sized so the game's 10 rows fit the height under the header.
        let touch = widgets::finger_sized();
        let inspector_w = inspector_width(room.size.width);
        let width = if expanded { ui.available_width() - inspector_w - theme::SPACE_L } else { ui.available_width() };
        let height = if touch { None } else { self.grid_room };
        let step = grid::cell_step(width, height, touch);
        let side = grid::rail_side(step, touch);
        if expanded {
            // The group (rail, grid, inspector) is centred: the width it leaves is split on
            // both sides.
            let group = grid::rail_width(side) + theme::SPACE_S + grid::frame_width(step) + theme::SPACE_L + inspector_w;
            let pad = ((ui.available_width() - group) / 2.0).floor();
            if pad >= 1.0 {
                egui::Panel::left("bank-centre").frame(Frame::new().fill(theme::BG)).resizable(false).show_separator_line(false).exact_size(pad).show(ui, |_| {});
            }
        }
        egui::Panel::left("bank-tags")
            // Its rows span the rail (their hit areas too); SPACE_XS above and below.
            .frame(Frame::new().fill(theme::BAR).inner_margin(Margin::symmetric(0, theme::SPACE_XS as i8)))
            .resizable(false)
            .exact_size(grid::rail_width(side))
            .show(ui, |ui| {
                let (tapped, edit) = self.strip(ui, items, st, side);
                open = tapped;
                if edit.is_some() {
                    op = edit;
                }
            });
        egui::CentralPanel::default().frame(Frame::new().fill(theme::BG).inner_margin(Margin::same(theme::SPACE_S as i8))).show(ui, |ui| {
            if !expanded {
                if let Some(o) = self.grid_column(ui, room, items, st, step, false) {
                    op = Some(o);
                }
                return;
            }
            // [the grid's column][SPACE_L][the inspector], full height, from the left (the
            // group is centred by the space before the rail).
            let full = ui.available_rect_before_wrap();
            let left = Rect::from_min_size(full.min, vec2(grid::frame_width(step), full.height()));
            let right = Rect::from_min_size(Pos2::new(left.right() + theme::SPACE_L, full.top()), vec2(inspector_w, full.height()));
            ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
                frame.show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    if let Some(o) = self.inspector_ui(ui, session, items, st) {
                        op = Some(o);
                    }
                });
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
                // Its cells are hit, and the grid edge-scrolls, only over the column.
                ui.shrink_clip_rect(left);
                if let Some(o) = self.grid_column(ui, room, items, st, step, true) {
                    op = Some(o);
                }
            });
        });
        // Sized from last pass's room under the header: when that changed (the window
        // resized, a note shown) the pass is drawn again at once with the cells it fits.
        if !touch && self.grid_room.is_some_and(|now| height.is_none_or(|h| (now - h).abs() > 0.5)) {
            ui.ctx().request_discard("bank grid height");
            if !ui.ctx().will_discard() {
                ui.ctx().request_repaint();
            }
        }
        if let Some(o) = self.finish_drag(ui.ctx(), st) {
            op = Some(o);
        }
        if let Some(o) = self.add_dialog(ui.ctx(), items, st) {
            op = Some(o);
        }
        self.drag_overlay(ui.ctx(), items, st);
        (op, open)
    }

    /// The grid's column: the items note (with "+ Add items…" in the top bar) over the
    /// open tag's header and grid (see [`Self::grid`]).
    fn grid_column(&mut self, ui: &mut Ui, room: &Room, items: &mut Items, st: &BankState, step: f32, expanded: bool) -> Option<Op> {
        if room.top_slot.is_some() && self.items_note && items_missing(ui, items) {
            ui.add_space(theme::SPACE_XS);
        }
        self.grid(ui, items, st, step, expanded)
    }

    /// The action bar below Expanded: "+ Add items…" opens the add dialog (the native one
    /// on Android).
    /// Off while preferences2.dat is `read_only`.
    fn add_bar(&mut self, ui: &mut Ui, room: &Room, items: &mut Items, st: &BankState, read_only: bool) {
        let on_top = room.top_slot.is_some();
        widgets::action_bar(ui, room, "bank-actions", |ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                if !on_top && self.items_note && items_missing(ui, items) {
                    ui.add_space(theme::SPACE_XS);
                }
                if ui.add_enabled(st.open_tag().is_some() && !read_only, |ui: &mut egui::Ui| widgets::action_button(ui, "+ Add items\u{2026}")).clicked() {
                    if items.db.is_empty() {
                        self.items_note = true;
                    } else if let Some(t) = st.open_tag() {
                        // Not aimed: each pick goes to the first free cell.
                        self.add_at = None;
                        let (title, hint) = side::add_heading(t, st.room(), None);
                        self.add.open("bank-add", &title, &hint, crate::add_dialog::DONE);
                    }
                }
            });
        });
    }

    /// Back (or Escape): closes one step, as its own Cancel, Done or Close would. First
    /// the one open mode (the tag rename row, the "+ New bank swap" chooser or the bank
    /// swaps line editor), then a picker, then the side panel (Compact and Medium) or the
    /// selection (Expanded, where the inspector itself stays, on its tab). False if
    /// there was nothing to close.
    pub fn back(&mut self, room: &Room) -> bool {
        if self.renaming.is_some() {
            self.drop_rename();
            return true;
        }
        if std::mem::take(&mut self.new_swap) {
            self.swap_text.clear();
            return true;
        }
        if self.lines.back() {
            return true;
        }
        if matches!(self.side, Side::Picker(_)) {
            self.set_side(Side::None);
            return true;
        }
        if room.size.expanded() {
            // A clicked empty cell's aim: dropped first, the search stays.
            if self.add_at.take().is_some() {
                return true;
            }
            if self.selected.is_none() && self.side == Side::None {
                return false;
            }
            self.selected = None;
            self.set_side(Side::None);
            return true;
        }
        if self.side != Side::None {
            self.set_side(Side::None);
            return true;
        }
        false
    }

    /// Opens the rename row of tag `i`; the bank swaps line editor and the New bank swap
    /// chooser close (one mode at a time).
    pub(super) fn open_rename(&mut self, i: usize, name: &str) {
        self.renaming = Some((i, name.to_owned()));
        self.lines.back();
        self.new_swap = false;
        self.swap_text.clear();
    }

    /// Closes the rename row, if open, and its field lets go of the focus.
    pub(super) fn drop_rename(&mut self) {
        if self.renaming.take().is_some() {
            self.unfocus = self.rename_field.take();
        }
    }

    /// Shows `side` in the side panel. Leaving an item's bank swaps panel drops its
    /// "+ New bank swap" chooser and line editor with it (nothing stale for Back to close);
    /// opening or closing the New tag panel drops the error (each shows its own).
    fn set_side(&mut self, side: Side) {
        if self.side != side && matches!(self.side, Side::Swaps(_)) {
            self.new_swap = false;
            self.swap_text.clear();
            self.lines.reset();
        }
        let new_tag = Side::Picker(PickFor::NewTag);
        if self.side != side && (self.side == new_tag || side == new_tag) {
            self.error = None;
        }
        self.side = side;
    }

    /// Where a pick of item `id` goes, as the edit: the cell aimed at ([`Self::target`]),
    /// else the first free cell.
    pub(super) fn pick(&self, st: &BankState, id: i32) -> Op {
        match self.target(st) {
            Some((c, r)) => Op::AddItemAt(id, c, r),
            None => Op::AddItem(id),
        }
    }

    /// The cell the next pick goes to while one is aimed at (`add_at`): that cell, or the
    /// next free one after it if it was taken meanwhile (by a drag).
    fn target(&self, st: &BankState) -> Option<(i32, i32)> {
        let (c, r) = self.add_at?;
        let taken = st.open_tag().is_some_and(|t| crate::bank_state::placements(&t.items).contains(&(c, r)));
        if taken {
            st.next_free_after(c, r)
        } else {
            Some((c, r))
        }
    }

    /// Empty cell (`c`, `r`) was tapped: Add items aimed at it. The add dialog opens
    /// (titled by the cell), or at Expanded the inspector's search takes the focus, the cell
    /// said under it. Read only, it is only noted.
    pub(super) fn aim_add(&mut self, ctx: &egui::Context, items: &Items, st: &BankState, (c, r): (i32, i32), expanded: bool) {
        if !self.may_edit() {
            return;
        }
        let Some(t) = st.open_tag() else { return };
        if expanded {
            self.add_at = Some((c, r));
            if matches!(self.side, Side::Picker(_)) {
                self.set_side(Side::None);
            }
            self.focus_next = true;
            ctx.request_repaint();
        } else if items.db.is_empty() {
            self.items_note = true;
        } else {
            self.add_at = Some((c, r));
            let (title, hint) = side::add_heading(t, st.room(), self.add_at);
            self.add.open("bank-add", &title, &hint, crate::add_dialog::DONE);
        }
    }

    fn open_new_tag_picker(&mut self) {
        self.set_side(Side::Picker(PickFor::NewTag));
        self.new_tag_name.clear();
        self.picker.focus = true;
    }

    // ---- Test hooks -----------------------------------------------------------------

    /// The centre of grid cell (`c`, `r`) as drawn last frame.
    #[cfg(test)]
    pub(crate) fn cell_center_for_test(&self, c: i32, r: i32) -> Pos2 {
        self.grid.expect("grid drawn").cell_rect(c, r).center()
    }

    /// The grid's scroll offset (points from the top) as drawn last frame.
    #[cfg(test)]
    pub(crate) fn grid_scroll_for_test(&self) -> f32 {
        self.grid_reach.offset
    }

    /// The furthest the grid can scroll, as of last frame.
    #[cfg(test)]
    pub(crate) fn grid_max_scroll_for_test(&self) -> f32 {
        self.grid_reach.max
    }

    /// The visible part of the grid's scroll area, last frame.
    #[cfg(test)]
    pub(crate) fn grid_clip_for_test(&self) -> Rect {
        self.grid.expect("grid drawn").clip
    }

    /// The visible part of the tag strip's scroll area, last frame.
    #[cfg(test)]
    pub(crate) fn strip_clip_for_test(&self) -> Rect {
        self.strip_clip
    }

    /// The painted slot of tag `i` in the strip, last frame.
    #[cfg(test)]
    pub(crate) fn tag_slot_for_test(&self, i: usize) -> Rect {
        self.strip_slots[i]
    }

    /// The rect of grid cell (`c`, `r`) as drawn last frame.
    #[cfg(test)]
    pub(crate) fn cell_rect_for_test(&self, c: i32, r: i32) -> Rect {
        self.grid.expect("grid drawn").cell_rect(c, r)
    }

    /// Rows of the grid drawn last frame.
    #[cfg(test)]
    pub(crate) fn grid_rows_for_test(&self) -> i32 {
        self.grid.expect("grid drawn").rows
    }

    /// The grid cell under `p` as drawn last frame (where a drop would land).
    #[cfg(test)]
    pub(crate) fn cell_at_for_test(&self, p: Pos2) -> Option<(i32, i32)> {
        self.grid.expect("grid drawn").cell_at(p)
    }

    /// The open tag's items listed below the game's rows.
    #[cfg(test)]
    pub(crate) fn below_for_test(&self) -> Vec<usize> {
        self.state().expect("tags").below()
    }

    /// The centre of the `k`th item listed below the game's rows, as drawn last frame.
    #[cfg(test)]
    pub(crate) fn below_center_for_test(&self, k: usize) -> Pos2 {
        self.below.expect("list drawn").cell_rect(k as i32 % GRID_COLS, k as i32 / GRID_COLS).center()
    }

    /// The open tag's items, replaced (a synthetic tag for screenshots).
    #[cfg(test)]
    pub(crate) fn set_open_items_for_test(&mut self, items: Vec<osrs_formats::TagItem>) {
        let st = self.state.as_mut().expect("tags");
        st.tags[st.open].items = items;
    }

    #[cfg(test)]
    pub(crate) fn set_stale_for_test(&mut self) {
        self.selected = Some(0);
        self.find = "abyssal".into();
        let st = self.state.as_mut().expect("tags");
        st.open = st.tags.len() - 1;
    }

    /// (selection, open tag, find text).
    #[cfg(test)]
    pub(crate) fn stale_for_test(&self) -> (Option<usize>, usize, String) {
        (self.selected, self.state.as_ref().map_or(0, |s| s.open), self.find.clone())
    }

    #[cfg(test)]
    pub(crate) fn selected_for_test(&self) -> Option<usize> {
        self.selected
    }

    #[cfg(test)]
    pub(crate) fn swaps_open_for_test(&self) -> Option<i32> {
        match self.side {
            Side::Swaps(id) => Some(id),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scroll area moves only the way it still can: not up at the top, not down at the
    /// bottom, not at all when shown whole.
    #[test]
    fn reach_moves_only_the_way_it_can() {
        let top = Reach { offset: 0.0, max: 300.0 };
        assert!(!top.can_move(5.0) && top.can_move(-5.0));
        let bottom = Reach { offset: 300.0, max: 300.0 };
        assert!(bottom.can_move(5.0) && !bottom.can_move(-5.0));
        let whole = Reach { offset: 0.0, max: 0.0 };
        assert!(!whole.can_move(5.0) && !whole.can_move(-5.0) && !whole.can_move(0.0));
    }

    /// T23 (B11): the panel below the grid is as tall as what it shows, at least
    /// SIDE_MIN_H and at most its share of the height (more while a line is edited).
    #[test]
    fn side_panel_height_follows_content() {
        assert_eq!(side_panel_height(120.0, 800.0, false), SIDE_MIN_H, "short content: the least height");
        assert_eq!(side_panel_height(300.0, 800.0, false), 300.0, "as tall as its content");
        assert_eq!(side_panel_height(500.0, 800.0, false), 800.0 * SIDE_SHARE, "at most its share");
        assert_eq!(side_panel_height(450.0, 800.0, true), 450.0, "the line editor gets more");
        assert_eq!(side_panel_height(700.0, 800.0, true), 800.0 * 0.6);
        assert_eq!(side_panel_height(700.0, 300.0, false), SIDE_MIN_H, "a short screen: still the least height");
    }

    use crate::test_support::{session_with, PREFS};

    fn session() -> Session {
        session_with(&[(FileKind::Preferences2, PREFS)])
    }

    fn label(id: i32) -> String {
        format!("Item {id}")
    }

    #[test]
    fn edits_that_fail_or_change_nothing_leave_the_file_unmarked() {
        let mut s = session();
        let mut v = BankView::default();
        v.reload(Some(&s));
        v.commit(&mut s, Op::Place(0, 0, 2), &label); // item 0 is already there
        assert!(s.dirty().is_empty() && v.error.is_none());
        v.commit(&mut s, Op::Rename(0, "farm \u{1f331}".into()), &label);
        assert!(s.dirty().is_empty(), "unencodable name");
        assert_eq!(v.error, crate::swaps_state::unencodable_note("farm \u{1f331}").map(Refusal::Other), "the same words as Swaps");
        assert_eq!(v.state().unwrap().tags[0].name, "farming ", "view unchanged");
        v.commit(&mut s, Op::Rename(0, "farming  ".into()), &label);
        assert_eq!(s.dirty(), [FileKind::Preferences2]);
        assert!(v.error.is_none());
        assert_eq!(v.state().unwrap().tags[0].name, "farming  ");
    }

    #[test]
    fn a_new_tag_learns_its_slot_and_the_added_item_is_selected() {
        let mut s = session();
        let mut v = BankView::default();
        v.reload(Some(&s));
        v.commit(&mut s, Op::AddTag("herbs".into(), 257), &label);
        let st = v.state().unwrap();
        assert_eq!((st.open, st.tags[6].slot), (6, Some(6)), "read back from the written prefs");
        v.commit(&mut s, Op::AddItem(257), &label);
        assert_eq!(v.selected, Some(0));
        v.commit(&mut s, Op::DeleteTag(6), &label);
        assert_eq!(v.state().unwrap().tags.len(), 6);
        assert_eq!(v.selected, None);
    }

    #[test]
    fn a_refused_name_keeps_the_rename_row_and_the_new_tag_panel() {
        let mut s = session();
        let mut v = BankView::default();
        v.reload(Some(&s));
        v.renaming = Some((1, "x \u{1f331}".into()));
        v.commit(&mut s, Op::Rename(1, "x \u{1f331}".into()), &label);
        assert_eq!(v.renaming, Some((1, "x \u{1f331}".into())), "row kept with its text");
        v.commit(&mut s, Op::Rename(1, "x".into()), &label);
        assert_eq!(v.renaming, None, "closed once accepted");
        v.side = Side::Picker(PickFor::NewTag);
        v.new_tag_name = "y \u{1f331}".into();
        v.commit(&mut s, Op::AddTag("y \u{1f331}".into(), 257), &label);
        assert_eq!((v.side, v.new_tag_name.as_str()), (Side::Picker(PickFor::NewTag), "y \u{1f331}"));
        assert!(v.error.is_some());
        v.commit(&mut s, Op::AddTag("y".into(), 257), &label);
        assert_eq!((v.side, v.new_tag_name.as_str()), (Side::None, ""));
    }

    /// An error belongs to where it was made: opening or closing the New tag panel drops
    /// it, so "Type a name…" doesn't come back with the grid or the next panel.
    #[test]
    fn new_tag_panel_clears_error() {
        let s = session();
        let mut v = BankView::default();
        v.reload(Some(&s));
        v.error = Some(Refusal::Other("Not changed: grid".into()));
        v.open_new_tag_picker();
        assert_eq!(v.error, None, "opening");
        v.error = Some(Refusal::Full);
        v.set_side(Side::None);
        assert_eq!(v.error, None, "closing");
    }

    #[test]
    fn reload_clears_the_selection_and_the_swaps_panel() {
        let s = session();
        let mut v = BankView::default();
        v.reload(Some(&s));
        v.selected = Some(3);
        v.side = Side::Swaps(7409);
        v.reload(Some(&s));
        assert_eq!((v.selected, v.side), (None, Side::None));
        v.side = Side::Picker(PickFor::NewTag);
        v.reload(Some(&s));
        assert_eq!(v.side, Side::Picker(PickFor::NewTag), "the new tag's picker stays");
    }

    /// After an undo the tags are read again: the open tag (followed when it moved), the
    /// selection and the bank swaps panel stay while their item is still there.
    #[test]
    fn undo_refresh_keeps_the_open_tag_and_panel_where_they_still_are() {
        let mut s = session();
        let mut v = BankView::default();
        v.reload(Some(&s));
        v.state.as_mut().unwrap().open = 2;
        let n = v.state().unwrap().tags[2].items.len();
        let id = v.state().unwrap().tags[2].items[0].id;
        v.side = Side::Swaps(id);
        v.selected = Some(0);
        v.commit(&mut s, Op::RemoveItem(n - 1), &label);
        s.undo();
        v.refresh(&s);
        let st = v.state().unwrap();
        assert_eq!((st.open, st.tags[2].items.len()), (2, n), "read again, the same tag open");
        assert_eq!((v.side, v.selected), (Side::Swaps(id), Some(0)), "kept: the item is still there");
        // A moved tag stays open where it went back to.
        let name = st.tags[2].name.clone();
        v.commit(&mut s, Op::MoveTag(2, 0), &label);
        assert_eq!(v.state().unwrap().open, 0);
        s.undo();
        v.refresh(&s);
        let st = v.state().unwrap();
        assert_eq!(st.tags[st.open].name, name, "followed");
        // An added item undone: its panel and selection go.
        v.commit(&mut s, Op::AddItem(31999), &label);
        v.side = Side::Swaps(31999);
        assert_eq!(v.selected, Some(n));
        s.undo();
        v.refresh(&s);
        assert_eq!((v.side, v.selected), (Side::None, None));
    }

    /// What is kept by tag position (the rename row, the icon picker) or by item position
    /// (the selection) follows its tag or item through an undo, or closes: never another's.
    #[test]
    fn undo_refresh_never_points_at_another_tag() {
        let mut s = session();
        let mut v = BankView::default();
        v.reload(Some(&s));
        let names: Vec<String> = v.state().unwrap().tags.iter().map(|t| t.name.clone()).collect();
        let b = names[1].clone();
        // Tag 0 goes to the end: B is at 0 now; its rename row and icon picker open there.
        v.commit(&mut s, Op::MoveTag(0, 5), &label);
        assert_eq!(v.state().unwrap().tags[0].name, b);
        v.renaming = Some((0, b.clone()));
        v.side = Side::Picker(PickFor::Icon(0));
        s.undo();
        v.refresh(&s);
        let st = v.state().unwrap();
        let on = |i: usize| st.tags[i].name.clone();
        assert!(v.renaming.as_ref().is_none_or(|(i, _)| on(*i) == b), "rename row on {:?}", v.renaming);
        assert!(matches!(v.side, Side::None) || v.side == Side::Picker(PickFor::Icon(1)), "{:?}", v.side);
        assert_eq!(v.renaming.as_ref().map(|(i, _)| *i), Some(1), "followed to B");
        // The selection: on another item after the undo, it goes.
        v.state.as_mut().unwrap().open = 0;
        v.selected = Some(0);
        v.commit(&mut s, Op::RemoveItem(0), &label);
        v.selected = Some(0);
        s.undo();
        v.refresh(&s);
        assert_eq!(v.selected, None, "item 0 is another item again");
    }

    #[test]
    fn locked_prefs_show_the_reason() {
        let mut s = session();
        s.set_prefs_for_test(Parsed::Locked("unknown file version \"6\"".into()));
        let mut v = BankView::default();
        v.reload(Some(&s));
        assert!(v.state().unwrap_err().contains("version"));
        v.commit(&mut s, Op::RemoveItem(0), &label);
        assert!(s.dirty().is_empty());
    }

    #[test]
    fn picker_has_no_duplicate_error() {
        let mut s = session();
        let mut v = BankView::default();
        v.reload(Some(&s));
        let n = v.state().unwrap().tags[0].items.len();
        let free = v.state().unwrap().first_free_cell().unwrap();
        v.commit(&mut s, Op::AddItem(7409), &label);
        assert!(v.error.is_none(), "{:?}", v.error);
        assert_eq!(s.dirty(), [FileKind::Preferences2]);
        let items = &v.state().unwrap().tags[0].items;
        assert_eq!(items.len(), n + 1);
        let added = items.last().unwrap();
        assert_eq!((added.id, added.col, added.row), (7409, free.0, free.1), "another copy at the first free cell");
        assert_eq!(v.selected, Some(n));
    }

    #[test]
    fn item_menu_has_duplicate_between_icon_and_remove() {
        let labels: Vec<String> = item_menu("Rake").iter().map(|(_, e)| e.label()).collect();
        assert_eq!(labels, ["Bank swaps Rake", "Use as tag icon Rake", "Duplicate Rake", "Remove Rake"]);
    }

    #[test]
    fn tag_menu_names_the_tag() {
        let t = BankTag { slot: Some(0), name: "farming ".into(), icon: 1, items: vec![] };
        let labels = |i, n| tag_menu(&t, i, n).iter().map(|(_, e)| e.label()).collect::<Vec<_>>();
        assert_eq!(labels(0, 3), ["Rename farming", "Change icon farming", "Move tag down farming", "Delete farming"]);
        assert_eq!(labels(1, 3), ["Rename farming", "Change icon farming", "Move tag up farming", "Move tag down farming", "Delete farming"]);
        assert_eq!(labels(0, 1), ["Rename farming", "Change icon farming", "Delete farming"]);
    }

    #[test]
    fn used_label_counts_the_games_cells() {
        assert_eq!(grid::used_label(49), "49 / 80");
        assert_eq!(grid::used_label(80), "80 / 80");
    }

    #[test]
    fn inspector_is_30_percent_from_360_to_480() {
        assert_eq!(inspector_width(1024.0), 360.0);
        assert!((inspector_width(1400.0) - 420.0).abs() < 0.01);
        assert_eq!(inspector_width(2000.0), 480.0);
    }

    #[test]
    fn grid_maps_points_to_cells() {
        let g = Grid { origin: Pos2::new(10.0, 20.0), step: 40.0, cell: 37.0, rows: 3, clip: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 1000.0)) };
        assert_eq!(g.cell_at(Pos2::new(11.0, 21.0)), Some((0, 0)));
        assert_eq!(g.cell_at(Pos2::new(10.0 + 7.5 * 40.0, 20.0 + 2.5 * 40.0)), Some((7, 2)));
        assert_eq!(g.cell_at(Pos2::new(10.0 + 8.5 * 40.0, 21.0)), None, "past the last column");
        assert_eq!(g.cell_at(Pos2::new(11.0, 20.0 + 3.5 * 40.0)), None, "past the last row");
        assert_eq!(g.cell_rect(1, 2).min, Pos2::new(50.0, 100.0));
        assert_eq!(g.visible_rows(), 0..3);
        let scrolled = Grid { clip: Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(1000.0, 139.0)), rows: 10, ..g };
        assert_eq!(scrolled.visible_rows(), 2..3, "only row 2 (y 100 to 137) shows");
    }

    /// Only the items in view take part (their widgets exist); one scrolled away doesn't.
    #[test]
    fn only_items_in_view_are_built() {
        use crate::bank_state::GRID_COLS;
        let mut s = session();
        let mut v = BankView::default();
        v.reload(Some(&s));
        if let Ok(st) = v.state.as_mut() {
            st.open = 0;
            st.tags[0].items = (0..1000).map(|n| osrs_formats::TagItem { id: 1000 + n, col: n % GRID_COLS, row: n / GRID_COLS }).collect();
        }
        let ctx = egui::Context::default();
        crate::ui::theme::apply(&ctx);
        crate::ui::theme::install_fonts(&ctx, &crate::fonts::RsFonts::default(), crate::ui::theme::FontChoice::RuneScape);
        let db = osrs_items::ItemDb::default();
        let mut icons = crate::icons::Icons::new(&std::env::temp_dir().join("bankstander-bank-unit"), crate::icons::offline);
        let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))), ..Default::default() };
        // A widget is found in this frame's widgets or the one before's.
        for _ in 0..2 {
            let _ = ctx.run_ui(input(), |ui| {
                let mut items = Items { db: &db, icons: &mut icons, loading: false, error: None, menus: None };
                v.ui(ui, &Room::of(ui.max_rect().size()), Some(&mut s), &mut items);
            });
        }
        let built = |idx: usize| ctx.read_response(Id::new(("bank-item", 0usize, idx))).is_some();
        assert!(built(0) && built(GRID_COLS as usize), "the first rows");
        assert!(!built(999) && !built(500), "rows far below the view");
    }

    /// Frame time of the bank screen with one tag of 5000 items (run with
    /// `cargo test --release -p bankstander bench_ -- --ignored --nocapture`).
    #[test]
    #[ignore = "needs a release build to mean anything; run with --ignored --nocapture"]
    fn bench_bank_grid_5000_items() {
        use crate::bank_state::GRID_COLS;
        let mut s = session();
        let mut v = BankView::default();
        v.reload(Some(&s));
        if let Ok(st) = v.state.as_mut() {
            st.open = 0;
            st.tags[0].items = (0..5000).map(|n| osrs_formats::TagItem { id: 1000 + n, col: n % GRID_COLS, row: n / GRID_COLS }).collect();
        }
        let ctx = egui::Context::default();
        crate::ui::theme::apply(&ctx);
        crate::ui::theme::install_fonts(&ctx, &crate::fonts::RsFonts::default(), crate::ui::theme::FontChoice::RuneScape);
        let db = osrs_items::ItemDb::default();
        let mut icons = crate::icons::Icons::new(&std::env::temp_dir().join("bankstander-bench-bank"), crate::icons::offline);
        let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))), ..Default::default() };
        let mut run = |v: &mut BankView, s: &mut Session| {
            let _ = ctx.run_ui(input(), |ui| {
                let mut items = Items { db: &db, icons: &mut icons, loading: false, error: None, menus: None };
                v.ui(ui, &Room::of(ui.max_rect().size()), Some(s), &mut items);
            });
        };
        for _ in 0..3 {
            run(&mut v, &mut s);
        }
        let n = 20;
        let t = std::time::Instant::now();
        for _ in 0..n {
            run(&mut v, &mut s);
        }
        eprintln!("bank grid, 5000 items: {:.2} ms/frame", t.elapsed().as_secs_f64() * 1000.0 / n as f64);
    }
}
