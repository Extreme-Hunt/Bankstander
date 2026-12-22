//! Accounts (Task 12h; the Accounts home since UX step 2): the account cards and their ⋯
//! menus, "Copy settings to accounts…" and its confirm, and names read in a background job. Driven headless with egui_kittest
//! (synthetic input into the app's own queue only) on an in-memory phone layout.

use super::*;
use eframe::egui::accesskit::{Role, Toggled};
use osrs_formats::{Prefs, Value};
use osrs_sync::SaveTarget;
use std::sync::Arc;

const PREFS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat");
const SWAPS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swaps_u0.dat");
pub(super) const SWAPS_ALT: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swapsalt_u0.dat");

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

/// How the four are shown (and their cards read out after "Open "), in the same order.
pub(super) fn four_labels() -> Vec<String> {
    vec![format!("{LONG} 6789 · Personal"), "Test Main · Personal".into(), format!("{LONG} 6543 · Work"), "Test Alt · Work".into()]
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

pub(super) fn game_file(l: &Layout, a: &AccountId, k: FileKind) -> String {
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

/// The phone's Accounts screen (412x915) on `fs`, after its first account read.
pub(super) fn phone_on(tag: &str, fs: Arc<MemFs>, l: Layout) -> AppHarness {
    let mut h = harness(tag, vec2(412.0, 915.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    h
}

fn source(h: &AppHarness) -> SaveTarget {
    app(h).ws.as_ref().expect("a session").session.source.clone()
}

/// Makes every account's copy in `current/` of all its files and its sync record (as a
/// Copy's first step does for its source), then reads the accounts again. A save alone
/// makes only the copies of the kinds it writes: the copy mirrors only the kinds last
/// written through it.
pub(super) fn make_copies(h: &mut AppHarness, fs: &MemFs, l: &Layout) {
    crate::test_support::pull_every(fs, l, chrono::Utc::now());
    h.state_mut().as_mut().unwrap().ctl.refresh_accounts();
    wait_idle(h);
}

/// The accounts other than Test Main · Personal, as shown.
fn others() -> Vec<String> {
    four_labels().into_iter().filter(|t| t != "Test Main · Personal").collect()
}

fn strs(v: &[String]) -> Vec<&str> {
    v.iter().map(|s| s.as_str()).collect()
}

/// Clicks the checkbox labelled `label` (not a status line of the same text).
fn press_role(h: &mut AppHarness, role: Role, label: &str) {
    let n = h.query_all_by_role_and_label(role, label).next().unwrap_or_else(|| panic!("no {role:?} {label:?}"));
    let at = points(h, n.rect()).center();
    click(h, at, PointerButton::Primary);
    h.run_steps(2);
}

fn shown(h: &AppHarness, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

/// Shows `screen` and lets it settle.
pub(super) fn show(h: &mut AppHarness, screen: Screen) {
    h.state_mut().as_mut().unwrap().screen = screen;
    h.run_steps(2);
}

/// Shows Settings with Results (closed until then) open, as a toast's Details does.
pub(super) fn show_results(h: &mut AppHarness) {
    h.state_mut().as_mut().unwrap().ctl.show_results();
    show(h, Screen::Settings);
}

/// Dismisses the toasts that stay (a refusal's): they could cover what a test taps next. Ok
/// toasts (an Undo, say) are left: they have a close button too, but a test may still use them.
pub(super) fn dismiss_failed_toasts(h: &mut AppHarness) {
    h.state_mut().as_mut().unwrap().toasts.remove_failed_for_test();
    h.run_steps(1);
}

/// Taps `label`'s card, waits for its account to open (on Swaps), and goes back to Accounts.
/// The settings change the open makes (the account opened last) is written before it
/// returns, so a test's snapshot of the files afterwards never races that write.
pub(super) fn open_game(h: &mut AppHarness, label: &str) {
    show(h, Screen::Accounts);
    dismiss_failed_toasts(h);
    press_label(h, &format!("Open {label}"));
    wait_idle(h);
    assert_eq!(app(h).screen, Screen::Swaps, "opened: {label}");
    show(h, Screen::Accounts);
    app(h).ctl.flush_settings();
}

/// Opens `a`'s old copy in `current/` (as a draft or "Open folder…" still can), and waits.
pub(super) fn open_copy_folder(h: &mut AppHarness, l: &Layout, a: &AccountId) {
    let a2 = h.state_mut().as_mut().unwrap();
    a2.ctl.open_for_test(&a2.ws, SaveTarget::current(l, a), l.clone());
    wait_idle(h);
    show(h, Screen::Accounts);
    // As `open_game`: its settings change written before any snapshot of the files.
    app(h).ctl.flush_settings();
}

/// Picks `entry` in the ⋯ menu of `label`'s card.
pub(super) fn more(h: &mut AppHarness, label: &str, entry: &str) {
    show(h, Screen::Accounts);
    dismiss_failed_toasts(h);
    press_label(h, &format!("More for {label}"));
    h.run_steps(2);
    // The menu's (on a wide window the details have buttons of the same names).
    press_last(h, entry);
}

/// Whether Settings' Results show a line `text` (Accounts is shown again afterwards).
fn in_results(h: &mut AppHarness, text: &str) -> bool {
    let back = app(h).screen;
    show_results(h);
    let found = shown(h, text);
    show(h, back);
    found
}

#[test]
fn open_list_shows_all_accounts_by_name() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-open", fs, l);
    // A card per account: its name (with the last digits when two share it) and where it is.
    for label in four_labels() {
        assert!(h.query_by_role_and_label(Role::Button, &format!("Open {label}")).is_some(), "{label}: its card");
    }
    for text in [&format!("{LONG} 6789"), &format!("{LONG} 6543"), "Test Main", "Test Alt", "Personal", "Work"] {
        assert!(shown(&h, text), "{text}");
    }
    open_game(&mut h, &format!("{LONG} 6789 · Personal"));
    assert!(matches!(source(&h), SaveTarget::Game(a) if a == alt_u0()));
    assert!(app(&h).ws.as_ref().unwrap().session.swaps().ok().is_some(), "its swaps are loaded");
    assert!(h.query_by_role_and_label(Role::Button, &format!("{LONG} 6789 · Personal")).is_some(), "the chip names the open account");
    assert_eq!(h.query_all_by_label("editing").count(), 1, "its card is marked");
    open_game(&mut h, "Test Alt · Work");
    assert_eq!(source(&h), SaveTarget::Game(AccountId::fixture(Place::U10)));
}

#[test]
fn copy_confirm_lists_targets() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-copy-confirm", fs.clone(), l.clone());
    let main = AccountId::fixture(Place::U0);
    let targets = [format!("{LONG} 6789 · Personal"), format!("{LONG} 6543 · Work")];
    let t = strs(&targets);
    let choose = |h: &mut AppHarness| {
        open_copy(h, "Test Main · Personal");
        copy_next(h, &t);
        assert!(shown(h, &format!("Copy Test Main · Personal to {}?", t.join(", "))), "the confirm");
    };
    choose(&mut h);
    assert!(shown(&h, "The game's current files are backed up first."));
    // The files are folded under "Files", by target (the source is in the title): its
    // name, then what it gets in the Copy dialog's words, the file after.
    let heading = |t: &str| format!("{t}:");
    assert!(!shown(&h, &heading(t[0])), "folded");
    press_label(&mut h, "Files");
    h.run_steps(2);
    let files = ["  Swaps (entryswaps.dat)", "  Shift-click swaps (entryswapsalt.dat)", "  Bank tags, ground items and client settings (preferences2.dat)"];
    let want: Vec<String> = t.iter().flat_map(|t| std::iter::once(heading(t)).chain(files.iter().map(|f| f.to_string()))).collect();
    // Each line in reading order (a wrapped one is also read out in runs: those are left out).
    let mut lines: Vec<String> = h.query_all_by(|_| true).filter_map(|n| { let a = n.accesskit_node(); a.label().or(a.value()).map(|l| l.to_string()) }).filter(|l| want.contains(l)).collect();
    lines.dedup();
    assert_eq!(lines, want, "grouped by target");
    assert!(!shown(&h, "Test Alt · Work:"), "unticked: not listed");
    // The game started since Next: refused, and nothing is written.
    fs.set_running(true);
    let before = snapshot(&fs);
    press_last(&mut h, "Copy");
    wait_idle(&mut h);
    assert!(shown(&h, "Not copied: the game is running"), "the toast");
    assert!(in_results(&mut h, "Not copied: the game is running"), "Results");
    assert_eq!(snapshot(&fs), before);
    fs.set_running(false);
    choose(&mut h);
    press_last(&mut h, "Copy");
    wait_idle(&mut h);
    let game = |k| fs.get(&game_file(&l, &main, k)).unwrap();
    for a in [alt_u0(), alt_u10()] {
        for k in FileKind::ALL {
            let got = fs.get(&game_file(&l, &a, k)).unwrap();
            if k == FileKind::Preferences2 {
                // Each account keeps its own name.
                assert_eq!(osrs_formats::Prefs::read_str(&got, osrs_sync::NAME_KEY).as_deref(), Some(LONG), "{a:?}");
                assert_eq!(got, osrs_sync::with_name_of(&game(k), Some(&prefs_named(LONG)), &osrs_sync::Versions::default()).unwrap());
            } else {
                assert_eq!(got, game(k), "{a:?} {k:?}");
            }
        }
    }
    let u10 = AccountId::fixture(Place::U10);
    assert_eq!(fs.get(&game_file(&l, &u10, FileKind::Preferences2)).unwrap(), prefs_named("Test Alt"), "unticked: untouched");
    assert_eq!(fs.get(&game_file(&l, &u10, FileKind::EntrySwapsAlt)), None);
    // A file the target lacked was created from the copy, and says so.
    assert!(in_results(&mut h, &format!("Test Main · Personal's settings -> {LONG} 6543 · Work: entryswapsalt.dat (new file)")));
    assert!(shown(&h, "Copied to 2 accounts"));
}

/// Every file in `fs` and its bytes.
fn snapshot(fs: &MemFs) -> Vec<(String, Option<Vec<u8>>)> {
    let mut paths = fs.paths();
    paths.sort();
    paths.into_iter().map(|p| (p.clone(), fs.get(&p))).collect()
}

const CHANGED_IN_GAME: &str = "changed in the game since the last copy; copying replaces those changes";

#[test]
fn copy_confirm_names_game_files_changed_since_the_last_copy() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-copy-conflict", fs.clone(), l.clone());
    make_copies(&mut h, &fs, &l);
    let others = others();
    main_to_others(&mut h);
    assert!(shown(&h, &format!("Copy Test Main · Personal to {}?", others.join(", "))));
    assert!(!h.query_all_by_label_contains(CHANGED_IN_GAME).any(|_| true), "nothing changed since the last sync");
    press_last(&mut h, "Cancel");
    h.run_steps(3);
    // Played on the long-named u0 account since.
    fs.put(&game_file(&l, &alt_u0(), FileKind::EntrySwaps), b"1\nplayed\n");
    main_to_others(&mut h);
    assert!(shown(&h, &format!("{LONG} 6789 · Personal: entryswaps.dat {CHANGED_IN_GAME}")));
    assert_eq!(h.query_all_by_label_contains(CHANGED_IN_GAME).count(), 1, "only that file");
    // Said first.
    let top = |h: &AppHarness, text: &str| points(h, h.query_all_by_label_contains(text).next().unwrap().rect()).top();
    assert!(top(&h, CHANGED_IN_GAME) < top(&h, "The game's current files are backed up first."));
    assert!(h.query_by_role_and_label(Role::Button, "Copy").is_some(), "it can still be copied");
    press_last(&mut h, "Cancel");
    h.run_steps(3);
}

/// The check compares with what the copy writes, the source's game files: a source that
/// has never been copied (no copy in current/) still gets the target's changes named.
#[test]
fn copy_from_a_source_without_a_copy_names_the_targets_changes() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-copy-conflict-no-copy", fs.clone(), l.clone());
    // Every account synced once (the target's sync record); then the source's copy goes.
    make_copies(&mut h, &fs, &l);
    let source = alt_u0();
    for k in FileKind::ALL {
        fs.remove(&norm(&l.current_path(&source, k)));
    }
    // Played on Test Alt · Work since.
    fs.put(&game_file(&l, &AccountId::fixture(Place::U10), FileKind::EntrySwaps), b"1\nplayed\n");
    let from = format!("{LONG} 6789 · Personal");
    open_copy(&mut h, &from);
    copy_next(&mut h, &["Test Alt · Work"]);
    assert!(shown(&h, &format!("Copy {from} to Test Alt · Work?")));
    assert!(shown(&h, &format!("Test Alt · Work: entryswaps.dat {CHANGED_IN_GAME}")));
    press_last(&mut h, "Cancel");
    h.run_steps(3);
}

/// A game file the check can't read is named in the confirm, and the copy is still offered.
#[test]
fn a_game_file_that_cannot_be_checked_is_named_in_the_copy_confirm() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-copy-check-fails", fs.clone(), l.clone());
    make_copies(&mut h, &fs, &l);
    fs.fail_reads_under(&game_file(&l, &alt_u0(), FileKind::EntrySwaps));
    main_to_others(&mut h);
    assert!(shown(&h, &format!("Copy Test Main · Personal to {}?", others().join(", "))));
    assert!(h.query_all_by_label_contains(&format!("{LONG} 6789 · Personal: entryswaps.dat could not be checked: ")).any(|_| true));
    assert!(h.query_by_role_and_label(Role::Button, "Copy").is_some(), "it can still be copied");
    press_last(&mut h, "Cancel");
    h.run_steps(3);
}

#[test]
fn results_use_display_names() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-results", fs, l);
    copy_to(&mut h, "Test Main · Personal", &[&format!("{LONG} 6543 · Work")]);
    for line in [
        "Test Main · Personal: entryswaps.dat -> current/u0-5555555555555555555/".to_string(),
        "Test Main · Personal: entryswapsalt.dat -> current/u0-5555555555555555555/".to_string(),
        format!("Test Main · Personal's settings -> {LONG} 6543 · Work: entryswapsalt.dat (new file)"),
    ] {
        assert!(in_results(&mut h, &line), "{line}");
    }
    show_results(&mut h);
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
    assert!(results(&mut h).is_empty());
    assert_eq!(fs.get(&flat).unwrap(), b"old flat");
    // A copy runs as usual and leaves it where it is.
    copy_to(&mut h, "Test Main · Personal", &["Test Alt · Work"]);
    assert_eq!(results(&mut h), ["Copy Test Main · Personal to 1 account"]);
    show_results(&mut h);
    assert!(!h.query_all_by_label_contains("Refused").any(|_| true));
    assert_eq!(fs.get(&flat).unwrap(), b"old flat");
}

#[test]
fn names_load_in_background_and_refresh() {
    let fs = Arc::new(MemFs::new());
    let l = Layout::android_default();
    let mut h = phone_on("acct-names", fs.clone(), l.clone());
    const NONE: &str = "No accounts found yet: log in to the game once, then Refresh.";
    assert!(shown(&h, NONE));
    // A game folder appears, its preferences2.dat without a name.
    let main = AccountId::fixture(Place::U0);
    fs.put(&game_file(&l, &main, FileKind::EntrySwaps), SWAPS);
    fs.put(&game_file(&l, &main, FileKind::Preferences2), b"not prefs");
    press_label(&mut h, "Refresh");
    assert!(app(&h).ctl.busy_for_test(), "read in a background job");
    wait_idle(&mut h);
    assert!(h.query_by_label("Open … 5555 · Personal").is_some());
    assert!(!shown(&h, NONE));
    assert!(!shown(&h, "Missing entryswapsalt.dat"), "no Shift-click swaps yet: normal, not said");
    // The name is cached: a status read (as after a save or push) doesn't read it again.
    fs.put(&game_file(&l, &main, FileKind::Preferences2), &prefs_named("Test Main"));
    h.state_mut().as_mut().unwrap().ctl.refresh_status();
    wait_idle(&mut h);
    assert!(h.query_by_label("Open … 5555 · Personal").is_some());
    // Refresh reads it.
    press_label(&mut h, "Refresh");
    wait_idle(&mut h);
    assert!(h.query_by_label("Open Test Main · Personal").is_some());
}

const UNSAVED: &str = "Unsaved changes in Ground items are not included.";

/// With the copies made, opens the main account's old copy in `current/` (as a draft can)
/// and hides one more ground item in it without saving.
pub(super) fn dirty_main_copy(tag: &str) -> (AppHarness, Arc<MemFs>, Layout) {
    let (fs, l) = accounts_fs();
    let mut h = phone_on(tag, fs.clone(), l.clone());
    make_copies(&mut h, &fs, &l);
    open_copy_folder(&mut h, &l, &AccountId::fixture(Place::U0));
    let a = h.state_mut().as_mut().unwrap();
    let s = &mut a.ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().push("Unsaved test".into());
    });
    h.run_steps(2);
    (h, fs, l)
}

/// Opens the main account's game folder and hides one more ground item in it without
/// saving.
pub(super) fn dirty_main_game(tag: &str) -> (AppHarness, Arc<MemFs>, Layout) {
    let (fs, l) = accounts_fs();
    let mut h = phone_on(tag, fs.clone(), l.clone());
    open_game(&mut h, "Test Main · Personal");
    edit_open(&mut h);
    (h, fs, l)
}

/// Copy settings from the main account to every other account, on to the confirm.
fn main_to_others(h: &mut AppHarness) {
    open_copy(h, "Test Main · Personal");
    copy_next(h, &strs(&others()));
}

fn hides_unsaved(bytes: &[u8]) -> bool {
    Prefs::parse(bytes).unwrap().hidden_ground_items().iter().any(|n| n == "Unsaved test")
}

