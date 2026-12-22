//! The toasts finished jobs show: how a save, a copy or a restore went, and the Failed
//! toast of a run that has none of its own. The toast types are here, as data; the
//! session bar (`ui::session_bar::Toasts`) draws them.

use super::*;

/// `at` in zone `tz` in the one short form times are shown in: "17 Dec 12:58", today too;
/// with the year when it isn't this year's (as of `now`), "17 Dec 2025 12:58"; with
/// `seconds`, "17 Dec 12:58:04".
pub(crate) fn when_stamp<Tz: chrono::TimeZone>(at: chrono::DateTime<chrono::Utc>, now: chrono::DateTime<chrono::Utc>, tz: &Tz, seconds: bool) -> String
where
    Tz::Offset: std::fmt::Display,
{
    use chrono::Datelike;
    let at = at.with_timezone(tz);
    let day = if at.year() == now.with_timezone(tz).year() { "%-d %b" } else { "%-d %b %Y" };
    let time = if seconds { "%H:%M:%S" } else { "%H:%M" };
    at.format(&format!("{day} {time}")).to_string()
}

/// The button that stops the game (the phone only: through root). It asks first.
pub(crate) const FORCE_CLOSE: &str = "Force close game\u{2026}";

/// The one way a run refused while the game runs is said, in a toast and in Results:
/// "Not saved: the game is running", the verb from the run's `title` ("Save to …",
/// "Delete …"; "done" for one not named here).
pub(crate) fn running_text(title: &str) -> String {
    let done = [
        ("Save", "saved"),
        ("Copy", "copied"),
        ("Back up", "backed up"),
        ("Restore", "restored"),
        ("Delete", "deleted"),
        ("Remove", "removed"),
        ("Bring back", "brought back"),
    ]
    .into_iter()
    .find(|(verb, _)| title == *verb || title.starts_with(&format!("{verb} ")))
    .map_or("done", |(_, done)| done);
    format!("Not {done}: the game is running")
}

/// What a finished "Back up now" says when it went through: "Backed up (3 files)", or
/// "Already backed up (same as 17 Dec 21:40)" when the newest set already held the same files
/// (none made); then "; 2 older backups removed" when Keep backups deleted some.
pub(super) fn backed_up_text(rep: &Report) -> String {
    let made = rep.lines.iter().filter(|l| matches!(l.subject, Some(Subject::Backup(_)))).count();
    let there = rep.lines.iter().find_map(|l| match &l.subject {
        Some(Subject::BackupThere(p)) => osrs_sync::parse_backup_path(p).map(|b| b.1),
        _ => None,
    });
    let text = match there {
        Some(at) if made == 0 => format!("Already backed up (same as {})", when_stamp(at, chrono::Utc::now(), &chrono::Local, false)),
        _ => {
            let s = if made == 1 { "" } else { "s" };
            format!("Backed up ({made} file{s})")
        }
    };
    text + &removed_suffix(rep)
}

/// "; 2 older backups removed" when Keep backups deleted some after the run (`rep`), so a
/// toast says it, not only Results; else nothing.
pub(super) fn removed_suffix(rep: &Report) -> String {
    let removed: usize = rep.lines.iter().filter_map(|l| match l.subject {
        Some(Subject::Pruned { count, .. }) => Some(count),
        _ => None,
    }).sum();
    match removed {
        0 => String::new(),
        1 => "; 1 older backup removed".into(),
        n => format!("; {n} older backups removed"),
    }
}

/// What failed after a run that itself went through, said after its toast's text: old
/// backups Keep backups could not delete, a sync record not written (see
/// `Report::op_failures`). Empty when nothing did; else the toast also gets Details.
pub(super) fn after_failed_suffix(rep: &Report) -> String {
    let mut out = String::new();
    if rep.prune_failures > 0 {
        out += "; some old backups could not be deleted";
    }
    if rep.record_failures > 0 {
        out += "; the sync record could not be written";
    }
    out
}

