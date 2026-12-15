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
    p.set(osrs_sync::NAME_KEY, Value::Str(name.into()));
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
pub(super) fn accounts_fs() -> (Arc<MemFs>, Layout) {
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
pub(super) fn phone_on(tag: &str, fs: Arc<MemFs>, l: Layout) -> AppHarness {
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
fn push_dialog_has_no_presets() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-push-dialog", fs, l);
    for old in ["Push each", "Push u0 -> both", "Push u10 -> both"] {
        assert!(h.query_by_label(old).is_none(), "{old} is gone");
    }
    press_label(&mut h, "Push…");
    h.run_steps(4);
    // It opens on "each account's own copy", every discovered account ticked.
    assert_eq!(dialog(&h), (None, all(true)));
    assert!(h.query_by_role_and_label(Role::RadioButton, "Each account's own copy").is_some());
    for label in four_labels() {
        assert!(h.query_by_role_and_label(Role::CheckBox, &label).is_some(), "target {label}");
        assert!(h.query_by_role_and_label(Role::RadioButton, &format!("{label} copy")).is_some(), "source {label}");
    }
    for gone in ["Each to itself", "This account to all"] {
        assert!(h.query_by_label(gone).is_none(), "{gone} is gone");
    }
    press_role(&mut h, Role::CheckBox, "Test Alt · u10");
    let mut want = all(true);
    want[3].1 = false;
    assert_eq!(dialog(&h), (None, want.clone()));
    let node = h.query_all_by_role_and_label(Role::CheckBox, "Test Alt · u10").next().unwrap();
    assert_eq!(node.accesskit_node().toggled(), Some(Toggled::False));
    press_role(&mut h, Role::RadioButton, "Test Main · u0 copy");
    let main = AccountId::fixture(Place::U0);
    assert_eq!(dialog(&h), (Some(main.clone()), want));
    // Nothing ticked: nothing to push (u10 is already unticked).
    for label in &four_labels()[..3] {
        press_role(&mut h, Role::CheckBox, label);
    }
    assert_eq!(dialog(&h), (Some(main), all(false)));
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
        press_role(h, Role::CheckBox, "Test Alt · u10");
        press_label(h, "Next");
        wait_idle(h);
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
                assert_eq!(osrs_formats::Prefs::read_str(&got, osrs_sync::NAME_KEY).as_deref(), Some(LONG), "{t:?}");
                assert_eq!(got, osrs_sync::with_name_of(&copy(k), Some(&prefs_named(LONG))).unwrap());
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

/// Every file in `fs` and its bytes.
fn snapshot(fs: &MemFs) -> Vec<(String, Option<Vec<u8>>)> {
    let mut paths = fs.paths();
    paths.sort();
    paths.into_iter().map(|p| (p.clone(), fs.get(&p))).collect()
}

const CHANGED_IN_GAME: &str = "changed in the game since the last sync; pushing replaces those changes";

#[test]
fn push_confirm_names_game_files_changed_since_the_last_sync() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-push-conflict", fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    main_to_all(&mut h);
    assert!(shown(&h, "Push the Test Main · u0 copy to 4 accounts?"));
    assert!(!h.query_all_by_label_contains(CHANGED_IN_GAME).any(|_| true), "nothing changed since the pull");
    press_label(&mut h, "Cancel");
    h.run_steps(3);
    // Played on the long-named u0 account since.
    fs.put(&game_file(&l, &alt_u0(), FileKind::EntrySwaps), b"1\nplayed\n");
    main_to_all(&mut h);
    assert!(shown(&h, &format!("{LONG} 6789 · u0: entryswaps.dat {CHANGED_IN_GAME}")));
    assert_eq!(h.query_all_by_label_contains(CHANGED_IN_GAME).count(), 1, "only that file");
    assert!(h.query_by_role_and_label(Role::Button, "Push").is_some(), "it can still be pushed");
    press_label(&mut h, "Cancel");
    h.run_steps(3);
}

const CHANGED_COPY: &str = "Test Main · u0: entryswaps.dat changed in its copy since the last sync; pulling replaces those changes";

#[test]
fn pull_asks_before_replacing_a_changed_copy_and_cancel_writes_nothing() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-pull-conflict", fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    let main = AccountId::fixture(Place::U0);
    let copy = norm(&l.current_path(&main, FileKind::EntrySwaps));
    // Edited and saved in the copy since the pull.
    fs.put(&copy, b"1\nedited\n");
    let before = snapshot(&fs);
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert!(shown(&h, "Replace copies changed since the last sync?"));
    assert!(shown(&h, CHANGED_COPY));
    assert!(shown(&h, "Each copy is backed up before it is replaced."));
    assert_eq!(h.query_all_by_role_and_label(Role::Button, "Pull").count(), 2, "the screen's and the confirm's");
    press_last(&mut h, "Cancel");
    h.run_steps(3);
    assert!(!shown(&h, CHANGED_COPY), "closed");
    assert_eq!(snapshot(&fs), before, "Cancel writes nothing");
    assert_eq!(results(&h), ["Pull"], "and runs nothing");
    // Pull anyway: the copy is backed up and replaced.
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    press_last(&mut h, "Pull");
    wait_idle(&mut h);
    assert_eq!(results(&h), ["Pull", "Pull"]);
    assert_eq!(fs.get(&copy).unwrap(), SWAPS);
}

#[test]
fn pull_without_changed_copies_runs_without_a_confirm() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-pull-quiet", fs.clone(), l.clone());
    // The first pull (no sync recorded yet), then one with the copies as pulled.
    for n in 1..=2 {
        press_label(&mut h, "Pull");
        wait_idle(&mut h);
        assert!(!shown(&h, "Replace copies changed since the last sync?"));
        assert_eq!(results(&h).len(), n, "pulled at once");
    }
    // A game file that changed is no reason to ask: pulling it is what Pull is for.
    let main = AccountId::fixture(Place::U0);
    fs.put(&game_file(&l, &main, FileKind::EntrySwaps), b"1\nplayed\n");
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert_eq!(results(&h).len(), 3);
    assert_eq!(fs.get(&norm(&l.current_path(&main, FileKind::EntrySwaps))).unwrap(), b"1\nplayed\n");
}

/// A file the check can't read is named in the confirm, and the run is still offered.
#[test]
fn a_copy_that_cannot_be_checked_asks_before_the_pull() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-pull-check-fails", fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    let copy = norm(&l.current_path(&AccountId::fixture(Place::U0), FileKind::EntrySwaps));
    fs.fail_reads_under(&copy);
    let before = snapshot(&fs);
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert!(shown(&h, "Pull without checking every copy?"));
    assert!(h.query_all_by_label_contains("Test Main · u0: entryswaps.dat could not be checked: ").any(|_| true));
    assert!(!h.query_all_by_label_contains("changed in its copy").any(|_| true));
    press_last(&mut h, "Cancel");
    h.run_steps(3);
    assert_eq!(snapshot(&fs), before, "Cancel writes nothing");
    assert_eq!(results(&h), ["Pull"], "and runs nothing");
    // Pull anyway: the other accounts are pulled; that file fails on its own, as before.
    fs.put(&game_file(&l, &alt_u0(), FileKind::EntrySwaps), b"1\nplayed\n");
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    press_last(&mut h, "Pull");
    wait_idle(&mut h);
    assert_eq!(results(&h), ["Pull", "Pull"]);
    assert_eq!(fs.get(&norm(&l.current_path(&alt_u0(), FileKind::EntrySwaps))).unwrap(), b"1\nplayed\n");
}

