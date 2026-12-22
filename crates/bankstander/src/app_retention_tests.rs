//! "Keep backups" in Settings (backup retention, spec addendum 2026-12-09): the
//! setting, its minimum of 5, the confirm before a smaller number deletes backups, and the
//! pruning after a copy. Driven headless with egui_kittest on an in-memory phone layout.

use super::accounts_tests::{accounts_fs, alt_u0, copy_to, press_last, show, LONG};
use super::bank_tests::retype;
use super::*;
use eframe::egui::accesskit::Role;
use osrs_sync::retention::Keep;
use std::sync::Arc;

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Saves "Keep backups" as `text` in the sync folder's settings file, the rest kept.
fn put_keep(fs: &MemFs, l: &Layout, text: &str) {
    osrs_sync::settings::update(fs, l, |d| d.set(osrs_sync::retention::KEY, &[text])).unwrap();
}

/// "Keep backups" as saved in the settings file (`None`: not saved).
fn saved_keep(fs: &MemFs, l: &Layout) -> Option<String> {
    let text = String::from_utf8(fs.get(&norm(&l.sync_dir.join(osrs_sync::settings::FILE)))?).unwrap();
    osrs_sync::settings::Doc::parse(&text).get(osrs_sync::retention::KEY).map(str::to_string)
}

/// `n` backups of `a`'s `kind` file, one a day from 1 November 2026, put in `fs`.
fn seed(fs: &MemFs, l: &Layout, a: &AccountId, kind: FileKind, n: u32) -> Vec<String> {
    let stem = kind.file_name().strip_suffix(".dat").unwrap();
    (1..=n)
        .map(|d| {
            let p = format!("{}/2026-11-{d:02}_10-00-00Z/{}", norm(&l.backup_dir_for(a)), kind.file_name());
            fs.put(&p, format!("{stem} {d}").as_bytes());
            p
        })
        .collect()
}

/// The phone layout on `fs`, showing Settings (where Keep backups is).
fn phone_on(tag: &str, fs: Arc<MemFs>, l: Layout) -> AppHarness {
    let mut h = super::accounts_tests::phone_on(tag, fs, l);
    show(&mut h, Screen::Settings);
    h
}

fn kept(fs: &MemFs, paths: &[String]) -> usize {
    paths.iter().filter(|p| fs.get(p).is_some()).count()
}

fn shown(h: &AppHarness, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

fn apply_enabled(h: &AppHarness) -> bool {
    !h.get_by_role_and_label(Role::Button, "Apply").accesskit_node().is_disabled()
}

fn selected(h: &AppHarness, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
}

/// Retypes Custom's number as `n` (the field is shown once "Custom" is chosen).
/// Custom's number field: the text field between "Forever" and Apply (Settings has
/// others).
fn keep_field(h: &AppHarness) -> Option<egui_kittest::Node<'_>> {
    let top = points(h, h.get_by_label("Forever").rect()).top();
    let bottom = points(h, h.get_by_label("Apply").rect()).top();
    h.query_all_by_role(Role::TextInput).find(|n| (top..bottom).contains(&points(h, n.rect()).top()))
}

fn set_n(h: &mut AppHarness, n: &str) {
    bring_into_view(h, "Apply");
    let field = points(h, keep_field(h).unwrap().rect()).center();
    retype(h, field, n);
    h.run_steps(2);
}

/// Presses Apply and waits for its job.
fn apply(h: &mut AppHarness) {
    press_label(h, "Apply");
    wait_idle(h);
    h.run_steps(2);
}

fn newest_run(h: &AppHarness) -> Vec<String> {
    app(h).ctl.run_lines_for_test(0)
}

