//! What the user's file operations cost on the phone, counted: every `Fs` call a job
//! makes is one root command there, and every job one root shell (one `su`). Pinned so a
//! change that adds round trips shows. The setup is the phone's: four accounts (two per
//! profile), copies in `current/`, old backups pruned to the last 10; and one with 250
//! backup sets of each account, to show the cost does not grow with them.

use super::*;
use osrs_sync::{retention, Counting};
use std::collections::BTreeMap;

const MAIN: &str = "Test Main · Personal";

/// The four accounts' game files, their copies and sync records (as a copy leaves them),
/// 12 older backups of each of their files, pruned to "the last 10". Counted.
fn perf_fs() -> (Arc<Counting<MemFs>>, Layout) {
    let (fs, l) = perf_fs_with(12);
    let rep = retention::apply(&fs.inner, &l, retention::Keep::Last(10), &[]).unwrap();
    assert_eq!(rep.op_failures(), 0, "{rep:?}");
    (fs, l)
}

/// As [`perf_fs`], with `sets` older backup sets of each account (one a day from 1 January
/// 2025, never pruned: Keep backups is "Forever", the default). Counted.
fn perf_fs_with(sets: u32) -> (Arc<Counting<MemFs>>, Layout) {
    let fs = MemFs::new();
    let l = Layout::android_default();
    for (a, name) in four() {
        fs.put(&game_file(&l, &a, FileKind::Preferences2), &prefs_named(name));
        fs.put(&game_file(&l, &a, FileKind::EntrySwaps), SWAPS);
    }
    fs.put(&game_file(&l, &AccountId::fixture(Place::U0), FileKind::EntrySwapsAlt), SWAPS_ALT);
    let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(9, 0, 0).unwrap().and_utc();
    crate::test_support::pull_every(&fs, &l, at);
    let first = chrono::NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
    assert!(first + chrono::Days::new(u64::from(sets)) < at.date_naive(), "all older than the pull's");
    for (a, _) in four() {
        for n in 0..sets {
            let day = (first + chrono::Days::new(u64::from(n))).format("%Y-%m-%d");
            for k in FileKind::ALL {
                fs.put(&backup_file(&l, &a, &format!("{day}_09-00-00Z/{}", k.file_name())), format!("old {n}").as_bytes());
            }
        }
    }
    (Arc::new(Counting::new(fs)), l)
}

/// The phone's Accounts screen on `fs`, after its first account read.
fn phone_counted(tag: &str, fs: Arc<Counting<MemFs>>, l: Layout) -> AppHarness {
    let mut h = harness(tag, vec2(412.0, 915.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_shared_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    h
}

/// What `f` cost, until every job it started is done: jobs (root shells), root commands
/// (all `Fs` calls), and those by kind.
struct Cost {
    jobs: usize,
    cmds: usize,
    writes: usize,
    by: BTreeMap<&'static str, usize>,
}

impl std::fmt::Display for Cost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "jobs={} cmds={} writes={} {:?}", self.jobs, self.cmds, self.writes, self.by)
    }
}

fn cost(h: &mut AppHarness, c: &Counting<MemFs>, f: impl FnOnce(&mut AppHarness)) -> Cost {
    wait_idle(h);
    // A settings change made before (the account opened last) is written by its own
    // thread a moment later: written now, so it is not counted as `f`'s.
    app(h).ctl.flush_settings();
    let jobs = app(h).ctl.jobs_made_for_test();
    c.reset();
    f(h);
    wait_idle(h);
    let by = c.calls();
    Cost { jobs: app(h).ctl.jobs_made_for_test() - jobs, cmds: c.total(), writes: c.of("write"), by }
}

/// The Refresh button (and the start): one job, its commands.
#[test]
fn refresh_cost() {
    let (fs, l) = perf_fs();
    let mut h = phone_counted("perf-refresh", fs.clone(), l);
    let got = cost(&mut h, &fs, |h| {
        h.state_mut().as_mut().unwrap().ctl.refresh_accounts();
    });
    eprintln!("PERF refresh: {got}");
    assert_eq!(got.jobs, 1, "{got}");
    assert_eq!(got.cmds, REFRESH_CMDS, "{got}");
}

/// Save of one edited file: the disk check, the save and the status it changed.
#[test]
fn save_cost() {
    let (fs, l) = perf_fs();
    let mut h = phone_counted("perf-save", fs.clone(), l);
    open_game(&mut h, "Test Main · Personal");
    let got = cost(&mut h, &fs, |h| {
        let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
        crate::test_support::edit_swaps(s, false, |f| {
            f.lines.remove(0);
        });
        show(h, Screen::Swaps);
        press_button(h, "Save");
    });
    eprintln!("PERF save, 1 file: {got}");
    assert_eq!(app(&h).ws.as_ref().unwrap().session.changes(), 0, "saved");
    assert_eq!(got.jobs, SAVE_JOBS, "{got}");
    assert_eq!(got.cmds, SAVE_CMDS, "{got}");
}

