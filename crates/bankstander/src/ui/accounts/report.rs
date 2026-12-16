//! How the Accounts screen words its Results: refusals and report lines, accounts named
//! by their labels and paths relative to the sync folder.

use std::path::Path;

use osrs_sync::{AccountId, Refused, ReportLine};

use super::Refusal;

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
            Some(a) => format!("{} is not in the game on this device; log in with it once first", label(&a)),
            None => r.to_string(),
        },
        _ => r.to_string(),
    }
}

/// A result line as shown: a line about a subject worded by [`Subject::text`], accounts
/// named by `label` and paths relative to `base` (the sync folder); any other its text.
pub(crate) fn line_text(l: &ReportLine, base: &Path, label: &dyn Fn(&AccountId) -> String) -> String {
    match &l.subject {
        Some(s) => s.text(base, label),
        None => l.text.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_sync::{FileKind, Layout, MemFs, Place, PushSource, Report, Subject};

    const SYNC: &str = "/storage/emulated/0/Documents/bankstander";

    #[test]
    fn restore_stopped_line_names_what_was_written_and_the_backups() {
        let a = AccountId::new(Place::U0, "42");
        let (done, backups) = (vec!["entryswaps.dat".to_owned()], vec!["entryswaps_20261203_100000.dat".to_owned()]);
        let restore_stopped_text = |file: &str, done: &[String], backups: &[String]| {
            let subject = Subject::RestoreStopped { account: a.clone(), file: file.into(), done: done.to_vec(), backups: backups.to_vec() };
            line_text(&ReportLine { ok: false, text: String::new(), subject: Some(subject) }, Path::new(SYNC), &|_| "X".into())
        };
        assert_eq!(
            restore_stopped_text("entryswapsalt.dat", &done, &backups),
            "X: restore stopped at entryswapsalt.dat; restored entryswaps.dat. Your previous files are in osrs_backups/u0-42/ (entryswaps_20261203_100000.dat). Try the restore again once this is fixed."
        );
        // Nothing to back up: it says so instead.
        assert_eq!(
            restore_stopped_text("entryswaps.dat", &[], &[]),
            "X: restore stopped at entryswaps.dat. The copy had none of these files before. Try the restore again once this is fixed."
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

    /// Accounts without known names: "… 5555 · Personal".
    fn nameless(a: &AccountId) -> String {
        format!("{} · {}", osrs_sync::short_names(&[(a.clone(), None)]).remove(0), super::super::place_label(a.place))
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
        assert!(lines.iter().any(|x| x == "… 2222 · Work copy -> … 2222 · Work: entryswaps.dat"), "{lines:#?}");
        assert!(lines.iter().any(|x| x == "… 5555 · Personal copy -> … 5555 · Personal: entryswaps.dat"), "{lines:#?}");
    }

    #[test]
    fn push_from_u0_line_names_u0_copy_going_to_u10() {
        let lines = push_lines(PushSource::From(AccountId::fixture(Place::U0)));
        assert!(lines.iter().any(|x| x == "… 5555 · Personal copy -> … 2222 · Work: entryswaps.dat"), "{lines:#?}");
        assert!(!lines.iter().any(|x| x.starts_with("… 2222 · Work copy")), "{lines:#?}");
    }

    #[test]
    fn pull_line_names_account_and_target() {
        let (fs, l) = seeded();
        let rep = osrs_sync::pull(&fs, &l, at()).unwrap();
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 2222 · Work: entryswaps.dat -> current/u10-12222222222222222222/"), "{lines:#?}");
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
        assert!(lines.iter().any(|x| x == "… 6789 · Personal: no entryswaps.dat (skipped)"), "{lines:#?}");
        let rep = osrs_sync::push(&fs, &l, &PushSource::From(AccountId::fixture(Place::U0)), std::slice::from_ref(&alt), at()).unwrap();
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 5555 · Personal copy -> … 6789 · Personal: entryswaps.dat (new file)"), "{lines:#?}");
        let ghost = Refused::UnknownAccount(AccountId::new(Place::U10, "42").key());
        assert_eq!(refused_text(&ghost.into(), &nameless), "… 42 · Work is not in the game on this device; log in with it once first");
    }

}