/// The titles of the runs in Results (in Settings), newest first ("12:34:56  Save to …"
/// read as "Save to …"). The screen shown before is shown again.
/// The title of a Results run header, "<when, to the second>  <title>" ("17 Dec
/// 12:58:04  Save"), or `None` for any other text.
fn run_title(s: &str) -> Option<String> {
    let (when, title) = s.split_once("  ")?;
    let t = when.rsplit(' ').next()?.as_bytes();
    (t.len() == 8 && t[2] == b':' && t[5] == b':').then(|| title.to_string())
}

fn results(h: &mut AppHarness) -> Vec<String> {
    let back = app(h).screen;
    show_results(h);
    let v = h.query_all_by(|n| n.role() == Role::Label).filter_map(|n| run_title(&n.accesskit_node().value()?)).collect();
    show(h, back);
    v
}

fn main_copy(fs: &MemFs, l: &Layout) -> Vec<u8> {
    fs.get(&norm(&l.current_path(&AccountId::fixture(Place::U0), FileKind::Preferences2))).unwrap()
}

/// The main account's preferences2.dat in the game.
fn main_game(fs: &MemFs, l: &Layout) -> Vec<u8> {
    fs.get(&game_file(l, &AccountId::fixture(Place::U0), FileKind::Preferences2)).unwrap()
}

/// The accounts other than the main one, and their names.
fn other_accounts() -> Vec<(AccountId, &'static str)> {
    four().into_iter().filter(|(a, _)| *a != AccountId::fixture(Place::U0)).collect()
}

#[test]
fn copy_confirm_warns_of_unsaved_edits_in_the_source() {
    let (mut h, _fs, _l) = dirty_main_game("acct-unsaved-warn");
    main_to_others(&mut h);
    assert!(shown(&h, UNSAVED), "the source has unsaved changes");
    assert!(h.query_by_label("Save and copy").is_some() && h.query_by_label("Copy without them").is_some());
    press_last(&mut h, "Cancel");
    h.run_steps(3);
    // Copying from another account: no warning, a plain Copy.
    open_copy(&mut h, "Test Alt · Work");
    copy_next(&mut h, &[&format!("{LONG} 6789 · Personal")]);
    assert!(!shown(&h, UNSAVED));
    assert!(h.query_by_label("Save and copy").is_none());
    assert!(h.query_by_role_and_label(Role::Button, "Copy").is_some());
    press_last(&mut h, "Cancel");
    h.run_steps(3);
}

/// Unsaved edits only in files left out of the copy aren't mentioned (the open game
/// folder's are in preferences2.dat): a plain Copy.
#[test]
fn copy_confirm_skips_unsaved_edits_in_files_not_copied() {
    let (mut h, _fs, _l) = dirty_main_game("acct-unsaved-not-copied");
    open_copy(&mut h, "Test Main · Personal");
    press_role(&mut h, Role::CheckBox, TAGS_TICK);
    copy_next(&mut h, &strs(&others()));
    assert!(h.query_all_by_label_contains("Copy Test Main · Personal to").next().is_some(), "the confirm");
    assert!(!shown(&h, UNSAVED));
    assert!(h.query_by_label("Save and copy").is_none());
    assert!(h.query_by_role_and_label(Role::Button, "Copy").is_some());
}

#[test]
fn confirm_has_no_name_note() {
    let (mut h, _fs, _l) = dirty_main_game("acct-no-name-note");
    main_to_others(&mut h);
    assert!(h.query_all_by_label_contains("account name").next().is_none());
    assert!(h.query_all_by_label_contains("next log in").next().is_none());
}

#[test]
fn copy_without_them_copies_the_game_files_as_saved() {
    let (mut h, fs, l) = dirty_main_game("acct-unsaved-without");
    main_to_others(&mut h);
    press_last(&mut h, "Copy without them");
    wait_idle(&mut h);
    let game = main_game(&fs, &l);
    assert!(!hides_unsaved(&game), "the edits are not saved");
    for (a, name) in other_accounts() {
        assert_eq!(fs.get(&game_file(&l, &a, FileKind::Preferences2)).unwrap(), pushed_prefs(&game, &a, name), "{a:?}");
    }
    assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "the edits stay unsaved in the editor");
}

#[test]
fn save_and_copy_saves_then_copies() {
    let (mut h, fs, l) = dirty_main_game("acct-unsaved-save");
    main_to_others(&mut h);
    press_last(&mut h, "Save and copy");
    wait_idle(&mut h);
    let game = main_game(&fs, &l);
    assert!(hides_unsaved(&game), "saved to the game first");
    for (a, name) in other_accounts() {
        assert_eq!(fs.get(&game_file(&l, &a, FileKind::Preferences2)).unwrap(), pushed_prefs(&game, &a, name), "{a:?}");
    }
    assert!(app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "saved");
    // Both runs are in Results, the copy on top, and each has its toast.
    assert_eq!(results(&mut h)[..2], ["Copy Test Main · Personal to 3 accounts", "Save to Test Main · Personal"]);
    assert!(shown(&h, "Copied to 3 accounts"));
    assert!(h.query_by_label_contains("Saved to the game").is_some());
}

/// "Save and copy" checks the game's files first, as Save does: a file the game changed
/// that also has edits is asked about. "Use the game's" drops the edits, saves nothing,
/// and the copy runs from the game's file.
#[test]
fn save_and_copy_asks_when_the_game_changed_an_edited_file() {
    let (mut h, fs, l) = dirty_main_game("acct-unsaved-conflict");
    // A tag both renamed: a clash the merge can't settle.
    let rename = |p: &mut Prefs, name: &str| {
        let mut t = osrs_formats::read_tags(p).unwrap();
        t[0].name = name.into();
        osrs_formats::write_tags(p, &t).unwrap();
    };
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::BankTags, |p| rename(p, "Mine"));
    let mut p = Prefs::parse(&main_game(&fs, &l)).unwrap();
    p.hidden_ground_items_mut().push("From the game".into());
    rename(&mut p, "Theirs");
    let theirs = p.to_bytes().unwrap();
    fs.put(&game_file(&l, &AccountId::fixture(Place::U0), FileKind::Preferences2), &theirs);
    main_to_others(&mut h);
    press_last(&mut h, "Save and copy");
    wait_idle(&mut h);
    assert!(shown(&h, "The game changed preferences2.dat since you opened it"), "asked first");
    press_last(&mut h, "Use the game's");
    wait_idle(&mut h);
    assert_eq!(main_game(&fs, &l), theirs, "nothing saved over the game's file");
    for (a, name) in other_accounts() {
        assert_eq!(fs.get(&game_file(&l, &a, FileKind::Preferences2)).unwrap(), pushed_prefs(&theirs, &a, name), "{a:?}");
    }
    assert!(app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "the edits are dropped");
    assert!(shown(&h, "Copied to 3 accounts"));
}

#[test]
fn save_and_copy_copies_nothing_when_the_save_fails() {
    let (mut h, fs, l) = dirty_main_game("acct-unsaved-fail");
    main_to_others(&mut h);
    let games: Vec<Vec<u8>> = four().iter().map(|(a, _)| fs.get(&game_file(&l, a, FileKind::Preferences2)).unwrap()).collect();
    fs.fail_writes_under(&norm(&AccountId::fixture(Place::U0).base(&l).unwrap()));
    press_last(&mut h, "Save and copy");
    wait_idle(&mut h);
    for ((a, _), before) in four().iter().zip(games) {
        assert_eq!(fs.get(&game_file(&l, a, FileKind::Preferences2)).unwrap(), before, "{a:?}: untouched");
    }
    // Only the failed save is in Results.
    assert_eq!(results(&mut h), ["Save to Test Main · Personal; nothing copied"]);
    assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "the edits are still there");
}

/// An old backup that retention can't delete after the save (a locked file) is a failed
/// line in Results, but the save itself succeeded: the session is read back, its draft
/// goes, and the copy still runs.
#[test]
fn a_failed_prune_does_not_fail_save_and_copy() {
    let (mut h, fs, l) = dirty_main_game("acct-unsaved-prune-fails");
    let main = AccountId::fixture(Place::U0);
    let dir = norm(&l.backup_dir_for(&main));
    let old: Vec<String> = (1..=6).map(|d| format!("{dir}/2020-01-{d:02}_10-00-00Z/preferences2.dat")).collect();
    for (i, p) in old.iter().enumerate() {
        fs.put(p, format!("old {i}").as_bytes());
    }
    fs.put(&format!("{}/settings.txt", norm(&l.sync_dir)), b"keep_backups=last 5\n");
    fs.fail_writes_under(&old[0]);
    eframe::App::on_exit(h.state_mut().as_mut().unwrap());
    let draft = crate::drafts::dir_for(&app(&h).cache_dir).join(crate::drafts::file_name_of(&SaveTarget::Game(main.clone())));
    assert!(draft.exists(), "a draft of the unsaved edits");
    main_to_others(&mut h);
    press_last(&mut h, "Save and copy");
    wait_idle(&mut h);
    let game = main_game(&fs, &l);
    assert!(hides_unsaved(&game), "saved");
    for (a, name) in other_accounts() {
        assert_eq!(fs.get(&game_file(&l, &a, FileKind::Preferences2)).unwrap(), pushed_prefs(&game, &a, name), "{a:?}: copied");
    }
    assert!(app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "read back as saved");
    assert!(!draft.exists(), "the draft is gone");
    assert_eq!(results(&mut h)[..2], ["Copy Test Main · Personal to 3 accounts", "Save to Test Main · Personal"]);
    let saved = app(&h).ctl.run_lines_for_test(1);
    assert!(
        saved.iter().any(|x| x.starts_with("Could not delete the old backup ") && x.replace('\\', "/").contains("2020-01-01_10-00-00Z/preferences2.dat")),
        "{saved:#?}"
    );
    assert!(fs.get(&old[0]).is_some(), "the locked one stays");
    assert!(fs.get(&old[1]).is_none(), "the next oldest went");
}

/// The main account's preferences2.dat `copy` as copied over account `a` (named `name`):
/// it keeps its own name, except the main account itself, which gets it unchanged.
fn pushed_prefs(copy: &[u8], a: &AccountId, name: &str) -> Vec<u8> {
    if *a == AccountId::fixture(Place::U0) {
        return copy.to_vec();
    }
    osrs_sync::with_name_of(copy, Some(&prefs_named(name)), &osrs_sync::Versions::default()).unwrap()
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

/// Presses "Delete…" on removed account `label`'s row (under Removed accounts) and waits
/// for its folders to be listed.
fn ask_delete_removed(h: &mut AppHarness, label: &str) {
    press_label(h, &format!("Delete {label}"));
    wait_idle(h);
    h.run_steps(2);
}

/// Picks "Delete" in `label`'s ⋯ menu and waits for its folders to be listed.
fn ask_delete(h: &mut AppHarness, label: &str) {
    more(h, label, "Delete\u{2026}");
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
    ask_delete(&mut h, "Test Main · Personal");
    assert!(shown(&h, "Delete Test Main · Personal permanently"));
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
    assert!(in_results(&mut h, "Test Main · Personal: deleted users/5555555555555555555/"));
    assert_eq!(results(&mut h)[0], "Delete Test Main · Personal");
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
    ask_delete(&mut h, "Test Main · Personal");
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Cancel");
    h.run_steps(2);
    assert!(h.query_by_label("Delete for good").is_none(), "closed");
    // Cancel is the default: Enter cancels too. Opened again, it isn't ticked.
    ask_delete(&mut h, "Test Main · Personal");
    assert!(!delete_enabled(&h), "the tick starts off");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.query_by_label("Delete for good").is_none(), "Enter cancelled");
    wait_idle(&mut h);
    assert_eq!(game_files(&fs, &l, &main), before);
    assert!(results(&mut h).is_empty(), "nothing ran");
    assert!(shown(&h, "Open Test Main · Personal"), "still listed");
}

#[test]
fn delete_refused_with_unsaved_edits() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-delete-unsaved", fs.clone(), l.clone());
    // Copies to open.
    make_copies(&mut h, &fs, &l);
    let before = game_files(&fs, &l, &main);
    let refused = "Refused: Test Main · Personal is open with unsaved changes; Save or Discard them first";
    // Its game folder, then its old copy, open with unsaved changes.
    for copy in [false, true] {
        if copy {
            open_copy_folder(&mut h, &l, &main);
        } else {
            open_game(&mut h, "Test Main · Personal");
        }
        let a = h.state_mut().as_mut().unwrap();
        crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Unsaved test".into()));
        h.run_steps(2);
        more(&mut h, "Test Main · Personal", "Delete\u{2026}");
        wait_idle(&mut h);
        assert!(h.query_by_label("Delete for good").is_none(), "no dialog");
        assert!(shown(&h, refused), "copy: {copy}: the toast");
        assert!(in_results(&mut h, refused), "copy: {copy}: Results");
        assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "still open, edits kept");
        assert_eq!(game_files(&fs, &l, &main), before);
        let a = h.state_mut().as_mut().unwrap();
        a.ws.as_mut().unwrap().session.discard();
    }
    // Another account's unsaved edits don't stop it.
    open_game(&mut h, "Test Alt · Work");
    let a = h.state_mut().as_mut().unwrap();
    crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Unsaved test".into()));
    h.run_steps(2);
    ask_delete(&mut h, "Test Main · Personal");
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
    ask_delete(&mut h, "Test Main · Personal");
    assert!(h.query_by_label("Delete for good").is_none(), "no dialog");
    assert_eq!(results(&mut h)[0], "Delete Test Main · Personal");
    assert!(shown(&h, "Refused: No root access"));
    assert_eq!(game_files(&fs, &l, &main), before);
}

#[test]
fn refused_delete_keeps_open_session() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-delete-refused-open", fs.clone(), l.clone());
    let before = game_files(&fs, &l, &main);
    open_game(&mut h, "Test Main · Personal");
    ask_delete(&mut h, "Test Main · Personal");
    press_role(&mut h, Role::CheckBox, TICK);
    // The game starts while the dialog is open.
    fs.set_running(true);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(shown(&h, "Not deleted: the game is running"));
    assert_eq!(results(&mut h)[0], "Delete Test Main · Personal");
    assert!(matches!(source(&h), SaveTarget::Game(a) if a == main), "the session stays open");
    assert_eq!(game_files(&fs, &l, &main), before);
}

/// The desktop with no Backups folder chosen: deleting a PC account needs only the PC
/// client's folder, and it reports in Results like any other run.
#[test]
fn delete_without_layout_reports() {
    let pc_users = test_pc_users();
    let pc = AccountId::new(Place::Pc, "5555555555555555555");
    let fs = Arc::new(MemFs::new());
    let base = norm(&pc_users.join(&pc.id));
    fs.put(&format!("{base}/preferences2.dat"), &prefs_named("Test Main"));
    fs.put(&format!("{base}/entryswaps.dat"), SWAPS);
    let mut h = harness("acct-delete-no-layout", vec2(1000.0, 900.0));
    let a = h.state_mut().as_mut().unwrap();
    assert!(a.ctl.sync_dir.is_none(), "no Backups folder chosen");
    a.ctl.use_fs_only_for_test(fs.clone());
    with_test_pc_client(&mut a.ctl);
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    ask_delete(&mut h, "Test Main · PC");
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(results(&mut h)[0], "Delete Test Main · PC");
    assert!(in_results(&mut h, "Test Main · PC: deleted users/5555555555555555555/"));
    assert!(fs.paths().iter().all(|p| !p.starts_with(&format!("{base}/"))));
    // Refused (the PC client runs): said in Results too.
    fs.put(&format!("{base}/preferences2.dat"), &prefs_named("Test Main"));
    fs.put(&format!("{base}/entryswaps.dat"), SWAPS);
    h.state_mut().as_mut().unwrap().ctl.refresh_accounts();
    wait_idle(&mut h);
    ask_delete(&mut h, "Test Main · PC");
    press_role(&mut h, Role::CheckBox, TICK);
    fs.set_running(true);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(shown(&h, "Not deleted: the game is running"));
    assert_eq!(fs.get(&format!("{base}/entryswaps.dat")).unwrap(), SWAPS);
}

#[test]
fn delete_closes_clean_session_and_relists() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-delete-relist", fs.clone(), l.clone());
    let label = format!("{LONG} 6789 · Personal");
    open_game(&mut h, &label);
    assert!(app(&h).ws.is_some());
    ask_delete(&mut h, &label);
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(app(&h).ws.is_none(), "the clean session was closed");
    assert!(game_files(&fs, &l, &alt_u0()).is_empty());
    // Found again: the account is gone from the list (it had no copy in current/).
    assert!(h.query_by_label(&format!("Open {label}")).is_none(), "not listed");
    assert!(h.query_by_label(&format!("More for {label}")).is_none());
    assert!(in_results(&mut h, &format!("{label}: deleted users/1234567890123456789/")), "Results keep its name");
    for other in ["Test Main · Personal", "Test Alt · Work"] {
        assert!(h.query_by_label(&format!("Open {other}")).is_some(), "{other}");
    }
    // An account with a copy: the copy goes too, so it leaves the list.
    make_copies(&mut h, &fs, &l);
    let main = AccountId::fixture(Place::U0);
    ask_delete(&mut h, "Test Main · Personal");
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    for gone in ["Open Test Main · Personal", "More for Test Main · Personal"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    assert!(!osrs_sync::Fs::is_dir(&*fs, &l.current_copies(&main)).unwrap(), "the copy is deleted");
}

