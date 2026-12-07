//! Accounts on the Sync screen (Task 12h): the open list, Pull, the Push dialog and its
//! confirm, and names read in a background job. Driven headless with egui_kittest
//! (synthetic input into the app's own queue only) on an in-memory phone layout.

use super::*;
use eframe::egui::accesskit::{Role, Toggled};
use osrs_formats::{Prefs, Value};
use osrs_sync::SaveTarget;
use std::sync::Arc;

const PREFS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat");
const SWAPS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swaps_u0.dat");
const SWAPS_ALT: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swapsalt_u0.dat");

/// A long name, shared by two accounts (so both also show their last 4 digits).
pub(super) const LONG: &str = "Wwwwwwwwwwww Wwwwwwww";

pub(super) fn alt_u0() -> AccountId {
    AccountId::new(Place::U0, "1234567890123456789")
}

pub(super) fn alt_u10() -> AccountId {
    AccountId::new(Place::U10, "98765432109876543")
}

/// Four phone accounts and their names, as found (by profile, then id): two per profile,
/// two sharing a long name.
pub(super) fn four() -> Vec<(AccountId, &'static str)> {
    vec![
        (alt_u0(), LONG),
        (AccountId::fixture(Place::U0), "Test Main"),
        (alt_u10(), LONG),
        (AccountId::fixture(Place::U10), "Test Alt"),
    ]
}

/// How the four are shown, in the same order.
pub(super) fn four_labels() -> Vec<String> {
    vec![format!("{LONG} 6789 · u0"), "Test Main · u0".into(), format!("{LONG} 6543 · u10"), "Test Alt · u10".into()]
}

