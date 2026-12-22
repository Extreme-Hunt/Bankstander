//! The swap editor's edit mode, available options and guided "+ New swap…", driven headless
//! (egui_kittest; synthetic input into the app's own queue only) on scratch copies of
//! the test fixtures.

use super::accounts_tests::{accounts_fs, phone_on};
use super::bank_tests::{assert_plain, bank_db, retype, tap, tap_on};
use super::*;
use crate::ui::swaps::ADD_TITLE;
use eframe::egui::accesskit::Role;
use crate::ui::theme;
use osrs_formats::SwapLine;

/// The swaps screen at the user's phone width, with `menus` in use.
pub(super) fn swaps_harness(tag: &str, size: egui::Vec2, menus: Option<osrs_menus::MenuIndex>) -> AppHarness {
    let mut h = harness(tag, size);
    let a = h.state_mut().as_mut().unwrap();
    a.items.db = bank_db();
    a.menus.index = menus.map(std::sync::Arc::new);
    to_swaps(&mut h);
    h
}

/// Types `text` into the search field (the top-most text field).
pub(super) fn search(h: &mut AppHarness, text: &str) {
    let field = h.get_all_by_role(Role::TextInput).map(|n| points(h, n.rect()).center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    retype(h, field, text);
    if text.is_empty() {
        h.key_press(egui::Key::Backspace); // the text is still selected
    }
    h.remove_cursor();
    h.run_steps(2);
}

/// Is `label` how dense row `name` is read out ("{name}, {context}: …")?
pub(super) fn is_row_of(label: &str, name: &str) -> bool {
    label.strip_prefix(name).and_then(|l| l.strip_prefix(", ")).is_some_and(|l| l.contains(": "))
}

/// A window of Medium width, as on a phone in landscape: each line is a card of option
/// chips (on Compact a read row, at Expanded a dense row).
pub(super) const CARDS: egui::Vec2 = egui::Vec2::new(640.0, 915.0);

/// Is a line named `name` in the list: its name (a card's), or its row (a read or dense
/// row, read out as [`is_row_of`] says)?
pub(super) fn line_shown(h: &AppHarness, name: &str) -> bool {
    h.query_all_by(|n| n.label().is_some_and(|l| (l == name && n.role() == Role::Label) || is_row_of(&l, name))).next().is_some()
}

/// What line `name`'s read or dense row is read out as.
pub(super) fn row_label(h: &AppHarness, name: &str) -> String {
    let n = h.query_all_by(|n| n.label().is_some_and(|l| is_row_of(&l, name))).next().unwrap_or_else(|| panic!("no row of {name:?}"));
    n.accesskit_node().label().unwrap()
}

/// Is `label` a line's: a chip row's ✎ ("Edit …") or a dense row?
pub(super) fn is_line(label: &str) -> bool {
    label.starts_with("Edit ") || label.split_once(", ").is_some_and(|(_, rest)| rest.contains(": "))
}

/// Where the first line named `name` opens its menu: its name, or at Expanded its dense
/// row (see [`is_row_of`]).
pub(super) fn line_anchor(h: &AppHarness, name: &str) -> Rect {
    let n = h.query_all_by_label(name).next().or_else(|| h.query_all_by(|n| n.label().is_some_and(|l| is_row_of(&l, name))).next());
    points(h, n.unwrap_or_else(|| panic!("no line {name:?}")).rect())
}

/// Opens line `i`'s edit mode through its Choose Option menu.
pub(super) fn edit_line(h: &mut AppHarness, i: usize) {
    let name = swaps(h).lines[i].name.clone();
    let at = line_anchor(h, &name).center();
    tap(h, at, PointerButton::Secondary);
    h.run_steps(2);
    tap_on(h, &format!("Edit {name}"), PointerButton::Primary);
    h.run_steps(2);
}

/// The rect (points) of the button labelled `label`.
fn button(h: &AppHarness, label: &str) -> Rect {
    let n = h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no {label:?} button"));
    points(h, n.rect())
}

fn has_button(h: &AppHarness, label: &str) -> bool {
    h.query_all_by_role_and_label(Role::Button, label).next().is_some()
}

/// Ardougne cloak 4 in the game menus (the swaps fixture has a line for it).
fn cloak4_menus() -> osrs_menus::MenuIndex {
    // Slots as in the live cache (2778): option 1 empty, Wear is option 2.
    let cloak = osrs_menus::ItemMenus::from_ops(["", "Wear", "Monastery Teleport", "Farm Teleport", "Drop"], &["Kandarin Monastery", "Ardougne Farm"]);
    osrs_menus::MenuIndex::from_parts(2778, Some(243), [("Ardougne cloak 4".into(), cloak)], [])
}

#[test]
fn edit_row_remove_removes_that_option() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = swaps_harness("swaps-edit-remove", vec2(412.0, 915.0), None);
    let i = swaps(&h).lines.iter().position(|l| l.name == "Battlestaff" && l.options.len() == 7).unwrap();
    search(&mut h, "Battlestaff");
    edit_line(&mut h, i);
    let before = swaps(&h).lines[i].options.clone();
    // Each option is one framed row holding its own remove button.
    for o in &before {
        let x = button(&h, &format!("Back to the game's order {o}"));
        let row = h
            .get_all_by_label(o)
            .filter(|n| n.accesskit_node().role() == Role::Label)
            .map(|n| points(&h, n.rect()))
            .find(|r| r.contains(x.center()));
        let row = row.unwrap_or_else(|| panic!("the x of {o:?} is inside its row"));
        assert!(row.height() >= theme::CONTROL_L - 0.5, "{o}: painted {row:?}");
        for cell in [format!("Move {o}"), format!("Hide {o} in the game's menu"), format!("Back to the game's order {o}")] {
            let r = button(&h, &cell);
            assert!(r.width() >= 47.5 && r.height() >= 47.5, "{cell}: {r:?}");
        }
    }
    let at = button(&h, &format!("Back to the game's order {}", before[2])).center();
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    let mut want = before.clone();
    want.remove(2);
    assert_eq!(swaps(&h).lines[i].options, want);
    assert_eq!(dirty(&h), [FileKind::EntrySwaps]);
    // The eye (hide in the game's menu) sits in the row too.
    let at = button(&h, &format!("Hide {} in the game's menu", want[0])).center();
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[i].options[0], format!("-{}", want[0]));
    assert!(has_button(&h, &format!("Show {} in the game's menu", want[0])));
}

#[test]
fn line_editor_explains_unlisted_options() {
    const HEADING: &str = "Not listed (game's order)";
    const NOTE: &str = "Options not listed keep the game's order, after these.";
    let mut h = swaps_harness("swaps-unlisted", vec2(412.0, 915.0), Some(cloak4_menus()));
    let i = swaps(&h).lines.iter().position(|l| l.name == "Ardougne cloak 4").unwrap();
    search(&mut h, "Ardougne cloak 4");
    edit_line(&mut h, i);
    tap_on(&mut h, "Drop", PointerButton::Primary);
    h.run_steps(2);
    let before = swaps(&h).lines[i].options.clone();
    assert_eq!(before, ["Farm Teleport", "Drop"]);
    assert!(h.query_by_label(HEADING).is_some(), "the section says what it holds");
    assert!(h.query_by_label("Available").is_none(), "the old heading is gone");
    let note = points(&h, h.get_by_label(NOTE).rect());
    let last = button(&h, &format!("Move {}", before.last().unwrap()));
    let heading = points(&h, h.get_by_label(HEADING).rect());
    assert!(last.bottom() <= note.top() + 0.5 && note.bottom() <= heading.top() + 0.5, "rows {last:?}, note {note:?}, heading {heading:?}");
    tap_on(&mut h, "Back to the game's order Drop", PointerButton::Primary);
    h.run_steps(2);
    assert!(!swaps(&h).lines[i].options.iter().any(|o| o == "Drop"));
    let toast = "\"Drop\" back to the game's order";
    assert!(h.query_by_label(toast).is_some(), "the toast says where it went");
    tap_on(&mut h, &format!("Undo {toast}"), PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[i].options, before);
    // The "+ New swap…" form says it the same way, once.
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);
    search(&mut h, "");
    guided_add(&mut h, "Ardougne cloak 4");
    assert_eq!(h.query_all_by_label(NOTE).count(), 1, "the form's note");
    assert!(h.query_by_label_contains("options you remove").is_none(), "the old sentence is gone");
}

