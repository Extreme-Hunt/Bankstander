//! Size classes: the app measures its room once, from the safe area, and every screen
//! fits at the edges between the classes.
//!
//! Driven headless with egui_kittest (synthetic input into the app's own queue only).

use super::bank_tests::{self, centre_of, tap};
use crate::ui::theme;
use eframe::egui::accesskit::Role;
use super::layout_tests::{accounts_scenes, bank_scenes, ground_scenes, menus_scenes, open_chip, overflows, phone_harness, swaps_scenes, tags0_cell};
use super::*;
use crate::ui::layout::SizeClass;

/// 640 wide is Medium, but a 48 pt cutout on the left leaves a Compact 592.
#[test]
fn size_comes_from_the_safe_area() {
    let mut h = harness("adaptive-safe", vec2(640.0, 800.0));
    h.run_steps(2);
    assert_eq!(app(&h).room_for_test().size.class, SizeClass::Medium, "the whole window");
    h.state_mut().as_mut().unwrap().safe_area = [48.0, 0.0, 0.0, 0.0];
    h.run_steps(2);
    let size = app(&h).room_for_test().size;
    assert_eq!(size.class, SizeClass::Compact);
    assert_eq!(size.width, 592.0);
}

/// Every screen and dialog, either side of each class edge.
#[test]
fn screens_fit_at_class_edges() {
    let mut out = Vec::new();
    for size in [(599.0, 800.0), (600.0, 800.0), (1023.0, 700.0), (1024.0, 700.0)] {
        let mut h = phone_harness(&format!("adaptive-fit-{}x{}", size.0, size.1), size);
        accounts_scenes(&mut h, &mut out);
        menus_scenes(&mut h, &mut out);
        swaps_scenes(&mut h, &mut out);
        bank_scenes(&mut h, &mut out);
        ground_scenes(&mut h, &mut out);
    }
    assert!(out.is_empty(), "{} overflows:\n{}", out.len(), out.join("\n"));
}

/// The bank's side panel (340 wide) sits beside the grid only where the grid's eight
/// columns keep touch-sized cells beside it (from 720); below, on the narrowest Medium
/// widths too, it stays below the grid (with it beside, cells were 19 pt at 600 and 24 at
/// 640, under the 28 pt minimum).
#[test]
fn bank_side_panel_beside_the_grid_only_with_room() {
    for (size, beside) in [((600.0, 800.0), false), ((640.0, 900.0), false), ((719.0, 800.0), false), ((720.0, 800.0), true), ((915.0, 412.0), true)] {
        let mut h = phone_harness(&format!("adaptive-bank-{}x{}", size.0, size.1), size);
        let tab = points(&h, h.get_by_label("Bank").rect());
        click(&h, tab.center(), PointerButton::Primary);
        h.run_steps(3);
        let (c, r) = tags0_cell(&h);
        let at = app(&h).bank.cell_center_for_test(c, r);
        tap(&mut h, at, PointerButton::Primary);
        h.remove_cursor();
        h.run_steps(3);
        assert!(app(&h).bank.swaps_open_for_test().is_some(), "{size:?}: the swaps panel is open");
        let close = points(&h, h.get_by_label("Close").rect());
        let last = app(&h).bank.cell_rect_for_test(crate::bank_state::GRID_COLS - 1, 0);
        if beside {
            assert!(last.right() < close.left() && close.top() < size.1 / 4.0, "{size:?}: the panel is beside the grid: last column {last:?}, Close {close:?}");
        } else {
            assert!(close.top() > last.bottom() && close.top() > size.1 / 3.0, "{size:?}: the panel is below the grid: last column {last:?}, Close {close:?}");
        }
        let min = crate::ui::widgets::min_touch();
        assert!(last.width() >= min, "{size:?}: cells of {:.0} pt, under {min}", last.width());
        let out = overflows(&h, "bank swaps panel");
        assert!(out.is_empty(), "{} overflows:\n{}", out.len(), out.join("\n"));
    }
}

/// The desktop window never gets narrower than the smallest phone (360) nor lower than
/// the `short` edge (480).
#[cfg(not(target_os = "android"))]
#[test]
fn window_has_a_minimum_size() {
    assert_eq!(crate::native_options().viewport.min_inner_size, Some(vec2(360.0, 480.0)));
}

// ---- The bank at Expanded: tags | grid | inspector ----------------------------------

const DESKTOP: (f32, f32) = (1280.0, 800.0);
const RANARR_SEED: i32 = 5295;
const MAGIC_SECATEURS: i32 = 7409;

/// The bank at `size`, with the small item list.
fn bank_at(tag: &str, size: (f32, f32)) -> AppHarness {
    let mut h = bank_tests::bank_harness(tag, vec2(size.0, size.1));
    bank_tests::to_bank(&mut h);
    h
}

/// The inspector's left edge: its first sub-tab's.
pub(super) fn inspector_left(h: &AppHarness) -> f32 {
    points(h, h.get_by_label("Add items").rect()).left() - theme::SPACE_M - 1.0
}

/// The widget labelled `label` in the inspector (the grid may show the same name).
fn in_inspector<'n>(h: &'n AppHarness, label: &'n str) -> egui_kittest::Node<'n> {
    let left = inspector_left(h);
    h.get_all_by_label(label).find(|n| points(h, n.rect()).left() >= left).unwrap_or_else(|| panic!("no {label:?} in the inspector"))
}

fn toggled(n: &egui_kittest::Node<'_>) -> bool {
    n.accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
}

/// Is the inspector's sub-tab `label` the shown one? (The swaps panel's head repeats
/// "Bank swaps", as a label.)
fn tab_shown(h: &AppHarness, label: &str) -> bool {
    h.get_all_by_label(label).find(|n| n.accesskit_node().toggled().is_some()).is_some_and(|n| toggled(&n))
}

/// Types `text` into the inspector's "Search items to add".
fn inspector_search(h: &mut AppHarness, text: &str) {
    let left = inspector_left(h);
    let field = h
        .get_all_by_role(Role::TextInput)
        .map(|n| points(h, n.rect()))
        .find(|r| r.left() >= left)
        .expect("the inspector's search field");
    bank_tests::retype(h, field.center(), text);
    h.run_steps(2);
}

#[test]
fn expanded_bank_has_three_panes() {
    let h = bank_at("adaptive-bank-panes", DESKTOP);
    for tab in ["Add items", "Bank swaps"] {
        assert!(h.query_by_label(tab).is_some(), "the {tab:?} tab");
    }
    assert!(h.query_by_label("+ Add items\u{2026}").is_none(), "no add bar at Expanded");
    let strip = points(&h, h.get_all_by_label("farming").next().unwrap().rect());
    let first = app(&h).bank.cell_rect_for_test(0, 0);
    let last = app(&h).bank.cell_rect_for_test(crate::bank_state::GRID_COLS - 1, 0);
    let inspector = inspector_left(&h);
    assert!(strip.right() <= first.left(), "tags then grid: {strip:?} {first:?}");
    assert!(last.right() <= inspector, "grid then inspector: {last:?} {inspector}");
    let out = overflows(&h, "expanded bank");
    assert!(out.is_empty(), "{} overflows:\n{}", out.len(), out.join("\n"));
}

#[test]
fn inspector_adds_without_a_modal() {
    let mut h = bank_at("adaptive-bank-inspector-add", DESKTOP);
    let before = bank_tests::tags(&h)[0].items.len();
    inspector_search(&mut h, "ranarr");
    assert!(!toggled(&in_inspector(&h, "Ranarr seed")), "not in the tag yet");
    let at = points(&h, in_inspector(&h, "Ranarr seed").rect()).center();
    bank_tests::tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    let items = &bank_tests::tags(&h)[0].items;
    assert_eq!(items.len(), before + 1);
    assert_eq!(items.last().unwrap().id, RANARR_SEED);
    // Last frame's modal layer (`modal_this_frame` is always false between steps).
    assert!(h.ctx.memory(|m| m.top_modal_layer().is_none()), "no modal");
    assert!(toggled(&in_inspector(&h, "Ranarr seed")), "✓: in the open tag now");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
    assert!(app(&h).ws.as_ref().unwrap().session.can_undo(), "the same undoable path");
}

#[test]
fn drag_from_inspector_places_item_at_cell() {
    drag_from_inspector_to_cell("adaptive-bank-inspector-drag", DESKTOP);
}

/// A row of the inspector dragged onto (4, 0) of the farming tag is added there, at
/// `size`.
pub(super) fn drag_from_inspector_to_cell(tag: &str, size: (f32, f32)) {
    let mut h = bank_at(tag, size);
    let tag = bank_tests::tags(&h)[0].clone();
    let cells = crate::bank_state::placements(&tag.items);
    // (4, 0): the farming tag's first filled cell in row 0 ((3, 0) is free).
    let occupant = cells.iter().position(|&c| c == (4, 0)).expect("(4, 0) holds an item");
    let free = app(&h).bank.state().unwrap().first_free_cell().unwrap();
    inspector_search(&mut h, "ranarr");
    let from = points(&h, in_inspector(&h, "Ranarr weed").rect()).center();
    let to = app(&h).bank.cell_center_for_test(4, 0);
    bank_tests::drag(&mut h, from, to);
    let items = &bank_tests::tags(&h)[0].items;
    let cells = crate::bank_state::placements(items);
    let added = items.len() - 1;
    assert_eq!((items[added].id, cells[added]), (257, (4, 0)), "dropped at the cell");
    assert_eq!(cells[occupant], free, "the former occupant went to the first free cell");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
    assert!(h.query_by_label("Undo Added \"Ranarr weed\"").is_some(), "said, with its Undo");
}

/// A row dropped anywhere but on a cell adds nothing.
#[test]
fn drag_from_inspector_dropped_off_the_grid_adds_nothing() {
    let mut h = bank_at("adaptive-bank-inspector-drag-off", DESKTOP);
    let before = bank_tests::tags(&h);
    inspector_search(&mut h, "ranarr");
    let from = points(&h, in_inspector(&h, "Ranarr weed").rect()).center();
    bank_tests::drag(&mut h, from, from + vec2(0.0, 200.0));
    assert!(bank_tests::tags(&h) == before, "nothing added");
    assert!(dirty(&h).is_empty());
}

/// A touch held on an inspector row (armed to drag) and let go without moving adds
/// nothing; a quick tap adds.
#[test]
fn held_inspector_row_released_in_place_adds_nothing() {
    let mut h = bank_at("adaptive-bank-inspector-hold", DESKTOP);
    let n = bank_tests::tags(&h)[0].items.len();
    inspector_search(&mut h, "ranarr");
    let at = points(&h, in_inspector(&h, "Ranarr seed").rect()).center();
    finger(&h, TouchPhase::Start, at);
    h.run_steps(3); // 0.3 s: past the hold that arms a drag
    finger(&h, TouchPhase::End, at);
    h.run_steps(2);
    assert_eq!(bank_tests::tags(&h)[0].items.len(), n, "a hold is not a tap");
    assert!(dirty(&h).is_empty());
    finger(&h, TouchPhase::Start, at);
    h.run_steps(1);
    finger(&h, TouchPhase::End, at);
    h.run_steps(2);
    assert_eq!(bank_tests::tags(&h)[0].items.len(), n + 1, "a tap adds");
}

/// Leaving the Bank swaps tab closes its line editor: Back then clears the selection at
/// once (nothing hidden swallows it).
#[test]
fn leaving_the_bank_swaps_tab_closes_its_editor() {
    use super::accounts_tests::back;
    let mut h = bank_tests::secateurs_panel_at("adaptive-bank-leave-tab", vec2(DESKTOP.0, DESKTOP.1), &["Magic secateurs,Withdraw-1"]);
    bank_tests::tap_on(&mut h, "Edit Magic secateurs", PointerButton::Primary);
    h.run_steps(2);
    assert!(bank_tests::has_button(&h, "Done"), "the line editor is open");
    let at = centre_of(&h, "Add items");
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert!(tab_shown(&h, "Add items"));
    back(&mut h);
    assert_eq!(app(&h).bank.selected_for_test(), None, "one Back cleared the selection");
    assert_eq!(app(&h).bank.swaps_open_for_test(), None);
}

#[test]
fn tapping_an_item_shows_its_bank_swaps() {
    let mut h = bank_at("adaptive-bank-tap-swaps", DESKTOP);
    assert!(tab_shown(&h, "Add items"), "Add items first");
    assert!(h.query_by_label("Click an item to see its bank swaps.").is_none());
    let at = app(&h).bank.cell_center_for_test(0, 2);
    bank_tests::tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert!(tab_shown(&h, "Bank swaps"), "the Bank swaps tab");
    assert!(h.query_by_label("+ New bank swap").is_some());
    assert!(h.query_by_label("Close").is_none(), "the inspector has no Close");
    assert_eq!(app(&h).bank.swaps_open_for_test(), Some(MAGIC_SECATEURS));
}

#[test]
fn bank_swaps_tab_without_an_item_says_what_to_do() {
    let mut h = bank_at("adaptive-bank-swaps-empty", DESKTOP);
    let at = centre_of(&h, "Bank swaps");
    bank_tests::tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label("Click an item to see its bank swaps.").is_some());
}

#[test]
fn cells_have_name_tooltips() {
    let mut h = bank_at("adaptive-bank-tooltip", DESKTOP);
    h.hover_at(app(&h).bank.cell_center_for_test(0, 2));
    h.run_steps(10);
    assert!(!bank_tests::painted(&h, "Magic secateurs").is_empty(), "the name in a tooltip");
}

/// A tag name too long for the grid's header is cut, leaving room for the item count
/// beside it, and hovering it shows the whole name.
#[test]
fn a_cut_tag_name_keeps_the_count_and_has_its_tooltip() {
    let long = "Herblore secondaries and the potions that go with them";
    let mut h = bank_at("adaptive-bank-long-tag", (412.0, 915.0));
    let open = bank_tests::tags(&h)[app(&h).bank.state().unwrap().open].clone();
    let at = bank_tests::tag_centre(&h, open.name.trim_end());
    tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label(&format!("Rename {}", open.name.trim_end())).click();
    h.run_steps(2);
    let field = points(&h, h.get_by_role(Role::TextInput).rect()).center();
    bank_tests::retype(&mut h, field, long);
    bank_tests::tap_on(&mut h, "Rename", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(bank_tests::tags(&h)[app(&h).bank.state().unwrap().open].name, long);
    let count = format!("{} / 80", open.items.len());
    let counts = painted_rects(&h, &count);
    assert_eq!(counts.len(), 1, "the count {count:?} is painted once");
    assert!(counts[0].right() <= 412.0 + 0.5, "the count {:?} is on screen", counts[0]);
    let name = points(&h, h.get_by_role_and_label(Role::Label, long).rect());
    assert!(name.right() <= counts[0].left(), "the name {name:?} ends before the count {:?}", counts[0]);
    h.hover_at(name.center());
    h.run_steps(10);
    assert!(!bank_tests::painted(&h, long).is_empty(), "the whole name in a tooltip");
}

/// Rename, the bank swaps line editor and the New bank swap chooser are one at a time;
/// Back closes it, then the panel (phone) or the selection (Expanded, whose inspector
/// stays), then goes to Accounts.
#[test]
fn back_closes_one_bank_mode_at_a_time() {
    use super::accounts_tests::back;
    for size in [(412.0, 915.0), DESKTOP] {
        let mut h = bank_tests::secateurs_panel_at(&format!("adaptive-bank-back-{}", size.0), vec2(size.0, size.1), &["Magic secateurs,Withdraw-1"]);
        let at = centre_of(&h, "Edit Magic secateurs");
        bank_tests::tap(&mut h, at, PointerButton::Primary);
        h.run_steps(2);
        assert!(bank_tests::has_button(&h, "Done"), "{size:?}: the line editor is open");
        let at = bank_tests::tag_centre(&h, "farming");
        bank_tests::tap(&mut h, at, PointerButton::Secondary);
        h.run_steps(2);
        h.get_by_label("Rename farming").click();
        h.run_steps(2);
        assert!(bank_tests::has_button(&h, "Rename"), "{size:?}: renaming");
        assert!(!bank_tests::has_button(&h, "Done"), "{size:?}: the line editor closed");
        let field = h.get_all_by_role(Role::TextInput).find(|n| n.value().is_some_and(|v| v.trim_end() == "farming")).expect("the rename field");
        let at = points(&h, field.rect()).center();
        bank_tests::tap(&mut h, at, PointerButton::Primary);
        h.run_steps(2);
        assert!(h.ctx.text_edit_focused(), "{size:?}: typing in the rename field");
        back(&mut h);
        assert!(!bank_tests::has_button(&h, "Rename"), "{size:?}: Back closed the rename");
        assert!(!h.ctx.text_edit_focused(), "{size:?}: its field let go");
        assert_eq!(app(&h).bank.swaps_open_for_test(), Some(MAGIC_SECATEURS), "{size:?}: and only that");
        back(&mut h);
        assert_eq!(app(&h).bank.swaps_open_for_test(), None, "{size:?}: then the panel or selection");
        assert_eq!(app(&h).bank.selected_for_test(), if size == DESKTOP { None } else { Some(0) }, "{size:?}");
        if size == DESKTOP {
            assert!(h.query_by_label("Click an item to see its bank swaps.").is_some(), "the inspector stays");
        }
        assert_eq!(app(&h).screen, Screen::Bank);
        back(&mut h);
        assert_eq!(app(&h).screen, Screen::Accounts, "{size:?}");
    }
}

/// Opening the chooser closes the line editor and the rename; opening the line editor
/// closes the chooser and the rename (its field lets go of the keyboard).
#[test]
fn bank_modes_close_each_other() {
    let mut h = bank_tests::secateurs_panel_at("adaptive-bank-modes", vec2(DESKTOP.0, DESKTOP.1), &["Magic secateurs,Withdraw-1"]);
    let chooser = "Click the option that should come first:";
    let at = bank_tests::tag_centre(&h, "farming");
    bank_tests::tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label("Rename farming").click();
    h.run_steps(2);
    let field = h.get_all_by_role(Role::TextInput).find(|n| n.value().is_some_and(|v| v.trim_end() == "farming")).expect("the rename field");
    let at = points(&h, field.rect()).center();
    bank_tests::tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    bank_tests::tap_on(&mut h, "Edit Magic secateurs", PointerButton::Primary);
    h.run_steps(2);
    assert!(bank_tests::has_button(&h, "Done") && !bank_tests::has_button(&h, "Rename"), "the editor replaced the rename");
    assert!(!h.ctx.text_edit_focused());
    bank_tests::tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label(chooser).is_some() && !bank_tests::has_button(&h, "Done"), "the chooser replaced the editor");
    bank_tests::tap_on(&mut h, "Edit Magic secateurs", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label(chooser).is_none() && bank_tests::has_button(&h, "Done"), "the editor replaced the chooser");
}

