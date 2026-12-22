//! The session bar (UX step 2, "live-first"): the open account, its change count and a
//! Save with no confirm on every screen; the change sheet, the job strip and toasts.
//! Driven headless with egui_kittest on an in-memory phone layout.

use super::accounts_tests::{accounts_fs, copy_to, dismiss_failed_toasts, more, phone_on, press_last, show, SWAPS_ALT};
use std::sync::Arc;
use super::*;
use crate::session::Area;
use osrs_sync::SaveTarget;
use eframe::egui::accesskit::Role;

fn main_id() -> AccountId {
    AccountId::fixture(Place::U0)
}

/// The main account's game file `k`, as the in-memory folders name it.
fn game_file(l: &Layout, k: FileKind) -> String {
    main_id().base(l).unwrap().join(k.file_name()).to_string_lossy().replace('\\', "/")
}

fn open_main_game(h: &mut AppHarness) {
    press_label(h, "Open Test Main · Personal");
    wait_idle(h);
}

/// One edit, counted as the swaps screen counts it: the first swap line goes.
fn edit(h: &mut AppHarness) {
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_swaps(s, false, |f| {
        f.lines.remove(0);
    });
    h.run_steps(2);
}

fn modal_open(h: &AppHarness) -> bool {
    h.ctx.memory(|m| m.top_modal_layer().is_some())
}

#[test]
fn bar_shows_account_and_count() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-count", fs, l);
    open_main_game(&mut h);
    assert!(h.query_by_role_and_label(Role::Button, "Test Main · Personal").is_some(), "the account chip");
    assert!(h.query_by_label_contains("• ").is_none(), "no count without changes");
    edit(&mut h);
    assert!(h.query_by_label("• 1 change").is_some());
    edit(&mut h);
    assert!(h.query_by_label("• 2 changes").is_some());
    h.state_mut().as_mut().unwrap().ws = None;
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::Button, "No account open").is_some());
    // With nothing open, the chip goes to the accounts.
    show(&mut h, Screen::Bank);
    press_button(&mut h, "No account open");
    h.run_steps(1);
    assert_eq!(app(&h).screen, Screen::Accounts);
    assert!(!account_menu_open(&h), "no menu");
}

/// Whether the account chip's menu is open: its heading (the open session, as the chip
/// reads) and its Cancel.
fn account_menu_open(h: &AppHarness) -> bool {
    let name = app(h).ctl.open_chip(&app(h).ws).read_as();
    h.query_all_by_role_and_label(Role::Label, &name).next().is_some() && h.query_by_role_and_label(Role::Button, "Cancel").is_some()
}

/// The main account open, Bank shown, the chip's menu opened by a tap.
fn chip_menu(tag: &str) -> AppHarness {
    let (fs, l) = accounts_fs();
    let mut h = phone_on(tag, fs, l);
    open_main_game(&mut h);
    show(&mut h, Screen::Bank);
    press_button(&mut h, "Test Main · Personal");
    h.run_steps(2);
    h
}

/// The chip opens a menu under it, headed by the open account (it is no game object, so
/// not "Choose Option"; no second button of its name), then the others by name; no "All
/// accounts" (the tab does that).
#[test]
fn account_chip_opens_an_account_menu() {
    let h = chip_menu("chip-menu");
    assert_eq!(app(&h).screen, Screen::Bank, "the screen stays");
    assert!(account_menu_open(&h), "the menu is open");
    assert!(h.query_by_label("Choose Option").is_none());
    let chip = points(&h, h.get_by_role_and_label(Role::Button, "Test Main · Personal").rect());
    assert_eq!(h.query_all_by_role_and_label(Role::Button, "Test Main · Personal").count(), 1, "the open account is no button in it");
    let open = points(&h, h.get_by_role_and_label(Role::Label, "Test Main · Personal").rect());
    let others: Vec<Rect> = ["Test Alt · Work"].iter().map(|l| points(&h, h.get_by_role_and_label(Role::Button, l).rect())).collect();
    assert!(h.query_by_role_and_label(Role::Button, "All accounts").is_none(), "no All accounts entry");
    assert!(open.top() >= chip.bottom() - 1.0, "under the chip: {open:?} {chip:?}");
    assert!(open.top() < others[0].top(), "the open one first");
    for l in super::accounts_tests::four_labels() {
        if l != "Test Main · Personal" {
            assert!(h.query_by_role_and_label(Role::Button, &l).is_some(), "{l}");
        }
    }
}

/// Picking another account opens it as its card does.
#[test]
fn account_menu_switches_account() {
    let mut h = chip_menu("chip-switch");
    press_button(&mut h, "Test Alt · Work");
    wait_idle(&mut h);
    assert_eq!(app(&h).ctl.open_label(&app(&h).ws), "Test Alt · Work");
    assert!(!account_menu_open(&h), "the menu closed");
}

/// With unsaved edits, switching asks first, as a card's tap does.
#[test]
fn account_menu_switch_with_edits_asks() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("chip-switch-edits", fs, l);
    open_main_game(&mut h);
    edit(&mut h);
    show(&mut h, Screen::Bank);
    press_button(&mut h, "Test Main · Personal");
    h.run_steps(2);
    press_button(&mut h, "Test Alt · Work");
    h.run_steps(2);
    assert!(modal_open(&h), "the unsaved-edits question");
    assert!(h.query_by_role_and_label(Role::Button, "Discard and open").is_some());
    assert_eq!(app(&h).ctl.open_label(&app(&h).ws), "Test Main · Personal", "not switched yet");
}

/// Picking an account stays on the screen the user was on.
#[test]
fn account_menu_switch_keeps_the_screen() {
    for screen in [Screen::Swaps, Screen::Bank, Screen::Ground, Screen::Accounts] {
        let (fs, l) = accounts_fs();
        let mut h = phone_on("chip-keep", fs, l);
        open_main_game(&mut h);
        show(&mut h, screen);
        press_button(&mut h, "Test Main · Personal");
        h.run_steps(2);
        press_button(&mut h, "Test Alt · Work");
        wait_idle(&mut h);
        assert_eq!(app(&h).ctl.open_label(&app(&h).ws), "Test Alt · Work");
        assert_eq!(app(&h).screen, screen, "stays on {screen:?}");
    }
}

/// Bank state of the old account (the selection, the open tag, the find text) is gone.
#[test]
fn account_menu_switch_clears_bank_state() {
    let mut h = chip_menu("chip-clear");
    {
        let a = h.state_mut().as_mut().unwrap();
        a.bank.set_stale_for_test();
    }
    press_button(&mut h, "Test Alt · Work");
    wait_idle(&mut h);
    assert_eq!(app(&h).screen, Screen::Bank);
    assert_eq!(app(&h).bank.stale_for_test(), (None, 0, String::new()));
}

/// A card's tap on the Accounts screen still lands on Swaps, and a stale wish to keep the
/// screen (the menu's question was cancelled) does not leak into it.
#[test]
fn card_open_after_a_cancelled_switch_still_shows_swaps() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("chip-stale", fs, l);
    open_main_game(&mut h);
    edit(&mut h);
    show(&mut h, Screen::Bank);
    press_button(&mut h, "Test Main · Personal");
    h.run_steps(2);
    press_button(&mut h, "Test Alt · Work");
    h.run_steps(2);
    press_button(&mut h, "Cancel");
    h.run_steps(2);
    show(&mut h, Screen::Accounts);
    press_label(&mut h, "Open Test Alt · Work");
    press_button(&mut h, "Discard and open");
    wait_idle(&mut h);
    assert_eq!(app(&h).screen, Screen::Swaps);
}

/// Enter or Space on the focused chip opens the menu; Escape closes it.
#[test]
fn account_menu_by_keyboard() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("chip-keys", fs, l);
    open_main_game(&mut h);
    show(&mut h, Screen::Bank);
    for key in [egui::Key::Enter, egui::Key::Space] {
        h.get_by_role_and_label(Role::Button, "Test Main · Personal").focus();
        h.run_steps(1);
        h.key_press(key);
        h.run_steps(2);
        assert!(account_menu_open(&h), "{key:?} opens it");
        assert_eq!(app(&h).screen, Screen::Bank);
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        assert!(!account_menu_open(&h), "Escape closes it");
        assert_eq!(app(&h).screen, Screen::Bank, "Escape only closes the menu");
    }
}

/// A tap outside closes the menu.
#[test]
fn account_menu_closes_on_a_tap_outside() {
    let h = chip_menu("chip-outside");
    let r = h.ctx.content_rect();
    click(&h, egui::pos2(r.center().x, r.bottom() - 200.0), PointerButton::Primary);
    let mut h = h;
    h.run_steps(2);
    assert!(!account_menu_open(&h));
    assert_eq!(app(&h).screen, Screen::Bank);
}

#[test]
fn save_is_one_tap() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-save", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    let before = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    press_button(&mut h, "Save");
    assert!(!modal_open(&h), "no confirm");
    wait_idle(&mut h);
    assert!(!modal_open(&h), "no dialog afterwards either");
    assert_ne!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), before, "the game file is written");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "nothing left to save");
    let toast = h.query_by_label_contains("Saved to the game · backup ").expect("the toast");
    let text = toast.value().unwrap_or_default();
    let today = chrono::Local::now().format("Saved to the game · backup %-d %b ").to_string();
    let hhmm = text.strip_prefix(&today).unwrap_or_else(|| panic!("today's: {text:?}"));
    assert!(hhmm.len() == 5 && hhmm.as_bytes()[2] == b':', "{text:?}");
    assert!(h.query_by_role_and_label(Role::Button, "Restore\u{2026}").is_some(), "with Restore");
    // An Ok toast fades after about 4 s.
    h.run_steps(50);
    assert!(h.query_by_label_contains("Saved to the game").is_none(), "gone after 5 s");
}

#[test]
fn save_disabled_reason() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-save-reason", fs, l);
    open_main_game(&mut h);
    assert!(!button_enabled(&h, "Save"), "nothing to save");
    assert_eq!(app(&h).ctl.save_blocker(&app(&h).ws).as_deref(), Some("Nothing to save"));
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_swaps(s, false, |f| {
        f.lines[0].options[0] = "a,b".into();
    });
    h.run_steps(2);
    assert!(!button_enabled(&h, "Save"), "can't be written");
    press_button(&mut h, "• 1 change");
    h.run_steps(2);
    assert!(sheet_line(&h, "Swaps: 1 change (").is_some(), "the changes per area");
    assert!(h.query_by_label_contains("Can't save: ").is_some(), "the sheet says why");
    let sheet_save = h.query_all_by_role_and_label(Role::Button, "Save").last().unwrap();
    assert!(sheet_save.accesskit_node().is_disabled(), "the sheet's Save is off too");
    let why = app(&h).ctl.save_blocker(&app(&h).ws).unwrap();
    assert_eq!(
        why,
        "Can't save: a name or option has a comma or line break: \"a,b\" (in Swaps)",
        "names the text and where"
    );
}

#[test]
fn game_running_toast_stays_with_retry() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-save-running", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    let before = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    fs.set_running(true);
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), before, "not written");
    assert!(h.query_by_label("Not saved: the game is running").is_some(), "the toast");
    assert!(h.query_by_role_and_label(Role::Button, crate::controller::FORCE_CLOSE).is_some());
    h.run_steps(100);
    assert!(h.query_by_label("Not saved: the game is running").is_some(), "still there after 10 s");
    fs.set_running(false);
    press_button(&mut h, "Retry");
    wait_idle(&mut h);
    assert_ne!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), before, "written on Retry");
    assert!(h.query_by_label("Not saved: the game is running").is_none(), "the toast went");
}

/// Save while the game runs is refused before the disk check: nothing is merged or
/// asked about, and the session is as it was.
#[test]
fn save_refuses_before_merging_while_the_game_runs() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-save-running-first", fs.clone(), l.clone());
    open_main_game(&mut h);
    let w = h.state_mut().as_mut().unwrap().ws.as_mut().unwrap();
    crate::test_support::edit_swaps(&mut w.session, false, |f| f.upsert(osrs_formats::SwapLine::from_csv("Zz new,Drop,Use")));
    let revision = app(&h).ws.as_ref().unwrap().session.revision();
    // The game changed the same line otherwise: a merge would clash, and ask.
    let path = game_file(&l, FileKind::EntrySwaps);
    let mut game = osrs_formats::SwapFile::parse(&fs.get(&path).unwrap()).unwrap();
    game.upsert(osrs_formats::SwapLine::from_csv("Zz new,Take"));
    fs.put(&path, &game.to_bytes().unwrap());
    fs.set_running(true);
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(!modal_open(&h), "nothing asked");
    assert!(h.query_by_label_contains("since you opened it").is_none(), "no conflict dialog");
    assert!(app(&h).ctl.run_title_for_test(0).starts_with("Save to "), "{}", app(&h).ctl.run_title_for_test(0));
    assert_eq!(app(&h).ctl.run_lines_for_test(0), ["Refused: The game is running; close it first"]);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.revision(), revision, "nothing merged into it");
}

/// A quiet check on coming back that reads another file again keeps the undo steps of
/// the file edited: Undo still takes the edit back.
#[test]
fn a_disk_check_keeps_undo() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-check-keeps-undo", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    let prefs = game_file(&l, FileKind::Preferences2);
    let mut played = osrs_formats::Prefs::parse(&fs.get(&prefs).unwrap()).unwrap();
    played.hidden_ground_items_mut().push("Played item".into());
    fs.put(&prefs, &played.to_bytes().unwrap());
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.check_disk(&mut a.ws, false);
    wait_idle(&mut h);
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    assert!(s.prefs().ok().unwrap().hidden_ground_items().iter().any(|n| n == "Played item"), "reloaded");
    assert_eq!(s.undo(), Some(FileKind::EntrySwaps), "the edit can still be undone");
    assert_eq!(s.changes(), 0, "undone");
}

/// The strip shows on every screen and in every mode of one, on the phone, in landscape
/// (the action in the top bar) and on the desktop (the bank's inspector, no action bar).
#[test]
fn job_strip_on_every_screen() {
    let mut h = harness("bar-job-strip", vec2(412.0, 915.0));
    wait_idle(&mut h);
    let held = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    for size in [(412.0, 915.0), (915.0, 412.0), (1280.0, 800.0)] {
        h.set_size(vec2(size.0, size.1));
        for screen in [Screen::Swaps, Screen::Bank, Screen::Ground, Screen::Accounts, Screen::Settings] {
            h.state_mut().as_mut().unwrap().screen = screen;
            h.run_steps(2);
            assert!(h.query_by_label("Holding…").is_some(), "{size:?} {screen:?}: the strip");
        }
        // Swaps with the New swap form open: its action bar is gone.
        h.state_mut().as_mut().unwrap().screen = Screen::Swaps;
        h.state_mut().as_mut().unwrap().swaps_view.open_new_swap_for_test();
        h.run_steps(2);
        assert!(h.query_by_label("+ New swap\u{2026}").is_none(), "{size:?}: the form is open");
        assert!(h.query_by_label("Holding…").is_some(), "{size:?} Swaps, New swap open: the strip");
        h.state_mut().as_mut().unwrap().swaps_view.reset();
    }
    drop(held);
    wait_idle(&mut h);
    assert!(h.query_by_label("Holding…").is_none(), "gone when the job ends");
}