/// The u0 fixture's preferences2.dat with the account name `name`.
pub(super) fn prefs_named(name: &str) -> Vec<u8> {
    let mut p = Prefs::parse(PREFS).unwrap();
    p.set(osrs_sync::accounts::NAME_KEY, Value::Str(name.into()));
    p.to_bytes().unwrap()
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn game_file(l: &Layout, a: &AccountId, k: FileKind) -> String {
    format!("{}/{}", norm(&a.base(l).unwrap()), k.file_name())
}

/// The four accounts' game folders on the phone layout: named prefs and the fixture
/// swaps; only the main u0 account has entryswapsalt.dat.
fn accounts_fs() -> (Arc<MemFs>, Layout) {
    let fs = MemFs::new();
    let l = Layout::android_default();
    for (a, name) in four() {
        fs.put(&game_file(&l, &a, FileKind::Preferences2), &prefs_named(name));
        fs.put(&game_file(&l, &a, FileKind::EntrySwaps), SWAPS);
    }
    fs.put(&game_file(&l, &AccountId::fixture(Place::U0), FileKind::EntrySwapsAlt), SWAPS_ALT);
    (Arc::new(fs), l)
}

/// The phone's Sync screen (412x915) on `fs`, after its first account read.
fn phone_on(tag: &str, fs: Arc<MemFs>, l: Layout) -> AppHarness {
    let mut h = harness(tag, vec2(412.0, 915.0));
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.sync.set_phone_for_test();
    a.sync.use_fs_for_test(fs, l);
    a.sync.refresh_accounts(&ctx);
    wait_idle(&mut h);
    h
}

fn source(h: &AppHarness) -> SaveTarget {
    app(h).ws.as_ref().expect("a session").session.source.clone()
}

type Dialog = (Option<AccountId>, Vec<(AccountId, bool)>);

fn dialog(h: &AppHarness) -> Dialog {
    app(h).sync.push_dialog_for_test().expect("the push dialog is open")
}

fn all(ticked: bool) -> Vec<(AccountId, bool)> {
    four().into_iter().map(|(a, _)| (a, ticked)).collect()
}

/// Clicks the checkbox or radio labelled `label` (not a status line of the same text).
fn press_role(h: &mut AppHarness, role: Role, label: &str) {
    let n = h.query_all_by_role_and_label(role, label).next().unwrap_or_else(|| panic!("no {role:?} {label:?}"));
    let at = points(h, n.rect()).center();
    click(h, at, PointerButton::Primary);
    h.run_steps(2);
}

fn shown(h: &AppHarness, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

#[test]
fn open_list_shows_all_accounts_by_name() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-open", fs, l.clone());
    for label in four_labels() {
        assert!(shown(&h, &label), "{label} is listed");
        assert!(h.query_by_label(&format!("Open {label} game folder")).is_some(), "{label}: game folder");
        assert!(h.query_by_label(&format!("Open {label} copy")).is_some(), "{label}: current/ copy");
    }
    assert!(shown(&h, "Settings are per Jagex account: each account that logs in has its own swaps, bank tags and ground items."));
    press_label(&mut h, &format!("Open {LONG} 6789 · u0 game folder"));
    wait_idle(&mut h);
    assert!(matches!(source(&h), SaveTarget::Game(a) if a == alt_u0()));
    assert!(app(&h).ws.as_ref().unwrap().session.swaps().ok().is_some(), "its swaps are loaded");
    assert!(shown(&h, &format!("{LONG} 6789 · u0 game")), "the open account is named");
    press_label(&mut h, "Open Test Alt · u10 copy");
    wait_idle(&mut h);
    assert!(source(&h).is_current_of(&l, &AccountId::fixture(Place::U10)));
    assert!(shown(&h, "Test Alt · u10 copy"));
}

#[test]
fn push_dialog_targets_and_presets() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-push-dialog", fs, l);
    for old in ["Push each", "Push u0 -> both", "Push u10 -> both"] {
        assert!(h.query_by_label(old).is_none(), "{old} is gone");
    }
    press_label(&mut h, "Push…");
    h.run_steps(4);
    // It opens on "each to itself", every discovered account ticked.
    assert_eq!(dialog(&h), (None, all(true)));
    assert!(h.query_by_role_and_label(Role::RadioButton, "Each account's own copy").is_some());
    for label in four_labels() {
        assert!(h.query_by_role_and_label(Role::CheckBox, &label).is_some(), "target {label}");
        assert!(h.query_by_role_and_label(Role::RadioButton, &format!("{label} copy")).is_some(), "source {label}");
    }
    assert!(h.get_by_label("This account to all").accesskit_node().is_disabled(), "needs one account as the source");
    press_role(&mut h, Role::CheckBox, "Test Alt · u10");
    let mut want = all(true);
    want[3].1 = false;
    assert_eq!(dialog(&h), (None, want.clone()));
    let node = h.query_all_by_role_and_label(Role::CheckBox, "Test Alt · u10").next().unwrap();
    assert_eq!(node.accesskit_node().toggled(), Some(Toggled::False));
    press_role(&mut h, Role::RadioButton, "Test Main · u0 copy");
    let main = AccountId::fixture(Place::U0);
    assert_eq!(dialog(&h), (Some(main.clone()), want));
    press_label(&mut h, "This account to all");
    assert_eq!(dialog(&h), (Some(main), all(true)));
    press_label(&mut h, "Each to itself");
    assert_eq!(dialog(&h), (None, all(true)));
    // Nothing ticked: nothing to push.
    for label in four_labels() {
        press_role(&mut h, Role::CheckBox, &label);
    }
    assert_eq!(dialog(&h), (None, all(false)));
    assert!(h.get_by_label("Next").accesskit_node().is_disabled());
    press_label(&mut h, "Cancel");
    h.run_steps(2);
    assert!(app(&h).sync.push_dialog_for_test().is_none());
}

#[test]
fn push_confirm_lists_targets() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-push-confirm", fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    let main = AccountId::fixture(Place::U0);
    let choose = |h: &mut AppHarness| {
        press_label(h, "Push…");
        h.run_steps(4);
        press_role(h, Role::RadioButton, "Test Main · u0 copy");
        press_label(h, "This account to all");
        press_role(h, Role::CheckBox, "Test Alt · u10");
        press_label(h, "Next");
        h.run_steps(3);
    };
    choose(&mut h);
    assert!(shown(&h, "Push the Test Main · u0 copy to 3 accounts?"));
    let labels = four_labels();
    for t in &labels[..3] {
        for k in FileKind::ALL {
            let line = format!("Test Main · u0 copy -> {t}: {}", k.file_name());
            assert!(shown(&h, &line), "{line}");
        }
    }
    assert!(!h.query_all_by_label_contains("-> Test Alt · u10:").any(|_| true), "unticked: not listed");
    // Refused while the game runs: nothing is written.
    fs.set_running(true);
    press_label(&mut h, "Push");
    wait_idle(&mut h);
    assert!(shown(&h, "Refused: The game is running; close it first"));
    assert_eq!(fs.get(&game_file(&l, &alt_u10(), FileKind::EntrySwapsAlt)), None);
    fs.set_running(false);
    choose(&mut h);
    press_label(&mut h, "Push");
    wait_idle(&mut h);
    let copy = |k| fs.get(&norm(&l.current_path(&main, k))).unwrap();
    for t in [alt_u0(), alt_u10()] {
        for k in FileKind::ALL {
            let got = fs.get(&game_file(&l, &t, k)).unwrap();
            if k == FileKind::Preferences2 {
                // Each account keeps its own name.
                assert_eq!(osrs_formats::Prefs::read_str(&got, osrs_sync::accounts::NAME_KEY).as_deref(), Some(LONG), "{t:?}");
                assert_eq!(got, osrs_sync::accounts::with_name_of(&copy(k), Some(&prefs_named(LONG))).unwrap());
            } else {
                assert_eq!(got, copy(k), "{t:?} {k:?}");
            }
        }
    }
    let u10 = AccountId::fixture(Place::U10);
    assert_eq!(fs.get(&game_file(&l, &u10, FileKind::Preferences2)).unwrap(), prefs_named("Test Alt"), "unticked: untouched");
    assert_eq!(fs.get(&game_file(&l, &u10, FileKind::EntrySwapsAlt)), None);
    // A file the target lacked was created from the copy, and says so.
    assert!(shown(&h, &format!("Test Main · u0 copy -> {LONG} 6543 · u10: entryswapsalt.dat (new file)")));
}