#[test]
fn resizing_keeps_the_selected_item() {
    let mut h = bank_at("adaptive-bank-resize", DESKTOP);
    let at = app(&h).bank.cell_center_for_test(0, 2);
    bank_tests::tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    let selected = app(&h).bank.selected_for_test();
    assert!(selected.is_some());
    h.set_size(vec2(412.0, 915.0));
    h.run_steps(3);
    assert_eq!(app(&h).bank.selected_for_test(), selected, "the same item");
    assert_eq!(app(&h).bank.swaps_open_for_test(), Some(MAGIC_SECATEURS));
    let close = points(&h, h.get_by_label("Close").rect());
    let last = app(&h).bank.cell_rect_for_test(crate::bank_state::GRID_COLS - 1, 0);
    assert!(close.top() > last.bottom(), "its panel at the bottom: {close:?} {last:?}");
    assert!(h.query_by_label("+ Add items\u{2026}").is_some(), "the phone's add bar");
}

#[test]
fn ctrl_f_on_expanded_bank_focuses_the_inspector_search() {
    let mut h = bank_at("adaptive-bank-ctrl-f", DESKTOP);
    let at = app(&h).bank.cell_center_for_test(0, 2);
    bank_tests::tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert!(tab_shown(&h, "Bank swaps"));
    ctrl(&mut h, egui::Key::F);
    assert!(tab_shown(&h, "Add items"), "switched to Add items");
    assert!(h.ctx.text_edit_focused(), "its field has the focus");
    h.event(egui::Event::Text("ranarr".into()));
    h.run_steps(2);
    assert!(in_inspector(&h, "Ranarr seed").rect().width() > 0.0, "typed into it");
}

/// Ctrl+F at Expanded on the bank with no inspector drawn (no account open) is not kept
/// for a later visit, as on Swaps and Ground items.
#[test]
fn bank_ctrl_f_is_not_kept_for_a_later_visit() {
    let mut h = bank_at("adaptive-bank-ctrl-f", DESKTOP);
    let focused = |h: &AppHarness| h.query_all_by_role(Role::TextInput).any(|n| n.accesskit_node().is_focused());
    let ws = h.state_mut().as_mut().unwrap().ws.take();
    h.run_steps(2);
    ctrl(&mut h, egui::Key::F);
    ctrl(&mut h, egui::Key::Num1);
    h.state_mut().as_mut().unwrap().ws = ws;
    ctrl(&mut h, egui::Key::Num3);
    assert_eq!(app(&h).screen, Screen::Bank);
    assert!(!focused(&h), "the old Ctrl+F doesn't land on the next visit");
    ctrl(&mut h, egui::Key::F);
    assert!(focused(&h), "a new one does");
}

// ---- Swaps: page, pane and dense list ------------------------------------------------

use super::swaps_tests::{is_line, is_row_of, swaps_harness};

/// The swaps screen at `size` (no game menus).
fn swaps_at(tag: &str, size: (f32, f32)) -> AppHarness {
    swaps_harness(tag, vec2(size.0, size.1), None)
}

/// The first Battlestaff line (its deposit line, 7 options).
fn battlestaff(h: &AppHarness) -> usize {
    swaps(h).lines.iter().position(|l| l.name == "Battlestaff").unwrap()
}

/// The rects (points) of every line: the ✎ buttons (`Edit …`) of the chip rows, the
/// dense rows at Expanded.
fn edit_rects(h: &AppHarness) -> Vec<Rect> {
    h.query_all_by(|n| n.label().is_some_and(|l| is_line(&l))).map(|n| points(h, n.rect())).collect()
}

/// Taps the first dense row of line `name` (read out as "{name}, {context}: …").
fn tap_row(h: &mut AppHarness, name: &str) {
    let at = points(h, h.query_all_by(|n| n.label().is_some_and(|l| is_row_of(&l, name))).next().unwrap_or_else(|| panic!("no row {name:?}")).rect()).center();
    tap(h, at, PointerButton::Primary);
    h.run_steps(2);
}

/// Taps the first widget labelled `label`; "Edit {name}" is also line `name`'s dense row.
fn tap_first(h: &mut AppHarness, label: &str) {
    let row = |l: &str| label.strip_prefix("Edit ").is_some_and(|name| is_row_of(l, name));
    let n = h.query_all_by_label(label).next().or_else(|| h.query_all_by(|n| n.label().is_some_and(|l| row(&l))).next());
    let at = points(h, n.unwrap_or_else(|| panic!("no {label:?}")).rect()).center();
    tap(h, at, PointerButton::Primary);
    h.run_steps(2);
}

fn editing(h: &AppHarness) -> Option<usize> {
    app(h).swaps_view.editing_for_test()
}

/// Below the pane width a line's editor replaces the list as a page: ← and the name on
/// top, "Done" in the action bar.
fn edit_opens_a_page(tag: &str, size: (f32, f32)) {
    let mut h = swaps_at(tag, size);
    let i = battlestaff(&h);
    tap_first(&mut h, "Edit Battlestaff");
    assert_eq!(editing(&h), Some(i), "{size:?}");
    assert!(edit_rects(&h).is_empty(), "{size:?}: no other line is on screen");
    assert!(bank_tests::has_button(&h, "Back to swaps") && bank_tests::has_button(&h, "Done"), "{size:?}");
    assert!(h.query_by_label("Back to the game's order Deposit-All").is_some(), "{size:?}: its option rows");
    let done = h.get_all_by_role_and_label(Role::Button, "Done").count();
    assert_eq!(done, 1, "{size:?}: one Done, in the action bar");
    bank_tests::tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(editing(&h), None, "{size:?}");
    assert!(edit_rects(&h).len() > 1, "{size:?}: the list is back");
    let out = overflows(&h, "swaps after the page");
    assert!(out.is_empty(), "{}", out.join("\n"));
}

#[test]
fn compact_edit_opens_a_page() {
    edit_opens_a_page("adaptive-swaps-page-compact", (412.0, 915.0));
}

#[test]
fn medium_below_840_uses_the_page() {
    edit_opens_a_page("adaptive-swaps-page-medium", (700.0, 800.0));
}

#[test]
fn medium_from_840_edits_in_a_right_pane() {
    let mut h = swaps_at("adaptive-swaps-medium-pane", (1000.0, 720.0));
    tap_first(&mut h, "Edit Battlestaff");
    assert_eq!(editing(&h), Some(battlestaff(&h)));
    let list = app(&h).swaps_view.list_rect_for_test();
    let row = points(&h, h.get_by_label("Back to the game's order Deposit-All").rect());
    assert!(row.left() >= list.right(), "the editor {row:?} is right of the list {list:?}");
    assert!(edit_rects(&h).len() > 1, "the other lines stay");
    assert!(h.query_by_label("Back to swaps").is_none(), "no page");
    let out = overflows(&h, "swaps pane");
    assert!(out.is_empty(), "{}", out.join("\n"));
}

#[test]
fn expanded_has_list_and_editor_panes() {
    let mut h = swaps_at("adaptive-swaps-expanded", DESKTOP);
    assert!(h.query_by_label("Pick a line, or start a new one.").is_some());
    let rows = edit_rects(&h);
    assert!(rows.len() > 5, "dense rows");
    let max = crate::ui::widgets::row_min() + 1.0;
    for r in &rows {
        assert!(r.height() <= max, "a dense row is {r:?}, over {max}");
    }
    let pane = app(&h).swaps_view.list_pane_for_test();
    let name = swaps(&h).lines[2].name.clone();
    tap_row(&mut h, &name);
    assert_eq!(editing(&h), Some(2));
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(2));
    let more = points(&h, h.get_by_label(&format!("More for {name}")).rect());
    assert!(more.left() >= pane.right(), "the editor {more:?} is right of the list {pane:?}");
    assert!(h.query_by_label("Pick a line, or start a new one.").is_none());
    let out = overflows(&h, "expanded swaps");
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// A wide desktop window (2560 pt): the editor pane stops at `READABLE_W`, left-aligned
/// beside the list, and its ⋯ and Done sit at the cap's right edge next to the options,
/// not at the window's.
#[test]
fn expanded_editor_pane_is_capped_beside_the_list() {
    use crate::ui::layout::READABLE_W;
    let mut h = swaps_at("adaptive-swaps-pane-cap", (2560.0, 1440.0));
    let name = swaps(&h).lines[2].name.clone();
    tap_row(&mut h, &name);
    assert_eq!(editing(&h), Some(2));
    let list = app(&h).swaps_view.list_pane_for_test();
    let pane = app(&h).swaps_view.pane_rect_for_test().expect("the pane");
    assert!(pane.width() <= READABLE_W + 0.5, "capped: {pane:?}");
    assert!(pane.left() >= list.right() && pane.left() - list.right() <= theme::SPACE_M + 1.0, "left-aligned beside the list: {pane:?} {list:?}");
    let done = points(&h, h.get_by_role_and_label(Role::Button, "Done").rect());
    let more = points(&h, h.get_by_label(&format!("More for {name}")).rect());
    assert!(done.right() <= pane.right() + 0.5 && done.right() >= pane.right() - theme::SPACE_M, "Done at the cap's edge: {done:?} in {pane:?}");
    assert!(more.right() <= done.left(), "⋯ then Done: {more:?} {done:?}");
    let removes: Vec<Rect> = h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with("Back to the game's order "))).map(|n| points(&h, n.rect())).collect();
    assert!(!removes.is_empty(), "the option rows");
    for r in removes {
        assert!(r.right() <= pane.right() + 0.5, "the option rows stay in the cap: {r:?}");
    }
    let out = overflows(&h, "capped pane");
    assert!(out.is_empty(), "{}", out.join("\n"));
}

#[test]
fn expanded_new_swap_opens_in_the_pane() {
    let mut h = swaps_harness("adaptive-swaps-expanded-new", vec2(DESKTOP.0, DESKTOP.1), Some(super::sample_menus(2778)));
    super::swaps_tests::guided_add(&mut h, "Ardougne cloak 3");
    let pane = app(&h).swaps_view.list_pane_for_test();
    let worn = points(&h, h.get_by_label("New swap: Worn").rect());
    assert!(worn.left() >= pane.right(), "New swap {worn:?} is right of the list {pane:?}");
}

fn key(h: &mut AppHarness, k: egui::Key) {
    h.key_press(k);
    h.run_steps(2);
}

#[test]
fn expanded_keys_move_select_edit_delete() {
    let mut h = swaps_at("adaptive-swaps-keys", DESKTOP);
    let before = swaps(&h);
    key(&mut h, egui::Key::ArrowDown);
    key(&mut h, egui::Key::ArrowDown);
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(1));
    key(&mut h, egui::Key::Enter);
    assert_eq!(editing(&h), Some(1), "Enter edits the selected row");
    key(&mut h, egui::Key::Delete);
    assert_eq!(swaps(&h).lines.len(), before.lines.len() - 1);
    let gone = &before.lines[1].name;
    assert!(swaps(&h).lines.iter().all(|l| l != &before.lines[1]), "that line went");
    assert!(h.query_by_label(&format!("Undo Removed \"{gone}\"")).is_some(), "said, with its Undo");
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(swaps(&h), before, "Ctrl+Z brings it back");
    // A click on a row takes no keyboard focus: the keys go on from it.
    assert_eq!(swaps(&h).lines[3].name, "Banker");
    tap_first(&mut h, "Edit Banker");
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(3));
    key(&mut h, egui::Key::ArrowDown);
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(4), "↓ after a click");
}

/// An undo that changes only the open line's options keeps its selection (and the keys
/// go on from it).
#[test]
fn undo_of_an_option_edit_keeps_the_selection() {
    let mut h = swaps_at("adaptive-swaps-undo-option", DESKTOP);
    for _ in 0..4 {
        key(&mut h, egui::Key::ArrowDown);
    }
    key(&mut h, egui::Key::Enter);
    assert_eq!(editing(&h), Some(3));
    assert_eq!(swaps(&h).lines[3].name, "Banker");
    bank_tests::tap_on(&mut h, "Hide Bank in the game's menu", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[3].options[0], "-Bank", "edited");
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(3), "selected through the edit");
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(swaps(&h).lines[3].options[0], "Bank", "undone");
    assert_eq!(editing(&h), Some(3), "the editor stays");
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(3), "and so does the selection");
    key(&mut h, egui::Key::ArrowDown);
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(4));
}

#[test]
fn keys_ignored_while_typing_in_search() {
    let mut h = swaps_at("adaptive-swaps-keys-typing", DESKTOP);
    let before = swaps(&h);
    ctrl(&mut h, egui::Key::F);
    assert!(h.ctx.text_edit_focused());
    for k in [egui::Key::ArrowDown, egui::Key::Enter, egui::Key::Delete] {
        key(&mut h, k);
    }
    assert_eq!(app(&h).swaps_view.selected_for_test(), None);
    assert_eq!(editing(&h), None);
    assert_eq!(swaps(&h), before);
}

/// The list pane's right edge, dragged with the mouse.
fn drag_edge(h: &mut AppHarness, to_x: f32) {
    let pane = app(h).swaps_view.list_pane_for_test();
    let from = egui::pos2(pane.right(), pane.center().y);
    let to = egui::pos2(to_x, from.y);
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    h.hover_at(from + (to - from) * 0.5);
    h.run_steps(1);
    h.hover_at(to);
    h.run_steps(1);
    h.drop_at(to);
    h.remove_cursor();
    h.run_steps(2);
}

#[test]
fn list_pane_is_resizable() {
    let mut h = swaps_at("adaptive-swaps-resize-pane", DESKTOP);
    let before = app(&h).swaps_view.list_pane_for_test();
    assert!((before.width() - 512.0).abs() <= 2.0, "40 % of 1280 at first: {before:?}");
    drag_edge(&mut h, before.right() + 100.0);
    let wider = app(&h).swaps_view.list_pane_for_test();
    assert!((wider.width() - before.width() - 100.0).abs() <= 3.0, "{before:?} -> {wider:?}");
    drag_edge(&mut h, 100.0);
    let narrow = app(&h).swaps_view.list_pane_for_test();
    assert!((narrow.width() - 320.0).abs() <= 2.0, "at least 320: {narrow:?}");
    // Once dragged, the width is the user's: a wider window keeps it.
    h.set_size(vec2(1600.0, 800.0));
    h.run_steps(3);
    let kept = app(&h).swaps_view.list_pane_for_test();
    assert!((kept.width() - 320.0).abs() <= 2.0, "the dragged width stays: {kept:?}");
}