/// Each card fits the screen, its ⋯ at its right end, at every size.
#[test]
fn cards_fit_all_sizes() {
    for size in [vec2(360.0, 800.0), vec2(412.0, 915.0), vec2(915.0, 412.0)] {
        let (fs, l) = accounts_fs();
        let mut h = harness("acct-delete-row", size);
        let a = h.state_mut().as_mut().unwrap();
        a.ctl.set_phone_for_test();
        a.ctl.use_fs_for_test(fs, l);
        a.ctl.refresh_accounts();
        wait_idle(&mut h);
        h.run_steps(3);
        let rect = |h: &AppHarness, label: &str| {
            let n = h.query_all_by_role_and_label(Role::Button, label).next().unwrap_or_else(|| panic!("{size:?}: no {label:?}"));
            points(h, n.rect())
        };
        for label in four_labels() {
            let (card, more) = (rect(&h, &format!("Open {label}")), rect(&h, &format!("More for {label}")));
            assert!(card.left() >= 0.0 && card.right() <= size.x, "{size:?}: {label} fits: {card:?}");
            assert!(card.contains_rect(more), "{size:?}: ⋯ on its card: {more:?} {card:?}");
            assert!(card.right() - more.right() < 16.0, "{size:?}: ⋯ at the right end: {more:?} {card:?}");
        }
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
    // Root allowed now: Check again hides the note and finds the accounts.
    fs.set_root(true);
    press_label(&mut h, "Check again");
    wait_idle(&mut h);
    assert!(!shown(&h, NO_ROOT_NOTE));
    assert!(h.query_by_label("Check again").is_none());
    for label in four_labels() {
        assert!(shown(&h, &format!("Open {label}")), "{label} is listed");
    }
}

/// A users folder that can't be listed is shown as a problem, not as "No accounts found".
#[test]
fn sync_shows_a_failed_listing_not_no_accounts() {
    let (fs, l) = accounts_fs();
    fs.fail_reads_under(&l.u10_users.to_string_lossy().replace('\\', "/"));
    let h = phone_on("acct-failed-listing", fs.clone(), l);
    assert!(h.query_all_by_label_contains("Could not read the accounts on Work: ").next().is_some(), "the failed listing is shown");
    assert!(h.query_by_label("Open Test Main · Personal").is_some(), "the other profile's accounts are listed");
}

#[test]
fn no_root_note_wraps_at_360() {
    let (fs, l) = accounts_fs();
    fs.set_root(false);
    let mut h = harness("acct-no-root-360", vec2(360.0, 800.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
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
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    assert!(!shown(&h, NO_ROOT_NOTE));
    assert!(h.query_by_label("Check again").is_none());
}

const FORCE: &str = crate::controller::FORCE_CLOSE;
const FORCE_TITLE: &str = "Force close Old School RuneScape?";

/// A Delete refused because the game runs.
fn refuse_delete_while_running(h: &mut AppHarness, fs: &MemFs) {
    ask_delete(h, "Test Main · Personal");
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
    assert!(shown(&h, "Not deleted: the game is running"), "the toast");
    assert!(h.query_by_role_and_label(Role::Button, FORCE).is_some(), "the toast offers it");
    show_results(&mut h);
    assert!(force_button(&h), "and Results");
    assert_eq!(fs.stops(), 0, "showing the button stops nothing");
}

#[test]
fn force_close_needs_confirm() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-force-confirm", fs.clone(), l.clone());
    refuse_delete_while_running(&mut h, &fs);
    dismiss_failed_toasts(&mut h);
    show_results(&mut h);
    press_label(&mut h, FORCE);
    h.run_steps(2);
    assert!(shown(&h, FORCE_TITLE));
    assert!(shown(&h, "This stops the game on every profile (Personal and Work), like Force stop in Android's app info. If you are still logged in, the game may lose settings it hasn't saved yet."));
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
    // Confirmed: stops, checks again, says so, and does not retry the Delete.
    press_label(&mut h, FORCE);
    h.run_steps(2);
    press_last(&mut h, "Force close");
    wait_idle(&mut h);
    assert_eq!(fs.stops(), 1);
    assert_eq!(results(&mut h)[0], "Force close game");
    assert!(in_results(&mut h, "Game closed."));
    assert!(!game_files(&fs, &l, &AccountId::fixture(Place::U0)).is_empty(), "the Delete was not retried");
}

/// The PC client's `users/` folder of the desktop tests (in their in-memory folders).
fn test_pc_users() -> PathBuf {
    PathBuf::from("/pc/Jagex/Old School Runescape/users")
}

/// Auto finds the test PC client ([`test_pc_users`]).
fn with_test_pc_client(ctl: &mut crate::controller::Controller) {
    let users = test_pc_users();
    let dir = users.parent().unwrap().to_path_buf();
    ctl.find_clients_for_test(Arc::new(move || vec![osrs_sync::pc_client::ClientFolder { dir: dir.clone(), users: users.clone() }]));
}

/// A desktop with the test PC client's account `pc` on `fs` (its folder in the client's
/// `users/`), a backups folder `/s`, no session open, nothing looked for yet.
fn desktop_with_pc_account(tag: &str, pc: &AccountId) -> (AppHarness, Arc<MemFs>, String) {
    let fs = Arc::new(MemFs::new());
    let base = norm(&test_pc_users().join(&pc.id));
    fs.put(&format!("{base}/preferences2.dat"), &prefs_named("Test Main"));
    fs.put(&format!("{base}/entryswaps.dat"), SWAPS);
    let mut h = harness(tag, vec2(1000.0, 900.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ws = None;
    a.ctl.use_fs_only_for_test(fs.clone());
    a.ctl.sync_dir = Some(PathBuf::from("/s"));
    (h, fs, base)
}

/// Re-review New 1: a start folder (the command line) that is a PC client account's
/// folder waits for the first look for the game folder, then opens as that account (its
/// snapshot kept in step), not as a plain folder.
#[test]
fn a_start_folder_in_the_pc_client_opens_as_that_account() {
    let pc = AccountId::new(Place::Pc, "5555555555555555555");
    let (mut h, _fs, _) = desktop_with_pc_account("acct-start-pc", &pc);
    let a = h.state_mut().as_mut().unwrap();
    with_test_pc_client(&mut a.ctl);
    a.begin(Some(test_pc_users().join(&pc.id)));
    wait_idle(&mut h);
    wait_idle(&mut h);
    assert_eq!(source(&h), SaveTarget::Game(pc));
}

/// Task 6 nit: the game-folder lookup ends without a result (its job stops): the start
/// folder still opens, plain (a `users/<id>` folder still needs the game closed), rather
/// than the app sitting with nothing opened.
#[test]
fn a_start_folder_opens_when_the_lookup_stops_without_a_result() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let pc = AccountId::new(Place::Pc, "5555555555555555555");
    let (mut h, _fs, _) = desktop_with_pc_account("acct-start-lookup-dies", &pc);
    let a = h.state_mut().as_mut().unwrap();
    let users = test_pc_users();
    let died = Arc::new(AtomicBool::new(false));
    let once = died.clone();
    a.ctl.find_clients_for_test(Arc::new(move || {
        if !once.swap(true, Ordering::SeqCst) {
            panic!("the lookup stops (test)");
        }
        vec![osrs_sync::pc_client::ClientFolder { dir: users.parent().unwrap().to_path_buf(), users: users.clone() }]
    }));
    let dir = test_pc_users().join(&pc.id);
    a.begin(Some(dir.clone()));
    wait_idle(&mut h);
    wait_idle(&mut h);
    assert!(died.load(Ordering::SeqCst), "the first lookup stopped");
    assert!(matches!(source(&h), SaveTarget::Folder { dir: d, .. } if d == dir), "{:?}", source(&h));
}

/// Final review I1: a backup set folder (game file names inside) is never opened, by Open
/// folder… nor as the start folder: a save there would write over the backup. The app
/// says why, and the files stay as they were.
#[test]
fn a_backup_folder_is_never_opened() {
    let pc = AccountId::new(Place::Pc, "5555555555555555555");
    let (mut h, fs, _) = desktop_with_pc_account("acct-open-backup", &pc);
    let set = Path::new("/s").join("osrs_backups").join(pc.key()).join("2026-10-01_10-00-00Z");
    fs.put(&format!("{}/entryswaps.dat", norm(&set)), SWAPS);
    let a = h.state_mut().as_mut().unwrap();
    assert!(!a.ctl.open_folder(&a.ws, &set), "Open folder… refuses it");
    assert_eq!(a.ctl.error(), Some("This is a backup folder. Use Backups › Restore to bring a backup back."));
    a.begin(Some(set.clone()));
    wait_idle(&mut h);
    wait_idle(&mut h);
    let opened = app(&h).ws.as_ref().map(|w| w.session.source.clone());
    assert!(!matches!(&opened, Some(SaveTarget::Folder { dir, .. }) if dir.starts_with("/s/osrs_backups")), "{opened:?}");
    show(&mut h, Screen::Accounts);
    assert!(shown(&h, "This is a backup folder. Use Backups › Restore to bring a backup back."), "said on Accounts");
    assert_eq!(fs.get(&format!("{}/entryswaps.dat", norm(&set))).unwrap(), SWAPS);
}

/// Re-review New 1: a folder shaped like a client account folder (`users/<id>`) opened
/// while the game folder is not known needs the game closed all the same.
#[test]
fn an_account_shaped_folder_needs_the_game_closed_unknown_client_or_not() {
    let pc = AccountId::new(Place::Pc, "5555555555555555555");
    let (mut h, fs, base) = desktop_with_pc_account("acct-shaped-pc", &pc);
    let dir = test_pc_users().join(&pc.id);
    let (target, layout) = SaveTarget::for_folder(&dir, Some(Path::new("/s")), None).unwrap();
    assert!(matches!(target, SaveTarget::Folder { .. }), "the client is not known: {target:?}");
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.open_for_test(&a.ws, target, layout);
    wait_idle(&mut h);
    edit_open(&mut h);
    fs.set_running(true);
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.save_for_test(&a.ws);
    wait_idle(&mut h);
    assert!(in_results(&mut h, "Not saved: the game is running"), "{:?}", results(&mut h));
    assert_eq!(fs.get(&format!("{base}/entryswaps.dat")).unwrap(), SWAPS, "nothing written");
}

#[test]
fn desktop_refusal_has_no_force_close() {
    let pc_users = test_pc_users();
    let pc = AccountId::new(Place::Pc, "5555555555555555555");
    let fs = Arc::new(MemFs::new());
    let base = norm(&pc_users.join(&pc.id));
    fs.put(&format!("{base}/preferences2.dat"), &prefs_named("Test Main"));
    fs.put(&format!("{base}/entryswaps.dat"), SWAPS);
    let mut h = harness("acct-force-desktop", vec2(1000.0, 900.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.use_fs_only_for_test(fs.clone());
    with_test_pc_client(&mut a.ctl);
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    ask_delete(&mut h, "Test Main · PC");
    press_role(&mut h, Role::CheckBox, TICK);
    fs.set_running(true);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert!(shown(&h, "Not deleted: the game is running"));
    assert!(h.query_by_role_and_label(Role::Button, FORCE).is_none(), "not in the toast");
    show_results(&mut h);
    assert!(!force_button(&h), "nor in Results");
}

// ---- Delete covers the copy; deleted accounts leave Copy settings (Task 12r) --------

/// The Test Alt account on u0 too (the id of the u10 one), as in the user's screenshot.
fn other_u0() -> AccountId {
    AccountId::new(Place::U0, "12222222222222222222")
}

/// Line texts of the newest run in Results.
fn newest_run(h: &AppHarness) -> Vec<String> {
    app(h).ctl.run_lines_for_test(0)
}

#[test]
fn deleted_account_absent_from_copy_without_restart() {
    let (fs, l) = accounts_fs();
    let x = other_u0();
    fs.put(&game_file(&l, &x, FileKind::Preferences2), &prefs_named("Test Alt"));
    fs.put(&game_file(&l, &x, FileKind::EntrySwaps), SWAPS);
    let mut h = phone_on("acct-delete-then-sync", fs.clone(), l.clone());
    // Copied, so it has a copy in current/, and a backup in osrs_backups/.
    let backups = format!("{}/", norm(&l.backup_dir_for(&x)));
    fs.put(&format!("{backups}2026-12-01_12-00-00Z/entryswaps.dat"), SWAPS);
    make_copies(&mut h, &fs, &l);
    assert!(fs.paths().iter().any(|p| p.starts_with(&backups)), "a backup to delete");
    ask_delete(&mut h, "Test Alt · Personal");
    assert!(shown(&h, "Delete Test Alt · Personal permanently"));
    // All three paths, each with its files.
    assert!(shown(&h, &norm(&x.base(&l).unwrap())));
    assert!(shown(&h, &norm(&l.current_copies(&x))));
    assert!(shown(&h, &norm(&l.backup_dir_for(&x))));
    assert!(shown(&h, BACKUPS_GO) && shown(&h, WARNING));
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(results(&mut h)[0], "Delete Test Alt · Personal");
    assert_eq!(
        newest_run(&h)[0],
        "Test Alt · Personal: deleted users/12222222222222222222/, current/u0-12222222222222222222/ and osrs_backups/u0-12222222222222222222/"
    );
    // Gone from the list, without a restart.
    for gone in ["Open Test Alt · Personal", "More for Test Alt · Personal"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    // Copy offers it neither as a source nor as a target.
    open_copy(&mut h, "Test Main · Personal");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Test Alt · Personal").is_none());
    for t in others() {
        assert!(h.query_by_role_and_label(Role::CheckBox, &t).is_some(), "{t}");
    }
    press_last(&mut h, "Cancel");
    h.run_steps(2);
    // A copy to every other account makes nothing for it.
    copy_to(&mut h, "Test Main · Personal", &strs(&others()));
    assert!(!osrs_sync::Fs::is_dir(&*fs, &l.current_copies(&x)).unwrap());
    assert!(!osrs_sync::Fs::is_dir(&*fs, &x.base(&l).unwrap()).unwrap());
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
    let backup = format!("{}/2026-12-07_12-00-00Z/entryswaps.dat", norm(&l.backup_dir_for(&x)));
    fs.put(&backup, b"bk");
    let mut h = phone_on("acct-delete-copy-only", fs.clone(), l.clone());
    // Listed, but its card can't be opened: no game folder here.
    assert!(h.query_by_label("More for Test Alt · Personal").is_some());
    assert!(h.query_by_label("Open Test Alt · Personal").is_none(), "no game folder");
    assert!(shown(&h, "Not found in the game on this device"));
    // Its copy is open, with no unsaved changes: closed once the delete is done.
    open_copy_folder(&mut h, &l, &x);
    assert!(source(&h).is_current_of(&l, &x));
    ask_delete(&mut h, "Test Alt · Personal");
    assert!(shown(&h, "Delete Test Alt · Personal permanently"));
    assert!(shown(&h, &copy), "the copy's path");
    assert!(shown(&h, &norm(&l.backup_dir_for(&x))), "the backups' path");
    assert!(!shown(&h, &norm(&x.base(&l).unwrap())), "no game folder to list");
    for f in ["entryswaps.dat", "preferences2.dat"] {
        assert!(shown(&h, &format!("  {f}")), "lists {f}");
    }
    let t = crate::test_support::backup_time("2026-12-07_12-00-00Z/entryswaps.dat");
    assert!(shown(&h, &format!("  osrs_backups/{}/: 1 backup, {t}", x.key())), "the backups are summed up, not listed");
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
    assert_eq!(newest_run(&h)[0], "Test Alt · Personal: deleted current/u0-12222222222222222222/ and osrs_backups/u0-12222222222222222222/");
    assert!(app(&h).ws.is_none(), "the clean session of the copy was closed");
    assert!(fs.paths().iter().all(|p| !p.starts_with(&format!("{copy}/"))));
    assert!(fs.get(&backup).is_none(), "backups deleted");
    assert!(h.query_by_label("More for Test Alt · Personal").is_none(), "gone from the list");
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
    assert!(h.query_by_label("Open Test Alt · Personal").is_none(), "listed as copy-only");
    // The account logs in on the phone: the game makes its folder again, unseen by the list.
    fs.put(&game_file(&l, &x, FileKind::Preferences2), &prefs_named("Test Alt"));
    ask_delete(&mut h, "Test Alt · Personal");
    assert!(shown(&h, "Delete Test Alt · Personal permanently"));
    assert!(shown(&h, &norm(&x.base(&l).unwrap())));
    assert!(shown(&h, WARNING) && !shown(&h, UNDONE));
    press_last(&mut h, "Cancel");
    h.run_steps(2);
    // Both gone behind its back: no dialog, and Results says there is nothing to delete.
    osrs_sync::Fs::remove_dir_all(&*fs, &x.base(&l).unwrap()).unwrap();
    osrs_sync::Fs::remove_dir_all(&*fs, &l.current_copies(&x)).unwrap();
    ask_delete(&mut h, "Test Alt · Personal");
    assert!(h.query_by_label("Delete for good").is_none(), "no dialog");
    assert_eq!(results(&mut h)[0], "Delete Test Alt · Personal");
    assert_eq!(newest_run(&h), ["Test Alt · Personal: nothing to delete"]);
    assert!(shown(&h, "Test Alt · Personal: nothing to delete"), "the toast");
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
    assert!(shown(&h, "Its files in the game on the PC are not touched."));
    assert!(shown(&h, UNDONE));
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(newest_run(&h)[0], "Test Main · PC: deleted current/pc-5555555555555555555/");
    assert!(!osrs_sync::Fs::is_dir(&*fs, &l.current_copies(&pc)).unwrap());
    // A phone account's own card never says it.
    ask_delete(&mut h, "Test Main · Personal");
    assert!(!h.query_all_by_label_contains("is not touched").any(|_| true));
}

// ---- Restore an account's copy from the app's backups (Task 12s) --------------------

/// `name` in `a`'s backup folder, `osrs_backups/<key>/`.
pub(super) fn backup_file(l: &Layout, a: &AccountId, name: &str) -> String {
    format!("{}/{name}", norm(&l.backup_dir_for(a)))
}

/// Every file in `a`'s backup folder.
fn backup_files(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<String> {
    let dir = format!("{}/", norm(&l.backup_dir_for(a)));
    fs.paths().into_iter().filter(|p| p.starts_with(&dir)).collect()
}

const MAIN_KEY: &str = "u0-5555555555555555555";

/// With the copies made, the main account has two backup sets and some names that are
/// no backups; the accounts are read again, and it is open (clean).
fn main_with_backups(tag: &str) -> (AppHarness, Arc<MemFs>, Layout) {
    let (fs, l) = accounts_fs();
    let mut h = phone_on(tag, fs.clone(), l.clone());
    let main = AccountId::fixture(Place::U0);
    make_copies(&mut h, &fs, &l);
    assert!(backup_files(&fs, &l, &main).is_empty(), "the first copies had nothing to back up");
    fs.put(&backup_file(&l, &main, "2026-12-07_18-52-04Z/entryswaps.dat"), SWAPS_ALT);
    fs.put(&backup_file(&l, &main, "2026-12-07_18-52-04Z/preferences2.dat"), &prefs_named("Test Main"));
    fs.put(&backup_file(&l, &main, "2026-12-06_10-00-00Z/entryswaps.dat"), SWAPS);
    fs.put(&backup_file(&l, &main, "notes.txt"), b"x");
    fs.put(&backup_file(&l, &main, "entryswaps_u0_20261202_224505Z.dat"), b"x");
    press_label(&mut h, "Refresh");
    wait_idle(&mut h);
    open_game(&mut h, "Test Main · Personal");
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
        let name = format!("2026-01-{day:02}_{:02}-{:02}-{:02}Z/entryswaps.dat", secs / 3600, secs / 60 % 60, secs % 60);
        fs.put(&backup_file(&l, &main, &name), b"x");
    }
    let mut h = phone_on("acct-backups-long", fs.clone(), l.clone());
    crate::controller::set_time_calls_reset();
    show_backups(&mut h, "Test Main · Personal");
    assert!(shown(&h, "Backups of Test Main · Personal"), "the dialog renders");
    let words = crate::controller::set_time_calls();
    assert_eq!(words, 2000, "each set worded once");
    h.run_steps(10);
    assert_eq!(crate::controller::set_time_calls(), words, "no wording per frame");
    // Only the rows in view are laid out: the newest is there, the oldest is not.
    let buttons = h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Restore from "))).count();
    assert!((1..100).contains(&buttons), "{buttons} rows laid out");
    // Every row has the same stride, and its file line is clear of the next row's button.
    let tops: Vec<f32> = h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Restore from "))).map(|n| points(&h, n.rect()).top()).collect();
    let stride = tops[1] - tops[0];
    assert!(tops.windows(2).all(|w| (w[1] - w[0] - stride).abs() < 0.5), "{tops:?}");
    let file = points(&h, h.query_all_by_label_contains("entryswaps.dat (1 B)").next().unwrap().rect());
    assert!(file.bottom() <= tops[1] - 4.0 + 0.5 && file.top() > tops[0], "{file:?} {tops:?}");
    assert!(shown(&h, "Close"));
}

/// A backup's name is in UTC (`…Z.dat`); it is listed in the device's local time, newest
/// first.
#[test]
fn backups_named_in_utc_show_local_time() {
    let (mut h, fs, l) = main_with_backups("acct-backups-utc");
    let main = AccountId::fixture(Place::U0);
    fs.put(&backup_file(&l, &main, "2026-12-08_12-00-00Z/entryswaps.dat"), SWAPS);
    press_label(&mut h, "Refresh");
    wait_idle(&mut h);
    show_backups(&mut h, "Test Main · Personal");
    let utc = chrono::NaiveDate::from_ymd_opt(2026, 12, 8).unwrap().and_hms_opt(12, 0, 0).unwrap().and_utc();
    let local = crate::controller::when_stamp(utc, chrono::Utc::now(), &chrono::Local, false);
    let row = |h: &AppHarness, t: &str| points(h, h.get_by_role_and_label(Role::Button, &format!("Restore from {t}…")).rect());
    assert!(row(&h, &local).top() < row(&h, &crate::test_support::backup_time("2026-12-07_18-52-04Z/entryswaps.dat")).top(), "newest first");
}

/// Picks "Backups" in `label`'s ⋯ menu and waits for the list.
fn show_backups(h: &mut AppHarness, label: &str) {
    more(h, label, "Backups\u{2026}");
    wait_idle(h);
    h.run_steps(2);
}

#[test]
fn backups_dialog_lists_and_confirms() {
    let (mut h, fs, l) = main_with_backups("acct-backups");
    let main = AccountId::fixture(Place::U0);
    show_backups(&mut h, "Test Main · Personal");
    assert!(shown(&h, "Backups of Test Main · Personal"));
    assert!(shown(&h, &format!("{}/", norm(&l.backup_dir_for(&main)))), "where they are");
    // Newest first, one row per time, each with its files and sizes.
    let row = |h: &AppHarness, t: &str| points(h, h.get_by_role_and_label(Role::Button, &format!("Restore from {t}…")).rect());
    assert!(row(&h, &crate::test_support::backup_time("2026-12-07_18-52-04Z/entryswaps.dat")).top() < row(&h, &crate::test_support::backup_time("2026-12-06_10-00-00Z/entryswaps.dat")).top());
    // (A file the game has now, byte for byte, says so after it: `backups_rows_show_origin_and_same_as_now`.)
    let listed = |h: &AppHarness, f: String| h.query_all_by_label_contains(&f).next().is_some();
    assert!(listed(&h, format!("entryswaps.dat ({})", crate::controller::size_text(SWAPS_ALT.len() as u64))));
    assert!(listed(&h, format!("preferences2.dat ({})", crate::controller::size_text(prefs_named("Test Main").len() as u64))));
    assert!(listed(&h, format!("entryswaps.dat ({})", crate::controller::size_text(SWAPS.len() as u64))));
    assert!(h.query_all_by_label_contains("notes").next().is_none() && h.query_all_by_label_contains("_u0_").next().is_none());
    // A group opens the confirm; Cancel restores nothing.
    let copy_before: Vec<Option<Vec<u8>>> = FileKind::ALL.iter().map(|k| fs.get(&norm(&l.current_path(&main, *k)))).collect();
    press_label(&mut h, &format!("Restore from {}…", crate::test_support::backup_time("2026-12-07_18-52-04Z/entryswaps.dat")));
    h.run_steps(3);
    assert!(shown(&h, &format!("Restore Test Main · Personal's files from {} to the game?", crate::test_support::backup_time("2026-12-07_18-52-04Z/entryswaps.dat"))));
    assert!(shown(&h, "The game's current files are backed up first."));
    assert!(shown(&h, &format!("entryswaps.dat ({})", crate::controller::size_text(SWAPS_ALT.len() as u64))), "the files in the set");
    assert!(h.query_by_role_and_label(Role::Button, "Restore").is_some());
    press_last(&mut h, "Cancel");
    wait_idle(&mut h);
    let copy_now: Vec<Option<Vec<u8>>> = FileKind::ALL.iter().map(|k| fs.get(&norm(&l.current_path(&main, *k)))).collect();
    assert_eq!(copy_now, copy_before);
    assert!(!results(&mut h).iter().any(|r| r.starts_with("Restore")));
    // Again, and Restore: the game gets the files, after a backup of what it had.
    show_backups(&mut h, "Test Main · Personal");
    press_label(&mut h, &format!("Restore from {}…", crate::test_support::backup_time("2026-12-07_18-52-04Z/entryswaps.dat")));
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
    assert!(backup_files(&fs, &l, &main).iter().any(|p| p.ends_with("Z/entryswaps.dat") && fs.get(p).unwrap() == game_before));
    assert_eq!(results(&mut h)[0], "Restore Test Main · Personal");
    let lines = newest_run(&h);
    assert!(lines.iter().any(|l| l.starts_with(&format!("Backup: osrs_backups/{MAIN_KEY}/")) && l.ends_with("Z/entryswaps.dat")), "{lines:#?}");
    let from_backup = format!("osrs_backups/{MAIN_KEY}/2026-12-07_18-52-04Z/entryswaps.dat -> Test Main · Personal: entryswaps.dat");
    assert!(lines.contains(&from_backup), "the backup goes straight to the game: {lines:#?}");
    assert!(shown(&h, &format!("Restored Test Main · Personal from {}", crate::test_support::backup_time("2026-12-07_18-52-04Z/entryswaps.dat"))), "the toast");
    // The clean open account was read again.
    let w = app(&h).ws.as_ref().expect("still open");
    assert_eq!(w.session.source, SaveTarget::Game(main.clone()));
    assert_eq!(w.session.original(FileKind::EntrySwaps), Some(SWAPS_ALT));
    assert!(w.session.dirty().is_empty());
}

#[test]
fn restore_asks_about_an_open_account_with_unsaved_edits() {
    let (mut h, fs, _l) = main_with_backups("acct-backups-unsaved");
    let main = AccountId::fixture(Place::U0);
    let a = h.state_mut().as_mut().unwrap();
    crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Unsaved test".into()));
    h.run_steps(2);
    let before = fs.paths().into_iter().map(|p| (fs.get(&p), p)).collect::<Vec<_>>();
    show_backups(&mut h, "Test Main · Personal");
    press_label(&mut h, &format!("Restore from {}…", crate::test_support::backup_time("2026-12-07_18-52-04Z/entryswaps.dat")));
    h.run_steps(3);
    assert!(shown(&h, &format!("Restore Test Main · Personal's files from {} to the game?", crate::test_support::backup_time("2026-12-07_18-52-04Z/entryswaps.dat"))));
    assert!(h.query_by_role_and_label(Role::Button, "Save first").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Discard and restore").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Restore").is_none());
    press_last(&mut h, "Cancel");
    wait_idle(&mut h);
    assert_eq!(fs.paths().into_iter().map(|p| (fs.get(&p), p)).collect::<Vec<_>>(), before, "nothing written");
    let w = app(&h).ws.as_ref().unwrap();
    assert!(w.session.source == SaveTarget::Game(main) && !w.session.dirty().is_empty(), "edits kept");
}

#[test]
fn backups_only_account_listed() {
    let (fs, l) = accounts_fs();
    let x = other_u0();
    // Its game folder and copy are gone; its backups are left.
    fs.put(&backup_file(&l, &x, "2026-12-01_10-00-00Z/preferences2.dat"), &prefs_named("Old name"));
    fs.put(&backup_file(&l, &x, "2026-12-05_10-00-00Z/preferences2.dat"), &prefs_named("Test Alt"));
    fs.put(&backup_file(&l, &x, "2026-12-05_10-00-00Z/entryswaps.dat"), SWAPS);
    // A folder opened on the desktop backs up under its own name: no account.
    fs.put(&format!("{}/osrs_backups/stuff/2026-12-05_10-00-00Z/entryswaps.dat", norm(&l.sync_dir)), SWAPS);
    let mut h = phone_on("acct-backups-only", fs.clone(), l.clone());
    // Named from its newest preferences2 backup, by the same rules (the u10 account with
    // the same id has the same name).
    assert!(shown(&h, "Backups only"));
    assert!(h.query_by_label("Open Test Alt · Personal").is_none(), "its card can't be opened");
    assert!(h.query_all_by_label_contains("stuff").next().is_none());
    // Nothing to copy from: it has no game folder.
    press_label(&mut h, "More for Test Alt · Personal");
    h.run_steps(2);
    assert!(h.query_by_label("Copy settings to accounts\u{2026}").is_none());
    // Its backups are listed, but can't be restored: there is no game folder to restore into.
    press_button(&mut h, "Backups\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(shown(&h, "This account is not in the game on this device, so these can't be restored."));
    let label = format!("Restore from {}…", crate::test_support::backup_time("2026-12-05_10-00-00Z/entryswaps.dat"));
    let row = h.get_by_role_and_label(Role::Button, &label);
    assert!(row.accesskit_node().is_disabled(), "Restore… is off");
    let before = fs.paths().into_iter().map(|p| (fs.get(&p), p)).collect::<Vec<_>>();
    press_last(&mut h, "Close");
    wait_idle(&mut h);
    assert_eq!(fs.paths().into_iter().map(|p| (fs.get(&p), p)).collect::<Vec<_>>(), before, "nothing written");
    assert!(!osrs_sync::Fs::is_dir(&*fs, &x.base(&l).unwrap()).unwrap(), "no game folder made");
}

#[test]
fn session_edited_during_restore_is_not_reloaded() {
    let (mut h, fs, l) = main_with_backups("acct-backups-edited-meanwhile");
    let main = AccountId::fixture(Place::U0);
    let reloaded = Workspace { session: bankstander_session_load(&fs, &l, &main), layout: l.clone(), copy_at: None };
    let a = h.state_mut().as_mut().unwrap();
    let revision = a.ws.as_ref().unwrap().session.revision();
    crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Unsaved test".into()));
    a.ctl.finish_restore_for_test(main.clone(), osrs_sync::Report::default(), reloaded, revision);
    wait_idle(&mut h);
    let note = "Test Main · Personal: your open session was edited while it restored and was not reloaded; Discard to see the restored files.";
    assert_eq!(newest_run(&h), [note]);
    assert!(in_results(&mut h, note));
    assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "the edits are kept");
}

fn bankstander_session_load(fs: &MemFs, l: &Layout, a: &AccountId) -> crate::session::Session {
    crate::session::Session::load(fs, l, SaveTarget::Game(a.clone()))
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
    ask_delete(&mut h, "Test Main · Personal");
    press_role(&mut h, Role::CheckBox, TICK);
    assert!(delete_enabled(&h), "ready to delete");
    back(&mut h);
    assert!(h.query_by_label("Delete for good").is_none(), "Back closed the dialog");
    wait_idle(&mut h);
    assert_eq!(game_files(&fs, &l, &main), before, "nothing deleted");
    assert!(results(&mut h).is_empty(), "nothing ran");
    assert_eq!(app(&h).screen, Screen::Accounts);
    assert_eq!(app(&h).backgrounded, 0, "one step per press: the app stays");
}

/// A tap on the dim backdrop, in the screen's top-left corner (outside any dialog).
pub(super) fn tap_backdrop(h: &mut AppHarness) {
    click(h, egui::pos2(3.0, 3.0), PointerButton::Primary);
    h.run_steps(2);
}

/// A stray tap outside the Copy settings dialog keeps it open with its ticks; so too the
/// Delete dialog and its tick.
#[test]
fn backdrop_tap_keeps_copy_ticks() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("backdrop-copy", fs, l);
    open_copy(&mut h, "Test Main · Personal");
    press_role(&mut h, Role::CheckBox, "Test Alt · Work");
    tap_backdrop(&mut h);
    assert!(shown(&h, "Copy Test Main · Personal's settings"), "still open");
    assert!(checkbox_ticked(&h, "Test Alt · Work"), "the tick kept");
    press_last(&mut h, "Cancel");
    assert!(!shown(&h, "Copy Test Main · Personal's settings"), "Cancel still closes it");
    ask_delete(&mut h, "Test Main · Personal");
    press_role(&mut h, Role::CheckBox, TICK);
    tap_backdrop(&mut h);
    assert!(h.query_by_label("Delete for good").is_some(), "the Delete dialog stays");
    assert!(delete_enabled(&h), "its tick kept");
    assert!(results(&mut h).is_empty(), "nothing ran");
}

/// Back (and Escape) still cancel such a dialog.
#[test]
fn back_cancels_copy_dialog() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("back-copy", fs, l);
    open_copy(&mut h, "Test Main · Personal");
    press_role(&mut h, Role::CheckBox, "Test Alt · Work");
    back(&mut h);
    assert!(!shown(&h, "Copy Test Main · Personal's settings"), "Back closed it");
    assert!(results(&mut h).is_empty(), "nothing ran");
    assert_eq!(app(&h).screen, Screen::Accounts);
    assert_eq!(app(&h).backgrounded, 0, "one step per press");
    open_copy(&mut h, "Test Main · Personal");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!shown(&h, "Copy Test Main · Personal's settings"), "Escape closed it");
}

// ---- Remove an account from the app, and bring it back (Task 12w) -------------------

/// The removed list as the settings file holds it, a value per line (`None`: no file).
fn removed_file(fs: &MemFs, l: &Layout) -> Option<String> {
    let text = String::from_utf8(fs.get(&norm(&l.sync_dir.join(osrs_sync::settings::FILE)))?).unwrap();
    Some(osrs_sync::settings::Doc::parse(&text).values(osrs_sync::removed::KEY).iter().map(|v| format!("{v}\n")).collect())
}

/// Picks "Remove from list" in `label`'s ⋯ menu (it asks nothing), and waits.
fn remove(h: &mut AppHarness, label: &str) {
    more(h, label, "Remove from list");
    wait_idle(h);
}

/// [`remove`] with the app's clock held still (see [`wait_idle_still`]), for a test that
/// keeps the remove's Undo toast across the wait (a loaded machine would age it out).
fn remove_still(h: &mut AppHarness, label: &str) {
    more(h, label, "Remove from list");
    wait_idle_still(h);
}

/// Unfolds "Removed accounts (n)".
fn unfold_removed(h: &mut AppHarness, n: usize) {
    press_label(h, &format!("Removed accounts ({n})"));
    h.run_steps(3);
}

#[test]
fn remove_hides_row_and_copy_targets() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-remove", fs.clone(), l.clone());
    // Copies, then the main account's game folder open (clean).
    make_copies(&mut h, &fs, &l);
    open_game(&mut h, "Test Main · Personal");
    assert!(app(&h).ws.is_some());
    let mut before = fs.paths();
    before.retain(|p| !p.ends_with(osrs_sync::settings::FILE));
    remove(&mut h, "Test Main · Personal");
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", main.key()));
    assert_eq!(results(&mut h)[0], "Remove Test Main · Personal");
    assert!(app(&h).ws.is_none(), "the clean open session was closed");
    // Nothing deleted: only the removed list was written.
    let mut after = fs.paths();
    after.retain(|p| !p.ends_with(osrs_sync::settings::FILE));
    assert_eq!(after, before);
    // Its card is gone (the folded section doesn't show it either).
    for gone in ["Open Test Main · Personal", "More for Test Main · Personal"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    assert!(!shown(&h, "Test Main · Personal"));
    assert!(shown(&h, "Removed accounts (1)"));
    // Copy offers it neither as a source (no card) nor as a target.
    open_copy(&mut h, "Test Alt · Work");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Test Main · Personal").is_none());
    assert!(h.query_by_role_and_label(Role::CheckBox, &format!("{LONG} 6789 · Personal")).is_some());
    press_last(&mut h, "Cancel");
    h.run_steps(2);
    // Still removed after the game writes its folder again.
    fs.put(&game_file(&l, &main, FileKind::EntrySwaps), SWAPS_ALT);
    press_label(&mut h, "Refresh");
    wait_idle(&mut h);
    assert!(h.query_by_label("Open Test Main · Personal").is_none());
    // Listed by name in the section, with Bring back and Delete….
    unfold_removed(&mut h, 1);
    assert!(shown(&h, "Test Main · Personal"));
    assert!(h.query_by_label("Bring back Test Main · Personal").is_some());
    assert!(h.query_by_label("Delete Test Main · Personal").is_some());
}

#[test]
fn bring_back_restores_row() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-bring-back", fs.clone(), l.clone());
    remove(&mut h, "Test Main · Personal");
    remove(&mut h, "Test Alt · Work");
    assert!(shown(&h, "Removed accounts (2)"));
    unfold_removed(&mut h, 2);
    press_label(&mut h, "Bring back Test Main · Personal");
    wait_idle(&mut h);
    assert_eq!(results(&mut h)[0], "Bring back Test Main · Personal");
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", AccountId::fixture(Place::U10).key()));
    assert!(h.query_by_label("Open Test Main · Personal").is_some());
    assert!(h.query_by_label("More for Test Main · Personal").is_some());
    assert!(shown(&h, "Removed accounts (1)"));
    // The last one back: the section is gone, the file empty.
    press_label(&mut h, "Bring back Test Alt · Work");
    wait_idle(&mut h);
    assert_eq!(removed_file(&fs, &l).unwrap(), "");
    assert!(h.query_by_label("Open Test Alt · Work").is_some());
    assert!(h.query_all_by_label_contains("Removed accounts").next().is_none());
    // Copy offers it again.
    open_copy(&mut h, "Test Alt · Work");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Test Main · Personal").is_some());
    press_last(&mut h, "Cancel");
    h.run_steps(2);
}

/// Remove from list removes at once; its toast's Undo puts the account back.
#[test]
fn remove_from_list_has_no_confirm_and_can_be_put_back() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-remove-undo", fs.clone(), l.clone());
    more(&mut h, "Test Alt · Work", "Remove from list");
    h.run_steps(1);
    assert!(!shown(&h, "Remove Test Alt · Work?"), "no confirm");
    wait_idle(&mut h);
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", AccountId::fixture(Place::U10).key()));
    assert!(h.query_by_label("Open Test Alt · Work").is_none(), "its card is gone");
    assert!(shown(&h, "Removed Test Alt · Work from the list"), "the toast");
    press_last(&mut h, "Undo Removed Test Alt · Work from the list");
    wait_idle(&mut h);
    assert_eq!(removed_file(&fs, &l).unwrap(), "", "put back");
    assert!(h.query_by_label("Open Test Alt · Work").is_some(), "its card is back");
    assert!(!shown(&h, "Removed Test Alt · Work from the list"), "the toast went");
}