#[test]
fn available_options_append() {
    let mut h = swaps_harness("swaps-available", vec2(412.0, 915.0), Some(cloak4_menus()));
    let i = swaps(&h).lines.iter().position(|l| l.name == "Ardougne cloak 4").unwrap();
    assert_eq!(swaps(&h).lines[i].options, ["Farm Teleport"]);
    search(&mut h, "Ardougne cloak 4");
    edit_line(&mut h, i);
    assert!(h.query_by_label("Not listed (game's order)").is_some());
    // The inventory menu (with the client's Use) and Examine; the worn menu is another line.
    for o in ["Wear", "Monastery Teleport", "Use", "Drop", "Examine"] {
        assert!(has_button(&h, o), "{o} is offered");
    }
    for o in ["Farm Teleport", "Kandarin Monastery", "Remove"] {
        assert!(!has_button(&h, o), "{o} is not offered (used, or of the worn menu)");
    }
    tap_on(&mut h, "Monastery Teleport", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[i].options, ["Farm Teleport", "Monastery Teleport"]);
    assert!(!has_button(&h, "Monastery Teleport"), "now a row, no longer offered");
    assert_eq!(dirty(&h), [FileKind::EntrySwaps]);
    // Free text as a last resort.
    tap_on(&mut h, "+ custom", PointerButton::Primary);
    h.run_steps(2);
    let field = h.get_all_by_role(Role::TextInput).map(|n| points(&h, n.rect()).center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    // Text the game's files can't hold is refused at once, and says why.
    retype(&mut h, field, "Wield\u{2192}");
    assert!(h.query_by_label("\u{201c}\u{2192}\u{201d} can't be used: the game can't store this character (letters, digits and common punctuation only).").is_some());
    assert!(h.get_by_role_and_label(Role::Button, "Add").accesskit_node().is_disabled());
    retype(&mut h, field, "Rub");
    tap_on(&mut h, "Add", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[i].options, ["Farm Teleport", "Monastery Teleport", "Rub"]);
}

/// Removing a line's only option deletes the line (a name alone is no swap).
#[test]
fn removing_the_last_option_deletes_the_line() {
    let mut h = swaps_harness("swaps-remove-last", vec2(412.0, 915.0), Some(cloak4_menus()));
    let n = swaps(&h).lines.len();
    let i = swaps(&h).lines.iter().position(|l| l.name == "Ardougne cloak 4").unwrap();
    search(&mut h, "Ardougne cloak 4");
    edit_line(&mut h, i);
    let at = button(&h, "Back to the game's order Farm Teleport").center();
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    let f = swaps(&h);
    assert_eq!(f.lines.len(), n - 1);
    assert!(f.lines.iter().all(|l| l.name != "Ardougne cloak 4"));
}

/// Taps "+ New swap…" and picks `name` in its add dialog (the "Use “<name>”" row).
pub(super) fn guided_add(h: &mut AppHarness, name: &str) {
    // An open panel hides the button: close it to pick another name.
    if has_button(h, "Close") {
        tap_on(h, "Close", PointerButton::Primary);
        h.run_steps(2);
    }
    tap_on(h, "+ New swap\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    super::add_tests::dialog_type(h, ADD_TITLE, name);
    tap_on(h, &format!("Use “{name}”"), PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(3);
    assert!(h.query_by_label(ADD_TITLE).is_none(), "the pick closes the dialog");
}

/// With the menus loaded, a name the game doesn't know warns under the name (Add is
/// not held back for it); a known one, or any name without the menus, doesn't.
#[test]
fn unknown_name_warns_in_new_swap() {
    use crate::swaps_state::UNKNOWN_NAME;
    let mut h = swaps_harness("swaps-unknown-name", vec2(412.0, 915.0), Some(sample_menus(2778)));
    guided_add(&mut h, "Bankerz");
    let warning = h.query_by_label(UNKNOWN_NAME).expect("the warning");
    let name = points(&h, h.get_all_by_label("Bankerz").last().unwrap().rect());
    assert!(points(&h, warning.rect()).top() >= name.bottom(), "under the name");
    guided_add(&mut h, "Banker");
    assert!(h.query_by_label(UNKNOWN_NAME).is_none(), "an NPC the menus know");
    guided_add(&mut h, "ranarr SEED");
    assert!(h.query_by_label(UNKNOWN_NAME).is_none(), "an item the item list knows");
    let mut h = swaps_harness("swaps-unknown-name-no-menus", vec2(412.0, 915.0), None);
    guided_add(&mut h, "Bankerz");
    assert!(h.query_by_label(UNKNOWN_NAME).is_none(), "no menus: nothing to check NPCs and objects against");
}

/// "+ New swap…" opens the add dialog in one tap: "Use “<text>”" first, then the name suggestions; a
/// pick closes the dialog and the panel shows the name with its menu.
#[test]
fn new_swap_opens_add_dialog_in_one_tap() {
    let mut h = swaps_harness("swaps-add-dialog", vec2(412.0, 915.0), Some(sample_menus(2778)));
    tap_on(&mut h, "+ New swap\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label(ADD_TITLE).is_some(), "one tap shows the dialog");
    assert!(h.query_by_label("Add swap").is_none() && h.query_by_label("Add…").is_none(), "no panel in between");
    super::add_tests::dialog_type(&mut h, ADD_TITLE, "ranarr");
    let use_row = points(&h, h.get_all_by_label("Use “ranarr”").last().expect("the typed name").rect());
    let seed = points(&h, h.get_all_by_label("Ranarr seed").last().expect("a suggestion").rect());
    assert!(use_row.top() < seed.top(), "the typed name comes first");
    tap_on(&mut h, "Ranarr seed", PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(3);
    assert!(h.query_by_label(ADD_TITLE).is_none(), "closed by the pick");
    assert!(h.query_by_label("Ranarr seed").is_some(), "the name is filled in");
    assert!(h.query_by_label("Add swap").is_some(), "the New swap panel is open");
    tap_on(&mut h, "Close", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label("Add swap").is_none(), "Close hides the panel");
    assert!(h.query_by_label("+ New swap\u{2026}").is_some(), "the button is back");
    tap_on(&mut h, "+ New swap\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label(ADD_TITLE).is_some(), "and opens the dialog again");
    // A tap picks and closes it: its button only cancels (SG-13).
    assert!(!has_button(&h, "Done"), "no Done");
    tap_on(&mut h, "Cancel", PointerButton::Primary);
    h.run_steps(2);
    guided_add(&mut h, "Ranarr seed");
    // Another pick: a name typed in full shows its menu.
    guided_add(&mut h, "Ardougne cloak 3");
    assert_eq!(rows(&h), ["Wear", "Monastery Teleport", "Use", "Farm Teleport", "Drop"]);
    assert!(dirty(&h).is_empty(), "nothing saved yet");
}

/// The top-most button labelled `label` (the guided add's, above the lines).
fn top_button(h: &AppHarness, label: &str) -> egui::Pos2 {
    h.query_all_by_role_and_label(Role::Button, label)
        .map(|n| points(h, n.rect()).center())
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap_or_else(|| panic!("no {label:?} button"))
}

/// Is a button labelled `label` in the guided add's panel (above its "Add swap"; the
/// lines below have chips of their own)?
fn offered(h: &AppHarness, label: &str) -> bool {
    let add = button(h, "Add swap").top();
    h.query_all_by_role_and_label(Role::Button, label).any(|n| points(h, n.rect()).bottom() <= add)
}

/// The guided add's rows, top to bottom (from their remove buttons).
fn rows(h: &AppHarness) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = h
        .get_all_by_role(Role::Button)
        .filter_map(|n| {
            let label = n.accesskit_node().label()?;
            Some((points(h, n.rect()).center().y, label.strip_prefix("Back to the game's order ")?.to_owned()))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|r| r.1).collect()
}

#[test]
fn add_swap_shows_full_menu_and_saves_order() {
    let mut h = swaps_harness("swaps-guided-add", vec2(412.0, 915.0), Some(sample_menus(2778)));
    let n = swaps(&h).lines.len();
    guided_add(&mut h, "Ardougne cloak 3");
    // The game's inventory menu, in its order: options 1..3, Use, options 4..5 (the
    // user's own line has this set: `Monastery Teleport,Wear,Use,Farm Teleport,Drop`).
    assert_eq!(rows(&h), ["Wear", "Monastery Teleport", "Use", "Farm Teleport", "Drop"]);
    // Examine is offered, not preselected; the worn menu is not mixed in.
    assert!(offered(&h, "Examine"));
    assert!(!offered(&h, "Kandarin Monastery") && !offered(&h, "Remove"));
    assert!(dirty(&h).is_empty(), "nothing saved yet");
    // Unlist Drop and add it back (to the end), then drag Farm Teleport to the top.
    let at = button(&h, "Back to the game's order Drop").center();
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert!(!rows(&h).contains(&"Drop".to_owned()));
    let drop = top_button(&h, "Drop");
    tap(&mut h, drop, PointerButton::Primary);
    h.run_steps(2);
    let from = button(&h, "Move Farm Teleport").center();
    let to = button(&h, "Move Wear").center();
    h.hover_at(from);
    h.drag_at(from);
    h.hover_at(from + vec2(0.0, -12.0));
    h.hover_at(to);
    h.hover_at(to);
    h.drop_at(to);
    h.run_steps(2);
    assert_eq!(rows(&h), ["Farm Teleport", "Wear", "Monastery Teleport", "Use", "Drop"]);
    tap_on(&mut h, "Add swap", PointerButton::Primary);
    h.run_steps(2);
    let f = swaps(&h);
    assert_eq!(f.lines.len(), n + 1);
    assert_eq!(last_named(&h, "Ardougne cloak 3"), SwapLine::from_csv("Ardougne cloak 3,Farm Teleport,Wear,Monastery Teleport,Use,Drop"));
    assert_eq!(dirty(&h), [FileKind::EntrySwaps]);
}

/// The game menus load in the background: a name picked before they arrive gets its
/// menu once they do.
#[test]
fn add_swap_menu_follows_menus_that_arrive_later() {
    let mut h = swaps_harness("swaps-guided-late-menus", vec2(412.0, 915.0), None);
    guided_add(&mut h, "Ardougne cloak 3");
    assert!(rows(&h).is_empty(), "no menus yet: nothing preselected");
    h.state_mut().as_mut().unwrap().menus.index = Some(std::sync::Arc::new(sample_menus(2778)));
    h.run_steps(2);
    assert_eq!(rows(&h), ["Wear", "Monastery Teleport", "Use", "Farm Teleport", "Drop"]);
}

/// The add dialog's suggestions come from the file on show: switching to Shift-click swaps
/// forgets the kept ones (the dialog opens empty, so a stale list could only come back
/// for the same query, line count and item list), and the alt file's names are
/// suggested.
#[test]
fn swaps_add_suggestions_follow_the_entry_alt_switch() {
    let mut h = swaps_harness("swaps-add-switch", vec2(412.0, 915.0), None);
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_swaps(s, false, |f| f.lines = vec![SwapLine::from_csv("Zulrah scales,Use")]);
    crate::test_support::edit_swaps(s, true, |f| f.lines = vec![SwapLine::from_csv("Zamorak brew,Drink")]);
    h.run_steps(2);
    let pick = |h: &mut AppHarness| {
        tap_on(h, "+ New swap\u{2026}", PointerButton::Primary);
        h.run_steps(3);
        super::add_tests::dialog_type(h, ADD_TITLE, "z");
    };
    pick(&mut h);
    // Each name is listed behind the dialog too.
    let count = |h: &AppHarness, l: &str| h.query_all_by(|n| n.label().is_some_and(|x| x == l || is_row_of(&x, l))).count();
    assert_eq!(count(&h, "Zulrah scales"), 2, "the entry file's name is suggested");
    tap_on(&mut h, "Cancel", PointerButton::Primary);
    h.run_steps(2);
    assert!(app(&h).swaps_view.suggestions_cached_for_test());
    tap_on(&mut h, "Shift-click swaps file", PointerButton::Primary);
    h.run_steps(2);
    assert!(!app(&h).swaps_view.suggestions_cached_for_test(), "forgotten on the switch");
    pick(&mut h);
    assert_eq!(count(&h, "Zamorak brew"), 2, "the alt file's name is suggested");
    assert_eq!(count(&h, "Zulrah scales"), 0, "nothing from the entry file");
}

/// The worn menu is a choice of its own: "Remove", then the worn options.
#[test]
fn add_swap_worn_menu_starts_with_remove() {
    let mut h = swaps_harness("swaps-guided-worn", vec2(412.0, 915.0), Some(sample_menus(2778)));
    guided_add(&mut h, "Banker");
    assert!(h.query_by_label("New swap: Worn").is_none(), "no worn tab for an NPC");
    guided_add(&mut h, "Ardougne cloak 3");
    tap_on(&mut h, "New swap: Worn", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(rows(&h), ["Remove", "Kandarin Monastery", "Ardougne Farm"]);
    assert!(offered(&h, "Examine") && !offered(&h, "Monastery Teleport"));
    tap_on(&mut h, "Add swap", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(last_named(&h, "Ardougne cloak 3"), SwapLine::from_csv("Ardougne cloak 3,Remove,Kandarin Monastery,Ardougne Farm"));
}

/// Teleport destinations under "Rub" can be put into the main menu line, inventory and
/// worn: offered as chips, never preselected.
#[test]
fn sub_ops_are_offered_in_both_item_menus() {
    let mut glory = osrs_menus::ItemMenus::from_ops(["", "Wear", "", "Rub", "Drop"], &["Edgeville", "Karamja"]);
    glory.sub_ops[3] = vec!["Edgeville".into(), "Karamja".into(), "Draynor Village".into()];
    let ix = osrs_menus::MenuIndex::from_parts(2778, Some(243), [("Amulet of glory(4)".into(), glory)], []);
    let mut h = swaps_harness("swaps-sub-ops", vec2(412.0, 915.0), Some(ix));
    guided_add(&mut h, "Amulet of glory(4)");
    assert_eq!(rows(&h), ["Wear", "Use", "Rub", "Drop"]);
    for o in ["Edgeville", "Karamja", "Draynor Village"] {
        assert!(offered(&h, o), "inventory: {o} offered");
    }
    let at = top_button(&h, "Draynor Village");
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(rows(&h), ["Wear", "Use", "Rub", "Drop", "Draynor Village"]);
    tap_on(&mut h, "New swap: Worn", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(rows(&h), ["Remove", "Edgeville", "Karamja"]);
    assert!(offered(&h, "Draynor Village"), "worn: offered too");
}

/// Each line's Edit and its editor's ⋯ buttons carry the line's name.
#[test]
fn repeated_buttons_are_named_swaps() {
    let mut h = swaps_harness("swaps-named-buttons", CARDS, None);
    let name = swaps(&h).lines[0].name.clone();
    assert!(has_button(&h, &format!("Edit {name}")), "Edit {name}");
    assert!(!has_button(&h, "Edit"), "no bare Edit");
    edit_line(&mut h, 0);
    assert!(has_button(&h, &format!("More for {name}")), "More for {name}");
}

/// A name that already has lines says so before a second line is added.
#[test]
fn add_swap_names_existing_lines() {
    let mut h = swaps_harness("swaps-guided-existing", vec2(412.0, 915.0), None);
    let n = swaps(&h).lines.iter().filter(|l| l.name == "Battlestaff").count();
    guided_add(&mut h, "Battlestaff");
    assert!(h.query_by_label_contains(&format!("Battlestaff already has {n} lines")).is_some());
    guided_add(&mut h, "Nobody at all");
    assert!(h.query_by_label_contains("already has").is_none());
}

#[test]
fn bank_panel_withdraw_offers_bank_set() {
    let mut h = harness("bank-swap-edit", vec2(1000.0, 720.0));
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    h.run_steps(1);
    let tab = points(&h, h.get_by_label("Bank").rect());
    click(&h, tab.center(), PointerButton::Primary);
    h.run_steps(3);
    // Magic secateurs (farming tag, column 0, row 2): a new withdraw line.
    let cell = app(&h).bank.cell_center_for_test(0, 2);
    tap(&mut h, cell, PointerButton::Primary);
    h.run_steps(2);
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    tap_on(&mut h, "Withdraw-1", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(last_named(&h, "Magic secateurs"), SwapLine::from_csv("Magic secateurs,Withdraw-1"));
    tap_on(&mut h, "Edit Magic secateurs", PointerButton::Primary);
    h.run_steps(2);
    assert!(has_button(&h, "Back to the game's order Withdraw-1"), "edit mode rows in the panel");
    for o in ["Withdraw-5", "Withdraw-10", "Withdraw-X", "Withdraw-All", "Withdraw-All-but-1", "Placeholder", "Examine"] {
        assert!(has_button(&h, o), "{o} is offered");
    }
    assert!(!has_button(&h, "Withdraw-1"), "used");
    assert!(!has_button(&h, "Deposit-All"), "a withdraw line offers the withdraw menu only");
    tap_on(&mut h, "Placeholder", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(last_named(&h, "Magic secateurs"), SwapLine::from_csv("Magic secateurs,Withdraw-1,Placeholder"));
}

/// The last line named `name` (new lines land after the name's other lines).
fn last_named(h: &AppHarness, name: &str) -> SwapLine {
    let f = swaps(h);
    f.lines.iter().rev().find(|l| l.name == name).unwrap_or_else(|| panic!("no {name} line")).clone()
}

/// Loading and saving sort the lines, so there is no "Sort A–Z" button; the action
/// bar keeps "+ New swap…".
#[test]
fn no_sort_button() {
    let mut h = swaps_harness("swaps-no-sort", vec2(412.0, 915.0), None);
    assert!(h.query_by_label_contains("Sort").is_none(), "no sort button");
    assert!(has_button(&h, "+ New swap\u{2026}"));
    let f = swaps(&h);
    let mut sorted = f.clone();
    crate::swaps_state::sort_lines(&mut sorted);
    assert_eq!(f, sorted, "shown A-Z");
    h.run_steps(2);
    assert!(dirty(&h).is_empty(), "drawing the sorted list changes nothing");
}

/// A new line from "+ New swap…" lands in its A-Z place, after the name's other lines.
#[test]
fn added_line_lands_sorted() {
    let mut h = swaps_harness("swaps-add-sorted", vec2(412.0, 915.0), Some(sample_menus(2778)));
    let n = swaps(&h).lines.len();
    // The fixture has `Banker,Bank,Talk-to,Collect`; a shorter menu is another line.
    guided_add(&mut h, "Banker");
    let at = button(&h, "Back to the game's order Collect").center();
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    tap_on(&mut h, "Add swap", PointerButton::Primary);
    h.run_steps(2);
    let f = swaps(&h);
    assert_eq!(f.lines.len(), n + 1);
    let mut sorted = f.clone();
    crate::swaps_state::sort_lines(&mut sorted);
    assert_eq!(f, sorted);
    let i = f.lines.iter().rposition(|l| l.name == "Banker").unwrap();
    assert_eq!(f.lines[i], SwapLine::from_csv("Banker,Talk-to,Bank"));
    assert_eq!(f.lines[i - 1], SwapLine::from_csv("Banker,Bank,Talk-to,Collect"), "after the name's other line");
    assert_ne!(i, f.lines.len() - 1, "not appended at the end");
}

/// The "Buy" filter tab lists the shop's stock lines (the user's `Battlestaff,Buy 50,...`).
#[test]
fn shop_filter_tab_lists_shop_lines() {
    let mut h = swaps_harness("swaps-shop-filter", vec2(360.0, 800.0), None);
    let f = swaps(&h);
    let shop: Vec<_> = f.lines.iter().filter(|l| crate::swaps_state::LineFilter::Buy.matches(l, None)).collect();
    assert!(shop.contains(&&SwapLine::from_csv("Battlestaff,Buy 50,Buy 1,Buy 5,Buy 10,Value")), "{shop:?}");
    pick_filter(&mut h, "Buy");
    h.run_steps(2);
    let count = format!("{} of {} lines", shop.len(), f.lines.len());
    assert!(h.query_by_label(&count).is_some(), "{count}");
    assert!(row_label(&h, "Battlestaff").contains("Shop \u{b7} Buy: Buy 50 first"), "the shop line's row");
}

/// "+ New swap…" with "Buy": the shop's stock menu in the game's order, Examine offered.
#[test]
fn guided_add_buy_preselects_shop_menu() {
    let mut h = swaps_harness("swaps-guided-buy", vec2(412.0, 915.0), Some(sample_menus(2778)));
    guided_add(&mut h, "Battlestaff");
    tap_on(&mut h, "New swap: Buy", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(rows(&h), ["Value", "Buy 1", "Buy 5", "Buy 10", "Buy 50"]);
    assert!(offered(&h, "Examine"));
    assert!(!offered(&h, "Withdraw-1") && !offered(&h, "Sell 1"));
    tap_on(&mut h, "New swap: Sell", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(rows(&h), ["Value", "Sell 1", "Sell 5", "Sell 10", "Sell 50"]);
    tap_on(&mut h, "Add swap", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(last_named(&h, "Battlestaff"), SwapLine::from_csv("Battlestaff,Value,Sell 1,Sell 5,Sell 10,Sell 50"));
    assert_eq!(dirty(&h), [FileKind::EntrySwaps]);
}

/// A name with a comma (the file's separator) can't be added: the form says why.
#[test]
fn comma_name_says_why() {
    let mut h = swaps_harness("swaps-comma-name", vec2(412.0, 915.0), Some(sample_menus(2778)));
    guided_add(&mut h, "Bird nest, seeds");
    assert!(h.query_by_label("A name can't contain \",\".").is_some(), "the reason");
    assert!(h.get_by_role_and_label(Role::Button, "Add swap").accesskit_node().is_disabled());
}

/// The refusal of a second deposit line names the fix: its "edit it" opens that line,
/// in place of the form.
#[test]
fn edit_it_opens_the_line() {
    let mut h = swaps_harness("swaps-edit-it", vec2(412.0, 915.0), Some(sample_menus(2778)));
    let deposit = swaps(&h).lines.iter().position(|l| l.name == "Ranarr weed").expect("the fixture's deposit line");
    guided_add(&mut h, "Ranarr weed");
    tap_on(&mut h, "New swap: Deposit", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label("Ranarr weed already has a deposit swap:").is_some());
    tap_on(&mut h, "edit it", PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(app(&h).swaps_view.editing_for_test(), Some(deposit), "that line is open");
    assert!(h.query_by_label("Add swap").is_none(), "the form is closed");
    assert!(dirty(&h).is_empty(), "nothing added");
}

/// "+ New swap…" never adds a second withdraw or deposit line for a name (2026-12-15):
/// Ranarr weed has a deposit line in the fixture.
#[test]
fn guided_add_refuses_a_second_bank_line_of_a_kind() {
    let mut h = swaps_harness("swaps-guided-bank-kind", vec2(412.0, 915.0), Some(sample_menus(2778)));
    let before = swaps(&h);
    assert_eq!(before.lines.iter().filter(|l| l.name == "Ranarr weed").count(), 1);
    guided_add(&mut h, "Ranarr weed");
    tap_on(&mut h, "New swap: Deposit", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label("Ranarr weed already has a deposit swap:").is_some() && has_button(&h, "edit it"));
    assert!(h.get_by_role_and_label(Role::Button, "Add swap").accesskit_node().is_disabled());
    tap_on(&mut h, "New swap: Withdraw", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label_contains("already has a deposit swap").is_none());
    tap_on(&mut h, "Add swap", PointerButton::Primary);
    h.run_steps(2);
    let kinds: Vec<_> = swaps(&h).lines.iter().filter(|l| l.name == "Ranarr weed").map(|l| l.options[0].clone()).collect();
    assert_eq!(kinds, ["Deposit-All", "Withdraw-1"]);
}

// ---- Item sprites on lines (Task 12m) -----------------------------------------------

#[test]
fn swap_line_shows_item_sprite_not_for_npc() {
    let menus = || {
        let rake = osrs_menus::ItemMenus::from_ops(["", "Rake", "", "", "Drop"], &[]);
        osrs_menus::MenuIndex::from_parts(1, None, [("Rake".into(), rake)], [("Rake".into(), vec!["Talk-to".into()])])
    };
    // The chip cards (Medium) and the phone's read rows.
    let cases = [("with-menus", Some(menus()), CARDS), ("no-menus", None, CARDS), ("with-menus-phone", Some(menus()), vec2(412.0, 915.0)), ("no-menus-phone", None, vec2(412.0, 915.0))];
    for (tag, menus, size) in cases {
        let _phone = (size.x < 600.0).then(crate::ui::widgets::phone_touch_for_test);
        let mut h = swaps_harness(&format!("swaps-sprite-{tag}"), size, menus);
        let ctx = h.ctx.clone();
        let a = h.state_mut().as_mut().unwrap();
        // "Rake" is an item and an NPC; Spade an item; Zzz unknown.
        crate::test_support::edit_swaps(&mut a.ws.as_mut().unwrap().session, false, |f| {
            f.lines = ["Rake,Talk-to", "Spade,Dig", "Zzz,Use", "Ranarr seed,Withdraw-5"].map(SwapLine::from_csv).into();
        });
        a.icons.insert_for_test(&ctx, 5341);
        a.icons.insert_for_test(&ctx, 952);
        a.icons.insert_for_test(&ctx, 5295);
        h.run_steps(3);
        assert!(h.query_by_label("Rake sprite").is_none(), "{tag}: an NPC line has no sprite");
        assert!(h.query_by_label("Spade sprite").is_some(), "{tag}: item line");
        assert!(h.query_by_label("Zzz sprite").is_none(), "{tag}: unknown name");
        assert!(h.query_by_label("Ranarr seed sprite").is_some(), "{tag}: bank line");
        // Names line up with or without a sprite.
        let left = |h: &AppHarness, n: &str| super::visual_tests::texts(h, |t| t == n).first().unwrap_or_else(|| panic!("{tag}: {n:?} painted")).pos.x;
        assert_eq!(left(&h, "Rake"), left(&h, "Spade"), "{tag}: aligned");
        assert_eq!(left(&h, "Zzz"), left(&h, "Spade"), "{tag}: aligned");
    }
}

#[test]
fn swaps_names_use_plain_font() {
    let mut h = swaps_harness("swaps-plain-font", vec2(412.0, 915.0), None);
    h.run_steps(2);
    let first = swaps(&h).lines[0].name.clone();
    assert_plain(&h, &first);
}

/// The header's "N of M lines" count, shown while the list is narrowed.
fn shown_count(h: &AppHarness) -> Option<String> {
    let n = h.query_all_by_label_contains(" lines").next()?;
    let a = n.accesskit_node();
    let text = a.label().or(a.value()).expect("its text");
    Some(text.strip_suffix(" lines").expect("only the count").to_owned())
}

/// Whether a line `name` is in the swaps list.
fn listed(h: &AppHarness, name: &str) -> bool {
    line_shown(h, name)
}

#[test]
fn clear_button_empties_field() {
    let mut h = swaps_harness("swaps-clear-search", vec2(412.0, 915.0), None);
    let first = swaps(&h).lines.iter().find(|l| l.name != "Battlestaff").unwrap().name.clone();
    assert_eq!(shown_count(&h), None, "no count while nothing narrows the list");
    let n = swaps(&h).lines.len();
    assert!(listed(&h, &first));
    search(&mut h, "Battlestaff");
    assert!(!listed(&h, &first), "filtered away");
    let matching = swaps(&h).lines.iter().filter(|l| l.name.to_lowercase().contains("battlestaff")).count();
    assert_eq!(shown_count(&h), Some(format!("{matching} of {n}")));
    let field = points(&h, h.get_by_role(Role::TextInput).rect());
    let x = points(&h, h.get_by_label("Clear Search names").rect());
    assert!(x.width() >= 32.0, "a 32-point wide target: {x:?}");
    // Within the field, at its right end (as tall as the field: not over other rows).
    assert!(field.expand(0.5).contains_rect(x) && (field.right() - x.right()).abs() < 0.5, "{x:?} in {field:?}");
    tap(&mut h, x.center(), PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(2);
    assert_eq!(app(&h).swaps_view.filter_for_test(), "", "the search String is emptied");
    assert_eq!(h.get_by_role(Role::TextInput).accesskit_node().value().unwrap_or_default(), "");
    assert_eq!(shown_count(&h), None, "the list shows every line again");
    assert!(listed(&h, &first), "the list shows everything again");
    assert!(h.query_by_label("Clear Search names").is_none(), "gone once empty");
    assert!(dirty(&h).is_empty(), "searching edits nothing");
}

#[test]
fn clear_button_absent_when_empty() {
    let h = swaps_harness("swaps-clear-absent", vec2(412.0, 915.0), None);
    assert!(h.get_all_by_role(Role::TextInput).next().is_some());
    assert!(h.query_by_label("Clear Search names").is_none());
}

/// The New swap panel opens in view however far the list was scrolled, and while it is open the
/// action bar has no "+ New swap…" (the panel's own controls replace it).
#[test]
fn new_swap_panel_scrolls_into_view_and_hides_its_button() {
    let mut h = swaps_harness("swaps-panel-in-view", vec2(360.0, 560.0), None);
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_swaps(s, false, |f| f.lines = (0..60).map(|i| SwapLine::from_csv(&format!("Zed {i:02},Use"))).collect());
    h.run_steps(3);
    let list = app(&h).swaps_view.list_rect_for_test();
    h.hover_at(list.center());
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -2000.0), phase: egui::TouchPhase::Move, modifiers: Default::default() });
    h.run_steps(4);
    guided_add(&mut h, "Zed 10");
    h.run_steps(3);
    let list = app(&h).swaps_view.list_rect_for_test();
    let close = points(&h, h.query_all_by_role_and_label(Role::Button, "Close").last().expect("the panel is open").rect());
    assert!(list.contains_rect(close), "the panel's first control {close:?} is in the list's view {list:?}");
    assert!(!has_button(&h, "+ New swap\u{2026}"), "no New swap button while the panel is open");
    tap_on(&mut h, "Close", PointerButton::Primary);
    h.run_steps(2);
    assert!(has_button(&h, "+ New swap\u{2026}"), "back once the panel closes");
}

/// A line says where it applies, after its name.
#[test]
fn lines_show_context() {
    let mut h = swaps_harness("swaps-context", CARDS, None);
    let f = swaps(&h);
    let dep = f.lines.iter().find(|l| l.category() == osrs_formats::Category::BankDeposit).unwrap().clone();
    search(&mut h, &dep.name);
    let name = points(&h, h.get_all_by_label(&dep.name).next().unwrap().rect());
    let label = points(&h, h.get_all_by_label("Bank \u{b7} Deposit").next().expect("the deposit line's context").rect());
    assert!(label.left() >= name.right() - 0.5 && (label.center().y - name.center().y).abs() < 1.0, "{label:?} after {name:?}");
}

#[test]
fn context_labels_by_data() {
    use crate::swaps_state::{context_label, OptionsKind as K};
    use osrs_formats::Category as C;
    assert_eq!(context_label(C::BankWithdraw, Some(K::BankWithdraw)), "Bank \u{b7} Withdraw");
    assert_eq!(context_label(C::BankDeposit, None), "Bank \u{b7} Deposit");
    assert_eq!(context_label(C::Shop, Some(K::ShopBuy)), "Shop \u{b7} Buy");
    assert_eq!(context_label(C::Shop, Some(K::ShopSell)), "Shop \u{b7} Sell");
    assert_eq!(context_label(C::Shop, None), "Shop");
    assert_eq!(context_label(C::Item, Some(K::Worn)), "Worn");
    assert_eq!(context_label(C::Item, Some(K::Any)), "Item");
    assert_eq!(context_label(C::NpcObject, Some(K::Any)), "NPC/object");
    // Moved to the bottom (a "-" option makes the line's category NPC/object): the menu decides.
    let moved = |s: &str| {
        let l = SwapLine::from_csv(s);
        (context_label(l.category(), Some(K::of_line(&l, None))), l)
    };
    assert_eq!(moved("Coal,-Withdraw-1,Withdraw-All").0, "Bank \u{b7} Withdraw");
    assert_eq!(moved("Coal,-Deposit-All").0, "Bank \u{b7} Deposit");
    assert_eq!(moved("Battlestaff,-Buy 1,Value").0, "Shop \u{b7} Buy");
    assert_eq!(moved("Battlestaff,-Sell 1,Value").0, "Shop \u{b7} Sell");
    assert_eq!(moved("Farming cape(t),-Teleport,Remove").0, "Worn");
    assert_eq!(moved("Guard,-Attack").0, "NPC/object");
    use crate::swaps_state::LineFilter as F;
    assert!(F::Withdraw.matches(&moved("Coal,-Withdraw-1,Withdraw-All").1, None));
    assert!(F::Buy.matches(&moved("Battlestaff,-Buy 1,Value").1, None));
    assert!(F::Worn.matches(&moved("Farming cape(t),-Teleport,Remove").1, None));
    assert!(!F::NpcObject.matches(&moved("Coal,-Withdraw-1,Withdraw-All").1, None));
    assert!(F::NpcObject.matches(&moved("Guard,-Attack").1, None));
}

/// Hiding an option keeps where the line applies.
#[test]
fn hiding_keeps_the_context() {
    let mut h = swaps_harness("swaps-move-context", vec2(412.0, 915.0), None);
    crate::test_support::edit_swaps(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, |f| f.lines = vec![SwapLine::from_csv("Coal,Withdraw-1,Withdraw-All")]);
    h.run_steps(2);
    let at = line_anchor(&h, "Coal").center();
    tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    tap_on(&mut h, "Hide Withdraw-1", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[0].options, ["-Withdraw-1", "Withdraw-All"]);
    assert!(row_label(&h, "Coal").starts_with("Coal, Bank \u{b7} Withdraw: "), "still a withdraw line");
    pick_filter(&mut h, "Withdraw");
    h.run_steps(2);
    assert!(h.query_by_label_contains("1 of 1 lines").is_some(), "still under the Withdraw filter");
}

/// With "+ New swap…" open no two segments or tabs share an accessible name.
#[test]
fn segments_have_distinct_names() {
    let mut h = swaps_harness("swaps-segment-names", vec2(412.0, 915.0), Some(sample_menus(2778)));
    guided_add(&mut h, "Ardougne cloak 3");
    for (_, l) in crate::ui::swaps::KINDS {
        assert_eq!(h.query_all_by_label(&format!("New swap: {l}")).count(), 1, "New swap: {l}");
    }
    show_filters(&mut h);
    for (_, l) in crate::ui::swaps::CATEGORIES {
        assert_eq!(h.query_all_by_label(&format!("Show {l}")).count(), 1, "Show {l}");
    }
    for bare in ["Withdraw", "Deposit", "Buy", "Sell"] {
        assert_eq!(h.query_all_by_label(bare).count(), 0, "{bare} is only a visible word");
    }
    assert_eq!(h.query_all_by_label("Swaps file").count(), 1);
    assert_eq!(h.query_all_by_label("Shift-click swaps file").count(), 1);
    assert_eq!(h.query_all_by_label("Swaps").count(), 1, "the screen tab");
}

/// A name that is both an item and an NPC: the NPC/object tab starts with the NPC's menu.
#[test]
fn npc_object_tab_prefers_the_npc_menu() {
    let ring = osrs_menus::ItemMenus::from_ops(["", "Wear", "Rub", "", "Drop"], &[]);
    let menus = osrs_menus::MenuIndex::from_parts(2778, Some(243), [("Guard".into(), ring)], [("Guard".into(), vec!["Attack".into(), "Pickpocket".into()])]);
    let mut h = swaps_harness("swaps-npc-tab", vec2(412.0, 915.0), Some(menus));
    guided_add(&mut h, "Guard");
    assert_eq!(rows(&h), ["Wear", "Rub", "Use", "Drop"], "the Item tab: the item's menu");
    tap_on(&mut h, "New swap: NPC/object", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(rows(&h), ["Attack", "Pickpocket"]);
}

/// The Swaps filters and the New swap tabs are the same words (All aside), in one order.
#[test]
fn filters_and_new_swap_share_words() {
    let filters: Vec<_> = crate::ui::swaps::CATEGORIES.iter().map(|(_, l)| *l).filter(|l| *l != "All").collect();
    let tabs: Vec<_> = crate::ui::swaps::KINDS.iter().map(|(_, l)| *l).collect();
    assert_eq!(filters, tabs);
    assert_eq!(filters, ["Item", "Worn", "Withdraw", "Deposit", "Buy", "Sell", "NPC/object"]);
}

#[test]
fn hide_wording() {
    let mut h = swaps_harness("swaps-move-bottom", vec2(412.0, 915.0), None);
    assert!(h.query_by_label_contains("moved to the bottom").is_none());
    assert!(h.query_by_label_contains("to move it to the bottom").is_none());
    assert!(h.query_by_label_contains("deprioritise").is_none());
    let name = swaps(&h).lines[0].name.clone();
    let at = line_anchor(&h, &name).center();
    tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    let first = swaps(&h).lines[0].options[0].clone();
    assert!(h.query_all_by_label(&format!("Hide {first}")).next().is_some(), "menu entry");
    assert!(h.query_all_by_label_contains("Deprioritise").next().is_none());
}

/// Tapping a chip opens that line's editor and changes nothing.
#[test]
fn chip_tap_opens_editor() {
    let mut h = scrolling_swaps("swaps-chip-tap");
    let before = swaps(&h);
    let name = before.lines[BANKER].name.clone();
    assert!(!has_button(&h, &format!("Back to the game's order {}", before.lines[BANKER].options[0])), "closed to begin with");
    let at = line_rects(&h, BANKER).1[1].center();
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert!(has_button(&h, "Done") && has_button(&h, &format!("More for {name}")), "the editor is open");
    assert!(has_button(&h, &format!("Back to the game's order {}", before.lines[BANKER].options[1])));
    assert!(swaps(&h) == before, "nothing moved");
    assert!(dirty(&h).is_empty());
    assert!(h.query_by_label("Choose Option").is_none());
}

/// Tapping a chip whose menu is open closes the menu and does not open the editor.
#[test]
fn tap_on_chip_with_open_menu_only_closes_it() {
    let mut h = scrolling_swaps("swaps-chip-menu-tap");
    let before = swaps(&h);
    let at = line_rects(&h, BANKER).1[1].center();
    tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some(), "menu open");
    // The menu opens at `at`: tap the chip's other end, clear of the menu's edge.
    let at = line_rects(&h, BANKER).1[1].left_center() + vec2(4.0, 0.0);
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label("Choose Option").is_none(), "menu closed");
    assert!(!has_button(&h, "Done"), "the editor did not open");
    assert!(swaps(&h) == before);
}

/// Hiding an option stays in the Choose Option menu.
#[test]
fn hide_is_in_the_menu() {
    let mut h = swaps_harness("swaps-menu-bottom", vec2(412.0, 915.0), None);
    let name = swaps(&h).lines[0].name.clone();
    let before = swaps(&h).lines[0].options.clone();
    let at = line_anchor(&h, &name).center();
    tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    tap_on(&mut h, &format!("Hide {}", before[0]), PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[0].options[0], format!("-{}", before[0]));
    assert_eq!(dirty(&h), [FileKind::EntrySwaps]);
}

/// The swaps list of chip cards (Medium), too long for its view (so it scrolls).
fn scrolling_swaps(tag: &str) -> AppHarness {
    swaps_harness(tag, vec2(CARDS.x, 800.0), None)
}

/// Line 3 of the fixture: `Banker,Bank,Talk-to,Collect`.
const BANKER: usize = 3;

/// A swipe that starts on a chip scrolls the list; nothing reorders.
#[test]
fn flick_on_chip_scrolls() {
    let mut h = scrolling_swaps("swaps-chip-flick");
    let before = swaps(&h);
    assert_eq!(before.lines[BANKER].name, "Banker");
    let from = line_rects(&h, BANKER).1[2].center();
    flick(&mut h, from, from - vec2(0.0, 150.0));
    let after = line_rects(&h, BANKER).1[2].center();
    assert!(after.y < from.y - 50.0, "the list scrolled: {from:?} -> {after:?}");
    assert!(swaps(&h) == before, "nothing moved");
    assert!(dirty(&h).is_empty());
}

/// Held still for 0.25 s, a chip is picked up and dropped on another.
#[test]
fn hold_then_drag_chip_reorders() {
    let mut h = scrolling_swaps("swaps-chip-hold-drag");
    let chips = line_rects(&h, BANKER).1;
    finger_drag(&mut h, chips[2].center(), chips[0].center(), 3);
    assert_eq!(swaps(&h).lines[BANKER].options, ["Collect", "Bank", "Talk-to"]);
    assert!(h.query_by_label("Choose Option").is_none(), "a drag is not a hold");
}

/// "Swaps: hold before dragging (ms, touch screens)" at 0: a swipe on a chip drags it at once, and one
/// that starts off the chips (on the line's name) still scrolls; with the bank's at 0
/// instead, a swipe on a chip still scrolls.
#[test]
fn swaps_hold_zero_drags_chips_at_once() {
    use crate::settings::DragHold;
    let mut h = scrolling_swaps("swaps-hold-off-bank");
    h.state_mut().as_mut().unwrap().display.settings.bank_drag_hold = DragHold::from_ms(0).unwrap();
    h.run_steps(2);
    let before = swaps(&h);
    let chips = line_rects(&h, BANKER).1;
    finger_drag(&mut h, chips[2].center(), chips[0].center(), 0);
    assert!(swaps(&h) == before, "the bank's setting leaves the chips alone");
    let mut h = scrolling_swaps("swaps-hold-off");
    h.state_mut().as_mut().unwrap().display.settings.swaps_drag_hold = DragHold::from_ms(0).unwrap();
    h.run_steps(2);
    let before = swaps(&h);
    let from = line_rects(&h, BANKER).0.center();
    flick(&mut h, from, from - vec2(0.0, 150.0));
    let after = line_rects(&h, BANKER).0.center();
    assert!(after.y < from.y - 50.0, "a swipe off the chips scrolls: {from:?} -> {after:?}");
    assert!(swaps(&h) == before, "nothing moved");
    let chips = line_rects(&h, BANKER).1;
    finger_drag(&mut h, chips[2].center(), chips[0].center(), 0);
    assert_eq!(swaps(&h).lines[BANKER].options, ["Collect", "Bank", "Talk-to"], "dragged at once");
}

/// Held for 0.8 s (past the menu's 0.5 s), then moved: the chip is still dragged, and
/// no menu opens.
#[test]
fn long_hold_then_drag_chip_reorders() {
    let mut h = scrolling_swaps("swaps-chip-long-hold-drag");
    let chips = line_rects(&h, BANKER).1;
    finger_drag(&mut h, chips[2].center(), chips[0].center(), 8);
    assert_eq!(swaps(&h).lines[BANKER].options, ["Collect", "Bank", "Talk-to"]);
    assert!(h.query_by_label("Choose Option").is_none(), "a hold that moves is a drag");
}

/// In edit mode, a swipe that starts on a row's drag handle scrolls; nothing reorders.
/// (The phone's page of the 7-option Battlestaff line, low enough to scroll.)
#[test]
fn flick_on_handle_scrolls() {
    // Low enough that the editor's page scrolls well past the flick (the one-row top bar
    // and the navigation leave it more room than 480 could use).
    let mut h = swaps_harness("swaps-handle-flick", vec2(412.0, 440.0), None);
    let i = swaps(&h).lines.iter().position(|l| l.name == "Battlestaff").unwrap();
    search(&mut h, "Battlestaff");
    edit_line(&mut h, i);
    let before = swaps(&h);
    let from = button(&h, "Move Deposit-1").center();
    flick(&mut h, from, from - vec2(0.0, 150.0));
    let after = button(&h, "Move Deposit-1").center();
    assert!(after.y < from.y - 50.0, "the list scrolled: {from:?} -> {after:?}");
    assert!(swaps(&h) == before, "nothing moved");
}

/// In edit mode, a held handle drags its row.
#[test]
fn hold_then_drag_handle_reorders() {
    let mut h = scrolling_swaps("swaps-handle-hold-drag");
    edit_line(&mut h, BANKER);
    let (from, to) = (button(&h, "Move Collect").center(), button(&h, "Move Bank").center());
    finger_drag(&mut h, from, to, 3);
    assert_eq!(swaps(&h).lines[BANKER].options, ["Collect", "Bank", "Talk-to"]);
}

/// Escape during a mouse drag of a chip cancels the drag: nothing moves and another
/// line's editor (opened first) stays open.
#[test]
fn escape_during_a_chip_drag_moves_nothing() {
    let mut h = swaps_harness("swaps-escape-drag", vec2(1000.0, 720.0), None);
    edit_line(&mut h, 0);
    let before = swaps(&h);
    let chips = line_rects(&h, BANKER).1;
    let (from, to) = (chips[2].center(), chips[0].center());
    h.hover_at(from);
    h.drag_at(from);
    h.hover_at(from + vec2(12.0, 0.0));
    h.hover_at(to);
    h.run_steps(1);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    h.drop_at(to);
    h.run_steps(2);
    assert!(swaps(&h) == before, "nothing moved");
    assert!(has_button(&h, "Done"), "the editor stays open");
}

/// A long name ends in "…" so where the line applies and its ✎ stay on the name's row
/// (the full name in its tooltip), at the narrowest width with cards (Medium's least).
#[test]
fn long_name_keeps_pencil_on_row() {
    let long = "Zamorakian hasta of the very long name that never fits on a phone";
    let mut h = swaps_harness("swaps-long-name", vec2(600.0, 800.0), None);
    crate::test_support::edit_swaps(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, |f| f.lines = vec![SwapLine::from_csv(&format!("{long},Use"))]);
    h.run_steps(2);
    let name = points(&h, h.get_all_by_label(long).next().expect("the name, read out whole").rect());
    let pencil = button(&h, &format!("Edit {long}"));
    let context = h
        .get_all_by_label("Item")
        .map(|n| points(&h, n.rect()))
        .min_by(|a, b| (a.center().y - name.center().y).abs().total_cmp(&(b.center().y - name.center().y).abs()))
        .expect("where it applies");
    // The name's centre line runs through the ✎'s slot, which (on the phone) ends with the
    // 40 name band and reaches up into the card's margin.
    let mid = name.center().y;
    assert!(pencil.top() < mid && pencil.bottom() > mid && pencil.bottom() - mid <= widgets_row_half() + 0.5, "the ✎ {pencil:?} is on the name row {name:?}");
    assert!((context.center().y - name.center().y).abs() < 1.0, "so is the context {context:?}");
    assert!(pencil.right() <= 600.0, "on screen: {pencil:?}");
    let at = name.center();
    h.hover_at(at);
    h.run_steps(30);
    assert!(h.query_all_by_label(long).count() >= 2, "the full name in a tooltip");
}

// ---- One card per line ------------------------------------------------------------------

/// Four lines with distinct names: one withdraw line, a worn, an NPC and an item line.
const CARD_LINES: [&str; 4] = ["Coal,Withdraw-1,Withdraw-All", "Ardougne cloak 4,Farm Teleport,Kandarin Monastery", "Banker,Bank,Talk-to,Collect", "Rune pouch,Open,Empty"];

/// The swaps screen at `size` on the phone, its file [`CARD_LINES`].
fn card_harness(tag: &str, size: egui::Vec2) -> AppHarness {
    let mut h = swaps_harness(tag, size, None);
    crate::test_support::edit_swaps(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, |f| {
        f.lines = CARD_LINES.iter().map(|l| SwapLine::from_csv(l)).collect();
    });
    h.remove_cursor();
    h.run_steps(2);
    h
}

/// The rects (points) of line `l`'s name, its "Edit {name}" and its chips.
pub(super) fn line_parts(h: &AppHarness, l: &SwapLine) -> Vec<Rect> {
    let mut out = vec![points(h, h.get_all_by_label(&l.name).next().expect("the name").rect())];
    out.push(button(h, &format!("Edit {}", l.name)));
    for (k, o) in l.options.iter().enumerate() {
        let kind = crate::ui::swaps::chip_kind(&l.options, k);
        let shown = o.strip_prefix('-').unwrap_or(o);
        let name = crate::ui::widgets::chip_name(shown, kind);
        out.push(points(h, h.get_all_by_label(&name).next().unwrap_or_else(|| panic!("no chip {name:?}")).rect()));
    }
    out
}

/// The painted boxes with a PANEL fill and a BORDER edge (the line cards).
pub(super) fn panel_boxes(h: &AppHarness) -> Vec<Rect> {
    super::bank_tests::flat_shapes(h)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) if r.fill == theme::PANEL && r.stroke.color == theme::BORDER && r.stroke.width > 0.0 => Some(r.rect),
            _ => None,
        })
        .collect()
}

/// The smallest PANEL card holding all of `parts`.
pub(super) fn card_of(h: &AppHarness, parts: &[Rect]) -> Rect {
    panel_boxes(h)
        .into_iter()
        .filter(|c| parts.iter().all(|p| c.expand(0.5).contains_rect(*p)))
        .min_by(|a, b| a.area().total_cmp(&b.area()))
        .unwrap_or_else(|| panic!("no card holds {parts:?}"))
}

#[test]
fn each_line_is_a_card() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let h = card_harness("swaps-cards", CARDS);
    let f = swaps(&h);
    let cards: Vec<Rect> = f.lines[..3].iter().map(|l| card_of(&h, &line_parts(&h, l))).collect();
    for (k, l) in f.lines[..3].iter().enumerate() {
        for (j, other) in f.lines.iter().enumerate().filter(|&(j, _)| j != k) {
            let name = points(&h, h.get_all_by_label(&other.name).next().unwrap().rect());
            assert!(!cards[k].contains_rect(name), "{:?}'s card {:?} holds line {j} too", l.name, cards[k]);
        }
    }
    for w in cards.windows(2) {
        assert!(!w[0].intersects(w[1]), "the cards {:?} and {:?} overlap", w[0], w[1]);
        let gap = w[1].top() - w[0].bottom();
        assert!((gap - theme::SPACE_S).abs() <= 0.5, "cards SPACE_S apart: {gap} between {:?} and {:?}", w[0], w[1]);
    }
    let rules: Vec<_> = super::bank_tests::flat_shapes(&h)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::LineSegment { points: [a, b], .. } if (a.y - b.y).abs() < 0.5 => Some((a, b)),
            _ => None,
        })
        .filter(|(a, _)| cards.windows(2).any(|w| a.y >= w[0].bottom() - 0.5 && a.y <= w[1].top() + 0.5))
        .collect();
    assert!(rules.is_empty(), "no separator between the cards: {rules:?}");
}

#[test]
fn pencil_is_unboxed_at_the_row_end() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let h = card_harness("swaps-pencil-unboxed", CARDS);
    let l = swaps(&h).lines[1].clone();
    let pencil = button(&h, &format!("Edit {}", l.name));
    assert!((pencil.width() - 48.0).abs() <= 0.5 && (pencil.height() - 48.0).abs() <= 0.5, "a 48 x 48 slot: {pencil:?}");
    let boxed: Vec<_> = super::bank_tests::flat_shapes(&h)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.stroke.color.a() > 0 && pencil.expand(1.0).contains_rect(r.rect) && r.rect.contains(pencil.center()) => Some(r.rect),
            _ => None,
        })
        .collect();
    assert!(boxed.is_empty(), "no box around the pencil: {boxed:?}");
    let card = card_of(&h, &line_parts(&h, &l));
    let inner_right = card.right() - 1.0 - theme::SPACE_S;
    assert!((inner_right - pencil.right()).abs() <= theme::SPACE_S, "the ✎ {pencil:?} ends the row of {card:?}");
}

/// Half the band a card's name sits in.
fn widgets_row_half() -> f32 {
    crate::ui::widgets::row_touch().max(crate::ui::widgets::ROW_ICON) / 2.0
}

/// The rects (points) of the nodes read out as `names`, in order.
fn rects_of(h: &AppHarness, names: impl IntoIterator<Item = String>) -> Vec<Rect> {
    names.into_iter().map(|n| points(h, h.get_all_by_label(&n).next().unwrap_or_else(|| panic!("no {n:?}")).rect())).collect()
}

/// The distinct centre heights of `rects`, top to bottom.
fn row_centres(rects: &[Rect]) -> Vec<f32> {
    let mut ys: Vec<f32> = rects.iter().map(|r| r.center().y).collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    ys
}

/// UX step 6 ruling: on the phone, wrapped chip rows, wrapped filter-pill rows and a
/// card's name band are 40 apart, their hit slots fill those 40-high bands and never
/// overlap; the ✎ keeps its 48 x 48, inside the card.
#[test]
fn wrapped_rows_are_40_apart() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = swaps_harness("swaps-rows-40", CARDS, None);
    crate::test_support::edit_swaps(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, |f| {
        f.lines = ["Battlestaff,Deposit-All,Deposit-5,Deposit-10,Deposit-14,Deposit-X,Deposit-1,Wield", "Coal,Withdraw-1"].map(SwapLine::from_csv).into();
    });
    h.remove_cursor();
    h.run_steps(2);
    let l = swaps(&h).lines[0].clone();
    let parts = line_parts(&h, &l);
    let (name, pencil, chips) = (parts[0], parts[1], &parts[2..]);
    let rows = row_centres(chips);
    assert!(rows.len() >= 2, "the chips wrap: {chips:?}");
    assert!((rows[0] - name.center().y - 40.0).abs() <= 0.5, "name → chips 40 apart: name {name:?}, chip rows {rows:?}");
    assert!((rows[1] - rows[0] - 40.0).abs() <= 0.5, "chip rows 40 apart: {rows:?}");
    for c in chips {
        assert!((c.height() - 40.0).abs() <= 0.5 && c.width() >= 48.0 - 0.5, "a chip's slot fills its 40 band, 48 wide at least: {c:?}");
    }
    assert!(pencil.width() >= 48.0 - 0.5 && pencil.height() >= 48.0 - 0.5, "the ✎ keeps 48: {pencil:?}");
    card_of(&h, &parts);
    let mut slots = chips.to_vec();
    slots.push(pencil);
    for (i, a) in slots.iter().enumerate() {
        for b in &slots[i + 1..] {
            assert!(!a.shrink(0.5).intersects(b.shrink(0.5)), "{a:?} and {b:?} overlap");
        }
    }
    // The filter pills, on the phone's width (they wrap there).
    drop(h);
    let mut h = swaps_harness("swaps-rows-40-pills", vec2(412.0, 915.0), None);
    show_filters(&mut h);
    let pills = rects_of(&h, crate::ui::swaps::CATEGORIES.iter().map(|(_, l)| format!("Show {l}")));
    let rows = row_centres(&pills);
    assert!(rows.len() >= 2, "the pills wrap: {pills:?}");
    assert!((rows[1] - rows[0] - 40.0).abs() <= 0.5, "pill rows 40 apart: {rows:?}");
    for p in &pills {
        assert!((p.height() - 40.0).abs() <= 0.5 && p.width() >= 48.0 - 0.5, "a pill's slot fills its 40 band: {p:?}");
    }
}

/// On the phone the search sits above the filters and, with the filter button at its
/// row's end, spans the list's width (on the desktop it stays beside the filters, at
/// most 320 wide).
#[test]
fn phone_search_spans_the_width() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let h = card_harness("swaps-search-width", vec2(412.0, 915.0));
    let field = h.get_all_by_role(Role::TextInput).map(|n| points(&h, n.rect())).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    let card = line_anchor(&h, &swaps(&h).lines[0].name);
    let (button, _) = filter_button(&h, "Filter: All").expect("the filter button");
    let gap = h.ctx.global_style().spacing.item_spacing.x;
    assert!((field.left() - card.left()).abs() <= 0.5 && (button.right() - card.right()).abs() <= 0.5, "the search {field:?} and the button {button:?} span the rows' width {card:?}");
    assert!((button.left() - field.right() - gap).abs() <= 0.5, "the search runs up to the button: {field:?} {button:?}");
}

/// The folded filter button is painted as tall as the search field, top and bottom edges
/// level with it, its hit area still at least a touch slot and clear of the field.
#[test]
fn filter_button_matches_the_search_field() {
    for (tag, phone, size) in [("swaps-filter-h-phone", true, vec2(412.0, 915.0)), ("swaps-filter-h-desktop", false, vec2(1280.0, 800.0))] {
        let _phone = phone.then(crate::ui::widgets::phone_touch_for_test);
        let h = card_harness(tag, size);
        let field = h.get_all_by_role(Role::TextInput).map(|n| points(&h, n.rect())).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        let painted = crate::ui::widgets::painted_for_test(&h.ctx).into_iter().find(|(n, _)| n == "Filter: All").expect("the painted button").1;
        let (slot, _) = filter_button(&h, "Filter: All").expect("the filter button");
        assert!((painted.height() - field.height()).abs() <= 0.5, "{tag}: painted {painted:?} vs field {field:?}");
        assert!((painted.top() - field.top()).abs() <= 0.5 && (painted.bottom() - field.bottom()).abs() <= 0.5, "{tag}: edges level: {painted:?} vs {field:?}");
        let touch = crate::ui::widgets::min_touch();
        assert!(slot.height() >= touch - 0.5 && slot.width() >= touch - 0.5, "{tag}: hit area {slot:?}");
        assert!(!slot.shrink(0.5).intersects(field.shrink(0.5)), "{tag}: {slot:?} overlaps {field:?}");
    }
}

/// Shows the filter pills if they are folded (the phone), as a tap on their button does.
pub(super) fn show_filters(h: &mut AppHarness) {
    if h.query_by_label("Show All").is_none() {
        let b = h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Filter: "))).next().expect("the filter button");
        let at = points(h, b.rect()).center();
        tap(h, at, PointerButton::Primary);
        h.run_steps(2);
    }
}

/// Picks the filter `label`, showing the pills first if they are folded.
pub(super) fn pick_filter(h: &mut AppHarness, label: &str) {
    show_filters(h);
    tap_on(h, &format!("Show {label}"), PointerButton::Primary);
}

/// A hidden ("-") option keeps its place, dimmed and struck through; the left-click is
/// the first option shown in the game's menu. Its row's eye shows it again.
#[test]
fn hidden_options_stay_in_place_struck_through() {
    let mut h = card_harness("swaps-hidden", CARDS);
    crate::test_support::edit_swaps(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, |f| {
        f.lines[0] = SwapLine::from_csv("Coal,-Withdraw-1,Withdraw-All,Withdraw-5");
    });
    h.run_steps(2);
    // The chips, in the file's order: the hidden one first, the left-click after it.
    let names = ["Withdraw-1, hidden", "Withdraw-All, left-click", "Withdraw-5"];
    let xs: Vec<f32> = names.iter().map(|n| points(&h, h.get_by_label(n).rect()).left()).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "in place: {xs:?}");
    let struck = |h: &AppHarness, text: &str| {
        super::visual_tests::texts(h, |t| t.contains(text)).iter().any(|t| t.galley.job.sections.iter().any(|s| s.format.strikethrough.width > 0.0 && t.galley.job.text[s.byte_range.start.0..s.byte_range.end.0].contains(text)))
    };
    assert!(struck(&h, "Withdraw-1"), "the hidden chip is struck through");
    assert!(!struck(&h, "Withdraw-All"));
    edit_line(&mut h, 0);
    assert!(h.query_by_label("The first shown option is the left-click.").is_some(), "the first is hidden");
    assert!(h.query_by_label("The first is the left-click.").is_none());
    assert!(has_button(&h, "Show Withdraw-1 in the game's menu"), "a crossed-out eye");
    assert!(has_button(&h, "Hide Withdraw-All in the game's menu"));
    assert!(struck(&h, "Withdraw-1"), "the hidden row is struck through");
    let rows: Vec<f32> = ["Withdraw-1", "Withdraw-All", "Withdraw-5"].iter().map(|o| points(&h, h.get_all_by_label(o).find(|n| n.accesskit_node().role() == Role::Label).unwrap().rect()).top()).collect();
    assert!(rows.windows(2).all(|w| w[0] < w[1]), "rows in place: {rows:?}");
    for o in ["Withdraw-All", "Withdraw-5"] {
        tap_on(&mut h, &format!("Hide {o} in the game's menu"), PointerButton::Primary);
        h.run_steps(2);
    }
    assert_eq!(swaps(&h).lines[0].options, ["-Withdraw-1", "-Withdraw-All", "-Withdraw-5"], "only the prefixes changed");
    assert!(h.query_by_label("All options are hidden.").is_some());
    assert!(h.query_by_label("The first shown option is the left-click.").is_none());
    tap_on(&mut h, "Show Withdraw-5 in the game's menu", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[0].options, ["-Withdraw-1", "-Withdraw-All", "Withdraw-5"]);
}

