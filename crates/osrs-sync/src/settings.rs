//! Every user setting, in one file: `<sync folder>/settings.txt`, so they survive a
//! reinstall and a cleared cache, and the phone and the PC share what they should.
//!
//! One `key=value` per line, read the same tolerant way by every build ([`Doc`]): a key
//! may repeat (a list), a line starting with `#`, a line without `=` and a key this build
//! doesn't read are kept, as they are and in order, when the file is written again. What a
//! key's value means is its owner's: `removed` (the removed accounts), `retention` ("Keep
//! backups") and the editor's own (its Display settings, the file versions to edit, the
//! account opened last). A bad value is its owner's default and changes nothing else.
//!
//! Writes go through the `Fs` the sync folder uses (root on the phone), whole and
//! atomically, after a strict read ([`update`]): a file that can't be read is never
//! written over.

use std::io;
use std::path::Path;
use std::sync::Mutex;

use crate::fs::Fs;
use crate::layout::Layout;

/// The settings file's name, in the sync folder.
pub const FILE: &str = "settings.txt";

/// The first line of the file as written: what it is, for someone who opens it.
const HEADER: &str = "# bankstander settings: one key=value per line. A line this build doesn't read is kept as it is.";

/// One write at a time in this process (the app's settings writer and a job's "Remove
/// from list" both read, change and write the whole file).
static WRITING: Mutex<()> = Mutex::new(());

/// The settings file as read: its lines, the header and blank lines left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Doc {
    lines: Vec<String>,
}

/// A line's key and value, both trimmed; `None` for a comment or a line without `=`.
fn entry(line: &str) -> Option<(&str, &str)> {
    if line.trim_start().starts_with('#') {
        return None;
    }
    let (k, v) = line.split_once('=')?;
    Some((k.trim(), v.trim()))
}

impl Doc {
    /// Reads `text`: never fails (a byte order mark is not part of the first line).
    pub fn parse(text: &str) -> Doc {
        let lines = text.trim_start_matches('\u{feff}').lines().filter(|l| !l.trim().is_empty() && l.trim() != HEADER);
        Doc { lines: lines.map(str::to_string).collect() }
    }

    /// The file's text: the header, then every line, each ending in a newline.
    pub fn render(&self) -> String {
        std::iter::once(HEADER).chain(self.lines.iter().map(String::as_str)).flat_map(|l| [l, "\n"]).collect()
    }

    /// Whether it holds no line at all.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The values of `key`, in order (a list's items; one for most keys).
    pub fn values(&self, key: &str) -> Vec<&str> {
        self.lines.iter().filter_map(|l| entry(l).filter(|(k, _)| *k == key).map(|(_, v)| v)).collect()
    }

    /// The first value of `key`.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().find_map(|l| entry(l).filter(|(k, _)| *k == key).map(|(_, v)| v))
    }

    /// Whether `key` has a line.
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Every key, once each, in the order they first come.
    pub fn keys(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = Vec::new();
        for (k, _) in self.lines.iter().filter_map(|l| entry(l)) {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        keys
    }

    /// Makes `values` the values of `key`: a line each, where the key's first line was
    /// (else at the end); no values takes the key out. A line break in a value would make
    /// another line, so it becomes a space.
    pub fn set<S: AsRef<str>>(&mut self, key: &str, values: &[S]) {
        let at = self.lines.iter().position(|l| entry(l).is_some_and(|(k, _)| k == key)).unwrap_or(self.lines.len());
        // No line of the key comes before `at`, so taking them out leaves it in place.
        self.lines.retain(|l| !entry(l).is_some_and(|(k, _)| k == key));
        let new = values.iter().map(|v| format!("{key}={}", v.as_ref().replace(['\r', '\n'], " ").trim()));
        self.lines.splice(at..at, new);
    }

    /// Gives each key of `other` that this lacks `other`'s values (the keys it has keep
    /// theirs): how settings kept elsewhere join this file without overriding it.
    pub fn fill_from(&mut self, other: &Doc) {
        for k in other.keys() {
            if !self.has(k) {
                self.set(k, &other.values(k));
            }
        }
    }
}

/// A settings file's text: lossy UTF-8, without a byte order mark (an editor's "UTF-8
/// with BOM").
pub fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_string()
}