#[test]
fn a_game_file_that_cannot_be_checked_is_named_in_the_push_confirm() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-push-check-fails", fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    fs.fail_reads_under(&game_file(&l, &alt_u0(), FileKind::EntrySwaps));
    main_to_all(&mut h);
    assert!(shown(&h, "Push the Test Main · u0 copy to 4 accounts?"));
    assert!(h.query_all_by_label_contains(&format!("{LONG} 6789 · u0: entryswaps.dat could not be checked: ")).any(|_| true));
    assert!(h.query_by_role_and_label(Role::Button, "Push").is_some(), "it can still be pushed");
    press_label(&mut h, "Cancel");
    h.run_steps(3);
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
pub(super) fn dirty_main_copy(tag: &str) -> (AppHarness, Arc<MemFs>, Layout) {
    let (fs, l) = accounts_fs();
    let mut h = phone_on(tag, fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    press_label(&mut h, "Open Test Main · u0 copy");
    wait_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    let s = &mut a.ws.as_mut().unwrap().session;
    s.prefs_mut().unwrap().hidden_ground_items_mut().push("Unsaved test".into());
    s.note_edit(crate::session::Area::GroundItems);
    h.run_steps(2);
    (h, fs, l)
}

/// Push… with the main account's copy to every account, on to the confirm.
fn main_to_all(h: &mut AppHarness) {
    press_label(h, "Push…");
    h.run_steps(4);
    press_role(h, Role::RadioButton, "Test Main · u0 copy");
    press_label(h, "Next");
    wait_idle(h);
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
    // Each account's own copy pushes the main account's own copy too.
    press_label(&mut h, "Push…");
    h.run_steps(4);
    press_label(&mut h, "Next");
    wait_idle(&mut h);
    assert!(shown(&h, UNSAVED), "each account's own copy");
    assert!(h.query_by_label("Save and push").is_some() && h.query_by_label("Push without them").is_some());
    press_label(&mut h, "Cancel");
    h.run_steps(3);
    // Not pushing that copy: no warning, a plain Push.
    press_label(&mut h, "Push…");
    h.run_steps(4);
    press_role(&mut h, Role::CheckBox, "Test Main · u0");
    press_label(&mut h, "Next");
    wait_idle(&mut h);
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

/// An old backup that retention can't delete after the save (a locked file) is a failed
/// line in Results, but the save itself succeeded: the session is read back, its draft
/// goes, and the push still runs.
#[test]
fn a_failed_prune_does_not_fail_save_and_push() {
    let (mut h, fs, l) = dirty_main_copy("acct-unsaved-prune-fails");
    let main = AccountId::fixture(Place::U0);
    let dir = norm(&l.backup_dir_for(&main));
    let old: Vec<String> = (1..=6).map(|d| format!("{dir}/preferences2_202001{d:02}_100000.dat")).collect();
    for (i, p) in old.iter().enumerate() {
        fs.put(p, format!("old {i}").as_bytes());
    }
    fs.put(&format!("{}/backup-retention.txt", norm(&l.sync_dir)), b"last 5\n");
    fs.fail_writes_under(&old[0]);
    eframe::App::on_exit(h.state_mut().as_mut().unwrap());
    let draft = crate::drafts::dir_for(&app(&h).cache_dir).join(crate::drafts::file_name_of(&SaveTarget::current(&l, &main)));
    assert!(draft.exists(), "a draft of the unsaved edits");
    main_to_all(&mut h);
    press_label(&mut h, "Save and push");
    wait_idle(&mut h);
    let copy = main_copy(&fs, &l);
    assert!(hides_unsaved(&copy), "saved");
    for (a, name) in four() {
        assert_eq!(fs.get(&game_file(&l, &a, FileKind::Preferences2)).unwrap(), pushed_prefs(&copy, &a, name), "{a:?}: pushed");
    }
    assert!(app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "read back as saved");
    assert!(!draft.exists(), "the draft is gone");
    assert_eq!(results(&h)[..2], ["Push the Test Main · u0 copy to 4 accounts", "Save to Test Main · u0 copy"]);
    let saved = app(&h).sync.run_lines_for_test(1);
    assert!(
        saved.iter().any(|x| x.starts_with("Could not delete the old backup ") && x.contains("preferences2_20200101_100000.dat")),
        "{saved:#?}"
    );
    assert!(fs.get(&old[0]).is_some(), "the locked one stays");
    assert!(fs.get(&old[1]).is_none(), "the next oldest went");
}

/// The main account's `copy` as pushed over account `a` (named `name`): it keeps its
/// own name, except the main account itself, which gets its copy unchanged.
fn pushed_prefs(copy: &[u8], a: &AccountId, name: &str) -> Vec<u8> {
    if *a == AccountId::fixture(Place::U0) {
        return copy.to_vec();
    }
    osrs_sync::with_name_of(copy, Some(&prefs_named(name))).unwrap()
}

// ---- Delete a game account folder (Task 12l) ---------------------------------------

const TICK: &str = "I understand this can't be undone";
const WARNING: &str = "This can't be undone. The game makes a new folder with default settings the next time this account logs in here.";
const UNDONE: &str = "This can't be undone.";
const BACKUPS_GO: &str = "Its backups in osrs_backups/ are deleted too, so nothing can be restored afterwards.";

/// Every file under `a`'s game folder.
fn game_files(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<String> {
    let base = format!("{}/", norm(&a.base(l).unwrap()));
    fs.paths().into_iter().filter(|p| p.starts_with(&base)).collect()
}

/// Presses "Delete…" on `label`'s row and waits for its folders to be listed.
fn ask_delete(h: &mut AppHarness, label: &str) {
    press_label(h, &format!("Delete {label}"));
    wait_idle(h);
    h.run_steps(2);
}

fn delete_enabled(h: &AppHarness) -> bool {
    !h.get_by_role_and_label(Role::Button, "Delete for good").accesskit_node().is_disabled()
}

/// Clicks the last button labelled `label` (a dialog's, over the screen's).
pub(super) fn press_last(h: &mut AppHarness, label: &str) {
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
    assert!(shown(&h, "Delete Test Main · u0 permanently"));
    assert!(shown(&h, &norm(&main.base(&l).unwrap())), "the full path");
    for f in ["entryswaps.dat", "entryswapsalt.dat", "preferences2.dat", "extra/"] {
        assert!(shown(&h, &format!("  {f}")), "lists {f}");
    }
    assert!(shown(&h, WARNING) && !shown(&h, BACKUPS_GO), "no backups to delete");
    assert!(!delete_enabled(&h), "needs the tick");
    press_role(&mut h, Role::CheckBox, TICK);
    assert!(delete_enabled(&h));
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(game_files(&fs, &l, &main).is_empty(), "{:?}", game_files(&fs, &l, &main));
    assert!(!osrs_sync::Fs::is_dir(&*fs, &main.base(&l).unwrap()).unwrap());
    assert!(shown(&h, "Test Main · u0: deleted users/5555555555555555555/"));
    assert_eq!(results(&h)[0], "Delete Test Main · u0");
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
        press_label(&mut h, "Delete Test Main · u0");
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

/// Without root, "Delete…" itself is refused: Results says so, no dialog opens and
/// nothing is touched.
#[test]
fn delete_refused_at_the_tap_without_root() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-delete-no-root", fs.clone(), l.clone());
    let before = game_files(&fs, &l, &main);
    fs.set_root(false);
    ask_delete(&mut h, "Test Main · u0");
    assert!(h.query_by_label("Delete for good").is_none(), "no dialog");
    assert_eq!(results(&h)[0], "Delete Test Main · u0");
    assert!(shown(&h, "Refused: No root access"));
    assert_eq!(game_files(&fs, &l, &main), before);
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
    assert_eq!(results(&h)[0], "Delete Test Main · u0");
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
    assert_eq!(results(&h)[0], "Delete Test Main · PC");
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
    assert!(h.query_by_label(&format!("Delete {label}")).is_none());
    assert!(shown(&h, &format!("{label}: deleted users/1234567890123456789/")), "Results keep its name");
    for other in ["Test Main · u0", "Test Alt · u10"] {
        assert!(h.query_by_label(&format!("Open {other} game folder")).is_some(), "{other}");
    }
    // An account with a copy: the copy goes too, so it leaves the list.
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    let main = AccountId::fixture(Place::U0);
    ask_delete(&mut h, "Test Main · u0");
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    for gone in ["Open Test Main · u0 copy", "Open Test Main · u0 game folder", "Delete Test Main · u0"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    assert!(!osrs_sync::Fs::is_dir(&*fs, &l.current_copies(&main)).unwrap(), "the copy is deleted");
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
        let del = rect(&h, "Delete Test Main · u0");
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

/// A users folder that can't be listed is shown as a problem, not as "No accounts found".
#[test]
fn sync_shows_a_failed_listing_not_no_accounts() {
    let (fs, l) = accounts_fs();
    fs.fail_reads_under(&l.u10_users.to_string_lossy().replace('\\', "/"));
    let h = phone_on("acct-failed-listing", fs.clone(), l);
    assert!(h.query_all_by_label_contains("Could not read the accounts on u10: ").next().is_some(), "the failed listing is shown");
    assert!(!shown(&h, "No accounts found on u10"), "not read as none");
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
    assert!(!game_files(&fs, &l, &AccountId::fixture(Place::U0)).is_empty(), "the Delete was not retried");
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

// ---- Delete covers the copy; deleted accounts leave Pull and Push (Task 12r) ---------

/// The Test Alt account on u0 too (the id of the u10 one), as in the user's screenshot.
fn other_u0() -> AccountId {
    AccountId::new(Place::U0, "12222222222222222222")
}

/// Line texts of the newest run in Results.
fn newest_run(h: &AppHarness) -> Vec<String> {
    app(h).sync.run_lines_for_test(0)
}

#[test]
fn deleted_account_absent_from_pull_and_push_without_restart() {
    let (fs, l) = accounts_fs();
    let x = other_u0();
    fs.put(&game_file(&l, &x, FileKind::Preferences2), &prefs_named("Test Alt"));
    fs.put(&game_file(&l, &x, FileKind::EntrySwaps), SWAPS);
    let mut h = phone_on("acct-delete-then-sync", fs.clone(), l.clone());
    // Pulled, then pulled again after the game changed its swaps, so it has a copy in
    // current/ and a backup in osrs_backups/.
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    fs.put(&game_file(&l, &x, FileKind::EntrySwaps), &[SWAPS, b"Zz test item,Drop,Use\n"].concat());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    let backups = format!("{}/", norm(&l.backup_dir_for(&x)));
    assert!(fs.paths().iter().any(|p| p.starts_with(&backups)), "a backup to delete");
    ask_delete(&mut h, "Test Alt · u0");
    assert!(shown(&h, "Delete Test Alt · u0 permanently"));
    // All three paths, each with its files.
    assert!(shown(&h, &norm(&x.base(&l).unwrap())));
    assert!(shown(&h, &norm(&l.current_copies(&x))));
    assert!(shown(&h, &norm(&l.backup_dir_for(&x))));
    assert!(shown(&h, BACKUPS_GO) && shown(&h, WARNING));
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(results(&h)[0], "Delete Test Alt · u0");
    assert_eq!(
        newest_run(&h)[0],
        "Test Alt · u0: deleted users/12222222222222222222/, current/u0-12222222222222222222/ and osrs_backups/u0-12222222222222222222/"
    );
    // Gone from the list, without a restart.
    for gone in ["Open Test Alt · u0 copy", "Open Test Alt · u0 game folder", "Delete Test Alt · u0", "Test Alt · u0"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    // Pull leaves it out, and makes no copy for it.
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert_eq!(results(&h)[0], "Pull");
    let pulled = newest_run(&h);
    assert!(pulled.iter().any(|t| t.starts_with("Test Alt · u10: ")), "{pulled:#?}");
    assert!(!pulled.iter().any(|t| t.contains("Test Alt · u0") || t.contains(&x.key())), "{pulled:#?}");
    assert!(!osrs_sync::Fs::is_dir(&*fs, &l.current_copies(&x)).unwrap());
    assert!(!osrs_sync::Fs::is_dir(&*fs, &x.base(&l).unwrap()).unwrap());
    // Push offers it neither as a target nor as a source.
    press_label(&mut h, "Push…");
    h.run_steps(4);
    let (_, targets) = dialog(&h);
    assert!(!targets.iter().any(|(a, _)| *a == x), "{targets:?}");
    assert_eq!(targets.len(), 4);
    assert!(h.query_by_role_and_label(Role::RadioButton, "Test Alt · u0 copy").is_none());
    assert!(h.query_by_role_and_label(Role::CheckBox, "Test Alt · u0").is_none());
    assert!(h.query_by_role_and_label(Role::RadioButton, "Test Alt · u10 copy").is_some());
    // The backups are gone too.
    assert!(!fs.paths().iter().any(|p| p.starts_with(&backups)));
}

#[test]
fn copy_only_account_has_delete() {
    let (fs, l) = accounts_fs();
    let x = other_u0();
    let copy = norm(&l.current_copies(&x));
    fs.put(&format!("{copy}/preferences2.dat"), &prefs_named("Test Alt"));
    fs.put(&format!("{copy}/entryswaps.dat"), SWAPS);
    let backup = format!("{}/entryswaps_20261207_120000.dat", norm(&l.backup_dir_for(&x)));
    fs.put(&backup, b"bk");
    let mut h = phone_on("acct-delete-copy-only", fs.clone(), l.clone());
    assert!(h.query_by_label("Open Test Alt · u0 copy").is_some());
    assert!(h.query_by_label("Open Test Alt · u0 game folder").is_none(), "no game folder");
    // Its copy is open, with no unsaved changes: closed once the delete is done.
    press_label(&mut h, "Open Test Alt · u0 copy");
    wait_idle(&mut h);
    assert!(source(&h).is_current_of(&l, &x));
    ask_delete(&mut h, "Test Alt · u0");
    assert!(shown(&h, "Delete Test Alt · u0 permanently"));
    assert!(shown(&h, &copy), "the copy's path");
    assert!(shown(&h, &norm(&l.backup_dir_for(&x))), "the backups' path");
    assert!(!shown(&h, &norm(&x.base(&l).unwrap())), "no game folder to list");
    for f in ["entryswaps.dat", "preferences2.dat"] {
        assert!(shown(&h, &format!("  {f}")), "lists {f}");
    }
    assert!(h.query_all_by_label_contains(" backup file").next().is_some(), "the backups are summed up, not listed");
    assert!(shown(&h, BACKUPS_GO));
    // No game folder in it: the short warning, and no note about another side's folder.
    assert!(shown(&h, UNDONE) && !shown(&h, WARNING));
    assert!(!h.query_all_by_label_contains("is not touched").any(|_| true));
    assert!(!delete_enabled(&h), "needs the tick");
    press_role(&mut h, Role::CheckBox, TICK);
    // Only a copy: the game may run.
    fs.set_running(true);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(newest_run(&h)[0], "Test Alt · u0: deleted current/u0-12222222222222222222/ and osrs_backups/u0-12222222222222222222/");
    assert!(app(&h).ws.is_none(), "the clean session of the copy was closed");
    assert!(fs.paths().iter().all(|p| !p.starts_with(&format!("{copy}/"))));
    assert!(fs.get(&backup).is_none(), "backups deleted");
    assert!(h.query_by_label("Open Test Alt · u0 copy").is_none(), "gone from the list");
    // The others are untouched.
    for (a, _) in four() {
        assert_eq!(game_files(&fs, &l, &a).len(), if a == AccountId::fixture(Place::U0) { 3 } else { 2 }, "{a:?}");
    }
}

/// The dialog finds the folders afresh, not from the (possibly stale) account list; with
/// nothing left it opens no dialog and says so.
#[test]
fn delete_dialog_finds_parts_afresh_and_nothing_to_delete() {
    let (fs, l) = accounts_fs();
    let x = other_u0();
    let copy = norm(&l.current_copies(&x));
    fs.put(&format!("{copy}/preferences2.dat"), &prefs_named("Test Alt"));
    let mut h = phone_on("acct-delete-afresh", fs.clone(), l.clone());
    assert!(h.query_by_label("Open Test Alt · u0 game folder").is_none(), "listed as copy-only");
    // The account logs in on the phone: the game makes its folder again, unseen by the list.
    fs.put(&game_file(&l, &x, FileKind::Preferences2), &prefs_named("Test Alt"));
    ask_delete(&mut h, "Test Alt · u0");
    assert!(shown(&h, "Delete Test Alt · u0 permanently"));
    assert!(shown(&h, &norm(&x.base(&l).unwrap())));
    assert!(shown(&h, WARNING) && !shown(&h, UNDONE));
    press_last(&mut h, "Cancel");
    h.run_steps(2);
    // Both gone behind its back: no dialog, and Results says there is nothing to delete.
    osrs_sync::Fs::remove_dir_all(&*fs, &x.base(&l).unwrap()).unwrap();
    osrs_sync::Fs::remove_dir_all(&*fs, &l.current_copies(&x)).unwrap();
    ask_delete(&mut h, "Test Alt · u0");
    assert!(h.query_by_label("Delete for good").is_none(), "no dialog");
    assert_eq!(results(&h)[0], "Delete Test Alt · u0");
    assert_eq!(newest_run(&h), ["Test Alt · u0: nothing to delete"]);
    assert!(shown(&h, "Test Alt · u0: nothing to delete"));
}

/// A PC account's copy on the phone: only the copy goes, and the dialog says the PC's game
/// folder is not touched.
#[test]
fn other_side_copy_only_says_game_folder_untouched() {
    let (fs, l) = accounts_fs();
    let pc = AccountId::fixture(Place::Pc);
    let copy = norm(&l.current_copies(&pc));
    fs.put(&format!("{copy}/entryswaps.dat"), SWAPS);
    let mut h = phone_on("acct-delete-other-side", fs.clone(), l.clone());
    ask_delete(&mut h, "Test Main · PC");
    assert!(shown(&h, "Delete Test Main · PC permanently"));
    assert!(shown(&h, "Its game folder on the PC is not touched."));
    assert!(shown(&h, UNDONE));
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(newest_run(&h)[0], "Test Main · PC: deleted current/pc-5555555555555555555/");
    assert!(!osrs_sync::Fs::is_dir(&*fs, &l.current_copies(&pc)).unwrap());
    // A phone account's own row never says it.
    ask_delete(&mut h, "Test Main · u0");
    assert!(!h.query_all_by_label_contains("is not touched").any(|_| true));
}

// ---- Restore an account's copy from the app's backups (Task 12s) --------------------

/// `name` in `a`'s backup folder, `osrs_backups/<key>/`.
fn backup_file(l: &Layout, a: &AccountId, name: &str) -> String {
    format!("{}/{name}", norm(&l.backup_dir_for(a)))
}

/// Every file in `a`'s backup folder.
fn backup_files(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<String> {
    let dir = format!("{}/", norm(&l.backup_dir_for(a)));
    fs.paths().into_iter().filter(|p| p.starts_with(&dir)).collect()
}

const MAIN_KEY: &str = "u0-5555555555555555555";

/// After a Pull, the main account has two backup sets and some names that are no
/// backups; the accounts are read again, and its copy is open (clean).
fn main_with_backups(tag: &str) -> (AppHarness, Arc<MemFs>, Layout) {
    let (fs, l) = accounts_fs();
    let mut h = phone_on(tag, fs.clone(), l.clone());
    let main = AccountId::fixture(Place::U0);
    assert!(h.query_by_label("Show backups of Test Main · u0").is_none(), "no backups yet");
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert!(backup_files(&fs, &l, &main).is_empty(), "the first pull had nothing to back up");
    fs.put(&backup_file(&l, &main, "entryswaps_20261207_185204.dat"), SWAPS_ALT);
    fs.put(&backup_file(&l, &main, "preferences2_20261207_185204.dat"), &prefs_named("Test Main"));
    fs.put(&backup_file(&l, &main, "entryswaps_20261206_100000.dat"), SWAPS);
    fs.put(&backup_file(&l, &main, "notes.txt"), b"x");
    fs.put(&backup_file(&l, &main, "entryswaps_u0_20261202_224505.dat"), b"x");
    press_label(&mut h, "Refresh");
    wait_idle(&mut h);
    press_label(&mut h, "Open Test Main · u0 copy");
    wait_idle(&mut h);
    (h, fs, l)
}

/// A list of 2,000 backup sets is worded once when it is opened, not once a frame, and
/// only the rows in view are laid out.
#[test]
fn backups_dialog_words_a_long_list_once() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    for i in 0..2000u32 {
        let (day, secs) = (1 + i / 86_400, i % 86_400);
        let name = format!("entryswaps_202601{day:02}_{:02}{:02}{:02}Z.dat", secs / 3600, secs / 60 % 60, secs % 60);
        fs.put(&backup_file(&l, &main, &name), b"x");
    }
    let mut h = phone_on("acct-backups-long", fs.clone(), l.clone());
    crate::ui::sync::set_time_calls_reset();
    show_backups(&mut h, "Test Main · u0");
    assert!(shown(&h, "Backups of Test Main · u0"), "the dialog renders");
    let words = crate::ui::sync::set_time_calls();
    assert_eq!(words, 2000, "each set worded once");
    h.run_steps(10);
    assert_eq!(crate::ui::sync::set_time_calls(), words, "no wording per frame");
    // Only the rows in view are laid out: the newest is there, the oldest is not.
    let buttons = h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Restore from "))).count();
    assert!((1..100).contains(&buttons), "{buttons} rows laid out");
    // Every row has the same stride, and its file line is clear of the next row's button.
    let tops: Vec<f32> = h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Restore from "))).map(|n| points(&h, n.rect()).top()).collect();
    let stride = tops[1] - tops[0];
    assert!(tops.windows(2).all(|w| (w[1] - w[0] - stride).abs() < 0.5), "{tops:?}");
    let file = points(&h, h.query_all_by_label_contains("entryswaps.dat (1 B)").next().unwrap().rect());
    assert!(file.bottom() <= tops[1] - 4.0 + 0.5 && file.top() > tops[0], "{file:?} {tops:?}");
    assert!(shown(&h, "Cancel"));
}

/// A backup named in UTC (`…Z.dat`, since 2026-12-10) is listed in the device's local
/// time, in order with the old local-time names.
#[test]
fn backups_named_in_utc_show_local_time() {
    let (mut h, fs, l) = main_with_backups("acct-backups-utc");
    let main = AccountId::fixture(Place::U0);
    fs.put(&backup_file(&l, &main, "entryswaps_20261208_120000Z.dat"), SWAPS);
    press_label(&mut h, "Refresh");
    wait_idle(&mut h);
    show_backups(&mut h, "Test Main · u0");
    let utc = chrono::NaiveDate::from_ymd_opt(2026, 12, 8).unwrap().and_hms_opt(12, 0, 0).unwrap().and_utc();
    let local = utc.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string();
    let row = |h: &AppHarness, t: &str| points(h, h.get_by_role_and_label(Role::Button, &format!("Restore from {t}")).rect());
    assert!(row(&h, &local).top() < row(&h, "2026-12-07 18:52:04").top(), "newest first");
}

/// Presses "Backups…" on `label`'s row and waits for the list.
fn show_backups(h: &mut AppHarness, label: &str) {
    press_label(h, &format!("Show backups of {label}"));
    wait_idle(h);
    h.run_steps(2);
}

#[test]
fn backups_dialog_lists_and_confirms() {
    let (mut h, fs, l) = main_with_backups("acct-backups");
    let main = AccountId::fixture(Place::U0);
    // Only the account with backups has the button.
    for other in ["Test Alt · u10", &format!("{LONG} 6789 · u0")] {
        assert!(h.query_by_label(&format!("Show backups of {other}")).is_none(), "{other}");
    }
    show_backups(&mut h, "Test Main · u0");
    assert!(shown(&h, "Backups of Test Main · u0"));
    assert!(shown(&h, &format!("{}/", norm(&l.backup_dir_for(&main)))), "where they are");
    // Newest first, one row per time, each with its files and sizes.
    let row = |h: &AppHarness, t: &str| points(h, h.get_by_role_and_label(Role::Button, &format!("Restore from {t}")).rect());
    assert!(row(&h, "2026-12-07 18:52:04").top() < row(&h, "2026-12-06 10:00:00").top());
    assert!(shown(&h, &format!("entryswaps.dat ({} B)", SWAPS_ALT.len())));
    assert!(shown(&h, &format!("preferences2.dat ({} B)", prefs_named("Test Main").len())));
    assert!(shown(&h, &format!("entryswaps.dat ({} B)", SWAPS.len())));
    assert!(h.query_all_by_label_contains("notes").next().is_none() && h.query_all_by_label_contains("_u0_").next().is_none());
    // A group opens the confirm; Cancel restores nothing.
    let copy_before: Vec<Option<Vec<u8>>> = FileKind::ALL.iter().map(|k| fs.get(&norm(&l.current_path(&main, *k)))).collect();
    press_label(&mut h, "Restore from 2026-12-07 18:52:04");
    h.run_steps(3);
    assert!(shown(&h, "Restore Test Main · u0's files from 2026-12-07 18:52:04 to the game?"));
    assert!(shown(&h, "The game's current files are backed up first."));
    assert!(shown(&h, &format!("entryswaps.dat ({} B)", SWAPS_ALT.len())), "the files in the set");
    assert!(h.query_by_role_and_label(Role::Button, "Restore").is_some());
    press_last(&mut h, "Cancel");
    wait_idle(&mut h);
    let copy_now: Vec<Option<Vec<u8>>> = FileKind::ALL.iter().map(|k| fs.get(&norm(&l.current_path(&main, *k)))).collect();
    assert_eq!(copy_now, copy_before);
    assert!(!results(&h).iter().any(|r| r.starts_with("Restore")));
    // Again, and Restore: the game gets the files, after a backup of what it had.
    show_backups(&mut h, "Test Main · u0");
    press_label(&mut h, "Restore from 2026-12-07 18:52:04");
    h.run_steps(3);
    let game_swaps = game_file(&l, &main, FileKind::EntrySwaps);
    let game_before = fs.get(&game_swaps).unwrap();
    assert_ne!(game_before, SWAPS_ALT);
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_swaps).unwrap(), SWAPS_ALT, "in the game");
    assert_eq!(fs.get(&game_file(&l, &main, FileKind::Preferences2)).unwrap(), prefs_named("Test Main"));
    assert_eq!(fs.get(&norm(&l.current_path(&main, FileKind::EntrySwaps))).unwrap(), SWAPS_ALT, "and in the copy");
    // What the game had was backed up first.
    assert!(backup_files(&fs, &l, &main).iter().any(|p| p.contains("/entryswaps_") && fs.get(p).unwrap() == game_before));
    assert_eq!(results(&h)[0], "Restore Test Main · u0");
    let lines = newest_run(&h);
    assert!(lines.iter().any(|l| l.starts_with(&format!("backed up entryswaps.dat -> osrs_backups/{MAIN_KEY}/entryswaps_"))), "{lines:#?}");
    assert!(shown(&h, "Restored Test Main · u0 from 2026-12-07 18:52:04"), "the toast");
    // The clean open copy was read again.
    let w = app(&h).ws.as_ref().expect("still open");
    assert!(w.session.source.is_current_of(&l, &main));
    assert_eq!(w.session.original.get(&FileKind::EntrySwaps).map(|b| b.as_slice()), Some(SWAPS_ALT));
    assert!(w.session.dirty().is_empty());
}

/// The Backups list shows the game files' sets only: a set the copy's backup made (round
/// 2 of a time) is not offered.
#[test]
fn backups_list_hides_the_copys_sets() {
    let (mut h, fs, l) = main_with_backups("acct-backups-rounds");
    let main = AccountId::fixture(Place::U0);
    fs.put(&backup_file(&l, &main, "entryswaps_20261207_185204_2.dat"), SWAPS);
    show_backups(&mut h, "Test Main · u0");
    let rows: Vec<String> = h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Restore from "))).filter_map(|n| n.accesskit_node().label()).collect();
    assert_eq!(rows, ["Restore from 2026-12-07 18:52:04", "Restore from 2026-12-06 10:00:00"]);
    assert!(shown(&h, "Tap a time to put those files back into the game."));
}

/// An open copy with unsaved edits is asked about, not restored over: Cancel changes
/// nothing.
#[test]
fn restore_asks_about_an_open_copy_with_unsaved_edits() {
    let (mut h, fs, l) = main_with_backups("acct-backups-unsaved");
    let main = AccountId::fixture(Place::U0);
    let a = h.state_mut().as_mut().unwrap();
    a.ws.as_mut().unwrap().session.prefs_mut().unwrap().hidden_ground_items_mut().push("Unsaved test".into());
    h.run_steps(2);
    let before = fs.paths().into_iter().map(|p| (fs.get(&p), p)).collect::<Vec<_>>();
    show_backups(&mut h, "Test Main · u0");
    press_label(&mut h, "Restore from 2026-12-07 18:52:04");
    h.run_steps(3);
    assert!(shown(&h, "Restore Test Main · u0's files from 2026-12-07 18:52:04 to the game?"));
    assert!(h.query_by_role_and_label(Role::Button, "Save first").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Discard and restore").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Restore").is_none());
    press_last(&mut h, "Cancel");
    wait_idle(&mut h);
    assert_eq!(fs.paths().into_iter().map(|p| (fs.get(&p), p)).collect::<Vec<_>>(), before, "nothing written");
    let w = app(&h).ws.as_ref().unwrap();
    assert!(w.session.source.is_current_of(&l, &main) && !w.session.dirty().is_empty(), "edits kept");
}

#[test]
fn backups_only_account_listed() {
    let (fs, l) = accounts_fs();
    let x = other_u0();
    // Its game folder and copy are gone; its backups are left.
    fs.put(&backup_file(&l, &x, "preferences2_20261201_100000.dat"), &prefs_named("Old name"));
    fs.put(&backup_file(&l, &x, "preferences2_20261205_100000.dat"), &prefs_named("Test Alt"));
    fs.put(&backup_file(&l, &x, "entryswaps_20261205_100000.dat"), SWAPS);
    // A folder opened on the desktop backs up under its own name: no account.
    fs.put(&format!("{}/osrs_backups/stuff/entryswaps_20261205_100000.dat", norm(&l.sync_dir)), SWAPS);
    let mut h = phone_on("acct-backups-only", fs.clone(), l.clone());
    // Named from its newest preferences2 backup, by the same rules (the u10 account with
    // the same id has the same name).
    assert!(shown(&h, "Test Alt · u0 (backups only)"));
    assert!(h.query_by_label("Show backups of Test Alt · u0").is_some());
    for none in ["Open Test Alt · u0 copy", "Open Test Alt · u0 game folder"] {
        assert!(h.query_by_label(none).is_none(), "{none}");
    }
    assert!(h.query_all_by_label_contains("stuff").next().is_none());
    // Not a push source: it has no copy.
    press_label(&mut h, "Push…");
    h.run_steps(4);
    assert!(h.query_by_role_and_label(Role::RadioButton, "Test Alt · u0 copy").is_none());
    press_last(&mut h, "Cancel");
    h.run_steps(2);
    // Its backups are listed, but can't be restored: there is no game folder to restore into.
    show_backups(&mut h, "Test Alt · u0");
    assert!(shown(&h, "There's no game folder for this account, so these can't be restored."));
    assert!(!shown(&h, "Tap a time to put those files back into the game."));
    let row = h.get_by_role_and_label(Role::Button, "Restore from 2026-12-05 10:00:00");
    assert!(row.accesskit_node().is_disabled(), "the time is not a button to press");
    let before = fs.paths().into_iter().map(|p| (fs.get(&p), p)).collect::<Vec<_>>();
    press_last(&mut h, "Cancel");
    wait_idle(&mut h);
    assert_eq!(fs.paths().into_iter().map(|p| (fs.get(&p), p)).collect::<Vec<_>>(), before, "nothing written");
    assert!(!osrs_sync::Fs::is_dir(&*fs, &x.base(&l).unwrap()).unwrap(), "no game folder made");
}

#[test]
fn copy_edited_during_restore_is_not_reloaded() {
    let (mut h, fs, l) = main_with_backups("acct-backups-edited-meanwhile");
    let main = AccountId::fixture(Place::U0);
    let reloaded = Workspace { session: bankstander_session_load(&fs, &l, &main), layout: l.clone() };
    let a = h.state_mut().as_mut().unwrap();
    let revision = a.ws.as_ref().unwrap().session.revision();
    a.ws.as_mut().unwrap().session.prefs_mut().unwrap().hidden_ground_items_mut().push("Unsaved test".into());
    a.sync.finish_restore_for_test(main.clone(), osrs_sync::Report::default(), reloaded, revision);
    wait_idle(&mut h);
    let note = "Test Main · u0: your open session was edited while it restored and was not reloaded; Discard to see the restored files.";
    assert_eq!(newest_run(&h), [note]);
    assert!(shown(&h, note));
    assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "the edits are kept");
}

fn bankstander_session_load(fs: &MemFs, l: &Layout, a: &AccountId) -> crate::session::Session {
    crate::session::Session::load(fs, l, SaveTarget::current(l, a))
}

/// A restore that stopped partway says so in Results, with the account's name, and
/// never says to push.
#[test]
fn stopped_restore_line_names_the_account() {
    let line = osrs_sync::ReportLine {
        ok: false,
        text: String::new(),
        subject: Some(osrs_sync::Subject::RestoreStopped {
            account: AccountId::fixture(Place::U0),
            file: "entryswapsalt.dat".into(),
            done: vec!["entryswaps.dat".into()],
            backups: vec!["entryswaps_20261207_185204.dat".into()],
        }),
    };
    let text = crate::ui::sync::line_text(&line, Path::new("/s"), &|_| "Test Main · u0".to_string());
    assert_eq!(
        text,
        format!("Test Main · u0: restore stopped at entryswapsalt.dat; restored entryswaps.dat. Your previous files are in osrs_backups/{MAIN_KEY}/ (entryswaps_20261207_185204.dat). Don't push until this is fixed.")
    );
}

// ---- The Back button (Task 12u) --------------------------------------------------------

/// Presses Android's Back (egui `Key::BrowserBack`).
pub(super) fn back(h: &mut AppHarness) {
    h.key_press(egui::Key::BrowserBack);
    h.run_steps(2);
}

#[test]
fn back_closes_dialog_without_confirming() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("back-delete", fs.clone(), l.clone());
    let before = game_files(&fs, &l, &main);
    ask_delete(&mut h, "Test Main · u0");
    press_role(&mut h, Role::CheckBox, TICK);
    assert!(delete_enabled(&h), "ready to delete");
    back(&mut h);
    assert!(h.query_by_label("Delete for good").is_none(), "Back closed the dialog");
    wait_idle(&mut h);
    assert_eq!(game_files(&fs, &l, &main), before, "nothing deleted");
    assert!(results(&h).is_empty(), "nothing ran");
    assert_eq!(app(&h).screen, Screen::Sync);
    assert_eq!(app(&h).backgrounded, 0, "one step per press: the app stays");
}

// ---- Remove an account from the app, and bring it back (Task 12w) -------------------

const REMOVE_HIDDEN: &str =
    "It is hidden from the app, and Pull and Push skip it. Nothing is deleted: its game folder, copy and backups stay as they are.";
const REMOVE_BACK: &str = "Bring it back under Removed accounts.";

fn removed_file(fs: &MemFs, l: &Layout) -> Option<String> {
    fs.get(&norm(&l.sync_dir.join("removed-accounts.txt"))).map(|b| String::from_utf8(b).unwrap())
}

/// Presses "Remove…" on `label`'s row, then "Remove" in its confirm, and waits.
fn remove(h: &mut AppHarness, label: &str) {
    press_label(h, &format!("Remove {label}"));
    h.run_steps(3);
    assert!(shown(h, &format!("Remove {label}?")), "the confirm");
    press_last(h, "Remove");
    wait_idle(h);
}

/// Unfolds "Removed accounts (n)".
fn unfold_removed(h: &mut AppHarness, n: usize) {
    press_label(h, &format!("Removed accounts ({n})"));
    h.run_steps(3);
}

#[test]
fn remove_hides_row_and_push_targets() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-remove", fs.clone(), l.clone());
    // Copies to push from, then the main account's game folder open (clean).
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    press_label(&mut h, "Open Test Main · u0 game folder");
    wait_idle(&mut h);
    assert!(app(&h).ws.is_some());
    let before = fs.paths();
    // The confirm says what it does; Cancel does nothing.
    press_label(&mut h, "Remove Test Main · u0");
    h.run_steps(3);
    assert!(shown(&h, "Remove Test Main · u0?") && shown(&h, REMOVE_HIDDEN) && shown(&h, REMOVE_BACK));
    press_last(&mut h, "Cancel");
    h.run_steps(3);
    assert!(removed_file(&fs, &l).is_none());
    remove(&mut h, "Test Main · u0");
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", main.key()));
    assert_eq!(results(&h)[0], "Remove Test Main · u0");
    assert!(app(&h).ws.is_none(), "the clean open session was closed");
    // Nothing deleted: only the removed list was written.
    let mut after = fs.paths();
    after.retain(|p| !p.ends_with("removed-accounts.txt"));
    assert_eq!(after, before);
    // Gone from the rows and the Game files list (the folded section doesn't show it).
    for gone in ["Open Test Main · u0 copy", "Open Test Main · u0 game folder", "Delete Test Main · u0", "Remove Test Main · u0"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    assert!(!shown(&h, "Test Main · u0"));
    assert!(shown(&h, "Removed accounts (1)"));
    // Push offers it neither as a source nor as a target.
    press_label(&mut h, "Push…");
    h.run_steps(4);
    let (_, targets) = dialog(&h);
    assert!(!targets.iter().any(|(a, _)| *a == main), "{targets:?}");
    assert_eq!(targets.len(), 3);
    assert!(h.query_by_role_and_label(Role::RadioButton, "Test Main · u0 copy").is_none());
    assert!(h.query_by_role_and_label(Role::RadioButton, "Test Alt · u10 copy").is_some());
    press_last(&mut h, "Cancel");
    h.run_steps(2);
    // Pull leaves it out.
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    let pulled = newest_run(&h);
    assert!(pulled.iter().any(|t| t.starts_with("Test Alt · u10: ")), "{pulled:#?}");
    assert!(!pulled.iter().any(|t| t.contains("Test Main · u0") || t.contains(&main.key())), "{pulled:#?}");
    // Still removed after the game writes its folder again.
    fs.put(&game_file(&l, &main, FileKind::EntrySwaps), SWAPS_ALT);
    press_label(&mut h, "Refresh");
    wait_idle(&mut h);
    assert!(h.query_by_label("Open Test Main · u0 game folder").is_none());
    // Listed by name in the section, with Bring back and Delete….
    unfold_removed(&mut h, 1);
    assert!(shown(&h, "Test Main · u0"));
    assert!(h.query_by_label("Bring back Test Main · u0").is_some());
    assert!(h.query_by_label("Delete Test Main · u0").is_some());
}

#[test]
fn bring_back_restores_row() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-bring-back", fs.clone(), l.clone());
    remove(&mut h, "Test Main · u0");
    remove(&mut h, "Test Alt · u10");
    assert!(shown(&h, "Removed accounts (2)"));
    unfold_removed(&mut h, 2);
    press_label(&mut h, "Bring back Test Main · u0");
    wait_idle(&mut h);
    assert_eq!(results(&h)[0], "Bring back Test Main · u0");
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", AccountId::fixture(Place::U10).key()));
    assert!(h.query_by_label("Open Test Main · u0 game folder").is_some());
    assert!(h.query_by_label("Remove Test Main · u0").is_some());
    assert!(shown(&h, "Removed accounts (1)"));
    // The last one back: the section is gone, the file empty.
    press_label(&mut h, "Bring back Test Alt · u10");
    wait_idle(&mut h);
    assert_eq!(removed_file(&fs, &l).unwrap(), "");
    assert!(h.query_by_label("Open Test Alt · u10 game folder").is_some());
    assert!(h.query_all_by_label_contains("Removed accounts").next().is_none());
    // Pull includes it again.
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert!(newest_run(&h).iter().any(|t| t.starts_with("Test Main · u0: ")));
}

#[test]
fn remove_refused_with_unsaved_edits() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-remove-unsaved", fs.clone(), l.clone());
    press_label(&mut h, "Open Test Main · u0 game folder");
    wait_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.ws.as_mut().unwrap().session.prefs_mut().unwrap().hidden_ground_items_mut().push("Unsaved test".into());
    h.run_steps(2);
    press_label(&mut h, "Remove Test Main · u0");
    wait_idle(&mut h);
    assert!(!shown(&h, "Remove Test Main · u0?"), "no confirm");
    assert!(shown(&h, "Save or discard Test Main · u0's changes first."));
    assert_eq!(results(&h)[0], "Remove Test Main · u0");
    assert!(removed_file(&fs, &l).is_none(), "nothing written");
    assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "still open, edits kept");
    // Another account's unsaved edits don't stop it; that session stays open.
    remove(&mut h, "Test Alt · u10");
    assert!(app(&h).ws.is_some());
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", AccountId::fixture(Place::U10).key()));
    // The file can't be written: Results says so, and nothing changes.
    app_discard(&mut h);
    fs.fail_writes_under(&norm(&l.sync_dir));
    remove(&mut h, "Test Main · u0");
    assert_eq!(results(&h)[0], "Remove Test Main · u0");
    assert!(newest_run(&h).iter().any(|t| t.starts_with("Could not write removed-accounts.txt")), "{:?}", newest_run(&h));
    assert!(h.query_by_label("Open Test Main · u0 game folder").is_some());
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", AccountId::fixture(Place::U10).key()));
}

