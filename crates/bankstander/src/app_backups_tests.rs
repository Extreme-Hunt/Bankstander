//! Backups as snapshots: "Back up now" (in a card's ⋯ and at the top of the Backups
//! list) and a restore of only the ticked files of a set. Driven headless with
//! egui_kittest on an in-memory phone layout.

use super::accounts_tests::{accounts_fs, dismiss_failed_toasts, more, phone_on, press_last};
use super::*;
use eframe::egui::accesskit::Role;
use osrs_sync::BackupSet;

const MAIN: &str = "Test Main · Personal";

fn main_id() -> AccountId {
    AccountId::fixture(Place::U0)
}

/// The main account's game file `k`, as the in-memory folders name it.
fn game_file(l: &Layout, k: FileKind) -> String {
    main_id().base(l).unwrap().join(k.file_name()).to_string_lossy().replace('\\', "/")
}

/// The main account's backup sets, newest first.
fn sets(fs: &MemFs, l: &Layout) -> Vec<BackupSet> {
    osrs_sync::list_backups(fs, l, &main_id())
}

/// The main account's game files as they are: each kind it has, with its bytes.
fn game_now(fs: &MemFs, l: &Layout) -> Vec<(FileKind, Vec<u8>)> {
    FileKind::ALL.into_iter().filter_map(|k| fs.get(&game_file(l, k)).map(|d| (k, d))).collect()
}

/// A set's files: each kind with its bytes.
fn set_files(fs: &MemFs, s: &BackupSet) -> Vec<(FileKind, Vec<u8>)> {
    s.files.iter().map(|(k, p, _)| (*k, fs.get(&p.to_string_lossy().replace('\\', "/")).unwrap())).collect()
}

/// The Restore buttons of the open Backups list, newest first.
fn restore_rows(h: &AppHarness) -> Vec<String> {
    h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Restore from "))).filter_map(|n| n.accesskit_node().label()).collect()
}

/// The Backups list's own "Back up now", by its accessible name.
fn back_up_in_list() -> String {
    format!("Back up {MAIN} now")
}

/// Opens the main account's Backups list.
fn open_backups(h: &mut AppHarness) {
    more(h, MAIN, "Backups\u{2026}");
    wait_idle(h);
    h.run_steps(2);
}

/// "Already backed up (same as <when>)": the time of the set the report names, as every
/// time is shown ("17 Dec 21:40").
fn already(fs: &MemFs, l: &Layout) -> String {
    let at = sets(fs, l)[0].at;
    format!("Already backed up (same as {})", crate::controller::when_stamp(at, chrono::Utc::now(), &chrono::Local, false))
}

/// ⋯ "Back up now" backs up every game file the account has, straight from the game, as
/// one set; a second tap while nothing changed makes none and says which set already
/// holds them. Each says so in a toast, and the log line names the backups.
#[test]
fn back_up_now_in_the_more_menu_makes_a_snapshot_once() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bk-now-more", fs.clone(), l.clone());
    let game = game_now(&fs, &l);
    assert_eq!(game.len(), 3);
    more(&mut h, MAIN, "Back up now");
    wait_idle(&mut h);
    let s = sets(&fs, &l);
    assert_eq!(s.len(), 1, "one set");
    assert_eq!(set_files(&fs, &s[0]), game, "every game file, as the game has it");
    assert!(h.query_by_label("Backed up (3 files)").is_some(), "the toast");
    dismiss_failed_toasts(&mut h);
    app(&h).ctl.next_second_for_test();
    more(&mut h, MAIN, "Back up now");
    wait_idle(&mut h);
    assert_eq!(sets(&fs, &l).len(), 1, "nothing changed: no new set");
    assert!(h.query_by_label(&already(&fs, &l)).is_some(), "the toast says so");
    // An account without one of the files: only those it has.
    let alt = AccountId::fixture(Place::U10);
    let label = app(&h).ctl.accounts.label(&alt);
    dismiss_failed_toasts(&mut h);
    more(&mut h, &label, "Back up now");
    wait_idle(&mut h);
    let alt_sets = osrs_sync::list_backups(&*fs, &l, &alt);
    assert_eq!(alt_sets.len(), 1);
    assert_eq!(alt_sets[0].files.len(), 2, "no entryswapsalt.dat: left out");
    assert!(h.query_by_label("Backed up (2 files)").is_some(), "the toast");
}