#[test]
fn keep_backups_is_forever_by_default_and_custom_is_at_least_5() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("keep-min", fs.clone(), l.clone());
    assert_eq!(app(&h).ctl.keep_for_test(), Some(Keep::Forever), "no file: Forever");
    bring_into_view(&mut h, "Apply");
    assert!(selected(&h, "Forever") && !selected(&h, "Custom"));
    assert!(!apply_enabled(&h), "nothing changed");
    assert!(keep_field(&h).is_none(), "no number for Forever");
    assert!(!shown(&h, "The last N"), "the old label is gone");
    press_label(&mut h, "Custom");
    h.run_steps(2);
    assert_eq!(keep_field(&h).unwrap().value().as_deref(), Some("20"), "the default");
    assert!(!shown(&h, "N"), "no N label");
    assert!(apply_enabled(&h));
    for low in ["4", "0"] {
        set_n(&mut h, low);
        // Said once the number is done with (see `keep_backups_waits_for_apply`): Apply
        // then refuses it.
        assert!(!shown(&h, "Keep at least 5 backups."), "{low:?}: not while typing");
        press_label(&mut h, "Apply");
        h.run_steps(2);
        assert!(shown(&h, "Keep at least 5 backups."), "{low:?}");
        assert_eq!(app(&h).ctl.keep_for_test(), Some(Keep::Forever), "{low:?}: can't be applied");
    }
    // Emptied with its ×: the hint shows (AccessKit reports it only then), and empty
    // can't be applied either.
    press_label(&mut h, "Clear 5 or more");
    h.run_steps(2);
    assert_eq!(keep_field(&h).unwrap().value().as_deref(), Some(""));
    assert_eq!(keep_field(&h).unwrap().accesskit_node().placeholder(), Some("5 or more"), "the hint");
    assert!(shown(&h, "Keep at least 5 backups."));
    set_n(&mut h, "5");
    assert!(!shown(&h, "Keep at least 5 backups.") && apply_enabled(&h));
    // No backups to lose: saved at once, no confirm.
    apply(&mut h);
    assert!(!shown(&h, "Keep only the last 5 backups?"));
    assert_eq!(saved_keep(&fs, &l).unwrap(), "last 5");
    assert_eq!(app(&h).ctl.keep_for_test(), Some(Keep::Last(5)));
    assert_eq!(newest_run(&h), ["Keep backups: the last 5"]);
    assert!(selected(&h, "Custom") && !apply_enabled(&h));
    // Back to Forever: saved at once too.
    press_label(&mut h, "Forever");
    h.run_steps(2);
    apply(&mut h);
    assert_eq!(saved_keep(&fs, &l).unwrap(), "forever");
    assert_eq!(newest_run(&h), ["Keep backups: Forever"]);
}

/// A setting file that says nothing valid (a hand edit to 3) is shown as Forever, and
/// the log says so.
#[test]
fn a_corrupt_setting_shows_as_forever() {
    crate::test_log::init();
    let (fs, l) = accounts_fs();
    put_keep(&fs, &l, "last 3");
    let mut h = phone_on("keep-corrupt", fs.clone(), l.clone());
    assert_eq!(app(&h).ctl.keep_for_test(), Some(Keep::Forever));
    bring_into_view(&mut h, "Apply");
    assert!(selected(&h, "Forever"));
    assert!(crate::test_log::lines().iter().any(|x| x == "settings.txt: keep_backups isn't a valid setting; keeping every backup"));
    assert_eq!(saved_keep(&fs, &l).unwrap(), "last 3", "left as it was");
}

