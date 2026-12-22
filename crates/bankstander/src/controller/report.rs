//! How the Accounts screen words its Results: refusals and report lines, accounts named
//! by their labels and paths relative to the sync folder.

use std::path::Path;

use osrs_sync::{AccountId, End, Refused, ReportLine, Subject};

use super::Refusal;

/// A refused run's line in Results: "Refused: <why>", or "<name>: nothing to delete".
pub(crate) fn refusal_line(r: &Refusal, label: &dyn Fn(&AccountId) -> String) -> String {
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
            format!("{name} was edited meanwhile; its changes are kept. Save or Discard them, then try again")
        }
        Refusal::ReadOnly { name, file, version } => {
            // Where its "Edit anyway…" is: the screens that show the file.
            let screens = if *file == osrs_sync::FileKind::Preferences2.file_name() { "Bank or Ground items" } else { "Swaps" };
            format!("{name} is open read only: {file} is version {version}. Choose Edit anyway… on {screens} first")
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
        // The app's short times, not the CLI's long ones.
        Some(Subject::Pruned { account, count, oldest, newest }) => pruned_text_in(account, *count, *oldest, *newest, label, chrono::Utc::now(), &chrono::Local),
        Some(s) => s.text(base, label),
        None => l.text.clone(),
    }
}

/// The line of old backups Keep backups deleted, in zone `tz` as of `now`: "N: deleted 2
/// old backups, 16 Dec 10:01 … 17 Dec 12:58" (see `when_stamp`; one time for one
/// instant, the seconds when the two share a minute).
fn pruned_text_in<Tz: chrono::TimeZone>(
    account: &AccountId,
    count: usize,
    oldest: chrono::DateTime<chrono::Utc>,
    newest: chrono::DateTime<chrono::Utc>,
    label: &dyn Fn(&AccountId) -> String,
    now: chrono::DateTime<chrono::Utc>,
    tz: &Tz,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let s = if count == 1 { "" } else { "s" };
    let seconds = oldest != newest && oldest.timestamp() / 60 == newest.timestamp() / 60;
    let when = |at| super::when_stamp(at, now, tz, seconds);
    let span = if oldest == newest { when(oldest) } else { format!("{} \u{2026} {}", when(oldest), when(newest)) };
    format!("{}: deleted {count} old backup{s}, {span}", label(account))
}

/// Why a run was refused, as the log says it (EC-4): a fixed reason per kind, never an
/// account's label; an account key or a failed check's text goes through `log_safe` with
/// the line.
fn refusal_reason(r: &Refusal) -> String {
    match r {
        Refusal::Sync(Refused::GameRunning) => "game running".into(),
        Refusal::Sync(Refused::NoRoot) => "no root".into(),
        Refusal::Sync(Refused::NoPcClient) => "no PC client".into(),
        Refusal::Sync(Refused::UnknownAccount(key)) => format!("unknown account {key}"),
        Refusal::Sync(Refused::BadPath(_)) => "not an account's folder".into(),
        Refusal::Sync(Refused::CheckFailed(why)) => format!("check failed: {why}"),
        Refusal::Unsaved(_) | Refusal::UnsavedRemove(_) => "unsaved changes".into(),
        Refusal::NothingToDelete(_) => "nothing to delete".into(),
        Refusal::EditedMeanwhile(_) => "edited meanwhile".into(),
        Refusal::ReadOnly { file, version, .. } => format!("read only: {file} version {version}"),
    }
}