/// Until its edge is dragged, the Expanded list pane follows the window: 40 % of its
/// width, at least 440 pt (the old fixed width) and at most 720, so a wide window shows
/// more of each line's options.
#[test]
fn list_pane_grows_with_the_window() {
    let width = |h: &AppHarness| app(h).swaps_view.list_pane_for_test().width();
    for (w, want) in [(1024.0, 440.0), (1280.0, 512.0), (1600.0, 640.0), (2560.0, 720.0)] {
        let h = swaps_at(&format!("adaptive-swaps-list-{w}"), (w, 800.0));
        assert!((width(&h) - want).abs() <= 2.0, "{w}: {} not {want}", width(&h));
    }
    let mut h = swaps_at("adaptive-swaps-list-follows", (1280.0, 800.0));
    for (w, want) in [(1600.0, 640.0), (1100.0, 440.0), (2100.0, 720.0)] {
        h.set_size(vec2(w, 800.0));
        h.run_steps(3);
        assert!((width(&h) - want).abs() <= 2.0, "resized to {w}: {} not {want}", width(&h));
    }
}

#[test]
fn resizing_across_classes_keeps_the_open_line() {
    let mut h = swaps_at("adaptive-swaps-resize-classes", DESKTOP);
    let i = battlestaff(&h);
    tap_first(&mut h, "Edit Battlestaff");
    assert_eq!(editing(&h), Some(i));
    h.set_size(vec2(412.0, 915.0));
    h.run_steps(3);
    assert_eq!(editing(&h), Some(i), "the same line");
    assert!(bank_tests::has_button(&h, "Back to swaps"), "as the page");
    assert!(h.query_by_label("Back to the game's order Deposit-All").is_some());
    h.set_size(vec2(1000.0, 720.0));
    h.run_steps(3);
    assert_eq!(editing(&h), Some(i));
    assert!(!bank_tests::has_button(&h, "Back to swaps") && edit_rects(&h).len() > 1, "in the pane beside the list");
    h.set_size(vec2(DESKTOP.0, DESKTOP.1));
    h.run_steps(3);
    assert_eq!(editing(&h), Some(i));
    assert!(h.query_by_label("Back to the game's order Deposit-All").is_some() && h.query_by_label("Pick a line, or start a new one.").is_none());
}

#[test]
fn page_keeps_keyboard_room() {
    // The phone's touch sizes, so the field starts low on the page.
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = swaps_at("adaptive-swaps-page-keyboard", (412.0, 915.0));
    super::swaps_tests::search(&mut h, "Battlestaff");
    let fake = crate::text_input::fake::install(&h.ctx);
    tap_first(&mut h, "Edit Battlestaff");
    bank_tests::tap_on(&mut h, "+ custom", PointerButton::Primary);
    h.run_steps(2);
    let at = points(&h, h.get_by_label("Option name").rect());
    tap(&mut h, at.center(), PointerButton::Primary);
    h.run_steps(2);
    let ppp = h.ctx.pixels_per_point();
    let keyboard_top = 915.0 - 300.0;
    fake.lock().unwrap().keyboard = (300.0 * ppp).round() as i32;
    h.run_steps(4);
    assert!(fake.lock().unwrap().calls.iter().any(|c| matches!(c, crate::text_input::fake::Call::Show(..))), "typing in place");
    let now = points(&h, h.get_by_label("Option name").rect());
    assert!(at.bottom() > keyboard_top, "the field starts under the keyboard: {at:?}");
    assert!(now.bottom() <= keyboard_top + 0.5, "scrolled above the keyboard: {now:?}, keyboard from {keyboard_top}");
}

#[test]
fn back_closes_the_page_then_the_screen() {
    use super::accounts_tests::back;
    let mut h = swaps_at("adaptive-swaps-page-back", (412.0, 915.0));
    tap_first(&mut h, "Edit Battlestaff");
    assert!(editing(&h).is_some());
    // The page is under the bottom navigation, which stays.
    let nav = h.get_by_role_and_label(Role::Button, "Swaps");
    assert!(toggled(&nav), "the navigation shows on the page, at Swaps");
    assert!(points(&h, nav.rect()).top() > 915.0 / 2.0, "at the bottom");
    back(&mut h);
    assert_eq!(editing(&h), None, "Back closed the page");
    assert_eq!(app(&h).screen, Screen::Swaps);
    assert!(edit_rects(&h).len() > 1, "the list");
    back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts);
}

#[test]
fn undo_after_delete_keeps_selection_valid() {
    let mut h = swaps_at("adaptive-swaps-undo-delete", DESKTOP);
    let n = swaps(&h).lines.len();
    // From nothing selected, ↑ selects the last row.
    key(&mut h, egui::Key::ArrowUp);
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(n - 1));
    key(&mut h, egui::Key::Enter);
    key(&mut h, egui::Key::Delete);
    assert_eq!(swaps(&h).lines.len(), n - 1);
    let sel = app(&h).swaps_view.selected_for_test();
    assert_eq!(sel, Some(n - 2), "the row above takes the selection");
    let kept = swaps(&h).lines[n - 2].clone();
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(swaps(&h).lines.len(), n);
    let f = swaps(&h);
    let sel = app(&h).swaps_view.selected_for_test().expect("a selection");
    assert!(sel < n);
    assert_eq!(f.lines[sel], kept, "still the same line");
    if let Some(e) = editing(&h) {
        assert!(e < n, "the editor is on a line that exists");
    }
    // The keys go on from there.
    key(&mut h, egui::Key::ArrowDown);
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(n - 1));
}

/// Tabs until the focused widget's label passes `want`: its rect (points).
fn tab_to(h: &mut AppHarness, want: impl Fn(&str) -> bool) -> Rect {
    for _ in 0..80 {
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
        if let Some(n) = h.query_all_by(|n| n.is_focused() && n.label().is_some_and(|l| want(&l))).next() {
            return points(h, n.rect());
        }
    }
    panic!("Tab never reached the widget");
}

/// [`tab_to`], returning the focused widget's label.
fn tab_to_label(h: &mut AppHarness, want: impl Fn(&str) -> bool) -> String {
    for _ in 0..80 {
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
        if let Some(l) = h.query_all_by(|n| n.is_focused() && n.label().is_some_and(|l| want(&l))).next().and_then(|n| n.accesskit_node().label()) {
            return l.to_string();
        }
    }
    panic!("Tab never reached the widget");
}

/// A 2 pt focus ring painted around `r` (as `widgets::focus_ring` draws one).
fn ring_around(h: &AppHarness, r: Rect) -> bool {
    fn walk(s: &egui::Shape, r: Rect, found: &mut bool) {
        match s {
            egui::Shape::Rect(x) if x.stroke.width == 2.0 && x.stroke.color == theme::FOCUS && x.rect.expand(4.0).contains_rect(r) && r.expand(4.0).contains_rect(x.rect) => *found = true,
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, r, found)),
            _ => {}
        }
    }
    let mut found = false;
    for cs in &h.output().shapes {
        walk(&cs.shape, r, &mut found);
    }
    found
}

/// Tab reaches the dense rows: the focused one has a focus ring (the keys wait while it
/// has the focus, so it must show).
#[test]
fn dense_rows_show_a_focus_ring() {
    let mut h = swaps_at("adaptive-dense-ring", DESKTOP);
    let row = tab_to(&mut h, is_line);
    assert!(ring_around(&h, row), "a focus ring around the focused row {row:?}");
}

/// The same for the inspector's Add items rows.
#[test]
fn inspector_rows_show_a_focus_ring() {
    let mut h = bank_at("adaptive-inspector-ring", DESKTOP);
    inspector_search(&mut h, "ranarr");
    let row = tab_to(&mut h, |l| l == "Ranarr seed");
    assert!(row.left() >= inspector_left(&h), "the inspector's row");
    assert!(ring_around(&h, row), "a focus ring around the focused row {row:?}");
}

/// With a line open at Expanded, ↓ and ↑ move the open line with the selection: the
/// editor shows the selected row's line, never another one.
#[test]
fn expanded_arrows_move_the_open_line_with_the_selection() {
    let mut h = swaps_at("adaptive-swaps-keys-follow", DESKTOP);
    key(&mut h, egui::Key::ArrowDown);
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(0));
    assert_eq!(editing(&h), None, "no line open: ↓ only selects");
    let name = swaps(&h).lines[2].name.clone();
    tap_row(&mut h, &name);
    assert_eq!((app(&h).swaps_view.selected_for_test(), editing(&h)), (Some(2), Some(2)));
    key(&mut h, egui::Key::ArrowDown);
    assert_eq!((app(&h).swaps_view.selected_for_test(), editing(&h)), (Some(3), Some(3)), "↓ moved both");
    let next = swaps(&h).lines[3].name.clone();
    assert!(h.query_by_label(&format!("More for {next}")).is_some(), "the editor shows {next:?}");
    key(&mut h, egui::Key::ArrowUp);
    key(&mut h, egui::Key::ArrowUp);
    assert_eq!((app(&h).swaps_view.selected_for_test(), editing(&h)), (Some(1), Some(1)), "↑ moved both");
}

/// Back at Expanded: the open line closes, then the selection goes, then the screen (as
/// on the bank).
#[test]
fn expanded_back_clears_the_selection_before_leaving() {
    use super::accounts_tests::back;
    let mut h = swaps_at("adaptive-swaps-back-selection", DESKTOP);
    let name = swaps(&h).lines[2].name.clone();
    tap_row(&mut h, &name);
    back(&mut h);
    assert_eq!(editing(&h), None, "Back closed the line");
    assert_eq!(app(&h).swaps_view.selected_for_test(), Some(2), "its row stays selected");
    back(&mut h);
    assert_eq!(app(&h).swaps_view.selected_for_test(), None, "Back cleared the selection");
    assert_eq!(app(&h).screen, Screen::Swaps);
    back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts);
}

/// A chip drag that the list stops drawing (the window grew into Expanded, which has dense
/// rows and no chips, or shrank into Compact, which has read rows) ends: nothing is left
/// following the pointer once it is let go.
#[test]
fn a_chip_drag_ends_when_the_chips_go() {
    for (tag, to_size) in [("adaptive-swaps-drag-class", DESKTOP), ("adaptive-swaps-drag-compact", (412.0, 915.0))] {
        let mut h = swaps_at(tag, (1000.0, 720.0));
        let i = super::first_line_with_options(&h, 2);
        let (_, chips) = super::line_rects(&h, i);
        let (from, to) = (chips[0].center(), chips[1].center());
        h.hover_at(from);
        h.drag_at(from);
        h.hover_at(from + vec2(12.0, 0.0));
        h.hover_at(to);
        h.run_steps(1);
        assert!(app(&h).swaps_view.dragging_for_test(), "{tag}: dragging a chip");
        h.set_size(vec2(to_size.0, to_size.1));
        h.run_steps(2);
        h.drop_at(to);
        h.remove_cursor();
        h.run_steps(2);
        assert!(!app(&h).swaps_view.dragging_for_test(), "{tag}: the drag ended");
        // The dragged option was drawn centred on the pointer, where it was let go.
        let text = swaps(&h).lines[i].options[0].clone();
        let left: Vec<Rect> = painted_rects(&h, &text).into_iter().filter(|r| r.center().distance(to) < 2.0).collect();
        assert!(left.is_empty(), "{tag}: the dragged {text:?} is still painted at {left:?}");
    }
}

// ---- Accounts and Ground at Expanded; width caps --------------------------------------

/// The last frame's painted texts reading exactly `text`, as rects (points).
pub(super) fn painted_rects(h: &AppHarness, text: &str) -> Vec<Rect> {
    fn walk(s: &egui::Shape, text: &str, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == text => out.push(t.galley.rect.translate(t.pos.to_vec2())),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, text, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &h.output().shapes {
        walk(&cs.shape, text, &mut out);
    }
    out
}

/// The phone's accounts (in memory) in a desktop window of `size`, after their first read.
fn accounts_at(tag: &str, size: (f32, f32)) -> AppHarness {
    accounts_in(harness(tag, vec2(size.0, size.1)))
}

/// [`accounts_at`] in the harness `h`.
fn accounts_in(mut h: AppHarness) -> AppHarness {
    let (fs, l) = super::accounts_tests::accounts_fs();
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    bank_tests::wait_sync_idle(&mut h);
    h
}

/// The widget labelled `label` furthest right (the details column, beside the cards).
fn rightmost(h: &AppHarness, label: &str) -> Option<Rect> {
    h.query_all_by_label(label).map(|n| points(h, n.rect())).max_by(|a, b| a.left().total_cmp(&b.left()))
}

#[test]
fn expanded_accounts_has_two_columns() {
    let mut h = accounts_at("adaptive-accounts-two", DESKTOP);
    press_label(&mut h, "Open Test Main · Personal");
    bank_tests::wait_sync_idle(&mut h);
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().push("Unsaved test".into());
    });
    super::accounts_tests::back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts);
    h.run_steps(2);
    let copy = h.get_by_role_and_label(Role::Button, "Copy settings to accounts…");
    let details = points(&h, copy.rect()).left();
    let cards: Vec<Rect> = h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with("Open "))).map(|n| points(&h, n.rect())).collect();
    assert!(cards.len() >= 2, "the cards: {cards:?}");
    for c in &cards {
        assert!(c.right() <= details, "a card {c:?} reaches into the details from {details}");
    }
    for text in ["Test Main", "Personal", "Ground items: 1"] {
        let r = rightmost(&h, text).unwrap_or_else(|| panic!("no {text:?}"));
        assert!(r.left() >= details - 1.0, "{text:?} in the details: {r:?}, details from {details}");
    }
    assert_eq!(h.query_all_by_role_and_label(Role::Button, "Test Main · Personal").count(), 1, "one button of that name: the chip");
    let out = overflows(&h, "expanded accounts");
    assert!(out.is_empty(), "{}", out.join("\n"));
}

#[test]
fn expanded_accounts_without_an_open_account() {
    let mut h = accounts_at("adaptive-accounts-none", DESKTOP);
    // Nothing open (the harness starts with a copy open, which the details name).
    h.state_mut().as_mut().unwrap().ws = None;
    h.run_steps(2);
    let note = rightmost(&h, "No account open.").expect("the details say nothing is open");
    let card = points(&h, h.get_by_label("Open Test Main · Personal").rect());
    assert!(card.right() <= note.left(), "beside the cards: {card:?} {note:?}");
}

/// The details follow the open account: "Backups…" only for one with backups, and
/// opening another account shows its details instead.
#[test]
fn expanded_accounts_details_follow_the_open_account() {
    let (fs, l) = super::accounts_tests::accounts_fs();
    fs.put(&super::accounts_tests::backup_file(&l, &AccountId::fixture(Place::U0), "2026-12-05_10-00-00Z/entryswaps.dat"), b"backup");
    let mut h = harness("adaptive-accounts-follow", vec2(DESKTOP.0, DESKTOP.1));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    bank_tests::wait_sync_idle(&mut h);
    let details = |h: &AppHarness| points(h, h.get_by_role_and_label(Role::Button, "Copy settings to accounts…").rect()).left();
    press_label(&mut h, "Open Test Main · Personal");
    bank_tests::wait_sync_idle(&mut h);
    super::accounts_tests::show(&mut h, Screen::Accounts);
    let backups = h.query_by_role_and_label(Role::Button, "Backups…").map(|n| points(&h, n.rect())).expect("Backups… for an account with backups");
    assert!(backups.left() >= details(&h) - 1.0, "in the details: {backups:?}");
    press_label(&mut h, "Open Test Alt · Work");
    bank_tests::wait_sync_idle(&mut h);
    super::accounts_tests::show(&mut h, Screen::Accounts);
    assert_eq!(app(&h).ctl.open_label(&app(&h).ws), "Test Alt · Work", "the other account is open");
    let from = details(&h);
    for text in ["Test Alt", "Work"] {
        let r = rightmost(&h, text).unwrap_or_else(|| panic!("no {text:?}"));
        assert!(r.left() >= from - 1.0, "{text:?} in the details: {r:?}, details from {from}");
    }
    assert!(rightmost(&h, "Test Main").is_none_or(|r| r.left() < from), "Test Main's details are gone");
    assert!(h.query_by_role_and_label(Role::Button, "Backups…").is_none(), "no Backups… without backups");
}

