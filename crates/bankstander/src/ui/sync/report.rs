//! How the Sync screen words its Results: refusals and report lines, accounts named
//! by their labels and paths relative to the sync folder.

use std::path::Path;

use osrs_sync::{AccountId, End, Refused, ReportLine, Subject};

use super::Refusal;

/// `p` relative to `base` with `/` separators; `p` unchanged if it is not under `base`.
pub(crate) fn rel_to(base: &Path, p: &Path) -> String {
    match p.strip_prefix(base) {
        Ok(rel) if !rel.as_os_str().is_empty() => {
            rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
        }
        _ => p.display().to_string(),
    }
}

/// A refused run's line in Results: "Refused: <why>", or "<name>: nothing to delete".
pub(super) fn refusal_line(r: &Refusal, label: &dyn Fn(&AccountId) -> String) -> String {
    match r {
        Refusal::NothingToDelete(_) | Refusal::UnsavedRemove(_) => refused_text(r, label),
        _ => format!("Refused: {}", refused_text(r, label)),
    }
}

/// Why a run was refused, naming an account by `label`.
pub(super) fn refused_text(r: &Refusal, label: &dyn Fn(&AccountId) -> String) -> String {
    match r {
        Refusal::Sync(r) => sync_refused_text(r, label),
        Refusal::Unsaved(name) => format!("{name} is open with unsaved changes; Save or Discard them first"),
        Refusal::NothingToDelete(name) => format!("{name}: nothing to delete"),
        Refusal::UnsavedRemove(name) => format!("Save or discard {name}'s changes first."),
        Refusal::EditedMeanwhile(name) => {
            format!("{name} was edited meanwhile; its edits are kept. Save or Discard them, then try again")
        }
    }
}

/// Why osrs-sync refused a run, naming an account by `label`.
pub(super) fn sync_refused_text(r: &Refused, label: &dyn Fn(&AccountId) -> String) -> String {
    match r {
        Refused::UnknownAccount(key) => match AccountId::from_key(key) {
            Some(a) => format!("No game folder for {}; log in with it there once first", label(&a)),
            None => r.to_string(),
        },
        _ => r.to_string(),
    }
}

/// One end of a copy as shown: a game file reads `<account>: <file>` (`Test Main ·
/// u0: entryswaps.dat`), a path under `base` (the sync folder) is shown relative to it.
pub(super) fn end_text(e: &End, base: &Path, label: &dyn Fn(&AccountId) -> String) -> String {
    match e {
        End::Game { account, name } => format!("{}: {name}", label(account)),
        End::File(p) | End::Copy { path: p, .. } => rel_to(base, p),
        End::Edited(name) => format!("edited {name}"),
    }
}