/// The settings file in `dir`, strictly: `None` when it is missing, an error when it
/// can't be read (never "missing").
pub fn read_file(fs: &dyn Fs, dir: &Path) -> io::Result<Option<Doc>> {
    match fs.read(&dir.join(FILE)) {
        Ok(bytes) => Ok(Some(Doc::parse(&String::from_utf8_lossy(&bytes)))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The settings kept in `dir`: its `settings.txt` (none while it is missing). Strict: a
/// file that can't be read is an error.
pub fn read_in(fs: &dyn Fs, dir: &Path) -> io::Result<Doc> {
    Ok(read_file(fs, dir)?.unwrap_or_default())
}

/// The settings in the sync folder ([`read_in`]); none when no sync folder is known.
pub fn read(fs: &dyn Fs, l: &Layout) -> io::Result<Doc> {
    if !l.has_sync_dir() {
        return Ok(Doc::default());
    }
    read_in(fs, &l.sync_dir)
}

/// Changes the settings in `dir` with `f` and writes the file, whole and atomically
/// (`Fs::write`); returns them as written. The file is read strictly first, afresh: if it
/// can't be read nothing is written. A file that didn't change is not written again, and
/// none is made for nothing at all.
pub fn update_in(fs: &dyn Fs, dir: &Path, f: impl FnOnce(&mut Doc)) -> io::Result<Doc> {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let path = dir.join(FILE);
    // Another writer may have changed it since this job read it.
    fs.forget(&path);
    let mut doc = read_file(fs, dir)?.unwrap_or_default();
    let before = doc.clone();
    f(&mut doc);
    if doc != before {
        fs.create_dir_all(dir)?;
        fs.write(&path, doc.render().as_bytes())?;
    }
    Ok(doc)
}

/// [`update_in`] of the sync folder; refused (`NotFound`) when none is known.
pub fn update(fs: &dyn Fs, l: &Layout, f: impl FnOnce(&mut Doc)) -> io::Result<Doc> {
    if !l.has_sync_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no sync folder chosen"));
    }
    update_in(fs, &l.sync_dir, f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::tests::{a, layout, norm};
    use crate::fs::MemFs;
    use crate::retention::Keep;
    use std::path::PathBuf;

    fn at(l: &Layout, name: &str) -> String {
        norm(&l.sync_dir.join(name))
    }

    fn text(fs: &MemFs, l: &Layout) -> String {
        String::from_utf8(fs.get(&at(l, FILE)).expect("settings.txt")).unwrap()
    }

    /// Lines this build doesn't read (a later build's key, a comment, a line without
    /// `=`) are kept, as they are and in order, when a known key is written.
    #[test]
    fn unknown_lines_are_kept() {
        let mut d = Doc::parse("\u{feff}theme=dark\n# a note\njunk line\nkeep_backups=forever\n\nlater.key = x \n");
        assert_eq!(d.get("later.key"), Some("x"));
        d.set("keep_backups", &["last 9"]);
        d.set("pc.font", &["noto_sans"]);
        assert_eq!(d.render(), format!("{HEADER}\ntheme=dark\n# a note\njunk line\nkeep_backups=last 9\nlater.key = x \npc.font=noto_sans\n"));
        assert_eq!(Doc::parse(&d.render()), d, "the header is not read as a line");
    }

    /// A list keeps its place; no values takes its lines out; a line break can't make a
    /// line of its own.
    #[test]
    fn lists_and_values() {
        let mut d = Doc::parse("a=1\nremoved_account=x\nb=2\nremoved_account=y\n");
        assert_eq!(d.values("removed_account"), ["x", "y"]);
        d.set("removed_account", &["z", "w"]);
        assert_eq!(d.render(), format!("{HEADER}\na=1\nremoved_account=z\nremoved_account=w\nb=2\n"));
        d.set::<&str>("removed_account", &[]);
        d.set("b", &["two\nc=3"]);
        assert_eq!(d.render(), format!("{HEADER}\na=1\nb=two c=3\n"));
        let mut e = d.clone();
        e.fill_from(&Doc::parse("a=9\nn=1\nn=2\n"));
        assert_eq!(e.render(), format!("{HEADER}\na=1\nb=two c=3\nn=1\nn=2\n"), "only the keys it lacks");
    }

    /// A file that can't be read is never written over.
    #[test]
    fn nothing_is_written_over_an_unread_file() {
        let fs = MemFs::new();
        let l = layout();
        fs.put(&at(&l, FILE), b"pc.font=noto_sans\n");
        fs.fail_reads_under(&at(&l, FILE));
        assert!(update(&fs, &l, |d| d.set("pc.font", &["runescape"])).is_err());
        assert!(crate::retention::write(&fs, &l, Keep::Last(9)).is_err());
        assert_eq!(fs.get(&at(&l, FILE)).unwrap(), b"pc.font=noto_sans\n");
    }

    /// Nothing to keep: no file is made.
    #[test]
    fn no_file_for_nothing() {
        let fs = MemFs::new();
        let l = layout();
        update(&fs, &l, |_| {}).unwrap();
        assert!(fs.get(&at(&l, FILE)).is_none());
        let mut none = layout();
        none.sync_dir = PathBuf::new();
        assert!(update(&fs, &none, |d| d.set("x", &["1"])).is_err(), "no sync folder");
        assert!(read(&fs, &none).unwrap().is_empty());
    }

    /// The write is the `Fs`'s whole-file atomic write: on disk no temporary file is left.
    #[test]
    fn written_atomically_on_disk() {
        let dir = std::env::temp_dir().join(format!("osrs-sync-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        update_in(&crate::fs::LocalFs, &dir, |d| d.set("keep_backups", &["forever"])).unwrap();
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [FILE]);
        assert_eq!(read_in(&crate::fs::LocalFs, &dir).unwrap().get("keep_backups"), Some("forever"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A job that read the file before another writer changed it reads it afresh before
    /// its own write, so the other change is kept.
    #[test]
    fn a_write_reads_afresh() {
        let mem = std::sync::Arc::new(MemFs::new());
        let l = layout();
        mem.put(&at(&l, FILE), b"pc.font=noto_sans\n");
        let job = crate::cache::CachedFs::new(mem.clone());
        assert!(crate::removed::read(&job, &l).is_empty());
        update(&*mem, &l, |d| d.set("pc.ui_scale", &["150"])).unwrap();
        crate::removed::set_removed(&job, &l, &a(), true).unwrap();
        let t = text(&mem, &l);
        assert!(t.contains("pc.ui_scale=150\n") && t.contains(&format!("removed_account={}\n", a().key())), "{t}");
    }
}