/// Each row says when ("17 Dec 12:58") and what made the set, each of its files that the
/// game has now, byte for byte, says "same as now", and its "Restore…" (named for the
/// time) asks to restore it. A set made before the record says only its time.
#[test]
fn backups_rows_show_origin_and_same_as_now() {
    let (fs, l) = accounts_fs();
    // An older set without the record, of other bytes.
    let dir = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
    let older: &[u8] = b"1\nOlder,Withdraw-1\n";
    fs.put(&format!("{dir}/2026-12-01_12-00-00Z/entryswaps.dat"), older);
    let mut h = phone_on("bk-rows-origin", fs.clone(), l.clone());
    more(&mut h, MAIN, "Back up now");
    wait_idle(&mut h);
    dismiss_failed_toasts(&mut h);
    open_backups(&mut h);
    let s = sets(&fs, &l);
    let time = crate::controller::when_stamp(s[0].at, chrono::Utc::now(), &chrono::Local, false);
    assert!(h.query_by_label(&format!("{time} · Back up now")).is_some(), "row 1 says what made it");
    for (k, _, size) in &s[0].files {
        let line = format!("{} ({}) · same as now", k.file_name(), crate::controller::size_text(*size));
        assert!(h.query_by_label(&line).is_some(), "{line}");
    }
    let old = crate::test_support::backup_time("2026-12-01_12-00-00Z/entryswaps.dat");
    assert!(h.query_by_label(&old).is_some(), "an older set: only its time");
    let older_file = format!("entryswaps.dat ({})", crate::controller::size_text(older.len() as u64));
    assert!(h.query_by_label(&older_file).is_some(), "other bytes: not the same as now");
    assert_eq!(restore_rows(&h), [format!("Restore from {time}…"), format!("Restore from {old}…")]);
    assert!(h.query_by_role_and_label(Role::Button, "Restore…").is_none(), "named for its time");
    press_label(&mut h, &format!("Restore from {time}…"));
    h.run_steps(3);
    assert!(h.query_by_label(&format!("Restore {MAIN}'s files from {time} to the game?")).is_some(), "the restore dialog");
}

/// The Backups list has "Back up now" at its top. The list stays open: while the job runs
/// the button is off with "Backing up…" beside it; then the list shows the new set at its
/// top and says "Backed up (3 files)" under the button, with no toast. An error is said
/// there too.
#[test]
fn back_up_now_at_the_top_of_the_backups_list() {
    let (fs, l) = accounts_fs();
    // An older backup, so the card offers Backups.
    let dir = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
    fs.put(&format!("{dir}/2026-12-01_12-00-00Z/entryswaps.dat"), &fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap());
    let mut h = phone_on("bk-now-list", fs.clone(), l.clone());
    open_backups(&mut h);
    assert_eq!(restore_rows(&h).len(), 1);
    assert!(!h.get_by_role_and_label(Role::Button, &back_up_in_list()).accesskit_node().is_disabled());
    press_label(&mut h, &back_up_in_list());
    wait_idle(&mut h);
    assert_eq!(sets(&fs, &l).len(), 2);
    assert!(h.query_by_label(&format!("Backups of {MAIN}")).is_some(), "the list stayed open");
    assert_eq!(restore_rows(&h).len(), 2, "refreshed in place, the new set at the top");
    assert!(h.query_by_label("Backed up (3 files)").is_some(), "said under the button");
    // A list asks nothing to cancel: it closes with Close (R3-UI-3).
    assert!(h.query_by_role_and_label(Role::Button, "Cancel").is_none());
    press_last(&mut h, "Close");
    h.run_steps(2);
    assert!(h.query_by_label("Backed up (3 files)").is_none(), "no toast as well");
    // Refused while the game runs: said in the list, in the danger colour's line.
    open_backups(&mut h);
    fs.set_running(true);
    press_label(&mut h, &back_up_in_list());
    wait_idle(&mut h);
    assert!(h.query_by_label("Not backed up: the game is running").is_some(), "said in the list");
    assert_eq!(sets(&fs, &l).len(), 2);
    // Nothing changed since: no set, and the list says which one holds the files.
    fs.set_running(false);
    app(&h).ctl.next_second_for_test();
    press_label(&mut h, &back_up_in_list());
    wait_idle(&mut h);
    assert_eq!(sets(&fs, &l).len(), 2);
    assert!(h.query_by_label(&already(&fs, &l)).is_some(), "said in the list");
}