/// Copy settings from an account whose game files changed since its last copy to one
/// other account, from the Copy dialog's Next to the finished copy.
#[test]
fn copy_cost() {
    let (fs, l) = perf_fs();
    let main = AccountId::fixture(Place::U0);
    fs.inner.put(&game_file(&l, &main, FileKind::EntrySwaps), SWAPS_ALT);
    let mut h = phone_counted("perf-copy", fs.clone(), l.clone());
    let got = cost(&mut h, &fs, |h| copy_to(h, "Test Main · Personal", &["Test Alt · Work"]));
    eprintln!("PERF copy A to 1: {got}");
    // (Keep backups: the last 10 may add "; N older backups removed".)
    assert!(h.query_by_label_contains("Copied to 1 account").is_some(), "the toast");
    // What the copy changed is shown as an account read would show it.
    let alt = AccountId::fixture(Place::U10);
    let acc = &app(&h).ctl.accounts;
    let newest = |a: &AccountId| osrs_sync::list_backups(&fs.inner, &l, a).first().map(|s| s.at);
    for a in [&main, &alt] {
        assert_eq!(acc.last_backup.get(a).copied(), newest(a), "{a:?}");
        assert!(acc.backups.contains(a) && acc.copies.contains(a), "{a:?}");
    }
    let row = acc.status.iter().find(|r| r.account == alt && r.kind == FileKind::EntrySwaps).unwrap();
    assert_eq!(row.info.as_ref().unwrap().as_ref().unwrap().size, SWAPS_ALT.len() as u64, "the target's new file");
    assert_eq!(got.jobs, COPY_JOBS, "{got}");
    assert_eq!(got.cmds, COPY_CMDS, "{got}");
}

/// ⋯ "Back up now" on a card: one job; every game file read once, one set written.
#[test]
fn back_up_now_cost() {
    let (fs, l) = perf_fs();
    let mut h = phone_counted("perf-back-up", fs.clone(), l);
    let got = cost(&mut h, &fs, |h| more(h, MAIN, "Back up now"));
    eprintln!("PERF back up now: {got}");
    assert!(h.query_by_label_contains("Backed up (3 files)").is_some(), "the toast");
    assert_eq!(got.jobs, BACKUP_JOBS, "{got}");
    assert_eq!(got.cmds, BACKUP_CMDS, "{got}");
}

/// Restore of the newest set, all its files ticked, from the Restore button: the
/// snapshot of the game's files first, then the files put back.
#[test]
fn restore_cost() {
    let (fs, l) = perf_fs();
    let main = AccountId::fixture(Place::U0);
    let mut h = phone_counted("perf-restore", fs.clone(), l.clone());
    // A set of the game's files (the fixture's older ones are not game files), then the
    // game changes, so the restore has something to put back.
    more(&mut h, MAIN, "Back up now");
    wait_idle(&mut h);
    app(&h).ctl.next_second_for_test();
    fs.inner.put(&game_file(&l, &main, FileKind::EntrySwaps), SWAPS_ALT);
    more(&mut h, MAIN, "Backups\u{2026}");
    wait_idle(&mut h);
    h.run_steps(2);
    let newest = h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with("Restore from "))).filter_map(|n| n.accesskit_node().label()).next().unwrap();
    press_label(&mut h, &newest);
    h.run_steps(3);
    let got = cost(&mut h, &fs, |h| press_last(h, "Restore"));
    eprintln!("PERF restore, 3 files: {got}");
    assert!(h.query_by_label_contains(&format!("Restored {MAIN} from ")).is_some(), "the toast");
    assert_eq!(fs.inner.get(&game_file(&l, &main, FileKind::EntrySwaps)).unwrap(), SWAPS, "put back");
    assert_eq!(got.jobs, RESTORE_JOBS, "{got}");
    assert_eq!(got.cmds, RESTORE_CMDS, "{got}");
}