/// The rect of the button named `label` (points).
fn button_rect(h: &AppHarness, label: &str) -> Rect {
    points(h, h.get_by_role_and_label(Role::Button, label).rect())
}

/// The strip sits directly above the action bar, or above the navigation on a screen
/// without one.
#[test]
fn job_strip_sits_above_the_action_bar() {
    let mut h = harness("bar-job-strip-place", vec2(412.0, 915.0));
    wait_idle(&mut h);
    let _held = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    h.state_mut().as_mut().unwrap().screen = Screen::Bank;
    h.run_steps(2);
    let strip = points(&h, h.get_by_label("Holding…").rect());
    let add = button_rect(&h, "+ Add items\u{2026}");
    assert!(strip.bottom() <= add.top(), "on Bank the strip {strip:?} is above the action bar's {add:?}");
    assert!(add.top() - strip.bottom() < 3.0 * crate::ui::theme::SPACE_S, "directly above: {strip:?} {add:?}");
    h.state_mut().as_mut().unwrap().screen = Screen::Accounts;
    h.run_steps(2);
    let strip = points(&h, h.get_by_label("Holding…").rect());
    let nav = button_rect(&h, "Accounts");
    assert!(strip.bottom() <= nav.top(), "on Accounts the strip {strip:?} is above the navigation {nav:?}");
    assert!(nav.top() - strip.bottom() < 3.0 * crate::ui::theme::SPACE_S, "directly above: {strip:?} {nav:?}");
}

/// A toast sits a small gap above the action bar (and so above the navigation).
#[test]
fn toasts_sit_above_the_bottom_chrome() {
    let mut h = harness("bar-toast-place", vec2(412.0, 915.0));
    wait_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.screen = Screen::Bank;
    a.toasts.push(Toast::new("Saved".into(), ToastKind::Ok, Vec::new()));
    h.run_steps(2);
    let toast = h.ctx.memory(|m| m.area_rect(app(&h).toasts.area_ids_for_test()[0])).expect("the toast is shown");
    let add = button_rect(&h, "+ Add items\u{2026}");
    let gap = crate::ui::theme::SPACE_S;
    assert!(toast.bottom() <= add.top() - gap, "the toast {toast:?} clear of the action bar's {add:?}");
    assert!(toast.bottom() >= add.top() - 4.0 * gap, "and just above it: {toast:?} {add:?}");
}

/// A tag rename as the Bank screen makes it: the first tag is called `name`.
fn edit_bank(h: &mut AppHarness, name: &str) {
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, Area::BankTags, |p| {
        let mut tags = osrs_formats::read_tags(p).unwrap();
        tags[0].name = name.into();
        osrs_formats::write_tags(p, &tags).unwrap();
    });
    h.run_steps(2);
}

/// The change sheet's line (a link) whose text starts with `start`.
fn sheet_line(h: &AppHarness, start: &str) -> Option<String> {
    h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with(start))).next().and_then(|n| n.accesskit_node().label())
}

/// ACC-M4: one line per area naming what changed, each a link to its screen; a tap
/// there closes the sheet. Shift-click swaps go to the Swaps screen's Shift-click file.
#[test]
fn sheet_lists_areas_and_links_to_them() {
    let mut h = harness("bar-sheet-areas", vec2(412.0, 915.0));
    wait_idle(&mut h);
    show(&mut h, Screen::Accounts);
    let removed = app(&h).ws.as_ref().unwrap().session.swaps().ok().unwrap().lines[0].name.clone();
    edit(&mut h);
    edit_bank(&mut h, "farming");
    press_button(&mut h, "• 2 changes");
    h.run_steps(2);
    assert!(h.query_by_label("2 unsaved changes").is_some(), "the sheet's title");
    let bank = sheet_line(&h, "Bank tags: 1 change (").expect("the bank tags line");
    assert!(bank.contains("farming"), "names the tag: {bank}");
    assert_eq!(sheet_line(&h, "Swaps: ").as_deref(), Some(format!("Swaps: 1 change ({removed})").as_str()));
    press_button(&mut h, &format!("Swaps: 1 change ({removed})"));
    h.run_steps(2);
    assert!(h.query_by_label("2 unsaved changes").is_none(), "the sheet closed");
    assert_eq!(app(&h).screen, Screen::Swaps);
    assert!(!app(&h).swaps_view.alt_for_test(), "the Swaps file");
    press_button(&mut h, "• 2 changes");
    h.run_steps(2);
    press_button(&mut h, &bank);
    h.run_steps(2);
    assert_eq!(app(&h).screen, Screen::Bank);
    // Shift-click swaps: the Swaps screen, on its Shift-click file.
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_swaps(s, true, |f| {
        f.lines.remove(0);
    });
    h.run_steps(2);
    press_button(&mut h, "• 3 changes");
    h.run_steps(2);
    let alt = sheet_line(&h, "Shift-click swaps: 1 change (").expect("the shift-click line");
    press_button(&mut h, &alt);
    h.run_steps(2);
    assert_eq!(app(&h).screen, Screen::Swaps);
    assert!(app(&h).swaps_view.alt_for_test(), "the Shift-click file");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 3, "nothing dropped");
}

/// The sheet's Save saves, as the bar's does, and closes the sheet.
#[test]
fn sheet_save_saves() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-sheet-save", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    let before = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    press_button(&mut h, "• 1 change");
    h.run_steps(2);
    press_last(&mut h, "Save");
    wait_idle(&mut h);
    assert!(dirty(&h).is_empty(), "saved");
    assert_ne!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), before, "written to the game");
    assert!(h.query_by_label("1 unsaved change").is_none(), "the sheet closed");
}

/// ACC-M6: the sheet is the confirmation: its Discard drops the changes at once, with no
/// second dialog naming files.
#[test]
fn sheet_discard_needs_no_second_confirm() {
    let mut h = harness("bar-sheet-discard", vec2(412.0, 915.0));
    wait_idle(&mut h);
    edit(&mut h);
    press_button(&mut h, "• 1 change");
    h.run_steps(2);
    press_last(&mut h, "Discard");
    h.run_steps(2);
    assert!(h.query_by_label_contains("Discard unsaved changes").is_none(), "no second confirm");
    wait_idle(&mut h);
    assert!(dirty(&h).is_empty(), "discarded");
    assert!(!modal_open(&h), "nothing left open");
}

/// The sheet's Save sits beside Discard at the right of its button row, Save last (at
/// the edge), Cancel before them; nothing is the default.
#[test]
fn change_sheet_save_beside_discard() {
    let mut h = harness("bar-sheet-row", vec2(412.0, 915.0));
    wait_idle(&mut h);
    edit(&mut h);
    press_button(&mut h, "• 1 change");
    h.run_steps(2);
    let rect = |h: &AppHarness, l: &str| h.query_all_by_role_and_label(Role::Button, l).last().expect(l).rect();
    let (cancel, discard, save) = (rect(&h, "Cancel"), rect(&h, "Discard"), rect(&h, "Save"));
    assert!((discard.center().y - save.center().y).abs() < 1.0 && (cancel.center().y - save.center().y).abs() < 1.0, "one row: {cancel:?} {discard:?} {save:?}");
    assert!(cancel.right() < discard.left() && discard.right() < save.left(), "Cancel, Discard, Save");
    let line = rect(&h, &sheet_line(&h, "Swaps: 1 change").expect("the line"));
    assert!((save.right() - line.right()).abs() < 2.0, "at the right edge: {save:?} {line:?}");
    for l in ["Cancel", "Discard", "Save"] {
        assert!(!h.query_all_by_role_and_label(Role::Button, l).last().unwrap().accesskit_node().is_focused(), "{l} is not the default");
    }
}

/// On a 360 pt phone with the phone's touch size, the change sheet's buttons all show
/// whole (they may wrap onto two rows): inside the screen, apart, and at least touch
/// height; so does its line.
#[test]
fn change_sheet_buttons_fit_360() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = harness("bar-sheet-360", vec2(360.0, 800.0));
    wait_idle(&mut h);
    edit(&mut h);
    press_button(&mut h, "• 1 change");
    h.run_steps(2);
    let line = sheet_line(&h, "Swaps: 1 change").expect("the line");
    let rect = |h: &AppHarness, l: &str| points(h, h.query_all_by_role_and_label(Role::Button, l).last().expect(l).rect());
    let rects: Vec<(&str, Rect)> = ["Cancel", "Discard", "Save", line.as_str()].into_iter().map(|l| (l, rect(&h, l))).collect();
    for (l, r) in &rects {
        assert!(r.left() >= 0.0 && r.right() <= 360.0, "{l} inside the screen: {r:?}");
        assert!(r.top() >= 0.0 && r.bottom() <= 800.0, "{l} inside the screen: {r:?}");
        assert!(r.height() >= crate::ui::theme::TOUCH - 0.5, "{l} touch height: {r:?}");
    }
    for (i, (a, ra)) in rects.iter().enumerate() {
        for (b, rb) in &rects[i + 1..] {
            assert!(!ra.shrink(0.5).intersects(rb.shrink(0.5)), "{a} and {b} apart: {ra:?} {rb:?}");
        }
    }
}

// ---- Restore straight to the game (UX step 2, task 4) ---------------------------------

/// Edits and saves the open game folder, waiting out the save.
fn edit_and_save(h: &mut AppHarness) {
    edit(h);
    press_button(h, "Save");
    wait_idle(h);
}

/// The Restore buttons of the Backups list, newest first.
fn restore_rows(h: &AppHarness) -> Vec<String> {
    h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Restore from "))).filter_map(|n| n.accesskit_node().label()).collect()
}

/// Two saves in different seconds (so each has its own backup time), then the Backups list.
fn two_saves_then_backups(tag: &str) -> (AppHarness, Arc<MemFs>, Layout, Vec<u8>) {
    let (fs, l) = accounts_fs();
    // No copies yet: the first save makes the copy of the kind it writes, and nothing else.
    let mut h = phone_on(tag, fs.clone(), l.clone());
    open_main_game(&mut h);
    let original = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    edit_and_save(&mut h);
    app(&h).ctl.next_second_for_test();
    edit_and_save(&mut h);
    // The saves' toasts (with their own Restore buttons) fade.
    h.run_steps(50);
    more(&mut h, "Test Main · Personal", "Backups\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    (h, fs, l, original)
}

#[test]
fn restore_puts_backup_into_the_game() {
    let (mut h, fs, l, original) = two_saves_then_backups("bar-restore");
    let rows = restore_rows(&h);
    assert_eq!(rows.len(), 2, "one row per save, the copies' sets hidden: {rows:?}");
    assert!(rows.iter().all(|r| !r.contains('(')), "round 1 only: {rows:?}");
    assert_ne!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), original);
    // The oldest is the first save's: the file as it was before.
    press_label(&mut h, rows.last().unwrap());
    h.run_steps(3);
    let title = h.query_by_label_contains("Restore Test Main · Personal's files from ").expect("the confirm").value().unwrap();
    assert!(title.ends_with(" to the game?"), "{title}");
    assert!(h.query_by_label("The game's current files are backed up first.").is_some());
    assert!(h.query_by_label_contains("Nothing is written to the game").is_none(), "no copy wording");
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), original, "the game file is the first save's backup");
    let time = rows.last().unwrap().strip_prefix("Restore from ").and_then(|t| t.strip_suffix('…')).unwrap();
    assert!(h.query_by_label(&format!("Restored Test Main · Personal from {time}")).is_some(), "the toast");
    let w = app(&h).ws.as_ref().unwrap();
    assert_eq!(w.session.changes(), 0);
    assert_eq!(w.session.original(FileKind::EntrySwaps), Some(original.as_slice()), "the open game folder was read again");
}

#[test]
fn restore_asks_when_open_account_has_edits() {
    let (mut h, fs, l, _) = two_saves_then_backups("bar-restore-edits");
    press_last(&mut h, "Close");
    h.run_steps(2);
    edit(&mut h);
    more(&mut h, "Test Main · Personal", "Backups\u{2026}");
    wait_idle(&mut h);
    let rows = restore_rows(&h);
    press_label(&mut h, rows.last().unwrap());
    h.run_steps(3);
    assert!(h.query_by_role_and_label(Role::Button, "Save first").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Discard and restore").is_some());
    // Cancel changes nothing.
    let game = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    press_last(&mut h, "Cancel");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), game);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 1, "the edit is kept");
    // Discard and restore drops the edit and restores.
    more(&mut h, "Test Main · Personal", "Backups\u{2026}");
    wait_idle(&mut h);
    let oldest = restore_rows(&h).pop().unwrap();
    press_label(&mut h, &oldest);
    h.run_steps(3);
    press_last(&mut h, "Discard and restore");
    wait_idle(&mut h);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "the edit is gone");
    assert!(h.query_by_label_contains("Restored Test Main · Personal from ").is_some());
}

/// Hides a ground item in the open session (an unsaved preferences2.dat edit).
fn edit_prefs_unsaved(h: &mut AppHarness) {
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Unsaved test".into()));
    h.run_steps(2);
}

/// Unticks preferences2.dat in the restore dialog, as a tap does.
fn untick_prefs(h: &mut AppHarness) {
    let n = h.query_all_by_role(Role::CheckBox).find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("preferences2.dat ("))).expect("its tick");
    let at = points(h, n.rect()).center();
    click(h, at, egui::PointerButton::Primary);
    h.run_steps(2);
}

fn hides_unsaved_test(h: &AppHarness) -> bool {
    app(h).ws.as_ref().unwrap().session.prefs().ok().unwrap().hidden_ground_items().iter().any(|n| n == "Unsaved test")
}