/// Choosing a smaller number that would delete backups asks first: per account how many
/// backups (snapshot sets, each deleted whole), and from when. Cancel keeps the old setting and every backup; "Delete old
/// backups" saves it and deletes exactly those, and Results lists them.
#[test]
fn a_smaller_n_asks_first_and_cancel_keeps_everything() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let main_swaps = seed(&fs, &l, &main, FileKind::EntrySwaps, 8);
    let main_prefs = seed(&fs, &l, &main, FileKind::Preferences2, 6);
    let alt_swaps = seed(&fs, &l, &alt_u0(), FileKind::EntrySwaps, 5);
    put_keep(&fs, &l, "last 20");
    let mut h = phone_on("keep-confirm", fs.clone(), l.clone());
    assert_eq!(app(&h).ctl.keep_for_test(), Some(Keep::Last(20)));
    bring_into_view(&mut h, "Apply");
    assert!(selected(&h, "Custom"), "a saved number shows as Custom on load");
    assert_eq!(keep_field(&h).unwrap().value().as_deref(), Some("20"));
    set_n(&mut h, "5");
    apply(&mut h);
    assert!(shown(&h, "Keep only the last 5 backups?"));
    // Each row with the newest backup it deletes (2026-12-10: "show the user they will
    // lose backups after that date", per account). Test Main has 8 sets (days 1–6 with
    // both files, 7–8 entryswaps only): the 3 oldest go, both files of each.
    assert!(shown(&h, "Backups that will be deleted:"));
    assert!(shown(&h, &format!("Test Main · Personal: 3 backups (6 files), from {} and older", crate::test_support::backup_time("2026-11-03_10-00-00Z/entryswaps.dat"))));
    assert!(h.query_all_by_label_contains(&format!("{LONG} 6789 · Personal: ")).next().is_none(), "5 of 5: none of its");
    assert!(h.query_all_by_label_contains("and older will be deleted").next().is_none(), "no single date for all");
    assert!(h.query_by_role_and_label(Role::Button, "Delete old backups").is_some());
    let before = fs.paths();
    press_last(&mut h, "Cancel");
    wait_idle(&mut h);
    assert!(!shown(&h, "Keep only the last 5 backups?"));
    assert_eq!(fs.paths(), before, "nothing deleted");
    assert_eq!(saved_keep(&fs, &l).unwrap(), "last 20", "the old setting");
    assert_eq!(app(&h).ctl.keep_for_test(), Some(Keep::Last(20)));
    bring_into_view(&mut h, "Apply");
    assert_eq!(keep_field(&h).unwrap().value().as_deref(), Some("20"), "shown as before");
    assert!(app(&h).ctl.log_len_for_test() == 0 || !newest_run(&h).iter().any(|x| x.starts_with("Keep backups")));
    // Again, and confirm.
    set_n(&mut h, "5");
    apply(&mut h);
    press_last(&mut h, "Delete old backups");
    wait_idle(&mut h);
    assert_eq!(saved_keep(&fs, &l).unwrap(), "last 5");
    assert_eq!(app(&h).ctl.keep_for_test(), Some(Keep::Last(5)));
    assert_eq!((kept(&fs, &main_swaps), kept(&fs, &main_prefs), kept(&fs, &alt_swaps)), (5, 3, 5));
    assert!(fs.get(&main_swaps[2]).is_none() && fs.get(&main_swaps[3]).is_some(), "the oldest went");
    assert!(fs.get(&main_prefs[2]).is_none() && fs.get(&main_prefs[3]).is_some(), "whole sets went");
    let lines = newest_run(&h);
    let day = |_stem: &str, d: u32| crate::controller::when_stamp(osrs_sync::parse_backup_folder(&format!("2026-11-{d:02}_10-00-00Z")).unwrap().0, chrono::Utc::now(), &chrono::Local, false);
    assert_eq!(
        lines,
        [
            "Keep backups: the last 5",
            &format!("Test Main · Personal: deleted 3 old backups, {} … {}", day("entryswaps", 1), day("entryswaps", 3)),
        ]
    );
}

/// Deleting old backups logs one line per account, not one per file or per set (task 1
/// review: M5): with how many backups and files, the account's folder by its shortened key.
#[test]
fn deleting_old_backups_logs_one_line_per_account() {
    crate::test_log::init();
    let (fs, mut l) = accounts_fs();
    // A sync folder of this test's own: its log lines told apart from other tests'.
    l.sync_dir = PathBuf::from("/storage/emulated/0/Documents/bankstander-keeplog");
    let main = AccountId::fixture(Place::U0);
    seed(&fs, &l, &main, FileKind::EntrySwaps, 8);
    seed(&fs, &l, &main, FileKind::Preferences2, 6);
    seed(&fs, &l, &alt_u0(), FileKind::EntrySwaps, 7);
    put_keep(&fs, &l, "last 20");
    let mut h = phone_on("keep-log", fs.clone(), l.clone());
    bring_into_view(&mut h, "Apply");
    set_n(&mut h, "5");
    apply(&mut h);
    press_last(&mut h, "Delete old backups");
    wait_idle(&mut h);
    assert_eq!(saved_keep(&fs, &l).unwrap(), "last 5");
    let lines: Vec<String> = crate::test_log::lines().into_iter().filter(|x| x.contains("bankstander-keeplog") && x.contains("deleted ")).collect();
    assert_eq!(lines.len(), 2, "one per account: {lines:#?}");
    assert_eq!(lines.iter().filter(|x| x.starts_with("deleted 3 old backups (6 files) in ")).count(), 1, "{lines:#?}");
    assert_eq!(lines.iter().filter(|x| x.starts_with("deleted 2 old backups (2 files) in ")).count(), 1, "{lines:#?}");
    assert!(lines.iter().all(|x| !x.contains(&main.id) && !x.contains(&alt_u0().id)), "ids shortened: {lines:#?}");
}