/// In the Expanded column layout a row's Remove removes it, and the snack's Undo puts it
/// back in place.
#[test]
fn expanded_ground_remove_and_undo() {
    let mut h = harness("adaptive-ground-undo", vec2(DESKTOP.0, DESKTOP.1));
    bank_tests::wait_sync_idle(&mut h);
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().truncate(10));
    super::ground_tests::to_ground(&mut h);
    let before = bank_tests::session_prefs(&h).hidden_ground_items().to_vec();
    let name = before[3].clone();
    let remove = points(&h, h.get_by_role_and_label(Role::Button, &format!("Remove {name}")).rect()).center();
    tap(&mut h, remove, PointerButton::Primary);
    h.run_steps(2);
    assert!(!bank_tests::session_prefs(&h).hidden_ground_items().contains(&name), "removed");
    let undo = h
        .query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Undo ")))
        .next()
        .map(|n| points(&h, n.rect()).center())
        .expect("the snack's Undo");
    tap(&mut h, undo, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(bank_tests::session_prefs(&h).hidden_ground_items(), before, "back in place");
    assert!(h.query_by_role_and_label(Role::Button, &format!("Remove {name}")).is_some(), "its row is back");
}

#[test]
fn ground_uses_columns_on_desktop() {
    let mut h = harness("adaptive-ground-columns", vec2(DESKTOP.0, DESKTOP.1));
    bank_tests::wait_sync_idle(&mut h);
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().truncate(10));
    super::ground_tests::to_ground(&mut h);
    let names = bank_tests::session_prefs(&h).hidden_ground_items().to_vec();
    assert_eq!(names.len(), 10);
    let mut lefts: Vec<i32> = Vec::new();
    // Each column's crosses: (the column's left, the cross's right).
    let mut crosses: Vec<(i32, i32)> = Vec::new();
    for name in &names {
        let row = h.get_all_by_label(name).find(|n| n.accesskit_node().role() == Role::Label).unwrap_or_else(|| panic!("no row {name:?}"));
        let row = points(&h, row.rect());
        lefts.push(row.left().round() as i32);
        let text = painted_rects(&h, name);
        let text = text.first().unwrap_or_else(|| panic!("{name:?} is painted"));
        let remove = points(&h, h.get_by_label(&format!("Remove {name}")).rect());
        assert!(remove.left() >= text.right() && remove.right() <= row.right() + 0.5, "{name:?}: its × {remove:?} after its name {text:?}, in its cell {row:?}");
        crosses.push((row.left().round() as i32, remove.right().round() as i32));
    }
    // A column's crosses line up at its right edge.
    for &(col, right) in &crosses {
        assert!(crosses.iter().filter(|c| c.0 == col).all(|c| c.1 == right), "one right edge per column: {crosses:?}");
    }
    lefts.sort_unstable();
    lefts.dedup();
    assert!(lefts.len() >= 2, "names in columns: lefts {lefts:?}");
    let out = overflows(&h, "ground columns");
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// Below Expanded the names are one readable column, but the list scrolls from the
/// window's edge (its scroll bar there), as Settings and Accounts do.
#[test]
fn ground_scrolls_at_the_window_edge_below_expanded() {
    use crate::ui::layout::READABLE_W;
    let size = (1000.0, 720.0);
    let mut h = harness("adaptive-ground-scroll-edge", vec2(size.0, size.1));
    bank_tests::wait_sync_idle(&mut h);
    super::ground_tests::to_ground(&mut h);
    assert_eq!(app(&h).room.size.class, SizeClass::Medium);
    // The wheel at the window's right edge, beside the column, scrolls the list.
    let first = |h: &AppHarness| {
        h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Remove ")))
            .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .and_then(|n| n.accesskit_node().label())
            .expect("rows shown")
    };
    let top = first(&h);
    h.hover_at(egui::pos2(size.0 - 4.0, size.1 / 2.0));
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -400.0), phase: egui::TouchPhase::Move, modifiers: Default::default() });
    h.run_steps(4);
    assert_ne!(first(&h), top, "the wheel at the window's edge scrolls the list");
    let removes: Vec<Rect> = h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Remove "))).map(|n| points(&h, n.rect())).collect();
    assert!(removes.len() > 5, "rows shown: {removes:?}");
    for r in &removes {
        assert!(r.right() <= size.0 / 2.0 + READABLE_W / 2.0 + 0.5, "a row's Remove {r:?} outside the readable column");
    }
}

const WIDE: (f32, f32) = (1536.0, 864.0);

#[test]
fn settings_is_capped_at_readable_width() {
    use crate::ui::layout::READABLE_W;
    let mut h = harness("adaptive-settings-cap", vec2(WIDE.0, WIDE.1));
    bank_tests::wait_sync_idle(&mut h);
    press_button(&mut h, "Settings");
    h.run_steps(2);
    assert_eq!(app(&h).screen, Screen::Settings);
    let top = egui::PanelState::load(&h.ctx, egui::Id::new("top")).unwrap().outer_rect.bottom();
    let widgets: Vec<Rect> = h
        .query_all_by(|n| n.label().is_some() && !matches!(n.role(), Role::Window | Role::GenericContainer | Role::ScrollView))
        .map(|n| points(&h, n.rect()))
        .filter(|r| r.top() >= top && r.width() > 0.0)
        .collect();
    assert!(widgets.len() > 5, "Settings' widgets: {widgets:?}");
    let left = widgets.iter().map(|r| r.left()).fold(f32::INFINITY, f32::min);
    let right = widgets.iter().map(|r| r.right()).fold(f32::NEG_INFINITY, f32::max);
    assert!(right - left <= READABLE_W + 2.0 * theme::SPACE_S, "Settings spans {left}..{right}");
    assert!(((left + right) / 2.0 - WIDE.0 / 2.0).abs() <= 2.0, "centred: {left}..{right} in {}", WIDE.0);
}

#[test]
fn action_buttons_are_capped() {
    use crate::ui::layout::ACTION_MAX_W;
    let mut h = harness("adaptive-action-cap", vec2(WIDE.0, WIDE.1));
    bank_tests::wait_sync_idle(&mut h);
    super::ground_tests::to_ground(&mut h);
    let b = points(&h, h.get_by_role_and_label(Role::Button, "+ Hide items\u{2026}").rect());
    assert!(b.width() <= ACTION_MAX_W, "{b:?}");
    assert!((b.center().x - WIDE.0 / 2.0).abs() <= 2.0, "centred in its bar: {b:?}");
}

// ---- The app chrome: bottom navigation, top bar, action slot, insets ------------------

const PHONE: (f32, f32) = (412.0, 915.0);
const LANDSCAPE: (f32, f32) = (915.0, 412.0);

/// The button named `label` (the navigation's cells are buttons; a tab is not).
fn button_rect(h: &AppHarness, label: &str) -> Rect {
    points(h, h.get_by_role_and_label(Role::Button, label).rect())
}

/// The last frame's rect of panel `id` (points).
fn panel_rect(h: &AppHarness, id: &str) -> Rect {
    egui::PanelState::load(&h.ctx, egui::Id::new(id)).unwrap_or_else(|| panic!("no panel {id:?}")).outer_rect
}

#[test]
fn compact_has_bottom_nav_below_the_action_bar() {
    let h = bank_at("adaptive-nav-bank", PHONE);
    let nav = h.get_by_role_and_label(Role::Button, "Bank");
    assert!(toggled(&nav), "the shown screen's cell is selected");
    let nav = points(&h, nav.rect());
    let add = button_rect(&h, "+ Add items\u{2026}");
    assert!(nav.top() > add.bottom(), "the navigation {nav:?} below the action bar's {add:?}");
    assert!(nav.bottom() <= PHONE.1 + 0.5, "on screen: {nav:?}");
    let min = crate::ui::widgets::min_touch() + theme::SPACE_S;
    assert!(nav.height() >= min - 0.5, "{nav:?} is at least {min} tall");
    let high: Vec<Rect> = h.query_all_by_label("Bank").map(|n| points(&h, n.rect())).filter(|r| r.top() < 120.0).collect();
    assert!(high.is_empty(), "no Bank control in the top bar: {high:?}");
    // Five cells of one width in one row.
    let cells: Vec<Rect> = ["Accounts", "Swaps", "Bank", "Ground items", "Settings"].iter().map(|l| button_rect(&h, l)).collect();
    for c in &cells {
        assert!((c.width() - cells[0].width()).abs() < 0.5 && (c.top() - cells[0].top()).abs() < 0.5, "equal cells in a row: {cells:?}");
    }
}

#[test]
fn nav_switches_screens_and_shows_ground_short() {
    let mut h = harness("adaptive-nav-ground", vec2(PHONE.0, PHONE.1));
    bank_tests::wait_sync_idle(&mut h);
    let cell = button_rect(&h, "Ground items");
    let shown = painted_rects(&h, "Ground");
    assert!(shown.iter().any(|r| cell.contains_rect(*r)), "\"Ground\" is shown in the cell {cell:?}: {shown:?}");
    assert!(painted_rects(&h, "Ground items").is_empty(), "the long name is not shown");
    press_button(&mut h, "Ground items");
    h.run_steps(2);
    assert_eq!(app(&h).screen, Screen::Ground);
    press_button(&mut h, "Settings");
    h.run_steps(2);
    assert_eq!(app(&h).screen, Screen::Settings);
    assert!(h.query_by_role_and_label(Role::Button, "Save").is_some(), "the session bar on Settings too");
    // The first section's title (painted text, not an AccessKit node), under the top bar.
    let top = painted_rects(&h, "Game folder")[0].top();
    assert!(top >= panel_rect(&h, "top").bottom() - 0.5, "Settings starts under the top bar: {top}");
}

/// Switching screens never moves the top bar, so nothing under it jumps: Settings shows
/// the session bar too, and the bar is as tall as the account chip's two lines on every
/// screen, at every size class.
#[test]
fn switching_screens_keeps_the_top_bar_still() {
    // 760 x 412: short and tight, where the action slot's room decides the wrap.
    for size in [PHONE, LANDSCAPE, (760.0, 412.0), (1000.0, 720.0), DESKTOP] {
        let mut h = harness(&format!("adaptive-still-bar-{}", size.0), vec2(size.0, size.1));
        bank_tests::wait_sync_idle(&mut h);
        let mut seen: Vec<(Screen, Rect)> = Vec::new();
        for screen in [Screen::Accounts, Screen::Swaps, Screen::Bank, Screen::Ground, Screen::Settings, Screen::Swaps] {
            h.state_mut().as_mut().unwrap().screen = screen;
            h.run_steps(3);
            // The panel's last rect stays stored while it isn't drawn: the bar must show.
            assert!(h.query_by_role_and_label(Role::Button, "Save").is_some(), "{size:?} {screen:?}: no session bar");
            seen.push((screen, panel_rect(&h, "top")));
        }
        let first = seen[0].1;
        for (screen, r) in &seen {
            assert!((r.top() - first.top()).abs() < 0.5 && (r.bottom() - first.bottom()).abs() < 0.5, "{size:?} {screen:?}: the top bar moved: {seen:?}");
        }
    }
}

#[test]
fn medium_and_expanded_keep_top_tabs() {
    for size in [(1000.0, 720.0), DESKTOP] {
        let mut h = harness(&format!("adaptive-top-tabs-{}", size.0), vec2(size.0, size.1));
        bank_tests::wait_sync_idle(&mut h);
        let tab = points(&h, h.get_by_label("Swaps").rect());
        assert!(tab.top() < 60.0, "{size:?}: the Swaps tab on top: {tab:?}");
        let save = button_rect(&h, "Save");
        assert!(save.center().y > tab.top() && save.center().y < tab.bottom(), "{size:?}: the session bar in the tabs' row: {save:?} {tab:?}");
        assert!(egui::PanelState::load(&h.ctx, egui::Id::new("nav")).is_none(), "{size:?}: no navigation");
    }
}

/// Settings is the fifth tab, the gear, in the same group as the other four: read out as
/// "Settings", selected while it shows, no separate button; and the bar still fits one row
/// on a phone in landscape.
#[test]
fn settings_is_a_tab_with_the_others() {
    for size in [LANDSCAPE, DESKTOP] {
        let mut h = harness(&format!("adaptive-settings-tab-{}", size.0), vec2(size.0, size.1));
        bank_tests::wait_sync_idle(&mut h);
        let ground = points(&h, h.get_by_label("Ground items").rect());
        let settings = h.get_by_label("Settings");
        assert_eq!(h.query_all_by_label("Settings").count(), 1, "{size:?}: one Settings control, the tab");
        assert!(settings.accesskit_node().toggled().is_some(), "{size:?}: a tab (it has a selected state)");
        let tab = points(&h, settings.rect());
        assert!((tab.top() - ground.top()).abs() < 0.5 && (tab.left() - ground.right()).abs() < 0.5, "{size:?}: right after Ground items in its row: {tab:?} {ground:?}");
        assert!(!toggled(&settings), "{size:?}: not selected on another screen");
        h.get_by_label("Settings").click();
        h.run_steps(3);
        assert_eq!(app(&h).screen, Screen::Settings, "{size:?}");
        assert!(toggled(&h.get_by_label("Settings")), "{size:?}: selected while Settings shows");
        let save = button_rect(&h, "Save");
        assert!(save.center().y > tab.top() && save.center().y < tab.bottom(), "{size:?}: one row: {save:?} {tab:?}");
    }
}

#[test]
fn short_medium_moves_the_action_into_the_top_bar() {
    let mut h = phone_harness("adaptive-short-action", LANDSCAPE);
    to_swaps(&mut h);
    let new = button_rect(&h, "+ New swap\u{2026}");
    assert!(new.top() < 60.0, "the action in the top bar: {new:?}");
    let list = app(&h).swaps_view.list_rect_for_test();
    assert!(list.bottom() >= LANDSCAPE.1 - 2.0, "nothing drawn at the bottom: the list ends at {}", list.bottom());
    let out = overflows(&h, "short swaps");
    assert!(out.is_empty(), "{}", out.join("\n"));
    assert!(h.query_by_label(crate::ui::swaps::ADD_TITLE).is_none());
    press_button(&mut h, "+ New swap\u{2026}");
    h.run_steps(2);
    assert!(h.query_by_label(crate::ui::swaps::ADD_TITLE).is_some(), "+ New swap works from the top bar: its dialog is open");
}

/// Whether `inner` lies within `outer` (half a point of rounding allowed).
fn inside(outer: Rect, inner: Rect) -> bool {
    outer.expand(0.5).contains_rect(inner)
}

/// A cutout at the left in landscape and the system bars in portrait: no navigation
/// cell, action and toast is drawn under an inset.
#[test]
fn chrome_stays_inside_the_insets() {
    for (size, area, screen) in [(LANDSCAPE, [40.0, 24.0, 0.0, 30.0], Screen::Swaps), (PHONE, [0.0, 32.0, 0.0, 48.0], Screen::Bank)] {
        let mut h = bank_tests::bank_harness(&format!("adaptive-insets-{}", size.0), vec2(size.0, size.1));
        bank_tests::wait_sync_idle(&mut h);
        let a = h.state_mut().as_mut().unwrap();
        a.safe_area = area;
        a.screen = screen;
        a.toasts.push(Toast::new("Saved".into(), ToastKind::Ok, Vec::new()));
        h.run_steps(3);
        let safe = crate::ui::insets::shrink(h.ctx.content_rect(), area);
        let action = if screen == Screen::Swaps { "+ New swap\u{2026}" } else { "+ Add items\u{2026}" };
        let mut rects = vec![(action.to_string(), button_rect(&h, action))];
        if size == PHONE {
            rects.push(("nav".into(), panel_rect(&h, "nav")));
            rects.push(("action bar".into(), panel_rect(&h, "bank-actions")));
            for l in ["Accounts", "Settings"] {
                rects.push((l.into(), button_rect(&h, l)));
            }
        }
        let toast = h.ctx.memory(|m| m.area_rect(app(&h).toasts.area_ids_for_test()[0])).expect("the toast is shown");
        rects.push(("toast".into(), toast));
        for (what, r) in rects {
            assert!(inside(safe, r), "{size:?}: {what} {r:?} outside the safe area {safe:?}");
        }
    }
}