/// R3-UI-6 / EC-2: the restore asks about unsaved edits only when a ticked file has
/// them, and "Discard and restore" drops only the ticked files' edits: unsaved edits
/// of a file the restore doesn't touch stay.
#[test]
fn restore_asks_and_discards_by_the_ticked_files_only() {
    let (mut h, fs, l, original) = two_saves_then_backups("bar-restore-ticks");
    press_last(&mut h, "Close");
    h.run_steps(2);
    edit_prefs_unsaved(&mut h);
    let open_oldest = |h: &mut AppHarness| {
        more(h, "Test Main · Personal", "Backups\u{2026}");
        wait_idle(h);
        let oldest = restore_rows(h).pop().unwrap();
        press_label(h, &oldest);
        h.run_steps(3);
    };
    open_oldest(&mut h);
    assert!(h.query_by_role_and_label(Role::Button, "Discard and restore").is_some(), "all ticked: preferences2.dat has edits");
    untick_prefs(&mut h);
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::Button, "Discard and restore").is_none(), "unticked: nothing to ask");
    assert!(h.query_by_label_contains("has unsaved changes").is_none(), "nor said");
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), original, "restored");
    assert!(hides_unsaved_test(&h), "the untouched file's edit stays");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.dirty(), vec![FileKind::Preferences2]);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.original(FileKind::EntrySwaps), Some(original.as_slice()), "the restored file read again");
    // Edits in both; only the swaps ticked: asked, and Discard keeps the bank edit.
    edit(&mut h);
    // Both edits drafted (as the periodic write or a pause does).
    assert!(app(&h).drafts.flush(), "drafted");
    open_oldest(&mut h);
    untick_prefs(&mut h);
    h.run_steps(2);
    assert!(h.query_by_label_contains("has unsaved changes").is_some(), "the swaps have edits");
    press_last(&mut h, "Discard and restore");
    wait_idle(&mut h);
    assert!(hides_unsaved_test(&h), "the bank edit stays");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.dirty(), vec![FileKind::Preferences2], "only the swaps' edit is gone");
    // The draft follows at once: the discarded swaps edit is not offered after a crash.
    let file = crate::drafts::dir_for(&app(&h).cache_dir).join(crate::drafts::file_name_of(&app(&h).ws.as_ref().unwrap().session.source));
    let d = crate::drafts::Draft::parse(&std::fs::read(&file).expect("a draft")).unwrap();
    assert_eq!(d.files.iter().map(|f| f.kind).collect::<Vec<_>>(), vec![FileKind::Preferences2], "only the kept edits drafted");
}

#[test]
fn save_first_saves_then_restores() {
    let (mut h, fs, l, original) = two_saves_then_backups("bar-restore-save-first");
    press_last(&mut h, "Close");
    h.run_steps(2);
    edit(&mut h);
    more(&mut h, "Test Main · Personal", "Backups\u{2026}");
    wait_idle(&mut h);
    let oldest = restore_rows(&h).pop().unwrap();
    press_label(&mut h, &oldest);
    h.run_steps(3);
    press_last(&mut h, "Save first");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), original, "restored after the save");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0);
    assert!(h.query_by_label_contains("Restored Test Main · Personal from ").is_some());
}

#[test]
fn toast_restore_opens_the_confirm() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-toast-restore", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit_and_save(&mut h);
    let saved = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    press_button(&mut h, "Restore\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(h.query_by_label_contains("Restore Test Main").is_some(), "the confirm");
    assert!(h.query_by_role_and_label(Role::Button, "Restore").is_some());
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), saved, "asked, not done");
}

/// A first save of a live account (no copies made before) writes swaps only; the game then
/// changes its settings file. The save toast's Restore puts back the swaps file and nothing
/// else: the game's settings file is never reverted, and the restore goes through.
#[test]
fn toast_restore_writes_only_the_saved_kinds() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-toast-restore-kinds", fs.clone(), l.clone());
    open_main_game(&mut h);
    let original = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    let alt = fs.get(&game_file(&l, FileKind::EntrySwapsAlt)).unwrap();
    edit_and_save(&mut h);
    assert_ne!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), original);
    // Played since: the game wrote its settings file.
    let prefs = game_file(&l, FileKind::Preferences2);
    let mut played = osrs_formats::Prefs::parse(&fs.get(&prefs).unwrap()).unwrap();
    played.hidden_ground_items_mut().push("Played item".into());
    let played = played.to_bytes().unwrap();
    fs.put(&prefs, &played);
    press_button(&mut h, "Restore\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    // It offers the file the save wrote, and sends its whole snapshot along, so the prune
    // after the restore keeps every file of it.
    let d = app(&h).ctl.prompts.restore.as_ref().unwrap();
    assert_eq!(d.set.files.iter().map(|f| f.0).collect::<Vec<_>>(), [FileKind::EntrySwaps]);
    assert_eq!(d.whole.files.len(), 3, "the save's whole snapshot");
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), original, "the save's backup is back");
    assert_eq!(fs.get(&prefs).unwrap(), played, "the game's settings file is not reverted");
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwapsAlt)).unwrap(), alt);
    assert!(h.query_by_label_contains("Restored Test Main · Personal from ").is_some(), "the toast says it went through");
}

#[test]
fn toast_restore_of_a_pruned_backup_says_so() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-toast-pruned", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit_and_save(&mut h);
    for p in fs.paths().into_iter().filter(|p| p.contains("osrs_backups")) {
        fs.remove(&p);
    }
    press_button(&mut h, "Restore\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(h.query_by_label("That backup is no longer kept").is_some());
    assert!(h.query_by_label_contains("Restore Test Main").is_none(), "no confirm");
}

/// A save toast's Restore whose backup listing fails says it couldn't read the backups,
/// never that the backup is no longer kept.
#[test]
fn restore_toast_after_a_failed_listing_says_could_not_read() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-toast-unreadable", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit_and_save(&mut h);
    fs.fail_reads_under(&l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/"));
    press_button(&mut h, "Restore\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(h.query_by_label_contains("no longer kept").is_none(), "not said to be gone");
    assert!(h.query_by_label_contains("Could not read the backups").is_some(), "said why");
    assert!(h.query_by_label_contains("Restore Test Main").is_none(), "no confirm");
}

#[test]
fn restore_refused_while_running() {
    let (mut h, fs, l, _) = two_saves_then_backups("bar-restore-running");
    let before = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    fs.set_running(true);
    let oldest = restore_rows(&h).pop().unwrap();
    press_label(&mut h, &oldest);
    h.run_steps(3);
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), before, "nothing written");
    assert!(h.query_by_label("Not restored: the game is running").is_some(), "the toast");
    assert!(h.query_by_role_and_label(Role::Button, crate::controller::FORCE_CLOSE).is_some());
}

/// While a dialog is open the toasts are hidden (so none takes a tap meant for it); they
/// come back when it closes. The toast here arrives after the dialog (a save finishing
/// under it).
#[test]
fn toasts_hidden_under_a_dialog() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-toast-modal", fs, l);
    open_main_game(&mut h);
    edit(&mut h);
    {
        let a = h.state_mut().as_mut().unwrap();
        let ws = a.ws.clone();
        let (source, layout) = (ws.as_ref().unwrap().session.source.clone(), ws.as_ref().unwrap().layout.clone());
        a.ctl.save_for_test(&ws);
        // The save is still running: the confirm asks about the edits it was started with.
        a.ctl.request_open(&ws, source, layout);
    }
    wait_idle(&mut h);
    assert!(modal_open(&h) && h.query_by_label_contains("has unsaved changes").is_some(), "the dialog is open");
    assert!(h.query_by_label_contains("Saved to the game").is_none(), "the save's toast is hidden");
    assert!(h.query_by_role_and_label(Role::Button, "Restore\u{2026}").is_none(), "with its button");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!modal_open(&h), "closed");
    assert!(h.query_by_label_contains("Saved to the game").is_some(), "the toast is back");
    assert!(h.query_by_role_and_label(Role::Button, "Restore\u{2026}").is_some(), "with its button");
}

/// The next operation gets a second of its own (its backups a new name), without waiting.
fn wait_a_second(h: &AppHarness) {
    app(h).ctl.next_second_for_test();
}

/// Opens the main account's Backups list and returns its rows' times, newest first.
fn backup_times(h: &mut AppHarness) -> Vec<String> {
    more(h, "Test Main · Personal", "Backups\u{2026}");
    wait_idle(h);
    h.run_steps(2);
    restore_rows(h).iter().map(|r| r.strip_prefix("Restore from ").and_then(|t| t.strip_suffix('…')).unwrap().to_owned()).collect()
}

/// Restores the row `time` of the open Backups list, and waits out the toast.
fn restore_time(h: &mut AppHarness, time: &str) {
    press_label(h, &format!("Restore from {time}…"));
    h.run_steps(3);
    press_last(h, "Restore");
    wait_idle(h);
    h.run_steps(50);
}

/// Real operations, then the list: a copy backs up nothing of its source (its copy in
/// `current/` is never backed up), a save backs up the game's file (one row), a restore
/// the game's files as they were (one more row), and restoring that row undoes it.
#[test]
fn backups_list_has_one_row_per_distinct_state() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-rows", fs.clone(), l.clone());
    let game = game_file(&l, FileKind::EntrySwaps);
    let original = fs.get(&game).unwrap();
    // Copying from Test Main makes its copy first.
    copy_to(&mut h, "Test Main · Personal", &["Test Alt · Work"]);
    wait_a_second(&h);
    // The game changes outside the app; the next copy refreshes the copy, backing up
    // nothing of Test Main.
    fs.put(&game, SWAPS_ALT);
    copy_to(&mut h, "Test Main · Personal", &["Test Alt · Work"]);
    wait_a_second(&h);
    // A save backs up the game's file.
    open_main_game(&mut h);
    edit_and_save(&mut h);
    let edited = fs.get(&game).unwrap();
    assert_ne!(edited, SWAPS_ALT);
    h.run_steps(50);
    let times = backup_times(&mut h);
    assert_eq!(times.len(), 1, "the save's: {times:?}");
    assert!(!times.iter().any(|t| t.contains('(')), "no round marks: {times:?}");
    // It holds what the game had before the save.
    wait_a_second(&h);
    restore_time(&mut h, &times[0]);
    assert_eq!(fs.get(&game).unwrap(), SWAPS_ALT, "the save's backup is in the game");
    assert_ne!(SWAPS_ALT, original.as_slice());
    wait_a_second(&h);
    // The restore backed up the game as it was: one more row.
    let times = backup_times(&mut h);
    assert_eq!(times.len(), 2, "the restore adds one row: {times:?}");
    // ...and restoring it undoes the restore.
    wait_a_second(&h);
    press_label(&mut h, &format!("Restore from {}…", times[0]));
    h.run_steps(3);
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game).unwrap(), edited, "back to the state before the restore");
}

/// A "Save first" whose save fails restores nothing, and nothing is left over for the next
/// ordinary Save.
#[test]
fn failed_save_first_leaves_no_restore_behind() {
    let (mut h, fs, l, original) = two_saves_then_backups("bar-save-first-fails");
    let game = game_file(&l, FileKind::EntrySwaps);
    press_last(&mut h, "Close");
    h.run_steps(2);
    edit(&mut h);
    more(&mut h, "Test Main · Personal", "Backups\u{2026}");
    wait_idle(&mut h);
    let oldest = restore_rows(&h).pop().unwrap();
    press_label(&mut h, &oldest);
    h.run_steps(3);
    fs.set_running(true);
    press_last(&mut h, "Save first");
    wait_idle(&mut h);
    assert!(h.query_by_label("Not saved: the game is running").is_some());
    assert_ne!(fs.get(&game).unwrap(), original, "not restored");
    fs.set_running(false);
    h.run_steps(50);
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label_contains("Restored Test Main").is_none(), "no restore after the ordinary save");
    assert_ne!(fs.get(&game).unwrap(), original);
    assert!(h.query_by_label_contains("Saved to the game").is_some());
}

// ---- Game files that change while an account is open (Task 7) -------------------------

/// The game writes preferences2.dat (as it does while it runs): one more hidden ground
/// item, `what`. Returns the new bytes.
fn game_writes_prefs(fs: &MemFs, l: &Layout, what: &str) -> Vec<u8> {
    let path = game_file(l, FileKind::Preferences2);
    let mut p = osrs_formats::Prefs::parse(&fs.get(&path).unwrap()).unwrap();
    p.hidden_ground_items_mut().push(what.into());
    let bytes = p.to_bytes().unwrap();
    fs.put(&path, &bytes);
    bytes
}

/// The game renames the first tag to `name` (as `rename_first_tag` does too: a clash)
/// and hides "Hidden by the game".
fn game_writes_tag(fs: &MemFs, l: &Layout, name: &str) -> Vec<u8> {
    let path = game_file(l, FileKind::Preferences2);
    let mut p = osrs_formats::Prefs::parse(&fs.get(&path).unwrap()).unwrap();
    let mut tags = osrs_formats::read_tags(&p).unwrap();
    tags[0].name = name.into();
    osrs_formats::write_tags(&mut p, &tags).unwrap();
    p.hidden_ground_items_mut().push("Hidden by the game".into());
    let bytes = p.to_bytes().unwrap();
    fs.put(&path, &bytes);
    bytes
}

/// A bank tags edit that clashes with `game_writes_tag`: the first tag renamed.
fn rename_first_tag(h: &mut AppHarness, name: &str) {
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    let mut tags = crate::bank_state::BankState::from_prefs(s.prefs().ok().unwrap()).unwrap();
    tags.tags[0].name = name.into();
    crate::test_support::edit_prefs(s, Area::BankTags, |p| tags.apply(p).unwrap());
    h.run_steps(2);
}

/// One bank tags edit, as the bank screen makes it: a new tag.
fn edit_bank_tags(h: &mut AppHarness, name: &str) {
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    let mut tags = crate::bank_state::BankState::from_prefs(s.prefs().ok().unwrap()).unwrap();
    tags.add_tag(name.into(), 995).unwrap();
    crate::test_support::edit_prefs(s, Area::BankTags, |p| tags.apply(p).unwrap());
    h.run_steps(2);
}

/// The app goes to the background and comes back (the window loses focus, then gets it).
fn leave_and_come_back(h: &mut AppHarness) {
    leave(h);
    come_back_with(h, Vec::new());
    wait_idle(h);
}

/// The app goes to the background (the window loses focus).
fn leave(h: &mut AppHarness) {
    h.input_mut().focused = false;
    h.event(egui::Event::WindowFocused(false));
    h.run_steps(2);
}

/// The app comes back in a frame that also has `events` (a tap's release, a key): they
/// meet the frame the disk check starts in.
fn come_back_with(h: &mut AppHarness, events: Vec<egui::Event>) {
    let input = h.input_mut();
    input.focused = true;
    input.events.push(egui::Event::WindowFocused(true));
    input.events.extend(events);
    h.run_steps(1);
}