fn app_discard(h: &mut AppHarness) {
    h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session.discard();
    h.run_steps(2);
}

#[test]
fn removed_section_absent_when_none() {
    let (fs, l) = accounts_fs();
    // Lines that aren't account keys remove nothing.
    fs.put(&norm(&l.sync_dir.join("removed-accounts.txt")), b"junk\nu0-\n");
    let mut h = phone_on("acct-removed-none", fs, l);
    h.run_steps(2);
    assert!(h.query_all_by_label_contains("Removed accounts").next().is_none());
    for label in four_labels() {
        assert!(h.query_by_label(&format!("Remove {label}")).is_some(), "{label}: Remove…");
    }
}

// ---- Delete an account permanently (Task 12x) ----------------------------------------

/// Puts a backup of the swaps in `a`'s backups folder; its path.
fn with_backup(fs: &MemFs, l: &Layout, a: &AccountId) -> String {
    let p = backup_file(l, a, "entryswaps_20261207_120000.dat");
    fs.put(&p, SWAPS);
    p
}

#[test]
fn delete_dialog_lists_all_three() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-delete-all-three", fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    with_backup(&fs, &l, &main);
    let boxes = |h: &AppHarness| h.query_all_by_role(Role::CheckBox).count();
    let before = boxes(&h);
    ask_delete(&mut h, "Test Main · u0");
    assert!(shown(&h, "Delete Test Main · u0 permanently"));
    // Each folder by its full path, in order, with what is in it.
    let path = |h: &AppHarness, p: String| points(h, h.query_all_by_label(&p).next().unwrap_or_else(|| panic!("no {p}")).rect()).top();
    let (game, copy, backups) = (
        path(&h, norm(&main.base(&l).unwrap())),
        path(&h, norm(&l.current_copies(&main))),
        path(&h, norm(&l.backup_dir_for(&main))),
    );
    assert!(game < copy && copy < backups, "game folder, copy, backups");
    let t = osrs_sync::shown_time(osrs_sync::parse_backup_name("entryswaps_20261207_120000.dat").unwrap().1);
    assert!(shown(&h, &format!("  osrs_backups/{MAIN_KEY}/: 1 backup file, {t} … {t}")), "the backups, summed up");
    assert!(!shown(&h, "  entryswaps_20261207_120000.dat"), "not listed by name");
    assert!(shown(&h, WARNING) && shown(&h, BACKUPS_GO));
    // No per-part choice: the dialog's only tick box is "I understand".
    assert_eq!(boxes(&h), before + 1);
    assert!(!delete_enabled(&h));
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(
        newest_run(&h)[0],
        format!("Test Main · u0: deleted users/5555555555555555555/, current/{MAIN_KEY}/ and osrs_backups/{MAIN_KEY}/")
    );
    for dir in [main.base(&l).unwrap(), l.current_copies(&main), l.backup_dir_for(&main)] {
        assert!(!osrs_sync::Fs::is_dir(&*fs, &dir).unwrap(), "{dir:?}");
    }
    assert!(!shown(&h, "Test Main · u0"), "gone from the list");
    // Another account's copy is untouched.
    assert!(osrs_sync::Fs::is_dir(&*fs, &l.current_copies(&AccountId::fixture(Place::U10))).unwrap());
}