/// The filter button of the swaps list, if shown: its node's rect and expanded state.
fn filter_button(h: &AppHarness, name: &str) -> Option<(Rect, Option<bool>)> {
    h.query_by_role_and_label(Role::Button, name).map(|n| (points(h, n.rect()), n.accesskit_node().data().is_expanded()))
}

fn pills_shown(h: &AppHarness) -> bool {
    h.query_by_label("Show Withdraw").is_some()
}

/// On the phone the filters fold behind one button at the right end of the search's
/// row, reading the filter in use; a tap shows the pills, picking one applies it and
/// folds them again, and a second tap folds them too.
#[test]
fn phone_filters_fold_behind_one_button() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = card_harness("swaps-filter-fold", vec2(412.0, 915.0));
    assert!(!pills_shown(&h), "folded at first");
    let (b, expanded) = filter_button(&h, "Filter: All").expect("the filter button");
    assert_eq!(expanded, Some(false));
    assert!(b.height() >= 48.0 - 0.5 && b.width() >= 48.0 - 0.5, "a touch target: {b:?}");
    assert!(!super::visual_tests::texts(&h, |t| t == "All \u{23f7}").is_empty(), "it reads the filter in use");
    let field = h.get_all_by_role(Role::TextInput).map(|n| points(&h, n.rect())).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    let card = line_anchor(&h, &swaps(&h).lines[0].name);
    assert!((field.center().y - b.center().y).abs() <= 1.0, "on the search's row: {field:?} {b:?}");
    assert!(field.right() <= b.left() + 0.5 && (b.right() - card.right()).abs() <= 0.5, "at its right end: {field:?} {b:?} {card:?}");
    tap_on(&mut h, "Filter: All", PointerButton::Primary);
    h.run_steps(2);
    assert!(pills_shown(&h), "a tap shows the pills");
    assert_eq!(filter_button(&h, "Filter: All").unwrap().1, Some(true));
    pick_filter(&mut h, "Withdraw");
    h.run_steps(2);
    assert!(!pills_shown(&h), "picking one folds them");
    assert_eq!(filter_button(&h, "Filter: Withdraw").expect("named by the filter").1, Some(false));
    assert!(!super::visual_tests::texts(&h, |t| t == "Withdraw \u{23f7}").is_empty());
    assert!(h.query_by_label_contains("1 of 4 lines").is_some(), "applied");
    tap_on(&mut h, "Filter: Withdraw", PointerButton::Primary);
    h.run_steps(2);
    assert!(pills_shown(&h));
    tap_on(&mut h, "Filter: Withdraw", PointerButton::Primary);
    h.run_steps(2);
    assert!(!pills_shown(&h), "a second tap folds them");
}