/// Coming back reads the game's files quietly: Save stays ready and no strip shows; the
/// quiet read still reads an unedited file again.
#[test]
fn coming_back_keeps_save_ready() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-focus-quiet", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    let theirs = game_writes_prefs(&fs, &l, "From the game");
    leave(&mut h);
    come_back_with(&mut h, Vec::new());
    assert!(button_enabled(&h, "Save"), "Save ready on the frame focus returns");
    assert!(h.query_by_label("Checking the game's files…").is_none(), "no job strip");
    wait_idle(&mut h);
    assert_eq!(open_prefs(&h).as_ref(), Some(&theirs), "read again from the game");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.dirty(), vec![FileKind::EntrySwaps], "the swaps edit is kept");
    assert!(h.query_by_label("Reloaded bank tags and ground items: the game changed them").is_some(), "the toast");
}

/// Save on the very frame the app comes back saves once (its own check; the quiet read
/// is dropped): with an unedited file changed by the game, one "Reloaded" toast, from
/// Save's check.
#[test]
fn save_right_after_coming_back_saves_once() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-focus-save", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    let mine = app(&h).ws.as_ref().unwrap().session.encode().unwrap();
    let swaps = mine.iter().find(|(k, _)| *k == FileKind::EntrySwaps).map(|(_, b)| b.clone()).expect("the swaps edit");
    let theirs = game_writes_prefs(&fs, &l, "From the game");
    let sets = osrs_sync::list_backups(fs.as_ref(), &l, &main_id()).len();
    // The tap's press before; its release (the click) in the frame focus returns.
    let at = button_rect(&h, "Save").center();
    let press = |pressed| egui::Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    leave(&mut h);
    h.event(egui::Event::PointerMoved(at));
    h.event(press(true));
    h.run_steps(1);
    come_back_with(&mut h, vec![press(false)]);
    assert!(app(&h).ctl.busy(), "Save's check runs");
    assert!(!app(&h).ctl.quiet_for_test(), "the quiet read is dropped");
    wait_idle(&mut h);
    assert!(!modal_open(&h), "nothing asked");
    assert_eq!(osrs_sync::list_backups(fs.as_ref(), &l, &main_id()).len(), sets + 1, "one backup set");
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), swaps, "the game file holds the edit");
    assert_eq!(open_prefs(&h).as_ref(), Some(&theirs), "read again from the game");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0);
    let reloaded = app(&h).toasts.texts_for_test().into_iter().filter(|t| t.starts_with("Reloaded")).count();
    assert_eq!(reloaded, 1, "one Reloaded toast: {:?}", app(&h).toasts.texts_for_test());
}

/// A test's job, set over a running quiet read, drops it as a started one does.
#[test]
fn a_test_job_drops_the_quiet_read() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-focus-test-job", fs, l);
    open_main_game(&mut h);
    leave(&mut h);
    come_back_with(&mut h, Vec::new());
    assert!(app(&h).ctl.quiet_for_test(), "the quiet read runs");
    let held = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    assert!(!app(&h).ctl.quiet_for_test(), "dropped");
    drop(held);
    wait_idle(&mut h);
}

/// Back works while the quiet read runs: on Swaps it goes to Accounts.
#[test]
fn back_works_during_a_quiet_check() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-focus-back", fs, l);
    open_main_game(&mut h);
    h.state_mut().as_mut().unwrap().screen = Screen::Swaps;
    h.run_steps(2);
    let key = |pressed| egui::Event::Key { key: egui::Key::BrowserBack, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
    leave(&mut h);
    come_back_with(&mut h, vec![key(true), key(false)]);
    assert_eq!(app(&h).screen, Screen::Accounts);
    wait_idle(&mut h);
}

/// A failed toast's Retry stays put, frame after frame, while the older Ok toast above
/// it runs out (one Area per toast, each placed by the newer ones' own heights).
#[test]
fn toast_buttons_hold_still_when_an_older_toast_expires() {
    let mut h = harness("bar-toast-still", vec2(412.0, 915.0));
    wait_idle(&mut h);
    h.state_mut().as_mut().unwrap().toasts.push(Toast::new("Saved".into(), ToastKind::Ok, Vec::new()));
    h.run_steps(10);
    let failed = Toast::new("Not saved".into(), ToastKind::Failed, vec![("Retry", crate::controller::ToastAction::RetrySave)]);
    h.state_mut().as_mut().unwrap().toasts.push(failed);
    h.run_steps(3);
    assert!(h.query_by_label("Saved").is_some(), "the Ok toast still shows");
    let retry = |h: &AppHarness| h.get_by_role_and_label(Role::Button, "Retry").rect();
    let first = retry(&h);
    for step in 0..40 {
        h.run_steps(1);
        assert_eq!(retry(&h), first, "Retry moved at step {step}");
    }
    assert!(h.query_by_label("Saved").is_none(), "the Ok toast ran out");
}

const CLOSE: &str = "Dismiss notification";

fn push_toast(h: &mut AppHarness, t: Toast) {
    h.state_mut().as_mut().unwrap().toasts.push(t);
    h.run_steps(3);
}

fn close_buttons(h: &AppHarness) -> usize {
    h.query_all_by_role_and_label(Role::Button, CLOSE).count()
}

/// Every toast, an Ok one, a Failed one and one with an action, has a close button that
/// closes it at once, long before an Ok toast would fade.
#[test]
fn every_toast_has_a_close_button_that_closes_it() {
    for (kind, actions) in [
        (ToastKind::Ok, vec![]),
        (ToastKind::Failed, vec![]),
        (ToastKind::Info, vec![("Details", crate::controller::ToastAction::ShowResults)]),
    ] {
        let mut h = harness("bar-toast-close", vec2(412.0, 915.0));
        wait_idle(&mut h);
        push_toast(&mut h, Toast::new("Hello there".into(), kind, actions));
        assert!(h.query_by_label("Hello there").is_some());
        assert_eq!(close_buttons(&h), 1, "{kind:?}");
        press_button(&mut h, CLOSE);
        h.run_steps(2);
        assert!(h.query_by_label("Hello there").is_none(), "{kind:?}: closed at once");
    }
}

/// The close button of a toast with an action does not run the action; the action's own
/// button still does.
#[test]
fn closing_a_toast_does_not_run_its_action() {
    let mk = || Toast::new("Not saved".into(), ToastKind::Failed, vec![("Details", crate::controller::ToastAction::ShowResults)]);
    let mut h = harness("bar-toast-close-action", vec2(412.0, 915.0));
    wait_idle(&mut h);
    let before = app(&h).screen;
    assert_ne!(before, Screen::Settings);
    push_toast(&mut h, mk());
    press_button(&mut h, CLOSE);
    h.run_steps(2);
    assert!(h.query_by_label("Not saved").is_none());
    assert_eq!(app(&h).screen, before, "Details did not run");
    push_toast(&mut h, mk());
    press_button(&mut h, "Details");
    h.run_steps(2);
    assert_eq!(app(&h).screen, Screen::Settings, "the action's own button still works");
}

/// On the desktop a toast's text is a live region, so a screen reader says it without
/// the focus moving there: a failure at once (assertive), the rest when idle (polite).
#[test]
fn failed_toast_is_an_assertive_live_region() {
    use eframe::egui::accesskit::Live;
    let mut h = harness("bar-toast-live", vec2(1280.0, 800.0));
    wait_idle(&mut h);
    for (text, kind, live) in [("Not saved", ToastKind::Failed, Live::Assertive), ("Saved", ToastKind::Ok, Live::Polite), ("Nothing to do", ToastKind::Info, Live::Polite)] {
        push_toast(&mut h, Toast::new(text.into(), kind, Vec::new()));
        let node = h.get_by_label(text);
        assert_eq!(node.accesskit_node().live(), live, "{kind:?}");
    }
}

/// Closing one toast leaves the others (and their order) alone.
#[test]
fn closing_one_toast_leaves_the_others() {
    let mut h = harness("bar-toast-close-stack", vec2(412.0, 915.0));
    wait_idle(&mut h);
    for t in ["first", "second", "third"] {
        push_toast(&mut h, Toast::new(t.into(), ToastKind::Failed, Vec::new()));
    }
    assert_eq!(close_buttons(&h), 3);
    // The buttons are in the toasts' drawing order: the newest (third) first.
    let second = h.query_all_by_role_and_label(Role::Button, CLOSE).nth(1).unwrap();
    let at = points(&h, second.rect()).center();
    click(&h, at, PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(close_buttons(&h), 2);
    assert!(h.query_by_label("first").is_some() && h.query_by_label("third").is_some());
    assert!(h.query_by_label("second").is_none());
}

/// On the phone the close button's hit area is the app's touch size (its painted cross is
/// smaller, `CLOSE_VISUAL`); the keyboard reaches it too.
#[test]
fn close_button_is_finger_sized_and_keyboard_reachable() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = harness("bar-toast-close-touch", vec2(412.0, 915.0));
    wait_idle(&mut h);
    push_toast(&mut h, Toast::new("Saved".into(), ToastKind::Ok, Vec::new()));
    let r = points(&h, h.get_by_role_and_label(Role::Button, CLOSE).rect());
    assert!(r.width() >= crate::ui::theme::TOUCH - 0.5 && r.height() >= crate::ui::theme::TOUCH - 0.5, "slot {r:?}");
    h.get_by_role_and_label(Role::Button, CLOSE).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.query_by_label("Saved").is_none(), "Enter closed it");
}

/// Review PNGs of a toast with an action and its close button (`.superpowers/shots/toast-close/`,
/// git-ignored): the phone (412x915 at x2.625) and a 1920x1080 desktop.
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn toast_close_screenshots() {
    let dir = crate::test_support::review_png_dir("toast-close");
    for (name, size, ppp) in [("412x915", (412.0, 915.0), 2.625), ("1920x1080", (1920.0, 1080.0), 1.0)] {
        let _phone = (size.0 < 600.0).then(crate::ui::widgets::phone_touch_for_test);
        let mut h = super::layout_tests::shot_at(&format!("toast-close-{name}"), size, ppp);
        wait_idle(&mut h);
        push_toast(&mut h, Toast::new("Not saved: the game is running".into(), ToastKind::Failed, vec![("Retry", crate::controller::ToastAction::RetrySave)]));
        h.remove_cursor();
        h.run_steps(3);
        let path = dir.join(format!("toast-{name}.png"));
        h.render().expect("wgpu render").save(&path).unwrap();
        eprintln!("wrote {}", path.display());
    }
}

fn open_prefs(h: &AppHarness) -> Option<Vec<u8>> {
    app(h).ws.as_ref().unwrap().session.original(FileKind::Preferences2).map(<[u8]>::to_vec)
}

/// The backups of the main account's preferences2.dat, as their bytes.
fn prefs_backups(fs: &MemFs, l: &Layout) -> Vec<Vec<u8>> {
    osrs_sync::list_backups(fs, l, &main_id())
        .into_iter()
        .flat_map(|s| s.files)
        .filter(|(k, _, _)| *k == FileKind::Preferences2)
        .map(|(_, p, _)| fs.get(&p.to_string_lossy().replace('\\', "/")).unwrap())
        .collect()
}

const CONFLICT: &str = "The game changed preferences2.dat since you opened it";

#[test]
fn focus_regain_reloads_unedited_file() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-focus-reload", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    let theirs = game_writes_prefs(&fs, &l, "From the game");
    assert_ne!(open_prefs(&h).as_ref(), Some(&theirs));
    leave_and_come_back(&mut h);
    assert_eq!(open_prefs(&h).as_ref(), Some(&theirs), "read again from the game");
    let s = &app(&h).ws.as_ref().unwrap().session;
    assert!(s.prefs().ok().unwrap().hidden_ground_items().iter().any(|n| n == "From the game"));
    assert_eq!(s.dirty(), vec![FileKind::EntrySwaps], "the swaps edit is kept");
    let toast = h.query_by_label_contains("Reloaded ").expect("the toast");
    let text = toast.value().unwrap_or_default();
    assert!(text.starts_with("Reloaded"), "{text:?}");
    assert_eq!(text, "Reloaded bank tags and ground items: the game changed them");
    assert!(!modal_open(&h), "nothing asked");
}

/// Coming back with the changed file edited asks nothing and keeps the edits: Save asks.
#[test]
fn focus_regain_keeps_edited_file() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-focus-edited", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit_bank_tags(&mut h, "mine");
    let before = open_prefs(&h);
    game_writes_prefs(&fs, &l, "From the game");
    leave_and_come_back(&mut h);
    assert_eq!(open_prefs(&h), before, "not read again");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.dirty(), vec![FileKind::Preferences2], "the edit stays");
    assert!(!modal_open(&h), "nothing asked yet");
    assert!(h.query_by_label_contains("Reloaded ").is_none(), "no toast");
}

#[test]
fn save_conflict_offers_keep_or_use_game() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-save-conflict", fs.clone(), l.clone());
    open_main_game(&mut h);
    let swaps = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    // "Use the game's": the edit goes, nothing is written.
    rename_first_tag(&mut h, "mine");
    let theirs = game_writes_tag(&fs, &l, "From the game");
    let backups = prefs_backups(&fs, &l).len();
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label(CONFLICT).is_some(), "the dialog");
    assert!(h.query_by_label_contains("Bank tags: 1").is_some(), "the affected area");
    assert!(h.query_by_role_and_label(Role::Button, "Keep my changes").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Cancel").is_some());
    press_button(&mut h, "Use the game's");
    wait_idle(&mut h);
    assert!(!modal_open(&h));
    assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), theirs, "the game's file stays");
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), swaps);
    assert_eq!(prefs_backups(&fs, &l).len(), backups, "nothing written, nothing backed up");
    assert_eq!(open_prefs(&h).as_ref(), Some(&theirs), "the game's version is open");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "the edit is dropped");
    // Cancel: no save, the edit stays, and the next Save asks again.
    rename_first_tag(&mut h, "mine again");
    let theirs = game_writes_tag(&fs, &l, "From the game again");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label(CONFLICT).is_some());
    press_button(&mut h, "Cancel");
    wait_idle(&mut h);
    assert!(!modal_open(&h));
    assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), theirs, "not saved");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.dirty(), vec![FileKind::Preferences2], "the edit stays");
    // "Keep my changes": my tag over the game's, the game's version backed up first.
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    press_button(&mut h, "Keep my changes");
    wait_idle(&mut h);
    let written = fs.get(&game_file(&l, FileKind::Preferences2)).unwrap();
    assert_ne!(written, theirs, "saved over it");
    let names = tag_names(&written);
    assert!(names.contains(&"mine again".to_string()) && !names.contains(&"From the game again".to_string()), "{names:?}");
    assert!(hidden_items(&written).contains(&"Hidden by the game".to_string()), "the game's other change is kept");
    assert!(prefs_backups(&fs, &l).contains(&theirs), "the game's version is backed up");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "saved");
    assert!(h.query_by_label_contains("Saved to the game").is_some(), "the save's toast");
}