/// A toast for a run that went through: `text`, with what failed after it (and then
/// Details) said too.
fn done_toast(text: String, rep: &Report, mut actions: Vec<(&'static str, ToastAction)>) -> Toast {
    let after = after_failed_suffix(rep);
    if !after.is_empty() {
        actions.push(("Details", ToastAction::ShowResults));
    }
    Toast::new(text + &after, ToastKind::Ok, actions)
}

/// What a toast's button does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToastAction {
    /// Restore `backups`, a save's own backups of the game files it wrote over (asks
    /// first).
    RestoreSave { account: AccountId, backups: Vec<std::path::PathBuf> },
    ForceClose,
    RetrySave,
    /// Show the Results log.
    ShowResults,
    /// Undo the snackbar's edit: the open session's last edit, made at this revision (see
    /// `Session::revision`) in the session of this source. Once the session has moved on
    /// (another edit, an undo, a save, another account), it does nothing.
    Undo(u64, osrs_sync::SaveTarget),
    /// Put an account removed from the list back.
    PutBack(AccountId),
    /// "Edit anyway…" on a read-only file's toast: its question again.
    EditAnyway(super::VersionAsk),
    /// "Build" on the first start's offer: Refresh fonts, and the menus' build.
    BuildGameData,
    /// "Not now" on that offer.
    BuildLater,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    /// Fades after [`SHOWN_FOR`].
    Ok,
    /// Stays until dismissed.
    Failed,
    /// A question (the first start's offer to build the fonts): stays until one of its
    /// buttons answers it.
    Info,
}

#[derive(Debug, Clone)]
pub(crate) struct Toast {
    pub text: String,
    pub kind: ToastKind,
    /// At most two buttons, after the text.
    pub actions: Vec<(&'static str, ToastAction)>,
    /// How long an `Ok` toast stays, in seconds; it fades out at the end (see `session_bar::Toasts`).
    pub lasts: f32,
    /// Its own Area's (`session_bar::Toasts::push` gives it; 0 until then).
    pub(crate) id: u64,
}

impl Toast {
    /// A toast of [`SHOWN_FOR`].
    pub(crate) fn new(text: String, kind: ToastKind, actions: Vec<(&'static str, ToastAction)>) -> Toast {
        Toast { text, kind, actions, lasts: SHOWN_FOR, id: 0 }
    }

    /// `text` and an Undo button doing `undo`, for [`UNDO_FOR`].
    pub(crate) fn undoable(text: String, undo: ToastAction) -> Toast {
        Toast { text, kind: ToastKind::Ok, actions: vec![("Undo", undo)], lasts: UNDO_FOR, id: 0 }
    }

    /// The snackbar of a remove or reorder in the open session of `source`, which made it
    /// `revision`: `text` and Undo.
    pub(crate) fn snack(text: String, revision: u64, source: osrs_sync::SaveTarget) -> Toast {
        Toast::undoable(text, ToastAction::Undo(revision, source))
    }

    /// Whether it is a snackbar (it offers Undo).
    pub(crate) fn is_snack(&self) -> bool {
        self.actions.iter().any(|(_, a)| matches!(a, ToastAction::Undo(..)))
    }
}

/// How long an `Ok` toast stays by default, in seconds.
const SHOWN_FOR: f32 = 4.0;
/// How long a toast offering Undo stays.
const UNDO_FOR: f32 = 5.0;

impl Controller {
    /// "The game changed preferences2.dat too. Your edits are kept; …": `kinds`, merged
    /// with the game's version before a save.
    pub(super) fn merged_toast(kinds: &[FileKind]) -> Toast {
        let names: Vec<&str> = kinds.iter().map(|k| k.file_name()).collect();
        let shown = match names.split_last() {
            Some((last, [])) => last.to_string(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
            None => String::new(),
        };
        Toast::new(format!("The game changed {shown} too. Your changes are kept; the game's other changes are kept as well."), ToastKind::Ok, Vec::new())
    }

    /// "Reloaded bank tags and ground items: the game changed them": the areas of `kinds`.
    pub(super) fn reloaded_toast(kinds: &[FileKind]) -> Toast {
        let areas: Vec<String> = session::Area::ALL.into_iter().filter(|a| kinds.contains(&a.file())).map(|a| a.label().to_lowercase()).collect();
        let shown = match areas.split_last() {
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
            None => String::new(),
        };
        Toast::new(format!("Reloaded {shown}: the game changed them"), ToastKind::Ok, Vec::new())
    }

    /// The toast for a finished save of `source` made `at`: what it saved (with the
    /// backup's time, and for a game folder a Restore of that backup), or why it failed.
    pub(super) fn save_toast(&self, run: &Run, source: &SaveTarget, at: chrono::DateTime<chrono::Utc>) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast::new(text, ToastKind::Failed, actions);
        let rep = match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => {
                let mut actions = self.force_close_action();
                actions.push(("Retry", ToastAction::RetrySave));
                return failed(running_text("Save"), actions);
            }
            Err(r) => return failed(refusal_line(r, &label), vec![("Details", ToastAction::ShowResults)]),
            Ok(rep) => rep,
        };
        if rep.op_failures() > 0 {
            let first = rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default();
            return failed(first, vec![("Details", ToastAction::ShowResults)]);
        }
        let backed_up = rep.lines.iter().any(|l| matches!(l.subject, Some(Subject::Backup(_) | Subject::BackupThere(_))));
        let saved = match source {
            SaveTarget::Game(_) => "Saved to the game",
            SaveTarget::Folder { .. } => "Saved",
        };
        let (text, actions) = match (backed_up, source) {
            (false, _) => (saved.to_string(), Vec::new()),
            (true, s) => {
                let when = when_stamp(at, chrono::Utc::now(), &chrono::Local, false);
                // Restore puts back what the game had: the save's own backups of it.
                let backups = game_backups(rep);
                let actions = match s {
                    // It asks first: "…".
                    SaveTarget::Game(a) if !backups.is_empty() => vec![("Restore\u{2026}", ToastAction::RestoreSave { account: a.clone(), backups })],
                    _ => Vec::new(),
                };
                (format!("{saved} · backup {when}"), actions)
            }
        };
        done_toast(text + &removed_suffix(rep), rep, actions)
    }