/// The Delete dialog sums up a backups folder instead of listing it: how many files, and the
/// oldest and newest times of those whose names are backup names. A name that isn't one
/// counts but gives no time; with none that are, only the count.
#[test]
fn delete_dialog_summarises_the_backups_folder() {
    let x = other_u0();
    let time = |n: &str| osrs_sync::shown_time(osrs_sync::parse_backup_name(n).unwrap().1);
    // Whether the dialog for the folder with `names` shows exactly `want` as its summary.
    let summary = |tag: &str, names: &[String], want: String| {
        let (fs, l) = accounts_fs();
        // A copy gives the account a name and a Delete… button.
        fs.put(&format!("{}/preferences2.dat", norm(&l.current_copies(&x))), &prefs_named("Test Alt"));
        for n in names {
            fs.put(&backup_file(&l, &x, n), b"x");
        }
        let mut h = phone_on(tag, fs, l);
        ask_delete(&mut h, "Test Alt · u0");
        assert!(h.query_all_by_label_contains("entryswaps_2026").next().is_none(), "no names listed");
        assert!(shown(&h, &want), "{want}");
        assert_eq!(h.query_all_by_label_contains(" backup file").count(), 1, "one summary line");
    };
    let day = |d: u32| format!("entryswaps_202611{d:02}_100000.dat");
    let mut names: Vec<String> = (1..=30).map(day).collect();
    names.push("notes.txt".into());
    let key = x.key();
    summary("acct-delete-sum-many", &names, format!("  osrs_backups/{key}/: 31 backup files, {} … {}", time(&day(1)), time(&day(30))));
    summary("acct-delete-sum-junk", &["notes.txt".into()], format!("  osrs_backups/{key}/: 1 backup file"));
}