/// The game renamed the tag I renamed, and hid an item: asked, naming the tag both
/// ways; "Keep my changes" saves my name and keeps the game's hidden item.
#[test]
fn keep_mine_asks_when_both_changed_a_tag() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-keep-clash", fs.clone(), l.clone());
    open_main_game(&mut h);
    rename_first_tag(&mut h, "mine");
    let theirs = game_writes_tag(&fs, &l, "From the game");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label(CONFLICT).is_some(), "asked");
    assert!(h.query_by_label_contains("You both changed:").is_some());
    assert!(h.query_by_label_contains("bank tag \"mine\" (the game's: \"From the game\")").is_some(), "the tag named, both ways");
    assert!(h.query_by_label_contains("Keep my changes: yours of these are saved, with the game's other changes.").is_some());
    press_button(&mut h, "Keep my changes");
    wait_idle(&mut h);
    let written = fs.get(&game_file(&l, FileKind::Preferences2)).unwrap();
    let names = tag_names(&written);
    assert!(names.contains(&"mine".to_string()) && !names.contains(&"From the game".to_string()), "{names:?}");
    assert!(hidden_items(&written).contains(&"Hidden by the game".to_string()), "the game's other change is kept");
    assert!(prefs_backups(&fs, &l).contains(&theirs), "the game's version is backed up");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "saved");
}

/// The game writes again while the dialog is open, so the clash is no longer the one
/// asked about: "Keep my changes" asks again with the new one; then it saves.
#[test]
fn keep_mine_asks_again_when_the_clash_changed() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-keep-again", fs.clone(), l.clone());
    open_main_game(&mut h);
    rename_first_tag(&mut h, "mine");
    game_writes_tag(&fs, &l, "From the game");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label_contains("(the game's: \"From the game\")").is_some());
    let theirs = game_writes_tag(&fs, &l, "Changed again");
    press_button(&mut h, "Keep my changes");
    wait_idle(&mut h);
    assert!(h.query_by_label_contains("(the game's: \"Changed again\")").is_some(), "asked again, about the new clash");
    assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), theirs, "nothing saved yet");
    press_button(&mut h, "Keep my changes");
    wait_idle(&mut h);
    assert_eq!(tag_names(&fs.get(&game_file(&l, FileKind::Preferences2)).unwrap())[0], "mine");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "saved");
}

/// EC-8: a save's job gets the session without its undo steps (each a whole model),
/// however it starts: here after a disk check that read a file the game changed again
/// (the save then starts on its own, with the session's undo steps kept).
#[test]
fn a_save_job_gets_no_undo_history() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-save-no-undo", fs.clone(), l.clone());
    open_main_game(&mut h);
    rename_first_tag(&mut h, "mine");
    rename_first_tag(&mut h, "mine again");
    // The game changes the file without edits: read again, the edits and their undo stay.
    let p = game_file(&l, FileKind::EntrySwaps);
    let mut f = osrs_formats::SwapFile::parse(&fs.get(&p).unwrap()).unwrap();
    f.upsert(osrs_formats::SwapLine::from_csv("Zz the game's,Drop"));
    fs.put(&p, &f.to_bytes().unwrap());
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "saved");
    let a = app(&h);
    assert_eq!(a.ctl.last_save_had_undo_for_test(&a.ws), Some(false), "a snapshot, not the history");
}

/// EC-3: the game starts while the conflict dialog is open (and writes the file again):
/// the answer reads and merges nothing, and the save is refused as a save is.
#[test]
fn keep_mine_is_refused_when_the_game_started_meanwhile() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-keep-running", fs.clone(), l.clone());
    open_main_game(&mut h);
    rename_first_tag(&mut h, "mine");
    game_writes_tag(&fs, &l, "From the game");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label(CONFLICT).is_some(), "asked");
    fs.set_running(true);
    let theirs = game_writes_tag(&fs, &l, "Changed again");
    let open = open_prefs(&h);
    press_button(&mut h, "Keep my changes");
    wait_idle(&mut h);
    assert!(h.query_by_label(CONFLICT).is_none(), "not asked again: nothing was read");
    assert!(h.query_by_label("Not saved: the game is running").is_some(), "refused");
    assert_eq!(app(&h).ctl.run_lines_for_test(0), ["Refused: The game is running; close it first"]);
    assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), theirs, "nothing written");
    assert_eq!(open_prefs(&h), open, "nothing merged into the session");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.dirty(), vec![FileKind::Preferences2], "the edit stays");
}

/// The game's file went away: the dialog says so, not that it goes into a backup.
#[test]
fn conflict_with_a_deleted_game_file_says_it_is_gone() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-keep-gone", fs.clone(), l.clone());
    open_main_game(&mut h);
    rename_first_tag(&mut h, "mine");
    fs.remove(&game_file(&l, FileKind::Preferences2));
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label(CONFLICT).is_some());
    assert!(h.query_by_label("The game's file is gone: it was deleted since you opened it.").is_some());
    assert!(h.query_by_label("Keep my changes: your whole file is saved again.").is_some());
    assert!(h.query_by_label_contains("goes into a backup").is_none());
}

/// The game changed only other things in the file: nothing is asked; the save keeps
/// both, and a toast says so.
#[test]
fn keep_mine_merges_quietly_when_the_game_changed_other_things() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-keep-merge", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit_bank_tags(&mut h, "mine");
    let theirs = game_writes_prefs(&fs, &l, "From the game");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(!modal_open(&h), "nothing asked");
    assert!(
        h.query_by_label("The game changed preferences2.dat too. Your changes are kept; the game's other changes are kept as well.").is_some(),
        "the toast"
    );
    let written = fs.get(&game_file(&l, FileKind::Preferences2)).unwrap();
    assert!(tag_names(&written).contains(&"mine".to_string()), "my tag");
    assert!(hidden_items(&written).contains(&"From the game".to_string()), "the game's item");
    assert!(prefs_backups(&fs, &l).contains(&theirs), "the game's version is backed up");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "saved");
}

fn tag_names(b: &[u8]) -> Vec<String> {
    osrs_formats::read_tags(&osrs_formats::Prefs::parse(b).unwrap()).unwrap().into_iter().map(|t| t.name).collect()
}

fn hidden_items(b: &[u8]) -> Vec<String> {
    osrs_formats::Prefs::parse(b).unwrap().hidden_ground_items().to_vec()
}

/// "Use the game's" drops only that file's edits: the others are still saved.
#[test]
fn use_game_still_saves_other_files() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-save-conflict-other", fs.clone(), l.clone());
    open_main_game(&mut h);
    let swaps = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    edit(&mut h);
    rename_first_tag(&mut h, "mine");
    let theirs = game_writes_tag(&fs, &l, "From the game");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    press_button(&mut h, "Use the game's");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), theirs);
    assert_ne!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), swaps, "the swaps edit is saved");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0);
}

/// Before a save, a changed file without edits is read again quietly; the save goes on.
#[test]
fn save_reloads_unedited_changed_file_first() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-save-reload", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    let theirs = game_writes_prefs(&fs, &l, "From the game");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(!modal_open(&h), "nothing asked");
    assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), theirs, "the game's file is kept");
    assert_eq!(open_prefs(&h).as_ref(), Some(&theirs));
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "the swaps are saved");
}

/// The main account open with a bank tags edit, the game's change to its preferences2.dat,
/// then a tap on Test Alt's card and "Save first": the conflict dialog. Returns the
/// game's bytes.
fn save_first_then_open_alt(tag: &str) -> (AppHarness, Arc<MemFs>, Layout, Vec<u8>) {
    let (fs, l) = accounts_fs();
    let mut h = phone_on(tag, fs.clone(), l.clone());
    open_main_game(&mut h);
    rename_first_tag(&mut h, "mine");
    let theirs = game_writes_tag(&fs, &l, "From the game");
    h.state_mut().as_mut().unwrap().screen = Screen::Accounts;
    h.run_steps(2);
    press_label(&mut h, "Open Test Alt · Work");
    h.run_steps(2);
    press_button(&mut h, "Save first");
    wait_idle(&mut h);
    assert!(h.query_by_label(CONFLICT).is_some(), "Save first asks too");
    (h, fs, l, theirs)
}

fn open_source(h: &AppHarness) -> SaveTarget {
    app(h).ws.as_ref().unwrap().session.source.clone()
}

#[test]
fn save_first_then_open_asks_when_the_game_changed_the_file() {
    let alt = SaveTarget::Game(AccountId::fixture(Place::U10));
    // Cancel: nothing saved, nothing opened, the edit kept.
    let (mut h, fs, l, theirs) = save_first_then_open_alt("bar-open-conflict-cancel");
    press_button(&mut h, "Cancel");
    wait_idle(&mut h);
    assert!(!modal_open(&h));
    assert_eq!(open_source(&h), SaveTarget::Game(main_id()), "still open");
    assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), theirs, "not saved");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.dirty(), vec![FileKind::Preferences2], "the edit stays");
    // Use the game's: nothing written, the other account opens.
    let (mut h, fs, l, theirs) = save_first_then_open_alt("bar-open-conflict-use-game");
    let backups = prefs_backups(&fs, &l).len();
    press_button(&mut h, "Use the game's");
    wait_idle(&mut h);
    assert_eq!(open_source(&h), alt, "opened");
    assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), theirs, "nothing written");
    assert_eq!(prefs_backups(&fs, &l).len(), backups, "nothing backed up");
    // Keep my changes: saved over it (the game's version backed up), then opened.
    let (mut h, fs, l, theirs) = save_first_then_open_alt("bar-open-conflict-keep");
    press_button(&mut h, "Keep my changes");
    wait_idle(&mut h);
    assert_eq!(open_source(&h), alt, "opened after the save");
    assert_ne!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), theirs, "saved over it");
    assert!(prefs_backups(&fs, &l).contains(&theirs), "the game's version is backed up");
}

// ---- Final review fixes (UX step 2) ---------------------------------------------------

/// The save toast's "Restore" pressed while a job runs (the read after every save, say) is
/// kept and done once nothing runs.
#[test]
fn toast_restore_pressed_while_busy_runs_once_idle() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-toast-busy", fs, l);
    open_main_game(&mut h);
    edit_and_save(&mut h);
    let hold = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    h.run_steps(1);
    press_button(&mut h, "Restore\u{2026}");
    h.run_steps(2);
    assert!(h.query_by_label_contains("Restore Test Main").is_none(), "nothing asked while busy");
    drop(hold);
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(h.query_by_label_contains("Restore Test Main · Personal's files from ").is_some(), "asked once idle");
}

/// Discard on the change sheet drops the edits and stays on the screen it was pressed on.
#[test]
fn discard_from_the_sheet_stays_on_the_screen() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-discard-stays", fs, l);
    open_main_game(&mut h);
    h.state_mut().as_mut().unwrap().screen = Screen::Bank;
    h.run_steps(2);
    edit(&mut h);
    discard_changes(&mut h);
    wait_idle(&mut h);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "discarded");
    assert_eq!(app(&h).screen, Screen::Bank, "still on Bank");
}

/// Coming back after the game wrote only its settings file reloads that file, and keeps a
/// New swap dialog being filled in (its file didn't change).
#[test]
fn quiet_reload_of_settings_keeps_the_new_swap_dialog() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-reload-keeps-form", fs.clone(), l.clone());
    open_main_game(&mut h);
    h.state_mut().as_mut().unwrap().screen = Screen::Swaps;
    h.run_steps(2);
    super::bank_tests::tap_on(&mut h, "+ New swap\u{2026}", PointerButton::Primary);
    h.run_steps(3);
    super::add_tests::dialog_type(&mut h, crate::ui::swaps::ADD_TITLE, "ranarr");
    assert!(h.query_by_label(crate::ui::swaps::ADD_TITLE).is_some(), "the dialog is open");
    let prefs = game_file(&l, FileKind::Preferences2);
    let mut played = osrs_formats::Prefs::parse(&fs.get(&prefs).unwrap()).unwrap();
    played.hidden_ground_items_mut().push("Played item".into());
    fs.put(&prefs, &played.to_bytes().unwrap());
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.check_disk(&mut a.ws, false);
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().unwrap().session;
    assert!(s.prefs().ok().unwrap().hidden_ground_items().iter().any(|n| n == "Played item"), "reloaded");
    assert!(h.query_by_label(crate::ui::swaps::ADD_TITLE).is_some(), "the New swap dialog stays");
}

/// A focus-return check while a confirm is open waits for it to close (a job started under
/// it would be replaced by the confirm's own).
#[test]
fn return_check_waits_for_an_open_confirm() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-return-waits", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    let prefs = game_file(&l, FileKind::Preferences2);
    let mut played = osrs_formats::Prefs::parse(&fs.get(&prefs).unwrap()).unwrap();
    played.hidden_ground_items_mut().push("Played item".into());
    fs.put(&prefs, &played.to_bytes().unwrap());
    let a = h.state_mut().as_mut().unwrap();
    let ws = a.ws.clone();
    a.ctl.request_close(&ws);
    a.ctl.check_disk(&mut a.ws, false);
    assert!(!app(&h).ctl.busy_for_test(), "not under the confirm");
    h.run_steps(2);
    assert!(!app(&h).ctl.busy_for_test(), "still waiting");
    press_last(&mut h, "Cancel");
    h.run_steps(2);
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().unwrap().session;
    assert!(s.prefs().ok().unwrap().hidden_ground_items().iter().any(|n| n == "Played item"), "checked once the confirm closed");
    assert_eq!(s.changes(), 1, "the swaps edit is kept");
}

/// "Discard and restore" whose restore fails keeps the edits: the user expected a restore.
#[test]
fn discard_and_restore_keeps_edits_when_the_restore_fails() {
    let (mut h, fs, l, _) = two_saves_then_backups("bar-restore-fails-keeps");
    press_last(&mut h, "Close");
    h.run_steps(2);
    edit(&mut h);
    more(&mut h, "Test Main · Personal", "Backups\u{2026}");
    wait_idle(&mut h);
    let oldest = restore_rows(&h).pop().unwrap();
    press_label(&mut h, &oldest);
    h.run_steps(3);
    fs.fail_writes_under(&game_file(&l, FileKind::EntrySwaps));
    press_last(&mut h, "Discard and restore");
    wait_idle(&mut h);
    assert!(h.query_by_label_contains("Restored Test Main").is_none(), "it failed");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 1, "the edit is kept");
}

/// The save toast's Restore restores that save's own backup, also when the same second
/// already had backups (another save, a Retry): its round is the save's, not round 1.
#[test]
fn toast_restore_uses_the_saves_own_backup() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-toast-own-round", fs.clone(), l.clone());
    open_main_game(&mut h);
    let original = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    // Each of the next seconds has a set already, so the save's set is `_2`.
    let dir = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
    let start = chrono::Utc::now();
    for s in -2..20 {
        let t = (start + chrono::Duration::seconds(s)).format("%Y-%m-%d_%H-%M-%S");
        fs.put(&format!("{dir}/{t}Z/entryswaps.dat"), b"1\nplanted\n");
    }
    edit_and_save(&mut h);
    press_button(&mut h, "Restore\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), original, "the file as it was before the save");
}

