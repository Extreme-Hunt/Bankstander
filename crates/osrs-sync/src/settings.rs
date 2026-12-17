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
//! written over. Earlier versions kept two of these settings in files of their own
//! ([`OLD_FILES`]): while `settings.txt` is missing reads use them, and the first write
//! puts them in `settings.txt` and only then deletes them.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::fs::Fs;
use crate::layout::Layout;
use crate::report::log_safe;

/// The settings file's name, in the sync folder.
pub const FILE: &str = "settings.txt";

/// The first line of the file as written: what it is, for someone who opens it.
const HEADER: &str = "# bankstander settings: one key=value per line. A line this build doesn't read is kept as it is.";

/// The files earlier versions kept settings in, in the sync folder: the removed accounts
/// (one account key per line) and "Keep backups" (`forever` or `last <N>`).
pub const OLD_FILES: [&str; 2] = [OLD_REMOVED, OLD_RETENTION];
const OLD_REMOVED: &str = "removed-accounts.txt";
const OLD_RETENTION: &str = "backup-retention.txt";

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

/// What the old files in `dir` say, as the keys that replace them: each line of the
/// removed list a `removed_account` (one that isn't an account key is kept too, as it
/// was kept in its file), and "Keep backups" as it was written (one that doesn't say a
/// valid setting still doesn't). Strict: a file that can't be checked or read is an
/// error. Checked together first (on the phone one root command), so a folder without
/// them costs no read of each. With the doc, the old files found.
fn from_old_files(fs: &dyn Fs, dir: &Path) -> io::Result<(Doc, Vec<PathBuf>)> {
    let (mut doc, mut found_paths) = (Doc::default(), Vec::new());
    let paths: Vec<PathBuf> = OLD_FILES.iter().map(|n| dir.join(n)).collect();
    for (path, found) in paths.iter().zip(fs.stat_many(&paths)) {
        if found?.is_none() {
            continue;
        }
        let bytes = match fs.read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        found_paths.push(path.clone());
        let text = text_of(&bytes);
        if path.ends_with(OLD_RETENTION) {
            doc.set(crate::retention::KEY, &[text.trim()]);
        } else {
            let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            doc.set(crate::removed::KEY, &lines);
        }
    }
    Ok((doc, found_paths))
}

/// The settings kept in `dir`: its `settings.txt`, or while there is none, what the old
/// files there say ([`OLD_FILES`]). Strict: a file that can't be read is an error.
pub fn read_in(fs: &dyn Fs, dir: &Path) -> io::Result<Doc> {
    match read_file(fs, dir)? {
        Some(doc) => Ok(doc),
        None => from_old_files(fs, dir).map(|(doc, _)| doc),
    }
}

/// The settings in the sync folder ([`read_in`]); none when no sync folder is known.
pub fn read(fs: &dyn Fs, l: &Layout) -> io::Result<Doc> {
    if !l.has_sync_dir() {
        return Ok(Doc::default());
    }
    read_in(fs, &l.sync_dir)
}

/// The old files still in `dir` (a check that fails counts as none: it can't be deleted
/// either).
fn old_files_in(fs: &dyn Fs, dir: &Path) -> Vec<PathBuf> {
    let paths: Vec<PathBuf> = OLD_FILES.iter().map(|n| dir.join(n)).collect();
    let found = fs.stat_many(&paths);
    paths.into_iter().zip(found).filter(|(_, f)| matches!(f, Ok(Some(_)))).map(|(p, _)| p).collect()
}

/// Whether an old settings file is still in `dir` (the next [`update_in`] deletes it).
pub fn old_files_left(fs: &dyn Fs, dir: &Path) -> bool {
    !old_files_in(fs, dir).is_empty()
}