/// The filter button takes the focus; Enter and Space show and fold the pills.
#[test]
fn filter_button_by_keyboard() {
    let mut h = card_harness("swaps-filter-keys", vec2(412.0, 915.0));
    for (key, open) in [(egui::Key::Enter, true), (egui::Key::Space, false), (egui::Key::Space, true), (egui::Key::Enter, false)] {
        h.get_by_role_and_label(Role::Button, "Filter: All").focus();
        h.run_steps(1);
        h.key_press(key);
        h.run_steps(2);
        assert_eq!(pills_shown(&h), open, "{key:?}");
    }
}

/// On the Expanded layout (the desktop) the pills stay open unless folded.
#[test]
fn expanded_filters_start_open() {
    let mut h = card_harness("swaps-filter-expanded", vec2(1280.0, 800.0));
    assert!(pills_shown(&h), "open by default");
    assert_eq!(filter_button(&h, "Filter: All").expect("the button").1, Some(true));
    pick_filter(&mut h, "Withdraw");
    h.run_steps(2);
    assert!(pills_shown(&h), "picking one keeps them open here");
    tap_on(&mut h, "Filter: Withdraw", PointerButton::Primary);
    h.run_steps(2);
    assert!(!pills_shown(&h), "the button folds them");
}

/// At 360 wide the search and the button share the row without running off it, folded
/// or open, on both tabs.
#[test]
fn filter_row_fits_360() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = card_harness("swaps-filter-360", vec2(360.0, 800.0));
    for tab in ["Swaps file", "Shift-click swaps file"] {
        tap_on(&mut h, tab, PointerButton::Primary);
        h.run_steps(2);
        let (b, _) = filter_button(&h, "Filter: All").unwrap_or_else(|| panic!("{tab}: the button"));
        assert!(b.right() <= 360.0 + 0.5, "{tab}: {b:?}");
        let out = super::layout_tests::overflows(&h, tab);
        assert!(out.is_empty(), "{}", out.join("\n"));
        tap_on(&mut h, "Filter: All", PointerButton::Primary);
        h.run_steps(2);
        assert!(pills_shown(&h), "{tab}");
        let out = super::layout_tests::overflows(&h, tab);
        assert!(out.is_empty(), "{}", out.join("\n"));
        tap_on(&mut h, "Filter: All", PointerButton::Primary);
        h.run_steps(2);
    }
}