/// "Save first" whose save ends with edits made meanwhile drops what it was for, and
/// says so.
#[test]
fn save_first_says_when_it_does_not_go_on() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-save-first-dropped", fs, l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    let ws = a.ws.clone();
    a.ctl.save_then_open_for_test(&ws, SaveTarget::Game(AccountId::fixture(Place::U10)), l);
    edit(&mut h);
    wait_idle(&mut h);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.source, SaveTarget::Game(main_id()), "not opened");
    assert!(h.query_by_label("Not opened: changes were made while saving").is_some(), "the toast says so");
}

/// Settings has no session bar.
#[test]
fn settings_has_no_session_bar() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-settings", fs, l);
    open_main_game(&mut h);
    assert!(h.query_by_role_and_label(Role::Button, "Test Main · Personal").is_some(), "the bar on Accounts");
    to_settings(&mut h);
    assert!(h.query_by_role_and_label(Role::Button, "Test Main · Personal").is_none(), "no account chip");
    assert!(h.query_by_role_and_label(Role::Button, "Save").is_none(), "no Save");
}

/// A save that wrote some files and failed on others: the files it wrote are what was
/// read now, so the next Save doesn't take them for the game's changes.
#[test]
fn a_partly_failed_save_is_not_taken_for_a_game_change() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-partial-save", fs.clone(), l.clone());
    open_main_game(&mut h);
    edit(&mut h);
    {
        let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
        crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
            p.hidden_ground_items_mut().push("Mine".into());
        });
    }
    fs.fail_writes_under(&game_file(&l, FileKind::Preferences2));
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label_contains("Saved to the game").is_none(), "it failed");
    dismiss_failed_toasts(&mut h);
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label_contains("The game changed entryswaps.dat").is_none(), "its own write is not the game's");
}

/// Save with edits to a settings file the game has half written since (it is exiting and
/// writing, say): that is a game change like any other, asked about before writing.
#[test]
fn save_over_a_half_written_edited_file_asks_first() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-save-half-written", fs.clone(), l.clone());
    open_main_game(&mut h);
    {
        let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
        crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
            p.hidden_ground_items_mut().push("Mine".into());
        });
    }
    let prefs = game_file(&l, FileKind::Preferences2);
    let whole = fs.get(&prefs).unwrap();
    let half = whole[..whole.len() / 2].to_vec();
    assert!(osrs_sync::looks_damaged(FileKind::Preferences2, &half).is_some());
    fs.put(&prefs, &half);
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label(CONFLICT).is_some(), "asked first");
    assert_eq!(fs.get(&prefs).unwrap(), half, "nothing written until answered");
}

/// A save of two files, one of which already had a backup of the game's bytes ("already
/// there"): the toast's Restore restores both, from wherever each backup is.
#[test]
fn toast_restore_with_a_backup_already_there() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-toast-already-there", fs.clone(), l.clone());
    open_main_game(&mut h);
    let (swaps, prefs) = (game_file(&l, FileKind::EntrySwaps), game_file(&l, FileKind::Preferences2));
    let (old_swaps, old_prefs) = (fs.get(&swaps).unwrap(), fs.get(&prefs).unwrap());
    let dir = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
    fs.put(&format!("{dir}/2026-01-01_00-00-00Z/preferences2.dat"), &old_prefs);
    {
        let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
        crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
            p.hidden_ground_items_mut().push("Mine".into());
        });
    }
    edit_and_save(&mut h);
    assert_ne!(fs.get(&prefs).unwrap(), old_prefs, "saved");
    press_button(&mut h, "Restore\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(h.query_by_label("That backup is no longer kept").is_none(), "both backups are there");
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(fs.get(&swaps).unwrap(), old_swaps);
    assert_eq!(fs.get(&prefs).unwrap(), old_prefs);
}

// ---- One notion of "unsaved" (UX step 3, task 1) -------------------------------------

fn session_mut(h: &mut AppHarness) -> &mut crate::session::Session {
    &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session
}

/// Undone back to the files as opened: Save has nothing to do and the count goes.
#[test]
fn undo_to_baseline_disables_save() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-undo-baseline", fs, l);
    open_main_game(&mut h);
    let s = session_mut(&mut h);
    crate::test_support::edit_swaps(s, false, |f| {
        f.lines.remove(0);
    });
    h.run_steps(2);
    assert!(button_enabled(&h, "Save"));
    assert!(h.query_by_label("• 1 change").is_some());
    assert_eq!(session_mut(&mut h).undo(), Some(FileKind::EntrySwaps));
    h.run_steps(2);
    assert!(!button_enabled(&h, "Save"), "nothing to save");
    assert!(h.query_by_label_contains("• ").is_none(), "no count");
    assert!(app(&h).ws.as_ref().unwrap().session.dirty().is_empty());
}

/// An edit undone by hand is not an unsaved edit: opening another account asks nothing.
#[test]
fn open_another_after_hand_revert_asks_nothing() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bar-open-after-revert", fs, l);
    open_main_game(&mut h);
    let s = session_mut(&mut h);
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().push("Unsaved test".into());
    });
    h.run_steps(2);
    let s = session_mut(&mut h);
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().pop();
    });
    show(&mut h, Screen::Accounts);
    press_label(&mut h, "Open Test Alt · Work");
    h.run_steps(3);
    assert!(h.query_by_role_and_label(Role::Button, "Discard and open").is_none(), "nothing asked");
    wait_idle(&mut h);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.source, SaveTarget::Game(AccountId::fixture(Place::U10)), "opened at once");
}

// ---- Undo in the UI (UX step 3, task 2) ---------------------------------------------

/// The session bar's Undo buttons shown (a toast's is named after its text).
fn undo_buttons(h: &AppHarness) -> Vec<Rect> {
    let mut v: Vec<Rect> = h.query_all_by_role_and_label(Role::Button, "Undo").map(|n| points(h, n.rect())).collect();
    v.sort_by(|a, b| a.top().total_cmp(&b.top()));
    v
}

/// Taps the Undo of the toast reading `text` (named "Undo {text}").
fn press_toast_undo(h: &mut AppHarness, text: &str) {
    press_button(h, &format!("Undo {text}"));
    h.run_steps(1);
}

/// The swap line `name` with one more option: an edit with no snack.
fn add_option(h: &mut AppHarness) {
    let s = session_mut(h);
    crate::swaps_state::apply_edit(s, false, &crate::swaps_state::Edit::Add { line: 0, opt: "Zz use".into() });
    assert_eq!(s.take_snack(), None);
    h.run_steps(2);
}

/// The first swap line goes as the line menu's "Delete line" does: through the write point.
fn delete_first_line(h: &mut AppHarness) -> String {
    let s = session_mut(h);
    let name = s.swaps().ok().unwrap().lines[0].name.clone();
    crate::swaps_state::apply_edit(s, false, &crate::swaps_state::Edit::Delete(0));
    h.run_steps(2);
    name
}

#[test]
fn undo_button_undoes_across_screens() {
    let mut h = harness("undo-across", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    assert!(undo_buttons(&h).is_empty(), "nothing to undo");
    ctrl(&mut h, egui::Key::Num3);
    let before = app(&h).ws.as_ref().unwrap().session.prefs().ok().unwrap().clone();
    let open = app(&h).bank.state().unwrap().open;
    let n = app(&h).bank.state().unwrap().tags[open].items.len();
    {
        let a = h.state_mut().as_mut().unwrap();
        a.bank.commit(&mut a.ws.as_mut().unwrap().session, crate::bank_state::Op::RemoveItem(0), &|id| format!("Item {id}"));
    }
    h.run_steps(2);
    assert_eq!(app(&h).bank.state().unwrap().tags[open].items.len(), n - 1);
    let snack = |h: &AppHarness| h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Undo Removed \""))).count();
    assert_eq!((undo_buttons(&h).len(), snack(&h)), (1, 1), "the bar's and the snack's, named apart");
    h.run_steps(55);
    assert_eq!((undo_buttons(&h).len(), snack(&h)), (1, 0), "the snack is gone; the bar's stays");
    // On every screen that shows the session bar, touch-sized; not on Settings.
    for screen in [Screen::Accounts, Screen::Ground, Screen::Bank, Screen::Swaps] {
        show(&mut h, screen);
        let bar = undo_buttons(&h);
        assert_eq!(bar.len(), 1, "{screen:?}: the bar's Undo");
        assert!(bar[0].height() >= crate::ui::widgets::min_touch() - 0.5, "{screen:?}: {:?}", bar[0]);
    }
    to_settings(&mut h);
    assert!(undo_buttons(&h).is_empty(), "no session bar on Settings");
    show(&mut h, Screen::Swaps);
    let r = undo_buttons(&h)[0];
    click(&h, r.center(), PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(app(&h).screen, Screen::Swaps, "stays");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.prefs().ok().unwrap(), &before, "the bank edit is gone");
    assert!(dirty(&h).is_empty());
    assert!(undo_buttons(&h).is_empty(), "nothing left to undo");
    assert_eq!(app(&h).bank.state().unwrap().tags[open].items.len(), n, "the bank view read it again");
}

#[test]
fn ctrl_z_and_ctrl_shift_z() {
    let mut h = harness("undo-ctrl-z", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    let before = swaps(&h);
    delete_first_line(&mut h);
    let after = swaps(&h);
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(swaps(&h), before, "undone");
    assert!(dirty(&h).is_empty());
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z);
    h.run_steps(3);
    assert_eq!(swaps(&h), after, "redone");
    assert_eq!(dirty(&h), [FileKind::EntrySwaps]);
}

