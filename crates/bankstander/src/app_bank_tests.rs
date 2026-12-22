//! The bank editor driven headless (egui_kittest; synthetic input into the app's own
//! queue only), on scratch copies of the test fixtures.
//!
//! `bank_hand_check` is the Task 11 hand check: move an item, add Ranarr seed to the
//! farming tag, set its bank swap to Withdraw-All, save, and compare the files.

use super::*;
use eframe::egui::accesskit::Role;
use osrs_formats::{BankTag, Prefs, SwapFile, Value};
use osrs_items::Item;

const RANARR_SEED: i32 = 5295;
const MAGIC_SECATEURS: i32 = 7409;

/// A small item list instead of the Wiki's (no network in tests).
pub(super) fn bank_db() -> ItemDb {
    let item = |id: i32, name: &str| Item { id, name: name.into(), variant: false };
    ItemDb::from_items(vec![
        item(RANARR_SEED, "Ranarr seed"),
        item(257, "Ranarr weed"),
        item(MAGIC_SECATEURS, "Magic secateurs"),
        item(5341, "Rake"),
        item(952, "Spade"),
    ])
}

pub(super) fn bank_harness(tag: &str, size: egui::Vec2) -> AppHarness {
    let mut h = harness(tag, size);
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    h
}

pub(super) fn to_bank(h: &mut AppHarness) {
    h.run_steps(1);
    let tab = points(h, h.get_by_label("Bank").rect());
    click(h, tab.center(), PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(app(h).screen, Screen::Bank);
}

fn bank(h: &AppHarness) -> &crate::ui::bank::BankView {
    &app(h).bank
}

pub(super) fn tags(h: &AppHarness) -> Vec<BankTag> {
    bank(h).state().unwrap().tags.clone()
}

/// The centre (points) of the widget labelled `label`; the last one if several.
pub(super) fn centre_of(h: &AppHarness, label: &str) -> egui::Pos2 {
    let r = h.get_all_by_label(label).last().unwrap_or_else(|| panic!("no {label:?}")).rect();
    points(h, r).center()
}

/// Hovers `pos` until tooltips have settled (as a real pointer would), then clicks.
pub(super) fn tap(h: &mut AppHarness, pos: egui::Pos2, button: PointerButton) {
    h.hover_at(pos);
    h.run_steps(8);
    click(h, pos, button);
}

/// [`tap`] on the widget labelled `label`.
/// Waits for the layout to settle first (a new modal moves after its first frames).
pub(super) fn tap_on(h: &mut AppHarness, label: &str, button: PointerButton) {
    h.run_steps(3);
    let pos = centre_of(h, label);
    tap(h, pos, button);
}

/// The centre of tag `name` in the strip (the header repeats the open tag's name).
pub(super) fn tag_centre(h: &AppHarness, name: &str) -> egui::Pos2 {
    points(h, h.get_all_by_label(name).next().unwrap_or_else(|| panic!("no tag {name:?}")).rect()).center()
}

pub(super) fn drag(h: &mut AppHarness, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.drag_at(from);
    h.hover_at(from + vec2(12.0, 0.0));
    h.hover_at(to);
    h.hover_at(to);
    h.drop_at(to);
    h.run_steps(2);
}

/// Steps until the Accounts screen is idle (a job runs on a real thread).
pub(super) fn wait_sync_idle(h: &mut AppHarness) {
    crate::test_support::wait_until("Accounts screen still busy", || {
        h.run_steps(1);
        !app(h).ctl.busy_for_test()
    });
    h.run_steps(2);
}

pub(super) fn scratch_dir(h: &AppHarness) -> PathBuf {
    match &app(h).ws.as_ref().unwrap().session.source {
        osrs_sync::SaveTarget::Folder { dir, .. } => dir.clone(),
        t => panic!("unexpected target {t:?}"),
    }
}

/// Painted texts of the last frame that read exactly `text`, as (pos, colour).
pub(super) fn painted(h: &AppHarness, text: &str) -> Vec<egui::Color32> {
    fn walk(s: &egui::Shape, text: &str, out: &mut Vec<egui::Color32>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == text => {
                out.push(t.galley.job.sections.first().map_or(egui::Color32::PLACEHOLDER, |s| s.format.color))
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

/// The font families of the last frame's painted texts that read exactly `text`.
pub(super) fn painted_families(h: &AppHarness, text: &str) -> Vec<egui::FontFamily> {
    fn walk(s: &egui::Shape, text: &str, out: &mut Vec<egui::FontFamily>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == text => {
                out.extend(t.galley.job.sections.iter().map(|s| s.format.font_id.family.clone()))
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

/// Every painted `text` uses the body face (the readable sans), none of the pixel ones.
pub(super) fn assert_plain(h: &AppHarness, text: &str) {
    let fams = painted_families(h, text);
    assert!(!fams.is_empty(), "{text:?} is painted");
    let body = egui::FontFamily::Name("body".into());
    assert!(fams.iter().all(|f| *f == body), "{text:?} in {fams:?}");
}

/// Tag names are game words: the plain pixel face over the grid and in the strip's
/// tooltips (with or without the RuneScape fonts the family is "game").
#[test]
fn tag_names_use_the_game_face() {
    let mut h = bank_harness("bank-tag-face", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    let game = egui::FontFamily::Name("game".into());
    let open = tags(&h)[0].name.trim_end().to_string();
    let fams = painted_families(&h, &open);
    assert!(!fams.is_empty() && fams.iter().all(|f| *f == game), "header {open:?} in {fams:?}");
    let other = tags(&h)[1].name.trim_end().to_string();
    h.hover_at(centre_of(&h, &other));
    h.run_steps(8);
    let fams = painted_families(&h, &other);
    assert!(!fams.is_empty() && fams.iter().all(|f| *f == game), "tooltip {other:?} in {fams:?}");
}

/// Opens the add dialog with "+ Add items…" and types `text` into it.
pub(super) fn open_bank_add(h: &mut AppHarness, text: &str) {
    tap_on(h, "+ Add items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    let title = add_title(h);
    super::add_tests::dialog_type(h, &title, text);
}

/// The add dialog's title for the open tag as it is now.
pub(super) fn add_title(h: &AppHarness) -> String {
    let st = bank(h).state().unwrap();
    format!("Add items to {} \u{b7} {} free", st.open_tag().unwrap().name.trim_end(), st.room())
}

#[test]
fn add_dialog_names_use_plain_font() {
    let mut h = bank_harness("bank-add-font", vec2(412.0, 915.0));
    to_bank(&mut h);
    open_bank_add(&mut h, "ranarr");
    h.run_steps(2);
    assert_plain(&h, "Ranarr seed");
    assert_plain(&h, "Ranarr weed");
}

/// One tap on "+ Add items…" opens the add dialog; it adds each tapped item to the tag,
/// marks it ✓ and stays open.
#[test]
fn bank_add_dialog_adds_and_ticks() {
    use super::add_tests::{dialog_type, ticked};
    let mut h = bank_harness("bank-add-dialog", vec2(412.0, 915.0));
    to_bank(&mut h);
    let before = tags(&h)[0].items.clone();
    let free = bank(&h).state().unwrap().first_free_cell().unwrap();
    assert!(h.query_by_role(Role::TextInput).is_none(), "no search field on the screen");
    tap_on(&mut h, "+ Add items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label(&add_title(&h)).is_some(), "one tap shows the dialog");
    // The old "Add to <tag>" side panel had its heading, an "Add…" button and "Done adding".
    for old in ["Add to", "Add…", "Done adding"] {
        assert!(h.query_by_label(old).is_none(), "no panel in between: {old:?}");
    }
    let title = add_title(&h);
    dialog_type(&mut h, &title, "ranarr");
    assert!(h.query_by_label("Ranarr weed").is_some(), "both results");
    assert!(!ticked(&h, "Ranarr seed"));
    tap_on(&mut h, "Ranarr seed", PointerButton::Primary);
    h.run_steps(2);
    let items = &tags(&h)[0].items;
    assert_eq!(items.len(), before.len() + 1);
    let added = items.last().unwrap();
    assert_eq!((added.id, added.col, added.row), (RANARR_SEED, free.0, free.1), "in the first free cell");
    assert!(ticked(&h, "Ranarr seed"), "✓");
    assert!(h.query_by_label(&add_title(&h)).is_some(), "still open");
    tap_on(&mut h, "Ranarr weed", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(tags(&h)[0].items.last().unwrap().id, 257);
    assert!(ticked(&h, "Ranarr weed") && ticked(&h, "Ranarr seed"));
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label(&add_title(&h)).is_none(), "closed");
    assert_eq!(tags(&h)[0].items.len(), before.len() + 2, "what was added stays");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
    // Opened again: still marked, as the tag has it.
    tap_on(&mut h, "+ Add items\u{2026}", PointerButton::Primary);
    let title = add_title(&h);
    dialog_type(&mut h, &title, "ranarr");
    assert!(ticked(&h, "Ranarr seed"), "in the tag");
}

/// Items the open tag already has are marked ✓ in the add list, on a fresh dialog too.
#[test]
fn add_dialog_marks_items_in_the_tag() {
    use super::add_tests::{dialog_type, ticked};
    let mut h = bank_harness("bank-add-marks", PHONE);
    to_bank(&mut h);
    open_bank_add(&mut h, "secateurs");
    assert!(ticked(&h, "Magic secateurs"), "the tag has it");
    let title = add_title(&h);
    dialog_type(&mut h, &title, "rake");
    assert!(!ticked(&h, "Rake"), "the tag doesn't");
}

/// The open tag's copies of the secateurs.
fn secateurs(h: &AppHarness) -> usize {
    tags(h)[0].items.iter().filter(|i| i.id == MAGIC_SECATEURS).count()
}

#[test]
fn a_ticked_row_adds_a_copy() {
    use super::add_tests::ticked;
    // The dialog.
    let mut h = bank_harness("bank-add-copy-dialog", PHONE);
    to_bank(&mut h);
    let before = secateurs(&h);
    open_bank_add(&mut h, "secateurs");
    assert!(ticked(&h, "Magic secateurs"), "marked before the tap");
    tap_on(&mut h, "Magic secateurs", PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(secateurs(&h), before + 1, "dialog");
    assert!(ticked(&h, "Magic secateurs"), "still marked");
    // The inspector (grid cells have the item's name too: the row is the one under the
    // search field).
    let mut h = bank_harness("bank-add-copy-inspector", vec2(1280.0, 800.0));
    to_bank(&mut h);
    let before = secateurs(&h);
    let search = points(&h, h.get_by_role(Role::TextInput).rect());
    retype(&mut h, search.center(), "secateurs");
    h.run_steps(3);
    let row = h
        .get_all_by_label("Magic secateurs")
        .find(|n| {
            let r = points(&h, n.rect());
            r.left() >= search.left() - 1.0 && r.top() >= search.bottom()
        })
        .expect("the row");
    assert_eq!(row.accesskit_node().toggled(), Some(eframe::egui::accesskit::Toggled::True), "marked");
    let pos = points(&h, row.rect()).center();
    tap(&mut h, pos, PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(secateurs(&h), before + 1, "inspector");
}

#[test]
fn bank_grid_shows_herb_label() {
    let mut h = bank_harness("bank-herb-label", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    // The first item of the open tag stands in for a Ranarr seed (the list names it so).
    let id = tags(&h)[0].items[0].id;
    let item = |id: i32, name: &str| Item { id, name: name.into(), variant: false };
    h.state_mut().as_mut().unwrap().items.db = ItemDb::from_items(vec![item(id, "Ranarr seed")]);
    h.run_steps(3);
    assert!(!painted(&h, "R").is_empty(), "label shown");
    let (white, black) = (egui::Color32::WHITE, egui::Color32::BLACK);
    let shapes = painted(&h, "R");
    assert!(shapes.iter().all(|c| *c == white || *c == black), "only ink and shadow: {shapes:?}");
    assert!(shapes.contains(&white), "seeds are white");
    assert!(shapes.contains(&black), "the 1 px shadow is painted in the dark colour");
    assert_eq!(shapes.iter().filter(|c| **c == black).count(), shapes.iter().filter(|c| **c == white).count(), "one shadow per label");
    h.state_mut().as_mut().unwrap().display.settings.seeds = false;
    h.run_steps(3);
    assert!(painted(&h, "R").is_empty(), "label gone with the switch off");
    h.state_mut().as_mut().unwrap().display.settings.seeds = true;
    h.state_mut().as_mut().unwrap().items.db = ItemDb::from_items(vec![item(id, "Grimy ranarr weed")]);
    h.run_steps(3);
    let shapes = painted(&h, "R");
    assert!(shapes.contains(&theme::GRIMY), "grimy is green");
    assert!(shapes.iter().all(|c| *c == theme::GRIMY || *c == black), "no white ink on grimy: {shapes:?}");
}

#[test]
fn bank_grid_shows_plant_labels() {
    let mut h = bank_harness("bank-plant-label", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    let ids: Vec<i32> = tags(&h)[0].items.iter().take(3).map(|i| i.id).collect();
    assert_eq!(ids.len(), 3, "the tag has three items");
    let item = |id: i32, name: &str| Item { id, name: name.into(), variant: false };
    h.state_mut().as_mut().unwrap().items.db =
        ItemDb::from_items(vec![item(ids[0], "Oak seedling"), item(ids[1], "Oak seedling (w)"), item(ids[2], "Magic sapling")]);
    h.run_steps(3);
    let oak = painted(&h, "OAK");
    assert!(oak.contains(&theme::WATERED), "the (w) one is blue");
    assert!(oak.contains(&egui::Color32::WHITE), "the other is white");
    assert!(oak.iter().all(|c| [theme::WATERED, egui::Color32::WHITE, egui::Color32::BLACK].contains(c)), "{oak:?}");
    assert!(painted(&h, "MAG").contains(&egui::Color32::WHITE), "sapling label");
    h.state_mut().as_mut().unwrap().display.settings.plants = false;
    h.run_steps(3);
    assert!(painted(&h, "OAK").is_empty() && painted(&h, "MAG").is_empty(), "none with the switch off");
}

/// A herb label (and its shadow) sits 1 pt inside its cell: the shadow isn't cut off at
/// the cell's edge, and the ink clears the hover and selected box's edge.
#[test]
fn herb_label_inside_its_cell() {
    let mut h = bank_harness("bank-herb-inset", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    let it = tags(&h)[0].items[0].clone();
    h.state_mut().as_mut().unwrap().items.db = ItemDb::from_items(vec![Item { id: it.id, name: "Ranarr seed".into(), variant: false }]);
    h.run_steps(3);
    let cell = bank(&h).cell_rect_for_test(it.col, it.row);
    let labels: Vec<(egui::Rect, egui::Color32)> = flat_shapes(&h)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == "R" => Some((egui::Rect::from_min_size(t.pos, t.galley.size()), t.galley.job.sections[0].format.color)),
            _ => None,
        })
        .filter(|(r, _)| r.intersects(cell))
        .collect();
    assert_eq!(labels.len(), 2, "ink and shadow: {labels:?}");
    for (r, c) in &labels {
        assert!(cell.contains_rect(*r), "{c:?} at {r:?} within the cell {cell:?}");
    }
    let ink = labels.iter().find(|(_, c)| *c == egui::Color32::WHITE).unwrap().0;
    assert!(ink.left() >= cell.left() + 1.0 && ink.bottom() <= cell.bottom() - 1.0, "the ink clears the box edge: {ink:?} in {cell:?}");
}

/// The last frame's shapes, nested ones flattened.
pub(super) fn flat_shapes(h: &AppHarness) -> Vec<egui::Shape> {
    fn walk(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut out = Vec::new();
    for cs in &h.output().shapes {
        walk(&cs.shape, &mut out);
    }
    out
}

/// The (fill, edge) of every edged box painted exactly over grid cell (`c`, `r`): a
/// hover, drop-target or selection box (the sunken cell under it has no stroke).
fn boxes_on(h: &AppHarness, c: i32, r: i32) -> Vec<(egui::Color32, egui::Color32)> {
    let cell = bank(h).cell_rect_for_test(c, r);
    flat_shapes(h)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) if r.rect == cell && r.stroke.width > 0.0 => Some((r.fill, r.stroke.color)),
            _ => None,
        })
        .collect()
}

/// Whether `rect` is drawn as a sunken cell: a SLOT_FILL square over it, a 1 px
/// SLOT_SHADE edge along its top and left and a 1 px SLOT_LIGHT edge along its bottom
/// and right (each a thin filled rect on the edge).
pub(super) fn is_sunken(h: &AppHarness, rect: egui::Rect) -> bool {
    let px = 1.0 / h.ctx.pixels_per_point();
    let near = |a: f32, b: f32| (a - b).abs() <= px;
    let rects: Vec<egui::epaint::RectShape> = flat_shapes(h)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) if r.stroke.width == 0.0 && rect.expand(px).contains_rect(r.rect) => Some(r),
            _ => None,
        })
        .collect();
    let has = |color: egui::Color32, f: &dyn Fn(egui::Rect) -> bool| rects.iter().any(|r| r.fill == color && f(r.rect));
    let thin_h = |r: egui::Rect| near(r.height(), px) && near(r.width(), rect.width());
    let thin_v = |r: egui::Rect| near(r.width(), px) && near(r.height(), rect.height());
    has(theme::SLOT_FILL, &|r| near(r.left(), rect.left()) && near(r.right(), rect.right()) && near(r.top(), rect.top()) && near(r.bottom(), rect.bottom()))
        && has(theme::SLOT_SHADE, &|r| thin_h(r) && near(r.top(), rect.top()))
        && has(theme::SLOT_SHADE, &|r| thin_v(r) && near(r.left(), rect.left()))
        && has(theme::SLOT_LIGHT, &|r| thin_h(r) && near(r.bottom(), rect.bottom()))
        && has(theme::SLOT_LIGHT, &|r| thin_v(r) && near(r.right(), rect.right()))
}

/// Every cell, empty or holding an item, is the same sunken cell (no dots); the cell an
/// item is dragged over shows the drop-target box on top.
#[test]
fn empty_and_filled_cells_are_the_same_sunken_cell() {
    let mut h = bank_harness("bank-sunken-cells", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    let (c, r) = bank(&h).state().unwrap().first_free_cell().unwrap();
    let centre = bank(&h).cell_center_for_test(c, r);
    assert!(is_sunken(&h, bank(&h).cell_rect_for_test(c, r)), "the empty cell");
    let first = tags(&h)[0].items[0].clone();
    assert!(is_sunken(&h, bank(&h).cell_rect_for_test(first.col, first.row)), "a filled cell");
    assert!(!flat_shapes(&h).into_iter().any(|s| matches!(s, egui::Shape::Circle(_))), "no dots");
    assert_eq!(boxes_on(&h, c, r), [], "no box");
    // Dragged over, it is the drop target: a box.
    let it = tags(&h)[0].items[0].clone();
    let from = bank(&h).cell_center_for_test(it.col, it.row);
    h.hover_at(from);
    h.drag_at(from);
    h.hover_at(from + vec2(12.0, 0.0));
    // Off the centre, so the dragged copy's box isn't on the cell.
    let over = centre + vec2(5.0, 5.0);
    h.hover_at(over);
    h.run_steps(2);
    assert_eq!(boxes_on(&h, c, r), [(theme::HOVER_FILL, theme::HOVER_EDGE)], "the drop target");
    h.drop_at(over);
    h.run_steps(2);
    let moved = tags(&h)[0].items.iter().find(|x| x.id == it.id).map(|x| (x.col, x.row));
    assert_eq!(moved, Some((c, r)), "dropped there");
}

/// An item dragged over another item's cell shows that cell as the drop target: a box.
#[test]
fn filled_cell_is_a_drop_target_box() {
    let mut h = bank_harness("bank-filled-drop", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    let items = tags(&h)[0].items.clone();
    let (a, b) = (items[0].clone(), items[1].clone());
    assert_eq!(boxes_on(&h, b.col, b.row), [], "no box before");
    let from = bank(&h).cell_center_for_test(a.col, a.row);
    h.hover_at(from);
    h.drag_at(from);
    h.hover_at(from + vec2(12.0, 0.0));
    let over = bank(&h).cell_center_for_test(b.col, b.row) + vec2(5.0, 5.0);
    h.hover_at(over);
    h.run_steps(2);
    assert_eq!(boxes_on(&h, b.col, b.row), [(theme::HOVER_FILL, theme::HOVER_EDGE)], "the drop target");
    h.drop_at(over);
    h.run_steps(2);
    let after = &tags(&h)[0].items;
    let on = |col, row| after.iter().find(|x| (x.col, x.row) == (col, row)).map(|x| x.id);
    assert_eq!((on(b.col, b.row), on(a.col, a.row)), (Some(a.id), Some(b.id)), "the two traded places");
}

/// The strip's "+" slot is drawn with a dashed control edge, apart from the tags (the
/// open one keeps its gold box).
#[test]
fn new_tag_slot_has_a_dashed_edge() {
    let mut h = bank_harness("bank-new-tag-dashed", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    // Painted a tag's size in the middle of its row (the row is its hit area).
    let row = points(&h, h.get_by_label("New tag").rect());
    let slot = Rect::from_center_size(row.center(), bank(&h).tag_slot_for_test(0).size());
    let shapes = flat_shapes(&h);
    let dashes = shapes
        .iter()
        .filter(|s| matches!(s, egui::Shape::LineSegment { points, stroke } if stroke.color == theme::EDGE_CONTROL && points.iter().all(|p| slot.expand(1.0).contains(*p))))
        .count();
    assert!(dashes >= 8, "a dashed edge: {dashes} dashes");
    assert!(!shapes.iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.rect == slot && r.stroke.width > 0.0)), "no solid box");
    let open = bank(&h).tag_slot_for_test(0);
    assert!(shapes.iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.rect == open && r.stroke.color == theme::GOLD)), "the open tag's gold box");
}

/// The tag strip's tabs are sunken cells like the grid's; the open one has its gold box
/// on top.
#[test]
fn tag_tabs_are_sunken_cells() {
    let mut h = bank_harness("bank-sunken-tabs", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    let t = tags(&h);
    assert!(t.len() >= 2, "a closed tag to look at");
    let tab = |h: &AppHarness, i: usize| bank(h).tag_slot_for_test(i);
    assert!(is_sunken(&h, tab(&h, 1)), "a closed tag");
    assert!(is_sunken(&h, tab(&h, 0)), "the open tag, under its box");
    let open = tab(&h, 0);
    assert!(flat_shapes(&h).iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.rect == open && r.stroke.color == theme::GOLD)), "its gold box");
}

/// On a wide (and tall) desktop window the cells grow to 77 pt, room for a sprite at 2x.
#[test]
fn wide_window_cells_fit_double_sprites() {
    let mut h = bank_harness("bank-wide-cells", vec2(1600.0, 1080.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    let it = tags(&h)[0].items[0].clone();
    let ctx = h.ctx.clone();
    h.state_mut().as_mut().unwrap().icons.insert_sized_for_test(&ctx, it.id, [36, 32]);
    h.run_steps(2);
    let cell = bank(&h).cell_rect_for_test(it.col, it.row);
    assert_eq!(cell.width(), 77.0, "the 80 pt step less the gap");
    // The sprite as painted: a textured mesh in the cell, at twice its size.
    let images: Vec<egui::Rect> = flat_shapes(&h)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => Some(m.calc_bounds()),
            _ => None,
        })
        .filter(|r| cell.contains_rect(*r))
        .collect();
    assert_eq!(images.len(), 1, "{images:?}");
    assert_eq!(images[0].size(), vec2(72.0, 64.0));
}

/// The tag rail's slots are cells too: on a wide window a tag's icon is drawn at 2x, as
/// the grid's items are (B14).
#[test]
fn wide_window_tag_slots_fit_double_sprites() {
    let mut h = bank_harness("bank-wide-tag-slots", vec2(1600.0, 1080.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    let icon = tags(&h)[0].icon;
    let ctx = h.ctx.clone();
    h.state_mut().as_mut().unwrap().icons.insert_sized_for_test(&ctx, icon, [36, 32]);
    h.run_steps(2);
    let slot = bank(&h).tag_slot_for_test(0);
    assert_eq!(slot.width(), 77.0, "the grid's cell");
    let images: Vec<egui::Rect> = flat_shapes(&h)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => Some(m.calc_bounds()),
            _ => None,
        })
        .filter(|r| slot.contains_rect(*r))
        .collect();
    assert_eq!(images.len(), 1, "{images:?}");
    assert_eq!(images[0].size(), vec2(72.0, 64.0));
}

/// An item sits in its sunken cell; a box on top only while hovered, and the selected one
/// keeps its gold box.
#[test]
fn items_are_unboxed_until_hovered() {
    let mut h = bank_harness("bank-unboxed", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    let it = tags(&h)[0].items[0].clone();
    assert_eq!(boxes_on(&h, it.col, it.row), [], "no box");
    let centre = bank(&h).cell_center_for_test(it.col, it.row);
    h.hover_at(centre);
    h.run_steps(2);
    assert_eq!(boxes_on(&h, it.col, it.row), [(theme::HOVER_FILL, theme::HOVER_EDGE)], "hovered");
    click(&h, centre, PointerButton::Primary);
    h.run_steps(3);
    h.remove_cursor();
    h.run_steps(2);
    assert_eq!(bank(&h).selected_for_test(), Some(0));
    assert_eq!(boxes_on(&h, it.col, it.row), [(theme::SELECTED_FILL, theme::GOLD)], "selected");
}

/// An item without a sprite shows its first letters (muted, in the overlay face) in the
/// grid, the add dialog and a row's icon; its id only in the tooltip.
#[test]
fn missing_sprite_shows_letters_everywhere() {
    let mut h = bank_harness("bank-letters", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h);
    to_bank(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    // Grid: Magic secateurs is known, other items of the tag are not.
    let overlay = egui::FontFamily::Name("overlay".into());
    let fams = painted_families(&h, "Ms");
    assert!(!fams.is_empty(), "letters for Magic secateurs");
    assert!(fams.iter().all(|f| *f == overlay), "{fams:?}");
    assert!(painted(&h, "Ms").iter().all(|c| *c == theme::MUTED));
    let unknown = tags(&h)[0].items.iter().any(|it| app(&h).items.db.get(it.id).is_none());
    assert_eq!(!painted(&h, "?").is_empty(), unknown, "\"?\" for an item the list doesn't know");
    for it in &tags(&h)[0].items {
        assert!(painted(&h, &it.id.to_string()).is_empty(), "no id {} in the grid", it.id);
    }
    // ...the id is in its tooltip.
    h.hover_at(centre_of(&h, "Magic secateurs"));
    h.run_steps(8);
    assert!(!painted(&h, &format!("Item {MAGIC_SECATEURS}")).is_empty(), "id in the tooltip");
    h.remove_cursor();
    h.run_steps(2);
    // Add dialog rows.
    let before = painted(&h, "Rw").len();
    open_bank_add(&mut h, "ranarr");
    h.run_steps(2);
    assert!(painted(&h, "Rw").len() > before, "letters for Ranarr weed in the add dialog");
    assert!(painted_families(&h, "Rw").iter().all(|f| *f == overlay));
    // A row's icon (ground items, swap lines).
    let db = bank_db();
    let dir = std::env::temp_dir().join("bankstander-ui-tests").join(format!("row-letters-{}", std::process::id()));
    let mut icons = Icons::new(&dir, crate::icons::offline);
    let rh = super::visual_tests::themed(&super::visual_tests::Fonts::none(), move |ui| {
        crate::ui::widgets::RowIcons { db: &db, icons: &mut icons }.slot(ui, "Spade", true);
    });
    let t = super::visual_tests::texts(&rh, |t| t == "Sp");
    assert_eq!(t.len(), 1, "letters for Spade in its row icon");
    assert_eq!(t[0].galley.job.sections[0].format.font_id.family, overlay);
    assert!(super::visual_tests::texts(&rh, |t| t == "952").is_empty(), "no id");
}

#[test]
fn display_switches_save_and_apply() {
    let mut h = bank_harness("bank-display", vec2(1000.0, 1800.0));
    wait_sync_idle(&mut h);
    to_settings(&mut h);
    tap_on(&mut h, "Herb seeds", PointerButton::Primary);
    h.run_steps(2);
    assert!(!app(&h).display.settings.seeds);
    assert!(!app(&h).saved_display().seeds, "saved");
    tap_on(&mut h, "Label length Medium", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(app(&h).saved_display().length, crate::settings::LabelLength::Medium);
}

/// "Bank: hold before dragging (ms, touch screens)" and "Swaps: hold before dragging (ms, touch screens)": number
/// fields, 250 at first, each saved and put in use on its own as it is typed; digits
/// only, 0 to 1000 (anything else is refused with a note); "Reset to default" (disabled
/// at the default) puts one back to 250.
#[test]
fn drag_hold_settings_save_apply_and_reset() {
    let mut h = bank_harness("bank-drag-hold", vec2(1000.0, 1800.0));
    wait_sync_idle(&mut h);
    to_settings(&mut h);
    let holds = |h: &AppHarness| (app(h).display.settings.bank_drag_hold.ms(), app(h).display.settings.swaps_drag_hold.ms());
    let saved = |h: &AppHarness| {
        let s = app(h).saved_display();
        (s.bank_drag_hold.ms(), s.swaps_drag_hold.ms())
    };
    // Each setting's field: the first below its title.
    let fields = |h: &AppHarness| -> Vec<(String, egui::Pos2)> {
        ["Bank", "Swaps"]
            .iter()
            .map(|which| {
                let title = points(h, h.get_by_label(&format!("{which}: hold before dragging (ms, touch screens)")).rect());
                let n = h
                    .query_all_by_role(Role::TextInput)
                    .filter(|n| points(h, n.rect()).top() >= title.bottom())
                    .min_by(|a, b| points(h, a.rect()).top().total_cmp(&points(h, b.rect()).top()))
                    .unwrap();
                (n.value().unwrap_or_default(), points(h, n.rect()).center())
            })
            .collect()
    };
    let set = |h: &mut AppHarness, i: usize, text: &str| {
        let at = fields(h)[i].1;
        retype(h, at, text);
        h.run_steps(2);
    };
    let values = |h: &AppHarness| fields(h).into_iter().map(|(v, _)| v).collect::<Vec<_>>();
    assert_eq!(holds(&h), (250, 250));
    assert_eq!(values(&h), ["250", "250"]);
    for which in ["Bank", "Swaps"] {
        assert!(h.query_by_label(&format!("{which}: hold before dragging (ms, touch screens)")).is_some(), "{which}");
        let name = format!("Reset {which}: hold before dragging (ms, touch screens) to default");
        assert!(h.get_by_role_and_label(Role::Button, &name).accesskit_node().is_disabled(), "{which}: at the default");
    }
    let help = "0 = drag at once; swipe on empty space to scroll.";
    assert_eq!(h.query_all_by_label(help).count(), 2, "the help line under each");
    let refused = "0 to 1000 ms.";
    set(&mut h, 0, "0");
    assert_eq!(holds(&h), (0, 250), "the bank's alone");
    assert_eq!(saved(&h), (0, 250), "saved");
    set(&mut h, 1, "5x00");
    assert_eq!(values(&h)[1], "500", "digits only");
    assert_eq!(holds(&h), (0, 500), "the swaps' alone");
    assert_eq!(saved(&h), (0, 500));
    assert!(h.query_by_label(refused).is_none());
    set(&mut h, 0, "1500");
    assert_eq!(values(&h)[0], "1500");
    assert_eq!(h.query_all_by_label(refused).count(), 1, "past the range: refused, with a note");
    assert_eq!(holds(&h), (0, 500), "kept");
    set(&mut h, 0, "");
    assert_eq!(h.query_all_by_label(refused).count(), 1, "empty: refused too");
    assert_eq!(holds(&h), (0, 500));
    set(&mut h, 0, "1000");
    assert!(h.query_by_label(refused).is_none());
    assert_eq!(holds(&h), (1000, 500), "the most there is");
    tap_on(&mut h, "Reset Bank: hold before dragging (ms, touch screens) to default", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(holds(&h), (250, 500), "reset the bank's only");
    assert_eq!(saved(&h), (250, 500));
    assert_eq!(values(&h), ["250", "500"]);
    assert!(h.get_by_role_and_label(Role::Button, "Reset Bank: hold before dragging (ms, touch screens) to default").accesskit_node().is_disabled());
    assert!(!h.get_by_role_and_label(Role::Button, "Reset Swaps: hold before dragging (ms, touch screens) to default").accesskit_node().is_disabled());
}

/// "Bank: hold before dragging (ms, touch screens)" at 0: a swipe on an item drags it at once; the swaps
/// chips still wait for their own (250 ms) hold.
#[test]
fn bank_hold_zero_drags_items_at_once_and_leaves_swaps_alone() {
    use crate::settings::DragHold;
    let mut h = scrolling_bank("bank-hold-off");
    h.ctx.set_os(eframe::egui::os::OperatingSystem::Android);
    h.state_mut().as_mut().unwrap().display.settings.bank_drag_hold = DragHold::from_ms(0).unwrap();
    h.run_steps(2);
    let target = bank(&h).state().unwrap().first_free_cell().unwrap();
    let from = bank(&h).cell_center_for_test(0, 2);
    let to = bank(&h).cell_center_for_test(target.0, target.1);
    finger_drag(&mut h, from, to, 0);
    let it = &tags(&h)[0].items[0];
    assert_eq!((it.id, it.col, it.row), (MAGIC_SECATEURS, target.0, target.1), "dragged at once");
    assert_eq!(crate::herb_labels::current(&h.ctx).swaps_drag_hold.ms(), 250);
}

/// At 0, a swipe that starts on an empty slot (or the grid's padding) scrolls the grid;
/// nothing moves.
#[test]
fn bank_hold_zero_swipe_on_an_empty_slot_scrolls() {
    use crate::settings::DragHold;
    let mut h = scrolling_bank("bank-hold-zero-empty");
    h.ctx.set_os(eframe::egui::os::OperatingSystem::Android);
    h.state_mut().as_mut().unwrap().display.settings.bank_drag_hold = DragHold::from_ms(0).unwrap();
    h.run_steps(2);
    let before = tags(&h);
    let free = bank(&h).state().unwrap().first_free_cell().unwrap();
    let from = bank(&h).cell_center_for_test(free.0, free.1);
    flick(&mut h, from, from - vec2(0.0, 150.0));
    let after = bank(&h).cell_center_for_test(free.0, free.1);
    assert!(after.y < from.y - 50.0, "the grid scrolled: {from:?} -> {after:?}");
    assert_eq!(tags(&h), before, "nothing moved");
}

#[test]
fn bank_hold_short_swipe_on_an_item_scrolls() {
    let mut h = scrolling_bank("bank-hold-short-swipe");
    let before = tags(&h);
    let from = bank(&h).cell_center_for_test(0, 2);
    finger_drag(&mut h, from, from - vec2(0.0, 120.0), 0);
    assert!(tags(&h) == before, "nothing moved");
}

#[test]
fn bank_hand_check() {
    let mut h = bank_harness("bank-hand-check", vec2(1000.0, 720.0));
    wait_sync_idle(&mut h); // the start-up status read
    to_bank(&mut h);
    let before = tags(&h);
    assert_eq!(before[0].name, "farming ");
    assert_eq!(bank(&h).state().unwrap().open, 0, "farming is open");

    // 1. Move Magic secateurs into the free row.
    // (The tag has 7409 three times; this is the first, at column 0, row 2.)
    let idx = before[0].items.iter().position(|i| i.id == MAGIC_SECATEURS).unwrap();
    assert_eq!((before[0].items[idx].col, before[0].items[idx].row), (0, 2));
    let target = bank(&h).state().unwrap().first_free_cell().unwrap();
    let from = bank(&h).cell_center_for_test(0, 2);
    let to = bank(&h).cell_center_for_test(target.0, target.1);
    drag(&mut h, from, to);
    assert_eq!((tags(&h)[0].items[idx].col, tags(&h)[0].items[idx].row), target, "moved");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);

    // 2. Add Ranarr seed through the add dialog (tap a result: first free cell).
    let free = bank(&h).state().unwrap().first_free_cell().unwrap();
    open_bank_add(&mut h, "ranarr");
    assert!(h.query_by_label("Ranarr weed").is_some(), "both results shown");
    tap_on(&mut h, "Ranarr seed", PointerButton::Primary);
    h.run_steps(2);
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);
    let farming = &tags(&h)[0];
    let added = farming.items.last().unwrap();
    assert_eq!((added.id, added.col, added.row), (RANARR_SEED, free.0, free.1));
    assert_eq!(farming.items.len(), before[0].items.len() + 1);

    // 3. Tap it in the grid: its bank swaps panel opens.
    tap_on(&mut h, "Ranarr seed", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(bank(&h).swaps_open_for_test(), Some(RANARR_SEED));
    assert!(h.query_by_label("No bank swaps for Ranarr seed yet.").is_some());

    // 4. "+ New bank swap", Withdraw-All first.
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    h.run_steps(2);
    tap_on(&mut h, "Withdraw-All", PointerButton::Primary);
    h.run_steps(2);
    let f = swaps(&h);
    let added = f.lines.iter().position(|l| l.name == "Ranarr seed" && l.options == ["Withdraw-All"]).expect("the new line");
    let mut sorted = f.clone();
    crate::swaps_state::sort_lines(&mut sorted);
    assert_eq!(f, sorted, "the new line lands in its A-Z place");
    assert!(h.query_by_label("Withdraw-All, left-click").is_some(), "the new line is shown in the panel");
    assert_eq!(dirty(&h), [FileKind::EntrySwaps, FileKind::Preferences2]);

    // 5. Save (the session bar, one tap).
    let save = centre_of(&h, "Save");
    tap(&mut h, save, PointerButton::Primary);
    wait_sync_idle(&mut h);
    assert!(dirty(&h).is_empty(), "saved and reloaded");

    // The files on disk (the scratch copy).
    let dir = scratch_dir(&h);
    let swaps_before = SwapFile::parse(&fixture("entryswaps.dat")).unwrap();
    let swaps_after = SwapFile::parse(&std::fs::read(dir.join("entryswaps.dat")).unwrap()).unwrap();
    assert_eq!(swaps_after.lines[added], osrs_formats::SwapLine::from_csv("Ranarr seed,Withdraw-All"), "written in its A-Z place");
    let mut rest = swaps_after.clone();
    rest.lines.remove(added);
    assert_eq!(rest.lines, swaps_before.lines, "existing lines untouched (the fixture is sorted)");

    let p0 = Prefs::parse(&fixture("preferences2.dat")).unwrap();
    let p1 = Prefs::parse(&std::fs::read(dir.join("preferences2.dat")).unwrap()).unwrap();
    assert_eq!((p1.version, &p1.tail), (p0.version, &p0.tail));
    let keys = |p: &Prefs| p.records.iter().map(|r| r.key).collect::<Vec<_>>();
    assert_eq!(keys(&p1), keys(&p0), "same records, same order");
    let slot = before[0].slot.unwrap() as u16;
    let farming_arrays = [0x05a2 + 3 * slot, 0x05a3 + 3 * slot, 0x05a4 + 3 * slot];
    let mut changed = Vec::new();
    for (a, b) in p0.records.iter().zip(&p1.records) {
        if a.value != b.value {
            changed.push(a.key);
            let (Value::IntArray { subtype: s0, values: v0 }, Value::IntArray { subtype: s1, values: v1 }) = (&a.value, &b.value) else {
                panic!("record {:#06x} changed and is not an int array", a.key);
            };
            assert_eq!(s0, s1, "subtype kept");
            let diff: Vec<String> =
                v0.iter().zip(v1).enumerate().filter(|(_, (x, y))| x != y).map(|(i, (x, y))| format!("[{i}] {x}->{y}")).collect();
            eprintln!("record {:#06x}: {} -> {} values; changed {diff:?}; appended {:?}", a.key, v0.len(), v1.len(), &v1[v0.len().min(v1.len())..]);
        }
    }
    assert_eq!(changed, farming_arrays, "only the farming tag's id/column/row arrays changed");
    let after = osrs_formats::read_tags(&p1).unwrap();
    let it = &after[0].items[idx];
    assert_eq!((it.id, it.col, it.row), (MAGIC_SECATEURS, target.0, target.1));
    let it = after[0].items.last().unwrap();
    assert_eq!((it.id, it.col, it.row), (RANARR_SEED, free.0, free.1));
    for (a, b) in before.iter().zip(&after).skip(1) {
        assert_eq!(a, b, "other tags unchanged");
    }
}

#[test]
fn drawing_the_bank_marks_nothing_changed() {
    let mut h = bank_harness("bank-draw", vec2(420.0, 900.0));
    to_bank(&mut h);
    h.get_by_label("+ Add items\u{2026}").click();
    h.run_steps(3);
    assert!(h.query_by_label(&add_title(&h)).is_some());
    assert!(dirty(&h).is_empty(), "opening the add dialog changes nothing");
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);
    let fishing = tag_centre(&h, "fishing");
    tap(&mut h, fishing, PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(bank(&h).state().unwrap().open, 2, "tapping a tag opens it");
    assert!(dirty(&h).is_empty(), "{:?}", dirty(&h));
}

/// Android: the touch release can come with no pointer position; the drop uses the
/// last position seen.
#[test]
fn touch_drag_drops_where_the_finger_was_last_seen() {
    let mut h = bank_harness("bank-touch-drag", vec2(420.0, 900.0));
    to_bank(&mut h);
    let target = bank(&h).state().unwrap().first_free_cell().unwrap();
    let from = bank(&h).cell_center_for_test(0, 2);
    let to = bank(&h).cell_center_for_test(target.0, target.1);
    let touch = |phase, pos| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: None };
    let button = |pressed, pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(touch(TouchPhase::Start, from));
    h.event(Event::PointerMoved(from));
    h.event(button(true, from));
    h.run_steps(3); // held 0.3 s: past the hold that arms a touch drag
    for p in [from + vec2(10.0, 0.0), (from + to.to_vec2()) / 2.0, to] {
        h.event(touch(TouchPhase::Move, p));
        h.event(Event::PointerMoved(p));
        h.run_steps(1);
    }
    h.event(touch(TouchPhase::End, to));
    h.event(button(false, to));
    h.event(Event::PointerGone);
    h.run_steps(2);
    let it = &tags(&h)[0].items[0];
    assert_eq!((it.id, it.col, it.row), (MAGIC_SECATEURS, target.0, target.1));
    assert!(h.query_by_label("Choose Option").is_none(), "a drag is not a hold");
}

/// A phone-sized bank whose grid is taller than its view, so it scrolls.
fn scrolling_bank(tag: &str) -> AppHarness {
    let mut h = bank_harness(tag, vec2(420.0, 560.0));
    to_bank(&mut h);
    h
}

/// A swipe that starts on an item scrolls the grid; the item stays where it is.
#[test]
fn flick_on_bank_item_scrolls_and_moves_nothing() {
    let mut h = scrolling_bank("bank-flick");
    let before = tags(&h);
    let from = bank(&h).cell_center_for_test(0, 2);
    flick(&mut h, from, from - vec2(0.0, 150.0));
    let after = bank(&h).cell_center_for_test(0, 2);
    assert!(after.y < from.y - 50.0, "the grid scrolled: {from:?} -> {after:?}");
    assert_eq!(tags(&h), before, "nothing moved");
    assert!(dirty(&h).is_empty());
    assert!(h.query_by_label("Choose Option").is_none());
}

/// A swipe that starts on a tag scrolls the tag strip up and down; no tag is reordered.
#[test]
fn flick_on_tag_strip_scrolls() {
    let mut h = bank_harness("bank-tag-flick", vec2(420.0, 330.0));
    to_bank(&mut h);
    let before = tags(&h);
    assert!(before.len() >= 2);
    let first = tag_centre(&h, before[0].name.trim_end());
    flick(&mut h, first, first - vec2(0.0, 100.0));
    let after = tag_centre(&h, before[0].name.trim_end());
    assert!(after.y < first.y - 30.0, "the strip scrolled: {first:?} -> {after:?}");
    assert_eq!(tags(&h), before, "no tag moved");
    assert!(dirty(&h).is_empty());
    assert!(h.query_by_label("Choose Option").is_none());
}

/// Held still for 0.25 s, a touch picks the item up: moving then drags it, and the grid
/// stays put under the finger.
#[test]
fn hold_250_then_move_drags_bank_item() {
    let mut h = scrolling_bank("bank-hold-drag");
    // An edit already there (to the swaps): the drop's own edit then changes nothing above
    // the grid (the copy's chip already has its own row beside Undo), so a moved cell
    // means a scrolled grid.
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_swaps(s, false, |f| {
        f.lines.remove(0);
    });
    h.run_steps(3);
    let target = bank(&h).state().unwrap().first_free_cell().unwrap();
    let from = bank(&h).cell_center_for_test(0, 2);
    let to = bank(&h).cell_center_for_test(target.0, target.1);
    finger_drag(&mut h, from, to, 3);
    let it = &tags(&h)[0].items[0];
    assert_eq!((it.id, it.col, it.row), (MAGIC_SECATEURS, target.0, target.1));
    assert_eq!(bank(&h).cell_center_for_test(0, 2), from, "the grid did not scroll");
    assert!(h.query_by_label("Choose Option").is_none(), "a drag is not a hold");
}

/// Held for 0.8 s (past the menu's 0.5 s and egui's own long touch), then moved: the
/// item is dragged to the empty cell, and no menu opens.
#[test]
fn long_hold_then_move_drags_an_item() {
    let mut h = scrolling_bank("bank-long-hold-drag");
    let target = bank(&h).state().unwrap().first_free_cell().unwrap();
    let from = bank(&h).cell_center_for_test(0, 2);
    let to = bank(&h).cell_center_for_test(target.0, target.1);
    finger_drag(&mut h, from, to, 8);
    let it = &tags(&h)[0].items[0];
    assert_eq!((it.id, it.col, it.row), (MAGIC_SECATEURS, target.0, target.1));
    assert!(h.query_by_label("Choose Option").is_none(), "a hold that moves is a drag");
}

/// Held still for 0.6 s and let go: the item's menu opens; nothing moves.
#[test]
fn still_hold_on_an_item_opens_its_menu_on_release() {
    let mut h = scrolling_bank("bank-hold-menu");
    let before = tags(&h);
    let from = bank(&h).cell_center_for_test(0, 2);
    finger(&h, TouchPhase::Start, from);
    h.run_steps(6);
    assert!(h.query_by_label("Choose Option").is_none(), "not while held");
    finger(&h, TouchPhase::End, from);
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some(), "menu open");
    assert!(h.query_by_label("Remove Magic secateurs").is_some());
    assert_eq!(tags(&h), before, "nothing moved");
    assert!(dirty(&h).is_empty());
}

/// A finger on a desktop touch screen: [`finger`] with the OS left as it is (a desktop's),
/// so egui learns of the touch screen from the touch itself.
fn desktop_finger(h: &AppHarness, phase: TouchPhase, pos: egui::Pos2) {
    h.event(Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: None });
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    match phase {
        TouchPhase::Start => {
            h.event(Event::PointerMoved(pos));
            h.event(button(true));
        }
        TouchPhase::Move => h.event(Event::PointerMoved(pos)),
        TouchPhase::End | TouchPhase::Cancel => {
            h.event(button(false));
            h.event(Event::PointerGone);
        }
    }
}

/// [`finger_drag`] with [`desktop_finger`].
fn desktop_finger_drag(h: &mut AppHarness, from: egui::Pos2, to: egui::Pos2, hold: usize) {
    desktop_finger(h, TouchPhase::Start, from);
    h.run_steps(hold);
    for k in 1..=3 {
        desktop_finger(h, TouchPhase::Move, from + (to - from) * (k as f32 / 3.0));
        h.run_steps(1);
    }
    desktop_finger(h, TouchPhase::End, to);
    h.run_steps(2);
}

/// The very first touch on a desktop touch screen (egui has seen no touch before it, and
/// the item was sensed for a mouse drag last frame) still needs the hold: a flick moves
/// nothing; a 300 ms hold then a move drags the item, as on the phone.
#[test]
fn first_touch_on_a_desktop_touch_screen_needs_the_hold() {
    let mut h = bank_harness("bank-desktop-touch", vec2(420.0, 560.0));
    to_bank(&mut h);
    assert_ne!(h.ctx.os(), egui::os::OperatingSystem::Android, "a desktop OS");
    assert!(!h.ctx.input(|i| i.has_touch_screen()), "no touch seen yet");
    let before = tags(&h);
    // A free cell in the item's row or below: in view wherever the flick scrolls to.
    let cells = crate::bank_state::placements(&before[0].items);
    let target = (0..).map(|n| (n % crate::bank_state::GRID_COLS, 2 + n / crate::bank_state::GRID_COLS)).find(|c| !cells.contains(c)).unwrap();
    let from = bank(&h).cell_center_for_test(0, 2);
    let to = bank(&h).cell_center_for_test(target.0, target.1);
    desktop_finger_drag(&mut h, from, to, 1);
    assert!(tags(&h) == before, "a flick moves nothing");
    assert!(dirty(&h).is_empty());
    h.run_steps(5);
    let from = bank(&h).cell_center_for_test(0, 2);
    let to = bank(&h).cell_center_for_test(target.0, target.1);
    desktop_finger_drag(&mut h, from, to, 3);
    let i = tags(&h)[0].items.iter().position(|it| it.id == MAGIC_SECATEURS).unwrap();
    assert_eq!(crate::bank_state::placements(&tags(&h)[0].items)[i], target, "a hold, then a move drags");
    assert!(h.query_by_label("Choose Option").is_none(), "a drag is not a hold");
}

/// With a mouse a drag starts at once, no hold needed.
#[test]
fn mouse_drag_starts_immediately() {
    let mut h = scrolling_bank("bank-mouse-drag");
    let target = bank(&h).state().unwrap().first_free_cell().unwrap();
    let from = bank(&h).cell_center_for_test(0, 2);
    let to = bank(&h).cell_center_for_test(target.0, target.1);
    h.hover_at(from);
    h.drag_at(from);
    h.hover_at(from + vec2(12.0, 0.0));
    h.hover_at(to);
    h.drop_at(to);
    h.run_steps(2);
    let it = &tags(&h)[0].items[0];
    assert_eq!((it.id, it.col, it.row), (MAGIC_SECATEURS, target.0, target.1));
}

#[test]
fn dragging_a_tag_reorders_the_strip() {
    let mut h = bank_harness("bank-tag-drag", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let (from, to) = (tag_centre(&h, "farming"), tag_centre(&h, "fishing"));
    drag(&mut h, from, to);
    let names: Vec<String> = tags(&h).iter().map(|t| t.name.clone()).collect();
    assert_eq!(names[..3], ["bird house", "fishing", "farming "]);
    assert_eq!(tags(&h)[bank(&h).state().unwrap().open].name, "farming ", "the moved tag stays open");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
}

#[test]
fn item_menu_removes_the_item() {
    let mut h = bank_harness("bank-item-menu", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let n = tags(&h)[0].items.len();
    let cell = bank(&h).cell_center_for_test(0, 2); // the first of three Magic secateurs
    tap(&mut h, cell, PointerButton::Secondary);
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some());
    assert!(h.query_by_label("Bank swaps Magic secateurs").is_some());
    h.get_by_label("Remove Magic secateurs").click();
    h.run_steps(2);
    let items = &tags(&h)[0].items;
    assert_eq!(items.len(), n - 1);
    assert_eq!(items.iter().filter(|i| i.id == MAGIC_SECATEURS).count(), 2, "only the one in that cell");
    assert!(items.iter().all(|i| (i.col, i.row) != (0, 2)));
}

/// Clicks the first of the three Magic secateurs (cell 0, 2), which selects it; its index.
fn select_secateurs(h: &mut AppHarness) -> usize {
    let cell = bank(h).cell_center_for_test(0, 2);
    tap(h, cell, PointerButton::Primary);
    h.run_steps(2);
    let k = bank(h).selected_for_test().expect("the clicked item is selected");
    let at = crate::bank_state::placements(&tags(h)[0].items)[k];
    assert_eq!(at, (0, 2));
    k
}

/// On the desktop Delete removes the selected item, with the same Undo toast as the
/// item menu's Remove; the selection goes with it.
#[test]
fn delete_key_removes_the_selected_item() {
    let mut h = bank_harness("bank-delete-key", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let n = tags(&h)[0].items.len();
    select_secateurs(&mut h);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    let items = &tags(&h)[0].items;
    assert_eq!(items.len(), n - 1);
    assert!(items.iter().all(|i| (i.col, i.row) != (0, 2)), "the one in that cell went");
    assert!(h.query_by_label("Removed \"Magic secateurs\"").is_some(), "the menu's Undo toast");
    assert!(h.query_by_label("Undo Removed \"Magic secateurs\"").is_some());
    assert_eq!(bank(&h).selected_for_test(), None);
    // Nothing selected: Delete does nothing.
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(tags(&h)[0].items.len(), n - 1);
}

/// The arrow keys move the selection to the next item that way (→ in reading order);
/// Alt+arrow moves the selected item one cell (as a drag onto it would), and it stays
/// selected.
#[test]
fn alt_arrow_moves_it() {
    let mut h = bank_harness("bank-alt-arrow", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let k = select_secateurs(&mut h);
    let cells = crate::bank_state::placements(&tags(&h)[0].items);
    // The next item in reading order after (0, 2).
    let next = (0..cells.len()).filter(|&i| (cells[i].1, cells[i].0) > (2, 0)).min_by_key(|&i| (cells[i].1, cells[i].0)).unwrap();
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(bank(&h).selected_for_test(), Some(next), "→ selects the next item");
    h.key_press(egui::Key::ArrowLeft);
    h.run_steps(2);
    assert_eq!(bank(&h).selected_for_test(), Some(k), "← back");
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
    h.run_steps(2);
    let after = crate::bank_state::placements(&tags(&h)[0].items);
    assert_eq!(after[k], (0, 3), "moved one cell down");
    assert_eq!(bank(&h).selected_for_test(), Some(k), "still selected");
    assert!(h.query_by_label("Moved \"Magic secateurs\"").is_some(), "Undo toast as for a drag");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
    // At the left edge Alt+← moves nothing.
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowLeft);
    h.run_steps(2);
    assert_eq!(crate::bank_state::placements(&tags(&h)[0].items), after);
}

#[test]
fn duplicate_menu_adds_copy() {
    let mut h = bank_harness("bank-item-duplicate", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let before = tags(&h)[0].items.clone();
    let free = bank(&h).state().unwrap().first_free_cell().unwrap();
    let cell = bank(&h).cell_center_for_test(0, 2); // the first of three Magic secateurs
    tap(&mut h, cell, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label("Duplicate Magic secateurs").click();
    h.run_steps(2);
    let items = &tags(&h)[0].items;
    assert_eq!(items.len(), before.len() + 1);
    assert_eq!(items[..before.len()], before[..], "the others stay put");
    let copy = items.last().unwrap();
    assert_eq!((copy.id, copy.col, copy.row), (MAGIC_SECATEURS, free.0, free.1), "a copy in the first free cell");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
    // Removing the copy removes only it.
    let at = bank(&h).cell_center_for_test(free.0, free.1);
    tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label("Remove Magic secateurs").click();
    h.run_steps(2);
    assert_eq!(tags(&h)[0].items, before);
}

/// On the phone, a tag held for 0.8 s and then moved is dragged: the strip reorders and
/// no menu opens.
#[test]
fn long_hold_then_move_reorders_tags() {
    let mut h = bank_harness("bank-tag-long-hold", vec2(420.0, 900.0));
    to_bank(&mut h);
    let (from, to) = (tag_centre(&h, "farming"), tag_centre(&h, "fishing"));
    finger_drag(&mut h, from, to, 8);
    let names: Vec<String> = tags(&h).iter().map(|t| t.name.clone()).collect();
    assert_eq!(names[..3], ["bird house", "fishing", "farming "]);
    assert!(h.query_by_label("Choose Option").is_none(), "a hold that moves is a drag");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
}

#[test]
fn long_press_on_a_tag_opens_its_menu_and_does_not_reorder() {
    let mut h = bank_harness("bank-tag-hold", vec2(420.0, 900.0));
    to_bank(&mut h);
    let pos = tag_centre(&h, "farming");
    let touch = |phase| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: None };
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(touch(TouchPhase::Start));
    h.event(Event::PointerMoved(pos));
    h.event(button(true));
    h.run_steps(10); // 1 s: past egui's own drag-by-holding time too
    h.event(touch(TouchPhase::End));
    h.event(button(false));
    h.run_steps(2);
    assert!(h.query_by_label("Rename farming").is_some(), "menu open");
    assert!(h.query_by_label("Delete farming").is_some());
    assert!(dirty(&h).is_empty());
}

#[test]
fn adding_a_tag_goes_straight_to_name_and_icon() {
    let mut h = bank_harness("bank-add-tag", vec2(1000.0, 720.0));
    to_bank(&mut h);
    tap_on(&mut h, "New tag", PointerButton::Primary);
    h.run_steps(2);
    // Verified in game (Task 13): no experimental confirmation, no badge.
    assert!(h.query_by_label("Add a bank tag (experimental)").is_none(), "no confirmation");
    assert!(h.query_by_label("experimental").is_none(), "no badge");
    let fields: Vec<_> = h.get_all_by_role(Role::TextInput).map(|n| points(&h, n.rect()).center()).collect();
    assert_eq!(fields.len(), 2, "tag name and search");
    tap(&mut h, fields[0], PointerButton::Primary);
    h.event(Event::Text("herbs".into()));
    h.run_steps(1);
    tap(&mut h, fields[1], PointerButton::Primary);
    h.event(Event::Text("rake".into()));
    h.run_steps(2);
    tap_on(&mut h, "Rake", PointerButton::Primary);
    h.run_steps(2);
    let t = tags(&h);
    assert_eq!(t.len(), 7);
    assert_eq!((t[6].name.as_str(), t[6].icon, t[6].items.len(), t[6].slot), ("herbs", 5341, 0, Some(6)));
    assert_eq!(bank(&h).state().unwrap().open, 6);
}

/// Delete tag deletes at once (no confirm); its snack's Undo brings the tag back.
#[test]
fn delete_tag_has_no_confirm() {
    let mut h = bank_harness("bank-delete-tag", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let before = tags(&h);
    let thieving = tag_centre(&h, "Thieving");
    tap(&mut h, thieving, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label("Delete Thieving").click();
    h.run_steps(3);
    assert!(h.query_by_label("Delete Thieving?").is_none(), "no confirm");
    assert!(!h.ctx.memory(|m| m.top_modal_layer().is_some()), "no dialog");
    assert_eq!(tags(&h).len(), 5);
    assert!(tags(&h).iter().all(|t| t.name != "Thieving"));
    assert!(h.query_by_label("Deleted tag \"Thieving\"").is_some(), "the snack");
    press_button(&mut h, "Undo Deleted tag \"Thieving\"");
    h.run_steps(3);
    assert_eq!(tags(&h), before, "the tag is back");
    assert!(dirty(&h).is_empty());
}

/// The session's prefs, as edited so far (not saved).
pub(super) fn session_prefs(h: &AppHarness) -> Prefs {
    match app(h).ws.as_ref().unwrap().session.prefs() {
        crate::session::Parsed::Ok(p) => p.clone(),
        _ => panic!("prefs not parsed"),
    }
}

/// Taps the text field at `pos`, selects all of it and types `text` (desktop path of
/// `text_input::field`: an egui TextEdit).
pub(super) fn retype(h: &mut AppHarness, pos: egui::Pos2, text: &str) {
    tap(h, pos, PointerButton::Primary);
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(Event::Text(text.into()));
    h.run_steps(2);
}

#[test]
fn renaming_a_tag_that_is_not_open() {
    let mut h = bank_harness("bank-rename-closed", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let before = tags(&h);
    let i = before.iter().position(|t| t.name == "Thieving").unwrap();
    assert_ne!(bank(&h).state().unwrap().open, i, "not the open tag");
    let p0 = session_prefs(&h);
    let thieving = tag_centre(&h, "Thieving");
    tap(&mut h, thieving, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label("Rename Thieving").click();
    h.run_steps(2);
    assert_eq!(bank(&h).state().unwrap().open, i, "opened");
    let field = points(&h, h.get_by_role(Role::TextInput).rect()).center();
    retype(&mut h, field, "Pickpocket");
    tap_on(&mut h, "Rename", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_role(Role::TextInput).is_none(), "rename row closed");
    assert_eq!(tags(&h)[i].name, "Pickpocket");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
    let p1 = session_prefs(&h);
    let keys = |p: &Prefs| p.records.iter().map(|r| r.key).collect::<Vec<_>>();
    assert_eq!(keys(&p1), keys(&p0), "same records, same order");
    let changed: Vec<u16> = p0.records.iter().zip(&p1.records).filter(|(a, b)| a.value != b.value).map(|(a, _)| a.key).collect();
    let name_key = 0x057a + before[i].slot.unwrap() as u16;
    assert_eq!(changed, [name_key], "only Thieving's name record");
    assert_eq!(p1.records.iter().find(|r| r.key == name_key).unwrap().value, Value::Str("Pickpocket".into()));
}

#[test]
fn a_refused_new_tag_name_keeps_the_panel_and_the_text() {
    let mut h = bank_harness("bank-new-tag-refused", vec2(1000.0, 720.0));
    to_bank(&mut h);
    tap_on(&mut h, "New tag", PointerButton::Primary);
    h.run_steps(2);
    let fields: Vec<_> = h.get_all_by_role(Role::TextInput).map(|n| points(&h, n.rect()).center()).collect();
    tap(&mut h, fields[0], PointerButton::Primary);
    h.event(Event::Text("herbs \u{1f33f}".into())); // not in Windows-1252
    h.run_steps(1);
    tap(&mut h, fields[1], PointerButton::Primary);
    h.event(Event::Text("rake".into()));
    h.run_steps(2);
    tap_on(&mut h, "Rake", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(tags(&h).len(), 6, "not added");
    assert!(dirty(&h).is_empty());
    assert!(h.query_by_label_contains("can't be used: the game can't store this character").is_some(), "the reason is shown");
    assert_eq!(h.get_all_by_label("New tag").count(), 2, "panel still open (strip button and panel title)");
    assert_eq!(h.get_all_by_role(Role::TextInput).count(), 2, "name and search fields");
    assert_eq!(h.get_all_by_role(Role::TextInput).next().unwrap().value().as_deref(), Some("herbs \u{1f33f}"), "text kept");
}

#[test]
fn reload_forgets_the_selected_item_and_its_swaps_panel() {
    let mut h = bank_harness("bank-reload", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let cell = bank(&h).cell_center_for_test(0, 2);
    tap(&mut h, cell, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(bank(&h).swaps_open_for_test(), Some(MAGIC_SECATEURS));
    h.state_mut().as_mut().unwrap().session_changed(); // as after opening a file or a Pull
    h.run_steps(2);
    assert_eq!(bank(&h).swaps_open_for_test(), None);
    assert_eq!(bank(&h).selected_for_test(), None);
}

/// An item the item list doesn't know: placeholder box, and "no swap data".
#[test]
fn unknown_item_has_no_swap_data() {
    let mut h = harness("bank-unknown", vec2(1000.0, 720.0)); // empty item list
    to_bank(&mut h);
    let label = format!("Item {MAGIC_SECATEURS}");
    tap_on(&mut h, &label, PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label("No swap data: this item isn't in the item list, so its name is unknown.").is_some());
    assert!(h.query_by_label_contains("item list isn't loaded").is_none(), "said only once asked");
    h.get_by_label("+ Add items\u{2026}").click();
    h.run_steps(2);
    assert!(h.query_by_label_contains("item list isn't loaded").is_some() || h.query_by_label_contains("still loading").is_some());
    // (Every dialog title says how many cells are free.)
    assert!(h.query_by_label_contains(" free").is_none(), "no dialog without an item list");
    let free = bank(&h).state().unwrap().first_free_cell().unwrap();
    let at = bank(&h).cell_center_for_test(free.0, free.1);
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label_contains(" free").is_none(), "nor from an empty cell");
}

#[test]
fn locked_entryswaps_keeps_tags_editable() {
    let dir = scratch_current("bank-locked-swaps");
    std::fs::write(dir.join("entryswaps.dat"), b"9\r\nnot a swap file\r\n").unwrap();
    let mut h = Harness::builder().with_size(vec2(1000.0, 720.0)).with_step_dt(0.1).build_ui_state(
        |ui: &mut egui::Ui, app: &mut Option<App>| {
            if let Some(a) = app {
                let full = ui.ctx().content_rect();
                let mut root = ui.new_child(egui::UiBuilder::new().max_rect(full));
                a.frame_ui(&mut root);
            }
        },
        None,
    );
    let mut a = App::styled(&h.ctx, dir.parent().unwrap().join("cache"), None, crate::icons::offline);
    let (target, layout) = osrs_sync::SaveTarget::for_folder(&dir, None, None).unwrap();
    a.ws = Some(Workspace::load(&osrs_sync::LocalFs, layout, target));
    a.session_changed();
    a.items.db = bank_db();
    *h.state_mut() = Some(a);
    to_bank(&mut h);
    let from = bank(&h).cell_center_for_test(0, 2);
    tap(&mut h, from, PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label_contains("entryswaps.dat: not understood").is_some());
    let free = bank(&h).state().unwrap().first_free_cell().unwrap();
    let to = bank(&h).cell_center_for_test(free.0, free.1);
    drag(&mut h, from, to);
    assert_eq!(dirty(&h), [FileKind::Preferences2], "tags still editable");
}

// ---- One bank swap per kind (2026-12-15) ------------------------------------------

/// The bank with `lines` (CSV) added to the session's entryswaps, and the swaps panel
/// of Magic secateurs (farming tag, column 0, row 2; the fixture has no line for it).
fn secateurs_panel(tag: &str, lines: &[&str]) -> AppHarness {
    secateurs_panel_at(tag, vec2(1000.0, 720.0), lines)
}

/// [`secateurs_panel`] in a window of `size`.
pub(super) fn secateurs_panel_at(tag: &str, size: egui::Vec2, lines: &[&str]) -> AppHarness {
    let mut h = bank_harness(tag, size);
    {
        let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
        crate::test_support::edit_swaps(s, false, |f| {
            for l in lines {
                let l = osrs_formats::SwapLine::from_csv(l);
                crate::swaps_state::add_short_line(f, &l.name, l.options);
            }
        });
    }
    to_bank(&mut h);
    let cell = bank(&h).cell_center_for_test(0, 2);
    tap(&mut h, cell, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(bank(&h).swaps_open_for_test(), Some(MAGIC_SECATEURS));
    h
}

fn secateurs_lines(h: &AppHarness) -> Vec<String> {
    swaps(h).lines.iter().filter(|l| l.name == "Magic secateurs").map(|l| l.options.join(",")).collect()
}

pub(super) fn has_button(h: &AppHarness, label: &str) -> bool {
    h.query_all_by_role_and_label(Role::Button, label).next().is_some()
}

/// The chooser's chips (buttons whose label starts so).
fn chips_starting(h: &AppHarness, prefix: &str) -> Vec<String> {
    h.get_all_by_role(Role::Button).filter_map(|n| n.accesskit_node().label()).filter(|l| l.starts_with(prefix)).collect()
}

/// The centre of the lowest text field on screen.
fn lowest_field(h: &AppHarness) -> egui::Pos2 {
    h.get_all_by_role(Role::TextInput).map(|n| points(h, n.rect()).center()).max_by(|a, b| a.y.total_cmp(&b.y)).expect("a text field")
}

/// Types `text` into the "Other option" field (the panel's only one).
fn other_option(h: &mut AppHarness, text: &str) {
    let field = lowest_field(h);
    retype(h, field, text);
}

fn add_enabled(h: &AppHarness) -> bool {
    !h.get_by_role_and_label(Role::Button, "Add").accesskit_node().is_disabled()
}

/// With a withdraw line, "+ New bank swap" offers the deposit menu only; once the
/// item has both, it is gone.
#[test]
fn bank_swap_adder_offers_only_the_missing_kind() {
    let mut h = secateurs_panel("bank-one-per-kind", &["Magic secateurs,Withdraw-1"]);
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label("Click the option that should come first:").is_some());
    assert_eq!(chips_starting(&h, "Withdraw-"), ["Withdraw-1, left-click"], "only the line's own chip, no withdraw chips to add");
    assert!(has_button(&h, "Deposit-All") && has_button(&h, "Deposit-1"), "the deposit menu is offered");
    tap_on(&mut h, "Deposit-All", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(secateurs_lines(&h), ["Withdraw-1", "Deposit-All"]);
    assert!(!has_button(&h, "+ New bank swap"), "both kinds there: nothing to add");
    assert!(h.query_by_label_contains("Click a swap to edit it; drag to reorder. The first shown option is the left-click.").is_some(), "the hint still explains the lines");
}

/// A mixed line (deposit and withdraw options) is the item's swap of both kinds: the
/// panel shows it as such and offers no "+ New bank swap".
#[test]
fn bank_swap_adder_counts_a_mixed_line_as_both_kinds() {
    let h = secateurs_panel("bank-one-per-kind-mixed", &["Magic secateurs,Deposit-All,Withdraw-1"]);
    assert!(h.query_by_label("Bank \u{b7} Deposit + Withdraw").is_some(), "the line, labelled");
    assert!(!has_button(&h, "+ New bank swap"), "both kinds there: nothing to add");
}

/// "Other option" adds only a bank option of a kind the item doesn't have yet.
#[test]
fn other_option_refuses_a_second_kind_and_non_bank_text() {
    let mut h = secateurs_panel("bank-other-option", &["Magic secateurs,Withdraw-1"]);
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    h.run_steps(2);
    other_option(&mut h, "Withdraw-14");
    assert!(!add_enabled(&h), "a second withdraw line");
    assert!(h.query_by_label("This item already has a withdraw swap: edit it above.").is_some());
    other_option(&mut h, "Bank fillers");
    assert!(!add_enabled(&h), "not a bank option");
    assert!(h.query_by_label("Start with Deposit- and an amount, e.g. Deposit-14.").is_some());
    other_option(&mut h, "Deposit-14");
    assert!(add_enabled(&h));
    assert!(h.query_by_label_contains("already has").is_none() && h.query_by_label_contains("Start with").is_none());
    tap_on(&mut h, "Add", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(secateurs_lines(&h), ["Withdraw-1", "Deposit-14"]);
}

/// With no bank line, non-bank text is refused too, and the note names both kinds.
#[test]
fn other_option_refuses_non_bank_text_on_a_new_item() {
    let mut h = secateurs_panel("bank-other-nonbank", &[]);
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    h.run_steps(2);
    assert!(has_button(&h, "Withdraw-1") && has_button(&h, "Deposit-1"), "both menus offered");
    other_option(&mut h, "Wield");
    assert!(!add_enabled(&h));
    assert!(h.query_by_label("Start with Withdraw- or Deposit- and an amount, e.g. Withdraw-14.").is_some());
    other_option(&mut h, "Withdraw-14");
    assert!(add_enabled(&h));
    tap_on(&mut h, "Add", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(secateurs_lines(&h), ["Withdraw-14"]);
}

/// A file with two withdraw lines (the game writes one per custom amount) keeps both:
/// both shown, never merged, and the adder offers the deposit menu only.
#[test]
fn two_withdraw_lines_are_kept_and_shown() {
    let mut h = secateurs_panel("bank-two-withdraw", &["Magic secateurs,Withdraw-14", "Magic secateurs,Withdraw-500"]);
    assert!(h.query_by_label("Withdraw-14, left-click").is_some() && h.query_by_label("Withdraw-500, left-click").is_some());
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(chips_starting(&h, "Withdraw-"), ["Withdraw-14, left-click", "Withdraw-500, left-click"], "the lines' chips only");
    assert!(has_button(&h, "Deposit-All"));
    h.run_steps(4);
    assert_eq!(secateurs_lines(&h), ["Withdraw-14", "Withdraw-500"], "kept as they are");
}

/// Tapping a swap chip in the bank panel opens that line's editor and changes nothing.
#[test]
fn bank_panel_chip_tap_opens_editor() {
    let mut h = secateurs_panel("bank-chip-tap", &["Magic secateurs,Withdraw-1,Withdraw-All"]);
    let (before, edited) = (swaps(&h), dirty(&h));
    assert!(h.query_by_label_contains("Click a swap to edit it; drag to reorder. The first shown option is the left-click.").is_some());
    assert!(!has_button(&h, "Back to the game's order Withdraw-All"));
    tap_on(&mut h, "Withdraw-All", PointerButton::Primary);
    h.run_steps(2);
    assert!(has_button(&h, "Back to the game's order Withdraw-All") && has_button(&h, "Done"), "the editor is open");
    assert!(swaps(&h) == before && dirty(&h) == edited, "nothing moved");
}

/// A line whose name differs only in case ("magic secateurs") is the item's too: listed
/// in its panel, editable there, and it counts for the one-per-kind rule.
#[test]
fn a_case_variant_line_is_listed_and_editable() {
    let mut h = secateurs_panel("bank-case-variant", &["magic secateurs,Withdraw-1"]);
    let lower = |h: &AppHarness| swaps(h).lines.iter().filter(|l| l.name == "magic secateurs").map(|l| l.options.join(",")).collect::<Vec<_>>();
    assert!(h.query_by_label("No bank swaps for Magic secateurs yet.").is_none());
    assert!(has_button(&h, "Edit magic secateurs"), "the line is listed");
    tap_on(&mut h, "Edit magic secateurs", PointerButton::Primary);
    h.run_steps(2);
    assert!(has_button(&h, "Back to the game's order Withdraw-1"), "in edit mode");
    tap_on(&mut h, "Placeholder", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(lower(&h), ["Withdraw-1,Placeholder"], "edited in place, its name kept");
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(chips_starting(&h, "Withdraw-"), ["Withdraw-1, left-click"], "the line's chip only: no withdraw chips to add");
    assert!(has_button(&h, "Deposit-All"), "the deposit menu is offered");
    assert!(secateurs_lines(&h).is_empty(), "no exact-name line was made");
}

/// Edit of a deposit line can't make it a second withdraw line through "+ custom".
#[test]
fn edit_cannot_turn_a_line_into_a_second_of_a_kind() {
    let mut h = secateurs_panel("bank-edit-kind", &["Magic secateurs,Withdraw-1", "Magic secateurs,Deposit-All"]);
    let edits = h.get_all_by_role_and_label(Role::Button, "Edit Magic secateurs").map(|n| points(&h, n.rect()).center()).collect::<Vec<_>>();
    assert_eq!(edits.len(), 2);
    let deposit = *edits.iter().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    tap(&mut h, deposit, PointerButton::Primary);
    h.run_steps(2);
    assert!(has_button(&h, "Back to the game's order Deposit-All"), "the deposit line in edit mode");
    assert!(!has_button(&h, "Withdraw-5"), "its own menu only");
    tap_on(&mut h, "+ custom", PointerButton::Primary);
    h.run_steps(2);
    let field = lowest_field(&h);
    retype(&mut h, field, "Withdraw-5");
    assert!(!add_enabled(&h));
    assert!(h.query_by_label("This item already has a withdraw swap.").is_some());
    retype(&mut h, field, "Deposit-5");
    assert!(add_enabled(&h));
    tap_on(&mut h, "Add", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(secateurs_lines(&h), ["Withdraw-1", "Deposit-All,Deposit-5"]);
}

// ---- Screenshots -----------------------------------------------------------------

/// A harness for review PNGs: the machine's cached item list and a temp copy of its
/// cached icons, and the RuneScape fonts if
/// `BANKSTANDER_FONTS` points at a folder with them.
fn bank_shot_harness(tag: &str, size: egui::Vec2, ppp: f32) -> AppHarness {
    let mut h = shot_harness(tag, size, ppp);
    if std::env::var_os("BANKSTANDER_FONTS").is_some() {
        with_rs_fonts(&mut h);
    }
    with_icon_copy(&mut h, tag);
    to_bank(&mut h);
    h
}

/// Icons from a temp copy of the machine's cached icons.
pub(super) fn with_icon_copy(h: &mut AppHarness, tag: &str) {
    // A temp copy of the cached icons: missing ones are fetched into the copy, so the
    // app's own cache is only read.
    let cache = std::env::temp_dir().join("bankstander-ui-tests").join(format!("{tag}-icons-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache);
    std::fs::create_dir_all(cache.join("item-icons")).unwrap();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let real = PathBuf::from(local).join("bankstander").join("cache").join("item-icons");
        for e in std::fs::read_dir(real).into_iter().flatten().flatten() {
            if e.path().extension().is_some_and(|x| x == "png") {
                let _ = std::fs::copy(e.path(), cache.join("item-icons").join(e.file_name()));
            }
        }
    }
    h.state_mut().as_mut().unwrap().icons = Icons::new(&cache, crate::icons::offline);
}

/// Steps until the icons on screen have loaded (failing after 10 s).
pub(super) fn settle_icons(h: &mut AppHarness) {
    crate::test_support::wait_until("icons still loading", || {
        h.run_steps(1);
        !app(h).icons.busy()
    });
    h.run_steps(2);
}

/// The first farming item with bank swap lines, if any (else the first item).
fn item_with_bank_swaps(h: &AppHarness) -> (usize, i32) {
    let f = swaps(h);
    let t = &tags(h)[0];
    let idx = t
        .items
        .iter()
        .position(|it| app(h).items.db.get(it.id).is_some_and(|i| f.lines.iter().any(|l| l.name == i.name && l.options.iter().any(|o| o.starts_with("Withdraw-") || o.starts_with("Deposit-")))))
        .unwrap_or(0);
    (idx, t.items[idx].id)
}

fn cell_of(h: &AppHarness, idx: usize) -> egui::Pos2 {
    let it = &tags(h)[0].items[idx];
    bank(h).cell_center_for_test(it.col, it.row)
}

#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn bank_screenshots() {
    // Desktop.
    let mut h = bank_shot_harness("bank-shot-wide", vec2(1000.0, 720.0), 1.0);
    settle_icons(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-11-bank.png");
    let (idx, _) = item_with_bank_swaps(&h);
    let cell = cell_of(&h, idx);
    tap(&mut h, cell, PointerButton::Secondary);
    h.run_steps(3);
    save(&mut h, "task-11-bank-menu.png");

    // Phone-ish: ~420 dp wide at 2x.
    let mut h = bank_shot_harness("bank-shot-narrow", vec2(420.0, 900.0), 2.0);
    settle_icons(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-11-bank-narrow.png");

    open_bank_add(&mut h, "ranarr");
    settle_icons(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-11-picker.png");
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);

    let (idx, _) = item_with_bank_swaps(&h);
    let cell = cell_of(&h, idx);
    tap(&mut h, cell, PointerButton::Primary);
    h.run_steps(2);
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    settle_icons(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-11-swaps-panel.png");
}

/// On the phone, a field in the Bank's bottom panel that the keyboard would cover is
/// scrolled up above it, and the native field goes with it.
#[test]
fn bank_panel_field_is_scrolled_above_the_keyboard() {
    use crate::text_input::fake::Call;
    let mut h = bank_harness("bank-keyboard", vec2(412.0, 915.0));
    let fake = crate::text_input::fake::install(&h.ctx);
    to_bank(&mut h);
    tap_on(&mut h, "New tag", PointerButton::Primary);
    h.run_steps(3);
    let search = points(&h, h.get_by_label("Search items").rect());
    assert!(search.top() > 915.0 * 0.5, "low on the screen, in the bottom panel: {search:?}");
    tap(&mut h, search.center(), PointerButton::Primary);
    h.run_steps(2);
    assert!(fake.lock().unwrap().calls.iter().any(|c| matches!(c, Call::Show(..))), "typing in place");
    // The keyboard comes up to well above the field.
    let ppp = h.ctx.pixels_per_point();
    let keyboard_top = search.top() - 60.0;
    fake.lock().unwrap().keyboard = ((915.0 - keyboard_top) * ppp).round() as i32;
    h.run_steps(4);
    let now = points(&h, h.get_by_label("Search items").rect());
    assert!(now.bottom() <= keyboard_top + 0.5, "scrolled above the keyboard: {now:?}, keyboard from {keyboard_top}");
    let last_move = fake.lock().unwrap().calls.iter().rev().find_map(|c| match c {
        Call::Move(_, at) => Some(*at),
        _ => None,
    });
    let field_px = last_move.expect("the native field moved").field;
    assert!((field_px[3] as f32 / ppp - now.bottom()).abs() <= 1.0, "with the field: {field_px:?} vs {now:?}");
}

/// An item tapped before the new tag has a name: the error shows in the New tag panel, beside the
/// field to fix, not up in the grid's header.
#[test]
fn new_tag_error_shows_in_the_panel() {
    let mut h = bank_harness("bank-new-tag-error", vec2(1000.0, 720.0));
    to_bank(&mut h);
    tap_on(&mut h, "New tag", PointerButton::Primary);
    h.run_steps(2);
    let fields: Vec<_> = h.get_all_by_role(Role::TextInput).map(|n| points(&h, n.rect()).center()).collect();
    tap(&mut h, fields[1], PointerButton::Primary);
    h.event(Event::Text("rake".into()));
    h.run_steps(2);
    tap_on(&mut h, "Rake", PointerButton::Primary);
    h.run_steps(3);
    let msg = "Type a name for the new tag first.";
    assert_eq!(h.query_all_by_label(msg).count(), 1, "shown once");
    let at = points(&h, h.get_by_label(msg).rect());
    let field = points(&h, h.get_all_by_role(Role::TextInput).next().unwrap().rect());
    let panel_left = field.left() - 20.0;
    assert!(at.left() >= panel_left, "the error {at:?} is inside the side panel (field {field:?})");
}

/// With a line's editor open, the panel says once that the first option is the
/// left-click: the editor's note says it, the panel's hint no longer does.
#[test]
fn bank_panel_says_left_click_once() {
    let mut h = secateurs_panel("bank-left-click-once", &["Magic secateurs,Withdraw-1,Withdraw-All"]);
    tap_on(&mut h, "Withdraw-All", PointerButton::Primary);
    h.run_steps(2);
    assert!(has_button(&h, "Back to the game's order Withdraw-All"), "the editor is open");
    let says: Vec<String> = h.query_all_by(|_| true).filter_map(|n| { let a = n.accesskit_node(); a.label().or(a.value()).map(|l| l.to_string()) }).filter(|l| l.contains("the left-click")).collect();
    // (A wrapped label is also read out in runs, so the sentences are matched, not counted.)
    assert!(says.iter().any(|l| l == "The first is the left-click."), "the editor's note: {says:?}");
    assert!(says.iter().all(|l| !l.contains("first option")), "not the panel's hint too: {says:?}");
    assert!(h.query_by_label("Click a swap to edit it; drag to reorder.").is_some(), "the rest of the hint stays");
}

/// On the phone (touch: no right-click) the grid's hint says what a tap, a moving hold
/// and a still hold do (B9), at Body size: at 360 dp that takes two lines, never more.
#[test]
fn bank_hint_is_short_on_the_phone() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = bank_harness("bank-hint-phone", vec2(360.0, 800.0));
    to_bank(&mut h);
    let hint = points(&h, h.get_by_label(PHONE_HINT).rect());
    assert!(hint.height() < 3.0 * crate::ui::theme::BODY_SIZE, "two lines at most: {hint:?}");
}

/// The desktop's hint, in its words (B10), at Body size: it is the screen's only
/// instruction.
#[test]
fn bank_hint_line() {
    let mut h = bank_harness("bank-hint", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let hint = points(&h, h.get_by_label("Click an item for its bank swaps; right-click a tag or item for more.").rect());
    // Taller than the small line under it (both one line at this width).
    let small = points(&h, h.get_by_label(EMPTY_HINT_DESKTOP).rect());
    assert!(hint.height() > small.height() + 1.0, "Body size, not Small: {hint:?} {small:?}");
}

/// The same at the phone's size, where the panel is at the bottom: the error is on screen, once.
#[test]
fn new_tag_error_is_visible_on_the_phone() {
    let mut h = bank_harness("bank-new-tag-error-phone", vec2(412.0, 915.0));
    to_bank(&mut h);
    tap_on(&mut h, "New tag", PointerButton::Primary);
    h.run_steps(2);
    let fields: Vec<_> = h.get_all_by_role(Role::TextInput).map(|n| points(&h, n.rect()).center()).collect();
    tap(&mut h, *fields.last().unwrap(), PointerButton::Primary);
    h.event(Event::Text("rake".into()));
    h.run_steps(2);
    tap_on(&mut h, "Rake", PointerButton::Primary);
    h.run_steps(3);
    let msg = "Type a name for the new tag first.";
    assert_eq!(h.query_all_by_label(msg).count(), 1, "shown once");
    let at = points(&h, h.get_by_label(msg).rect());
    let screen = h.ctx.content_rect();
    assert!(screen.contains_rect(at), "on screen: {at:?} in {screen:?}");
    assert!(at.top() > screen.height() * 0.5, "in the bottom panel, not the grid header: {at:?}");
}

/// Rename, the "+ New bank swap" chooser and the bank swaps line editor are one at a
/// time: each opened closes the one before. Back closes the one open, then the panel;
/// the next Back goes to Accounts.
#[test]
fn back_closes_bank_rename_then_panel() {
    use super::accounts_tests::back;
    let mut h = secateurs_panel("bank-back", &["Magic secateurs,Withdraw-1"]);
    let before = (swaps(&h), tags(&h));
    tap_on(&mut h, "Withdraw-1, left-click", PointerButton::Primary);
    h.run_steps(2);
    assert!(has_button(&h, "Done"), "the line's editor is open");
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    h.run_steps(2);
    let chooser = "Click the option that should come first:";
    assert!(h.query_by_label(chooser).is_some(), "the chooser is open");
    assert!(!has_button(&h, "Done"), "in place of the line's editor");
    let open = tags(&h)[bank(&h).state().unwrap().open].name.trim_end().to_owned();
    let at = tag_centre(&h, &open);
    tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label(&format!("Rename {open}")).click();
    h.run_steps(2);
    assert!(has_button(&h, "Rename"), "the rename row is open");
    assert!(h.query_by_label(chooser).is_none(), "in place of the chooser");
    let field = h.get_all_by_role(Role::TextInput).find(|n| n.value().is_some_and(|v| v.trim_end() == open)).expect("the rename field");
    let at = points(&h, field.rect()).center();
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(2);
    assert!(h.ctx.text_edit_focused(), "typing in the rename field");
    back(&mut h);
    assert!(!has_button(&h, "Rename"), "Back closed the rename row");
    assert!(!h.ctx.text_edit_focused(), "and its field let go of the keyboard");
    assert_eq!(bank(&h).swaps_open_for_test(), Some(MAGIC_SECATEURS), "the panel still open");
    back(&mut h);
    assert_eq!(bank(&h).swaps_open_for_test(), None, "then the panel");
    assert_eq!(app(&h).screen, Screen::Bank);
    assert!((swaps(&h), tags(&h)) == before, "nothing changed");
    back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts);
}

/// The chooser of a closed bank swaps panel is gone with it: Back then goes on to
/// Accounts (nothing stale swallows it).
#[test]
fn back_after_closing_the_swaps_panel_leaves() {
    use super::accounts_tests::back;
    let mut h = secateurs_panel("bank-back-stale", &["Magic secateurs,Withdraw-1"]);
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label("Click the option that should come first:").is_some());
    tap_on(&mut h, "Close", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(bank(&h).swaps_open_for_test(), None, "the panel closed");
    back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts, "Back goes on to Accounts");
}

/// Escape during a drag cancels the drag only: the panel stays, nothing moves.
#[test]
fn escape_during_a_drag_cancels_only_the_drag() {
    let mut h = secateurs_panel("bank-escape-drag", &[]);
    let before = tags(&h);
    let target = bank(&h).state().unwrap().first_free_cell().unwrap();
    let from = bank(&h).cell_center_for_test(0, 2);
    let to = bank(&h).cell_center_for_test(target.0, target.1);
    h.hover_at(from);
    h.drag_at(from);
    h.hover_at(from + vec2(12.0, 0.0));
    h.hover_at(to);
    h.run_steps(1);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(bank(&h).swaps_open_for_test(), Some(MAGIC_SECATEURS), "the panel stays open");
    h.drop_at(to);
    h.run_steps(2);
    assert!(tags(&h) == before, "nothing moved");
    assert_eq!(bank(&h).swaps_open_for_test(), Some(MAGIC_SECATEURS));
    assert_eq!(app(&h).screen, Screen::Bank);
}

/// The bank panel's swap lines for an item are cards too, as in the Swaps list.
#[test]
fn bank_panel_lines_are_cards() {
    use super::swaps_tests::card_of;
    let h = secateurs_panel("bank-panel-cards", &["Magic secateurs,Withdraw-1,Withdraw-5", "Magic secateurs,Deposit-All"]);
    let rect = |label: &str| points(&h, h.get_by_role_and_label(Role::Button, label).rect());
    let mut pencils: Vec<Rect> = h.get_all_by_role_and_label(Role::Button, "Edit Magic secateurs").map(|n| points(&h, n.rect())).collect();
    pencils.sort_by(|a, b| a.top().total_cmp(&b.top()));
    assert_eq!(pencils.len(), 2, "{pencils:?}");
    let withdraw = card_of(&h, &[pencils[0], rect("Withdraw-1, left-click"), rect("Withdraw-5")]);
    let deposit = card_of(&h, &[pencils[1], rect("Deposit-All, left-click")]);
    assert!(!withdraw.intersects(deposit), "one card each: {withdraw:?} {deposit:?}");
    let gap = deposit.top() - withdraw.bottom();
    assert!((gap - crate::ui::theme::SPACE_S).abs() <= 0.5, "SPACE_S apart: {gap}");
}

/// Shift+F10 opens the focused item's Choose Option menu (U3): a keyboard reaches
/// Remove, Duplicate and Use as tag icon.
#[test]
fn shift_f10_opens_the_focused_items_menu() {
    let mut h = bank_harness("bank-shift-f10", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let cell = bank(&h).cell_center_for_test(0, 2); // the first of three Magic secateurs
    let item = h.get_all_by_label("Magic secateurs").find(|n| points(&h, n.rect()).contains(cell)).expect("the item's cell");
    item.focus();
    h.run_steps(2);
    assert!(h.query_by_label("Remove Magic secateurs").is_none(), "no menu before the key");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some(), "the menu opened");
    assert!(h.query_by_label("Remove Magic secateurs").is_some());
}

/// A tag's menu moves it down and up the strip (U3): reordering without a drag.
#[test]
fn tag_menu_moves_a_tag_down() {
    let mut h = bank_harness("bank-tag-menu-move", vec2(1000.0, 720.0));
    to_bank(&mut h);
    let names = |h: &AppHarness| tags(h).iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&h)[..3], ["farming ", "bird house", "fishing"]);
    let at = tag_centre(&h, "farming");
    tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    assert!(h.query_by_label("Move tag up farming").is_none(), "the first tag can't move up");
    h.get_by_label("Move tag down farming").click();
    h.run_steps(2);
    assert_eq!(names(&h)[..3], ["bird house", "farming ", "fishing"]);
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
    let at = tag_centre(&h, "farming");
    tap(&mut h, at, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label("Move tag up farming").click();
    h.run_steps(2);
    assert_eq!(names(&h)[..3], ["farming ", "bird house", "fishing"]);
}

/// On the desktop the holds before dragging say they are for touch screens (U7: a mouse
/// never waits); the phone's titles are as they were.
#[test]
fn hold_settings_say_touch_screens_on_desktop() {
    for phone in [false, true] {
        let _phone = phone.then(crate::ui::widgets::phone_touch_for_test);
        let mut h = bank_harness(&format!("bank-hold-titles-{phone}"), vec2(1000.0, 1800.0));
        wait_sync_idle(&mut h);
        to_settings(&mut h);
        for which in ["Bank", "Swaps"] {
            let (desktop, android) = (format!("{which}: hold before dragging (ms, touch screens)"), format!("{which}: hold before dragging (ms)"));
            assert_eq!(h.query_by_label(&desktop).is_some(), !phone, "phone {phone}: {desktop}");
            assert_eq!(h.query_by_label(&android).is_some(), phone, "phone {phone}: {android}");
        }
    }
}

/// The herb labels' length switch has a title, and each segment says what it sets (U8).
#[test]
fn label_length_is_named() {
    let mut h = bank_harness("bank-label-length", vec2(1000.0, 1800.0));
    wait_sync_idle(&mut h);
    to_settings(&mut h);
    assert!(h.query_by_label("Label length").is_some(), "the title");
    assert!(h.query_by_label("Label length Short").is_some());
    tap_on(&mut h, "Label length Medium", PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(app(&h).saved_display().length, crate::settings::LabelLength::Medium);
}

// ---- The game's 10 rows ---------------------------------------------------------------

/// The app on a scratch copy whose farming tag's items `edit` changed on disk first, as
/// a file the game (or an older editor) wrote: the session starts with nothing changed.
fn open_with_farming(ctx: &egui::Context, tag: &str, edit: impl FnOnce(&mut Vec<osrs_formats::TagItem>)) -> App {
    open_with_tags(ctx, tag, |t| edit(&mut t[0].items))
}

/// [`open_with_farming`] with the whole list of tags as `edit` leaves it.
fn open_with_tags(ctx: &egui::Context, tag: &str, edit: impl FnOnce(&mut Vec<BankTag>)) -> App {
    let dir = scratch_current(tag);
    let path = dir.join(FileKind::Preferences2.file_name());
    let mut p = Prefs::parse(&std::fs::read(&path).unwrap()).unwrap();
    let mut t = osrs_formats::read_tags(&p).unwrap();
    edit(&mut t);
    osrs_formats::write_tags(&mut p, &t).unwrap();
    std::fs::write(&path, p.to_bytes().unwrap()).unwrap();
    let mut app = App::styled(ctx, dir.parent().unwrap().join("cache"), None, crate::icons::offline);
    let (target, layout) = osrs_sync::SaveTarget::for_folder(&dir, None, None).unwrap();
    app.ws = Some(Workspace::load(&osrs_sync::LocalFs, layout, target));
    app.session_changed();
    app
}

/// The Bank with the farming tag as `edit` leaves it, at `size`.
fn bank_with_farming(tag: &str, size: egui::Vec2, edit: impl FnOnce(&mut Vec<osrs_formats::TagItem>)) -> AppHarness {
    let mut h = with_app_made(Harness::builder().with_size(size), |ctx| open_with_farming(ctx, tag, edit));
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    to_bank(&mut h);
    h
}

/// All 80 cells of the game's rows taken (Rakes).
fn eighty() -> Vec<osrs_formats::TagItem> {
    (0..80).map(|n| osrs_formats::TagItem { id: 5341, col: n % 8, row: n / 8 }).collect()
}

/// 49 cells taken: 31 free.
fn forty_nine() -> Vec<osrs_formats::TagItem> {
    eighty().into_iter().take(49).collect()
}

/// Two farming items moved below row 10, as in the user's game test.
fn two_below(items: &mut [osrs_formats::TagItem]) {
    let n = items.len();
    (items[n - 2].col, items[n - 2].row) = (3, 10);
    (items[n - 1].col, items[n - 1].row) = (5, 12);
}

const PHONE: egui::Vec2 = egui::Vec2::new(412.0, 915.0);
const WIDE: egui::Vec2 = egui::Vec2::new(1920.0, 1080.0);

/// The grid is the game's 10 rows, on the phone and on a tall desktop window alike: no
/// rows below them to fill the view, and none to drop on.
#[test]
fn bank_grid_has_the_games_10_rows() {
    for (tag, size) in [("bank-10-rows-phone", PHONE), ("bank-10-rows-wide", WIDE), ("bank-10-rows-tall", vec2(1000.0, 2000.0))] {
        let h = bank_with_farming(tag, size, |_| {});
        assert_eq!(bank(&h).grid_rows_for_test(), 10, "{tag}");
        let below = bank(&h).cell_rect_for_test(0, 9).center() + vec2(0.0, bank(&h).cell_rect_for_test(0, 1).top() - bank(&h).cell_rect_for_test(0, 0).top());
        assert_eq!(bank(&h).cell_at_for_test(below), None, "{tag}: no row 10");
    }
}

/// With all 80 cells taken, Add items refuses and says why; nothing is lost or changed.
/// The dialog closes, so the reason shows (on the phone the dialog is native and covers
/// the grid).
#[test]
fn adding_to_a_full_tag_is_refused() {
    let mut h = bank_with_farming("bank-full-add", PHONE, |items| *items = eighty());
    let before = tags(&h);
    open_bank_add(&mut h, "ranarr");
    tap_on(&mut h, "Ranarr seed", PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(tags(&h), before, "nothing added, nothing moved");
    assert!(dirty(&h).is_empty());
    assert!(h.query_by_label(&add_title(&h)).is_none(), "the dialog closed");
    assert!(h.query_by_label(crate::bank_state::FULL).is_some(), "the reason shows");
    // Duplicate says the same.
    let cell = bank(&h).cell_center_for_test(0, 0);
    tap(&mut h, cell, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label("Duplicate Rake").click();
    h.run_steps(2);
    assert_eq!(tags(&h), before);
    assert!(h.query_by_label(crate::bank_state::FULL).is_some());
}

/// A tag read from a file that reaches below row 10 says so above the grid, with "Move
/// them up": one undo step, the file marked changed. Until then nothing is rewritten.
#[test]
fn items_below_row_10_warn_and_move_up() {
    let mut h = bank_with_farming("bank-below-move-up", PHONE, |i| two_below(i));
    let before = tags(&h);
    const WARN: &str = "2 items are below row 10, where the game can't show them.";
    assert!(h.query_by_label(WARN).is_some(), "the warning");
    assert!(dirty(&h).is_empty(), "shown as it is: nothing rewritten");
    let n = before[0].items.len();
    assert_eq!(bank(&h).below_for_test(), vec![n - 2, n - 1], "listed under the grid");
    tap_on(&mut h, "Move them up", PointerButton::Primary);
    h.run_steps(2);
    let mut want = before[0].clone();
    assert_eq!(want.move_up(), 0);
    assert_eq!(tags(&h)[0], want, "into the first free cells");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
    assert!(h.query_by_label(WARN).is_none() && h.query_by_label("Move them up").is_none(), "the warning goes");
    assert!(bank(&h).below_for_test().is_empty());
    ctrl(&mut h, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(tags(&h), before, "one undo step");
    assert!(dirty(&h).is_empty());
    assert!(h.query_by_label(WARN).is_some());
    // Task 1 review M5: redo makes it again, whole.
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(tags(&h)[0], want, "redone");
    assert_eq!(dirty(&h), [FileKind::Preferences2]);
    assert!(h.query_by_label(WARN).is_none() && bank(&h).below_for_test().is_empty(), "the warning goes again");
}

/// Too little room: as many as fit move, and it says how many don't.
#[test]
fn move_up_with_too_little_room() {
    let mut h = bank_with_farming("bank-below-no-room", PHONE, |items| {
        *items = eighty();
        items.pop();
        items.extend([osrs_formats::TagItem { id: 952, col: 0, row: 10 }, osrs_formats::TagItem { id: 952, col: 1, row: 10 }]);
    });
    assert!(h.query_by_label("2 items are below row 10, where the game can't show them; 1 still doesn't fit: remove some items first.").is_some());
    tap_on(&mut h, "Move them up", PointerButton::Primary);
    h.run_steps(2);
    let items = &tags(&h)[0].items;
    assert_eq!((items[79].col, items[79].row, items[80].col, items[80].row), (7, 9, 1, 10), "one moved, the other stays");
    assert!(h.query_by_label("1 item is below row 10, where the game can't show it; it doesn't fit: remove some items first.").is_some());
    assert!(h.query_by_label("Move it up").is_none() && h.query_by_label("Move them up").is_none(), "nothing more fits: no button");
}

/// One item below row 10 is said as one.
#[test]
fn one_item_below_row_10() {
    let h = bank_with_farming("bank-below-one", PHONE, |items| {
        let n = items.len();
        (items[n - 1].col, items[n - 1].row) = (0, 10);
    });
    assert!(h.query_by_label("1 item is below row 10, where the game can't show it.").is_some());
    assert!(h.query_by_label("Move it up").is_some());
}

/// Drops land only in the game's rows: an item dropped under the grid stays where it was;
/// one listed below row 10 dragged onto a free cell moves there.
#[test]
fn drops_land_only_in_the_games_rows() {
    // Tall enough to show the list whole: at 1080 it sits at the view's bottom edge,
    // where a held drag scrolls the grid (see the auto-scroll tests below).
    let mut h = bank_with_farming("bank-below-drops", vec2(1920.0, 1300.0), |i| two_below(i));
    let before = tags(&h);
    let n = before[0].items.len();
    // A grid item dropped on the list under the grid: nothing.
    let from = bank(&h).cell_center_for_test(0, 2);
    let to = bank(&h).below_center_for_test(0);
    assert!(bank(&h).grid_clip_for_test().contains(to), "the list in view");
    drag(&mut h, from, to);
    assert_eq!(tags(&h), before, "no drop below row 9");
    // A listed item dragged up onto a free cell.
    let free = bank(&h).state().unwrap().first_free_cell().unwrap();
    let from = bank(&h).below_center_for_test(1);
    let to = bank(&h).cell_center_for_test(free.0, free.1);
    drag(&mut h, from, to);
    let it = &tags(&h)[0].items[n - 1];
    assert_eq!((it.col, it.row), free);
    assert_eq!(bank(&h).below_for_test(), vec![n - 2]);
    assert!(h.query_by_label("1 item is below row 10, where the game can't show it.").is_some());
}

/// Review PNGs of the warning: 412x915 phone and 1920x1080 desktop.
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn below_row_10_screenshots() {
    for (tag, size, ppp, name) in [("bank-below-shot-phone", PHONE, 2.0, "rows-below-10-phone.png"), ("bank-below-shot-wide", WIDE, 1.0, "rows-below-10-desktop.png")] {
        let builder = Harness::builder().with_size(size).with_pixels_per_point(ppp).wgpu();
        let mut h = with_app_made(builder, |ctx| open_with_farming(ctx, tag, |i| two_below(i)));
        if std::env::var_os("BANKSTANDER_FONTS").is_some() {
            with_rs_fonts(&mut h);
        }
        with_icon_copy(&mut h, tag);
        to_bank(&mut h);
        settle_icons(&mut h);
        h.remove_cursor();
        h.run_steps(2);
        save(&mut h, name);
    }
}

// ---- Auto-scroll while dragging -------------------------------------------------------

/// Steps (at most 120) while a held drag scrolls, until `read` has moved and then stops
/// moving; returns how far it moved.
fn scroll_until_still(h: &mut AppHarness, read: impl Fn(&AppHarness) -> f32) -> f32 {
    let start = read(h);
    let mut last = start;
    for _ in 0..120 {
        h.run_steps(1);
        let now = read(h);
        if now == last && now != start {
            return now - start;
        }
        last = now;
    }
    panic!("still scrolling (or never scrolled) after 120 steps: {start} -> {last}");
}

/// A finger held on `from` past the drag hold, then moved to `to` (no lift).
fn finger_pick_up(h: &mut AppHarness, from: egui::Pos2, to: egui::Pos2) {
    finger(h, TouchPhase::Start, from);
    h.run_steps(3); // 0.3 s: past the default 250 ms hold
    finger(h, TouchPhase::Move, from + vec2(0.0, 12.0));
    h.run_steps(1);
    finger(h, TouchPhase::Move, to);
    h.run_steps(1);
}

/// A phone in landscape shows a few of the 10 rows: an item held near the grid's bottom
/// edge scrolls it down, so row 10 is reached in the same move.
#[test]
fn bank_drag_autoscrolls_to_row_10_in_landscape() {
    let mut h = bank_harness("bank-autoscroll-landscape", vec2(915.0, 412.0));
    to_bank(&mut h);
    let cells = crate::bank_state::placements(&tags(&h)[0].items);
    assert_ne!(cells[0], (3, 9));
    let from = bank(&h).cell_center_for_test(cells[0].0, cells[0].1);
    let clip = bank(&h).grid_clip_for_test();
    assert!(bank(&h).cell_rect_for_test(3, 9).top() > clip.bottom(), "row 10 starts out of view");
    finger_pick_up(&mut h, from, egui::pos2(from.x, clip.bottom() - 2.0));
    let moved = scroll_until_still(&mut h, |h| bank(h).grid_scroll_for_test());
    assert!(moved > 0.0, "scrolled down: {moved}");
    let to = bank(&h).cell_center_for_test(3, 9);
    assert!(clip.contains(to), "row 10 in view: {to:?} in {clip:?}");
    finger(&h, TouchPhase::Move, to);
    h.run_steps(1);
    finger(&h, TouchPhase::End, to);
    h.run_steps(2);
    let it = &tags(&h)[0].items[0];
    assert_eq!((it.col, it.row), (3, 9));
}

/// An item listed below row 10, with the bank swaps panel open on the phone: held at the
/// top edge, the grid scrolls up to row 0 and the item drops there.
#[test]
fn below_row_10_item_dragged_up_to_row_0() {
    let mut h = bank_with_farming("bank-autoscroll-below", PHONE, |i| two_below(i));
    let n = tags(&h)[0].items.len();
    let at = bank(&h).cell_center_for_test(0, 2);
    finger(&h, TouchPhase::Start, at);
    h.run_steps(1);
    finger(&h, TouchPhase::End, at);
    h.run_steps(3);
    assert!(bank(&h).swaps_open_for_test().is_some(), "the bank swaps panel is open");
    // Scroll down to the list under the grid.
    for _ in 0..10 {
        let clip = bank(&h).grid_clip_for_test();
        if bank(&h).below_center_for_test(1).y < clip.bottom() - 60.0 {
            break;
        }
        let c = clip.center();
        flick(&mut h, c, c - vec2(0.0, 150.0));
        h.run_steps(5);
    }
    let clip = bank(&h).grid_clip_for_test();
    let from = bank(&h).below_center_for_test(1);
    assert!(clip.contains(from), "the listed item in view: {from:?} in {clip:?}");
    assert!(!clip.contains(bank(&h).cell_center_for_test(0, 0)), "row 0 out of view");
    finger_pick_up(&mut h, from, egui::pos2(from.x, clip.top() + 2.0));
    let moved = scroll_until_still(&mut h, |h| bank(h).grid_scroll_for_test());
    assert!(moved < 0.0, "scrolled up: {moved}");
    let to = bank(&h).cell_center_for_test(0, 0);
    assert!(clip.contains(to), "row 0 in view: {to:?} in {clip:?}");
    finger(&h, TouchPhase::Move, to);
    h.run_steps(1);
    finger(&h, TouchPhase::End, to);
    h.run_steps(2);
    let it = &tags(&h)[0].items[n - 1];
    assert_eq!((it.col, it.row), (0, 0));
}

/// Review focus: a drag taken to the bottom edge, then off the window and let go there,
/// drops nothing, and the grid stops scrolling.
#[test]
fn autoscroll_stops_when_the_drag_ends_outside() {
    // A phone in landscape (on the desktop the cells would shrink to fit the height,
    // leaving too little to scroll to see it stop short of the end).
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = bank_harness("bank-autoscroll-outside", vec2(915.0, 412.0));
    to_bank(&mut h);
    let before = tags(&h);
    let cells = crate::bank_state::placements(&before[0].items);
    let from = bank(&h).cell_center_for_test(cells[0].0, cells[0].1);
    let clip = bank(&h).grid_clip_for_test();
    finger_pick_up(&mut h, from, egui::pos2(from.x, clip.bottom() - 2.0));
    h.run_steps(1);
    assert!(bank(&h).grid_scroll_for_test() > 0.0, "it scrolls while held at the edge");
    let off = egui::pos2(from.x, 412.0 + 60.0);
    finger(&h, TouchPhase::Move, off);
    h.run_steps(1);
    finger(&h, TouchPhase::End, off);
    h.run_steps(2);
    assert_eq!(tags(&h), before, "nothing dropped");
    assert!(dirty(&h).is_empty());
    let stopped = bank(&h).grid_scroll_for_test();
    assert!(stopped < bank(&h).grid_max_scroll_for_test() - 1.0, "room left to scroll: {stopped} of {}", bank(&h).grid_max_scroll_for_test());
    h.run_steps(10);
    assert_eq!(bank(&h).grid_scroll_for_test(), stopped, "no scrolling once let go");
}

/// 20 tags overflow the strip on the phone: a tag held at the strip's bottom edge scrolls
/// it, so it can be dropped in the last place.
#[test]
fn tag_strip_autoscrolls_while_moving_a_tag() {
    let mut h = with_app_made(Harness::builder().with_size(PHONE), |ctx| {
        open_with_tags(ctx, "bank-autoscroll-strip", |t| {
            let model = t.last().unwrap().clone();
            for k in t.len()..osrs_formats::MAX_TAGS {
                t.push(BankTag { slot: None, name: format!("tag {k}"), ..model.clone() });
            }
        })
    });
    h.state_mut().as_mut().unwrap().items.db = bank_db();
    to_bank(&mut h);
    let before = tags(&h);
    assert_eq!(before.len(), 20);
    let (first, last) = (before[0].name.trim_end().to_owned(), before[19].name.trim_end().to_owned());
    let clip = bank(&h).strip_clip_for_test();
    assert!(tag_centre(&h, &last).y > clip.bottom(), "the last tag starts out of view");
    let from = tag_centre(&h, &first);
    finger_pick_up(&mut h, from, egui::pos2(from.x, clip.bottom() - 2.0));
    let moved = scroll_until_still(&mut h, |h| tag_centre(h, &last).y);
    assert!(moved < 0.0, "the strip scrolled: {moved}");
    let to = tag_centre(&h, &last);
    assert!(clip.contains(to), "the last tag in view: {to:?} in {clip:?}");
    finger(&h, TouchPhase::Move, to);
    h.run_steps(1);
    finger(&h, TouchPhase::End, to);
    h.run_steps(2);
    assert_eq!(tags(&h)[19].name, before[0].name, "dropped in the last place");
}

/// Fills nothing: on a full farming tag, Duplicate is refused and the reason shows.
fn refuse_on_full_tag(h: &mut AppHarness) {
    let cell = bank(h).cell_center_for_test(0, 0);
    tap(h, cell, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label("Duplicate Rake").click();
    h.run_steps(3);
    assert!(h.query_by_label(crate::bank_state::FULL).is_some(), "the refusal shows");
}

/// The refusal is the open tag's: opening another tag clears it.
#[test]
fn full_refusal_clears_on_tag_change() {
    let mut h = bank_with_farming("bank-full-clears", PHONE, |items| *items = eighty());
    refuse_on_full_tag(&mut h);
    let other = tags(&h)[1].name.trim_end().to_string();
    let at = tag_centre(&h, &other);
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label(crate::bank_state::FULL).is_none(), "gone with the tag");
}

#[test]
fn full_refusal_is_a_warning() {
    let mut h = bank_with_farming("bank-full-warning", PHONE, |items| *items = eighty());
    refuse_on_full_tag(&mut h);
    assert_eq!(painted(&h, crate::bank_state::FULL), [theme::WARNING]);
}

/// At Expanded the refusal is under the inspector's search field, and typing another
/// search clears it. With the Add items tab not shown it stays above the grid.
#[test]
fn full_refusal_is_under_the_inspector_search() {
    let mut h = bank_with_farming("bank-full-inspector", WIDE, |items| *items = eighty());
    refuse_on_full_tag(&mut h);
    let search = points(&h, h.get_by_role(Role::TextInput).rect());
    let note = points(&h, h.get_by_label(crate::bank_state::FULL).rect());
    assert!(note.top() >= search.bottom() && note.left() >= search.left() - 1.0, "note {note:?} under the search {search:?}");
    retype(&mut h, search.center(), "ran");
    h.run_steps(2);
    assert!(h.query_by_label(crate::bank_state::FULL).is_none(), "a new search clears it");
    tap_on(&mut h, "Bank swaps", PointerButton::Primary);
    h.run_steps(2);
    refuse_on_full_tag(&mut h);
    let note = points(&h, h.get_by_label(crate::bank_state::FULL).rect());
    assert!(note.left() < search.left(), "over the grid: {note:?}");
}

#[test]
fn header_shows_used_of_80() {
    let h = bank_with_farming("bank-used-of-80", PHONE, |items| *items = forty_nine());
    assert!(!painted(&h, "49 / 80").is_empty(), "the count");
    assert!(h.query_by_label("49 of 80 cells used").is_some(), "its accessible name");
    // Items below row 10 use none of the 80 cells.
    let h = bank_with_farming("bank-used-below", PHONE, |i| two_below(i));
    assert!(!painted(&h, "44 / 80").is_empty(), "46 items, 2 below");
}

/// The title says how many cells are free, also after an add.
#[test]
fn add_dialog_title_says_free_cells() {
    let mut h = bank_with_farming("bank-add-free", PHONE, |items| *items = forty_nine());
    tap_on(&mut h, "+ Add items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label("Add items to farming \u{b7} 31 free").is_some());
    super::add_tests::dialog_type(&mut h, "Add items to farming \u{b7} 31 free", "ranarr");
    tap_on(&mut h, "Ranarr seed", PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label("Add items to farming \u{b7} 30 free").is_some(), "one fewer");
}

#[test]
fn add_dialog_on_a_full_tag_says_so_first() {
    let mut h = bank_with_farming("bank-add-full-first", PHONE, |items| *items = eighty());
    tap_on(&mut h, "+ Add items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label("Add items to farming \u{b7} 0 free").is_some(), "it still opens");
    assert!(h.query_by_label(crate::bank_state::FULL).is_some(), "the hint");
    assert!(h.query_by_label_contains("a result to add it.").is_none());
    // Said whole on the phone, not cut.
    let hint = points(&h, h.get_by_label(crate::bank_state::FULL).rect());
    let row = points(&h, h.get_by_label("Done").rect()).height();
    assert!(hint.height() > row / 2.0, "wrapped: {hint:?}");
}

/// The add dialog's title for a pick aimed at cell (`c`, `r`) of the open tag as it is now.
fn add_at_title(h: &AppHarness, (c, r): (i32, i32)) -> String {
    let st = bank(h).state().unwrap();
    format!("Add to row {}, col {} of {} \u{b7} {} free", r + 1, c + 1, st.open_tag().unwrap().name.trim_end(), st.room())
}

/// A tap on an empty cell opens Add items aimed at it: the first pick lands there, the
/// next in the next free cell after it.
#[test]
fn tap_empty_cell_adds_there() {
    use super::add_tests::dialog_type;
    let mut h = bank_harness("bank-tap-empty", PHONE);
    to_bank(&mut h);
    assert!(!crate::bank_state::placements(&tags(&h)[0].items).contains(&(5, 3)), "(5, 3) is empty");
    let at = bank(&h).cell_center_for_test(5, 3);
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(3);
    let title = add_at_title(&h, (5, 3));
    assert!(h.query_by_label(&title).is_some(), "the dialog, aimed: {title:?}");
    dialog_type(&mut h, &title, "rake");
    tap_on(&mut h, "Rake", PointerButton::Primary);
    h.run_steps(3);
    let it = tags(&h)[0].items.last().unwrap().clone();
    assert_eq!((it.id, it.col, it.row), (5341, 5, 3), "in the tapped cell");
    let next = bank(&h).state().unwrap().next_free_after(5, 3).unwrap();
    let title = add_at_title(&h, next);
    assert!(h.query_by_label(&title).is_some(), "aimed at the next free cell: {title:?}");
    dialog_type(&mut h, &title, "spade");
    tap_on(&mut h, "Spade", PointerButton::Primary);
    h.run_steps(3);
    let it = tags(&h)[0].items.last().unwrap().clone();
    assert_eq!((it.id, it.col, it.row), (952, next.0, next.1), "the next free cell after it");
    // Done: "+ Add items…" adds at the first free cell again.
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.run_steps(2);
    tap_on(&mut h, "+ Add items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label(&add_title(&h)).is_some(), "the plain title");
}

/// On the phone an empty cell is a button named by its place, its hit area the cell
/// grown to meet its neighbours' (as an item's).
#[test]
fn empty_cell_is_named_and_touch_sized() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = bank_harness("bank-empty-named", PHONE);
    to_bank(&mut h);
    h.run_steps(2);
    let node = h.get_by_label("Add to row 4, column 6");
    assert_eq!(node.accesskit_node().role(), Role::Button);
    let got = points(&h, node.rect());
    let want = bank(&h).cell_rect_for_test(5, 3).expand(1.5);
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    assert!(near(got.left(), want.left()) && near(got.top(), want.top()) && near(got.right(), want.right()) && near(got.bottom(), want.bottom()), "{got:?} vs {want:?}");
}

/// A phone in landscape: a copy made in row 10 (out of view) is scrolled into view.
#[test]
fn duplicate_scrolls_to_the_copy() {
    // The phone's cells (the desktop's shrink to fit the height: a short scroll).
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = bank_with_farming("bank-dup-reveal", vec2(915.0, 412.0), |items| *items = eighty().into_iter().take(72).collect());
    let clip = bank(&h).grid_clip_for_test();
    assert!(bank(&h).cell_rect_for_test(0, 9).top() > clip.bottom(), "row 10 starts out of view");
    let cell = bank(&h).cell_center_for_test(0, 0);
    tap(&mut h, cell, PointerButton::Secondary);
    h.run_steps(2);
    h.get_by_label("Duplicate Rake").click();
    h.run_steps(2);
    let copy = tags(&h)[0].items.last().unwrap().clone();
    assert_eq!((copy.col, copy.row), (0, 9), "the first free cell");
    scroll_until_still(&mut h, |h| bank(h).grid_scroll_for_test());
    let clip = bank(&h).grid_clip_for_test();
    let rect = bank(&h).cell_rect_for_test(0, 9);
    assert!(clip.contains_rect(rect), "the copy in view: {rect:?} in {clip:?}");
}

/// On a wide window a click on an empty cell aims the inspector's search at it: the
/// target is said under the field, and a picked row lands there.
#[test]
fn inspector_tap_empty_cell_aims_the_search() {
    let mut h = bank_harness("bank-inspector-aim", vec2(1280.0, 800.0));
    to_bank(&mut h);
    assert!(!crate::bank_state::placements(&tags(&h)[0].items).contains(&(5, 3)));
    let at = bank(&h).cell_center_for_test(5, 3);
    tap(&mut h, at, PointerButton::Primary);
    h.run_steps(3);
    let search = points(&h, h.get_by_role(Role::TextInput).rect());
    let aim = add_at_title(&h, (5, 3));
    let note = points(&h, h.get_by_label(&aim).rect());
    assert!(note.top() >= search.bottom() && note.left() >= search.left() - 1.0, "under the field: {note:?} {search:?}");
    h.remove_cursor();
    h.run_steps(2);
    assert!(painted(&h, "+").contains(&theme::GOLD_INK), "the aimed cell's gold +");
    h.event(Event::Text("spade".into()));
    h.run_steps(3);
    let row = h
        .get_all_by_label("Spade")
        .map(|n| points(&h, n.rect()))
        .find(|r| r.left() >= search.left() - 1.0 && r.top() >= search.bottom())
        .expect("the row");
    tap(&mut h, row.center(), PointerButton::Primary);
    h.run_steps(3);
    let it = tags(&h)[0].items.last().unwrap().clone();
    assert_eq!((it.id, it.col, it.row), (952, 5, 3), "in the clicked cell");
}

/// The phone's grid hint (B9): what a tap, a moving hold and a still hold do.
const PHONE_HINT: &str = "Tap: bank swaps. Hold and move: drag. Hold: more.";

const EMPTY_HINT_PHONE: &str = "Tap an empty cell to add an item there.";
const EMPTY_HINT_DESKTOP: &str = "Click an empty cell to add an item there.";

/// With no hover on the phone, a line under the hint says an empty cell adds there (the
/// one-line hint above it unchanged); on the desktop it says click.
#[test]
fn empty_cell_hint_is_said_on_both_layouts() {
    {
        let _phone = crate::ui::widgets::phone_touch_for_test();
        let mut h = bank_harness("bank-empty-hint-phone", vec2(360.0, 800.0));
        to_bank(&mut h);
        let hint = points(&h, h.get_by_label(PHONE_HINT).rect());
        let line = points(&h, h.get_by_label(EMPTY_HINT_PHONE).rect());
        assert!(line.top() >= hint.bottom() - 0.5, "under the hint: {line:?} {hint:?}");
        assert!(h.query_by_label(EMPTY_HINT_DESKTOP).is_none());
    }
    let mut h = bank_harness("bank-empty-hint-desktop", vec2(1000.0, 720.0));
    to_bank(&mut h);
    assert!(h.query_by_label(EMPTY_HINT_DESKTOP).is_some());
    assert!(h.query_by_label(EMPTY_HINT_PHONE).is_none());
}

/// A full tag has no empty cell: no line about one.
#[test]
fn empty_cell_hint_is_absent_on_a_full_tag() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let h = bank_with_farming("bank-empty-hint-full", PHONE, |items| *items = eighty());
    assert!(h.query_by_label(PHONE_HINT).is_some(), "the hint stays");
    assert!(h.query_by_label(EMPTY_HINT_PHONE).is_none());
}

/// The tag rail's slots are the grid's cells (the width the strip gave up goes to the
/// grid), never under 40 on the phone; each tag's hit slot there is still 48 square
/// (ruling C3), and on the desktop the slot is the cell.
#[test]
fn rail_slot_matches_the_cell() {
    let check = |h: &AppHarness, size: egui::Vec2, touch: bool| {
        let cell = bank(h).cell_rect_for_test(0, 0);
        let slot = bank(h).tag_slot_for_test(0);
        let want = if touch { cell.width().max(40.0) } else { cell.width() };
        assert!((slot.width() - want).abs() <= 1.0 && (slot.height() - want).abs() <= 1.0, "{size:?}: slot {slot:?}, cell {cell:?}");
        let tag = tags(h)[0].name.trim_end().to_owned();
        let hit = points(h, h.get_all_by_label(&tag).find(|n| n.accesskit_node().role() == Role::Button).expect("the tag's button").rect());
        assert!(hit.contains_rect(slot), "{size:?}: the hit slot {hit:?} holds the slot {slot:?}");
        if touch {
            assert!(hit.width() >= 47.5 && hit.height() >= 47.5, "{size:?}: a 48 hit slot: {hit:?}");
        }
        assert!(slot.right() <= cell.left(), "{size:?}: rail then grid");
    };
    {
        let _phone = crate::ui::widgets::phone_touch_for_test();
        for size in [vec2(412.0, 915.0), vec2(360.0, 800.0)] {
            let mut h = bank_harness(&format!("bank-rail-slot-{}", size.x), size);
            to_bank(&mut h);
            check(&h, size, true);
        }
    }
    let mut h = bank_harness("bank-rail-slot-desktop", vec2(420.0, 560.0));
    to_bank(&mut h);
    check(&h, vec2(420.0, 560.0), false);
}

// ---- The bank on the desktop: the 10 rows fit the window, Add items beside the grid --

/// On the desktop the cells are sized so the game's 10 rows fit the window's height under
/// the header: the last cell is in view without scrolling (the default window, and the
/// one a 1366x768 monitor gets).
#[test]
fn whole_grid_fits_at_1280x800() {
    for size in [vec2(1280.0, 800.0), vec2(1280.0, 672.0)] {
        let mut h = bank_harness(&format!("bank-fits-{}", size.y), size);
        to_bank(&mut h);
        let clip = bank(&h).grid_clip_for_test();
        let last = bank(&h).cell_rect_for_test(7, 9);
        assert!(clip.contains_rect(last), "{size:?}: row 10 in view: {last:?} in {clip:?}");
        assert_eq!(bank(&h).grid_max_scroll_for_test(), 0.0, "{size:?}: nothing to scroll");
    }
}

/// At 1920x1080 the inspector sits right beside the grid's frame (SPACE_L between), not
/// at the window's edge, and all 10 rows show.
#[test]
fn inspector_sits_beside_the_grid_at_1920() {
    let h = bank_with_farming("bank-inspector-beside", WIDE, |_| {});
    // The bank frame's padding around the cells (grid::FRAME).
    let frame_right = bank(&h).cell_rect_for_test(7, 0).right() + 5.0;
    let inspector = super::adaptive_tests::inspector_left(&h);
    let gap = inspector - frame_right;
    assert!((0.0..=theme::SPACE_L + 1.0).contains(&gap), "grid frame ends at {frame_right}, the inspector starts at {inspector}");
    assert!(bank(&h).grid_clip_for_test().contains_rect(bank(&h).cell_rect_for_test(7, 9)), "all 10 rows show");
    // The group (tag rail, grid, inspector) is centred: the width left over is split on
    // both sides.
    let rail_left = bank(&h).tag_slot_for_test(0).left() - theme::SPACE_XS;
    let add_items = points(&h, h.get_by_label("Add items").rect());
    let inspector_right = h
        .get_all_by_role(Role::TextInput)
        .map(|n| points(&h, n.rect()))
        .find(|r| r.left() >= inspector)
        .expect("the inspector's search field")
        .right()
        + theme::SPACE_M
        + 1.0;
    let (left_gap, right_gap) = (rail_left, WIDE.x - inspector_right);
    assert!(left_gap > theme::SPACE_XL && add_items.left() > inspector, "something to centre: {left_gap}");
    assert!((left_gap - right_gap).abs() <= 4.0, "centred: {left_gap} left, {right_gap} right");
}

/// The inspector beside the grid still adds a row dragged onto a cell, at 1920x1080.
#[test]
fn inspector_drag_still_adds_at_the_cell() {
    super::adaptive_tests::drag_from_inspector_to_cell("bank-inspector-drag-1920", (WIDE.x, WIDE.y));
}
