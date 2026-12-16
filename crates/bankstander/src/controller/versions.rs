//! Files in a version bankstander doesn't know (see `crate::versions`): the question to
//! edit them anyway, its answers, and what a read-only file stops. The session itself
//! refuses every edit of a read-only file and never writes one; here a copy or a restore
//! of its account is refused too, whatever button started it.

use super::*;
use crate::versions::Format;

/// The question about the open session's files of `format` read in `version`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VersionAsk {
    pub(crate) format: Format,
    pub(crate) version: String,
}

impl VersionAsk {
    pub(crate) const TITLE: &'static str = "Unknown file version";

    /// The question's lines.
    pub(crate) fn lines(&self) -> Vec<String> {
        vec![
            format!("This {} is version {}; Bankstander knows version {}.", self.format.name(), self.version, self.format.known()),
            "It reads cleanly. Edit it anyway?".into(),
            "A backup is made before every save.".into(),
        ]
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
            let ask = VersionAsk { format: Format::of(k), version: s.read_only(k)? };
            (!self.declined.contains(&ask)).then_some(ask)
        })
    }

    /// The question was answered: "Continue" (`edit`) is kept for this file kind and
    /// version, now and in later runs, and the open session's files of it can be edited;
    /// "Not now" leaves them read only, and isn't asked again in this run.
    pub(crate) fn version_answered(&mut self, ws: &mut Option<Workspace>, ask: VersionAsk, edit: bool) {
        if !edit {
            if !self.declined.contains(&ask) {
                self.declined.push(ask);
            }
            return;
        }
        self.declined.retain(|d| *d != ask);
        self.accepted.insert(ask.format, &ask.version);
        if let Err(e) = self.accepted.save(&self.fonts_dir) {
            log::warn!("saving the file versions to edit failed: {e}");
            // It holds for this run; the next asks again, and says why now.
            let text = format!("Kept until the app closes: versions.txt could not be saved ({e})");
            self.toasts.push(Toast::new(text, ToastKind::Failed, Vec::new()));
        }
        if let Some(w) = ws {
            w.session.set_accepted(&self.accepted);
        }
    }

    /// What a tap on an edit control of `kind`, read only, shows: why, and "Edit anyway…".
    pub(crate) fn read_only_toast(&self, ws: &Option<Workspace>, kind: FileKind) -> Option<Toast> {
        let ReadOnly { ask, .. } = self.read_only_note(ws, &[kind])?;
        let text = format!("Read only: {} is version {}.", kind.file_name(), ask.version);
        Some(Toast::new(text, ToastKind::Ok, vec![("Edit anyway…", ToastAction::EditAnyway(ask))]))
    }

    /// "Edit anyway…" on a read-only strip: the question is asked again.
    pub(crate) fn ask_version_again(&mut self, ask: &VersionAsk) {
        self.declined.retain(|d| d != ask);
    }

    /// What the strip of a screen showing `kinds` says when one of them is read only.
    pub(crate) fn read_only_note(&self, ws: &Option<Workspace>, kinds: &[FileKind]) -> Option<ReadOnly> {
        let s = &ws.as_ref()?.session;
        kinds.iter().find_map(|&k| {
            let version = s.read_only(k)?;
            let format = Format::of(k);
            let text = format!("Read only: {} is version {version}; Bankstander knows version {}.", k.file_name(), format.known());
            Some(ReadOnly { text, ask: VersionAsk { format, version } })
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
