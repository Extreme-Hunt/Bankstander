//! The add dialog (Task 12y) on desktop: an egui modal over the app, driven through the
//! Ground items screen's "+ Hide items…" (Task 12z), whose rows have every kind: one that isn't
//! an item (`Hide exactly "<text>"`), items, and ✓ ones.

use super::bank_tests::{bank_db, tap_on};
use super::*;
use crate::ui::ground::{add_hint, ADD_TITLE};
use eframe::egui::accesskit::Role;

/// The Ground screen at `size` with the small item list and its add dialog open.
fn open_ground_add(tag: &str, size: egui::Vec2) -> AppHarness {
    let mut h = harness(tag, size);
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    super::bank_tests::wait_sync_idle(&mut h);
    let tab = points(&h, h.get_by_label("Ground items").rect());
    click(&h, tab.center(), PointerButton::Primary);
    h.run_steps(3);
    tap_on(&mut h, "+ Hide items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    h
}

fn hidden(h: &AppHarness) -> Vec<String> {
    super::bank_tests::session_prefs(h).hidden_ground_items().to_vec()
}

fn is_open(h: &AppHarness) -> bool {
    h.query_by_label(ADD_TITLE).is_some()
}

/// Types `text` into the dialog's box (focused when it opens).
fn type_text(h: &mut AppHarness, text: &str) {
    h.event(Event::Text(text.into()));
    h.run_steps(3);
}

/// Which of `labels` are listed.
fn rows_shown(h: &AppHarness, labels: &[&str]) -> Vec<String> {
    labels.iter().filter(|l| h.query_by_label(l).is_some()).map(|l| l.to_string()).collect()
}

const RAN: [&str; 4] = ["Ranarr seed", "Ranarr weed", "Hide exactly \"ran\"", "Hide all containing \"ran\" (*ran*)"];

#[test]
fn add_dialog_shows_its_rows_and_a_tap_adds() {
    let mut h = open_ground_add("add-rows", vec2(412.0, 915.0));
    let n = hidden(&h).len();
    type_text(&mut h, "ran");
    assert_eq!(rows_shown(&h, &RAN), RAN, "every row is listed");
    assert!(h.query_by_label("257").is_none(), "the id is painted, not a widget of its own");
    tap_on(&mut h, "Ranarr weed", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h).last().unwrap(), "Ranarr weed");
    assert!(is_open(&h), "stays open after a tap");
    tap_on(&mut h, "Hide exactly \"ran\"", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h)[n..], ["Ranarr weed", "ran"]);
}

#[test]
fn add_dialog_clear_empties_the_query() {
    let mut h = open_ground_add("add-clear", vec2(412.0, 915.0));
    type_text(&mut h, "ran");
    let clear = h.query_all_by_role_and_label(Role::Button, "Clear search").last().unwrap().rect();
    click(&h, points(&h, clear).center(), PointerButton::Primary);
    h.run_steps(3);
    assert!(is_open(&h), "Clear keeps it open");
    assert!(h.query_by_label(&add_hint()).is_some(), "the hint again");
    assert_eq!(rows_shown(&h, &RAN), Vec::<String>::new(), "no rows");
    assert!(h.query_all_by_role(Role::TextInput).all(|n| n.value().unwrap_or_default().is_empty()), "the box is empty");
}

#[test]
fn back_closes_the_add_dialog_as_done() {
    let mut h = open_ground_add("add-back", vec2(412.0, 915.0));
    type_text(&mut h, "ran");
    tap_on(&mut h, "Ranarr weed", PointerButton::Primary);
    h.run_steps(2);
    accounts_tests::back(&mut h);
    assert!(!is_open(&h), "closed");
    assert_eq!(hidden(&h).last().unwrap(), "Ranarr weed", "what was added stays");
    assert_eq!(app(&h).screen, Screen::Ground);
    assert_eq!(app(&h).backgrounded, 0, "the press only closed the dialog");
}

/// Back while the box still has the keyboard focus (straight after typing).
#[test]
fn back_while_typing_closes_the_add_dialog_as_done() {
    let mut h = open_ground_add("add-back-typing", vec2(412.0, 915.0));
    let before = hidden(&h);
    type_text(&mut h, "ran");
    accounts_tests::back(&mut h);
    assert!(!is_open(&h), "closed");
    assert_eq!(hidden(&h), before, "nothing added");
    assert_eq!(app(&h).screen, Screen::Ground);
    assert_eq!(app(&h).backgrounded, 0, "the press only closed the dialog");
}

#[test]
fn add_dialog_done_closes_it() {
    let mut h = open_ground_add("add-done", vec2(412.0, 915.0));
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);
    assert!(!is_open(&h));
    assert!(dirty(&h).is_empty());
}

