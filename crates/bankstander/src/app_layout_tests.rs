//! Every screen and dialog fits a phone's width, portrait and landscape: no interactive
//! widget and no painted text reaches past the screen's left or right edge, and every
//! dialog's buttons are on screen. Screens scroll, so text below the fold is fine.
//!
//! Driven headless with egui_kittest (synthetic input into the app's own queue only) on
//! the u0 test fixtures, held in memory at the Android sync folder.
// Clippy 1.100.1 false positive: it flags this module's test `thread_local!`, whose
// initializer is already `const { … }` (lint attributes on the macro call are ignored).
#![cfg_attr(test, allow(clippy::missing_const_for_thread_local))]

use super::bank_tests::{bank_db, retype, tap, tap_on};
use super::*;
use eframe::egui::accesskit::Role;
use eframe::egui::Shape;
use egui_kittest::kittest::NodeT;
use osrs_sync::{AccountId, Place, SaveTarget};

/// Phone sizes in points: small portrait, the user's phone, and landscape.
const SIZES: [(f32, f32); 3] = [(360.0, 800.0), (412.0, 915.0), (915.0, 412.0)];

/// The u0 fixtures as the main account's game files, open live, with one real edit so
/// that Save lists a file.
fn phone_workspace() -> Workspace {
    let fs = phone_fs();
    let l = Layout::android_default();
    let main = AccountId::fixture(Place::U0);
    let target = SaveTarget::Game(main);
    let mut session = Session::load(&fs, &l, target);
    crate::test_support::unsaved_prefs_edit(&mut session, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().push("Layout test".into());
    });
    Workspace { session, layout: l, copy_at: None }
}

/// The open session as the account chip is read out.
pub(super) fn open_chip(h: &AppHarness) -> String {
    app(h).ctl.open_label(&app(h).ws)
}

/// The u0 fixtures as the main account's game files on the phone.
fn phone_fs() -> MemFs {
    let fs = MemFs::new();
    let l = Layout::android_default();
    let main = AccountId::fixture(Place::U0);
    for k in FileKind::ALL {
        fs.put(&main.base(&l).unwrap().join(k.file_name()).to_string_lossy(), &super::fixture(k.file_name()));
    }
    fs
}

/// The phone layout with an account open and a finished copy in Results.
/// With `BANKSTANDER_FONTS` set, in the RuneScape fonts (as on the phone).
pub(super) fn phone_harness(tag: &str, (w, h): (f32, f32)) -> AppHarness {
    let mut h = harness(tag, vec2(w, h));
    phone_setup(&mut h);
    h
}

pub(super) fn phone_setup(h: &mut AppHarness) {
    if std::env::var_os("BANKSTANDER_FONTS").is_some() {
        with_rs_fonts(h);
    }
    let a = h.state_mut().as_mut().unwrap();
    with_sync_content(a);
    a.ws = Some(phone_workspace());
    a.session_changed();
    a.items.db = bank_db();
    a.ctl.set_phone_for_test();
    // The phone keeps the system's density (no Interface size): its desktop stand-in, a
    // window up to 2400 physical px wide in landscape, stays at 100 %.
    a.display.settings.ui_scale = Some(100);
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_796_251_505);
    // Four accounts, two per profile, with long names.
    let four = super::accounts_tests::four();
    let status = four
        .iter()
        .flat_map(|(account, _)| {
            FileKind::ALL.iter().map(move |&kind| StatusRow {
                account: account.clone(),
                kind,
                info: Ok(Some(FileInfo { size: 123_456, modified: Some(at) })),
            })
        })
        .collect();
    let names = four.iter().map(|(a, n)| (a.clone(), Some(n.to_string()))).collect();
    let l = Layout::android_default();
    // Result lines with long paths (one outside the sync folder, shown in full).
    let long = "/data/user/10/com.jagex.oldscape.android/files/osrs_backups/u10/2026-12-02_22-45-05Z/preferences2.dat";
    let line = |subject| osrs_sync::ReportLine { ok: true, text: String::new(), subject: Some(subject) };
    let report = osrs_sync::Report {
        lines: vec![
            line(osrs_sync::Subject::Backup(PathBuf::from(long))),
            line(osrs_sync::Subject::Backup(l.sync_dir.join("osrs_backups/u0-5555555555555555555/2026-12-02_22-45-05Z/entryswapsalt.dat"))),
        ],
        ..Default::default()
    };
    a.ctl.show_for_test(status, "Copy Test Main · Personal to 3 accounts", "22:45:05", l.sync_dir, report);
    a.ctl.set_names_for_test(names);
    h.run_steps(3);
}

fn interactive(role: Role) -> bool {
    matches!(
        role,
        Role::Button | Role::CheckBox | Role::TextInput | Role::MultilineTextInput | Role::Tab | Role::ComboBox | Role::Link | Role::MenuItem
    )
}

thread_local! {
    /// While `Some`, every `overflows` check of a scene also files that scene's small
    /// tap targets here (see `every_tap_target_is_touch_sized_on_the_phone`).
    static SWEEP: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
    /// While `Some`, every `overflows` check of a scene also files that scene's compact
    /// controls painted at the wrong size here (see `painted_sizes_follow_the_compact_spec`).
    static PAINTED: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
    /// The names of the compact controls `PAINTED` checked.
    static PAINTED_SEEN: std::cell::RefCell<std::collections::BTreeSet<String>> = const { std::cell::RefCell::new(std::collections::BTreeSet::new()) };
}

/// Where every tap target and label is, by name, in the last frame.
fn placed(h: &AppHarness) -> Vec<String> {
    h.query_all_by(|n| interactive(n.role()) || n.role() == Role::Label)
        .map(|n| format!("{:?} {:?} {:?}", n.accesskit_node().role(), n.accesskit_node().label().unwrap_or_default(), points(h, n.rect())))
        .collect()
}

/// A hold of 0 on the phone changes no layout: the bank (with an item's swaps open) and
/// the swaps list are laid out as at 250, on each phone width.
#[test]
fn hold_zero_keeps_the_layout() {
    use crate::settings::DragHold;
    let _phone = crate::ui::widgets::phone_touch_for_test();
    for size in [SIZES[0], SIZES[1]] {
        let mut h = phone_harness(&format!("hold-zero-{}", size.0), size);
        h.ctx.set_os(egui::os::OperatingSystem::Android);
        let both = |h: &mut AppHarness, ms: u16| {
            let display = &mut h.state_mut().as_mut().unwrap().display.settings;
            display.bank_drag_hold = DragHold::from_ms(ms).unwrap();
            display.swaps_drag_hold = DragHold::from_ms(ms).unwrap();
            h.run_steps(2);
        };
        let compare = |h: &mut AppHarness, scene: &str| {
            both(h, 250);
            let at_250 = placed(h);
            both(h, 0);
            let at_0 = placed(h);
            assert!(crate::ui::widgets::bars_shown_for_test(&h.ctx) > 0, "{scene}: bars shown at rest");
            let moved: Vec<_> = at_0.iter().filter(|p| !at_250.contains(p)).collect();
            assert!(moved.is_empty(), "{size:?} {scene}: moved at 0: {moved:#?}");
            assert_eq!(at_0.len(), at_250.len(), "{scene}");
        };
        screen_tab(&mut h, "Bank", Screen::Bank);
        compare(&mut h, "bank");
        let first = bank(&h).cell_center_for_test(tags0_cell(&h).0, tags0_cell(&h).1);
        tap(&mut h, first, PointerButton::Primary);
        h.remove_cursor();
        h.run_steps(3);
        compare(&mut h, "bank swaps panel");
        screen_tab(&mut h, "Swaps", Screen::Swaps);
        h.run_steps(2);
        compare(&mut h, "swaps");
    }
}

/// The bank's swaps panel follows the Swaps setting, the grid and tag strip the Bank one:
/// at 0, their scroll bars show at rest.
#[test]
fn each_scroll_area_follows_its_draggables_setting() {
    use crate::settings::DragHold;
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = phone_harness("bars-split", SIZES[1]);
    h.ctx.set_os(egui::os::OperatingSystem::Android);
    screen_tab(&mut h, "Bank", Screen::Bank);
    let bars = |h: &mut AppHarness, bank: u16, swaps: u16| {
        let display = &mut h.state_mut().as_mut().unwrap().display.settings;
        display.bank_drag_hold = DragHold::from_ms(bank).unwrap();
        display.swaps_drag_hold = DragHold::from_ms(swaps).unwrap();
        h.run_steps(2);
        crate::ui::widgets::bars_shown_for_test(&h.ctx)
    };
    assert_eq!(bars(&mut h, 250, 250), 0, "egui's own bars at 250");
    let bank_only = bars(&mut h, 0, 250);
    assert!(bank_only >= 2, "the tag strip and the grid: {bank_only}");
    assert_eq!(bars(&mut h, 250, 0), 0, "no swaps chips shown on the Bank screen yet");
    // The bank's swaps panel (an item's swaps) follows the Swaps setting.
    let first = bank(&h).cell_center_for_test(tags0_cell(&h).0, tags0_cell(&h).1);
    tap(&mut h, first, PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(3);
    assert_eq!(bars(&mut h, 250, 0), 1, "the swaps panel alone");
    screen_tab(&mut h, "Swaps", Screen::Swaps);
    assert_eq!(bars(&mut h, 0, 250), 0, "the swaps list follows the Swaps setting");
    assert_eq!(bars(&mut h, 250, 0), 1);
}

/// Everything in the last frame that reaches past the screen's left or right edge, and
/// any two widgets egui flags for sharing an id.
pub(super) fn overflows(h: &AppHarness, scene: &str) -> Vec<String> {
    if SWEEP.with(|s| s.borrow().is_some()) {
        let size = h.ctx.content_rect().size();
        let small = small_targets(h, &format!("{size:?} {scene}"));
        SWEEP.with(|s| s.borrow_mut().as_mut().unwrap().extend(small));
    }
    if PAINTED.with(|s| s.borrow().is_some()) {
        let (wrong, seen) = painted_sizes(h, scene);
        PAINTED.with(|s| s.borrow_mut().as_mut().unwrap().extend(wrong));
        PAINTED_SEEN.with(|s| s.borrow_mut().extend(seen));
    }
    let screen = h.ctx.content_rect();
    let (left, right) = (screen.left() - 0.5, screen.right() + 0.5);
    let size = format!("{}x{}", screen.width(), screen.height());
    let mut out = Vec::new();
    // Widgets and labels, also those scrolled out of view: one too wide widens its panel.
    for n in h.query_all_by(|n| interactive(n.role()) || n.role() == Role::Label) {
        let Some(b) = n.accesskit_node().bounding_box() else { continue };
        let r = points(h, Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32)));
        if r.left() < left || r.right() > right {
            let label = n.accesskit_node().label().unwrap_or_default();
            out.push(format!("{size} {scene}: {:?} {label:?} at x {:.0}..{:.0}", n.accesskit_node().role(), r.left(), r.right()));
        }
    }
    fn texts<'a>(s: &'a Shape, acc: &mut Vec<&'a eframe::egui::epaint::TextShape>) {
        match s {
            Shape::Text(t) => acc.push(t),
            Shape::Vec(v) => v.iter().for_each(|s| texts(s, acc)),
            _ => {}
        }
    }
    for cs in &h.output().shapes {
        let mut acc = Vec::new();
        texts(&cs.shape, &mut acc);
        for t in acc {
            let r = t.visual_bounding_rect();
            // Not drawn at all (e.g. scrolled away): not seen.
            if !r.intersect(cs.clip_rect).is_positive() {
                continue;
            }
            // egui's own warning, painted over two widgets that share an id.
            if t.galley.text().contains("use of widget ID") {
                out.push(format!("{size} {scene}: id clash: {:?} at {r:?}", t.galley.text()));
            }
            if r.left() < left || r.right() > right {
                let text: String = t.galley.text().chars().take(48).collect();
                out.push(format!("{size} {scene}: text {text:?} at x {:.0}..{:.0}", r.left(), r.right()));
            }
        }
    }
    out
}

/// The dialog's buttons are wholly on screen.
fn buttons_on_screen(h: &AppHarness, scene: &str, labels: &[&str]) -> Vec<String> {
    let screen = h.ctx.content_rect().expand(0.5);
    let mut out = Vec::new();
    for l in labels {
        match h.query_all_by_role_and_label(Role::Button, l).last() {
            None => out.push(format!("{scene}: no {l:?} button")),
            Some(n) => {
                let r = points(h, n.rect());
                if !screen.contains_rect(r) {
                    out.push(format!("{}x{} {scene}: {l:?} button at {r:?} is off screen", screen.width() - 1.0, screen.height() - 1.0));
                }
            }
        }
    }
    out
}

/// Clicks at the centre of node rect `r` (pixels), in points: kittest's own `click`
/// uses the pixel position, which misses at any scale but 1.
fn press_at(h: &AppHarness, r: Rect, button: PointerButton) {
    click(h, points(h, r).center(), button);
}