/// Removing the open account closes its session; the toast's Undo puts the account back
/// and opens it again, as it was before the remove.
#[test]
fn undo_remove_reopens_the_session_it_closed() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-remove-undo-reopen", fs, l);
    open_game(&mut h, "Test Main · Personal");
    more(&mut h, "Test Main · Personal", "Remove from list");
    wait_idle(&mut h);
    assert!(app(&h).ws.is_none(), "closed with the remove");
    press_last(&mut h, "Undo Removed Test Main · Personal from the list");
    for _ in 0..3 {
        wait_idle(&mut h);
    }
    show(&mut h, Screen::Accounts);
    assert!(h.query_by_label("Open Test Main · Personal").is_some(), "its card is back");
    let ws = app(&h).ws.as_ref().expect("opened again");
    assert!(ws.session.source == SaveTarget::Game(AccountId::fixture(Place::U0)), "the same account");
    // Putting back an account that wasn't open opens nothing.
    h.state_mut().as_mut().unwrap().ws = None;
    more(&mut h, "Test Alt · Work", "Remove from list");
    wait_idle(&mut h);
    press_last(&mut h, "Undo Removed Test Alt · Work from the list");
    for _ in 0..3 {
        wait_idle(&mut h);
    }
    assert!(h.query_by_label("Open Test Alt · Work").is_some(), "its card is back");
    assert!(app(&h).ws.is_none(), "nothing opened");
}