#[test]
fn ctrl_z_ignored_in_text_field() {
    use eframe::egui::accesskit::Role;
    let mut h = harness("undo-ctrl-z-text", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    delete_first_line(&mut h);
    let edited = swaps(&h);
    ctrl(&mut h, egui::Key::F);
    assert!(h.query_all_by_role(Role::TextInput).any(|n| n.accesskit_node().is_focused()), "the search has the focus");
    h.event(Event::Text("zz".into()));
    h.run_steps(2);
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(swaps(&h), edited, "Ctrl+Z is the text field's");
    // Nor under a dialog: the change sheet.
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    open_changes(&mut h);
    assert!(modal_open(&h));
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(swaps(&h), edited, "not under a dialog");
}

/// The snackbar: `Removed "…"` with Undo for 5 s; Undo there puts it back; a newer one
/// replaces it.
#[test]
fn snackbar_undo_restores_deleted_line() {
    let mut h = harness("undo-snack", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    let before = swaps(&h);
    let name = before.lines[0].name.clone();
    h.get_all_by_label(&name).next().unwrap().click_secondary();
    h.run_steps(2);
    h.get_by_label(&format!("Delete line {name}")).click();
    h.run_steps(3);
    assert!(h.query_by_label(&format!("Removed \"{name}\"")).is_some(), "the snack");
    assert!(h.query_by_role_and_label(Role::Button, &format!("Undo Removed \"{name}\"")).is_some(), "its Undo, named");
    let second = delete_first_line(&mut h);
    assert!(h.query_by_label(&format!("Removed \"{name}\"")).is_none(), "replaced");
    assert!(h.query_by_label(&format!("Removed \"{second}\"")).is_some());
    press_toast_undo(&mut h, &format!("Removed \"{second}\""));
    assert!(h.query_by_label(&format!("Removed \"{second}\"")).is_none(), "the snack went");
    assert_eq!(swaps(&h).lines[0].name, second, "the line is back");
    // The bar's Undo takes back the first.
    press_button(&mut h, "Undo");
    h.run_steps(1);
    assert_eq!(swaps(&h), before);
    assert!(dirty(&h).is_empty());
}

#[test]
fn snackbar_lasts_5_s() {
    let mut h = harness("undo-snack-5s", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    let name = delete_first_line(&mut h);
    let snack = format!("Removed \"{name}\"");
    h.run_steps(44);
    assert!(h.query_by_label(&snack).is_some(), "still there after 4.5 s");
    h.run_steps(8);
    assert!(h.query_by_label(&snack).is_none(), "gone after 5 s");
}

/// After a save, the snack's Undo does nothing: what was saved is never taken back. A
/// toast says why.
#[test]
fn snack_undo_after_save_does_nothing() {
    let mut h = harness("undo-snack-saved", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    let name = delete_first_line(&mut h);
    ctrl(&mut h, egui::Key::S);
    // The snack lasts 5 s of frames: the save's wait must not use them up.
    wait_idle_still(&mut h);
    let saved = swaps(&h);
    assert!(dirty(&h).is_empty(), "saved");
    assert!(h.query_by_label(&format!("Removed \"{name}\"")).is_some(), "the snack still shows");
    // An edit after the save: the old snack's Undo must not take it.
    add_option(&mut h);
    let edited = swaps(&h);
    press_toast_undo(&mut h, &format!("Removed \"{name}\""));
    assert_eq!(swaps(&h), edited, "nothing undone");
    assert_ne!(edited, saved);
    assert!(h.query_by_label("Nothing to undo: saved since").is_some(), "says why");
}

/// "Saved since" is per account: a save of another account does not count for a snack.
/// The snack's session is gone (discarded when the other account opened), so its Undo
/// does nothing, silently, and the open account is untouched.
#[test]
fn snack_undo_after_another_accounts_save_says_nothing() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("undo-snack-other-account", fs, l);
    open_main_game(&mut h);
    let name = delete_first_line(&mut h);
    let snack = format!("Removed \"{name}\"");
    h.state_mut().as_mut().unwrap().screen = Screen::Accounts;
    h.run_steps(2);
    press_label(&mut h, "Open Test Alt · Work");
    h.run_steps(2);
    press_button(&mut h, "Discard and open");
    // The snack lasts 5 s of frames: the waits must not use them up.
    wait_idle_still(&mut h);
    let alt = SaveTarget::Game(AccountId::fixture(Place::U10));
    assert_eq!(open_source(&h), alt, "the other account is open");
    edit_bank_tags(&mut h, "alt");
    press_button(&mut h, "Save");
    wait_idle_still(&mut h);
    assert!(dirty(&h).is_empty(), "the other account is saved");
    let saved = open_prefs(&h);
    assert!(h.query_by_label(&snack).is_some(), "the snack still shows");
    press_toast_undo(&mut h, &snack);
    wait_idle(&mut h);
    assert!(h.query_by_label(&snack).is_none(), "the snack went");
    assert!(h.query_by_label("Nothing to undo: saved since").is_none(), "its own account was not saved");
    assert_eq!(open_source(&h), alt, "still open");
    assert!(dirty(&h).is_empty(), "nothing undone in the open account");
    assert_eq!(open_prefs(&h), saved);
}

/// A snack's Undo undoes its own edit only: after a later edit it does nothing (the
/// later edit stays, the removed line stays removed).
#[test]
fn snack_undo_after_a_later_edit_does_nothing() {
    let mut h = harness("undo-snack-later", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    let name = delete_first_line(&mut h);
    add_option(&mut h);
    let edited = swaps(&h);
    press_toast_undo(&mut h, &format!("Removed \"{name}\""));
    assert_eq!(swaps(&h), edited, "nothing undone");
    assert!(h.query_by_label(&format!("Removed \"{name}\"")).is_none(), "the toast went");
    assert!(h.query_by_label("Nothing to undo: saved since").is_none(), "nothing was saved");
}

// ---- Final review fixes (UX step 3) ---------------------------------------------------

/// While a job runs (a save, a read) nothing is undone, as nothing is saved: the bar's
/// Undo is disabled, Ctrl+Z and Ctrl+Shift+Z do nothing, and a snack's Undo waits until
/// the job is done.
#[test]
fn undo_waits_while_a_job_runs() {
    let mut h = harness("undo-busy", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    let before = swaps(&h);
    let name = delete_first_line(&mut h);
    let edited = swaps(&h);
    let hold = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    h.run_steps(2);
    assert!(!button_enabled(&h, "Undo"), "the bar's Undo is disabled");
    ctrl(&mut h, egui::Key::Z);
    assert!(swaps(&h) == edited, "Ctrl+Z does nothing");
    press_toast_undo(&mut h, &format!("Removed \"{name}\""));
    h.run_steps(2);
    assert!(swaps(&h) == edited, "the snack's Undo waits");
    drop(hold);
    wait_idle(&mut h);
    assert!(swaps(&h) == before, "and is done once the job is");
    assert!(undo_buttons(&h).is_empty(), "nothing left to undo");
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z);
    h.run_steps(3);
    assert!(swaps(&h) == edited, "Ctrl+Shift+Z works again");
}

/// Ctrl+Z is not taken while a Choose Option menu or a ⋯ menu is open.
#[test]
fn ctrl_z_ignored_while_a_menu_is_open() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("undo-ctrl-z-menu", fs, l);
    open_main_game(&mut h);
    show(&mut h, Screen::Swaps);
    let before = swaps(&h);
    delete_first_line(&mut h);
    let edited = swaps(&h);
    // A line's Choose Option menu.
    let line = edited.lines[0].name.clone();
    let at = super::swaps_tests::line_anchor(&h, &line).center();
    click(&h, at, PointerButton::Secondary);
    h.run_steps(2);
    assert!(egui::Popup::is_any_open(&h.ctx), "the menu is open");
    ctrl(&mut h, egui::Key::Z);
    assert!(swaps(&h) == edited, "not under the Choose Option menu");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!egui::Popup::is_any_open(&h.ctx), "closed");
    // A card's ⋯ menu.
    show(&mut h, Screen::Accounts);
    dismiss_failed_toasts(&mut h);
    press_label(&mut h, "More for Test Main · Personal");
    h.run_steps(2);
    assert!(egui::Popup::is_any_open(&h.ctx), "the ⋯ menu is open");
    ctrl(&mut h, egui::Key::Z);
    assert!(swaps(&h) == edited, "not under the ⋯ menu");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    ctrl(&mut h, egui::Key::Z);
    assert!(swaps(&h) == before, "undone once it closed");
}

// ---- A compact session bar (UX step 6, task 2) ----------------------------------------

/// An open account with 3 changes and an edit to undo, on the phone at 412 x 915 with the
/// phone's touch size.
fn compact_bar(tag: &str) -> AppHarness {
    let (fs, l) = accounts_fs();
    let mut h = phone_on(tag, fs, l);
    open_main_game(&mut h);
    for _ in 0..3 {
        edit(&mut h);
    }
    h.run_steps(3);
    h
}

#[test]
fn session_bar_is_one_compact_row() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let h = compact_bar("bar-compact");
    let names = ["Test Main · Personal", "Undo", "• 3 changes", "Save"];
    let rects: Vec<Rect> = names.iter().map(|n| button_rect(&h, n)).collect();
    for (n, r) in names.iter().zip(&rects) {
        assert!(r.height() >= 48.0 - 0.5, "{n} hit slot {r:?}");
        assert!((r.center().y - rects[0].center().y).abs() < 1.0, "{n} shares the row: {rects:?}");
    }
    for (i, a) in rects.iter().enumerate() {
        for (j, b) in rects.iter().enumerate().skip(i + 1) {
            assert!(!a.shrink(0.5).intersects(b.shrink(0.5)), "{} and {} overlap: {a:?} {b:?}", names[i], names[j]);
        }
    }
    let painted = crate::ui::widgets::painted_for_test(&h.ctx);
    let tall = |n: &str| painted.iter().find(|(p, _)| p == n).unwrap_or_else(|| panic!("{n} painted: {painted:?}")).1.height();
    assert!((tall("• 3 changes") - 28.0).abs() < 0.5, "pill {}", tall("• 3 changes"));
    assert!((tall("Save") - 36.0).abs() < 0.5, "Save {}", tall("Save"));
    assert!((tall("Undo") - 32.0).abs() < 0.5, "Undo {}", tall("Undo"));
}

#[test]
fn account_chip_has_no_frame() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = compact_bar("bar-chip-frame");
    h.remove_cursor();
    h.run_steps(2);
    let chip = button_rect(&h, "Test Main · Personal");
    let framed: Vec<_> = h
        .output()
        .shapes
        .iter()
        .flat_map(|cs| {
            fn walk(s: &egui::epaint::Shape, out: &mut Vec<egui::epaint::RectShape>) {
                match s {
                    egui::epaint::Shape::Rect(r) => out.push(r.clone()),
                    egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    _ => {}
                }
            }
            let mut out = Vec::new();
            walk(&cs.shape, &mut out);
            out
        })
        .filter(|r| r.stroke.width > 0.0 && r.stroke.color != egui::Color32::TRANSPARENT && chip.contains_rect(egui::Rect::from_min_max(r.rect.min, r.rect.max).shrink(0.5)))
        .collect();
    assert!(framed.is_empty(), "no stroked rect inside the chip's slot: {framed:?}");
}

/// A focused account chip is ringed round its painted box, not its larger slot.
#[test]
fn account_chip_focus_ring_hugs_its_text() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = compact_bar("bar-chip-focus");
    h.remove_cursor();
    h.get_by_role_and_label(Role::Button, "Test Main · Personal").focus();
    h.run_steps(2);
    let chip = button_rect(&h, "Test Main · Personal");
    let ring: Vec<_> = super::visual_tests::rects(&h).into_iter().filter(|r| r.stroke.color == crate::ui::theme::FOCUS && r.stroke.width == 2.0 && chip.contains(r.rect.center())).collect();
    assert_eq!(ring.len(), 1, "one focus ring on the chip");
    // The ring is drawn 2 pt out from the box it is round.
    let painted = ring[0].rect.shrink(2.0);
    assert!(chip.contains_rect(painted), "round a box inside the slot: {painted:?} in {chip:?}");
    assert!(painted.height() < chip.height() - 1.0, "it hugs the painted box (two lines: nearly the slot): {painted:?} in {chip:?}");
}

/// The chip is read out with the state of the ui it is in, as Save is (a disabled bar is
/// disabled for assistive tech too).
#[test]
fn account_chip_reports_the_bars_enabled_state() {
    use crate::ui::session_bar::{bar, Bar};
    let chip = |name: &str| crate::ui::session_bar::ChipLabel::one_line(name.into());
    let chip_disabled = |enabled: bool| {
        let mut h = egui_kittest::Harness::new_ui(move |ui| {
            ui.add_enabled_ui(enabled, |ui| bar(ui, &Bar { account: &chip("Test Main"), open: true, others: &[], changes: 0, blocker: None, undo: false, busy: false, back: true }));
        });
        h.run();
        h.get_by_role_and_label(Role::Button, "Test Main").accesskit_node().is_disabled()
    };
    assert!(!chip_disabled(true), "enabled with its bar");
    assert!(chip_disabled(false), "disabled with its bar");
}

// ---- The account chip on two lines (ACC-M1) --------------------------------------------

/// The painted texts inside the chip read `label`: line 1 (with the arrow), then line 2.
fn chip_lines(h: &AppHarness, label: &str) -> (String, String) {
    let chip = button_rect(h, label).expand(0.5);
    let mut t: Vec<_> = super::visual_tests::texts(h, |_| true)
        .into_iter()
        .filter(|t| chip.contains_rect(egui::Rect::from_min_size(t.pos, t.galley.size())))
        .collect();
    t.sort_by(|a, b| a.pos.y.total_cmp(&b.pos.y));
    let t: Vec<String> = t.iter().map(|t| t.galley.rows.iter().map(|r| r.text()).collect()).collect();
    assert_eq!(t.len(), 2, "two lines in the chip: {t:?}");
    (t[0].clone(), t[1].clone())
}

/// A 360x800 phone with the phone's touch size, `pct` picked as its Interface size.
fn phone_360(tag: &str, pct: u16, fs: Arc<MemFs>, l: Layout) -> AppHarness {
    let mut h = with_app(egui_kittest::Harness::builder().with_size(vec2(360.0, 800.0)), tag);
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    // After the first read, which loads the saved settings.
    h.state_mut().as_mut().unwrap().display.settings.ui_scale = Some(pct);
    h.run_steps(3);
    h
}

/// The open Test Main's chip beside Undo and one change: the profile whole, the name whole
/// or cut with "…", and nothing overlapping.
fn assert_profile_whole(h: &AppHarness) {
    let (name, place) = chip_lines(h, "Test Main · Personal");
    assert_eq!(place, "Personal");
    let name = name.strip_suffix(" \u{23f7}").expect("the arrow is on line 1");
    assert!(name == "Test Main" || name.ends_with('\u{2026}'), "{name:?}");
    let chip = button_rect(h, "Test Main · Personal");
    let (count, undo) = (button_rect(h, "• 1 change"), button_rect(h, "Undo"));
    assert!(chip.left() >= -0.5 && chip.right() <= undo.left().min(count.left()) + 0.5, "{chip:?} {undo:?}");
    assert!(chip.height() <= crate::ui::theme::TOUCH + 0.5, "{chip:?}");
}

/// 125 % picked on a 360 dp phone is fitted to the largest step it offers, 110 % (327 pt);
/// the narrowest screen any step leaves is [`crate::ui::layout::MIN_SCALED_WIDTH`].
#[test]
fn profile_line_is_never_cut_at_360_125() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let (fs, l) = accounts_fs();
    let mut h = phone_360("chip-360-125", 125, fs, l);
    assert_eq!(h.ctx.zoom_factor(), 1.1);
    open_main_game(&mut h);
    edit(&mut h);
    show(&mut h, Screen::Bank);
    assert_profile_whole(&h);
    h.set_size(vec2(crate::ui::layout::MIN_SCALED_WIDTH, 700.0));
    h.run_steps(3);
    assert!(h.ctx.content_rect().width() <= crate::ui::layout::MIN_SCALED_WIDTH + 0.5);
    assert_profile_whole(&h);
}

#[test]
fn two_profiles_differ_in_the_chip() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let (fs, l) = accounts_fs();
    // The same account on the second profile too.
    let work = AccountId::new(Place::U10, &main_id().id);
    for k in [FileKind::Preferences2, FileKind::EntrySwaps] {
        let bytes = fs.get(&game_file(&l, k)).unwrap();
        fs.put(&work.base(&l).unwrap().join(k.file_name()).to_string_lossy().replace('\\', "/"), &bytes);
    }
    let mut h = phone_360("chip-two-profiles", 100, fs, l);
    open_main_game(&mut h);
    assert_eq!(chip_lines(&h, "Test Main · Personal").1, "Personal");
    show(&mut h, Screen::Accounts);
    press_label(&mut h, "Open Test Main · Work");
    wait_idle(&mut h);
    show(&mut h, Screen::Bank);
    assert_eq!(chip_lines(&h, "Test Main · Work").1, "Work");
}

/// On the desktop the two lines are taller than a control: the bar grows to hold them,
/// within the touch slot's 48, and stays one row with the tabs.
#[test]
fn chip_fits_the_bar_at_desktop() {
    let (fs, l) = accounts_fs();
    let mut h = with_app(egui_kittest::Harness::builder().with_size(vec2(1280.0, 800.0)), "chip-desktop");
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    open_main_game(&mut h);
    edit(&mut h);
    show(&mut h, Screen::Bank);
    let chip = button_rect(&h, "Test Main · Personal");
    assert!(chip.height() <= crate::ui::theme::TOUCH, "{chip:?}");
    assert_eq!(chip_lines(&h, "Test Main · Personal").1, "Personal");
    let tab = button_rect(&h, "Ground items");
    for l in ["Test Main · Personal", "• 1 change", "Save"] {
        let r = button_rect(&h, l);
        assert!((r.center().y - tab.center().y).abs() < 1.0, "{l} on the tabs' row, centred: {r:?} {tab:?}");
    }
}

// ---- A copy or a folder is named as one (ACC-M2) ---------------------------------------

/// What Test Main's copy in `current/` is read out as, its files last written at
/// [`copy_time`].
const COPY_CHIP: &str = "Copy 17 Dec 12:58 · Test Main · Personal · not the live game";

/// 17 Dec 12:58, local time, this year.
fn copy_time() -> std::time::SystemTime {
    use chrono::{Datelike, TimeZone};
    chrono::Local.with_ymd_and_hms(chrono::Local::now().year(), 12, 17, 12, 58, 0).unwrap().into()
}

/// Makes Test Main's copy in `current/` (each file; one written two minutes before the
/// newest, at [`copy_time`]) and opens it.
fn open_main_copy(h: &mut AppHarness, fs: &MemFs, l: &Layout) {
    super::accounts_tests::make_copies(h, fs, l);
    for (i, k) in FileKind::ALL.into_iter().enumerate() {
        let p = l.current_path(&main_id(), k).to_string_lossy().replace('\\', "/");
        let earlier = std::time::Duration::from_secs(if i == 0 { 120 } else { 0 });
        fs.set_modified(&p, copy_time() - earlier);
    }
    super::accounts_tests::open_copy_folder(h, l, &main_id());
}