#[test]
fn results_use_display_names() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-results", fs, l);
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    for line in [
        "Test Main · u0: entryswaps.dat -> current/u0-5555555555555555555/".to_string(),
        "Test Main · u0: entryswapsalt.dat -> current/u0-5555555555555555555/".to_string(),
        "Test Alt · u10: preferences2.dat -> current/u10-12222222222222222222/".to_string(),
        format!("{LONG} 6789 · u0: entryswaps.dat -> current/u0-1234567890123456789/"),
        format!("{LONG} 6543 · u10: no entryswapsalt.dat (skipped)"),
    ] {
        assert!(shown(&h, &line), "{line}");
    }
    assert!(!h.query_all_by_label_contains("…5555").any(|_| true), "no stand-in ids");
}

#[test]
fn old_flat_copies_are_left_alone() {
    let (fs, l) = accounts_fs();
    let sync = norm(&l.sync_dir);
    let flat = format!("{sync}/current/entryswaps_u0.dat");
    fs.put(&flat, b"old flat");
    let mut h = phone_on("acct-flat-left", fs.clone(), l.clone());
    // Nothing is moved at start-up, and nothing reported.
    assert!(results(&h).is_empty());
    assert_eq!(fs.get(&flat).unwrap(), b"old flat");
    // Pull runs as usual and leaves it where it is.
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert_eq!(results(&h), ["Pull"]);
    assert!(!h.query_all_by_label_contains("Refused").any(|_| true));
    assert_eq!(fs.get(&flat).unwrap(), b"old flat");
}

#[test]
fn names_load_in_background_and_refresh() {
    let fs = Arc::new(MemFs::new());
    let l = Layout::android_default();
    let mut h = phone_on("acct-names", fs.clone(), l.clone());
    assert!(shown(&h, "No accounts found on u0"));
    assert!(shown(&h, "No accounts found on u10"));
    // A game folder appears, its preferences2.dat without a name.
    let main = AccountId::fixture(Place::U0);
    fs.put(&game_file(&l, &main, FileKind::EntrySwaps), SWAPS);
    fs.put(&game_file(&l, &main, FileKind::Preferences2), b"not prefs");
    press_label(&mut h, "Refresh");
    assert!(app(&h).sync.busy_for_test(), "read in a background job");
    wait_idle(&mut h);
    assert!(h.query_by_label("Open … 5555 · u0 game folder").is_some());
    assert!(!shown(&h, "No accounts found on u0"));
    assert!(shown(&h, "No accounts found on u10"));
    // The name is cached: a status read (as after a save or push) doesn't read it again.
    fs.put(&game_file(&l, &main, FileKind::Preferences2), &prefs_named("Test Main"));
    let ctx = h.ctx.clone();
    h.state_mut().as_mut().unwrap().sync.refresh_status(&ctx);
    wait_idle(&mut h);
    assert!(h.query_by_label("Open … 5555 · u0 game folder").is_some());
    // Refresh reads it.
    press_label(&mut h, "Refresh");
    wait_idle(&mut h);
    assert!(h.query_by_label("Open Test Main · u0 game folder").is_some());
    // So does Pull.
    fs.put(&game_file(&l, &main, FileKind::Preferences2), &prefs_named("Iron Test"));
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert!(h.query_by_label("Open Iron Test · u0 game folder").is_some());
}

const UNSAVED: &str = "Unsaved changes in Test Main · u0 copy are not included.";