/// The last frame's painted texts reading exactly `text`: rect (points) and font.
fn painted_fonts(h: &AppHarness, text: &str) -> Vec<(Rect, egui::FontId)> {
    fn walk(s: &egui::Shape, text: &str, out: &mut Vec<(Rect, egui::FontId)>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == text => {
                let font = t.galley.job.sections[0].format.font_id.clone();
                out.push((t.galley.rect.translate(t.pos.to_vec2()), font));
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, text, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &h.output().shapes {
        walk(&cs.shape, text, &mut out);
    }
    out
}

/// The navigation's labels are the sans at the small size, never scaled, and each fits
/// its cell on the narrowest phone.
#[test]
fn nav_labels_are_small_sans_and_fit() {
    let mut h = harness("adaptive-nav-labels", vec2(360.0, 800.0));
    bank_tests::wait_sync_idle(&mut h);
    let nav = panel_rect(&h, "nav");
    for (shown, name) in [("Accounts", "Accounts"), ("Swaps", "Swaps"), ("Bank", "Bank"), ("Ground", "Ground items"), ("⚙", "Settings")] {
        let cell = button_rect(&h, name);
        let (r, font) = painted_fonts(&h, shown).into_iter().find(|(r, _)| nav.contains_rect(*r)).unwrap_or_else(|| panic!("{shown:?} in the navigation"));
        assert_eq!(font.size, theme::SMALL_SIZE, "{shown:?}: the small size");
        assert_eq!(font.family, egui::FontFamily::Name("small".into()), "{shown:?}: the sans");
        assert!(cell.contains_rect(r), "{shown:?} {r:?} fits its cell {cell:?}");
    }
}

/// Short Medium widths: the tabs, the action and the session bar (Undo, the change count,
/// Save) all fit, nothing past the edges and nothing on top of another.
#[test]
fn short_medium_top_bar_fits() {
    // Either side of the one-row edge with the action's slot (940).
    for size in [(600.0, 400.0), (640.0, 360.0), (760.0, 400.0), (939.0, 400.0), (940.0, 400.0)] {
        let mut h = phone_harness(&format!("adaptive-short-bar-{}x{}", size.0, size.1), size);
        let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
        crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
            p.hidden_ground_items_mut().push("Second".into());
        });
        to_swaps(&mut h);
        let out = overflows(&h, "short top bar");
        assert!(out.is_empty(), "{size:?}: {}", out.join("\n"));
        let screen = h.ctx.content_rect().expand(0.5);
        let mut rects = Vec::new();
        for l in ["Accounts", "Ground items", "Settings", "+ New swap\u{2026}", "Undo", "• 2 changes", "Save"] {
            let r = button_rect(&h, l);
            assert!(screen.contains_rect(r), "{size:?}: {l:?} {r:?} on screen");
            rects.push((l, r));
        }
        for (i, (a, ra)) in rects.iter().enumerate() {
            for (b, rb) in &rects[i + 1..] {
                assert!(!ra.shrink(0.5).intersects(rb.shrink(0.5)), "{size:?}: {a:?} {ra:?} overlaps {b:?} {rb:?}");
            }
        }
    }
}

/// Compact with the system navigation bar below: the navigation's colour runs on under
/// that inset to the screen's edge (painted only: nothing to tap there).
#[test]
fn nav_colour_reaches_the_screen_edge() {
    let mut h = harness("adaptive-nav-edge", vec2(PHONE.0, PHONE.1));
    bank_tests::wait_sync_idle(&mut h);
    h.state_mut().as_mut().unwrap().safe_area = [0.0, 32.0, 0.0, 48.0];
    h.run_steps(2);
    let under = Rect::from_min_max(egui::pos2(0.0, PHONE.1 - 48.0), egui::pos2(PHONE.0, PHONE.1));
    fn walk(s: &egui::Shape, under: Rect, found: &mut bool) {
        match s {
            egui::Shape::Rect(r) if r.fill == theme::BAR && r.rect.expand(0.5).contains_rect(under) => *found = true,
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, under, found)),
            _ => {}
        }
    }
    let mut found = false;
    for cs in &h.output().shapes {
        walk(&cs.shape, under, &mut found);
    }
    assert!(found, "the bar colour under the inset {under:?}");
    let low: Vec<Rect> = h.query_all_by_role(Role::Button).map(|n| points(&h, n.rect())).filter(|r| r.bottom() > PHONE.1 - 48.0 + 0.5).collect();
    assert!(low.is_empty(), "nothing to tap under the inset: {low:?}");
}

/// The bank's side panel below the grid (Compact) is bottom chrome: a toast sits above it.
#[test]
fn toasts_sit_above_the_bank_side_panel() {
    let mut h = bank_at("adaptive-toast-side", PHONE);
    let (c, r) = tags0_cell(&h);
    let at = app(&h).bank.cell_center_for_test(c, r);
    tap(&mut h, at, PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(3);
    assert!(app(&h).bank.swaps_open_for_test().is_some(), "the swaps panel is open");
    h.state_mut().as_mut().unwrap().toasts.push(Toast::new("Saved".into(), ToastKind::Ok, Vec::new()));
    h.run_steps(2);
    let side = panel_rect(&h, "bank-side");
    let toast = h.ctx.memory(|m| m.area_rect(app(&h).toasts.area_ids_for_test()[0])).expect("the toast is shown");
    assert!(toast.bottom() <= side.top() - theme::SPACE_S + 0.5, "the toast {toast:?} above the side panel {side:?}");
}

/// A dense row's options (in the game's face) are cut with an ellipsis in the sans: the
/// RuneScape plain face has another glyph at U+2026.
#[test]
fn dense_rows_cut_options_with_a_sans_ellipsis() {
    let h = swaps_at("adaptive-dense-cut", DESKTOP);
    let game = theme::game_style().resolve(&h.ctx.global_style()).family;
    let body = egui::TextStyle::Body.resolve(&h.ctx.global_style()).family;
    let mut cut = Vec::new();
    fn walk(s: &egui::Shape, out: &mut Vec<std::sync::Arc<egui::Galley>>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.clone()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    for cs in &h.output().shapes {
        walk(&cs.shape, &mut cut);
    }
    let options: Vec<_> = cut.into_iter().filter(|g| g.job.sections.first().is_some_and(|s| s.format.font_id.family == game) && g.text().contains("Deposit-All")).collect();
    assert!(!options.is_empty(), "the dense rows' options are painted");
    // `one_row` lays a cut row out again, whole, with an ellipsis of its own: never
    // `elided`, ending in "…".
    assert!(options.iter().all(|g| !g.elided), "no row cut by egui's own ellipsis");
    let cut: Vec<_> = options.iter().filter(|g| g.text().ends_with('\u{2026}')).collect();
    assert!(!cut.is_empty(), "some options are cut at 1280 wide");
    for g in cut {
        let last = g.job.sections.last().unwrap();
        assert_eq!(last.format.font_id.family, body, "{:?}: the ellipsis in the sans", g.text());
    }
}

/// A toast with nothing to tap is just its text in the frame: no empty button row under it
/// (on the phone that row was a touch target high, and in landscape the toast took a
/// quarter of the height).
#[test]
fn a_toast_without_buttons_is_one_line_high() {
    for size in [PHONE, LANDSCAPE, DESKTOP] {
        let mut h = phone_harness(&format!("adaptive-toast-height-{}", size.0), size);
        h.state_mut().as_mut().unwrap().toasts.push(Toast::new("Saved".into(), ToastKind::Ok, Vec::new()));
        h.run_steps(3);
        let toast = h.ctx.memory(|m| m.area_rect(app(&h).toasts.area_ids_for_test()[0])).expect("the toast is shown");
        let (text, _) = painted_fonts(&h, "Saved").into_iter().find(|(r, _)| toast.contains_rect(*r)).expect("its text");
        // The frame's margins (SPACE_S above and below) and its 1 pt stroke.
        let want = text.height() + 2.0 * theme::SPACE_S + 2.0;
        assert!(toast.height() <= want + 0.5, "{size:?}: the toast is {:.1} high, its text {:.1}", toast.height(), text.height());
    }
}

// ---- Screenshots -----------------------------------------------------------------

/// Review PNGs of the adaptive layout at a phone in portrait and landscape (x2.625) and
/// two desktop windows (x1): Swaps (list; page, pane or editor), the bank (the side panel,
/// or the inspector on both tabs), Accounts, Ground, and a toast over the bottom chrome.
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn adaptive_screenshots() {
    use super::layout_tests::{screen_tab, shot_at};
    for (size, ppp) in [(PHONE, 2.625), (LANDSCAPE, 2.625), (DESKTOP, 1.0), ((1536.0, 864.0), 1.0)] {
        // With `BANKSTANDER_FONTS` set, in the RuneScape fonts (as on the phone).
        let fonts = if std::env::var_os("BANKSTANDER_FONTS").is_some() { "-rs" } else { "" };
        let name = format!("{}x{}{fonts}", size.0, size.1);
        let shot = |h: &mut AppHarness, what: &str| {
            h.remove_cursor();
            h.run_steps(2);
            super::save(h, &format!("step5-{what}-{name}.png"));
        };
        let mut h = shot_at(&format!("adaptive-shot-{name}"), size, ppp);
        shot(&mut h, "accounts");
        screen_tab(&mut h, "Swaps", Screen::Swaps);
        shot(&mut h, "swaps");
        let first = h.query_all_by(|n| n.label().is_some_and(|l| is_line(&l))).next().map(|n| points(&h, n.rect()));
        tap(&mut h, first.expect("a line").center(), PointerButton::Primary);
        h.run_steps(3);
        shot(&mut h, "swaps-line");
        h.state_mut().as_mut().unwrap().toasts.push(Toast::new("Saved swaps".into(), ToastKind::Ok, Vec::new()));
        h.run_steps(3);
        shot(&mut h, "swaps-toast");
        if app(&h).swaps_view.editing_for_test().is_some() && h.query_by_label("Back to swaps").is_some() {
            press_button(&mut h, "Back to swaps");
            h.run_steps(2);
        }
        screen_tab(&mut h, "Bank", Screen::Bank);
        bank_tests::settle_icons(&mut h);
        shot(&mut h, "bank");
        if size.0 >= crate::ui::layout::EXPANDED_MIN {
            inspector_search(&mut h, "ranarr");
            bank_tests::settle_icons(&mut h);
            shot(&mut h, "bank-inspector-add");
        }
        let (c, r) = tags0_cell(&h);
        let at = app(&h).bank.cell_center_for_test(c, r);
        tap(&mut h, at, PointerButton::Primary);
        bank_tests::settle_icons(&mut h);
        shot(&mut h, "bank-swaps");
        h.state_mut().as_mut().unwrap().toasts.push(Toast::new("Saved".into(), ToastKind::Ok, Vec::new()));
        h.run_steps(3);
        shot(&mut h, "bank-toast");
        screen_tab(&mut h, "Ground items", Screen::Ground);
        bank_tests::settle_icons(&mut h);
        shot(&mut h, "ground");
        press_button(&mut h, "Settings");
        shot(&mut h, "settings");
        // Accounts with one open (its details beside the cards at Expanded).
        let tag = format!("adaptive-shot-open-{name}");
        let b = egui_kittest::Harness::builder().with_size(vec2(size.0, size.1)).with_pixels_per_point(ppp).wgpu();
        let mut h = with_app(b, &tag);
        if !fonts.is_empty() {
            super::with_rs_fonts(&mut h);
        }
        let mut h = accounts_in(h);
        press_label(&mut h, "Open Test Main · Personal");
        bank_tests::wait_sync_idle(&mut h);
        screen_tab(&mut h, "Accounts", Screen::Accounts);
        shot(&mut h, "accounts-open");
    }
}

/// The top bar's rows in `h` (on Swaps, with an edit made): whether the tabs, the gear,
/// the action (`slot`: in the top bar) and the whole session bar (Undo, the change count,
/// Save) share one row, checking that nothing overflows or overlaps, and that in one row
/// the account chip is whole or keeps 80 pt; and the room the chip had.
fn top_bar_rows(h: &AppHarness, what: &str, slot: bool) -> (bool, f32) {
    let tab = button_rect(h, "Ground items");
    let chip = button_rect(h, &open_chip(h));
    let save = button_rect(h, "Save");
    let new = button_rect(h, "+ New swap\u{2026}");
    let screen = h.ctx.content_rect();
    assert_eq!(new.bottom() < screen.height() / 2.0, slot, "{what}: the action in the top bar");
    let same_row = |r: Rect| r.center().y > tab.top() && r.center().y < tab.bottom();
    let one_row = same_row(save) && same_row(chip);
    assert!(one_row || (!same_row(save) && !same_row(chip)), "{what}: the session bar in one place: tabs {tab:?}, chip {chip:?}, Save {save:?}");
    let gap = h.ctx.global_style().spacing.item_spacing.x;
    let room = button_rect(h, "Undo").left() - gap - chip.left();
    if one_row {
        let whole = room >= chip.width() + 0.5;
        assert!(whole || chip.width() >= crate::ui::layout::CHIP_MIN_W, "{what}: the account chip is cut to {:.0}", chip.width());
    }
    let mut rects = Vec::new();
    let chip_label = open_chip(h);
    for l in ["Accounts", "Ground items", "Settings", "+ New swap\u{2026}", &chip_label, "Undo", "• 2 changes", "Save"] {
        let r = button_rect(h, l);
        assert!(screen.expand(0.5).contains_rect(r), "{what}: {l:?} {r:?} on screen");
        rects.push((l, r));
    }
    for (i, (a, ra)) in rects.iter().enumerate() {
        for (b, rb) in &rects[i + 1..] {
            assert!(!ra.shrink(0.5).intersects(rb.shrink(0.5)), "{what}: {a:?} {ra:?} overlaps {b:?} {rb:?}");
        }
    }
    let out = overflows(h, "top bar");
    assert!(out.is_empty(), "{what}: {}", out.join("\n"));
    (one_row, room)
}

/// An edit in `h`'s session (Undo and the change count show), then Swaps.
fn with_an_edit(h: &mut AppHarness) {
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().push("Second".into());
    });
    to_swaps(h);
}

/// The one-row top bar is decided by what it holds, in the fonts in use (the RuneScape
/// ones with `BANKSTANDER_FONTS`): across the Medium widths, tall (no action in the bar)
/// and short (the action's slot in it), one row is never crowded (the chip whole or
/// keeping 80 pt, nothing overlapping), comes as soon as the chip has that room (within a
/// step and a point), and stays once it came.
#[test]
fn top_bar_one_row_edges_hold() {
    for (height, slot) in [(800.0, false), (400.0, true)] {
        let mut h = phone_harness(&format!("adaptive-one-row-{height}"), (1400.0, height));
        with_an_edit(&mut h);
        // The chip uncut (Expanded, all the room it wants).
        let whole = button_rect(&h, &open_chip(&h)).width();
        let mut first = None;
        for w in (600..=1020).step_by(10).map(|w| w as f32) {
            h.set_size(vec2(w, height));
            h.run_steps(3);
            let (one_row, room) = top_bar_rows(&h, &format!("{w}x{height}"), slot);
            match first {
                None if one_row => {
                    let least = whole.min(crate::ui::layout::CHIP_MIN_W);
                    assert!(room < least + 11.0, "{w}x{height}: one row came late, the chip has {room:.0} for {least:.0}");
                    first = Some(w);
                }
                Some(f) => assert!(one_row, "{w}x{height}: two rows again after one row from {f}"),
                None => {}
            }
        }
        assert!(first.is_some(), "{height} high: one row by 1020");
    }
}

