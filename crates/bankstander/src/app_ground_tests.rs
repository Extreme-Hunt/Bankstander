//! The hidden ground items view driven headless (egui_kittest; synthetic input into the
//! app's own queue only), on scratch copies of the test fixtures.

use super::bank_tests::{assert_plain, bank_db, centre_of, retype, scratch_dir, session_prefs, tap, tap_on, wait_sync_idle};
use super::*;
use crate::ui::ground::ADD_TITLE;
use eframe::egui::accesskit::Role;
use osrs_formats::Prefs;

pub(super) fn to_ground(h: &mut AppHarness) {
    h.run_steps(1);
    let tab = points(h, h.get_by_label("Ground items").rect());
    click(h, tab.center(), PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(app(h).screen, Screen::Ground);
}

fn hidden(h: &AppHarness) -> Vec<String> {
    session_prefs(h).hidden_ground_items().to_vec()
}

/// Opens "+ Hide items…" and types `text` into its dialog.
pub(super) fn open_ground_add(h: &mut AppHarness, text: &str) {
    tap_on(h, "+ Hide items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    super::add_tests::dialog_type(h, ADD_TITLE, text);
}

#[test]
fn ground_hand_check() {
    let mut h = harness("ground-hand-check", vec2(1000.0, 720.0));
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    wait_sync_idle(&mut h);
    to_ground(&mut h);
    let before = hidden(&h);
    assert_eq!(before.len(), 96);
    assert!(h.query_by_label_contains("96\u{a0}hidden names").is_some(), "count shown");
    assert!(dirty(&h).is_empty(), "drawing marks nothing");

    // 1. Add: type, take an item from the item list.
    open_ground_add(&mut h, "ranarr s");
    tap_on(&mut h, "Ranarr seed", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h).last().unwrap(), "Ranarr seed");
    assert_eq!(hidden(&h).len(), 97);
    assert_eq!(dirty(&h), [FileKind::Preferences2]);

    // 2. A duplicate changes nothing; a free-typed name not in the item list (a
    // wildcard) is fine.
    super::add_tests::dialog_type(&mut h, ADD_TITLE, "Gold ring");
    tap_on(&mut h, "Hide exactly \"Gold ring\"", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h).len(), 97);
    super::add_tests::dialog_type(&mut h, ADD_TITLE, "Rune *");
    tap_on(&mut h, "Hide \"Rune *\"", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h).last().unwrap(), "Rune *");
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);

    // 3. Remove the first row with its button, and another through its menu.
    let first = before[0].clone();
    assert_eq!(first, "Gold ring");
    let field = points(&h, h.get_by_role(Role::TextInput).rect()).center();
    retype(&mut h, field, &first);
    let remove = points(&h, h.get_all_by_label(&format!("Remove {first}")).next().unwrap().rect()).center();
    tap(&mut h, remove, PointerButton::Primary);
    h.run_steps(2);
    assert!(!hidden(&h).contains(&first));
    let second = before[1].clone();
    retype(&mut h, field, &second);
    let row = centre_of(&h, &second);
    tap(&mut h, row, PointerButton::Secondary);
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some());
    h.get_all_by_label(&format!("Remove {second}")).last().unwrap().click(); // the menu is on top
    h.run_steps(2);
    assert!(!hidden(&h).contains(&second));
    assert_eq!(hidden(&h).len(), 97 + 1 - 2);

    // 4. Save (the session bar, one tap).
    let save = centre_of(&h, "Save");
    tap(&mut h, save, PointerButton::Primary);
    wait_sync_idle(&mut h);
    assert!(dirty(&h).is_empty(), "saved and reloaded");

    // The prefs on disk differ from the original only in the ground-items tail.
    let p0 = Prefs::parse(&fixture("preferences2.dat")).unwrap();
    let raw = std::fs::read(scratch_dir(&h).join("preferences2.dat")).unwrap();
    let p1 = Prefs::parse(&raw).unwrap();
    assert_eq!((p1.version, &p1.records, p1.tail.len()), (p0.version, &p0.records, p0.tail.len()), "records and head untouched");
    let mut expect = p0.hidden_ground_items().to_vec();
    expect.retain(|n| *n != first && *n != second);
    expect.extend(["Ranarr seed".to_owned(), "Rune *".to_owned()]);
    assert_eq!(p1.hidden_ground_items(), expect, "order kept, two gone, two appended");
    assert_eq!(p1.hidden_ground_items().len(), 96);
    // Byte-exact up to the tail: the bytes before the count are the original's.
    let orig = fixture("preferences2.dat");
    let head_len = p0.to_bytes().unwrap().len() - p0.hidden_ground_items().iter().map(|n| n.len() + 1).sum::<usize>() - 2;
    assert_eq!(raw[..head_len], orig[..head_len]);
}