/// I1: under "The last N", a Back up now that deletes older backups says how many, in
/// its toast and in the list's note.
#[test]
fn back_up_now_says_how_many_old_backups_it_deleted() {
    let (fs, l) = accounts_fs();
    let dir = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
    for d in 1..=6 {
        fs.put(&format!("{dir}/2026-11-{d:02}_12-00-00Z/entryswaps.dat"), format!("1\nold {d}\n").as_bytes());
    }
    osrs_sync::settings::update(&*fs, &l, |d| d.set(osrs_sync::retention::KEY, &["last 5".to_string()])).unwrap();
    let mut h = phone_on("bk-now-pruned", fs.clone(), l.clone());
    more(&mut h, MAIN, "Back up now");
    wait_idle(&mut h);
    assert!(h.query_by_label("Backed up (3 files); 2 older backups removed").is_some(), "the toast");
    assert_eq!(sets(&fs, &l).len(), 5);
    dismiss_failed_toasts(&mut h);
    fs.put(&game_file(&l, FileKind::EntrySwaps), b"1\nplayed\n");
    app(&h).ctl.next_second_for_test();
    open_backups(&mut h);
    press_button(&mut h, &back_up_in_list());
    wait_idle(&mut h);
    assert!(h.query_by_label("Backed up (3 files); 1 older backup removed").is_some(), "the note");
}

/// R3-UI-7: Back up now from the list, refused because the game runs, offers Force close
/// under its note (as the toast does): it asks first, then stops the game.
#[test]
fn back_up_now_in_the_list_offers_force_close() {
    let (fs, l) = accounts_fs();
    let dir = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
    fs.put(&format!("{dir}/2026-12-01_12-00-00Z/entryswaps.dat"), b"1\nx\n");
    let mut h = phone_on("bk-now-list-force", fs.clone(), l.clone());
    open_backups(&mut h);
    let force = |h: &AppHarness| h.query_by_role_and_label(Role::Button, crate::controller::FORCE_CLOSE).is_some();
    assert!(!force(&h), "nothing refused yet");
    fs.set_running(true);
    press_label(&mut h, &back_up_in_list());
    wait_idle(&mut h);
    assert!(h.query_by_label("Not backed up: the game is running").is_some());
    assert!(force(&h), "under the note");
    press_label(&mut h, crate::controller::FORCE_CLOSE);
    h.run_steps(2);
    assert!(h.query_by_label("Force close Old School RuneScape?").is_some(), "asks first");
    assert_eq!(fs.stops(), 0);
    press_last(&mut h, "Force close");
    wait_idle(&mut h);
    assert_eq!(fs.stops(), 1);
    assert!(h.query_by_label(&format!("Backups of {MAIN}")).is_some(), "the list stays open");
    assert!(!force(&h), "the note and its button are done");
}

/// R3-UI-9: a list with no backups says so, and has no Restore…; a set brings its row
/// and its Restore…, and the "no backups" line goes. No hint to tap a time: each row has
/// its own button.
#[test]
fn an_empty_backups_list_has_no_restore() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bk-empty", fs.clone(), l.clone());
    h.state_mut().as_mut().unwrap().ctl.ask_backups(main_id());
    wait_idle(&mut h);
    h.run_steps(2);
    assert!(h.query_by_label(&format!("Backups of {MAIN}")).is_some());
    assert!(h.query_by_label("No backups found.").is_some());
    assert!(restore_rows(&h).is_empty());
    press_label(&mut h, &back_up_in_list());
    wait_idle(&mut h);
    assert_eq!(restore_rows(&h).len(), 1, "with a set");
    assert!(h.query_by_label("No backups found.").is_none());
    assert!(h.query_by_label_contains("Tap a time").is_none(), "no hint");
}