/// After a Pull, opens the main account's copy and hides one more ground item in it
/// without saving.
fn dirty_main_copy(tag: &str) -> (AppHarness, Arc<MemFs>, Layout) {
    let (fs, l) = accounts_fs();
    let mut h = phone_on(tag, fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    press_label(&mut h, "Open Test Main · u0 copy");
    wait_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.ws.as_mut().unwrap().session.prefs_mut().unwrap().hidden_ground_items_mut().push("Unsaved test".into());
    h.run_steps(2);
    (h, fs, l)
}

/// Push… with the main account's copy to every account, on to the confirm.
fn main_to_all(h: &mut AppHarness) {
    press_label(h, "Push…");
    h.run_steps(4);
    press_role(h, Role::RadioButton, "Test Main · u0 copy");
    press_label(h, "This account to all");
    press_label(h, "Next");
    h.run_steps(3);
}

fn hides_unsaved(bytes: &[u8]) -> bool {
    Prefs::parse(bytes).unwrap().hidden_ground_items().iter().any(|n| n == "Unsaved test")
}

/// The titles of the runs in Results, newest first ("12:34:56  Pull" read as "Pull").
fn results(h: &AppHarness) -> Vec<String> {
    let stamp = |s: &str| s.len() > 10 && s.as_bytes()[2] == b':' && s.as_bytes()[5] == b':' && &s[8..10] == "  ";
    h.query_all_by(|n| n.role() == Role::Label && n.value().is_some_and(|s| stamp(&s))).map(|n| n.accesskit_node().value().unwrap()[10..].to_string()).collect()
}

fn main_copy(fs: &MemFs, l: &Layout) -> Vec<u8> {
    fs.get(&norm(&l.current_path(&AccountId::fixture(Place::U0), FileKind::Preferences2))).unwrap()
}

#[test]
fn push_confirm_warns_of_unsaved_edits_in_a_pushed_copy() {
    let (mut h, _fs, _l) = dirty_main_copy("acct-unsaved-warn");
    // "Each to itself" pushes the main account's own copy too.
    press_label(&mut h, "Push…");
    h.run_steps(4);
    press_label(&mut h, "Next");
    h.run_steps(3);
    assert!(shown(&h, UNSAVED), "each to itself");
    assert!(h.query_by_label("Save and push").is_some() && h.query_by_label("Push without them").is_some());
    press_label(&mut h, "Cancel");
    h.run_steps(3);
    // Not pushing that copy: no warning, a plain Push.
    press_label(&mut h, "Push…");
    h.run_steps(4);
    press_role(&mut h, Role::CheckBox, "Test Main · u0");
    press_label(&mut h, "Next");
    h.run_steps(3);
    assert!(!shown(&h, UNSAVED));
    assert!(h.query_by_label("Save and push").is_none());
    assert!(h.query_by_role_and_label(Role::Button, "Push").is_some());
    press_label(&mut h, "Cancel");
    h.run_steps(3);
    // The main account's copy to all.
    main_to_all(&mut h);
    assert!(shown(&h, UNSAVED), "this account to all");
}

#[test]
fn confirm_has_no_name_note() {
    let (mut h, _fs, _l) = dirty_main_copy("acct-no-name-note");
    main_to_all(&mut h);
    assert!(h.query_all_by_label_contains("account name").next().is_none());
    assert!(h.query_all_by_label_contains("next log in").next().is_none());
}

#[test]
fn push_without_unsaved_edits_pushes_the_copy_on_disk() {
    let (mut h, fs, l) = dirty_main_copy("acct-unsaved-without");
    main_to_all(&mut h);
    press_label(&mut h, "Push without them");
    wait_idle(&mut h);
    let copy = main_copy(&fs, &l);
    assert!(!hides_unsaved(&copy), "the copy is not saved");
    for (a, name) in four() {
        assert_eq!(fs.get(&game_file(&l, &a, FileKind::Preferences2)).unwrap(), pushed_prefs(&copy, &a, name), "{a:?}");
    }
    assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "the edits stay unsaved in the editor");
}

#[test]
fn save_and_push_saves_the_copy_then_pushes_it() {
    let (mut h, fs, l) = dirty_main_copy("acct-unsaved-save");
    main_to_all(&mut h);
    press_label(&mut h, "Save and push");
    wait_idle(&mut h);
    let copy = main_copy(&fs, &l);
    assert!(hides_unsaved(&copy), "saved to the copy first");
    for (a, name) in four() {
        assert_eq!(fs.get(&game_file(&l, &a, FileKind::Preferences2)).unwrap(), pushed_prefs(&copy, &a, name), "{a:?}");
    }
    assert!(app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "saved");
    // Both runs are in Results, the push on top.
    assert_eq!(results(&h)[..2], ["Push the Test Main · u0 copy to 4 accounts", "Save to Test Main · u0 copy"]);
}

