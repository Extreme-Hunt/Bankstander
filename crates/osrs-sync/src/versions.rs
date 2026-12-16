//! Game files in a version bankstander doesn't know: the game wrote them after an
//! update, say. Such a file is read to be written, or written over, only once the user
//! said to edit that version anyway ([`Versions`]), and only when it reads cleanly: it
//! parses with the known layout and writes back to exactly its bytes (see
//! `SwapFile::parse_any_version`, `Prefs::parse_any_version`).

use crate::layout::FileKind;
use osrs_formats::{Prefs, SwapFile};

/// A file format: the menu swap files (both share one answer) or preferences2.dat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Swaps,
    Prefs,
}

impl Format {
    pub const ALL: [Format; 2] = [Format::Swaps, Format::Prefs];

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

    /// Its key where the answers are kept.
    pub fn key(self) -> &'static str {
        match self {
            Format::Swaps => "entryswaps",
            Format::Prefs => "preferences2",
        }
    }
}

/// The version `data`, a `kind` file, says it is: a swap file's first line, a
/// preferences2.dat's first byte (empty: none). Nothing else is read.
pub fn version_of(kind: FileKind, data: &[u8]) -> String {
    match Format::of(kind) {
        Format::Swaps => SwapFile::version_of(data),
        Format::Prefs => Prefs::version_of(data).map(|v| v.to_string()).unwrap_or_default(),
    }
}

/// Whether `a` and `b` are one version: as numbers when both are ("02" is "2"), else as
/// text.
pub fn same_version(a: &str, b: &str) -> bool {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Whether `data`, a `kind` file, is in a version Bankstander knows (see
/// [`same_version`]).
pub fn is_known(kind: FileKind, data: &[u8]) -> bool {
    same_version(&version_of(kind, data), &Format::of(kind).known())
}

/// Whether `data`, a `kind` file, reads cleanly in its version, whatever that is.
pub fn reads_cleanly(kind: FileKind, data: &[u8]) -> bool {
    match Format::of(kind) {
        Format::Swaps => SwapFile::parse_any_version(data).is_ok(),
        Format::Prefs => Prefs::parse_any_version(data).is_ok(),
    }
}

/// Why a file in a version bankstander doesn't know can't be used: its version, and
/// whether it reads cleanly (one that doesn't is never used, whatever the answers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unusable {
    pub version: String,
    pub clean: bool,
}

/// The versions the user said to edit anyway ("Continue"), per format, beyond the ones
/// Bankstander knows. None by default: then only known versions are used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Versions(Vec<(Format, String)>);

impl Versions {
    pub fn contains(&self, f: Format, version: &str) -> bool {
        self.0.iter().any(|(g, v)| *g == f && same_version(v, version))
    }

    pub fn insert(&mut self, f: Format, version: &str) {
        if !self.contains(f, version) {
            self.0.push((f, version.to_string()));
        }
    }

    /// Each format and version, in the order they were given.
    pub fn iter(&self) -> impl Iterator<Item = &(Format, String)> {
        self.0.iter()
    }

    /// Whether `data`, a `kind` file, may be read to be written, or written over: its
    /// version is known, or it is one of these and the file reads cleanly.
    pub fn check(&self, kind: FileKind, data: &[u8]) -> Result<(), Unusable> {
        if is_known(kind, data) {
            return Ok(());
        }
        let version = version_of(kind, data);
        let clean = reads_cleanly(kind, data);
        if clean && self.contains(Format::of(kind), &version) {
            return Ok(());
        }
        Err(Unusable { version, clean })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SWAPS_V2: &[u8] = b"2\nAltar,Pray-at\n";

    fn prefs(version: u8) -> Vec<u8> {
        let mut b = Prefs::parse(crate::accounts::tests::PREFS_U0).unwrap().to_bytes().unwrap();
        b[0] = version;
        b
    }

    #[test]
    fn formats_of_the_files() {
        assert_eq!(Format::of(FileKind::EntrySwaps), Format::Swaps);
        assert_eq!(Format::of(FileKind::EntrySwapsAlt), Format::Swaps, "both swap files share one answer");
        assert_eq!(Format::of(FileKind::Preferences2), Format::Prefs);
        assert_eq!((Format::Swaps.known(), Format::Prefs.known()), ("1".to_string(), "5".to_string()));
    }

    /// Versions are numbers where both are: "02" is "2".
    #[test]
    fn versions_compare_as_numbers() {
        assert!(same_version("2", "02") && same_version("6", "6"));
        assert!(!same_version("2", "3") && !same_version("2", "2a") && !same_version("", "0"));
        let mut v = Versions::default();
        v.insert(Format::Swaps, "02");
        assert!(v.contains(Format::Swaps, "2"));
        v.insert(Format::Swaps, "2");
        assert_eq!(v.iter().count(), 1, "one answer");
        assert!(!v.contains(Format::Prefs, "2"), "per format");
    }

    /// A known version is used as it is; another only once accepted, and only when it
    /// reads cleanly.
    #[test]
    fn check_needs_an_answer_and_a_clean_read() {
        let none = Versions::default();
        let mut yes = Versions::default();
        yes.insert(Format::Swaps, "2");
        yes.insert(Format::Prefs, "6");
        assert_eq!(none.check(FileKind::EntrySwaps, b"1\nA,B\n"), Ok(()));
        assert_eq!(none.check(FileKind::EntrySwaps, b"01\nA,B\n"), Ok(()), "01 is 1");
        assert_eq!(none.check(FileKind::Preferences2, &prefs(5)), Ok(()));
        assert_eq!(none.check(FileKind::EntrySwapsAlt, SWAPS_V2), Err(Unusable { version: "2".into(), clean: true }));
        assert_eq!(yes.check(FileKind::EntrySwapsAlt, SWAPS_V2), Ok(()));
        assert_eq!(none.check(FileKind::Preferences2, &prefs(6)), Err(Unusable { version: "6".into(), clean: true }));
        assert_eq!(yes.check(FileKind::Preferences2, &prefs(6)), Ok(()));
        let mut unclean = prefs(6);
        unclean.extend([0, 1]);
        assert_eq!(yes.check(FileKind::Preferences2, &unclean), Err(Unusable { version: "6".into(), clean: false }));
        assert_eq!(yes.check(FileKind::EntrySwaps, b"2\r\nA,B\r\n"), Err(Unusable { version: "2".into(), clean: false }));
    }
}