/// A result line as shown, accounts named by `label`:
/// - a pull: `Test Main · u0: entryswaps.dat -> current/` (the folder of its copy);
/// - a push: `Test Main · u0 copy -> Test Alt · u10: entryswaps.dat`, with
///   ` (new file)` when the game folder didn't have it;
/// - a skip: `Test Alt · u10: no entryswapsalt.dat (skipped)`;
/// - anything else `<source> -> <target>`, paths relative to `base` (the sync folder).
pub(crate) fn line_text(l: &ReportLine, base: &Path, label: &dyn Fn(&AccountId) -> String) -> String {
    let copy = |from: &End, to: &End| match (from, to) {
        (End::Game { account, name }, End::Copy { path, .. }) => {
            let dir = path.parent().map(|d| format!("{}/", rel_to(base, d))).unwrap_or_default();
            format!("{}: {name} -> {dir}", label(account))
        }
        (End::Copy { account, .. }, to @ End::Game { .. }) => format!("{} copy -> {}", label(account), end_text(to, base, label)),
        _ => format!("{} -> {}", end_text(from, base, label), end_text(to, base, label)),
    };
    match &l.subject {
        Some(Subject::Copied { from, to }) => copy(from, to),
        Some(Subject::Created { from, to }) => format!("{} (new file)", copy(from, to)),
        Some(Subject::Skipped { account, name }) => format!("{}: no {name} (skipped)", label(account)),
        Some(Subject::Backup(p)) => format!("Backup: {}", rel_to(base, p)),
        Some(Subject::BackupThere(p)) => format!("Backup already there: {}", rel_to(base, p)),
        Some(Subject::Deleted { account: a, game, copy, backups, .. }) => {
            let mut parts = Vec::new();
            if *game {
                parts.push(format!("users/{}/", a.id));
            }
            if *copy {
                parts.push(format!("current/{}/", a.key()));
            }
            if *backups {
                parts.push(format!("osrs_backups/{}/", a.key()));
            }
            if parts.is_empty() {
                format!("{}: taken off the removed accounts", label(a))
            } else {
                format!("{}: deleted {}", label(a), and_list(&parts))
            }
        }
        Some(Subject::RestoreStopped { account, file, done, backups }) => restore_stopped_text(&label(account), account, file, done, backups),
        Some(Subject::BackedUp { name, to, made: true }) => format!("backed up {name} -> {}", rel_to(base, to)),
        Some(Subject::BackedUp { name, to, made: false }) => format!("{name} already backed up: {}", rel_to(base, to)),
        Some(Subject::Pruned { account, kind, count, oldest, newest }) => {
            osrs_sync::retention::pruned_text(&label(account), *kind, *count, *oldest, *newest)
        }
        Some(Subject::PruneSkipped { account, kind }) => format!(
            "{}: no old backups of {} deleted: the backup just made is older than the ones kept (is the clock right?)",
            label(account),
            kind.file_name()
        ),
        Some(Subject::Restored { account, files, at }) => format!(
            "{}: restored {} from {} to current/{}/. Push to put them in the game.",
            label(account),
            files.join(", "),
            osrs_sync::shown_time(*at),
            account.key()
        ),
        None => l.text.clone(),
    }
}