    /// A toast's [`FORCE_CLOSE`], on the phone only (it stops the game through root).
    pub(super) fn force_close_action(&self) -> Vec<(&'static str, ToastAction)> {
        if self.phone { vec![(FORCE_CLOSE, ToastAction::ForceClose)] } else { Vec::new() }
    }

    /// The toast when Copy's Next finds the game running (its dialog stays: Next again
    /// is the retry).
    pub(super) fn close_game_toast(&self) -> Toast {
        Toast::new(running_text("Copy"), ToastKind::Failed, self.force_close_action())
    }

    /// The toast for a finished copy to `n` accounts.
    pub(super) fn copy_toast(&self, run: &Run, n: usize) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast::new(text, ToastKind::Failed, actions);
        match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => failed(running_text("Copy"), self.force_close_action()),
            Err(r) => failed(refusal_line(r, &label), vec![("Details", ToastAction::ShowResults)]),
            Ok(rep) if rep.op_failures() > 0 => {
                let first = rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default();
                failed(first, vec![("Details", ToastAction::ShowResults)])
            }
            Ok(rep) => {
                let s = if n == 1 { "" } else { "s" };
                done_toast(format!("Copied to {n} account{s}{}", removed_suffix(rep)), rep, Vec::new())
            }
        }
    }

    /// The toast for a finished "Back up now": what it did (see `backed_up_text`), or why not.
    pub(super) fn backup_toast(&self, run: &Run) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast::new(text, ToastKind::Failed, actions);
        match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => failed(running_text("Back up"), self.force_close_action()),
            Err(r) => failed(refusal_line(r, &label), vec![("Details", ToastAction::ShowResults)]),
            Ok(rep) if rep.op_failures() > 0 => {
                let first = rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default();
                failed(first, vec![("Details", ToastAction::ShowResults)])
            }
            Ok(rep) => done_toast(backed_up_text(rep), rep, Vec::new()),
        }
    }

    /// The toast for a finished restore of `name`'s backup of `at`.
    pub(super) fn restore_toast(&self, run: &Run, name: &str, at: &str) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast::new(text, ToastKind::Failed, actions);
        match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => failed(running_text("Restore"), self.force_close_action()),
            Err(r) => failed(refusal_line(r, &label), vec![("Details", ToastAction::ShowResults)]),
            Ok(rep) if rep.op_failures() > 0 => {
                let first = rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default();
                failed(first, vec![("Details", ToastAction::ShowResults)])
            }
            Ok(rep) => done_toast(format!("Restored {name} from {at}{}", removed_suffix(rep)), rep, Vec::new()),
        }
    }

    /// A Failed toast for `run` (with Details) if it was refused or something in it failed;
    /// for the runs that have no toast of their own.
    pub(super) fn toast_failure(&mut self, run: &Run) {
        let label = |a: &AccountId| self.accounts.label(a);
        let text = match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => running_text(&run.title),
            Err(r) => refusal_line(r, &label),
            Ok(rep) if rep.op_failures() > 0 => rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default(),
            Ok(_) => return,
        };
        let mut actions = match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => self.force_close_action(),
            _ => Vec::new(),
        };
        actions.push(("Details", ToastAction::ShowResults));
        self.toasts.push(Toast::new(text, ToastKind::Failed, actions));
    }
}