#[test]
fn backups_only_account_can_be_deleted() {
    let (fs, l) = accounts_fs();
    let x = other_u0();
    fs.put(&backup_file(&l, &x, "preferences2_20261205_100000.dat"), &prefs_named("Test Alt"));
    let bk = with_backup(&fs, &l, &x);
    let mut h = phone_on("acct-delete-backups-only", fs.clone(), l.clone());
    assert!(shown(&h, "Test Alt · u0 (backups only)"));
    // Delete… on its own row, like every account's.
    let rect = |h: &AppHarness, label: &str| points(h, h.get_by_role_and_label(Role::Button, label).rect());
    let (show, del) = (rect(&h, "Show backups of Test Alt · u0"), rect(&h, "Delete Test Alt · u0"));
    assert!(del.top() >= show.bottom() + 4.0 && del.left() == show.left(), "{del:?} {show:?}");
    ask_delete(&mut h, "Test Alt · u0");
    assert!(shown(&h, "Delete Test Alt · u0 permanently"));
    assert!(shown(&h, &norm(&l.backup_dir_for(&x))));
    assert!(shown(&h, UNDONE) && shown(&h, BACKUPS_GO) && !shown(&h, WARNING));
    // Only backups: the game may run.
    fs.set_running(true);
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(newest_run(&h)[0], "Test Alt · u0: deleted osrs_backups/u0-12222222222222222222/");
    assert!(fs.get(&bk).is_none());
    assert!(!shown(&h, "Test Alt · u0 (backups only)"), "gone from the list");
    assert!(h.query_by_label("Delete Test Alt · u0").is_none());
}

