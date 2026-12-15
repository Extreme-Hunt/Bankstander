//! "Keep backups" on the Sync screen (backup retention, spec addendum 2026-12-09): the
//! setting, its minimum of 5, the confirm before a smaller N deletes backups, and the
//! pruning after a Pull. Driven headless with egui_kittest on an in-memory phone layout.

use super::accounts_tests::{accounts_fs, alt_u0, phone_on, press_last, LONG};
use super::bank_tests::retype;
use super::*;
use eframe::egui::accesskit::Role;
use osrs_sync::retention::Keep;
use std::sync::Arc;

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn setting_file(l: &Layout) -> String {
    format!("{}/backup-retention.txt", norm(&l.sync_dir))
}

/// `n` backups of `a`'s `kind` file, one a day from 1 November 2026, put in `fs`.
fn seed(fs: &MemFs, l: &Layout, a: &AccountId, kind: FileKind, n: u32) -> Vec<String> {
    let stem = kind.file_name().strip_suffix(".dat").unwrap();
    (1..=n)
        .map(|d| {
            let p = format!("{}/{stem}_202611{d:02}_100000.dat", norm(&l.backup_dir_for(a)));
            fs.put(&p, format!("{stem} {d}").as_bytes());
            p
        })
        .collect()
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

/// Types `n` as N (the field is shown once "The last N" is chosen).
fn set_n(h: &mut AppHarness, n: &str) {
    bring_into_view(h, "Apply");
    let field = points(h, h.get_by_role(Role::TextInput).rect()).center();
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
    app(h).sync.run_lines_for_test(0)
}

#[test]
fn keep_backups_is_forever_by_default_and_n_is_at_least_5() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("keep-min", fs.clone(), l.clone());
    assert_eq!(app(&h).sync.keep_for_test(), Some(Keep::Forever), "no file: Forever");
    bring_into_view(&mut h, "Apply");
    assert!(selected(&h, "Forever"));
    assert!(!apply_enabled(&h), "nothing changed");
    assert!(h.query_by_role(Role::TextInput).is_none(), "no N for Forever");
    press_label(&mut h, "The last N");
    h.run_steps(2);
    assert_eq!(h.get_by_role(Role::TextInput).value().as_deref(), Some("20"), "the default N");
    assert!(apply_enabled(&h));
    for low in ["4", "0", ""] {
        set_n(&mut h, low);
        assert!(shown(&h, "N is at least 5."), "{low:?}");
        assert!(!apply_enabled(&h), "{low:?}: can't be applied");
    }
    // Too big for a number: said so, not "at least 5".
    set_n(&mut h, "99999999999");
    assert!(shown(&h, "N is too large.") && !shown(&h, "N is at least 5."));
    assert!(!apply_enabled(&h));
    // Not a number: only its digits are kept.
    set_n(&mut h, "x7");
    assert_eq!(h.get_by_role(Role::TextInput).value().as_deref(), Some("7"));
    set_n(&mut h, "5");
    assert!(!shown(&h, "N is at least 5.") && apply_enabled(&h));
    // No backups to lose: saved at once, no confirm.
    apply(&mut h);
    assert!(!shown(&h, "Keep only the last 5 backups?"));
    assert_eq!(fs.get(&setting_file(&l)).unwrap(), b"last 5\n");
    assert_eq!(app(&h).sync.keep_for_test(), Some(Keep::Last(5)));
    assert_eq!(newest_run(&h), ["Keep backups: the last 5"]);
    assert!(selected(&h, "The last N") && !apply_enabled(&h));
    // Back to Forever: saved at once too.
    press_label(&mut h, "Forever");
    h.run_steps(2);
    apply(&mut h);
    assert_eq!(fs.get(&setting_file(&l)).unwrap(), b"forever\n");
    assert_eq!(newest_run(&h), ["Keep backups: Forever"]);
}

/// A setting file that says nothing valid (a hand edit to 3) is shown as Forever, and
/// the log says so.
#[test]
fn a_corrupt_setting_shows_as_forever() {
    crate::test_log::init();
    let (fs, l) = accounts_fs();
    fs.put(&setting_file(&l), b"last 3\n");
    let mut h = phone_on("keep-corrupt", fs.clone(), l.clone());
    assert_eq!(app(&h).sync.keep_for_test(), Some(Keep::Forever));
    bring_into_view(&mut h, "Apply");
    assert!(selected(&h, "Forever"));
    assert!(crate::test_log::lines().iter().any(|x| x == "backup-retention.txt doesn't say a valid setting; keeping every backup"));
    assert_eq!(fs.get(&setting_file(&l)).unwrap(), b"last 3\n", "left as it was");
}