/// While the list's Back up now runs, the button is off and "Backing up…" shows beside it
/// (held by a gate on the job).
#[test]
fn back_up_now_in_the_list_shows_it_is_running() {
    let (fs, l) = accounts_fs();
    let dir = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
    fs.put(&format!("{dir}/2026-12-01_12-00-00Z/entryswaps.dat"), b"1\nx\n");
    let mut h = phone_on("bk-now-list-running", fs.clone(), l.clone());
    open_backups(&mut h);
    let held = h.state_mut().as_mut().unwrap().ctl.hold_list_backup_for_test(main_id());
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("Backing up…").count(), 2, "beside the button, as in the job strip");
    assert!(h.get_by_role_and_label(Role::Button, &back_up_in_list()).accesskit_node().is_disabled());
    drop(held);
    wait_idle(&mut h);
}

/// While the game runs Back up now writes nothing, and says why as other actions do.
#[test]
fn back_up_now_is_refused_while_the_game_runs() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bk-now-running", fs.clone(), l.clone());
    fs.set_running(true);
    more(&mut h, MAIN, "Back up now");
    wait_idle(&mut h);
    assert!(sets(&fs, &l).is_empty(), "nothing backed up");
    assert!(h.query_by_label("Not backed up: the game is running").is_some(), "the toast");
    assert!(h.query_by_role_and_label(Role::Button, crate::controller::FORCE_CLOSE).is_some());
}

/// Tapping a time shows the set's files, every one ticked, and Restore; only the ticked
/// ones go back into the game, after a snapshot of all the game's files.
#[test]
fn restore_puts_back_only_the_ticked_files() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bk-restore-ticks", fs.clone(), l.clone());
    let before = game_now(&fs, &l);
    more(&mut h, MAIN, "Back up now");
    wait_idle(&mut h);
    dismiss_failed_toasts(&mut h);
    app(&h).ctl.next_second_for_test();
    // The game changes both swap files since.
    let (swaps, alt) = (game_file(&l, FileKind::EntrySwaps), game_file(&l, FileKind::EntrySwapsAlt));
    fs.put(&swaps, b"1\nChanged,Withdraw-1\n");
    fs.put(&alt, b"1\nChangedAlt,Withdraw-1\n");
    let changed = game_now(&fs, &l);
    open_backups(&mut h);
    let rows = restore_rows(&h);
    press_label(&mut h, &rows[0]);
    h.run_steps(3);
    let set = &sets(&fs, &l)[0];
    let ticks: Vec<String> = set.files.iter().map(|(k, _, n)| format!("{} ({})", k.file_name(), crate::controller::size_text(*n))).collect();
    for t in &ticks {
        let n = h.get_by_role_and_label(Role::CheckBox, t);
        assert_eq!(n.accesskit_node().toggled(), Some(eframe::egui::accesskit::Toggled::True), "{t}: ticked at first");
    }
    // Untick entryswaps.dat: only entryswapsalt.dat and preferences2.dat go back.
    let swaps_tick = ticks.iter().find(|t| t.starts_with("entryswaps.dat")).unwrap().clone();
    press_label(&mut h, &swaps_tick);
    h.run_steps(2);
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(fs.get(&swaps).unwrap(), b"1\nChanged,Withdraw-1\n", "not ticked: left as the game has it");
    let was = |k: FileKind| before.iter().find(|f| f.0 == k).unwrap().1.clone();
    assert_eq!(fs.get(&alt).unwrap(), was(FileKind::EntrySwapsAlt), "ticked: restored");
    assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), was(FileKind::Preferences2));
    let s = sets(&fs, &l);
    assert_eq!(s.len(), 2, "the restore's own snapshot");
    assert_eq!(set_files(&fs, &s[0]), changed, "every game file as it was before the restore");
    assert!(h.query_by_label_contains(&format!("Restored {MAIN} from ")).is_some(), "the toast");
}