/// A later remove's Undo opens only what that remove closed: removed while open, brought
/// back from the list (not by Undo), removed again while not open, its Undo opens nothing.
#[test]
fn undo_of_a_later_remove_does_not_reopen_an_old_session() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-remove-undo-stale", fs, l);
    open_game(&mut h, "Test Main · Personal");
    remove(&mut h, "Test Main · Personal");
    assert!(app(&h).ws.is_none(), "closed with the remove");
    dismiss_failed_toasts(&mut h);
    unfold_removed(&mut h, 1);
    press_label(&mut h, "Bring back Test Main · Personal");
    wait_idle(&mut h);
    assert!(app(&h).ws.is_none(), "Bring back opens nothing");
    // The first remove's toast runs out first: two toasts of the same name would leave it
    // to timing which one goes under the tap (the stack moves the frame one goes).
    crate::test_support::wait_until("the first remove's toast still shows", || {
        h.run_steps(1);
        !shown(&h, "Removed Test Main · Personal from the list")
    });
    remove(&mut h, "Test Main · Personal");
    press_last(&mut h, "Undo Removed Test Main · Personal from the list");
    for _ in 0..3 {
        wait_idle(&mut h);
    }
    show(&mut h, Screen::Accounts);
    assert!(h.query_by_label("Open Test Main · Personal").is_some(), "its card is back");
    assert!(app(&h).ws.is_none(), "the first remove's session is not opened");
}

/// A plain Bring back of another account leaves the last remove's Undo as it was: it
/// still opens the session that remove closed.
#[test]
fn bring_back_of_another_account_keeps_the_undo() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-remove-undo-other", fs, l);
    remove(&mut h, "Test Alt · Work");
    dismiss_failed_toasts(&mut h);
    open_game(&mut h, "Test Main · Personal");
    remove_still(&mut h, "Test Main · Personal");
    assert!(app(&h).ws.is_none(), "closed with the remove");
    unfold_removed(&mut h, 2);
    press_label(&mut h, "Bring back Test Alt · Work");
    wait_idle_still(&mut h);
    assert!(app(&h).ws.is_none(), "Bring back opens nothing");
    press_last(&mut h, "Undo Removed Test Main · Personal from the list");
    for _ in 0..3 {
        wait_idle(&mut h);
    }
    let ws = app(&h).ws.as_ref().expect("opened again by its Undo");
    assert!(ws.session.source == SaveTarget::Game(AccountId::fixture(Place::U0)), "the same account");
}

/// Two removes, two toasts: each Undo puts back its own account, in any order. The open
/// account removed first is put back by its (older) Undo but not opened again: a later
/// remove came between, and each remove notes only what it closed.
#[test]
fn two_removes_each_undo_puts_back_its_own() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-remove-undo-two", fs.clone(), l.clone());
    open_game(&mut h, "Test Main · Personal");
    remove_still(&mut h, "Test Main · Personal");
    assert!(app(&h).ws.is_none(), "closed with the remove");
    remove_still(&mut h, "Test Alt · Work");
    let (main, alt) = ("Removed Test Main · Personal from the list", "Removed Test Alt · Work from the list");
    assert!(shown(&h, main) && shown(&h, alt), "both toasts stay");
    press_last(&mut h, &format!("Undo {main}"));
    for _ in 0..3 {
        wait_idle_still(&mut h);
    }
    show(&mut h, Screen::Accounts);
    assert!(h.query_by_label("Open Test Main · Personal").is_some(), "the first is back");
    assert!(h.query_by_label("Open Test Alt · Work").is_none(), "the second stays removed");
    assert!(app(&h).ws.is_none(), "not opened again: a later remove came between");
    assert!(!shown(&h, main) && shown(&h, alt), "only the pressed toast went");
    press_last(&mut h, &format!("Undo {alt}"));
    wait_idle(&mut h);
    assert!(h.query_by_label("Open Test Alt · Work").is_some(), "the second is back too");
    assert_eq!(removed_file(&fs, &l).unwrap(), "");
    assert!(app(&h).ws.is_none(), "nothing opened");
}

#[test]
fn remove_refused_with_unsaved_edits() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-remove-unsaved", fs.clone(), l.clone());
    open_game(&mut h, "Test Main · Personal");
    let a = h.state_mut().as_mut().unwrap();
    crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Unsaved test".into()));
    h.run_steps(2);
    more(&mut h, "Test Main · Personal", "Remove from list");
    wait_idle(&mut h);
    assert!(shown(&h, "Save or discard Test Main · Personal's changes first."));
    assert!(!shown(&h, "Removed Test Main · Personal from the list"), "not removed");
    assert_eq!(results(&mut h)[0], "Remove Test Main · Personal");
    // (The account opened last may be in the settings file by now: its own write.)
    assert_eq!(removed_file(&fs, &l).unwrap_or_default(), "", "none removed");
    assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "still open, edits kept");
    // Another account's unsaved edits don't stop it; that session stays open.
    remove(&mut h, "Test Alt · Work");
    assert!(app(&h).ws.is_some());
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", AccountId::fixture(Place::U10).key()));
    // The file can't be written: Results says so, and nothing changes.
    app_discard(&mut h);
    fs.fail_writes_under(&norm(&l.sync_dir));
    remove(&mut h, "Test Main · Personal");
    assert_eq!(results(&mut h)[0], "Remove Test Main · Personal");
    assert!(newest_run(&h).iter().any(|t| t.starts_with("Could not write settings.txt")), "{:?}", newest_run(&h));
    assert!(h.query_by_label("Open Test Main · Personal").is_some());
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
    fs.put(&norm(&l.sync_dir.join(osrs_sync::settings::FILE)), b"removed_account=junk\nremoved_account=u0-\n");
    let mut h = phone_on("acct-removed-none", fs, l);
    h.run_steps(2);
    assert!(h.query_all_by_label_contains("Removed accounts").next().is_none());
    for label in four_labels() {
        assert!(h.query_by_label(&format!("More for {label}")).is_some(), "{label}: its ⋯");
    }
}

// ---- Delete an account permanently (Task 12x) ----------------------------------------

/// Puts a backup of the swaps in `a`'s backups folder; its path.
fn with_backup(fs: &MemFs, l: &Layout, a: &AccountId) -> String {
    let p = backup_file(l, a, "2026-12-07_12-00-00Z/entryswaps.dat");
    fs.put(&p, SWAPS);
    p
}

#[test]
fn delete_dialog_lists_all_three() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-delete-all-three", fs.clone(), l.clone());
    make_copies(&mut h, &fs, &l);
    with_backup(&fs, &l, &main);
    let boxes = |h: &AppHarness| h.query_all_by_role(Role::CheckBox).count();
    let before = boxes(&h);
    ask_delete(&mut h, "Test Main · Personal");
    assert!(shown(&h, "Delete Test Main · Personal permanently"));
    // Each folder by its full path, in order, with what is in it.
    let path = |h: &AppHarness, p: String| points(h, h.query_all_by_label(&p).next().unwrap_or_else(|| panic!("no {p}")).rect()).top();
    let (game, copy, backups) = (
        path(&h, norm(&main.base(&l).unwrap())),
        path(&h, norm(&l.current_copies(&main))),
        path(&h, norm(&l.backup_dir_for(&main))),
    );
    assert!(game < copy && copy < backups, "game folder, copy, backups");
    let t = crate::test_support::backup_time("2026-12-07_12-00-00Z/entryswaps.dat");
    assert!(shown(&h, &format!("  osrs_backups/{MAIN_KEY}/: 1 backup, {t}")), "the backups, summed up");
    assert!(!shown(&h, "  2026-12-07_12-00-00Z/entryswaps.dat"), "not listed by name");
    assert!(shown(&h, WARNING) && shown(&h, BACKUPS_GO));
    // No per-part choice: the dialog's only tick box is "I understand".
    assert_eq!(boxes(&h), before + 1);
    assert!(!delete_enabled(&h));
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(
        newest_run(&h)[0],
        format!("Test Main · Personal: deleted users/5555555555555555555/, current/{MAIN_KEY}/ and osrs_backups/{MAIN_KEY}/")
    );
    for dir in [main.base(&l).unwrap(), l.current_copies(&main), l.backup_dir_for(&main)] {
        assert!(!osrs_sync::Fs::is_dir(&*fs, &dir).unwrap(), "{dir:?}");
    }
    assert!(h.query_by_label("Open Test Main · Personal").is_none(), "gone from the list");
    // Another account's copy is untouched.
    assert!(osrs_sync::Fs::is_dir(&*fs, &l.current_copies(&AccountId::fixture(Place::U10))).unwrap());
}

/// The Delete dialog sums up a backups folder instead of listing it: how many backups (the
/// app's set folders) go, their oldest and newest times, and how many other files and
/// folders are kept (final review I2: Delete… removes only the app's own folders).
#[test]
fn delete_dialog_summarises_the_backups_folder() {
    let x = other_u0();
    let time = |n: &str| crate::test_support::backup_time(n);
    // Whether the dialog for the folder with `names` shows exactly `want` as its summary.
    let summary = |tag: &str, names: &[String], want: String| {
        let (fs, l) = accounts_fs();
        // A copy gives the account a name and a Delete… button.
        fs.put(&format!("{}/preferences2.dat", norm(&l.current_copies(&x))), &prefs_named("Test Alt"));
        for n in names {
            fs.put(&backup_file(&l, &x, n), b"x");
        }
        let mut h = phone_on(tag, fs, l);
        ask_delete(&mut h, "Test Alt · Personal");
        assert!(h.query_all_by_label_contains("_10-00-00Z").next().is_none(), "no names listed");
        assert!(shown(&h, &want), "{want}");
        assert_eq!(h.query_all_by_label_contains(&format!("osrs_backups/{}/: ", x.key())).count(), 1, "one summary line");
    };
    let day = |d: u32| format!("2026-11-{d:02}_10-00-00Z/entryswaps.dat");
    let mut names: Vec<String> = (1..=30).map(day).collect();
    names.push("notes.txt".into());
    names.push("entryswaps_20261201_100000Z.dat".into());
    names.push("old/entryswaps_20261025_013000Z.dat".into());
    // A set's leftover temporary folder is the app's: it goes, unnamed.
    names.push(".2026-12-02_10-00-00Z.osrs-tmp/entryswaps.dat".into());
    let key = x.key();
    summary("acct-delete-sum-many", &names, format!("  osrs_backups/{key}/: 30 backups, {} … {}. 3 other files and folders are kept.", time(&day(1)), time(&day(30))));
    summary("acct-delete-sum-one", &[day(1)], format!("  osrs_backups/{key}/: 1 backup, {}", time(&day(1))));
    summary("acct-delete-sum-junk", &["notes.txt".into()], format!("  osrs_backups/{key}/: no backups. 1 other file is kept."));
    summary("acct-delete-sum-old", &["old/entryswaps_20261025_013000Z.dat".into()], format!("  osrs_backups/{key}/: no backups. 1 other folder is kept."));
}

/// Final review I2: a user's `old/` folder of flat backups (moved there by hand, as the
/// README once said) survives Delete…, and Results say what was kept; the sets go.
#[test]
fn delete_keeps_a_users_old_backups() {
    let (fs, l) = accounts_fs();
    let x = other_u0();
    fs.put(&format!("{}/preferences2.dat", norm(&l.current_copies(&x))), &prefs_named("Test Alt"));
    let old = backup_file(&l, &x, "old/entryswaps_20261025_013000Z.dat");
    fs.put(&old, b"old");
    fs.put(&backup_file(&l, &x, "2026-11-01_10-00-00Z/entryswaps.dat"), b"x");
    let mut h = phone_on("acct-delete-keeps-old", fs.clone(), l.clone());
    ask_delete(&mut h, "Test Alt · Personal");
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    let key = x.key();
    assert_eq!(newest_run(&h), vec![format!("Test Alt · Personal: deleted current/{key}/"), format!("{key}: deleted 1 backup from osrs_backups/{key}/; 1 other folder there is kept")]);
    assert_eq!(fs.get(&old).as_deref(), Some(&b"old"[..]), "the user's old backups survive");
    assert_eq!(backup_files(&fs, &l, &x), vec![old], "the set went");
}