#[cfg(test)]
mod tests {
    use super::{running_text, when_stamp};

    /// One wording for every refusal while the game runs, the verb from the run (ACC-L11).
    #[test]
    fn running_text_names_the_run() {
        for (title, text) in [
            ("Save to Test Main · Personal", "Not saved: the game is running"),
            ("Copy Test Main · Personal's settings", "Not copied: the game is running"),
            ("Back up Test Main · Personal", "Not backed up: the game is running"),
            ("Restore Test Main · Personal", "Not restored: the game is running"),
            ("Delete Test Main · Personal", "Not deleted: the game is running"),
            ("Bring back Test Main · Personal", "Not brought back: the game is running"),
            ("Keep backups", "Not done: the game is running"),
        ] {
            assert_eq!(running_text(title), text, "{title}");
        }
    }
    use chrono::{FixedOffset, TimeZone, Utc};

    /// One form for every time shown: the day and the time, today too; the year only when
    /// it isn't this year's (in the zone); seconds when asked for.
    #[test]
    fn when_stamp_forms() {
        let cet = FixedOffset::east_opt(3600).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 12, 21, 10, 0, 0).unwrap();
        assert_eq!(when_stamp(Utc.with_ymd_and_hms(2026, 12, 21, 8, 5, 0).unwrap(), now, &cet, false), "21 Dec 09:05", "today");
        assert_eq!(when_stamp(Utc.with_ymd_and_hms(2026, 12, 17, 11, 58, 4).unwrap(), now, &cet, false), "17 Dec 12:58", "another day");
        assert_eq!(when_stamp(Utc.with_ymd_and_hms(2025, 12, 17, 11, 58, 4).unwrap(), now, &cet, false), "17 Dec 2025 12:58", "another year");
        assert_eq!(when_stamp(Utc.with_ymd_and_hms(2026, 12, 17, 11, 58, 4).unwrap(), now, &cet, true), "17 Dec 12:58:04", "seconds");
        // The year in the zone: 23:30 UTC on 31 Dec 2025 is already 2026 there.
        assert_eq!(when_stamp(Utc.with_ymd_and_hms(2025, 12, 31, 23, 30, 0).unwrap(), now, &cet, false), "1 Jan 00:30");
    }
}