/// The Ground screen with the small item list, the add dialog open.
fn ground_add_harness(tag: &str) -> AppHarness {
    let mut h = harness(tag, vec2(412.0, 915.0));
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    wait_sync_idle(&mut h);
    to_ground(&mut h);
    tap_on(&mut h, "+ Hide items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label(ADD_TITLE).is_some(), "the add dialog");
    h
}

/// The add dialog's rows, top to bottom (the screen's own rows are behind it).
fn dialog_rows(h: &AppHarness, labels: &[&str]) -> Vec<String> {
    let mut rows: Vec<(f32, String)> =
        labels.iter().filter_map(|l| h.query_all_by_label(l).last().map(|n| (points(h, n.rect()).top(), l.to_string()))).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|r| r.1).collect()
}

/// The matching items, then the typed name's rows; a tap hides that name with a ✓ and
/// the dialog stays open; typed text with a `*` is one row, `Hide "<text>"`.
#[test]
fn ground_add_dialog_hides_item_and_wildcard() {
    use super::add_tests::{dialog_type, ticked};
    let mut h = ground_add_harness("ground-add-dialog");
    let n = hidden(&h).len();
    dialog_type(&mut h, ADD_TITLE, "ranarr");
    assert_eq!(dialog_rows(&h, &["Hide exactly \"ranarr\"", "Ranarr seed", "Ranarr weed"]), ["Ranarr seed", "Ranarr weed", "Hide exactly \"ranarr\""]);
    tap_on(&mut h, "Ranarr seed", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h).last().unwrap(), "Ranarr seed");
    assert_eq!(hidden(&h).len(), n + 1);
    assert!(ticked(&h, "Ranarr seed") && !ticked(&h, "Ranarr weed"));
    assert!(h.query_by_label(ADD_TITLE).is_some(), "still open");
    dialog_type(&mut h, ADD_TITLE, "Rune *");
    assert!(!ticked(&h, "Hide \"Rune *\""));
    assert!(h.query_by_label_contains("Hide exactly").is_none() && h.query_by_label_contains("Hide all").is_none(), "a pattern: one row");
    tap_on(&mut h, "Hide \"Rune *\"", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h).last().unwrap(), "Rune *");
    assert!(ticked(&h, "Hide \"Rune *\""));
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label(ADD_TITLE).is_none(), "closed");
    assert_eq!(hidden(&h).len(), n + 2, "what was hidden stays");
    assert_eq!(h.get_all_by_role(Role::TextInput).count(), 1, "only the search field: no \"Name to hide\"");
    assert!(h.query_by_label("Hide").is_none(), "no Hide button");
}

/// The item matches come first, then `Hide exactly "…"` (the typed name, while no item
/// has it) and `Hide all containing "…" (*…*)`; the last hides the wildcard. With the
/// menus loaded, a name the game doesn't know says so under its exact row.
#[test]
fn add_dialog_puts_items_before_the_typed_name() {
    use super::add_tests::{dialog_type, ticked};
    let mut h = ground_add_harness("ground-add-order");
    const EXACT: &str = "Hide exactly \"ranarr\"";
    const ALL: &str = "Hide all containing \"ranarr\" (*ranarr*)";
    dialog_type(&mut h, ADD_TITLE, "ranarr");
    assert_eq!(dialog_rows(&h, &["Ranarr seed", "Ranarr weed", EXACT, ALL]), ["Ranarr seed", "Ranarr weed", EXACT, ALL]);
    assert!(h.query_by_label_contains(crate::swaps_state::UNKNOWN_NAME).is_none(), "no menus: no warning");
    tap_on(&mut h, ALL, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h).last().unwrap(), "*ranarr*");
    assert!(ticked(&h, ALL), "hidden now");
    // A name an item has exactly (any case) is that item's row, not an exact row.
    dialog_type(&mut h, ADD_TITLE, "ranarr WEED");
    assert!(h.query_by_label("Hide exactly \"ranarr WEED\"").is_none());
    assert!(h.query_by_label("Ranarr weed").is_some() && h.query_by_label("Hide all containing \"ranarr WEED\" (*ranarr WEED*)").is_some());
    // The ✓ ignores case.
    dialog_type(&mut h, ADD_TITLE, "GOLD RING");
    assert!(ticked(&h, "Hide exactly \"GOLD RING\""), "Gold ring is hidden");
    // With the menus: an unknown name is flagged on its exact row, a known one isn't.
    h.state_mut().as_mut().unwrap().menus.index = Some(std::sync::Arc::new(sample_menus(2778)));
    dialog_type(&mut h, ADD_TITLE, "ranarr");
    let exact = h.query_all_by_label_contains(EXACT).last().expect("the exact row").accesskit_node().label().unwrap();
    assert_eq!(exact, format!("{EXACT}. {}", crate::swaps_state::UNKNOWN_NAME));
    dialog_type(&mut h, ADD_TITLE, "banker");
    assert!(h.query_by_label("Hide exactly \"banker\"").is_some(), "an NPC's name: no warning");
    assert!(h.query_by_label_contains(crate::swaps_state::UNKNOWN_NAME).is_none());
}