/// The phone in landscape (915x412 at x2.625, the phone's touch sizes): the tabs, the
/// action and the session bar share one row when they fit (the chip whole or keeping 80
/// pt), giving the second row's 40-odd points of a 412 high screen back to the content.
/// With only Save in the session bar they fit; Undo and the change count are measured in
/// as they come (two rows if they no longer fit, a frame later).
#[test]
fn landscape_phone_top_bar_is_one_row_when_it_fits() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let b = egui_kittest::Harness::builder().with_size(vec2(LANDSCAPE.0, LANDSCAPE.1)).with_pixels_per_point(2.625);
    let mut h = with_app(b, "adaptive-one-row-landscape");
    super::layout_tests::phone_setup(&mut h);
    let gap = h.ctx.global_style().spacing.item_spacing.x;
    let edge = crate::ui::theme::SPACE_S;
    let row = LANDSCAPE.0 - 2.0 * edge;
    // What the row needs: the tabs and the gear, the slot, the chip (whole or 80 pt) and
    // the session bar's buttons from `first` to Save, with the gaps.
    let need = |h: &AppHarness, first: &str| {
        let chip = button_rect(h, &open_chip(h)).width().min(crate::ui::layout::CHIP_MIN_W);
        let buttons = button_rect(h, "Save").right() - button_rect(h, first).left();
        button_rect(h, "Settings").right() - edge + gap + crate::ui::layout::TOP_SLOT_W + gap + chip + gap + buttons
    };
    to_swaps(&mut h);
    let tab = button_rect(&h, "Ground items");
    let save = button_rect(&h, "Save");
    let need_save = need(&h, "Save");
    assert!(need_save <= row, "Save alone fits: needs {need_save:.0} of {row:.0}");
    assert!(save.center().y < tab.bottom(), "one row: tabs {tab:?}, Save {save:?}");
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().push("Second".into());
    });
    h.run_steps(3);
    let (one_row, _) = top_bar_rows(&h, "915x412 with an edit", true);
    let need_all = need(&h, "Undo");
    assert_eq!(one_row, need_all <= row + 0.5, "one row when it fits: needs {need_all:.0} of {row:.0}");
}

/// The pane editor's header is read left to right as it is painted: the name, ⋯, then
/// "Done" (egui's Tab order is the order the widgets are added in).
#[test]
fn pane_editor_header_tabs_in_screen_order() {
    let mut h = swaps_at("adaptive-pane-tab-order", (900.0, 800.0));
    tap_first(&mut h, "Edit Battlestaff");
    assert!(bank_tests::has_button(&h, "Done"), "the pane editor is open");
    // Whichever of the two Tab reaches first is the one painted first.
    let first = tab_to_label(&mut h, |l| l == "More for Battlestaff" || l == "Done");
    assert_eq!(first, "More for Battlestaff", "Tab reaches ⋯ before Done");
}

/// A line whose editor is open in the pane keeps its card in the list, filled and edged
/// in gold (SELECTED_FILL, GOLD), and no other card is.
#[test]
fn the_open_line_card_is_gold_edged() {
    let mut h = swaps_at("adaptive-open-card", (1000.0, 720.0));
    tap_first(&mut h, "Edit Battlestaff");
    h.remove_cursor();
    h.run_steps(2);
    // The first Battlestaff line's (the one tapped; with the filters folded another shows).
    let edit = points(&h, h.get_all_by_label("Edit Battlestaff").next().unwrap().rect()).center();
    let open: Vec<_> = super::visual_tests::rects(&h).into_iter().filter(|r| r.fill == theme::SELECTED_FILL && r.stroke.color == theme::GOLD && r.stroke.width == 1.0).collect();
    assert_eq!(open.len(), 1, "one open card: {open:?}");
    assert!(open[0].rect.contains(edit), "it is the Battlestaff card: {:?} around {edit:?}", open[0].rect);
}

/// On the desktop an option row in the editor is as before: its game-font text + 12 tall, at least
/// 28.
#[test]
fn desktop_option_row_height_is_unchanged() {
    let mut h = swaps_at("adaptive-option-row-desktop", DESKTOP);
    tap_first(&mut h, "Edit Battlestaff");
    let row = points(&h, h.get_by_label("Back to the game's order Deposit-All").rect());
    let font = theme::game_style().resolve(&h.ctx.global_style());
    let text = h.ctx.fonts_mut(|f| f.row_height(&font));
    assert!((row.height() - (text + 12.0).max(28.0)).abs() < 0.5, "{} for a {text} text", row.height());
}

// ---- Interface size (desktop zoom) ----------------------------------------------------

fn display_file(h: &AppHarness) -> String {
    app(h).saved_display_text()
}

/// Never set: 125 % on a window at least 2200 pt wide at 100 %, else 100 %; nothing is
/// saved until the user picks a size.
#[test]
fn interface_size_defaults_by_window_width() {
    for (w, want) in [(1920.0, 1.0), (2199.0, 1.0), (2200.0, 1.25), (2560.0, 1.25)] {
        let mut h = harness(&format!("zoom-default-{w}"), vec2(w, 1000.0));
        h.run_steps(3);
        assert_eq!(h.ctx.zoom_factor(), want, "{w} pt wide");
        assert_eq!(app(&h).display.settings.ui_scale, None, "{w}: never set");
        assert!(!display_file(&h).contains("ui_scale"), "{w}: nothing saved");
    }
}

/// Ctrl+= (or Ctrl++) and Ctrl+- step through 100/110/125/150/200 %, Ctrl+0 resets to 100 %;
/// egui's own zoom keys (10 % steps) don't apply on top. Each step is saved.
#[test]
fn interface_size_keys_step_and_are_saved() {
    let mut h = harness("zoom-keys", vec2(1280.0, 800.0));
    h.run_steps(2);
    for (key, want) in [
        (egui::Key::Equals, 1.1),
        (egui::Key::Equals, 1.25),
        (egui::Key::Plus, 1.5),
        (egui::Key::Equals, 2.0),
        (egui::Key::Equals, 2.0),
        (egui::Key::Minus, 1.5),
        (egui::Key::Minus, 1.25),
        (egui::Key::Minus, 1.1),
        (egui::Key::Num0, 1.0),
        (egui::Key::Minus, 1.0),
    ] {
        ctrl(&mut h, key);
        assert_eq!(h.ctx.zoom_factor(), want, "after Ctrl+{key:?}");
        let pct = (want * 100.0f32).round() as u16;
        assert_eq!(app(&h).display.settings.ui_scale, Some(pct));
        assert!(display_file(&h).contains(&format!("ui_scale={pct}\n")), "saved: {}", display_file(&h));
    }
}

/// Settings > Display > "Interface size": the five steps, the one in use selected; a
/// pick zooms the app and is saved.
#[test]
fn settings_interface_size_sets_the_zoom() {
    let mut h = harness("zoom-settings", vec2(1280.0, 800.0));
    bank_tests::wait_sync_idle(&mut h);
    press_button(&mut h, "Settings");
    h.run_steps(2);
    assert!(h.query_by_label("Interface size").is_some(), "the control's title");
    for pct in ["100%", "110%", "125%", "150%", "200%"] {
        assert!(h.query_by_label(&format!("Interface size {pct}")).is_some(), "{pct}");
    }
    assert!(toggled(&h.get_by_label("Interface size 100%")), "the size in use");
    let at = points(&h, h.get_by_label("Interface size 150%").rect()).center();
    click(&h, at, PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(h.ctx.zoom_factor(), 1.5);
    assert_eq!(app(&h).display.settings.ui_scale, Some(150));
    assert!(display_file(&h).contains("ui_scale=150\n"));
    assert!(toggled(&h.get_by_label("Interface size 150%")));
}

/// The "Interface size" steps Settings offers, by their accessible names.
fn offered_sizes(h: &AppHarness) -> Vec<String> {
    h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with("Interface size "))).filter_map(|n| n.accesskit_node().label()).collect()
}

/// `n` passes on a monitor `w` points wide at 100 % (at the system's scale), each given
/// as egui-winit gives it (see [`lagging_monitor_step`]).
fn monitor_steps(h: &mut AppHarness, w: f32, n: usize) {
    for _ in 0..n {
        lagging_monitor_step(h, w);
    }
}

/// Ctrl+`key`, then three passes on a monitor `w` points wide at 100 %.
fn ctrl_on_monitor(h: &mut AppHarness, key: egui::Key, w: f32) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, key);
    monitor_steps(h, w, 3);
}

/// Interface size offers the steps that leave the screen at least 320 pt wide
/// (`layout::ui_scales_for`): 360 pt 100/110, 412 pt up to 125, 600 pt up to 150, 800 and
/// 1280 pt all five. On the phone of the screen's width now, with no Ctrl keys to name;
/// on the desktop of the monitor's width, not the window's (a narrow window keeps them),
/// and with no monitor size known all five. A phone's pick zooms it.
#[test]
fn settings_offer_interface_size_steps_that_fit_the_screen() {
    let all = ["100%", "110%", "125%", "150%", "200%"];
    let keys = "Also Ctrl+= and Ctrl+- (Ctrl+0: 100%).";
    for (w, n) in [(360.0, 2), (412.0, 3), (600.0, 4), (800.0, 5), (1280.0, 5)] {
        let want: Vec<String> = all[..n].iter().map(|p| format!("Interface size {p}")).collect();
        {
            let _phone = crate::ui::widgets::phone_touch_for_test();
            let mut h = harness(&format!("zoom-steps-phone-{w}"), vec2(w, 1600.0));
            bank_tests::wait_sync_idle(&mut h);
            h.state_mut().as_mut().unwrap().screen = Screen::Settings;
            h.run_steps(2);
            assert_eq!(offered_sizes(&h), want, "phone {w} pt");
            assert!(h.query_by_label(crate::ui::settings::LONE_SIZE_NOTE).is_none(), "phone {w}: steps to pick");
            assert!(h.query_by_label(keys).is_none(), "phone {w}: no keys");
        }
        let mut h = harness(&format!("zoom-steps-desktop-{w}"), vec2(412.0, 1600.0));
        monitor_steps(&mut h, w, 1);
        bank_tests::wait_sync_idle(&mut h);
        h.state_mut().as_mut().unwrap().screen = Screen::Settings;
        monitor_steps(&mut h, w, 2);
        assert_eq!(offered_sizes(&h), want, "desktop, a {w} pt monitor");
        assert!(h.query_by_label(keys).is_some(), "desktop {w}: the keys");
    }
    let mut h = harness("zoom-steps-no-monitor", vec2(412.0, 1600.0));
    bank_tests::wait_sync_idle(&mut h);
    h.state_mut().as_mut().unwrap().screen = Screen::Settings;
    h.run_steps(2);
    assert_eq!(offered_sizes(&h), all.map(|p| format!("Interface size {p}")), "no monitor size: all five");

    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = harness("zoom-steps-phone-pick", vec2(412.0, 1600.0));
    bank_tests::wait_sync_idle(&mut h);
    h.state_mut().as_mut().unwrap().screen = Screen::Settings;
    h.run_steps(2);
    let at = points(&h, h.get_by_label("Interface size 125%").rect()).center();
    click(&h, at, PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(h.ctx.zoom_factor(), 1.25, "the phone zooms too");
    assert_eq!(app(&h).display.settings.ui_scale, Some(125));
}

/// A pick the screen has no room for uses the largest step offered under it, and stays
/// the pick: 150 % on a 412 pt phone is 125 % (selected in Settings), in landscape too
/// (the phone's steps follow its shorter side); on a 600 pt tablet it is 150 % again.
/// Nothing is saved meanwhile.
#[test]
fn a_size_too_big_for_the_screen_falls_back_and_is_kept() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = harness("zoom-fit-phone", vec2(412.0, 915.0));
    bank_tests::wait_sync_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.display.settings.ui_scale = Some(150);
    a.screen = Screen::Settings;
    h.run_steps(3);
    assert_eq!(h.ctx.zoom_factor(), 1.25, "portrait: 125 %");
    assert_eq!(app(&h).display.settings.ui_scale, Some(150), "the pick is kept");
    assert!(toggled(&h.get_by_label("Interface size 125%")), "the size in use");
    // The window's points are at the zoom in use (see `desktop_at`).
    h.set_size(vec2(915.0 / 1.25, 412.0 / 1.25));
    h.run_steps(3);
    assert_eq!(h.ctx.zoom_factor(), 1.25, "landscape: the same");
    assert!(toggled(&h.get_by_label("Interface size 125%")));
    h.set_size(vec2(960.0 / 1.25, 600.0 / 1.25));
    h.run_steps(3);
    assert_eq!(h.ctx.zoom_factor(), 1.5, "a tablet: the pick");
    assert_eq!(app(&h).display.settings.ui_scale, Some(150));
    assert!(toggled(&h.get_by_label("Interface size 150%")));
    assert!(!display_file(&h).contains("ui_scale"), "nothing saved: {}", display_file(&h));
}

/// A screen with room for 100 % only says why under its lone step: a 300 pt phone, a
/// 300 pt monitor.
#[test]
fn a_lone_interface_size_says_why() {
    let note = crate::ui::settings::LONE_SIZE_NOTE;
    {
        let _phone = crate::ui::widgets::phone_touch_for_test();
        let mut h = harness("zoom-lone-phone", vec2(300.0, 1600.0));
        bank_tests::wait_sync_idle(&mut h);
        h.state_mut().as_mut().unwrap().screen = Screen::Settings;
        h.run_steps(2);
        assert_eq!(offered_sizes(&h), ["Interface size 100%"]);
        assert!(h.query_by_label(note).is_some(), "phone: the note");
    }
    let mut h = harness("zoom-lone-desktop", vec2(300.0, 1600.0));
    monitor_steps(&mut h, 300.0, 1);
    bank_tests::wait_sync_idle(&mut h);
    h.state_mut().as_mut().unwrap().screen = Screen::Settings;
    monitor_steps(&mut h, 300.0, 2);
    assert_eq!(offered_sizes(&h), ["Interface size 100%"]);
    assert!(h.query_by_label(note).is_some(), "desktop: the note");
}

/// A phone in landscape is offered only the steps that leave it 270 pt tall less its
/// system bars (`layout::PHONE_BARS`): a 412 dp phone up to 125 %, not the 150 % and
/// 200 % its width has room for; a pick of 200 % is used as 125 %.
#[test]
fn a_phone_in_landscape_keeps_its_height() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = harness("zoom-landscape-height", vec2(915.0, 412.0));
    bank_tests::wait_sync_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.display.settings.ui_scale = Some(200);
    a.screen = Screen::Settings;
    h.run_steps(4);
    assert_eq!(offered_sizes(&h), ["100%", "110%", "125%"].map(|p| format!("Interface size {p}")));
    assert_eq!(h.ctx.zoom_factor(), 1.25, "200 % has no room");
    assert_eq!(app(&h).display.settings.ui_scale, Some(200), "the pick is kept");
}

/// `n` frames of a phone screen `w`x`h` dp (points at 100 %), given as the window gives it:
/// in points at the zoom in use. The zoom after each.
fn phone_frames(h: &mut AppHarness, (w, tall): (f32, f32), n: usize) -> Vec<f32> {
    (0..n)
        .map(|_| {
            let z = h.ctx.zoom_factor();
            h.set_size(vec2(w, tall) / z);
            h.step();
            h.ctx.zoom_factor()
        })
        .collect()
}

/// The phone's zoom goes straight to its step and stays there (task 4 review I1): started
/// in landscape with a saved 150 % (an older build offered it there) before the insets are
/// read, then the insets arriving, then turned with the old orientation's insets still in
/// place, and back. 125 % throughout: the steps follow the screen's shorter side only.
#[test]
fn a_phone_zoom_never_passes_through_another_step() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = harness("zoom-trace-phone", vec2(915.0, 412.0));
    bank_tests::wait_sync_idle(&mut h);
    h.state_mut().as_mut().unwrap().display.settings.ui_scale = Some(150);
    let mut seen = phone_frames(&mut h, (915.0, 412.0), 3);
    // The landscape insets arrive: the status bar above, the navigation at the side.
    h.state_mut().as_mut().unwrap().safe_area = [0.0, 24.0, 48.0, 0.0];
    seen.extend(phone_frames(&mut h, (915.0, 412.0), 3));
    // Turned to portrait with the landscape insets still in place, then they settle.
    seen.extend(phone_frames(&mut h, (412.0, 915.0), 3));
    h.state_mut().as_mut().unwrap().safe_area = [0.0, 24.0, 0.0, 48.0];
    seen.extend(phone_frames(&mut h, (412.0, 915.0), 3));
    // And back, with the portrait ones.
    seen.extend(phone_frames(&mut h, (915.0, 412.0), 3));
    // 100 % until the pick is first applied (the harness started before it was set).
    let after: Vec<f32> = seen.iter().copied().skip_while(|&z| z == 1.0).collect();
    assert!(!after.is_empty() && after.iter().all(|&z| z == 1.25), "straight to 125 % and kept: {seen:?}");
    assert_eq!(app(&h).display.settings.ui_scale, Some(150), "the pick is kept");
}

