//! Files read in a version bankstander doesn't know: the game wrote them after an update,
//! say. One that reads cleanly with the known layout (see `SwapFile::parse_any_version`,
//! `Prefs::parse_any_version`) is read; it is edited only once the user said to edit
//! that version anyway ("Continue"), an answer kept per file kind and version.

use osrs_sync::settings::Doc;

pub use osrs_sync::{Format, Versions};

/// Before a file kind's key (`entryswaps`, `preferences2`) in the settings file: one
/// line per version said "Continue" to (`edit_version.entryswaps=2`). Shared by the phone
/// and the PC: it is about the files, which they share.
pub(crate) const KEY: &str = "edit_version.";

/// The versions the user said to edit anyway, per format (see `osrs_sync::Versions`),
/// as kept in the settings file (`crate::settings`). What they let be edited is
/// osrs-sync's rule (`Versions::check`), which the session asks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Accepted {
    versions: Versions,
}

impl Accepted {
    /// The answers, as osrs-sync checks a file against them.
    pub fn versions(&self) -> &Versions {
        &self.versions
    }

    /// The answers, to add one to.
    pub fn versions_mut(&mut self) -> &mut Versions {
        &mut self.versions
    }

    /// The answers kept in `d`. A format this build doesn't know (a later build's) is
    /// not read; its lines stay in the file.
    pub(crate) fn from_doc(d: &Doc) -> Accepted {
        let mut a = Accepted::default();
        for f in Format::ALL {
            for v in d.values(&format!("{KEY}{}", f.key())) {
                a.versions.insert(f, v);
            }
        }
        a
    }

    /// The change that saves the answers: each known format's versions.
    pub(crate) fn edits(&self) -> crate::settings::Edits {
        Format::ALL.into_iter().map(|f| (format!("{KEY}{}", f.key()), self.versions.iter().filter(|(g, _)| *g == f).map(|(_, v)| v.to_string()).collect())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Continue" answers are kept in the settings file: what is saved reads back; a line
    /// of a later build's format is not read, and stays.
    #[test]
    fn accepted_round_trips() {
        assert_eq!(Accepted::from_doc(&Doc::default()), Accepted::default(), "none");
        let mut a = Accepted::default();
        assert!(!a.versions().contains(Format::Swaps, "2"));
        a.versions_mut().insert(Format::Swaps, "2");
        a.versions_mut().insert(Format::Prefs, "6");
        a.versions_mut().insert(Format::Prefs, "6");
        assert!(a.versions().contains(Format::Swaps, "2") && a.versions().contains(Format::Prefs, "6"));
        assert!(!a.versions().contains(Format::Prefs, "2"), "per file kind");
        let mut d = Doc::parse("edit_version.bank=3\n");
        for (k, v) in a.edits() {
            d.set(&k, &v);
        }
        assert_eq!(Accepted::from_doc(&d), a);
        assert_eq!(d.render().lines().skip(1).collect::<Vec<_>>(), ["edit_version.bank=3", "edit_version.entryswaps=2", "edit_version.preferences2=6"]);
        assert!(Accepted::from_doc(&Doc::parse("edit_version.entryswaps=02\n")).versions().contains(Format::Swaps, "2"), "02 is 2");
    }
}