#[test]
fn removed_account_can_be_deleted() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-delete-removed", fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    with_backup(&fs, &l, &main);
    remove(&mut h, "Test Main · u0");
    remove(&mut h, "Test Alt · u10");
    unfold_removed(&mut h, 2);
    // Delete… on a row of its own below Bring back, left-aligned, a gap between.
    let rect = |h: &AppHarness, label: &str| points(h, h.get_by_role_and_label(Role::Button, label).rect());
    let (back, del) = (rect(&h, "Bring back Test Main · u0"), rect(&h, "Delete Test Main · u0"));
    assert!(del.top() >= back.bottom() + 4.0, "{del:?} {back:?}");
    assert_eq!(del.left(), back.left());
    ask_delete(&mut h, "Test Main · u0");
    assert!(shown(&h, "Delete Test Main · u0 permanently"));
    for dir in [main.base(&l).unwrap(), l.current_copies(&main), l.backup_dir_for(&main)] {
        assert!(shown(&h, &norm(&dir)), "{dir:?}");
    }
    assert!(shown(&h, "It is taken off Removed accounts."));
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(results(&h)[0], "Delete Test Main · u0");
    for dir in [main.base(&l).unwrap(), l.current_copies(&main), l.backup_dir_for(&main)] {
        assert!(!osrs_sync::Fs::is_dir(&*fs, &dir).unwrap(), "{dir:?}");
    }
    // Its line is gone, the other's kept; gone from every list at once.
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", AccountId::fixture(Place::U10).key()));
    assert!(shown(&h, "Removed accounts (1)"));
    assert!(h.query_by_label("Bring back Test Main · u0").is_none());
    assert!(h.query_by_label("Delete Test Main · u0").is_none());
    assert!(!shown(&h, "Test Main · u0"));
    // A removed account with nothing left but its line: Delete takes the line out.
    osrs_sync::removed::write(&*fs, &l, &std::collections::BTreeSet::from([main.clone(), AccountId::fixture(Place::U10)])).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().as_mut().unwrap().sync.refresh_status(&ctx);
    wait_idle(&mut h);
    h.run_steps(2);
    ask_delete(&mut h, "Test Main · u0");
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(newest_run(&h)[0], "Test Main · u0: taken off the removed accounts");
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", AccountId::fixture(Place::U10).key()));
}