/// Opens a confirm with `open`, checks it, and cancels it.
fn check_confirm(h: &mut AppHarness, scene: &str, open: &str, confirm: &str, out: &mut Vec<String>) {
    let at = bring_into_view(h, open);
    click(h, at.center(), PointerButton::Primary);
    h.run_steps(4);
    confirm_fits(h, scene, confirm, out);
}

/// The open confirm (`confirm` and Cancel) fits and its buttons are on screen; cancelled.
fn confirm_fits(h: &mut AppHarness, scene: &str, confirm: &str, out: &mut Vec<String>) {
    out.extend(overflows(h, scene));
    out.extend(buttons_on_screen(h, scene, &[confirm, "Cancel"]));
    if let Some(c) = h.query_all_by_role_and_label(Role::Button, "Cancel").last() {
        press_at(h, c.rect(), PointerButton::Primary);
    }
    h.run_steps(3);
}

pub(super) fn screen_tab(h: &mut AppHarness, label: &str, screen: Screen) {
    press_at(h, h.get_all_by_label(label).next().unwrap().rect(), PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(app(h).screen, screen);
}

/// The accounts other than the main one, as shown (long names).
fn copy_targets() -> Vec<String> {
    super::accounts_tests::four_labels().into_iter().filter(|t| t != "Test Main · Personal").collect()
}

/// Reads the accounts of `fs` (an in-memory phone); with `edited`, the main account's
/// game folder is open with an unsaved edit.
fn copy_fs(h: &mut AppHarness, fs: std::sync::Arc<MemFs>, l: Layout, edited: bool) {
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.use_fs_for_test(fs.clone(), l.clone());
    if edited {
        let mut session = Session::load(fs.as_ref(), &l, SaveTarget::Game(AccountId::fixture(Place::U0)));
        crate::test_support::edit_prefs(&mut session, crate::session::Area::GroundItems, |p| {
            p.hidden_ground_items_mut().push("Layout test".into());
        });
        a.ws = Some(Workspace { session, layout: l, copy_at: None });
        a.session_changed();
    }
    a.ctl.refresh_accounts();
    wait_idle(h);
}

/// Opens "Copy settings to accounts…" of the main account (its card's ⋯ menu).
fn open_copy_dialog(h: &mut AppHarness) {
    super::accounts_tests::open_copy(h, "Test Main · Personal");
    h.run_steps(3);
}

/// Copy settings from the main account of `fs` (see `copy_fs`): the dialog, every other
/// account ticked, Next, and the confirm with its files unfolded; `out` gets what
/// overflows on the way.
fn copy_dialog_scenes(h: &mut AppHarness, fs: std::sync::Arc<MemFs>, l: Layout, edited: bool, out: &mut Vec<String>) {
    copy_fs(h, fs, l, edited);
    open_copy_dialog(h);
    out.extend(overflows(h, "copy dialog"));
    out.extend(buttons_on_screen(h, "copy dialog", &["Next", "Cancel"]));
    let targets = copy_targets();
    for t in &targets {
        let tick = |h: &AppHarness| points(h, h.query_all_by_role_and_label(Role::CheckBox, t).next().unwrap_or_else(|| panic!("no tick for {t}")).rect());
        let at = reveal_in_dialog(h, tick, "Next");
        click(h, at.center(), PointerButton::Primary);
        h.run_steps(2);
    }
    press_at(h, h.get_by_label("Next").rect(), PointerButton::Primary);
    wait_idle(h);
    assert!(h.query_by_label(&format!("Copy Test Main · Personal to {}?", targets.join(", "))).is_some(), "on to the confirm");
    let files = |h: &AppHarness| points(h, h.query_all_by_label("Files").next().expect("the folded files").rect());
    let at = reveal_in_dialog(h, files, "Cancel");
    click(h, at.center(), PointerButton::Primary);
    h.run_steps(3);
}

/// Where `find` is in an open dialog, scrolled above its button `button` first when it is
/// below the fold (a short dialog, a phone in landscape: the body scrolls, the buttons
/// stay under it).
fn reveal_in_dialog(h: &mut AppHarness, find: impl Fn(&AppHarness) -> Rect, button: &str) -> Rect {
    for _ in 0..10 {
        let under = under_button(h, button);
        let r = find(h);
        if r.bottom() <= under {
            return r;
        }
        // Over the body's visible end.
        wheel(h, egui::pos2(r.center().x, under - 2.0 * theme::SPACE_M), under - r.bottom() - theme::SPACE_S);
    }
    let r = find(h);
    assert!(r.bottom() <= under_button(h, button), "couldn't scroll {r:?} above {button}");
    r
}

/// The top of the open dialog's button `button`.
fn under_button(h: &AppHarness, button: &str) -> f32 {
    points(h, h.query_all_by_role_and_label(Role::Button, button).last().expect("the dialog's button").rect()).top()
}

/// The change sheet (the session bar's count), checked and cancelled.
fn change_sheet_scene(h: &mut AppHarness, out: &mut Vec<String>) {
    super::open_changes(h);
    h.run_steps(2);
    // (At Expanded the open account's details also say "Ground items: 1".)
    assert!(h.query_by_label_contains(" unsaved change").is_some(), "the sheet is open");
    out.extend(overflows(h, "change sheet"));
    out.extend(buttons_on_screen(h, "change sheet", &["Save", "Discard", "Cancel"]));
    press_at(h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
    h.run_steps(3);
}

pub(super) fn accounts_scenes(h: &mut AppHarness, out: &mut Vec<String>) {
    out.extend(overflows(h, "accounts"));
    change_sheet_scene(h, out);
    // The copy scenes open the main account's game folder: the screens after them keep
    // the session they had.
    let kept = h.state_mut().as_mut().unwrap().ws.take();
    let (fs, l) = super::accounts_tests::accounts_fs();
    copy_dialog_scenes(h, fs, l, true, out);
    out.extend(overflows(h, "copy confirm"));
    // The open session has unsaved changes in the source.
    assert!(h.query_by_label("Unsaved changes in Ground items are not included.").is_some());
    out.extend(buttons_on_screen(h, "copy confirm", &["Save and copy", "Copy without them", "Cancel"]));
    press_at(h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
    h.run_steps(3);
    let open = format!("Open {} 6543 · Work", super::accounts_tests::LONG);
    check_confirm(h, "discard confirm", &open, "Discard and open", out);
    changed_since_sync_scenes(h, out);
    let a = h.state_mut().as_mut().unwrap();
    a.ws = kept;
    a.session_changed();
    delete_scene(h, out);
    removed_scene(h, out);
    card_lines_scene(h, out);
}

/// Every line a card can have (long names): files unreadable, missing, backups only, not found
/// on this device, game running and last saved on the open card; then Remove refused for
/// that card's unsaved edits, and the delete of the backups-only account through to its
/// result. The session the scenes before had is kept.
fn card_lines_scene(h: &mut AppHarness, out: &mut Vec<String>) {
    use super::accounts_tests::{accounts_fs, alt_u0, backup_file, prefs_named, LONG};
    let kept = h.state_mut().as_mut().unwrap().ws.take();
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    fs.fail_reads_under(&alt_u0().base(&l).unwrap().join("entryswaps.dat").to_string_lossy());
    // A missing swaps file (a missing entryswapsalt.dat is normal, and not said).
    fs.remove(&super::accounts_tests::game_file(&l, &AccountId::fixture(Place::U10), FileKind::EntrySwaps));
    fs.put(&backup_file(&l, &main, "2026-12-07_12-00-00Z/entryswaps.dat"), b"x");
    let only_backups = AccountId::new(Place::U10, "14444444444444444444");
    fs.put(&backup_file(&l, &only_backups, "2026-12-05_10-00-00Z/preferences2.dat"), &prefs_named("Wwwwwwwwwwww Backups Only"));
    let not_here = AccountId::new(Place::U10, "13333333333333333333");
    fs.put(&l.current_path(&not_here, FileKind::Preferences2).to_string_lossy(), &prefs_named("Wwwwwwwwwwww Not Here"));
    fs.put(&l.current_path(&not_here, FileKind::EntrySwaps).to_string_lossy(), b"1\n");
    fs.set_running(true);
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.use_fs_for_test(fs.clone(), l.clone());
    a.ctl.open_for_test(&a.ws, SaveTarget::Game(main.clone()), l.clone());
    wait_idle(h);
    let a = h.state_mut().as_mut().unwrap();
    a.screen = Screen::Accounts;
    a.ctl.refresh_accounts();
    wait_idle(h);
    h.run_steps(3);
    for line in ["Files unreadable", "Missing entryswaps.dat", "Backups only", "Not found in the game on this device", "Game running: close it to save", &format!("Last backup {}", crate::test_support::backup_time("2026-12-07_12-00-00Z/entryswaps.dat"))] {
        bring_into_view(h, line);
        out.extend(overflows(h, &format!("card line {line:?}")));
    }
    assert!(h.query_all_by_label_contains(LONG).next().is_some(), "long names");
    // Remove, refused: the open card has unsaved changes.
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().push("Unsaved".into());
    });
    h.run_steps(2);
    super::accounts_tests::more(h, "Test Main · Personal", "Remove from list");
    wait_idle(h);
    h.run_steps(2);
    assert!(h.query_by_label("Save or discard Test Main · Personal's changes first.").is_some(), "refused");
    out.extend(overflows(h, "remove refused"));
    // Delete the backups-only account, to its result.
    super::accounts_tests::more(h, "Wwwwwwwwwwww Backups Only · Work", "Delete\u{2026}");
    wait_idle(h);
    h.run_steps(3);
    let tick = |h: &AppHarness| points(h, h.query_all_by_role_and_label(Role::CheckBox, "I understand this can't be undone").next().expect("the delete confirm").rect());
    let at = reveal_in_dialog(h, tick, "Cancel");
    click(h, at.center(), PointerButton::Primary);
    h.run_steps(2);
    out.extend(overflows(h, "delete confirm (backups only)"));
    out.extend(buttons_on_screen(h, "delete confirm (backups only)", &["Delete for good", "Cancel"]));
    press_at(h, h.query_all_by_role_and_label(Role::Button, "Delete for good").last().unwrap().rect(), PointerButton::Primary);
    // The clock held, so the result's toast is still up for the overflow check.
    wait_idle_still(h);
    h.run_steps(3);
    assert!(h.query_by_label("More for Wwwwwwwwwwww Backups Only · Work").is_none(), "deleted");
    out.extend(overflows(h, "deleted (backups only)"));
    let a = h.state_mut().as_mut().unwrap();
    a.ws = kept;
    a.session_changed();
    a.screen = Screen::Accounts;
    h.run_steps(2);
}

/// The copy confirm naming game files changed since the last copy (long account names),
/// from an in-memory phone synced once and changed in the game since; cancelled.
fn changed_since_sync_scenes(h: &mut AppHarness, out: &mut Vec<String>) {
    let (fs, l) = super::accounts_tests::accounts_fs();
    crate::test_support::pull_every(fs.as_ref(), &l, chrono::Utc::now());
    let (u0, u10) = (super::accounts_tests::alt_u0(), super::accounts_tests::alt_u10());
    for a in [&u0, &u10] {
        fs.put(&a.base(&l).unwrap().join("entryswaps.dat").to_string_lossy(), b"1\nplayed\n");
    }
    copy_dialog_scenes(h, fs, l, true, out);
    let changed = format!("{} 6543 · Work: entryswaps.dat changed in the game since the last copy; copying replaces those changes", super::accounts_tests::LONG);
    assert!(h.query_by_label(&changed).is_some(), "the copy confirm names it");
    out.extend(overflows(h, "copy confirm (changed in the game)"));
    out.extend(buttons_on_screen(h, "copy confirm (changed in the game)", &["Save and copy", "Copy without them", "Cancel"]));
    press_at(h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
    h.run_steps(3);
}

/// The four accounts read from an in-memory phone with the long-named u10 one removed:
/// another removed (its Undo toast), and the unfolded "Removed accounts (2)" section.
fn removed_scene(h: &mut AppHarness, out: &mut Vec<String>) {
    let l = Layout::android_default();
    let fs = MemFs::new();
    for (a, name) in super::accounts_tests::four() {
        fs.put(&a.base(&l).unwrap().join("preferences2.dat").to_string_lossy(), &super::accounts_tests::prefs_named(name));
    }
    let gone = super::accounts_tests::alt_u10();
    fs.put(&l.sync_dir.join("settings.txt").to_string_lossy(), format!("removed_account={}
", gone.key()).as_bytes());
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.use_fs_for_test(std::sync::Arc::new(fs), l);
    a.ctl.refresh_accounts();
    wait_idle(h);
    h.run_steps(3);
    let long = format!("{} 6789 · Personal", super::accounts_tests::LONG);
    super::accounts_tests::more(h, &long, "Remove from list");
    // The clock held while the status is read again, so the toast is still there (V-5).
    wait_idle_still(h);
    h.run_steps(3);
    // Removed at once, with an Undo toast.
    out.extend(overflows(h, "remove toast"));
    let undo = format!("Undo Removed {long} from the list");
    out.extend(buttons_on_screen(h, "remove toast", &[undo.as_str()]));
    // Gone before the section is unfolded (on a short screen it lies over it).
    h.run_steps(55);
    let at = bring_into_view(h, "Removed accounts (2)");
    click(h, at.center(), PointerButton::Primary);
    h.run_steps(3);
    let label = format!("Bring back {} 6543 · Work", super::accounts_tests::LONG);
    bring_into_view(h, &label);
    out.extend(overflows(h, "removed accounts"));
    out.extend(small_targets(h, "removed accounts"));
}

/// The delete confirm for the long-named u10 account, its game folder, its copy and its
/// backups (all three paths, long) listed from an in-memory copy of the phone, ticked;
/// then cancelled.
fn delete_scene(h: &mut AppHarness, out: &mut Vec<String>) {
    let l = Layout::android_default();
    let a = super::accounts_tests::alt_u10();
    let fs = MemFs::new();
    for k in FileKind::ALL {
        fs.put(&a.base(&l).unwrap().join(k.file_name()).to_string_lossy(), b"x");
        fs.put(&l.current_path(&a, k).to_string_lossy(), b"x");
    }
    fs.put(&l.backup_dir_for(&a).join("2026-12-07_12-00-00Z/entryswaps.dat").to_string_lossy(), b"x");
    h.state_mut().as_mut().unwrap().ctl.use_fs_for_test(std::sync::Arc::new(fs), l.clone());
    let label = format!("{} 6543 · Work", super::accounts_tests::LONG);
    super::accounts_tests::more(h, &label, "Delete\u{2026}");
    wait_idle(h);
    h.run_steps(3);
    assert!(h.query_by_label("I understand this can't be undone").is_some(), "the delete confirm is open");
    for dir in [l.current_copies(&a), l.backup_dir_for(&a)] {
        let dir = dir.to_string_lossy().replace('\\', "/");
        assert!(h.query_by_label(&dir).is_some(), "every path is listed: {dir}");
    }
    out.extend(overflows(h, "delete confirm"));
    let tick = h.query_all_by_role_and_label(Role::CheckBox, "I understand this can't be undone").next().unwrap();
    press_at(h, tick.rect(), PointerButton::Primary);
    h.run_steps(2);
    out.extend(overflows(h, "delete confirm ticked"));
    out.extend(buttons_on_screen(h, "delete confirm", &["Delete for good", "Cancel"]));
    press_at(h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
    h.run_steps(3);
}

/// The labels of the open bank tag's items: the grid's tap targets.
fn open_tag_items(h: &AppHarness) -> Vec<String> {
    let a = app(h);
    let Ok(st) = a.bank.state() else { return Vec::new() };
    st.tags.get(st.open).map_or_else(Vec::new, |t| t.items.iter().map(|i| a.items.db.get(i.id).map_or_else(|| format!("Item {}", i.id), |d| d.name.clone())).collect())
}

/// Every tappable thing on the screen (the bottom navigation's cells too) and in its
/// dialog is at least `min_touch()` tall.
fn small_targets(h: &AppHarness, scene: &str) -> Vec<String> {
    let min = crate::ui::widgets::min_touch() - 0.5;
    let grid_items = open_tag_items(h);
    // UX step 6 ruling: chips and filter pills wrap in rows of 40-high bands, their slots
    // filling the band side by side; they are let off down to 40, no lower, no other target.
    let row_slots = crate::ui::widgets::row_slots_for_test(&h.ctx);
    let row_min = crate::ui::theme::TOUCH_ROW - 0.5;
    h.query_all_by(|n| matches!(n.role(), Role::Button | Role::CheckBox | Role::RadioButton | Role::TextInput | Role::Tab | Role::ComboBox))
        .filter_map(|n| {
            let r = points(h, n.rect());
            let label = n.accesskit_node().label().unwrap_or_default();
            // The bank's grid cells are square slots whose hit areas touch (as in the game):
            // only the open tag's items and its empty cells ("Add to row 4, column 6", ruling
            // C3) are let off, no other small square.
            let cell_label = grid_items.contains(&label.to_string()) || (label.starts_with("Add to row ") && label.contains(", column "));
            let grid_cell = app(h).screen == Screen::Bank && n.accesskit_node().role() == Role::Button && cell_label && (r.width() - r.height()).abs() < 1.0;
            // The very node: its name and its slot.
            let filed = row_slots.iter().any(|(n, s)| *n == label && (s.min - r.min).length() < 0.5 && (s.max - r.max).length() < 0.5);
            let row_slot = filed && r.height() >= row_min && r.width() >= min;
            (r.height() < min && !grid_cell && !row_slot).then(|| format!("{scene}: {:?} {label:?} is {:.0} high", n.accesskit_node().role(), r.height()))
        })
        .collect()
}

/// Every screen and dialog of the fit test, drawn with the phone's 48 pt touch size: each
/// button, tick, tab, text field and tappable row in all of them is at least that tall.
#[test]
fn every_tap_target_is_touch_sized_on_the_phone() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    assert_eq!(crate::ui::widgets::min_touch(), 48.0);
    SWEEP.with(|s| *s.borrow_mut() = Some(Vec::new()));
    let mut ignored = Vec::new();
    for size in [SIZES[0], SIZES[1]] {
        let mut h = phone_harness(&format!("touch-sweep-{}x{}", size.0, size.1), size);
        accounts_scenes(&mut h, &mut ignored);
        menus_scenes(&mut h, &mut ignored);
        swaps_scenes(&mut h, &mut ignored);
        bank_scenes(&mut h, &mut ignored);
        ground_scenes(&mut h, &mut ignored);
    }
    let mut small = SWEEP.with(|s| s.borrow_mut().take().unwrap());
    small.sort();
    small.dedup();
    assert!(small.is_empty(), "{} small targets:\n{}", small.len(), small.join("\n"));
}

#[test]
fn account_controls_are_touch_sized() {
    let mut out = Vec::new();
    for (i, size) in SIZES.into_iter().enumerate() {
        let mut h = phone_harness(&format!("touch-accounts-{i}"), size);
        let scene = |s: &str| format!("{s} at {size:?}");
        let (fs, l) = super::accounts_tests::accounts_fs();
        copy_fs(&mut h, fs.clone(), l.clone(), false);
        out.extend(small_targets(&h, &scene("accounts")));
        open_copy_dialog(&mut h);
        out.extend(small_targets(&h, &scene("copy dialog")));
        press_at(&h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
        h.run_steps(3);
        copy_dialog_scenes(&mut h, fs, l, false, &mut Vec::new());
        out.extend(small_targets(&h, &scene("copy confirm")));
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// The boxed icon buttons: painted square.
fn icon_button(name: &str) -> bool {
    name == "Back to swaps" || name == "Undo" || name.starts_with("More for ")
}

/// The node of the control `name` painted in `visual`: the one of that name whose rect
/// holds it, with its rect (points) and whether it is a chip or pill (it has a state).
fn painted_node(h: &AppHarness, name: &str, visual: Rect) -> Option<(Rect, bool)> {
    h.query_all_by_label(name).map(|n| (points(h, n.rect()), n.accesskit_node().toggled().is_some())).find(|(r, _)| r.expand(0.5).contains_rect(visual))
}

/// The compact controls of the last frame painted at the wrong size (phone): chips and
/// pills 28 tall, the boxed icon buttons 32 × 32, every other button 36 tall, each inside
/// its node. Also the names it checked.
fn painted_sizes(h: &AppHarness, scene: &str) -> (Vec<String>, Vec<String>) {
    let near = |a: f32, b: f32| (a - b).abs() <= 0.5;
    let mut wrong = Vec::new();
    let mut seen = Vec::new();
    for (name, v) in crate::ui::widgets::painted_for_test(&h.ctx) {
        seen.push(name.clone());
        // The swaps filter button is as tall as the search field beside it (its own test).
        if name.starts_with("Filter: ") {
            continue;
        }
        let Some((_, stateful)) = painted_node(h, &name, v) else {
            wrong.push(format!("{scene}: {name:?} painted at {v:?} is outside its node"));
            continue;
        };
        let ok = if icon_button(&name) {
            near(v.width(), theme::CONTROL_M) && near(v.height(), theme::CONTROL_M)
        } else if stateful || crate::ui::session_bar::is_change_count(&name) {
            near(v.height(), theme::CONTROL_S)
        } else {
            near(v.height(), theme::CONTROL_L)
        };
        if !ok {
            wrong.push(format!("{scene}: {name:?} is painted {:.1} x {:.1}", v.width(), v.height()));
        }
    }
    (wrong, seen)
}

/// On the phone the controls are painted compact (chips and pills 28, the boxed icon
/// buttons 32 × 32, text buttons 36), each inside its touch-sized hit slot.
#[test]
fn painted_sizes_follow_the_compact_spec() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    PAINTED.with(|s| *s.borrow_mut() = Some(Vec::new()));
    PAINTED_SEEN.with(|s| s.borrow_mut().clear());
    let mut ignored = Vec::new();
    let mut h = phone_harness("painted-412x915", SIZES[1]);
    menus_scenes(&mut h, &mut ignored);
    swaps_scenes(&mut h, &mut ignored);
    super::swaps_tests::search(&mut h, "Battlestaff");
    let i = swaps(&h).lines.iter().position(|l| l.name == "Battlestaff" && l.options.len() == 7).unwrap();
    super::swaps_tests::edit_line(&mut h, i);
    ignored.extend(overflows(&h, "swaps editor page"));
    tap_on(&mut h, "Back to swaps", PointerButton::Primary);
    h.run_steps(2);
    super::swaps_tests::search(&mut h, "");
    bank_scenes(&mut h, &mut ignored);
    let wrong = PAINTED.with(|s| s.borrow_mut().take().unwrap());
    let seen = PAINTED_SEEN.with(|s| std::mem::take(&mut *s.borrow_mut()));
    for name in ["Back to swaps", "Undo", "Show All", "Done", "+ custom"] {
        assert!(seen.contains(name), "{name:?} was checked: {seen:?}");
    }
    let mut wrong = wrong;
    wrong.sort();
    wrong.dedup();
    assert!(wrong.is_empty(), "{} wrong sizes:\n{}", wrong.len(), wrong.join("\n"));
}

/// The buttons, ticks and tabs of the last frame whose hit areas overlap. What scrolls
/// under the bottom chrome (an action bar, the navigation) is hidden there: cut at its
/// top, or left out when wholly under it. The chrome's own controls (inside a `Ui` filed
/// by `widgets::note_chrome`) are checked as they are, against each other too. The rects
/// are the unclipped slots accesskit reads (egui hit-tests the clipped ones, which are no
/// larger), so an overlap that straddles the chrome's top is not seen.
fn overlapping_targets<S>(h: &Harness<'_, S>, scene: &str) -> Vec<String> {
    let chrome = crate::ui::widgets::bottom_chrome(&h.ctx);
    let ppp = h.ctx.pixels_per_point();
    let own: Vec<_> = crate::ui::widgets::chrome_for_test(&h.ctx).iter().map(|id| id.accesskit_id()).collect();
    let in_chrome = |n: &egui_kittest::Node<'_>| std::iter::successors(n.parent(), |p| p.parent()).any(|p| own.contains(&p.accesskit_node().locate().0));
    let nodes: Vec<(String, Rect)> = h
        .query_all_by(|n| matches!(n.role(), Role::Button | Role::Tab | Role::CheckBox))
        .filter_map(|n| {
            let mut r = n.rect();
            r = Rect::from_min_max((r.min.to_vec2() / ppp).to_pos2(), (r.max.to_vec2() / ppp).to_pos2());
            if !in_chrome(&n) {
                if r.top() >= chrome - 0.5 {
                    return None;
                }
                r.max.y = r.max.y.min(chrome);
            }
            Some((n.accesskit_node().label().unwrap_or_default().to_string(), r))
        })
        .collect();
    let mut out = Vec::new();
    for (i, (a, ra)) in nodes.iter().enumerate() {
        for (b, rb) in &nodes[i + 1..] {
            let o = ra.intersect(*rb);
            if o.width() > 0.5 && o.height() > 0.5 {
                out.push(format!("{scene}: {a:?} at {ra:?} overlaps {b:?} at {rb:?}"));
            }
        }
    }
    out
}

/// The overlap sweep still sees two of the bottom chrome's own controls overlapping, and
/// lets off a list's button scrolled out of sight under the chrome.
#[test]
fn overlap_sweep_checks_the_chrome() {
    let mut h = Harness::new_ui(|ui| {
        let bar = egui::Panel::bottom("test-bar").exact_size(60.0).resizable(false).show(ui, |ui| {
            crate::ui::widgets::note_chrome(ui);
            let at = ui.max_rect().min;
            ui.put(Rect::from_min_size(at, vec2(80.0, 48.0)), egui::Button::new("One"));
            ui.put(Rect::from_min_size(at + vec2(60.0, 0.0), vec2(80.0, 48.0)), egui::Button::new("Two"));
        });
        let top = bar.response.rect.top();
        crate::ui::widgets::claim_bottom(ui.ctx(), top);
        egui::ScrollArea::vertical().max_height(ui.available_height()).show(ui, |ui| {
            // Below the list's view: under the bar, out of sight.
            let left = ui.max_rect().left();
            ui.put(Rect::from_min_size(egui::pos2(left, top + 2.0), vec2(200.0, 48.0)), egui::Button::new("Hidden"));
        });
    });
    h.run_steps(2);
    let hidden = h.get_by_label("Hidden").rect();
    let chrome = crate::ui::widgets::bottom_chrome(&h.ctx) * h.ctx.pixels_per_point();
    assert!(hidden.top() >= chrome - 0.5, "the list's button is under the chrome: {hidden:?}, chrome at {chrome}");
    let out = overlapping_targets(&h, "synthetic");
    assert!(out.iter().any(|o| o.contains("\"One\"") && o.contains("\"Two\"")), "the chrome's own overlap is seen: {out:?}");
    assert!(out.iter().all(|o| !o.contains("Hidden")), "content under the chrome is let off: {out:?}");
}

/// The hit slots are laid side by side: no two tap targets overlap on the phone.
#[test]
fn tap_targets_never_overlap() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = phone_harness("overlap-412x915", SIZES[1]);
    let mut out = Vec::new();
    screen_tab(&mut h, "Swaps", Screen::Swaps);
    out.extend(overlapping_targets(&h, "swaps"));
    super::swaps_tests::search(&mut h, "Battlestaff");
    let i = swaps(&h).lines.iter().position(|l| l.name == "Battlestaff" && l.options.len() == 7).unwrap();
    super::swaps_tests::edit_line(&mut h, i);
    assert!(h.query_by_label("Back to swaps").is_some(), "the editor page is open");
    out.extend(overlapping_targets(&h, "swaps editor page"));
    tap_on(&mut h, "Back to swaps", PointerButton::Primary);
    h.run_steps(2);
    screen_tab(&mut h, "Bank", Screen::Bank);
    out.extend(overlapping_targets(&h, "bank"));
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// On the desktop a compact control is painted as big as its hit area, as before: the
/// larger of 28 and its text + 8 tall; the boxed icon buttons square, as tall (28 × 28
/// unless the label face's line is taller than 20, as Noto Sans's 16 pt line is).
#[test]
fn desktop_sizes_are_unchanged() {
    assert_eq!(crate::ui::widgets::min_touch(), 28.0);
    let mut h = phone_harness("desktop-sizes", (1280.0, 800.0));
    let heights: Vec<f32> = [theme::game_style(), theme::label_style(), egui::TextStyle::Body]
        .into_iter()
        .map(|s| {
            let f = s.resolve(&h.ctx.global_style());
            h.ctx.fonts_mut(|fonts| fonts.row_height(&f) + 2.0 * theme::SPACE_XS).max(28.0)
        })
        .collect();
    let label = theme::label_style().resolve(&h.ctx.global_style());
    let icon = h.ctx.fonts_mut(|f| f.row_height(&label)).ceil().max(20.0) + 2.0 * theme::SPACE_XS;
    let near = |a: f32, b: f32| (a - b).abs() <= 0.5;
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for scene in ["Swaps", "Swaps editor", "Bank"] {
        match scene {
            "Swaps" => screen_tab(&mut h, scene, Screen::Swaps),
            "Swaps editor" => {
                // The line's editor beside the list, after an edit (so Undo shows).
                super::swaps_tests::edit_line(&mut h, 0);
                let first = swaps(&h).lines[0].options[0].clone();
                tap_on(&mut h, &format!("Hide {first} in the game's menu"), PointerButton::Primary);
                h.remove_cursor();
                h.run_steps(3);
            }
            _ => screen_tab(&mut h, scene, Screen::Bank),
        }
        let screen = scene;
        for (name, v) in crate::ui::widgets::painted_for_test(&h.ctx) {
            seen.insert(name.clone());
            // As tall as the search field beside it (`filter_button_matches_the_search_field`).
            if name.starts_with("Filter: ") {
                continue;
            }
            let Some((node, _)) = painted_node(&h, &name, v) else {
                out.push(format!("{screen}: {name:?} painted at {v:?} is outside its node"));
                continue;
            };
            if !near(node.height(), v.height()) {
                out.push(format!("{screen}: {name:?} is hit {:.1} tall but painted {:.1}", node.height(), v.height()));
            }
            if icon_button(&name) && !(near(v.width(), icon) && near(v.height(), icon)) {
                out.push(format!("{screen}: {name:?} is painted {:.1} x {:.1}", v.width(), v.height()));
            }
            if !heights.iter().any(|&t| near(v.height(), t)) {
                out.push(format!("{screen}: {name:?} is painted {:.1} tall, not one of {heights:?}", v.height()));
            }
        }
    }
    for name in ["Show All", "Undo", "Done", "+ custom"] {
        assert!(seen.contains(name), "{name:?} was checked: {seen:?}");
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// Settings, and the game menus in it: built, then a refresh running (its spinner and the
/// disabled "Refresh menus") with a failed refresh's long error in Results. The menus
/// stay in place for the later screens.
pub(super) fn menus_scenes(h: &mut AppHarness, out: &mut Vec<String>) {
    super::to_settings(h);
    out.extend(overflows(h, "settings"));
    let a = h.state_mut().as_mut().unwrap();
    a.menus.index = Some(std::sync::Arc::new(super::sample_menus(2778)));
    h.run_steps(2);
    out.extend(overflows(h, "settings menus built"));
    let a = h.state_mut().as_mut().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    a.menus.rx = Some(rx);
    a.menus.forced = true;
    let e = "Could not build the menus: download failed: https://archive.openrs2.org/caches/runescape/2778/archives/2/groups/10.dat: timed out";
    let line = |ok, text: &str| osrs_sync::ReportLine { ok, text: text.into(), subject: None };
    let report = osrs_sync::Report { lines: vec![line(false, e), line(true, "The current menus are kept; Refresh menus tries again.")], failures: 1, prune_failures: 0, record_failures: 0 };
    a.ctl.add_result("Refresh menus", report, false);
    a.ctl.show_results();
    h.run_steps(2);
    assert!(h.query_by_label("Building the game menus…").is_some(), "the busy line is shown");
    assert!(h.get_by_label("Refresh menus").accesskit_node().is_disabled());
    assert!(h.query_by_label(e).is_some(), "the error is in Results");
    out.extend(overflows(h, "settings menus refreshing"));
    drop(tx);
    h.state_mut().as_mut().unwrap().menus.rx = None;
    h.run_steps(1);
}

pub(super) fn swaps_scenes(h: &mut AppHarness, out: &mut Vec<String>) {
    screen_tab(h, "Swaps", Screen::Swaps);
    out.extend(overflows(h, "swaps"));
    // The filter pills, shown (folded behind their button on the phone).
    super::swaps_tests::show_filters(h);
    out.extend(overflows(h, "swaps filters"));
    let name = swaps(h).lines[0].name.clone();
    let line = super::swaps_tests::line_anchor(h, &name);
    click(h, line.center(), PointerButton::Secondary);
    h.run_steps(3);
    out.extend(overflows(h, "swaps menu"));
    press_at(h, h.get_by_label("Cancel").rect(), PointerButton::Primary);
    h.run_steps(3);
    // A chip's tooltip; on Compact a read row's and at Expanded a dense row's (its whole
    // line, when cut).
    let size = app(h).room_for_test().size;
    let tip = if size.expanded() || size.compact() { line.center() } else { line_rects(h, 0).1[0].center() };
    h.hover_at(tip);
    h.run_steps(8);
    out.extend(overflows(h, "swaps tooltip"));
    h.remove_cursor();
    // Edit mode on the 7-option Battlestaff line, with "+ custom" open.
    let i = swaps(h).lines.iter().position(|l| l.name == "Battlestaff" && l.options.len() == 7).unwrap();
    super::swaps_tests::search(h, "Battlestaff");
    // A filled search: its "×" fits too.
    assert!(h.query_by_label("Clear Search names").is_some());
    out.extend(overflows(h, "swaps filled search"));
    super::swaps_tests::edit_line(h, i);
    tap_on(h, "+ custom", PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(3);
    out.extend(overflows(h, "swaps edit mode"));
    tap_on(h, "Done", PointerButton::Primary);
    // The list (and its search) back from the phone's page.
    h.run_steps(2);
    super::swaps_tests::search(h, "");
    // Its add dialog, with suggestions (one with a long name).
    with_long_item(h);
    // The list's (at Expanded the empty editor pane has one too).
    press_at(h, h.get_all_by_label("+ New swap\u{2026}").next().expect("+ New swap\u{2026}").rect(), PointerButton::Primary);
    h.run_steps(3);
    let title = crate::ui::swaps::ADD_TITLE;
    super::add_tests::dialog_type(h, title, "ranarr");
    // The file's names come before the item list's, so only these two are in a known order.
    add_dialog_checks(h, out, "swaps add dialog", title, "Cancel", &["Use “ranarr”", LONG_ITEM]);
    tap_on(h, "Cancel", PointerButton::Primary);
    h.run_steps(2);
    // The guided add with a name the menus know (`menus_scenes` installed them).
    super::swaps_tests::guided_add(h, "Ardougne cloak 3");
    assert!(h.query_by_label("Back to the game's order Farm Teleport").is_some(), "the full menu is shown");
    out.extend(overflows(h, "swaps guided add"));
    press_at(h, h.get_by_label("Close").rect(), PointerButton::Primary);
    h.run_steps(3);
}

pub(super) fn bank_scenes(h: &mut AppHarness, out: &mut Vec<String>) {
    screen_tab(h, "Bank", Screen::Bank);
    out.extend(overflows(h, "bank"));
    let tag = bank_tag(h, 5);
    let n = app(h).bank.state().unwrap().tags.len();
    // Its slot is a cell: in a low window (915x412) the sixth tag is below the strip's fold.
    h.get_by_role_and_label(Role::Button, &tag).scroll_to_me();
    h.run_steps(3);
    let at = points(h, h.get_by_role_and_label(Role::Button, &tag).rect()).center();
    tap(h, at, PointerButton::Secondary);
    h.run_steps(3);
    out.extend(overflows(h, "bank tag menu"));
    press_at(h, h.get_by_label(&format!("Delete {tag}")).rect(), PointerButton::Primary);
    h.run_steps(4);
    // Deleted at once; its snack's Undo puts it back.
    out.extend(overflows(h, "bank delete snack"));
    let undo = format!("Undo Deleted tag \"{}\"", tag.trim_end());
    out.extend(buttons_on_screen(h, "bank delete snack", &[undo.as_str()]));
    press_at(h, h.get_by_role_and_label(Role::Button, &undo).rect(), PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(app(h).bank.state().unwrap().tags.len(), n, "put back");
    if app(h).room_for_test().size.expanded() {
        return expanded_bank_scenes(h, out);
    }
    // With no item list, "+ Add items…" says why instead.
    h.state_mut().as_mut().unwrap().items.db = ItemDb::default();
    tap_on(h, "+ Add items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label_contains("item list isn't loaded").is_some());
    out.extend(overflows(h, "bank no item list"));
    with_long_item(h);
    tap_on(h, "+ Add items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    let title = super::bank_tests::add_title(h);
    super::add_tests::dialog_type(h, &title, "ranarr");
    tap_on(h, "Ranarr seed", PointerButton::Primary); // a ✓
    h.run_steps(2);
    // Counted again after the add.
    let title = super::bank_tests::add_title(h);
    add_dialog_checks(h, out, "bank add dialog", &title, "Done", &[LONG_ITEM, "Ranarr seed", "Ranarr weed"]);
    tap_on(h, "Done", PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(2);
    let first = bank(h).cell_center_for_test(tags0_cell(h).0, tags0_cell(h).1);
    tap(h, first, PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(3);
    out.extend(overflows(h, "bank swaps panel"));
}

/// The rest of [`bank_scenes`] at Expanded, in the inspector: its Add items with no item
/// list, then with results (one ✓), then the bank swaps of a tapped item.
fn expanded_bank_scenes(h: &mut AppHarness, out: &mut Vec<String>) {
    h.state_mut().as_mut().unwrap().items.db = ItemDb::default();
    h.run_steps(2);
    assert!(h.query_by_label_contains("item list isn't loaded").is_some());
    out.extend(overflows(h, "bank inspector, no item list"));
    with_long_item(h);
    let field = h.get_all_by_role(Role::TextInput).map(|n| points(h, n.rect())).max_by(|a, b| a.left().total_cmp(&b.left())).expect("the inspector's search");
    super::bank_tests::retype(h, field.center(), "ranarr");
    tap_on(h, "Ranarr seed", PointerButton::Primary); // a ✓
    h.remove_cursor();
    h.run_steps(2);
    for r in [LONG_ITEM, "Ranarr seed", "Ranarr weed"] {
        if h.query_all_by_label(r).next().is_none() {
            out.push(format!("bank inspector: no row {r:?}"));
        }
    }
    out.extend(overflows(h, "bank inspector add"));
    let first = bank(h).cell_center_for_test(tags0_cell(h).0, tags0_cell(h).1);
    tap(h, first, PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(3);
    out.extend(overflows(h, "bank inspector swaps"));
}

fn bank(h: &AppHarness) -> &crate::ui::bank::BankView {
    &app(h).bank
}

/// The trimmed name of tag `i`.
fn bank_tag(h: &AppHarness, i: usize) -> String {
    bank(h).state().unwrap().tags[i].name.trim_end().to_owned()
}

/// The cell of the open tag's first item.
pub(super) fn tags0_cell(h: &AppHarness) -> (i32, i32) {
    let st = bank(h).state().unwrap();
    let it = &st.open_tag().unwrap().items[0];
    (it.col, it.row)
}

pub(super) fn ground_scenes(h: &mut AppHarness, out: &mut Vec<String>) {
    screen_tab(h, "Ground items", Screen::Ground);
    out.extend(overflows(h, "ground"));
    let search = points(h, h.get_by_role(Role::TextInput).rect()).center();
    retype(h, search, "ranarr");
    h.remove_cursor();
    h.run_steps(2);
    assert!(h.query_by_label("Clear Search hidden items").is_some());
    out.extend(overflows(h, "ground filled search"));
    with_long_item(h);
    tap_on(h, "+ Hide items\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    let title = crate::ui::ground::ADD_TITLE;
    // Few enough rows to show whole in landscape.
    super::add_tests::dialog_type(h, title, "ranarr p");
    let all = "Hide all containing \"ranarr p\" (*ranarr p*)";
    tap_on(h, all, PointerButton::Primary); // a ✓
    h.run_steps(2);
    // The menus are loaded (see `menus_scenes`): the exact row's second line flags the name.
    let exact = format!("Hide exactly \"ranarr p\". {}", crate::swaps_state::UNKNOWN_NAME);
    add_dialog_checks(h, out, "ground add dialog", title, "Done", &[LONG_ITEM, &exact, all]);
    tap_on(h, "Done", PointerButton::Primary);
    h.run_steps(2);
}

/// An item with a name too long for its row in the add dialog.
const LONG_ITEM: &str = "Ranarr potion (unf) with an unusually long name for its row";

/// The small item list and [`LONG_ITEM`].
fn with_long_item(h: &mut AppHarness) {
    let mut items: Vec<osrs_items::Item> = bank_db().search("", 100).into_iter().cloned().collect();
    items.push(osrs_items::Item { id: 99, name: LONG_ITEM.into(), variant: false });
    h.state_mut().as_mut().unwrap().items.db = ItemDb::from_items(items);
    h.run_steps(1);
}

#[test]
fn every_screen_and_dialog_fits_the_phone_width() {
    let mut out = Vec::new();
    for size in SIZES {
        let mut h = phone_harness(&format!("fit-{}x{}", size.0, size.1), size);
        accounts_scenes(&mut h, &mut out);
        menus_scenes(&mut h, &mut out);
        swaps_scenes(&mut h, &mut out);
        bank_scenes(&mut h, &mut out);
        ground_scenes(&mut h, &mut out);
    }
    assert!(out.is_empty(), "{} overflows:\n{}", out.len(), out.join("\n"));
}

/// An open add dialog showing `rows` (in this order; at least one of them a ✓ or a row
/// that isn't an item, and a long name): within the width, at the top, its rows
/// touch-sized and its buttons (Clear search and `close`) on screen.
fn add_dialog_checks(h: &mut AppHarness, out: &mut Vec<String>, scene: &str, title: &str, close: &str, rows: &[&str]) {
    h.remove_cursor();
    h.run_steps(2);
    let size = h.ctx.content_rect().size();
    out.extend(overflows(h, scene));
    out.extend(buttons_on_screen(h, scene, &["Clear search", close]));
    let min = crate::ui::widgets::min_touch().max(40.0) - 0.5;
    let title = points(h, h.get_all_by_label(title).last().unwrap().rect());
    let done = points(h, h.get_all_by_label(close).last().unwrap().rect());
    let mut last = title.bottom();
    for r in rows {
        let Some(n) = h.get_all_by_label(r).last() else {
            out.push(format!("{size:?} {scene}: no row {r:?}"));
            continue;
        };
        let row = points(h, n.rect());
        if row.height() < min {
            out.push(format!("{size:?} {scene}: row {r:?} is {:.0} high", row.height()));
        }
        assert!(row.top() >= last - 0.5, "{size:?} {scene}: rows in order ({r:?})");
        last = row.bottom();
    }
    assert!(title.top() < size.y / 4.0, "{size:?} {scene}: at the top, title at {title:?}");
    assert!(last <= done.top(), "{size:?} {scene}: the rows end above the buttons");
    assert!(done.bottom() > size.y * 0.75, "{size:?} {scene}: the list fills the room down to the buttons at {done:?}");
}

/// The 7-option Battlestaff deposit line, alone in the list (search) and in edit mode.
fn battlestaff_in_edit_mode(h: &mut AppHarness) -> usize {
    screen_tab(h, "Swaps", Screen::Swaps);
    let i = swaps(h).lines.iter().position(|l| l.name == "Battlestaff" && l.options.len() == 7).unwrap();
    super::swaps_tests::search(h, "Battlestaff");
    super::swaps_tests::edit_line(h, i);
    h.remove_cursor();
    h.run_steps(2);
    i
}

#[test]
fn rows_fit_phone_width() {
    let mut out = Vec::new();
    for size in [SIZES[0], SIZES[1]] {
        let mut h = phone_harness(&format!("swap-rows-{}x{}", size.0, size.1), size);
        let i = battlestaff_in_edit_mode(&mut h);
        let opts = swaps(&h).lines[i].options.clone();
        for o in &opts {
            assert!(h.query_by_label(&format!("Back to the game's order {o}")).is_some(), "{size:?}: row {o}");
        }
        out.extend(overflows(&h, "swaps edit rows"));
    }
    assert!(out.is_empty(), "{} overflows:\n{}", out.len(), out.join("\n"));
}

fn wheel(h: &mut AppHarness, at: egui::Pos2, dy: f32) {
    h.hover_at(at);
    let delta = vec2(0.0, dy);
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, phase: egui::TouchPhase::Move, modifiers: Default::default() });
    h.run_steps(4);
}

/// In the last frame: no option row or chip reaches under the action bar, and the list
/// has at least half the screen's height; the same once scrolled to the end.
fn list_clear_of_bar(h: &mut AppHarness, scene: &str) {
    let ht = h.ctx.content_rect().height();
    let list = app(h).swaps_view.list_rect_for_test();
    // With the New swap panel open the bar is gone, and in landscape its action is in the
    // top bar: either way the list runs to the screen's end.
    let bar_top = h.query_by_label("+ New swap\u{2026}").map(|bar| points(h, bar.rect()).top()).filter(|&t| t > list.top()).unwrap_or(ht);
    // The editor's (or New swap's) pane beside the list, on Medium from 840.
    let pane = app(h).swaps_view.pane_rect_for_test();
    assert!(list.height() >= ht / 2.0, "{scene}: the list is {} high of {ht}", list.height());
    assert!(list.bottom() <= bar_top, "{scene}: list {list:?} vs bar top {bar_top}");
    if let Some(p) = pane {
        assert!(p.bottom() <= bar_top, "{scene}: pane {p:?} vs bar top {bar_top}");
        assert!(p.left() >= list.right(), "{scene}: pane {p:?} beside the list {list:?}");
    }
    let areas: Vec<Rect> = [Some(list), pane].into_iter().flatten().collect();
    for end in ["top", "end"] {
        let rows = app(h).swaps_view.rows_for_test();
        assert!(!rows.is_empty(), "{scene} ({end}): rows are on screen");
        for r in &rows {
            assert!(r.bottom() <= bar_top, "{scene} ({end}): row {r:?} reaches under the action bar (top {bar_top})");
        }
        for a in &areas {
            wheel(h, a.center(), -50_000.0);
        }
    }
    for a in &areas {
        wheel(h, a.center(), 50_000.0);
    }
    h.remove_cursor();
    h.run_steps(2);
}

/// Landscape: the header scrolls away with the list, so the list gets the room, and
/// the action bar sits below the list instead of over its rows: in view mode, edit
/// mode (a 7-option line) and the guided add. 915 wide is Medium from 840: the editor
/// and New swap are a pane beside the list, both clear of the bar.
#[test]
fn landscape_list_has_room_and_bar_does_not_overlap() {
    let mut h = phone_harness("swap-landscape", SIZES[2]);
    screen_tab(&mut h, "Swaps", Screen::Swaps);
    list_clear_of_bar(&mut h, "view mode");
    assert!(app(&h).swaps_view.pane_rect_for_test().is_none(), "no pane with nothing open");
    battlestaff_in_edit_mode(&mut h);
    assert!(h.query_by_label("Back to the game's order Deposit-All").is_some());
    assert!(app(&h).swaps_view.pane_rect_for_test().is_some(), "edit mode is the pane");
    list_clear_of_bar(&mut h, "edit mode");
    tap_on(&mut h, "Done", PointerButton::Primary);
    h.state_mut().as_mut().unwrap().menus.index = Some(std::sync::Arc::new(super::sample_menus(2778)));
    super::swaps_tests::guided_add(&mut h, "Ardougne cloak 3");
    assert!(h.query_by_label("Back to the game's order Farm Teleport").is_some(), "the full menu is shown");
    list_clear_of_bar(&mut h, "guided add");
}

/// The session bar at the user's phone's scale: the open account by name, its change
/// count and Save, all on screen.
#[test]
fn session_bar_fits_the_phone() {
    let mut h = with_app(Harness::builder().with_size(vec2(412.0, 915.0)).with_pixels_per_point(2.625), "fit-session-bar");
    phone_setup(&mut h);
    h.run_steps(2);
    let chip = open_chip(&h);
    assert_eq!(chip, "Test Main · Personal");
    assert!(h.query_by_role_and_label(Role::Button, &chip).is_some(), "the account, by name");
    let bar = [chip.as_str(), "• 1 change", "Save"];
    assert!(buttons_on_screen(&h, "session bar", &bar).is_empty());
    // One row on top, the screens in the navigation at the bottom.
    let rows: Vec<Rect> = bar.iter().map(|l| points(&h, h.get_by_role_and_label(Role::Button, l).rect())).collect();
    for r in &rows {
        assert!(r.top() < 80.0 && (r.center().y - rows[0].center().y).abs() < 1.0, "one row on top: {rows:?}");
    }
    let nav = points(&h, h.get_by_role_and_label(Role::Button, "Swaps").rect());
    assert!(nav.top() > 915.0 / 2.0, "the navigation at the bottom: {nav:?}");
    let out = overflows(&h, "session bar");
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// At 600 (the narrowest Medium) the session bar is a row under the tabs and the gear (one
/// row from 760): nothing reaches past the edges or overlaps, and Save is on screen.
#[test]
fn session_bar_fits_at_600() {
    let h = phone_harness("fit-session-bar-600", (600.0, 800.0));
    let out = overflows(&h, "session bar at 600");
    assert!(out.is_empty(), "{}", out.join("\n"));
    assert!(buttons_on_screen(&h, "session bar at 600", &["Save", "Settings"]).is_empty());
    let rect = |l: &str| points(&h, h.get_by_role_and_label(Role::Button, l).rect());
    let (save, gear, chip) = (rect("Save"), rect("Settings"), rect(&open_chip(&h)));
    let tab = points(&h, h.get_by_label("Swaps").rect());
    assert!(save.top() >= tab.bottom() && chip.top() >= gear.bottom(), "a row under the tabs: {save:?} {chip:?} {tab:?}");
}

/// What a handled configuration change looks like to the app: a new window size
/// (rotation, split screen) or scale (display size). Unsaved edits, the open screen and
/// the open tag stay; nothing is reloaded.
#[test]
fn rotation_and_a_new_scale_keep_unsaved_edits() {
    let mut h = with_app(Harness::builder().with_size(vec2(412.0, 915.0)).with_pixels_per_point(2.625), "fit-config-change");
    phone_setup(&mut h);
    screen_tab(&mut h, "Bank", Screen::Bank);
    let before = app(&h).ws.as_ref().unwrap().session.prefs().ok().unwrap().clone();
    let open = bank_tag(&h, app(&h).bank.state().unwrap().open);
    for (size, ppp) in [((915.0, 412.0), 2.625), ((412.0, 915.0), 3.0), ((915.0, 412.0), 2.0)] {
        h.set_size(vec2(size.0, size.1));
        h.set_pixels_per_point(ppp);
        h.run_steps(3);
        let a = app(&h);
        assert_eq!(a.screen, Screen::Bank);
        assert_eq!(dirty(&h), [FileKind::Preferences2], "unsaved edit kept at {size:?} x{ppp}");
        assert_eq!(a.ws.as_ref().unwrap().session.prefs().ok().unwrap(), &before);
        assert_eq!(bank_tag(&h, a.bank.state().unwrap().open), open);
        assert!(overflows(&h, "bank after a config change").is_empty(), "{:?}", overflows(&h, "bank"));
    }
}

// ---- Screenshots -----------------------------------------------------------------

/// A phone at the user's scale (2.625 px per point), with the machine's cached item
/// list and a temp copy of its icons when there are any.
fn phone_shot(tag: &str, size: (f32, f32)) -> AppHarness {
    shot_at(tag, size, 2.625)
}

/// [`phone_shot`] at `ppp` pixels per point (1.0 for a desktop window).
pub(super) fn shot_at(tag: &str, (w, h): (f32, f32), ppp: f32) -> AppHarness {
    let mut h = with_app(Harness::builder().with_size(vec2(w, h)).with_pixels_per_point(ppp).wgpu(), tag);
    phone_setup(&mut h);
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let items = PathBuf::from(local).join("bankstander").join("cache").join("items.json");
        if let Ok(db) = osrs_items::load_cache(&items) {
            h.state_mut().as_mut().unwrap().items.db = db;
        }
    }
    super::bank_tests::with_icon_copy(&mut h, tag);
    h
}

#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn fit_screenshots() {
    for (size, name) in [(SIZES[1], "narrow"), (SIZES[2], "landscape")] {
        let mut h = phone_shot(&format!("fit-shot-{name}"), size);
        h.remove_cursor();
        h.run_steps(2);
        save(&mut h, &format!("fix-layout-sync-{name}.png"));
        super::open_changes(&mut h);
        h.run_steps(2);
        save(&mut h, &format!("fix-layout-change-sheet-{name}.png"));
        press_at(&h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
        h.run_steps(3);
        let (fs, l) = super::accounts_tests::accounts_fs();
        copy_dialog_scenes(&mut h, fs, l, false, &mut Vec::new());
        save(&mut h, &format!("fix-layout-copy-confirm-{name}.png"));
        press_at(&h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
        h.run_steps(3);
        screen_tab(&mut h, "Swaps", Screen::Swaps);
        h.run_steps(2);
        save(&mut h, &format!("fix-layout-swaps-{name}.png"));
        screen_tab(&mut h, "Bank", Screen::Bank);
        super::bank_tests::settle_icons(&mut h);
        save(&mut h, &format!("fix-layout-bank-{name}.png"));
        super::bank_tests::open_bank_add(&mut h, "ranarr");
        h.remove_cursor();
        super::bank_tests::settle_icons(&mut h);
        save(&mut h, &format!("fix-layout-bank-add-{name}.png"));
        tap_on(&mut h, "Done", PointerButton::Primary);
        h.run_steps(2);
        screen_tab(&mut h, "Ground items", Screen::Ground);
        super::ground_tests::open_ground_add(&mut h, "ranarr");
        h.remove_cursor();
        super::bank_tests::settle_icons(&mut h);
        save(&mut h, &format!("fix-layout-ground-add-{name}.png"));
        tap_on(&mut h, "Done", PointerButton::Primary);
        h.run_steps(2);
        screen_tab(&mut h, "Swaps", Screen::Swaps);
        press_at(&h, h.get_by_label("+ New swap\u{2026}").rect(), PointerButton::Primary);
        h.run_steps(3);
        super::add_tests::dialog_type(&mut h, crate::ui::swaps::ADD_TITLE, "ranarr");
        h.remove_cursor();
        super::bank_tests::settle_icons(&mut h);
        save(&mut h, &format!("fix-layout-swaps-add-{name}.png"));
    }
}

/// Task 12h review PNGs at 412x915: the Accounts screen with four accounts (long names),
/// the Copy dialog, and its confirm.
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn accounts_screenshots() {
    let mut h = phone_shot("12h-shot", SIZES[1]);
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-12h-sync-accounts.png");
    let (fs, l) = super::accounts_tests::accounts_fs();
    copy_fs(&mut h, fs.clone(), l.clone(), true);
    open_copy_dialog(&mut h);
    h.remove_cursor();
    h.run_steps(4);
    save(&mut h, "task-12h-copy-dialog.png");
    press_at(&h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
    h.run_steps(3);
    copy_dialog_scenes(&mut h, fs, l, true, &mut Vec::new());
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-12h-copy-confirm.png");
}

/// Task 12c review PNGs: edit mode, the guided add and the bank swaps panel, on the
/// user's phone in portrait and landscape.
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn swap_editor_screenshots() {
    for (size, name) in [(SIZES[1], "portrait"), (SIZES[2], "landscape")] {
        let mut h = phone_shot(&format!("12c-shot-{name}"), size);
        h.state_mut().as_mut().unwrap().menus.index = Some(std::sync::Arc::new(super::sample_menus(2778)));
        battlestaff_in_edit_mode(&mut h);
        save(&mut h, &format!("task-12c-edit-mode-{name}.png"));
        tap_on(&mut h, "Done", PointerButton::Primary);
        // The page closes, then the list (and its search) is drawn again.
        h.run_steps(2);
        super::swaps_tests::search(&mut h, "");
        super::swaps_tests::guided_add(&mut h, "Ardougne cloak 3");
        save(&mut h, &format!("task-12c-guided-add-{name}.png"));
        press_at(&h, h.get_by_label("Close").rect(), PointerButton::Primary);
        h.run_steps(2);
        screen_tab(&mut h, "Bank", Screen::Bank);
        let (col, row) = tags0_cell(&h);
        let cell = bank(&h).cell_center_for_test(col, row);
        tap(&mut h, cell, PointerButton::Primary);
        h.run_steps(2);
        tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
        tap_on(&mut h, "Withdraw-All", PointerButton::Primary);
        h.run_steps(2);
        let edit = h.get_all_by_role(Role::Button).filter(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("Edit "))).map(|n| points(&h, n.rect()).center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        tap(&mut h, edit, PointerButton::Primary);
        h.remove_cursor();
        super::bank_tests::settle_icons(&mut h);
        save(&mut h, &format!("task-12c-bank-panel-{name}.png"));
    }
}

/// Writes `h`'s frame as `name` in the density review folder (`.superpowers/shots/density/`, git-ignored).
fn save_density(h: &mut AppHarness, name: &str) {
    let img = h.render().expect("wgpu render");
    let path = crate::test_support::review_png_dir("density").join(name);
    img.save(&path).unwrap();
    eprintln!("wrote {}", path.display());
}

/// The painted boxes and tap slots on screen, in points, for the comparison with the
/// mockups (UX step 6): printed beside each PNG.
fn print_boxes(h: &AppHarness, scene: &str) {
    eprintln!("== {scene}");
    for (name, r) in crate::ui::widgets::painted_for_test(&h.ctx) {
        eprintln!("painted {name:?}: {:.1} x {:.1} at ({:.1}, {:.1})", r.width(), r.height(), r.min.x, r.min.y);
    }
    for n in h.query_all_by(|n| interactive(n.role())) {
        let r = points(h, n.rect());
        eprintln!("slot {:?} {:?}: {:.1} x {:.1} at ({:.1}, {:.1})", n.accesskit_node().role(), n.accesskit_node().label().unwrap_or_default(), r.width(), r.height(), r.min.x, r.min.y);
    }
}

/// UX step 6 review PNGs at 412x915 with the phone's touch size, to set beside the
/// mockups' "Route B on the phone": the swaps list with 3 changes, under Deposit, the
/// Battlestaff page and its ⋯ menu, a bank tag of herbs and potted plants, and Display.
#[test]
#[ignore = "renders with wgpu; needs the cached item list; run with --ignored to refresh the review PNGs"]
fn density_screenshots() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = phone_shot("density-shot", SIZES[1]);
    h.state_mut().as_mut().unwrap().menus.index = Some(std::sync::Arc::new(super::sample_menus(2778)));
    for i in 0..2 {
        let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
        crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push(format!("Density {i}")));
    }
    screen_tab(&mut h, "Swaps", Screen::Swaps);
    h.remove_cursor();
    h.run_steps(3);
    assert!(h.query_by_label("• 3 changes").is_some(), "3 changes pending");
    print_boxes(&h, "swaps list");
    save_density(&mut h, "density-swaps-list.png");
    super::swaps_tests::pick_filter(&mut h, "Deposit");
    h.remove_cursor();
    h.run_steps(3);
    print_boxes(&h, "swaps deposit");
    save_density(&mut h, "density-swaps-deposit.png");
    super::swaps_tests::pick_filter(&mut h, "All");
    h.run_steps(2);
    battlestaff_in_edit_mode(&mut h);
    print_boxes(&h, "editor page");
    save_density(&mut h, "density-editor-page.png");
    tap_on(&mut h, "More for Battlestaff", PointerButton::Primary);
    h.remove_cursor();
    h.run_steps(3);
    save_density(&mut h, "density-editor-more.png");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    screen_tab(&mut h, "Bank", Screen::Bank);
    let names = [
        "Ranarr seed", "Guam seed", "Torstol seed", "Ranarr weed", "Guam leaf", "Torstol", "Grimy ranarr weed", "Grimy guam leaf", "Oak seedling",
        "Oak seedling (w)", "Magic sapling",
    ];
    let a = h.state_mut().as_mut().unwrap();
    let items = names
        .iter()
        .enumerate()
        .map(|(i, n)| osrs_formats::TagItem { id: a.items.db.id_for_name(n).unwrap_or_else(|| panic!("{n} not in the item list")), col: (i % 8) as i32, row: (i / 8) as i32 })
        .collect();
    a.bank.set_open_items_for_test(items);
    h.remove_cursor();
    super::bank_tests::settle_icons(&mut h);
    print_boxes(&h, "bank");
    save_density(&mut h, "density-bank.png");
    // The bank panel of the first item, with a new bank swap open in its inline editor.
    let cell = bank(&h).cell_center_for_test(0, 0);
    tap(&mut h, cell, PointerButton::Primary);
    h.run_steps(2);
    tap_on(&mut h, "+ New bank swap", PointerButton::Primary);
    tap_on(&mut h, "Withdraw-All", PointerButton::Primary);
    h.run_steps(2);
    let edit = h.get_all_by_role(Role::Button).filter(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("Edit "))).map(|n| points(&h, n.rect()).center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    tap(&mut h, edit, PointerButton::Primary);
    h.remove_cursor();
    super::bank_tests::settle_icons(&mut h);
    print_boxes(&h, "bank panel");
    save_density(&mut h, "density-bank-panel.png");
    super::accounts_tests::show(&mut h, Screen::Settings);
    h.get_by_label("Tree seedlings and saplings").scroll_to_me();
    h.remove_cursor();
    h.run_steps(3);
    save_density(&mut h, "density-settings-display.png");
}

/// Task 12d review PNG at 412x915: the open tag is replaced by real herb items (ids from
/// the cached Wiki item list, so sprite and name agree): seeds, clean herbs, grimy herbs.
#[test]
#[ignore = "renders with wgpu; needs the cached item list; run with --ignored to refresh the review PNGs"]
fn herb_label_screenshots() {
    let mut h = phone_shot("12d-shot", SIZES[1]);
    screen_tab(&mut h, "Bank", Screen::Bank);
    let names = [
        "Ranarr seed", "Guam seed", "Torstol seed", "Ranarr weed", "Guam leaf", "Torstol", "Grimy ranarr weed", "Grimy guam leaf", "Grimy torstol",
        "Dwarf weed", "Snapdragon", "Grimy dwarf weed",
    ];
    let a = h.state_mut().as_mut().unwrap();
    let items = names
        .iter()
        .enumerate()
        .map(|(i, n)| osrs_formats::TagItem { id: a.items.db.id_for_name(n).unwrap_or_else(|| panic!("{n} not in the item list")), col: (i % 4) as i32, row: (i / 4) as i32 })
        .collect();
    a.bank.set_open_items_for_test(items);
    h.remove_cursor();
    super::bank_tests::settle_icons(&mut h);
    save(&mut h, "task-12d-bank-herb-labels.png");
}

/// A long reason for a locked file, as the phone showed it: it wraps on the Bank screen
/// (the Game files list that showed it before is gone).
#[test]
fn locked_reason_wraps_at_360() {
    let mut h = phone_harness("fit-status-wrap", SIZES[0]);
    let reason = "file truncated: expected 1234 bytes of bank tags but the file ends after 56, so it can't be read safely";
    let a = h.state_mut().as_mut().unwrap();
    a.ws.as_mut().unwrap().session.set_prefs_for_test(crate::session::Parsed::Locked(reason.into()));
    a.session_changed();
    h.run_steps(3);
    screen_tab(&mut h, "Bank", Screen::Bank);
    assert!(h.query_by_label_contains(reason).is_some(), "the reason is shown");
    let out = overflows(&h, "long status");
    assert!(out.is_empty(), "{}", out.join("\n"));
}

fn dirty_now(h: &AppHarness) -> bool {
    !app(h).ws.as_ref().unwrap().session.dirty().is_empty()
}

fn change_count_shown(h: &AppHarness) -> bool {
    h.query_by_label_contains("• ").is_some()
}

/// The change sheet is Discard's one confirmation: it names the changes by area
/// (no file names), Cancel keeps them, and its Discard reverts them at once, then reads
/// the files again (from where they were opened).
#[test]
fn discard_is_confirmed_by_the_sheet() {
    let mut h = phone_harness("discard-confirm", SIZES[1]);
    assert!(dirty_now(&h));
    super::open_changes(&mut h);
    assert!(h.query_by_label("1 unsaved change").is_some(), "the sheet");
    assert!(h.query_by_role_and_label(Role::Button, "Ground items: 1 change (Layout test)").is_some(), "names the change by area");
    assert!(h.query_by_label_contains(".dat").is_none(), "no file names");
    assert!(dirty_now(&h), "nothing is reverted yet");
    // Cancel keeps the edits.
    press_at(&h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
    h.run_steps(3);
    assert!(dirty_now(&h));
    h.state_mut().as_mut().unwrap().ctl.use_fs_only_for_test(std::sync::Arc::new(phone_fs()));
    super::discard_changes(&mut h);
    assert!(!dirty_now(&h));
    super::wait_idle(&mut h);
    assert!(!dirty_now(&h));
    let ws = app(&h).ws.as_ref().unwrap();
    assert!(!ws.session.prefs().ok().unwrap().hidden_ground_items().contains(&"Layout test".to_string()), "the edit is gone");
    assert!(!change_count_shown(&h), "no changes left");
}

/// Discard lives in the change sheet, which opens from the change count: with no
/// changes there is no count to open it from.
#[test]
fn discard_only_with_changes() {
    let mut h = phone_harness("discard-clean", SIZES[1]);
    super::open_changes(&mut h);
    assert!(!h.get_by_role_and_label(Role::Button, "Discard").accesskit_node().is_disabled(), "enabled with unsaved changes");
    press_at(&h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
    h.run_steps(3);
    h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session.discard();
    h.run_steps(3);
    assert!(!change_count_shown(&h), "no count when clean");
    assert!(h.query_by_role_and_label(Role::Button, "Discard").is_none());
}

/// Opens the Backups list of the long-named u10 account, with 28 sets of 3 files and
/// its long folder path; returns that folder as shown.
fn open_many_backups(h: &mut AppHarness) -> String {
    let l = Layout::android_default();
    let a = super::accounts_tests::alt_u10();
    let fs = MemFs::new();
    fs.put(&a.base(&l).unwrap().join("preferences2.dat").to_string_lossy(), &super::accounts_tests::prefs_named(super::accounts_tests::LONG));
    let dir = l.backup_dir_for(&a).to_string_lossy().replace('\\', "/");
    for d in 1..=28 {
        for k in ["entryswaps", "entryswapsalt", "preferences2"] {
            fs.put(&format!("{dir}/2026-11-{d:02}_23-59-59Z/{k}.dat"), &vec![0; 123_456]);
        }
    }
    h.state_mut().as_mut().unwrap().ctl.use_fs_for_test(std::sync::Arc::new(fs), l);
    h.state_mut().as_mut().unwrap().ctl.refresh_accounts();
    wait_idle(h);
    h.run_steps(3);
    super::accounts_tests::more(h, &format!("{} · Work", super::accounts_tests::LONG), "Backups\u{2026}");
    wait_idle(h);
    h.run_steps(4);
    dir
}

/// The Backups list of the long-named u10 account, with many sets and its long folder
/// path: it fits the width and scrolls, Close stays on screen, and the oldest set can
/// be scrolled to and confirmed (the confirm fits too).
#[test]
fn backups_list_fits_and_scrolls() {
    let mut out = Vec::new();
    for size in SIZES {
        let mut h = phone_harness(&format!("backups-{}x{}", size.0, size.1), size);
        let dir = open_many_backups(&mut h);
        let scene = format!("backups at {size:?}");
        assert!(h.query_by_label(&format!("{dir}/")).is_some(), "{scene}: the folder");
        out.extend(overflows(&h, &scene));
        out.extend(buttons_on_screen(&h, &scene, &["Close"]));
        let screen = h.ctx.content_rect();
        let oldest = &format!("Restore from {}…", crate::test_support::backup_time("2026-11-01_23-59-59Z/entryswaps.dat"));
        // Rows out of view aren't laid out (the list shows only what is in view).
        let hidden = h.query_by_role_and_label(Role::Button, oldest).is_none_or(|n| !screen.contains_rect(points(&h, n.rect())));
        assert!(hidden, "{scene}: the list is longer than the screen");
        let mut r = bring_into_view(&mut h, oldest);
        // A row beside the dialog's edge is laid out but clipped: scroll until it is clear of Close.
        for _ in 0..10 {
            let cancel = points(&h, h.query_all_by_role_and_label(Role::Button, "Close").last().unwrap().rect());
            if r.bottom() <= cancel.top() {
                break;
            }
            h.hover_at(screen.center());
            h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -100.0), phase: TouchPhase::Move, modifiers: Default::default() });
            h.run_steps(4);
            r = bring_into_view(&mut h, oldest);
        }
        click(&h, r.center(), PointerButton::Primary);
        h.run_steps(4);
        let title = restore_title(1);
        assert!(h.query_by_label(&title).is_some(), "{scene}: the confirm");
        out.extend(overflows(&h, &format!("{scene} confirm")));
        out.extend(buttons_on_screen(&h, &format!("{scene} confirm"), &["Restore", "Cancel"]));
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// With a 48-point navigation bar at the bottom (and a status bar at the top), a tall
/// dialog stays within the safe area: its frame and its buttons are above the bar.
#[test]
fn dialog_stays_above_nav_bar() {
    let mut out = Vec::new();
    for size in SIZES {
        let mut h = phone_harness(&format!("backups-nav-{}x{}", size.0, size.1), size);
        open_many_backups(&mut h);
        // The bars as the phone reports them (set after opening: the test's clicks
        // don't know about them).
        h.state_mut().as_mut().unwrap().safe_area = [0.0, 24.0, 0.0, 48.0];
        h.run_steps(4);
        let full = h.ctx.content_rect();
        let safe = crate::ui::insets::shrink(full, [0.0, 24.0, 0.0, 48.0]).expand(0.5);
        let frame = h.ctx.memory(|m| m.area_rect(egui::Id::new("sync-backups"))).expect("the Backups list is open");
        if !safe.contains_rect(frame) {
            out.push(format!("{size:?}: the dialog {frame:?} is outside the safe area {safe:?}"));
        }
        assert!(frame.height() > full.height() / 2.0, "{size:?}: a tall list ({frame:?})");
        for l in ["Close", &format!("Restore from {}…", crate::test_support::backup_time("2026-11-28_23-59-59Z/entryswaps.dat"))] {
            let r = points(&h, h.query_all_by_role_and_label(Role::Button, l).last().unwrap().rect());
            if r.bottom() > safe.bottom() {
                out.push(format!("{size:?}: {l:?} at {r:?} is under the navigation bar"));
            }
        }
    }
    assert!(out.is_empty(), "{}", out.join("
"));
}

/// The title of the long-named account's restore confirm for the set of `day`
/// (November) of `open_many_backups`.
fn restore_title(day: u32) -> String {
    format!("Restore {} · Work's files from {} to the game?", super::accounts_tests::LONG, crate::test_support::backup_time(&format!("2026-11-{day:02}_23-59-59Z/entryswaps.dat")))
}

/// Back over the Restore confirm (opened from the Backups list, which it replaces)
/// cancels it and does nothing more: nothing is restored, the app stays on Accounts.
#[test]
fn back_cancels_the_restore_confirm() {
    let mut h = phone_harness("back-restore", SIZES[1]);
    open_many_backups(&mut h);
    let newest = &format!("Restore from {}…", crate::test_support::backup_time("2026-11-28_23-59-59Z/entryswaps.dat"));
    let r = bring_into_view(&mut h, newest);
    click(&h, r.center(), PointerButton::Primary);
    h.run_steps(4);
    let title = restore_title(28);
    assert!(h.query_by_label(&title).is_some(), "the confirm");
    super::accounts_tests::back(&mut h);
    assert!(h.query_by_label(&title).is_none(), "the confirm closed");
    assert!(h.query_by_role_and_label(Role::Button, "Restore").is_none(), "no other dialog");
    assert!(!app(&h).ctl.busy_for_test(), "nothing restored");
    assert_eq!(app(&h).screen, Screen::Accounts);
    assert_eq!(app(&h).backgrounded, 0, "one step per press");
}

/// Interface size 125 % on the phone (U2): 412 dp at 1.25 leaves 330 pt, and every screen
/// and dialog still fits it (150 % would leave under 330, so the phone stops at 125).
#[test]
fn android_interface_size_at_125_fits_a_phone() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut out = Vec::new();
    let mut h = phone_harness("fit-125-412x915", (412.0, 915.0));
    h.state_mut().as_mut().unwrap().display.settings.ui_scale = Some(125);
    h.run_steps(3);
    assert_eq!(h.ctx.zoom_factor(), 1.25, "the size in use");
    accounts_scenes(&mut h, &mut out);
    menus_scenes(&mut h, &mut out);
    swaps_scenes(&mut h, &mut out);
    bank_scenes(&mut h, &mut out);
    ground_scenes(&mut h, &mut out);
    assert!(out.is_empty(), "{} overflows:\n{}", out.len(), out.join("\n"));
}

/// The open account's card shows its whole name on the phone (task 4 review I2): "editing"
/// and the change pill go under the name when the head row has no room for them, at 327
/// (360 dp at 110 %) and 360 pt, and stay beside it where they fit, at 412 pt.
#[test]
fn the_open_cards_name_is_whole_on_the_phone() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    for w in [327.0, 360.0, 412.0] {
        let mut h = phone_harness(&format!("open-card-name-{w}"), (w, 800.0));
        let (fs, l) = super::accounts_tests::accounts_fs();
        copy_fs(&mut h, fs, l, true);
        h.run_steps(3);
        assert!(h.query_by_label("Unsaved: 1 change").is_some(), "{w}: the open card's pill");
        assert!(h.query_by_label("editing").is_some(), "{w}: marked as open");
        let name = points(&h, h.get_by_label("Test Main").rect());
        let font = eframe::egui::TextStyle::Body.resolve(&h.ctx.global_style());
        let whole = h.ctx.fonts_mut(|f| f.layout_no_wrap("Test Main".into(), font, eframe::egui::Color32::WHITE)).size().x;
        assert!(name.width() >= whole - 0.5, "{w}: the name is {:.1} of its {whole:.1} pt", name.width());
        // Where they fit (412 pt), the marks stay on the name's row; else on a row under it.
        let pill = points(&h, h.get_by_label("Unsaved: 1 change").rect());
        let inline = name.y_range().contains(pill.center().y) && pill.left() > name.right();
        if w >= 412.0 {
            assert!(inline, "{w}: the pill {pill:?} beside the name {name:?}");
        } else {
            assert!(pill.top() >= name.bottom(), "{w}: the pill {pill:?} under the name {name:?}");
        }
    }
}

/// Interface size 110 % on a 360 dp phone (R3-UI-4): 360 dp at 1.1 leaves 327 pt, and
/// every screen and dialog still fits it. Turned to landscape (800x360 dp: 727x327 pt,
/// Medium and short) Accounts and Settings too; the Swaps, Bank and Ground items scenes
/// tap and measure rows that are below the fold there (the review PNGs show those
/// screens, `compact_288_screenshots`).
#[test]
fn android_interface_size_at_110_fits_a_360_phone() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut out = Vec::new();
    for (w, tall) in [(360.0, 800.0), (800.0, 360.0)] {
        let mut h = phone_harness(&format!("fit-110-{w}x{tall}"), (w, tall));
        h.state_mut().as_mut().unwrap().display.settings.ui_scale = Some(110);
        h.run_steps(3);
        assert_eq!(h.ctx.zoom_factor(), 1.1, "the size in use at {w}x{tall}");
        accounts_scenes(&mut h, &mut out);
        menus_scenes(&mut h, &mut out);
        if w < tall {
            swaps_scenes(&mut h, &mut out);
            bank_scenes(&mut h, &mut out);
            ground_scenes(&mut h, &mut out);
        }
    }
    assert!(out.is_empty(), "{} overflows:\n{}", out.len(), out.join("\n"));
}

/// Review PNGs for the review-2 UI fixes (`.superpowers/shots/review2-task7/`,
/// git-ignored), on the phone (412x915 at x2.625, also at Interface size 125 %) and a
/// 1920x1080 desktop (at 1.0 and 1.25 px per point): Settings' Display section, the Copy
/// dialog's file ticks, the first start's build offer and an option row's menu. In the
/// RuneScape fonts when `BANKSTANDER_FONTS` is set.
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn review2_task7_screenshots() {
    let dir = crate::test_support::review_png_dir("review2-task7");
    let runs = [("412x915", (412.0, 915.0), 2.625, None), ("412x915-125", (412.0, 915.0), 2.625, Some(125)), ("1920x1080", (1920.0, 1080.0), 1.0, None), ("1920x1080-ppp125", (1536.0, 864.0), 1.25, Some(100))];
    for (name, size, ppp, pct) in runs {
        let phone = size.0 < 600.0;
        let _phone = phone.then(crate::ui::widgets::phone_touch_for_test);
        let mut h = shot_at(&format!("review2-t7-{name}"), size, ppp);
        let ctx = h.ctx.clone();
        let a = h.state_mut().as_mut().unwrap();
        a.display.settings.ui_scale = pct.or(Some(100));
        // The offer is made only while no RuneScape font is built: Noto Sans meanwhile.
        let rs = std::mem::take(&mut a.display.fonts);
        a.install_fonts(&ctx, crate::fonts::RsFonts::default());
        a.offer_build();
        h.run_steps(3);
        let shot = |h: &mut AppHarness, what: &str| {
            h.remove_cursor();
            h.run_steps(3);
            let path = dir.join(format!("{what}-{name}.png"));
            h.render().expect("wgpu render").save(&path).unwrap();
            eprintln!("wrote {}", path.display());
        };
        shot(&mut h, "accounts-build-offer");
        press_at(&h, h.get_by_label("Not now").rect(), PointerButton::Primary);
        h.run_steps(2);
        h.state_mut().as_mut().unwrap().install_fonts(&ctx, rs);
        h.run_steps(2);
        let (fs, l) = super::accounts_tests::accounts_fs();
        copy_fs(&mut h, fs, l, false);
        open_copy_dialog(&mut h);
        shot(&mut h, "copy-dialog");
        press_at(&h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
        h.run_steps(3);
        screen_tab(&mut h, "Settings", Screen::Settings);
        h.get_by_label("Interface size").scroll_to_me();
        h.run_steps(3);
        shot(&mut h, "settings-display");
        h.get_by_label("Label length").scroll_to_me();
        h.run_steps(3);
        shot(&mut h, "settings-holds");
        h.state_mut().as_mut().unwrap().ws = Some(phone_workspace());
        h.state_mut().as_mut().unwrap().session_changed();
        screen_tab(&mut h, "Swaps", Screen::Swaps);
        let i = swaps(&h).lines.iter().position(|l| l.name == "Battlestaff" && l.options.len() == 7).unwrap();
        super::swaps_tests::search(&mut h, "Battlestaff");
        if phone {
            super::swaps_tests::edit_line(&mut h, i);
        } else {
            let row = h.query_all_by(|n| n.label().is_some_and(|l| super::swaps_tests::is_row_of(&l, "Battlestaff"))).next().map(|n| points(&h, n.rect()).center());
            tap(&mut h, row.expect("a Battlestaff row"), PointerButton::Primary);
        }
        h.run_steps(8);
        let o = swaps(&h).lines[i].options[2].clone();
        let handle = points(&h, h.query_all_by_role_and_label(Role::Button, &format!("Move {o}")).last().expect("the handle").rect()).center();
        tap(&mut h, handle, PointerButton::Secondary);
        h.run_steps(2);
        shot(&mut h, "swaps-option-menu");
    }
}

/// Review PNGs of Settings' "Item list, fonts and menus" (`.superpowers/shots/settings-rows/`,
/// git-ignored): the phone (412x915 at x2.625) and a 1920x1080 desktop, each as it is, busy
/// (the item list and the menus), with newer menus offered, and with errors (the item
/// list's, the menus' check), in each font ("-rs" needs `BANKSTANDER_FONTS`).
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn settings_rows_screenshots() {
    let dir = crate::test_support::review_png_dir("settings-rows");
    let fonts: &[(theme::FontChoice, &str)] = if std::env::var_os("BANKSTANDER_FONTS").is_some() {
        &[(theme::FontChoice::RuneScape, "-rs"), (theme::FontChoice::NotoSans, "-noto")]
    } else {
        &[(theme::FontChoice::NotoSans, "-noto")]
    };
    for &(choice, font) in fonts {
        for (size, ppp, name) in [((412.0, 915.0), 2.625, "412x915"), ((1920.0, 1080.0), 1.0, "1920x1080")] {
            let _phone = (ppp > 1.0).then(crate::ui::widgets::phone_touch_for_test);
            for state in ["normal", "busy", "update", "error"] {
                let tag = format!("settings-rows-{name}-{state}{font}");
                let mut h = shot_at(&tag, size, ppp);
                let ctx = h.ctx.clone();
                let a = h.state_mut().as_mut().unwrap();
                a.display.settings.font = choice;
                let rs = a.display.fonts.clone();
                a.install_fonts(&ctx, rs);
                a.menus.index = Some(std::sync::Arc::new(super::sample_menus(2777)));
                let mut held = None;
                match state {
                    "busy" => {
                        let (tx, rx) = std::sync::mpsc::channel();
                        let (mtx, mrx) = std::sync::mpsc::channel();
                        a.items.rx = Some(rx);
                        a.menus.rx = Some(mrx);
                        a.menus.forced = true;
                        held = Some((tx, mtx));
                    }
                    "update" => a.menus.available = Some(2778),
                    "error" => {
                        a.items.error = Some("download failed: prices.runescape.wiki: timed out".into());
                        a.menus.unchecked = true;
                    }
                    _ => {}
                }
                super::to_settings(&mut h);
                h.get_by_label("Fonts and menus are built from the game cache on archive.openrs2.org.").scroll_to_me();
                h.remove_cursor();
                h.run_steps(4);
                let img = h.render().expect("wgpu render");
                let path = dir.join(format!("settings-{name}-{state}{font}.png"));
                img.save(&path).unwrap();
                eprintln!("wrote {}", path.display());
                drop(held);
            }
        }
    }
}

/// Review PNGs of the Compact layouts on a 360 dp phone (`.superpowers/shots/r3-288/`,
/// git-ignored; R3-UI-4's evidence): at Interface size 125 % (360x800 dp at x2.625 is
/// 288x640 pt at x3.28), at 110 % (327x727 pt) and at 100 %: Accounts, the change sheet,
/// the Copy dialog and its confirm, Swaps and its edit mode, Bank and its add dialog,
/// Ground items and its add dialog, Settings and Licences. At 288 pt the session bar's
/// account chip is cut to a letter (the open account's card was too, before its marks
/// moved under the name when there is no room). The 110 % and landscape runs scale by
/// pixels per point, not the zoom, so Settings shows 100 % selected there.
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn compact_288_screenshots() {
    let dir = crate::test_support::review_png_dir("r3-288");
    let _phone = crate::ui::widgets::phone_touch_for_test();
    // 360 dp at 100 % beside it, for comparison.
    for (size, ppp, name) in [((288.0, 640.0), 2.625 * 1.25, "288"), ((360.0 / 1.1, 800.0 / 1.1), 2.625 * 1.1, "327"), ((360.0, 800.0), 2.625, "360"), ((727.0, 327.0), 2.625 * 1.1, "727x327")] {
        let mut h = shot_at(&format!("r3-{name}"), size, ppp);
        h.state_mut().as_mut().unwrap().menus.index = Some(std::sync::Arc::new(super::sample_menus(2778)));
        let shot = |h: &mut AppHarness, what: &str| {
            h.remove_cursor();
            super::bank_tests::settle_icons(h);
            let path = dir.join(format!("{what}-{name}.png"));
            h.render().expect("wgpu render").save(&path).unwrap();
            eprintln!("wrote {}", path.display());
        };
        shot(&mut h, "accounts");
        super::open_changes(&mut h);
        h.run_steps(2);
        shot(&mut h, "change-sheet");
        press_at(&h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
        h.run_steps(3);
        let kept = h.state_mut().as_mut().unwrap().ws.take();
        let (fs, l) = super::accounts_tests::accounts_fs();
        copy_fs(&mut h, fs.clone(), l.clone(), true);
        open_copy_dialog(&mut h);
        shot(&mut h, "copy-dialog");
        press_at(&h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
        h.run_steps(3);
        copy_dialog_scenes(&mut h, fs, l, true, &mut Vec::new());
        shot(&mut h, "copy-confirm");
        press_at(&h, h.query_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().rect(), PointerButton::Primary);
        h.run_steps(3);
        shot(&mut h, "accounts-cards");
        let a = h.state_mut().as_mut().unwrap();
        a.ws = kept;
        a.session_changed();
        h.run_steps(2);
        screen_tab(&mut h, "Swaps", Screen::Swaps);
        shot(&mut h, "swaps");
        super::swaps_tests::show_filters(&mut h);
        shot(&mut h, "swaps-filters");
        battlestaff_in_edit_mode(&mut h);
        shot(&mut h, "swaps-edit-mode");
        tap_on(&mut h, "Done", PointerButton::Primary);
        h.run_steps(2);
        super::swaps_tests::search(&mut h, "");
        screen_tab(&mut h, "Bank", Screen::Bank);
        shot(&mut h, "bank");
        super::bank_tests::open_bank_add(&mut h, "ranarr");
        shot(&mut h, "bank-add");
        tap_on(&mut h, "Done", PointerButton::Primary);
        h.run_steps(2);
        screen_tab(&mut h, "Ground items", Screen::Ground);
        shot(&mut h, "ground");
        super::ground_tests::open_ground_add(&mut h, "ranarr");
        shot(&mut h, "ground-add");
        tap_on(&mut h, "Done", PointerButton::Primary);
        h.run_steps(2);
        super::to_settings(&mut h);
        shot(&mut h, "settings");
        h.get_by_label("Interface size").scroll_to_me();
        h.run_steps(3);
        shot(&mut h, "settings-display");
        h.get_by_label("Licences").scroll_to_me();
        h.run_steps(3);
        tap_on(&mut h, "Licences", PointerButton::Primary);
        h.run_steps(3);
        shot(&mut h, "licences");
        let mid = h.ctx.content_rect().center();
        wheel(&mut h, mid, -30000.0);
        shot(&mut h, "licences-scrolled");
    }
}

/// T23: one screen gutter on the phone. The leftmost content of Accounts, Swaps, Ground
/// and Settings (below the top bar, above the navigation: a widget, a text, or a painted
/// box such as a card or a panel) starts 12 pt from the window's edge. The bank keeps its
/// own margins (its rail is flush).
#[test]
fn screens_share_one_gutter() {
    let mut h = phone_harness("gutter", (412.0, 915.0));
    let first_x = |h: &AppHarness| -> (f32, String) {
        // Between the top bar, if shown, and the navigation. The top bar's panel keeps its
        // state once shown, so its top is told by the screen's own panel: the lowest-topped
        // BG box across the window that reaches down to the navigation.
        let nav = egui::PanelState::load(&h.ctx, egui::Id::new("nav")).unwrap().outer_rect.top();
        let width = h.ctx.content_rect().width();
        let top = h
            .output()
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                Shape::Rect(r) if r.fill == crate::ui::theme::BG && r.rect.width() >= width - 0.5 && r.rect.bottom() >= nav - 0.5 => Some(r.rect.top()),
                _ => None,
            })
            .fold(0.0, f32::max);
        let within = |r: Rect| r.top() >= top - 0.5 && r.bottom() <= nav + 0.5 && r.width() > 0.0;
        let mut found: Vec<(f32, String)> = h
            .query_all_by(|n| interactive(n.role()) || n.role() == Role::Label)
            .map(|n| (points(h, n.rect()), n.accesskit_node().label().unwrap_or_default().to_string()))
            .filter(|(r, _)| within(*r))
            .map(|(r, l)| (r.left(), l))
            .collect();
        // Painted boxes and text: a panel's or a card's edge is content too. A box from the
        // window's edge (a panel's own fill) is not.
        fn walk(s: &Shape, clip: Rect, acc: &mut Vec<(Rect, String)>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, acc)),
                Shape::Text(t) => acc.push((t.visual_bounding_rect().intersect(clip), format!("text {:?}", t.galley.text()))),
                Shape::Rect(r) => acc.push((r.visual_bounding_rect().intersect(clip), "box".into())),
                _ => {}
            }
        }
        for cs in &h.output().shapes {
            let mut acc = Vec::new();
            walk(&cs.shape, cs.clip_rect, &mut acc);
            found.extend(acc.into_iter().filter(|(r, _)| r.is_positive() && within(*r) && r.left() > 0.5).map(|(r, l)| (r.left(), l)));
        }
        found.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
    };
    let mut seen = Vec::new();
    screen_tab(&mut h, "Accounts", Screen::Accounts);
    seen.push(("Accounts", first_x(&h)));
    screen_tab(&mut h, "Swaps", Screen::Swaps);
    seen.push(("Swaps", first_x(&h)));
    screen_tab(&mut h, "Ground items", Screen::Ground);
    seen.push(("Ground", first_x(&h)));
    super::to_settings(&mut h);
    seen.push(("Settings", first_x(&h)));
    for (screen, (x, what)) in &seen {
        assert!((x - crate::ui::theme::SCREEN_GUTTER).abs() <= 0.5, "{screen}: first content {what:?} at x {x}: {seen:?}");
    }
}