#[test]
fn hint_shows_only_the_count_while_narrowed() {
    let mut h = card_harness("swaps-hint-count", vec2(412.0, 915.0));
    crate::test_support::edit_swaps(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, |f| f.lines.truncate(1));
    h.run_steps(2);
    assert!(h.query_by_label_contains("lines").is_none(), "no count with nothing narrowing the list");
    pick_filter(&mut h, "Withdraw");
    h.run_steps(2);
    let count = h.get_by_label_contains("lines").accesskit_node();
    assert_eq!(count.label().or(count.value()).as_deref(), Some("1 of 1 lines"));
    assert!(h.query_by_label_contains("Tap a swap").is_none() && h.query_by_label_contains("Click a line").is_none());
}

#[test]
fn long_name_card_keeps_context_and_pencil_on_screen() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let long = "W".repeat(60);
    let mut h = card_harness("swaps-long-card", vec2(600.0, 800.0));
    crate::test_support::edit_swaps(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, |f| f.lines[0].name = long.clone());
    h.run_steps(2);
    let name = points(&h, h.get_all_by_label(&long).next().expect("the name, read out whole").rect());
    let pencil = button(&h, &format!("Edit {long}"));
    let context = points(&h, h.get_all_by_label("Bank \u{b7} Withdraw").next().expect("where it applies").rect());
    // The name's centre line runs through the ✎'s slot, which (on the phone) ends with the
    // 40 name band and reaches up into the card's margin.
    let mid = name.center().y;
    assert!(pencil.top() < mid && pencil.bottom() > mid && pencil.bottom() - mid <= widgets_row_half() + 0.5, "the ✎ {pencil:?} is on the name row {name:?}");
    assert!((context.center().y - name.center().y).abs() < 1.0, "so is the context {context:?}");
    let parts = line_parts(&h, &swaps(&h).lines[0]);
    let card = card_of(&h, &[parts.as_slice(), &[context]].concat());
    assert!(card.right() <= 600.0, "the card is on screen: {card:?}");
    let out = super::layout_tests::overflows(&h, "long name card");
    assert!(out.is_empty(), "{out:#?}");
}