/// A removed account's backups are neither counted by the confirm nor deleted.
#[test]
fn a_removed_accounts_backups_are_left_alone() {
    let (fs, l) = accounts_fs();
    let alt = seed(&fs, &l, &alt_u0(), FileKind::EntrySwaps, 9);
    osrs_sync::removed::set_removed(fs.as_ref(), &l, &alt_u0(), true).unwrap();
    let mut h = phone_on("keep-removed", fs.clone(), l.clone());
    press_label(&mut h, "Custom");
    h.run_steps(2);
    set_n(&mut h, "5");
    apply(&mut h);
    assert!(!shown(&h, "Keep only the last 5 backups?"), "nothing to delete: no confirm");
    assert_eq!(saved_keep(&fs, &l).unwrap(), "last 5");
    assert_eq!(kept(&fs, &alt), 9);
}

/// After a copy that backs up, the oldest backups beyond the number go, and its toast and
/// Results say so.
#[test]
fn copy_prunes_to_the_setting() {
    let (fs, l): (Arc<MemFs>, Layout) = accounts_fs();
    let alt = AccountId::fixture(Place::U10);
    // Test Alt's swaps differ from Test Main's: the copy backs them up.
    let game = format!("{}/entryswaps.dat", norm(&alt.base(&l).unwrap()));
    fs.put(&game, b"1\nWalk here,Use\n");
    let mut h = phone_on("keep-copy", fs.clone(), l.clone());
    let old = seed(&fs, &l, &alt, FileKind::EntrySwaps, 6);
    put_keep(&fs, &l, "last 5");
    copy_to(&mut h, "Test Main · Personal", &["Test Alt · Work"]);
    assert!(shown(&h, "Copied to 1 account; 2 older backups removed"), "the toast says so too (I1)");
    assert_eq!(kept(&fs, &old), 4, "two of the old ones went");
    assert!(fs.get(&old[0]).is_none() && fs.get(&old[1]).is_none());
    let lines = newest_run(&h);
    // The count and the dates, not the names (those are in the log).
    let time = |d: u32| crate::controller::when_stamp(osrs_sync::parse_backup_folder(&format!("2026-11-{d:02}_10-00-00Z")).unwrap().0, chrono::Utc::now(), &chrono::Local, false);
    let want = format!("Test Alt · Work: deleted 2 old backups, {} … {}", time(1), time(2));
    assert!(lines.contains(&want), "{lines:#?}");
    super::accounts_tests::show_results(&mut h);
    assert!(shown(&h, &want), "in Results");
}

/// A listing that fails is never "no backups": Apply says it couldn't read them, and
/// saves nothing (else the next run would delete backups no confirm showed).
#[test]
fn a_failed_listing_changes_nothing() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let swaps = seed(&fs, &l, &main, FileKind::EntrySwaps, 8);
    let mut h = phone_on("keep-unreadable", fs.clone(), l.clone());
    fs.fail_reads_under(&norm(&l.backup_dir_for(&main)));
    press_label(&mut h, "Custom");
    h.run_steps(2);
    set_n(&mut h, "5");
    apply(&mut h);
    assert!(!shown(&h, "Keep only the last 5 backups?"));
    assert_eq!(newest_run(&h), ["Could not read the backups: MemFs: stat blocked; the setting is not changed"]);
    assert!(saved_keep(&fs, &l).is_none(), "not saved");
    assert_eq!(app(&h).ctl.keep_for_test(), Some(Keep::Forever));
    assert_eq!(kept(&fs, &swaps), 8);
}