/// The painted texts inside the chip labelled `label`, top first.
fn chip_texts(h: &AppHarness, label: &str) -> Vec<egui::epaint::TextShape> {
    let chip = button_rect(h, label).expand(0.5);
    let mut t: Vec<_> = super::visual_tests::texts(h, |_| true)
        .into_iter()
        .filter(|t| chip.contains_rect(egui::Rect::from_min_size(t.pos, t.galley.size())))
        .collect();
    t.sort_by(|a, b| a.pos.y.total_cmp(&b.pos.y));
    t
}

/// The inks of a painted text's sections (the shape's own where a section has none).
fn inks(t: &egui::epaint::TextShape) -> Vec<egui::Color32> {
    t.galley.job.sections.iter().map(|s| if s.format.color == egui::Color32::PLACEHOLDER { t.fallback_color } else { s.format.color }).collect()
}

#[test]
fn snapshot_session_has_its_own_chip() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("chip-copy", fs.clone(), l.clone());
    open_main_copy(&mut h, &fs, &l);
    show(&mut h, Screen::Bank);
    assert_eq!(app(&h).ctl.open_label(&app(&h).ws), COPY_CHIP);
    assert!(h.query_by_role_and_label(Role::Button, COPY_CHIP).is_some(), "the chip is read out so");
    assert_eq!(chip_lines(&h, COPY_CHIP), ("Copy 17 Dec 12:58 \u{23f7}".to_string(), "Test Main · Personal · not the live game".to_string()));
    let t = chip_texts(&h, COPY_CHIP);
    assert!(inks(&t[1]).iter().all(|&c| c == crate::ui::theme::WARNING), "line 2 in the warning colour: {:?}", inks(&t[1]));
    assert!(inks(&t[0]).iter().all(|&c| c == crate::ui::theme::TEXT), "line 1 as ever: {:?}", inks(&t[0]));
}

#[test]
fn back_to_the_live_game_opens_the_account() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("chip-back-live", fs.clone(), l.clone());
    open_main_copy(&mut h, &fs, &l);
    show(&mut h, Screen::Bank);
    press_button(&mut h, COPY_CHIP);
    h.run_steps(2);
    // The menu, headed by the copy: back to the live game first, then the others.
    let back = points(&h, h.get_by_role_and_label(Role::Button, "Back to the live game").rect());
    let open = points(&h, h.get_by_role_and_label(Role::Label, COPY_CHIP).rect());
    let other = points(&h, h.get_by_role_and_label(Role::Button, "Test Alt · Work").rect());
    assert!(open.top() < back.top() && back.top() < other.top(), "the heading, then first: {open:?} {back:?} {other:?}");
    press_button(&mut h, "Back to the live game");
    wait_idle(&mut h);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.source, SaveTarget::Game(main_id()));
    assert_eq!(app(&h).ctl.open_label(&app(&h).ws), "Test Main · Personal");
    assert_eq!(app(&h).screen, Screen::Bank, "the screen stays");
    // With an unsaved change in the copy, the switch question comes first.
    super::accounts_tests::open_copy_folder(&mut h, &l, &main_id());
    edit(&mut h);
    show(&mut h, Screen::Bank);
    press_button(&mut h, COPY_CHIP);
    h.run_steps(2);
    press_button(&mut h, "Back to the live game");
    h.run_steps(2);
    assert!(modal_open(&h), "the unsaved-changes question");
    assert!(h.query_by_label(&format!("{COPY_CHIP} has unsaved changes")).is_some(), "naming the copy as the chip does");
    assert!(h.query_by_role_and_label(Role::Button, "Discard and open").is_some());
    assert_eq!(app(&h).ctl.open_label(&app(&h).ws), COPY_CHIP, "not switched yet");
    press_button(&mut h, "Discard and open");
    wait_idle(&mut h);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.source, SaveTarget::Game(main_id()));
}

/// A folder of game files opened with Open folder…: `/tmp/mine` (a game file in it).
fn open_mine(h: &mut AppHarness, fs: &MemFs, l: &Layout, name: &str) {
    let dir = Path::new("/tmp").join(name);
    let bytes = fs.get(&game_file(l, FileKind::EntrySwaps)).unwrap();
    fs.put(&format!("/tmp/{name}/entryswaps.dat"), &bytes);
    let (target, layout) = SaveTarget::for_folder(&dir, Some(&l.sync_dir), None).unwrap();
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.open_for_test(&a.ws, target, layout);
    wait_idle(h);
}

#[test]
fn folder_session_names_its_folder() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("chip-folder", fs.clone(), l.clone());
    open_mine(&mut h, &fs, &l, "mine");
    show(&mut h, Screen::Bank);
    let label = "mine/ · Folder · not the live game";
    assert_eq!(app(&h).ctl.open_label(&app(&h).ws), label);
    assert_eq!(chip_lines(&h, label), ("mine/ \u{23f7}".to_string(), "Folder · not the live game".to_string()));
    assert!(inks(&chip_texts(&h, label)[1]).iter().all(|&c| c == crate::ui::theme::WARNING), "line 2 in the warning colour");
    // Back to the live game closes it: there is no account of its own to open.
    press_button(&mut h, label);
    h.run_steps(2);
    press_button(&mut h, "Back to the live game");
    h.run_steps(3);
    assert!(app(&h).ws.is_none(), "closed");
    assert!(h.query_by_role_and_label(Role::Button, "No account open").is_some());
    // With an unsaved change, it asks first.
    open_mine(&mut h, &fs, &l, "mine");
    edit(&mut h);
    press_button(&mut h, label);
    h.run_steps(2);
    press_button(&mut h, "Back to the live game");
    h.run_steps(2);
    assert!(modal_open(&h), "the unsaved-changes question");
    assert!(h.query_by_label(&format!("{label} has unsaved changes")).is_some());
    press_button(&mut h, "Cancel");
    h.run_steps(2);
    assert!(app(&h).ws.is_some(), "Cancel keeps it open");
    press_button(&mut h, label);
    h.run_steps(2);
    press_button(&mut h, "Back to the live game");
    h.run_steps(2);
    press_button(&mut h, "Discard and close");
    h.run_steps(3);
    assert!(app(&h).ws.is_none(), "closed, its change dropped");
}

/// Task 4 review: a long name beside Undo and a change: line 1 is cut with "…", line 2
/// stays whole — the live profile, beside Undo, and a folder's "Folder · not the live
/// game" on the chip's own row (a name too long for even that row), at 360 dp / 125 %
/// (fitted to 110 %, 327 pt).
#[test]
fn a_long_name_is_cut_on_line_1_only() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let (fs, l) = accounts_fs();
    let mut h = phone_360("chip-long-360", 125, fs.clone(), l.clone());
    assert_eq!(h.ctx.zoom_factor(), 1.1);
    let long = format!("{} 6789 · Personal", super::accounts_tests::LONG);
    press_label(&mut h, &format!("Open {long}"));
    wait_idle(&mut h);
    edit(&mut h);
    show(&mut h, Screen::Bank);
    let (name, place) = chip_lines(&h, &long);
    assert!(name.ends_with("\u{2026} \u{23f7}"), "line 1 cut: {name:?}");
    assert_eq!(place, "Personal");
    assert_clear_of_undo(&h, &long);
    assert!(same_row(&h, &long, "Undo"), "a live chip stays beside Undo");
    let name = "a-folder-with-a-very-very-long-name-indeed";
    open_mine(&mut h, &fs, &l, name);
    edit(&mut h);
    show(&mut h, Screen::Bank);
    let label = format!("{name}/ · Folder · not the live game");
    let (line1, place) = chip_lines(&h, &label);
    assert!(line1.ends_with("\u{2026} \u{23f7}"), "line 1 cut: {line1:?}");
    assert_eq!(place, "Folder · not the live game");
    assert!(!same_row(&h, &label, "Undo"), "on its own row");
    assert_clear_of_undo(&h, &label);
}

/// A copy's chip at 360 dp / 125 % (327 pt). With nothing to undo it fits beside Save:
/// only the account may be cut (C8), the profile and "not the live game" whole. Beside
/// Undo and a change it can't read whole, so it has a full-width row of its own under
/// them: both lines whole (the account cut only if still needed), nothing overlapping.
#[test]
fn a_copys_line_2_at_360_125() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let (fs, l) = accounts_fs();
    let mut h = phone_360("chip-copy-360", 125, fs.clone(), l.clone());
    assert_eq!(h.ctx.zoom_factor(), 1.1);
    open_main_copy(&mut h, &fs, &l);
    show(&mut h, Screen::Bank);
    let tail = "Personal · not the live game";
    let c8 = |place: &str| place == format!("Test Main · {tail}") || place == tail || place.ends_with(&format!("\u{2026} · {tail}"));
    let (line1, place) = chip_lines(&h, COPY_CHIP);
    assert_eq!(line1, "Copy 17 Dec 12:58 \u{23f7}");
    assert!(c8(&place), "{place:?}");
    assert!(same_row(&h, COPY_CHIP, "Save"), "beside Save");
    let (chip, save) = (button_rect(&h, COPY_CHIP), button_rect(&h, "Save"));
    assert!(chip.right() <= save.left() + 0.5, "{chip:?} {save:?}");
    edit(&mut h);
    let (line1, place) = chip_lines(&h, COPY_CHIP);
    assert_eq!(line1, "Copy 17 Dec 12:58 \u{23f7}");
    assert!(c8(&place) && place.ends_with("not the live game"), "{place:?}");
    assert!(inks(&chip_texts(&h, COPY_CHIP)[1]).iter().all(|&c| c == crate::ui::theme::WARNING));
    let chip = button_rect(&h, COPY_CHIP);
    let undo = button_rect(&h, "Undo");
    assert!(chip.top() >= undo.bottom() - 0.5, "its own row, under Undo: {chip:?} {undo:?}");
    assert!(chip.left() >= -0.5 && chip.right() <= h.ctx.content_rect().right() + 0.5, "{chip:?}");
    assert_clear_of_undo(&h, COPY_CHIP);
    for b in ["Undo", "• 1 change", "Save"] {
        assert!(same_row(&h, "Undo", b), "{b} with Undo");
    }
}

/// Whether the buttons named `a` and `b` share a row (their centres level).
fn same_row(h: &AppHarness, a: &str, b: &str) -> bool {
    (button_rect(h, a).center().y - button_rect(h, b).center().y).abs() < 1.0
}

/// The chip labelled `label`, Undo, one change and Save: on screen, none overlapping.
fn assert_clear_of_undo(h: &AppHarness, label: &str) {
    let names = [label, "Undo", "• 1 change", "Save"];
    let rects: Vec<Rect> = names.iter().map(|n| button_rect(h, n)).collect();
    assert!(rects[0].left() >= -0.5, "{label}: {:?}", rects[0]);
    for (i, a) in rects.iter().enumerate() {
        for (j, b) in rects.iter().enumerate().skip(i + 1) {
            assert!(!a.shrink(0.5).intersects(b.shrink(0.5)), "{} and {} overlap: {a:?} {b:?}", names[i], names[j]);
        }
    }
}

/// While a job runs the chip's menu offers no "Back to the live game" (as it offers no
/// other account): it would start a job over the running one.
#[test]
fn back_to_the_live_game_waits_for_a_job() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("chip-back-busy", fs.clone(), l.clone());
    open_main_copy(&mut h, &fs, &l);
    show(&mut h, Screen::Bank);
    let hold = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    h.run_steps(2);
    press_button(&mut h, COPY_CHIP);
    h.run_steps(2);
    assert!(account_menu_open(&h), "the menu is open");
    assert!(h.query_by_role_and_label(Role::Button, "Back to the live game").is_none(), "not offered while a job runs");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    drop(hold);
    wait_idle(&mut h);
    press_button(&mut h, COPY_CHIP);
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::Button, "Back to the live game").is_some(), "offered again once it ended");
}

/// A folder with a change: Back to the live game, then "Save first": saved, then closed.
#[test]
fn back_to_the_live_game_saves_first_then_closes() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("chip-back-save", fs.clone(), l.clone());
    open_mine(&mut h, &fs, &l, "mine");
    let before = fs.get("/tmp/mine/entryswaps.dat").unwrap();
    edit(&mut h);
    let label = "mine/ · Folder · not the live game";
    press_button(&mut h, label);
    h.run_steps(2);
    press_button(&mut h, "Back to the live game");
    h.run_steps(2);
    press_button(&mut h, "Save first");
    // An account the game made meanwhile: the accounts are read again after it all.
    let new = AccountId::new(Place::U10, "33333333333333333");
    let prefs = new.base(&l).unwrap().join(FileKind::Preferences2.file_name()).to_string_lossy().replace('\\', "/");
    fs.put(&prefs, &super::accounts_tests::prefs_named("Brand New"));
    wait_idle(&mut h);
    h.run_steps(2);
    assert_ne!(fs.get("/tmp/mine/entryswaps.dat").unwrap(), before, "saved");
    assert!(app(&h).ws.is_none(), "then closed");
    wait_idle(&mut h);
    show(&mut h, Screen::Accounts);
    // Listed (by its id: its name is read in a later job).
    assert!(h.query_by_label("Open \u{2026} 3333 · Work").is_some(), "the accounts were read again");
}

/// "Save first" whose save fails (its folder can't be written): nothing is closed, the
/// change is kept.
#[test]
fn back_to_the_live_game_keeps_the_session_when_the_save_fails() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("chip-back-save-fails", fs.clone(), l.clone());
    open_mine(&mut h, &fs, &l, "mine");
    edit(&mut h);
    fs.fail_writes_under("/tmp/mine");
    let label = "mine/ · Folder · not the live game";
    press_button(&mut h, label);
    h.run_steps(2);
    press_button(&mut h, "Back to the live game");
    h.run_steps(2);
    press_button(&mut h, "Save first");
    wait_idle(&mut h);
    h.run_steps(3);
    let ws = app(&h).ws.as_ref().expect("still open");
    assert!(!ws.session.dirty().is_empty(), "the change is kept");
}

/// "Discard and close" drops the session's draft with its change.
#[test]
fn back_to_the_live_game_discard_drops_the_draft() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("chip-back-draft", fs.clone(), l.clone());
    open_mine(&mut h, &fs, &l, "mine");
    edit(&mut h);
    let source = app(&h).ws.as_ref().unwrap().session.source.clone();
    let draft = crate::drafts::dir_for(&app(&h).cache_dir).join(crate::drafts::file_name_of(&source));
    // Written as the window's close does.
    eframe::App::on_exit(h.state_mut().as_mut().unwrap());
    assert!(draft.exists(), "a draft of the change");
    let label = "mine/ · Folder · not the live game";
    press_button(&mut h, label);
    h.run_steps(2);
    press_button(&mut h, "Back to the live game");
    h.run_steps(2);
    press_button(&mut h, "Discard and close");
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(app(&h).ws.is_none(), "closed");
    assert!(!draft.exists(), "its draft is gone");
}