/// Choosing a smaller N that would delete backups asks first: per account and file how
/// many, and from when. Cancel keeps the old setting and every backup; "Delete old
/// backups" saves it and deletes exactly those, and Results lists them.
#[test]
fn a_smaller_n_asks_first_and_cancel_keeps_everything() {
    let (fs, l) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let main_swaps = seed(&fs, &l, &main, FileKind::EntrySwaps, 8);
    let main_prefs = seed(&fs, &l, &main, FileKind::Preferences2, 6);
    let alt_swaps = seed(&fs, &l, &alt_u0(), FileKind::EntrySwaps, 5);
    fs.put(&setting_file(&l), b"last 20\n");
    let mut h = phone_on("keep-confirm", fs.clone(), l.clone());
    assert_eq!(app(&h).sync.keep_for_test(), Some(Keep::Last(20)));
    bring_into_view(&mut h, "Apply");
    assert!(selected(&h, "The last N"));
    assert_eq!(h.get_by_role(Role::TextInput).value().as_deref(), Some("20"));
    set_n(&mut h, "5");
    apply(&mut h);
    assert!(shown(&h, "Keep only the last 5 backups?"));
    // Each row with the newest backup it deletes (2026-12-10: "show the user they will
    // lose backups after that date", per account and file).
    assert!(shown(&h, "Backups that will be deleted:"));
    assert!(shown(&h, "Test Main · u0, entryswaps.dat: 3 files, from 2026-11-03 10:00:00 and older"));
    assert!(shown(&h, "Test Main · u0, preferences2.dat: 1 file, from 2026-11-01 10:00:00 and older"));
    assert!(h.query_all_by_label_contains(&format!("{LONG} 6789 · u0, ")).next().is_none(), "5 of 5: none of its");
    assert!(h.query_all_by_label_contains("and older will be deleted").next().is_none(), "no single date for all");
    assert!(h.query_by_role_and_label(Role::Button, "Delete old backups").is_some());
    let before = fs.paths();
    press_last(&mut h, "Cancel");
    wait_idle(&mut h);
    assert!(!shown(&h, "Keep only the last 5 backups?"));
    assert_eq!(fs.paths(), before, "nothing deleted");
    assert_eq!(fs.get(&setting_file(&l)).unwrap(), b"last 20\n", "the old setting");
    assert_eq!(app(&h).sync.keep_for_test(), Some(Keep::Last(20)));
    bring_into_view(&mut h, "Apply");
    assert_eq!(h.get_by_role(Role::TextInput).value().as_deref(), Some("20"), "shown as before");
    assert!(app(&h).sync.log_len_for_test() == 0 || !newest_run(&h).iter().any(|x| x.starts_with("Keep backups")));
    // Again, and confirm.
    set_n(&mut h, "5");
    apply(&mut h);
    press_last(&mut h, "Delete old backups");
    wait_idle(&mut h);
    assert_eq!(fs.get(&setting_file(&l)).unwrap(), b"last 5\n");
    assert_eq!(app(&h).sync.keep_for_test(), Some(Keep::Last(5)));
    assert_eq!((kept(&fs, &main_swaps), kept(&fs, &main_prefs), kept(&fs, &alt_swaps)), (5, 5, 5));
    assert!(fs.get(&main_swaps[2]).is_none() && fs.get(&main_swaps[3]).is_some(), "the oldest went");
    let lines = newest_run(&h);
    let day = |stem: &str, d: u32| osrs_sync::shown_time(osrs_sync::parse_backup_name(&format!("{stem}_202611{d:02}_100000.dat")).unwrap().1);
    assert_eq!(
        lines,
        [
            "Keep backups: the last 5",
            &format!("Test Main · u0: deleted 3 old backups of entryswaps.dat, {} … {}", day("entryswaps", 1), day("entryswaps", 3)),
            &format!("Test Main · u0: deleted 1 old backup of preferences2.dat, {} … {}", day("preferences2", 1), day("preferences2", 1)),
        ]
    );
}

