//! Files in a version bankstander doesn't know (see `crate::versions`): the question to
//! edit them anyway, its answers, and what a read-only file stops. The session itself
//! refuses every edit of a read-only file and never writes one; here a copy or a restore
//! of its account is refused too, whatever button started it.

use super::*;
use crate::versions::Format;

/// The question about the open session's `kind` file, of `format`, read in `version`;
/// `account` names the open session as the session bar does. The answer holds for the
/// format and version (see [`VersionAsk::answer`]), whichever file and account asked.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VersionAsk {
    pub(crate) kind: FileKind,
    pub(crate) format: Format,
    pub(crate) version: String,
    pub(crate) account: String,
}

impl VersionAsk {
    pub(crate) const TITLE: &'static str = "Unknown file version";

    /// The question's lines: which file, and what each answer does.
    pub(crate) fn lines(&self) -> Vec<String> {
        let (file, v) = (self.kind.file_name(), &self.version);
        vec![
            format!("{file} in {} is version {v}; Bankstander knows version {}.", self.account, self.format.known()),
            "It reads cleanly. A backup is made before every save.".into(),
            format!("Continue: every account's {} in version {v} can be edited, now and later.", self.format.name()),
            "Not now: read only until you choose Edit anyway…".into(),
        ]
    }

    /// What an answer holds for: the format and the version.
    pub(crate) fn answer(&self) -> (Format, String) {
        (self.format, self.version.clone())
    }
}

/// What the read-only strip of a screen says, and which question its button asks again.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ReadOnly {
    pub(crate) text: String,
    pub(crate) ask: VersionAsk,
}

impl Controller {
    /// The question about a file of the open session read in a version bankstander doesn't
    /// know, not accepted and not answered "Not now" in this run; the first such file's.
    pub(crate) fn version_ask(&self, ws: &Option<Workspace>) -> Option<VersionAsk> {
        let s = &ws.as_ref()?.session;
        FileKind::ALL.into_iter().find_map(|k| {
            let ask = VersionAsk { kind: k, format: Format::of(k), version: s.read_only(k)?, account: self.open_label(ws) };
            (!self.declined.contains(&ask.answer())).then_some(ask)
        })
    }

    /// The question was answered: "Continue" (`edit`) is kept for this file kind and
    /// version, now and in later runs, and the open session's files of it can be edited;
    /// "Not now" leaves them read only, and isn't asked again in this run.
    pub(crate) fn version_answered(&mut self, ws: &mut Option<Workspace>, ask: VersionAsk, edit: bool, out: &mut Outcome) {
        let answer = ask.answer();
        if !edit {
            if !self.declined.contains(&answer) {
                self.declined.push(answer);
            }
            return;
        }
        self.declined.retain(|d| *d != answer);
        self.accepted.versions_mut().insert(ask.format, &ask.version);
        // Saved off the UI thread; a write that fails says so (see `poll_job`), and the
        // answer holds for this run.
        self.save_settings(self.accepted.edits());
        if let Some(w) = ws {
            w.session.set_versions(self.accepted.versions());
        }
        self.apply_held(ws, out);
    }

    /// Drafted edits a restore held back as read only (see `Keeper::hold`) go into the
    /// open session once their file can be edited (I2): as a draft restore puts them,
    /// merged with the file as read now where the draft holds its opened-from bytes. Until
    /// then (and if they still can't be applied) they stay held, in every draft written.
    pub(super) fn apply_held(&self, ws: &mut Option<Workspace>, out: &mut Outcome) {
        let Some(w) = ws.as_mut() else { return };
        let Some(held) = self.drafts.held_of(&w.session.source) else { return };
        let drafts::Found::Ready { apply, .. } = drafts::check(&held, &w.session) else { return };
        let bad = drafts::restore(&held, &mut w.session, &apply);
        let applied: Vec<FileKind> = apply.into_iter().filter(|k| !bad.contains(k)).collect();
        if applied.is_empty() {
            return;
        }
        let w = ws.as_ref().expect("open");
        self.drafts.release(w, self.draft_title(w), &applied);
        out.reloaded.extend(applied);
    }

    /// What a tap on an edit control of `kind`, read only, shows: why, and "Edit anyway…".
    pub(crate) fn read_only_toast(&self, ws: &Option<Workspace>, kind: FileKind) -> Option<Toast> {
        let ReadOnly { ask, .. } = self.read_only_note(ws, &[kind])?;
        let text = format!("Read only: {} is version {}.", kind.file_name(), ask.version);
        Some(Toast::new(text, ToastKind::Ok, vec![("Edit anyway…", ToastAction::EditAnyway(ask))]))
    }

    /// "Edit anyway…" on a read-only strip: the question is asked again.
    pub(crate) fn ask_version_again(&mut self, ask: &VersionAsk) {
        self.declined.retain(|d| *d != ask.answer());
    }

    /// What the strip of a screen showing `kinds` says when one of them is read only.
    pub(crate) fn read_only_note(&self, ws: &Option<Workspace>, kinds: &[FileKind]) -> Option<ReadOnly> {
        let s = &ws.as_ref()?.session;
        kinds.iter().find_map(|&k| {
            let version = s.read_only(k)?;
            let format = Format::of(k);
            let text = format!("Read only: {} is version {version}; Bankstander knows version {}.", k.file_name(), format.known());
            Some(ReadOnly { text, ask: VersionAsk { kind: k, format, version, account: self.open_label(ws) } })
        })
    }

    /// Why a run on `accounts` can't go on while the open session is read only (one of
    /// them is its account, and one of its files is read only).
    pub(super) fn read_only_refusal(&self, ws: &Option<Workspace>, accounts: &[AccountId]) -> Option<Refusal> {
        let w = ws.as_ref()?;
        let a = accounts.iter().find(|a| Self::open_for(ws, a).is_some() || Self::is_game_of(w, a))?;
        let (kind, version) = FileKind::ALL.into_iter().find_map(|k| Some((k, w.session.read_only(k)?)))?;
        Some(Refusal::ReadOnly { name: self.accounts.label(a), file: kind.file_name(), version })
    }
}
