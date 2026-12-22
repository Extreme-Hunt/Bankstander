//! The last of the old wording (UX step 2, task 9): no screen, menu, dialog or toast says
//! Pull, Push, current/, u0, u10, Game folder, Alt swaps or Sync screen. Driven headless
//! with egui_kittest on an in-memory phone layout.

use super::accounts_tests::{accounts_fs, dismiss_failed_toasts, open_copy, open_game, phone_on, show, show_results};
use super::*;
use eframe::egui::accesskit::Role;

/// The old words, case-sensitive.
const OLD: [&str; 9] = ["Pull", "Push", "current/", "u0", "u10", "Game folder", "game folder", "Alt swaps", "Sync screen"];
/// The old verbs, in any case.
const OLD_ANY_CASE: [&str; 2] = ["pushed", "pulled"];

/// Every AccessKit label and value in the last frame.
fn texts(h: &AppHarness) -> Vec<String> {
    let mut v = Vec::new();
    for n in h.query_all_by(|_| true) {
        let a = n.accesskit_node();
        v.extend(a.label());
        v.extend(a.value());
    }
    v
}

/// The lines of every run in Results, which may keep the account keys (u0, u10).
fn result_lines(h: &AppHarness) -> Vec<String> {
    let s = &app(h).ctl;
    (0..s.log_len_for_test()).flat_map(|i| s.run_lines_for_test(i)).collect()
}

/// A full path on disk (a folder or file shown as it is), or a folder shown from the
/// sync folder (no spaces, ending in "/", as "sync/osrs_backups/u0-…/"; not a label such
/// as "NPC/object"): its folder names are not wording.
fn is_path(t: &str) -> bool {
    t.starts_with('/') || t.get(1..3) == Some(":\\") || (t.ends_with('/') && !t.contains(' '))
}

#[test]
fn paths_are_paths_and_labels_are_not() {
    for t in ["/tmp/x/sync/", "C:\\Users\\x", "sync/osrs_backups/u0-5555555555555555555/"] {
        assert!(is_path(t), "{t}");
    }
    for t in ["NPC/object", "Bank/Withdraw", "u0/u10 moved"] {
        assert!(!is_path(t), "{t}");
    }
}

/// What the last frame shows of the old words, as "scene: word in text".
fn old_words(h: &AppHarness, scene: &str, out: &mut Vec<String>) {
    let results = result_lines(h);
    for t in texts(h) {
        let keys_allowed = is_path(&t) || results.iter().any(|r| !r.is_empty() && t.contains(r.as_str()));
        for w in OLD {
            let key = matches!(w, "u0" | "u10" | "current/");
            if t.contains(w) && !(key && keys_allowed) {
                out.push(format!("{scene}: {w:?} in {t:?}"));
            }
        }
        let lower = t.to_lowercase();
        for w in OLD_ANY_CASE {
            if lower.contains(w) {
                out.push(format!("{scene}: {w:?} in {t:?}"));
            }
        }
    }
}

