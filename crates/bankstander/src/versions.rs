//! Files read in a version bankstander doesn't know: the game wrote them after an update,
//! say. One that reads cleanly with the known layout (see `SwapFile::parse_any_version`,
//! `Prefs::parse_any_version`) is read; it is edited only once the user said to edit
//! that version anyway ("Continue"), an answer kept per file kind and version.

use std::io;
use std::path::Path;

pub use osrs_sync::{Format, Versions};

/// Where the answers are kept: in the settings folder (`settings::dir_for`), beside the
/// display settings.
const FILE: &str = "versions.txt";

/// The versions the user said to edit anyway, per format (see `osrs_sync::Versions`),
/// as kept in [`FILE`]: only their load and save. What they let be edited is osrs-sync's
/// rule (`Versions::check`), which the session asks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Accepted {
    versions: Versions,
    /// Lines this build doesn't read (a later build's formats): kept as they are.
    other: Vec<String>,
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

    /// The saved answers in `dir` (copied there once from `old_dir`, where earlier
    /// versions kept them: see `settings::read_moved`); a missing or unreadable file is
    /// none. A line this build doesn't read is kept for the next save, not used.
    pub fn load(dir: &Path, old_dir: &Path) -> Accepted {
        let Some(text) = crate::settings::read_moved(dir, old_dir, FILE) else { return Accepted::default() };
        let mut a = Accepted::default();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let parsed = line.split_once('=').and_then(|(k, v)| {
                let f = Format::ALL.into_iter().find(|f| f.key() == k.trim())?;
                let v = v.trim();
                (!v.is_empty()).then(|| (f, v.to_string()))
            });
            match parsed {
                Some((f, v)) => a.versions.insert(f, &v),
                None => a.other.push(line.to_string()),
            }
        }
        a
    }

    /// Saves the answers in `dir`, whole (see `osrs_sync::write_atomic`).
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let mut text: String = self.versions.iter().map(|(f, v)| format!("{}={v}\n", f.key())).collect();
        self.other.iter().for_each(|l| text.push_str(&format!("{l}\n")));
        osrs_sync::write_atomic(&dir.join(FILE), text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Continue" answers are kept beside the display settings: what is saved reads back;
    /// a missing or unreadable file is none.
    #[test]
    fn accepted_round_trips() {
        let dir = std::env::temp_dir().join(format!("bankstander-versions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let old = dir.join("old");
        assert_eq!(Accepted::load(&dir, &old), Accepted::default(), "missing");
        let mut a = Accepted::default();
        assert!(!a.versions().contains(Format::Swaps, "2"));
        a.versions_mut().insert(Format::Swaps, "2");
        a.versions_mut().insert(Format::Prefs, "6");
        a.versions_mut().insert(Format::Prefs, "6");
        assert!(a.versions().contains(Format::Swaps, "2") && a.versions().contains(Format::Prefs, "6"));
        assert!(!a.versions().contains(Format::Prefs, "2"), "per file kind");
        a.save(&dir).unwrap();
        assert_eq!(Accepted::load(&dir, &old), a);
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), "entryswaps=2\npreferences2=6\n");
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [FILE], "no temporary file is left");
        // A line of a later build's (another format) is not used, and kept when saved.
        std::fs::write(dir.join(FILE), "entryswaps=02\nbank=3\n").unwrap();
        let mut later = Accepted::load(&dir, &old);
        assert!(later.versions().contains(Format::Swaps, "2"), "02 is 2");
        assert!(!later.versions().contains(Format::Prefs, "3"));
        later.versions_mut().insert(Format::Prefs, "6");
        later.save(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), "entryswaps=02\npreferences2=6\nbank=3\n");
        std::fs::write(dir.join(FILE), [0xff, 0xfe]).unwrap();
        assert_eq!(Accepted::load(&dir, &old), Accepted::default(), "binary");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