/// Backups… whose listing fails is a failed run that says so, never an empty list.
#[test]
fn a_failed_backup_listing_is_reported_not_empty() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    seed(&fs, &l, &main, FileKind::EntrySwaps, 3);
    let mut h = super::accounts_tests::phone_on("keep-backups-unreadable", fs.clone(), l.clone());
    fs.fail_reads_under(&norm(&l.backup_dir_for(&main)));
    super::accounts_tests::more(&mut h, "Test Main · Personal", "Backups\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    let lines = newest_run(&h);
    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert!(lines[0].starts_with("Could not read the backups"), "{lines:#?}");
    assert!(!shown(&h, "No backups found."), "not an empty list");
}

/// Bringing back a removed account that has more backups than N asks first, for that
/// account only. Cancel leaves it removed with every backup; "Delete old backups" brings
/// it back and deletes them. Under Forever it comes back at once.
#[test]
fn bring_back_asks_before_pruning_the_account() {
    let (fs, l) = accounts_fs();
    let alt = seed(&fs, &l, &alt_u0(), FileKind::EntrySwaps, 9);
    let main = seed(&fs, &l, &AccountId::fixture(Place::U0), FileKind::EntrySwaps, 9);
    osrs_sync::removed::set_removed(fs.as_ref(), &l, &alt_u0(), true).unwrap();
    put_keep(&fs, &l, "last 5");
    // The removed accounts are listed on Accounts.
    let mut h = super::accounts_tests::phone_on("keep-bring-back", fs.clone(), l.clone());
    let label = format!("{LONG} 6789 · Personal");
    press_label(&mut h, "Removed accounts (1)");
    h.run_steps(3);
    press_label(&mut h, &format!("Bring back {label}"));
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(shown(&h, &format!("Bring back {label}?")));
    assert!(shown(&h, "Keep backups is the last 5: bringing it back deletes these backups."));
    assert!(shown(&h, &format!("{label}: 4 backups, from {} and older", crate::test_support::backup_time("2026-11-04_10-00-00Z/entryswaps.dat"))));
    assert!(h.query_all_by_label_contains("Test Main · Personal: ").next().is_none(), "that account only");
    press_last(&mut h, "Cancel");
    wait_idle(&mut h);
    assert!(osrs_sync::removed::read(fs.as_ref(), &l).contains(&alt_u0()), "still removed");
    assert_eq!((kept(&fs, &alt), kept(&fs, &main)), (9, 9));
    press_label(&mut h, &format!("Bring back {label}"));
    wait_idle(&mut h);
    h.run_steps(2);
    press_last(&mut h, "Delete old backups");
    wait_idle(&mut h);
    assert!(!osrs_sync::removed::read(fs.as_ref(), &l).contains(&alt_u0()), "back");
    assert_eq!((kept(&fs, &alt), kept(&fs, &main)), (5, 9), "only its own");
    let lines = newest_run(&h);
    assert_eq!(lines[0], format!("{label} is back."));
    let day = |d: u32| crate::controller::when_stamp(osrs_sync::parse_backup_folder(&format!("2026-11-{d:02}_10-00-00Z")).unwrap().0, chrono::Utc::now(), &chrono::Local, false);
    assert!(lines[1].starts_with(&format!("{label}: deleted 4 old backups, {} … ", day(1))), "{lines:#?}");
    // Forever: back at once, nothing deleted.
    osrs_sync::removed::set_removed(fs.as_ref(), &l, &alt_u0(), true).unwrap();
    seed(&fs, &l, &alt_u0(), FileKind::Preferences2, 9);
    put_keep(&fs, &l, "forever");
    press_label(&mut h, "Refresh");
    wait_idle(&mut h);
    // The section is still unfolded.
    press_label(&mut h, &format!("Bring back {label}"));
    wait_idle(&mut h);
    assert!(!shown(&h, &format!("Bring back {label}?")));
    assert!(!osrs_sync::removed::read(fs.as_ref(), &l).contains(&alt_u0()));
    assert_eq!(newest_run(&h), [format!("{label} is back.")]);
}