// ---- The line editor ------------------------------------------------------------------

/// The phone's page for the 7-option Battlestaff deposit line, its line number.
fn battlestaff_page(tag: &str) -> (AppHarness, usize) {
    let mut h = swaps_harness(tag, vec2(412.0, 915.0), None);
    let i = swaps(&h).lines.iter().position(|l| l.name == "Battlestaff" && l.options.len() == 7).unwrap();
    search(&mut h, "Battlestaff");
    edit_line(&mut h, i);
    assert!(has_button(&h, "Back to swaps"), "the editor's page is open");
    (h, i)
}

/// The painted row (its Label node) of option `o` holding `at`.
fn option_row_rect(h: &AppHarness, o: &str, at: egui::Pos2) -> Rect {
    h.get_all_by_label(o)
        .filter(|n| n.accesskit_node().role() == Role::Label)
        .map(|n| points(h, n.rect()))
        .find(|r| r.contains(at))
        .unwrap_or_else(|| panic!("no row of {o:?} at {at:?}"))
}

#[test]
fn option_rows_are_compact() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let (h, i) = battlestaff_page("swaps-compact-rows");
    let options = swaps(&h).lines[i].options.clone();
    let mut slots: Vec<Rect> = Vec::new();
    for text in &options {
        let o = text.strip_prefix('-').unwrap_or(text);
        let dash = if text.starts_with('-') { format!("Show {o} in the game's menu") } else { format!("Hide {o} in the game's menu") };
        let cells = [button(&h, &format!("Move {o}")), button(&h, &dash), button(&h, &format!("Back to the game's order {o}"))];
        let row = option_row_rect(&h, o, cells[0].center());
        assert!((row.height() - theme::CONTROL_L).abs() <= 0.5, "{o}: the row is painted {row:?}");
        let slot = Rect::from_center_size(row.center(), vec2(row.width(), 48.0));
        for c in cells {
            assert!((c.width() - 48.0).abs() <= 0.5 && (c.height() - 48.0).abs() <= 0.5, "{o}: a 48 x 48 cell {c:?}");
            assert!(slot.expand(0.5).contains_rect(c), "{o}: the cell {c:?} is inside the row's slot {slot:?}");
        }
        slots.push(slot);
    }
    for w in slots.windows(2) {
        let d = w[1].center().y - w[0].center().y;
        assert!((d - 48.0).abs() <= 0.5, "the slots are 48 apart: {d}");
    }
    let rules: Vec<_> = super::bank_tests::flat_shapes(&h)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::LineSegment { points: [a, b], .. } if (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() >= theme::CONTROL_L / 2.0 => Some((a, b)),
            _ => None,
        })
        .filter(|(a, b)| slots.iter().any(|s| s.contains(*a) && s.contains(*b)))
        .collect();
    assert!(rules.is_empty(), "no dividers in a row: {rules:?}");
}

/// Presses "More for {name}" and its "Delete line {name}": the line goes, with the
/// Undo snack. Before that no "Delete line {name}" shows.
fn delete_through_more(h: &mut AppHarness, name: &str, at: &str) {
    let before = swaps(h).lines.len();
    assert!(h.query_by_label(&format!("Delete line {name}")).is_none(), "{at}: no Delete line before the ⋯ is pressed");
    tap_on(h, &format!("More for {name}"), PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some(), "{at}: the ⋯ opened its menu");
    tap_on(h, &format!("Delete line {name}"), PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(swaps(h).lines.len(), before - 1, "{at}: the line is gone");
    assert!(h.query_by_label(&format!("Removed \"{name}\"")).is_some(), "{at}: the snack");
    assert!(h.query_by_role_and_label(Role::Button, &format!("Undo Removed \"{name}\"")).is_some(), "{at}: its Undo");
}

#[test]
fn delete_line_is_in_the_more_menu() {
    // The phone's page.
    let (mut h, i) = battlestaff_page("swaps-more-page");
    let name = swaps(&h).lines[i].name.clone();
    delete_through_more(&mut h, &name, "page");
    // The pane beside the list.
    let mut h = swaps_harness("swaps-more-pane", vec2(1000.0, 800.0), None);
    edit_line(&mut h, 0);
    let name = swaps(&h).lines[0].name.clone();
    assert!(has_button(&h, "Done"), "the pane is open");
    delete_through_more(&mut h, &name, "pane");
    // The bank panel.
    let mut h = super::bank_tests::secateurs_panel_at("swaps-more-bank", vec2(420.0, 900.0), &["Magic secateurs,Withdraw-1"]);
    tap_on(&mut h, "Edit Magic secateurs", PointerButton::Primary);
    h.run_steps(2);
    assert!(has_button(&h, "Done"), "the bank panel's editor is open");
    delete_through_more(&mut h, "Magic secateurs", "bank panel");
}

#[test]
fn editor_notes_and_available_chips() {
    let mut h = swaps_harness("swaps-editor-notes", vec2(412.0, 915.0), Some(cloak4_menus()));
    let i = swaps(&h).lines.iter().position(|l| l.name == "Ardougne cloak 4").unwrap();
    search(&mut h, "Ardougne cloak 4");
    edit_line(&mut h, i);
    let note = points(&h, h.get_by_label("The first is the left-click.").rect());
    let first = button(&h, "Move Farm Teleport");
    assert!(note.bottom() <= first.top() + 0.5, "the note {note:?} is above the first row {first:?}");
    assert!(h.query_by_label("Not listed (game's order)").is_some(), "the section's label");
    assert!(h.query_by_label("Available options").is_none(), "the old label is gone");
    let custom = button(&h, "+ custom");
    let dashes = super::bank_tests::flat_shapes(&h)
        .into_iter()
        .filter(|s| matches!(s, egui::Shape::LineSegment { points: [a, b], .. } if custom.contains(*a) && custom.contains(*b)))
        .count();
    assert!(dashes >= 8, "+ custom has a dashed edge: {dashes} dashes");
}

#[test]
fn page_header_names_line_and_context() {
    let (h, i) = battlestaff_page("swaps-page-header");
    let name = swaps(&h).lines[i].name.clone();
    let back = button(&h, "Back to swaps");
    let title = h
        .get_all_by_label(&name)
        .filter(|n| n.accesskit_node().role() == Role::Label)
        .map(|n| points(&h, n.rect()))
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the name");
    let context = points(&h, h.get_all_by_label("Bank \u{b7} Deposit").next().expect("the context").rect());
    let more = button(&h, &format!("More for {name}"));
    for (what, r) in [("name", title), ("context", context), ("⋯", more)] {
        assert!((r.center().y - back.center().y).abs() <= 1.0, "the {what} {r:?} is on the ← row {back:?}");
    }
    assert!(more.right() > context.right(), "the ⋯ is at the right");
}

/// Opens the Choose Option menu of the edit-mode row of option `o` (its ≡ handle).
fn option_menu(h: &mut AppHarness, o: &str) {
    h.run_steps(8); // the open line scrolls into view first
    let at = button(h, &format!("Move {o}")).center();
    tap(h, at, PointerButton::Secondary);
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some(), "the menu of {o} opened");
}

/// The Battlestaff deposit line (7 options) open in edit mode on the phone.
fn battlestaff_in_edit(tag: &str) -> (AppHarness, usize) {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = swaps_harness(tag, vec2(412.0, 915.0), None);
    let i = swaps(&h).lines.iter().position(|l| l.name == "Battlestaff" && l.options.len() == 7).unwrap();
    search(&mut h, "Battlestaff");
    edit_line(&mut h, i);
    (h, i)
}

/// An option row's menu moves it up one place, as one undo step (U3: no drag needed).
#[test]
fn option_menu_moves_an_option_up() {
    let (mut h, i) = battlestaff_in_edit("swaps-option-menu-up");
    let before = swaps(&h).lines[i].options.clone();
    assert!(h.query_by_label(&format!("Move up {}", before[0])).is_none());
    option_menu(&mut h, &before[2]);
    assert!(h.query_by_label(&format!("Move down {}", before[2])).is_some());
    h.get_by_label(&format!("Move up {}", before[2])).click();
    h.run_steps(2);
    let mut want = before.clone();
    want.swap(1, 2);
    assert_eq!(swaps(&h).lines[i].options, want);
    assert_eq!(dirty(&h), [FileKind::EntrySwaps]);
    let ws = h.state_mut().as_mut().unwrap().ws.as_mut().unwrap();
    ws.session.undo();
    assert_eq!(swaps(&h).lines[i].options, before, "one undo step puts it back");
}