/// A backup set is one folder, `osrs_backups/<key>/<YYYY-MM-DD_HH-MM-SSZ>[_N]/`, of the
/// game's own file names: the list has a row per folder (a same-second `_2` its own),
/// and nothing else there is a row: an old flat backup file, a set's leftover temporary
/// folder, a folder of another name. A restore from a folder puts its files back after a
/// snapshot that is itself one new folder.
#[test]
fn the_list_and_a_restore_work_by_set_folder() {
    let (fs, l) = accounts_fs();
    let dir = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
    let game = game_now(&fs, &l);
    for (k, bytes) in &game {
        fs.put(&format!("{dir}/2026-12-05_10-00-00Z/{}", k.file_name()), bytes);
    }
    fs.put(&format!("{dir}/2026-12-05_10-00-00Z_2/entryswaps.dat"), b"1\nSecond,Withdraw-1\n");
    // Not sets: never listed, restored, pruned or moved.
    let others = [
        format!("{dir}/entryswaps_20261206_100000Z.dat"),
        format!("{dir}/.2026-12-07_10-00-00Z.osrs-tmp/entryswaps.dat"),
        format!("{dir}/2026-12-08 10-00-00Z/entryswaps.dat"),
        format!("{dir}/notes/entryswaps.dat"),
    ];
    for p in &others {
        fs.put(p, b"1\nNot a set,Withdraw-1\n");
    }
    let mut h = phone_on("bk-by-folder", fs.clone(), l.clone());
    let t = crate::test_support::backup_time("2026-12-05_10-00-00Z/entryswaps.dat");
    assert_eq!(app(&h).ctl.accounts.last_backup.get(&main_id()).map(|at| crate::controller::when_stamp(*at, chrono::Utc::now(), &chrono::Local, false)), Some(t.clone()), "the card's Last backup");
    open_backups(&mut h);
    let rows = restore_rows(&h);
    // One second: the seconds show, and the `_2` set says so.
    let t = crate::controller::when_stamp(osrs_sync::parse_backup_folder("2026-12-05_10-00-00Z").unwrap().0, chrono::Utc::now(), &chrono::Local, true);
    assert_eq!(rows, [format!("Restore from {t} (2)…"), format!("Restore from {t}…")], "the `_2` set, then the first");
    // The game changes; the first set (all three files) goes back.
    let swaps = game_file(&l, FileKind::EntrySwaps);
    fs.put(&swaps, b"1\nChanged,Withdraw-1\n");
    let changed = game_now(&fs, &l);
    press_label(&mut h, &rows[1]);
    h.run_steps(3);
    for (k, bytes) in &game {
        let tick = format!("{} ({})", k.file_name(), crate::controller::size_text(bytes.len() as u64));
        assert!(h.query_by_role_and_label(Role::CheckBox, &tick).is_some(), "{k:?} ticked in the dialog");
    }
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(game_now(&fs, &l), game, "the folder's files are back in the game");
    let s = sets(&fs, &l);
    assert_eq!(s.len(), 3, "the restore's snapshot is one more folder");
    assert_eq!(set_files(&fs, &s[0]), changed, "of every game file as it was");
    let folder = s[0].dir.file_name().unwrap().to_string_lossy().into_owned();
    assert!(osrs_sync::parse_backup_folder(&folder).is_some(), "{folder}");
    for (k, p, _) in &s[0].files {
        assert_eq!(p, &s[0].dir.join(k.file_name()), "the game's own file name");
    }
    for p in &others {
        assert_eq!(fs.get(p).as_deref(), Some(&b"1\nNot a set,Withdraw-1\n"[..]), "{p}: left alone");
    }
    assert!(!fs.paths().iter().any(|p| p.starts_with(&dir) && p.contains(".osrs-tmp") && !others.contains(p)), "no temporary folder of its own left");
}

