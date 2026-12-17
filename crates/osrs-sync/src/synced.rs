//! The sync record: per account, the content hash of each game file and of its copy as
//! they were after the last pull, push, Save or Restore to the game of that file, in
//! `current/<key>/synced.txt`. Copy reads it to warn before it replaces changes made since
//! (see `ops::copy_conflicts`). A Save or Restore to the game writes the line of each file
//! whose game file and copy both hold the written bytes after it. A Save to a folder of
//! copies leaves it alone.
//!
//! One line per file: `<file name> <game hash> <copy hash>`, each hash 16 hex digits, or
//! `-` for a copy hash not known (a push from another account's copy to an account
//! without a line for that file). A record that is missing, can't be read or has any
//! line it doesn't understand counts as no record: nothing is warned about. A record that
//! can't be read is never written over: a run keeps it and says so. A damaged one (read,
//! but not understood) is moved aside by the next run that records, as
//! `synced.txt.damaged`, and a fresh record is started (see `ops::record_synced`).

use crate::fs::Fs;
use crate::layout::{AccountId, FileKind, Layout};
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

/// The record's file name in `current/<key>/`. It is not a game file: everything that
/// handles an account's files goes by `FileKind`, never by listing the folder.
pub const SYNCED_FILE: &str = "synced.txt";

/// A 64-bit FNV-1a hash of `b`.
pub fn content_hash(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, x| (h ^ u64::from(*x)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Which side of a sync has changed since the last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The game file (a push would replace it).
    Game,
    /// The copy in `current/<key>/` (a pull would replace it).
    Copy,
}

/// `account`'s `kind` file changed on `side` since the last sync, and the run would
/// replace it with something else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub account: AccountId,
    pub kind: FileKind,
    pub side: Side,
}

/// A file whose check failed: `why` it couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unchecked {
    pub account: AccountId,
    pub kind: FileKind,
    pub why: String,
}

/// What a conflict check found: the files changed since the last sync that the run would
/// replace, and the files it could not check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub conflicts: Vec<Conflict>,
    pub unchecked: Vec<Unchecked>,
}

impl Found {
    /// Nothing to say before the run.
    pub fn is_empty(&self) -> bool {
        self.conflicts.is_empty() && self.unchecked.is_empty()
    }
}

/// One file's line: the hashes after its last sync (`copy`: `None` when not known).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Synced {
    pub game: u64,
    pub copy: Option<u64>,
}

pub(crate) type Record = HashMap<FileKind, Synced>;

/// `a`'s record: `current/<key>/synced.txt`.
pub(crate) fn record_path(l: &Layout, a: &AccountId) -> PathBuf {
    l.current_copies(a).join(SYNCED_FILE)
}

/// Where a damaged record of `a` is moved aside: `current/<key>/synced.txt.damaged`.
pub(crate) fn damaged_path(l: &Layout, a: &AccountId) -> PathBuf {
    l.current_copies(a).join(format!("{SYNCED_FILE}.damaged"))
}

/// `a`'s record; empty when there is none, it can't be read or it is damaged.
pub(crate) fn read(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Record {
    fs.read(&record_path(l, a)).ok().and_then(|b| parse(&b)).unwrap_or_default()
}

/// `a`'s record before a run writes it: empty when there is none, an error when it can't
/// be read (only a read's `NotFound` is "none": every `Fs` says that only for a file that
/// is surely missing), and `InvalidData` when it is damaged (see [`damaged_path`]).
pub(crate) fn read_strict(fs: &dyn Fs, l: &Layout, a: &AccountId) -> io::Result<Record> {
    match fs.read(&record_path(l, a)) {
        Ok(b) => parse(&b).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "it is not a sync record")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Record::new()),
        Err(e) => Err(e),
    }
}

/// Writes `a`'s record (atomically, as every `Fs::write`).
pub(crate) fn write(fs: &dyn Fs, l: &Layout, a: &AccountId, r: &Record) -> io::Result<()> {
    fs.write(&record_path(l, a), format(r).as_bytes())
}

/// The record in `text`; `None` if any line isn't a known file with its two hashes, or a
/// file has two lines.
pub(crate) fn parse(text: &[u8]) -> Option<Record> {
    let text = std::str::from_utf8(text).ok()?;
    let hash = |s: &str| (s.len() == 16).then(|| u64::from_str_radix(s, 16).ok()).flatten();
    let mut r = Record::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let mut parts = line.split(' ');
        let (name, game, copy) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        let kind = FileKind::ALL.into_iter().find(|k| k.file_name() == name)?;
        let copy = if copy == "-" { None } else { Some(hash(copy)?) };
        if r.insert(kind, Synced { game: hash(game)?, copy }).is_some() {
            return None;
        }
    }
    Some(r)
}

/// `r` as the file holds it, in `FileKind::ALL` order.
pub(crate) fn format(r: &Record) -> String {
    let mut out = String::new();
    for k in FileKind::ALL {
        if let Some(s) = r.get(&k) {
            let copy = s.copy.map_or_else(|| "-".to_string(), |c| format!("{c:016x}"));
            out.push_str(&format!("{} {:016x} {copy}\n", k.file_name(), s.game));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_hash_is_fnv1a_64() {
        assert_eq!(content_hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(content_hash(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(content_hash(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn record_round_trips() {
        let mut r = Record::new();
        r.insert(FileKind::Preferences2, Synced { game: 1, copy: None });
        r.insert(FileKind::EntrySwaps, Synced { game: 0xabc, copy: Some(u64::MAX) });
        let text = format(&r);
        assert_eq!(text, "entryswaps.dat 0000000000000abc ffffffffffffffff\npreferences2.dat 0000000000000001 -\n");
        assert_eq!(parse(text.as_bytes()), Some(r));
        assert_eq!(parse(b""), Some(Record::new()));
    }

    #[test]
    fn damaged_lines_spoil_the_record() {
        for bad in [
            "entryswaps.dat 0000000000000abc\n",
            "entryswaps.dat 0000000000000abc 0000000000000abc x\n",
            "other.dat 0000000000000abc 0000000000000abc\n",
            "entryswaps.dat abc 0000000000000abc\n",
            "entryswaps.dat 000000000000zzzz 0000000000000abc\n",
            "entryswaps.dat 0000000000000abc 0000000000000abc\nentryswaps.dat 0000000000000abc -\n",
        ] {
            assert_eq!(parse(bad.as_bytes()), None, "{bad:?}");
        }
        assert_eq!(parse(&[0xff, 0xfe]), None);
    }
}