/// "Make left-click" moves the option first; the left-click itself has no such entry.
#[test]
fn option_menu_makes_an_option_left_click() {
    let (mut h, i) = battlestaff_in_edit("swaps-option-menu-left");
    let before = swaps(&h).lines[i].options.clone();
    option_menu(&mut h, &before[0]);
    assert!(h.query_by_label(&format!("Make left-click {}", before[0])).is_none(), "already the left-click");
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    option_menu(&mut h, &before[4]);
    h.get_by_label(&format!("Make left-click {}", before[4])).click();
    h.run_steps(2);
    let opts = &swaps(&h).lines[i].options;
    assert_eq!(opts[0], before[4]);
    assert_eq!(opts[1..], [&before[..4], &before[5..]].concat()[..]);
}

/// A font switch changes how the cards wrap: every row is measured again in the new face
/// rather than kept at its old height while out of view (E6), so the scroll extent is
/// right at once.
#[test]
fn swap_card_heights_follow_fonts_installed_mid_frame() {
    // Fonts built by a job are installed from `App::poll`, in the middle of a frame,
    // while egui switches faces only at the next frame (as after the first start's Build).
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = swaps_harness("swaps-heights-poll", CARDS, None);
    h.run_steps(3);
    let before = app(&h).swaps_view.heights_for_test();
    let built = osrs_fonts::Face::ALL.iter().map(|&f| (f, osrs_fonts::testutil::sample_ttf())).collect();
    h.state_mut().as_mut().unwrap().ctl.finish_fonts_for_test(Ok(built));
    for _ in 0..6 {
        h.run_steps(1);
    }
    assert_eq!(app(&h).display.fonts.count(), 3, "the fonts went in");
    let kept = app(&h).swaps_view.heights_for_test();
    h.state_mut().as_mut().unwrap().swaps_view.forget_heights_for_test();
    h.run_steps(1);
    let fresh = app(&h).swaps_view.heights_for_test();
    assert_ne!(before, fresh, "the new face changes the heights");
    let stale: Vec<_> = fresh.iter().filter(|(i, h)| kept.get(i) != Some(h)).map(|(i, h)| (i, kept.get(i), h)).collect();
    assert!(stale.is_empty(), "kept heights in the old face: {stale:?}");
}

#[test]
fn swap_card_heights_are_measured_again_after_a_font_switch() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = swaps_harness("swaps-heights-font", CARDS, None);
    h.run_steps(3);
    let cached = |h: &AppHarness| app(h).swaps_view.cached_rows_for_test();
    assert!(cached(&h) > 0, "rows out of view keep their measured heights");
    let f = || Some(osrs_fonts::testutil::sample_ttf());
    let ctx = h.ctx.clone();
    h.state_mut().as_mut().unwrap().install_fonts(&ctx, crate::fonts::RsFonts { plain11: f(), plain12: f(), bold12: f() });
    h.run_steps(1);
    assert_eq!(cached(&h), 0, "every row measured again in the new face");
    h.run_steps(1);
    assert!(cached(&h) > 0, "and kept again");
}

/// The swaps screen at `size` on a copy whose swaps file is the user's mixed Bird nest
/// line alone (synthetic), read from disk: nothing edited.
fn bird_nest_harness(tag: &str, size: egui::Vec2) -> AppHarness {
    let mut h = with_app_made(Harness::builder().with_size(size), |ctx| {
        let dir = scratch_current(tag);
        std::fs::write(dir.join("entryswaps.dat"), b"1\nBird nest,Deposit-All,Deposit-1,Withdraw-14,Withdraw-All\n").unwrap();
        open_dir(ctx, dir)
    });
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    to_swaps(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    h
}

/// A line with deposit and withdraw options orders both bank menus: it reads "Bank ·
/// Deposit + Withdraw", marks the left-click of each menu, shows under both filters,
/// and its editor says so and labels each menu's options; the file is not rewritten.
#[test]
fn mixed_bank_line_reads_as_both() {
    let dirty = |h: &AppHarness| app(h).ws.as_ref().unwrap().session.dirty();
    // Medium: one chip row per line, a left-click chip per menu.
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = bird_nest_harness("swaps-mixed-cards", CARDS);
    for chip in ["Deposit-All, left-click", "Withdraw-14, left-click", "Deposit-1", "Withdraw-All"] {
        assert!(h.query_by_label(chip).is_some(), "chip {chip:?}");
    }
    assert!(h.query_by_label("Bank \u{b7} Deposit + Withdraw").is_some(), "its context");
    for filter in ["Deposit", "Withdraw"] {
        pick_filter(&mut h, filter);
        h.run_steps(2);
        assert!(has_button(&h, "Edit Bird nest"), "under {filter}");
    }
    assert!(dirty(&h).is_empty(), "{:?}", dirty(&h));
    drop(h);
    // The phone: its read row names both left-clicks and where it applies.
    let mut h = bird_nest_harness("swaps-mixed-phone", vec2(412.0, 915.0));
    assert_eq!(row_label(&h, "Bird nest"), "Bird nest, Bank \u{b7} Deposit + Withdraw: Deposit-All and Withdraw-14 first, then 2 more");
    for filter in ["Deposit", "Withdraw"] {
        pick_filter(&mut h, filter);
        h.run_steps(2);
        assert!(line_shown(&h, "Bird nest"), "under {filter}");
    }
    assert!(dirty(&h).is_empty(), "{:?}", dirty(&h));
    drop(h);
    drop(_phone);
    // The desktop: the dense row names both left-clicks; its editor has the note and
    // each menu's options under its own label.
    let mut h = bird_nest_harness("swaps-mixed-desktop", vec2(1280.0, 800.0));
    let row = h.query_all_by(|n| n.label().is_some_and(|l| is_row_of(&l, "Bird nest"))).next().expect("the dense row");
    let label = row.accesskit_node().label().unwrap();
    assert!(label.contains("Bank \u{b7} Deposit + Withdraw"), "{label}");
    assert!(label.contains("Deposit-All and Withdraw-14 first, then 2 more"), "{label}");
    let at = points(&h, row.rect()).center();
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label("This line orders both bank menus; each has its own left-click.").is_some());
    assert!(h.query_by_label("The first is the left-click.").is_none());
    let pane = app(&h).swaps_view.pane_rect_for_test().expect("the editor pane");
    let top = |label: &str| {
        let n = h.get_all_by_label(label).find(|n| n.accesskit_node().role() == Role::Label && pane.contains(points(&h, n.rect()).center()));
        points(&h, n.unwrap_or_else(|| panic!("no {label:?} in the editor")).rect()).top()
    };
    let (deposit, withdraw) = (top("Deposit"), top("Withdraw"));
    assert!(deposit < top("Deposit-All") && top("Deposit-1") < withdraw && withdraw < top("Withdraw-14"), "two labelled groups");
    assert!(dirty(&h).is_empty(), "{:?}", dirty(&h));
}

#[test]
fn zero_results_offers_clear_and_new_swap() {
    const NONE: &str = "No lines match \"zzzz\".";
    const NEW: &str = "+ New swap for \"zzzz\"\u{2026}";
    for (tag, size) in [("swaps-none-phone", vec2(412.0, 915.0)), ("swaps-none-wide", vec2(1280.0, 800.0))] {
        let mut h = swaps_harness(tag, size, None);
        search(&mut h, "zzzz");
        assert!(h.query_by_label(NONE).is_some(), "{tag}: says nothing matches");
        assert!(has_button(&h, "Clear search"), "{tag}");
        assert!(has_button(&h, NEW), "{tag}");
        tap_on(&mut h, NEW, PointerButton::Primary);
        h.run_steps(3);
        // The form, holding the name: no add dialog in between.
        assert!(has_button(&h, "Add swap"), "{tag}: New swap is open");
        assert!(h.query_by_label("zzzz").is_some(), "{tag}: its name is the query");
        assert!(!has_button(&h, NEW), "{tag}: no second way in while the form is open");
        tap_on(&mut h, "Clear search", PointerButton::Primary);
        h.run_steps(3);
        assert_eq!(app(&h).swaps_view.filter_for_test(), "");
        assert!(h.query_by_label(NONE).is_none(), "{tag}: the lines are back");
        assert!(dirty(&h).is_empty(), "{tag}: nothing edited");
    }
}

#[test]
fn an_empty_category_offers_show_all() {
    let mut h = swaps_harness("swaps-none-category", vec2(412.0, 915.0), None);
    let n = swaps(&h).lines.len();
    let kept: Vec<_> = swaps(&h).lines.iter().enumerate().filter(|(_, l)| crate::swaps_state::LineFilter::Sell.matches(l, None)).map(|(i, _)| i).collect();
    for &i in kept.iter().rev() {
        crate::swaps_state::apply_edit(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, &crate::swaps_state::Edit::Delete(i));
    }
    assert!(swaps(&h).lines.len() > n / 2);
    h.run_steps(2);
    tap_on(&mut h, "Filter: All", PointerButton::Primary);
    h.run_steps(2);
    tap_on(&mut h, "Show Sell", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label("No lines in Sell.").is_some());
    assert!(!has_button(&h, "Clear search"), "nothing typed");
    tap_on(&mut h, "Show all", PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label("No lines in Sell.").is_none());
    assert!(filter_button(&h, "Filter: All").is_some());
}

#[test]
fn empty_file_says_no_swaps_yet() {
    let mut h = swaps_harness("swaps-none-empty", vec2(412.0, 915.0), None);
    for _ in 0..swaps(&h).lines.len() {
        crate::swaps_state::apply_edit(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, &crate::swaps_state::Edit::Delete(0));
    }
    h.run_steps(3);
    assert!(h.query_by_label("No swaps yet.").is_some());
    assert!(!has_button(&h, "Clear search") && !has_button(&h, "Show all"));
    // The action bar's button, and the one under the text.
    assert_eq!(h.query_all_by_role_and_label(Role::Button, "+ New swap\u{2026}").count(), 2);
    let top = top_button(&h, "+ New swap\u{2026}");
    tap(&mut h, top, PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label(ADD_TITLE).is_some(), "asks for the name");
}

#[test]
fn long_query_new_swap_button_stays_on_screen() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = swaps_harness("swaps-none-long", vec2(360.0, 780.0), None);
    let q = "Extended super antifire potion (4) of nowhere";
    search(&mut h, q);
    let r = button(&h, &format!("+ New swap for \"{q}\"\u{2026}"));
    assert!(r.left() >= 0.0 && r.right() <= 360.0, "{r:?}");
    assert!(r.height() >= 47.5, "{r:?}");
}

// ---- The phone's read rows (SG-8) -----------------------------------------------------

/// The swaps screen on the phone at 412 x 915, its file `lines` (synthetic).
fn phone_rows_harness(tag: &str, lines: &[String]) -> AppHarness {
    let mut h = swaps_harness(tag, vec2(412.0, 915.0), None);
    crate::test_support::edit_swaps(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, |f| {
        f.lines = lines.iter().map(|l| SwapLine::from_csv(l)).collect();
    });
    h.remove_cursor();
    h.run_steps(2);
    h
}

/// The rects (points) of the read rows shown, each with what it is read out as.
fn read_rows(h: &AppHarness) -> Vec<(String, Rect)> {
    let f = swaps(h);
    h.query_all_by_role(Role::Button)
        .filter_map(|n| n.accesskit_node().label().filter(|l| f.lines.iter().any(|x| is_row_of(l, &x.name))).map(|l| (l, points(h, n.rect()))))
        .collect()
}

/// On the phone each line is one 48-high row (name, then its options), so a long file
/// shows many lines on the first screen; no option chip is drawn in the list.
#[test]
fn phone_list_is_one_row_per_line() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let lines: Vec<String> = (0..150).map(|k| format!("Test item {k:03},Use,Drop,Examine")).collect();
    let h = phone_rows_harness("swaps-phone-rows", &lines);
    let list = app(&h).swaps_view.list_rect_for_test();
    let rows = read_rows(&h);
    assert!(!rows.is_empty(), "read rows are drawn");
    for (name, r) in &rows {
        assert!((r.height() - 48.0).abs() <= 0.5, "{name}: {r:?}");
    }
    // The list fills with rows: as many whole ones as fit its height (11 under the two-row
    // top bar, the tabs, the search, the action bar and the navigation; 5 cards before).
    let on_screen = rows.iter().filter(|(_, r)| list.expand(0.5).contains_rect(*r)).count();
    let fit = (list.height() / 48.0).floor() as usize;
    assert!(on_screen >= fit.max(11), "{on_screen} rows on the first screen of {list:?}");
    for w in rows.windows(2) {
        assert!((w[1].1.top() - w[0].1.bottom()).abs() <= 0.5, "rows abut: {:?} then {:?}", w[0], w[1]);
    }
    assert!(h.query_by_label("Use, left-click").is_none(), "no chips in the list");
    assert!(!has_button(&h, "Edit Test item 000"), "no ✎ in the list");
}

/// A tap on a read row opens that line's editor page, with its option rows to reorder;
/// nothing changes. A hold still opens the line's menu.
#[test]
fn phone_row_tap_opens_the_editor_with_chips() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let lines: Vec<String> = CARD_LINES.iter().map(|l| l.to_string()).collect();
    let mut h = phone_rows_harness("swaps-phone-row-tap", &lines);
    let (before, was) = (swaps(&h), dirty(&h));
    let (_, row) = read_rows(&h).into_iter().find(|(l, _)| is_row_of(l, "Banker")).expect("Banker's row");
    // A finger held still on the row opens its menu; letting go is no tap.
    let pos = row.center();
    let touch = |phase| egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(1), phase, pos, force: None };
    let button = |pressed| egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(touch(egui::TouchPhase::Start));
    h.event(egui::Event::PointerMoved(pos));
    h.event(button(true));
    h.run_steps(6); // 0.6 s held still: past the long press
    assert!(h.query_by_label("Choose Option").is_some(), "the hold opens the line's menu");
    h.event(touch(egui::TouchPhase::End));
    h.event(button(false));
    h.event(egui::Event::PointerGone);
    h.run_steps(2);
    for entry in ["Edit Banker", "Hide Bank", "Delete line Banker"] {
        assert!(h.query_by_label(entry).is_some(), "the line's menu has {entry:?}");
    }
    assert!(app(&h).swaps_view.editing_for_test().is_none(), "the release opened no editor");
    tap_on(&mut h, "Cancel", PointerButton::Primary);
    h.run_steps(2);
    assert!(app(&h).swaps_view.editing_for_test().is_none());
    tap(&mut h, row.center(), PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(app(&h).swaps_view.editing_for_test(), Some(2));
    assert!(has_button(&h, "Done") && has_button(&h, "Back to swaps"), "the editor's page");
    for o in &before.lines[2].options {
        assert!(has_button(&h, &format!("Move {o}")), "the option row of {o}");
    }
    assert!(swaps(&h) == before, "nothing moved");
    assert_eq!(dirty(&h), was);
}