/// A name already hidden shows a ✓ at once; tapping it changes nothing and says nothing.
#[test]
fn ground_add_existing_name_ticks_without_change() {
    use super::add_tests::{dialog_type, ticked};
    let mut h = ground_add_harness("ground-add-existing");
    let before = hidden(&h);
    assert_eq!(before[0], "Gold ring");
    dialog_type(&mut h, ADD_TITLE, "Gold ring");
    assert!(ticked(&h, "Hide exactly \"Gold ring\""), "already hidden");
    tap_on(&mut h, "Hide exactly \"Gold ring\"", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h), before, "unchanged");
    assert!(dirty(&h).is_empty());
    assert!(h.query_by_label_contains("already hidden").is_none(), "no error");
    assert!(h.query_by_label(ADD_TITLE).is_some(), "still open");
}

/// The search fields filter what is listed, live, as before.
#[test]
fn search_fields_still_filter() {
    let mut h = harness("search-still-filters", vec2(412.0, 915.0));
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    wait_sync_idle(&mut h);
    to_ground(&mut h);
    let n = hidden(&h).len();
    let field = points(&h, h.get_by_role(Role::TextInput).rect()).center();
    retype(&mut h, field, "gold");
    let shown = hidden(&h).iter().filter(|x| x.to_lowercase().contains("gold")).count();
    assert!(shown > 0 && shown < n);
    assert!(h.query_by_label_contains(&format!("{shown} of {n}")).is_some(), "the ground list is filtered");
    assert!(h.query_by_label("Clear Search hidden items").is_some());
    // Swaps: the name search.
    let tab = centre_of(&h, "Swaps");
    tap(&mut h, tab, PointerButton::Primary);
    h.run_steps(3);
    let lines = swaps(&h).lines.len();
    super::swaps_tests::search(&mut h, "Battlestaff");
    let matching = swaps(&h).lines.iter().filter(|l| l.name.to_lowercase().contains("battlestaff")).count();
    assert!(h.query_by_label_contains(&format!("{matching} of {lines} lines")).is_some(), "the swaps list is filtered");
    assert!(dirty(&h).is_empty(), "searching edits nothing");
}

#[test]
fn locked_prefs_show_the_reason_instead_of_the_editor() {
    let mut h = harness("ground-locked", vec2(420.0, 900.0));
    wait_sync_idle(&mut h);
    to_ground(&mut h);
    h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session.set_prefs_for_test(crate::session::Parsed::Locked("unknown file version \"6\"".into()));
    h.run_steps(2);
    assert!(h.query_by_label_contains("not understood").is_some());
    assert!(h.query_by_role(Role::TextInput).is_none(), "no editor");
    assert!(dirty(&h).is_empty());
}

// ---- Screenshots -----------------------------------------------------------------

/// The shot harness with the machine's cached item list (set by `shot_harness`) and the
/// RuneScape fonts if `BANKSTANDER_FONTS` points at a folder with them.
fn ground_shot_harness(tag: &str, size: egui::Vec2, ppp: f32) -> AppHarness {
    let mut h = shot_harness(tag, size, ppp);
    if std::env::var_os("BANKSTANDER_FONTS").is_some() {
        with_rs_fonts(&mut h);
    }
    if h.state().as_ref().unwrap().items.db.is_empty() {
        h.state_mut().as_mut().unwrap().items.db = bank_db();
    }
    to_ground(&mut h);
    h
}