#[test]
fn backups_only_account_can_be_deleted() {
    let (fs, l) = accounts_fs();
    let x = other_u0();
    fs.put(&backup_file(&l, &x, "2026-12-05_10-00-00Z/preferences2.dat"), &prefs_named("Test Alt"));
    let bk = with_backup(&fs, &l, &x);
    let mut h = phone_on("acct-delete-backups-only", fs.clone(), l.clone());
    assert!(shown(&h, "Backups only"));
    // Delete… in its ⋯, like every account's.
    ask_delete(&mut h, "Test Alt · Personal");
    assert!(shown(&h, "Delete Test Alt · Personal permanently"));
    assert!(shown(&h, &norm(&l.backup_dir_for(&x))));
    assert!(shown(&h, UNDONE) && shown(&h, BACKUPS_GO) && !shown(&h, WARNING));
    // Only backups: the game may run.
    fs.set_running(true);
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(newest_run(&h)[0], "Test Alt · Personal: deleted osrs_backups/u0-12222222222222222222/");
    assert!(fs.get(&bk).is_none());
    assert!(!shown(&h, "Backups only"), "gone from the list");
    assert!(h.query_by_label("More for Test Alt · Personal").is_none());
}

#[test]
fn removed_account_can_be_deleted() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-delete-removed", fs.clone(), l.clone());
    make_copies(&mut h, &fs, &l);
    with_backup(&fs, &l, &main);
    remove(&mut h, "Test Main · Personal");
    remove(&mut h, "Test Alt · Work");
    unfold_removed(&mut h, 2);
    // Delete… on a row of its own below Bring back, left-aligned, a gap between.
    let rect = |h: &AppHarness, label: &str| points(h, h.get_by_role_and_label(Role::Button, label).rect());
    let (back, del) = (rect(&h, "Bring back Test Main · Personal"), rect(&h, "Delete Test Main · Personal"));
    assert!(del.top() >= back.bottom() + 4.0, "{del:?} {back:?}");
    assert_eq!(del.left(), back.left());
    ask_delete_removed(&mut h, "Test Main · Personal");
    assert!(shown(&h, "Delete Test Main · Personal permanently"));
    for dir in [main.base(&l).unwrap(), l.current_copies(&main), l.backup_dir_for(&main)] {
        assert!(shown(&h, &norm(&dir)), "{dir:?}");
    }
    assert!(shown(&h, "It is taken off Removed accounts."));
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(results(&mut h)[0], "Delete Test Main · Personal");
    for dir in [main.base(&l).unwrap(), l.current_copies(&main), l.backup_dir_for(&main)] {
        assert!(!osrs_sync::Fs::is_dir(&*fs, &dir).unwrap(), "{dir:?}");
    }
    // Its line is gone, the other's kept; gone from every list at once.
    assert_eq!(removed_file(&fs, &l).unwrap(), format!("{}\n", AccountId::fixture(Place::U10).key()));
    assert!(shown(&h, "Removed accounts (1)"));
    assert!(h.query_by_label("Bring back Test Main · Personal").is_none());
    assert!(h.query_by_label("Delete Test Main · Personal").is_none());
    assert!(!shown(&h, "Test Main · Personal"));
    assert!(h.query_by_label("Open Test Main · Personal").is_none());
    // A removed account with nothing left but its line: Delete takes the line out.
    osrs_sync::removed::write(&*fs, &l, &std::collections::BTreeSet::from([main.clone(), AccountId::fixture(Place::U10)])).unwrap();
    h.state_mut().as_mut().unwrap().ctl.refresh_status();
    wait_idle(&mut h);
    h.run_steps(2);
    ask_delete_removed(&mut h, "Test Main · Personal");
    press_role(&mut h, Role::CheckBox, TICK);
    press_last(&mut h, "Delete for good");
    wait_idle(&mut h);
    assert_eq!(newest_run(&h)[0], "Test Main · Personal: taken off the removed accounts");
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
    assert!(!h.query_all_by_label_contains("No accounts found").any(|_| true));
    assert!(h.query_all_by_label_contains("More for ").next().is_none(), "no cards, so nothing to copy");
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
}

// ---- Session safety: Save, Open and Copy never lose edits (review R3) ---------------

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
    crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push(name.into()));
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
    "Test Main · Personal: changes made while saving are kept and not saved yet; Save again to write them.";

/// A save finishing while the user edits on another screen keeps those edits (and is
/// taken in there, so Back works again at once); Results says to save again.
#[test]
fn save_keeps_edits_made_meanwhile_on_another_screen() {
    let (mut h, fs, l) = dirty_main_copy("acct-save-meanwhile");
    let a = h.state_mut().as_mut().unwrap();
    a.screen = Screen::Ground;
    a.ctl.save_for_test(&a.ws);
    hide_in_session(&mut h, "Meanwhile");
    wait_idle(&mut h);
    assert_eq!(app(&h).screen, Screen::Ground, "taken in on the Ground screen");
    assert!(hides_unsaved(&main_copy(&fs, &l)), "the save wrote its snapshot");
    assert!(hides(&h, "Meanwhile"), "the edit made meanwhile is kept");
    assert!(!session_clean(&h), "and still unsaved");
    assert!(newest_run(&h).iter().any(|t| t == EDITED_WHILE_SAVING), "{:?}", newest_run(&h));
    // Saving again writes it.
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.save_for_test(&a.ws);
    wait_idle(&mut h);
    let copy = Prefs::parse(&main_copy(&fs, &l)).unwrap();
    assert!(copy.hidden_ground_items().iter().any(|n| n == "Meanwhile"));
    assert!(session_clean(&h), "read back after a save with no edits meanwhile");
}

/// An edit committed (by the Ground screen's one commit path) while a save job runs is
/// not overwritten when the save finishes: the commit gave the session a new revision.
#[test]
fn edit_during_save_survives() {
    let (mut h, fs, l) = dirty_main_copy("acct-save-commit-meanwhile");
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.save_for_test(&a.ws);
    let revision = a.ws.as_ref().unwrap().session.revision();
    a.ground.commit(&mut a.ws.as_mut().unwrap().session, crate::ground_state::Op::Add("Committed meanwhile".into()));
    assert_ne!(app(&h).ws.as_ref().unwrap().session.revision(), revision, "the commit is a new revision");
    wait_idle(&mut h);
    assert!(hides_unsaved(&main_copy(&fs, &l)), "the save wrote its snapshot");
    assert!(!Prefs::parse(&main_copy(&fs, &l)).unwrap().hidden_ground_items().iter().any(|n| n == "Committed meanwhile"));
    assert!(hides(&h, "Committed meanwhile"), "the edit committed meanwhile is kept");
    assert!(!session_clean(&h), "and still unsaved");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 1, "counted once");
}

/// An open finishing after the open session was edited meanwhile keeps that session.
#[test]
fn open_keeps_edits_made_meanwhile() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-open-meanwhile", fs.clone(), l.clone());
    make_copies(&mut h, &fs, &l);
    open_copy_folder(&mut h, &l, &main);
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.open_for_test(&a.ws, SaveTarget::Game(main.clone()), l.clone());
    hide_in_session(&mut h, "Meanwhile");
    wait_idle(&mut h);
    assert!(source(&h).is_current_of(&l, &main), "still the copy");
    assert!(hides(&h, "Meanwhile"), "its edit is kept");
    assert_eq!(results(&mut h)[0], "Open Test Main · Personal");
    let refused = "Refused: Test Main · Personal was edited meanwhile; its changes are kept. Save or Discard them, then try again";
    assert!(shown(&h, refused));
}

/// The main account's game preferences2.dat with "From game" hidden too, as if changed
/// in the game since its copy was made.
fn changed_in_game(fs: &MemFs, l: &Layout) {
    let path = game_file(l, &AccountId::fixture(Place::U0), FileKind::Preferences2);
    fs.put(&path, &with_hidden(&fs.get(&path).unwrap(), "From game"));
}

/// A copy rewriting the source's open copy (its first step refreshes it from the game)
/// reads it again when it has no unsaved edits.
#[test]
fn copy_reloads_the_sources_clean_open_copy() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-copy-reload-source", fs.clone(), l.clone());
    make_copies(&mut h, &fs, &l);
    open_copy_folder(&mut h, &l, &AccountId::fixture(Place::U0));
    changed_in_game(&fs, &l);
    copy_to(&mut h, "Test Main · Personal", &["Test Alt · Work"]);
    assert!(hides(&h, "From game"), "{:?}", hidden(&h));
    assert!(session_clean(&h));
}

/// A copy rewriting the source's open copy keeps its unsaved edits and says so; Discard
/// then shows the new files (it reads them again).
#[test]
fn copy_keeps_the_sources_dirty_open_copy_and_discard_shows_the_new_files() {
    let (mut h, fs, l) = dirty_main_copy("acct-copy-dirty-source");
    changed_in_game(&fs, &l);
    copy_to(&mut h, "Test Main · Personal", &["Test Alt · Work"]);
    assert!(hides(&h, "Unsaved test") && !hides(&h, "From game"), "{:?}", hidden(&h));
    let note = "Test Main · Personal: open with unsaved changes, so it was not reloaded; Discard to see the new files. Saving writes your open version over them.";
    assert!(newest_run(&h).iter().any(|t| t == note), "{:?}", newest_run(&h));
    discard_changes(&mut h);
    wait_idle(&mut h);
    assert!(hides(&h, "From game") && !hides(&h, "Unsaved test"), "read again: {:?}", hidden(&h));
    assert!(session_clean(&h));
}

/// A copy into the open account's game folder reads it again when it has no unsaved edits.
#[test]
fn copy_reloads_a_clean_open_target() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("acct-copy-reload-target", fs.clone(), l.clone());
    let alt_game = game_file(&l, &alt_u0(), FileKind::Preferences2);
    fs.put(&alt_game, &with_hidden(&fs.get(&alt_game).unwrap(), "From alt"));
    open_game(&mut h, "Test Main · Personal");
    copy_to(&mut h, &format!("{LONG} 6789 · Personal"), &["Test Main · Personal"]);
    assert!(matches!(source(&h), SaveTarget::Game(a) if a == main));
    assert!(hides(&h, "From alt"), "{:?}", hidden(&h));
    assert!(session_clean(&h));
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0);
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
    assert_eq!(results(&mut h)[0], "Discard changes to Test Main · Personal");
    let note = "Test Main · Personal: its files could not be read again, so what is open is kept";
    assert!(newest_run(&h)[0].starts_with(note), "{:?}", newest_run(&h));
}

/// A finished save leaves one line in the log: the files it wrote and the backup made
/// first, the account by its shortened key.
#[test]
fn a_finished_save_logs_what_it_wrote() {
    crate::test_log::init();
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-save-log", fs, l);
    open_game(&mut h, "Test Main · Personal");
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_swaps(s, false, |f| f.upsert(osrs_formats::SwapLine::from_csv("Zz logged,Drop")));
    h.run_steps(2);
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    let lines = crate::test_log::lines();
    let line = lines.iter().find(|l| l.starts_with("Save: wrote ") && l.contains("wrote entryswaps.dat of u0-…")).unwrap_or_else(|| panic!("{lines:?}"));
    assert!(line.contains("Z/entryswaps.dat"), "{line}");
    assert_eq!(line.matches("/entryswaps.dat").count(), 1, "the game file's backup only, none of the copy: {line}");
    assert!(!line.contains("Test Main") && !line.contains("Zz logged"), "{line}");
}

/// The note of a re-read that read nothing names the account in Results only: the log
/// line says "the open account".
#[test]
fn a_failed_reread_logs_no_account_name() {
    crate::test_log::init();
    let (mut h, fs, l) = dirty_main_copy("acct-reread-log");
    fs.fail_reads_under(&norm(&l.current_copies(&AccountId::fixture(Place::U0))));
    discard_changes(&mut h);
    wait_idle(&mut h);
    assert!(newest_run(&h)[0].starts_with("Test Main · Personal: its files could not be read again"), "{:?}", newest_run(&h));
    let lines = crate::test_log::lines();
    let notes: Vec<&String> = lines.iter().filter(|l| l.contains("could not be read again")).collect();
    assert!(notes.iter().any(|l| l.starts_with("the open account: its files could not be read again")), "{notes:?}");
    assert!(!notes.iter().any(|l| l.contains("Test Main")), "{notes:?}");
}

#[test]
fn choosing_current_as_the_sync_folder_uses_its_parent() {
    let mut h = harness("acct-sync-guard", vec2(1000.0, 720.0));
    to_swaps(&mut h);
    press_button(&mut h, "Settings");
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::Button, "Choose…").is_some(), "chosen in Settings");
    let sync = PathBuf::from("osrs-sync-test").join("sync");
    let picked = sync.join("current");
    h.state_mut().as_mut().unwrap().ctl.pick_sync_dir_for_test(picked.clone());
    press_label(&mut h, "Choose…");
    h.run_steps(2);
    assert_eq!(app(&h).ctl.sync_dir_for_test(), Some(sync.as_path()));
    let note = format!("Using {}: {} is inside the sync folder.", sync.display(), picked.display());
    assert!(shown(&h, &note), "the note is shown");
    wait_idle(&mut h);
    assert!(shown(&h, &note), "the note survives the pick's own refresh");
    h.state_mut().as_mut().unwrap().ctl.refresh_accounts();
    h.run_steps(2);
    assert!(!shown(&h, &note), "the note goes when a job starts");
}

// ---- Opening another account with unsaved edits (UX step 2 review) -------------------

/// Edits the open account A, then taps B's card: "Save first" saves A (its game file
/// written, its old one backed up) and then opens B; "Discard and open" opens the other
/// without writing anything.
#[test]
fn open_another_offers_save_first() {
    let (fs, l) = accounts_fs();
    let (main, alt) = (AccountId::fixture(Place::U0), AccountId::fixture(Place::U10));
    let mut h = phone_on("open-save-first", fs.clone(), l.clone());
    open_game(&mut h, "Test Main · Personal");
    edit_open(&mut h);
    let main_prefs = game_file(&l, &main, FileKind::Preferences2);
    let before = fs.get(&main_prefs).unwrap();
    press_label(&mut h, "Open Test Alt · Work");
    h.run_steps(3);
    assert!(shown(&h, "Test Main · Personal has unsaved changes"));
    assert!(shown(&h, "Opening Test Alt · Work discards them unless you save first."));
    assert!(h.query_by_role_and_label(Role::Button, "Save first").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Discard and open").is_some());
    press_last(&mut h, "Save first");
    wait_idle(&mut h);
    assert!(hides_unsaved(&fs.get(&main_prefs).unwrap()), "A saved to the game");
    assert!(backup_files(&fs, &l, &main).iter().any(|p| p.ends_with("Z/preferences2.dat") && fs.get(p).unwrap() == before), "its old file backed up");
    assert_eq!(source(&h), SaveTarget::Game(alt.clone()), "then B opened");
    assert_eq!(app(&h).screen, Screen::Swaps);
    assert!(session_clean(&h));
    // Discard and open: B's edit is dropped, nothing written.
    show(&mut h, Screen::Accounts);
    edit_open(&mut h);
    let files = snapshot(&fs);
    press_label(&mut h, "Open Test Main · Personal");
    h.run_steps(3);
    press_last(&mut h, "Discard and open");
    wait_idle(&mut h);
    assert_eq!(snapshot(&fs), files, "nothing written");
    assert_eq!(source(&h), SaveTarget::Game(main));
    assert!(session_clean(&h));
}

/// ACC-M6: the switch question names the unsaved changes by area, as the change sheet
/// does; the file names are only in the folded detail (closed at first).
#[test]
fn switch_question_names_areas_not_files() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("switch-areas", fs, l);
    open_game(&mut h, "Test Main · Personal");
    edit_open(&mut h);
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_swaps(s, false, |f| {
        f.lines.remove(0);
    });
    h.run_steps(2);
    press_label(&mut h, "Open Test Alt · Work");
    h.run_steps(3);
    assert!(shown(&h, "Test Main · Personal has unsaved changes"));
    assert!(shown(&h, "Unsaved changes in Swaps and Ground items."));
    for file in ["entryswaps.dat", "preferences2.dat"] {
        assert!(h.query_by_label_contains(file).is_none(), "no {file} in the visible lines");
    }
    assert!(h.query_by_label_contains("Files").is_some(), "they are folded");
}

// ---- Copy settings to accounts (UX step 2: replaces Pull and Push) --------------------

/// Hides "Unsaved test" in the open session, counted as the Ground screen counts it.
fn edit_open(h: &mut AppHarness) {
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().push("Unsaved test".into());
    });
    h.run_steps(2);
}

/// Picks "Copy settings to accounts" in `from`'s ⋯ menu.
pub(super) fn open_copy(h: &mut AppHarness, from: &str) {
    more(h, from, "Copy settings to accounts\u{2026}");
    h.run_steps(1);
}

/// Ticks `targets` in the open Copy dialog, presses Next and waits for its checks.
pub(super) fn copy_next(h: &mut AppHarness, targets: &[&str]) {
    for t in targets {
        press_role(h, Role::CheckBox, t);
    }
    press_last(h, "Next");
    wait_idle(h);
    h.run_steps(2);
}

/// Copy settings from `from` to `targets`, confirmed, and waits for it to finish.
pub(super) fn copy_to(h: &mut AppHarness, from: &str, targets: &[&str]) {
    open_copy(h, from);
    copy_next(h, targets);
    assert!(shown(h, &format!("Copy {from} to {}?", targets.join(", "))), "the confirm");
    press_last(h, "Copy");
    wait_idle(h);
}

fn checkbox_ticked(h: &AppHarness, label: &str) -> bool {
    let n = h.query_all_by_role_and_label(Role::CheckBox, label).next().unwrap_or_else(|| panic!("no checkbox {label:?}"));
    n.accesskit_node().toggled() == Some(Toggled::True)
}