/// A tap on the backdrop, over a tab behind the dialog, closes the dialog as Done and
/// never reaches the tab.
#[test]
fn a_tap_outside_the_add_dialog_closes_it_and_reaches_nothing_behind() {
    let mut h = open_ground_add("add-outside", vec2(1000.0, 720.0));
    let tab = points(&h, h.get_by_label("Swaps").rect());
    let title = points(&h, h.get_by_label(ADD_TITLE).rect());
    // The dialog's panel reaches its margin past the title's left edge.
    assert!(tab.right() < title.left() - 2.0 * crate::ui::widgets::DIALOG_PAD, "the tab {tab:?} is beside the dialog");
    super::bank_tests::tap(&mut h, tab.center(), PointerButton::Primary);
    h.run_steps(3);
    assert!(!is_open(&h));
    assert_eq!(app(&h).screen, Screen::Ground, "the tab behind never got the tap");
    // The same tap with no dialog does switch tabs.
    super::bank_tests::tap(&mut h, tab.center(), PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(app(&h).screen, Screen::Swaps);
}

#[test]
fn empty_add_dialog_shows_the_hint() {
    let mut h = open_ground_add("add-hint", vec2(412.0, 915.0));
    assert!(is_open(&h));
    assert!(h.query_by_label(&add_hint()).is_some(), "the hint");
    type_text(&mut h, "  ");
    assert!(h.query_by_label(&add_hint()).is_some(), "blank counts as empty");
    assert!(h.query_by_label_contains("Hide exactly").is_none() && h.query_by_label_contains("Hide all").is_none(), "no rows for a blank box");
    type_text(&mut h, "r");
    assert!(h.query_by_label(&add_hint()).is_none(), "results instead");
}

// ---- The screens' add dialogs (Task 12z) ----------------------------------------------

/// Retypes the add dialog's box (the text field under the title `title`, aligned with
/// it; the screen's own fields are behind the dialog) with `text`.
pub(super) fn dialog_type(h: &mut AppHarness, title: &str, text: &str) {
    h.run_steps(3);
    let title = points(h, h.get_all_by_label(title).last().unwrap().rect());
    let field = h
        .get_all_by_role(Role::TextInput)
        .map(|n| points(h, n.rect()))
        .filter(|r| r.top() > title.bottom() && (r.left() - title.left()).abs() < 1.0)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the dialog's box");
    super::bank_tests::retype(h, field.center(), text);
    h.run_steps(2);
}

/// Whether the add dialog's row `label` shows a ✓ (egui gives a selected widget the
/// accessible "toggled" state).
pub(super) fn ticked(h: &AppHarness, label: &str) -> bool {
    let n = h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no row {label:?}"));
    n.accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
}

/// "Clear search" is the button's name, and a full list says it is cut short (a narrow query doesn't).
#[test]
fn add_dialog_clear_search_and_limit_note() {
    use crate::ui::picker::LIMIT_NOTE;
    let mut h = open_ground_add("add-limit-note", vec2(412.0, 915.0));
    let many: Vec<_> = (0..120).map(|i| osrs_items::Item { id: 10_000 + i, name: format!("Zed item {i}"), variant: false }).collect();
    h.state_mut().as_mut().unwrap().items.db = ItemDb::from_items(many);
    assert!(h.query_all_by_role_and_label(Role::Button, "Clear search").next().is_some());
    type_text(&mut h, "zed");
    assert!(h.query_by_label(LIMIT_NOTE).is_some(), "more than {} matches: the note shows", crate::ui::picker::LIMIT);
    type_text(&mut h, " item 7");
    assert!(h.query_by_label(LIMIT_NOTE).is_none(), "a narrow query has no note");
}

/// The note says matches were cut, not that the list is full: 49 matches under the
/// `Hide exactly "zed"` row and exactly 50 matches have no note, 51 matches have one.
#[test]
fn limit_note_only_when_cut() {
    use crate::ui::picker::{LIMIT, LIMIT_NOTE};
    let mut h = open_ground_add("add-limit-cut", vec2(412.0, 915.0));
    for (n, note) in [(LIMIT - 1, false), (LIMIT, false), (LIMIT + 1, true)] {
        let items: Vec<_> = (0..n as i32).map(|i| osrs_items::Item { id: 10_000 + i, name: format!("Zed item {i}"), variant: false }).collect();
        h.state_mut().as_mut().unwrap().items.db = ItemDb::from_items(items);
        dialog_type(&mut h, ADD_TITLE, "zed");
        assert_eq!(h.query_by_label(LIMIT_NOTE).is_some(), note, "{n} matches");
        assert_eq!(h.query_all_by_label_contains("Zed item ").count(), n.min(LIMIT), "{n} matches: rows listed");
        assert!(h.query_by_label("Hide exactly \"zed\"").is_some(), "and the rows that aren't matches");
    }
}

/// The dialog's rows draw an item's icon from `Icons`, the one texture map the bank and
/// the lists share (E10): no second cache reading PNGs on the UI thread.
#[test]
fn add_dialog_rows_draw_shared_icons() {
    let mut h = open_ground_add("add-shared-icons", vec2(412.0, 915.0));
    let ctx = h.ctx.clone();
    let tex = {
        let a = h.state_mut().as_mut().unwrap();
        a.icons.insert_for_test(&ctx, 257);
        a.icons.texture(&ctx, &a.items.db, 257).expect("loaded").id()
    };
    type_text(&mut h, "ran");
    let row = points(&h, h.get_by_label("Ranarr weed").rect());
    fn walk(s: &egui::Shape, tex: egui::TextureId, row: Rect, found: &mut bool) {
        match s {
            egui::Shape::Mesh(m) if m.texture_id == tex && row.expand(1.0).contains_rect(m.calc_bounds()) => *found = true,
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, tex, row, found)),
            _ => {}
        }
    }
    let mut found = false;
    for cs in &h.output().shapes {
        walk(&cs.shape, tex, row, &mut found);
    }
    assert!(found, "Ranarr weed's row draws the icon Icons holds");
}