#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn ground_screenshots() {
    let mut h = ground_shot_harness("ground-shot-wide", vec2(1000.0, 720.0), 1.0);
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-12-ground.png");

    let mut h = ground_shot_harness("ground-shot-narrow", vec2(420.0, 900.0), 2.0);
    open_ground_add(&mut h, "ranarr");
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-12-ground-narrow.png");
}

// ---- Item sprites in rows (Task 12m) ------------------------------------------------

fn sprite_db() -> osrs_items::ItemDb {
    let item = |id: i32, name: &str| osrs_items::Item { id, name: name.into(), variant: false };
    osrs_items::ItemDb::from_items(vec![item(1925, "Bucket"), item(1, "Gold")])
}

/// Ground screen with only "  bucket ", "Gold*", "Zzz" and "Bucket" hidden, the item list
/// known and (with `loaded`) Bucket's icon ready, so nothing goes to the network.
fn sprite_harness(tag: &str, loaded: bool) -> AppHarness {
    let mut h = harness(tag, vec2(360.0, 800.0));
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.items.db = sprite_db();
    crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| {
        *p.hidden_ground_items_mut() = ["  bucket ", "Gold*", "Zzz", "Bucket"].map(str::to_owned).to_vec();
    });
    if loaded {
        a.icons.insert_for_test(&ctx, 1925);
    }
    to_ground(&mut h);
    h
}

fn name_x(h: &AppHarness, row: usize) -> f32 {
    h.ctx.data(|d| d.get_temp::<f32>(egui::Id::new(("ground-name-x", row)))).expect("row drawn")
}

#[test]
fn repeated_buttons_are_named_ground() {
    let h = sprite_harness("ground-named-buttons", true);
    assert!(h.query_all_by_role_and_label(Role::Button, "Remove Bucket").next().is_some() || h.query_all_by_role_and_label(Role::Button, "Remove bucket").next().is_some());
    assert!(h.query_all_by_role_and_label(Role::Button, "Remove").next().is_none(), "no bare Remove");
}

#[test]
fn ground_row_shows_item_sprite() {
    let h = sprite_harness("ground-sprite", true);
    // Matching ignores case and surrounding spaces.
    assert!(h.query_by_label("bucket sprite").is_some(), "sprite for Bucket");
    let names: Vec<_> = h.query_all_by_label_contains(" sprite").map(|n| n.accesskit_node().label()).collect();
    assert_eq!(names.len(), 2, "the two Bucket rows, no other: {names:?}");
    assert!(h.query_by_label("Gold* sprite").is_none(), "wildcard");
    assert!(h.query_by_label("Zzz sprite").is_none(), "unknown name");
}

#[test]
fn ground_sprite_waits_for_icon() {
    let h = sprite_harness("ground-sprite-loading", false);
    assert_eq!(h.query_all_by_label_contains(" sprite").count(), 0, "still loading: no sprite");
    assert!(!super::bank_tests::painted(&h, "Bu").is_empty(), "...but Bucket's first letters");
    assert!(h.query_all_by_label_contains("Zzz").next().is_some(), "rows still drawn");
}

#[test]
fn rows_aligned_without_sprite() {
    let with = sprite_harness("ground-align-a", true);
    let without = sprite_harness("ground-align-b", false);
    let (x0, x1, x2) = (name_x(&with, 0), name_x(&with, 1), name_x(&with, 2));
    assert_eq!((x0, x1), (x1, x2), "names align in one list");
    assert_eq!(x0, name_x(&without, 0), "same x with and without the sprite");
}

#[test]
fn ground_names_use_plain_font() {
    let mut h = harness("ground-plain-font", vec2(412.0, 915.0));
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    wait_sync_idle(&mut h);
    to_ground(&mut h);
    let first = a_to_z(&h)[0].clone();
    assert_plain(&h, &first);
}

