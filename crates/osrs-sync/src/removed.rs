//! Accounts removed from the app (reversible): `<sync folder>/removed-accounts.txt`, one
//! account key per line. Pull, Push and the status leave them out; nothing of theirs is
//! deleted. The file lives in the sync folder, so the choice survives a reinstall.

use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;

use crate::fs::Fs;
use crate::layout::{AccountId, Layout};

/// Where the removed keys are kept, or `None` when no sync folder is known (the desktop
/// before one is chosen): then none are removed.
fn file(l: &Layout) -> Option<PathBuf> {
    (!l.sync_dir.as_os_str().is_empty()).then(|| l.sync_dir.join("removed-accounts.txt"))
}

/// The removed accounts. A missing file means none; lines that aren't account keys, and a
/// leading byte order mark, are ignored. Any other failed read is an error, never "none":
/// only a read that says the file is not there (`NotFound`) counts as missing.
pub fn try_read(fs: &dyn Fs, l: &Layout) -> io::Result<BTreeSet<AccountId>> {
    let Some(p) = file(l) else { return Ok(BTreeSet::new()) };
    let bytes = match fs.read(&p) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(e) => return Err(e),
    };
    // A byte order mark (an editor's "UTF-8 with BOM") is not part of the first key.
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.trim_start_matches('\u{feff}').lines().filter_map(|k| AccountId::from_key(k.trim())).collect())
}

/// The removed accounts; none if the file is missing or can't be read.
pub fn read(fs: &dyn Fs, l: &Layout) -> BTreeSet<AccountId> {
    try_read(fs, l).unwrap_or_default()
}

/// Writes `set` as the removed accounts: their keys sorted, one per line, each ending in a
/// newline. No accounts writes an empty file (the `Fs` deletes only folders).
pub fn write(fs: &dyn Fs, l: &Layout, set: &BTreeSet<AccountId>) -> io::Result<()> {
    let p = file(l).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no sync folder chosen"))?;
    let mut keys: Vec<String> = set.iter().map(AccountId::key).collect();
    keys.sort();
    let text: String = keys.into_iter().map(|k| k + "\n").collect();
    fs.create_dir_all(&l.sync_dir)?;
    fs.write(&p, text.as_bytes())
}

/// Adds (`removed`) or takes out `a` in the file, keeping the others. Refused, with the
/// file as it was, if it can't be read or written.
pub fn set_removed(fs: &dyn Fs, l: &Layout, a: &AccountId, removed: bool) -> io::Result<()> {
    let mut set = try_read(fs, l)?;
    if removed {
        set.insert(a.clone());
    } else {
        set.remove(a);
    }
    write(fs, l, &set)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::tests::{a, b, c, layout, norm, pc_a};
    use crate::fs::MemFs;

    fn path(l: &Layout) -> String {
        norm(&l.sync_dir.join("removed-accounts.txt"))
    }

    #[test]
    fn removed_round_trip_ignores_junk() {
        let fs = MemFs::new();
        let l = layout();
        assert!(read(&fs, &l).is_empty(), "a missing file: none removed");
        fs.put(&path(&l), format!("junk\n{}\r\n\n  {}  \nu1-12\nu0-\n", c().key(), b().key()).as_bytes());
        assert_eq!(read(&fs, &l), BTreeSet::from([b(), c()]));
        // Written back sorted by key, one per line; the junk is dropped.
        let set = BTreeSet::from([pc_a(), c(), a()]);
        write(&fs, &l, &set).unwrap();
        let mut keys = vec![a().key(), c().key(), pc_a().key()];
        keys.sort();
        assert_eq!(String::from_utf8(fs.get(&path(&l)).unwrap()).unwrap(), format!("{}\n", keys.join("\n")));
        assert_eq!(read(&fs, &l), set);
        // Adding and taking out one keeps the rest.
        set_removed(&fs, &l, &b(), true).unwrap();
        set_removed(&fs, &l, &c(), false).unwrap();
        assert_eq!(read(&fs, &l), BTreeSet::from([a(), b(), pc_a()]));
        // None left: an empty file.
        write(&fs, &l, &BTreeSet::new()).unwrap();
        assert_eq!(fs.get(&path(&l)).unwrap(), b"");
        assert!(read(&fs, &l).is_empty());
    }

    /// A file saved by an editor that writes a UTF-8 byte order mark keeps its first line.
    #[test]
    fn removed_ignores_a_bom() {
        let fs = MemFs::new();
        let l = layout();
        fs.put(&path(&l), format!("\u{feff}{}\r\n{}\r\n", a().key(), b().key()).as_bytes());
        assert_eq!(read(&fs, &l), BTreeSet::from([a(), b()]));
    }

    #[test]
    fn write_fails_and_changes_nothing() {
        let fs = MemFs::new();
        let l = layout();
        fs.put(&path(&l), format!("{}\n", a().key()).as_bytes());
        fs.fail_writes_under(&norm(&l.sync_dir));
        assert!(set_removed(&fs, &l, &b(), true).is_err());
        assert_eq!(read(&fs, &l), BTreeSet::from([a()]));
        // No sync folder known: none removed, and nothing can be written.
        let mut none = layout();
        none.sync_dir = PathBuf::new();
        assert!(read(&fs, &none).is_empty());
        assert!(write(&fs, &none, &BTreeSet::from([a()])).is_err());
    }

    /// A read that fails (root refused, say) is not a missing file: the removed set is
    /// unknown, so nothing is written over it.
    #[test]
    fn failed_read_is_not_missing() {
        let fs = MemFs::new();
        let l = layout();
        fs.put(&path(&l), format!("{}\n", a().key()).as_bytes());
        // As under su: the stat fails too, and that is an error, not a missing file.
        fs.fail_reads_under(&norm(&l.sync_dir));
        assert!(fs.info(&l.sync_dir.join("removed-accounts.txt")).is_err());
        assert!(try_read(&fs, &l).is_err());
        assert!(set_removed(&fs, &l, &b(), true).is_err());
        assert!(set_removed(&fs, &l, &a(), false).is_err());
        assert_eq!(fs.get(&path(&l)).unwrap(), format!("{}\n", a().key()).as_bytes(), "not written");
    }
}
