//! The app's log file, `log.txt`, Info and above, beside the drafts folder: on the
//! desktop the only trace of a failure (a draft that could not be written, a job that
//! stopped), since a desktop build has no console; on Android (in `no_backup`, which
//! Clear cache keeps) next to logcat, so a phone away from adb has one too (Settings ›
//! Results › "Copy log"). Like every log line of this app it never holds text the user typed.

use std::io::Write;
use std::path::{Path, PathBuf};

const NAME: &str = "log.txt";
const OLD_NAME: &str = "log.old.txt";
/// The size at which `log.txt` becomes `log.old.txt` (which the next rotation replaces).
const MAX_BYTES: u64 = 1_000_000;

/// Appends lines to `log.txt` in its folder. The file is opened for each line, so the
/// logger holds nothing between lines, and every failure is ignored: logging never takes
/// the app down.
pub(crate) struct FileLog {
    dir: PathBuf,
    max_bytes: u64,
    /// One line at a time, so rotation and append don't interleave across threads.
    write: std::sync::Mutex<()>,
    /// Another logger every record goes to as well (Android: logcat).
    also: Option<Box<dyn log::Log>>,
}

impl FileLog {
    fn new(dir: &Path, max_bytes: u64) -> FileLog {
        FileLog { dir: dir.to_path_buf(), max_bytes, write: std::sync::Mutex::new(()), also: None }
    }

    fn append(&self, line: &str) -> std::io::Result<()> {
        let _one = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let path = self.dir.join(NAME);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() >= self.max_bytes) {
            let old = self.dir.join(OLD_NAME);
            let _ = std::fs::remove_file(&old);
            // A rename that fails (the old log open elsewhere, say) must not stop the log:
            // drop the full file instead, and if even that fails go on appending.
            if std::fs::rename(&path, &old).is_err() {
                let _ = std::fs::remove_file(&path);
            }
        }
        std::fs::create_dir_all(&self.dir)?;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(line.as_bytes())
    }
}

impl log::Log for FileLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if let Some(also) = &self.also {
            also.log(record);
        }
        if self.enabled(record.metadata()) {
            // With the offset: the backups' names are UTC.
            let at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%:z");
            let _ = self.append(&format!("{at} {:<5} {}: {}\n", record.level(), record.target(), record.args()));
        }
    }

    fn flush(&self) {
        if let Some(also) = &self.also {
            also.flush();
        }
    }
}

