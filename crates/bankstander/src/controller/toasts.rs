//! The toasts finished jobs show: how a save, a copy or a restore went, and the Failed
//! toast of a run that has none of its own.

use super::*;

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
        Toast::new(text, ToastKind::Ok, actions)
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
            Ok(_) => {
                let s = if n == 1 { "" } else { "s" };
                Toast::new(format!("Copied to {n} account{s}"), ToastKind::Ok, Vec::new())
            }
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
            Ok(_) => Toast::new(format!("Restored {name} from {at}"), ToastKind::Ok, Vec::new()),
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
