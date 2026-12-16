//! Size classes: the app measures its room once, from the safe area, and every screen
//! fits at the edges between the classes.
//!
//! Driven headless with egui_kittest (synthetic input into the app's own queue only).

use super::bank_tests::{self, centre_of, tap};
use crate::ui::theme;
use eframe::egui::accesskit::Role;
use super::layout_tests::{accounts_scenes, bank_scenes, ground_scenes, menus_scenes, overflows, phone_harness, swaps_scenes, tags0_cell};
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

/// The desktop window never gets narrower than the smallest phone, nor short and
/// Compact at once.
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
fn inspector_left(h: &AppHarness) -> f32 {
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
    assert!(h.query_by_label("+ Add items").is_none(), "no add bar at Expanded");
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
    let mut h = bank_at("adaptive-bank-inspector-drag", DESKTOP);
    let tag = bank_tests::tags(&h)[0].clone();
    let cells = crate::bank_state::placements(&tag.items);
    // (4, 0): the farming tag's first filled cell in row 0 ((3, 0) is free).
    let occupant = cells.iter().position(|&c| c == (4, 0)).expect("(4, 0) holds an item");
    let free = app(&h).bank.state().unwrap().first_free_cell();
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
    assert!(h.query_by_label("Tap an item to see its bank swaps.").is_none());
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
    assert!(h.query_by_label("Tap an item to see its bank swaps.").is_some());
}

#[test]
fn cells_have_name_tooltips() {
    let mut h = bank_at("adaptive-bank-tooltip", DESKTOP);
    h.hover_at(app(&h).bank.cell_center_for_test(0, 2));
    h.run_steps(10);
    assert!(!bank_tests::painted(&h, "Magic secateurs").is_empty(), "the name in a tooltip");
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
            assert!(h.query_by_label("Tap an item to see its bank swaps.").is_some(), "the inspector stays");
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
    let chooser = "Tap the option that should come first:";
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
    assert!(h.query_by_label("+ Add items").is_some(), "the phone's add bar");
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