#[test]
fn save_and_push_pushes_nothing_when_the_save_fails() {
    let (mut h, fs, l) = dirty_main_copy("acct-unsaved-fail");
    main_to_all(&mut h);
    let games: Vec<Vec<u8>> = four().iter().map(|(a, _)| fs.get(&game_file(&l, a, FileKind::Preferences2)).unwrap()).collect();
    fs.fail_writes_under(&norm(&l.current_dir()));
    press_label(&mut h, "Save and push");
    wait_idle(&mut h);
    for ((a, _), before) in four().iter().zip(games) {
        assert_eq!(fs.get(&game_file(&l, a, FileKind::Preferences2)).unwrap(), before, "{a:?}: untouched");
    }
    assert!(!hides_unsaved(&main_copy(&fs, &l)));
    // Only the failed save is in Results (above the Pull).
    assert_eq!(results(&h)[..2], ["Save to Test Main · u0 copy; nothing pushed", "Pull"]);
    assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "the edits are still there");
}

/// The main account's `copy` as pushed over account `a` (named `name`): it keeps its
/// own name, except the main account itself, which gets its copy unchanged.
fn pushed_prefs(copy: &[u8], a: &AccountId, name: &str) -> Vec<u8> {
    if *a == AccountId::fixture(Place::U0) {
        return copy.to_vec();
    }
    osrs_sync::accounts::with_name_of(copy, Some(&prefs_named(name))).unwrap()
}

// ---- Delete a game account folder (Task 12l) ---------------------------------------

const TICK: &str = "I understand this can't be undone";
const WARNING: &str = "This can't be undone. The game makes a new folder with default settings the next time this account logs in here.";
const KEPT: &str = "Your copy in current/ and the backups are kept.";

/// Every file under `a`'s game folder.
fn game_files(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<String> {
    let base = format!("{}/", norm(&a.base(l).unwrap()));
    fs.paths().into_iter().filter(|p| p.starts_with(&base)).collect()
}

/// Presses "Delete…" on `label`'s row and waits for its folder to be listed.
fn ask_delete(h: &mut AppHarness, label: &str) {
    press_label(h, &format!("Delete {label} game folder"));
    wait_idle(h);
    h.run_steps(2);
}

fn delete_enabled(h: &AppHarness) -> bool {
    !h.get_by_role_and_label(Role::Button, "Delete for good").accesskit_node().is_disabled()
}

/// Clicks the last button labelled `label` (a dialog's, over the screen's).
fn press_last(h: &mut AppHarness, label: &str) {
    let n = h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no {label:?} button"));
    let at = points(h, n.rect()).center();
    click(h, at, PointerButton::Primary);
    h.run_steps(2);
}

#[test]
fn delete_needs_tick() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    fs.put(&format!("{}/extra/notes.txt", norm(&main.base(&l).unwrap())), b"x");
    let mut h = phone_on("acct-delete-tick", fs.clone(), l.clone());
    ask_delete(&mut h, "Test Main · u0");
    assert!(shown(&h, "Delete Test Main · u0's game folder?"));
    assert!(shown(&h, &norm(&main.base(&l).unwrap())), "the full path");
    for f in ["entryswaps.dat", "entryswapsalt.dat", "preferences2.dat", "extra/"] {
        assert!(shown(&h, &format!("  {f}")), "lists {f}");
    }
    assert!(shown(&h, WARNING) && shown(&h, KEPT));
    assert!(!delete_enabled(&h), "needs the tick");
    press_role(&mut h, Role::CheckBox, TICK);
    assert!(delete_enabled(&h));
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(game_files(&fs, &l, &main).is_empty(), "{:?}", game_files(&fs, &l, &main));
    assert!(!osrs_sync::Fs::is_dir(&*fs, &main.base(&l).unwrap()));
    assert!(shown(&h, "Test Main · u0: deleted users/5555555555555555555/"));
    assert_eq!(results(&h)[0], "Delete Test Main · u0 game folder");
    // The other accounts are untouched.
    for (a, _) in four().into_iter().filter(|(a, _)| *a != main) {
        assert_eq!(game_files(&fs, &l, &a).len(), 2, "{a:?}");
    }
}

