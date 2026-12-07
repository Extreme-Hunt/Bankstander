//! The hidden ground items view driven headless (egui_kittest; synthetic input into the
//! app's own queue only), on scratch copies of the test fixtures.

use super::bank_tests::{assert_plain, bank_db, centre_of, retype, scratch_dir, session_prefs, tap, tap_on, wait_sync_idle};
use super::*;
use eframe::egui::accesskit::Role;
use osrs_formats::Prefs;

fn to_ground(h: &mut AppHarness) {
    h.run_steps(1);
    let tab = points(h, h.get_by_label("Ground items").rect());
    click(h, tab.center(), PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(app(h).screen, Screen::Ground);
}

fn hidden(h: &AppHarness) -> Vec<String> {
    session_prefs(h).hidden_ground_items().to_vec()
}

/// The add field (the lower of the two text fields).
fn add_field(h: &AppHarness) -> egui::Pos2 {
    h.get_all_by_role(Role::TextInput).map(|n| points(h, n.rect()).center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap()
}

#[test]
fn ground_hand_check() {
    let mut h = harness("ground-hand-check", vec2(1000.0, 720.0));
    h.state_mut().as_mut().unwrap().db = bank_db();
    wait_sync_idle(&mut h);
    to_ground(&mut h);
    let before = hidden(&h);
    assert_eq!(before.len(), 96);
    assert!(h.query_by_label_contains("96\u{a0}hidden names").is_some(), "count shown");
    assert!(dirty(&h).is_empty(), "drawing marks nothing");

    // 1. Add: type, take a suggestion from the item list, Hide.
    let field = add_field(&h);
    retype(&mut h, field, "ranarr s");
    assert!(h.query_by_label("Ranarr seed").is_some(), "suggestion");
    tap_on(&mut h, "Ranarr seed", PointerButton::Primary);
    h.run_steps(2);
    tap_on(&mut h, "Hide", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h).last().unwrap(), "Ranarr seed");
    assert_eq!(hidden(&h).len(), 97);
    assert_eq!(dirty(&h), [FileKind::Preferences2]);

    // 2. A duplicate is refused: nothing changes, the reason and the text stay.
    let field = add_field(&h);
    retype(&mut h, field, "Gold ring");
    tap_on(&mut h, "Hide", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h).len(), 97);
    assert!(h.query_by_label_contains("already hidden").is_some());
    assert_eq!(h.get_all_by_role(Role::TextInput).map(|n| n.value().unwrap_or_default()).filter(|v| v == "Gold ring").count(), 1, "text kept");
    // A free-typed name not in the item list (a wildcard) is fine.
    h.run_steps(5); // the bar grew by the error line: let its panel settle
    let field = add_field(&h);
    retype(&mut h, field, "Rune *");
    tap_on(&mut h, "Hide", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(hidden(&h).last().unwrap(), "Rune *");
    assert!(h.query_by_label_contains("already hidden").is_none(), "error cleared");

    // 3. Remove the first row with its button, and another through its menu.
    let first = before[0].clone();
    assert_eq!(first, "Gold ring");
    let remove = points(&h, h.get_all_by_label("Remove").next().unwrap().rect()).center();
    tap(&mut h, remove, PointerButton::Primary);
    h.run_steps(2);
    assert!(!hidden(&h).contains(&first));
    let second = before[1].clone();
    let row = centre_of(&h, &second);
    tap(&mut h, row, PointerButton::Secondary);
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some());
    h.get_by_label(&format!("Remove {second}")).click();
    h.run_steps(2);
    assert!(!hidden(&h).contains(&second));
    assert_eq!(hidden(&h).len(), 97 + 1 - 2);

    // 4. Save (Sync screen, confirm).
    let tab = centre_of(&h, "Sync");
    tap(&mut h, tab, PointerButton::Primary);
    h.run_steps(2);
    let save_btn = centre_of(&h, "Save");
    tap(&mut h, save_btn, PointerButton::Primary);
    h.run_steps(2);
    let confirm = h.get_all_by_label("Save").map(|n| points(&h, n.rect()).center()).find(|p| *p != save_btn).unwrap();
    tap(&mut h, confirm, PointerButton::Primary);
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
    if h.state().as_ref().unwrap().db.is_empty() {
        h.state_mut().as_mut().unwrap().db = bank_db();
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
    let field = add_field(&h);
    retype(&mut h, field, "ranarr");
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-12-ground-narrow.png");
}

// ---- Item sprites in rows (Task 12m) ------------------------------------------------

fn sprite_db() -> osrs_items::ItemDb {
    let item = |id: i32, name: &str| osrs_items::Item { id, name: name.into(), variant: false };
    osrs_items::ItemDb::from_items(vec![item(1925, "Bucket"), item(1, "Gold")])
}

/// Ground screen with "Bucket", "Gold*" and "Zzz" hidden at the top, the item list
/// known and (with `loaded`) Bucket's icon ready, so nothing goes to the network.
fn sprite_harness(tag: &str, loaded: bool) -> AppHarness {
    let mut h = harness(tag, vec2(360.0, 800.0));
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.db = sprite_db();
    let list = a.ws.as_mut().unwrap().session.prefs_mut().unwrap().hidden_ground_items_mut();
    list.splice(0..0, ["  bucket ".to_owned(), "Gold*".to_owned(), "Zzz".to_owned()]);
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
fn ground_row_shows_item_sprite() {
    let h = sprite_harness("ground-sprite", true);
    // Matching ignores case and surrounding spaces.
    assert!(h.query_by_label("bucket sprite").is_some(), "sprite for Bucket");
    let names: Vec<_> = h.query_all_by_label_contains(" sprite").map(|n| n.accesskit_node().label()).collect();
    assert_eq!(names.len(), 2, "the typed row and the fixture's own Bucket row, no other: {names:?}");
    assert!(h.query_by_label("Gold* sprite").is_none(), "wildcard");
    assert!(h.query_by_label("Zzz sprite").is_none(), "unknown name");
}

#[test]
fn ground_sprite_waits_for_icon() {
    let h = sprite_harness("ground-sprite-loading", false);
    assert_eq!(h.query_all_by_label_contains(" sprite").count(), 0, "still loading: empty slot");
    assert!(h.query_by_label_contains("Zzz").is_some(), "rows still drawn");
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
    h.state_mut().as_mut().unwrap().db = bank_db();
    wait_sync_idle(&mut h);
    to_ground(&mut h);
    let first = hidden(&h)[0].clone();
    assert_plain(&h, &first);
}
