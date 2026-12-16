//! Files read in a version bankstander doesn't know: the game wrote them after an update,
//! say. One that reads cleanly with the known layout (see `SwapFile::parse_any_version`,
//! `Prefs::parse_any_version`) is read; it is edited only once the user said to edit
//! that version anyway ("Continue"), an answer kept per file kind and version.

use std::io;
use std::path::Path;

use osrs_formats::{Prefs, SwapFile};
use osrs_sync::FileKind;

/// Where the answers are kept, beside the display settings.
const FILE: &str = "versions.txt";

/// A file format: the menu swap files (both share one answer) or preferences2.dat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Swaps,
    Prefs,
}

impl Format {
    pub fn of(kind: FileKind) -> Format {
        match kind {
            FileKind::EntrySwaps | FileKind::EntrySwapsAlt => Format::Swaps,
            FileKind::Preferences2 => Format::Prefs,
        }
    }

    /// The version Bankstander knows.
    pub fn known(self) -> String {
        match self {
            Format::Swaps => SwapFile::VERSION.to_string(),
            Format::Prefs => Prefs::VERSION.to_string(),
        }
    }

    /// How the question names a file of it.
    pub fn name(self) -> &'static str {
        match self {
            Format::Swaps => "menu swap file",
            Format::Prefs => "preferences2.dat",
        }
    }

    /// Its key in the answers file.
    fn key(self) -> &'static str {
        match self {
            Format::Swaps => "entryswaps",
            Format::Prefs => "preferences2",
        }
    }
}

/// The versions the user said to edit anyway, per format.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Accepted(Vec<(Format, String)>);

impl Accepted {
    pub fn contains(&self, f: Format, version: &str) -> bool {
        self.0.iter().any(|(g, v)| *g == f && v == version)
    }

    pub fn insert(&mut self, f: Format, version: &str) {
        if !self.contains(f, version) {
            self.0.push((f, version.to_string()));
        }
    }

    /// The saved answers in `dir`; a missing or garbled file is none.
    pub fn load(dir: &Path) -> Accepted {
        let Ok(text) = std::fs::read_to_string(dir.join(FILE)) else { return Accepted::default() };
        let mut a = Accepted::default();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let parsed = line.split_once('=').and_then(|(k, v)| {
                let f = [Format::Swaps, Format::Prefs].into_iter().find(|f| f.key() == k.trim())?;
                let v = v.trim();
                (!v.is_empty()).then(|| (f, v.to_string()))
            });
            match parsed {
                Some((f, v)) => a.insert(f, &v),
                None => return Accepted::default(),
            }
        }
        a
    }

    /// Saves the answers in `dir`, whole (see `osrs_sync::write_atomic`).
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let text: String = self.0.iter().map(|(f, v)| format!("{}={v}\n", f.key())).collect();
        osrs_sync::write_atomic(&dir.join(FILE), text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_of_the_files() {
        assert_eq!(Format::of(FileKind::EntrySwaps), Format::Swaps);
        assert_eq!(Format::of(FileKind::EntrySwapsAlt), Format::Swaps, "both swap files share one answer");
        assert_eq!(Format::of(FileKind::Preferences2), Format::Prefs);
        assert_eq!((Format::Swaps.known(), Format::Prefs.known()), ("1".to_string(), "5".to_string()));
    }

    /// "Continue" answers are kept beside the display settings: what is saved reads back;
    /// a missing or garbled file is none.
    #[test]
    fn accepted_round_trips() {
        let dir = std::env::temp_dir().join(format!("bankstander-versions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Accepted::load(&dir), Accepted::default(), "missing");
        let mut a = Accepted::default();
        assert!(!a.contains(Format::Swaps, "2"));
        a.insert(Format::Swaps, "2");
        a.insert(Format::Prefs, "6");
        a.insert(Format::Prefs, "6");
        assert!(a.contains(Format::Swaps, "2") && a.contains(Format::Prefs, "6"));
        assert!(!a.contains(Format::Prefs, "2"), "per file kind");
        a.save(&dir).unwrap();
        assert_eq!(Accepted::load(&dir), a);
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), "entryswaps=2\npreferences2=6\n");
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [FILE], "no temporary file is left");
        std::fs::write(dir.join(FILE), "entryswaps=2\nbank=3\n").unwrap();
        assert_eq!(Accepted::load(&dir), Accepted::default(), "garbled");
        std::fs::write(dir.join(FILE), [0xff, 0xfe]).unwrap();
        assert_eq!(Accepted::load(&dir), Accepted::default(), "binary");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