/// Closes the top dialog with its Cancel, Close or Done.
fn close_dialog(h: &mut AppHarness) {
    for b in ["Cancel", "Close", "Done"] {
        if let Some(n) = h.query_all_by_role_and_label(Role::Button, b).last() {
            let at = points(h, n.rect()).center();
            click(h, at, PointerButton::Primary);
            h.run_steps(3);
            return;
        }
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
}

/// The plain screens, both swap files and Settings (with Results), at the harness's size.
fn plain_screens(h: &mut AppHarness, size: &str, out: &mut Vec<String>) {
    for (screen, name) in [(Screen::Accounts, "accounts"), (Screen::Swaps, "swaps"), (Screen::Bank, "bank"), (Screen::Ground, "ground"), (Screen::Settings, "settings")] {
        show(h, screen);
        if screen == Screen::Settings {
            show_results(h);
        }
        h.run_steps(2);
        old_words(h, &format!("{size} {name}"), out);
        if screen == Screen::Swaps {
            press_label(h, "Shift-click swaps file");
            h.run_steps(2);
            old_words(h, &format!("{size} shift-click swaps"), out);
            press_label(h, "Swaps file");
            h.run_steps(2);
        }
    }
}

#[test]
fn visible_text_has_no_old_words() {
    let mut out = Vec::new();
    let (fs, l) = accounts_fs();
    // A backup, so the card's ⋯ has Backups….
    fs.put(&super::accounts_tests::backup_file(&l, &AccountId::fixture(Place::U0), "2026-12-05_10-00-00Z/entryswaps.dat"), b"x");
    let mut h = phone_on("wording-phone", fs.clone(), l.clone());
    old_words(&h, "accounts before opening", &mut out);
    open_game(&mut h, "Test Main · Personal");
    plain_screens(&mut h, "phone", &mut out);
    // New swap, with its menu tabs.
    show(&mut h, Screen::Swaps);
    h.state_mut().as_mut().unwrap().menus.index = Some(std::sync::Arc::new(super::sample_menus(2778)));
    super::swaps_tests::guided_add(&mut h, "Ardougne cloak 3");
    old_words(&h, "new swap", &mut out);
    // A card's ⋯ menu, then Backups… and the Copy dialog.
    show(&mut h, Screen::Accounts);
    dismiss_failed_toasts(&mut h);
    press_label(&mut h, "More for Test Main · Personal");
    h.run_steps(2);
    old_words(&h, "more menu", &mut out);
    press_button(&mut h, "Backups\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    old_words(&h, "backups", &mut out);
    close_dialog(&mut h);
    open_copy(&mut h, "Test Main · Personal");
    h.run_steps(2);
    old_words(&h, "copy dialog", &mut out);
    close_dialog(&mut h);
    // A failure toast: Save while the game runs, and the force close it offers.
    show(&mut h, Screen::Accounts);
    let w = h.state_mut().as_mut().unwrap().ws.as_mut().unwrap();
    crate::test_support::edit_prefs(&mut w.session, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().push("Wording test".into());
    });
    h.run_steps(2);
    fs.set_running(true);
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_label("Not saved: the game is running").is_some(), "the toast");
    old_words(&h, "game running toast", &mut out);
    press_button(&mut h, crate::controller::FORCE_CLOSE);
    h.run_steps(3);
    old_words(&h, "force close", &mut out);
    close_dialog(&mut h);
    show_results(&mut h);
    old_words(&h, "settings after a refusal", &mut out);
    fs.set_running(false);
    // A settings file the editor doesn't understand: Bank and Ground items say so.
    let a = h.state_mut().as_mut().unwrap();
    a.ws.as_mut().unwrap().session.set_prefs_for_test(crate::session::Parsed::Locked("unknown version 6".into()));
    a.session_changed();
    for (screen, name) in [(Screen::Bank, "bank (not understood)"), (Screen::Ground, "ground (not understood)")] {
        show(&mut h, screen);
        assert!(h.query_by_label_contains("is not understood").is_some(), "{name}: said so");
        old_words(&h, name, &mut out);
    }
    // Desktop size, once: the plain screens.
    let mut d = harness("wording-desktop", vec2(1280.0, 800.0));
    let a = d.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    wait_idle(&mut d);
    open_game(&mut d, "Test Main · Personal");
    plain_screens(&mut d, "desktop", &mut out);
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// A settings file in a version the editor doesn't know: the question, then (Not now) the
/// read-only strip on Bank and Ground items, plain and without the old words. The account
/// keeps its name.
#[test]
fn version_question_and_read_only_strip_have_no_old_words() {
    let mut out = Vec::new();
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut v6 = super::accounts_tests::prefs_named("Test Main");
    v6[0] = 6;
    fs.put(&format!("{}/preferences2.dat", main.base(&l).unwrap().to_string_lossy().replace('\\', "/")), &v6);
    let mut h = phone_on("wording-versions", fs, l);
    open_game(&mut h, "Test Main · Personal");
    assert!(h.query_by_label("preferences2.dat in Test Main · Personal is version 6; Bankstander knows version 5.").is_some(), "asked");
    assert!(h.query_by_label("It reads cleanly. A backup is made before every save.").is_some());
    old_words(&h, "version question", &mut out);
    press_button(&mut h, "Not now");
    h.run_steps(2);
    for (screen, name) in [(Screen::Bank, "bank (read only)"), (Screen::Ground, "ground (read only)")] {
        show(&mut h, screen);
        assert!(h.query_by_label("Read only: preferences2.dat is version 6; Bankstander knows version 5.").is_some(), "{name}: said so");
        old_words(&h, name, &mut out);
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}