/// The log's line for a finished `run` (see [`osrs_sync::log_safe`]): the title's first
/// word (the rest names an account by its label), then the files it wrote by name and
/// account key, and the backups made first by name, e.g. "Save: wrote entryswaps.dat of
/// u0-…6789, entryswaps.dat copy of u0-…6789; backups 2026-12-17_09-30-00Z/entryswaps.dat".
/// Never a line's text, which may quote what the user typed.
pub(crate) fn run_log_line(run: &super::Run) -> String {
    // "Back up now" is "Back up"; every other run is named by its first word.
    let verb = if run.title.starts_with("Back up ") { "Back up" } else { run.title.split_whitespace().next().unwrap_or_default() };
    let rep = match &run.result {
        Ok(rep) => rep,
        Err(r) => return osrs_sync::log_safe(&format!("{verb}: refused ({})", refusal_reason(r))),
    };
    let mut wrote = Vec::new();
    let mut backups = Vec::new();
    for s in rep.lines.iter().filter(|l| l.ok).filter_map(|l| l.subject.as_ref()) {
        match s {
            Subject::Copied { to, .. } | Subject::Created { to, .. } => wrote.push(match to {
                End::Game { account, name } => format!("{name} of {}", account.key()),
                End::Copy { account, .. } => format!("{} copy of {}", to.name(), account.key()),
                End::File(_) | End::Edited(_) => to.name(),
            }),
            // `<set folder>/<file name>`: the file's name alone is the game's, the same in
            // every set.
            Subject::Backup(p) => {
                let name = |p: Option<&Path>| p.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                backups.push(format!("{}/{}", name(p.parent()), name(Some(p))));
            }
            _ => {}
        }
    }
    let mut parts = Vec::new();
    if !wrote.is_empty() {
        parts.push(format!("wrote {}", wrote.join(", ")));
    }
    if !backups.is_empty() {
        parts.push(format!("backups {}", backups.join(", ")));
    }
    // A run that only backs up (Back up now) says just that.
    if wrote.is_empty() && (verb != "Back up" || parts.is_empty()) {
        parts.insert(0, "wrote nothing".into());
    }
    let mut line = format!("{verb}: {}", parts.join("; "));
    if rep.failures > 0 {
        line += &format!("; {} failed", rep.failures);
    }
    osrs_sync::log_safe(&line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_sync::{FileKind, Layout, MemFs, Place, PushSource, Report, Subject};

    const SYNC: &str = "/storage/emulated/0/Documents/bankstander";

    #[test]
    fn a_backup_already_there_says_so() {
        let p = Path::new(SYNC).join("osrs_backups").join("u0-42").join("2026-12-01_12-00-00Z/entryswaps.dat");
        let text = |subject| line_text(&ReportLine { ok: true, text: String::new(), subject: Some(subject) }, Path::new(SYNC), &|_| "N".into());
        assert_eq!(text(Subject::Backup(p.clone())), "Backup: osrs_backups/u0-42/2026-12-01_12-00-00Z/entryswaps.dat");
        assert_eq!(text(Subject::BackupThere(p.clone())), "Backup already there: osrs_backups/u0-42/2026-12-01_12-00-00Z/entryswaps.dat");
    }

    #[test]
    fn prune_skipped_line_names_the_account() {
        let subject = Subject::PruneSkipped { account: AccountId::new(Place::U0, "42") };
        let text = line_text(&ReportLine { ok: true, text: String::new(), subject: Some(subject) }, Path::new(SYNC), &|_| "N".into());
        assert_eq!(text, "N: no old backups deleted: the backup just made is older than the ones kept (is the clock right?)");
    }

    #[test]
    fn pruned_line_counts_the_backups_and_gives_their_dates() {
        let at = |d: u32| chrono::NaiveDate::from_ymd_opt(2026, 11, d).unwrap().and_hms_opt(10, 0, 0).unwrap().and_utc();
        let subject = Subject::Pruned { account: AccountId::new(Place::U0, "42"), count: 2, oldest: at(1), newest: at(2) };
        let text = line_text(&ReportLine { ok: true, text: String::new(), subject: Some(subject) }, Path::new(SYNC), &|_| "N".into());
        let shown = |d| super::super::when_stamp(at(d), chrono::Utc::now(), &chrono::Local, false);
        assert_eq!(text, format!("N: deleted 2 old backups, {} … {}", shown(1), shown(2)));
        assert!(!text.contains("entryswaps_2026"), "the names are logged, not shown");
    }

    /// The pruned line's times are the app's short ones ("17 Dec 12:58"): one time for
    /// one instant, the seconds only when two differ within a minute, the year when not
    /// this year.
    #[test]
    fn pruned_line_uses_the_short_time() {
        use chrono::TimeZone;
        let cet = chrono::FixedOffset::east_opt(3600).unwrap();
        let now = chrono::Utc.with_ymd_and_hms(2026, 12, 21, 10, 0, 0).unwrap();
        let t = |y, d, h, m, s| chrono::Utc.with_ymd_and_hms(y, 12, d, h, m, s).unwrap();
        let a = AccountId::new(Place::U0, "42");
        let line = |count, oldest, newest| pruned_text_in(&a, count, oldest, newest, &|_| "N".into(), now, &cet);
        assert_eq!(line(2, t(2026, 16, 9, 1, 0), t(2026, 17, 11, 58, 4)), "N: deleted 2 old backups, 16 Dec 10:01 … 17 Dec 12:58");
        assert_eq!(line(1, t(2026, 17, 11, 58, 4), t(2026, 17, 11, 58, 4)), "N: deleted 1 old backup, 17 Dec 12:58");
        assert_eq!(line(2, t(2026, 17, 11, 58, 4), t(2026, 17, 11, 58, 30)), "N: deleted 2 old backups, 17 Dec 12:58:04 … 17 Dec 12:58:30");
        assert_eq!(line(3, t(2025, 17, 11, 58, 4), t(2026, 1, 8, 0, 0)), "N: deleted 3 old backups, 17 Dec 2025 12:58 … 1 Dec 09:00");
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
        let rep = osrs_sync::push(&fs, &l, &src, &fixture(), &FileKind::ALL, at(), &osrs_sync::Versions::default()).unwrap();
        assert_eq!(rep.failures, 0, "{:#?}", rep.lines);
        texts(&rep, &l)
    }

    #[test]
    fn push_each_line_names_source_then_target() {
        let lines = push_lines(PushSource::Each);
        assert!(lines.iter().any(|x| x == "… 2222 · Work's settings -> … 2222 · Work: entryswaps.dat"), "{lines:#?}");
        assert!(lines.iter().any(|x| x == "… 5555 · Personal's settings -> … 5555 · Personal: entryswaps.dat"), "{lines:#?}");
    }

    #[test]
    fn push_from_u0_line_names_u0_copy_going_to_u10() {
        let lines = push_lines(PushSource::From(AccountId::fixture(Place::U0)));
        assert!(lines.iter().any(|x| x == "… 5555 · Personal's settings -> … 2222 · Work: entryswaps.dat"), "{lines:#?}");
        assert!(!lines.iter().any(|x| x.starts_with("… 2222 · Work copy")), "{lines:#?}");
    }

    #[test]
    fn pull_line_names_account_and_target() {
        let (fs, l) = seeded();
        let rep = crate::test_support::pull_every(&fs, &l, at());
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 2222 · Work: entryswaps.dat -> current/u10-12222222222222222222/"), "{lines:#?}");
        assert!(!lines.iter().any(|x| x.starts_with("Backup")), "the copies are not backed up: {lines:#?}");
    }

    #[test]
    fn created_skipped_and_refused_lines_name_the_account() {
        let (fs, l) = seeded();
        let alt = AccountId::new(Place::U0, "1234567890123456789");
        let base = alt.base(&l).unwrap().to_string_lossy().replace('\\', "/");
        fs.put(&format!("{base}/preferences2.dat"), PREFS);
        // Its own copy: it has none, so there is nothing to make entryswaps.dat from.
        let rep = osrs_sync::push(&fs, &l, &PushSource::Each, std::slice::from_ref(&alt), &FileKind::ALL, at(), &osrs_sync::Versions::default()).unwrap();
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 6789 · Personal: no entryswaps.dat (skipped)"), "{lines:#?}");
        let rep = osrs_sync::push(&fs, &l, &PushSource::From(AccountId::fixture(Place::U0)), std::slice::from_ref(&alt), &FileKind::ALL, at(), &osrs_sync::Versions::default()).unwrap();
        let lines = texts(&rep, &l);
        assert!(lines.iter().any(|x| x == "… 5555 · Personal's settings -> … 6789 · Personal: entryswaps.dat (new file)"), "{lines:#?}");
        let ghost = Refused::UnknownAccount(AccountId::new(Place::U10, "42").key());
        assert_eq!(refused_text(&ghost.into(), &nameless), "… 42 · Work is not in the game on this device; log in with it once first");
    }

    fn run(title: &str, result: Result<Report, super::super::Refusal>) -> super::super::Run {
        super::super::Run { title: title.into(), at: "12:00:00".into(), base: std::path::PathBuf::new(), result }
    }

    /// A finished run's log line: what it wrote, by file and account key (shortened), and
    /// its backups by name; never a label, a typed text or the title's account.
    #[test]
    fn a_run_logs_what_it_wrote_by_key() {
        let (fs, l) = seeded();
        let rep = osrs_sync::push(&fs, &l, &PushSource::From(AccountId::fixture(Place::U0)), &fixture()[1..], &FileKind::ALL, at(), &osrs_sync::Versions::default()).unwrap();
        let line = run_log_line(&run("Copy Test Main · Personal to 1 account", Ok(rep)));
        assert!(line.starts_with("Copy: wrote "), "{line}");
        assert!(line.contains("entryswaps.dat of u10-…2222"), "{line}");
        assert!(line.contains("; backups 2026-12-02_22-45-05Z/entryswaps.dat"), "{line}");
        assert!(!line.contains("Test Main") && !line.contains("12222222222222222222"), "{line}");
        let mut failed = Report::default();
        failed.fail("x".into());
        assert_eq!(run_log_line(&run("Restore Test Main · Personal", Ok(failed))), "Restore: wrote nothing; 1 failed");
        let refused = Refused::GameRunning.into();
        assert_eq!(run_log_line(&run("Save to Test Main · Personal", Err(refused))), "Save: refused (game running)");
    }

    /// EC-4: a refused run's log line says why, never naming the account by its label or
    /// its whole id.
    #[test]
    fn a_refused_run_logs_its_reason() {
        let line = |r: Refusal| run_log_line(&run("Copy Test Main · Personal to 1 account", Err(r)));
        assert_eq!(line(Refused::NoRoot.into()), "Copy: refused (no root)");
        assert_eq!(line(Refused::NoPcClient.into()), "Copy: refused (no PC client)");
        assert_eq!(line(Refused::UnknownAccount("u0-123456789".into()).into()), "Copy: refused (unknown account u0-…6789)");
        assert_eq!(line(Refused::BadPath("/data/users/123456789".into()).into()), "Copy: refused (not an account's folder)");
        assert_eq!(line(Refused::CheckFailed("reading users/123456789/entryswaps.dat failed".into()).into()), "Copy: refused (check failed: reading users/…6789/entryswaps.dat failed)");
        assert_eq!(line(Refusal::Unsaved("Test Main · Personal".into())), "Copy: refused (unsaved changes)");
        assert_eq!(line(Refusal::UnsavedRemove("Test Main · Personal".into())), "Copy: refused (unsaved changes)");
        assert_eq!(line(Refusal::NothingToDelete("Test Main · Personal".into())), "Copy: refused (nothing to delete)");
        assert_eq!(line(Refusal::EditedMeanwhile("Test Main · Personal".into())), "Copy: refused (edited meanwhile)");
        let ro = Refusal::ReadOnly { name: "Test Main · Personal".into(), file: "entryswaps.dat", version: "2".into() };
        assert_eq!(line(ro), "Copy: refused (read only: entryswaps.dat version 2)");
    }

    /// Back up now's log line: "Back up: backups …", its files by set folder and name.
    #[test]
    fn back_up_now_logs_its_backups() {
        let (fs, l) = seeded();
        let rep = osrs_sync::back_up_now(&fs, &l, &AccountId::fixture(Place::U0), at()).unwrap();
        let line = run_log_line(&run("Back up Test Main · Personal", Ok(rep)));
        let set = osrs_sync::list_backups(&fs, &l, &AccountId::fixture(Place::U0)).remove(0);
        let folder = set.dir.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(osrs_sync::parse_backup_folder(&folder).map(|f| f.0), Some(at()), "{line}");
        let names: Vec<String> = set.files.iter().map(|f| format!("{folder}/{}", f.0.file_name())).collect();
        assert_eq!(line, format!("Back up: backups {}", names.join(", ")));
        assert_eq!(run_log_line(&run("Back up Test Main · Personal", Err(Refused::GameRunning.into()))), "Back up: refused (game running)");
    }

}