#[test]
fn delete_cancel_keeps_folder() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-delete-cancel", fs.clone(), l.clone());
    let before = game_files(&fs, &l, &main);
    ask_delete(&mut h, "Test Main · u0");
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Cancel");
    h.run_steps(2);
    assert!(h.query_by_label("Delete for good").is_none(), "closed");
    // Cancel is the default: Enter cancels too. Opened again, it isn't ticked.
    ask_delete(&mut h, "Test Main · u0");
    assert!(!delete_enabled(&h), "the tick starts off");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.query_by_label("Delete for good").is_none(), "Enter cancelled");
    wait_idle(&mut h);
    assert_eq!(game_files(&fs, &l, &main), before);
    assert!(results(&h).is_empty(), "nothing ran");
    assert!(shown(&h, "Test Main · u0"));
}

#[test]
fn delete_refused_with_unsaved_edits() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-delete-unsaved", fs.clone(), l.clone());
    // Copies to open.
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    let before = game_files(&fs, &l, &main);
    let refused = "Refused: Test Main · u0 is open with unsaved changes; Save or Discard them first";
    // Its game folder, then its copy, open with unsaved changes.
    for open in ["Open Test Main · u0 game folder", "Open Test Main · u0 copy"] {
        press_label(&mut h, open);
        wait_idle(&mut h);
        let a = h.state_mut().as_mut().unwrap();
        a.ws.as_mut().unwrap().session.prefs_mut().unwrap().hidden_ground_items_mut().push("Unsaved test".into());
        h.run_steps(2);
        press_label(&mut h, "Delete Test Main · u0 game folder");
        wait_idle(&mut h);
        assert!(h.query_by_label("Delete for good").is_none(), "no dialog");
        assert!(shown(&h, refused), "{open}");
        assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "still open, edits kept");
        assert_eq!(game_files(&fs, &l, &main), before);
        let a = h.state_mut().as_mut().unwrap();
        a.ws.as_mut().unwrap().session.discard();
    }
    // Another account's unsaved edits don't stop it.
    press_label(&mut h, "Open Test Alt · u10 game folder");
    wait_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.ws.as_mut().unwrap().session.prefs_mut().unwrap().hidden_ground_items_mut().push("Unsaved test".into());
    h.run_steps(2);
    ask_delete(&mut h, "Test Main · u0");
    assert!(h.query_by_label("Delete for good").is_some());
}

#[test]
fn refused_delete_keeps_open_session() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-delete-refused-open", fs.clone(), l.clone());
    let before = game_files(&fs, &l, &main);
    press_label(&mut h, "Open Test Main · u0 game folder");
    wait_idle(&mut h);
    ask_delete(&mut h, "Test Main · u0");
    press_role(&mut h, Role::CheckBox, TICK);
    // The game starts while the dialog is open.
    fs.set_running(true);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(shown(&h, "Refused: The game is running; close it first"));
    assert_eq!(results(&h)[0], "Delete Test Main · u0 game folder");
    assert!(matches!(source(&h), SaveTarget::Game(a) if a == main), "the session stays open");
    assert_eq!(game_files(&fs, &l, &main), before);
}

/// The desktop with no sync folder chosen: deleting a PC account needs only the PC
/// client's folder, and it reports in Results like any other run.
#[test]
fn delete_without_layout_reports() {
    let Some(pc_users) = Layout::windows_default(PathBuf::new()).pc_users else { return };
    let pc = AccountId::new(Place::Pc, "5555555555555555555");
    let fs = Arc::new(MemFs::new());
    let base = norm(&pc_users.join(&pc.id));
    fs.put(&format!("{base}/preferences2.dat"), &prefs_named("Test Main"));
    fs.put(&format!("{base}/entryswaps.dat"), SWAPS);
    let mut h = harness("acct-delete-no-layout", vec2(1000.0, 900.0));
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    assert!(a.sync.sync_dir.is_none(), "no sync folder chosen");
    a.sync.use_fs_only_for_test(fs.clone());
    a.sync.refresh_accounts(&ctx);
    wait_idle(&mut h);
    ask_delete(&mut h, "Test Main · PC");
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(results(&h)[0], "Delete Test Main · PC game folder");
    assert!(shown(&h, "Test Main · PC: deleted users/5555555555555555555/"));
    assert!(fs.paths().iter().all(|p| !p.starts_with(&format!("{base}/"))));
    // Refused (the PC client runs): said in Results too.
    fs.put(&format!("{base}/preferences2.dat"), &prefs_named("Test Main"));
    fs.put(&format!("{base}/entryswaps.dat"), SWAPS);
    h.state_mut().as_mut().unwrap().sync.refresh_accounts(&ctx);
    wait_idle(&mut h);
    ask_delete(&mut h, "Test Main · PC");
    press_role(&mut h, Role::CheckBox, TICK);
    fs.set_running(true);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(shown(&h, "Refused: The game is running; close it first"));
    assert_eq!(fs.get(&format!("{base}/entryswaps.dat")).unwrap(), SWAPS);
}

