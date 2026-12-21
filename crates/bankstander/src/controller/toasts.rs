//! The toasts finished jobs show: how a save, a copy or a restore went, and the Failed
//! toast of a run that has none of its own. The toast types are here, as data; the
//! session bar (`ui::session_bar::Toasts`) draws them.

use super::*;

/// `at` as the cards and toasts show a backup's time, in zone `tz`: the time when it was
/// today (as of `now`), else the day ("12 Dec"), with the year when it isn't this year's
/// ("12 Dec 2025").
pub(crate) fn short_when<Tz: chrono::TimeZone>(at: chrono::DateTime<chrono::Utc>, now: chrono::DateTime<chrono::Utc>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let at = at.with_timezone(tz);
    let today = now.with_timezone(tz).date_naive();
    let when = if at.date_naive() == today {
        at.format("%H:%M")
    } else if chrono::Datelike::year(&at.date_naive()) == chrono::Datelike::year(&today) {
        at.format("%-d %b")
    } else {
        at.format("%-d %b %Y")
    };
    when.to_string()
}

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

/// What a finished "Back up now" says when it went through: "Backed up (3 files)", or
/// "Already backed up (same as 21:40)" when the newest set already held the same files
/// (none made); then "; 2 older backups removed" when Keep backups deleted some.
pub(super) fn backed_up_text(rep: &Report) -> String {
    let made = rep.lines.iter().filter(|l| matches!(l.subject, Some(Subject::Backup(_)))).count();
    let there = rep.lines.iter().find_map(|l| match &l.subject {
        Some(Subject::BackupThere(p)) => osrs_sync::parse_backup_path(p).map(|b| b.1),
        _ => None,
    });
    let text = match there {
        Some(at) if made == 0 => format!("Already backed up (same as {})", short_when(at, chrono::Utc::now(), &chrono::Local)),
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
        Toast::new(format!("The game changed {shown} too. Your edits are kept; the game's other changes are kept as well."), ToastKind::Ok, Vec::new())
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
                let mut actions = vec![("Retry", ToastAction::RetrySave)];
                // Only the phone can stop the game (root).
                if self.phone {
                    actions.insert(0, ("Force close", ToastAction::ForceClose));
                }
                return failed("Not saved: the game is running".into(), actions);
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
                let hhmm = chrono::DateTime::<chrono::Local>::from(at).format("%H:%M");
                // Restore puts back what the game had: the save's own backups of it.
                let backups = game_backups(rep);
                let actions = match s {
                    SaveTarget::Game(a) if !backups.is_empty() => vec![("Restore", ToastAction::RestoreSave { account: a.clone(), backups })],
                    _ => Vec::new(),
                };
                (format!("{saved} · backup {hhmm}"), actions)
            }
        };
        Toast::new(text + &removed_suffix(rep), ToastKind::Ok, actions)
    }

    /// A toast's Force close, on the phone only (it stops the game through root).
    pub(super) fn force_close_action(&self) -> Vec<(&'static str, ToastAction)> {
        if self.phone { vec![("Force close", ToastAction::ForceClose)] } else { Vec::new() }
    }

    /// The toast when Copy's Next finds the game running.
    pub(super) fn close_game_toast(&self) -> Toast {
        Toast::new("Close the game first".into(), ToastKind::Failed, self.force_close_action())
    }

    /// The toast for a finished copy to `n` accounts.
    pub(super) fn copy_toast(&self, run: &Run, n: usize) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast::new(text, ToastKind::Failed, actions);
        match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => failed("Not copied: the game is running".into(), self.force_close_action()),
            Err(r) => failed(refusal_line(r, &label), vec![("Details", ToastAction::ShowResults)]),
            Ok(rep) if rep.op_failures() > 0 => {
                let first = rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default();
                failed(first, vec![("Details", ToastAction::ShowResults)])
            }
            Ok(rep) => {
                let s = if n == 1 { "" } else { "s" };
                Toast::new(format!("Copied to {n} account{s}{}", removed_suffix(rep)), ToastKind::Ok, Vec::new())
            }
        }
    }

    /// The toast for a finished "Back up now": what it did (see `backed_up_text`), or why not.
    pub(super) fn backup_toast(&self, run: &Run) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast::new(text, ToastKind::Failed, actions);
        match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => failed("Not backed up: the game is running".into(), self.force_close_action()),
            Err(r) => failed(refusal_line(r, &label), vec![("Details", ToastAction::ShowResults)]),
            Ok(rep) if rep.op_failures() > 0 => {
                let first = rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default();
                failed(first, vec![("Details", ToastAction::ShowResults)])
            }
            Ok(rep) => Toast::new(backed_up_text(rep), ToastKind::Ok, Vec::new()),
        }
    }

    /// The toast for a finished restore of `name`'s backup of `at`.
    pub(super) fn restore_toast(&self, run: &Run, name: &str, at: &str) -> Toast {
        let label = |a: &AccountId| self.accounts.label(a);
        let failed = |text: String, actions| Toast::new(text, ToastKind::Failed, actions);
        match &run.result {
            Err(Refusal::Sync(Refused::GameRunning)) => {
                // Only the phone can stop the game (root).
                let actions = if self.phone { vec![("Force close", ToastAction::ForceClose)] } else { Vec::new() };
                failed("Not restored: the game is running".into(), actions)
            }
            Err(r) => failed(refusal_line(r, &label), vec![("Details", ToastAction::ShowResults)]),
            Ok(rep) if rep.op_failures() > 0 => {
                let first = rep.lines.iter().find(|l| !l.ok).map(|l| line_text(l, &run.base, &label)).unwrap_or_default();
                failed(first, vec![("Details", ToastAction::ShowResults)])
            }
            Ok(rep) => Toast::new(format!("Restored {name} from {at}{}", removed_suffix(rep)), ToastKind::Ok, Vec::new()),
        }
    }

    /// A Failed toast for `run` (with Details) if it was refused or something in it failed;
    /// for the runs that have no toast of their own.
    pub(super) fn toast_failure(&mut self, run: &Run) {
        let label = |a: &AccountId| self.accounts.label(a);
        let text = match &run.result {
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
    use super::when_stamp;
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
