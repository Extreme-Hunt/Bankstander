//! The session bar (UX step 2, "live-first"): the open account, its change count and a
//! Save with no confirm on every screen; the change sheet, the job strip and toasts.
//! Driven headless with egui_kittest on an in-memory phone layout.

use super::accounts_tests::{accounts_fs, phone_on};
use super::*;
use crate::session::Area;
use eframe::egui::accesskit::Role;

fn main_id() -> AccountId {
    AccountId::fixture(Place::U0)
}

/// The main account's game file `k`, as the in-memory folders name it.
fn game_file(l: &Layout, k: FileKind) -> String {
    main_id().base(l).unwrap().join(k.file_name()).to_string_lossy().replace('\\', "/")
}

fn open_main_game(h: &mut AppHarness) {
    press_label(h, "Open Test Main · u0 game folder");
    wait_idle(h);
}

/// One edit, counted as the swaps screen counts it: the first swap line goes.
fn edit(h: &mut AppHarness) {
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    s.swaps_mut().unwrap().lines.remove(0);
    s.note_edit(Area::Swaps);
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
    assert!(h.query_by_role_and_label(Role::Button, "Test Main · u0 game").is_some(), "the account chip");
    assert!(h.query_by_label_contains("● ").is_none(), "no count without changes");
    edit(&mut h);
    assert!(h.query_by_label("● 1 change").is_some());
    edit(&mut h);
    assert!(h.query_by_label("● 2 changes").is_some());
    // The chip goes to the accounts.
    h.state_mut().as_mut().unwrap().screen = Screen::Bank;
    h.run_steps(2);
    press_button(&mut h, "Test Main · u0 game");
    assert_eq!(app(&h).screen, Screen::Sync);
    h.state_mut().as_mut().unwrap().ws = None;
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::Button, "No account open").is_some());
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
    let hhmm = text.strip_prefix("Saved to the game · backup ").unwrap();
    assert!(hhmm.len() == 5 && hhmm.as_bytes()[2] == b':', "{text:?}");
    assert!(h.query_by_role_and_label(Role::Button, "Restore").is_some(), "with Restore");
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
    assert_eq!(app(&h).sync.save_blocker(&app(&h).ws).as_deref(), Some("Nothing to save"));
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    s.swaps_mut().unwrap().lines[0].options[0] = "a,b".into();
    s.note_edit(Area::Swaps);
    h.run_steps(2);
    assert!(!button_enabled(&h, "Save"), "can't be written");
    press_button(&mut h, "● 1 change");
    h.run_steps(2);
    assert!(h.query_by_label("Swaps: 1").is_some(), "the changes per area");
    assert!(h.query_by_label_contains("Can't save: ").is_some(), "the sheet says why");
    let why = app(&h).sync.save_blocker(&app(&h).ws).unwrap();
    assert!(!why.contains("a,b"), "the user's text is not quoted: {why}");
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
    assert!(h.query_by_role_and_label(Role::Button, "Force close").is_some());
    h.run_steps(100);
    assert!(h.query_by_label("Not saved: the game is running").is_some(), "still there after 10 s");
    fs.set_running(false);
    press_button(&mut h, "Retry");
    wait_idle(&mut h);
    assert_ne!(fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap(), before, "written on Retry");
    assert!(h.query_by_label("Not saved: the game is running").is_none(), "the toast went");
}

#[test]
fn job_strip_on_every_screen() {
    let mut h = harness("bar-job-strip", vec2(412.0, 915.0));
    wait_idle(&mut h);
    let held = h.state_mut().as_mut().unwrap().sync.start_held_job_for_test();
    for screen in [Screen::Swaps, Screen::Bank, Screen::Ground, Screen::Sync] {
        h.state_mut().as_mut().unwrap().screen = screen;
        h.run_steps(2);
        assert!(h.query_by_label("Holding…").is_some(), "{screen:?}: the strip");
    }
    drop(held);
    wait_idle(&mut h);
    assert!(h.query_by_label("Holding…").is_none(), "gone when the job ends");
}

#[test]
fn change_sheet_discard_is_danger() {
    let mut h = harness("bar-sheet-discard", vec2(412.0, 915.0));
    wait_idle(&mut h);
    edit(&mut h);
    press_button(&mut h, "● 1 change");
    h.run_steps(2);
    assert!(h.query_by_label("Swaps: 1").is_some());
    press_button(&mut h, "Discard");
    h.run_steps(3);
    let cancel = h.query_all_by_role_and_label(Role::Button, "Cancel").last().expect("the confirm");
    assert!(cancel.accesskit_node().is_focused(), "Cancel has focus");
    assert!(h.query_by_label_contains("Discard unsaved changes to ").is_some());
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.query_by_label("Cancel").is_none(), "closed");
    assert!(!dirty(&h).is_empty(), "Enter cancelled");
}