/// A read row's options: the left-click in gold ink (one per menu on a mixed bank line),
/// the others muted, a hidden one struck through, in the game's face.
#[test]
fn phone_row_shows_left_click_in_gold() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let lines = ["Coal,-Withdraw-1,Withdraw-5,Withdraw-All".to_owned(), "Bird nest,Deposit-All,Deposit-1,Withdraw-14,Withdraw-All".to_owned()];
    let h = phone_rows_harness("swaps-phone-row-gold", &lines);
    let game = theme::game_style().resolve(&h.ctx.global_style()).family;
    let galleys: Vec<_> = super::bank_tests::flat_shapes(&h)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) => Some(t.galley),
            _ => None,
        })
        .collect();
    // Each section's text and how it is drawn.
    let sections = |start: &str| {
        let g = galleys.iter().find(|g| g.text().starts_with(start)).unwrap_or_else(|| panic!("no {start:?} painted"));
        g.job.sections.iter().map(|s| (g.job.text[s.byte_range.start.0..s.byte_range.end.0].trim_matches([' ', '\u{b7}']).to_owned(), s.format.clone())).filter(|(t, _)| !t.is_empty()).collect::<Vec<_>>()
    };
    let coal = sections("Withdraw-1");
    assert!(coal.iter().all(|(_, f)| f.font_id.family == game), "the game's face: {coal:?}");
    let ink: Vec<_> = coal.iter().map(|(t, f)| (t.as_str(), f.color, f.strikethrough.width > 0.0)).collect();
    assert_eq!(ink, [("Withdraw-1", theme::MUTED, true), ("Withdraw-5", theme::GOLD_INK, false), ("Withdraw-All", theme::MUTED, false)]);
    let nest = sections("Deposit-All");
    let gold: Vec<_> = nest.iter().filter(|(_, f)| f.color == theme::GOLD_INK).map(|(t, _)| t.as_str()).collect();
    assert_eq!(gold, ["Deposit-All", "Withdraw-14"], "one left-click per menu");
    // The name above them, where the line applies after it.
    let at = |text: &str| super::visual_tests::texts(&h, |t| t.starts_with(text)).first().map(|t| t.visual_bounding_rect()).unwrap_or_else(|| panic!("no {text:?} painted"));
    let (name, context, options) = (at("Bird nest"), at("Bank \u{b7} Deposit + Withdraw"), at("Deposit-All"));
    assert!(context.left() > name.right() && (context.center().y - name.center().y).abs() < 2.0, "{context:?} after {name:?}");
    assert!(options.top() >= name.bottom() - 1.0 && (options.left() - name.left()).abs() < 1.0, "{options:?} under {name:?}");
}

/// A name too long for the phone's row keeps the row's room: it is cut with "…" (whole
/// in what the row is read out as), the context is dropped, and nothing runs off the
/// screen at 360.
#[test]
fn phone_row_keeps_a_long_name_first() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let long = "W".repeat(60);
    let mut h = swaps_harness("swaps-phone-row-long", vec2(360.0, 800.0), None);
    crate::test_support::edit_swaps(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, false, |f| {
        f.lines = vec![SwapLine::from_csv(&format!("{long},Withdraw-1,Withdraw-All")), SwapLine::from_csv("Coal,Withdraw-5")];
    });
    h.remove_cursor();
    h.run_steps(2);
    assert!(row_label(&h, &long).starts_with(&format!("{long}, Bank \u{b7} Withdraw: ")));
    let row = line_anchor(&h, &long);
    assert!(row.right() <= 360.0, "{row:?}");
    let cut = super::visual_tests::texts(&h, |t| t.starts_with("WWW"));
    assert!(cut.len() == 1 && cut[0].galley.text().ends_with('\u{2026}'), "the name is cut");
    assert!(cut[0].visual_bounding_rect().right() <= row.right() + 0.5);
    assert_eq!(super::visual_tests::texts(&h, |t| t.starts_with("Bank \u{b7}")).len(), 1, "only Coal's context is drawn");
    let out = super::layout_tests::overflows(&h, "long name row");
    assert!(out.is_empty(), "{out:#?}");
}

// ---- Starting Shift-click swaps (SG-5) ----------------------------------------------

const START: &str = "Start Shift-click swaps";
const NONE_YET: &str = "This account has no Shift-click swaps yet.";

/// The phone's Shift-click swaps tab of Test Alt · Work, which has no entryswapsalt.dat
/// (its entryswaps.dat is `swaps`), and that file's path.
fn no_alt_tab(tag: &str, swaps: Option<&[u8]>) -> (AppHarness, std::sync::Arc<MemFs>, String) {
    let (fs, l) = accounts_fs();
    let base = AccountId::fixture(Place::U10).base(&l).unwrap().to_string_lossy().replace('\\', "/");
    if let Some(b) = swaps {
        fs.put(&format!("{base}/entryswaps.dat"), b);
    }
    let mut h = phone_on(tag, fs.clone(), l);
    let a = h.state_mut().as_mut().unwrap();
    a.items.db = bank_db();
    a.menus.index = Some(std::sync::Arc::new(sample_menus(2778)));
    press_label(&mut h, "Open Test Alt · Work");
    wait_idle(&mut h);
    // An entryswaps.dat in another version asks first.
    if has_button(&h, "Not now") {
        tap_on(&mut h, "Not now", PointerButton::Primary);
        h.run_steps(2);
    }
    tap_on(&mut h, "Shift-click swaps file", PointerButton::Primary);
    h.run_steps(2);
    (h, fs, format!("{base}/entryswapsalt.dat"))
}

#[test]
fn start_shift_click_swaps_then_save_creates_the_file() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let (mut h, fs, path) = no_alt_tab("swaps-start-alt", None);
    assert!(h.query_by_label(NONE_YET).is_some());
    assert!(button(&h, START).height() >= 47.5);
    tap_on(&mut h, START, PointerButton::Primary);
    h.run_steps(3);
    // New swap is open, and nothing is unsaved yet.
    assert!(dirty(&h).is_empty(), "{:?}", dirty(&h));
    super::add_tests::dialog_type(&mut h, ADD_TITLE, "Ardougne cloak 3");
    tap_on(&mut h, "Use “Ardougne cloak 3”", PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(3);
    tap_on(&mut h, "Add swap", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(dirty(&h), [FileKind::EntrySwapsAlt]);
    assert!(fs.get(&path).is_none(), "not before Save");
    tap_on(&mut h, "Save", PointerButton::Primary);
    h.run_steps(1);
    wait_idle(&mut h);
    let saved = osrs_formats::SwapFile::parse(&fs.get(&path).expect("the new file")).unwrap();
    assert_eq!(saved.lines, [SwapLine::from_csv("Ardougne cloak 3,Wear,Monastery Teleport,Use,Farm Teleport,Drop")]);
    assert!(dirty(&h).is_empty());
}

#[test]
fn missing_alt_with_unknown_version_explains() {
    let (h, _, _) = no_alt_tab("swaps-start-alt-v2", Some(b"2\nAltar,Pray-at\n"));
    assert!(h.query_by_label("This account has no Shift-click swaps yet. Set one in the game first, then come back.").is_some());
    assert!(!has_button(&h, START));
}

/// On a wide window with no line open, the editor pane says what to do near its top and
/// has its own "+ New swap…", which asks for the name as the list's does.
#[test]
fn empty_pane_offers_new_swap() {
    let mut h = swaps_harness("swaps-empty-pane", vec2(1280.0, 800.0), None);
    let pane = app(&h).swaps_view.pane_rect_for_test().expect("the editor pane");
    let text = points(&h, h.get_by_label("Pick a line, or start a new one.").rect());
    assert!(pane.contains_rect(text) && text.top() < pane.top() + 3.0 * theme::SPACE_L, "near the pane's top: {text:?} in {pane:?}");
    assert_eq!(super::bank_tests::painted(&h, "Pick a line, or start a new one."), [theme::LABEL], "in LABEL");
    let new = h
        .query_all_by_role_and_label(Role::Button, "+ New swap\u{2026}")
        .map(|n| points(&h, n.rect()))
        .find(|r| pane.contains_rect(*r))
        .expect("a + New swap in the pane");
    assert!(new.top() >= text.bottom(), "under the text: {new:?} {text:?}");
    tap(&mut h, new.center(), PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label(ADD_TITLE).is_some(), "asks for the name");
}

// ---- Polish (Task 23) -------------------------------------------------------------------

/// SG-10: the phone's page head keeps the line's name whole; the context gives way (cut,
/// then dropped) at 360 wide and 125 %.
#[test]
fn page_head_keeps_the_name() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    // Whole, it fits the head row on its own, but not with its context.
    let name = "Toxic blowpipe (empty)";
    let mut h = swaps_harness("swaps-page-head-name", vec2(360.0, 800.0), None);
    let a = h.state_mut().as_mut().unwrap();
    a.display.settings.ui_scale = Some(125);
    crate::test_support::edit_swaps(&mut a.ws.as_mut().unwrap().session, false, |f| {
        f.lines = vec![SwapLine::from_csv(&format!("{name},Withdraw-1,Withdraw-All")), SwapLine::from_csv("Coal,Withdraw-5")];
    });
    h.remove_cursor();
    h.run_steps(3);
    edit_line(&mut h, 0);
    assert!(has_button(&h, "Back to swaps"), "the editor's page is open");
    let back = button(&h, "Back to swaps");
    let on_head = |t: &egui::epaint::TextShape| (t.visual_bounding_rect().center().y - back.center().y).abs() <= 2.0;
    let names: Vec<_> = super::visual_tests::texts(&h, |t| t.starts_with("Toxic")).into_iter().filter(|t| on_head(t)).collect();
    assert_eq!(names.len(), 1, "the name on the head row");
    assert!(names[0].galley.text() == name && !names[0].galley.elided, "the name is whole");
    let context: Vec<_> = super::visual_tests::texts(&h, |t| t.starts_with("Bank")).into_iter().filter(|t| on_head(t)).collect();
    assert!(context.iter().all(|t| t.galley.elided), "the context is cut or dropped: {:?}", context.iter().map(|t| t.visual_bounding_rect()).collect::<Vec<_>>());
    let out = super::layout_tests::overflows(&h, "page head");
    assert!(out.is_empty(), "{out:#?}");
}

/// SG-14/15: a dragged option's label shows it without the "-" of a hidden option (the
/// row shows that struck through), drawn above the finger, clear of the row it would
/// drop on; that row shows a 2 px insertion line, not a fill.
#[test]
fn drag_label_hides_the_dash_and_clears_the_target() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let (mut h, i) = battlestaff_page("swaps-drag-label");
    let options = swaps(&h).lines[i].options.clone();
    // Hide the third option, then drag it up onto the first.
    let bare = options[2].clone();
    let at = button(&h, &format!("Hide {bare} in the game's menu")).center();
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[i].options[2], format!("-{bare}"));
    let from = button(&h, &format!("Move {bare}")).center();
    let to = button(&h, &format!("Move {}", options[0])).center();
    let target = option_row_rect(&h, &options[0], to);
    finger(&h, TouchPhase::Start, from);
    h.run_steps(3);
    for k in 1..=3 {
        finger(&h, TouchPhase::Move, from + (to - from) * (k as f32 / 3.0));
        h.run_steps(1);
    }
    assert!(super::visual_tests::texts(&h, |t| t.starts_with('-')).is_empty(), "no \"-\" painted");
    let label = super::visual_tests::texts(&h, |t| t == bare).last().cloned().expect("the drag label");
    let r = label.visual_bounding_rect();
    assert!(r.bottom() < to.y && !r.intersects(target), "above the finger, clear of the target {target:?}: {r:?}");
    let shapes = super::bank_tests::flat_shapes(&h);
    let filled = shapes.iter().any(|s| matches!(s, egui::Shape::Rect(b) if b.fill == theme::SELECTED_FILL && b.rect.intersects(target.shrink(2.0))));
    assert!(!filled, "the target is not filled");
    let line = shapes.iter().any(|s| {
        matches!(s, egui::Shape::LineSegment { points: [a, b], stroke } if stroke.width == 2.0 && stroke.color == theme::GOLD && (a.y - b.y).abs() < 0.5 && (target.top() - 8.0..=target.top()).contains(&a.y))
    });
    assert!(line, "a 2 px insertion line just above the target (between the rows)");
    finger(&h, TouchPhase::End, to);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[i].options[0], format!("-{bare}"), "dropped there");
}

/// The "+ custom" text field (its hint is "Option name").
fn custom_field(h: &AppHarness) -> egui::Pos2 {
    let n = h.query_all_by_role(Role::TextInput).find(|n| n.accesskit_node().placeholder() == Some("Option name")).expect("the + custom field");
    points(h, n.rect()).center()
}

/// SG-17: Enter in "+ custom" adds the typed option (when it can be added).
#[test]
fn enter_adds_a_custom_option() {
    let mut h = swaps_harness("swaps-custom-enter", vec2(1000.0, 720.0), None);
    edit_line(&mut h, BANKER);
    tap_on(&mut h, "+ custom", PointerButton::Primary);
    h.run_steps(2);
    let field = custom_field(&h);
    retype(&mut h, field, "Trade");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[BANKER].options, ["Bank", "Talk-to", "Collect", "Trade"]);
    // A comma can't be added: Enter does nothing.
    tap_on(&mut h, "+ custom", PointerButton::Primary);
    h.run_steps(2);
    let field = custom_field(&h);
    retype(&mut h, field, "A,B");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(swaps(&h).lines[BANKER].options.len(), 4);
}