/// A save finishing while the add dialog is open (typing in progress) leaves it open
/// with its text: the read-back reads the same, so nothing on screen starts afresh.
#[test]
fn save_finishing_keeps_the_open_add_dialog() {
    let mut h = ground_add_harness("ground-add-save");
    super::add_tests::dialog_type(&mut h, ADD_TITLE, "ranarr");
    let typed = |h: &AppHarness| h.query_all_by(|n| n.role() == Role::TextInput && n.value().as_deref() == Some("ranarr")).count();
    assert_eq!(typed(&h), 1);
    let a = h.state_mut().as_mut().unwrap();
    crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Saved meanwhile".into()));
    a.ctl.save_for_test(&a.ws);
    wait_sync_idle(&mut h);
    assert!(app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "saved and read back");
    assert!(h.query_by_label(ADD_TITLE).is_some(), "the add dialog is still open");
    assert_eq!(typed(&h), 1, "with its text");
}

/// T23 (SG-16): each row ends in a quiet × (no "Remove" text button), at one right edge
/// down the list, read out as "Remove <name>"; the hint sentence is gone, the count stays.
#[test]
fn remove_is_a_quiet_cross_at_one_edge() {
    let mut h = harness("ground-cross", vec2(412.0, 915.0));
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    wait_sync_idle(&mut h);
    to_ground(&mut h);
    let crosses: Vec<egui::Rect> = h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Remove "))).map(|n| points(&h, n.rect())).collect();
    assert!(crosses.len() > 3, "{crosses:?}");
    for r in &crosses {
        assert_eq!(r.right(), crosses[0].right(), "one right edge: {crosses:?}");
        assert!(r.width() <= crate::ui::widgets::min_touch() + 0.5, "a cross's slot, not a text button: {r:?}");
    }
    assert!(h.query_by_label_contains("96\u{a0}hidden names").is_some(), "the count stays");
    assert!(h.query_by_label_contains("a name to remove it").is_none(), "no hint sentence");
    let _phone = crate::ui::widgets::phone_touch_for_test();
    h.run_steps(2);
    assert!(h.query_by_label_contains("a name to remove it").is_none(), "nor on the phone");
    // A row further down, searched for.
    let search = points(&h, h.get_by_role(Role::TextInput).rect()).center();
    retype(&mut h, search, "gold ring");
    h.run_steps(2);
    assert!(h.query_by_label("Remove Gold ring").is_some(), "named by its row");
}

/// A row icon without a sprite (its first letters) shows the item's id on a finger's hold
/// too, without becoming a button or a focus stop.
#[test]
fn row_icon_letters_tooltip_on_touch() {
    let mut h = sprite_harness("ground-letters-touch", false);
    h.run_steps(2);
    fn letters(s: &egui::Shape, out: &mut Vec<egui::Pos2>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == "Bu" => out.push(t.visual_bounding_rect().center()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| letters(s, out)),
            _ => {}
        }
    }
    let mut at = Vec::new();
    for cs in &h.output().shapes {
        letters(&cs.shape, &mut at);
    }
    let at = *at.first().expect("Bucket's letters");
    let buttons = h.query_all_by_role(Role::Button).count();
    finger(&h, TouchPhase::Start, at);
    // Past the long press, and a frame for the tooltip to size itself.
    h.run_steps(9);
    assert!(!super::bank_tests::painted(&h, "Item 1925").is_empty(), "the id while held");
    finger(&h, TouchPhase::End, at);
    h.run_steps(2);
    assert_eq!(h.query_all_by_role(Role::Button).count(), buttons, "no new button");
}

// ---- A-Z, read down the columns, the new name shown (Task 13) -------------------------

/// The hidden names as the screen should list them.
fn a_to_z(h: &AppHarness) -> Vec<String> {
    let mut names = hidden(h);
    names.sort_by_key(|n| (n.to_lowercase(), n.clone()));
    names
}

/// The screen's row of `name`, if it is drawn.
fn name_row(h: &AppHarness, name: &str) -> Option<egui::Rect> {
    h.query_all_by_role_and_label(Role::Label, name).next().map(|n| points(h, n.rect()))
}

/// Is a selected fill painted behind the row at `row`?
fn selected_at(h: &AppHarness, row: egui::Rect) -> bool {
    super::visual_tests::rects(h).iter().any(|r| r.fill == crate::ui::theme::SELECTED_FILL && r.rect.contains(row.center()) && r.rect.height() <= row.height() + 1.0)
}

fn add_exactly(h: &mut AppHarness, name: &str) {
    super::add_tests::dialog_type(h, ADD_TITLE, name);
    tap_on(h, &format!("Hide exactly \"{name}\""), PointerButton::Primary);
    // The frames that scroll to it and draw it there.
    h.run_steps(5);
}