#[test]
fn all_removed_says_so() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-all-removed", fs.clone(), l.clone());
    for label in four_labels() {
        remove(&mut h, &label);
    }
    assert!(shown(&h, "All accounts are removed (see Removed accounts)."));
    assert!(shown(&h, "All accounts on u0 are removed."));
    assert!(shown(&h, "All accounts on u10 are removed."));
    assert!(!h.query_all_by_label_contains("No accounts found").any(|_| true));
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert_eq!(newest_run(&h), ["All accounts on this phone are removed (see Removed accounts)."]);
    assert!(!h.query_all_by_label_contains("No account folders found").any(|_| true));
}

/// A side that never had accounts keeps "No accounts found yet…", even with a removed
/// account (one whose folders are elsewhere or gone).
#[test]
fn no_accounts_with_removed_elsewhere_says_none_found() {
    let fs = Arc::new(MemFs::new());
    let l = Layout::android_default();
    let removed = std::collections::BTreeSet::from([AccountId::fixture(Place::Pc)]);
    osrs_sync::removed::write(&*fs, &l, &removed).unwrap();
    let h = phone_on("acct-none-removed-elsewhere", fs, l);
    assert!(shown(&h, "Removed accounts (1)"));
    assert!(shown(&h, "No accounts found yet: log in to the game once, then Refresh."));
    assert!(!shown(&h, "All accounts are removed (see Removed accounts)."));
    assert!(shown(&h, "No accounts found on u0") && shown(&h, "No accounts found on u10"));
}