/// Makes the file in `dir` the logger of this process, at Info; every record goes to
/// `also` too. Another logger already installed is left alone.
pub(crate) fn install(dir: &Path, also: Option<Box<dyn log::Log>>) {
    let file = FileLog { also, ..FileLog::new(dir, MAX_BYTES) };
    if log::set_boxed_logger(Box::new(file)).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

/// The folder of the log of the app whose cache folder is `cache`: beside the drafts
/// folder, in the app's private storage (desktop: `<data folder>/bankstander/`; Android:
/// `<app data>/no_backup`, which Clear cache keeps).
pub(crate) fn dir_for(cache: &Path) -> PathBuf {
    dir_on(cache, cfg!(target_os = "android"))
}

/// [`dir_for`] for `android` or not.
fn dir_on(cache: &Path, android: bool) -> PathBuf {
    let drafts = crate::drafts::dir_on(cache, android);
    drafts.parent().map_or_else(|| cache.to_path_buf(), Path::to_path_buf)
}

/// The most of each log file [`tail`] reads, from its end: far more than its lines need.
const TAIL_BYTES: u64 = 256 << 10;

/// The last [`TAIL_BYTES`] of `path` (a line cut at the start dropped), or `None` if it
/// can't be read.
fn read_end(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let from = len.saturating_sub(TAIL_BYTES);
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut b = Vec::new();
    f.read_to_end(&mut b).ok()?;
    let text = String::from_utf8_lossy(&b).into_owned();
    Some(match (from > 0, text.find('\n')) {
        (true, Some(i)) => text[i + 1..].to_string(),
        _ => text,
    })
}

/// The log's last `n` lines in `dir`, oldest first (the rotated file's end, then the
/// current one's), each with its line break; `None` when there is no log yet. Only the
/// end of each file is read.
pub(crate) fn tail(dir: &Path, n: usize) -> Option<String> {
    let read = |name| read_end(&dir.join(name));
    let (old, new) = (read(OLD_NAME), read(NAME));
    if old.is_none() && new.is_none() {
        return None;
    }
    let all = old.unwrap_or_default() + &new.unwrap_or_default();
    let lines: Vec<&str> = all.lines().collect();
    Some(lines[lines.len().saturating_sub(n)..].iter().map(|l| format!("{l}\n")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::Log;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("bankstander-log-tests").join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// The log is kept beside the drafts, in the app's private storage: on Android in
    /// `no_backup` (so Clear cache keeps it), on the desktop in the app's data folder.
    #[test]
    fn the_log_is_kept_beside_the_drafts_not_in_the_cache() {
        assert_eq!(dir_on(Path::new("/data/user/0/app/cache"), true), Path::new("/data/user/0/app/no_backup"));
        assert_eq!(dir_on(Path::new("C:/x/bankstander/cache"), false), Path::new("C:/x/bankstander"));
        assert_eq!(dir_on(Path::new("/tmp/t"), true), Path::new("/tmp/t"));
    }

    fn write(l: &FileLog, level: log::Level, text: &str) {
        l.log(&log::Record::builder().level(level).target("t").args(format_args!("{text}")).build());
    }

    #[test]
    fn writes_info_and_above_only() {
        let dir = scratch("levels");
        let l = FileLog::new(&dir, MAX_BYTES);
        write(&l, log::Level::Debug, "quiet");
        write(&l, log::Level::Info, "hello");
        write(&l, log::Level::Error, "broken");
        let text = std::fs::read_to_string(dir.join(NAME)).unwrap();
        assert!(!text.contains("quiet"), "{text}");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(lines[0].ends_with("INFO  t: hello"), "{}", lines[0]);
        assert!(lines[1].ends_with("ERROR t: broken"), "{}", lines[1]);
    }

    /// Each line starts with its local time and UTC offset, so it lines up with the
    /// backups' UTC names.
    #[test]
    fn log_lines_carry_the_utc_offset() {
        let dir = scratch("offset");
        let l = FileLog::new(&dir, MAX_BYTES);
        write(&l, log::Level::Info, "stamped");
        let text = std::fs::read_to_string(dir.join(NAME)).unwrap();
        let line = text.lines().next().unwrap();
        let b = line.as_bytes();
        let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
        // `2026-12-17 09:30:00+01:00 `
        let shape = line.len() > 26
            && digits(0..4)
            && b[4] == b'-'
            && digits(5..7)
            && b[7] == b'-'
            && digits(8..10)
            && b[10] == b' '
            && digits(11..13)
            && b[13] == b':'
            && digits(14..16)
            && b[16] == b':'
            && digits(17..19)
            && matches!(b[19], b'+' | b'-')
            && digits(20..22)
            && b[22] == b':'
            && digits(23..25)
            && b[25] == b' ';
        assert!(shape, "{line}");
    }

    /// The last lines, across a rotation: the old file's end, then the new one.
    #[test]
    fn tail_reads_the_last_lines_across_the_rotation() {
        let dir = scratch("tail");
        assert_eq!(tail(&dir, 3), None, "no log yet");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(OLD_NAME), "a\nb\nc\n").unwrap();
        std::fs::write(dir.join(NAME), "d\ne\n").unwrap();
        assert_eq!(tail(&dir, 3).as_deref(), Some("c\nd\ne\n"));
        assert_eq!(tail(&dir, 10).as_deref(), Some("a\nb\nc\nd\ne\n"));
        assert_eq!(tail(&dir, 1).as_deref(), Some("e\n"));
        // A long log is read from its end only; a line cut there is left out.
        let long: String = (0..40_000).map(|i| format!("line {i:05} of a long log\n")).collect();
        std::fs::write(dir.join(NAME), long).unwrap();
        std::fs::remove_file(dir.join(OLD_NAME)).unwrap();
        let t = tail(&dir, 100_000).unwrap();
        assert!(t.ends_with("line 39999 of a long log\n"));
        assert!(t.starts_with("line ") && (t.len() as u64) <= TAIL_BYTES, "{}", &t[..40]);
    }

    #[test]
    fn rotates_to_the_old_file_past_the_limit() {
        let dir = scratch("rotate");
        let l = FileLog::new(&dir, 100);
        for i in 0..3 {
            write(&l, log::Level::Info, &format!("line number {i} of the test"));
        }
        let old = std::fs::read_to_string(dir.join(OLD_NAME)).expect("rotated");
        let new = std::fs::read_to_string(dir.join(NAME)).unwrap();
        assert!(old.contains("line number 0 ") && old.contains("line number 1 "), "{old}");
        assert_eq!(new.lines().count(), 1, "the new file starts afresh: {new}");
        assert!(new.contains("line number 2 "), "{new}");
    }

    #[test]
    fn a_failed_rotation_keeps_logging() {
        let dir = scratch("rotate-fails");
        let l = FileLog::new(&dir, 40);
        write(&l, log::Level::Info, "first line that fills the file");
        // A folder where the old log goes: nothing can be renamed onto it or removed as a file.
        std::fs::create_dir_all(dir.join(OLD_NAME)).unwrap();
        write(&l, log::Level::Info, "second line after the failed rotation");
        write(&l, log::Level::Info, "third line");
        let text = std::fs::read_to_string(dir.join(NAME)).unwrap();
        // The full file was dropped (no rotation possible), and the newest line is there.
        assert!(text.contains("third line") && !text.contains("first line"), "{text}");
    }

    #[test]
    fn an_unwritable_folder_never_panics() {
        let dir = scratch("unwritable");
        std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
        // A file where the folder should be: neither creating it nor writing in it can work.
        std::fs::write(&dir, b"not a folder").unwrap();
        let l = FileLog::new(&dir, MAX_BYTES);
        write(&l, log::Level::Error, "lost");
        assert!(l.append("x").is_err(), "the failure is reported to the caller, who ignores it");
    }
}