#[test]
fn delete_closes_clean_session_and_relists() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-delete-relist", fs.clone(), l.clone());
    let label = format!("{LONG} 6789 · u0");
    press_label(&mut h, &format!("Open {label} game folder"));
    wait_idle(&mut h);
    assert!(app(&h).ws.is_some());
    ask_delete(&mut h, &label);
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(app(&h).ws.is_none(), "the clean session was closed");
    assert!(game_files(&fs, &l, &alt_u0()).is_empty());
    // Found again: the account is gone from the list (it had no copy in current/).
    assert!(!shown(&h, &label), "not listed");
    assert!(h.query_by_label(&format!("Open {label} game folder")).is_none());
    assert!(h.query_by_label(&format!("Delete {label} game folder")).is_none());
    assert!(shown(&h, &format!("{label}: deleted users/1234567890123456789/")), "Results keep its name");
    for other in ["Test Main · u0", "Test Alt · u10"] {
        assert!(h.query_by_label(&format!("Open {other} game folder")).is_some(), "{other}");
    }
    // An account with a copy stays listed by its copy, without a game folder.
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    let main = AccountId::fixture(Place::U0);
    let copy = norm(&l.current_path(&main, FileKind::EntrySwaps));
    ask_delete(&mut h, "Test Main · u0");
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(h.query_by_label("Open Test Main · u0 copy").is_some());
    assert!(h.query_by_label("Open Test Main · u0 game folder").is_none());
    assert!(h.query_by_label("Delete Test Main · u0 game folder").is_none());
    assert_eq!(fs.get(&copy).unwrap(), SWAPS, "the copy is kept");
}

#[test]
fn delete_on_own_row_left_aligned_all_sizes() {
    for size in [vec2(360.0, 800.0), vec2(412.0, 915.0), vec2(915.0, 412.0)] {
        let (fs, l) = accounts_fs();
        let mut h = harness("acct-delete-row", size);
        let ctx = h.ctx.clone();
        let a = h.state_mut().as_mut().unwrap();
        a.sync.set_phone_for_test();
        a.sync.use_fs_for_test(fs, l);
        a.sync.refresh_accounts(&ctx);
        wait_idle(&mut h);
        h.run_steps(3);
        let rect = |h: &AppHarness, label: &str| {
            let n = h.query_all_by_role_and_label(Role::Button, label).next().unwrap_or_else(|| panic!("{size:?}: no {label:?}"));
            points(h, n.rect())
        };
        let (game, copy) = (rect(&h, "Open Test Main · u0 game folder"), rect(&h, "Open Test Main · u0 copy"));
        let del = rect(&h, "Delete Test Main · u0 game folder");
        assert!(del.top() >= game.bottom().max(copy.bottom()) + 4.0, "{size:?}: on its own row, a gap below: {del:?} {game:?} {copy:?}");
        assert_eq!(del.left(), game.left(), "{size:?}: left-aligned with Game folder");
    }
}

const NO_ROOT_NOTE: &str = "No root access. The game keeps these files in its private app storage, so this app needs root (Magisk or KernelSU), and it must be allowed in your root manager.";

#[test]
fn sync_shows_no_root_note_and_check_again() {
    let (fs, l) = accounts_fs();
    fs.set_root(false);
    let mut h = phone_on("acct-no-root", fs.clone(), l);
    assert!(shown(&h, NO_ROOT_NOTE), "the note shows without root");
    assert!(h.query_by_label("Check again").is_some());
    assert!(!h.query_all_by_label_contains("No accounts found yet").any(|_| true), "the note says why");
    // Pull says so, not "No account folders found…".
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert!(shown(&h, "No root access"));
    assert!(!h.query_all_by_label_contains("No account folders found").any(|_| true));
    assert!(shown(&h, NO_ROOT_NOTE), "still no root after the pull");
    // Root allowed now: Check again hides the note and finds the accounts.
    fs.set_root(true);
    press_label(&mut h, "Check again");
    wait_idle(&mut h);
    assert!(!shown(&h, NO_ROOT_NOTE));
    assert!(h.query_by_label("Check again").is_none());
    for label in four_labels() {
        assert!(shown(&h, &label), "{label} is listed");
    }
}