// ---- Session safety: Save, Open, Pull and Push never lose edits (review R3) ---------

/// The open session's hidden ground items.
fn hidden(h: &AppHarness) -> Vec<String> {
    app(h).ws.as_ref().unwrap().session.prefs().ok().unwrap().hidden_ground_items().to_vec()
}

fn hides(h: &AppHarness, name: &str) -> bool {
    hidden(h).iter().any(|n| n == name)
}

/// Hides one more ground item in the open session, as an edit on the Ground screen does.
fn hide_in_session(h: &mut AppHarness, name: &str) {
    let a = h.state_mut().as_mut().unwrap();
    a.ws.as_mut().unwrap().session.prefs_mut().unwrap().hidden_ground_items_mut().push(name.into());
}

/// `bytes` (a preferences2.dat) with `name` hidden too.
fn with_hidden(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut p = Prefs::parse(bytes).unwrap();
    p.hidden_ground_items_mut().push(name.into());
    p.to_bytes().unwrap()
}

fn session_clean(h: &AppHarness) -> bool {
    app(h).ws.as_ref().unwrap().session.dirty().is_empty()
}

const EDITED_WHILE_SAVING: &str =
    "Test Main · u0 copy: edits made while saving are kept and not saved yet; Save again to write them.";

/// A save finishing while the user edits on another screen keeps those edits (and is
/// taken in there, so Back works again at once); Results says to save again.
#[test]
fn save_keeps_edits_made_meanwhile_on_another_screen() {
    let (mut h, fs, l) = dirty_main_copy("acct-save-meanwhile");
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.screen = Screen::Ground;
    a.sync.save_for_test(&ctx, &a.ws);
    hide_in_session(&mut h, "Meanwhile");
    wait_idle(&mut h);
    assert_eq!(app(&h).screen, Screen::Ground, "taken in on the Ground screen");
    assert!(hides_unsaved(&main_copy(&fs, &l)), "the save wrote its snapshot");
    assert!(hides(&h, "Meanwhile"), "the edit made meanwhile is kept");
    assert!(!session_clean(&h), "and still unsaved");
    assert!(newest_run(&h).iter().any(|t| t == EDITED_WHILE_SAVING), "{:?}", newest_run(&h));
    // Saving again writes it.
    let a = h.state_mut().as_mut().unwrap();
    a.sync.save_for_test(&ctx, &a.ws);
    wait_idle(&mut h);
    let copy = Prefs::parse(&main_copy(&fs, &l)).unwrap();
    assert!(copy.hidden_ground_items().iter().any(|n| n == "Meanwhile"));
    assert!(session_clean(&h), "read back after a save with no edits meanwhile");
}

/// An open finishing after the open session was edited meanwhile keeps that session.
#[test]
fn open_keeps_edits_made_meanwhile() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-open-meanwhile", fs, l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    press_label(&mut h, "Open Test Main · u0 copy");
    wait_idle(&mut h);
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.sync.open_for_test(&ctx, &a.ws, SaveTarget::Game(main.clone()), l.clone());
    hide_in_session(&mut h, "Meanwhile");
    wait_idle(&mut h);
    assert!(source(&h).is_current_of(&l, &main), "still the copy");
    assert!(hides(&h, "Meanwhile"), "its edit is kept");
    assert_eq!(results(&h)[0], "Open Test Main · u0 game");
    let refused = "Refused: Test Main · u0 copy was edited meanwhile; its edits are kept. Save or Discard them, then try again";
    assert!(shown(&h, refused));
}

/// The main account's game preferences2.dat with "From game" hidden too, as if changed
/// in the game since the last pull.
fn changed_in_game(fs: &MemFs, l: &Layout) {
    let path = game_file(l, &AccountId::fixture(Place::U0), FileKind::Preferences2);
    fs.put(&path, &with_hidden(&fs.get(&path).unwrap(), "From game"));
}

/// A pull rewriting the open copy reads it again when it has no unsaved edits.
#[test]
fn pull_reloads_a_clean_open_copy() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-pull-reload", fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    press_label(&mut h, "Open Test Main · u0 copy");
    wait_idle(&mut h);
    changed_in_game(&fs, &l);
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert!(hides(&h, "From game"), "{:?}", hidden(&h));
    assert!(session_clean(&h));
}

/// A pull rewriting the open copy keeps its unsaved edits and says so; Discard then
/// shows the pulled files (it reads them again).
#[test]
fn pull_keeps_a_dirty_open_copy_and_discard_shows_the_new_files() {
    let (mut h, fs, l) = dirty_main_copy("acct-pull-dirty");
    changed_in_game(&fs, &l);
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert!(hides(&h, "Unsaved test") && !hides(&h, "From game"), "{:?}", hidden(&h));
    let note = "Test Main · u0 copy: open with unsaved edits, so it was not reloaded; Discard to see the new files. Saving writes your open version over them.";
    assert!(newest_run(&h).iter().any(|t| t == note), "{:?}", newest_run(&h));
    discard_changes(&mut h);
    wait_idle(&mut h);
    assert!(hides(&h, "From game") && !hides(&h, "Unsaved test"), "read again: {:?}", hidden(&h));
    assert!(session_clean(&h));
}

/// A push rewriting the open game folder reads it again when it has no unsaved edits.
#[test]
fn push_reloads_a_clean_open_game_folder() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-push-reload", fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    let alt_copy = norm(&l.current_path(&alt_u0(), FileKind::Preferences2));
    fs.put(&alt_copy, &with_hidden(&fs.get(&alt_copy).unwrap(), "From alt"));
    press_label(&mut h, "Open Test Main · u0 game folder");
    wait_idle(&mut h);
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.sync.push_for_test(&ctx, &a.ws, osrs_sync::PushSource::From(alt_u0()), vec![main.clone()]);
    wait_idle(&mut h);
    assert!(matches!(source(&h), SaveTarget::Game(a) if a == main));
    assert!(hides(&h, "From alt"), "{:?}", hidden(&h));
    assert!(session_clean(&h));
}

/// A Discard whose re-read fails for every file (root refused for a moment) keeps the
/// discarded session as it is, rather than locking every file, and says so.
#[test]
fn discard_keeps_the_session_when_nothing_can_be_read_again() {
    let (mut h, fs, l) = dirty_main_copy("acct-discard-unreadable");
    fs.fail_reads_under(&norm(&l.current_copies(&AccountId::fixture(Place::U0))));
    discard_changes(&mut h);
    wait_idle(&mut h);
    assert!(!hides(&h, "Unsaved test"), "the edits are gone");
    assert!(session_clean(&h));
    assert_eq!(results(&h)[0], "Discard changes to Test Main · u0 copy");
    let note = "Test Main · u0 copy: its files could not be read again, so what is open is kept";
    assert!(newest_run(&h)[0].starts_with(note), "{:?}", newest_run(&h));
}

#[test]
fn choosing_current_as_the_sync_folder_uses_its_parent() {
    let mut h = harness("acct-sync-guard", vec2(1000.0, 720.0));
    to_swaps(&mut h);
    h.get_by_label("Sync").click();
    h.run_steps(2);
    let sync = PathBuf::from("osrs-sync-test").join("sync");
    let picked = sync.join("current");
    h.state_mut().as_mut().unwrap().sync.pick_sync_dir_for_test(picked.clone());
    press_label(&mut h, "Choose…");
    h.run_steps(2);
    assert_eq!(app(&h).sync.sync_dir_for_test(), Some(sync.as_path()));
    let note = format!("Using {}: {} is inside the sync folder.", sync.display(), picked.display());
    assert!(shown(&h, &note), "the note is shown");
    wait_idle(&mut h);
    assert!(shown(&h, &note), "the note survives the pick's own refresh");
    let ctx = h.ctx.clone();
    h.state_mut().as_mut().unwrap().sync.refresh_accounts(&ctx);
    h.run_steps(2);
    assert!(!shown(&h, &note), "the note goes when a job starts");
}