/// Opening the Backups list: one job, its listing and the game's files (read once, for
/// "same as now"). A backup file is read only when its size is the game file's, and only
/// in the newest 20 sets: when every set's files have the game files' sizes (the worst
/// case), 3 reads more per set compared, however many sets are kept.
#[test]
fn backups_list_cost() {
    let main = AccountId::fixture(Place::U0);
    let open = |sets: u32, same_size: bool| {
        let (fs, l) = perf_fs_with(sets);
        if same_size {
            // The sets' files are "old <n>" (the newest 20 of 250: "old 230" … "old 249"):
            // game files of that size, other bytes.
            for k in FileKind::ALL {
                fs.inner.put(&game_file(&l, &main, k), b"old xxx");
            }
        }
        let mut h = phone_counted(&format!("perf-list-{sets}-{same_size}"), fs.clone(), l);
        let got = cost(&mut h, &fs, |h| {
            more(h, MAIN, "Backups\u{2026}");
        });
        assert!(h.query_by_label(&format!("Backups of {MAIN}")).is_some(), "the list");
        got
    };
    let few = open(12, false);
    eprintln!("PERF backups list, 12 sets: {few}");
    assert_eq!((few.jobs, few.cmds), (1, LIST_CMDS), "{few}");
    let many = open(250, false);
    eprintln!("PERF backups list, 250 sets: {many}");
    assert_eq!((many.jobs, many.cmds, &many.by), (few.jobs, few.cmds, &few.by), "the same with 250 sets");
    let worst = open(250, true);
    eprintln!("PERF backups list, 250 sets, all the game files' sizes: {worst}");
    assert_eq!(worst.cmds, LIST_CMDS + 3 * 20, "{worst}");
}

/// What Refresh, Back up now and Save cost does not grow with the backups kept: with 250
/// sets of every account (Keep backups "Forever"), the same commands as with 12, and as
/// many writes.
#[test]
fn many_backups_cost_the_same() {
    let run = |sets: u32| {
        let (fs, l) = perf_fs_with(sets);
        let mut h = phone_counted(&format!("perf-many-{sets}"), fs.clone(), l);
        let refresh = cost(&mut h, &fs, |h| h.state_mut().as_mut().unwrap().ctl.refresh_accounts());
        let backup = cost(&mut h, &fs, |h| more(h, MAIN, "Back up now"));
        open_game(&mut h, MAIN);
        let save = cost(&mut h, &fs, |h| {
            let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
            crate::test_support::edit_swaps(s, false, |f| {
                f.lines.remove(0);
            });
            show(h, Screen::Swaps);
            press_button(h, "Save");
        });
        // None pruned: the old sets and the new ones.
        let kept = osrs_sync::list_backups(&fs.inner, &Layout::android_default(), &AccountId::fixture(Place::U0)).len();
        ([refresh, backup, save], kept - sets as usize)
    };
    let (few, new_few) = run(12);
    let (many, new_many) = run(250);
    assert_eq!(new_many, new_few, "nothing pruned");
    assert_eq!(new_few, 1, "Back up now's set (Save's snapshot holds the same bytes: none)");
    for ((what, f), m) in ["refresh", "back up now", "save"].iter().zip(&few).zip(&many) {
        eprintln!("PERF {what}, 250 backups: {m}");
        assert_eq!((m.jobs, m.cmds, m.writes, &m.by), (f.jobs, f.cmds, f.writes, &f.by), "{what}: 12 sets {f}, 250 sets {m}");
    }
}

// What each costs, exactly: a change either way shows, and the numbers here are updated
// with a line on why. Before the speed-ups (0a3ec8e): refresh 47 commands; save 3 jobs,
// 86 commands; copy 4 jobs, 175 commands. A game check empties the job's memory (nothing
// read before it may feed a backup), which costs a save 3 re-reads (26 before) and a copy
// 10 (70 before). A copy reads each game file it would write over for its version (one
// more read than the name check alone). A save checks the game before its disk check too
// (nothing is merged while it runs): one command more (29 before). Its snapshot backs up
// every game file of the account: two more reads for a save of one file (30 before).
// Before it brings the copy in line it reads the sync record, to back up a copy edited
// since its sync: one read more (32 before). Review round 3 pinned each exactly at what it
// cost then (the earlier ceilings, with slack: save 33, copy 81, refresh 18). A backup set
// is one folder (2026-12-18): the backups folder is listed with its set folders in one
// command (as one listing before), and a set costs two commands more, making its hidden
// temporary folder and renaming it to its name (what makes the set whole or absent); a
// prune of "the last 10" removes the folders it emptied, one command more (save 25,
// copy 63, back up now 17, restore 37 before).
const REFRESH_CMDS: usize = 17;
const SAVE_JOBS: usize = 1;
const SAVE_CMDS: usize = 28;
const COPY_JOBS: usize = 2;
const COPY_CMDS: usize = 66;
const BACKUP_JOBS: usize = 1;
const BACKUP_CMDS: usize = 20;
const RESTORE_JOBS: usize = 1;
const RESTORE_CMDS: usize = 40;
// The Backups list (2026-12-22): its listing (one command for the folder and its sets),
// then the game's three files, read once for "same as now" (a backup file is read only
// when its size is the game file's).
const LIST_CMDS: usize = 4;
