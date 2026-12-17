//! What the user's file operations cost on the phone, counted: every `Fs` call a job
//! makes is one root command there, and every job one root shell (one `su`). Pinned so a
//! change that adds round trips shows. The setup is the phone's: four accounts (two per
//! profile), copies in `current/`, old backups, "Keep backups: the last 10".

use super::*;
use osrs_sync::{retention, Counting};
use std::collections::BTreeMap;

/// The four accounts' game files, their copies and sync records (as a copy leaves them),
/// 12 older backups of each of their files, pruned to "the last 10". Counted.
fn perf_fs() -> (Arc<Counting<MemFs>>, Layout) {
    let fs = MemFs::new();
    let l = Layout::android_default();
    for (a, name) in four() {
        fs.put(&game_file(&l, &a, FileKind::Preferences2), &prefs_named(name));
        fs.put(&game_file(&l, &a, FileKind::EntrySwaps), SWAPS);
    }
    fs.put(&game_file(&l, &AccountId::fixture(Place::U0), FileKind::EntrySwapsAlt), SWAPS_ALT);
    let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(9, 0, 0).unwrap().and_utc();
    crate::test_support::pull_every(&fs, &l, at);
    for (a, _) in four() {
        for day in 1..=12 {
            for k in FileKind::ALL {
                let stem = k.file_name().trim_end_matches(".dat");
                fs.put(&backup_file(&l, &a, &format!("{stem}_202611{day:02}_090000Z.dat")), format!("old {day}").as_bytes());
            }
        }
    }
    let rep = retention::apply(&fs, &l, retention::Keep::Last(10), &[]).unwrap();
    assert_eq!(rep.op_failures(), 0, "{rep:?}");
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
    assert!(got.cmds <= REFRESH_CMDS, "{got}");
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
    assert!(got.jobs <= SAVE_JOBS, "{got}");
    assert!(got.cmds <= SAVE_CMDS, "{got}");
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
    assert!(got.jobs <= COPY_JOBS, "{got}");
    assert!(got.cmds <= COPY_CMDS, "{got}");
}

// The most each may cost. Before the speed-ups (0a3ec8e): refresh 47 commands; save
// 3 jobs, 86 commands; copy 4 jobs, 175 commands. A game check empties the job's memory
// (nothing read before it may feed a backup), which costs a save 3 re-reads (26 before)
// and a copy 10 (70 before). A copy reads each game file it would write over for its
// version (one more read than the name check alone). A save checks the game before its
// disk check too (nothing is merged while it runs): one command more (29 before). Its
// snapshot backs up every game file of the account: two more reads for a save of one
// file (30 before). Before it brings the copy in line it reads the sync record, to back
// up a copy edited since its sync: one read more (32 before).
const REFRESH_CMDS: usize = 18;
const SAVE_JOBS: usize = 1;
const SAVE_CMDS: usize = 33;
const COPY_JOBS: usize = 2;
const COPY_CMDS: usize = 81;