#[test]
fn names_read_down_the_columns() {
    let mut h = harness("ground-columns", vec2(1920.0, 1080.0));
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    wait_sync_idle(&mut h);
    to_ground(&mut h);
    let sorted = a_to_z(&h);
    assert_ne!(sorted, hidden(&h), "the fixture isn't sorted already");
    let rows: Vec<egui::Rect> = sorted[..3].iter().map(|n| name_row(&h, n).unwrap_or_else(|| panic!("{n} drawn"))).collect();
    for w in rows.windows(2) {
        assert!((w[0].left() - w[1].left()).abs() < 1.0, "the same column: {rows:?}");
        assert!(w[1].top() >= w[0].bottom() - 1.0 && w[1].top() - w[0].bottom() < w[0].height(), "directly below: {rows:?}");
    }
    // Three columns: the second starts a third of the way down the list, level with the first.
    let second = name_row(&h, &sorted[sorted.len().div_ceil(3)]).expect("the second column's first name");
    assert!(second.left() > rows[0].right() - 1.0 && (second.top() - rows[0].top()).abs() < 1.0, "{second:?} {rows:?}");
}

#[test]
fn added_name_is_scrolled_into_view() {
    for (tag, size) in [("ground-reveal-phone", vec2(412.0, 915.0)), ("ground-reveal-wide", vec2(1280.0, 500.0))] {
        let mut h = harness(tag, size);
        h.state_mut().as_mut().unwrap().items.db = bank_db();
        wait_sync_idle(&mut h);
        to_ground(&mut h);
        assert!(name_row(&h, "Zombie axe").is_none());
        tap_on(&mut h, "+ Hide items\u{2026}", PointerButton::Primary);
        h.run_steps(3);
        add_exactly(&mut h, "Zombie axe");
        assert_eq!(hidden(&h).len(), 97);
        let row = name_row(&h, "Zombie axe").unwrap_or_else(|| panic!("{tag}: scrolled to"));
        let top = points(&h, h.get_all_by_role(Role::TextInput).next().unwrap().rect()).bottom();
        let bar = points(&h, h.get_all_by_label("+ Hide items\u{2026}").next().unwrap().rect());
        let bottom = if bar.top() > top + row.height() { bar.top() } else { size.y };
        assert!(row.top() >= top && row.bottom() <= bottom + 0.5, "{tag}: in the list's clip {top}..{bottom}: {row:?}");
        assert!(selected_at(&h, row), "{tag}: drawn selected");
        // 1.5 s later it is a row like any other, still where it was scrolled to.
        h.run_steps(20);
        let row = name_row(&h, "Zombie axe").expect("still in view");
        assert!(!selected_at(&h, row), "{tag}: the fill is gone");
    }
}

/// A search that would hide the new name is cleared; one that shows it stays.
#[test]
fn added_name_is_shown_past_the_search() {
    let mut h = harness("ground-reveal-search", vec2(412.0, 915.0));
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    wait_sync_idle(&mut h);
    to_ground(&mut h);
    let field = points(&h, h.get_by_role(Role::TextInput).rect()).center();
    retype(&mut h, field, "gold");
    tap_on(&mut h, "+ Hide items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    add_exactly(&mut h, "Golden thing");
    assert!(h.query_by_label_contains(" of 97").is_some(), "the search stays");
    add_exactly(&mut h, "Zombie axe");
    assert!(h.query_by_label_contains("98\u{a0}hidden names").is_some(), "the search is cleared");
    assert!(name_row(&h, "Zombie axe").is_some());
}

/// The list is only drawn A-Z: the file keeps its order, a new name at its end.
#[test]
fn file_order_is_kept() {
    let mut h = ground_add_harness("ground-file-order");
    let before = hidden(&h);
    add_exactly(&mut h, "Aaa first");
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);
    let save = centre_of(&h, "Save");
    tap(&mut h, save, PointerButton::Primary);
    wait_sync_idle(&mut h);
    assert!(dirty(&h).is_empty(), "saved");
    let raw = std::fs::read(scratch_dir(&h).join("preferences2.dat")).unwrap();
    let mut expect = before;
    expect.push("Aaa first".to_owned());
    assert_eq!(Prefs::parse(&raw).unwrap().hidden_ground_items(), expect);
}