/// On the desktop the monitor's height counts too: a 1920x500 pt monitor stops at
/// 150 % (200 % would leave 250 pt).
#[test]
fn a_short_monitor_stops_short_of_200() {
    let mut h = harness("zoom-short-monitor", vec2(1000.0, 400.0));
    let step = |h: &mut AppHarness| {
        let z = h.ctx.zoom_factor();
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().monitor_size = Some(vec2(1920.0 / z, 500.0 / z));
        h.step();
    };
    step(&mut h);
    bank_tests::wait_sync_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.display.settings.ui_scale = Some(200);
    a.screen = Screen::Settings;
    for _ in 0..4 {
        step(&mut h);
    }
    assert_eq!(h.ctx.zoom_factor(), 1.5);
    assert_eq!(offered_sizes(&h), ["100%", "110%", "125%", "150%"].map(|p| format!("Interface size {p}")));
}

/// One pass (one frame: the app asks for no second pass) with the monitor `w` points
/// wide at 100 % given as egui-winit gives it: in points at the zoom of the frame before
/// (it is read before the frame's first pass applies a new zoom). Multi-pass frames are
/// modelled in `layout`'s `two_pass_frame`.
fn lagging_monitor_step(h: &mut AppHarness, w: f32) {
    let z = h.ctx.zoom_factor();
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().monitor_size = Some(vec2(w / z, 1080.0 / z));
    h.step();
}

/// A desktop pick the monitor has no room for settles on the step under it: 200 % on a
/// 540 pt monitor (whose size egui-winit gives at the last pass's zoom) is 150 % within
/// two passes and stays there, with no zoom change asking for more passes.
#[test]
fn a_size_too_big_for_the_monitor_settles() {
    let mut h = bank_tests::bank_harness("zoom-settles-540", vec2(1000.0, 800.0));
    h.state_mut().as_mut().unwrap().display.settings.ui_scale = Some(200);
    for _ in 0..2 {
        lagging_monitor_step(&mut h, 540.0);
    }
    let mut seen = Vec::new();
    for _ in 0..20 {
        lagging_monitor_step(&mut h, 540.0);
        seen.push(h.ctx.zoom_factor());
    }
    assert!(seen.iter().all(|&z| z == 1.5), "settled at 150 %: {seen:?}");
    lagging_monitor_step(&mut h, 540.0);
    assert!(!h.ctx.has_requested_repaint(), "no more passes asked for");
    assert_eq!(app(&h).display.settings.ui_scale, Some(200), "the pick is kept");
}

/// The step a pick falls back to can be picked itself: 150 % shown at 125 % on a 412 pt
/// phone (tall enough to show Display unscrolled), a tap on the selected 125 % makes
/// 125 % the pick (landscape then stays 125 %).
#[test]
fn the_fallback_step_can_be_picked() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = harness("zoom-pick-fallback", vec2(412.0, 1600.0));
    bank_tests::wait_sync_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.display.settings.ui_scale = Some(150);
    a.screen = Screen::Settings;
    h.run_steps(3);
    assert!(toggled(&h.get_by_label("Interface size 125%")));
    let at = points(&h, h.get_by_label("Interface size 125%").rect()).center();
    click(&h, at, PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(app(&h).display.settings.ui_scale, Some(125), "picked");
    assert!(display_file(&h).contains("ui_scale=125\n"), "saved: {}", display_file(&h));
    h.set_size(vec2(915.0 / 1.25, 412.0 / 1.25));
    h.run_steps(3);
    assert_eq!(h.ctx.zoom_factor(), 1.25, "landscape keeps the pick");
}

/// Ctrl+= and Ctrl+- step through the steps offered only: on a 600 pt monitor 150 % is
/// the top. A narrow window on a wide monitor keeps its size (the monitor counts).
#[test]
fn interface_size_keys_step_through_the_offered_steps() {
    let mut h = harness("zoom-keys-600", vec2(600.0, 800.0));
    monitor_steps(&mut h, 600.0, 2);
    for (key, want) in [(egui::Key::Equals, 1.1), (egui::Key::Equals, 1.25), (egui::Key::Equals, 1.5), (egui::Key::Equals, 1.5), (egui::Key::Minus, 1.25)] {
        ctrl_on_monitor(&mut h, key, 600.0);
        assert_eq!(h.ctx.zoom_factor(), want, "after Ctrl+{key:?}");
        assert_eq!(app(&h).display.settings.ui_scale, Some((want * 100.0f32).round() as u16));
    }
    let mut h = harness("zoom-narrow-window", vec2(1000.0, 800.0));
    h.state_mut().as_mut().unwrap().display.settings.ui_scale = Some(200);
    monitor_steps(&mut h, 1920.0, 3);
    assert_eq!(h.ctx.zoom_factor(), 2.0);
    h.set_size(vec2(160.0, 400.0));
    monitor_steps(&mut h, 1920.0, 3);
    assert_eq!(h.ctx.zoom_factor(), 2.0, "a 320 px window on a 1920 monitor keeps 200 %");
}

/// The physical pixel height of `text` laid out in `style`, as drawn this frame.
fn drawn_height(h: &AppHarness, style: &egui::TextStyle, text: &str) -> f32 {
    let font = style.resolve(&h.ctx.global_style());
    let galley = h.ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE));
    galley.size().y * h.ctx.pixels_per_point()
}

/// Interface size scales every text by exactly its factor, in both fonts: each role's
/// drawn height at 110, 125, 150 and 200 % is its height at 100 % times the zoom (to egui's
/// pixel snapping), so the roles keep their size relations at every step. The RuneScape faces
/// are crisp at 100 % and 200 % (whole multiples of their pixel em) and soft between.
#[test]
fn interface_size_scales_text_by_its_factor() {
    let roles = [egui::TextStyle::Heading, theme::label_style(), theme::game_style(), egui::TextStyle::Body, egui::TextStyle::Button, egui::TextStyle::Small, theme::overlay_style()];
    let text = "Withdraw-All Hg";
    for choice in [theme::FontChoice::RuneScape, theme::FontChoice::NotoSans] {
        let mut h = harness(&format!("zoom-scales-{choice:?}"), vec2(1280.0, 800.0));
        let ctx = h.ctx.clone();
        let a = h.state_mut().as_mut().unwrap();
        a.display.settings.font = choice;
        a.display.settings.ui_scale = Some(100);
        a.install_fonts(&ctx, sweep_rs_fonts());
        h.run_steps(3);
        assert_eq!(h.ctx.zoom_factor(), 1.0);
        let base: Vec<f32> = roles.iter().map(|r| drawn_height(&h, r, text)).collect();
        let sizes: Vec<f32> = roles.iter().map(|r| r.resolve(&h.ctx.global_style()).size).collect();
        for z in [1.1, 1.25, 1.5, 2.0] {
            ctrl(&mut h, egui::Key::Equals);
            assert_eq!(h.ctx.zoom_factor(), z, "{choice:?}");
            for (i, r) in roles.iter().enumerate() {
                let now = drawn_height(&h, r, text);
                // egui snaps each line's ascent and height to whole pixels: up to 1.5 px.
                assert!((now - base[i] * z).abs() <= 1.5, "{choice:?} {r:?} at {z}: {now} px, {} at 100 %", base[i]);
                assert_eq!(r.resolve(&h.ctx.global_style()).size, sizes[i], "{choice:?} {r:?}: the same points at {z}");
                // A role crisp at 100 % (a whole pixel scale) is crisp at 200 % too.
                let crisp_at_100 = {
                    let px = sizes[i] / theme::RS_EM_UNITS;
                    (px - px.round()).abs() < 1e-3
                };
                if choice == theme::FontChoice::RuneScape && z == 2.0 && crisp_at_100 {
                    let px = sizes[i] * h.ctx.pixels_per_point() / theme::RS_EM_UNITS;
                    assert!((px - px.round()).abs() < 1e-3, "{r:?}: crisp at 200 %");
                }
            }
        }
    }
}

/// The text sizes at Interface size 100 % (and on the phone) are pinned: each role's
/// point size in each font, on the desktop (1 px per point) and on the phone (x2.625).
/// The RuneScape faces' capitals match Noto Sans's per role (`theme::rs_sizes`): on the
/// desktop titles are 25.1 pt (Noto's capitals exactly: no crisp size is within 15 %),
/// the rest 16 pt; on the phone titles 24.4 pt, the rest 18.3 pt (Plain 11 there was
/// 12.2 pt, far smaller than Noto Sans).
#[test]
fn base_text_sizes_are_pinned() {
    let roles = [egui::TextStyle::Heading, theme::label_style(), theme::game_style(), egui::TextStyle::Body, egui::TextStyle::Button, egui::TextStyle::Small, theme::overlay_style()];
    let phone_rs = 48.0 / 2.625;
    let cases = [
        (theme::FontChoice::RuneScape, 1.0, [22.0 * theme::NOTO_CAP_EM * 16.0 / 10.0, 16.0, 16.0, 16.0, 16.0, 16.0, 16.0]),
        (theme::FontChoice::RuneScape, 2.625, [64.0 / 2.625, phone_rs, phone_rs, phone_rs, phone_rs, phone_rs, phone_rs]),
        (theme::FontChoice::NotoSans, 1.0, [22.0, 16.0, 15.0, 15.0, 15.0, 13.0, 12.0]),
        (theme::FontChoice::NotoSans, 2.625, [22.0, 16.0, 15.0, 15.0, 15.0, 13.0, 12.0]),
    ];
    for (choice, ppp, want) in cases {
        let st = theme::text_styles(&sweep_rs_fonts(), choice, ppp);
        for (r, w) in roles.iter().zip(want) {
            assert!((st[r].size - w).abs() < 1e-4, "{choice:?} {r:?} at {ppp}: {} pt, want {w}", st[r].size);
        }
    }
}

// ---- Large desktops at 100 % and 125 % -------------------------------------------------

/// Bug: on a 2560 px desktop with no Interface size picked, making the window smaller and
/// then bigger again left the app unresponsive with a black band on the right. The
/// size never picked is decided once, from the window the app opens in (125 % from
/// 2200 px), and resizing never changes it: dragging the window across 2200 px in both
/// directions, a frame at a time as eframe gives them (its points are its pixels over the
/// zoom), keeps the zoom, the window's points follow its pixels, and once the drag stops
/// the app stops repainting.
#[test]
fn resizing_across_the_wide_threshold_keeps_the_zoom() {
    for (choice, start, want) in [(theme::FontChoice::RuneScape, 2560.0, 1.25), (theme::FontChoice::NotoSans, 2560.0, 1.25), (theme::FontChoice::RuneScape, 1600.0, 1.0)] {
        let tag = format!("resize-threshold-{start}-{choice:?}");
        let mut h = bank_tests::bank_harness(&tag, vec2(start, 1080.0));
        let ctx = h.ctx.clone();
        let a = h.state_mut().as_mut().unwrap();
        a.display.settings.font = choice;
        a.install_fonts(&ctx, sweep_rs_fonts());
        let frame = |h: &mut AppHarness, w: f32| {
            let z = h.ctx.zoom_factor();
            h.set_size(vec2(w / z, 1080.0 / z));
            h.step();
        };
        for _ in 0..4 {
            frame(&mut h, start);
        }
        assert_eq!(h.ctx.zoom_factor(), want, "{tag}: the default for the window it opened in");
        super::layout_tests::screen_tab(&mut h, "Swaps", Screen::Swaps);
        let drag = (0..=40).map(|i| 2560.0 - i as f32 * 30.0).chain((0..=40).map(|i| 1360.0 + i as f32 * 30.0));
        for w in drag.chain([2199.0, 2200.0, 2201.0, 1900.0, 2560.0]) {
            frame(&mut h, w);
            assert_eq!(h.ctx.zoom_factor(), want, "{tag}: at {w} px");
        }
        for _ in 0..3 {
            frame(&mut h, 2560.0);
        }
        let points = h.ctx.content_rect().width();
        assert!((points * h.ctx.zoom_factor() - 2560.0).abs() < 0.5, "{tag}: {points} pt at {}", h.ctx.zoom_factor());
        // Background work (the account's sync, icons) asks for frames of its own.
        bank_tests::wait_sync_idle(&mut h);
        // Settled: no frame asked for at once (a timed poll, like the phone field's of a
        // field another test opened, is not a loop).
        let now = |h: &AppHarness| h.output().viewport_output.get(&egui::ViewportId::ROOT).is_some_and(|v| v.repaint_delay.is_zero());
        let mut steps = 0;
        while now(&h) {
            frame(&mut h, 2560.0);
            steps += 1;
            assert!(steps < 10, "{tag}: still repainting after {steps} frames: {:?}", h.ctx.repaint_causes());
        }
    }
}

/// The size never picked comes from the monitor when it is known: a 2560 px monitor
/// gives 125 % from the first frames, though the window opens small (restored, or the
/// first frame before it is maximized), and it stays when the window grows.
#[test]
fn default_size_follows_the_monitor_not_the_first_window() {
    let mut h = bank_tests::bank_harness("default-from-monitor", vec2(1000.0, 720.0));
    monitor_steps(&mut h, 2560.0, 4);
    assert_eq!(h.ctx.zoom_factor(), 1.25, "a 2560 px monitor");
    let z = h.ctx.zoom_factor();
    h.set_size(vec2(2560.0 / z, 1080.0 / z));
    monitor_steps(&mut h, 2560.0, 3);
    assert_eq!(h.ctx.zoom_factor(), 1.25, "kept");
    assert_eq!(crate::ui::layout::monitor_width(&h.ctx), Some(2560.0), "noted at 100 %, after the zoom too");
    // A 1920 px monitor: 100 %, also with a wide window.
    let mut h = bank_tests::bank_harness("default-from-small-monitor", vec2(2400.0, 1000.0));
    monitor_steps(&mut h, 1920.0, 4);
    assert_eq!(h.ctx.zoom_factor(), 1.0, "a 1920 px monitor");
}

/// The monitor is measured in points at the system's scale (its pixels over the system
/// scale, never over the app's own zoom): 2560 px at 100 % is 2560 (125 %), 3840 px at
/// 200 % is 1920 (100 %), 3840 px at 150 % is 2560 (125 %).
#[test]
fn default_size_counts_the_monitor_at_the_system_scale() {
    for (px, scale, want) in [(2560.0, 1.0, 1.25), (3840.0, 2.0, 1.0), (3840.0, 1.5, 1.25)] {
        let tag = format!("default-monitor-{px}-{scale}");
        let b = egui_kittest::Harness::builder().with_size(vec2(1000.0, 700.0)).with_pixels_per_point(scale);
        let mut h = with_app(b, &tag);
        // egui-winit gives the monitor in points (its pixels over the system scale) at
        // the frame before's zoom.
        monitor_steps(&mut h, px / scale, 4);
        assert_eq!(crate::ui::layout::monitor_width(&h.ctx), Some(px / scale), "{tag}: noted at 100 %");
        assert_eq!(h.ctx.zoom_factor(), want, "{tag}");
    }
}

/// With no monitor size known, the size never picked waits until the window's width has
/// held for a frame: a window that opens small and is maximized on its second frame (as
/// a restored maximized window can) gets the wide default, kept from then on.
#[test]
fn default_size_without_a_monitor_waits_for_a_stable_width() {
    let mut h = bank_tests::bank_harness("default-stable-width", vec2(1000.0, 720.0));
    assert!(h.input().viewports.get(&egui::ViewportId::ROOT).is_none_or(|v| v.monitor_size.is_none()));
    h.step(); // the first frame, at the restored size
    h.set_size(vec2(2560.0, 1080.0));
    h.run_steps(4);
    assert_eq!(h.ctx.zoom_factor(), 1.25, "decided on the settled width");
    for w in [2000.0, 1500.0, 2560.0] {
        let z = h.ctx.zoom_factor();
        h.set_size(vec2(w / z, 1080.0 / z));
        h.run_steps(2);
        assert_eq!(h.ctx.zoom_factor(), 1.25, "never changed by resizing: {w}");
    }
}

/// The size classes follow the interface size: 1920 px at 200 % is 960 pt (Medium), at
/// 125 % 1536 pt (Expanded).
#[test]
fn size_class_follows_the_interface_size() {
    let h = desktop_at("zoom-class-200", (1920.0, 1080.0), 200);
    assert_eq!(app(&h).room_for_test().size.class, SizeClass::Medium);
    let h = desktop_at("zoom-class-125", (1920.0, 1080.0), 125);
    assert_eq!(app(&h).room_for_test().size.class, SizeClass::Expanded);
    assert_eq!(app(&h).room_for_test().size.width, 1536.0);
}