/// Restoring some files of the oldest set kept leaves the set whole: its unticked files
/// survive the prune that follows (with Keep backups at 5, the restore's own snapshot
/// would push that set out).
#[test]
fn a_partial_restore_keeps_the_whole_set() {
    let (fs, l) = accounts_fs();
    let dir = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
    fs.put(&format!("{}/settings.txt", l.sync_dir.to_string_lossy().replace('\\', "/")), b"keep_backups=last 5\n");
    let game = game_now(&fs, &l);
    for d in 1..=5 {
        for (k, bytes) in &game {
            fs.put(&format!("{dir}/2026-12-0{d}_12-00-00Z/{}", k.file_name()), bytes);
        }
    }
    let oldest = sets(&fs, &l).pop().unwrap();
    // The game changed since, so the restore makes a snapshot of its own.
    fs.put(&game_file(&l, FileKind::EntrySwaps), b"1\nChanged,Withdraw-1\n");
    fs.put(&game_file(&l, FileKind::EntrySwapsAlt), b"1\nChangedAlt,Withdraw-1\n");
    let mut h = phone_on("bk-restore-keeps-set", fs.clone(), l.clone());
    open_backups(&mut h);
    let last = restore_rows(&h).pop().unwrap();
    press_label(&mut h, &last);
    h.run_steps(3);
    let swaps_tick = h.query_all_by_role(Role::CheckBox).filter_map(|n| n.accesskit_node().label()).find(|t| t.starts_with("entryswaps.dat")).unwrap();
    press_label(&mut h, &swaps_tick);
    h.run_steps(2);
    press_last(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(sets(&fs, &l).len(), 6, "the restore's own snapshot, and the set restored from");
    for (k, p, _) in &oldest.files {
        assert!(fs.get(&p.to_string_lossy().replace('\\', "/")).is_some(), "{k:?} of the set restored from is kept");
    }
}

/// With nothing ticked Restore is off; an older set of fewer files shows just those.
#[test]
fn restore_needs_a_tick_and_shows_only_the_sets_files() {
    let (fs, l) = accounts_fs();
    let dir = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
    let swaps = fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap();
    fs.put(&format!("{dir}/2026-12-01_12-00-00Z/entryswaps.dat"), &swaps);
    let mut h = phone_on("bk-restore-one", fs.clone(), l.clone());
    open_backups(&mut h);
    let first = restore_rows(&h).remove(0);
    press_label(&mut h, &first);
    h.run_steps(3);
    let tick = format!("entryswaps.dat ({})", crate::controller::size_text(swaps.len() as u64));
    assert!(h.query_by_role_and_label(Role::CheckBox, &tick).is_some());
    assert_eq!(h.query_all_by_role(Role::CheckBox).count(), 1, "only the file the set has");
    let restore = || "Restore";
    assert!(!h.query_all_by_role_and_label(Role::Button, restore()).last().unwrap().accesskit_node().is_disabled());
    press_label(&mut h, &tick);
    h.run_steps(2);
    assert!(h.query_all_by_role_and_label(Role::Button, restore()).last().unwrap().accesskit_node().is_disabled(), "nothing ticked");
}

/// While a job runs, the list's Back up now and the restore dialog's Restore are off.
#[test]
fn back_up_and_restore_are_off_while_busy() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("bk-busy", fs.clone(), l.clone());
    more(&mut h, MAIN, "Back up now");
    wait_idle(&mut h);
    dismiss_failed_toasts(&mut h);
    open_backups(&mut h);
    let held = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Button, &back_up_in_list()).accesskit_node().is_disabled(), "list: off while busy");
    drop(held);
    wait_idle(&mut h);
    let first = restore_rows(&h).remove(0);
    press_label(&mut h, &first);
    h.run_steps(3);
    let held = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    h.run_steps(2);
    assert!(h.query_all_by_role_and_label(Role::Button, "Restore").last().unwrap().accesskit_node().is_disabled(), "restore: off while busy");
    drop(held);
    wait_idle(&mut h);
}