/// A remove's Undo that asks first and is cancelled leaves nothing behind: a later plain
/// "Bring back" of the same account restores it without opening its old session.
#[test]
fn cancelled_undo_of_a_remove_does_not_reopen_later() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    seed(&fs, &l, &main, FileKind::EntrySwaps, 9);
    put_keep(&fs, &l, "last 5");
    let mut h = super::accounts_tests::phone_on("keep-undo-remove-cancel", fs.clone(), l.clone());
    super::accounts_tests::open_game(&mut h, "Test Main · Personal");
    super::accounts_tests::more(&mut h, "Test Main · Personal", "Remove from list");
    wait_idle_still(&mut h);
    assert!(app(&h).ws.is_none(), "closed with the remove");
    press_last(&mut h, "Undo Removed Test Main · Personal from the list");
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(shown(&h, "Bring back Test Main · Personal?"), "the Undo asks first");
    press_last(&mut h, "Cancel");
    wait_idle(&mut h);
    assert!(osrs_sync::removed::read(fs.as_ref(), &l).contains(&main), "still removed");
    press_label(&mut h, "Removed accounts (1)");
    h.run_steps(3);
    press_label(&mut h, "Bring back Test Main · Personal");
    wait_idle(&mut h);
    h.run_steps(2);
    press_last(&mut h, "Delete old backups");
    for _ in 0..3 {
        wait_idle(&mut h);
    }
    assert!(!osrs_sync::removed::read(fs.as_ref(), &l).contains(&main), "back");
    assert!(app(&h).ws.is_none(), "Bring back opens nothing");
}

/// Custom's number takes digits only, typed or pasted, and at most 4 of them.
#[test]
fn custom_number_takes_digits_only() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("keep-digits", fs, l);
    bring_into_view(&mut h, "Apply");
    press_label(&mut h, "Custom");
    h.run_steps(2);
    let value = |h: &AppHarness| keep_field(h).unwrap().value().unwrap_or_default();
    set_n(&mut h, "1a2");
    assert_eq!(value(&h), "12", "typed: the letter is dropped");
    // A paste of no digits changes nothing.
    h.event(eframe::egui::Event::Paste("abc".into()));
    h.run_steps(2);
    assert_eq!(value(&h), "12");
    h.event(eframe::egui::Event::Paste("3x4".into()));
    h.run_steps(2);
    assert_eq!(value(&h), "1234", "a paste keeps its digits");
    h.event(eframe::egui::Event::Text("5".into()));
    h.run_steps(2);
    assert_eq!(value(&h), "1234", "at most 4 digits");
    set_n(&mut h, "987654");
    assert_eq!(value(&h), "9876");
    assert!(apply_enabled(&h));
}

/// A saved number longer than typing allows (10000) is shown as it is on the phone,
/// and nothing counts as changed: Apply stays off.
#[test]
fn a_saved_large_number_is_shown_as_it_is() {
    let (fs, l) = accounts_fs();
    put_keep(&fs, &l, "last 10000");
    let mut h = phone_on("keep-large", fs, l);
    let _fake = crate::text_input::fake::install(&h.ctx);
    h.run_steps(3);
    assert_eq!(app(&h).ctl.keep_for_test(), Some(Keep::Last(10000)));
    bring_into_view(&mut h, "Apply");
    assert!(selected(&h, "Custom"));
    assert!(shown(&h, "10000"), "not cut to 4 digits");
    assert!(!apply_enabled(&h), "nothing changed");
}

/// A stray tap outside the "Keep only the last 5 backups?" confirm keeps it open.
#[test]
fn backdrop_tap_keeps_the_retention_confirm() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    seed(&fs, &l, &main, FileKind::EntrySwaps, 8);
    put_keep(&fs, &l, "last 20");
    let mut h = phone_on("keep-backdrop", fs.clone(), l.clone());
    set_n(&mut h, "5");
    apply(&mut h);
    assert!(shown(&h, "Keep only the last 5 backups?"));
    super::accounts_tests::tap_backdrop(&mut h);
    assert!(shown(&h, "Keep only the last 5 backups?"), "still open");
    super::accounts_tests::back(&mut h);
    assert!(!shown(&h, "Keep only the last 5 backups?"), "Back cancels it");
    assert_eq!(saved_keep(&fs, &l).unwrap(), "last 20", "the old setting");
}