/// Changes the settings in `dir` with `f` and writes the file, whole and atomically
/// (`Fs::write`); returns them as written. The file is read strictly first, afresh: if it
/// can't be read nothing is written. A file that didn't change is not written again, and
/// none is made for nothing at all. Then the old files ([`OLD_FILES`]) are deleted: their
/// settings are in the file now (written before, or by this write).
pub fn update_in(fs: &dyn Fs, dir: &Path, f: impl FnOnce(&mut Doc)) -> io::Result<Doc> {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let path = dir.join(FILE);
    // Another writer may have changed it since this job read it.
    fs.forget(&path);
    let (mut doc, existed, old) = match read_file(fs, dir)? {
        Some(doc) => (doc, true, old_files_in(fs, dir)),
        None => {
            let (doc, old) = from_old_files(fs, dir)?;
            (doc, false, old)
        }
    };
    let before = doc.clone();
    f(&mut doc);
    if (existed && doc != before) || (!existed && !(doc.is_empty() && old.is_empty())) {
        fs.create_dir_all(dir)?;
        fs.write(&path, doc.render().as_bytes())?;
    }
    for p in old {
        match fs.remove_file(&p) {
            Ok(()) => log::info!("{}", log_safe(&format!("{} is in {FILE} now: deleted", p.file_name().unwrap_or_default().to_string_lossy()))),
            Err(e) => log::warn!("{}", log_safe(&format!("deleting the old {} failed: {e}", p.file_name().unwrap_or_default().to_string_lossy()))),
        }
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
    use crate::accounts::tests::{a, b, layout, norm};
    use crate::fs::MemFs;
    use crate::retention::Keep;
    use std::collections::BTreeSet;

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

    /// The old files are read while `settings.txt` is missing; the first write puts them
    /// in it and only then deletes them.
    #[test]
    fn old_files_move_in_on_the_first_write() {
        let fs = MemFs::new();
        let l = layout();
        fs.put(&at(&l, OLD_REMOVED), format!("\u{feff}{}\r\n# note\n", a().key()).as_bytes());
        fs.put(&at(&l, OLD_RETENTION), b"Last 7\n");
        assert_eq!(crate::removed::read(&fs, &l), BTreeSet::from([a()]));
        assert_eq!(crate::retention::read(&fs, &l), Keep::Last(7));
        assert!(old_files_left(&fs, &l.sync_dir));
        crate::removed::set_removed(&fs, &l, &b(), true).unwrap();
        let mut keys = [a().key(), b().key()];
        keys.sort();
        assert_eq!(text(&fs, &l), format!("{HEADER}\nremoved_account={}\nremoved_account={}\nremoved_account=# note\nkeep_backups=Last 7\n", keys[0], keys[1]));
        assert!(fs.get(&at(&l, OLD_REMOVED)).is_none() && fs.get(&at(&l, OLD_RETENTION)).is_none(), "deleted");
        assert_eq!(crate::retention::read(&fs, &l), Keep::Last(7));
        assert!(!old_files_left(&fs, &l.sync_dir));
    }

    /// Each old file on its own moves in.
    #[test]
    fn each_old_file_moves_in() {
        for (name, body, want) in [(OLD_REMOVED, "u0-1\n", "removed_account=u0-1\n"), (OLD_RETENTION, "forever\n", "keep_backups=forever\n")] {
            let fs = MemFs::new();
            let l = layout();
            fs.put(&at(&l, name), body.as_bytes());
            update(&fs, &l, |_| {}).unwrap();
            assert_eq!(text(&fs, &l), format!("{HEADER}\n{want}"), "{name}");
            assert!(fs.get(&at(&l, name)).is_none(), "{name} deleted");
        }
    }

    /// With `settings.txt` there, it wins: an old file is only deleted.
    #[test]
    fn the_new_file_wins_over_old_ones() {
        let fs = MemFs::new();
        let l = layout();
        fs.put(&at(&l, FILE), b"keep_backups=last 5\n");
        fs.put(&at(&l, OLD_RETENTION), b"forever\n");
        fs.put(&at(&l, OLD_REMOVED), b"u0-1\n");
        assert_eq!(crate::retention::read(&fs, &l), Keep::Last(5));
        assert!(crate::removed::read(&fs, &l).is_empty());
        update(&fs, &l, |_| {}).unwrap();
        assert_eq!(text(&fs, &l), "keep_backups=last 5\n", "unchanged: not written again");
        assert!(!old_files_left(&fs, &l.sync_dir));
    }

    /// A file that can't be read is never written over (nor are the old files deleted).
    #[test]
    fn nothing_is_written_over_an_unread_file() {
        let fs = MemFs::new();
        let l = layout();
        fs.put(&at(&l, FILE), b"pc.font=noto_sans\n");
        fs.put(&at(&l, OLD_REMOVED), b"u0-1\n");
        fs.fail_reads_under(&at(&l, FILE));
        assert!(update(&fs, &l, |d| d.set("pc.font", &["runescape"])).is_err());
        assert!(crate::retention::write(&fs, &l, Keep::Last(9)).is_err());
        assert_eq!(fs.get(&at(&l, FILE)).unwrap(), b"pc.font=noto_sans\n");
        assert!(fs.get(&at(&l, OLD_REMOVED)).is_some());
        // An old file that can't be read, while settings.txt is missing: the same.
        let fs = MemFs::new();
        fs.put(&at(&l, OLD_REMOVED), b"u0-1\n");
        fs.fail_reads_under(&at(&l, OLD_REMOVED));
        assert!(update(&fs, &l, |d| d.set("pc.font", &["runescape"])).is_err());
        assert!(fs.get(&at(&l, FILE)).is_none());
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