/// A removed account's backups are neither counted by the confirm nor deleted.
#[test]
fn a_removed_accounts_backups_are_left_alone() {
    let (fs, l) = accounts_fs();
    let alt = seed(&fs, &l, &alt_u0(), FileKind::EntrySwaps, 9);
    osrs_sync::removed::set_removed(fs.as_ref(), &l, &alt_u0(), true).unwrap();
    let mut h = phone_on("keep-removed", fs.clone(), l.clone());
    press_label(&mut h, "The last N");
    h.run_steps(2);
    set_n(&mut h, "5");
    apply(&mut h);
    assert!(!shown(&h, "Keep only the last 5 backups?"), "nothing to delete: no confirm");
    assert_eq!(fs.get(&setting_file(&l)).unwrap(), b"last 5\n");
    assert_eq!(kept(&fs, &alt), 9);
}

/// After a Pull that backs up, the oldest backups beyond N go, and Results lists them.
#[test]
fn pull_prunes_to_the_setting() {
    let (fs, l): (Arc<MemFs>, Layout) = accounts_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_on("keep-pull", fs.clone(), l.clone());
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    let old = seed(&fs, &l, &main, FileKind::EntrySwaps, 6);
    fs.put(&setting_file(&l), b"last 5\n");
    // The game's file changed: the next Pull backs up the copy.
    let game = format!("{}/entryswaps.dat", norm(&main.base(&l).unwrap()));
    fs.put(&game, b"1\nWalk here,Use\n");
    press_label(&mut h, "Pull");
    wait_idle(&mut h);
    assert_eq!(kept(&fs, &old), 4, "two of the old ones went");
    assert!(fs.get(&old[0]).is_none() && fs.get(&old[1]).is_none());
    let lines = newest_run(&h);
    // The count and the dates, not the names (those are in the log).
    let time = |d: u32| osrs_sync::shown_time(osrs_sync::parse_backup_name(&format!("entryswaps_202611{d:02}_100000.dat")).unwrap().1);
    let want = format!("Test Main · u0: deleted 2 old backups of entryswaps.dat, {} … {}", time(1), time(2));
    assert!(lines.contains(&want), "{lines:#?}");
    assert!(shown(&h, &want));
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
    press_label(&mut h, "The last N");
    h.run_steps(2);
    set_n(&mut h, "5");
    apply(&mut h);
    assert!(!shown(&h, "Keep only the last 5 backups?"));
    assert_eq!(newest_run(&h), ["Could not read the backups: MemFs: stat blocked; the setting is not changed"]);
    assert!(fs.get(&setting_file(&l)).is_none(), "not saved");
    assert_eq!(app(&h).sync.keep_for_test(), Some(Keep::Forever));
    assert_eq!(kept(&fs, &swaps), 8);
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
    fs.put(&setting_file(&l), b"last 5\n");
    let mut h = phone_on("keep-bring-back", fs.clone(), l.clone());
    let label = format!("{LONG} 6789 · u0");
    press_label(&mut h, "Removed accounts (1)");
    h.run_steps(3);
    press_label(&mut h, &format!("Bring back {label}"));
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(shown(&h, &format!("Bring back {label}?")));
    assert!(shown(&h, "Keep backups is the last 5: bringing it back deletes these backups."));
    assert!(shown(&h, &format!("{label}, entryswaps.dat: 4 files, from 2026-11-04 10:00:00 and older")));
    assert!(h.query_all_by_label_contains("Test Main · u0, ").next().is_none(), "that account only");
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
    let day = |d: u32| osrs_sync::shown_time(osrs_sync::parse_backup_name(&format!("entryswaps_202611{d:02}_100000.dat")).unwrap().1);
    assert!(lines[1].starts_with(&format!("{label}: deleted 4 old backups of entryswaps.dat, {} … ", day(1))), "{lines:#?}");
    // Forever: back at once, nothing deleted.
    osrs_sync::removed::set_removed(fs.as_ref(), &l, &alt_u0(), true).unwrap();
    seed(&fs, &l, &alt_u0(), FileKind::Preferences2, 9);
    fs.put(&setting_file(&l), b"forever\n");
    press_label(&mut h, "Refresh");
    wait_idle(&mut h);
    // The section is still unfolded.
    press_label(&mut h, &format!("Bring back {label}"));
    wait_idle(&mut h);
    assert!(!shown(&h, &format!("Bring back {label}?")));
    assert!(!osrs_sync::removed::read(fs.as_ref(), &l).contains(&alt_u0()));
    assert_eq!(newest_run(&h), [format!("{label} is back.")]);
}