#[test]
fn no_root_note_wraps_at_360() {
    let (fs, l) = accounts_fs();
    fs.set_root(false);
    let mut h = harness("acct-no-root-360", vec2(360.0, 800.0));
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.sync.set_phone_for_test();
    a.sync.use_fs_for_test(fs, l);
    a.sync.refresh_accounts(&ctx);
    wait_idle(&mut h);
    h.run_steps(3);
    for label in [NO_ROOT_NOTE, "Check again"] {
        let n = h.query_all_by_label(label).next().unwrap_or_else(|| panic!("no {label:?}"));
        let r = points(&h, n.rect());
        assert!(r.left() >= 0.0 && r.right() <= 360.0, "{label:?} fits 360: {r:?}");
    }
}

#[test]
fn desktop_never_shows_no_root_note() {
    let (fs, l) = accounts_fs();
    // Even an Fs that says no root: the desktop has no root to ask for.
    fs.set_root(false);
    let mut h = harness("acct-no-root-desktop", vec2(915.0, 412.0));
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.sync.use_fs_for_test(fs, l);
    a.sync.refresh_accounts(&ctx);
    wait_idle(&mut h);
    assert!(!shown(&h, NO_ROOT_NOTE));
    assert!(h.query_by_label("Check again").is_none());
}

const FORCE: &str = "Force close game";
const FORCE_TITLE: &str = "Force close Old School RuneScape?";

/// A Delete refused because the game runs (Pull isn't guarded).
fn refuse_delete_while_running(h: &mut AppHarness, fs: &MemFs) {
    ask_delete(h, "Test Main · u0");
    press_role(h, Role::CheckBox, TICK);
    fs.set_running(true);
    press_last(h, "Delete for good");
    wait_idle(h);
}

fn force_button(h: &AppHarness) -> bool {
    h.query_all_by_role_and_label(Role::Button, FORCE).next().is_some()
}

#[test]
fn refused_game_running_shows_force_close_button() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-force-button", fs.clone(), l);
    assert!(!force_button(&h), "nothing refused yet");
    refuse_delete_while_running(&mut h, &fs);
    assert!(shown(&h, "Refused: The game is running; close it first"));
    assert!(force_button(&h));
    assert_eq!(fs.stops(), 0, "showing the button stops nothing");
}

#[test]
fn force_close_needs_confirm() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-force-confirm", fs.clone(), l.clone());
    refuse_delete_while_running(&mut h, &fs);
    press_label(&mut h, FORCE);
    h.run_steps(2);
    assert!(shown(&h, FORCE_TITLE));
    assert!(shown(&h, "This stops the game on every profile (u0 and u10), like Force stop in Android's app info. If you are still logged in, the game may lose settings it hasn't saved yet."));
    // Cancel, or Enter (the default is Cancel), stops nothing.
    press_last(&mut h, "Cancel");
    h.run_steps(3);
    assert!(h.query_by_label(FORCE_TITLE).is_none());
    press_label(&mut h, FORCE);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.query_by_label(FORCE_TITLE).is_none());
    wait_idle(&mut h);
    assert_eq!(fs.stops(), 0);
    // Confirmed: stops, checks again, says so, and does not retry the Pull.
    press_label(&mut h, FORCE);
    h.run_steps(2);
    press_last(&mut h, "Force close");
    wait_idle(&mut h);
    assert_eq!(fs.stops(), 1);
    assert_eq!(results(&h)[0], "Force close game");
    assert!(shown(&h, "Game closed."));
    assert!(game_files(&fs, &l, &AccountId::fixture(Place::U0)).len() > 0, "the Delete was not retried");
}

#[test]
fn desktop_refusal_has_no_force_close() {
    let Some(pc_users) = Layout::windows_default(PathBuf::new()).pc_users else { return };
    let pc = AccountId::new(Place::Pc, "5555555555555555555");
    let fs = Arc::new(MemFs::new());
    let base = norm(&pc_users.join(&pc.id));
    fs.put(&format!("{base}/preferences2.dat"), &prefs_named("Test Main"));
    fs.put(&format!("{base}/entryswaps.dat"), SWAPS);
    let mut h = harness("acct-force-desktop", vec2(1000.0, 900.0));
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.sync.use_fs_only_for_test(fs.clone());
    a.sync.refresh_accounts(&ctx);
    wait_idle(&mut h);
    ask_delete(&mut h, "Test Main · PC");
    press_role(&mut h, Role::CheckBox, TICK);
    fs.set_running(true);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(shown(&h, "Refused: The game is running; close it first"));
    assert!(!force_button(&h));
}