/// The restore dialog fits a 360 pt phone: every tick and button inside the screen, a
/// touch high.
#[test]
fn restore_dialog_fits_360() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let (fs, l) = accounts_fs();
    let mut h = harness("bk-restore-360", vec2(360.0, 800.0));
    {
        let a = h.state_mut().as_mut().unwrap();
        a.ctl.set_phone_for_test();
        a.ctl.use_fs_for_test(fs.clone(), l.clone());
        a.ctl.refresh_accounts();
    }
    wait_idle(&mut h);
    more(&mut h, MAIN, "Back up now");
    wait_idle(&mut h);
    dismiss_failed_toasts(&mut h);
    open_backups(&mut h);
    let b = points(&h, h.get_by_role_and_label(Role::Button, &back_up_in_list()).rect());
    assert!(b.left() >= 0.0 && b.right() <= 360.0, "Back up now inside: {b:?}");
    let first = restore_rows(&h).remove(0);
    press_label(&mut h, &first);
    h.run_steps(3);
    let mut nodes: Vec<(String, Rect)> = h.query_all_by_role(Role::CheckBox).map(|n| (n.accesskit_node().label().unwrap_or_default(), points(&h, n.rect()))).collect();
    for l in ["Restore", "Cancel"] {
        nodes.push((l.into(), points(&h, h.query_all_by_role_and_label(Role::Button, l).last().unwrap().rect())));
    }
    assert_eq!(nodes.len(), 5);
    for (l, r) in nodes {
        assert!(r.left() >= 0.0 && r.right() <= 360.0, "{l} inside the screen: {r:?}");
        assert!(r.top() >= 0.0 && r.bottom() <= 800.0, "{l} inside the screen: {r:?}");
        assert!(r.height() >= crate::ui::theme::TOUCH - 0.5, "{l} touch height: {r:?}");
    }
}

/// Review PNGs of the Backups list (with Back up now at its top) and a restore's ticks
/// (`.superpowers/shots/snapshots/`, git-ignored): the phone (412x915 at x2.625) and a
/// 1920x1080 desktop.
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn snapshots_screenshots() {
    let dir = crate::test_support::review_png_dir("snapshots");
    for (name, size, ppp) in [("412x915", (412.0, 915.0), 2.625), ("1920x1080", (1920.0, 1080.0), 1.0)] {
        let _phone = (size.0 < 600.0).then(crate::ui::widgets::phone_touch_for_test);
        let mut h = super::layout_tests::shot_at(&format!("snapshots-{name}"), size, ppp);
        let (fs, l) = accounts_fs();
        {
            let a = h.state_mut().as_mut().unwrap();
            a.ws = None;
            a.session_changed();
            a.ctl.use_fs_for_test(fs.clone(), l.clone());
            a.ctl.refresh_accounts();
        }
        wait_idle(&mut h);
        // An older set of one file, then two snapshots.
        let dir_b = l.backup_dir_for(&main_id()).to_string_lossy().replace('\\', "/");
        fs.put(&format!("{dir_b}/2026-12-01_12-00-00Z/entryswaps.dat"), &fs.get(&game_file(&l, FileKind::EntrySwaps)).unwrap());
        for _ in 0..2 {
            h.state_mut().as_mut().unwrap().ctl.back_up_now(main_id(), false);
            wait_idle(&mut h);
            app(&h).ctl.next_second_for_test();
            fs.put(&game_file(&l, FileKind::EntrySwaps), b"1\nChanged,Withdraw-1\n");
        }
        dismiss_failed_toasts(&mut h);
        h.run_steps(60);
        open_backups(&mut h);
        let shot = |h: &mut AppHarness, what: &str| {
            h.remove_cursor();
            h.run_steps(3);
            let path = dir.join(format!("{what}-{name}.png"));
            h.render().expect("wgpu render").save(&path).unwrap();
            eprintln!("wrote {}", path.display());
        };
        shot(&mut h, "backups-list");
        let held = h.state_mut().as_mut().unwrap().ctl.hold_list_backup_for_test(main_id());
        shot(&mut h, "backups-list-running");
        drop(held);
        wait_idle(&mut h);
        app(&h).ctl.next_second_for_test();
        press_label(&mut h, &back_up_in_list());
        wait_idle(&mut h);
        shot(&mut h, "backups-list-backed-up");
        let first = restore_rows(&h).remove(0);
        press_label(&mut h, &first);
        h.run_steps(3);
        shot(&mut h, "restore-ticks");
        let tick = h.query_all_by_role(Role::CheckBox).next().and_then(|n| n.accesskit_node().label()).unwrap();
        press_label(&mut h, &tick);
        h.run_steps(2);
        shot(&mut h, "restore-one-unticked");
    }
}