/// A setting that says nothing valid or can't be read is no "Forever" for bringing back
/// (the next run might read it and prune unasked): the account stays removed, before the
/// confirm and at it, and Results says why.
#[test]
fn bring_back_with_an_unreadable_setting_stays_removed() {
    let (fs, l) = accounts_fs();
    let alt = seed(&fs, &l, &alt_u0(), FileKind::EntrySwaps, 9);
    osrs_sync::removed::set_removed(fs.as_ref(), &l, &alt_u0(), true).unwrap();
    fs.put(&setting_file(&l), b"last 3\n");
    let mut h = phone_on("keep-bring-back-garbled", fs.clone(), l.clone());
    let label = format!("{LONG} 6789 · u0");
    press_label(&mut h, "Removed accounts (1)");
    h.run_steps(3);
    let still_removed = |fs: &MemFs| osrs_sync::removed::read(fs, &l).contains(&alt_u0());
    press_label(&mut h, &format!("Bring back {label}"));
    wait_idle(&mut h);
    assert!(!shown(&h, &format!("Bring back {label}?")));
    let garbled = format!("Could not read backup-retention.txt: it doesn't say forever or last N (N at least 5); {label} is still removed");
    assert_eq!(newest_run(&h), [garbled]);
    assert!(still_removed(&fs));
    // Unreadable.
    fs.put(&setting_file(&l), b"last 5\n");
    fs.fail_reads_under(&setting_file(&l));
    press_label(&mut h, &format!("Bring back {label}"));
    wait_idle(&mut h);
    assert_eq!(newest_run(&h), [format!("Could not read backup-retention.txt: MemFs: reads blocked; {label} is still removed")]);
    assert!(still_removed(&fs));
    assert_eq!(kept(&fs, &alt), 9);
}

/// The setting turning bad between the confirm and "Delete old backups" leaves the
/// account removed too.
#[test]
fn bring_back_confirmed_with_a_garbled_setting_stays_removed() {
    let (fs, l) = accounts_fs();
    let alt = seed(&fs, &l, &alt_u0(), FileKind::EntrySwaps, 9);
    osrs_sync::removed::set_removed(fs.as_ref(), &l, &alt_u0(), true).unwrap();
    fs.put(&setting_file(&l), b"last 5\n");
    let mut h = phone_on("keep-bring-back-garbled-confirm", fs.clone(), l.clone());
    let label = format!("{LONG} 6789 · u0");
    press_label(&mut h, "Removed accounts (1)");
    h.run_steps(3);
    press_label(&mut h, &format!("Bring back {label}"));
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(shown(&h, &format!("Bring back {label}?")));
    fs.put(&setting_file(&l), b"keep 20\n");
    press_last(&mut h, "Delete old backups");
    wait_idle(&mut h);
    let want = format!("Could not read backup-retention.txt: it doesn't say forever or last N (N at least 5); {label} is still removed");
    assert_eq!(newest_run(&h), [want]);
    assert!(osrs_sync::removed::read(fs.as_ref(), &l).contains(&alt_u0()), "still removed");
    assert_eq!(kept(&fs, &alt), 9);
}

/// A failed check of the removed account's backups never brings it back unasked (to be
/// pruned by the next run): it stays removed, and Results says why.
#[test]
fn bring_back_with_a_failed_check_stays_removed() {
    let (fs, l) = accounts_fs();
    let alt = seed(&fs, &l, &alt_u0(), FileKind::EntrySwaps, 9);
    osrs_sync::removed::set_removed(fs.as_ref(), &l, &alt_u0(), true).unwrap();
    fs.put(&setting_file(&l), b"last 5\n");
    let mut h = phone_on("keep-bring-back-flaky", fs.clone(), l.clone());
    let label = format!("{LONG} 6789 · u0");
    fs.fail_reads_under(&norm(&l.backup_dir_for(&alt_u0())));
    press_label(&mut h, "Removed accounts (1)");
    h.run_steps(3);
    press_label(&mut h, &format!("Bring back {label}"));
    wait_idle(&mut h);
    assert!(!shown(&h, &format!("Bring back {label}?")));
    assert_eq!(newest_run(&h), [format!("Could not read the backups: MemFs: listing blocked; {label} is still removed")]);
    assert!(osrs_sync::removed::read(fs.as_ref(), &l).contains(&alt_u0()), "still removed");
    assert_eq!(kept(&fs, &alt), 9);
}