/// "a", "a and b", "a, b and c".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The line of a restore into `a`'s copy (called `name`) that stopped at `file` after
/// writing `done`; `backups` are the backups it made of the copy's files first.
fn restore_stopped_text(name: &str, a: &AccountId, file: &str, done: &[String], backups: &[String]) -> String {
    let mut t = format!("{name}: restore stopped at {file}");
    if !done.is_empty() {
        t.push_str(&format!("; restored {}", done.join(", ")));
    }
    if backups.is_empty() {
        t.push_str(". The copy had none of these files before.");
    } else {
        t.push_str(&format!(". Your previous files are in osrs_backups/{}/ ({}).", a.key(), backups.join(", ")));
    }
    t.push_str(" Don't push until this is fixed.");
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_sync::{FileKind, Layout, MemFs, Place, PushSource, Report};

    const SYNC: &str = "/storage/emulated/0/Documents/bankstander";

    #[test]
    fn restore_stopped_line_names_what_was_written_and_the_backups() {
        let a = AccountId::new(Place::U0, "42");
        let (done, backups) = (vec!["entryswaps.dat".to_owned()], vec!["entryswaps_20261203_100000.dat".to_owned()]);
        assert_eq!(
            restore_stopped_text("X", &a, "entryswapsalt.dat", &done, &backups),
            "X: restore stopped at entryswapsalt.dat; restored entryswaps.dat. Your previous files are in osrs_backups/u0-42/ (entryswaps_20261203_100000.dat). Don't push until this is fixed."
        );
        // Nothing to back up: it says so instead.
        assert_eq!(
            restore_stopped_text("X", &a, "entryswaps.dat", &[], &[]),
            "X: restore stopped at entryswaps.dat. The copy had none of these files before. Don't push until this is fixed."
        );
    }

    #[test]
    fn a_backup_already_there_says_so() {
        let p = Path::new(SYNC).join("osrs_backups").join("u0-42").join("entryswaps_20261201_120000.dat");
        let text = |subject| line_text(&ReportLine { ok: true, text: String::new(), subject: Some(subject) }, Path::new(SYNC), &|_| "N".into());
        assert_eq!(text(Subject::Backup(p.clone())), "Backup: osrs_backups/u0-42/entryswaps_20261201_120000.dat");
        assert_eq!(text(Subject::BackupThere(p.clone())), "Backup already there: osrs_backups/u0-42/entryswaps_20261201_120000.dat");
        let backed = |made| Subject::BackedUp { name: "entryswaps.dat".into(), to: p.clone(), made };
        assert_eq!(text(backed(true)), "backed up entryswaps.dat -> osrs_backups/u0-42/entryswaps_20261201_120000.dat");
        assert_eq!(text(backed(false)), "entryswaps.dat already backed up: osrs_backups/u0-42/entryswaps_20261201_120000.dat");
    }

    #[test]
    fn prune_skipped_line_names_the_account_and_file() {
        let subject = Subject::PruneSkipped { account: AccountId::new(Place::U0, "42"), kind: FileKind::EntrySwaps };
        let text = line_text(&ReportLine { ok: true, text: String::new(), subject: Some(subject) }, Path::new(SYNC), &|_| "N".into());
        assert_eq!(text, "N: no old backups of entryswaps.dat deleted: the backup just made is older than the ones kept (is the clock right?)");
    }

    #[test]
    fn pruned_line_counts_the_backups_and_gives_their_dates() {
        let at = |d: u32| chrono::NaiveDate::from_ymd_opt(2026, 11, d).unwrap().and_hms_opt(10, 0, 0).unwrap().and_utc();
        let subject = Subject::Pruned { account: AccountId::new(Place::U0, "42"), kind: FileKind::EntrySwaps, count: 2, oldest: at(1), newest: at(2) };
        let text = line_text(&ReportLine { ok: true, text: String::new(), subject: Some(subject) }, Path::new(SYNC), &|_| "N".into());
        let shown = |d| osrs_sync::shown_time(at(d));
        assert_eq!(text, format!("N: deleted 2 old backups of entryswaps.dat, {} … {}", shown(1), shown(2)));
        assert!(!text.contains("entryswaps_2026"), "the names are logged, not shown");
    }

    #[test]
    fn delete_line_lists_the_folders() {
        let a = AccountId::new(Place::U0, "42");
        let line = |game, copy, backups| {
            let subject = Subject::Deleted { account: a.clone(), game, copy, backups, unlisted: true };
            line_text(&ReportLine { ok: true, text: String::new(), subject: Some(subject) }, Path::new(SYNC), &|_| "N".into())
        };
        assert_eq!(line(true, true, true), "N: deleted users/42/, current/u0-42/ and osrs_backups/u0-42/");
        assert_eq!(line(false, true, false), "N: deleted current/u0-42/");
        assert_eq!(line(false, false, false), "N: taken off the removed accounts");
    }

    #[test]
    fn rel_to_strips_sync_dir() {
        let b = Path::new(SYNC);
        let p = Path::new(SYNC).join("osrs_backups/u10/entryswaps_u10_20261202_224505.dat");
        assert_eq!(rel_to(b, &p), "osrs_backups/u10/entryswaps_u10_20261202_224505.dat");
        let outside = Path::new("/data/user/10/com.jagex.oldscape.android/files/entryswaps.dat");
        assert_eq!(rel_to(b, outside), outside.display().to_string());
        assert_eq!(rel_to(b, Path::new("/storage/emulated/0/Documents/bankstander2/x.dat")), "/storage/emulated/0/Documents/bankstander2/x.dat");
    }

    fn fixture() -> Vec<AccountId> {
        vec![AccountId::fixture(Place::U0), AccountId::fixture(Place::U10)]
    }

    use crate::test_support::PREFS;

    fn seeded() -> (MemFs, Layout) {
        let fs = MemFs::new();
        let l = Layout::android_default();
        for a in fixture() {
            for k in FileKind::ALL {
                let base = a.base(&l).unwrap().to_string_lossy().replace('\\', "/");
                let (game, copy): (&[u8], &[u8]) = if k == FileKind::Preferences2 { (PREFS, PREFS) } else { (b"1\ndata\n", b"1\nold\n") };
                fs.put(&format!("{base}/{}", k.file_name()), game);
                fs.put(&l.current_path(&a, k).to_string_lossy(), copy);
            }
        }
        (fs, l)
    }

    fn at() -> chrono::DateTime<chrono::Utc> {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(22, 45, 5).unwrap().and_utc()
    }

    /// Accounts without known names: "… 5555 · u0".
    fn nameless(a: &AccountId) -> String {
        osrs_sync::display_names(&[(a.clone(), None)]).remove(0)
    }

    fn texts(rep: &Report, l: &Layout) -> Vec<String> {
        rep.lines.iter().map(|x| line_text(x, &l.sync_dir, &nameless)).collect()
    }

    fn push_lines(src: PushSource) -> Vec<String> {
        let (fs, l) = seeded();
        let rep = osrs_sync::push(&fs, &l, &src, &fixture(), at()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        texts(&rep, &l)
    }

    #[test]
    fn push_each_line_names_source_then_target() {
        let lines = push_lines(PushSource::Each);
        assert!(lines.iter().any(|x| x == "… 2222 · u10 copy -> … 2222 · u10: entryswaps.dat"), "{lines:#?}");
        assert!(lines.iter().any(|x| x == "… 5555 · u0 copy -> … 5555 · u0: entryswaps.dat"), "{lines:#?}");
    }

    #[test]
    fn push_from_u0_line_names_u0_copy_going_to_u10() {
        let lines = push_lines(PushSource::From(AccountId::fixture(Place::U0)));
        assert!(lines.iter().any(|x| x == "… 5555 · u0 copy -> … 2222 · u10: entryswaps.dat"), "{lines:#?}");
        assert!(!lines.iter().any(|x| x.starts_with("… 2222 · u10 copy")), "{lines:#?}");
    }

    #[test]
    fn pull_line_names_account_and_target() {
        let (fs, l) = seeded();
        let rep = osrs_sync::pull(&fs, &l, at()).unwrap();
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 2222 · u10: entryswaps.dat -> current/u10-12222222222222222222/"), "{lines:#?}");
        let backup = "Backup: osrs_backups/u10-12222222222222222222/entryswaps_20261202_224505Z.dat";
        assert!(lines.iter().any(|x| x == backup), "{lines:#?}");
    }

    #[test]
    fn created_skipped_and_refused_lines_name_the_account() {
        let (fs, l) = seeded();
        let alt = AccountId::new(Place::U0, "1234567890123456789");
        let base = alt.base(&l).unwrap().to_string_lossy().replace('\\', "/");
        fs.put(&format!("{base}/preferences2.dat"), PREFS);
        // Its own copy: it has none, so there is nothing to make entryswaps.dat from.
        let rep = osrs_sync::push(&fs, &l, &PushSource::Each, std::slice::from_ref(&alt), at()).unwrap();
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 6789 · u0: no entryswaps.dat (skipped)"), "{lines:#?}");
        let rep = osrs_sync::push(&fs, &l, &PushSource::From(AccountId::fixture(Place::U0)), std::slice::from_ref(&alt), at()).unwrap();
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 5555 · u0 copy -> … 6789 · u0: entryswaps.dat (new file)"), "{lines:#?}");
        let ghost = Refused::UnknownAccount(AccountId::new(Place::U10, "42").key());
        assert_eq!(refused_text(&ghost.into(), &nameless), "No game folder for … 42 · u10; log in with it there once first");
    }

}