/// The app on a `phys` (pixels, at 100 % system scaling) desktop at interface size
/// `pct`: once zoomed, the window's points are its pixels over the zoom, as eframe
/// gives them (egui rescales the window on a zoom change; the harness keeps that).
fn desktop_at(tag: &str, phys: (f32, f32), pct: u16) -> AppHarness {
    let z = f32::from(pct) / 100.0;
    let mut h = bank_tests::bank_harness(tag, vec2(phys.0, phys.1));
    h.state_mut().as_mut().unwrap().display.settings.ui_scale = Some(pct);
    h.run_steps(3);
    assert_eq!(h.ctx.zoom_factor(), z, "{tag}");
    let points = h.ctx.content_rect().size();
    assert!((points.x - phys.0 / z).abs() < 0.5 && (points.y - phys.1 / z).abs() < 0.5, "{tag}: {points:?}");
    h
}

const LARGE_DESKTOPS: [((f32, f32), u16); 8] = [
    ((1920.0, 1080.0), 100),
    ((1920.0, 1080.0), 125),
    ((1920.0, 1080.0), 150),
    ((1920.0, 1080.0), 200),
    ((2560.0, 1440.0), 100),
    ((2560.0, 1440.0), 125),
    ((2560.0, 1440.0), 150),
    ((2560.0, 1440.0), 200),
];

/// The RuneScape faces for the sweeps: the built ones in `BANKSTANDER_FONTS` when it has
/// them, else the sample face (every glyph 5 of 16 units wide), at the same crisp sizes.
fn sweep_rs_fonts() -> crate::fonts::RsFonts {
    let built = std::env::var_os("BANKSTANDER_FONTS").map(|d| crate::fonts::load(std::path::Path::new(&d)));
    built.filter(crate::fonts::RsFonts::usable).unwrap_or_else(|| {
        let f = || Some(osrs_fonts::testutil::sample_ttf());
        crate::fonts::RsFonts { plain11: f(), plain12: f(), bold12: f() }
    })
}

/// [`desktop_at`] with the RuneScape faces built and `choice` the Font setting.
fn desktop_in(tag: &str, phys: (f32, f32), pct: u16, choice: theme::FontChoice) -> AppHarness {
    let mut h = bank_tests::bank_harness(tag, vec2(phys.0, phys.1));
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.display.settings.font = choice;
    a.install_fonts(&ctx, sweep_rs_fonts());
    a.display.settings.ui_scale = Some(pct);
    h.run_steps(3);
    let z = f32::from(pct) / 100.0;
    assert_eq!(h.ctx.zoom_factor(), z, "{tag}");
    let rs = theme::rs_in_use(&app(&h).display.fonts, choice);
    assert_eq!(rs, choice == theme::FontChoice::RuneScape, "{tag}");
    h
}

/// Every large desktop and interface size, in each font.
fn large_desktop_cases() -> impl Iterator<Item = ((f32, f32), u16, theme::FontChoice)> {
    LARGE_DESKTOPS.into_iter().flat_map(|(phys, pct)| [theme::FontChoice::RuneScape, theme::FontChoice::NotoSans].map(move |c| (phys, pct, c)))
}

/// The Swaps list and its editor pane on 1920x1080 and 2560x1440 at every interface size
/// (100 % to 200 %, where the RuneScape faces' crisp sizes jump unevenly), in both fonts:
/// nothing overflows, the pane keeps its cap and its header ends where its option rows
/// end, and Tab shows a focus ring. At Expanded the keys move, select and open.
#[test]
fn large_desktops_swaps_fit_and_keys_work() {
    for (phys, pct, choice) in large_desktop_cases() {
        let tag = format!("large-swaps-{}-{pct}-{choice:?}", phys.0);
        let mut h = desktop_in(&tag, phys, pct, choice);
        to_swaps(&mut h);
        let out = overflows(&h, &tag);
        assert!(out.is_empty(), "{}", out.join("\n"));
        let w = phys.0 / (f32::from(pct) / 100.0);
        let expanded = app(&h).room_for_test().size.class == SizeClass::Expanded;
        if expanded {
            let list = app(&h).swaps_view.list_pane_for_test();
            assert!((list.width() - (0.4 * w).clamp(440.0, 720.0)).abs() <= 2.0, "{tag}: list {list:?}");
            key(&mut h, egui::Key::ArrowDown);
            key(&mut h, egui::Key::ArrowDown);
            assert_eq!(app(&h).swaps_view.selected_for_test(), Some(1), "{tag}");
            key(&mut h, egui::Key::Enter);
            assert_eq!(editing(&h), Some(1), "{tag}: Enter opens the line");
        } else {
            let line = h.query_all_by(|n| n.label().is_some_and(|l| is_line(&l))).nth(1).map(|n| points(&h, n.rect()));
            tap(&mut h, line.expect("a line").center(), PointerButton::Primary);
            h.run_steps(3);
            assert!(editing(&h).is_some(), "{tag}: a tap opens the line");
        }
        let pane = app(&h).swaps_view.pane_rect_for_test().unwrap();
        if expanded {
            assert!(pane.width() <= crate::ui::layout::EDITOR_W + 0.5, "{tag}: {pane:?}");
        }
        let done = points(&h, h.get_by_role_and_label(Role::Button, "Done").rect());
        assert!(pane.expand(0.5).contains_rect(done), "{tag}: Done {done:?} in the pane {pane:?}");
        let rows: Vec<Rect> = h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Back to the game's order "))).map(|n| points(&h, n.rect())).collect();
        assert!(!rows.is_empty(), "{tag}: option rows");
        for r in rows {
            assert!((r.right() - done.right()).abs() <= 1.0, "{tag}: the header ends at {} and an option row at {}", done.right(), r.right());
        }
        let out = overflows(&h, &format!("{tag} editor"));
        assert!(out.is_empty(), "{}", out.join("\n"));
        let row = tab_to(&mut h, is_line);
        assert!(ring_around(&h, row), "{tag}: a focus ring around {row:?}");
    }
}

/// The bank's tags | grid | inspector on the same desktops and interface sizes, in both
/// fonts: nothing overflows and, at Expanded, the grid stops before the inspector and
/// Tab reaches the inspector's rows with a focus ring.
#[test]
fn large_desktops_bank_fits_and_keys_work() {
    for (phys, pct, choice) in large_desktop_cases() {
        let tag = format!("large-bank-{}-{pct}-{choice:?}", phys.0);
        let mut h = desktop_in(&tag, phys, pct, choice);
        bank_tests::to_bank(&mut h);
        let out = overflows(&h, &tag);
        assert!(out.is_empty(), "{}", out.join("\n"));
        if app(&h).room_for_test().size.class != SizeClass::Expanded {
            // 1920 at 200 % is a Medium 960: no inspector (the Medium sweeps cover it).
            continue;
        }
        let last = app(&h).bank.cell_rect_for_test(crate::bank_state::GRID_COLS - 1, 0);
        assert!(last.right() <= inspector_left(&h), "{tag}: grid then inspector");
        inspector_search(&mut h, "ranarr");
        let row = tab_to(&mut h, |l| l == "Ranarr seed");
        assert!(row.left() >= inspector_left(&h), "{tag}: the inspector's row");
        assert!(ring_around(&h, row), "{tag}: a focus ring around {row:?}");
        let out = overflows(&h, &format!("{tag} search"));
        assert!(out.is_empty(), "{}", out.join("\n"));
    }
}

/// Review PNGs for the desktop follow-ups (`.superpowers/shots/followups/`,
/// git-ignored): the phone (412x915 at x2.625) and 1920x1080 and 2560x1440 at each
/// interface size, Swaps with a line open and the bank, in each font ("-rs" RuneScape, needs
/// `BANKSTANDER_FONTS` as the other screenshots do; "-noto" Noto Sans).
/// `OSRS_SHOT_SUFFIX` is added to each name (e.g. "-before").
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn followups_screenshots() {
    let rs = std::env::var_os("BANKSTANDER_FONTS").is_some();
    if rs {
        followups_shots(theme::FontChoice::RuneScape, "-rs");
    }
    followups_shots(theme::FontChoice::NotoSans, "-noto");
}

fn followups_shots(choice: theme::FontChoice, fonts: &str) {
    use super::layout_tests::{screen_tab, shot_at};
    let suffix = std::env::var("OSRS_SHOT_SUFFIX").unwrap_or_default();
    let dir = crate::test_support::review_png_dir("followups");
    let runs = std::iter::once((PHONE, None)).chain(LARGE_DESKTOPS.map(|(size, pct)| (size, Some(pct))));
    for (size, pct) in runs {
        let name = match pct {
            None => format!("{}x{}", size.0, size.1),
            Some(p) => format!("{}x{}-{p}", size.0, size.1),
        };
        let shot = |h: &mut AppHarness, what: &str| {
            h.remove_cursor();
            h.run_steps(3);
            let img = h.render().expect("wgpu render");
            let path = dir.join(format!("{what}-{name}{fonts}{suffix}.png"));
            img.save(&path).unwrap();
            eprintln!("wrote {}", path.display());
        };
        let mut h = shot_at(&format!("followups-{name}{fonts}"), size, if pct.is_none() { 2.625 } else { 1.0 });
        let ctx = h.ctx.clone();
        let a = h.state_mut().as_mut().unwrap();
        a.display.settings.ui_scale = pct;
        a.display.settings.font = choice;
        let rs = a.display.fonts.clone();
        a.install_fonts(&ctx, rs);
        h.run_steps(3);
        screen_tab(&mut h, "Swaps", Screen::Swaps);
        let first = h.query_all_by(|n| n.label().is_some_and(|l| is_line(&l))).nth(2).map(|n| points(&h, n.rect()));
        tap(&mut h, first.expect("a line").center(), PointerButton::Primary);
        h.run_steps(3);
        shot(&mut h, "swaps");
        if pct.is_none() {
            bank_tests::tap_on(&mut h, "Done", PointerButton::Primary);
        }
        screen_tab(&mut h, "Bank", Screen::Bank);
        super::bank_tests::settle_icons(&mut h);
        shot(&mut h, "bank");
    }
}

/// Review PNGs for the font fixes (`.superpowers/shots/fontfix/`, git-ignored):
/// the bank (herb labels at their medium length), Settings and Swaps on the phone
/// (412x915 at x2.625) and on a 1920x1080 desktop at 1.25 px per point (Windows 125 %,
/// where no crisp size is within 15 % for some roles), in each font ("-rs" needs
/// `BANKSTANDER_FONTS`), named `<screen>-<size><font><OSRS_SHOT_SUFFIX>.png`.
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn fontfix_screenshots() {
    use super::layout_tests::{screen_tab, shot_at};
    let suffix = std::env::var("OSRS_SHOT_SUFFIX").unwrap_or_default();
    let dir = crate::test_support::review_png_dir("fontfix");
    let mut fonts = vec![(theme::FontChoice::NotoSans, "-noto")];
    if std::env::var_os("BANKSTANDER_FONTS").is_some() {
        fonts.insert(0, (theme::FontChoice::RuneScape, "-rs"));
    }
    let screens = [(PHONE, 2.625, "412x915"), ((1536.0, 864.0), 1.25, "1920x1080-ppp125")];
    for ((choice, font), (size, ppp, name)) in fonts.into_iter().flat_map(|f| screens.map(move |s| (f, s))) {
        let mut h = shot_at(&format!("fontfix-{name}{font}"), size, ppp);
        let ctx = h.ctx.clone();
        let a = h.state_mut().as_mut().unwrap();
        a.display.settings.font = choice;
        a.display.settings.length = crate::settings::LabelLength::Medium;
        let rs = a.display.fonts.clone();
        a.install_fonts(&ctx, rs);
        h.run_steps(3);
        let shot = |h: &mut AppHarness, what: &str| {
            h.remove_cursor();
            h.run_steps(3);
            let path = dir.join(format!("{what}-{name}{font}{suffix}.png"));
            h.render().expect("wgpu render").save(&path).unwrap();
            eprintln!("wrote {}", path.display());
        };
        screen_tab(&mut h, "Bank", Screen::Bank);
        super::bank_tests::settle_icons(&mut h);
        shot(&mut h, "bank");
        screen_tab(&mut h, "Settings", Screen::Settings);
        shot(&mut h, "settings");
        screen_tab(&mut h, "Swaps", Screen::Swaps);
        shot(&mut h, "swaps");
    }
}


/// A dense row is read out with its context, its left-click and how many options follow,
/// and says whether it is the selected row (U5): four "Battlestaff" rows read differently.
#[test]
fn swap_row_is_announced_with_its_options() {
    let mut h = swaps_at("adaptive-row-name", DESKTOP);
    let name = "Battlestaff, Bank \u{b7} Withdraw: Withdraw-14 first, then 6 more";
    let row = h.get_by_label(name);
    assert_eq!(row.accesskit_node().toggled(), Some(eframe::egui::accesskit::Toggled::False), "not selected yet");
    assert!(h.query_by_label("Battlestaff, Bank \u{b7} Deposit: Deposit-All first, then 6 more").is_some());
    let at = points(&h, h.get_by_label(name).rect()).center();
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.get_by_label(name).accesskit_node().toggled(), Some(eframe::egui::accesskit::Toggled::True), "the selected row says so");
}

/// Every focusable widget the review listed (U4) shows the focus ring when focused:
/// the bank's tags, New tag and items, the icon picker's rows, the Ground items rows and
/// an option row's ≡, eye and ✕.
#[test]
fn every_focusable_widget_draws_a_focus_ring() {
    let mut missing = Vec::new();
    let mut check = |h: &mut AppHarness, label: &str, what: &str| {
        let node = h.query_all_by_label(label).next().unwrap_or_else(|| panic!("{what}: no {label:?}"));
        node.focus();
        h.run_steps(2);
        let r = points(h, h.get_all_by_label(label).find(|n| n.is_focused()).unwrap_or_else(|| panic!("{what}: {label:?} took no focus")).rect());
        if !ring_within(h, r) {
            missing.push(format!("{what} ({label})"));
        }
    };
    let mut h = bank_at("adaptive-ring-bank", DESKTOP);
    check(&mut h, "farming", "bank tag");
    check(&mut h, "New tag", "New tag");
    check(&mut h, "Magic secateurs", "bank item");
    let at = bank_tests::tag_centre(&h, "farming");
    tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label("Change icon farming").click();
    h.run_steps(3);
    let field = h.get_all_by_role(Role::TextInput).map(|n| points(&h, n.rect())).max_by(|a, b| a.left().total_cmp(&b.left())).expect("the picker's field");
    bank_tests::retype(&mut h, field.center(), "rake");
    h.run_steps(2);
    check(&mut h, "Rake", "icon picker row");
    drop(h);
    let mut h = harness("adaptive-ring-ground", vec2(DESKTOP.0, DESKTOP.1));
    super::ground_tests::to_ground(&mut h);
    let first = super::bank_tests::session_prefs(&h).hidden_ground_items()[0].clone();
    check(&mut h, &first, "Ground items row");
    drop(h);
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = swaps_harness("adaptive-ring-option", vec2(412.0, 915.0), None);
    let i = battlestaff(&h);
    super::swaps_tests::search(&mut h, "Battlestaff");
    super::swaps_tests::edit_line(&mut h, i);
    let o = swaps(&h).lines[i].options[1].clone();
    check(&mut h, &format!("Move {o}"), "option ≡");
    check(&mut h, &format!("Hide {o} in the game's menu"), "option eye");
    check(&mut h, &format!("Back to the game's order {o}"), "option ✕");
    assert!(missing.is_empty(), "no focus ring on: {missing:?}");
}

/// A 2 pt focus ring round the painted part of a widget whose hit area is `hit` (a
/// compact control's hit slot is larger than what it paints): inside `hit`, around its
/// centre.
fn ring_within(h: &AppHarness, hit: Rect) -> bool {
    fn walk(s: &egui::Shape, hit: Rect, found: &mut bool) {
        match s {
            egui::Shape::Rect(x) if x.stroke.width == 2.0 && x.stroke.color == theme::FOCUS && x.fill == egui::Color32::TRANSPARENT && hit.expand(4.0).contains_rect(x.rect) && x.rect.contains(hit.center()) => *found = true,
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, hit, found)),
            _ => {}
        }
    }
    let mut found = false;
    for cs in &h.output().shapes {
        walk(&cs.shape, hit, &mut found);
    }
    found
}