/// `a`'s game files and their bytes.
fn game_bytes(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<(FileKind, Option<Vec<u8>>)> {
    FileKind::ALL.iter().map(|k| (*k, fs.get(&game_file(l, a, *k)))).collect()
}

#[test]
fn copy_writes_targets_only_and_backs_up() {
    let (fs, l) = accounts_fs();
    let (main, alt) = (AccountId::fixture(Place::U0), AccountId::fixture(Place::U10));
    // Test Alt's own settings, unlike Test Main's.
    fs.put(&game_file(&l, &alt, FileKind::EntrySwaps), SWAPS_ALT);
    fs.put(&game_file(&l, &alt, FileKind::Preferences2), &with_hidden(&prefs_named("Test Alt"), "Alt only"));
    let mut h = phone_on("copy-writes", fs.clone(), l.clone());
    let main_before = game_bytes(&fs, &l, &main);
    let others: Vec<_> = [alt_u0(), alt_u10()].iter().map(|a| game_bytes(&fs, &l, a)).collect();
    let alt_swaps = fs.get(&game_file(&l, &alt, FileKind::EntrySwaps)).unwrap();
    let alt_prefs = fs.get(&game_file(&l, &alt, FileKind::Preferences2)).unwrap();
    copy_to(&mut h, "Test Main · Personal", &["Test Alt · Work"]);
    for (k, want) in &main_before {
        let got = fs.get(&game_file(&l, &alt, *k));
        if *k == FileKind::Preferences2 {
            // Test Alt keeps its own name.
            let got = got.unwrap();
            assert_eq!(osrs_formats::Prefs::read_str(&got, osrs_sync::NAME_KEY).as_deref(), Some("Test Alt"));
            assert_eq!(got, osrs_sync::with_name_of(want.as_ref().unwrap(), Some(&alt_prefs), &osrs_sync::Versions::default()).unwrap());
        } else {
            assert_eq!(&got, want, "{k:?}");
        }
    }
    // Test Alt's old files were backed up first.
    let backups = backup_files(&fs, &l, &alt);
    assert!(backups.iter().any(|p| p.ends_with("Z/entryswaps.dat") && fs.get(p).unwrap() == alt_swaps), "{backups:#?}");
    assert!(backups.iter().any(|p| p.ends_with("Z/preferences2.dat") && fs.get(p).unwrap() == alt_prefs), "{backups:#?}");
    assert_eq!(game_bytes(&fs, &l, &main), main_before, "the source is unchanged");
    let now: Vec<_> = [alt_u0(), alt_u10()].iter().map(|a| game_bytes(&fs, &l, a)).collect();
    assert_eq!(now, others, "accounts not ticked are untouched");
    assert!(shown(&h, "Copied to 1 account"), "the toast");
    assert_eq!(results(&mut h)[0], "Copy Test Main · Personal to 1 account");
}

#[test]
fn copy_none_ticked_by_default() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("copy-none-ticked", fs, l);
    open_copy(&mut h, "Test Main · Personal");
    assert!(shown(&h, "Copy Test Main · Personal's settings"));
    assert!(shown(&h, "Copy:") && shown(&h, "To:"), "the files, then the accounts");
    // The other accounts on this device, none ticked; not the source.
    let others: Vec<String> = four_labels().into_iter().filter(|t| t != "Test Main · Personal").collect();
    for t in &others {
        assert!(!checkbox_ticked(&h, t), "{t} not ticked");
    }
    assert!(h.query_by_role_and_label(Role::CheckBox, "Test Main · Personal").is_none(), "not the source");
    assert!(h.get_by_label("Next").accesskit_node().is_disabled(), "nothing ticked: Next is off");
    assert!(shown(&h, "Tick at least one account."), "and why (ACC-L6)");
    press_role(&mut h, Role::CheckBox, "Test Alt · Work");
    assert!(checkbox_ticked(&h, "Test Alt · Work"));
    assert!(!h.get_by_label("Next").accesskit_node().is_disabled(), "one ticked: Next is on");
    assert!(!shown(&h, "Tick at least one account."), "nothing to say");
    press_role(&mut h, Role::CheckBox, "Test Alt · Work");
    assert!(h.get_by_label("Next").accesskit_node().is_disabled());
    press_last(&mut h, "Cancel");
    h.run_steps(2);
    assert!(!shown(&h, "Copy Test Main · Personal's settings"), "closed");
    assert!(results(&mut h).is_empty(), "nothing ran");
}

const TAGS_TICK: &str = "Bank tags, ground items and client settings";

/// The Copy dialog's file ticks (User-S5), all on at first: one left out is neither
/// written nor warned about, nor listed; with none on, Next is off.
#[test]
fn copy_can_leave_out_bank_tags() {
    let (fs, l) = accounts_fs();
    let alt = AccountId::fixture(Place::U10);
    fs.put(&game_file(&l, &alt, FileKind::EntrySwaps), SWAPS_ALT);
    let mut h = phone_on("copy-leave-out-tags", fs.clone(), l.clone());
    make_copies(&mut h, &fs, &l);
    // Played on Test Alt since: a ground item hidden in the game.
    let played = with_hidden(&fs.get(&game_file(&l, &alt, FileKind::Preferences2)).unwrap(), "Played item");
    fs.put(&game_file(&l, &alt, FileKind::Preferences2), &played);
    open_copy(&mut h, "Test Main · Personal");
    let ticks = ["Swaps", "Shift-click swaps", TAGS_TICK];
    for t in ticks {
        assert!(checkbox_ticked(&h, t), "{t}: on at first");
    }
    for t in ticks {
        press_role(&mut h, Role::CheckBox, t);
    }
    press_role(&mut h, Role::CheckBox, "Test Alt · Work");
    assert!(h.get_by_label("Next").accesskit_node().is_disabled(), "no file ticked: Next is off");
    press_role(&mut h, Role::CheckBox, "Swaps");
    press_role(&mut h, Role::CheckBox, "Shift-click swaps");
    assert!(!h.get_by_label("Next").accesskit_node().is_disabled());
    copy_next(&mut h, &[]);
    assert!(shown(&h, "Copy Test Main · Personal to Test Alt · Work?"), "the confirm");
    assert!(!h.query_all_by_label_contains(CHANGED_IN_GAME).any(|_| true), "preferences2.dat isn't copied, so not warned about");
    press_label(&mut h, "Files");
    h.run_steps(2);
    assert!(shown(&h, "Test Alt · Work:") && shown(&h, "  Swaps (entryswaps.dat)"));
    assert!(!shown(&h, "  Bank tags, ground items and client settings (preferences2.dat)"), "not listed");
    press_last(&mut h, "Copy");
    wait_idle(&mut h);
    let main = AccountId::fixture(Place::U0);
    assert_eq!(fs.get(&game_file(&l, &alt, FileKind::Preferences2)).unwrap(), played, "the bank tags stay");
    assert_eq!(fs.get(&game_file(&l, &alt, FileKind::EntrySwaps)), fs.get(&game_file(&l, &main, FileKind::EntrySwaps)), "the swaps are copied");
}

#[test]
fn copy_refused_before_confirm_while_running() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("copy-running", fs.clone(), l);
    fs.set_running(true);
    let before = snapshot(&fs);
    open_copy(&mut h, "Test Main · Personal");
    copy_next(&mut h, &["Test Alt · Work"]);
    assert!(shown(&h, "Not copied: the game is running"), "the toast, in the one wording");
    assert!(h.query_by_role_and_label(Role::Button, crate::controller::FORCE_CLOSE).is_some(), "the phone can stop it");
    assert!(!shown(&h, "Copy Test Main · Personal to Test Alt · Work?"), "no confirm");
    assert!(h.query_by_role_and_label(Role::Button, "Copy").is_none());
    assert_eq!(snapshot(&fs), before, "nothing written");
}

#[test]
fn copy_into_open_account_with_edits_asks_first() {
    let (fs, l) = accounts_fs();
    let (main, alt) = (AccountId::fixture(Place::U0), AccountId::fixture(Place::U10));
    let mut h = phone_on("copy-into-open", fs.clone(), l.clone());
    open_game(&mut h, "Test Alt · Work");
    edit_open(&mut h);
    let before = snapshot(&fs);
    open_copy(&mut h, "Test Main · Personal");
    copy_next(&mut h, &["Test Alt · Work"]);
    assert!(h.query_by_role_and_label(Role::Button, "Save first").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Discard").is_some());
    assert!(!shown(&h, "Copy Test Main · Personal to Test Alt · Work?"), "asked before the confirm");
    // Cancel: nothing written, the edits kept.
    press_last(&mut h, "Cancel");
    h.run_steps(3);
    assert_eq!(snapshot(&fs), before);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 1, "the edit is kept");
    // Discard: on to the confirm; the copy then reads Test Alt again.
    open_copy(&mut h, "Test Main · Personal");
    copy_next(&mut h, &["Test Alt · Work"]);
    press_last(&mut h, "Discard");
    wait_idle(&mut h);
    assert!(shown(&h, "Copy Test Main · Personal to Test Alt · Work?"), "the confirm");
    press_last(&mut h, "Copy");
    wait_idle(&mut h);
    let main_swaps = fs.get(&game_file(&l, &main, FileKind::EntrySwapsAlt)).unwrap();
    assert_eq!(fs.get(&game_file(&l, &alt, FileKind::EntrySwapsAlt)).unwrap(), main_swaps, "copied");
    let w = app(&h).ws.as_ref().unwrap();
    assert!(matches!(&w.session.source, SaveTarget::Game(a) if *a == alt));
    assert_eq!(w.session.changes(), 0, "read again: no edits");
    assert!(w.session.dirty().is_empty());
    assert_eq!(w.session.original(FileKind::EntrySwapsAlt), Some(main_swaps.as_slice()));
    // Save first: the edit is saved (and backed up), then the copy goes on.
    h.run_steps(50);
    edit_open(&mut h);
    open_copy(&mut h, "Test Main · Personal");
    copy_next(&mut h, &["Test Alt · Work"]);
    press_last(&mut h, "Save first");
    wait_idle(&mut h);
    assert!(results(&mut h)[0].starts_with("Save to Test Alt · Work"), "{:?}", results(&mut h));
    assert!(shown(&h, "Copy Test Main · Personal to Test Alt · Work?"), "the confirm after the save");
    press_last(&mut h, "Copy");
    wait_idle(&mut h);
    let w = app(&h).ws.as_ref().unwrap();
    assert_eq!(w.session.changes(), 0);
    assert!(!w.session.prefs().ok().unwrap().hidden_ground_items().iter().any(|n| n == "Unsaved test"), "the copy replaced it");
}

/// Unsaved edits in the open target only in files left out of the copy (its edit is in
/// preferences2.dat): no Save first or Discard, straight to the confirm; the copy leaves
/// the edits unsaved in the editor.
#[test]
fn copy_into_open_account_skips_edits_in_files_not_copied() {
    let (fs, l) = accounts_fs();
    let (main, alt) = (AccountId::fixture(Place::U0), AccountId::fixture(Place::U10));
    let mut h = phone_on("copy-into-open-not-copied", fs.clone(), l.clone());
    open_game(&mut h, "Test Alt · Work");
    edit_open(&mut h);
    open_copy(&mut h, "Test Main · Personal");
    press_role(&mut h, Role::CheckBox, TAGS_TICK);
    copy_next(&mut h, &["Test Alt · Work"]);
    assert!(h.query_by_role_and_label(Role::Button, "Save first").is_none(), "not asked");
    assert!(shown(&h, "Copy Test Main · Personal to Test Alt · Work?"), "the confirm");
    press_last(&mut h, "Copy");
    wait_idle(&mut h);
    let main_swaps = fs.get(&game_file(&l, &main, FileKind::EntrySwapsAlt)).unwrap();
    assert_eq!(fs.get(&game_file(&l, &alt, FileKind::EntrySwapsAlt)).unwrap(), main_swaps, "copied");
    let w = app(&h).ws.as_ref().unwrap();
    assert!(matches!(&w.session.source, SaveTarget::Game(a) if *a == alt));
    assert_eq!(w.session.changes(), 1, "the edit is kept");
    assert!(w.session.prefs().ok().unwrap().hidden_ground_items().iter().any(|n| n == "Unsaved test"));
}

#[test]
fn copy_source_with_edits_offers_save_and_copy() {
    let (fs, l) = accounts_fs();
    let (main, alt) = (AccountId::fixture(Place::U0), AccountId::fixture(Place::U10));
    let mut h = phone_on("copy-source-edits", fs.clone(), l.clone());
    open_game(&mut h, "Test Main · Personal");
    edit_open(&mut h);
    open_copy(&mut h, "Test Main · Personal");
    copy_next(&mut h, &["Test Alt · Work"]);
    assert!(shown(&h, "Copy Test Main · Personal to Test Alt · Work?"));
    assert!(h.query_by_role_and_label(Role::Button, "Save and copy").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Copy without them").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Copy").is_none(), "no plain Copy");
    press_last(&mut h, "Save and copy");
    wait_idle(&mut h);
    let saved = fs.get(&game_file(&l, &main, FileKind::Preferences2)).unwrap();
    assert!(hides_unsaved(&saved), "saved to the game first");
    let got = fs.get(&game_file(&l, &alt, FileKind::Preferences2)).unwrap();
    assert_eq!(got, pushed_prefs(&saved, &alt, "Test Alt"), "then copied");
    assert!(app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "saved");
    assert_eq!(results(&mut h)[..2], ["Copy Test Main · Personal to 1 account", "Save to Test Main · Personal"]);
}

/// No label or text left says Pull or Push, on the phone or on the desktop, on Accounts
/// or in Settings.
#[test]
fn no_pull_or_push_left() {
    let said = |h: &AppHarness| -> Vec<String> {
        h.query_all_by(|n| {
            let has = |s: Option<String>| s.is_some_and(|s| s.contains("Pull") || s.contains("Push"));
            has(n.label()) || has(n.value())
        })
        .map(|n| format!("{:?} {:?}", n.accesskit_node().label(), n.accesskit_node().value()))
        .collect()
    };
    let (fs, l) = accounts_fs();
    let mut h = phone_on("copy-no-pull-phone", fs, l);
    h.run_steps(2);
    assert!(said(&h).is_empty(), "phone: {:#?}", said(&h));
    show_results(&mut h);
    assert!(said(&h).is_empty(), "phone, Settings: {:#?}", said(&h));
    let mut h = harness("copy-no-pull-desktop", vec2(1000.0, 900.0));
    h.run_steps(2);
    assert!(said(&h).is_empty(), "desktop: {:#?}", said(&h));
    show_results(&mut h);
    assert!(said(&h).is_empty(), "desktop, Settings: {:#?}", said(&h));
}

// ---- Card lines (UX step 4) ------------------------------------------------------------

/// Reads the accounts' files again (not their names) and waits.
fn reread(h: &mut AppHarness) {
    h.state_mut().as_mut().unwrap().ctl.refresh_status();
    wait_idle(h);
    h.run_steps(2);
}

/// The "Last backup …" lines shown.
fn last_backup_lines(h: &AppHarness) -> Vec<String> {
    h.query_all_by_label_contains("Last backup ").map(|n| n.accesskit_node().label().or(n.accesskit_node().value()).unwrap_or_default().to_string()).collect()
}

/// A card says when its account was last backed up (R3-UI-2: "Last backup", as Back up
/// now moves it too, not only a save): the newest backup set's time, as a day when it
/// isn't this year's; none without backups. After a save the day is today's.
#[test]
fn card_shows_last_backup() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    // Not the game file's bytes, so the save below backs it up (a file whose newest
    // backup holds its bytes is not backed up again).
    // Of last year, so the card says the year (this year's dates: `last_backup`'s tests).
    let year = chrono::Datelike::year(&chrono::Local::now()) - 1;
    fs.put(&backup_file(&l, &main, &format!("{year}-12-05_10-00-00Z/entryswaps.dat")), SWAPS_ALT);
    fs.put(&backup_file(&l, &main, &format!("{year}-12-07_12-00-00Z/preferences2.dat")), &prefs_named("Test Main"));
    // An old flat backup (before sets were folders), newer still: never read.
    fs.put(&backup_file(&l, &main, &format!("entryswaps_{}1201_100000Z.dat", year + 1)), SWAPS);
    let mut h = phone_on("acct-last-saved", fs.clone(), l.clone());
    let day = format!("Last backup {}", crate::test_support::backup_time(&format!("{year}-12-07_12-00-00Z/preferences2.dat")));
    assert!(day.contains(&format!(" {year} ")), "{day}");
    let day = day.as_str();
    assert_eq!(last_backup_lines(&h), [day], "only the account with backups");
    open_game(&mut h, "Test Main · Personal");
    assert_eq!(last_backup_lines(&h), [day], "the open card too");
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_swaps(s, false, |f| {
        f.lines.remove(0);
    });
    show(&mut h, Screen::Swaps);
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "saved");
    show(&mut h, Screen::Accounts);
    let lines = last_backup_lines(&h);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let today = chrono::Local::now().format("Last backup %-d %b ").to_string();
    let hhmm = lines[0].strip_prefix(&today).unwrap_or_else(|| panic!("today's: {lines:?}"));
    assert!(hhmm.len() == 5 && hhmm.as_bytes()[2] == b':', "and a time, {lines:?}");
}

/// "Backups" is in a card's ⋯ only when its account has backups.
#[test]
fn backups_entry_hidden_without_backups() {
    let (fs, l) = accounts_fs();
    fs.put(&backup_file(&l, &AccountId::fixture(Place::U0), "2026-12-05_10-00-00Z/entryswaps.dat"), SWAPS);
    let mut h = phone_on("acct-backups-entry", fs, l);
    for (label, has) in [("Test Main · Personal", true), ("Test Alt · Work", false)] {
        show(&mut h, Screen::Accounts);
        press_label(&mut h, &format!("More for {label}"));
        h.run_steps(2);
        assert!(shown(&h, "Remove from list"), "{label}: the menu is open");
        assert_eq!(h.query_by_role_and_label(Role::Button, "Backups\u{2026}").is_some(), has, "{label}");
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
    }
}

/// The open account's card while the game runs: saving would be refused.
#[test]
fn card_status_game_running() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-card-running", fs.clone(), l);
    open_game(&mut h, "Test Main · Personal");
    assert!(!shown(&h, "Game running: close it to save"));
    fs.set_running(true);
    reread(&mut h);
    assert_eq!(h.query_all_by_label("Game running: close it to save").count(), 1, "on the open card only");
}

/// A file that can't be checked.
#[test]
fn card_status_files_unreadable() {
    let (fs, l) = accounts_fs();
    fs.fail_reads_under(&game_file(&l, &alt_u10(), FileKind::EntrySwaps));
    let h = phone_on("acct-card-unreadable", fs, l);
    assert_eq!(h.query_all_by_label("Files unreadable").count(), 1);
}

/// An account with a copy but no game folder on this device.
#[test]
fn card_status_not_found() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-card-not-found", fs.clone(), l.clone());
    make_copies(&mut h, &fs, &l);
    for k in FileKind::ALL {
        fs.remove(&game_file(&l, &alt_u10(), k));
    }
    h.state_mut().as_mut().unwrap().ctl.refresh_accounts();
    wait_idle(&mut h);
    assert_eq!(h.query_all_by_label("Not found in the game on this device").count(), 1);
}

#[path = "app_perf_tests.rs"]
mod perf_tests;

// ---- Copy settings from a copy with no game folder on this device (Task 8) ----------

/// Test Main's phone copy (u0, the fixture id) as synced to the desktop: its swaps and its
/// preferences2.dat with a hidden ground item, no shift-click swaps, a sync record; the
/// files last written `synced`. The PC client has Test Main (the same game account) and
/// Test Alt.
fn phone_copy_on_desktop(synced: std::time::SystemTime) -> (Arc<MemFs>, Layout) {
    let fs = MemFs::new();
    let l = Layout::desktop("/s".into(), Some(test_pc_users()));
    for (a, name) in [(AccountId::fixture(Place::Pc), "Test Main"), (AccountId::new(Place::Pc, "12222222222222222222"), "Test Alt")] {
        fs.put(&game_file(&l, &a, FileKind::Preferences2), &prefs_named(name));
        fs.put(&game_file(&l, &a, FileKind::EntrySwaps), SWAPS);
    }
    let phone = AccountId::fixture(Place::U0);
    for (k, data) in [(FileKind::EntrySwaps, SWAPS_ALT.to_vec()), (FileKind::Preferences2, with_hidden(&prefs_named("Test Main"), "Phone only"))] {
        let p = norm(&l.current_path(&phone, k));
        fs.put(&p, &data);
        fs.set_modified(&p, synced);
    }
    fs.put(&format!("{}/synced.txt", norm(&l.current_copies(&phone))), b"the phone's record\n");
    (Arc::new(fs), l)
}

/// The desktop's Accounts screen (`size`) on `fs` and `l`, after its first account read.
fn desktop_on(tag: &str, size: egui::Vec2, fs: Arc<MemFs>, l: Layout) -> AppHarness {
    let mut h = harness(tag, size);
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    h
}

/// Everything in `a`'s copy folder, as it is.
fn copy_folder(fs: &MemFs, l: &Layout, a: &AccountId) -> Vec<(String, Option<Vec<u8>>)> {
    let dir = format!("{}/", norm(&l.current_copies(a)));
    fs.paths().into_iter().filter(|p| p.starts_with(&dir)).map(|p| (p.clone(), fs.get(&p))).collect()
}

/// The phone's card on the desktop offers Copy settings; its dialog says where the files
/// come from and how fresh, ticks only the files the copy has, and lists the PC client's
/// accounts, the same game account's PC entry included. The copy backs that account up
/// first, writes the phone's files (its own name kept), and leaves the phone's copy as it
/// was.
#[test]
fn desktop_copies_a_phone_copy_to_the_pc() {
    let synced = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_797_000_000);
    let (fs, l) = phone_copy_on_desktop(synced);
    let (phone, pc) = (AccountId::fixture(Place::U0), AccountId::fixture(Place::Pc));
    let mut h = desktop_on("copy-from-phone-copy", vec2(1000.0, 900.0), fs.clone(), l.clone());
    let before = copy_folder(&fs, &l, &phone);
    open_copy(&mut h, "Test Main · Personal");
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(shown(&h, "Copy Test Main · Personal's settings"), "the dialog");
    let when = crate::controller::copy_source_line(Place::U0, Some(chrono::DateTime::<chrono::Utc>::from(synced)), chrono::Utc::now(), &chrono::Local);
    assert!(when.starts_with("From the phone's copy, last synced "), "{when}");
    assert!(shown(&h, &when), "the freshness line: {when}");
    assert!(shown(&h, "Swaps") && shown(&h, "Bank tags, ground items and client settings"));
    assert!(!shown(&h, "Shift-click swaps"), "the copy has no entryswapsalt.dat");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Test Main · PC").is_some(), "the same game account's PC entry");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Test Alt · PC").is_some());
    assert!(h.query_by_role_and_label(Role::CheckBox, "Test Main · Personal").is_none(), "never the source");
    copy_next(&mut h, &["Test Main · PC"]);
    assert!(shown(&h, "Copy Test Main · Personal to Test Main · PC?"), "the confirm");
    press_last(&mut h, "Copy");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, &pc, FileKind::EntrySwaps)).unwrap(), SWAPS_ALT);
    let prefs = fs.get(&game_file(&l, &pc, FileKind::Preferences2)).unwrap();
    let p = Prefs::parse(&prefs).unwrap();
    assert!(p.hidden_ground_items().iter().any(|x| x == "Phone only"), "the phone's settings");
    assert_eq!(Prefs::read_str(&prefs, osrs_sync::NAME_KEY).as_deref(), Some("Test Main"));
    let backups = backup_files(&fs, &l, &pc);
    assert!(backups.iter().any(|b| b.ends_with("Z/entryswaps.dat") && fs.get(b).unwrap() == SWAPS), "backed up first: {backups:#?}");
    assert_eq!(copy_folder(&fs, &l, &phone), before, "the phone's copy and synced.txt are untouched");
    assert!(shown(&h, "Copied to 1 account"), "the toast");
    assert_eq!(results(&mut h)[0], "Copy Test Main · Personal to 1 account");
}

/// On the phone the same: a PC account's copy goes to the phone's accounts.
#[test]
fn phone_copies_a_pc_copy_to_its_accounts() {
    let (fs, l) = accounts_fs();
    let (pc, alt) = (AccountId::fixture(Place::Pc), AccountId::fixture(Place::U10));
    let copy = norm(&l.current_path(&pc, FileKind::EntrySwaps));
    fs.put(&copy, SWAPS_ALT);
    fs.put(&format!("{}/synced.txt", norm(&l.current_copies(&pc))), b"the PC's record\n");
    let was = fs.get(&game_file(&l, &alt, FileKind::EntrySwaps)).unwrap();
    let mut h = phone_on("copy-from-pc-copy", fs.clone(), l.clone());
    let before = copy_folder(&fs, &l, &pc);
    open_copy(&mut h, "Test Main · PC");
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(shown(&h, &crate::controller::copy_source_line(Place::Pc, None, chrono::Utc::now(), &chrono::Local)));
    assert!(shown(&h, "Swaps") && !shown(&h, "Shift-click swaps"), "only the file the copy has");
    copy_next(&mut h, &["Test Alt · Work"]);
    press_last(&mut h, "Copy");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, &alt, FileKind::EntrySwaps)).unwrap(), SWAPS_ALT);
    let backups = backup_files(&fs, &l, &alt);
    assert!(backups.iter().any(|b| b.ends_with("Z/entryswaps.dat") && fs.get(b).unwrap() == was), "backed up first: {backups:#?}");
    assert_eq!(copy_folder(&fs, &l, &pc), before, "the PC's copy and its synced.txt are untouched");
    assert!(shown(&h, "Copied to 1 account"), "the toast");
}

/// Final review M-4: a copy-only card on a device with no accounts of its own (a desktop
/// with no PC client found) offers no Copy settings: there is nothing to copy to.
#[test]
fn a_copy_with_no_account_here_offers_no_copy() {
    let synced = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_797_000_000);
    let (fs, l) = phone_copy_on_desktop(synced);
    let l = Layout { pc_users: None, ..l };
    let mut h = desktop_on("copy-from-copy-no-targets", vec2(1000.0, 900.0), fs, l);
    dismiss_failed_toasts(&mut h);
    press_label(&mut h, "More for Test Main · Personal");
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::Button, "Remove from list").is_some(), "the menu is open");
    assert!(h.query_by_role_and_label(Role::Button, "Copy settings to accounts\u{2026}").is_none());
}

/// Task 8 Minor 3: the phone's copy open as a folder with unsaved edits: the confirm
/// says they are not included, and offers to save them first.
#[test]
fn copy_from_a_copy_open_with_edits_says_they_are_not_included() {
    let synced = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_797_000_000);
    let (fs, l) = phone_copy_on_desktop(synced);
    let phone = AccountId::fixture(Place::U0);
    let mut h = desktop_on("copy-from-open-copy", vec2(1000.0, 900.0), fs.clone(), l.clone());
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.open_for_test(&a.ws, SaveTarget::current(&l, &phone), l.clone());
    wait_idle(&mut h);
    edit_open(&mut h);
    open_copy(&mut h, "Test Main · Personal");
    wait_idle(&mut h);
    h.run_steps(2);
    copy_next(&mut h, &["Test Main · PC"]);
    assert!(shown(&h, "Copy Test Main · Personal to Test Main · PC?"), "the confirm");
    assert!(h.query_by_label_contains("are not included.").is_some(), "the unsaved edits are named");
    press_last(&mut h, "Save and copy");
    wait_idle(&mut h);
    let got = fs.get(&game_file(&l, &AccountId::fixture(Place::Pc), FileKind::Preferences2)).unwrap();
    assert!(hides_unsaved(&got), "saved into the copy, then copied");
}

/// Review PNGs of the Copy dialog of a copy (`.superpowers/shots/copy-from-copy/`,
/// git-ignored): the phone's copy on a 1920x1080 desktop and in a 412x915 window, and the
/// PC's copy on the phone (412x915 at x2.625).
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn copy_from_copy_screenshots() {
    let dir = crate::test_support::review_png_dir("copy-from-copy");
    let synced = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_797_000_000);
    for (name, size, ppp, phone) in [("desktop-1920x1080", (1920.0, 1080.0), 1.0, false), ("desktop-412x915", (412.0, 915.0), 1.0, false), ("phone-412x915", (412.0, 915.0), 2.625, true)] {
        let _touch = phone.then(crate::ui::widgets::phone_touch_for_test);
        let mut h = with_app(Harness::builder().with_size(vec2(size.0, size.1)).with_pixels_per_point(ppp).wgpu(), &format!("copy-from-copy-{name}"));
        if std::env::var_os("BANKSTANDER_FONTS").is_some() {
            with_rs_fonts(&mut h);
        }
        let (fs, l, from) = if phone {
            let (fs, l) = accounts_fs();
            let pc = AccountId::fixture(Place::Pc);
            for k in [FileKind::EntrySwaps, FileKind::Preferences2] {
                let p = norm(&l.current_path(&pc, k));
                fs.put(&p, if k == FileKind::EntrySwaps { SWAPS_ALT.to_vec() } else { prefs_named("Test Main") }.as_slice());
                fs.set_modified(&p, synced);
            }
            (fs, l, "Test Main · PC")
        } else {
            let (fs, l) = phone_copy_on_desktop(synced);
            (fs, l, "Test Main · Personal")
        };
        {
            let a = h.state_mut().as_mut().unwrap();
            if phone {
                a.ctl.set_phone_for_test();
            }
            a.ctl.use_fs_for_test(fs, l);
            a.ctl.refresh_accounts();
        }
        wait_idle(&mut h);
        open_copy(&mut h, from);
        wait_idle(&mut h);
        h.run_steps(2);
        press_role(&mut h, Role::CheckBox, if phone { "Test Alt · Work" } else { "Test Main · PC" });
        h.remove_cursor();
        h.run_steps(3);
        let path = dir.join(format!("copy-dialog-{name}.png"));
        h.render().expect("wgpu render").save(&path).unwrap();
        eprintln!("wrote {}", path.display());
    }
}

/// Accounts' "Open Settings" (desktop without the PC client) lands on Game folder at the
/// top, wherever Settings was scrolled, also when Results waits to be scrolled to.
#[test]
fn open_settings_shows_game_folder() {
    let mut h = harness("open-settings-game-folder", vec2(1000.0, 500.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.use_fs_for_test(Arc::new(MemFs::new()), Layout::desktop("/s".into(), None));
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    let header = |h: &AppHarness| super::adaptive_tests::painted_rects(h, "Game folder")[0].top();
    show(&mut h, Screen::Settings);
    let at_top = header(&h);
    h.hover_at(egui::pos2(500.0, 300.0));
    h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -3000.0), phase: TouchPhase::Move, modifiers: Default::default() });
    h.run_steps(20);
    assert!(header(&h) < 0.0, "scrolled away: {}", header(&h));
    show(&mut h, Screen::Accounts);
    h.state_mut().as_mut().unwrap().ctl.show_results();
    press_button(&mut h, "Open Settings");
    h.run_steps(20);
    assert_eq!(app(&h).screen, Screen::Settings);
    assert!((header(&h) - at_top).abs() < 12.0, "Game folder at the top: {} (was {at_top})", header(&h));
    assert!(h.query_by_label("Copy log").is_some(), "the waiting Results are open");
    // Asked once: a later scroll stays.
    h.hover_at(egui::pos2(500.0, 300.0));
    h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -3000.0), phase: TouchPhase::Move, modifiers: Default::default() });
    h.run_steps(20);
    assert!(header(&h) < 0.0, "stays scrolled: {}", header(&h));
}

/// Seeds six old backups of Test Main with the oldest locked and Keep backups at 5: a
/// save's prune then fails on that one.
fn lock_an_old_backup(fs: &MemFs, l: &Layout) {
    let dir = norm(&l.backup_dir_for(&AccountId::fixture(Place::U0)));
    let old: Vec<String> = (1..=6).map(|d| format!("{dir}/2020-01-{d:02}_10-00-00Z/preferences2.dat")).collect();
    for (i, p) in old.iter().enumerate() {
        fs.put(p, format!("old {i}").as_bytes());
    }
    fs.put(&format!("{}/settings.txt", norm(&l.sync_dir)), b"keep_backups=last 5\n");
    fs.fail_writes_under(&old[0]);
}

/// A save whose prune failed says so (its toast has Details), and Results, closed,
/// marks the failure in its header until it is opened, where the failed line is.
#[test]
fn a_failed_prune_after_save_is_marked_in_results() {
    let (mut h, fs, l) = dirty_main_game("acct-prune-fails-marked");
    lock_an_old_backup(&fs, &l);
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_role_and_label(Role::Button, "Details").is_some(), "the toast leads to Results");
    let toast = app(&h).toasts.texts_for_test();
    assert!(toast.iter().any(|t| t.starts_with("Saved to the game") && t.contains("could not be deleted")), "{toast:?}");
    // Not by Details: Settings as opened any other way.
    h.state_mut().as_mut().unwrap().toasts.remove_all_for_test();
    show(&mut h, Screen::Settings);
    assert!(shown(&h, "Results \u{b7} 1 failed"), "the closed header marks it");
    press_label(&mut h, "Results \u{b7} 1 failed");
    h.run_steps(2);
    super::bring_into_view(&mut h, "1 failed or missing");
    assert!(h.query_all_by(|n| n.value().is_some_and(|x| x.starts_with("Could not delete the old backup "))).next().is_some(), "the failed line");
    show(&mut h, Screen::Accounts);
    show(&mut h, Screen::Settings);
    assert!(shown(&h, "Results") && !shown(&h, "Results \u{b7} 1 failed"), "seen: no mark");
}

/// A start-up menu build that failed (no toast, not scrolled to) marks Results too.
#[test]
fn a_failed_start_up_menu_build_is_marked_in_results() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("acct-menus-fail-marked", fs, l);
    let e = "Could not build the menus: download failed: archive.openrs2.org: timed out";
    let report = osrs_sync::Report { lines: vec![osrs_sync::ReportLine { ok: false, text: e.into(), subject: None }], failures: 1, prune_failures: 0, record_failures: 0 };
    h.state_mut().as_mut().unwrap().ctl.add_result("Build menus", report, false);
    show(&mut h, Screen::Settings);
    assert!(shown(&h, "Results \u{b7} 1 failed"), "the closed header marks it");
    assert!(!shown(&h, e), "closed");
    press_label(&mut h, "Results \u{b7} 1 failed");
    h.run_steps(2);
    assert!(shown(&h, e), "the failed line");
}

/// A plain save that went through marks nothing, and its toast has no Details.
#[test]
fn a_plain_save_marks_nothing_in_results() {
    let (mut h, _fs, _l) = dirty_main_game("acct-save-no-mark");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(h.query_by_role_and_label(Role::Button, "Details").is_none());
    show(&mut h, Screen::Settings);
    assert!(shown(&h, "Results"));
    assert!(h.query_all_by(|n| n.label().is_some_and(|x| x.starts_with("Results \u{b7}"))).next().is_none(), "no mark");
}
